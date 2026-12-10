//! The performance panel, in the output's top left corner
//! ([`super::show_in_corner`]): the title's frame rate and frame time over
//! the last second (with the rate frame generation presents at, while it
//! runs, in brackets after the title's) and a graph of the last frames'
//! times, the same pair
//! for the slowest hundredth and thousandth of the last minute's frames and
//! for its longest frame, how busy the card is and what a frame copies, the
//! process's and the card's memory (the card's as use / the limit of the
//! kept textures / budget), what of the card's memory each of the layer's
//! pools holds (`crate::hostmem`), and the host pipelines made and being
//! made. Toggled with F9 (`foolery_hle`'s
//! gameinput), shown from the start with `FOOLERY_PERF_OVERLAY=1`. The
//! settings menu, in the middle, shows beside it.
//!
//! Hidden, a present reads one atomic here. Shown, each of the title's
//! frames at the host's present notes its time ([`frame`]), and four times a
//! second the panel is made anew from counts kept elsewhere: atomics, the
//! frame line's per-second figures ([`second`]) and the system's memory
//! queries; no lock of the submission path is taken.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Toggles of the panel so far, odd while it shows; [`UNREAD`] until the
/// environment was read.
static TOGGLES: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;

/// [`TOGGLES`], read from the environment the first time.
fn toggles() -> u32 {
    let t = TOGGLES.load(Ordering::Acquire);
    if t != UNREAD {
        return t;
    }
    let on = std::env::var("FOOLERY_PERF_OVERLAY").is_ok_and(|v| !matches!(v.trim(), "" | "0"));
    let _ = TOGGLES.compare_exchange(UNREAD, u32::from(on), Ordering::AcqRel, Ordering::Acquire);
    TOGGLES.load(Ordering::Acquire)
}

/// Shows the panel if it is hidden, hides it if it shows.
pub fn toggle() {
    toggles();
    // Under the sampler's lock, so that a panel being made as it is hidden
    // is not shown after.
    let _sampler = sampler::lock();
    if TOGGLES.fetch_add(1, Ordering::AcqRel).wrapping_add(1) % 2 == 0 {
        super::hide_corner();
    }
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// Pictures a present showed besides the title's own: XeSS frame generation's swap chain adds its generated frames
/// itself, behind the one present call ([`crate::xefg`]), so they are counted here.
pub(crate) fn presented_besides(pictures: u32) {
    PRESENTS.fetch_add(u64::from(pictures), Ordering::Relaxed);
}

/// The frame line's figures of its last second, as f32 bits (NaN before
/// the first): the card's busy share in percent, and the megabytes of title
/// memory a frame copied.
static BUSY: AtomicU32 = AtomicU32::new(u32::MAX);
static COPIED: AtomicU32 = AtomicU32::new(u32::MAX);

/// The frame line's figures of the second just counted (`host`'s meter).
pub(crate) fn second(busy_percent: f64, copied_mb: f64) {
    BUSY.store((busy_percent as f32).to_bits(), Ordering::Relaxed);
    COPIED.store((copied_mb as f32).to_bits(), Ordering::Relaxed);
}

pub(crate) use sampler::frame;

mod sampler {
    use std::collections::VecDeque;
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use super::super::{Band, Panel, Row, Span, Tone};
    use crate::hostmem::{Place, Pool};
    use super::{BUSY, COPIED, Ordering, PRESENTS, TOGGLES, toggles};

    /// The panel's width in characters.
    const COLUMNS: u16 = 40;
    const GRAPH: usize = 128;
    /// How often the panel is made anew.
    const REFRESH: Duration = Duration::from_millis(250);
    /// The frames the rate and the time are of: the last second's.
    const RATE_OVER_MS: f32 = 1000.0;
    /// The frames the lows and the longest frame are of: the last minute's.
    const LOWS_OVER_MS: f32 = 60_000.0;
    /// The lows have a figure from this many frames on.
    const LOWS_LEAST: usize = 100;
    /// The samples of the presents' count the presented rate is over (the
    /// last second's, at [`REFRESH`]).
    const PRESENT_SAMPLES: usize = 5;

    /// What the panel is made from, kept while it shows.
    #[derive(Clone)]
    pub(super) struct Sampler {
        /// The [`TOGGLES`] it was started at: shown again, it starts anew.
        toggles: u32,
        last: Instant,
        /// The last frames' times, milliseconds, oldest first.
        times: VecDeque<f32>,
        /// The times of the last [`LOWS_OVER_MS`] of frames, oldest first,
        /// and their sum.
        minute: VecDeque<f32>,
        minute_ms: f32,
        refreshed: Option<Instant>,
        /// The presents' count at the last refreshes, oldest first.
        presents: VecDeque<(Instant, u64)>,
    }

    static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);
    static PENDING_PANEL: Mutex<Option<Sampler>> = Mutex::new(None);
    static PANEL_WAKE: std::sync::Condvar = std::sync::Condvar::new();

    fn start_panel_worker() {
        static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        ONCE.get_or_init(|| {
            let _ = std::thread::Builder::new().name("jaxe-perf-panel".into()).spawn(|| {
                loop {
                    let snap = {
                        let mut pending = PENDING_PANEL.lock().unwrap_or_else(|e| e.into_inner());
                        while pending.is_none() {
                            pending = PANEL_WAKE.wait(pending).unwrap_or_else(|e| e.into_inner());
                        }
                        pending.take()
                    };
                    let Some(snap) = snap else {
                        continue;
                    };
                    if TOGGLES.load(Ordering::Acquire) != snap.toggles {
                        continue;
                    }
                    let panel = snap.panel();
                    if TOGGLES.load(Ordering::Acquire) == snap.toggles {
                        super::super::show_in_corner(panel);
                    }
                }
            });
        });
    }

    pub(super) fn lock() -> MutexGuard<'static, Option<Sampler>> {
        SAMPLER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One of the title's frames reached the host's present (on either
    /// path).
    pub(crate) fn frame() {
        if toggles() % 2 == 0 {
            return;
        }
        let mut held = lock();
        let t = TOGGLES.load(Ordering::Acquire);
        if t % 2 == 0 {
            return;
        }
        let now = Instant::now();
        if held.as_ref().is_none_or(|s| s.toggles != t) {
            *held = Some(Sampler {
                toggles: t,
                last: now,
                times: VecDeque::with_capacity(GRAPH + 1),
                minute: VecDeque::new(),
                minute_ms: 0.0,
                refreshed: None,
                presents: VecDeque::with_capacity(PRESENT_SAMPLES + 1),
            });
        }
        let s = held.as_mut().expect("made above");
        if s.refreshed.is_some() {
            let ms = now.duration_since(s.last).as_secs_f32() * 1000.0;
            s.times.push_back(ms);
            if s.times.len() > GRAPH {
                s.times.pop_front();
            }
            s.minute.push_back(ms);
            s.minute_ms += ms;
            while s.minute.len() > 1 && s.minute_ms - s.minute[0] >= LOWS_OVER_MS {
                s.minute_ms -= s.minute.pop_front().unwrap_or(0.0);
            }
        }
        s.last = now;
        if s.refreshed.is_some_and(|at| now.duration_since(at) < REFRESH) {
            return;
        }
        s.refreshed = Some(now);
        s.presents.push_back((now, PRESENTS.load(Ordering::Relaxed)));
        if s.presents.len() > PRESENT_SAMPLES {
            s.presents.pop_front();
        }
        let snap = s.clone();
        drop(held);
        start_panel_worker();
        *PENDING_PANEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(snap);
        PANEL_WAKE.notify_one();
    }

    fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
        Span {
            column,
            text: text.into(),
            tone,
        }
    }

    /// A span that ends at the panel's right edge.
    fn right(text: impl Into<String>, tone: Tone) -> Span {
        let text = text.into();
        span(COLUMNS.saturating_sub(foolery_core::i18n::display_width(&text) as u16), text, tone)
    }

    /// A row of a label at the left and its value at the right.
    fn line(label: &str, value: impl Into<String>, tone: Tone) -> Row {
        Row {
            band: Band::Plain,
            spans: vec![span(0, label, Tone::Text), right(value, tone)],
        }
    }

    /// A 3-column telemetry row (`left`, middle metric aligned at col 28, right metric at edge).
    fn tri_row(
        left_text: impl Into<String>,
        left_tone: Tone,
        mid_text: impl Into<String>,
        mid_tone: Tone,
        right_text: impl Into<String>,
        right_tone: Tone,
    ) -> Row {
        let mid_s = mid_text.into();
        let mid_w = foolery_core::i18n::display_width(&mid_s) as u16;
        let mid_col = 28u16.saturating_sub(mid_w);
        Row {
            band: Band::Plain,
            spans: vec![
                span(0, left_text, left_tone),
                span(mid_col, mid_s, mid_tone),
                right(right_text, right_tone),
            ],
        }
    }

    /// Low/longest row: label on left, `<rate> fps` in dim/white, `<ms> ms` in highlight tone.
    fn low_row(label: &str, ms: f32, ms_tone: Tone) -> Row {
        let fps_s = format!("{:.0} fps", 1000.0 / ms.max(0.001));
        let ms_s = if ms < 99.95 { format!("{ms:.1} ms") } else { format!("{ms:.0} ms") };
        tri_row(label, Tone::Text, fps_s, Tone::Dim, ms_s, ms_tone)
    }

    fn gb(bytes: u64) -> f64 {
        bytes as f64 / f64::from(1u32 << 30)
    }

    /// A size as the pools' rows give it: GB with a decimal from 1 GB on,
    /// else MB.
    fn size(bytes: u64) -> String {
        if bytes >= 1 << 30 { format!("{:.1} GB", gb(bytes)) } else { format!("{} MB", bytes >> 20) }
    }

    /// A pool's colour, distinct from the others' on the panel's dark
    /// ground.
    fn colour(pool: Pool) -> [u8; 3] {
        match pool {
            Pool::Streamed => [86, 156, 255],
            Pool::Textures => [255, 146, 72],
            Pool::Copies => [96, 206, 124],
            Pool::FedHeap => [236, 206, 76],
            Pool::Geometry => [184, 124, 255],
            Pool::RayTracing => [255, 98, 124],
            Pool::Bind => [80, 214, 214],
            Pool::FrameGen => [244, 124, 206],
            Pool::Sharpen => [140, 232, 176],
            Pool::Upload => [168, 196, 92],
            Pool::ReadBack => [204, 164, 126],
            Pool::Diagnostics => [164, 164, 196],
            Pool::AliasPool => [226, 232, 120],
        }
    }

    /// Border / World Trigger tactical telemetry palette:
    /// electric cyan (`#00DCFF`), Trion emerald (`#20E389`), stark white (`#F2F7FC`),
    /// amber warning (`#FFB020`), trigger crimson (`#FF5E6C`).
    const WT_CYAN: [u8; 3] = [0, 224, 255];
    const WT_BRIGHT_CYAN: [u8; 3] = [44, 232, 255];
    const WT_GREEN: [u8; 3] = [44, 232, 146];
    const WT_WHITE: [u8; 3] = [244, 249, 255];
    const WT_AMBER: [u8; 3] = [245, 174, 58];
    const WT_MAGENTA: [u8; 3] = [240, 74, 144];

    /// The CPU's brand name (CPUID), trimmed of core counts.
    fn cpu_name() -> &'static str {
        static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        NAME.get_or_init(|| {
            let mut raw = [0u8; 48];
            for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
                let r = std::arch::x86_64::__cpuid(leaf);
                raw[i * 16..i * 16 + 4].copy_from_slice(&r.eax.to_le_bytes());
                raw[i * 16 + 4..i * 16 + 8].copy_from_slice(&r.ebx.to_le_bytes());
                raw[i * 16 + 8..i * 16 + 12].copy_from_slice(&r.ecx.to_le_bytes());
                raw[i * 16 + 12..i * 16 + 16].copy_from_slice(&r.edx.to_le_bytes());
            }
            let s = String::from_utf8_lossy(&raw).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_owned();
            let s = s.replace("(R)", "").replace("(TM)", "").replace("CPU", "");
            let s = s.split_whitespace().filter(|w| !w.ends_with("-Core") && *w != "Processor").collect::<Vec<_>>();
            s.join(" ")
        })
    }

    /// How long the game has run: since this process was made (its creation time), as h:mm:ss.
    fn session() -> String {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        static STARTED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
        let mut now = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        // SAFETY: fills a FILETIME.
        unsafe { GetSystemTimeAsFileTime(&mut now) };
        let now = ticks(now);
        let started = *STARTED.get_or_init(|| {
            let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut made, mut ended, mut kernel, mut user) = (zero, zero, zero, zero);
            // SAFETY: our own process's times, into four FILETIMEs.
            let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut kernel, &mut user) } != 0;
            if ok && ticks(made) <= now { ticks(made) } else { now }
        });
        let secs = now.saturating_sub(started) / 10_000_000;
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    }

    /// The PC's physical memory: (used, total) bytes.
    fn system_ram() -> (u64, u64) {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: a sized structure filled by the system.
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return (0, 0);
        }
        (m.ullTotalPhys.saturating_sub(m.ullAvailPhys), m.ullTotalPhys)
    }

    /// A name cut to `max` characters.
    fn cut(s: &str, max: usize) -> String {
        s.chars().take(max).collect()
    }

    /// The ray-tracing build count at the panel's last refresh ([`crate::rt::activity`]).
    static RT_SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// The free space of the layer's heaps, what is under [`ROW_LEAST`]
    /// together, and the card's memory no pool names.
    const FREE: [u8; 3] = [112, 132, 162];
    const OTHER: [u8; 3] = [136, 140, 150];
    const UNNAMED: [u8; 3] = [84, 92, 110];

    /// A pool with less than this on the card has no row of its own.
    const ROW_LEAST: u64 = 64 << 20;

    /// The card's memory by the layer's pools (`03 // MEMORY ALLOCATION`):
    /// chunky segmented capsule bar at top + crisp pool rows underneath.
    fn upscale_quality_name(upscaler: u32, render_w: u32, output_w: u32, xess_mode: Option<&str>) -> String {
        if upscaler == crate::dlss::XESS
            && let Some(mode) = xess_mode
        {
            return match mode.trim().to_ascii_lowercase().as_str() {
                "ultra quality plus" => "Ultra Quality+".to_owned(),
                "ultra quality" => "Ultra Quality".to_owned(),
                "quality" => "Quality".to_owned(),
                "balanced" => "Balanced".to_owned(),
                "performance" => "Performance".to_owned(),
                "ultra performance" => "Ultra Perf".to_owned(),
                "aa" | "native" => "Native AA".to_owned(),
                _ => mode.to_owned(),
            };
        }
        if render_w == 0 || output_w == 0 {
            return if upscaler == crate::dlss::OWN {
                "Native".to_owned()
            } else {
                "-".to_owned()
            };
        }
        let ratio = render_w as f32 / output_w as f32;
        if ratio >= 0.98 {
            if upscaler == crate::dlss::DLSS { "DLAA".to_owned() } else { "Native".to_owned() }
        } else if ratio >= 0.72 {
            "Ultra Quality".to_owned()
        } else if ratio >= 0.63 {
            "Quality".to_owned()
        } else if ratio >= 0.54 {
            "Balanced".to_owned()
        } else if ratio >= 0.44 {
            "Performance".to_owned()
        } else {
            "Ultra Perf".to_owned()
        }
    }

    fn format_resolution(sizes: [u32; 4], fallback_out: Option<(u32, u32)>) -> String {
        let [rw, rh, ow, oh] = sizes;
        if rw > 0 && rh > 0 && ow > 0 && oh > 0 {
            if rw == ow && rh == oh {
                format!("{ow}x{oh}")
            } else {
                format!("{rw}x{rh} -> {ow}x{oh}")
            }
        } else if let Some((w, h)) = fallback_out.filter(|&(w, h)| w > 0 && h > 0) {
            format!("{w}x{h}")
        } else {
            "-".to_owned()
        }
    }

    fn memory(rows: &mut Vec<Row>, budget: u64, used: u64) {
        let a = crate::hostmem::now();
        let mut parts: Vec<(&str, u64, [u8; 3])> =
            a.largest(Place::Card).into_iter().map(|(p, bytes)| (p.name(), bytes, colour(p))).collect();
        if a.free[Place::Card as usize] > 0 {
            parts.push((foolery_core::i18n::text("perf.heaps_free"), a.free[Place::Card as usize], FREE));
        }
        parts.sort_by_key(|&(_, bytes, _)| std::cmp::Reverse(bytes));
        let named = a.total(Place::Card);
        let unnamed = used.saturating_sub(named);
        let scale = budget.max(used).max(named).max(1);
        let share = |bytes: u64| (u128::from(bytes) * u128::from(u16::MAX) / u128::from(scale)) as u16;
        // Build vibrant segmented bar (unnamed lead block in bright cyan like Image 2, followed by pool colours)
        let mut bar_parts: Vec<(u16, [u8; 3])> = Vec::new();
        if unnamed > 0 {
            bar_parts.push((share(unnamed), [34, 212, 246]));
        }
        for &(_, bytes, c) in &parts {
            bar_parts.push((share(bytes), c));
        }
        rows.push(Row {
            band: Band::SegmentedBar { parts: bar_parts, mark: Some(share(budget)) },
            spans: Vec::new(),
        });
        if unnamed > 0 {
            let at = parts.iter().position(|p| p.1 < unnamed).unwrap_or(parts.len());
            parts.insert(at, (foolery_core::i18n::text("perf.unnamed_vram"), unnamed, UNNAMED));
        }
        let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
        parts.retain(|p| p.1 >= ROW_LEAST);
        if small > 0 {
            parts.push((foolery_core::i18n::text("perf.smaller_pools"), small, OTHER));
        }
        for (name, bytes, _c) in parts {
            rows.push(Row {
                band: Band::Plain,
                spans: vec![span(0, name, Tone::Text), right(size(bytes), Tone::Text)],
            });
        }
    }

    impl Sampler {
        fn panel(&self) -> Panel {
            let each = crate::dlssfg::generated_each().max(crate::xefg::status().map_or(0, |(_, n)| n.saturating_sub(1)));
            let shown = match (self.presents.front(), self.presents.back()) {
                (Some(&(t0, c0)), Some(&(t1, c1))) if each > 0 && t1 > t0 => {
                    Some((c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64())
                }
                _ => None,
            };
            let (mut n, mut sum) = (0u32, 0.0f32);
            for &ms in self.times.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            let longest = self.times.iter().copied().fold(0.0f32, f32::max);
            let mean_ms = if n > 0 { sum / n as f32 } else { 0.0 };
            let host = crate::host::host();
            let groups = host.as_ref().and_then(|h| h.video_memory_groups());
            let gpu_name = host.as_ref().map(|h| h.adapter_name()).unwrap_or_default();
            let [busy, copied] = [&BUSY, &COPIED].map(|v| f32::from_bits(v.load(Ordering::Relaxed)));
            let (used, total) = system_ram();
            let proc_ram_gb = gb(crate::host::private_resident());
            let vram_used_gb = groups.map_or(0.0, |g| gb(g[0][1]));

            let mut rows = Vec::new();

            // ── CARD 01 // TRIGGER CORE ─────────────────────────────────────────
            rows.push(Row {
                band: Band::CardStart {
                    prefix: "01 // ".into(),
                    title: "TRIGGER CORE".into(),
                    status_dot: Some(WT_GREEN),
                    gap: false,
                },
                spans: Vec::new(),
            });
            let ms_text = if n > 0 { format!("{mean_ms:.1} MS") } else { "- MS".into() };
            rows.push(tri_row(
                cut(cpu_name(), 19),
                Tone::Rgb(WT_WHITE),
                format!("{proc_ram_gb:.1} GB"),
                Tone::Rgb(WT_CYAN),
                ms_text.clone(),
                Tone::Rgb(WT_CYAN),
            ));
            let ram_pct = used as f64 * 100.0 / total.max(1) as f64;
            let ram_pct_tone = if ram_pct >= 90.0 {
                Tone::Rgb(WT_AMBER)
            } else {
                Tone::Rgb(WT_CYAN)
            };
            rows.push(tri_row(
                format!("{:.0} GB RAM", gb(total).round()),
                Tone::Rgb(WT_WHITE),
                format!("{ram_pct:.0}%"),
                ram_pct_tone,
                format!("{:.1} GB", gb(used)),
                Tone::Rgb(WT_WHITE),
            ));
            let gpu_short = cut(&gpu_name.replace("AMD ", "").replace("NVIDIA ", ""), 19);
            let gpu_pct_s = if busy.is_nan() { "-%".into() } else { format!("{busy:.0}%") };
            rows.push(tri_row(
                gpu_short,
                Tone::Rgb(WT_WHITE),
                gpu_pct_s,
                Tone::Rgb(WT_CYAN),
                format!("{vram_used_gb:.1} GB"),
                Tone::Rgb(WT_CYAN),
            ));
            rows.push(Row {
                band: Band::Plain,
                spans: vec![span(0, "SESSION", Tone::Dim), right(session(), Tone::Rgb(WT_WHITE))],
            });
            rows.push(Row { band: Band::CardEnd, spans: Vec::new() });

            // ── CARD 02 // FRAME TELEMETRY ──────────────────────────────────────
            rows.push(Row {
                band: Band::CardStart {
                    prefix: "02 // ".into(),
                    title: "FRAME TELEMETRY".into(),
                    status_dot: None,
                    gap: true,
                },
                spans: Vec::new(),
            });
            let fps_str = if n > 0 { format!("{:.0}", n as f32 * 1000.0 / sum) } else { "-".into() };
            let fg_str = shown.map(|s| format!("[{s:.0}]"));
            let mut sorted: Vec<f32> = self.times.iter().copied().collect();
            sorted.sort_by(f32::total_cmp);
            let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
            let top = longest.max(1000.0 / 30.0);
            let bars = self
                .times
                .iter()
                .map(|&ms| {
                    let tone = if ms > 1.75 * median {
                        Tone::Rgb(WT_MAGENTA)
                    } else if ms > 1.35 * median {
                        Tone::Rgb(WT_AMBER)
                    } else {
                        Tone::Rgb(WT_BRIGHT_CYAN)
                    };
                    ((ms / top * 255.0).clamp(0.0, 255.0) as u8, tone)
                })
                .collect();
            rows.push(Row {
                band: Band::TelemetryHero {
                    fps: fps_str,
                    fg: fg_str,
                    ms: ms_text,
                    bars,
                },
                spans: Vec::new(),
            });

            let mut slowest: Vec<f32> = self.minute.iter().copied().collect();
            slowest.sort_by(|a, b| b.total_cmp(a));
            let low = |share: f32| {
                let k = ((slowest.len() as f32 * share).ceil() as usize).max(1);
                slowest[..k].iter().sum::<f32>() / k as f32
            };
            if slowest.len() >= LOWS_LEAST {
                let l1 = low(0.01);
                let l01 = low(0.001);
                let lmax = slowest[0];
                rows.push(low_row(
                    foolery_core::i18n::text("perf.1pct_low"),
                    l1,
                    if l1 > 33.4 { Tone::Rgb(WT_MAGENTA) } else { Tone::Rgb(WT_CYAN) },
                ));
                rows.push(low_row(
                    foolery_core::i18n::text("perf.01pct_low"),
                    l01,
                    if l01 > 33.4 { Tone::Rgb(WT_MAGENTA) } else { Tone::Rgb(WT_CYAN) },
                ));
                rows.push(low_row(
                    foolery_core::i18n::text("perf.longest"),
                    lmax,
                    if lmax > 33.4 { Tone::Rgb(WT_AMBER) } else { Tone::Rgb(WT_CYAN) },
                ));
            } else {
                for key in ["perf.1pct_low", "perf.01pct_low", "perf.longest"] {
                    rows.push(line(foolery_core::i18n::text(key), "-", Tone::Dim));
                }
            }
            if !busy.is_nan() {
                rows.push(tri_row(
                    "GPU",
                    Tone::Rgb(WT_WHITE),
                    format!("{busy:.0}%"),
                    Tone::Rgb(WT_WHITE),
                    format!("{copied:.0} MB/frame"),
                    Tone::Rgb(WT_WHITE),
                ));
            }
            rows.push(line("RAM", format!("{proc_ram_gb:.1} GB"), Tone::Rgb(WT_WHITE)));
            if let Some(g) = groups {
                let target = crate::cardmem::figures().map_or(g[0][0], |f| f.target());
                rows.push(line(
                    "VRAM",
                    format!("{:.1} / {:.1} / {:.1} GB", gb(g[0][1]), gb(target), gb(g[0][0])),
                    Tone::Rgb(WT_WHITE),
                ));
            }
            rows.push(Row { band: Band::CardEnd, spans: Vec::new() });

            // ── CARD 03 // MEMORY ALLOCATION ────────────────────────────────────
            if let Some(g) = groups {
                rows.push(Row {
                    band: Band::CardStart {
                        prefix: "03 // ".into(),
                        title: "MEMORY ALLOCATION".into(),
                        status_dot: None,
                        gap: true,
                    },
                    spans: Vec::new(),
                });
                memory(&mut rows, g[0][0], g[0][1]);
                if g[1][1] >= 1 << 29 {
                    rows.push(line(
                        foolery_core::i18n::text("perf.shared"),
                        format!("{:.1} / {:.1} GB", gb(g[1][1]), gb(g[1][0])),
                        Tone::Rgb(WT_WHITE),
                    ));
                }
                rows.push(Row { band: Band::CardEnd, spans: Vec::new() });
            }

            // ── CARD 04 // PIPELINE & UPSCALE ───────────────────────────────────
            rows.push(Row {
                band: Band::CardStart {
                    prefix: "04 // ".into(),
                    title: "PIPELINE & UPSCALE".into(),
                    status_dot: None,
                    gap: true,
                },
                spans: Vec::new(),
            });
            let (builds, host_rt) = crate::rt::activity();
            let rt_on = builds != RT_SEEN.swap(builds, Ordering::Relaxed);
            let rt_line = match (rt_on, host_rt) {
                (true, _) => ("ACTIVE", Tone::Rgb(WT_GREEN)),
                (false, true) => ("IDLE", Tone::Dim),
                (false, false) => ("OFF", Tone::Dim),
            };
            rows.push(line("RT", rt_line.0, rt_line.1));
            let major = |v: &str| v.trim().split('.').next().unwrap_or("?").to_owned();
            let upscaler_id = crate::dlss::upscaler();
            let up = match (upscaler_id, crate::fsr::version()) {
                (crate::dlss::DLSS, _) => ("DLSS".to_owned(), Tone::Rgb(WT_CYAN)),
                (crate::dlss::XESS, _) => (format!("XESS {}", crate::xess::version().unwrap_or_default()), Tone::Rgb(WT_CYAN)),
                (crate::dlss::FSR, Some(v)) => (format!("FSR {} ({v})", major(&v)), Tone::Rgb(WT_CYAN)),
                (_, Some(v)) => (format!("FSR {} ({v}) GAME", major(&v)), Tone::Rgb(WT_CYAN)),
                _ => ("GAME OWN".to_owned(), Tone::Dim),
            };
            rows.push(line("UPSCALER", up.0, up.1));
            let up_sizes = crate::dlss::sizes();
            let quality = upscale_quality_name(upscaler_id, up_sizes[0], up_sizes[2], crate::xess::mode());
            let quality_tone = if quality == "-" { Tone::Dim } else { Tone::Rgb(WT_CYAN) };
            rows.push(line("QUALITY", quality, quality_tone));
            let res_text = format_resolution(
                up_sizes,
                super::super::output_size()
                    .or_else(|| crate::host::shown_client_size().map(|[w, h]| (w, h))),
            );
            rows.push(line("RESOLUTION", res_text, Tone::Rgb(WT_WHITE)));
            let fg = match crate::dlssfg::running() {
                _ if crate::xefg::status().is_some() => {
                    let (v, shown) = crate::xefg::status().unwrap_or_default();
                    (format!("XESS FG {v} {shown}X"), Tone::Rgb(WT_GREEN))
                }
                _ if crate::xefg::on() => ("XESS FG WAITING".to_owned(), Tone::Dim),
                Some(crate::dlssfg::Generator::Dlss) if each > 0 => (format!("DLSS {}X", each + 1), Tone::Rgb(WT_GREEN)),
                Some(_) if each > 0 => {
                    let v = crate::dlssfg::fsr_version();
                    (format!("FSR {} ({v}) {}X", major(&v), each + 1), Tone::Rgb(WT_GREEN))
                }
                _ => ("OFF".to_owned(), Tone::Rgb(WT_MAGENTA)),
            };
            rows.push(line("FRAME GEN", fg.0, fg.1));
            let al = match crate::antilag::status() {
                (true, true, _, true, n) => (format!("ON + FG ({n})"), Tone::Rgb(WT_GREEN)),
                (true, _, true, false, _) => ("PAUSED (FG)".to_owned(), Tone::Dim),
                (true, true, false, false, n) => (format!("ON ({n})"), Tone::Rgb(WT_GREEN)),
                (true, false, false, _, _) => ("NOT IN DRIVER".to_owned(), Tone::Dim),
                _ => ("OFF".to_owned(), Tone::Rgb(WT_MAGENTA)),
            };
            rows.push(line("ANTI-LAG 2", al.0, al.1));
            let [made, loaded, making, waiting] = crate::pipeline::host_counts();
            rows.push(line(
                foolery_core::i18n::text("perf.pipelines"),
                format!("{}", made + loaded),
                Tone::Rgb(WT_WHITE),
            ));
            if waiting > 0 {
                let queued = waiting.saturating_sub(making);
                rows.push(line(
                    foolery_core::i18n::text("perf.compiling"),
                    foolery_core::i18n::format("perf.compiling_detail", &[&making, &queued]),
                    Tone::Rgb(WT_AMBER),
                ));
            }
            rows.push(Row { band: Band::CardEnd, spans: Vec::new() });

            Panel { columns: COLUMNS, rows, sidebar: None }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{format_resolution, upscale_quality_name};

        #[test]
        fn quality_and_resolution_format_correctly() {
            assert_eq!(upscale_quality_name(crate::dlss::FSR, 1280, 1920, None), "Quality");
            assert_eq!(upscale_quality_name(crate::dlss::FSR, 1136, 1920, None), "Balanced");
            assert_eq!(upscale_quality_name(crate::dlss::FSR, 960, 1920, None), "Performance");
            assert_eq!(upscale_quality_name(crate::dlss::FSR, 640, 1920, None), "Ultra Perf");
            assert_eq!(upscale_quality_name(crate::dlss::DLSS, 1920, 1920, None), "DLAA");
            assert_eq!(upscale_quality_name(crate::dlss::FSR, 1920, 1920, None), "Native");
            assert_eq!(upscale_quality_name(crate::dlss::XESS, 0, 0, Some("quality")), "Quality");
            assert_eq!(
                format_resolution([1280, 720, 1920, 1080], None),
                "1280x720 -> 1920x1080"
            );
            assert_eq!(
                format_resolution([1920, 1080, 1920, 1080], None),
                "1920x1080"
            );
            assert_eq!(
                format_resolution([0; 4], Some((1920, 1080))),
                "1920x1080"
            );
        }
    }
}
