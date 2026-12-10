//! Motion-validated vehicle reactive mask for temporal upscalers (FSR 4, FSR 3.1, XeSS).
//!
//! Combines the title's optional reactive mask with a stencil-and-reprojection check
//! (`reactive.hlsl`) so moving NPC vehicles, broken-MV vehicle parts, trailing road
//! disocclusions, and under-car contact shadows shed stale history automatically.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::transition;

const SOURCE: &str = include_str!("reactive.hlsl");

const MARK: usize = 0;
const BUILD: usize = 1;
const PASSES: usize = 2;

/// t0-t3: stencil, motion, prev_mark, title_reactive; u0-u1: mark, out_reactive.
const TABLE: u32 = 6;
const SRVS: u32 = 4;
const TABLES: u32 = 32;

const VEHICLE_STENCIL: u32 = 0x40;
const OUTPUT_SLOTS: usize = 4;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

#[repr(C)]
#[derive(Clone, Copy)]
struct Settings {
    render: [u32; 2],
    prev_render: [u32; 2],
    vectors_size: [u32; 2],
    title_reactive_size: [u32; 2],
    motion_scale: [f32; 2],
    stencil_bits: u32,
    before_valid: u32,
    has_title_reactive: u32,
}
const SETTINGS: u32 = (size_of::<Settings>() / 4) as u32;
const _: () = assert!(size_of::<Settings>() == 52);

struct Shared {
    root: ID3D12RootSignature,
    pipelines: [ID3D12PipelineState; PASSES],
    views: ID3D12DescriptorHeap,
    dummy_reactive: ID3D12Resource,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

fn shared(device: &ID3D12Device) -> Result<&'static Shared, String> {
    static SHARED: OnceLock<Result<Shared, String>> = OnceLock::new();
    SHARED.get_or_init(|| Shared::new(device)).as_ref().map_err(Clone::clone)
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
            .map_err(|e| format!("root signature ({e})"))?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: plain heap creation.
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: TABLE * TABLES,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .map_err(|e| format!("heap ({e})"))?;

        let mut pipelines = Vec::with_capacity(PASSES);
        for pass in 0..PASSES {
            let source = format!("#define PASS {pass}\n{SOURCE}");
            let code = crate::host::compile(&source, windows::core::s!("main"), windows::core::s!("cs_5_1"))
                .map_err(|e| format!("pass {pass} compile ({e})"))?;
            // SAFETY: root signature and compiled bytecode live through the call.
            let pso = unsafe {
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            }
            .map_err(|e| format!("pass {pass} pipeline ({e})"))?;
            pipelines.push(pso);
        }
        let dummy_reactive = texture([1, 1], DXGI_FORMAT_R8_UNORM, D3D12_RESOURCE_FLAG_NONE, REST, "dummy reactive")?;
        // SAFETY: plain heap start and descriptor size queries.
        unsafe {
            Ok(Shared {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                root,
                pipelines: pipelines.try_into().unwrap_or_else(|_| unreachable!()),
                dummy_reactive,
                next: AtomicU32::new(0),
            })
        }
    }
}

fn plane_views(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => {
            Some(DXGI_FORMAT_X32_TYPELESS_G8X24_UINT)
        }
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT => Some(DXGI_FORMAT_X24_TYPELESS_G8_UINT),
        _ => None,
    }
}

fn motion_view(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R16G16_TYPELESS | DXGI_FORMAT_R16G16_FLOAT => Some(DXGI_FORMAT_R16G16_FLOAT),
        DXGI_FORMAT_R32G32_TYPELESS | DXGI_FORMAT_R32G32_FLOAT => Some(DXGI_FORMAT_R32G32_FLOAT),
        _ => None,
    }
}

fn reactive_view(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R8_TYPELESS | DXGI_FORMAT_R8_UNORM => Some(DXGI_FORMAT_R8_UNORM),
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_R16_FLOAT => Some(DXGI_FORMAT_R16_FLOAT),
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT => Some(DXGI_FORMAT_R32_FLOAT),
        DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM => Some(DXGI_FORMAT_R8G8B8A8_UNORM),
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => {
            Some(DXGI_FORMAT_R16G16B16A16_FLOAT)
        }
        _ => None,
    }
}

fn texture(
    size: [u32; 2],
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
    state: D3D12_RESOURCE_STATES,
    what: &str,
) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0].max(1)),
        Height: size[1].max(1),
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    crate::dlssfg::texture(&desc, state).ok_or_else(|| format!("{what} could not be made"))
}

pub(crate) struct Inputs<'a> {
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    pub title_reactive: Option<&'a ID3D12Resource>,
    pub render: [u32; 2],
    pub vectors_size: [u32; 2],
    pub vectors_scale: [f32; 2],
    pub reset: bool,
}

struct Pool {
    cap: [u32; 2],
    marks: [ID3D12Resource; 2],
    outputs: [ID3D12Resource; OUTPUT_SLOTS],
    next_mark: usize,
    next_output: usize,
    before_valid: bool,
    prev_render: [u32; 2],
}

// SAFETY: D3D12 resources are free-threaded; held under `STATE`.
unsafe impl Send for Pool {}

impl Pool {
    fn new(cap: [u32; 2]) -> Result<Pool, String> {
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        Ok(Pool {
            cap,
            marks: [
                texture(cap, DXGI_FORMAT_R8_UINT, uav, REST, "vehicle mark A")?,
                texture(cap, DXGI_FORMAT_R8_UINT, uav, REST, "vehicle mark B")?,
            ],
            outputs: [
                texture(cap, DXGI_FORMAT_R8_UNORM, uav, REST, "reactive out 0")?,
                texture(cap, DXGI_FORMAT_R8_UNORM, uav, REST, "reactive out 1")?,
                texture(cap, DXGI_FORMAT_R8_UNORM, uav, REST, "reactive out 2")?,
                texture(cap, DXGI_FORMAT_R8_UNORM, uav, REST, "reactive out 3")?,
            ],
            next_mark: 0,
            next_output: 0,
            before_valid: false,
            prev_render: cap,
        })
    }
}

static STATE: Mutex<Option<Pool>> = Mutex::new(None);

/// Recorded output resource plus old-pool resources to keep alive until the list finishes.
pub(crate) struct Recorded {
    pub reactive: ID3D12Resource,
    _retired: Option<Pool>,
}

/// Records the vehicle reactive mask pass onto `list` (with `depth`, `vectors`, and optional
/// `title_reactive` already in `NON_PIXEL_SHADER_RESOURCE`). Leaves returned `reactive` in
/// `NON_PIXEL_SHADER_RESOURCE`.
pub(crate) fn record(list: &ID3D12GraphicsCommandList, f: &Inputs) -> Option<Recorded> {
    if f.render[0] == 0 || f.render[1] == 0 {
        return None;
    }
    let host = crate::host::host()?;
    let device = &host.device;
    let shared = match shared(device) {
        Ok(s) => s,
        Err(why) => {
            once_warn(&why);
            return None;
        }
    };

    // SAFETY: live resources.
    let (depth_desc, vectors_desc) = unsafe { (f.depth.GetDesc(), f.vectors.GetDesc()) };
    let stencil_format = plane_views(depth_desc.Format)?;
    let motion_format = motion_view(vectors_desc.Format)?;
    if depth_desc.Width < u64::from(f.render[0]) || depth_desc.Height < f.render[1] {
        return None;
    }
    if vectors_desc.Width < u64::from(f.vectors_size[0]) || vectors_desc.Height < f.vectors_size[1] {
        return None;
    }

    let (title_res, title_fmt, title_size) = match f.title_reactive {
        Some(res) => {
            // SAFETY: live resource.
            let desc = unsafe { res.GetDesc() };
            match reactive_view(desc.Format) {
                Some(fmt) if desc.Width > 0 && desc.Height > 0 => {
                    (res, fmt, [desc.Width.min(u64::from(u32::MAX)) as u32, desc.Height])
                }
                _ => (&shared.dummy_reactive, DXGI_FORMAT_R8_UNORM, [0, 0]),
            }
        }
        None => (&shared.dummy_reactive, DXGI_FORMAT_R8_UNORM, [0, 0]),
    };

    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut retired = None;
    let need_alloc = guard
        .as_ref()
        .is_none_or(|p| f.render[0] > p.cap[0] || f.render[1] > p.cap[1]);
    if need_alloc {
        let new_cap = [
            f.render[0].max(guard.as_ref().map_or(0, |p| p.cap[0])),
            f.render[1].max(guard.as_ref().map_or(0, |p| p.cap[1])),
        ];
        match Pool::new(new_cap) {
            Ok(new_pool) => {
                retired = guard.replace(new_pool);
            }
            Err(why) => {
                once_warn(&why);
                return None;
            }
        }
    }
    let pool = guard.as_mut()?;
    if f.reset {
        pool.before_valid = false;
    }
    let write = pool.next_mark;
    let before = 1 - write;
    let out_idx = pool.next_output;
    pool.next_output = (out_idx + 1) % OUTPUT_SLOTS;

    let prev_render = if pool.before_valid { pool.prev_render } else { f.render };
    let settings = Settings {
        render: f.render,
        prev_render,
        vectors_size: [f.vectors_size[0].max(1), f.vectors_size[1].max(1)],
        title_reactive_size: title_size,
        motion_scale: f.vectors_scale.map(|v| if v.is_finite() && v != 0.0 { v } else { 1.0 }),
        stencil_bits: VEHICLE_STENCIL,
        before_valid: u32::from(pool.before_valid),
        has_title_reactive: u32::from(title_size[0] > 0 && title_size[1] > 0),
    };

    let slot = shared.next.fetch_add(1, Relaxed) % TABLES * TABLE;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: shared.cpu + ((slot + at) * shared.step) as usize };
    let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: shared.gpu + u64::from(slot * shared.step) };
    let srv = |resource: &ID3D12Resource, format: DXGI_FORMAT, plane: u32, at: u32| {
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, PlaneSlice: plane, ..Default::default() },
            },
        };
        // SAFETY: live resource and descriptor slot.
        unsafe { device.CreateShaderResourceView(resource, Some(&desc), cpu(at)) };
    };
    let uav = |resource: &ID3D12Resource, format: DXGI_FORMAT, at: u32| {
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
        };
        // SAFETY: live resource and descriptor slot.
        unsafe { device.CreateUnorderedAccessView(resource, None::<&ID3D12Resource>, Some(&desc), cpu(at)) };
    };

    srv(f.depth, stencil_format, 1, 0);
    srv(f.vectors, motion_format, 0, 1);
    srv(&pool.marks[before], DXGI_FORMAT_R8_UINT, 0, 2);
    srv(title_res, title_fmt, 0, 3);
    uav(&pool.marks[write], DXGI_FORMAT_R8_UINT, 4);
    uav(&pool.outputs[out_idx], DXGI_FORMAT_R8_UNORM, 5);

    let all_uav = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    let groups = [f.render[0].div_ceil(8), f.render[1].div_ceil(8)];
    // SAFETY: open list; inputs are in REST and kept alive on the host list or pool.
    unsafe {
        list.ResourceBarrier(&[
            transition(&pool.marks[write], REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            transition(&pool.outputs[out_idx], REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        ]);
        list.SetDescriptorHeaps(&[Some(shared.views.clone())]);
        list.SetComputeRootSignature(&shared.root);
        list.SetComputeRoot32BitConstants(0, SETTINGS, (&raw const settings).cast(), 0);
        list.SetComputeRootDescriptorTable(1, table);
        list.SetPipelineState(&shared.pipelines[MARK]);
        list.Dispatch(groups[0], groups[1], 1);
        list.ResourceBarrier(std::slice::from_ref(&all_uav));
        list.SetPipelineState(&shared.pipelines[BUILD]);
        list.Dispatch(groups[0], groups[1], 1);
        list.ResourceBarrier(&[
            transition(&pool.marks[write], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST),
            transition(&pool.outputs[out_idx], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST),
        ]);
    }

    pool.next_mark = before;
    pool.before_valid = true;
    pool.prev_render = f.render;

    Some(Recorded { reactive: pool.outputs[out_idx].clone(), _retired: retired })
}

fn once_warn(why: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!("vehicle reactive de-ghosting disabled ({why})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactive_hlsl_passes_compile() {
        for pass in 0..PASSES {
            let source = format!("#define PASS {pass}\n{SOURCE}");
            crate::host::compile(&source, windows::core::s!("main"), windows::core::s!("cs_5_1"))
                .unwrap_or_else(|e| panic!("reactive.hlsl pass {pass} compile failed: {e}"));
        }
    }

    #[test]
    fn format_mappers_accept_common_upscaler_formats() {
        assert_eq!(plane_views(DXGI_FORMAT_R32G8X24_TYPELESS), Some(DXGI_FORMAT_X32_TYPELESS_G8X24_UINT));
        assert_eq!(plane_views(DXGI_FORMAT_D24_UNORM_S8_UINT), Some(DXGI_FORMAT_X24_TYPELESS_G8_UINT));
        assert_eq!(plane_views(DXGI_FORMAT_D32_FLOAT), None);

        assert_eq!(motion_view(DXGI_FORMAT_R16G16_FLOAT), Some(DXGI_FORMAT_R16G16_FLOAT));
        assert_eq!(motion_view(DXGI_FORMAT_R32G32_TYPELESS), Some(DXGI_FORMAT_R32G32_FLOAT));
        assert_eq!(motion_view(DXGI_FORMAT_R8_UNORM), None);

        assert_eq!(reactive_view(DXGI_FORMAT_R8_TYPELESS), Some(DXGI_FORMAT_R8_UNORM));
        assert_eq!(reactive_view(DXGI_FORMAT_R16_FLOAT), Some(DXGI_FORMAT_R16_FLOAT));
    }

    #[test]
    #[ignore = "requires a D3D12 GPU host device"]
    fn reactive_and_mask_live_d3d12() {
        use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
        use windows::core::Interface;

        let host = crate::host::host().expect("D3D12 host");
        let make_tex = |format: DXGI_FORMAT| -> ID3D12Resource {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: 640,
                Height: 360,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let mut res = None;
            // SAFETY: valid device and desc.
            unsafe {
                host.device.CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    REST,
                    None,
                    &mut res,
                )
            }
            .unwrap();
            res.unwrap()
        };

        let depth = make_tex(DXGI_FORMAT_R32G8X24_TYPELESS);
        let vectors = make_tex(DXGI_FORMAT_R16G16_FLOAT);
        let title_reactive = make_tex(DXGI_FORMAT_R8_UNORM);
        let mut mask = crate::fgcar::mask::Mask::new([640, 360]).expect("Mask::new");

        // SAFETY: valid D3D12 objects, fence synchronization before drop.
        unsafe {
            let queue: ID3D12CommandQueue = host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList = host
                .device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .unwrap();
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let event = CreateEventW(None, false, false, None).unwrap();

            let mut held = Vec::new();
            for frame in 0..3u64 {
                if frame > 0 {
                    allocator.Reset().unwrap();
                    list.Reset(&allocator, None).unwrap();
                }
                let rec = super::record(
                    &list,
                    &Inputs {
                        depth: &depth,
                        vectors: &vectors,
                        title_reactive: if frame == 1 { Some(&title_reactive) } else { None },
                        render: [640, 360],
                        vectors_size: [640, 360],
                        vectors_scale: [1.0, 1.0],
                        reset: frame == 0,
                    },
                )
                .expect("reactive::record");
                let _field = mask
                    .record(
                        &list,
                        &crate::fgcar::mask::Inputs {
                            depth: &depth,
                            vectors: &vectors,
                            render: [640, 360],
                            vectors_size: [640, 360],
                            vectors_scale: [1.0, 1.0],
                            depth_inverted: true,
                            reset: frame == 0,
                            shadow: true,
                            fov: 1.0,
                        },
                    )
                    .expect("Mask::record");
                held.push(rec);
                list.Close().unwrap();
                queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
                queue.Signal(&fence, frame + 1).unwrap();
                if fence.GetCompletedValue() < frame + 1 {
                    fence.SetEventOnCompletion(frame + 1, event).unwrap();
                    WaitForSingleObject(event, 5000);
                }
            }
            host.device.GetDeviceRemovedReason().expect("D3D12 device healthy after reactive + mask dispatches");
            let _ = windows::Win32::Foundation::CloseHandle(event);
            println!("LIVE_TEST: reactive_and_mask_live_d3d12 passed 3 frames cleanly");
        }
    }
}
