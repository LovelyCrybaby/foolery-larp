//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct3D12::*;

static MIN_ANISO_OVERRIDE: AtomicU32 = AtomicU32::new(0);

/// Sets the minimum anisotropic filtering floor (`None` uses env/default 16; `Some(1..=16)`).
/// Takes effect for samplers created after the change (before device creation or at next launch).
pub fn set_min_anisotropy(level: Option<u32>) {
    let val = level.map_or(0, |n| n.clamp(1, 16));
    MIN_ANISO_OVERRIDE.store(val, Relaxed);
}

/// Minimum anisotropic filtering level applied to plain anisotropic texture
/// samplers (`FOOLERY_MIN_ANISOTROPY`, 1..=16, default 16 for sharper oblique
/// textures at negligible GPU cost; set to 1 to keep the console's own level).
fn min_anisotropy_from(value: Option<&str>) -> u32 {
    value
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(16)
        .clamp(1, 16)
}

fn min_anisotropy() -> u32 {
    static FLOOR: OnceLock<u32> = OnceLock::new();
    let over = MIN_ANISO_OVERRIDE.load(Relaxed);
    if (1..=16).contains(&over) {
        return over;
    }
    *FLOOR.get_or_init(|| {
        // `FOOLERY_ANISOTROPY` (larp's name for the same floor) when the Thanos name is unset.
        let asked = std::env::var("FOOLERY_MIN_ANISOTROPY").or_else(|_| std::env::var("FOOLERY_ANISOTROPY")).ok();
        let level = min_anisotropy_from(asked.as_deref());
        tracing::info!(level, "sampler: anisotropic filtering floor (FOOLERY_MIN_ANISOTROPY)");
        level
    })
}

/// The floor for the title's static samplers (those in its shaders' root signatures, made with
/// each pipeline): only when `FOOLERY_ANISOTROPY` (or `FOOLERY_MIN_ANISOTROPY`) is set to 2..16,
/// as larp RC2 does (larp-winner b615502). A raised sampler changes its pipeline's root signature,
/// hence the name of its saved blob: blobs saved without the switch stay good without it, and
/// the first start with it makes those pipelines again.
pub(crate) fn static_anisotropy_floor() -> Option<u32> {
    static FLOOR: OnceLock<Option<u32>> = OnceLock::new();
    *FLOOR.get_or_init(|| {
        let asked = std::env::var("FOOLERY_ANISOTROPY").or_else(|_| std::env::var("FOOLERY_MIN_ANISOTROPY")).ok();
        let floor = parse_static_floor(asked.as_deref());
        if let Some(n) = floor {
            tracing::info!("samplers: the shaders' anisotropic static samplers filter at {n}x at least (FOOLERY_ANISOTROPY)");
        }
        floor
    })
}

fn parse_static_floor(text: Option<&str>) -> Option<u32> {
    let n: u32 = text?.trim().trim_end_matches(['x', 'X']).parse().ok()?;
    (2..=16).contains(&n).then_some(n)
}

/// The level a static sampler filters at on the host: the title's `level`, raised to `floor`
/// when the sampler is anisotropic (`D3D12_FILTER_ANISOTROPIC` 0x55 and its comparison, minimum
/// and maximum forms) and its level is over 1.
pub(crate) fn raised_static(filter: u32, level: u32, floor: Option<u32>) -> u32 {
    match floor {
        Some(n) if filter & 0x7f == 0x55 && level > 1 => level.max(n).min(16),
        _ => level,
    }
}

#[cfg(test)]
mod static_anisotropy_tests {
    use super::{parse_static_floor, raised_static};

    #[test]
    fn the_switch_reads_a_level_from_2_to_16() {
        assert_eq!(parse_static_floor(None), None);
        assert_eq!(parse_static_floor(Some("16")), Some(16));
        assert_eq!(parse_static_floor(Some(" 8x ")), Some(8));
        for bad in ["", "0", "1", "17", "on", "-4"] {
            assert_eq!(parse_static_floor(Some(bad)), None, "{bad}");
        }
    }

    #[test]
    fn only_anisotropic_samplers_are_raised_and_never_lowered() {
        assert_eq!(raised_static(0x55, 4, None), 4);
        assert_eq!(raised_static(0x55, 4, Some(16)), 16);
        assert_eq!(raised_static(0xD5, 2, Some(8)), 8);
        assert_eq!(raised_static(0x55, 16, Some(8)), 16);
        assert_eq!(raised_static(0x55, 1, Some(16)), 1);
        assert_eq!(raised_static(0x15, 4, Some(16)), 4);
    }
}

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        let bias = self.bias;
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE(self.address[0] as i32),
            AddressV: D3D12_TEXTURE_ADDRESS_MODE(self.address[1] as i32),
            AddressW: D3D12_TEXTURE_ADDRESS_MODE(self.address[2] as i32),
            MipLODBias: bias,
            MaxAnisotropy: if aniso {
                let target = if !compares && self.mode == 0 {
                    self.anisotropy.max(min_anisotropy())
                } else {
                    self.anisotropy
                };
                target.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: self.border,
            MinLOD: self.min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                self.min_lod
            } else {
                self.max_lod
            },
        }
    }
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: f(11),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

#[cfg(test)]
mod tests {
    use super::Fields;

    #[test]
    fn sampler_preserves_console_mip_bias_for_mip_bias_module() {
        let color = Fields {
            mag: 3,
            min: 3,
            mip: 2,
            mode: 0,
            address: [1, 1, 1],
            anisotropy: 8,
            compare: 1,
            min_lod: 0.0,
            max_lod: 13.0,
            bias: 0.0,
            border: [0.0; 4],
        };
        assert_eq!(color.host().MipLODBias, 0.0);
        assert_eq!(color.host().MaxAnisotropy, 16);

        let shadow_cmp = Fields { compare: 4, ..color };
        assert_eq!(shadow_cmp.host().MipLODBias, 0.0);
    }
}
