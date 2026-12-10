//! AMD Radeon Anti-Lag 2 (`FOOLERY_ANTILAG2=1`) with native FSR 4 / 3.1 Frame
//! Generation pairing (`FOOLERY_ANTILAG2_FG=1` + `FOOLERY_FSR_FG_PROXY=1`):
//! asks the AMD driver (`amdxc64.dll`, `AmdExtD3DCreateInterface`) to pace each
//! frame's game tick right before the title reads input (`ffx_antilag2_dx12.h`).
//!
//! How Anti-Lag 2 and FSR Frame Generation work together cleanly:
//! - On AMD's FidelityFX frame-generation swap chain (`FOOLERY_FSR_FG_PROXY=1`),
//!   [`bind_fsr_presenter`] registers the process-static `Api` context directly
//!   with AMD's presenter via `IDXGISwapChain3::SetPrivateData` (SDK GUID
//!   `5083ae5b-8070-4fca-8ee5-3582dd367d13`), and [`end_of_frame`] sends
//!   `APIData_v2` `SIGNAL_END_OF_FRAME` before each present. AMD's presenter
//!   then emits real vs. interpolated frame-type markers itself with zero
//!   pacer feedback loop.
//! - Eager initialization in [`bind_fsr_presenter`] creates the driver interface
//!   on frame 1 even if the first present happens before the first in-game tick.
//! - Without a bound AMD FG swap chain (manual FG or XeSS FG), Anti-Lag 2
//!   automatically pauses while frames are generated (unless
//!   `FOOLERY_ANTILAG2_FG=force` is explicitly requested) to avoid `amdxc64`'s
//!   ~200 ms sleep-clamp feedback loop, and resumes automatically when FG stops.
//! - Paired with the proxy, a safety switch ([`govern`]) watches the share of
//!   each frame Anti-Lag 2 holds the tick: at 25% or more over 2 s
//!   (`FOOLERY_ANTILAG2_FG_MAX_SHARE`) it pauses Anti-Lag 2 during frame
//!   generation for 15, 30, then 60 s, and for the rest of the run after the
//!   fourth trip. The launcher pauses it during frame generation outright
//!   (`FOOLERY_ANTILAG2_FG=0`) unless asked otherwise.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Graphics::Dxgi::IDXGISwapChain3;
use windows::core::{GUID, HRESULT, Interface};

/// `IAmdExtAntiLagApi` (`44085fbe-e839-40c5-bf38-0ebc5ab4d0a6`).
const IID_ANTI_LAG: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// SDK `APIData_v1`: 32 bytes. Sets mode (and optional frame cap).
#[repr(C)]
struct ApiDataV1 {
    size: u32,
    version: u32,
    /// [`MODE_ON`] or [`MODE_OFF`].
    mode: u32,
    control: *const u8,
    control_len: u32,
    max_fps: u32,
}
const _: () = assert!(size_of::<ApiDataV1>() == 32);

/// SDK `APIData_v2`: 176 bytes. Frame generation signals.
#[repr(C)]
struct ApiDataV2 {
    size: u32,
    version: u32,
    /// `Flags` bit field: [`SIGNAL_FG_FRAME_TYPE`], [`IS_INTERPOLATED_FRAME`],
    /// [`SIGNAL_END_OF_FRAME`].
    flags: u32,
    frame_index: u64,
    reserved: [u64; 19],
}
const _: () = assert!(size_of::<ApiDataV2>() == 176);
const _: () = assert!(std::mem::offset_of!(ApiDataV2, frame_index) == 16);

/// `APIData_v2::Flags` bits.
const SIGNAL_FG_FRAME_TYPE: u32 = 1 << 2;
const IS_INTERPOLATED_FRAME: u32 = 1 << 3;
const SIGNAL_END_OF_FRAME: u32 = 1 << 5;

/// SDK modes (`ffx_antilag2_dx12.h`: 1 on, 2 off).
const MODE_ON: u32 = 1;
const MODE_OFF: u32 = 2;
const NONE: u32 = u32::MAX;

impl ApiDataV1 {
    fn mode(mode: u32) -> ApiDataV1 {
        ApiDataV1 { size: 32, version: 1, mode, control: std::ptr::null(), control_len: 0, max_fps: 0 }
    }
}

impl ApiDataV2 {
    fn flags(flags: u32) -> ApiDataV2 {
        ApiDataV2 { size: 176, version: 2, flags, frame_index: 0, reserved: [0; 19] }
    }
}

/// `IUnknown` + `UpdateAntiLagState`.
#[repr(C)]
struct Vtbl {
    _query: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    update: unsafe extern "system" fn(this: *mut c_void, data: *mut c_void) -> HRESULT,
}

/// Persistent SDK context layout (`FfxAntiLag2DX12Context`: interface pointer
/// first, 16 bytes total) passed to AMD's FSR FG presenter via `SetPrivateData`.
#[repr(C)]
struct Api(*mut c_void, bool, u32);
const _: () = assert!(size_of::<Api>() == 16);

// SAFETY: AMD's Anti-Lag 2 driver interface is called across update and present
// threads as documented in `ffx_antilag2_dx12.h`; mode transitions serialize on `GIVING`.
unsafe impl Send for Api {}
// SAFETY: shared through `OnceLock`; see `Send`.
unsafe impl Sync for Api {}

impl Api {
    fn call(&self, data: *mut c_void) -> HRESULT {
        // SAFETY: live interface from `AmdExtD3DCreateInterface`; first word is its vtable.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).update)(self.0, data)
        }
    }

    fn set_mode(&self, mode: u32) -> HRESULT {
        let mut data = ApiDataV1::mode(mode);
        self.call((&raw mut data).cast())
    }

    fn delay(&self) -> HRESULT {
        let hr = self.call(std::ptr::null_mut());
        if hr.0 == 1 { HRESULT(0) } else { hr }
    }

    fn signal(&self, flags: u32) -> HRESULT {
        let mut data = ApiDataV2::flags(flags);
        self.call((&raw mut data).cast())
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: `Api` owns the COM reference returned by `AmdExtD3DCreateInterface`.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).release)(self.0);
        }
    }
}

static GIVEN: AtomicU32 = AtomicU32::new(NONE);
static GIVING: Mutex<()> = Mutex::new(());
static PROXY_BOUND: AtomicBool = AtomicBool::new(false);
static UPDATES: AtomicU64 = AtomicU64::new(0);
static API: OnceLock<Result<Api, String>> = OnceLock::new();

#[derive(Clone, Copy, PartialEq, Eq)]
enum FgPairing {
    Off,
    ProxyOnly,
    Force,
}

static WANTED_OVERRIDE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Sets an explicit runtime override for Anti-Lag 2 (`None` uses `FOOLERY_ANTILAG2`).
pub fn set_wanted(mode: Option<bool>) {
    WANTED_OVERRIDE.store(
        match mode {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        },
        Relaxed,
    );
}

fn fg_pairing_mode() -> FgPairing {
    static MODE: OnceLock<FgPairing> = OnceLock::new();
    let base = *MODE.get_or_init(|| {
        match std::env::var("FOOLERY_ANTILAG2_FG").ok().as_deref().map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("force") => FgPairing::Force,
            Some("0" | "off" | "false" | "no") => FgPairing::Off,
            _ if wanted_env() => FgPairing::ProxyOnly,
            _ => FgPairing::ProxyOnly,
        }
    });
    if wanted() { base } else { FgPairing::Off }
}

fn wanted_env() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("FOOLERY_ANTILAG2")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
    })
}

fn wanted() -> bool {
    if crate::xefg::paces() {
        return false;
    }
    match WANTED_OVERRIDE.load(Relaxed) {
        1 => false,
        2 => true,
        _ => wanted_env(),
    }
}

/// For the settings menu: how AMD Anti-Lag 2 stands now.
pub fn status_text() -> String {
    if crate::xefg::paces() {
        return "Paused while XeSS FG (XeLL) is active".to_owned();
    }
    if !wanted() {
        return String::new();
    }
    if let Some(Err(why)) = API.get() {
        return format!("Not available: {why}");
    }
    if generating() && !paired() {
        if FG_GAVE_UP.load(Relaxed) && fg_pairing_mode() == FgPairing::ProxyOnly {
            return "Paused during frame gen for this run (safety switch)".to_owned();
        }
        let now = now_ms();
        if in_fg_cooldown(now) && fg_pairing_mode() == FgPairing::ProxyOnly {
            let left_s = FG_CLAMP_COOLDOWN_UNTIL_MS.load(Relaxed).saturating_sub(now).div_ceil(1000);
            return format!("Paused during frame gen (safety switch, back in {left_s} s)");
        }
        if fg_pairing_mode() == FgPairing::Off {
            return "Paused during frame gen (THANOS_ANTILAG2_FG=0)".to_owned();
        }
        return "Paused during frame gen (no FSR proxy bound)".to_owned();
    }
    if GIVEN.load(Relaxed) == MODE_ON {
        if paired() && generating() {
            return "Active (paired with FSR FG)".to_owned();
        }
        return "Active".to_owned();
    }
    "Ready (next frame)".to_owned()
}

/// Whether AMD Anti-Lag 2 pacing is enabled for the active non-XeFG path.
pub(crate) fn active() -> bool {
    wanted()
}

fn generating() -> bool {
    crate::dlssfg::generated_each() != 0 || crate::dlssfg::amd_presents_generated()
}

// The frame-generation safety switch ("governor").
//
// The switch it replaces tripped on 8 holds in a row of 50 ms or more and
// started over at any hold under 35 ms: sustained holds of 35 to 50 ms never
// tripped it, and those runs sat at about 17 fps for minutes (Anti-Lag 2
// holding 40-56 ms of 57-64 ms frames). This one compares the time Anti-Lag 2
// holds the title's tick with the time between ticks over a window: when the
// holds take [`GOV_DEFAULT_SHARE`] or more of the frame time with frame
// generation on, Anti-Lag 2 pauses for a cooldown that doubles at each trip
// ([`GOV_BASE_COOLDOWN_MS`] up to [`GOV_MAX_COOLDOWN_MS`]); after
// [`GOV_MAX_TRIPS`] trips it stays paused during frame generation for the rest
// of the run. A trip is forgiven after [`GOV_CALM_MS`] without one.

/// The window the holds are summed over before a verdict.
const GOV_WINDOW_MS: u64 = 2_000;
/// The least ticks a window needs for a verdict (a stall is not a pattern).
const GOV_MIN_TICKS: u32 = 6;
/// Ticks further apart than this (loading, a pause, a cooldown) are not counted.
const GOV_MAX_FRAME_US: u64 = 1_000_000;
/// The default share of the frame time the holds may take with frame generation
/// on (`FOOLERY_ANTILAG2_FG_MAX_SHARE`, percent; `0` or `off` disables the switch).
const GOV_DEFAULT_SHARE: f64 = 0.25;
/// The first cooldown; each further trip doubles it up to [`GOV_MAX_COOLDOWN_MS`].
const GOV_BASE_COOLDOWN_MS: u64 = 15_000;
const GOV_MAX_COOLDOWN_MS: u64 = 60_000;
/// Trips after which Anti-Lag 2 stays paused during frame generation for the run.
const GOV_MAX_TRIPS: u32 = 4;
/// Time without a trip after which one trip is forgiven.
const GOV_CALM_MS: u64 = 120_000;

/// While frame generation runs, Anti-Lag 2 stays paused until this time
/// ([`now_ms`]; 0: no cooldown).
static FG_CLAMP_COOLDOWN_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
/// The governor gave up: Anti-Lag 2 stays paused during frame generation.
static FG_GAVE_UP: AtomicBool = AtomicBool::new(false);
/// The last tick ([`frame_start`]), in microseconds since [`now_us`]'s epoch.
static LAST_TICK_US: AtomicU64 = AtomicU64::new(0);

fn epoch() -> std::time::Instant {
    static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
    *EPOCH.get_or_init(std::time::Instant::now)
}

fn now_ms() -> u64 {
    epoch().elapsed().as_millis() as u64
}

fn now_us() -> u64 {
    epoch().elapsed().as_micros() as u64
}

fn in_fg_cooldown(now: u64) -> bool {
    let until = FG_CLAMP_COOLDOWN_UNTIL_MS.load(Relaxed);
    until != 0 && now < until
}

/// `FOOLERY_ANTILAG2_FG_MAX_SHARE`: the share of the frame time the holds may
/// take (5 to 95 percent), `None` when the switch is off.
fn governor_share() -> Option<f64> {
    static SHARE: OnceLock<Option<f64>> = OnceLock::new();
    *SHARE.get_or_init(|| {
        let asked = std::env::var("FOOLERY_ANTILAG2_FG_MAX_SHARE").ok();
        let share = parse_governor_share(asked.as_deref());
        match share {
            Some(s) => tracing::info!(
                max_share_percent = format_args!("{:.0}", s * 100.0),
                "Anti-Lag 2: frame-generation safety switch armed (FOOLERY_ANTILAG2_FG_MAX_SHARE)"
            ),
            None => tracing::info!("Anti-Lag 2: frame-generation safety switch off (FOOLERY_ANTILAG2_FG_MAX_SHARE)"),
        }
        share
    })
}

fn parse_governor_share(value: Option<&str>) -> Option<f64> {
    let Some(text) = value.map(str::trim) else {
        return Some(GOV_DEFAULT_SHARE);
    };
    if ["0", "off", "false", "no"].iter().any(|v| text.eq_ignore_ascii_case(v)) {
        return None;
    }
    match text.trim_end_matches('%').parse::<f64>() {
        Ok(p) if (5.0..=95.0).contains(&p) => Some(p / 100.0),
        _ => Some(GOV_DEFAULT_SHARE),
    }
}

/// What the governor decided after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Verdict {
    Keep,
    /// Pause Anti-Lag 2 during frame generation for `cooldown_ms`.
    Trip { cooldown_ms: u64, trips: u32, share: f64, hold_ms: f64, frame_ms: f64 },
    /// Pause it during frame generation for the rest of the run.
    GiveUp { trips: u32, share: f64, hold_ms: f64, frame_ms: f64 },
}

/// The holds and frame times of the window being summed, and the trips so far.
#[derive(Debug, Default)]
struct Governor {
    window_start_ms: u64,
    hold_us: u64,
    frame_us: u64,
    ticks: u32,
    trips: u32,
    /// The last trip, or the last forgiven one ([`GOV_CALM_MS`]).
    last_trip_ms: u64,
}

impl Governor {
    /// One tick: Anti-Lag 2 held it `hold_us`, the frame before it took
    /// `frame_us` (tick to tick), at `now` ms, frame generation `fg`.
    fn note(&mut self, fg: bool, hold_us: u64, frame_us: u64, now: u64, max_share: f64) -> Verdict {
        if !fg {
            self.clear_window();
            return Verdict::Keep;
        }
        if self.trips > 0 && now.saturating_sub(self.last_trip_ms) >= GOV_CALM_MS {
            self.trips -= 1;
            self.last_trip_ms = now;
        }
        if frame_us == 0 || frame_us > GOV_MAX_FRAME_US {
            return Verdict::Keep;
        }
        // A window left from before a pause (a cooldown, a load) starts over.
        if self.ticks > 0 && now.saturating_sub(self.window_start_ms) > 2 * GOV_WINDOW_MS {
            self.clear_window();
        }
        if self.ticks == 0 {
            self.window_start_ms = now;
        }
        self.hold_us = self.hold_us.saturating_add(hold_us.min(frame_us));
        self.frame_us = self.frame_us.saturating_add(frame_us);
        self.ticks += 1;
        if now.saturating_sub(self.window_start_ms) < GOV_WINDOW_MS || self.ticks < GOV_MIN_TICKS {
            return Verdict::Keep;
        }
        let share = self.hold_us as f64 / self.frame_us.max(1) as f64;
        let hold_ms = self.hold_us as f64 / f64::from(self.ticks) / 1000.0;
        let frame_ms = self.frame_us as f64 / f64::from(self.ticks) / 1000.0;
        self.clear_window();
        if share < max_share {
            return Verdict::Keep;
        }
        self.trips += 1;
        self.last_trip_ms = now;
        if self.trips >= GOV_MAX_TRIPS {
            return Verdict::GiveUp { trips: self.trips, share, hold_ms, frame_ms };
        }
        let cooldown_ms = (GOV_BASE_COOLDOWN_MS << (self.trips - 1)).min(GOV_MAX_COOLDOWN_MS);
        Verdict::Trip { cooldown_ms, trips: self.trips, share, hold_ms, frame_ms }
    }

    fn clear_window(&mut self) {
        self.window_start_ms = 0;
        self.hold_us = 0;
        self.frame_us = 0;
        self.ticks = 0;
    }
}

static GOVERNOR: Mutex<Governor> =
    Mutex::new(Governor { window_start_ms: 0, hold_us: 0, frame_us: 0, ticks: 0, trips: 0, last_trip_ms: 0 });

/// The governor's share of a tick (title's update thread, [`frame_start`]).
fn govern(fg: bool, hold_us: u64, frame_us: u64) {
    let Some(max_share) = governor_share() else { return };
    let now = now_ms();
    let verdict = GOVERNOR.lock().unwrap_or_else(PoisonError::into_inner).note(fg, hold_us, frame_us, now, max_share);
    match verdict {
        Verdict::Keep => {}
        Verdict::Trip { cooldown_ms, trips, share, hold_ms, frame_ms } => {
            FG_CLAMP_COOLDOWN_UNTIL_MS.store(now.saturating_add(cooldown_ms), Relaxed);
            tracing::warn!(
                share_percent = format_args!("{:.0}", share * 100.0),
                hold_ms = format_args!("{hold_ms:.1}"),
                frame_ms = format_args!("{frame_ms:.1}"),
                trips,
                cooldown_s = cooldown_ms / 1000,
                "Anti-Lag 2: holds took too much of each frame with frame generation on; paused for the cooldown"
            );
        }
        Verdict::GiveUp { trips, share, hold_ms, frame_ms } => {
            FG_GAVE_UP.store(true, Relaxed);
            tracing::warn!(
                share_percent = format_args!("{:.0}", share * 100.0),
                hold_ms = format_args!("{hold_ms:.1}"),
                frame_ms = format_args!("{frame_ms:.1}"),
                trips,
                "Anti-Lag 2: holds kept taking too much of each frame with frame generation on; paused during frame generation for the rest of the run"
            );
        }
    }
}

/// Anti-Lag 2 stays active during frame generation when bound to AMD's FSR FG
/// swap-chain proxy (`PROXY_BOUND`), or when explicitly forced (`=force`).
/// On manual FG without a bound proxy, or while the safety switch holds it
/// back ([`govern`]: a cooldown, or for the rest of the run), it pauses
/// automatically to recover FPS.
fn paired() -> bool {
    match fg_pairing_mode() {
        FgPairing::Off => false,
        FgPairing::ProxyOnly => {
            PROXY_BOUND.load(Relaxed) && !FG_GAVE_UP.load(Relaxed) && !in_fg_cooldown(now_ms())
        }
        FgPairing::Force => true,
    }
}

pub(crate) fn mode_for(wanted: bool, generating: bool, paired: bool) -> u32 {
    if wanted && (!generating || paired) { MODE_ON } else { MODE_OFF }
}

fn api(make: bool) -> Option<&'static Api> {
    let loaded = if make {
        API.get_or_init(|| {
            let made = crate::host::host()
                .map(|h| h.device.clone())
                .ok_or_else(|| "no host device".to_owned())
                .and_then(|device| create(&device));
            match &made {
                Ok(_) => tracing::info!("Anti-Lag 2 initialized (FOOLERY_ANTILAG2=1)"),
                Err(why) => tracing::warn!("Anti-Lag 2 asked for, but not there: {why}"),
            }
            made
        })
    } else {
        API.get()?
    };
    loaded.as_ref().ok()
}

fn create(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Result<Api, String> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::core::s;
    type Create = unsafe extern "system" fn(outer: *mut c_void, riid: *const GUID, out: *mut *mut c_void) -> HRESULT;
    // SAFETY: plain lookups of a module the AMD driver loads with the device.
    let module = unsafe { GetModuleHandleA(s!("amdxc64.dll")) }.map_err(|_| "no amdxc64.dll (not an AMD driver)".to_owned())?;
    // SAFETY: as above.
    let proc = unsafe { GetProcAddress(module, s!("AmdExtD3DCreateInterface")) }
        .ok_or("the driver has no AmdExtD3DCreateInterface")?;
    // SAFETY: the driver's export, matching AMD Anti-Lag 2 SDK factory signature.
    let create: Create = unsafe { std::mem::transmute(proc) };
    let mut out = std::ptr::null_mut();
    // SAFETY: host device as outer IUnknown; `out` is local stack storage.
    let hr = unsafe { create(device.as_raw(), &IID_ANTI_LAG, &mut out) };
    if hr.is_err() || out.is_null() {
        return Err(format!("the driver gave no Anti-Lag 2 interface ({hr:?})"));
    }
    let api = Api(out, false, 0);
    // Start in MODE_OFF as the SDK's Initialize does; the first tick sets MODE_ON.
    let hr = api.set_mode(MODE_OFF);
    if hr.is_err() {
        return Err(format!("the driver refused Anti-Lag 2 initialization ({hr:?})"));
    }
    Ok(api)
}

/// Overlay status: `(asked, driver_available, paused_by_fg, paired_with_fg, updates)`.
pub(crate) fn status() -> (bool, bool, bool, bool, u64) {
    let ask = wanted();
    let driver_ok = ask && api(false).is_some();
    let fg = generating();
    if !fg {
        FG_CLAMP_COOLDOWN_UNTIL_MS.store(0, Relaxed);
    }
    let pair = paired();
    let paused = ask && driver_ok && fg && !pair;
    (ask, driver_ok, paused, fg && pair && GIVEN.load(Relaxed) == MODE_ON, UPDATES.load(Relaxed))
}

/// At the title's frame start (update thread, right before reading input):
/// updates mode on transitions and takes the driver's latency-reducing delay.
pub fn frame_start() {
    let wanted = wanted();
    if !wanted && GIVEN.load(Relaxed) != MODE_ON {
        return;
    }
    // Tick to tick: the frame time the governor compares the holds with.
    let tick = now_us();
    let last = LAST_TICK_US.swap(tick, Relaxed);
    let frame_us = if last == 0 { 0 } else { tick.saturating_sub(last) };
    let fg = generating();
    if !fg {
        FG_CLAMP_COOLDOWN_UNTIL_MS.store(0, Relaxed);
    }
    let pair = paired();
    let mode = mode_for(wanted, fg, pair);
    {
        let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
        let given = GIVEN.load(Relaxed);
        let Some(api) = api(wanted) else {
            return;
        };
        if given != mode {
            let hr = api.set_mode(mode);
            if hr.is_err() {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| tracing::warn!(?hr, mode, "Anti-Lag 2: driver refused mode change (said once)"));
                return;
            }
            if given != NONE || mode == MODE_ON {
                tracing::info!(
                    fg,
                    paired = pair,
                    "Anti-Lag 2 {}",
                    if mode == MODE_ON { "on" } else { "off (paused for frame generation)" }
                );
            }
            GIVEN.store(mode, Relaxed);
        }
    }
    if mode != MODE_ON {
        return;
    }
    if let Some(api) = api(false) {
        let t0 = std::time::Instant::now();
        let hr = api.delay();
        let waited_us = t0.elapsed().as_micros() as u64;
        if hr.is_ok() {
            UPDATES.fetch_add(1, Relaxed);
            // Only while paired with frame generation (`FOOLERY_ANTILAG2_FG=force` is left as asked).
            if fg_pairing_mode() == FgPairing::ProxyOnly {
                govern(fg, waited_us, frame_us);
            }
            record_delay(waited_us, fg);
        } else {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!(?hr, "Anti-Lag 2: driver refused tick delay (said once)"));
        }
    }
}

fn record_delay(waited_us: u64, fg: bool) {
    static TICKS: AtomicU64 = AtomicU64::new(0);
    static TOTAL_US: AtomicU64 = AtomicU64::new(0);
    static MAX_US: AtomicU64 = AtomicU64::new(0);
    static LAST_LOG: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    TICKS.fetch_add(1, Relaxed);
    TOTAL_US.fetch_add(waited_us, Relaxed);
    MAX_US.fetch_max(waited_us, Relaxed);
    if let Ok(mut last) = LAST_LOG.try_lock() {
        let now = std::time::Instant::now();
        let due = match *last {
            Some(prev) => now.duration_since(prev) >= std::time::Duration::from_secs(5),
            None => {
                *last = Some(now);
                false
            }
        };
        if due {
            *last = Some(now);
            let ticks = TICKS.swap(0, Relaxed);
            let total_us = TOTAL_US.swap(0, Relaxed);
            let max_us = MAX_US.swap(0, Relaxed);
            if ticks > 0 {
                let avg_ms = (total_us as f64) / (ticks as f64 * 1000.0);
                let max_ms = (max_us as f64) / 1000.0;
                tracing::info!(
                    ticks,
                    fg,
                    proxy_bound = PROXY_BOUND.load(Relaxed),
                    avg_delay_ms = format_args!("{avg_ms:.2}"),
                    max_delay_ms = format_args!("{max_ms:.2}"),
                    "Anti-Lag 2 pacing (5 s)"
                );
            }
        }
    }
}

fn running_paired() -> Option<&'static Api> {
    if crate::xefg::paces() {
        return None;
    }
    if GIVEN.load(Relaxed) != MODE_ON || !paired() {
        return None;
    }
    api(false)
}

/// Registers the process-static Anti-Lag 2 context with AMD's FidelityFX DX12
/// frame-generation swap-chain presenter so AMD emits frame-type markers
/// directly during `Present`. Eagerly initializes Anti-Lag 2 on frame 1 so
/// registration never misses the first tick.
pub(crate) fn bind_fsr_presenter(chain: &IDXGISwapChain3) -> bool {
    const KEY: GUID = GUID::from_u128(0x5083ae5b_8070_4fca_8ee5_3582dd367d13);
    #[repr(C)]
    struct PresenterData {
        context: *const Api,
        enabled: u8,
        padding: [u8; 7],
    }
    if !wanted() || fg_pairing_mode() == FgPairing::Off {
        return false;
    }
    // Eagerly create the driver interface so Frame #1 binds even before the first game tick.
    let Some(api) = api(true) else { return false };
    let data = PresenterData { context: api, enabled: 1, padding: [0; 7] };
    // SAFETY: DXGI copies `PresenterData`; `api` is process-static in `OnceLock`.
    let result = unsafe { chain.SetPrivateData(&KEY, size_of_val(&data) as u32, (&raw const data).cast()) };
    if result.is_ok() {
        PROXY_BOUND.store(true, Relaxed);
        tracing::info!("Anti-Lag 2: registered with AMD FSR frame-generation presenter");
        true
    } else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(?result, "Anti-Lag 2: AMD FSR presenter registration failed"));
        false
    }
}

pub(crate) fn unbind_fsr_presenter() {
    PROXY_BOUND.store(false, Relaxed);
}

/// SDK `MarkEndOfFrameRendering`: sent once the frame's rendering is submitted
/// and before presentation while paired with frame generation.
pub(crate) fn end_of_frame() {
    if let Some(api) = running_paired() {
        signal_said(api, SIGNAL_END_OF_FRAME, "end of frame");
    }
}

/// SDK `SetFrameGenFrameType`: sent just before manual presents while paired
/// with frame generation.
pub(crate) fn frame_type(interpolated: bool) {
    if let Some(api) = running_paired() {
        signal_said(api, frame_type_flags(interpolated), "frame type");
    }
}

fn frame_type_flags(interpolated: bool) -> u32 {
    SIGNAL_FG_FRAME_TYPE | if interpolated { IS_INTERPOLATED_FRAME } else { 0 }
}

fn signal_said(api: &Api, flags: u32, what: &str) {
    let hr = api.signal(flags);
    if hr.is_err() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(?hr, what, "Anti-Lag 2: driver refused frame-generation signal (said once)"));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GOV_BASE_COOLDOWN_MS, GOV_CALM_MS, GOV_DEFAULT_SHARE, GOV_MAX_COOLDOWN_MS, GOV_MAX_TRIPS, GOV_WINDOW_MS, Governor,
        IS_INTERPOLATED_FRAME, MODE_OFF, MODE_ON, SIGNAL_END_OF_FRAME, SIGNAL_FG_FRAME_TYPE, Verdict, frame_type_flags,
        mode_for, parse_governor_share,
    };

    /// Feeds `seconds` of ticks of `frame_ms` with holds of `hold_ms` from `start`;
    /// returns the verdicts that were not `Keep` and the time after the last tick.
    /// Ends with a tick without frame generation, as Anti-Lag 2 pausing after a
    /// trip leaves no half window behind.
    fn feed(g: &mut Governor, fg: bool, hold_ms: f64, frame_ms: f64, start: u64, seconds: u64) -> (Vec<Verdict>, u64) {
        let mut now = start;
        let mut out = Vec::new();
        let step = frame_ms.round().max(1.0) as u64;
        while now < start + seconds * 1000 {
            let v = g.note(fg, (hold_ms * 1000.0) as u64, (frame_ms * 1000.0) as u64, now, GOV_DEFAULT_SHARE);
            if v != Verdict::Keep {
                out.push(v);
            }
            now += step;
        }
        assert_eq!(g.note(false, 0, 0, now, GOV_DEFAULT_SHARE), Verdict::Keep);
        (out, now)
    }

    #[test]
    fn governor_trips_on_the_logged_lock_ups() {
        // Run 161854: 41-45 ms holds of 57 ms frames; run 171202: about 180 ms of 193 ms;
        // run 154123: 20-30 ms of 55-65 ms.
        for (hold, frame) in [(43.0, 57.0), (180.0, 193.0), (25.0, 60.0)] {
            let mut g = Governor::default();
            let (verdicts, _) = feed(&mut g, true, hold, frame, 1_000, 3);
            assert!(
                matches!(verdicts.first(), Some(Verdict::Trip { trips: 1, cooldown_ms, .. }) if *cooldown_ms == GOV_BASE_COOLDOWN_MS),
                "{hold}/{frame}: {verdicts:?}"
            );
        }
    }

    #[test]
    fn governor_keeps_the_stable_run() {
        // Run 155655 (FSR Quality): holds under 1 ms of about 30 ms frames.
        let mut g = Governor::default();
        let (verdicts, _) = feed(&mut g, true, 0.1, 30.0, 1_000, 60);
        assert!(verdicts.is_empty(), "{verdicts:?}");
    }

    #[test]
    fn governor_ignores_holds_without_frame_generation() {
        let mut g = Governor::default();
        let (verdicts, _) = feed(&mut g, false, 40.0, 50.0, 1_000, 10);
        assert!(verdicts.is_empty());
    }

    #[test]
    fn governor_backs_off_then_gives_up() {
        let mut g = Governor::default();
        let mut now = 1_000;
        let mut cooldowns = Vec::new();
        let mut gave_up = false;
        for _ in 0..GOV_MAX_TRIPS {
            let (verdicts, after) = feed(&mut g, true, 45.0, 57.0, now, (GOV_WINDOW_MS / 1000) + 1);
            now = after;
            match verdicts.first() {
                Some(Verdict::Trip { cooldown_ms, .. }) => cooldowns.push(*cooldown_ms),
                Some(Verdict::GiveUp { .. }) => gave_up = true,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(cooldowns, vec![15_000, 30_000, 60_000]);
        assert!(cooldowns.iter().all(|&c| c <= GOV_MAX_COOLDOWN_MS));
        assert!(gave_up);
    }

    #[test]
    fn governor_forgives_a_trip_after_calm() {
        let mut g = Governor::default();
        let (verdicts, now) = feed(&mut g, true, 45.0, 57.0, 1_000, 3);
        assert!(matches!(verdicts.first(), Some(Verdict::Trip { trips: 1, .. })));
        let (verdicts, now) = feed(&mut g, true, 0.1, 30.0, now, GOV_CALM_MS / 1000 + 1);
        assert!(verdicts.is_empty());
        let (verdicts, _) = feed(&mut g, true, 45.0, 57.0, now, 3);
        assert!(matches!(verdicts.first(), Some(Verdict::Trip { trips: 1, .. })), "{verdicts:?}");
    }

    #[test]
    fn governor_skips_ticks_further_apart_than_a_second() {
        let mut g = Governor::default();
        for i in 0..20 {
            assert_eq!(g.note(true, 900_000, 1_500_000, 1_000 + i * 1_500, GOV_DEFAULT_SHARE), Verdict::Keep);
        }
    }

    #[test]
    fn governor_share_parses() {
        assert_eq!(parse_governor_share(None), Some(GOV_DEFAULT_SHARE));
        assert_eq!(parse_governor_share(Some("off")), None);
        assert_eq!(parse_governor_share(Some("0")), None);
        assert_eq!(parse_governor_share(Some("40")), Some(0.4));
        assert_eq!(parse_governor_share(Some("40%")), Some(0.4));
        assert_eq!(parse_governor_share(Some("200")), Some(GOV_DEFAULT_SHARE));
    }

    #[test]
    fn antilag2_yields_to_framegen_unless_paired() {
        assert_eq!(mode_for(true, false, false), MODE_ON);
        assert_eq!(mode_for(true, true, false), MODE_OFF);
        assert_eq!(mode_for(true, true, true), MODE_ON);
        assert_eq!(mode_for(false, false, true), MODE_OFF);
        assert_eq!(mode_for(false, true, true), MODE_OFF);
    }

    #[test]
    fn frame_generation_signals_match_sdk_bitfield() {
        assert_eq!(SIGNAL_FG_FRAME_TYPE, 0b0000_0100);
        assert_eq!(IS_INTERPOLATED_FRAME, 0b0000_1000);
        assert_eq!(SIGNAL_END_OF_FRAME, 0b0010_0000);
        assert_eq!(frame_type_flags(true), 0b1100);
        assert_eq!(frame_type_flags(false), 0b0100);
    }
}
