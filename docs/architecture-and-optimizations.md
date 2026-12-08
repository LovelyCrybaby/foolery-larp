# Architecture & Runtime Optimizations — Thanos Larp

## System Overview

```
Console Executable (game_scarlett_master.exe)
   ├── PE Loader & Patcher (crates/foolery-pe, foolery-loader)
   ├── HLE OS Layer (crates/foolery-hle)
   │     ├── DirectStorage (dstorage.rs) ──> Overlapped Win32 I/O + AVX2 BCPack + Disk Store
   │     ├── Audio (apu.rs / acphal)     ──> XMA2 + Opus-Pure + Pitch/Sample-Rate Resampling
   │     └── Input (gameinput)           ──> Raw Input M&K + Native DualSense/DS4 HID
   ├── Shader & Pipeline Engine (crates/foolery-shader, foolery-pipeline)
   │     └── Console IL -> DXIL (dxc sm_6_6) -> Precompiled Blob Cache (cache\pipelines\)
   └── Direct3D 12 Backend (crates/foolery-gpu)
         ├── Write-Watch Shadow Memory + GPU_UPLOAD_HEAP (ReBAR Direct Feed)
         ├── Zero-Alloc Draw Command Submission (ConstWords + Draw Scratch)
         ├── Coalesced Barrier Batching & WDDM Tiered Residency Priority
         └── FSR 3.1 / 4 + Anti-Lag 2 + World Trigger HUD Overlay (F3 / F9)
```

---

## Key Runtime Optimization Switches (`THANOS_*`)

All switches default **ON** unless noted and are bridged automatically into internal slots at startup without breaking precompiled shader cache keys:

| Variable | Default | Purpose |
|---|---|---|
| `THANOS_OPT_DRAW_SCRATCH` | `1` | Reuses per-list staging scratch (`twins`, `kinds`, `viewed`) to eliminate per-draw heap allocations in `State::stage_lists`. |
| `THANOS_OPT_BARRIER_BATCH` | `1` | Batches consecutive `ResourceBarrier` / UAV barriers in card uploads, present copies, and `stated_batch` texture barriers, and stack-allocates `own_back` transitions (`<= 8`). |
| `THANOS_OPT_WIDE_LOCKFREE` | `1` | Uses lock-free atomic countdown (`WideSync`) and direct unboxed dispatch across the parallel shadow-refresh and snapshot worker pool. |
| `THANOS_OPT_PROCESS_QOS` | `1` | Opts out of Windows 11 EcoQoS execution-speed throttling alongside `timeBeginPeriod(1)` and sets `ABOVE_NORMAL_PRIORITY_CLASS` (background workers stay `BELOW_NORMAL`). |
| `THANOS_DSTORAGE_OVERLAPPED` | `1` | Uses companion `FILE_FLAG_OVERLAPPED \| FILE_FLAG_RANDOM_ACCESS` handles + per-worker Win32 events so streaming threads bypass kernel `FILE_OBJECT` serialization. |
| `THANOS_OPT_BUFOBJ_DIFF` | `1` | Diffs dirty chunks (`4 KiB..=4 MiB` bounded) for dynamic GPU-read-only buffer uploads instead of re-uploading untouched bytes. |
| `THANOS_OPT_COPY_BATCH` | `1` | Batches upload-copy ranges onto GPU queues. |
| `THANOS_OPT_LIST_REUSE` | `1` | Reuses command list vectors/capacity across resets (`<= 256 KiB` cap). |
| `THANOS_OPT_EVEN_PACING` | `1` | High-resolution waitable timer pacing (`0.5 ms` granularity) preventing post-hitch catch-up bursts. |
| `THANOS_FAST_HEAP_TABLES` | `1` | Early `(list_id, heaps)` fast check in descriptor table lookups. |
| `THANOS_RESIDENCY_PRIORITY` | `1` | Assigns WDDM `HIGH` / `ELEVATED` residency priority to render targets, depth buffers, frame-gen surfaces, and card heaps. |
| `THANOS_ANTILAG2` | `0` (set `1` via Launcher) | Enables AMD Anti-Lag 2 pacing & safe pairing with FSR Frame Generation. |
| `THANOS_MIP_BIAS` | `auto-soft` | Applies crisp mip-bias compensation scaled to upscaler factor. |
| `THANOS_LUMASHARPEN` | `0.65` (extra) | Contrast-adaptive post-upscale sharpening strength. |

---

## Shader Cache Compatibility Note

Precompiled pipeline caches (`cache\pipelines\`) depend on shader translation switches (`foolery_shader::SWITCHES`, such as `WaveLanes` and `AMD Crash Fix`). **Thanos Larp** maps all `THANOS_*` branding and performance flags cleanly without mutating shader cache keys, preserving existing 96k+ pipeline caches.
