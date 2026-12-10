//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open, and
//! until everything is let go after it closes, the title is given no pad
//! or keyboard input. Drawn by `foolery_gpu::overlay`.

use std::time::{Duration, Instant};

use foolery_game::settings::{Page, Target, When};
use foolery_gpu::overlay::{self, Band, Panel, Row, Sidebar, Span, Tone};

use crate::modules::gameinput::mnk;

use super::{Pick, QUEUED, State, file, save, state};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;
/// Not the menu's: F7 switches the `first_person` option, menu open or not.
pub const FIRST_PERSON: u32 = 0x200;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

const COLUMNS: u16 = 69;
/// Options shown at once; the list scrolls past them.
const VISIBLE: usize = 12;
const LABEL_AT: u16 = 2;
const VALUE_AT: u16 = 33;
const WHEN_AT: u16 = 57;
/// Rows of the selected option's description.
const ABOUT_ROWS: usize = 2;
/// Rows of when its change takes effect.
const EFFECT_ROWS: usize = 2;

const PAGE_COUNT: usize = 4;
const TAB_CHEAT: usize = 0;
const TAB_DISPLAY: usize = 1;
const TAB_PERF: usize = 2;
const TAB_CONTROLS: usize = 3;

const DISPLAY_PRIORITY: &[&str] = &[
    "resolution",
    "borderless",
    "upscaler",
    "upscaler_mode",
    "fsr_version",
    "upscaler_sharpening",
    "texture_detail",
    "texture_streaming_quality",
    "anisotropy",
    "manual_mip_bias",
    "global_illumination_quality",
    "rt_directional_shadows",
    "rt_dynamic_shadows",
    "vignette",
    "depth_of_field",
    "motion_blur",
    "first_person",
    "exposure",
    "scaling_mode",
    "taa",
    "language",
];

const PERF_PRIORITY: &[&str] = &[
    "frame_rate",
    "frame_generation",
    "frame_generator",
    "fsr_fg_version",
    "reflex",
    "swap_buffers",
    "even_pacing",
    "close_recover",
    "lod_scale",
    "grass_lod",
    "small_cull_threshold",
    "tex_lod_scale_lod",
    "imposter_quality",
    "directional_shadow_quality",
    "reflection_quality",
    "volumetrics_quality",
    "particle_quality",
    "hair_gpu_memory_budget",
    "bvh_quality",
    "rt_local_shadows",
    "rt_lod_light_shadows",
];

/// Rows of the `Cheat Menu` hub tab: launches the bundled cheat menu,
/// displays live module status, and provides quick runtime toggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheatRow {
    OpenCheatMenu,
    CheatStatus,
    ActiveTheme,
    PerfOverlay,
    FirstPerson,
    Quit,
}

const CHEAT_ROWS: &[CheatRow] = &[
    CheatRow::OpenCheatMenu,
    CheatRow::CheatStatus,
    CheatRow::ActiveTheme,
    CheatRow::PerfOverlay,
    CheatRow::FirstPerson,
    CheatRow::Quit,
];

fn kerosene_installed() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(bin) = exe.parent() else { return false };
    let root = bin.parent().unwrap_or(bin);
    bin.join("xinput1_4.dll").is_file() && root.join("mods").join("Kerosene.asi").is_file()
}

/// Closes the F3 hub and taps F5 after a short delay so Kerosene's in-game
/// cheat menu opens immediately without key-swallow interference.
fn trigger_kerosene_menu() {
    let _ = std::thread::Builder::new()
        .name("thanos-open-cheat".into())
        .spawn(|| {
            std::thread::sleep(Duration::from_millis(80));
            // SAFETY: synthetic F5 virtual-key tap to toggle Kerosene cheat menu.
            #[cfg(windows)]
            unsafe {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, keybd_event};
                const VK_F5: u8 = 0x74;
                keybd_event(VK_F5, 0, 0, 0);
                std::thread::sleep(Duration::from_millis(35));
                keybd_event(VK_F5, 0, KEYEVENTF_KEYUP, 0);
            }
        });
}

/// Native mouse sensitivity presets offered in `F10 -> Controls`.
const SENS_STEPS: &[f32] = &[
    0.0004, 0.0006, 0.0008, 0.0010, 0.0012, 0.0015, 0.0020, 0.0025, 0.0030, 0.0040, 0.0050,
    0.0070, 0.0100,
];

/// Rows of the `Controls` tab: MnK options, rebindable actions, and Reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlRow {
    Enabled,
    Sensitivity,
    InvertY,
    VehicleAutoCenter,
    MenuMouse,
    Prompts,
    Bind(usize),
    ResetDefaults,
    Quit,
}

fn control_rows() -> Vec<ControlRow> {
    let mut rows = vec![
        ControlRow::Enabled,
        ControlRow::Sensitivity,
        ControlRow::InvertY,
        ControlRow::VehicleAutoCenter,
        ControlRow::MenuMouse,
        ControlRow::Prompts,
    ];
    for i in 0..mnk::CONTROLS.len() {
        rows.push(ControlRow::Bind(i));
    }
    rows.push(ControlRow::ResetDefaults);
    rows.push(ControlRow::Quit);
    rows
}

#[derive(Clone, Copy, Debug)]
struct Rebind {
    control_idx: usize,
    /// Wait for the Enter/A press that started rebinding to be released first.
    wait_release: bool,
}

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per page: the option the cursor is on and the first one shown.
    cursor: [usize; PAGE_COUNT],
    top: [usize; PAGE_COUNT],
    /// While a value is being chosen: its index in the option's picks.
    edit: Option<usize>,
    /// While waiting for the user to press a key / mouse button / wheel to rebind.
    rebind: Option<Rebind>,
    /// Ignore navigation keys until all keys are released after a rebind finishes.
    rebind_swallow: bool,
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// A line for the next panel (a confirmation or refused change).
    note: Option<String>,
}

/// Options for `02 // DISPLAY & TEX` and `03 // PERF & RAM`, ordered to match
/// the Thanos Larp desktop launcher's exact tabs.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    if page == TAB_DISPLAY {
        let mut out = Vec::new();
        for &key in DISPLAY_PRIORITY {
            if let Some(i) = s.opts.iter().position(|o| o.def.key == key) {
                out.push(i);
            }
        }
        for (i, o) in s.opts.iter().enumerate() {
            if o.def.page == Page::Picture
                && !PERF_PRIORITY.contains(&o.def.key)
                && !out.contains(&i)
            {
                out.push(i);
            }
        }
        return out;
    }
    if page == TAB_PERF {
        let mut out = Vec::new();
        for &key in PERF_PRIORITY {
            if let Some(i) = s.opts.iter().position(|o| o.def.key == key) {
                out.push(i);
            }
        }
        for (i, o) in s.opts.iter().enumerate() {
            if o.def.page == Page::Untested
                && !DISPLAY_PRIORITY.contains(&o.def.key)
                && !out.contains(&i)
            {
                out.push(i);
            }
        }
        return out;
    }
    Vec::new()
}

/// Where `pick` stands in an option's picks: the default first.
fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// Whether the menu is shown (mouse and keyboard lets the mouse go while it is).
pub fn is_open() -> bool {
    state().as_ref().is_some_and(|s| s.menu.open)
}

fn nearest_sens_idx(sens: f32) -> usize {
    SENS_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            ((*a - sens).abs())
                .partial_cmp(&((*b - sens).abs()))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or(5, |(i, _)| i)
}

/// Legacy signature kept for tests/callers without raw key list.
#[allow(dead_code)]
pub fn input(held: u32, anything: bool) -> bool {
    input_with_keys(held, anything, &[])
}

/// Asked for when the pause menu's store entry is chosen (`crate::mousehook::watch_store_page`): the menu opens at
/// its next poll on Quit to desktop, "quit now" picked, so the next confirm quits and Back closes it.
static ASK_QUIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opens the menu on Quit to desktop at its next poll.
/// Test switch `FOOLERY_RESET_AT_S=<s>`: that many seconds after the start, the title's frame reset an F10 change of
/// a restart-list option asks for (the renderer's resources made again), by toggling "taa" and back 2 s later.
pub fn reset_test_thread() {
    let Some(secs) = std::env::var("FOOLERY_RESET_AT_S").ok().and_then(|v| v.trim().parse::<u64>().ok()) else { return };
    let _ = std::thread::Builder::new().name("jaxe reset test".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        for step in 0..2 {
            {
                let mut g = state();
                let Some(s) = g.as_mut() else { return };
                let Some(o) = s.opts.iter().position(|o| o.def.key == "taa") else { return };
                let now = s.opts[o].wanted;
                let n = s.opts[o].def.choices.len();
                let to = if step == 0 { Some(now.map_or(0, |i| (i + 1) % n)) } else { None };
                tracing::info!(step, "settings: reset test toggles taa (FOOLERY_RESET_AT_S)");
                change(s, o, to);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// The title's frame reset (the renderer's resources made again), the way an F10 change of a restart-list option
/// asks for it: "taa" toggled and put back 2 s later. Ported from larp RC2 (from jaxe, GPL-3.0-or-later), whose
/// testers found it cures the flickering shadows and lights some starts have after a loading screen. On its own
/// thread; a second ask while one runs is dropped.
pub fn reset_frame(why: &'static str) {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static REST: AtomicUsize = AtomicUsize::new(usize::MAX);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("foolery frame reset".into()).spawn(move || {
        for step in 0..2 {
            {
                let mut g = state();
                let Some(s) = g.as_mut() else { break };
                let Some(o) = s.opts.iter().position(|o| o.def.key == "taa") else { break };
                let n = s.opts[o].def.choices.len();
                if n == 0 {
                    break;
                }
                if step == 0 {
                    let now = s.opts[o].wanted;
                    REST.store(now.unwrap_or(usize::MAX), Ordering::Relaxed);
                    tracing::info!(why, "settings: frame reset asked (taa toggled and put back)");
                    change(s, o, Some(now.map_or(0, |i| (i + 1) % n)));
                } else {
                    let back = REST.load(Ordering::Relaxed);
                    change(s, o, if back == usize::MAX { None } else { Some(back) });
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        RUNNING.store(false, Ordering::Release);
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::Release);
    }
}

pub fn ask_quit() {
    ASK_QUIT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The menu's share of a poll of the input: `held` actions, `anything` pressed,
/// and `raw_vks` (currently held keyboard virtual keys for live key rebinding).
/// Returns true if the title is to get no input from this poll.
pub fn input_with_keys(held: u32, anything: bool, raw_vks: &[u8]) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    if ASK_QUIT.swap(false, std::sync::atomic::Ordering::Relaxed) {
        let rows = control_rows();
        if let Some(at) = rows.iter().position(|&r| r == ControlRow::Quit) {
            s.menu.open = true;
            super::set_menu_open(true);
            s.menu.swallow = false;
            s.menu.page = TAB_CONTROLS;
            s.menu.cursor[TAB_CONTROLS] = at;
            s.menu.edit = Some(1);
            s.menu.rebind = None;
            // The confirm that asked is still held: it must not confirm here too.
            s.menu.held = held;
            s.menu.note = Some("Quit to Desktop? Confirm to quit, Back to stay.".to_owned());
            keep_cursor_in_view(s);
            show(s);
            tracing::info!("pause menu: Quit to Desktop chosen; asking to quit");
            return true;
        }
    }
    // While listening for a keybind press, capture any key, mouse button, or scroll wheel.
    if s.menu.open
        && let Some(mut rb) = s.menu.rebind
    {
        if rb.wait_release {
            let _ = mnk::take_rebind_mouse_vk();
            if !anything {
                rb.wait_release = false;
                s.menu.rebind = Some(rb);
            }
            s.menu.held = held;
            return true;
        }
        let mouse_vk = mnk::take_rebind_mouse_vk();
        let key_vk = raw_vks
            .iter()
            .copied()
            .find(|&vk| vk != 0x79 && vk != 0x72); // Ignore F3/F10 toggle keys during rebind.
        if let Some(vk) = mouse_vk.or(key_vk) {
            s.menu.rebind = None;
            mnk::set_capturing_rebind(false);
            s.menu.rebind_swallow = true;
            s.menu.held = held;
            let meta = mnk::CONTROLS[rb.control_idx];
            if vk == 0x1B {
                s.menu.note = Some("Rebind cancelled.".to_owned());
            } else if vk == 0x2E {
                match mnk::update(|b| {
                    b.set_keys_for(meta.key, Vec::new());
                }) {
                    Ok(path) => {
                        s.menu.note = Some(format!(
                            "Cleared {} (saved to {}).",
                            meta.label,
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                    Err(e) => {
                        s.menu.note = Some(format!("Cleared {} (save failed: {e}).", meta.label));
                    }
                }
            } else {
                match mnk::rebind_control(meta.key, vk) {
                    Ok((name, path)) => {
                        println!(
                            "mnk            rebound {} -> {} (written to {})",
                            meta.key,
                            name,
                            path.display()
                        );
                        s.menu.note = Some(format!(
                            "Bound {} -> {name} (saved to {}).",
                            meta.label,
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                    Err(e) => {
                        s.menu.note = Some(format!(
                            "Bound {} live, but could not save bindings.ini ({e}).",
                            meta.label
                        ));
                    }
                }
            }
            show(s);
        }
        return true;
    }

    if s.menu.open && s.menu.rebind_swallow {
        let _ = mnk::take_rebind_mouse_vk();
        if !anything {
            s.menu.rebind_swallow = false;
            s.menu.held = 0;
        } else {
            s.menu.held = held;
        }
        return true;
    }

    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & FIRST_PERSON != 0
        && let Some(o) = s.opts.iter().position(|o| o.def.target == Target::FirstPerson)
    {
        // Its choices are off, on.
        change(s, o, Some(usize::from(!crate::firstperson::on())));
        if s.menu.open {
            show(s);
        }
    }
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            super::set_menu_open(true);
            s.menu.swallow = false;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act);
        if s.menu.open {
            show(s);
        }
    }
    true
}

fn close(s: &mut State) {
    s.menu.open = false;
    super::set_menu_open(false);
    s.menu.edit = None;
    s.menu.rebind = None;
    s.menu.rebind_swallow = false;
    mnk::set_capturing_rebind(false);
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.swallow = true;
    overlay::hide();
}

fn keep_cursor_in_view(s: &mut State) {
    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

fn act_on_cheat(s: &mut State, act: u32) {
    let len = CHEAT_ROWS.len();
    let at = s.menu.cursor[TAB_CHEAT].min(len.saturating_sub(1));
    let cur = CHEAT_ROWS[at];
    s.menu.note = None;

    if act & UP != 0 {
        s.menu.cursor[TAB_CHEAT] = (at + len - 1) % len;
    } else if act & DOWN != 0 {
        s.menu.cursor[TAB_CHEAT] = (at + 1) % len;
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (TAB_CHEAT + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (TAB_CHEAT + 1) % PAGE_COUNT;
    } else if act & CONFIRM != 0 {
        match cur {
            CheatRow::OpenCheatMenu => {
                if kerosene_installed() {
                    close(s);
                    trigger_kerosene_menu();
                    return;
                } else {
                    s.menu.note = Some(
                        "Cheat Menu is Off in Thanos Larp launcher (enable it in Controls & Mods)."
                            .to_owned(),
                    );
                }
            }
            CheatRow::PerfOverlay => {
                foolery_gpu::overlay::perf::toggle();
                s.menu.note = Some("Toggled F9 performance overlay.".to_owned());
            }
            CheatRow::FirstPerson => {
                if let Some(o) = s.opts.iter().position(|o| o.def.target == Target::FirstPerson) {
                    change(s, o, Some(usize::from(!crate::firstperson::on())));
                    s.menu.note = Some(if crate::firstperson::on() {
                        "First-person view: ON.".to_owned()
                    } else {
                        "First-person view: OFF.".to_owned()
                    });
                }
            }
            CheatRow::Quit => {
                crate::modules::lifecycle::end_title("quit from Thanos Larp menu", Box::new(|| {}));
                return;
            }
            CheatRow::CheatStatus => {
                s.menu.note = Some(if kerosene_installed() {
                    "Cheat Engine is active and ready (press F5 to open).".to_owned()
                } else {
                    "Cheat Engine is currently disabled.".to_owned()
                });
            }
            CheatRow::ActiveTheme => {
                s.menu.note = Some("Thanos Larp Cyan visual theme is active.".to_owned());
            }
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    keep_cursor_in_view(s);
}

fn act_on(s: &mut State, act: u32) {
    let page = s.menu.page;
    if page == TAB_CHEAT {
        act_on_cheat(s, act);
        return;
    }
    if page == TAB_CONTROLS {
        act_on_controls(s, act);
        return;
    }
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let Some(&o) = list.get(at) else { return };
    s.menu.note = None;
    if let Some(e) = s.menu.edit {
        let n = s.opts[o].def.choices.len() + 1;
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            change(s, o, pick(e));
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.cursor[page] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[page] = (at + 1) % list.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGE_COUNT;
    } else if act & CONFIRM != 0 {
        match s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
            Some(var) => {
                let branded = var.replace("FOOLERY_", "THANOS_");
                s.menu.note = Some(foolery_core::i18n::format("menu.note.fixed_by_env", &[&branded]));
            }
            // Upscaler, its quality preset and the FSR version: launcher only (`super::launch_only`).
            None if super::launch_only(s.opts[o].def) => {
                s.menu.note = Some(foolery_core::i18n::text("menu.note.launch_only").to_owned());
            }
            None => s.menu.edit = Some(index(s.opts[o].wanted)),
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    keep_cursor_in_view(s);
}

fn control_choice_count(row: ControlRow) -> usize {
    match row {
        ControlRow::Enabled | ControlRow::InvertY | ControlRow::MenuMouse | ControlRow::Quit => 2,
        ControlRow::VehicleAutoCenter | ControlRow::ResetDefaults => 3,
        ControlRow::Prompts => 4,
        ControlRow::Sensitivity => SENS_STEPS.len(),
        ControlRow::Bind(_) => 0,
    }
}

fn control_current_edit_idx(row: ControlRow) -> usize {
    let b = mnk::current();
    match row {
        ControlRow::Enabled => usize::from(b.enabled),
        ControlRow::Sensitivity => nearest_sens_idx(b.mouse_sensitivity),
        ControlRow::InvertY => usize::from(b.invert_y),
        ControlRow::VehicleAutoCenter => b.vehicle_auto_center.to_index(),
        ControlRow::MenuMouse => usize::from(b.menu_mouse),
        ControlRow::Prompts => b.prompts.to_index(),
        ControlRow::ResetDefaults => 0, // 0 = cancel, 1 = Standard, 2 = Standard FPS
        ControlRow::Quit => 0,
        ControlRow::Bind(_) => 0,
    }
}

fn control_edit_choice_text(row: ControlRow, idx: usize) -> String {
    match row {
        ControlRow::Enabled | ControlRow::InvertY | ControlRow::MenuMouse => {
            if idx == 0 {
                "off".to_owned()
            } else {
                "on".to_owned()
            }
        }
        ControlRow::VehicleAutoCenter => mnk::AutoCenterMode::from_index(idx)
            .display_label()
            .to_owned(),
        ControlRow::Prompts => mnk::PromptMode::from_index(idx).as_str().to_owned(),
        ControlRow::Sensitivity => format!("{:.4}", SENS_STEPS[idx.min(SENS_STEPS.len() - 1)]),
        ControlRow::Quit => if idx == 1 { "quit now".to_owned() } else { "cancel".to_owned() },
        ControlRow::ResetDefaults => match idx {
            1 => "Standard".to_owned(),
            2 => "Standard FPS".to_owned(),
            _ => "cancel".to_owned(),
        },
        ControlRow::Bind(_) => String::new(),
    }
}

fn apply_control_edit(s: &mut State, row: ControlRow, idx: usize) {
    if row == ControlRow::Quit {
        if idx == 1 {
            // The same end as closing the window: the title suspends, compiled pipelines go to disk, the process ends.
            crate::modules::lifecycle::end_title("quit from the menu", Box::new(|| {}));
        }
        return;
    }
    let res = match row {
        ControlRow::Quit => return,
        ControlRow::Enabled => {
            let on = idx != 0;
            mnk::update(|b| b.enabled = on).map(|p| format!("Mouse & keyboard -> {} ({})", if on { "on" } else { "off" }, p.file_name().unwrap_or_default().to_string_lossy()))
        }
        ControlRow::Sensitivity => {
            let sens = SENS_STEPS[idx.min(SENS_STEPS.len() - 1)];
            mnk::update(|b| b.mouse_sensitivity = sens).map(|p| format!("Mouse sensitivity -> {sens:.4} ({})", p.file_name().unwrap_or_default().to_string_lossy()))
        }
        ControlRow::InvertY => {
            let on = idx != 0;
            mnk::update(|b| b.invert_y = on).map(|p| format!("Invert mouse Y -> {} ({})", if on { "on" } else { "off" }, p.file_name().unwrap_or_default().to_string_lossy()))
        }
        ControlRow::VehicleAutoCenter => {
            let mode = mnk::AutoCenterMode::from_index(idx);
            crate::mousehook::set_vehicle_auto_center_mode(mode);
            mnk::update(|b| b.vehicle_auto_center = mode).map(|p| {
                format!(
                    "Vehicle auto-center -> {} ({})",
                    mode.display_label(),
                    p.file_name().unwrap_or_default().to_string_lossy()
                )
            })
        }
        ControlRow::MenuMouse => {
            let on = idx != 0;
            mnk::update(|b| b.menu_mouse = on).map(|p| format!("Menu & map mouse -> {} ({})", if on { "on" } else { "off" }, p.file_name().unwrap_or_default().to_string_lossy()))
        }
        ControlRow::Prompts => {
            let mode = mnk::PromptMode::from_index(idx);
            mnk::update(|b| b.prompts = mode).map(|p| {
                format!(
                    "Button prompts -> {} (next start; {})",
                    mode.as_str(),
                    p.file_name().unwrap_or_default().to_string_lossy()
                )
            })
        }
        ControlRow::ResetDefaults => match idx {
            1 => match mnk::reset_defaults() {
                Ok(p) => {
                    crate::mousehook::sync_vehicle_auto_center_from_env();
                    Ok(format!(
                        "Reset all controls to Standard PC defaults ({}).",
                        p.file_name().unwrap_or_default().to_string_lossy()
                    ))
                }
                Err(e) => Err(e),
            },
            2 => match mnk::reset_standard_fps() {
                Ok(p) => {
                    crate::mousehook::sync_vehicle_auto_center_from_env();
                    Ok(format!(
                        "Applied Standard FPS preset (LS=Shift, A=Ctrl,Enter; {}).",
                        p.file_name().unwrap_or_default().to_string_lossy()
                    ))
                }
                Err(e) => Err(e),
            },
            _ => return,
        },
        ControlRow::Bind(_) => return,
    };
    match res {
        Ok(msg) => {
            println!("mnk            menu: {msg}");
            s.menu.note = Some(msg);
        }
        Err(e) => {
            s.menu.note = Some(format!("Applied live, but failed to save bindings.ini ({e})."));
        }
    }
}

fn act_on_controls(s: &mut State, act: u32) {
    let rows = control_rows();
    let at = s.menu.cursor[TAB_CONTROLS].min(rows.len().saturating_sub(1));
    let Some(&cur) = rows.get(at) else { return };
    s.menu.note = None;

    if let Some(e) = s.menu.edit {
        let n = control_choice_count(cur);
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            apply_control_edit(s, cur, e);
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }

    if act & UP != 0 {
        s.menu.cursor[TAB_CONTROLS] = (at + rows.len() - 1) % rows.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[TAB_CONTROLS] = (at + 1) % rows.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (TAB_CONTROLS + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (TAB_CONTROLS + 1) % PAGE_COUNT;
    } else if act & CONFIRM != 0 {
        match cur {
            ControlRow::Bind(control_idx) => {
                mnk::set_capturing_rebind(true);
                let _ = mnk::take_rebind_mouse_vk();
                s.menu.rebind = Some(Rebind {
                    control_idx,
                    wait_release: true,
                });
                s.menu.note = Some(
                    "Press any key, mouse button, or scroll wheel (Esc cancels, Del clears)."
                        .to_owned(),
                );
            }
            _ => {
                s.menu.edit = Some(control_current_edit_idx(cur));
            }
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    keep_cursor_in_view(s);
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn change(s: &mut State, o: usize, to: Pick) {
    // Never changed while the title runs, nor written to the file from here: the
    // launcher writes these at every start (`super::launch_only`).
    if super::launch_only(s.opts[o].def) {
        s.menu.note = Some(foolery_core::i18n::text("menu.note.launch_only").to_owned());
        tracing::info!(
            key = s.opts[o].def.key,
            "settings: menu change refused, the upscaler, its quality preset and the FSR version are set in the launcher before launch"
        );
        return;
    }
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now {
                "at once, by the layer"
            } else {
                "at the title's frame reset, which the layer asks for"
            }
            .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now {
                "at once"
            } else {
                "at once, by the title's frame reset"
            }
            .to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
    if let Some(note) = antilag_fg_note(s, def.key) {
        s.menu.note = Some(note);
    }
}

/// After a change of low latency or frame generation on an AMD card: when
/// Anti-Lag 2 (`reflex` on or boost) and FSR or DLSS frame generation are now
/// both on, the note says what the pair costs. Frame generation keeps a frame
/// in flight, the submitting thread then puts its memory sweep off, and with
/// Anti-Lag 2 holding each frame on top the logs showed cleanup slowed to one
/// pass in about 30 s and FPS lock-ups. XeSS frame generation brings its own
/// latency library (XeLL), for which Anti-Lag 2 pauses: no note.
fn antilag_fg_note(s: &State, key: &str) -> Option<String> {
    if !matches!(key, "reflex" | "frame_generation" | "frame_generator") || !foolery_gpu::host_is_amd() {
        return None;
    }
    let chosen = |k: &str| -> Option<&'static str> {
        let opt = s.opts.iter().find(|o| o.def.key == k)?;
        opt.wanted.map(|i| opt.def.choices[i].text)
    };
    let low_latency = matches!(chosen("reflex"), Some("on" | "boost"));
    let generating = !matches!(chosen("frame_generation"), None | Some("off"));
    let xess = chosen("frame_generator") == Some("xess");
    (low_latency && generating && !xess).then(|| foolery_core::i18n::text("menu.note.antilag_fg").to_owned())
}

/// Words / characters of `text` in lines of at most `width` display columns.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut col = 0usize;
    let mut is_first_word = true;
    for word in text.split_whitespace() {
        let word_w = foolery_core::i18n::display_width(word);
        let need_space = usize::from(!is_first_word && col > 0);
        if col > 0 && col + need_space + word_w <= width {
            let line = lines.last_mut().expect("one line at least");
            if need_space > 0 {
                line.push(' ');
                col += 1;
            }
            line.push_str(word);
            col += word_w;
        } else if word_w <= width {
            if col > 0 {
                lines.push(String::new());
            }
            let line = lines.last_mut().expect("one line at least");
            line.push_str(word);
            col = word_w;
        } else {
            // Long CJK run or unspaced token: break on char boundaries by display width.
            if col > 0 && need_space > 0 {
                let first_cw = word.chars().next().map_or(1, foolery_core::i18n::char_width);
                if col + 1 + first_cw <= width {
                    lines.last_mut().expect("one line at least").push(' ');
                    col += 1;
                } else {
                    lines.push(String::new());
                    col = 0;
                }
            }
            for ch in word.chars() {
                let cw = foolery_core::i18n::char_width(ch);
                if col > 0 && col + cw > width {
                    lines.push(String::new());
                    col = 0;
                }
                lines.last_mut().expect("one line at least").push(ch);
                col += cw;
            }
        }
        is_first_word = false;
    }
    lines
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span {
        column,
        text: text.into(),
        tone,
    }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn rule() -> Row {
    row(Band::Rule, Vec::new())
}

/// The "when" column of option `opt`: "launcher" for an option set before
/// launch only (`super::launch_only`), else when a change takes effect.
fn when_column(opt: &super::Opt, live: bool) -> (&'static str, Tone) {
    if super::launch_only(opt.def) {
        (foolery_core::i18n::text("menu.when.launcher"), Tone::Fixed)
    } else {
        when_text(opt.when(live))
    }
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => (foolery_core::i18n::text("menu.when.now"), Tone::Now),
        When::Reset => (foolery_core::i18n::text("menu.when.reset"), Tone::Now),
        When::Start(_) => (foolery_core::i18n::text("menu.when.start"), Tone::Later),
    }
}

fn setting_label(def: &foolery_game::settings::Setting) -> &str {
    let key = format!("setting.{}.label", def.key);
    foolery_core::i18n::lookup(&key).unwrap_or(def.label)
}

fn setting_about(def: &foolery_game::settings::Setting) -> &str {
    let key = format!("setting.{}.about", def.key);
    foolery_core::i18n::lookup(&key).unwrap_or(def.about)
}

fn fit_cols(text: &str, max_cols: usize) -> String {
    if foolery_core::i18n::display_width(text) <= max_cols {
        return text.to_owned();
    }
    let budget = max_cols.saturating_sub(2);
    let mut out = String::new();
    let mut w = 0usize;
    for ch in text.chars() {
        let cw = foolery_core::i18n::char_width(ch);
        if w + cw > budget {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push_str("..");
    out
}

fn launcher_sidebar(page: usize) -> Sidebar {
    let cheat_line = if kerosene_installed() {
        ("KEROSENE [ONLINE]".to_owned(), Tone::Now)
    } else {
        ("KEROSENE [OFF]".to_owned(), Tone::Later)
    };
    Sidebar {
        width_cols: 22,
        active: page,
        items: vec![
            "01 // CHEAT MENU".to_owned(),
            "02 // DISPLAY & TEX".to_owned(),
            "03 // PERF & RAM".to_owned(),
            "04 // KEYBINDS".to_owned(),
        ],
        footer: vec![
            ("CHEAT ENGINE".to_owned(), Tone::Dim),
            cheat_line,
            ("ACTIVE ENGINE".to_owned(), Tone::Dim),
            ("Thanos Larp.exe".to_owned(), Tone::Now),
        ],
    }
}

fn title_row(_page: usize) -> Row {
    // Column 2 leaves space for the glowing cyan diamond emblem drawn by overlay.rs.
    let title = vec![
        span(2, "THANOS LARP", Tone::Heading),
        span(17, "[TACTICAL RUNTIME // IN-GAME HUB]", Tone::Text),
        span(74, "F3 HUB | F5 CHEAT", Tone::Dim),
    ];
    row(Band::Title, title)
}

fn cheat_row_info(item: CheatRow) -> (&'static str, String, &'static str, &'static str) {
    match item {
        CheatRow::OpenCheatMenu => (
            "Open Cheat Menu",
            if kerosene_installed() { "Launch (F5)".to_owned() } else { "Disabled".to_owned() },
            "action",
            "Opens the Thanos Larp Cheat Menu directly in-game. Press F5 anytime to jump straight to it.",
        ),
        CheatRow::CheatStatus => (
            "Cheat Engine Status",
            if kerosene_installed() { "ONLINE".to_owned() } else { "OFF".to_owned() },
            "status",
            "Loaded via bin\\xinput1_4.dll -> mods\\ViceHook.dll -> mods\\Kerosene.asi.",
        ),
        CheatRow::ActiveTheme => (
            "Visual Design",
            "Thanos Larp Cyan".to_owned(),
            "theme",
            "World Trigger tactical dark-void & electric-cyan theme unified across F3, F5, and F9 overlays.",
        ),
        CheatRow::PerfOverlay => (
            "Performance Panel (F9)",
            "Toggle".to_owned(),
            "now",
            "Show or hide the live FPS, frametime graph, RAM, and VRAM telemetry panel.",
        ),
        CheatRow::FirstPerson => (
            "First-Person View (F7)",
            if crate::firstperson::on() { "on".to_owned() } else { "off".to_owned() },
            "now",
            "Switch between third-person and first-person camera immediately.",
        ),
        CheatRow::Quit => (
            "Quit to Desktop",
            "Exit Game".to_owned(),
            "action",
            "Suspends the title cleanly, flushes compiled pipelines to cache, and exits.",
        ),
    }
}

fn show_cheat(s: &State) {
    let at = s.menu.cursor[TAB_CHEAT].min(CHEAT_ROWS.len().saturating_sub(1));
    let top = s.menu.top[TAB_CHEAT];
    let mut rows = Vec::new();
    rows.push(title_row(TAB_CHEAT));
    let count_str = format!("{}/{}", at + 1, CHEAT_ROWS.len());
    rows.push(row(
        Band::Section,
        vec![
            span(0, "01 // CHEAT MENU", Tone::Heading),
            span(COLUMNS.saturating_sub(count_str.len() as u16 + 1), count_str, Tone::Dim),
        ],
    ));
    rows.push(rule());

    for slot in 0..VISIBLE {
        let Some(&item) = CHEAT_ROWS.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        let (label, value, tag, _) = cheat_row_info(item);
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let val_tone = if item == CheatRow::CheatStatus && !kerosene_installed() {
            Tone::Later
        } else {
            Tone::Value
        };
        let tag_tone = match tag {
            "action" | "now" | "status" => Tone::Now,
            _ => Tone::Dim,
        };
        let label_text = fit_cols(
            &if selected { format!("> {label}") } else { format!("  {label}") },
            (VALUE_AT - LABEL_AT - 2) as usize,
        );
        let value_text = fit_cols(&value, (WHEN_AT - VALUE_AT - 2) as usize);
        rows.push(row(
            if selected { Band::Selected } else { Band::Plain },
            vec![
                span(LABEL_AT, label_text, label_tone),
                span(VALUE_AT, value_text, val_tone),
                span(WHEN_AT, tag, tag_tone),
            ],
        ));
    }

    rows.push(rule());
    let selected_about = CHEAT_ROWS.get(at).map(|&item| cheat_row_info(item).3).unwrap_or("");
    let mut about = wrap(selected_about, (COLUMNS - 2) as usize);
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }

    let note = s
        .menu
        .note
        .clone()
        .unwrap_or_else(|| "Press Enter on Open Cheat Menu or press F5 to open the cheat menu.".to_owned());
    let mut effect = wrap(&note, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Now)]));
    }
    rows.push(row(Band::Plain, vec![span(1, "F3 / F10 Hub  |  F5 Direct Cheat Menu  |  F9 Perf Overlay", Tone::Later)]));
    rows.push(row(
        Band::Plain,
        vec![span(
            1,
            "Up/Down move  Left/Right module  Enter select  Esc close  F3 hide",
            Tone::Dim,
        )],
    ));
    overlay::show(Panel {
        columns: COLUMNS,
        sidebar: Some(launcher_sidebar(TAB_CHEAT)),
        rows,
    });
}

fn control_row_info(item: ControlRow) -> (&'static str, String, &'static str, &'static str) {
    let b = mnk::current();
    let on_off = |v: bool| if v { "on".to_owned() } else { "off".to_owned() };
    match item {
        ControlRow::Enabled => (
            "Mouse & keyboard",
            on_off(b.enabled),
            "now",
            "Enable native 1:1 mouse aiming, map/menu mouse, and custom keybindings (controllers still work).",
        ),
        ControlRow::Sensitivity => (
            "Mouse sensitivity",
            format!("{:.4}", b.mouse_sensitivity),
            "now",
            "Native 1:1 mouse aiming speed (also live-adjustable in-game with [ and ] keys).",
        ),
        ControlRow::InvertY => (
            "Invert mouse Y",
            on_off(b.invert_y),
            "now",
            "Invert vertical camera mouse movement.",
        ),
        ControlRow::VehicleAutoCenter => (
            "Vehicle auto-center",
            b.vehicle_auto_center.display_label().to_owned(),
            "now",
            "Auto-center driving camera: auto (after 1.5s idle, PC default), on (always), or off (F8 cycles).",
        ),
        ControlRow::MenuMouse => (
            "Menu & map mouse",
            on_off(b.menu_mouse),
            "now",
            "Enable mouse hover/click in pause & shop menus and drag/zoom on the map.",
        ),
        ControlRow::Prompts => (
            "Button prompts",
            b.prompts.as_str().to_owned(),
            "next start",
            "On-screen HUD/menu button icons: auto (dynamic), keyboard, playstation, or stock xbox.",
        ),
        ControlRow::Bind(i) => {
            let m = mnk::CONTROLS[i];
            (m.label, mnk::format_binding(m.key), "rebind", m.about)
        }
        ControlRow::Quit => (
            "Quit to desktop",
            "choose...".to_owned(),
            "action",
            "Ends the game cleanly (as closing the window does): pick 'quit now' and confirm.",
        ),
        ControlRow::ResetDefaults => (
            "Reset / Preset",
            "choose...".to_owned(),
            "action",
            "Reset to Standard PC defaults or apply the Standard FPS preset (LS=Shift, A=Ctrl).",
        ),
    }
}

fn show_controls(s: &State) {
    let list = control_rows();
    let at = s.menu.cursor[TAB_CONTROLS].min(list.len().saturating_sub(1));
    let top = s.menu.top[TAB_CONTROLS];
    let mut rows = Vec::new();
    rows.push(title_row(TAB_CONTROLS));
    let count_str = format!("{}/{}", at + 1, list.len());
    rows.push(row(
        Band::Section,
        vec![
            span(0, "04 // KEYBINDS", Tone::Heading),
            span(COLUMNS.saturating_sub(count_str.len() as u16 + 1), count_str, Tone::Dim),
        ],
    ));
    rows.push(rule());

    for slot in 0..VISIBLE {
        let Some(&item) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        let (label, value, tag, _) = control_row_info(item);
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let label_text = fit_cols(
            &if selected { format!("> {label}") } else { format!("  {label}") },
            (VALUE_AT - LABEL_AT - 2) as usize,
        );
        let mut spans = vec![span(LABEL_AT, label_text, label_tone)];
        let tag_tone = if tag == "next start" {
            Tone::Later
        } else {
            Tone::Now
        };
        let max_val = (WHEN_AT - VALUE_AT - 2) as usize;
        if selected && s.menu.rebind.is_some() {
            spans.push(span(VALUE_AT, fit_cols("[ Press key / mouse... ]", max_val), Tone::Later));
            spans.push(span(WHEN_AT, "listening", Tone::Later));
        } else if selected && let Some(e) = s.menu.edit {
            spans.push(span(
                VALUE_AT,
                fit_cols(&format!("< {} >", control_edit_choice_text(item, e)), max_val),
                Tone::Value,
            ));
            spans.push(span(WHEN_AT, tag, tag_tone));
        } else {
            spans.push(span(VALUE_AT, fit_cols(&value, max_val), Tone::Value));
            spans.push(span(WHEN_AT, tag, tag_tone));
        }
        rows.push(row(
            if selected { Band::Selected } else { Band::Plain },
            spans,
        ));
    }

    rows.push(rule());
    let selected_about = list.get(at).map(|&item| control_row_info(item).3).unwrap_or("");
    let mut about = wrap(selected_about, (COLUMNS - 2) as usize);
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }

    let effect_text = if s.menu.rebind.is_some() {
        "Press any keyboard key, mouse button (Mouse1-Mouse5), or scroll wheel. Esc cancels; Delete clears.".to_owned()
    } else if let Some(ControlRow::Bind(i)) = list.get(at).copied() {
        format!(
            "Default: {}. Takes effect immediately and saves to bindings.ini.",
            mnk::CONTROLS[i].default_text
        )
    } else {
        "Takes effect immediately and saves to bindings.ini. Hotkeys: F8 auto-center, F11 lock, [/] sens.".to_owned()
    };
    let mut effect = wrap(&effect_text, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(
            Band::Plain,
            vec![span(
                1,
                line,
                if s.menu.rebind.is_some() {
                    Tone::Later
                } else {
                    Tone::Now
                },
            )],
        ));
    }

    let max_status = (COLUMNS - 2) as usize;
    let mut status = s
        .menu
        .note
        .clone()
        .unwrap_or_else(|| format!("File: {}", mnk::bindings_path().display()));
    if status.len() > max_status {
        let keep = max_status.saturating_sub(3);
        let tail: String = status
            .chars()
            .rev()
            .take(keep)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        status = format!("...{tail}");
    }
    rows.push(row(Band::Plain, vec![span(1, status, Tone::Later)]));
    let hints = if s.menu.rebind.is_some() {
        "Press new key / mouse button / wheel   Esc cancel   Delete clear"
    } else if s.menu.edit.is_some() {
        "Left/Right choose   A/Enter set   B/Esc cancel"
    } else {
        "Up/Down move  Left/Right module  Enter edit/rebind  Esc close  F3 hide"
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    overlay::show(Panel {
        columns: COLUMNS,
        sidebar: Some(launcher_sidebar(TAB_CONTROLS)),
        rows,
    });
}

/// The panel for the menu as it stands, shown from the next present.
fn show(s: &State) {
    let page = s.menu.page;
    if page == TAB_CHEAT {
        show_cheat(s);
        return;
    }
    if page == TAB_CONTROLS {
        show_controls(s);
        return;
    }
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let mut rows = Vec::new();
    rows.push(title_row(page));
    let about_page = if page == TAB_DISPLAY {
        "02 // DISPLAY & TEX"
    } else {
        "03 // PERF & RAM"
    };
    let count_str = format!("{}/{}", at + 1, list.len());
    rows.push(row(
        Band::Section,
        vec![
            span(0, about_page, Tone::Heading),
            span(COLUMNS.saturating_sub(count_str.len() as u16 + 1), count_str, Tone::Dim),
        ],
    ));
    rows.push(rule());
    // The window's standing note: the upscaler, its quality preset and the
    // FSR version are set in the launcher before launch (`super::launch_only`).
    for line in wrap(foolery_core::i18n::text("menu.note.upscaler_lock"), (COLUMNS - 2) as usize)
        .into_iter()
        .take(2)
    {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Fixed)]));
    }
    let max_val = (WHEN_AT - VALUE_AT - 2) as usize;
    for slot in 0..VISIBLE {
        let Some(&o) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let opt = &s.opts[o];
        let selected = top + slot == at;
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let raw_label = setting_label(opt.def);
        let label_text = fit_cols(
            &if selected { format!("> {raw_label}") } else { format!("  {raw_label}") },
            (VALUE_AT - LABEL_AT - 2) as usize,
        );
        let mut spans = vec![span(LABEL_AT, label_text, label_tone)];
        match (&opt.env, s.menu.edit.filter(|_| selected)) {
            (Some((text, _)), _) => {
                spans.push(span(VALUE_AT, fit_cols(text, max_val), Tone::Fixed));
                spans.push(span(WHEN_AT, foolery_core::i18n::text("menu.when.env"), Tone::Fixed));
            }
            (None, Some(e)) => {
                spans.push(span(
                    VALUE_AT,
                    fit_cols(&format!("< {} >", opt.display_text(pick(e))), max_val),
                    Tone::Value,
                ));
                let (w, t) = when_column(opt, s.live);
                spans.push(span(WHEN_AT, w, t));
            }
            (None, None) => {
                spans.push(span(VALUE_AT, fit_cols(&opt.display_text(opt.wanted), max_val), Tone::Value));
                let (w, t) = when_column(opt, s.live);
                spans.push(span(WHEN_AT, w, t));
            }
        }
        rows.push(row(
            if selected {
                Band::Selected
            } else {
                Band::Plain
            },
            spans,
        ));
    }
    rows.push(rule());
    let selected = list.get(at).map(|&o| &s.opts[o]);
    let mut about = selected.map_or_else(Vec::new, |o| wrap(setting_about(o.def), (COLUMNS - 2) as usize));
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }
    let (effect, effect_tone, state_line) = match selected {
        Some(o) => match (&o.env, o.def.env) {
            (Some((text, _)), Some(var)) => {
                let branded = var.replace("FOOLERY_", "THANOS_");
                (
                    foolery_core::i18n::format("menu.effect.env", &[&branded, text]),
                    Tone::Fixed,
                    String::new(),
                )
            }
            _ if super::launch_only(o.def) => (
                foolery_core::i18n::text("menu.effect.launch_only").to_owned(),
                Tone::Fixed,
                foolery_core::i18n::format("menu.status.this_run", &[&o.display_text(o.running)]),
            ),
            _ => {
                let when = o.when(s.live);
                let tone = if matches!(when, When::Now | When::Reset) {
                    Tone::Now
                } else {
                    Tone::Later
                };
                let running = if o.wanted != o.running && !matches!(when, When::Now | When::Reset) {
                    foolery_core::i18n::format("menu.status.this_run", &[&o.display_text(o.running)])
                } else {
                    super::ours_status(o.def.target)
                };
                (file::when_localized(when), tone, running)
            }
        },
        None => (String::new(), Tone::Dim, String::new()),
    };
    let mut effect = wrap(&effect, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, effect_tone)]));
    }
    let line = s.menu.note.clone().unwrap_or(state_line);
    rows.push(row(Band::Plain, vec![span(1, line, Tone::Later)]));
    if s.manager.is_none() && selected.is_some_and(|o| o.def.target.in_block()) {
        let last = rows.len() - 1;
        rows[last] = row(
            Band::Plain,
            vec![span(
                1,
                foolery_core::i18n::text("menu.status.no_hooks"),
                Tone::Fixed,
            )],
        );
    }
    let hints = if s.menu.edit.is_some() {
        foolery_core::i18n::text("menu.hints.edit")
    } else {
        "Up/Down move  Left/Right module  Enter change  Esc close  F3 hide"
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    overlay::show(Panel {
        columns: COLUMNS,
        sidebar: Some(launcher_sidebar(page)),
        rows,
    });
}
