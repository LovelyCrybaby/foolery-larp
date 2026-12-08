//! AMD FSR frame generation (`FOOLERY_FSR_FG_PROXY=1` for AMD's native
//! replacement swap chain + Anti-Lag 2 pacing, with automatic fallback to
//! hand-driven generation when the proxy is off or unavailable).
//!
//! Runs FSR 4's ML frame generation (4.0.2) on RDNA 4 (RX 9000) or pins the
//! version named by `FOOLERY_FSR_FG_VERSION` (`4.0.2`, `4.0`, `3.1`), falling
//! back cleanly to 3.1 if AMD's swap chain refuses a newer effect version.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{
    ID3D12CommandQueue, ID3D12Fence, ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FULLSCREEN_DESC, IDXGIFactory, IDXGISwapChain3,
    IDXGISwapChain4,
};
use windows::core::Interface;

use crate::ffx::{self, Header, OK, Resource};

/// `FfxApiCreateContextFramegenerationFlags`.
const MOTION_VECTORS_AT_OUTPUT: u32 = 1 << 1;
const MOTION_VECTORS_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;
const HIGH_DYNAMIC_RANGE: u32 = 1 << 5;

/// `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`.
const NO_SWAP_CHAIN: u32 = 1 << 3;

/// `FFX_FRAMEGENERATION_VERSION`: the headers these descriptions are from (4.0.2).
const HEADERS_VERSION: u32 = make_version(4, 0, 2);

const fn make_version(major: u32, minor: u32, patch: u32) -> u32 {
    (major << 22) | (minor << 12) | patch
}

fn header_version() -> Result<u32, String> {
    let offered = ffx::versions(ffx::CREATE_FRAMEGENERATION);
    negotiate(offered.iter().map(|(_, name)| name.as_str()))
}

fn negotiate<'a>(offered: impl IntoIterator<Item = &'a str>) -> Result<u32, String> {
    let parsed: Vec<u32> = offered.into_iter().filter_map(parse_version).collect();
    if parsed.is_empty() {
        return Ok(HEADERS_VERSION);
    }
    parsed.iter().copied().filter(|&v| v <= HEADERS_VERSION).max().ok_or_else(|| {
        let list: Vec<String> = parsed.iter().map(|&v| version_name(v)).collect();
        format!(
            "the runtime offers frame generation {} only, all newer than our headers' {}",
            list.join(", "),
            version_name(HEADERS_VERSION)
        )
    })
}

fn version_name(v: u32) -> String {
    format!("{}.{}.{}", v >> 22, (v >> 12) & 0x3ff, v & 0xfff)
}

fn parse_version(name: &str) -> Option<u32> {
    let mut parts = name.split_whitespace().next()?.split('.').map(|p| p.parse::<u32>().ok());
    let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() {
        return None;
    }
    (major < 1024 && minor < 1024 && patch < 4096).then(|| make_version(major, minor, patch))
}

/// `FfxApiBackbufferTransferFunction`.
const TRANSFER_SRGB: u32 = 0;
const TRANSFER_PQ: u32 = 1;
const TRANSFER_SCRGB: u32 = 2;

/// `ffxCreateContextDescFrameGeneration`.
#[repr(C)]
struct CreateDesc {
    header: Header,
    flags: u32,
    display: [u32; 2],
    max_render: [u32; 2],
    format: u32,
}

/// `ffxCreateContextDescFrameGenerationVersion`.
#[repr(C)]
struct CreateVersion {
    header: Header,
    version: u32,
}

/// `ffxOverrideVersion`.
#[repr(C)]
struct OverrideVersion {
    header: Header,
    id: u64,
}

fn pinned_version() -> Option<(u64, String)> {
    static PINNED: std::sync::OnceLock<Option<(u64, String)>> = std::sync::OnceLock::new();
    PINNED
        .get_or_init(|| {
            let asked = std::env::var("FOOLERY_FSR_FG_VERSION").ok()?.trim().to_owned();
            if asked.is_empty() || asked.eq_ignore_ascii_case("default") {
                return None;
            }
            let offered = ffx::versions(ffx::CREATE_FRAMEGENERATION);
            let found = offered.iter().find(|(_, name)| name.contains(asked.as_str())).cloned();
            match &found {
                Some((_, name)) => tracing::info!(asked, version = %name, "FSR frame generation: version pinned by FOOLERY_FSR_FG_VERSION"),
                None => tracing::warn!(
                    asked,
                    offered = ?offered.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
                    "FSR frame generation: FOOLERY_FSR_FG_VERSION names no version the card offers; newest is taken"
                ),
            }
            found
        })
        .clone()
}

/// `ffxConfigureDescFrameGeneration`.
#[repr(C)]
struct Configure {
    header: Header,
    swap_chain: *mut c_void,
    present_callback: *const c_void,
    present_callback_context: *mut c_void,
    generation_callback: *const c_void,
    generation_callback_context: *mut c_void,
    enabled: bool,
    allow_async: bool,
    hudless: Resource,
    flags: u32,
    only_generated: bool,
    rect: [i32; 4],
    frame: u64,
}

/// `ffxConfigureDescFrameGenerationRegisterDistortionFieldResource`.
#[repr(C)]
struct RegisterDistortion {
    header: Header,
    resource: Resource,
}

const REGISTER_DISTORTION: u64 = 0x0002_0008;

/// `ffxDispatchDescFrameGenerationPrepareV2`.
#[repr(C)]
struct Prepare {
    header: Header,
    frame: u64,
    flags: u32,
    list: *mut c_void,
    render: [u32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    frame_ms: f32,
    reset: bool,
    near: f32,
    far: f32,
    fov: f32,
    meters: f32,
    depth: Resource,
    vectors: Resource,
    position: [f32; 3],
    up: [f32; 3],
    right: [f32; 3],
    forward: [f32; 3],
}

/// `ffxDispatchDescFrameGeneration`.
#[repr(C)]
struct Generate {
    header: Header,
    list: *mut c_void,
    picture: Resource,
    outputs: [Resource; 4],
    count: u32,
    reset: bool,
    transfer: u32,
    luminance: [f32; 2],
    rect: [i32; 4],
    frame: u64,
}

#[repr(C)]
#[derive(Default)]
struct MemoryUsage {
    total: u64,
    aliasable: u64,
}

#[repr(C)]
struct MemoryQuery {
    header: Header,
    usage: *mut MemoryUsage,
}

const _: () = {
    assert!(size_of::<Resource>() == 48);
    assert!(size_of::<CreateDesc>() == 40);
    assert!(size_of::<Configure>() == 144);
    assert!(size_of::<Prepare>() == 232);
    assert!(size_of::<Generate>() == 312);
};

pub(crate) fn flags(depth_inverted: bool, vectors_jittered: bool, vectors_at_output: bool, picture: DXGI_FORMAT) -> u32 {
    let mut flags = 0;
    for (on, flag) in [
        (depth_inverted, DEPTH_INVERTED),
        (vectors_jittered, MOTION_VECTORS_JITTERED),
        (vectors_at_output, MOTION_VECTORS_AT_OUTPUT),
        (hdr(picture), HIGH_DYNAMIC_RANGE),
    ] {
        if on {
            flags |= flag;
        }
    }
    flags
}

fn hdr(picture: DXGI_FORMAT) -> bool {
    picture == DXGI_FORMAT_R16G16B16A16_FLOAT
        || (picture == DXGI_FORMAT_R10G10B10A2_UNORM && crate::hdr::hdr_active())
}

fn transfer_and_luminance(picture: DXGI_FORMAT) -> (u32, [f32; 2]) {
    if picture == DXGI_FORMAT_R10G10B10A2_UNORM && crate::hdr::hdr_active() {
        (TRANSFER_PQ, [0.0, 10000.0])
    } else if picture == DXGI_FORMAT_R16G16B16A16_FLOAT {
        (TRANSFER_SCRGB, [0.0, 80.0])
    } else {
        (TRANSFER_SRGB, [0.0, 0.0])
    }
}

const CREATE_SWAP_CHAIN: u64 = 0x0003_0006;
const WAIT_FOR_PRESENTS: u64 = 0x0003_0007;
const SWAP_CHAIN_VERSION: u64 = 0x0003_000B;

#[repr(C)]
struct CreateSwapChain {
    header: Header,
    swap_chain: *mut *mut c_void,
    hwnd: HWND,
    desc: *const DXGI_SWAP_CHAIN_DESC1,
    fullscreen: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    factory: *mut c_void,
    queue: *mut c_void,
}
const _: () = assert!(size_of::<CreateSwapChain>() == 64);

/// `FOOLERY_FSR_FG_PROXY=1`: use AMD's FidelityFX Frame-Generation replacement
/// swap chain (enables smooth AMD presentation + native Anti-Lag 2 pairing).
pub(crate) fn proxy_requested() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        std::env::var("FOOLERY_FSR_FG_PROXY")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
    })
}

/// AMD FidelityFX Frame-Generation swap-chain proxy.
pub(crate) struct Proxy {
    handle: ffx::Context,
    queue: ID3D12CommandQueue,
    configured: Option<(Arc<Context>, u64)>,
    pub(crate) markers_bound: bool,
}

// SAFETY: accessed under `Host::presenter` lock; AMD synchronizes its own present thread.
unsafe impl Send for Proxy {}

impl Proxy {
    pub(crate) fn make(
        factory: &IDXGIFactory,
        queue: &ID3D12CommandQueue,
        hwnd: HWND,
        desc: &DXGI_SWAP_CHAIN_DESC1,
    ) -> Result<(IDXGISwapChain3, Self), String> {
        ffx::prepare()?;
        let api = ffx::api().ok_or("no AMD FidelityFX runtime")?;
        let offered = ffx::versions(CREATE_SWAP_CHAIN);
        // Mature 3.1 swap-chain presenter by default (avoids a reported RDNA 4
        // device removal on the 4.0 presenter while still running FSR 4.0.2 ML FG).
        let asked = std::env::var("FOOLERY_FSR_FG_SWAPCHAIN_VERSION")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("default"));
        tracing::info!(
            offered = ?offered.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
            asked = ?asked,
            "FSR frame generation: AMD swap chain versions"
        );
        let found = asked
            .as_deref()
            .and_then(|a| offered.iter().find(|(_, name)| name.contains(a)))
            .or_else(|| offered.iter().find(|(_, name)| name.starts_with("3.1.")));
        let Some((id, name)) = found else {
            return Err(format!("AMD's 3.1 swap chain is unavailable; offered {offered:?}"));
        };
        let mut version = CreateVersion { header: Header::new(SWAP_CHAIN_VERSION), version: make_version(4, 0, 0) };
        let mut pin = OverrideVersion { header: Header { kind: ffx::OVERRIDE_VERSION, next: &mut version.header }, id: *id };
        let mut raw = std::ptr::null_mut();
        let mut create = CreateSwapChain {
            header: Header { kind: CREATE_SWAP_CHAIN, next: &mut pin.header },
            swap_chain: &mut raw,
            hwnd,
            desc,
            fullscreen: std::ptr::null(),
            factory: factory.as_raw(),
            queue: queue.as_raw(),
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: live factory, window, queue, and descriptors for the duration of this call.
        let result = unsafe { (api.create)(&mut handle, &mut create.header, std::ptr::null()) };
        let proxy = Self { handle, queue: queue.clone(), configured: None, markers_bound: false };
        // SAFETY: SDK returns one owned COM reference in `raw`.
        let chain = (!raw.is_null()).then(|| unsafe { IDXGISwapChain4::from_raw(raw) });
        if result != OK || handle.is_null() || chain.is_none() {
            return Err(format!("creating AMD's swap chain returned FidelityFX {result}"));
        }
        let chain = chain.unwrap().cast::<IDXGISwapChain3>().map_err(|e| e.to_string())?;
        tracing::info!(version = %name, "FSR frame generation: AMD swap chain created");
        Ok((chain, proxy))
    }

    pub(crate) fn signal_after_present(&self, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        // SAFETY: proxy's graphics queue is live and caller owns the fence.
        unsafe { self.queue.Signal(fence, value) }
    }

    pub(crate) fn disable(&mut self, chain: &IDXGISwapChain3) {
        let Some((effect, frame)) = self.configured.as_ref() else { return };
        let Some(api) = ffx::api() else { return };
        // SAFETY: proxy and effect are live; drains outstanding presents.
        let result = unsafe { (api.dispatch)(&mut self.handle, &Header::new(WAIT_FOR_PRESENTS)) };
        if result != OK {
            tracing::warn!(result, "FSR frame generation: waiting for AMD presents failed");
        }
        let off = Configure {
            header: Header::new(ffx::CONFIGURE_FRAMEGENERATION),
            swap_chain: chain.as_raw(),
            present_callback: std::ptr::null(),
            present_callback_context: std::ptr::null_mut(),
            generation_callback: std::ptr::null(),
            generation_callback_context: std::ptr::null_mut(),
            enabled: false,
            allow_async: false,
            hudless: Resource::NONE,
            flags: 0,
            only_generated: false,
            rect: [0; 4],
            frame: *frame,
        };
        let mut handle = effect.handle;
        // SAFETY: effect is live; `off` lives through the call.
        let result = unsafe { (api.configure)(&mut handle, &off.header) };
        if result != OK {
            tracing::warn!(result, "FSR frame generation: disabling AMD presentation failed");
        } else {
            self.configured = None;
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        if self.markers_bound {
            crate::antilag::unbind_fsr_presenter();
        }
        if let Some(api) = ffx::api().filter(|_| !self.handle.is_null()) {
            // SAFETY: owned SDK swap-chain context.
            unsafe { (api.destroy)(&mut self.handle, std::ptr::null()) };
        }
    }
}

unsafe extern "C" fn generation_callback(params: *mut Header, effect: *mut c_void) -> u32 {
    let Some(api) = ffx::api() else { return ffx::ERROR };
    let mut effect = effect;
    // SAFETY: SDK supplies `params`; `Proxy::configured` keeps `effect` alive.
    let result = unsafe { (api.dispatch)(&mut effect, params) };
    if result == OK {
        crate::dlssfg::amd_generated();
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::info!("FSR frame generation: AMD swap chain dispatched its first generated frame"));
    } else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(result, "FSR frame generation: AMD swap-chain generation failed"));
    }
    result
}

/// A frame generation context of the runtime's.
pub(crate) struct Context {
    handle: ffx::Context,
    next: AtomicU64,
    pub(crate) provider: String,
    pub(crate) memory: u64,
    /// Its passes that are ours ([`crate::fgcar`]).
    pub(crate) patched: crate::fgcar::swap::Passes,
}

// SAFETY: runtime handle used under `crate::dlssfg`'s lock.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        let Some(api) = ffx::api() else { return };
        // SAFETY: context created by runtime.
        let result = unsafe { (api.destroy)(&mut self.handle, std::ptr::null()) };
        if result != OK {
            tracing::warn!(result, "FSR frame generation: context could not be destroyed");
        }
    }
}

/// What one generation is given.
pub(crate) struct Frame<'a> {
    pub swap_chain: *mut c_void,
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    pub picture: &'a ID3D12Resource,
    pub output: Option<&'a ID3D12Resource>,
    pub size: [u32; 2],
    pub format: DXGI_FORMAT,
    pub render: [u32; 2],
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub planes: [f32; 2],
    pub fov: f32,
    pub frame_ms: f32,
    pub present_ms: f32,
    pub reset: bool,
    pub position: [f32; 3],
    pub up: [f32; 3],
    pub right: [f32; 3],
    pub forward: [f32; 3],
    pub hudless: Option<(&'a ID3D12Resource, u32)>,
    /// The car's marks ([`crate::fgcar`]), in a non-pixel shader read state.
    pub distortion: Option<&'a ID3D12Resource>,
}

impl Context {
    pub(crate) fn make(
        size: [u32; 2],
        format: DXGI_FORMAT,
        render: [u32; 2],
        flags: u32,
        with_proxy: bool,
    ) -> Result<Context, String> {
        let api = ffx::api().ok_or("no FidelityFX runtime")?;
        let named = header_version()?;
        let create = |pin: Option<u64>| -> Result<(u32, ffx::Context), String> {
            let mut backend = ffx::backend().ok_or("no host device")?;
            let mut over = OverrideVersion {
                header: Header { kind: ffx::OVERRIDE_VERSION, next: &mut backend.header },
                id: pin.unwrap_or(0),
            };
            let after: *mut Header = if pin.is_some() { &mut over.header } else { &mut backend.header };
            let mut version = CreateVersion {
                header: Header { kind: ffx::CREATE_FRAMEGENERATION_VERSION, next: after },
                version: named,
            };
            let mut desc = CreateDesc {
                header: Header { kind: ffx::CREATE_FRAMEGENERATION, next: &mut version.header },
                flags,
                display: size,
                max_render: render,
                format: ffx::surface_format(format),
            };
            let mut handle: ffx::Context = std::ptr::null_mut();
            // SAFETY: chain of descriptors lives through the call.
            let result = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
            Ok((result, handle))
        };
        let offered = ffx::versions(ffx::CREATE_FRAMEGENERATION);
        let proxy_fallback = if with_proxy {
            Some(
                offered
                    .iter()
                    .find(|(_, name)| name.starts_with("3.1."))
                    .cloned()
                    .ok_or("no AMD 3.1 frame-generation effect for AMD swap chain")?,
            )
        } else {
            None
        };
        let rdna4_default = if with_proxy && crate::amdgen::host_is_rdna4() {
            offered.iter().find(|(_, name)| name.starts_with("4.0.")).cloned()
        } else {
            None
        };
        let pinned = if with_proxy {
            pinned_version().or(rdna4_default).or_else(|| proxy_fallback.clone())
        } else {
            pinned_version()
        };
        let make = || -> Result<(u32, ffx::Context), String> {
            let (mut result, mut handle) = create(pinned.as_ref().map(|(id, _)| *id))?;
            if result != OK || handle.is_null() {
                if !with_proxy && pinned.is_some() {
                    tracing::warn!(result, "FSR frame generation: pinned version refused; trying newest");
                    (result, handle) = create(None)?;
                } else if let (Some((asked_id, asked)), Some((id, name))) = (&pinned, &proxy_fallback) {
                    if asked_id != id {
                        tracing::warn!(
                            result,
                            asked = %asked,
                            fallback = %name,
                            "FSR frame generation: AMD swap chain refused pinned effect; falling back to 3.1"
                        );
                        (result, handle) = create(Some(*id))?;
                    }
                }
            } else if let (true, Some((_, name))) = (with_proxy, &pinned) {
                tracing::info!(version = %name, "FSR frame generation: effect made for AMD swap chain");
            }
            Ok((result, handle))
        };
        let wanted = crate::fgcar::wanted();
        let host = crate::host::host().filter(|_| wanted.any());
        let (made, swapped) = match host {
            Some(host) => crate::fgcar::swap::creating(&host.device, flags & DEPTH_INVERTED != 0, wanted, make),
            None => (make(), Default::default()),
        };
        let (result, mut handle) = made?;
        if result != OK || handle.is_null() {
            return Err(format!("the context could not be made (FidelityFX {result})"));
        }
        let provider = ffx::provider(&mut handle).unwrap_or_else(|| "?".to_owned());
        let mut usage = MemoryUsage::default();
        let mut query = MemoryQuery { header: Header::new(ffx::QUERY_FRAMEGENERATION_GPU_MEMORY_USAGE), usage: &mut usage };
        // SAFETY: live context; writes GPU memory usage.
        let memory = if unsafe { (api.query)(&mut handle, &mut query.header) } == OK { usage.total } else { 0 };
        if host.is_some() {
            let shadow = crate::fgcar::shadow_on();
            if swapped.interpolation && (swapped.disocclusion || !wanted.car) {
                tracing::info!(provider, ?wanted, shadow, "FSR frame generation fixes: AMD's passes swapped for ours");
            } else if provider.starts_with("3.1.") {
                tracing::warn!(provider, ?wanted, ?swapped, "FSR frame generation fixes: AMD's 3.1 passes not found; off");
            } else {
                tracing::info!(provider, "FSR frame generation fixes: FSR 4 ML generator left untouched (car/shadow pass swaps apply to FSR 3.1)");
            }
        }
        Ok(Context { handle, next: AtomicU64::new(0), provider, memory, patched: swapped })
    }

    pub(crate) fn generate(
        self: &Arc<Self>,
        list: &ID3D12GraphicsCommandList,
        f: &Frame,
        proxy: Option<&mut Proxy>,
    ) -> Result<(), String> {
        let api = ffx::api().ok_or("no FidelityFX runtime")?;
        if proxy
            .as_ref()
            .and_then(|p| p.configured.as_ref())
            .is_some_and(|(active, _)| !Arc::ptr_eq(active, self))
        {
            return Err("previous AMD presentation context is still attached".to_owned());
        }
        let frame = self.next.fetch_add(1, Relaxed);
        let rect = [0, 0, f.size[0] as i32, f.size[1] as i32];
        let mut handle = self.handle;
        let on_proxy = proxy.is_some();
        let flags = if on_proxy { 0 } else { NO_SWAP_CHAIN };
        let frame_ms = if f.frame_ms.is_finite() && f.frame_ms > 0.0 {
            f.frame_ms
        } else if f.present_ms.is_finite() && f.present_ms > 0.0 {
            f.present_ms
        } else {
            33.33
        };
        let mut distortion = f.distortion.map(|field| RegisterDistortion {
            header: Header::new(REGISTER_DISTORTION),
            resource: ffx::resource(field, ffx::STATE_COMPUTE_READ),
        });
        let mut configure = Configure {
            header: Header::new(ffx::CONFIGURE_FRAMEGENERATION),
            swap_chain: f.swap_chain,
            present_callback: std::ptr::null(),
            present_callback_context: std::ptr::null_mut(),
            generation_callback: if on_proxy { generation_callback as *const c_void } else { std::ptr::null() },
            generation_callback_context: if on_proxy { handle } else { std::ptr::null_mut() },
            enabled: true,
            allow_async: false,
            hudless: f.hudless.map_or(Resource::NONE, |(t, state)| ffx::resource(t, state)),
            flags,
            only_generated: false,
            rect,
            frame,
        };
        if let Some(d) = &mut distortion {
            configure.header.next = &mut d.header;
        }
        // SAFETY: live context and `configure` (and optional `distortion`) live through the call.
        let result = unsafe { (api.configure)(&mut handle, &configure.header) };
        if result != OK {
            return Err(format!("configuring returned FidelityFX {result}"));
        }
        if let Some(proxy) = proxy {
            proxy.configured = Some((self.clone(), frame));
        }
        let prepare = Prepare {
            header: Header::new(ffx::DISPATCH_FRAMEGENERATION_PREPARE_V2),
            frame,
            flags,
            list: list.as_raw(),
            render: f.render,
            jitter: f.jitter,
            vectors_scale: f.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
            frame_ms,
            reset: f.reset,
            near: f.planes[0],
            far: f.planes[1],
            fov: f.fov,
            meters: 0.0,
            depth: ffx::resource(f.depth, ffx::STATE_COMPUTE_READ),
            vectors: ffx::resource(f.vectors, ffx::STATE_COMPUTE_READ),
            position: f.position,
            up: f.up,
            right: f.right,
            forward: f.forward,
        };
        // SAFETY: open list and live textures.
        let result = unsafe { (api.dispatch)(&mut handle, &prepare.header) };
        if result != OK {
            return Err(format!("the preparation returned FidelityFX {result}"));
        }
        if on_proxy {
            return Ok(());
        }
        let mut outputs = [Resource::NONE; 4];
        let output = f.output.ok_or("no frame-generation output texture")?;
        outputs[0] = ffx::resource(output, ffx::STATE_UNORDERED_ACCESS);
        let (transfer, luminance) = transfer_and_luminance(f.format);
        let generate = Generate {
            header: Header::new(ffx::DISPATCH_FRAMEGENERATION),
            list: list.as_raw(),
            picture: ffx::resource(f.picture, ffx::STATE_COMPUTE_READ),
            outputs,
            count: 1,
            reset: f.reset,
            transfer,
            luminance,
            rect,
            frame,
        };
        // SAFETY: as above.
        let result = unsafe { (api.dispatch)(&mut handle, &generate.header) };
        if result != OK {
            return Err(format!("the generation returned FidelityFX {result}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{HEADERS_VERSION, make_version, negotiate, parse_version};

    #[test]
    fn negotiates_newest_offered_version_within_headers() {
        let v = make_version;
        assert_eq!(parse_version("4.0.2 *"), Some(HEADERS_VERSION));
        assert_eq!(negotiate(["4.0.2 *", "3.1.6"]), Ok(HEADERS_VERSION));
        assert_eq!(negotiate(["5.0.0 *", "4.0.1"]), Ok(v(4, 0, 1)));
        assert_eq!(negotiate(["5.0.0 *", "3.1.6"]), Ok(v(3, 1, 6)));
    }

    #[test]
    #[ignore = "requires an AMD GPU with FidelityFX DLLs and Anti-Lag 2 driver"]
    fn amd_proxy_and_antilag2_live() {
        use std::sync::Arc;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        use windows::Win32::Graphics::Dxgi::*;
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::{Interface, w};

        let host = crate::host::host().expect("D3D12 host");
        assert!(host.is_amd(), "requires AMD GPU");
        let factory: IDXGIFactory = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }.unwrap();
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("FSR4 Proxy + Anti-Lag 2 Smoke"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: 640,
            Height: 480,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        unsafe {
            let queue: ID3D12CommandQueue = host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let (chain, mut proxy) = super::Proxy::make(&factory, &queue, hwnd, &desc).expect("Proxy::make");
            let effect = Arc::new(
                super::Context::make([640, 480], desc.Format, [640, 480], 0, true).expect("Context::make"),
            );
            println!(
                "LIVE_TEST: is_rdna4={} effect.provider={} patched={:?} memory={}MB",
                crate::amdgen::host_is_rdna4(),
                effect.provider,
                effect.patched,
                effect.memory >> 20
            );

            proxy.markers_bound = crate::antilag::bind_fsr_presenter(&chain);
            println!("LIVE_TEST: antilag_bound={} status_before={:?}", proxy.markers_bound, crate::antilag::status());
            assert!(proxy.markers_bound, "Anti-Lag 2 failed to bind to AMD FSR swap chain");

            let texture = |format| {
                let resource_desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: 640,
                    Height: 480,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    ..Default::default()
                };
                let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
                let mut resource = None;
                host.device
                    .CreateCommittedResource(
                        &heap,
                        D3D12_HEAP_FLAG_NONE,
                        &resource_desc,
                        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                        None,
                        &mut resource,
                    )
                    .unwrap();
                resource.unwrap()
            };
            let depth = texture(DXGI_FORMAT_R32_FLOAT);
            let vectors = texture(DXGI_FORMAT_R16G16_FLOAT);
            let mut in_flight = Vec::new();
            for index in 0..4 {
                crate::antilag::frame_start();
                let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
                let list: ID3D12GraphicsCommandList = host
                    .device
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                    .unwrap();
                let picture = chain.GetBuffer::<ID3D12Resource>(chain.GetCurrentBackBufferIndex()).unwrap();
                let frame = super::Frame {
                    swap_chain: chain.as_raw(),
                    depth: &depth,
                    vectors: &vectors,
                    picture: &picture,
                    output: None,
                    size: [640, 480],
                    format: desc.Format,
                    render: [640, 480],
                    jitter: [0.0; 2],
                    vectors_scale: [1.0; 2],
                    planes: [0.1, 1000.0],
                    fov: 1.0,
                    frame_ms: 16.667,
                    present_ms: 16.667,
                    reset: index == 0,
                    position: [0.0; 3],
                    up: [0.0, 1.0, 0.0],
                    right: [1.0, 0.0, 0.0],
                    forward: [0.0, 0.0, 1.0],
                    hudless: None,
                    distortion: None,
                };
                effect.generate(&list, &frame, Some(&mut proxy)).expect("effect.generate");
                list.Close().unwrap();
                queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
                crate::antilag::end_of_frame();
                chain.Present(0, DXGI_PRESENT(0)).ok().expect("Present");
                in_flight.push((allocator, list));
            }
            let al_status = crate::antilag::status();
            let amd_gen = crate::dlssfg::amd_presents_generated();
            println!("LIVE_TEST: antilag_status_after={al_status:?} amd_presents_generated={amd_gen}");
            proxy.disable(&chain);
            assert!(amd_gen, "AMD swap chain never dispatched an interpolated frame!");
            assert!(al_status.1 && al_status.3 && al_status.4 > 0, "Anti-Lag 2 not active+paired: {al_status:?}");
            drop((in_flight, chain, proxy));
            let _ = DestroyWindow(hwnd);
        }
    }
}
