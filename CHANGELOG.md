# Changelog — Thanos Larp

## Custom Build (World Trigger Tactical HUD + DX12/DirectStorage Optimizations)

### Visuals, UI & Branding
- **Custom In-Game HUD & Branding (`overlay.rs`, `menu.rs`, `font.rs`)**:
  - Added new World Trigger octagonal icon (`Thanos Larp.ico` + embedded PE resource icon) and banner branding (`Thanos Larp` across launcher, window title, logs, and `THANOS_*` env bridge).
- **RDNA 4 Visual & Artifact Fixes**:
  - Fixed breakable-glass / vehicle alpha prepass artifact (`cad3ecfdcdcf2a7d` handling in `pipeline/make.rs`).
  - Tuned FSR 3.1 upscaling & frame-generation defaults for cleaner fast-turn & vehicle rendering without ghosting.

### Performance & Streaming Optimizations (Zero Visual Downside)
- **Inline Cache-Local Root Constants (`ConstWords`)** in `draw.rs`: eliminates per-reset heap allocator churn for root constant slots `<= 16` dwords across both `Root::Constants` and `Sent::had`.
- **Zero-Allocation Draw Table Staging (`THANOS_OPT_DRAW_SCRATCH`)** in `draw.rs`: reuses `twins`, `kinds`, and `viewed` vectors across draw calls inside `State::scratch`.
- **Coalesced Resource & UAV Barrier Batching (`THANOS_OPT_BARRIER_BATCH`)** in `host.rs`: batches consecutive barriers in buffer copies and HUD-less present transitions, and uses an 8-slot stack array in `HostList::own_back`.
- **Parallel Overlapped Win32 DirectStorage Reads (`THANOS_DSTORAGE_OVERLAPPED`)** in `dstorage.rs`: opens archive files with `FILE_FLAG_OVERLAPPED | FILE_FLAG_RANDOM_ACCESS` and per-worker Win32 events so streaming threads read concurrently without Windows kernel `FILE_OBJECT` lock contention.
- **Dynamic Buffer Dirty-Chunk Diffing (`THANOS_OPT_BUFOBJ_DIFF`)** in `shadow.rs`: uploads only dirty chunks of GPU-read-only buffers (`4 KiB..=4 MiB` guard for 16 GB RAM safety).
- **Windows 11 EcoQoS Opt-Out & Process Scheduling (`THANOS_OPT_PROCESS_QOS`)** in `runtime.rs`: adds `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` opt-out alongside timer resolution and sets `ABOVE_NORMAL_PRIORITY_CLASS` (while background PSO/reaper workers stay `BELOW_NORMAL`).
- **Lock-Free Parallel Refresh Pool (`THANOS_OPT_WIDE_LOCKFREE`) & Reusable Batch Scratch** in `shadow.rs` & `host.rs`: eliminates double-boxed job closures, per-job mutex contention, and per-submission `ask_ahead` vector allocations.
- **Zero-Allocation Barrier State & O(1) PSO Tracking** in `barriers.rs`, `host.rs`, & `draw.rs`: batches `stated` lock acquisition per `Barrier()` call (`THANOS_OPT_BARRIER_BATCH`) and tracks bound pipelines via integer-keyed `FastMap` (`used_pipeline_id`).
- **TDR Health Check (`tdr.rs`)**: warns cleanly at startup if Windows `TdrDelay` / recovery settings risk premature driver timeouts.

---

## Base v5.5.x Milestones
- **v5.5.3**: Indirect-draw pipeline waits (`THANOS_INDIRECT_WAIT`), `AMD Crash Fix = On (all AMD cards)` default, Launcher `Export / Import Settings`.
- **v5.5.2**: RX 7000 & RX 9000 shader crash workarounds, `Check for Updates`, `Open Logs Folder`, `SwapBuffers=2` & `SendAsPrepared=On` defaults.
- **v5.5.1**: First-start precompile guide, `Button Prompts = Auto`, aircraft keyboard flight controls, non-colliding Kerosene hotkeys (`F2`/`F4`/`F6`/`F12`).
- **v5.5**: State shadowing, reusable `dstorage` & `apu` buffers, `GPU_UPLOAD_HEAP` / ReBAR direct feed, WDDM tiered residency priority, and async ordered saves.
