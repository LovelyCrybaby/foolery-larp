//! Views of a texture in another format. The
//! title packs light as R9G9B9E5 into R32_UINT textures with compute
//! shaders and reads them through shader views it places at the textures'
//! addresses in R9G9B9E5. Such a texture's host copy is made castable to
//! the other format (`crate::resource` `host_texture`), and the placed view
//! is made a view of it (`crate::resource::cast_at`,
//! `crate::descriptor::host::placed_texture`): the view names the texture
//! the shaders write, whose state the title's own barriers set. Without
//! the host's answer the view has a texture of its own, copied into from
//! the written one (`crate::texture::alias`).

#[cfg(feature = "diagnostics")]
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12Device10;

/// The pairs (format written, format read through a placed view): the
/// title states one (R32_UINT written, R9G9B9E5 read).
/// A pair is added only when a copy's first line ("read
/// from that texture by a copy on the host") names it.
const CASTS: [(u32, u32); 1] = [(42, 67)];

/// Written sRGB formats paired with their linear UNORM twin (`(unorm, srgb)`
/// + same-family 32-bit formats) so RDNA 4 keeps hardware DCC active on
/// UAV-written textures via `CreateCommittedResource3` / `CreatePlacedResource2`
/// instead of downgrading them to `_TYPELESS`.
const SRGB_UNORM_CASTS: [(u32, &[u32]); 3] = [
    (28, &[29, 30, 31, 32]), // R8G8B8A8_UNORM -> SRGB, UINT, SNORM, SINT
    (87, &[91]),             // B8G8R8A8_UNORM -> SRGB
    (88, &[93]),             // B8G8R8X8_UNORM -> SRGB
];

/// Whether typed + castable sRGB resources (`FOOLERY_CASTABLE_FORMATS`,
/// default on for RDNA 4 with `RelaxedFormatCastingSupported`) should replace
/// `_TYPELESS` on UAV-written sRGB textures to preserve hardware DCC.
pub(crate) fn castable_srgb_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let env = std::env::var("FOOLERY_CASTABLE_FORMATS")
            .ok()
            .or_else(|| std::env::var("LARP_CASTABLE_FORMATS").ok());
        match env.as_deref().map(str::trim) {
            Some(v) if v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true") => true,
            Some(v) if v == "0" || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("false") => false,
            _ => crate::amdgen::host_is_rdna4(),
        }
    })
}

/// The host device to make castable textures with: if the host has
/// `ID3D12Device10` and reports relaxed format casting. Asked once
/// (`Host::format_casting`), and said.
pub(crate) fn casting() -> Option<&'static ID3D12Device10> {
    static SAID: std::sync::Once = std::sync::Once::new();
    let host = crate::host::host()?;
    let (device, relaxed, device10) = host.format_casting();
    SAID.call_once(|| {
        tracing::info!(
            relaxed_format_casting = relaxed,
            device10,
            "format views: a texture shaders write in a format the pair table casts is made castable to the format it \
             is read in, and the views placed at its memory in that format are views of it (without the host's \
             answer: copied into a texture of their own)"
        );
    });
    device
}

/// Whether the pair table casts textures written as `written` to `read`.
pub(crate) fn pair(written: u32, read: u32) -> bool {
    CASTS.contains(&(written, read))
}

/// The formats outside its family a host texture of `format` (the host's),
/// with resource `flags` and `samples`, is made castable to: those the pair
/// table pairs with its format, for a texture shaders write (unordered
/// access) that is no depth texture and has one sample; and the title's own
/// castable list `title` (`crate::resource::create_committed3`), in the
/// host's formats.
pub(crate) fn casts_for(format: u32, flags: u32, samples: u32, title: &[u32]) -> Vec<u32> {
    const DEPTH: u32 = 0x2;
    const UNORDERED: u32 = 0x4;
    let mut casts: Vec<u32> = if flags & UNORDERED != 0 && flags & DEPTH == 0 && samples <= 1 {
        CASTS.iter().filter(|c| c.0 == format).map(|c| c.1).collect()
    } else {
        Vec::new()
    };
    if castable_srgb_enabled()
        && flags & UNORDERED != 0
        && flags & DEPTH == 0
        && samples <= 1
        && let Some(&(_, extra)) = SRGB_UNORM_CASTS.iter().find(|&&(unorm, _)| unorm == format)
    {
        for &f in extra {
            if !casts.contains(&f) {
                casts.push(f);
            }
        }
    }
    for f in title.iter().map(|&f| crate::resource::pc_format(f)) {
        if f != 0 && f != format && !casts.contains(&f) {
            casts.push(f);
        }
    }
    casts
}

/// Counts: since the start unless said.
#[derive(Clone, Copy)]
pub(crate) enum N {
    /// Host textures made castable.
    Made,
    /// Of them alive, their bytes, and those alive with a cast view made.
    Alive,
    AliveBytes,
    AliveViewed,
    /// Host textures that would have been castable, made as before: the
    /// host has no answer; its creation failed.
    NoCap,
    Failed,
    /// Slots of cast views made: views of the written texture.
    Views,
    /// Slots of views of a pair at a texture the host writes left to the
    /// copy: shapes the rule does not take, the texture's host copy not
    /// castable.
    LeftShape,
    LeftNotCastable,
    /// Per frame: the copies `crate::texture::alias` recorded.
    Copies,
    /// Per frame: commands that write a texture and read it through a cast
    /// view.
    #[cfg(feature = "diagnostics")]
    Both,
    /// Views refused as of another family (`crate::descriptor::host` `fits`).
    OtherFamily,
    /// Same-family views given the texture's own format, past the first
    /// 16 pairs.
    #[cfg(feature = "diagnostics")]
    SameFamilyOther,
    /// The title's committed resources (device 0x3f8) with a castable list.
    TitleLists,
}
const COUNTS: usize = 14;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

pub(crate) fn add(n: N, by: u64) {
    COUNT[n as usize].fetch_add(by, Relaxed);
}

pub(crate) fn sub(n: N, by: u64) {
    COUNT[n as usize].fetch_sub(by, Relaxed);
}

/// The programs of [`N::Both`] commands, the first 16, with their counts.
#[cfg(feature = "diagnostics")]
static BOTH: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// Same-family views given the texture's own format, by (texture format,
/// view format), the first 16 pairs, with their counts.
#[cfg(feature = "diagnostics")]
static SAME: Mutex<Vec<((u32, u32), u64)>> = Mutex::new(Vec::new());

/// A command (program `name`) writes a texture and reads it through a cast
/// view ([`N::Both`]).
#[cfg(feature = "diagnostics")]
pub(crate) fn both_ways(name: &str) {
    add(N::Both, 1);
    let mut both = BOTH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = both.iter_mut().find(|e| e.0 == name) {
        e.1 += 1;
    } else if both.len() < 16 {
        both.push((name.to_owned(), 1));
    }
}

/// A view of a texture of format `own` in `view`, another format of its
/// family, was given the texture's format (`fits`).
#[cfg(feature = "diagnostics")]
pub(crate) fn same_family(own: u32, view: u32) {
    let mut same = SAME.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = same.iter_mut().find(|e| e.0 == (own, view)) {
        e.1 += 1;
    } else if same.len() < 16 {
        same.push(((own, view), 1));
    } else {
        add(N::SameFamilyOther, 1);
    }
}

/// The diagnostics report's line.
#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].load(Relaxed));
    let per_frame = |n: N| COUNT[n as usize].swap(0, Relaxed) as f64 / frames.max(1.0);
    let (copies, both) = (per_frame(N::Copies), per_frame(N::Both));
    let programs: Vec<String> = BOTH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(name, n)| format!("{name} ({n})"))
        .collect();
    let same: Vec<String> = SAME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|((own, view), n)| format!("{own}->{view} ({n})"))
        .collect();
    let at = |n: N| c[n as usize];
    tracing::debug!(
        "  format views: castable host textures made {}, alive {} ({:.1} MB), alive with a cast view {}; made \
         not castable: no host answer {}, creation failed {}; cast views made {}; left to the copy: shape {}, not \
         castable {}; per frame: alias copies {:.1}, commands writing a texture and reading its cast view \
         {:.1} (since the start, by program: {}); views of another family refused {}; same-family views given the \
         texture's format, by pair (texture->view): {}, other pairs {}; title castable lists {}",
        at(N::Made),
        at(N::Alive),
        at(N::AliveBytes) as f64 / 1e6,
        at(N::AliveViewed),
        at(N::NoCap),
        at(N::Failed),
        at(N::Views),
        at(N::LeftShape),
        at(N::LeftNotCastable),
        copies,
        both,
        if programs.is_empty() { "none".into() } else { programs.join(", ") },
        at(N::OtherFamily),
        if same.is_empty() { "none".into() } else { same.join(", ") },
        at(N::SameFamilyOther),
        at(N::TitleLists),
    );
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires D3D12 hardware GPU with RelaxedFormatCasting"]
    fn castable_srgb_dcc_live_d3d12() {
        use windows::Win32::Graphics::Direct3D::*;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        use windows::core::Interface;

        let mut debug: Option<ID3D12Debug> = None;
        unsafe {
            let _ = D3D12GetDebugInterface(&mut debug);
            if let Some(d) = &debug {
                d.EnableDebugLayer();
            }
        }
        let mut dev: Option<ID3D12Device> = None;
        unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut dev) }.expect("D3D12CreateDevice");
        let dev = dev.expect("device");
        let mut opts12 = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
        unsafe {
            dev.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS12,
                (&raw mut opts12).cast(),
                size_of_val(&opts12) as u32,
            )
        }
        .expect("OPTIONS12");
        assert!(opts12.RelaxedFormatCastingSupported.as_bool(), "RelaxedFormatCastingSupported required");
        let dev10: ID3D12Device10 = dev.cast().expect("ID3D12Device10");
        let info_queue = dev.cast::<ID3D12InfoQueue>().ok();

        let desc = D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: 256,
            Height: 256,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            SamplerFeedbackMipRegion: D3D12_MIP_REGION::default(),
        };
        let casts = [
            DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            DXGI_FORMAT_R8G8B8A8_UINT,
            DXGI_FORMAT_R8G8B8A8_SNORM,
            DXGI_FORMAT_R8G8B8A8_SINT,
        ];
        let clear = D3D12_CLEAR_VALUE {
            Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            Anonymous: D3D12_CLEAR_VALUE_0 { Color: [0.0, 0.0, 0.0, 1.0] },
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut tex: Option<ID3D12Resource> = None;
        unsafe {
            dev10.CreateCommittedResource3(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_BARRIER_LAYOUT_COMMON,
                Some(&clear),
                None::<&ID3D12ProtectedResourceSession>,
                Some(&casts),
                &mut tex,
            )
        }
        .expect("CreateCommittedResource3 with R8G8B8A8_UNORM + SRGB cast list");
        let tex = tex.expect("texture");

        let mk_heap = |ty| -> ID3D12DescriptorHeap {
            unsafe {
                dev.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: ty,
                    NumDescriptors: 4,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                    NodeMask: 0,
                })
            }
            .expect("CreateDescriptorHeap")
        };
        let rtv_heap = mk_heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
        let srv_uav_heap = mk_heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        let inc = unsafe { dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        let rtv_h = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        let srv_h = unsafe { srv_uav_heap.GetCPUDescriptorHandleForHeapStart() };
        let uav_h = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: srv_h.ptr + inc as usize };
        let uav_uint_h = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: srv_h.ptr + 2 * inc as usize };

        let rtv_desc = D3D12_RENDER_TARGET_VIEW_DESC {
            Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_RENDER_TARGET_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_RTV { MipSlice: 0, PlaneSlice: 0 },
            },
        };
        let srv_desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
            },
        };
        let uav_desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 },
            },
        };
        let uav_uint_desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R8G8B8A8_UINT,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 },
            },
        };
        unsafe {
            dev.CreateRenderTargetView(&tex, Some(&rtv_desc), rtv_h);
            dev.CreateShaderResourceView(&tex, Some(&srv_desc), srv_h);
            dev.CreateUnorderedAccessView(&tex, None, Some(&uav_desc), uav_h);
            dev.CreateUnorderedAccessView(&tex, None, Some(&uav_uint_desc), uav_uint_h);
        }

        if let Some(iq) = info_queue {
            let n = unsafe { iq.GetNumStoredMessagesAllowedByRetrievalFilter() };
            let mut errs = Vec::new();
            for i in 0..n {
                let mut sz = 0usize;
                let _ = unsafe { iq.GetMessage(i, None, &mut sz) };
                let mut buf = vec![0u8; sz];
                if unsafe { iq.GetMessage(i, Some(buf.as_mut_ptr().cast()), &mut sz) }.is_ok() {
                    let msg = unsafe { &*buf.as_ptr().cast::<D3D12_MESSAGE>() };
                    if msg.Severity == D3D12_MESSAGE_SEVERITY_ERROR || msg.Severity == D3D12_MESSAGE_SEVERITY_CORRUPTION {
                        let txt = unsafe { std::ffi::CStr::from_ptr(msg.pDescription.cast()) }.to_string_lossy().into_owned();
                        errs.push(txt);
                    }
                }
            }
            assert!(errs.is_empty(), "D3D12 Debug errors: {errs:#?}");
        }
        println!("CASTABLE_SRGB_LIVE: CreateCommittedResource3 + SRGB RTV/SRV + UNORM/UINT UAV ok (0 D3D12 errors)");
    }
}
