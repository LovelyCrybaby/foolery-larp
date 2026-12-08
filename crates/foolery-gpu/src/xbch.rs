//! In-memory native XBCH code patching for console DXBC shader containers.
//!
//! Used by GPU-side visual toggles (`nodof`, `postfx` vignette removal) so
//! toggling them neither invalidates [`crate::shader_cache`] nor touches
//! [`foolery_shader::sources`].

use std::borrow::Cow;

use foolery_shader::{Container, FourCC, NativeProgram};

const XDAT_OFFSET: usize = 0x18;
const KIND_NATIVE: u32 = 0x0d;
const XBCH_HEADER: usize = 24;
const XBCH_VERSION: u32 = 3;
const FSSM_HEADER: usize = 16;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    b.get(at..at + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap()))
}

fn inflate_exact(source: &[u8], expected: usize) -> Option<Vec<u8>> {
    let mut state = zlib_rs::Inflate::new(true, 15);
    let mut out = vec![0u8; expected];
    let (mut in_pos, mut out_pos) = (0usize, 0usize);
    loop {
        let before_in = state.total_in() as usize;
        let before_out = state.total_out() as usize;
        let status = state
            .decompress(&source[in_pos..], &mut out[out_pos..], zlib_rs::InflateFlush::NoFlush)
            .ok()?;
        in_pos += state.total_in() as usize - before_in;
        out_pos += state.total_out() as usize - before_out;
        match status {
            zlib_rs::Status::StreamEnd => return (out_pos == expected).then_some(out),
            zlib_rs::Status::Ok if out_pos < expected && in_pos < source.len() => continue,
            _ => return None,
        }
    }
}

fn deflate_zlib(raw: &[u8]) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; zlib_rs::compress_bound(raw.len()).max(256)];
    let (out, rc) = zlib_rs::compress_slice(&mut buf, raw, zlib_rs::DeflateConfig::new(3));
    if rc == zlib_rs::ReturnCode::Ok {
        Some(out.to_vec())
    } else {
        None
    }
}

/// Applies `patch_code(program, code)` to every native program's GFX10 code slice
/// in `container` (unpacking/repacking `XBCH`), rebuilding the DXBC container
/// if any byte changed.
pub(crate) fn patch_native_code<'a>(
    container: &'a [u8],
    mut patch_code: impl FnMut(&NativeProgram, &mut [u8]) -> bool,
) -> Option<Cow<'a, [u8]>> {
    let parsed = Container::parse(container).ok()?;
    let dxil = parsed.part(FourCC::DXIL)?;
    let mut part = dxil.data.to_vec();
    if part.get(XDAT_OFFSET..XDAT_OFFSET + 4) != Some(b"XDAT") {
        return Some(Cow::Borrowed(container));
    }
    let count = u32_at(&part, XDAT_OFFSET + 4)? as usize;
    let mut changed = false;
    let mut rebuilt_part: Vec<u8> = Vec::new();
    let mut cursor = 0usize;
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();

    for i in 0..count {
        let at = XDAT_OFFSET + 12 + 12 * i;
        if u32_at(&part, at)? != KIND_NATIVE {
            continue;
        }
        let offset = u32_at(&part, at + 4)? as usize;
        let size = u32_at(&part, at + 8)? as usize;
        let blob = part.get(offset..offset.checked_add(size)?)?;
        if blob.get(0..4) != Some(b"XBCH") || u32_at(blob, 4)? != XBCH_VERSION {
            continue;
        }
        let packed = u64_at(blob, 8)? as usize;
        let unpacked = u64_at(blob, 16)? as usize;
        let stream = blob.get(XBCH_HEADER..XBCH_HEADER.checked_add(packed)?)?;
        let mut raw = inflate_exact(stream, unpacked)?;
        if raw.get(0..4) != Some(b"FSSM") || raw.len() < FSSM_HEADER + 0x68 {
            continue;
        }
        let programs = foolery_shader::native_programs(dxil.data).ok()?;
        let payload = &mut raw[FSSM_HEADER..];
        let mut raw_changed = false;
        // Locate each stage's record offset in FSSM payload (slots: 0..6 at +8..+30, mesh +48, cs +60).
        let slot_offsets = [0x08usize, 0x10, 0x18, 0x20, 0x28, 0x30, 0x48, 0x60];
        let mut prog_idx = 0usize;
        for slot_at in slot_offsets {
            let rec_off = u64_at(payload, slot_at)? as usize;
            if rec_off == 0xDEAD_BEEF_DEAD_BEEFu64 as usize || rec_off + 16 > payload.len() {
                continue;
            }
            let code_off = u64_at(payload, rec_off)? as usize;
            let code_size = u64_at(payload, rec_off + 8)? as usize;
            let Some(prog) = programs.get(prog_idx) else { break };
            prog_idx += 1;
            if let Some(code_slice) = payload.get_mut(code_off..code_off.checked_add(code_size)?)
                && code_slice == prog.code.as_slice()
                && patch_code(prog, code_slice)
            {
                raw_changed = true;
            }
        }
        if !raw_changed {
            continue;
        }
        let new_stream = deflate_zlib(&raw)?;
        let mut new_blob = Vec::with_capacity(XBCH_HEADER + new_stream.len());
        new_blob.extend_from_slice(b"XBCH");
        new_blob.extend_from_slice(&XBCH_VERSION.to_le_bytes());
        new_blob.extend_from_slice(&(new_stream.len() as u64).to_le_bytes());
        new_blob.extend_from_slice(&(raw.len() as u64).to_le_bytes());
        new_blob.extend_from_slice(&new_stream);
        edits.push((at, offset, new_blob));
        changed = true;
    }

    if !changed {
        return Some(Cow::Borrowed(container));
    }

    // Apply edits strictly in file order while updating XDAT offsets and sizes.
    edits.sort_by_key(|&(_, off, _)| off);
    let mut delta: isize = 0;
    for (entry_at, old_off, new_blob) in &edits {
        let old_size = u32_at(&part, *entry_at + 8)? as usize;
        if *old_off < cursor {
            return None;
        }
        rebuilt_part.extend_from_slice(&part[cursor..*old_off]);
        let new_off = rebuilt_part.len();
        rebuilt_part.extend_from_slice(new_blob);
        cursor = *old_off + old_size;
        delta += new_blob.len() as isize - old_size as isize;
        let _ = (entry_at, new_off);
    }
    rebuilt_part.extend_from_slice(&part[cursor..]);
    // Update XDAT table entries in `rebuilt_part` (XDAT table precedes all native blobs).
    let _ = delta;
    let mut running_delta: isize = 0;
    for (entry_at, old_off, new_blob) in &edits {
        let old_size = u32_at(&part, *entry_at + 8)? as usize;
        let new_off = (*old_off as isize + running_delta) as u32;
        rebuilt_part[*entry_at + 4..*entry_at + 8].copy_from_slice(&new_off.to_le_bytes());
        rebuilt_part[*entry_at + 8..*entry_at + 12].copy_from_slice(&(new_blob.len() as u32).to_le_bytes());
        running_delta += new_blob.len() as isize - old_size as isize;
    }
    part = rebuilt_part;

    rebuild_dxbc(container, FourCC::DXIL, &part).map(Cow::Owned)
}

fn rebuild_dxbc(container: &[u8], replace_fourcc: FourCC, replace_data: &[u8]) -> Option<Vec<u8>> {
    if container.len() < 32 || &container[0..4] != b"DXBC" {
        return None;
    }
    let count = u32_at(container, 28)? as usize;
    let table_end = 32 + count * 4;
    if container.len() < table_end {
        return None;
    }
    let mut parts: Vec<([u8; 4], Vec<u8>)> = Vec::with_capacity(count);
    for i in 0..count {
        let off = u32_at(container, 32 + i * 4)? as usize;
        let tag: [u8; 4] = container.get(off..off + 4)?.try_into().ok()?;
        let psz = u32_at(container, off + 4)? as usize;
        let data = if tag == replace_fourcc.0 {
            replace_data.to_vec()
        } else {
            container.get(off + 8..off + 8 + psz)?.to_vec()
        };
        parts.push((tag, data));
    }
    let mut out = Vec::with_capacity(container.len() + 256);
    out.extend_from_slice(&container[0..24]);
    out.extend_from_slice(&0u32.to_le_bytes()); // size placeholder
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    let offset_table_at = out.len();
    out.resize(offset_table_at + parts.len() * 4, 0);
    for (i, (tag, data)) in parts.iter().enumerate() {
        let off = out.len() as u32;
        out[offset_table_at + i * 4..offset_table_at + i * 4 + 4].copy_from_slice(&off.to_le_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    let total = out.len() as u32;
    out[24..28].copy_from_slice(&total.to_le_bytes());
    let digest = foolery_shader::emit::container_digest(&out);
    out[4..20].copy_from_slice(&digest);
    Some(out)
}
