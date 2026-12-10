//! The layer's settings for the title (`foolery_game::settings`): the
//! settings file beside the saves, the values it gives put into the
//! title's settings blocks at the title's own points, and the menu over
//! the game that changes them (F10, [`input`]).
//!
//! How a value reaches the title: at the entry of every
//! `frame_settings_mgr_apply` ([`applying`]), the block the title is about
//! to make current gets every value of ours, so the boot apply has them
//! before anything reads them. What this run puts in is fixed at the start
//! for an option that takes effect at the next start. An option that takes
//! effect while the title runs is changed the way the title's menu pages
//! change a setting: at the entry of the condition of the settings
//! manager's update ([`asking`]), which the title asks every frame, a copy
//! of the current block with the new value goes to the manager's set. The set keeps it as
//! pending, which the update then commits through the apply, or, for a
//! field of the title's restart list, as restart-pending with a frame
//! reset asked for, which the render thread commits at its next frame
//! boundary before it makes the renderer's resources again
//! (`foolery_game::settings::When::Reset`).

mod file;
mod menu;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use foolery_game::hooks::SettingsManager;
use foolery_game::settings::{BLOCK_SIZE, Kind, SETTINGS, Setting, Target, When, size, size_of};

pub use menu::{
    BACK, CONFIRM, DOWN, FIRST_PERSON, LEFT, NEXT_PAGE, PREV_PAGE, RIGHT, TOGGLE, UP, ask_quit, reset_test_thread, input, input_with_keys,
    is_open, reset_frame,
};

/// An option's value: one of its choices, or `None`, the title's own (the
/// layer's, for one of the layer's options).
type Pick = Option<usize>;

/// Why an option of [`launch_only`] takes effect at the next start only.
pub(crate) const LAUNCH_ONLY_WHY: &str =
    "set in the launcher before launch: changing it in-game makes the upscaler's context and its render targets again";

/// The upscaler, its quality preset (native, quality, balanced, ...) and the
/// FSR version: set before launch only (the launcher writes them to the
/// settings file at every start), never changed by the F10 menu while the
/// title runs. The title's own render scale (`scaling_mode`) and frame
/// generation stay live.
///
/// A switch of these while the title runs makes the upscaler's context and
/// every target sized from its render size again: in one run's log each
/// switch stalled the title 2.4 to 2.7 s, left windows of title memory over
/// buffers the GPU owns (`foolery_gpu::regions` errors), and the first switch
/// to a new preset kept about 1.2 GB for the rest of the run (its pipelines
/// stay resident, `pipeline::make` world-load retention).
pub(crate) fn launch_only(def: &Setting) -> bool {
    matches!(def.key, "upscaler" | "upscaler_mode" | "fsr_version")
}

struct Opt {
    def: &'static Setting,
    /// The file's value.
    wanted: Pick,
    /// What this run puts into the title: the file's value at the start for
    /// an option that takes effect at the next start, the last one given to
    /// the title for one that takes effect at once.
    running: Pick,
    /// A change of an option that takes effect at once, waiting for the
    /// manager's next update.
    queued: Option<Pick>,
    /// The title's own value as its blocks carry it where ours is not in
    /// them (read at its first apply for every option).
    title: Option<f64>,
    /// The environment's value, when a variable fixes the option: its text
    /// and the number.
    env: Option<(String, f64)>,
}

impl Opt {
    /// The number this run writes, if any.
    fn written(&self) -> Option<f64> {
        self.env
            .as_ref()
            .map(|e| e.1)
            .or_else(|| self.running.map(|i| self.def.choices[i].value))
    }

    /// When a change takes effect in this run. One of the layer's own
    /// options does not go through the title's settings manager.
    fn when(&self, live: bool) -> When {
        if launch_only(self.def) {
            return When::Start(LAUNCH_ONLY_WHY);
        }
        match self.def.when {
            When::Now | When::Reset if !live && self.def.target.in_block() => {
                When::Start("no hook of the condition of the settings manager's update")
            }
            When::Reset if matches!(self.def.target, Target::Upscaler | Target::UpscalerScale) && !foolery_gpu::dlss::live() => {
                When::Start("neither DLSS nor FSR is there, or no hook of the title's frame reset")
            }
            w => w,
        }
    }

    fn text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None if let Some(ours) = self.def.target.layer_default() => format!("default ({ours})"),
            None => match self.title {
                Some(v) => format!("title ({})", self.number(v)),
                None => "title".to_owned(),
            },
        }
    }

    /// Display text for the F10 overlay menu (localised, unlike [`Self::text`]).
    fn display_text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => display_choice(self.def.target, self.def.choices[i].text),
            None if let Some(ours) = self.def.target.layer_default() => {
                let default_word = foolery_core::i18n::text("menu.value.default");
                let ours_label = match self.def.target {
                    Target::Upscaler | Target::FrameGenerator => {
                        foolery_core::i18n::text("menu.default.dlss_or_fsr").to_owned()
                    }
                    _ => display_choice(self.def.target, ours),
                };
                format!("{default_word} ({ours_label})")
            }
            None => {
                let title_word = foolery_core::i18n::text("menu.value.title");
                match self.title {
                    Some(v) => format!("{title_word} ({})", self.number(v)),
                    None => title_word.to_owned(),
                }
            }
        }
    }

    /// A number as its choice's text if one has it.
    fn number(&self, v: f64) -> String {
        if let Some(c) = self.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
            return c.text.to_owned();
        }
        if let Target::OutputSize { .. } = self.def.target {
            let (w, h) = size_of(v);
            return format!("{w}x{h}");
        }
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

struct State {
    path: PathBuf,
    file: file::File,
    opts: Vec<Opt>,
    menu: menu::Menu,
    /// The title's settings manager as the hooks found it, and whether its
    /// update is hooked (changes at once).
    manager: Option<&'static SettingsManager>,
    live: bool,
    /// The title's first apply was seen.
    applied: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// A change waits for the manager's update: the one thing the update's
/// hook reads while none does.
static QUEUED: AtomicBool = AtomicBool::new(false);
/// Whether the F10 settings menu overlay is currently open.
static MENU_OPEN: AtomicBool = AtomicBool::new(false);

/// Whether the F10 settings menu overlay is open.
pub fn menu_open() -> bool {
    MENU_OPEN.load(Ordering::Relaxed)
}

pub(super) fn set_menu_open(open: bool) {
    MENU_OPEN.store(open, Ordering::Relaxed);
}

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The choice of `s` whose text is `value` (any case) or whose number it
/// is; `Some(None)` for `default`, `None` if it is neither.
fn parse(s: &Setting, value: &str) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    if let Some(i) = s
        .choices
        .iter()
        .position(|c| c.text.eq_ignore_ascii_case(value))
    {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices
        .iter()
        .position(|c| (c.value - n).abs() < 1e-4)
        .map(Some)
}

/// `FOOLERY_EFFECTS_PRESET`: GPU-heavy effects lowered for this run without overwriting
/// `settings.ini` (`balanced` keeps look close; `performance` takes cheapest values).
const EFFECTS_BALANCED: &[(&str, &str)] = &[
    ("ssro_sample_count", "2"),
    ("pom_quality", "medium"),
    ("tree_tessellation_enabled", "off"),
    ("water_tessellation_quality", "medium"),
    ("volumetrics_raymarch_resolution_unclamped", "off"),
    ("alpha_transmission", "medium"),
    ("shadow_particle_shadows", "off"),
    ("shadow_grass_shadows", "low"),
    ("shadow_soft_shadows", "medium"),
];
const EFFECTS_PERFORMANCE: &[(&str, &str)] = &[
    ("ssro_sample_count", "1"),
    ("pom_quality", "low"),
    ("tree_tessellation_enabled", "off"),
    ("water_tessellation_quality", "low"),
    ("volumetrics_raymarch_resolution_unclamped", "off"),
    ("alpha_transmission", "low"),
    ("shadow_particle_shadows", "off"),
    ("shadow_grass_shadows", "low"),
    ("shadow_soft_shadows", "low"),
];

/// `FOOLERY_LIGHTING_PRESET`: real-time ray-traced lighting reductions (file values win).
const LIGHTING_REDUCED: &[(&str, &str)] = &[
    ("rt_dynamic_shadows", "off"),
    ("rt_local_shadows", "low"),
    ("rt_lod_light_shadows", "off"),
    ("global_illumination_quality", "medium"),
];
const LIGHTING_MINIMAL: &[(&str, &str)] = &[
    ("rt_dynamic_shadows", "off"),
    ("rt_local_shadows", "low"),
    ("rt_lod_light_shadows", "off"),
    ("rt_directional_shadows", "low"),
    ("bvh_quality", "low"),
    ("global_illumination_quality", "low"),
];

/// `FOOLERY_DISTANT_PRESET`: trims sub-pixel & far LOD cost without hurting 1% lows.
const DISTANT_BALANCED: &[(&str, &str)] = &[
    ("small_cull_threshold", "0.5"),
    ("rt_lod_light_shadows", "off"),
    ("tex_lod_scale_lod", "0.5"),
    ("imposter_quality", "medium"),
];
const DISTANT_PERFORMANCE: &[(&str, &str)] = &[
    ("lod_scale", "0.75"),
    ("grass_lod", "0.5"),
    ("small_cull_threshold", "1"),
    ("rt_lod_light_shadows", "off"),
    ("tex_lod_scale_lod", "0.5"),
    ("tex_lod_scale_slod1", "1"),
    ("tex_lod_scale_slod2", "2"),
    ("tex_lod_scale_slod3", "4"),
    ("tex_lod_scale_slod4", "8"),
    ("imposter_quality", "low"),
];

fn preset_values(
    effects: Option<&str>,
    lighting: Option<&str>,
    distant: Option<&str>,
) -> Vec<(&'static str, &'static str)> {
    let effects: &[(&str, &str)] = match effects.map(str::trim) {
        Some(t) if t.eq_ignore_ascii_case("balanced") => EFFECTS_BALANCED,
        Some(t) if t.eq_ignore_ascii_case("performance") => EFFECTS_PERFORMANCE,
        _ => &[],
    };
    let lighting: &[(&str, &str)] = match lighting.map(str::trim) {
        Some(t) if t.eq_ignore_ascii_case("reduced") => LIGHTING_REDUCED,
        Some(t) if t.eq_ignore_ascii_case("minimal") => LIGHTING_MINIMAL,
        _ => &[],
    };
    let distant: &[(&str, &str)] = match distant.map(str::trim) {
        Some(t) if t.eq_ignore_ascii_case("balanced") => DISTANT_BALANCED,
        Some(t) if t.eq_ignore_ascii_case("performance") => DISTANT_PERFORMANCE,
        _ => &[],
    };
    effects.iter().chain(lighting).chain(distant).copied().collect()
}

/// Applies runtime presets to options left at default (`wanted` / `env` keep priority).
fn apply_presets(opts: &mut [Opt]) -> Vec<String> {
    let effects = std::env::var("FOOLERY_EFFECTS_PRESET").ok();
    let lighting = std::env::var("FOOLERY_LIGHTING_PRESET").ok();
    let distant = std::env::var("FOOLERY_DISTANT_PRESET").ok();
    let mut applied = Vec::new();
    let mut kept = Vec::new();
    for (key, value) in preset_values(effects.as_deref(), lighting.as_deref(), distant.as_deref()) {
        let Some(o) = opts.iter_mut().find(|o| o.def.key == key) else { continue };
        if o.wanted.is_some() || o.env.is_some() {
            kept.push(key);
            continue;
        }
        if let Some(Some(i)) = parse(o.def, value) {
            o.running = Some(i);
            applied.retain(|(k, _): &(&str, &str)| *k != key);
            applied.push((key, value));
        }
    }
    let mut lines = Vec::new();
    if !applied.is_empty() {
        lines.push(format!(
            "presets (effects={}, lighting={}, distant={}): {}",
            effects.as_deref().unwrap_or("off"),
            lighting.as_deref().unwrap_or("off"),
            distant.as_deref().unwrap_or("off"),
            applied.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")
        ));
    }
    if !kept.is_empty() {
        lines.push(format!("presets: settings.ini's own values kept for {}", kept.join(", ")));
    }
    lines
}

/// The environment's value for `s`, if a variable fixes it.
fn env(s: &Setting) -> Option<(String, f64)> {
    let var = s.env?;
    let text = std::env::var(var).ok()?;
    let value = match s.target {
        Target::UpscalerScale => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| (0.33..=1.0).contains(v)),
        Target::Field { .. } => text
            .trim()
            .parse::<u32>()
            .ok()
            // 0 only for the frame-rate cap (no cap).
            .filter(|&r| (1..=1000).contains(&r) || (r == 0 && var == "FOOLERY_FRAME_RATE"))
            .map(f64::from),
        // One of the option's own values, by its text, or its number; off
        // also leaves the title's upscaler unhooked
        // (`foolery_gpu::dlss::wanted`).
        Target::Upscaler | Target::FrameGenerator => match text.trim() {
            "0" if s.target == Target::Upscaler => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            "3" => Some(3.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        Target::FsrVersion | Target::FsrFgVersion => match text.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" => Some(0.0),
            "3" | "3.1" => Some(1.0),
            "4" | "4.0" => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        Target::Anisotropy => match text.trim().to_ascii_lowercase().trim_end_matches('x') {
            "16" => Some(16.0),
            "8" => Some(8.0),
            "4" => Some(4.0),
            "1" => Some(1.0),
            _ => None,
        },
        Target::Vignette | Target::DepthOfField | Target::EvenPacing | Target::CloseRecover | Target::WeatherFix => {
            match text.trim().to_ascii_lowercase().as_str() {
                "0" | "off" | "false" | "no" => Some(0.0),
                "1" | "on" | "true" | "yes" => Some(1.0),
                _ => None,
            }
        }
        Target::SwapBuffers => match text.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" => Some(0.0),
            "2" => Some(2.0),
            "3" => Some(3.0),
            _ => None,
        },
        // A strength from 0 to 1, or off.
        Target::Sharpening => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)),
        },
        Target::Borderless => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        Target::Exposure => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (-2.0..=2.0).contains(v)),
        },
        // One of the option's own values, by its text.
        Target::Reflex => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The same, or the variable's numbers: 0 none, 1 or 2 one picture
        // to each frame, 3 two, 4 three.
        Target::FrameGeneration => match text.trim() {
            "0" => Some(0.0),
            "1" | "2" => Some(1.0),
            "3" => Some(2.0),
            "4" => Some(3.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the title's sizes, by its text (`2560x1440`).
        Target::OutputSize { .. } => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The levels down, 0 to 2 (0 or 1 for a switch), or one of the
        // option's own values.
        Target::TextureDetail | Target::FirstPerson => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" if s.target == Target::TextureDetail => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        Target::Language => {
            let trimmed = text.trim();
            if trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("system") {
                Some(-1.0)
            } else {
                foolery_core::i18n::language_tag(trimmed)
                    .and_then(|tag| s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(tag)))
                    .map(|c| c.value)
            }
        }
    };
    match value {
        Some(v) => Some((text.trim().to_owned(), v)),
        None => {
            tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
            None
        }
    }
}

/// Gives the layer the value of one of its own options that takes effect
/// while the title runs (`None`: its default); nothing for the others.
fn ours(target: Target, value: Option<f64>) {
    use foolery_gpu::reflex::{self, Mode};
    match target {
        Target::Reflex => {
            reflex::set(match value {
                Some(0.0) => Mode::Off,
                Some(2.0) => Mode::Boost,
                _ => Mode::On,
            });
            foolery_gpu::antilag::set_wanted(match value {
                None => None,
                Some(0.0) => Some(false),
                Some(_) => Some(true),
            });
        }
        Target::FrameGeneration => {
            foolery_gpu::dlssfg::ask(value.unwrap_or(0.0) as u32);
        }
        Target::Upscaler => foolery_gpu::dlss::ask_upscaler(value.map(|v| v as u32)),
        Target::FsrVersion => foolery_gpu::fsr::set_version_override(match value {
            Some(0.0) => Some(1),
            Some(1.0) => Some(2),
            Some(2.0) => Some(3),
            _ => None,
        }),
        Target::UpscalerScale => foolery_gpu::dlss::ask_scale(value.unwrap_or(0.5)),
        Target::Sharpening => {
            let default_floor = std::env::var("FOOLERY_DEFAULT_SHARPEN")
                .ok()
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(0.30)
                .clamp(0.0, 1.0);
            foolery_gpu::sharpen::ask(value.unwrap_or(default_floor));
        }
        Target::Exposure => foolery_gpu::planes::ask_exposure(value.unwrap_or(0.0)),
        Target::Borderless => foolery_gpu::ask_borderless(value.map(|v| v >= 0.5)),
        Target::FrameGenerator => foolery_gpu::dlssfg::ask_generator(value.map(|v| v as u32)),
        Target::FsrFgVersion => foolery_gpu::set_fg_version(match value {
            Some(0.0) => Some(1),
            Some(1.0) => Some(2),
            Some(2.0) => Some(3),
            _ => None,
        }),
        Target::Anisotropy => foolery_gpu::set_min_anisotropy(value.map(|v| v as u32)),
        Target::Vignette | Target::DepthOfField => {}
        Target::EvenPacing => foolery_gpu::set_even_pacing(value.map(|v| v >= 0.5)),
        Target::SwapBuffers => foolery_gpu::set_swap_buffers(match value {
            Some(v) if v >= 2.0 => Some(v as u32),
            _ => None,
        }),
        Target::CloseRecover => foolery_gpu::set_close_recover(value.map(|v| v >= 0.5)),
        Target::TextureDetail => foolery_gpu::cardmem::ask_texture_drop(value.unwrap_or(0.0) as u32),
        Target::FirstPerson => crate::firstperson::set(value == Some(1.0)),
        Target::WeatherFix => crate::weather::set(value.map(|v| v >= 0.5)),
        Target::Language => {
            const LANG_TAGS: [&str; 7] = ["en", "de", "fr", "pl", "tr", "zh-CN", "zh-TW"];
            let tag = match value {
                Some(v) if v >= 0.0 => LANG_TAGS.get(v as usize).copied(),
                _ => None,
            };
            foolery_core::i18n::set_language(tag);
        }
        Target::Field { .. } | Target::OutputSize { .. } => {}
    }
}

fn display_choice(target: Target, text: &str) -> String {
    if target == Target::Language {
        return foolery_core::i18n::language_name(text).unwrap_or(text).to_owned();
    }
    let key = match text {
        "off" => Some("menu.choice.off"),
        "on" => Some("menu.choice.on"),
        "low" => Some("menu.choice.low"),
        "medium" => Some("menu.choice.medium"),
        "high" => Some("menu.choice.high"),
        "ultra" => Some("menu.choice.ultra"),
        "quality" => Some("menu.choice.quality"),
        "balanced" => Some("menu.choice.balanced"),
        "performance" => Some("menu.choice.performance"),
        "ultra performance" => Some("menu.choice.ultra_performance"),
        "boost" => Some("menu.choice.boost"),
        "full" => Some("menu.choice.full"),
        "1 level down" => Some("menu.choice.1_level_down"),
        "2 levels down" => Some("menu.choice.2_levels_down"),
        "auto" => Some("menu.choice.auto"),
        _ => None,
    };
    key.map_or_else(|| text.to_owned(), |k| foolery_core::i18n::text(k).to_owned())
}

/// How one of the layer's own options stands, where it can say: a line
/// for the menu, empty with nothing to say.
fn ours_status(target: Target) -> String {
    match target {
        Target::Reflex => {
            if foolery_gpu::host_is_amd() {
                foolery_gpu::antilag::status_text()
            } else {
                foolery_gpu::reflex::status()
            }
        }
        Target::FrameGeneration => foolery_gpu::dlssfg::status(),
        Target::Upscaler | Target::UpscalerScale => foolery_gpu::dlss::status(),
        Target::FsrVersion => foolery_gpu::fsr::version()
            .map_or_else(String::new, |v| format!("Active FSR upscaler: {v}")),
        Target::Sharpening => foolery_gpu::sharpen::status(),
        Target::Exposure => foolery_gpu::planes::exposure_status(),
        Target::Borderless => foolery_gpu::borderless_status(),
        Target::FrameGenerator => foolery_gpu::dlssfg::status(),
        Target::FsrFgVersion => {
            let v = foolery_gpu::dlssfg::fsr_version();
            if v == "?" { String::new() } else { format!("Active FSR FG: {v}") }
        }
        Target::TextureDetail => foolery_gpu::cardmem::texture_drop_status(),
        Target::WeatherFix => crate::weather::status(),
        Target::Language
        | Target::FirstPerson
        | Target::Anisotropy
        | Target::Vignette
        | Target::DepthOfField
        | Target::EvenPacing
        | Target::SwapBuffers
        | Target::CloseRecover
        | Target::Field { .. }
        | Target::OutputSize { .. } => String::new(),
    }
}

/// Writes the file's text, through a new file put in its place.
fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// Reads the settings file at `path`, writing it with its defaults first
/// if there is none, and says in the log what it changes. Call before the
/// title runs.
/// Returns the explicitly requested output resolution `(width, height)` from
/// `FOOLERY_RESOLUTION` or `settings.ini`, or `None` when left at default.
pub fn requested_resolution() -> Option<(u32, u32)> {
    let guard = state();
    let s = guard.as_ref()?;
    for o in &s.opts {
        if matches!(o.def.target, Target::OutputSize { .. }) {
            let val = o
                .env
                .as_ref()
                .map(|(_, v)| *v)
                .or_else(|| o.running.map(|i| o.def.choices[i].value));
            if let Some(v) = val {
                return Some(size_of(v));
            }
        }
    }
    None
}

pub fn load(path: PathBuf) {
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => {
            if let Some(synced) = file::sync_comments_preserving_values(&text) {
                match save(&path, &synced) {
                    Ok(()) => tracing::info!("settings: {} refreshed with latest options/comments", path.display()),
                    Err(e) => tracing::warn!("settings: {} comment refresh failed ({e})", path.display()),
                }
                synced
            } else {
                text
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => println!(
                    "settings       {} written with its defaults",
                    path.display()
                ),
                Err(e) => tracing::warn!(
                    "settings: {} not written ({e}), the defaults are used",
                    path.display()
                ),
            }
            text
        }
        Err(e) => {
            tracing::warn!(
                "settings: {} not read ({e}), the defaults are used",
                path.display()
            );
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = SETTINGS
        .iter()
        .map(|def| Opt {
            def,
            wanted: None,
            running: None,
            queued: None,
            title: None,
            env: env(def),
        })
        .collect();
    for line in file.strays() {
        tracing::warn!(
            "settings: {} line {line}: not a `key = value` line, ignored",
            path.display()
        );
    }
    for e in file.entries() {
        let Some(o) = opts.iter_mut().find(|o| o.def.key == e.key) else {
            tracing::warn!(
                "settings: {} line {}: unknown key `{}`, ignored",
                path.display(),
                e.line,
                e.key
            );
            continue;
        };
        match parse(o.def, e.value) {
            Some(pick) => o.wanted = pick,
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    for o in &mut opts {
        o.running = o.wanted;
    }
    let preset_lines = apply_presets(&mut opts);
    for line in &preset_lines {
        println!("settings       {line}");
        tracing::info!("settings: {line}");
    }
    for o in &mut opts {
        if o.def.target != Target::Language || o.written().is_some() {
            ours(o.def.target, o.written());
        }
    }
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    let fixed: Vec<String> = opts
        .iter()
        .filter_map(|o| {
            o.env
                .as_ref()
                .map(|(t, _)| format!("{}={t} ({})", o.def.key, o.def.env.unwrap_or_default()))
        })
        .collect();
    println!(
        "settings       {}: {}{}",
        path.display(),
        if set.is_empty() {
            "every option at default (the title's own values)".to_owned()
        } else {
            format!(
                "{} of {} options set: {}",
                set.len(),
                opts.len(),
                set.join(", ")
            )
        },
        if fixed.is_empty() {
            String::new()
        } else {
            format!("; fixed by the environment: {}", fixed.join(", "))
        }
    );
    for o in opts.iter().filter(|o| matches!(o.def.target, Target::OutputSize { .. })) {
        let given = match (&o.env, o.running) {
            (Some((_, v)), _) => format!("{} from {}", o.number(*v), o.def.env.unwrap_or_default()),
            (None, Some(i)) => format!("{} from {}", o.def.choices[i].text, path.display()),
            (None, None) => "the title's own, its saved setting".to_owned(),
        };
        println!("resolution     the title's output size this run: {given}");
    }
    *state() = Some(State {
        path,
        file,
        opts,
        menu: menu::Menu::default(),
        manager: None,
        live: false,
        applied: false,
    });
}

/// The title's settings manager is hooked: its apply always, its update's
/// condition if `live` (else every change waits for the next start).
pub fn hooked(manager: &'static SettingsManager, live: bool) {
    if let Some(s) = state().as_mut() {
        s.manager = Some(manager);
        s.live = live;
    }
    #[cfg(feature = "diagnostics")]
    if live {
        let _ = count::TABLE.set(manager);
        foolery_gpu::on_report(count::report);
    }
}

/// Diagnostics: what the hooks of the manager's update and of its condition
/// saw since the last report, so a run's log says whether a change made in
/// the menu was given, held by a flag of the manager ([`asking`] gives
/// nothing while either is set), and committed by an update.
#[cfg(feature = "diagnostics")]
mod count {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use foolery_game::hooks::SettingsManager;

    /// The manager's offsets, read at every entry without the state's lock.
    pub(super) static TABLE: OnceLock<&'static SettingsManager> = OnceLock::new();
    /// Updates entered, and times the update's condition was asked.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    /// Of them, with the pending flag set and with the restart flag set at
    /// entry, whether or not a change of ours waited.
    static PENDING: AtomicU64 = AtomicU64::new(0);
    static RESTART: AtomicU64 = AtomicU64::new(0);
    /// Of them, with a change of ours waiting, and of those held by a flag.
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    /// Sets of ours given, and of those the title took as no change.
    static GIVEN: AtomicU64 = AtomicU64::new(0);
    static UNCHANGED: AtomicU64 = AtomicU64::new(0);

    /// At the update's entry.
    ///
    /// # Safety
    /// As [`super::updating`].
    pub(super) unsafe fn entered(manager: usize) {
        CALLS.fetch_add(1, Relaxed);
        let Some(m) = TABLE.get() else { return };
        // SAFETY: the manager's flag bytes (the caller; offsets of the table).
        let (pending, restart) = unsafe {
            (
                ((manager + m.pending_flag_at) as *const u8).read() != 0,
                ((manager + m.restart_flag_at) as *const u8).read() != 0,
            )
        };
        PENDING.fetch_add(u64::from(pending), Relaxed);
        RESTART.fetch_add(u64::from(restart), Relaxed);
    }

    pub(super) fn asked() {
        ASKED.fetch_add(1, Relaxed);
    }

    pub(super) fn waiting() {
        WAITING.fetch_add(1, Relaxed);
    }

    pub(super) fn held() {
        HELD.fetch_add(1, Relaxed);
    }

    pub(super) fn given(changed: bool) {
        GIVEN.fetch_add(1, Relaxed);
        UNCHANGED.fetch_add(u64::from(!changed), Relaxed);
    }

    /// The report's line: when the update ran or a change of ours waits.
    pub(super) fn report() {
        let take = |c: &AtomicU64| c.swap(0, Relaxed);
        let (calls, asked) = (take(&CALLS), take(&ASKED));
        let (pending, restart) = (take(&PENDING), take(&RESTART));
        let (waiting, held) = (take(&WAITING), take(&HELD));
        let (given, unchanged) = (take(&GIVEN), take(&UNCHANGED));
        let queued = super::QUEUED.load(Relaxed);
        if calls == 0 && given == 0 && !queued {
            return;
        }
        tracing::debug!(
            "settings manager's update since the last report: {calls} calls, at entry the pending flag set in \
             {pending} and the restart flag in {restart}; its condition asked {asked} times, {waiting} with a \
             change of ours waiting, {held} of them held by a flag; {given} sets given ({unchanged} taken as no \
             change); a change of ours waiting now: {}",
            if queued { "yes" } else { "no" }
        );
    }
}

/// Reads a field of a settings block.
///
/// # Safety
/// `block` must be a settings block of [`BLOCK_SIZE`] bytes.
unsafe fn read(block: *const u8, at: usize, kind: Kind) -> f64 {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => f64::from(p.read()),
            Kind::U32 => f64::from(p.cast::<u32>().read_unaligned()),
            Kind::I32 => f64::from(p.cast::<i32>().read_unaligned()),
            Kind::F32 => f64::from(p.cast::<f32>().read_unaligned()),
        }
    }
}

/// Writes a field of a settings block.
///
/// # Safety
/// As [`read`], and the block writable.
unsafe fn write(block: *mut u8, at: usize, kind: Kind, v: f64) {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => p.write(u8::from(v != 0.0)),
            Kind::U32 => p.cast::<u32>().write_unaligned(v as u32),
            Kind::I32 => p.cast::<i32>().write_unaligned(v as i32),
            Kind::F32 => p.cast::<f32>().write_unaligned(v as f32),
        }
    }
}

/// The value an option has in a settings block; `None` for one of the
/// layer's own options.
///
/// # Safety
/// As [`read`].
unsafe fn get(block: *const u8, target: Target) -> Option<f64> {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => Some(read(block, at, kind)),
            Target::OutputSize { width_at, height_at } => Some(size(
                read(block, width_at, Kind::U32) as u32,
                read(block, height_at, Kind::U32) as u32,
            )),
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::FsrVersion
            | Target::Sharpening
            | Target::Exposure
            | Target::Borderless
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::FsrFgVersion
            | Target::Anisotropy
            | Target::Vignette
            | Target::DepthOfField
            | Target::EvenPacing
            | Target::SwapBuffers
            | Target::CloseRecover
            | Target::TextureDetail
            | Target::WeatherFix
            | Target::FirstPerson
            | Target::Language => None,
        }
    }
}

/// Puts an option's value into a settings block; nothing for one of the
/// layer's own options.
///
/// # Safety
/// As [`write`].
unsafe fn put(block: *mut u8, target: Target, v: f64) {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => write(block, at, kind, v),
            Target::OutputSize { width_at, height_at } => {
                let (w, h) = size_of(v);
                write(block, width_at, Kind::U32, f64::from(w));
                write(block, height_at, Kind::U32, f64::from(h));
                // When rendering below 4K (e.g. 2560x1440 or 1920x1080 on Series X), enable
                // the title's legacy 4K UI layout flag (+0x638) and size (+0x63C/+0x640) so
                // HUD/menus scale properly and match the patched UI memory pool (Issues #7, #14).
                if (w, h) != (3840, 2160) {
                    write(block, 0x638, Kind::Bool, 1.0);
                    write(block, 0x63C, Kind::U32, 3840.0);
                    write(block, 0x640, Kind::U32, 2160.0);
                }
            }
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::FsrVersion
            | Target::Sharpening
            | Target::Exposure
            | Target::Borderless
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::FsrFgVersion
            | Target::Anisotropy
            | Target::Vignette
            | Target::DepthOfField
            | Target::EvenPacing
            | Target::SwapBuffers
            | Target::CloseRecover
            | Target::TextureDetail
            | Target::WeatherFix
            | Target::FirstPerson
            | Target::Language => {}
        }
    }
}

/// At the entry of `frame_settings_mgr_apply(manager, block, flag)`: our
/// values into `block`, which the title is about to make current; the
/// title's own values read from it first where ours are not in it.
///
/// # Safety
/// `block` must be the title's settings block, [`BLOCK_SIZE`] bytes,
/// writable, and not read by another thread meanwhile.
pub unsafe fn applying(block: *mut u8) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let first = !s.applied;
    s.applied = true;
    let mut ours = Vec::new();
    for o in &mut s.opts {
        // SAFETY: the caller's block.
        let Some(was) = (unsafe { get(block, o.def.target) }) else {
            continue;
        };
        match o.written() {
            None => o.title = Some(was),
            Some(v) => {
                if first {
                    o.title = Some(was);
                }
                // SAFETY: as above, and writable (the caller).
                unsafe { put(block, o.def.target, v) };
                if first {
                    ours.push(format!(
                        "{} {} (the title's {})",
                        o.def.key,
                        o.number(v),
                        o.number(was)
                    ));
                }
                if o.def.env == Some("FOOLERY_FRAME_RATE") && o.env.is_some() && was != v {
                    println!(
                        "frame rate     the title's settings held a cap of {was} frames a second: made {v} (FOOLERY_FRAME_RATE)"
                    );
                }
            }
        }
    }
    if first {
        println!(
            "settings       the title's first settings apply: {}",
            if ours.is_empty() {
                "nothing of ours in it".to_owned()
            } else {
                format!("ours put in: {}", ours.join(", "))
            }
        );
    }
}

/// At the entry of `frame_settings_mgr_update(manager)`, in a diagnostics
/// build: counted.
///
/// # Safety
/// `manager` must be the title's settings manager.
#[cfg(feature = "diagnostics")]
pub unsafe fn updating(manager: usize) {
    // SAFETY: the caller's.
    unsafe { count::entered(manager) };
}

/// At the entry of `frame_settings_mgr_needs_update(manager)`: a change
/// waiting to take effect in this run goes to the manager's set in a copy
/// of its current block, unless the manager holds a pending or a
/// restart-pending block of its own (then at a later frame).
///
/// The place is the title's: the manager's update is a node of a job
/// graph the title begins every frame, and this function is the node's
/// condition. With the settings file idle and nothing pending it answers
/// no and the update is not entered, which is every frame of the world;
/// the update itself is no place to hand a change over. The condition is
/// asked every frame, after the frame before's run of the graph was waited
/// for and before this one's update can be queued, so the set races with
/// no update, and its answer then has the pending flag the set raised:
/// the update commits the change in the same frame. A change of the
/// restart list needs no update (`foolery_game::settings::When::Reset`).
///
/// # Safety
/// `manager` must be the title's settings manager, at the entry of its
/// update's condition.
pub unsafe fn asking(manager: usize) {
    #[cfg(feature = "diagnostics")]
    count::asked();
    if !QUEUED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(feature = "diagnostics")]
    count::waiting();
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(m) = s.manager else { return };
    // SAFETY: the manager's flag bytes (the caller; offsets of the table).
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0
            || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        #[cfg(feature = "diagnostics")]
        count::held();
        return;
    }
    // Aligned as the title's own blocks; a copy the title only reads.
    let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    // SAFETY: the manager's current block, BLOCK_SIZE bytes; written only
    // on this thread (by the apply).
    unsafe {
        std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE)
    };
    let mut given = Vec::new();
    for o in &mut s.opts {
        let Some(pick) = o.queued.take() else {
            continue;
        };
        o.running = pick;
        if o.def.target.in_block()
            && let Some(v) = pick.map(|i| o.def.choices[i].value).or(o.title)
        {
            // SAFETY: our copy, BLOCK_SIZE bytes.
            unsafe { put(block, o.def.target, v) };
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    QUEUED.store(false, Ordering::Release);
    drop(guard);
    if given.is_empty() {
        return;
    }
    // SAFETY: the manager's vtable and its set slot (the table); the set
    // reads the copy (frame_settings_copy into its pending block) and does
    // not keep it.
    let changed = unsafe {
        let vtable = *(manager as *const usize);
        let set: extern "system" fn(usize, usize) -> u8 =
            std::mem::transmute(*((vtable + m.set_slot) as *const usize));
        set(manager, block as usize)
    };
    #[cfg(feature = "diagnostics")]
    count::given(changed & 1 != 0);
    println!(
        "settings       given at once to the title's settings manager ({}): {}{}",
        thread(),
        given.join(", "),
        if changed & 1 != 0 {
            ""
        } else {
            "; it took no change"
        }
    );
    drop(copy);
}

/// The calling thread, for the log.
fn thread() -> String {
    // SAFETY: a plain query.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    format!("thread {id}")
}

#[cfg(test)]
mod preset_tests {
    use super::{SETTINGS, parse, preset_values};

    #[test]
    fn preset_values_are_valid_choices() {
        for (eff, light, dist) in [("balanced", "reduced", "balanced"), ("performance", "minimal", "performance")] {
            let values = preset_values(Some(eff), Some(light), Some(dist));
            assert!(!values.is_empty());
            for (key, value) in values {
                let s = SETTINGS.iter().find(|s| s.key == key).expect("preset key must exist");
                assert!(matches!(parse(s, value), Some(Some(_))), "{key}={value} must be a valid choice");
            }
        }
        assert!(preset_values(None, None, None).is_empty());
        assert!(preset_values(Some("off"), Some("default"), Some("off")).is_empty());
    }
}
