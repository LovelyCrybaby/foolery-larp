//! Depth-of-field toggle (`FOOLERY_DOF=off`): disables DoF blur in-memory
//! by swapping `CS_Composite_19260497` (`8bdf68156179f2a0`) for the title's own
//! sharp `CS_SkipComposite_a818a0ae` copy code (adjusted to `8bdf6815`'s table 1
//! layout) and short-circuiting pure compute DoF bokeh/prefilter passes.
//!
//! Everything happens on `container` bytes inside `foolery-gpu` so
//! `foolery_shader::sources()` and the user's precompiled shader cache remain
//! completely intact.

use std::borrow::Cow;
use std::sync::OnceLock;

/// `FOOLERY_DOF=off|0|false|no` disables Depth of Field; enabled by default.
pub(crate) fn off() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| {
        let val = std::env::var("FOOLERY_DOF").ok().or_else(|| std::env::var("JAXE_DOF").ok());
        let is_off = val
            .as_deref()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
        if is_off {
            tracing::info!("depth of field: off (FOOLERY_DOF=on keeps it)");
        }
        is_off
    })
}

const CS_COMPOSITE_HASH: &str = "8bdf68156179f2a0";
const S_NOP: u32 = 0xBF80_0000;
const S_ENDPGM: u32 = 0xBF81_0000;

/// Intermediate compute-DoF blur/prefilter/classify hashes whose only consumer
/// is `CS_Composite` (`8bdf68156179f2a0`). Replaced with `s_endpgm` when DoF is
/// disabled so they cost ~0 GPU time.
const PURE_COMPUTE_DOF_BLUR: &[&str] = &[
    "4996d173208d83eb", // CS_AutofocusSceneDepthScanInitialReduction_cac01a67
    "c3ed1564a33b2649", // CS_AutofocusSceneDepthScanFinalReduction_a00a21f4
    "2bfdc19dc1f25b3a", // CS_ComputeLensParameters_42442947
    "317f9d22d946ff2e", // CS_TileClassificationDownsample8x8_3a39267b
    "291822a279c07067", // CS_DOF2TileClassificationDownsample8x8_3a39267b
    "6aa0d2e1c65940f3", // CS_TileClassificationDownsample3x3_202d41a7
    "2b17036bf3a1d615", // CS_TileClassificationNeighborhood3x3_f310e022
    "f83f0ca30c60c3ac", // CS_TileClassificationNeighborhood3x3WithLookingGlassMask_f310e022
    "f8a6133bfedc5759", // CS_TileClassificationNeighborhoodBoundary_38d976c4
    "445c61b3089eb8f0", // CS_TileClassificationNeighborhoodBoundaryWithLookingGlassMask_38d976c4
    "625d0224090f4914", // CS_PrefilterColor_ff3b9f16
    "44fdeb707f882b7d", // CS_PrefilterBoundaryColor_2f0c1193
    "eeed5064d5ad1c77", // CS_PrefilterColorFullRes_ff3b9f16
    "2d6aa72e59ad512f", // CS_PrefilterBoundaryColorFullRes_2f0c1193
    "71a05a51672e23a0", // CS_SimpleMainBlur_84889d4c
    "03c01507703d7449", // CS_MainBlur_446b3af2
    "e080e6a7cfb63a5b", // CS_ResetIndirectArgsBuffer_6615455a
];

/// GFX10 machine code of `CS_SkipComposite_a818a0ae` (`0e0a8a266fe79a4a`, 384 B)
/// with the 5 `sbase=s12` table-1 byte offsets shifted by `+0x60` (`0x00 -> 0x60`,
/// `0x40 -> 0xa0`, `0x60 -> 0xc0`, `0x80 -> 0xe0`, `0xa0 -> 0x100`) to match
/// `CS_Composite_19260497` (`8bdf68156179f2a0`)'s exact table-1 layout.
const SKIP_COMPOSITE_FOR_CS_COMPOSITE: [u32; 96] = [
    0xd580ebe2, 0x03ff69da, 0xb5b4af31, 0xd5805ac9, 0x03fe0fc2, 0xb9fbeee1, 0xbfa00003, 0xbe8c0305,
    0xbe8d0380, 0x7e0602f2, 0xf4080006, 0xfa0000e0, 0xf4080206, 0xfa000100, 0xbf8cc07f, 0xf4240404,
    0xfa000018, 0xf4200000, 0xfa000070, 0xf4080206, 0xfa0000a0, 0xbf8cc07f, 0x81000600, 0x7e040200,
    0xf40c0006, 0xfa0000c0, 0xe0002000, 0x80020202, 0xbf8c3f70, 0x7e100502, 0x8f098108, 0x9392ff08,
    0x00100010, 0x8713ff09, 0x0001fffe, 0xd7460005, 0x04050212, 0x4a080013, 0xf40c0206, 0xfa000060,
    0xbe9203ff, 0x14500000, 0xbe930380, 0x7e000d05, 0x7e020d04, 0x060000f0, 0x060202f0, 0x0e040011,
    0x0e020210, 0xbe9103ff, 0x00c00000, 0xb0100092, 0xbf8cc07f, 0xf09c0708, 0x00820001, 0xbf8c3f70,
    0xf0201f08, 0x00000004, 0xbf810000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000,
    0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000,
    0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000,
    0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000,
    0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000, 0xbf9f0000,
];

/// Returns an in-memory patched container when `FOOLERY_DOF=off` and `hash` is
/// one of the handled DoF compute programs; otherwise returns `Cow::Borrowed`.
pub(crate) fn container_for<'a>(hash: &str, bytes: &'a [u8]) -> Cow<'a, [u8]> {
    if !off() {
        return Cow::Borrowed(bytes);
    }
    if hash == CS_COMPOSITE_HASH {
        if let Some(patched) = crate::xbch::patch_native_code(bytes, |_prog, code| {
            let needed = SKIP_COMPOSITE_FOR_CS_COMPOSITE.len() * 4;
            if code.len() < needed {
                tracing::warn!(
                    hash,
                    slot_bytes = code.len(),
                    needed,
                    "depth of field: a program's code did not fit its slot again; left as it was"
                );
                return false;
            }
            for (i, slot) in code.chunks_exact_mut(4).enumerate() {
                let word = SKIP_COMPOSITE_FOR_CS_COMPOSITE.get(i).copied().unwrap_or(S_NOP);
                slot.copy_from_slice(&word.to_le_bytes());
            }
            true
        }) {
            return patched;
        }
    } else if PURE_COMPUTE_DOF_BLUR.contains(&hash)
        && let Some(patched) = crate::xbch::patch_native_code(bytes, |_prog, code| {
            if code.len() < 4 {
                return false;
            }
            code[0..4].copy_from_slice(&S_ENDPGM.to_le_bytes());
            for rest in code[4..].chunks_exact_mut(4) {
                rest.copy_from_slice(&S_NOP.to_le_bytes());
            }
            true
        })
    {
        return patched;
    }
    Cow::Borrowed(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_overlap_between_composite_and_blur() {
        assert!(!PURE_COMPUTE_DOF_BLUR.contains(&CS_COMPOSITE_HASH));
        assert_eq!(SKIP_COMPOSITE_FOR_CS_COMPOSITE[58], S_ENDPGM);
    }
}
