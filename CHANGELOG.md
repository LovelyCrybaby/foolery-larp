# Changelog — Thanos Larp

## v5.6.0 — ThanosLarp5.6 (release: RC1 + RC2 + RC3, audio fix)

> Everything in v5.6.0-rc1, -rc2 and -rc3 below, plus the audio fix. Built with MinGW (`x86_64-pc-windows-gnu`); checked with `cargo check --target x86_64-pc-windows-msvc --workspace --tests`. **Cache: FULL from v5.5.9** (the shader translator changed in RC1); from RC2/RC3 the cache is kept.

- **Audio fix: `TITLE_PRIO_CLAMP` off by default (launcher):** RC1 to RC3 clamped the game's thread priorities to "above normal", which put the game's audio thread level with its busy render and simulation threads, so it missed its deadlines under load (crackling, pops, dropouts). Testers confirmed that turning it off fixes the audio. The switch stays: `THANOS_TITLE_PRIO_CLAMP=1` in Extra turns it on.
- **Launcher: Font Spacing option** (05 // Controls, Mods & Utilities → *Font Spacing (launcher text)*: Normal / Relaxed / Wide, saved as `FontSpacing`, default Normal). Relaxed and Wide add space between the letters and lines of the launcher's own labels (WPF has no letter-spacing property, so a hair or thin space is placed between characters of the fixed labels); combo boxes, text fields and live status labels are left alone. Launcher only; the game is unchanged.

## v5.6.0-rc3 (FSR 4 frame generation car/shadow ghosting fix)

> Release candidate, pending testing. Everything in v5.6.0-rc2 plus the fix below. Checked with `cargo check --target x86_64-pc-windows-msvc --workspace --tests`; built with MinGW (`x86_64-pc-windows-gnu`); not run on Windows or a GPU. **Cache: keep** (the shader translator is unchanged since RC2; the UPDATE zip is enough over RC2).

- **FSR 4 frame generation car/shadow ghosting fix, on by default (`fgcar/post.rs`, `post.hlsl`; `THANOS_FG4_CAR_FIX=0` off, `THANOS_FG4_CAR_STRENGTH` 0..1, default 0.85):** AMD's FSR 4 ML generator is signed, so its passes cannot be swapped like FSR 3.1's. The car mask is now also built under FSR 4 FG and, once AMD has generated the in-between frame (in the AMD swap chain's generation callback, or after our own dispatch), a compute pass leans the generated colour toward the real frame on vehicle bodies, the road they uncover and the car's shadow zone (bodies by the strength, shadow/strips by 0.75 of it times their level). Formats or states it cannot handle leave the frame as AMD made it, with one log line. FSR 3.1 is unchanged. Untested on hardware.

## v5.6.0-rc2 (larp 1.3.0-experimental RC2 port: crash fixes, fence wait, RT structure cache, recorded prefetch)

> Release candidate, pending testing. Checked with `cargo check --target x86_64-pc-windows-msvc --workspace --tests`; built with MinGW (`x86_64-pc-windows-gnu`); not run on Windows or a GPU. **Cache: FULL** (the shader translator changed in v5.6.0).

- **Ultimate edition on by default (`xstore.rs`, launcher; from jaxe v2026.12.09.3):** the Store layer reports the Ultimate upgrade (`9PN4LLBR8RCH`) and the add-on pack (`9PLVSSH8849X`) as owned, so saves made with their items load correctly (makeup, ammo, autosave). New launcher setting **Ultimate Edition** (On/Off, default On, saved with the other settings and in export/import); Off sets `THANOS_OWNED_ADDONS=0` (standard edition). Before RC2 the add-ons were owned only with `THANOS_OWNED_ADDONS=1`, because some installs hung in the map, menus, cutscenes and vehicles with them owned: if that happens, set Ultimate Edition = Off.
- **Dynamic weather fix (sov87/larp-weather-fix, as GimzzyLarp 4.5.1 ships it), on by default** (`weather_dynamic.rs`; F10 `Weather fix` row, `THANOS_WEATHER_FIX=0` off). Ten hooks and one 3-byte patch on the title's weather code, placed only if all eleven sites match on build 1.0.2.1: weather that missions and scripts leave forced is released (15 s after a mission, 30 s after a save, 120 s in free roam); stale or mismatched weather holds are cleared; the timed-transition release and forecasts use the title's time offset; the previous-day lookup no longer wraps past the table on day 0; `_RESET_WEATHER_OVERRIDES` works; weather types missing from a season map to that season's version; the season follows the story, forward only. Nothing in it depends on the graphics card. The older single-hook fix (`THANOS_WEATHER_VERIFIED=1`) stays as the fallback, placed only when the dynamic fix is off or left out.
- **Crash and stability fixes (from RC2):**
  - Alias pool raised from 2 GiB to 4 GiB less a page (`hooks.rs`, larp #4585): Series X at 3840x2160 with every option at ultra broke at start. Reserved addresses only; no memory committed.
  - Shader IR: a VALU result written to a scalar register of 128 or higher is refused (`ir.rs`, `fields.rs`, #4293).
  - Loader: a cached "next page readable" answer is forgotten after 4096 uses (`console_insn.rs`, #4362): a page freed meanwhile no longer stays readable.
  - DirectStorage store: a failed open drains queued entries and refuses late ones (`store.rs`, #3292).
  - Retired staged descriptors are written null (`descriptor/stage.rs`, `descriptor/host.rs`, #5145).
  - AMD: three programs at which RX 7600 XT to RX 9070 XT drivers lose the device are left out (`pipeline/make.rs`, `THANOS_AMD_LEAVE_OUT=off` draws them).
  - Mesh draws use the list's cached `ID3D12GraphicsCommandList7` (`draw.rs`): no QueryInterface per draw.
- **Performance (from RC2):**
  - Fence wait (`hooks.rs`, `fence.rs`, on; `THANOS_OPT_FENCE_WAIT=0` off): the title's busy-wait on a fence becomes a short spin, then `WaitOnAddress`, woken when the fence is signalled. Retail 1.0.2.1 only.
  - DirectStorage: real-time priority is its own class (`dstorage.rs`, #4014): four classes, not three.
- **Replaced with RC2's versions (same launcher switches):**
  - `RT_FAST_TRACE=1` (`rtfast.rs`): `PREFER_FAST_TRACE` instead of `PREFER_FAST_BUILD` on top levels and on bottom levels never refitted (`all`: every build).
  - `RT_STRUCT_CACHE=1` (`rt/cache.rs`, new, launcher on): a reloaded bottom-level structure whose inputs match one already built reuses it. Bounded by `RT_STRUCT_CACHE_MB` (64) and `_SECS` (30); it lets go first when memory is short. `report` and `verify` modes are available.
  - `DSTORAGE_PREFETCH_MB=6144` (`dstorage/prefetch.rs`): the first run records the byte ranges read (`<cache>/dstorage/prefetch.bin`); later runs read them into the Windows file cache at low priority, stopping below 4 GB of free RAM (`DSTORAGE_PREFETCH_MIN_FREE_MB`).
  - `LOAD_RESET=1` (`hooks.rs`, `settings/menu.rs`): triggered when the title has built its render phases (a load's end), instead of guessed from DirectStorage reads. The frame reset toggles TAA and puts it back.
  - `STREAM_AUTO=1` (`pager.rs`): grows 256 MB at a time while the pool is full and the card has 2 GB to spare under its target, after 5 looks in a row (2 s apart). The ceiling is the title's budget, or a third of a card under 14 GB. Unlike RC2 it never shrinks: Thanos found that lowering the budget mid-world makes the title retry refused loads.
  - `ANISOTROPY=<2..16>` now also raises the shaders' static samplers (`sampler.rs`, `pipeline/host.rs`). Such pipelines get new cache entries, compiled again once.
- **Diagnostics (from RC2):** play.log starts with build, exe SHA-256, OS, CPU, memory and launch lines (`header.rs`), and the host device's `gpu` line (card, driver, memory). Memory lines gain process and system commit. `sessionwatch.rs` writes a once-a-minute line and warns when the GPU wait stays several times the run's best (`THANOS_SESSION_WATCH=0` off). A WARN appears once when a launch `--stream-budget` keeps the pool full (#4320). An unhandled access violation lists the faulting instruction and the memory the registers point at (`crash.rs`, #3345).
- **Other:** XMA overlap is carried at full precision (`xma.rs`, #4912): no click at a voice's seam for loud audio. A blank `THANOS_*` value counts as unset (`main.rs`, #5152). `RESIDENCY_ALIAS_POOL=1` (off) gives the alias pool's heap the render targets' residency priority.
- **Opt-in, off by default (RC2 has them on):** `THANOS_ASYNC_COMPUTE=1` keeps async compute on with the added recording threads (`subrender.rs`); `THANOS_RECORD_ORDER=1` takes each frame's recording tasks longest first (`subrender_order.rs`). Both are new upstream and change the title's render threads.
- **Not ported:** the shader optimiser's phi retyping and CFG simplification (#3883, #3758): Thanos's optimiser predates the 1.3.0 one they build on. `WEATHER=chapters`: the F10 Weather fix already sets the chapter's season, on the same hook. The owned-copy slab switch: Thanos has no slab.

## v5.6.0-rc1 (larp 1.3.0-experimental port: stutter log, AMD far-shadow fix, pipeline skip, native ultrawide, save flush, streaming/RT/load extras)

> Built here with `cargo check --target x86_64-pc-windows-msvc --workspace --tests` (stub DXC/MSVC tools, no link); not run on Windows or a GPU. **Cache: FULL** — `crates/foolery-shader` changed, so the first launch translates every shader again. Run `cargo test -p foolery-gpu -p foolery-hle -p foolery-game -p foolery-shader` on Windows before release.

- **Ported from larp 1.3.0 (each switch is `THANOS_<NAME>`; the launcher sets the defaults shown):**
  - `PRIORITY_BOOST=keep` (`placement.rs`): the title's `SetProcessPriorityBoost(.., TRUE)` is answered as done and not passed on (`report` passes it on and logs it).
  - `TITLE_PRIO_CLAMP=1` (`placement.rs`): the title's `SetThreadPriority` above "above normal" is clamped to it; counts at exit. **Off by default from v5.6.0**: it starved the game's audio thread.
  - `WAIT_SPIN_US=50` (`waits.rs`): `WaitForSingleObject(Ex)` spins up to 50 µs (max 200) before sleeping.
  - `ALIAS_SHARE`: now also on for cards of 16 GB or less (was Series S only).
  - `MESH_EXACT=1` (`lower.rs`): same as `MESH_COUNTS=exact`, now on for every vendor (changes the shader cache key).
  - `TEXTURE_AT_CACHE=1` (`resource.rs`), `COPY_MEMO=1` (`descriptor/host.rs`, `draw.rs`, `list.rs`), `KEEP_USED=1` (`pipeline/used.rs`, `used-pipelines.txt`).
  - Stutter log (`hitch.rs`, `stall.rs`, `made.rs`): frames of `HITCH_MS=40` ms or more are logged with what the frame waited on; `HITCH_STACKS_MS` (off) also samples the title's stacks.
  - Far-shadow flicker on AMD (`cullfirst.rs`, `pipeline/make.rs`): `SHADOW_WAIT` (on) waits for shadow pipelines instead of skipping their draws.
  - `PIPELINE_SKIP_MS=1500` (`pipeline/make.rs`): a pipeline still compiling is skipped for at most 1.5 s, at most 32 queued, then waited for.
  - `TILES_AFTER_COPIES` (on) (`sparse.rs`, `host.rs`): tile mappings of geometry wait for copies queued before them (race fix).
  - Square blocks in car-paint/glass reflections on wave32 cards (larp frontier 96e6ddc): CS_RayPrePass's two hashes run wave-wide (`whole.rs`); `idle_lds_reads.rs` replaced with larp's version (GenerateShadowMasks, tiled lights, transmission, CullWaterPatches and others kept within group memory).
  - F10 → Picture → **Weather fix** (`weather.rs`, `settings.rs`, off by default, `WEATHER_VERIFIED=1`).
- **Native ultrawide (`hooks.rs`, `run.rs`, `dxgi.rs`, `planes.rs`, launcher)**: 5120x1440, 3840x1600, 3440x1440, 3840x1200, 3840x1080 and 2560x1080 render at their own size when no ultrawide mod DLL is set (`THANOS_ULTRAWIDE_DLL`); the HUD stays 16:9 and centred. The stretch path is unchanged otherwise. The launcher offers 24:10, 16:5 and 32:9.
- **XeSS FG and Anti-Lag 2 (`antilag.rs`, `xefg.rs`)**: Anti-Lag 2 now stands aside for as long as Intel's swap chain presents (`xefg::paces`), and not only while XeSS FG is asked for. Before this, turning XeSS FG off in F10 started Anti-Lag 2 while XeLL still slept every frame, so two pacers held each tick. XeSS upscaling with Anti-Lag 2 was already allowed and is unchanged.
- **Saves flushed before the process ends (`xgamesave.rs`, `kernel.rs`, `lifecycle.rs`, `d3d12x.rs`)**: with asynchronous saves (default), the title exiting or terminating itself, closing the window, closing the console window or Ctrl+C, and a host GPU failure all wait until every submitted save is on disk first. They wait up to `THANOS_SAVE_FLUSH_MS` (default 8000, `0` off, at most 60000). A save left unwritten is logged.
- **Switches larp 1.3.0 names but has no code for (implemented here):**
  - `RT_FAST_TRACE=1` (`rt.rs`): structures built without a build preference get `PREFER_FAST_TRACE`; ones asked to build fast keep that, and updates keep the build's flags.
  - `LOAD_RESET=1` (`loadreset.rs`): a load is detected from DirectStorage reads (1 GB within 4 s, ended under 32 MB). The title's frame reset is requested 5 s later (`THANOS_LOAD_RESET_DELAY_MS`), at most once a minute.
  - `DSTORAGE_PREFETCH_MB=6144` (`dstorage/prefetch.rs`, 32 GB of RAM or more): the first run records the game files opened through DirectStorage (`dstorage-reads.txt` in the cache). Later runs read them, at background I/O priority, into the Windows file cache up to the given size.
  - `STREAM_AUTO=1`, `STREAM_FLOOR_MB=3600` (`pager.rs`, cards of 10 GB or more): the streaming pool starts at 3.6 GB. It grows by 512 MB, up to the title's own budget, when a hand-out was refused for the budget and the card has room. It never shrinks while the game runs. `--stream-budget` wins over it.
  - `ANISOTROPY`: alias of the existing `MIN_ANISOTROPY` floor, which already raises anisotropic samplers to 16x by default.
  - `RT_STRUCT_CACHE`: implemented in v5.6.0-rc2 from larp RC2.

## Unreleased (Stability pass from the 2026-12-09 log analysis: Anti-Lag 2 / FG separation, upscaler locked to launch, memory telemetry, background memory sweeper)

> Not compiled or run yet: built without a Rust toolchain or Windows. Build and run `cargo test -p foolery-gpu -p foolery-hle -p foolery-core` before release.

- **Anti-Lag 2 separated from Frame Generation by default (`Thanos Larp Cache.ps1`, `Thanos Larp.ps1`)**:
  - On Radeon with Low Latency = On, the launcher now sets `THANOS_ANTILAG2_FG=0`: Anti-Lag 2 runs whenever frame generation is off and pauses while frames are generated. Paired with FSR FG it held 20-180 ms of every frame in all lock-ups of the analysed logs (17 fps and 5 fps runs).
  - `AntiLagWithFG=On` in `Thanos Larp.ini` (new ini-only key, default `Off`) pairs them again. The launch summary shows `Anti-Lag 2 (paused during FG)` when it applies.

- **Anti-Lag 2 frame-generation safety switch reworked (`antilag.rs`)**:
  - Replaced the 8-in-a-row `>= 50 ms` streak breaker (holds of 35-50 ms never tripped it) with a governor that compares the time Anti-Lag 2 holds the tick with the tick-to-tick frame time over 2 s windows (at least 6 ticks; ticks over 1 s apart ignored).
  - At `>= 25%` of the frame time (`THANOS_ANTILAG2_FG_MAX_SHARE`, 5-95 percent, `0`/`off` disables) it pauses Anti-Lag 2 during frame generation for 15 s, then 30 s, then 60 s, and for the rest of the run after the 4th trip. One trip is forgiven after 2 min without one. Each trip is logged with share, hold, frame time and cooldown.
  - Runs only in the default proxy pairing (`=force` stays as asked). The F3 status line shows the cooldown left, `paused for this run (safety switch)` or `THANOS_ANTILAG2_FG=0`. 7 unit tests built from the logged runs.

- **Upscaler, quality preset and FSR version locked to launch time (`settings.rs`, `settings/menu.rs`, `locales/*.json`)**:
  - `upscaler`, `upscaler_mode` (native / quality / balanced / performance) and `fsr_version` are no longer changed by the F10/F3 menu while the title runs, and the menu does not write them to `settings.ini` (the launcher writes them at every start). Switching them mid-game stalled the title 2.4-2.7 s per switch, left title-memory windows over GPU-owned buffers (`regions` errors) and kept ~1.2 GB per new preset for the rest of the run.
  - The title's own render scale (`scaling_mode`) and frame generation (`frame_generation`, `frame_generator`, `fsr_fg_version`) stay changeable in F10. XeSS frame generation still has to be picked in the launcher before launch (its swap chain is made once, at start).
  - The F10 window shows a standing note on the Display and Perf pages (`Upscaler, quality preset & FSR version: set in the launcher before launch.`). The locked options read `launcher` in the "when" column, Enter on them shows the note instead of opening the picker, and refused changes are logged (`settings: menu change refused`). 5 new keys translated into all 7 languages.

- **GPU headroom advisory (`Thanos Larp Cache.ps1`)**:
  - Native render scale with frame generation shows a `GPU HEADROOM` note recommending Upscale Quality = Quality (Native + FG kept the GPU at ~100% in the lock-up logs).

- **Anti-Lag + frame generation hint (`Thanos Larp.ps1`, `settings/menu.rs`, `locales/*.json`)**:
  - Launcher (AMD): turning Low Latency on while FSR/DLSS frame generation is on, or the other way round, pops up a small amber tooltip under the control for 7 s: `Anti-Lag + frame generation slows memory cleanup a lot and can cause FPS drops.` While both are on, the hover tooltips of both controls lead with the same line.
  - F10 (AMD): changing `reflex` or frame generation so both are on shows the note `Anti-Lag + frame gen slows memory cleanup a lot: FPS can drop.` (all 7 languages).
  - Not shown for XeSS frame generation: it uses Intel XeLL, and Anti-Lag 2 steps aside for it.

- **XeSS checked against the SDK it downloads; XeSS frame generation used on Radeon again (`Thanos Larp Cache.ps1`, `Thanos Larp.ps1`)**:
  - Checked `xess.rs` and `xefg.rs` against the official XeSS SDK 3.0.2 headers and DLLs: every struct layout, enum value, init flag and function signature matches, every looked-up export exists (`libxess.dll` 2.0.2.68, `libxess_fg.dll` 1.3.1.78, `libxell.dll` 1.3.2.10), and the launcher's download (`XeSS_SDK_3.0.2.zip`) matches its SHA-256 and the `bin\` paths it copies from. XeSS frame generation officially runs on Radeon RX 5000+ and GeForce GTX 10+ (2x) since SDK 2.1; 3x/4x stay Intel Arc only.
  - `30 game, 60 shown` picks DLSS 2x on NVIDIA and XeSS 2x everywhere else (as in v5.5.9), FSR 2x if the XeSS download fails.
  - XeSS 3x/4x on non-Intel GPUs is sent as 2x with an `XESS` note (the SDK caps it there anyway).
  - The default upscaler stays FSR on AMD (Upscaler = Auto), also with XeSS frame generation. XeSS upscaling is used only when picked (Upscaler = XeSS).
  - The launch summary shows `XeLL (in place of Anti-Lag 2)` with XeSS frame generation.
  - Fix: when the XeSS download fails and the launch falls back to FSR frame generation on Radeon, `THANOS_FSR_FG_PROXY=1` is now set, as for any FSR frame generation there.

- **STABILITY FIRST button (`Thanos Larp.ps1`)**:
  - New button on 01 // CORE: Frame Generation Off, Low Latency On, Upscale Quality = Quality, High-RAM Residency Off below 40 GB of RAM, `30 game, 60 shown` becomes `30`. Saves `Thanos Larp.ini` and refreshes the summary. Resolution and everything else stay as they are.

- **Page file / commit limit check (`Thanos Larp Cache.ps1`, `Thanos Larp.ps1`)**:
  - Hardware detection now reads the commit limit (RAM + page file, `Win32_OperatingSystem.TotalVirtualMemorySize`) and whether the page file can grow (`AutomaticManagedPagefile`, `Win32_PageFileSetting` initial < maximum).
  - Below 48 GB it recommends a fixed page file of at least `48 - RAM` GB (initial = maximum). A growable page file gets its own warning, since growing it mid-game stalls for seconds and can fail at its cap. Notes show under the launch summary, in the cache log at launch and in `logs\settings-<stamp>.txt`.

- **High-RAM Residency forced Off below 40 GB (`Thanos Larp Cache.ps1`)**:
  - `THANOS_OPT_HIGH_RAM_PERF=1` is only sent with 40 GB of RAM or more, whatever `HighRamPerf` says (legacy ini files kept `On` on 32 GB PCs). The summary shows `RAM Perf Off (<40 GB RAM)` and a note when it overrides.

- **Release-build memory line (`host.rs`, `pipeline.rs`, `pipeline/make.rs`, `shadow.rs`)**:
  - After every perf breakdown: process committed / resident MB, card used / budget and shared MB, pipelines kept (graphics + compute, released), host copies (windows and buffers with bytes, read with `try_lock`, `busy` if contended), kept textures, list/scratch/upload counters, and sweep counts since the last line (slices run, sweeps put off while behind, tasks run by the memory sweeper). `THANOS_MEM_LINE=0` turns it off. `private_bytes()` is no longer diagnostics-only.

- **Background memory sweeper (`host.rs`, `shadow.rs`)**:
  - New `jaxe-mem-sweep` thread (started at the first submission). Every 250 ms, if the submitting thread has run no sweep slice for 1 s (it throttles its sweep to once per 5 s while flights are in the air, i.e. every task once per ~30 s), it rotates `shadow::let_go_idle` (with `copyslab::trim`), `shadow::trim_uploads` and `heapfeed::trim_uploads`.
  - All three only free memory the GPU has finished with: fence-gated by `finished()`, releases deferred through `retire_release` / `reap_now`, upload trims use `try_lock`, and idle-window removal is one hold of the table that also hands copies out. Descriptor staging, buffer reclaim and list saving stay on the submitting thread. `THANOS_MEM_SWEEPER=0` restores the old behaviour.

## v5.5.9 (AAA Copy-Slab Sub-Allocator Fix, Ultrawide Fix, Swap-Chain Stability & Experimental XeSS FG Notice)

- **Ultrawide Screen Fix (`Thanos Larp.ps1`, `Thanos Larp Cache.ps1`)**:
  - Fixed a bug where enabling **Ultrawide** always pointed `THANOS_ULTRAWIDE_DLL` at a missing `ultrawide\ultrawide-mod.dll` and skipped updating `settings.ini` `resolution`.
  - Added **`Fill / Stretch (Full Screen)`** to **05 // CONTROLS, MODS & UTILITIES → Ultrawide**, and updated **`Auto`**, **`2560x1080 (21:9)`**, **`3440x1440 (21:9)`**, and **`5120x1440 (32:9)`** so selecting Ultrawide automatically sets `THANOS_STRETCH=1` (`FOOLERY_STRETCH=1`) to fill ultrawide monitors edge-to-edge cleanly without black side bars when no external `ultrawide-mod.dll` is installed (while writing `ultrawide\uw-options.ini` and preserving `resolution` if `ultrawide\ultrawide-mod.dll` is provided).

- **Live Swap-Chain Transition Crash Fix (`xefg.rs`, `dlssfg.rs`, `host.rs`)**:
  - Fixed crashes when changing Frame Generation or resizing/rebuilding swap chains live (`F3` / `F10`) by destroying failed/partial XeSS FG and XELL contexts cleanly (`xefgSwapChainDestroy`, `xellDestroyContext`) with an `INIT_FAILED` latch reset on setting changes, replacing blocking `before_resize()` teardown with safe `dlssfg::release_swap_chain()` + ordered `PRESENT_CHAIN -> PRESENTING` locking, guarding FSR proxy swaps when XeSS FG owns the swap chain, and adding a `250 ms` swap-chain rebuild cooldown on transient creation errors.

- **Experimental Intel XeSS Frame Generation Notice (`Thanos Larp.ps1`, `foolery-game/src/settings.rs`)**:
  - Marked **Intel XeSS Frame Generation (`XeSS 2x / 3x / 4x`)** clearly as **Experimental** in both the Launcher and in-game settings: **XeSS FG can only be used if enabled and launched directly from the Launcher** (cannot be activated mid-session unless started from the Launcher with XeSS FG selected).

- **Building Lights Culling Protection & Anti-Lag 2 FG 6-FPS Clamp Recovery (`cullfirst.rs`, `antilag.rs`)**:
  - Added `CS_DistanceWindowEmissivesCulling` (`EmissivesCulling` / `WindowEmissive`) and `TV_Tiled_LocalLights` (`Tiled_LocalLights`) to `cullfirst` so building window emissive and tiled local light pipelines never get skipped or deferred under `Smooth` compile mode.
  - Added an automatic Anti-Lag 2 FG clamp circuit breaker (`antilag.rs`) that pauses Anti-Lag 2 for 15 seconds if it enters a sustained `>= 100 ms` per-frame pacing stall while Frame Generation is active, breaking the `5–6 FPS` feedback loop cleanly.

- **AAA-Hardened Shared Copy-Slab Sub-Allocation (`copyslab.rs`, `host.rs`, `shadow.rs`)**:
  - Enabled shared `64 MiB` buffer slab sub-allocation (`FOOLERY_COPY_SLAB`, opt-out via `FOOLERY_COPY_SLAB=0`) with a `16 MiB` per-placement cap (`> 16 MiB` fallback to committed UAV buffers) so world-entry buffer bursts avoid committed allocation stalls without spawning giant dedicated slabs.
  - Moved `CreateHeap`, `cardmem::figures()`, and released `ID3D12Heap` drops outside `STATE` mutexes and assigned `residency::Priority::Elevated` WDDM residency priority matching committed copy buffers.
  - Added GPU-fence quarantine for freed slices (`finished() >= until`), `D3D12_RESOURCE_BARRIER_TYPE_ALIASING` ahead of first copy/use on recycled slices (`host.rs`), and a shared immutable `64 KiB` zero-fill copy (`Host::zero_page`) for `[len..aligned]` tail padding (`shadow.rs`), eliminating `0x887A0006` GPU hangs while preserving full shader-cache compatibility.

- **Dense O(1) `heap_buffers` Mirror Table & Hardware-Adaptive RAM/Heap/Priority Tuning (`draw.rs`, `shadow.rs`, `perf_flags.rs`, `heaps.rs`, `host.rs`, `copyslab.rs`)**:
  - Replaced `Picks::slots` hash table and `BTreeSet` entry index in `State::heap_buffers` with a dense `Vec<Option<Picked>>` O(1) slot table + `FastMap<u32, Vec<u32>>`, replaced `WHOLE` mutex hashing with lock-free per-frame atomic deduplication (`Shadow::claim_whole_frame`), and removed release-build hot-loop `device_removed()` polling.
  - Replaced static high-RAM defaults with an automatic `>= 24 GiB` gate on `FOOLERY_OPT_HIGH_RAM_PERF` (preventing `free_ram` starvation & pagefile stutters on `16 GB` PCs), while keeping `FOOLERY_OPT_HEAP_AHEAD` and `FOOLERY_OPT_RECORD_PRIORITY` opt-in (`false` by default) to prevent world-entry WDDM `CreateHeap` contention and worker-pool thread starvation.
  - Added an O(1) `last_slab` allocation hint to `copyslab.rs`.

- **16 GB RAM Emergency Guard, Asynchronous Buffer Retire & Orphan Reclaim, and Updated Shader Replacements (`host.rs`, `shadow.rs`, `mips.rs`, `Thanos Larp Cache.ps1`, `shader-replace`)**:
  - Added an automatic `< 24 GiB` physical-RAM floor guard (`host::effective_high_ram` and `mips::kept_limit_for`) so `16 GB` hosts clamp kept mip caches (`<= 512 MiB`, or `128 MiB` under `< 1 GiB` free RAM) and enforce tight idle eviction even when legacy `.ini` configs specify `HighRamPerf=On` or `KeptMipMB=2048`.
  - Fixed `Shadow::unregister` to retire released buffer shadows asynchronously (`host::retire_release`) outside the `BUFFERS` write lock instead of dropping D3D12 resources inline, and added non-blocking read-first `Shadow::reclaim_idle_buffers` (`FOOLERY_MEMORY_ORPHANS`) triggered strictly under critical VRAM or `< 768 MiB` free RAM pressure so steady-state TLS descriptor caches remain hot.
  - Updated `bin\shader-replace` (`103` updated shader replacements + `3` missing interfaces/DXIL, keeping vignette toggle support) without invalidating the base `cache\shaders` pipeline cache.

- **RDNA 4 DCC Castable Formats, Fed-Heap Upload Merging, World-Load PSO Retention & Sharded `bufahead` (`formatviews.rs`, `resource.rs`, `heapfeed/merge.rs`, `pipeline/make.rs`, `bufahead.rs`, `draw.rs`)**:
  - Replaced `_TYPELESS` on UAV-written sRGB textures with typed `UNORM` + `CreateCommittedResource3`/`CreatePlacedResource2` castable format lists (`FOOLERY_CASTABLE_FORMATS`, active on RDNA 4 with `RelaxedFormatCastingSupported`) to keep hardware Delta Color Compression (DCC) enabled with automatic fallback.
  - Enabled last-writer-wins coalesced fed-heap uploads by default (`FOOLERY_FEED_MERGE`, `heapfeed/merge.rs`) to eliminate duplicate overwrites and merge adjacent copy-queue uploads per submission.
  - Added commit-guarded world-load pipeline retention (`FOOLERY_KEEP_WORLD_LOAD`) once startup menu preload finishes (`HOLD_RELEASED`), eliminating the world-entry PSO re-creation freeze while leaving the full `112k` menu preload released.
  - Sharded `bufahead::NOTED` into `32` `FastMap` lock stripes (`32x` less multi-thread contention), raised default entry burst limits (`frame_mb = 32`, `frame_n = 48`, `idle_mb = 48`), avoided redundant `WAKE` syscalls when non-empty, and added quiet-pass short-circuiting in `draw::State::heap_buffers`.

- **Native Waitable Swap Chain & Zero-Backlog Low-Latency Pacing (`host.rs`, `antilag.rs`)**:
  - Replaced DXGI's default 3-frame flip queue on non-FG gameplay (`FrameGen = Off`, including `Native` and `FSR`/`XeSS` upscaling) with a pure DXGI waitable swap chain (`DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT` + `IDXGISwapChain2::SetMaximumFrameLatency(1)` + 1:1 `WaitForSingleObjectEx` pacing) and removed the idle `FfxSwapchain` proxy wrapper when Frame Generation is off (sealing live `F10` transitions cleanly on the swap chain).
  - Bounded `p.ahead` (`effective_max_ahead_air = 0` when Anti-Lag 2 is active and Frame Generation is off, retaining GPU overlap from draws already submitted prior to `Host::present` while eliminating extra queued `Present` frames), and paired `bind_fsr_presenter` immediately on AMD FSR FG proxy creation.

## v5.5.8 (Quality of Life, Hitch & Stability Fixes, and AAA Frame Generation)

### Input, Controls & Telemetry QoL
- **Live Prompt Device Auto-Switching (`gameinput.rs`, `sdl.rs`, `prompts/hook.rs`, `iconswap.rs`, `run.rs`)**:
  - In `Auto` mode, on-screen button prompts now switch live between **Keyboard & Mouse** (using your custom `bindings.ini` key-caps), **PlayStation** (Cross / Circle / Square / Triangle / L1–R2 / Touchpad when using a DualSense/DualShock), and native **Xbox** glyphs based on the last active input device.
- **Launcher `Controls Mode` Sync (`Thanos Larp.ps1`, `Thanos Larp Cache.ps1`, `run.rs`)**:
  - Changing `Controls Mode` (`Mouse and keyboard`, `Auto`, `Controller only`) automatically updates `Button Prompts` (`Keyboard`, `Auto (active control scheme)`, `PlayStation`, `Xbox`) to match (`Xbox` for `Controller only`), and prevents controller-only mode from getting stuck displaying keyboard key-caps.
- **`F9` Overlay `QUALITY` & `RESOLUTION` Readouts (`overlay/perf.rs`)**:
  - Restored live **`QUALITY`** (upscaler preset tier / XeSS quality / DLAA / Native) and **`RESOLUTION`** (`render -> output`) rows in Card `04 // PIPELINE & UPSCALE` of the `F9` overlay.

### Stability, Hitch Elimination & VRAM Optimizations (Zero Visual Loss)
- **Zero-Hitch Overlay Compositor (`overlay.rs`, `overlay/perf.rs`)**:
  - Moved `F9` performance sampling/metric queries (`jaxe-perf-panel`) and panel software rasterization / pixel encoding / opaque-rect coalescing (`jaxe-overlay-raster`) completely off the `Host::present` thread.
  - Replaced per-250ms upload-buffer allocations and Write-Combined BAR encoding with a 4-slot reusable upload-buffer ring and cached-RAM encoding (`std::ptr::copy_nonoverlapping`), eliminating periodic Present-thread frametime spikes.
- **CPU Thread Scheduling & Stale Descriptor Sweep Stability (`perf_flags.rs`, `descriptor.rs`, `descriptor/stage.rs`)**:
  - Switched `FOOLERY_OPT_HEAP_AHEAD` (`opt_heap_ahead()`) and `FOOLERY_OPT_RECORD_PRIORITY` (`opt_record_priority()`) to opt-in (`false` by default) so multi-worker command recording does not starve mid-core CPUs.
  - Raised `LOG` (`4096 -> 32_768`) and `ENDED_LOG` (`1 << 14 -> 1 << 16`) so area transitions do not overflow change/release logs, and updated `sweep_stale_kept()` with `SWEEP_BATCH = 32_768`, `SWEEP_MIN_ENDED = 512`, `SWEEP_MAX_WAIT = 5s`, and reusable `GENERATIONS_SCRATCH`.
- **Safe VRAM & Pool Allocation Cleanup (`heaps.rs`, `host.rs`, `copyslab.rs`, `mips.rs`, `sparse.rs`)**:
  - Kept stable `128 MiB` heap block sizing / `32 MiB` min-free reservation (`HEAP = 128 << 20`, `MOST = 32 << 20`), kept one empty `64 MiB` copy slab warm while reclaiming extra empty slabs (`copyslab.rs`), restored `2 s` idle sparse eviction (`1 s` when over target VRAM budget), restored smooth `kept_limit` mip cache scaling (`128 MiB`–`512 MiB`), and moved `HostList::indirect_scratch` (`Pool::Bind`) off `Card` VRAM heaps onto committed UAV buffers.

### Upscaling & AAA Frame Generation
- **Native AMD FidelityFX Swap-Chain Proxy & Anti-Lag 2 Pairing (`fsrfg.rs`, `dlssfg.rs`, `antilag.rs`, `host.rs`, `Thanos Larp Cache.ps1`)**:
  - Enabled AMD FidelityFX swap-chain proxy + Anti-Lag 2 pairing (`ProxyOnly`) on AMD GPUs by default (even when `FrameGen` starts `Off`, so live `F10` toggles work seamlessly) and allowed `can_use_amd_presenter` to run natively on scaled display resolutions (`1080p`/`1440p` on `4K`).
  - Enabled `ASYNC_WORKLOAD_SUPPORT` (`1 << 0`) with synchronous retry fallback and clamped frame deltas (`1.0..=200.0` ms), kept the 4-slot `hudless` ring in `D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE` (`STATE_COMPUTE_READ`) for Direct/Async Compute safety (`hudless.rs`), enforced `BufferCount >= 3` swap-chain triple buffering during active Frame Generation (`host.rs`), and added `3:1` EMA frame-interval smoothing + collision-free manual pacing (`dlssfg.rs`).
- **Automatic NPC Vehicle & Contact-Shadow De-Ghosting (`fgcar/reactive.rs`, `fgcar/reactive.hlsl`, `fgcar/mask.hlsl`, `fsr.rs`, `xess.rs`)**:
  - Added a motion-validated stencil + reprojection pass before FSR 4 / FSR 3.1 (`resources[4]`) and XeSS (`responsive`) dispatches that automatically detects NPC traffic (`VEHICLE_STENCIL = 0x40`), broken/zero motion vector vehicle parts, uncovered road trails (`curr == 0 && prev_at_mv != 0`), and under-chassis contact-shadow strips, rejecting stale temporal history automatically without changing user settings while keeping the stationary player car body razor-sharp.
  - Extended `fgcar/mask.hlsl` (`PASS 7` `TRAFFIC` + `FIELD` bit `2u`) so FSR 3.1 Frame Generation also masks NPC traffic vehicles in `LarpCarAt` disocclusion handling while keeping `ShadowZone` scoped exclusively to the player car.
- **MMCSS Tick, Render & Submit Thread Scheduling (`hooks.rs`, `host.rs`)**:
  - Registered the game's simulation/input thread (`ingame_ticking`), render thread (`frame_token_posting`), and host GPU submission/present threads (`Host::submit` / `Host::present`) with Windows MMCSS (`AvSetMmThreadCharacteristicsW("Games")`) for deterministic frame timing without starving worker recording pools.
- **Lock Striping, DirectStorage & RAM-Safe Streaming Tuning (`descriptor/host.rs`, `dstorage.rs`, `files.rs`, `host.rs`)**:
  - Expanded descriptor heap `MADE_STRIPES` (`64 -> 1024`) to reduce multi-thread descriptor stripe contention `16x`.
  - Tuned DirectStorage worker pools (`(cpus / 2).clamp(4, 8)` by default) so concurrent NVMe reads never oversubscribe simulation and command-recording threads.
  - Tightened low-headroom host-copy eviction tiers (`250 ms` under `1.5 GiB` free RAM, `500 ms` under `2.5 GiB`) and gated OS buffered read-through (`FOOLERY_FILES_BUFFERED`) automatically to `>= 28 GiB` physical RAM so `16 GB` PCs stay clear of pagefile thrashing.
- **1000 Hz High-Resolution Input Pipeline (`gameinput.rs`)**:
  - Upgraded the `gameinput: poll` thread from `8 ms` (`125 Hz`) `std::thread::sleep` to a **1000 Hz (`1 ms`) Windows High-Resolution Waitable Timer** (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, configurable via `FOOLERY_INPUT_POLL_US`) at `THREAD_PRIORITY_ABOVE_NORMAL`, eliminating up to `8–16 ms` of controller, keyboard, mouse-trigger (shoot/aim), and radial-wheel acquisition latency.
- **Zero-Cost CPU View-Mirror & Swap-Chain Latency Optimization (`descriptor/host.rs`, `draw.rs`, `host.rs`)**:
  - Added `HostHeap::mirror_heap_slot` in `State::heap_buffers` so buffer slots whose descriptor key and backing `Shadow` resource are unchanged skip redundant D3D12 SRV/UAV creation, stride updates, and `Picks` tree churn on the submit thread.
  - Stopped `fsrfg::proxy_requested()` from forcing `BufferCount = 3` while Frame Generation is `Off`, honoring `SwapBuffers = 2 (Lower Latency)` (`wanted_swap_buffers()`) and dynamically resizing `2 <-> 3` only when Frame Generation toggles live.
  - Bounded `p.ahead` queued presents to `air <= 1` (`FOOLERY_MAX_AHEAD_AIR`, preserving full 2-stage CPU/GPU overlap with zero GPU idle while blocking `3+` frame queue backlogs) and ensured `antilag::end_of_frame()` + `antilag::frame_type(false)` execute on non-FG manual presents even when the AMD proxy swap chain is loaded.

---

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
