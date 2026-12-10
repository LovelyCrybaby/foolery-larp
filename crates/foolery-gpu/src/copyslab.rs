//! Host copies of buffer objects placed in shared heaps (`FOOLERY_COPY_SLAB`).
//!
//! Placing uploaded copies inside shared 64 MiB buffer heaps removes per-buffer
//! committed resource creation stalls while avoiding dedicated heaps for huge
//! allocations (`> 16 MiB`), holding no mutex across D3D12 heap creation or
//! DXGI VRAM queries, assigning `Priority::Elevated` WDDM residency priority,
//! quarantining freed slices until active GPU submissions land, and flagging
//! reused slices so callers issue D3D12 aliasing/zero-tail initialization.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// Bytes of each shared copy slab heap (`64 MiB`).
const SLAB: u64 = 64 << 20;
/// Largest buffer placed in a shared slab (`16 MiB`; larger allocations use committed resources).
const MOST: u64 = 16 << 20;
/// Buffer placement alignment (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`).
const ALIGN: u64 = 64 << 10;

fn enabled_for(env: Option<&str>) -> bool {
    !env.map(str::trim)
        .is_some_and(|v| ["0", "off", "false", "no"].iter().any(|off| v.eq_ignore_ascii_case(off)))
}

/// Enabled by default; set `FOOLERY_COPY_SLAB=0` (`off`/`false`/`no`) to fall back to committed buffers.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| enabled_for(std::env::var("FOOLERY_COPY_SLAB").ok().as_deref()))
}

/// Lock-free testable range tracker inside a single slab heap.
struct FreeRanges {
    bytes: u64,
    /// Never-used WDDM-zeroed high-water offset `[virgin_end..bytes)`.
    virgin_end: u64,
    /// Coalesced free ranges within `[0..virgin_end)` (previously used, non-adjacent).
    free: BTreeMap<u64, u64>,
    /// Sum of `free` plus `(bytes - virgin_end)` (excludes quarantined ranges).
    free_bytes: u64,
}

impl FreeRanges {
    fn new(bytes: u64, initial_taken: u64) -> Self {
        Self {
            bytes,
            virgin_end: initial_taken,
            free: BTreeMap::new(),
            free_bytes: bytes.saturating_sub(initial_taken),
        }
    }

    fn empty(&self) -> bool {
        self.free_bytes == self.bytes
    }

    fn insert_free(&mut self, mut at: u64, mut size: u64) {
        let added = size;
        if let Some((&before, &len)) = self.free.range(..at).next_back()
            && before + len == at
        {
            self.free.remove(&before);
            (at, size) = (before, len + size);
        }
        if let Some(&len) = self.free.get(&(at + size)) {
            self.free.remove(&(at + size));
            size += len;
        }
        self.free.insert(at, size);
        self.free_bytes += added;
    }

    fn take_best(&mut self, size: u64) -> Option<(u64, bool)> {
        // 1. Exact fit from recycled pool avoids fragmenting virgin memory.
        if let Some((&at, _)) = self.free.iter().find(|&(_, &len)| len == size) {
            self.free.remove(&at);
            self.free_bytes -= size;
            return Some((at, true));
        }
        // 2. Bump from never-used WDDM-zeroed region (no aliasing barrier or tail zeroing needed).
        if self.bytes - self.virgin_end >= size {
            let at = self.virgin_end;
            self.virgin_end += size;
            self.free_bytes -= size;
            return Some((at, false));
        }
        // 3. Best fit (smallest leftover) from recycled pool.
        let (&at, &len) = self
            .free
            .iter()
            .filter(|&(_, &len)| len >= size)
            .min_by_key(|&(_, &len)| len)?;
        self.free.remove(&at);
        if len > size {
            self.free.insert(at + size, len - size);
        }
        self.free_bytes -= size;
        Some((at, true))
    }

    fn can_fit(&self, size: u64) -> bool {
        self.bytes - self.virgin_end >= size || self.free.values().any(|&len| len >= size)
    }
}

struct Slab {
    heap: ID3D12Heap,
    ranges: FreeRanges,
}

impl Slab {
    fn new(heap: ID3D12Heap, bytes: u64, initial_taken: u64) -> Self {
        Self { heap, ranges: FreeRanges::new(bytes, initial_taken) }
    }

    fn empty(&self) -> bool {
        self.ranges.empty()
    }
}

struct Quarantined {
    until: u64,
    slab: usize,
    at: u64,
    size: u64,
}

#[derive(Default)]
struct State {
    slabs: Vec<Option<Slab>>,
    quarantine: VecDeque<Quarantined>,
    last_slab: usize,
}

// SAFETY: `ID3D12Heap` is free-threaded in D3D12.
unsafe impl Send for State {}

static STATE: Mutex<State> = Mutex::new(State {
    slabs: Vec::new(),
    quarantine: VecDeque::new(),
    last_slab: 0,
});

/// Counts: `[0]` buffers placed, `[1]` ranges returned, `[2]` heaps made, `[3]` placements refused.
pub(crate) static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn drain_quarantine(state: &mut State, finished: u64) -> bool {
    let mut any_empty = false;
    while let Some(front) = state.quarantine.front() {
        if front.until > finished {
            break;
        }
        let q = state.quarantine.pop_front().unwrap();
        if let Some(Some(slab)) = state.slabs.get_mut(q.slab) {
            slab.ranges.insert_free(q.at, q.size);
            if slab.empty() {
                any_empty = true;
            }
        }
    }
    any_empty
}

/// Fast O(1) hint on `last_slab`, falling back to fullest qualifying slab.
fn take_existing(state: &mut State, size: u64) -> Option<(usize, u64, ID3D12Heap, bool)> {
    if let Some(Some(hint)) = state.slabs.get_mut(state.last_slab)
        && let Some((at, reused)) = hint.ranges.take_best(size)
    {
        return Some((state.last_slab, at, hint.heap.clone(), reused));
    }
    let slab_id = state
        .slabs
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let s = s.as_ref()?;
            s.ranges.can_fit(size).then_some((s.ranges.free_bytes, i))
        })
        .min_by_key(|&(free, _)| free)
        .map(|(_, i)| i)?;
    let slab = state.slabs[slab_id].as_mut()?;
    let (at, reused) = slab.ranges.take_best(size)?;
    state.last_slab = slab_id;
    Some((slab_id, at, slab.heap.clone(), reused))
}

fn return_unused(slab_id: usize, at: u64, size: u64, reused: bool) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(slab)) = state.slabs.get_mut(slab_id) else {
        return;
    };
    if !reused && at + size == slab.ranges.virgin_end {
        slab.ranges.virgin_end -= size;
        slab.ranges.free_bytes += size;
    } else {
        slab.ranges.insert_free(at, size);
    }
}

fn give(slab_id: usize, at: u64, size: u64) {
    let started = crate::host::started();
    let finished = crate::host::finished();
    let any_empty = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let drained_empty = drain_quarantine(&mut state, finished);
        if started > finished {
            if let Some(Some(_)) = state.slabs.get(slab_id) {
                state.quarantine.push_back(Quarantined { until: started, slab: slab_id, at, size });
            }
            COUNT[1].fetch_add(1, Ordering::Relaxed);
            drained_empty
        } else if let Some(Some(slab)) = state.slabs.get_mut(slab_id) {
            slab.ranges.insert_free(at, size);
            COUNT[1].fetch_add(1, Ordering::Relaxed);
            slab.empty() || drained_empty
        } else {
            drained_empty
        }
    };
    if any_empty {
        reclaim_empty_slabs();
    }
}

/// Drains finished quarantined slices and frees excess empty slab heaps outside lock.
pub(crate) fn trim() {
    let finished = crate::host::finished();
    let any_empty = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let drained_empty = drain_quarantine(&mut state, finished);
        drained_empty || state.slabs.iter().any(|s| s.as_ref().is_some_and(Slab::empty))
    };
    if any_empty {
        reclaim_empty_slabs();
    }
}

fn reclaim_empty_slabs() {
    // Query DXGI memory figures outside `STATE` so slab allocations never stall on DXGI.
    let vram_tight = crate::cardmem::figures().is_some_and(|f| f.used + f.reserve() >= f.target());
    let mut released: Vec<Slab> = Vec::new();
    {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept_one = false;
        for slot in &mut state.slabs {
            if slot.as_ref().is_some_and(Slab::empty) {
                if vram_tight || kept_one {
                    if let Some(s) = slot.take() {
                        released.push(s);
                    }
                } else {
                    kept_one = true;
                }
            }
        }
    }
    drop(released);
}

/// Places a `size`-byte (rounded to 64 KiB) UAV-capable buffer in a shared
/// 64 MiB default-heap slab (`reused = true` when the range previously held a
/// placed buffer). Returns `None` for allocations `> 16 MiB` or on heap
/// creation failure so the caller falls back cleanly to a committed resource.
pub(crate) fn buffer(device: &ID3D12Device, size: u64) -> Option<(ID3D12Resource, bool)> {
    let size = size.max(1).next_multiple_of(ALIGN);
    if size > MOST {
        return None;
    }
    let finished = crate::host::finished();
    let existing = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        drain_quarantine(&mut state, finished);
        take_existing(&mut state, size)
    };
    let (slab, at, heap, reused) = match existing {
        Some(hit) => hit,
        None => {
            // Create heap lock-free so concurrent returns/allocs never stall behind the driver.
            let desc = D3D12_HEAP_DESC {
                SizeInBytes: SLAB,
                Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                Alignment: 0,
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            };
            let mut heap: Option<ID3D12Heap> = None;
            // SAFETY: plain heap creation on a live device with no mutex held.
            if let Err(e) = unsafe { device.CreateHeap(&desc, &mut heap) } {
                static WARNED: AtomicBool = AtomicBool::new(false);
                if !WARNED.swap(true, Ordering::Relaxed) {
                    tracing::warn!(error = %e, "copyslab: shared slab CreateHeap failed; falling back to committed");
                }
                COUNT[3].fetch_add(1, Ordering::Relaxed);
                return None;
            }
            let heap = heap?;
            crate::made::at("copy slab heap", SLAB);
            crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
            crate::residency::set_heap(device, &heap, crate::residency::Priority::Elevated);
            crate::host::name(&heap, || "copy slab heap".into());
            COUNT[2].fetch_add(1, Ordering::Relaxed);
            let made = Slab::new(heap.clone(), SLAB, size);
            let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
            let slab_id = match state.slabs.iter().position(Option::is_none) {
                Some(i) => {
                    state.slabs[i] = Some(made);
                    i
                }
                None => {
                    state.slabs.push(Some(made));
                    state.slabs.len() - 1
                }
            };
            (slab_id, 0, heap, false)
        }
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: valid live heap and aligned `[at, at + size)` range excluded from concurrent placement.
    let made = unsafe { device.CreatePlacedResource(&heap, at, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer) };
    let Some(buffer) = made.ok().and(buffer) else {
        return_unused(slab, at, size, reused);
        COUNT[3].fetch_add(1, Ordering::Relaxed);
        return None;
    };
    let range = Box::into_raw(Box::new(Range { methods: &METHODS, refs: AtomicU32::new(1), slab, at, size }));
    // SAFETY: COM-compatible vtable layout (`Methods` is the first field of `Range`).
    let unknown = unsafe { IUnknown::from_raw(range.cast()) };
    // SAFETY: attaches lifetime callback directly to `buffer` via D3D12 private data.
    if unsafe { buffer.SetPrivateDataInterface(&KEY, &unknown) }.is_err() {
        drop(unknown);
        drop(buffer);
        COUNT[3].fetch_add(1, Ordering::Relaxed);
        return None;
    }
    COUNT[0].fetch_add(1, Ordering::Relaxed);
    Some((buffer, reused))
}

/// Minimal COM private-data object returning `[at, at + size)` when `ID3D12Resource` drops.
#[repr(C)]
struct Range {
    methods: &'static Methods,
    refs: AtomicU32,
    slab: usize,
    at: u64,
    size: u64,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Range::query, add_ref: Range::add_ref, release: Range::release };

const KEY: GUID = GUID::from_u128(0x6d1c_a05e_7b94_4f20_8e3a_b2c9_41f7_d6a8);

impl Range {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: `out` is non-null and `this` points to a live `Range`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Range::add_ref(this);
                *out = this;
                windows::Win32::Foundation::S_OK
            } else {
                *out = std::ptr::null_mut();
                windows::Win32::Foundation::E_NOINTERFACE
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: `this` points to a live `Range`.
        unsafe { &*this.cast::<Range>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: `this` points to a live `Range`.
        let left = unsafe { &*this.cast::<Range>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // SAFETY: sole remaining reference owned by this COM wrapper.
            let range = unsafe { Box::from_raw(this.cast::<Range>()) };
            give(range.slab, range.at, range.size);
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::{ALIGN, MOST, SLAB, enabled_for};

    #[test]
    fn copy_slab_defaults_on_and_respects_disable_values() {
        assert!(enabled_for(None));
        assert!(enabled_for(Some("1")));
        assert!(enabled_for(Some("on")));
        assert!(!enabled_for(Some("0")));
        assert!(!enabled_for(Some("off")));
        assert!(!enabled_for(Some("FALSE")));
        assert!(!enabled_for(Some("no")));
    }

    #[test]
    fn slab_allocator_tracks_virgin_reuse_quarantine_and_coalescing() {
        use super::{FreeRanges, Quarantined, State, drain_quarantine};
        let mut s = FreeRanges::new(SLAB, 0);
        assert!(s.empty());
        // First allocations come from virgin WDDM-zeroed space (reused == false).
        assert_eq!(s.take_best(ALIGN), Some((0, false)));
        assert_eq!(s.take_best(2 * ALIGN), Some((ALIGN, false)));
        assert!(!s.empty());
        // Freed ranges coalesce and prefer exact-fit reuse (reused == true).
        s.insert_free(0, ALIGN);
        s.insert_free(ALIGN, 2 * ALIGN);
        assert_eq!(s.free_bytes, SLAB);
        assert_eq!(s.free.len(), 1);
        assert_eq!(s.free.get(&0), Some(&(3 * ALIGN)));
        assert_eq!(s.take_best(3 * ALIGN), Some((0, true)));
        assert!(s.free.is_empty());
        assert_eq!(s.free_bytes, SLAB - 3 * ALIGN);

        assert!(MOST < SLAB);
        assert_eq!(MOST % ALIGN, 0);
        let mut st = State::default();
        st.quarantine.push_back(Quarantined { until: 5, slab: 99, at: 0, size: ALIGN });
        assert!(!drain_quarantine(&mut st, 4));
        assert_eq!(st.quarantine.len(), 1);
        drain_quarantine(&mut st, 5);
        assert!(st.quarantine.is_empty());
    }

    #[test]
    #[ignore = "requires D3D12 hardware GPU"]
    fn copyslab_recycle_live_d3d12() {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Graphics::Direct3D::*;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
        use windows::Win32::System::Threading::*;
        use windows::core::Interface;

        unsafe {
            let mut debug: Option<ID3D12Debug> = None;
            let debug_on = D3D12GetDebugInterface(&mut debug).is_ok();
            if let Some(d) = &debug {
                d.EnableDebugLayer();
            }
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).expect("D3D12CreateDevice");
            let device = device.unwrap();
            let info_queue: Option<ID3D12InfoQueue> = if debug_on { device.cast().ok() } else { None };
            if let Some(iq) = &info_queue {
                iq.ClearStoredMessages();
            }

            // Over-MOST allocations (> 16 MiB) must fall back cleanly (`None`).
            assert!(super::buffer(&device, 32 << 20).is_none());

            let copy_queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_COPY,
                    ..Default::default()
                })
                .unwrap();
            let direct_queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .unwrap();
            let copy_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let direct_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let copy_alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY).unwrap();
            let direct_alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let copy_list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &copy_alloc, None)
                .unwrap();
            let direct_list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &direct_alloc, None)
                .unwrap();
            copy_list.Close().unwrap();
            direct_list.Close().unwrap();
            let event = CreateEventW(None, false, false, None).unwrap();

            let make_buf = |heap_type: D3D12_HEAP_TYPE, size: u64, state: D3D12_RESOURCE_STATES| -> ID3D12Resource {
                let mut res: Option<ID3D12Resource> = None;
                device
                    .CreateCommittedResource(
                        &D3D12_HEAP_PROPERTIES { Type: heap_type, ..Default::default() },
                        D3D12_HEAP_FLAG_NONE,
                        &D3D12_RESOURCE_DESC {
                            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                            Width: size,
                            Height: 1,
                            DepthOrArraySize: 1,
                            MipLevels: 1,
                            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                            ..Default::default()
                        },
                        state,
                        None,
                        &mut res,
                    )
                    .unwrap();
                res.unwrap()
            };

            let upload = make_buf(D3D12_HEAP_TYPE_UPLOAD, 1 << 20, D3D12_RESOURCE_STATE_GENERIC_READ);
            let zero_page = make_buf(D3D12_HEAP_TYPE_UPLOAD, ALIGN, D3D12_RESOURCE_STATE_GENERIC_READ);
            let readback = make_buf(D3D12_HEAP_TYPE_READBACK, ALIGN, D3D12_RESOURCE_STATE_COPY_DEST);

            let mut up_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut up_ptr)).unwrap();
            std::slice::from_raw_parts_mut(up_ptr.cast::<u8>(), 1 << 20).fill(0xAA);
            upload.Unmap(0, None);

            let mut z_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            zero_page.Map(0, None, Some(&mut z_ptr)).unwrap();
            std::ptr::write_bytes(z_ptr.cast::<u8>(), 0, ALIGN as usize);
            zero_page.Unmap(0, None);

            // Wave 1: fill slab 0 completely (`3 * 16 MiB` pinned + `16 * 1 MiB` freed) so zero virgin
            // space remains in slab 0, poison the `1 MiB` blocks with `0xAA`, then drop only them.
            let mut fence_v = 0u64;
            let pinned_slabs: Vec<_> = (0..3).map(|_| super::buffer(&device, MOST).expect("16 MiB pin")).collect();
            let mut keep_wave1 = Vec::new();
            copy_alloc.Reset().unwrap();
            copy_list.Reset(&copy_alloc, None).unwrap();
            for _ in 0..16 {
                let (b, _) = super::buffer(&device, 1 << 20).expect("1 MiB virgin slice");
                for off in (0..(1u64 << 20)).step_by(ALIGN as usize) {
                    copy_list.CopyBufferRegion(&b, off, &upload, 0, ALIGN);
                }
                keep_wave1.push(b);
            }
            copy_list.Close().unwrap();
            copy_queue.ExecuteCommandLists(&[Some(copy_list.cast().unwrap())]);
            fence_v += 1;
            copy_queue.Signal(&copy_fence, fence_v).unwrap();
            copy_fence.SetEventOnCompletion(fence_v, event).unwrap();
            WaitForSingleObject(event, INFINITE);
            drop(keep_wave1);

            // Wave 2: slab 0 has 0 virgin left and 16 MiB coalesced in `free`: repeated
            // allocations of `ALIGN` and `1 MiB` must take recycled (`reused == true`) blocks,
            // run D3D12 aliasing barriers + zero-tail clear, and leave `[payload_len..ALIGN)` all zero.
            let payload_len = 4096u64;
            up_ptr = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut up_ptr)).unwrap();
            std::slice::from_raw_parts_mut(up_ptr.cast::<u8>(), payload_len as usize).fill(0x5B);
            upload.Unmap(0, None);

            let mut saw_reused = false;
            for iter in 0..32 {
                let (b, reused) = super::buffer(&device, ALIGN).expect("recycled ALIGN slice");
                if reused {
                    saw_reused = true;
                }
                copy_alloc.Reset().unwrap();
                copy_list.Reset(&copy_alloc, None).unwrap();
                if reused {
                    let barrier = D3D12_RESOURCE_BARRIER {
                        Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
                        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                        Anonymous: D3D12_RESOURCE_BARRIER_0 {
                            Aliasing: std::mem::ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER {
                                pResourceBefore: std::mem::ManuallyDrop::new(None),
                                pResourceAfter: std::mem::transmute_copy(&b),
                            }),
                        },
                    };
                    copy_list.ResourceBarrier(&[barrier]);
                }
                copy_list.CopyBufferRegion(&b, 0, &upload, 0, payload_len);
                if reused {
                    copy_list.CopyBufferRegion(&b, payload_len, &zero_page, 0, ALIGN - payload_len);
                }
                copy_list.Close().unwrap();
                copy_queue.ExecuteCommandLists(&[Some(copy_list.cast().unwrap())]);
                fence_v += 1;
                copy_queue.Signal(&copy_fence, fence_v).unwrap();

                direct_queue.Wait(&copy_fence, fence_v).unwrap();
                direct_alloc.Reset().unwrap();
                direct_list.Reset(&direct_alloc, None).unwrap();
                direct_list.CopyBufferRegion(&readback, 0, &b, 0, ALIGN);
                direct_list.Close().unwrap();
                direct_queue.ExecuteCommandLists(&[Some(direct_list.cast().unwrap())]);
                direct_queue.Signal(&direct_fence, (iter + 1) as u64).unwrap();
                direct_fence.SetEventOnCompletion((iter + 1) as u64, event).unwrap();
                WaitForSingleObject(event, INFINITE);

                if reused {
                    let mut rb_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                    readback.Map(0, None, Some(&mut rb_ptr)).unwrap();
                    let bytes = std::slice::from_raw_parts(rb_ptr.cast::<u8>(), ALIGN as usize);
                    assert!(bytes[..payload_len as usize].iter().all(|&x| x == 0x5B));
                    assert!(bytes[payload_len as usize..].iter().all(|&x| x == 0x00));
                    readback.Unmap(0, None);
                }
                drop(b);
            }
            drop(pinned_slabs);
            eprintln!(
                "COPYSLAB_LIVE: debug_on={debug_on} saw_reused={saw_reused} placed={} returned={} heaps={} refused={}",
                super::COUNT[0].load(super::Ordering::Relaxed),
                super::COUNT[1].load(super::Ordering::Relaxed),
                super::COUNT[2].load(super::Ordering::Relaxed),
                super::COUNT[3].load(super::Ordering::Relaxed),
            );
            assert!(saw_reused, "expected live test to exercise recycled placed buffer path");
            device.GetDeviceRemovedReason().expect("D3D12 device healthy");

            if let Some(iq) = &info_queue {
                let count = iq.GetNumStoredMessages();
                let mut errors = Vec::new();
                for i in 0..count {
                    let mut len = 0usize;
                    let _ = iq.GetMessage(i, None, &mut len);
                    if len == 0 {
                        continue;
                    }
                    let mut buf = vec![0u8; len];
                    let msg = &*(buf.as_ptr() as *const D3D12_MESSAGE);
                    let _ = iq.GetMessage(i, Some(buf.as_mut_ptr().cast()), &mut len);
                    if matches!(msg.Severity, D3D12_MESSAGE_SEVERITY_CORRUPTION | D3D12_MESSAGE_SEVERITY_ERROR) {
                        let text = std::ffi::CStr::from_ptr(msg.pDescription.cast()).to_string_lossy().into_owned();
                        errors.push(format!("{:?}: {text}", msg.Severity));
                    }
                }
                assert!(errors.is_empty(), "D3D12 debug errors: {errors:?}");
            }
            let _ = CloseHandle(event);
            super::trim();
        }
    }
}
