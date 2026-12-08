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

fn fg_pairing_mode() -> FgPairing {
    static MODE: OnceLock<FgPairing> = OnceLock::new();
    *MODE.get_or_init(|| {
        match std::env::var("FOOLERY_ANTILAG2_FG").ok().as_deref().map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("force") => FgPairing::Force,
            Some("1" | "on" | "true" | "yes") => FgPairing::ProxyOnly,
            _ => FgPairing::Off,
        }
    })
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
    if crate::xefg::on() {
        return false;
    }
    wanted_env()
}

fn generating() -> bool {
    crate::dlssfg::generated_each() != 0 || crate::dlssfg::amd_presents_generated()
}

/// Anti-Lag 2 stays active during frame generation when bound to AMD's FSR FG
/// swap-chain proxy (`PROXY_BOUND`), or when explicitly forced (`=force`).
/// On manual FG without a bound proxy, it pauses automatically to prevent the
/// ~200 ms sleep-clamp feedback loop.
fn paired() -> bool {
    match fg_pairing_mode() {
        FgPairing::Off => false,
        FgPairing::ProxyOnly => PROXY_BOUND.load(Relaxed),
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
    let fg = generating();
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
    if crate::xefg::on() {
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
        IS_INTERPOLATED_FRAME, MODE_OFF, MODE_ON, SIGNAL_END_OF_FRAME, SIGNAL_FG_FRAME_TYPE,
        frame_type_flags, mode_for,
    };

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
