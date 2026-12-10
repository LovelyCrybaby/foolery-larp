//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Every optimization defaults to ON; set `<FLAG>=0` or `<FLAG>=off` to
//! disable it for A/B testing without rebuilding.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::OnceLock;

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = std::env::var_os(var)
            .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"));
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "FOOLERY_FAST_HEAP_TABLES", "fast heap table cache")
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "FOOLERY_OPT_COPY_BATCH", "copy-upload batching & coalescing")
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "FOOLERY_OPT_VIEW_MIRROR", "descriptor view mirror fast path")
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "FOOLERY_OPT_LIST_REUSE", "command-list reset/recycle fast path")
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
    )
}

#[inline]
pub(crate) fn opt_dred_dedup() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_DRED_DEDUP",
        "deduplicated consecutive DRED SetMarker program notes",
    )
}

#[inline]
pub(crate) fn opt_pipeline_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_PIPELINE_CACHE",
        "per-draw resolved host pipeline reuse",
    )
}

#[inline]
pub(crate) fn opt_commit_trim() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_COMMIT_TRIM",
        "commit-headroom-aware idle host copy & snapshot eviction",
    )
}

static EVEN_PACING_OVERRIDE: AtomicU8 = AtomicU8::new(0);
static CLOSE_RECOVER_OVERRIDE: AtomicU8 = AtomicU8::new(0);

/// Sets an explicit runtime override for even frame pacing (`None` uses env).
pub fn set_even_pacing(mode: Option<bool>) {
    EVEN_PACING_OVERRIDE.store(
        match mode {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        },
        Relaxed,
    );
}

/// Sets an explicit runtime override for invalid command-list close recovery (`None` uses env).
pub fn set_close_recover(mode: Option<bool>) {
    CLOSE_RECOVER_OVERRIDE.store(
        match mode {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        },
        Relaxed,
    );
}

#[inline]
pub(crate) fn opt_even_pacing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    match EVEN_PACING_OVERRIDE.load(Relaxed) {
        1 => false,
        2 => true,
        _ => env_bool(
            &ON,
            "FOOLERY_OPT_EVEN_PACING",
            "even frame pacing without below-cap catch-up bursts",
        ),
    }
}

const HIGH_RAM_MIN_BYTES: u64 = 24 << 30;

fn env_override(var: &str) -> Option<bool> {
    let raw = std::env::var_os(var)?;
    let s = raw.to_string_lossy();
    let trimmed = s.trim();
    if ["1", "on", "true", "yes"].iter().any(|v| trimmed.eq_ignore_ascii_case(v)) {
        Some(true)
    } else if ["0", "off", "false", "no"].iter().any(|v| trimmed.eq_ignore_ascii_case(v)) {
        Some(false)
    } else {
        None
    }
}

fn opt_high_ram_perf_for(override_val: Option<bool>, total_ram: Option<u64>) -> bool {
    override_val.unwrap_or_else(|| total_ram.is_some_and(|b| b >= HIGH_RAM_MIN_BYTES))
}

fn opt_heap_ahead_for(override_val: Option<bool>, _cpus: usize, _total_ram: Option<u64>) -> bool {
    override_val.unwrap_or(false)
}

fn opt_record_priority_for(override_val: Option<bool>, _cpus: usize) -> bool {
    override_val.unwrap_or(false)
}

#[inline]
pub(crate) fn opt_high_ram_perf() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_high_ram_perf_for(
            env_override("FOOLERY_OPT_HIGH_RAM_PERF"),
            crate::host::total_physical_ram(),
        );
        tracing::info!(on, "perf: high-RAM residency for host copies, upload arenas, and snapshot pools (FOOLERY_OPT_HIGH_RAM_PERF)");
        on
    })
}

#[inline]
pub(crate) fn opt_bufobj_diff() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_BUFOBJ_DIFF",
        "dirty-chunk diffing for dynamic GPU-read-only buffer object uploads",
    )
}

#[inline]
pub(crate) fn opt_draw_scratch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_DRAW_SCRATCH",
        "reused per-list draw scratch buffers (zero-alloc table staging)",
    )
}

#[inline]
pub(crate) fn opt_barrier_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_BARRIER_BATCH",
        "batched D3D12 resource & UAV barriers",
    )
}

#[inline]
pub(crate) fn opt_wide_lockfree() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_WIDE_LOCKFREE",
        "lock-free atomic countdown & unboxed dispatch in parallel refresh pool",
    )
}

#[inline]
pub(crate) fn close_recover() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    match CLOSE_RECOVER_OVERRIDE.load(Relaxed) {
        1 => false,
        2 => true,
        _ => env_bool(
            &ON,
            "FOOLERY_CLOSE_RECOVER",
            "recover from invalid host command list close instead of aborting",
        ),
    }
}

#[inline]
pub(crate) fn opt_heap_ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let on = opt_heap_ahead_for(
            env_override("FOOLERY_OPT_HEAP_AHEAD"),
            cpus,
            crate::host::total_physical_ram(),
        );
        tracing::info!(on, cpus, "perf: background pre-allocation of 128 MiB placed buffer heaps (FOOLERY_OPT_HEAP_AHEAD)");
        on
    })
}

#[inline]
pub(crate) fn opt_record_priority() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let on = opt_record_priority_for(env_override("FOOLERY_OPT_RECORD_PRIORITY"), cpus);
        tracing::info!(on, cpus, "perf: above-normal OS thread priority for command recording and submission (FOOLERY_OPT_RECORD_PRIORITY)");
        on
    })
}

/// Raises the calling thread's OS scheduling priority once to
/// `THREAD_PRIORITY_ABOVE_NORMAL` when `FOOLERY_OPT_RECORD_PRIORITY` is enabled.
/// Prevents Windows background and I/O threads from preempting frame recording,
/// GPU submission, or presentation on 8-core CPUs.
#[inline]
pub(crate) fn raise_record_thread_priority() {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    DONE.with(|done| {
        if done.get() {
            return;
        }
        done.set(true);
        if !opt_record_priority() {
            return;
        }
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY: current pseudo-thread handle and a valid priority constant.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{opt_heap_ahead_for, opt_high_ram_perf_for, opt_record_priority_for};

    #[test]
    fn high_ram_perf_auto_gates_on_24gb() {
        assert!(!opt_high_ram_perf_for(None, Some(16 << 30)));
        assert!(opt_high_ram_perf_for(None, Some(32 << 30)));
        assert!(opt_high_ram_perf_for(Some(true), Some(16 << 30)));
        assert!(!opt_high_ram_perf_for(Some(false), Some(32 << 30)));
    }

    #[test]
    fn heap_ahead_and_record_priority_default_off_unless_explicitly_enabled() {
        assert!(!opt_heap_ahead_for(None, 8, Some(16 << 30)));
        assert!(!opt_heap_ahead_for(None, 16, Some(16 << 30)));
        assert!(opt_heap_ahead_for(Some(true), 16, Some(16 << 30)));
        assert!(!opt_record_priority_for(None, 8));
        assert!(!opt_record_priority_for(None, 16));
        assert!(opt_record_priority_for(Some(true), 16));
    }
}

/// Whether to install the title's native fence wait detour on supported builds.
pub fn opt_fence_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "FOOLERY_OPT_FENCE_WAIT", "title fence wait")
}
