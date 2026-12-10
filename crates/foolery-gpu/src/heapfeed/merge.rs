//! Last-writer-wins planning for a batch of fed-heap uploads.

use std::collections::BinaryHeap;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use super::Queued;
use crate::host::{CopyClass, CopyRef};

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var_os("FOOLERY_FEED_MERGE")
            .or_else(|| std::env::var_os("LARP_FEED_MERGE"))
            .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("false"))
    })
}

/// Copies `queued`, in the order queued, as pieces apart: each byte of the
/// card buffer from the last copy queued that writes it. A sweep over the
/// copies by place with the copies over the place in a heap by their order
/// queued (the latest on top); a piece ends where its copy ends or the next
/// copy begins.
pub(super) fn plan<'a>(queued: &'a [Queued], to: &'a ID3D12Resource) -> Vec<CopyRef<'a>> {
    let mut pieces: Vec<CopyRef<'_>> = Vec::with_capacity(queued.len());
    sweep(
        queued.len(),
        |i| (queued[i].at, queued[i].len),
        |i, pos, len| {
            let q = &queued[i];
            let offset = q.offset + (pos - q.at);
            match pieces.last_mut() {
                Some(last)
                    if last.at + last.len == pos
                        && last.offset + last.len == offset
                        && last.from.as_raw() == q.buffer.as_raw() =>
                {
                    last.len += len;
                }
                _ => pieces.push(CopyRef {
                    class: CopyClass::Heap,
                    to,
                    from: &q.buffer,
                    offset,
                    at: pos,
                    len,
                    alias_init: false,
                }),
            }
        },
    );
    pieces
}

fn sweep(n: usize, range: impl Fn(usize) -> (u64, u64), mut emit: impl FnMut(usize, u64, u64)) {
    let mut order: Vec<usize> = (0..n).filter(|&i| range(i).1 > 0).collect();
    order.sort_unstable_by_key(|&i| (range(i).0, i));
    // (order queued, end)
    let mut over: BinaryHeap<(usize, u64)> = BinaryHeap::new();
    let mut k = 0usize;
    let mut pos = 0u64;
    loop {
        if over.is_empty() {
            let Some(&i) = order.get(k) else { break };
            pos = range(i).0;
        }
        while let Some(&i) = order.get(k) {
            let (start, len) = range(i);
            if start > pos {
                break;
            }
            over.push((i, start + len));
            k += 1;
        }
        while let Some(&(_, end)) = over.peek() {
            if end > pos {
                break;
            }
            over.pop();
        }
        let Some(&(i, end)) = over.peek() else {
            continue;
        };
        let next = order.get(k).map_or(u64::MAX, |&j| range(j).0);
        let stop = end.min(next);
        emit(i, pos, stop - pos);
        pos = stop;
    }
}

#[cfg(test)]
mod tests {
    use super::sweep;

    #[test]
    fn disjoint_plan_replays_last_writer_even_when_a_copy_is_split() {
        let ranges = [(1, 12), (4, 5), (17, 1), (6, 8), (17, 0), (1, 1)];
        let mut expected = [None; 20];
        for (i, (at, len)) in ranges.into_iter().enumerate() {
            for byte in at..at + len {
                expected[byte] = Some((i, byte - at));
            }
        }
        let mut actual = [None; 20];
        sweep(
            ranges.len(),
            |i| (ranges[i].0 as u64, ranges[i].1 as u64),
            |i, start, len| {
                for byte in start as usize..(start + len) as usize {
                    assert!(actual[byte].is_none());
                    actual[byte] = Some((i, byte - ranges[i].0));
                }
            },
        );
        assert_eq!(actual, expected);
    }
}
