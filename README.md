<div align="center">

<img src=".github/assets/thanos/thanos-larp-banner.jpg" alt="Thanos Larp — World Trigger Tactical Runtime Banner" width="760" />

<br />

<img src=".github/assets/thanos/thanos-larp-icon.png" alt="Thanos Larp Emblem" width="110" />

# Thanos Larp (`v5.5.3` / Tactical Edition)

**A customized Xbox Series X|S Windows compatibility layer, World Trigger ("Border") tactical HUD & desktop launcher, multi-GPU shader/pipeline cache manager, and low-overhead DirectX 12 runtime.**

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-00D8FF?style=for-the-badge)]()
[![Backend](https://img.shields.io/badge/Graphics-DirectX%2012%20%2B%20FSR%203.1%20%2F%204%20%2F%20DLSS-0C2133?style=for-the-badge)]()
[![License](https://img.shields.io/badge/License-GPL--3.0--or--later-2EE6FF?style=for-the-badge)](LICENSE)

</div>

> **Important Notice:** **This repository contains no game files, copyrighted assets, or proprietary binaries.** You must supply your own legal copy of the game. It is not affiliated with or endorsed by the game's developer or publisher.

---

## Documentation Hub

| Guide | What It Covers |
|---|---|
| **[Architecture & Optimizations](docs/architecture-and-optimizations.md)** | Deep dive into how Thanos Larp works: PE/HLE mapping, DX12 command recording, DXIL shader cache, DirectStorage overlapped I/O, and all `THANOS_*` runtime switches |
| **[Changelog](CHANGELOG.md)** | Full release notes covering custom CPU/GPU optimizations, World Trigger UI redesign, AMD RDNA 2/3/4 fixes, audio fixes, and launcher updates |
| **[Launcher Scripts & Config](launcher/)** | Ready-to-use `Thanos Larp.cmd`, `Thanos Larp.ps1`, `Thanos Larp Cache.ps1`, and default `Thanos Larp.ini` |

---

## What Makes This Build Different

Unlike stock builds, **Thanos Larp** is tuned end-to-end for clean visuals, stable frame pacing on modern AMD Radeon (RDNA 2/3/4) and NVIDIA RTX GPUs, and minimal CPU/I/O submission overhead:

- **Zero-Visual-Loss DX12 & CPU Hot-Path Optimizations**
  - **Cache-Local Inline Root Constants (`ConstWords`)**: Keeps up to 16 dwords (64 bytes) inline on command-list state and parameter tracking, eliminating thousands of heap allocations/frees per frame across command-list resets.
  - **Zero-Alloc Draw Table Staging (`THANOS_OPT_DRAW_SCRATCH`)**: Reuses per-list staging scratch buffers for view twins, byte-addressed slot views, and layout mappings instead of allocating per draw.
  - **Coalesced Resource & UAV Barrier Batching (`THANOS_OPT_BARRIER_BATCH`)**: Merges adjacent state transitions and UAV barriers into single `ResourceBarrier` calls and uses stack-buffered end-of-list transitions (`own_back`).
  - **Lock-Free Parallel DirectStorage Reads (`THANOS_DSTORAGE_OVERLAPPED`)**: Opens archive files with `FILE_FLAG_OVERLAPPED | FILE_FLAG_RANDOM_ACCESS` and per-worker Win32 events, bypassing Windows kernel `FILE_OBJECT` mutex serialization across worker threads during texture/world streaming.
  - **Dynamic Buffer Dirty-Chunk Diffing (`THANOS_OPT_BUFOBJ_DIFF`)** & **TDR Safety Diagnostics**: Uploads only modified chunks of dynamic GPU-read-only buffers (`4 KiB..=4 MiB` bounded) and checks Windows `TdrDelay` health at startup.
- **AMD RDNA 2/3/4 & Visual Fidelity Fixes**
  - Automatic `amdxc64` crash workarounds (`THANOS_HEAP_FIRST_LANE`, `THANOS_HEAP_NONUNIFORM`, `THANOS_MESH_COUNTS=exact`) and breakable-glass alpha prepass stability without hurting reflections or vehicle visuals.
  - Proper **FSR 3.1 / FSR 4** de-ghosting (`fgcar` vehicle/HUD handling) paired with **AMD Anti-Lag 2** frame-generation pairing.
  - Crisp anisotropic filtering (`16x`), soft negative MIP bias (`auto-soft`), live LumaSharpen & vibrance pass, and optional Vignette / DoF toggles.
- **Integrated Kerosene Mod Suite (`F5`)**
  - Built-in Cheat Menu integration accessible directly from `F5` or the `F3` Tactical Hub, with non-colliding hotkeys (`F2` Ghost Observer, `F4` Clean Recording, `F6` Noclip, `F12` First-Person) and `F9` kept exclusively for the Performance Overlay.

---

## How It Works

Thanos Larp executes native Xbox Series X PE binaries directly inside Windows user mode without full-system emulation:

1. **PE & OS HLE Layer (`crates/foolery-pe`, `crates/foolery-loader`, `crates/foolery-hle`)**
   - Loads the game binary, resolves console imports (`XCRDAPI`, `APU`, `GameInput`, `XAsync`, `XGameSave`) to native Windows Win32, `SDL3`, Opus/XMA2 audio decoders, and DirectStorage subsystems, backed by `mimalloc` to keep multi-threaded recording off the Windows heap lock.
2. **Direct3D 12 Translation & State Shadowing (`crates/foolery-gpu`)**
   - Translates console command lists, root arguments, descriptors, Enhanced/Legacy barriers, and shadow-memory coherency (write-watch tracking, alias pool placement, and WDDM tiered `SetResidencyPriority`) onto native Windows `D3D12Core.dll` (`Agility SDK`).
3. **Live Console-to-DXIL Shader Translation & Pipeline Cache (`crates/foolery-shader`, `crates/foolery-pipeline`)**
   - Rewrites shaders cleanly to SM 6.6 DXIL via `dxc.exe`, hashes and caches compiled pipeline blobs on disk (`cache\pipelines\`), precompiles pipelines across CPU cores, and supports sharing/merging universal pipeline packs across GPUs.
4. **Parallel Asset Streaming (`crates/foolery-hle/src/modules/dstorage.rs`, `crates/foolery-formats`)**
   - Streams compressed assets in parallel across CPU workers using overlapped Win32 file I/O, SIMD `zlib-rs` inflation, AVX2 BCPack texture decoding, and an indexed decoded-result disk cache.
5. **Upscaling, Frame Pacing & HUD Composition**
   - Routes motion vectors, depth, and HUD-less frames cleanly to **FSR 3.1 / FSR 4** (or **DLSS / XeSS**), paces presents cleanly against **Anti-Lag 2** + high-res waitable timers, and composites the chamfered World Trigger overlay.

*(See [docs/architecture-and-optimizations.md](docs/architecture-and-optimizations.md) for full details and environment variable flags.)*

---

## 5-Step Quick Start

> **Note:** Keep the full folder structure intact (`bin\Thanos Larp.exe`, `Thanos Larp.ico`, `Thanos Larp.cmd`, `Thanos Larp.ini`, and `kerosene\`).

1. **Extract / Clone** your Thanos Larp runtime package into a dedicated folder (for example `C:\Games\Thanos Larp\`).
2. **Launch `Thanos Larp.cmd`** (which runs `bin\Thanos Larp.ps1` with the World Trigger desktop launcher).
3. **Point `Game Folder`** in **01 // LAUNCH CORE** to your unpacked game directory (containing `MicrosoftGame.Config` and `.rpf` archives).
4. **First-Time Pipeline Precompile:** Launch once, close back to the launcher after initial cache indexing, click **`PRECOMPILE PIPELINES`**, and let it reach 100% to eliminate in-game shader compilation stutter.
5. **Click `LAUNCH GAME`** and wait for the pipeline compilation bar at the top of the screen to finish before input activates.

---

## In-Game Hotkeys

| Key | Action |
|---|---|
| **`F3`** / **`F10`** | Toggle In-Game Settings Menu |
| **`F5`** | Open **Kerosene** Cheat Menu directly |
| **`F9`** | Toggle Performance Telemetry Overlay |
| **`F7`** | Toggle First-Person View |
| **`F8`** | Toggle Vehicle Camera Auto-Center (`Off` by default) |
| **`F11`** | Toggle Raw Mouse Capture |
| **`F2` / `F4` / `F6` / `F12`** | Kerosene Ghost Observer / Clean Recording / Noclip / First-Person |

---

## Fast Self-Diagnosis (Common Issues)

| Symptom / Error | Cause & Fix |
|---|---|
| **`exit -2005270523`** (`0x887A0005` / GPU Device Removed) | Set **Compile Mode: `Complete`**, run **`PRECOMPILE PIPELINES`**, keep **AMD Crash Fix: `On (all AMD cards)`**, and ensure Windows TDR timeout is healthy (startup check warns automatically if low). On NVIDIA, run shader heap sizing via `nv-profile`. |
| **`exit -1073741819`** (`0xC0000005` on AMD RX 6000 / 7000 / 9000) | Verify **AMD Crash Fix** is **`On (all AMD cards)`** in **03 // PERF & RAM**. If switching from an older build, clear old corrupted shader cache once and re-run `PRECOMPILE PIPELINES`. |
| **Input doesn't respond at startup** | Wait for the pipeline compilation progress bar to reach 100%. Close Steam / DS4Windows if using native DualSense/DS4 HID. |
| **Laptop launches on integrated GPU** | Windows **Settings → System → Display → Graphics** → add `bin\Thanos Larp.exe` and set it to **High Performance** (dedicated GPU). |
| **Ghosting while driving fast with Frame Gen** | Use **`FsrVersion=FSR 3.1`** and **`FsrFgVersion=3.1`** paired with **Anti-Lag 2** (`AntiLag=On`) for clean motion-vector HUD-less separation. |
| **Reporting bugs / Sharing logs** | Use **`ZIP LOGS FOR REPORT`** in **05 // CONTROLS & MODS** (`bin\Thanos Larp.exe zip-logs`) — your Windows username is sanitized automatically. |

---

## Building From Source

### Requirements
- **Windows 10 / 11 x64**
- **Rust toolchain** (`1.88+`, Edition `2024`)
- **Visual Studio 2022 Build Tools** (Desktop development with C++)
- **Windows 10/11 SDK** (`dxc.exe` and `rc.exe` used by `build.rs`)

### Build Steps
```powershell
git clone https://github.com/LovelyCrybaby/thanos-larp.git
cd thanos-larp
cargo build --release
```
Copy `target\release\foolery-larp.exe` into your launcher's `bin\` folder as `Thanos Larp.exe`, and place `launcher\*` scripts in the root directory.

*(Note: `THANOS_*` environment switches are automatically bridged into the internal engine variables at process startup by `main.rs`, keeping existing precompiled shader caches intact.)*

---

## Credits & Acknowledgments

Special thanks to everyone who made **Thanos Larp** possible:

- **[JJTheDoc (Doc)](https://github.com/JJTheDoc)** — Collaborator, co-development, testing, and feedback on this build.
- **Kerosene** — In-game **Cheat Menu** framework and mod integration (`F5`).
- **iceboerg** — Crucial runtime & GPU stability fixes.
- **jaxe** — Core fixes, aircraft M&K controls, pipeline/GPU optimizations, and community patches.
- **sousa** - Some Frame Generation Fixes
- All community testers, cache contributors, and bug reporters helping push stability and FPS forward.

---

## License

Licensed under the **GNU General Public License v3.0 or later**. See [LICENSE](LICENSE). Bundled third-party components retain their respective licenses.
