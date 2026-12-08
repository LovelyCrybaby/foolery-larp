//! One tracing setup for every binary.
//!
//! Filter with `FOOLERY_LOG` (falls back to `RUST_LOG`), e.g.
//! `FOOLERY_LOG=foolery_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `FOOLERY_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use std::io::{self, Write};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `FOOLERY_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `foolery-larp`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,foolery=debug"
} else {
    "info"
};

/// Rebrands internal Rust crate targets (`foolery_*`) to `thanos_larp_*` in
/// emitted console/file logs without altering internal crate names or cache keys.
#[derive(Clone, Copy)]
struct BrandedStderr;

struct BrandedWriter;

impl Write for BrandedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut err = io::stderr().lock();
        if let Ok(text) = std::str::from_utf8(buf)
            && (text.contains("foolery_") || text.contains("FOOLERY_") || text.contains("jaxe"))
        {
            let rebranded = text
                .replace("FOOLERY_", "THANOS_")
                .replace("foolery_gpu", "thanos_larp_gpu")
                .replace("foolery_hle", "thanos_larp_hle")
                .replace("foolery_core", "thanos_larp_core")
                .replace("foolery_loader", "thanos_larp_loader")
                .replace("foolery_shader", "thanos_larp_shader")
                .replace("foolery_pipeline", "thanos_larp_pipeline")
                .replace("foolery_pe", "thanos_larp_pe")
                .replace("foolery_game", "thanos_larp_game")
                .replace("foolery_larp::", "thanos_larp::");
            err.write_all(rebranded.as_bytes())?;
            return Ok(buf.len());
        }
        err.write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

impl<'a> MakeWriter<'a> for BrandedStderr {
    type Writer = BrandedWriter;

    fn make_writer(&'a self) -> Self::Writer {
        BrandedWriter
    }
}

pub fn init() {
    let asked = std::env::var("FOOLERY_LOG").or_else(|_| std::env::var("RUST_LOG")).ok();
    // A filter asked for lifts a release build's cap to debug: its counters' reports (pipelines, blobs) are debug.
    let cap = if asked.is_some() { CAP.max(LevelFilter::DEBUG) } else { CAP };
    let filter = asked.and_then(|v| EnvFilter::try_new(v).ok()).unwrap_or_else(|| EnvFilter::new(DEFAULT));
    let _ = tracing_subscriber::registry()
        .with(cap)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(BrandedStderr),
        )
        .try_init();
}
