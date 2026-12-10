//! `foolery-larp`: the command-line front end.
//!
//! Every command reads the user's own files and writes only to stdout or to
//! the user's cache directory (outside the repository).

mod advisor;
mod agility;
mod census;
mod copyback;
mod header;
mod heap_events;
mod hooks;
mod inspect;
mod mips;
mod mods;
#[cfg(windows)]
mod nvprofile;
mod pieces;
mod run;
mod shader;
mod subrender;
mod subrender_order;
mod translate;
mod ziplogs;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

#[cfg(not(feature = "diagnostics"))]
#[global_allocator]
static HEAP: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "diagnostics")]
#[global_allocator]
static HEAP: foolery_gpu::Counting<mimalloc::MiMalloc> = foolery_gpu::Counting(mimalloc::MiMalloc);

#[derive(Parser)]
#[command(
    name = "Thanos Larp",
    version,
    about = "Thanos Larp — High-Performance Tactical Runtime"
)]
struct Cli {
    /// Display language (e.g. en, de, fr, pl, tr, zh-CN, zh-TW, auto).
    #[arg(long, global = true, value_name = "TAG")]
    lang: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Summarise one PE image: headers, sections, imports, TLS, build id.
    Inspect {
        file: PathBuf,
        /// List every imported function.
        #[arg(long)]
        imports: bool,
        /// List every exported function.
        #[arg(long)]
        exports: bool,
    },
    /// Aggregate the imports of every PE image under the given paths and
    /// show which ones our runtime covers. Defaults to the game directory
    /// (`THANOS_GAME_DIR`).
    Census {
        paths: Vec<PathBuf>,
        /// Do not count host pass-through as covered.
        #[arg(long)]
        strict: bool,
        /// List every missing `dll!function`, most used first.
        #[arg(long)]
        missing: bool,
    },
    /// List the `dll!export` pairs an import library describes.
    LibExports {
        lib: PathBuf,
        /// List every export, not just per-DLL counts.
        #[arg(long)]
        list: bool,
    },
    /// Find shader containers in files or directories (also inside engine
    /// archives, if uncompressed) and report their layout.
    ShaderInfo {
        paths: Vec<PathBuf>,
        /// Print one line per container found.
        #[arg(long)]
        verbose: bool,
        /// Also list the decoded native instructions (implies --verbose).
        #[arg(long)]
        disasm: bool,
    },
    /// Run every shader found (containers, SGD5 files) through the
    /// translator and report what it cannot handle yet.
    Translate {
        paths: Vec<PathBuf>,
        /// Check emitted DXIL with dxil.dll's validator (`THANOS_DXIL`,
        /// else the newest Windows SDK's).
        #[arg(long)]
        validate: bool,
        /// Also create a host D3D12 pipeline for each emitted shader.
        #[arg(long)]
        pipelines: bool,
        /// Print one line per program and outcome.
        #[arg(long)]
        list: bool,
        /// Worker threads (default: every logical core).
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// Prepare, map and bind a title executable; with --execute, run it.
    Run {
        exe: PathBuf,
        /// What unimplemented imports do when called.
        #[arg(long, value_enum, default_value_t = Unimplemented::Trap)]
        unimplemented: Unimplemented,
        /// Disable host pass-through (everything must be implemented by us).
        #[arg(long)]
        strict: bool,
        /// Actually start the title. Without it, stop after binding.
        #[arg(long)]
        execute: bool,
        /// The console model the title sees (device type, memory).
        #[arg(long, value_enum, default_value_t = Console::SeriesX)]
        console: Console,
        /// The title's budget for streamed memory (texture levels and
        /// geometry) in MB, in place of the one it sets for the console it
        /// sees: for a card with less memory than that console. Lower
        /// only; the title drops levels to fit.
        #[arg(long, value_name = "MB")]
        stream_budget: Option<u64>,
        /// The budget of the card's memory the layer goes by, in MB, in
        /// place of the system's where it is lower: for a card other
        /// programs share, or to run as a smaller card.
        #[arg(long, value_name = "MB")]
        card_budget: Option<u64>,
        /// Arguments for the title, after `--` (it reads the whole command
        /// line; a title that relaunches itself passes some).
        #[arg(last = true)]
        title_args: Vec<String>,
    },
    /// Show the paths the environment gives (`THANOS_GAME_DIR`,
    /// `THANOS_CACHE_DIR`, `THANOS_DATA_DIR`) and check them.
    Config,
    /// Bundle the latest logs and settings into a `.zip` with the Windows
    /// username stripped out for safe bug reports.
    ZipLogs,
    /// Compile every shader pipeline earlier runs met, without the game (the launcher's Compile Shaders), on every
    /// core; they are kept on disk for the game's next start.
    Precompile {
        /// First translate every shader container of the game's shader archives (`shaders*.rpf` under the game folder,
        /// or the paths given), met in play or not, and list every compute program as a pipeline; then create every
        /// listed pipeline and the quad mask variant of every graphics one, also those with a blob (fills the driver's
        /// shader cache).
        #[arg(long)]
        all: bool,
        /// With --all: the game folder or archives to read (default: `THANOS_GAME_DIR`).
        paths: Vec<PathBuf>,
    },
    /// Repair, deduplicate, and optionally union-merge another cache's remembered pipelines & shaders into this cache.
    AdaptCache {
        /// Target cache root directory (defaults to `THANOS_CACHE_DIR`).
        #[arg(long, value_name = "DIR")]
        cache: Option<PathBuf>,
        /// Optional source cache root directory whose pipelines & shaders will be merged into `--cache`.
        #[arg(long, value_name = "DIR")]
        merge_from: Option<PathBuf>,
    },
    /// Inspect or set NVIDIA's shader heap (driver setting `0x001ABC0F`) to
    /// 1024 or 2048 MiB to prevent `0x887A0005` Device Lost crashes.
    #[cfg(windows)]
    NvProfile {
        /// Set the shader heap to 1024 or 2048 MiB (requires Administrator).
        #[arg(long, value_name = "MB")]
        mb: Option<u32>,
        /// Remove the "Thanos Larp (shader heap)" profile (requires Administrator).
        #[arg(long)]
        remove: bool,
        /// Extra executable names to include alongside `Thanos Larp.exe`.
        #[arg(long = "exe", value_name = "EXE")]
        exes: Vec<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Unimplemented {
    Trap,
    Zero,
}

#[derive(Clone, Copy, ValueEnum)]
enum Console {
    SeriesX,
    SeriesS,
}

/// `run`'s options in words, for the log's `launch` line: the ones given, without the title's
/// path or its arguments' text.
fn run_options(
    unimplemented: Unimplemented,
    strict: bool,
    execute: bool,
    console: Console,
    stream_budget: Option<u64>,
    card_budget: Option<u64>,
    title_args: usize,
) -> String {
    let mut options = vec![match console {
        Console::SeriesX => "--console series-x".to_owned(),
        Console::SeriesS => "--console series-s".to_owned(),
    }];
    if execute {
        options.push("--execute".to_owned());
    }
    if strict {
        options.push("--strict".to_owned());
    }
    if matches!(unimplemented, Unimplemented::Zero) {
        options.push("--unimplemented zero".to_owned());
    }
    if let Some(mb) = stream_budget {
        options.push(format!("--stream-budget {mb}"));
    }
    if let Some(mb) = card_budget {
        options.push(format!("--card-budget {mb}"));
    }
    if title_args > 0 {
        options.push(format!("{title_args} arguments for the title"));
    }
    options.join(" ")
}

#[cfg(test)]
#[test]
fn run_options_are_said_without_the_titles_path() {
    assert_eq!(
        run_options(Unimplemented::Trap, false, true, Console::SeriesS, None, Some(6144), 0),
        "--console series-s --execute --card-budget 6144"
    );
    assert_eq!(
        run_options(Unimplemented::Zero, true, false, Console::SeriesX, Some(2500), None, 2),
        "--console series-x --strict --unimplemented zero --stream-budget 2500 2 arguments for the title"
    );
}

fn bridge_thanos_env() {
    // Map THANOS_* (and legacy JAXE_*) user/launcher switches into internal engine slots
    // at process entry (single-threaded, before logging or any crate reads env) so all
    // scripts, configs, and logs use THANOS_* without touching shader_cache.rs or
    // invalidating existing precompiled shader caches.
    //
    // A blank value (cmd keeps the space of `set THANOS_CONTROLS= && ...`) is unset: it neither
    // sets its switch nor keeps the settings menu (F10) from choosing (larp RC2, #5152).
    let blank: Vec<String> = std::env::vars_os()
        .filter_map(|(k, v)| {
            let k = k.into_string().ok()?;
            let ours = ["THANOS_", "JAXE_", "FOOLERY_"].iter().any(|p| k.starts_with(p));
            (ours && v.to_string_lossy().trim().is_empty()).then_some(k)
        })
        .collect();
    for k in blank {
        // SAFETY: called at the start of main() before any worker threads are spawned.
        unsafe { std::env::remove_var(&k) };
    }
    let pairs: Vec<(String, String)> = std::env::vars()
        .filter_map(|(k, v)| {
            k.strip_prefix("THANOS_")
                .or_else(|| k.strip_prefix("JAXE_"))
                .map(|rest| (format!("FOOLERY_{rest}"), v))
        })
        .collect();
    for (internal, val) in pairs {
        // SAFETY: called at the start of main() before any worker threads are spawned.
        unsafe { std::env::set_var(&internal, &val) };
    }
}

fn main() -> Result<()> {
    bridge_thanos_env();
    foolery_core::logging::init();
    // Before any library or thread of ours takes the low 4 GiB: the title's
    // 32-bit memory needs nearly all of it (`foolery_hle::reserve_low_bank`).
    foolery_hle::reserve_low_bank();
    foolery_tracy::thread_name("thanos-larp-main");
    foolery_tracy::wait_for_profiler();
    let cli = Cli::parse();
    foolery_core::i18n::initialize(cli.lang.as_deref());
    match cli.command {
        Command::Inspect {
            file,
            imports,
            exports,
        } => inspect::run(&file, imports, exports),
        Command::Census {
            paths,
            strict,
            missing,
        } => census::run(paths, strict, missing),
        Command::LibExports { lib, list } => inspect::lib_exports(&lib, list),
        Command::ShaderInfo {
            paths,
            verbose,
            disasm,
        } => shader::run(paths, verbose || disasm, disasm),
        Command::Translate {
            paths,
            validate,
            pipelines,
            list,
            jobs,
        } => {
            // `FOOLERY_VIEW_LIMIT=<null slot>`: translate as on a host whose view heap is capped
            // there, with the end of the title's slots that follows from it.
            if let Some(n) = std::env::var("FOOLERY_VIEW_LIMIT").ok().and_then(|v| v.parse().ok()) {
                foolery_hle::translate_as_host(n);
            }
            translate::run(paths, validate, pipelines, list, jobs)
        }
        Command::Run {
            exe,
            unimplemented,
            strict,
            execute,
            console,
            stream_budget,
            card_budget,
            title_args,
        } => {
            // The log's first lines: which build this is and what it runs on (larp RC2's header).
            header::print(&run_options(unimplemented, strict, execute, console, stream_budget, card_budget, title_args.len()));
            if execute {
                advisor::check();
                mods::load_mfg();
                mods::load_mods();
            }
            run::run(
                &exe,
                unimplemented,
                strict,
                execute,
                console,
                stream_budget,
                card_budget,
                &title_args,
            )
        }
        Command::Config => show_config(),
        Command::ZipLogs => ziplogs::run(),
        Command::Precompile { all, paths } => {
            let cfg = foolery_core::Config::load()?;
            let pipe_dir = cfg.cache_subdir("pipelines")?;
            if let Ok((op, kp, os, ks)) = foolery_hle::modules::d3d12x::compact_pipeline_cache(&pipe_dir)
                && (kp < op || ks < os)
            {
                println!(
                    "[Thanos Larp] Compacted cache catalog: pipelines {op} -> {kp}, shaders {os} -> {ks}"
                );
            }
            foolery_hle::modules::d3d12x::use_shader_cache(cfg.cache_subdir("shaders")?);
            foolery_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
            // Initialize the D3D12 host device FIRST so shader_cache computes the exact GPU/RDNA/wave key.
            foolery_hle::modules::d3d12x::prepare_precompile_host().map_err(anyhow::Error::msg)?;
            if all {
                precompile_game_shaders(&paths, cfg.game_dir.as_deref(), &pipe_dir)?;
            }
            let n = foolery_hle::modules::d3d12x::precompile_with_mode(all).map_err(anyhow::Error::msg)?;
            if n == 0 {
                println!("[Thanos Larp] Nothing to compile yet: play once so the game records its pipeline list, then run Precompile Pipelines.");
                std::process::exit(3);
            }
            println!("[Thanos Larp] Done: {n} pipelines ready and flushed to disk.");
            Ok(())
        }
        Command::AdaptCache { cache, merge_from } => {
            let cfg = foolery_core::Config::load()?;
            let dst_root = cache.unwrap_or(cfg.cache_dir);
            let dst_pipe = dst_root.join("pipelines");
            std::fs::create_dir_all(&dst_pipe)?;
            if let Some(src_root) = merge_from {
                let src_pipe = if src_root.join("pipelines").is_dir() {
                    src_root.join("pipelines")
                } else {
                    src_root.clone()
                };
                let rep = foolery_hle::modules::d3d12x::merge_pipeline_cache(&src_pipe, &dst_pipe)?;
                println!(
                    "[Thanos Larp] Merged cache: +{} pipelines (total {}), +{} shader containers (total {}), +{} quads, +{} drawn",
                    rep.added_pipelines,
                    rep.total_pipelines,
                    rep.added_shaders,
                    rep.total_shaders,
                    rep.added_quads,
                    rep.added_drawn
                );
            } else {
                let (op, kp, os, ks) = foolery_hle::modules::d3d12x::compact_pipeline_cache(&dst_pipe)?;
                println!(
                    "[Thanos Larp] Adapted cache catalog: {kp} unique pipelines (from {op}), {ks} unique shader containers (from {os})"
                );
            }
            Ok(())
        }
        #[cfg(windows)]
        Command::NvProfile { mb, remove, exes } => {
            let own = std::env::current_exe()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
            let names = nvprofile::exe_names(own.as_deref(), &exes);
            if remove {
                nvprofile::remove()
            } else if let Some(mb) = mb {
                nvprofile::install(mb, &names)
            } else {
                nvprofile::status(&names)
            }
        }
    }
}

fn show_config() -> Result<()> {
    let cfg = foolery_core::Config::load()?;
    let game = match &cfg.game_dir {
        Some(p) if p.exists() => format!("{}", p.display()),
        Some(p) => format!("{}  (does not exist)", p.display()),
        None => "(not set)".to_owned(),
    };
    let tag = foolery_core::i18n::language();
    let lang_name = foolery_core::i18n::language_name(tag).unwrap_or(tag);
    println!("language    : {tag} ({lang_name})");
    println!("game_dir    : {game}");
    println!("cache_dir   : {}", cfg.cache_dir.display());
    println!("data_dir    : {}", cfg.data_dir.display());
    for p in cfg.game_dir.iter().chain([&cfg.cache_dir, &cfg.data_dir]) {
        if let Err(e) = foolery_core::ensure_outside_repo(p) {
            println!("POLICY VIOLATION: {e}");
        }
    }
    Ok(())
}

/// Paths given on the command line, or the game directory (`FOOLERY_GAME_DIR`).
pub(crate) fn default_paths(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    if !paths.is_empty() {
        return Ok(paths);
    }
    let game = foolery_core::Config::load()?.game_dir;
    anyhow::ensure!(game.is_some(), "no paths given and FOOLERY_GAME_DIR is not set");
    Ok(game.into_iter().collect())
}

/// Scans `shaders*.rpf` (and `game_scarlett_master.exe`) under `paths` or
/// `game_dir`, pre-translates every unique shader container (plus quad-mask
/// variants for pixel shaders) into the on-disk shader cache, and appends every
/// compute shader as a remembered compute pipeline so `precompile --all` builds
/// them outright.
fn precompile_game_shaders(
    paths: &[PathBuf],
    game_dir: Option<&std::path::Path>,
    pipe_dir: &std::path::Path,
) -> Result<()> {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use foolery_shader::{Container, FourCC, HwStage, native_programs};

    let roots: Vec<PathBuf> = if !paths.is_empty() {
        paths.to_vec()
    } else if let Some(dir) = game_dir.filter(|p| p.exists()) {
        vec![dir.to_path_buf()]
    } else {
        println!("[Thanos Larp] Precompile --all: no game directory configured (THANOS_GAME_DIR); skipping shaders.rpf scan");
        return Ok(());
    };

    let mut files: Vec<PathBuf> = Vec::new();
    for root in &roots {
        if root.is_file() {
            files.push(root.clone());
            continue;
        }
        for entry in walkdir::WalkDir::new(root)
            .max_depth(3)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str() else { continue };
            let lower = name.to_ascii_lowercase();
            if (lower.starts_with("shaders") && lower.ends_with(".rpf"))
                || lower == "game_scarlett_master.exe"
            {
                files.push(entry.into_path());
            }
        }
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        println!("[Thanos Larp] Precompile --all: no shaders*.rpf found under game directory; continuing with remembered pipelines");
        return Ok(());
    }

    let scan_began = Instant::now();
    let mut seen: HashSet<String> = HashSet::new();
    // `(container_bytes, has_ps, has_cs)`
    let mut jobs: Vec<(Vec<u8>, bool, bool)> = Vec::new();
    let mut ps_count = 0usize;
    let mut cs_count = 0usize;

    for file in &files {
        let Ok(meta) = std::fs::metadata(file) else { continue };
        if meta.len() > shader::MAX_FILE {
            continue;
        }
        let Ok(data) = std::fs::read(file) else { continue };
        for source in shader::sources(&data) {
            let Some(bytes) = source.bytes() else { continue };
            let Ok(container) = Container::parse(&bytes) else { continue };
            let hash = blake3::hash(&bytes).to_hex()[..16].to_owned();
            if !seen.insert(hash) {
                continue;
            }
            let (mut has_ps, mut has_cs) = (false, false);
            if let Some(dxil) = container.part(FourCC::DXIL)
                && let Ok(programs) = native_programs(dxil.data)
            {
                for p in programs {
                    if p.stage == HwStage::Ps {
                        has_ps = true;
                    } else if p.stage == HwStage::Cs {
                        has_cs = true;
                    }
                }
            }
            if has_ps {
                ps_count += 1;
            }
            if has_cs {
                cs_count += 1;
            }
            jobs.push((bytes.into_owned(), has_ps, has_cs));
        }
    }

    let total_containers = jobs.len();
    println!(
        "[Thanos Larp] Scanned {} archive(s) in {:.1}s: {} unique shader containers ({} pixel, {} compute)",
        files.len(),
        scan_began.elapsed().as_secs_f64(),
        total_containers,
        ps_count,
        cs_count
    );
    if total_containers == 0 {
        return Ok(());
    }

    // 1. Register every compute shader as a remembered compute pipeline so Phase 2 builds them outright.
    let cs_containers: Vec<Vec<u8>> = jobs
        .iter()
        .filter(|(_, _, is_cs)| *is_cs)
        .map(|(b, _, _)| b.clone())
        .collect();
    if !cs_containers.is_empty() {
        let (added_p, added_s) =
            foolery_hle::modules::d3d12x::remember_compute_pipelines(pipe_dir, &cs_containers)?;
        println!(
            "[Thanos Larp] Compute pipelines from game archives: +{added_p} pipelines, +{added_s} shader containers"
        );
    }
    drop(cs_containers);

    // 2. Pre-translate every unique container (and quad-mask variant for every pixel shader) across all cores.
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let ok_count = AtomicUsize::new(0);
    let err_count = AtomicUsize::new(0);
    let finished = AtomicBool::new(false);
    let began = Instant::now();

    std::thread::scope(|s| {
        for i in 0..workers {
            let jobs_ref = &jobs;
            let next_ref = &next;
            let done_ref = &done;
            let ok_ref = &ok_count;
            let err_ref = &err_count;
            let _ = std::thread::Builder::new()
                .name(format!("foolery-pretranslate-{i}"))
                .spawn_scoped(s, move || {
                    loop {
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        if idx >= jobs_ref.len() {
                            break;
                        }
                        let (bytes, has_ps, _) = &jobs_ref[idx];
                        match foolery_hle::modules::d3d12x::pretranslate_shader(bytes, false) {
                            Ok(()) => {
                                ok_ref.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(_) => {
                                err_ref.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        if *has_ps {
                            let _ = foolery_hle::modules::d3d12x::pretranslate_shader(bytes, true);
                        }
                        done_ref.fetch_add(1, Ordering::Relaxed);
                    }
                });
        }

        let mut last = Instant::now();
        let mut last_done = 0usize;
        while !finished.load(Ordering::Relaxed) {
            let cur = done.load(Ordering::Relaxed);
            if cur >= total_containers {
                finished.store(true, Ordering::Relaxed);
            }
            let dt = last.elapsed().as_secs_f64();
            if dt >= 2.0 || cur >= total_containers {
                let rate = cur.saturating_sub(last_done) as f64 / dt.max(0.001);
                let pct = 100.0 * cur as f64 / total_containers as f64;
                println!(
                    "[Thanos Larp] shaders: {cur} / {total_containers} ({pct:.1}%) | translated: {}, skipped/err: {} | live: {rate:.1}/s | {}s",
                    ok_count.load(Ordering::Relaxed),
                    err_count.load(Ordering::Relaxed),
                    began.elapsed().as_secs()
                );
                last = Instant::now();
                last_done = cur;
            }
            if cur >= total_containers {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });

    Ok(())
}
