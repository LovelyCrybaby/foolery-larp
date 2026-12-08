//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Every optimization defaults to ON; set `<FLAG>=0` or `<FLAG>=off` to
//! disable it for A/B testing without rebuilding.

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

#[inline]
pub(crate) fn opt_even_pacing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_EVEN_PACING",
        "even frame pacing without below-cap catch-up bursts",
    )
}

#[inline]
pub(crate) fn opt_high_ram_perf() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "FOOLERY_OPT_HIGH_RAM_PERF",
        "high-RAM residency for host copies, upload arenas, and snapshot pools",
    )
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
    env_bool(
        &ON,
        "FOOLERY_CLOSE_RECOVER",
        "recover from invalid host command list close instead of aborting",
    )
}
