//! The car fix for FSR 4 frame generation (`FOOLERY_FG4_CAR_FIX`, on by
//! default): a pass of ours on the generated frame, after AMD has written it
//! (`post.hlsl`).
//!
//! FSR 3.1's fix swaps AMD's interpolation passes for patched builds
//! ([`super::swap`]); FSR 4's generator is a machine-learned model in a signed
//! DLL, which cannot be patched. So the car's mark ([`super::mask`]) is kept
//! for the frame ([`keep`], on the host's list, when the frame is handed to
//! AMD) and, once AMD has generated the frame in between ([`apply`]: on AMD's
//! list in the swap chain's generation callback, or on ours without AMD's swap
//! chain), the generated colour around the car, the road it uncovers and its
//! shadow leans toward the real frame's.
//!
//! Anything missing (a format the host cannot write, no mark kept for the
//! frame, an unknown state) leaves the generated frame as AMD made it.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::transition;

const SOURCE: &str = include_str!("post.hlsl");

/// t0-t2: field, real, generated copy; u0: out.
const TABLE: u32 = 4;
const SRVS: u32 = 3;
const TABLES: u32 = 32;
/// Marks kept for frames not yet generated.
const KEPT: usize = 4;
/// Copies of generated frames, in turn.
const COPIES: usize = 3;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

#[repr(C)]
#[derive(Clone, Copy)]
struct Settings {
    out: [u32; 2],
    field: [u32; 2],
    real: [u32; 2],
    unit: f32,
    body: f32,
    zone: f32,
    pad: [f32; 3],
}
const SETTINGS: u32 = (size_of::<Settings>() / 4) as u32;
const _: () = assert!(size_of::<Settings>() == 48);

/// Whether the fix is on (`FOOLERY_FG4_CAR_FIX`, default on).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("FOOLERY_FG4_CAR_FIX")
            .map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
        tracing::info!(
            on,
            body = strength(),
            "FSR 4 frame generation car fix (FOOLERY_FG4_CAR_FIX, FOOLERY_FG4_CAR_STRENGTH): the generated frame leans to the real one around vehicles, uncovered road and the car's shadow"
        );
        on
    })
}

/// Whether a mark has been kept: the swap chain's callback looks no further otherwise.
pub(crate) fn kept() -> bool {
    on() && RING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|r| r.marks.iter().any(|(f, _)| f.is_some()))
}

/// How far a body pixel leans to the real frame (`FOOLERY_FG4_CAR_STRENGTH`, 0 to 1, default 0.85).
fn strength() -> f32 {
    static S: OnceLock<f32> = OnceLock::new();
    *S.get_or_init(|| {
        std::env::var("FOOLERY_FG4_CAR_STRENGTH")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(0.85, |v| v.clamp(0.0, 1.0))
    })
}

struct Shared {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

fn shared(device: &ID3D12Device) -> Option<&'static Shared> {
    static SHARED: OnceLock<Option<Shared>> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            Shared::new(device)
                .inspect_err(|e| tracing::warn!("FSR 4 frame generation car fix: off ({e})"))
                .ok()
        })
        .as_ref()
}

impl Shared {
    fn new(device: &ID3D12Device) -> Result<Shared, String> {
        let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: count,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: at,
        };
        let ranges = [
            range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, SRVS, 0),
            range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, TABLE - SRVS, SRVS),
        ];
        let params = [
            crate::host::root_param_constants(0, SETTINGS),
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let root = crate::host::root_signature_from_params(device, &params)
            .map_err(|e| format!("its root signature ({e})"))?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: plain creation.
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: TABLE * TABLES,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .map_err(|e| format!("its heap ({e})"))?;
        let code = crate::host::compile(SOURCE, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .map_err(|e| format!("its pass did not compile ({e})"))?;
        // SAFETY: the description points at the live code and root signature through the call.
        let pipeline = unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })
        }
        .map_err(|e| format!("its pipeline ({e})"))?;
        // SAFETY: plain queries of a live heap and device.
        unsafe {
            Ok(Shared {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                root,
                pipeline,
                next: AtomicU32::new(0),
            })
        }
    }
}

/// Marks kept by frame, and copies of generated frames.
#[derive(Default)]
struct Ring {
    size: [u32; 2],
    marks: Vec<(Option<u64>, ID3D12Resource)>,
    next_mark: usize,
    copy_desc: Option<(u64, u32, DXGI_FORMAT)>,
    copies: Vec<ID3D12Resource>,
    next_copy: usize,
    /// Textures of an earlier size, kept: a list in flight may name them.
    retired: Vec<ID3D12Resource>,
}

// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Ring {}

static RING: Mutex<Option<Ring>> = Mutex::new(None);

fn texture(width: u64, height: u32, format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.max(1),
        Height: height.max(1),
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    crate::dlssfg::texture(&desc, state)
}

/// The typed format a view of `format` is made in (a UAV takes no sRGB).
fn typed(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_TYPELESS | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_TYPELESS | DXGI_FORMAT_R10G10B10A2_UNORM => DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        _ => return None,
    })
}

/// Whether the host can store to `format` through a typed unordered access view.
fn writable(device: &ID3D12Device, format: DXGI_FORMAT) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: format, ..Default::default() };
    // SAFETY: a plain query into a struct of its size.
    let asked = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut support).cast(), size_of_val(&support) as u32)
    };
    asked.is_ok()
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
        && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0
}

/// `FfxApiResourceState` bits as a D3D12 state, where they name one.
pub(crate) fn state_of(ffx_state: u32) -> Option<D3D12_RESOURCE_STATES> {
    Some(match ffx_state {
        0 | 0x1 | 0x80 => D3D12_RESOURCE_STATE_COMMON,
        0x2 => D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        0x4 => D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        0x8 => D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        0xc => D3D12_RESOURCE_STATES(
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0,
        ),
        0x10 => D3D12_RESOURCE_STATE_COPY_SOURCE,
        0x20 => D3D12_RESOURCE_STATE_COPY_DEST,
        0x14 => D3D12_RESOURCE_STATE_GENERIC_READ,
        0x100 => D3D12_RESOURCE_STATE_RENDER_TARGET,
        _ => return None,
    })
}

/// Keeps a copy of this frame's car mark (`field`, in [`REST`], render size)
/// for frame `frame`'s generation, recorded into `list`.
pub(crate) fn keep(list: &ID3D12GraphicsCommandList, field: &ID3D12Resource, frame: u64) {
    // SAFETY: a live resource.
    let desc = unsafe { field.GetDesc() };
    let size = [desc.Width as u32, desc.Height];
    let mut guard = RING.lock().unwrap_or_else(|e| e.into_inner());
    let ring = guard.get_or_insert_with(Ring::default);
    if ring.size != size || ring.marks.is_empty() {
        let old: Vec<_> = ring.marks.drain(..).map(|(_, t)| t).collect();
        ring.retired.extend(old);
        for _ in 0..KEPT {
            let Some(t) = texture(desc.Width, desc.Height, desc.Format, D3D12_RESOURCE_FLAG_NONE, REST) else {
                ring.marks.clear();
                return;
            };
            ring.marks.push((None, t));
        }
        ring.size = size;
        ring.next_mark = 0;
    }
    let slot = ring.next_mark % ring.marks.len();
    ring.next_mark = ring.next_mark.wrapping_add(1);
    let (kept_for, kept) = &mut ring.marks[slot];
    *kept_for = Some(frame);
    // SAFETY: an open list; both textures live (ours kept by the ring).
    unsafe {
        list.ResourceBarrier(&[
            transition(field, REST, D3D12_RESOURCE_STATE_COPY_SOURCE),
            transition(kept, REST, D3D12_RESOURCE_STATE_COPY_DEST),
        ]);
        list.CopyResource(&*kept, field);
        list.ResourceBarrier(&[
            transition(field, D3D12_RESOURCE_STATE_COPY_SOURCE, REST),
            transition(kept, D3D12_RESOURCE_STATE_COPY_DEST, REST),
        ]);
    }
}

/// The mark kept for `frame`, or the latest one kept.
fn mark_for(ring: &Ring, frame: u64) -> Option<ID3D12Resource> {
    ring.marks
        .iter()
        .find(|(f, _)| *f == Some(frame))
        .or_else(|| {
            let n = ring.marks.len();
            (n > 0).then(|| &ring.marks[(ring.next_mark + n - 1) % n]).filter(|(f, _)| f.is_some())
        })
        .map(|(_, t)| t.clone())
}

/// Corrects the generated frame `out` (in `out_state`) recorded into `list`
/// just after AMD's generation, against the real frame `real` (in
/// `real_state`) and the mark kept for `frame`. Both are put back in their
/// states.
pub(crate) fn apply(
    list: &ID3D12GraphicsCommandList,
    real: &ID3D12Resource,
    real_state: D3D12_RESOURCE_STATES,
    out: &ID3D12Resource,
    out_state: D3D12_RESOURCE_STATES,
    frame: u64,
) {
    if !on() {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let device = &host.device;
    let Some(pass) = shared(device) else { return };
    // SAFETY: live resources.
    let (out_desc, real_desc) = unsafe { (out.GetDesc(), real.GetDesc()) };
    let (Some(out_format), Some(real_format)) = (typed(out_desc.Format), typed(real_desc.Format)) else {
        said_once(format_args!("formats {} / {} not handled", out_desc.Format.0, real_desc.Format.0));
        return;
    };
    if !out_desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) || !writable(device, out_format) {
        said_once(format_args!("the generated frame (format {}) cannot be written by a shader", out_desc.Format.0));
        return;
    }
    let (field, field_size, copy) = {
        let mut guard = RING.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ring) = guard.as_mut() else { return };
        let Some(field) = mark_for(ring, frame) else { return };
        let wanted = (out_desc.Width, out_desc.Height, out_desc.Format);
        if ring.copy_desc != Some(wanted) || ring.copies.is_empty() {
            let old: Vec<_> = ring.copies.drain(..).collect();
            ring.retired.extend(old);
            for _ in 0..COPIES {
                let Some(t) = texture(out_desc.Width, out_desc.Height, out_desc.Format, D3D12_RESOURCE_FLAG_NONE, REST) else {
                    ring.copies.clear();
                    return;
                };
                ring.copies.push(t);
            }
            ring.copy_desc = Some(wanted);
        }
        let copy = ring.copies[ring.next_copy % ring.copies.len()].clone();
        ring.next_copy = ring.next_copy.wrapping_add(1);
        (field, ring.size, copy)
    };
    let settings = Settings {
        out: [out_desc.Width as u32, out_desc.Height],
        field: field_size,
        real: [real_desc.Width as u32, real_desc.Height],
        unit: super::field_unit(field_size),
        body: strength(),
        zone: strength() * 0.75,
        pad: [0.0; 3],
    };
    let slot = pass.next.fetch_add(1, Relaxed) % TABLES * TABLE;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let srv = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: out_format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    };
    let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
    let uav_state = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    // The barriers that move `t` from `from` to `to` (none where they match).
    let moved = |t: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES| {
        (from != to).then(|| transition(t, from, to))
    };
    // SAFETY: an open list; slots of our heap; live textures (ours kept by the
    // ring, the caller's alive through the list's run); our root signature and
    // pipeline live for the process; constants of the root signature's count.
    unsafe {
        device.CreateShaderResourceView(&field, Some(&srv(DXGI_FORMAT_R16G16_FLOAT)), cpu(0));
        device.CreateShaderResourceView(real, Some(&srv(real_format)), cpu(1));
        device.CreateShaderResourceView(&copy, Some(&srv(out_format)), cpu(2));
        device.CreateUnorderedAccessView(out, None::<&ID3D12Resource>, Some(&uav), cpu(3));
        // AMD's generated frame into our copy.
        let before: Vec<_> = [
            moved(out, out_state, D3D12_RESOURCE_STATE_COPY_SOURCE),
            moved(&copy, REST, D3D12_RESOURCE_STATE_COPY_DEST),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !before.is_empty() {
            list.ResourceBarrier(&before);
        }
        list.CopyResource(&copy, out);
        let to_pass: Vec<_> = [
            moved(out, D3D12_RESOURCE_STATE_COPY_SOURCE, uav_state),
            moved(&copy, D3D12_RESOURCE_STATE_COPY_DEST, REST),
            moved(real, real_state, read),
        ]
        .into_iter()
        .flatten()
        .collect();
        list.ResourceBarrier(&to_pass);
        list.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        list.SetComputeRootSignature(&pass.root);
        list.SetPipelineState(&pass.pipeline);
        list.SetComputeRoot32BitConstants(0, SETTINGS, (&raw const settings).cast(), 0);
        list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        list.Dispatch(settings.out[0].div_ceil(8), settings.out[1].div_ceil(8), 1);
        let back: Vec<_> = [
            Some(D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::transmute_copy(out) }),
                },
            }),
            moved(out, uav_state, out_state),
            moved(real, read, real_state),
        ]
        .into_iter()
        .flatten()
        .collect();
        list.ResourceBarrier(&back);
    }
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        tracing::info!(
            out = format_args!("{}x{}", settings.out[0], settings.out[1]),
            field = format_args!("{}x{}", field_size[0], field_size[1]),
            strength = settings.body,
            "FSR 4 frame generation car fix: first generated frame corrected"
        );
    });
}

fn said_once(why: std::fmt::Arguments) {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::warn!("FSR 4 frame generation car fix: left out ({why})"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffx_states_map_to_d3d12() {
        assert_eq!(state_of(crate::ffx::STATE_UNORDERED_ACCESS), Some(D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        assert_eq!(state_of(crate::ffx::STATE_COMPUTE_READ), Some(D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE));
        assert_eq!(state_of(crate::ffx::STATE_COPY_SOURCE), Some(D3D12_RESOURCE_STATE_COPY_SOURCE));
        assert_eq!(state_of(0x40), None);
    }

    #[test]
    fn views_take_no_srgb_or_typeless() {
        assert_eq!(typed(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB), Some(DXGI_FORMAT_R8G8B8A8_UNORM));
        assert_eq!(typed(DXGI_FORMAT_R10G10B10A2_TYPELESS), Some(DXGI_FORMAT_R10G10B10A2_UNORM));
        assert_eq!(typed(DXGI_FORMAT_R32_FLOAT), None);
    }
}
