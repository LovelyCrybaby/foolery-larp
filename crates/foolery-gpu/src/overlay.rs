//! Panels of text the layer draws over the frame it presents: the settings
//! menu (`foolery_hle::settings`) in the middle, the performance panel
//! ([`perf`]) in the top left corner, and the pipelines' progress
//! (`crate::pipeline`) in the top right corner, each shown and hidden on
//! its own.
//! Drawn on the host side, at the output size, after the title's frame is
//! copied into the swap chain's buffer.
//!
//! A panel is rasterized into pixels on the processor once per change of its
//! content, into an upload buffer of its own, and each present while it shows
//! copies its opaque regions into the back buffer (`CopyTextureRegion`), on
//! either path a picture reaches the swap chain by (`Host::present`, and frame
//! generation's own presents). Chamfered corners and gaps between stacked
//! cards remain transparent over live gameplay. With none shown, the present
//! reads one flag and nothing else is done; nothing runs on the recording
//! threads.

mod font;
pub mod perf;

use std::sync::{Condvar, Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The colour of a span of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Heading,
    Text,
    Dim,
    /// A value as it stands.
    Value,
    /// A value fixed elsewhere (by the environment).
    Fixed,
    /// "Takes effect at once".
    Now,
    /// "Takes effect at the next start".
    Later,
    /// A colour of its own (the performance panel's memory pools & alerts).
    Rgb([u8; 3]),
}

/// What a row is, which sets its height and its background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Band {
    Plain,
    /// The panel's full-width top title bar.
    Title,
    /// Section header line (module header above main list box).
    Section,
    /// The row the cursor is on.
    Selected,
    /// Structural card divider (splits main list box from description box in Hub mode).
    Rule,
    /// Standalone bar graph row (legacy fallback).
    Bars(Vec<(u8, Tone)>),
    /// Legacy 2x-height hero row.
    Head,
    /// Legacy thin progress/memory bar row.
    Meter { parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8 },
    /// Starts a standalone chamfered World Trigger tactical card with dark header strip.
    CardStart {
        prefix: String,
        title: String,
        status_dot: Option<[u8; 3]>,
        gap: bool,
    },
    /// Closes the current chamfered tactical card cleanly.
    CardEnd,
    /// Side-by-side FPS hero badge (left) + frametime MS & glowing cyan bar waveform (right).
    TelemetryHero {
        fps: String,
        fg: Option<String>,
        ms: String,
        bars: Vec<(u8, Tone)>,
    },
    /// Chunky segmented capsule bar with crisp dividers (`03 // MEMORY ALLOCATION`).
    SegmentedBar {
        parts: Vec<(u16, [u8; 3])>,
        mark: Option<u16>,
    },
    /// Pipeline compiler body: glowing diamond Trion crest + count + diagonal-hatched progress bar + subtitle.
    CompilerBody {
        label: String,
        count: String,
        frac: u16,
        pct: String,
        subtitle: String,
    },
}

/// Text at a column of the panel's grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub column: u16,
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub band: Band,
    pub spans: Vec<Span>,
}

/// Optional left-hand navigation rail matching the Thanos Larp desktop launcher
/// (`MODULES` chamfered nav cards + bottom `CHEAT ENGINE` / `ACTIVE ENGINE` card).
#[derive(Debug, Clone, PartialEq)]
pub struct Sidebar {
    pub width_cols: u16,
    pub active: usize,
    pub items: Vec<String>,
    pub footer: Vec<(String, Tone)>,
}

/// A panel: rows of spans on a grid `columns` characters wide (what is
/// past the edge is cut), optionally flanked by a launcher-style left sidebar.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub columns: u16,
    pub rows: Vec<Row>,
    pub sidebar: Option<Sidebar>,
}

/// A place a panel is drawn at, each with a panel of its own: the middle
/// of the output (the menu's, [`show`]), its top left corner
/// ([`show_in_corner`]) and its top right corner ([`show_at_top`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Middle = 0,
    Corner = 1,
    Top = 2,
}

const PLACES: [Place; 3] = [Place::Middle, Place::Corner, Place::Top];

/// A place's panel: whether it shows, and the panel with its number (one
/// more at each show, over all places).
struct Slot {
    shown: AtomicBool,
    panel: Mutex<Option<(u64, Panel)>>,
}

static SLOTS: [Slot; 3] = [const { Slot { shown: AtomicBool::new(false), panel: Mutex::new(None) } }; 3];
/// Whether any panel shows: the one thing the present reads while none does.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Held while a place's flag and [`SHOWN`] change together, so that one
/// place hiding does not clear [`SHOWN`] while the other is being shown.
static CHANGING: Mutex<()> = Mutex::new(());
static NUMBER: AtomicU64 = AtomicU64::new(0);

fn put(place: Place, panel: Panel) {
    let slot = &SLOTS[place as usize];
    let number = NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
    *slot.panel.lock().unwrap_or_else(|e| e.into_inner()) = Some((number, panel));
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    slot.shown.store(true, Ordering::Release);
    SHOWN.store(true, Ordering::Release);
    drop(_changing);
    wake_raster(place);
}

fn take_away(place: Place) {
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    SLOTS[place as usize].shown.store(false, Ordering::Release);
    SHOWN.store(SLOTS.iter().any(|s| s.shown.load(Ordering::Acquire)), Ordering::Release);
}

/// Shows `panel` in the middle from the next present on, in place of the
/// one shown there.
pub fn show(panel: Panel) {
    put(Place::Middle, panel);
}

/// Shows no panel in the middle from the next present on.
pub fn hide() {
    take_away(Place::Middle);
}

/// Shows `panel` in the top left corner from the next present on, in place
/// of the one shown there.
pub(crate) fn show_in_corner(panel: Panel) {
    put(Place::Corner, panel);
}

/// Shows no panel in the corner from the next present on.
pub(crate) fn hide_corner() {
    take_away(Place::Corner);
}

/// Shows `panel` in the top right corner from the next present on, in
/// place of the one shown there.
pub(crate) fn show_at_top(panel: Panel) {
    put(Place::Top, panel);
}

/// Shows no panel at the top from the next present on.
pub(crate) fn hide_top() {
    take_away(Place::Top);
}

/// Whether a panel is to be drawn.
pub(crate) fn shown() -> bool {
    SHOWN.load(Ordering::Acquire)
}

/// A cell of the grid before scaling.
const CELL_W: u32 = 12;
const GLYPH_H: u32 = 18;
/// Row heights before scaling.
const ROW_H: u32 = 26;
const TITLE_H: u32 = 40;
const SECTION_H: u32 = 28;
const RULE_H: u32 = 14;
const MARGIN: u32 = 20;

/// Chamfered tactical card geometry before scaling.
const CARD_GAP: u32 = 14;
const CARD_HEAD_H: u32 = 34;
const CARD_FOOT_H: u32 = 10;
const TELEMETRY_HERO_H: u32 = 66;
const SEGMENTED_BAR_H: u32 = 26;
const COMPILER_BODY_H: u32 = 96;

/// How a panel is drawn: the scale of its pixels, and its spacing before
/// scaling.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    scale: f32,
    margin: u32,
    row: u32,
    border: bool,
}

impl Look {
    /// The settings hub's, at a whole scale.
    fn menu(scale: u32) -> Look {
        Look { scale: scale as f32, margin: MARGIN, row: ROW_H, border: true }
    }

    /// The corner/compiler tactical cards' look.
    fn corner(scale: f32) -> Look {
        Look { scale, margin: 16, row: 22, border: true }
    }

    fn px(&self, v: u32) -> u32 {
        (v as f32 * self.scale).round() as u32
    }
}

// World Trigger / Thanos Larp Tactical Palette (matched pixel-for-pixel to mockups)
const BG_VOID: [u8; 3] = [7, 15, 27];
const BG_GRID: [u8; 3] = [12, 24, 41];
const BG_CARD: [u8; 3] = [8, 17, 31];
const BG_CARD_HEADER: [u8; 3] = [13, 33, 55];
const BG_RAIL: [u8; 3] = [7, 15, 28];
const BG_RAIL_BTN: [u8; 3] = [10, 22, 38];
const BG_FOOTER_BOX: [u8; 3] = [8, 18, 33];
const CYAN_BRIGHT: [u8; 3] = [0, 224, 255];
const CYAN_MID: [u8; 3] = [28, 134, 178];
const CYAN_DIM: [u8; 3] = [22, 68, 98];
const CYAN_SOFT: [u8; 3] = [108, 236, 255];
const WHITE_PURE: [u8; 3] = [244, 249, 255];
const SLATE_DIM: [u8; 3] = [138, 166, 194];
const GREEN_TRION: [u8; 3] = [44, 232, 146];
const AMBER_WARN: [u8; 3] = [245, 174, 58];
const MAGENTA_FPS: [u8; 3] = [240, 74, 144];
const RULE_LINE: [u8; 3] = [24, 72, 104];

fn tone(t: Tone) -> [u8; 3] {
    match t {
        Tone::Heading => [44, 224, 255],
        Tone::Text => WHITE_PURE,
        Tone::Dim => SLATE_DIM,
        Tone::Value => [224, 244, 255],
        Tone::Fixed => AMBER_WARN,
        Tone::Now => GREEN_TRION,
        Tone::Later => AMBER_WARN,
        Tone::Rgb(colour) => colour,
    }
}

fn has_cards(panel: &Panel) -> bool {
    panel.rows.iter().any(|r| matches!(r.band, Band::CardStart { .. }))
}

fn row_height(band: &Band, look: &Look) -> u32 {
    match band {
        Band::Title => TITLE_H,
        Band::Section => SECTION_H,
        Band::Rule => RULE_H,
        Band::Bars(_) | Band::Head => 2 * look.row,
        Band::Meter { thick, .. } => u32::from(*thick) + 6,
        Band::CardStart { gap, .. } => (if *gap { CARD_GAP } else { 0 }) + CARD_HEAD_H + 6,
        Band::CardEnd => CARD_FOOT_H,
        Band::TelemetryHero { .. } => TELEMETRY_HERO_H,
        Band::SegmentedBar { .. } => SEGMENTED_BAR_H,
        Band::CompilerBody { .. } => COMPILER_BODY_H,
        Band::Plain | Band::Selected => look.row,
    }
}

fn top(panel: &Panel, look: &Look) -> u32 {
    if has_cards(panel) {
        0
    } else if panel.rows.first().is_some_and(|r| r.band == Band::Title) {
        2
    } else {
        look.margin
    }
}

fn sidebar_w(panel: &Panel) -> u32 {
    panel.sidebar.as_ref().map_or(0, |sb| u32::from(sb.width_cols) * CELL_W + 28)
}

fn size(panel: &Panel, look: &Look) -> (u32, u32) {
    if has_cards(panel) {
        let width = 2 * look.margin + u32::from(panel.columns) * CELL_W;
        let height = panel.rows.iter().map(|r| row_height(&r.band, look)).sum::<u32>();
        return (width, height.max(1));
    }
    let width = sidebar_w(panel) + 2 * look.margin + u32::from(panel.columns) * CELL_W;
    let bottom_pad = if panel.sidebar.is_some() { 14 } else { look.margin };
    let height = top(panel, look) + bottom_pad + panel.rows.iter().map(|r| row_height(&r.band, look)).sum::<u32>();
    (width, height)
}

fn scale(panel: &Panel, width: u32, height: u32) -> u32 {
    let (w, h) = size(panel, &Look::menu(1));
    let mut s = (height / 1080).max(1);
    while s > 0 && (w * s > width || h * s > height) {
        s -= 1;
    }
    s
}

/// A panel drawn: `width` x `height` pixels, RGB + opaque mask, rows top to bottom.
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<[u8; 3]>,
    pub(crate) opaque: Vec<bool>,
}

/// Coalesces `picture.opaque` into minimal axis-aligned rectangles `[x0, y0, x1, y1]`
/// for fast `CopyTextureRegion` submission with zero transparent corner artifacts.
fn opaque_rects(picture: &Picture) -> Vec<[u32; 4]> {
    let (w, h) = (picture.width as usize, picture.height as usize);
    let mut active: Vec<[u32; 4]> = Vec::new();
    let mut finished: Vec<[u32; 4]> = Vec::new();
    for y in 0..h {
        let row = &picture.opaque[y * w..(y + 1) * w];
        let mut runs: Vec<(u32, u32)> = Vec::new();
        let mut x = 0usize;
        while x < w {
            while x < w && !row[x] {
                x += 1;
            }
            if x >= w {
                break;
            }
            let x0 = x as u32;
            while x < w && row[x] {
                x += 1;
            }
            runs.push((x0, x as u32));
        }
        let mut next_active = Vec::with_capacity(runs.len());
        let mut used = vec![false; runs.len()];
        for mut rect in active.drain(..) {
            if let Some((idx, _)) = runs.iter().enumerate().find(|&(i, &(x0, x1))| !used[i] && rect[0] == x0 && rect[2] == x1) {
                used[idx] = true;
                rect[3] = (y + 1) as u32;
                next_active.push(rect);
            } else {
                finished.push(rect);
            }
        }
        for (idx, &(x0, x1)) in runs.iter().enumerate() {
            if !used[idx] {
                next_active.push([x0, y as u32, x1, (y + 1) as u32]);
            }
        }
        active = next_active;
    }
    finished.extend(active);
    finished
}

/// Low-level pixel canvas helper with alpha blending, chamfers, lines, circles, and crests.
struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<[u8; 3]>,
    opaque: Vec<bool>,
}

impl Canvas {
    fn new(width: u32, height: u32, fill_opaque: bool, bg: [u8; 3]) -> Self {
        let n = (width * height) as usize;
        Self {
            width,
            height,
            pixels: vec![bg; n],
            opaque: vec![fill_opaque; n],
        }
    }

    #[inline]
    fn set(&mut self, x: i32, y: i32, col: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
            let at = (y as u32 * self.width + x as u32) as usize;
            self.pixels[at] = col;
            self.opaque[at] = true;
        }
    }

    #[inline]
    fn blend(&mut self, x: i32, y: i32, col: [u8; 3], alpha: f32) {
        if alpha <= 0.0 || x < 0 || y < 0 || (x as u32) >= self.width || (y as u32) >= self.height {
            return;
        }
        let at = (y as u32 * self.width + x as u32) as usize;
        if !self.opaque[at] {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let under = self.pixels[at];
        self.pixels[at] = std::array::from_fn(|n| {
            (f32::from(under[n]) + (f32::from(col[n]) - f32::from(under[n])) * a).round() as u8
        });
    }

    fn fill(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, col: [u8; 3]) {
        let (x0, x1) = (x0.min(self.width), x1.min(self.width));
        let (y0, y1) = (y0.min(self.height), y1.min(self.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for y in y0..y1 {
            let row = (y * self.width) as usize;
            self.pixels[row + x0 as usize..row + x1 as usize].fill(col);
            self.opaque[row + x0 as usize..row + x1 as usize].fill(true);
        }
    }

    fn fill_gradient_x(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, left: [u8; 3], right: [u8; 3]) {
        let (x0, x1) = (x0.min(self.width), x1.min(self.width));
        let (y0, y1) = (y0.min(self.height), y1.min(self.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let span = (x1 - x0).max(1) as f32;
        for y in y0..y1 {
            let row = (y * self.width) as usize;
            for x in x0..x1 {
                let t = (x - x0) as f32 / span;
                let col = std::array::from_fn(|n| {
                    (f32::from(left[n]) + (f32::from(right[n]) - f32::from(left[n])) * t).round() as u8
                });
                self.pixels[row + x as usize] = col;
                self.opaque[row + x as usize] = true;
            }
        }
    }

    /// Distance inside a chamfered box (`corners` bits: 1=TL, 2=TR, 4=BL, 8=BR).
    /// Returns `< 0` outside, `0` on outer edge, `> 0` inside.
    #[inline]
    fn chamfer_inset(x: i32, y: i32, x0: i32, y0: i32, x1: i32, y1: i32, bevel: i32, corners: u8) -> i32 {
        let dl = x - x0;
        let dr = (x1 - 1) - x;
        let dt = y - y0;
        let db = (y1 - 1) - y;
        let mut d = dl.min(dr).min(dt).min(db);
        if corners & 1 != 0 {
            d = d.min(dl + dt - bevel);
        }
        if corners & 2 != 0 {
            d = d.min(dr + dt - bevel);
        }
        if corners & 4 != 0 {
            d = d.min(dl + db - bevel);
        }
        if corners & 8 != 0 {
            d = d.min(dr + db - bevel);
        }
        d
    }

    /// Draws a chamfered tactical card or button with crisp 45-degree bevels, optional header strip,
    /// subtle blueprint grid, inner cyan glow, and thick bright cyan left rail.
    #[allow(clippy::too_many_arguments)]
    fn draw_chamfer_box(
        &mut self,
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
        bevel: u32,
        corners: u8,
        fill_left: [u8; 3],
        fill_right: [u8; 3],
        border: [u8; 3],
        border_w: u32,
        left_accent: Option<([u8; 3], u32)>,
        header: Option<(u32, [u8; 3], [u8; 3])>,
        grid_step: Option<u32>,
        glow_col: Option<[u8; 3]>,
    ) {
        let (x0i, y0i, x1i, y1i) = (x0 as i32, y0 as i32, x1 as i32, y1 as i32);
        let bev = bevel as i32;
        let bw = border_w.max(1) as i32;
        let span_x = (x1.saturating_sub(x0)).max(1) as f32;
        for y in y0..y1.min(self.height) {
            let yi = y as i32;
            let in_header = header.is_some_and(|(hh, _, _)| y < y0 + hh);
            let on_header_sep = header.is_some_and(|(hh, _, _)| y >= y0 + hh && y < y0 + hh + border_w.max(1));
            for x in x0..x1.min(self.width) {
                let xi = x as i32;
                let d = Self::chamfer_inset(xi, yi, x0i, y0i, x1i, y1i, bev, corners);
                if d < 0 {
                    continue;
                }
                let mut col = if in_header {
                    header.unwrap().1
                } else if on_header_sep {
                    header.unwrap().2
                } else {
                    let t = (x - x0) as f32 / span_x;
                    std::array::from_fn(|n| {
                        (f32::from(fill_left[n]) + (f32::from(fill_right[n]) - f32::from(fill_left[n])) * t).round() as u8
                    })
                };

                if !in_header
                    && !on_header_sep
                    && let Some(step) = grid_step
                    && step >= 8
                    && ((x - x0) % step == 0 || (y - y0) % step == 0)
                {
                    col = blend_rgb(col, BG_GRID, 0.55);
                }

                if let Some(gc) = glow_col
                    && d >= bw
                    && d < bw + 4
                {
                    let f = (4 - (d - bw)) as f32 * 0.085;
                    col = blend_rgb(col, gc, f);
                }

                if d < bw {
                    col = border;
                }

                // Thick electric-cyan left rail hugging left edge + TL/BL bevels
                if let Some((ac, aw)) = left_accent {
                    let awi = aw as i32;
                    let dl = xi - x0i;
                    let dt = yi - y0i;
                    let db = (y1i - 1) - yi;
                    let on_left = dl < awi;
                    let on_tl = (corners & 1 != 0) && (dl + dt - bev) < awi && dl <= bev + awi;
                    let on_bl = (corners & 4 != 0) && (dl + db - bev) < awi && dl <= bev + awi;
                    if on_left || on_tl || on_bl {
                        col = ac;
                    }
                }

                self.set(xi, yi, col);
            }
        }
    }

    fn draw_line_aa(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, col: [u8; 3], alpha: f32, thick: f32) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            return;
        }
        let min_x = (x0.min(x1) - thick - 1.0).floor() as i32;
        let max_x = (x0.max(x1) + thick + 1.0).ceil() as i32;
        let min_y = (y0.min(y1) - thick - 1.0).floor() as i32;
        let max_y = (y0.max(y1) + thick + 1.0).ceil() as i32;
        let half_t = (thick * 0.5).max(0.5);
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let vx = px as f32 - x0;
                let vy = py as f32 - y0;
                let t = ((vx * dx + vy * dy) / (len * len)).clamp(0.0, 1.0);
                let cx = x0 + t * dx;
                let cy = y0 + t * dy;
                let dist = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                let cov = (half_t + 0.75 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(px, py, col, alpha * cov);
                }
            }
        }
    }

    fn draw_circle_glow(&mut self, cx: f32, cy: f32, r: f32, col: [u8; 3]) {
        let glow_r = r * 2.1;
        let min_x = (cx - glow_r - 1.0).floor() as i32;
        let max_x = (cx + glow_r + 1.0).ceil() as i32;
        let min_y = (cy - glow_r - 1.0).floor() as i32;
        let max_y = (cy + glow_r + 1.0).ceil() as i32;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let dist = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                if dist <= r {
                    let core = if dist < r * 0.45 { blend_rgb(col, WHITE_PURE, 0.45) } else { col };
                    self.blend(px, py, core, (r + 0.5 - dist).clamp(0.0, 1.0));
                } else if dist <= glow_r {
                    let t = 1.0 - (dist - r) / (glow_r - r);
                    self.blend(px, py, col, t * t * 0.45);
                }
            }
        }
    }

    /// Draws the World Trigger Border glowing diamond crest (`big_crest = true` for `00 // PIPELINE COMPILER`).
    fn draw_diamond_crest(&mut self, cx: f32, cy: f32, r: f32, big_crest: bool) {
        let glow_r = r * 1.45;
        let min_x = (cx - glow_r - 2.0).floor() as i32;
        let max_x = (cx + glow_r + 2.0).ceil() as i32;
        let min_y = (cy - glow_r - 2.0).floor() as i32;
        let max_y = (cy + glow_r + 2.0).ceil() as i32;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let d = (px as f32 - cx).abs() + (py as f32 - cy).abs();
                if d <= glow_r {
                    let aura = (1.0 - d / glow_r).powi(2) * if big_crest { 0.42 } else { 0.35 };
                    self.blend(px, py, CYAN_BRIGHT, aura);
                }
                if big_crest {
                    // Outer glowing diamond ring
                    let ring = (d - r).abs();
                    if ring <= 1.8 {
                        let a = (1.8 - ring) / 1.8;
                        self.blend(px, py, CYAN_SOFT, a * 0.95);
                    }
                    // Inner diamond body
                    let inner_r = r * 0.62;
                    if d <= inner_r {
                        let fill_a = (inner_r + 0.6 - d).clamp(0.0, 1.0);
                        let shade = if px as f32 >= cx { [18, 92, 128] } else { [34, 152, 192] };
                        self.blend(px, py, shade, fill_a * 0.85);
                        if (d - inner_r).abs() <= 1.2 {
                            self.blend(px, py, CYAN_BRIGHT, 0.95);
                        }
                    }
                    // Core bright Trion star
                    let core_r = r * 0.28;
                    if d <= core_r {
                        let a = (core_r + 0.5 - d).clamp(0.0, 1.0);
                        self.blend(px, py, WHITE_PURE, a);
                    }
                } else {
                    if d <= r {
                        let shade = if (py as f32) < cy { [105, 240, 255] } else { [0, 196, 238] };
                        self.blend(px, py, shade, (r + 0.5 - d).clamp(0.0, 1.0));
                    }
                    let core_r = r * 0.42;
                    if d <= core_r {
                        self.blend(px, py, WHITE_PURE, (core_r + 0.5 - d).clamp(0.0, 1.0));
                    }
                }
            }
        }
        if big_crest {
            let s = r * 0.62;
            self.draw_line_aa(cx, cy - s, cx, cy + s, CYAN_SOFT, 0.8, 1.2);
            self.draw_line_aa(cx - s, cy, cx + s, cy, CYAN_SOFT, 0.8, 1.2);
        }
    }

    /// Subtle isometric Trion cube wireframe watermark centered behind the main options box (Image 1).
    fn draw_isometric_cube(&mut self, cx: f32, cy: f32, radius: f32, col: [u8; 3], alpha: f32) {
        let hex_pts = |r: f32| -> [(f32, f32); 6] {
            let dx = r * 0.866_025_4;
            let dy = r * 0.5;
            [
                (cx, cy - r),         // top
                (cx + dx, cy - dy),   // top-right
                (cx + dx, cy + dy),   // bottom-right
                (cx, cy + r),         // bottom
                (cx - dx, cy + dy),   // bottom-left
                (cx - dx, cy - dy),   // top-left
            ]
        };
        let outer = hex_pts(radius);
        let inner = hex_pts(radius * 0.56);
        for i in 0..6 {
            let j = (i + 1) % 6;
            self.draw_line_aa(outer[i].0, outer[i].1, outer[j].0, outer[j].1, col, alpha, 2.0);
            self.draw_line_aa(inner[i].0, inner[i].1, inner[j].0, inner[j].1, col, alpha * 0.72, 1.4);
        }
        // 3 isometric cube Y-axes from center to alternating outer vertices
        for &idx in &[1usize, 3, 5] {
            self.draw_line_aa(cx, cy, outer[idx].0, outer[idx].1, col, alpha, 1.8);
        }
        for &idx in &[0usize, 2, 4] {
            self.draw_line_aa(inner[idx].0, inner[idx].1, outer[idx].0, outer[idx].1, col, alpha * 0.55, 1.2);
        }
    }

    /// Draws L-shaped corner brackets (`corners` bits: 1=TL, 2=TR, 4=BL, 8=BR).
    #[allow(clippy::too_many_arguments)]
    fn draw_brackets(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, leg: u32, thick: u32, col: [u8; 3], corners: u8) {
        let leg = leg.min((x1.saturating_sub(x0)) / 3).min((y1.saturating_sub(y0)) / 3).max(2);
        let tk = thick.max(1);
        if corners & 1 != 0 {
            self.fill(x0, y0, x0 + leg, y0 + tk, col);
            self.fill(x0, y0, x0 + tk, y0 + leg, col);
        }
        if corners & 2 != 0 {
            self.fill(x1.saturating_sub(leg), y0, x1, y0 + tk, col);
            self.fill(x1.saturating_sub(tk), y0, x1, y0 + leg, col);
        }
        if corners & 4 != 0 {
            self.fill(x0, y1.saturating_sub(tk), x0 + leg, y1, col);
            self.fill(x0, y1.saturating_sub(leg), x0 + tk, y1, col);
        }
        if corners & 8 != 0 {
            self.fill(x1.saturating_sub(leg), y1.saturating_sub(tk), x1, y1, col);
            self.fill(x1.saturating_sub(tk), y1.saturating_sub(leg), x1, y1, col);
        }
    }
}

#[inline]
fn blend_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|n| (f32::from(a[n]) + (f32::from(b[n]) - f32::from(a[n])) * t).round() as u8)
}

/// Text draw request queued during layout and painted cleanly on top of all chrome.
struct TextCmd {
    x_u: u32,
    y_u: u32,
    max_x_u: u32,
    big: u32,
    bold: bool,
    sans: bool,
    text: String,
    colour: [u8; 3],
}

fn draw_texts(canvas: &mut Canvas, look: &Look, texts: &[TextCmd]) {
    let px = |v: u32| look.px(v);
    let is_zh_tw = foolery_core::i18n::language() == "zh-TW";
    for cmd in texts {
        let mut x_u = cmd.x_u;
        for c in cmd.text.chars() {
            let cw = foolery_core::i18n::char_width(c) as u32 * cmd.big;
            let step_u = cw * CELL_W;
            if x_u + step_u > cmd.max_x_u {
                break;
            }
            if c == ' ' {
                x_u += step_u;
                continue;
            }
            let x0 = px(x_u);
            let y0 = px(cmd.y_u);
            let cell_w_px = px(step_u).max(1);
            let cell_h_px = px(GLYPH_H * cmd.big).max(1);
            if let Some(mask) = font::rasterize_styled(c, cell_w_px, cell_h_px, is_zh_tw, cmd.bold, cmd.sans) {
                let x1 = (x0 + cell_w_px).min(canvas.width);
                let y1 = (y0 + cell_h_px).min(canvas.height);
                for y in y0..y1 {
                    let my = (y - y0) as usize;
                    for x in x0..x1 {
                        let mx = (x - x0) as usize;
                        let alpha = mask[my * cell_w_px as usize + mx];
                        if alpha > 0 {
                            canvas.blend(x as i32, y as i32, cmd.colour, f32::from(alpha) / 255.0);
                        }
                    }
                }
            } else if c.is_ascii() {
                let glyph = font::glyph(c);
                let left = x_u + cmd.big;
                let k = look.scale * cmd.big as f32;
                let (gx0, gy0) = (px(left), px(cmd.y_u));
                let gx1 = px(left + glyph[0].len() as u32 * cmd.big).min(canvas.width);
                let gy1 = px(cmd.y_u + GLYPH_H * cmd.big).min(canvas.height);
                for y in gy0..gy1 {
                    let (v0, v1) = ((y - gy0) as f32 / k, (y + 1 - gy0) as f32 / k);
                    for x in gx0..gx1 {
                        let (u0, u1) = ((x - gx0) as f32 / k, (x + 1 - gx0) as f32 / k);
                        let mut cover = 0.0f32;
                        for gy in (v0 as usize)..glyph.len().min(v1.ceil() as usize) {
                            let tall = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                            for gx in (u0 as usize)..glyph[gy].len().min(u1.ceil() as usize) {
                                if glyph[gy][gx] {
                                    cover += tall * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                                }
                            }
                        }
                        let cover = (cover / ((u1 - u0) * (v1 - v0))).clamp(0.0, 1.0);
                        if cover > 0.0 {
                            canvas.blend(x as i32, y as i32, cmd.colour, cover);
                        }
                    }
                }
            }
            x_u += step_u;
        }
    }
}

/// Rasterizes stacked chamfered World Trigger cards (Image 2: F9 Telemetry HUD & Top-Right Pipeline Compiler).
fn raster_cards(panel: &Panel, look: Look) -> Picture {
    let (w, h) = size(panel, &look);
    let px = |v: u32| look.px(v);
    let (width, height) = (px(w).max(1), px(h).max(1));
    let one = px(1).max(1);
    let mut canvas = Canvas::new(width, height, false, BG_VOID);
    let mut texts: Vec<TextCmd> = Vec::new();

    // Pre-scan card extents (card_top_u, card_bottom_u, prefix, title, status_dot)
    let mut cards: Vec<(u32, u32, &str, &str, Option<[u8; 3]>)> = Vec::new();
    let mut y = 0u32;
    let mut open_card: Option<(u32, &str, &str, Option<[u8; 3]>)> = None;
    for row in &panel.rows {
        let rh = row_height(&row.band, &look);
        match &row.band {
            Band::CardStart { prefix, title, status_dot, gap } => {
                if let Some((ctop, p, t, d)) = open_card.take() {
                    cards.push((ctop, y, p, t, d));
                }
                let ctop = y + if *gap { CARD_GAP } else { 0 };
                open_card = Some((ctop, prefix.as_str(), title.as_str(), *status_dot));
            }
            Band::CardEnd => {
                if let Some((ctop, p, t, d)) = open_card.take() {
                    cards.push((ctop, y + rh, p, t, d));
                }
            }
            _ => {}
        }
        y += rh;
    }
    if let Some((ctop, p, t, d)) = open_card.take() {
        cards.push((ctop, y, p, t, d));
    }

    // Paint each chamfered card base
    let bevel = px(9).max(5);
    let accent_w = px(4).max(2);
    for &(cy0_u, cy1_u, prefix, title, status_dot) in &cards {
        let (cy0, cy1) = (px(cy0_u), px(cy1_u));
        canvas.draw_chamfer_box(
            0,
            cy0,
            width,
            cy1,
            bevel,
            0b1111,
            BG_CARD,
            [6, 14, 26],
            CYAN_MID,
            one,
            Some((CYAN_BRIGHT, accent_w)),
            Some((px(CARD_HEAD_H), BG_CARD_HEADER, CYAN_DIM)),
            Some(px(26).max(12)),
            Some(CYAN_BRIGHT),
        );
        // Header prefix (bright cyan) + title (bold white)
        let head_ty = cy0_u + CARD_HEAD_H.saturating_sub(GLYPH_H) / 2;
        let prefix_x = look.margin;
        let prefix_cols = foolery_core::i18n::display_width(prefix) as u32;
        texts.push(TextCmd {
            x_u: prefix_x,
            y_u: head_ty,
            max_x_u: w.saturating_sub(look.margin),
            big: 1,
            bold: true,
            sans: false,
            text: prefix.to_owned(),
            colour: CYAN_BRIGHT,
        });
        texts.push(TextCmd {
            x_u: prefix_x + prefix_cols * CELL_W,
            y_u: head_ty,
            max_x_u: w.saturating_sub(look.margin + if status_dot.is_some() { 22 } else { 0 }),
            big: 1,
            bold: true,
            sans: true,
            text: title.to_owned(),
            colour: WHITE_PURE,
        });
        if let Some(dot_col) = status_dot {
            let dot_cx = px(w.saturating_sub(18)) as f32;
            let dot_cy = px(cy0_u + CARD_HEAD_H / 2) as f32;
            canvas.draw_circle_glow(dot_cx, dot_cy, px(5).max(3) as f32, dot_col);
        }
    }

    // Paint card interior rows
    let content_x0_u = look.margin;
    let content_max_u = look.margin + u32::from(panel.columns) * CELL_W;
    let mut y = 0u32;
    for row in &panel.rows {
        let rh = row_height(&row.band, &look);
        match &row.band {
            Band::CardStart { .. } | Band::CardEnd => {}
            Band::TelemetryHero { fps, fg, ms, bars } => {
                // Left: chamfered glowing FPS badge (`60 FPS`)
                let badge_w_u = if fg.is_some() { 134u32 } else { 104u32 };
                let bx0 = px(content_x0_u);
                let by0 = px(y + 4);
                let bx1 = px(content_x0_u + badge_w_u);
                let by1 = px(y + rh - 4);
                let b_bevel = px(7).max(4);
                canvas.draw_chamfer_box(
                    bx0,
                    by0,
                    bx1,
                    by1,
                    b_bevel,
                    0b1111,
                    [44, 22, 58],
                    [20, 32, 54],
                    CYAN_MID,
                    one,
                    None,
                    None,
                    None,
                    Some(MAGENTA_FPS),
                );
                // Bottom-right glowing cyan highlight & top-left magenta accent on the FPS badge
                canvas.fill(bx0 + b_bevel, by0, bx1.saturating_sub(b_bevel), by0 + one, [148, 74, 162]);
                canvas.fill(bx0 + b_bevel, by1.saturating_sub(px(2).max(one)), bx1.saturating_sub(b_bevel), by1, CYAN_BRIGHT);

                let fps_len = fps.chars().count() as u32;
                let fps_x_u = content_x0_u + 8;
                let fps_y_u = y + (rh.saturating_sub(GLYPH_H * 2)) / 2;
                texts.push(TextCmd {
                    x_u: fps_x_u,
                    y_u: fps_y_u,
                    max_x_u: content_x0_u + badge_w_u - 4,
                    big: 2,
                    bold: true,
                    sans: true,
                    text: fps.clone(),
                    colour: WHITE_PURE,
                });
                let unit_x_u = fps_x_u + fps_len * CELL_W * 2 + 2;
                texts.push(TextCmd {
                    x_u: unit_x_u,
                    y_u: fps_y_u + 13,
                    max_x_u: content_x0_u + badge_w_u - 2,
                    big: 1,
                    bold: true,
                    sans: true,
                    text: "FPS".to_owned(),
                    colour: MAGENTA_FPS,
                });
                if let Some(fg_text) = fg {
                    texts.push(TextCmd {
                        x_u: unit_x_u,
                        y_u: fps_y_u + 1,
                        max_x_u: content_x0_u + badge_w_u - 2,
                        big: 1,
                        bold: true,
                        sans: false,
                        text: fg_text.clone(),
                        colour: GREEN_TRION,
                    });
                }

                // Right: `16.7 MS` label top-right + glowing electric-cyan waveform bars below
                let gx0_u = content_x0_u + badge_w_u + 12;
                let gx1_u = content_max_u;
                let ms_cols = foolery_core::i18n::display_width(ms) as u32;
                let ms_x_u = gx1_u.saturating_sub(ms_cols * CELL_W);
                texts.push(TextCmd {
                    x_u: ms_x_u,
                    y_u: y + 2,
                    max_x_u: gx1_u,
                    big: 1,
                    bold: false,
                    sans: false,
                    text: ms.clone(),
                    colour: WHITE_PURE,
                });
                let (gx0, gy0, gx1, gy1) = (px(gx0_u), px(y + 22), px(gx1_u), px(y + rh - 5));
                // Subtle graph panel background & horizontal grid hairlines
                canvas.fill(gx0, gy0, gx1, gy1, [7, 19, 34]);
                for frac in [0.25f32, 0.5, 0.75] {
                    let ly = gy0 + ((gy1 - gy0) as f32 * frac).round() as u32;
                    canvas.fill(gx0, ly, gx1, ly + one, [14, 38, 60]);
                }
                canvas.fill(gx0, gy1.saturating_sub(one), gx1, gy1, CYAN_MID);
                // Vertical glowing cyan waveform bars (2px bar + 1px gap before scaling)
                let avail_u = gx1_u.saturating_sub(gx0_u);
                let max_bars = (avail_u / 3) as usize;
                let shown = bars.len().min(max_bars);
                let mut bx_u = gx1_u.saturating_sub(shown as u32 * 3);
                let chart_h = gy1.saturating_sub(gy0 + one).max(2);
                for &(tall, tone_of) in &bars[bars.len().saturating_sub(shown)..] {
                    let bar_h = (u32::from(tall) * chart_h / 255).max(u32::from(tall > 0) * 2);
                    let bar_top = gy1.saturating_sub(one + bar_h);
                    let bar_col = tone(tone_of);
                    let (rx0, rx1) = (px(bx_u), px(bx_u + 2).max(px(bx_u) + one));
                    // Vertical gradient: bright tip fading slightly to deep cyan base
                    for py in bar_top..gy1.saturating_sub(one) {
                        let t = (py - bar_top) as f32 / bar_h.max(1) as f32;
                        let c = if py < bar_top + one * 2 {
                            blend_rgb(bar_col, WHITE_PURE, 0.45)
                        } else {
                            blend_rgb(bar_col, [8, 86, 122], t * 0.55)
                        };
                        canvas.fill(rx0, py, rx1, py + 1, c);
                    }
                    bx_u += 3;
                }
            }
            Band::SegmentedBar { parts, mark } => {
                let (bx0, by0, bx1, by1) = (px(content_x0_u), px(y + 4), px(content_max_u), px(y + rh - 4));
                let b_bevel = px(4).max(2);
                canvas.draw_chamfer_box(
                    bx0,
                    by0,
                    bx1,
                    by1,
                    b_bevel,
                    0b1111,
                    [10, 24, 40],
                    [10, 24, 40],
                    CYAN_MID,
                    one,
                    None,
                    None,
                    None,
                    None,
                );
                let pad = px(2).max(one);
                let inner_l = bx0 + pad;
                let inner_r = bx1.saturating_sub(pad);
                let inner_t = by0 + pad;
                let inner_b = by1.saturating_sub(pad);
                let span = inner_r.saturating_sub(inner_l);
                let along = |at: u64| inner_l + (at * u64::from(span) / u64::from(u16::MAX)) as u32;
                let mut at = 0u64;
                let gap_px = px(2).max(one);
                for (i, &(len, colour)) in parts.iter().enumerate() {
                    if len == 0 {
                        continue;
                    }
                    let next = (at + u64::from(len)).min(u64::from(u16::MAX));
                    let seg_l = along(at) + if i > 0 { gap_px / 2 } else { 0 };
                    let seg_r = along(next).saturating_sub(gap_px / 2).max(seg_l + one);
                    // Subtle top specular highlight on each memory segment
                    let top_col = blend_rgb(colour, WHITE_PURE, 0.22);
                    canvas.fill(seg_l, inner_t, seg_r.min(inner_r), inner_t + one, top_col);
                    canvas.fill(seg_l, inner_t + one, seg_r.min(inner_r), inner_b, colour);
                    at = next;
                }
                if let Some(m) = mark {
                    let mx = along(u64::from(*m)).min(inner_r.saturating_sub(one));
                    canvas.fill(mx, by0, mx + one, by1, WHITE_PURE);
                }
            }
            Band::CompilerBody { label, count, frac, pct, subtitle } => {
                // Left glowing Trion diamond crest
                let crest_cx = px(content_x0_u + 26) as f32;
                let crest_cy = px(y + 32) as f32;
                canvas.draw_diamond_crest(crest_cx, crest_cy, px(22).max(12) as f32, true);

                // Right column: title + count, diagonal-hatched glowing cyan progress bar with pct
                let rx_u = content_x0_u + 64;
                let rmax_u = content_max_u;
                texts.push(TextCmd {
                    x_u: rx_u,
                    y_u: y + 6,
                    max_x_u: rmax_u,
                    big: 1,
                    bold: false,
                    sans: true,
                    text: label.clone(),
                    colour: WHITE_PURE,
                });
                let cnt_w = foolery_core::i18n::display_width(count) as u32 * CELL_W;
                texts.push(TextCmd {
                    x_u: rmax_u.saturating_sub(cnt_w),
                    y_u: y + 6,
                    max_x_u: rmax_u,
                    big: 1,
                    bold: true,
                    sans: false,
                    text: count.clone(),
                    colour: CYAN_BRIGHT,
                });

                // Chamfered diagonal-hatched progress bar
                let (px0, py0, px1, py1) = (px(rx_u), px(y + 30), px(rmax_u), px(y + 54));
                let bar_bev = px(4).max(2);
                canvas.draw_chamfer_box(
                    px0,
                    py0,
                    px1,
                    py1,
                    bar_bev,
                    0b1111,
                    [11, 27, 44],
                    [11, 27, 44],
                    CYAN_MID,
                    one,
                    None,
                    None,
                    None,
                    None,
                );
                let pct_cols = foolery_core::i18n::display_width(pct) as u32;
                let pct_w_px = px(pct_cols * CELL_W + 10);
                let track_l = px0 + px(3).max(one);
                let track_r = px1.saturating_sub(pct_w_px.min((px1 - px0) / 3));
                let track_t = py0 + px(3).max(one);
                let track_b = py1.saturating_sub(px(3).max(one));
                // Diagonal hatch stripes in unfilled track
                let stripe_step = px(10).max(6);
                let stripe_w = px(4).max(2);
                for sy in track_t..track_b {
                    for sx in track_l..track_r {
                        let diag = (sx + (track_b - sy)) % stripe_step;
                        if diag < stripe_w {
                            canvas.blend(sx as i32, sy as i32, [34, 68, 96], 0.65);
                        }
                    }
                }
                // Glowing cyan filled bar with luminous white-cyan leading tip
                let span = track_r.saturating_sub(track_l);
                let fill_w = ((u64::from(*frac) * u64::from(span)) / u64::from(u16::MAX)) as u32;
                let fill_w = fill_w.max(if *frac > 0 { px(10).max(4) } else { 0 }).min(span);
                if fill_w > 0 {
                    let fill_r = track_l + fill_w;
                    let tip_w = px(8).max(3).min(fill_w);
                    canvas.fill_gradient_x(track_l, track_t, fill_r, track_b, [0, 178, 224], CYAN_BRIGHT);
                    // Luminous leading glow
                    canvas.fill_gradient_x(
                        fill_r.saturating_sub(tip_w),
                        track_t,
                        fill_r,
                        track_b,
                        CYAN_BRIGHT,
                        [180, 250, 255],
                    );
                    // Soft halo right outside the leading edge
                    let halo_r = (fill_r + px(6).max(2)).min(track_r);
                    for hx in fill_r..halo_r {
                        let a = 1.0 - (hx - fill_r) as f32 / (halo_r - fill_r).max(1) as f32;
                        for hy in track_t..track_b {
                            canvas.blend(hx as i32, hy as i32, CYAN_BRIGHT, a * 0.45);
                        }
                    }
                }
                // Percentage text right-aligned inside the right side of the bar
                texts.push(TextCmd {
                    x_u: rmax_u.saturating_sub(pct_cols * CELL_W + 4),
                    y_u: y + 33,
                    max_x_u: rmax_u,
                    big: 1,
                    bold: false,
                    sans: false,
                    text: pct.clone(),
                    colour: SLATE_DIM,
                });

                // Subtitle across bottom of card
                texts.push(TextCmd {
                    x_u: content_x0_u,
                    y_u: y + 68,
                    max_x_u: content_max_u,
                    big: 1,
                    bold: false,
                    sans: true,
                    text: subtitle.clone(),
                    colour: SLATE_DIM,
                });
            }
            Band::Plain | Band::Selected | Band::Section | Band::Title | Band::Rule | Band::Bars(_) | Band::Head | Band::Meter { .. } => {
                let ty = y + rh.saturating_sub(GLYPH_H) / 2;
                for sp in &row.spans {
                    texts.push(TextCmd {
                        x_u: content_x0_u + u32::from(sp.column) * CELL_W,
                        y_u: ty,
                        max_x_u: content_max_u,
                        big: 1,
                        bold: false,
                        sans: false,
                        text: sp.text.clone(),
                        colour: tone(sp.tone),
                    });
                }
            }
        }
        y += rh;
    }

    draw_texts(&mut canvas, &look, &texts);
    Picture { width, height, pixels: canvas.pixels, opaque: canvas.opaque }
}

/// Rasterizes the F3 / F10 In-Game Hub (Image 1) and any standard non-card panel.
fn raster(panel: &Panel, look: Look) -> Picture {
    if has_cards(panel) {
        return raster_cards(panel, look);
    }

    let (w, h) = size(panel, &look);
    let px = |v: u32| look.px(v);
    let (width, height) = (px(w).max(1), px(h).max(1));
    let one = px(1).max(1);
    let mut canvas = Canvas::new(width, height, true, BG_VOID);

    let sb_u = sidebar_w(panel);
    let sb_px = px(sb_u);
    let rim = if look.border { px(2).max(one) } else { one };

    // Subtle 24px tactical blueprint grid across the entire hub
    if look.border {
        let step = px(24).max(8);
        let mut gx = step;
        while gx < width {
            canvas.fill(gx, 0, gx + one, height, BG_GRID);
            gx += step;
        }
        let mut gy = step;
        while gy < height {
            canvas.fill(0, gy, width, gy + one, BG_GRID);
            gy += step;
        }
    }

    let mut y = top(panel, &look);
    let has_title = panel.rows.first().is_some_and(|r| r.band == Band::Title);
    let header_bottom_u = if has_title { y + TITLE_H } else { 0 };
    let header_bottom_px = px(header_bottom_u);
    let mut texts: Vec<TextCmd> = Vec::new();

    // Left Navigation Rail (`MODULES` chamfered cards + bottom `CHEAT ENGINE` status card — Image 1)
    if let Some(sb) = &panel.sidebar {
        canvas.fill(rim, header_bottom_px, sb_px, height.saturating_sub(rim), BG_RAIL);
        // Vertical cyan-teal separator rail
        canvas.fill(sb_px.saturating_sub(one), header_bottom_px, sb_px, height.saturating_sub(rim), CYAN_MID);

        let rail_pad = 14u32;
        let rail_r = sb_u.saturating_sub(rail_pad);
        let mut ry = header_bottom_u + 14;
        texts.push(TextCmd {
            x_u: rail_pad + 4,
            y_u: ry,
            max_x_u: rail_r,
            big: 1,
            bold: false,
            sans: true,
            text: "MODULES".to_owned(),
            colour: SLATE_DIM,
        });
        ry += 26;

        let btn_h = 38u32;
        let btn_bev = px(7).max(4);
        for (i, item) in sb.items.iter().enumerate() {
            let active = i == sb.active;
            let (bx0, by0, bx1, by1) = (px(rail_pad), px(ry), px(rail_r), px(ry + btn_h));
            if active {
                canvas.draw_chamfer_box(
                    bx0,
                    by0,
                    bx1,
                    by1,
                    btn_bev,
                    0b1001, // TL + BR chamfer matching Image 1
                    [17, 64, 94],
                    [10, 38, 60],
                    CYAN_BRIGHT,
                    one,
                    Some((CYAN_BRIGHT, px(4).max(2))),
                    None,
                    None,
                    Some(CYAN_BRIGHT),
                );
            } else {
                canvas.draw_chamfer_box(
                    bx0,
                    by0,
                    bx1,
                    by1,
                    btn_bev,
                    0b1001,
                    BG_RAIL_BTN,
                    [8, 17, 30],
                    CYAN_DIM,
                    one,
                    None,
                    None,
                    None,
                    None,
                );
            }
            let ty = ry + btn_h.saturating_sub(GLYPH_H) / 2;
            texts.push(TextCmd {
                x_u: rail_pad + 12,
                y_u: ty,
                max_x_u: rail_r.saturating_sub(6),
                big: 1,
                bold: active,
                sans: false,
                text: item.clone(),
                colour: if active { WHITE_PURE } else { SLATE_DIM },
            });
            ry += btn_h + 10;
        }

        if !sb.footer.is_empty() {
            let line_h = 22u32;
            let card_h = 22 + sb.footer.len() as u32 * line_h;
            let card_y = h.saturating_sub(card_h + 14).max(ry + 12);
            let (cx0, cy0, cx1, cy1) = (
                px(rail_pad),
                px(card_y),
                px(rail_r),
                px((card_y + card_h).min(h.saturating_sub(8))),
            );
            canvas.fill(cx0, cy0, cx1, cy1, BG_FOOTER_BOX);
            // Thin cyan outline on top/left/bottom + bright white right brackets (`┐`, `┘` like Image 1)
            canvas.fill(cx0, cy0, cx1, cy0 + one, CYAN_MID);
            canvas.fill(cx0, cy1.saturating_sub(one), cx1, cy1, CYAN_MID);
            canvas.fill(cx0, cy0, cx0 + one, cy1, CYAN_MID);
            canvas.fill(cx1.saturating_sub(one), cy0, cx1, cy1, [16, 48, 72]);
            canvas.draw_brackets(cx0, cy0, cx1, cy1, px(10).max(6), px(2).max(one), WHITE_PURE, 0b1010);
            let mut fy = card_y + 11;
            for (line, t) in &sb.footer {
                if fy + GLYPH_H <= card_y + card_h {
                    texts.push(TextCmd {
                        x_u: rail_pad + 10,
                        y_u: fy,
                        max_x_u: rail_r.saturating_sub(8),
                        big: 1,
                        bold: matches!(t, Tone::Now),
                        sans: false,
                        text: line.clone(),
                        colour: tone(*t),
                    });
                }
                fy += line_h;
            }
        }
    }

    // Right Pane: Main Options Box (with isometric Trion cube watermark) + Unified Bottom Description Box (Image 1)
    if panel.sidebar.is_some() {
        let mut cy = top(panel, &look);
        let mut rules: Vec<u32> = Vec::new();
        for row in &panel.rows {
            let rh = row_height(&row.band, &look);
            if row.band == Band::Rule {
                rules.push(cy + rh / 2);
            }
            cy += rh;
        }
        let card_l = px(sb_u + look.margin / 2);
        let card_r = width.saturating_sub(px(look.margin / 2));
        if rules.len() >= 2 {
            // Options list box (`rules[0] .. rules[1]`)
            let (oy0, oy1) = (px(rules[0] + 2), px(rules[1].saturating_sub(2)));
            canvas.fill(card_l, oy0, card_r, oy1, BG_CARD);
            // Subtle 24px grid inside options box
            let step = px(24).max(8);
            let mut gx = card_l + step;
            while gx < card_r {
                canvas.fill(gx, oy0, gx + one, oy1, BG_GRID);
                gx += step;
            }
            let mut gy = oy0 + step;
            while gy < oy1 {
                canvas.fill(card_l, gy, card_r, gy + one, BG_GRID);
                gy += step;
            }
            // Faint isometric Trion cube watermark centered inside the main options box (matching Image 1!)
            let cube_cx = (card_l + card_r) as f32 * 0.5;
            let cube_cy = (oy0 + oy1) as f32 * 0.56;
            let cube_r = ((oy1.saturating_sub(oy0)) as f32 * 0.34).min((card_r.saturating_sub(card_l)) as f32 * 0.22);
            if cube_r >= 24.0 {
                canvas.draw_isometric_cube(cube_cx, cube_cy, cube_r, [36, 94, 130], 0.42);
            }
            // Thin cyan rim + glowing corner L-reticles
            canvas.fill(card_l, oy0, card_r, oy0 + one, CYAN_MID);
            canvas.fill(card_l, oy1.saturating_sub(one), card_r, oy1, CYAN_MID);
            canvas.fill(card_l, oy0, card_l + one, oy1, CYAN_MID);
            canvas.fill(card_r.saturating_sub(one), oy0, card_r, oy1, CYAN_MID);
            canvas.draw_brackets(
                card_l + px(6),
                oy0 + px(6),
                card_r.saturating_sub(px(6)),
                oy1.saturating_sub(px(6)),
                px(16).max(8),
                px(2).max(one),
                CYAN_MID,
                0b1111,
            );

            // Unified bottom description + hotkey + navigation box (`rules[1] .. bottom`)
            let dy0 = px(rules[1] + 6);
            let dy1 = height.saturating_sub(px(10));
            if dy1 > dy0 + 16 {
                canvas.draw_chamfer_box(
                    card_l,
                    dy0,
                    card_r,
                    dy1,
                    px(10).max(5),
                    0b1001, // TL + BR chamfer matching Image 1!
                    BG_FOOTER_BOX,
                    [6, 15, 28],
                    CYAN_MID,
                    one,
                    None,
                    None,
                    None,
                    Some(CYAN_BRIGHT),
                );
                canvas.draw_brackets(
                    card_l + px(6),
                    dy0 + px(6),
                    card_r.saturating_sub(px(6)),
                    dy1.saturating_sub(px(6)),
                    px(10).max(5),
                    one,
                    CYAN_MID,
                    0b0110, // TR + BL subtle interior reticles
                );
            }
        }
    }

    let content_x0_u = sb_u + look.margin;
    let content_max_u = sb_u + look.margin + u32::from(panel.columns) * CELL_W;
    for row in &panel.rows {
        let rh = row_height(&row.band, &look);
        let (y0, y1) = (px(y), px(y + rh));
        match &row.band {
            Band::Title => {
                canvas.fill(rim, y0, width.saturating_sub(rim), y1, BG_CARD_HEADER);
                canvas.fill(rim, y1.saturating_sub(one), width.saturating_sub(rim), y1, CYAN_MID);
                // Glowing cyan diamond Trion emblem on left of title bar
                let cy = (y0 + y1) as f32 * 0.5;
                let cx = px(look.margin + 6) as f32;
                canvas.draw_diamond_crest(cx, cy, px(9).max(5) as f32, false);
            }
            Band::Section => {
                if panel.sidebar.is_none() {
                    canvas.fill(rim, y0, width.saturating_sub(rim), y1, BG_CARD_HEADER);
                    canvas.fill(rim, y0, rim + px(3).max(one), y1, CYAN_BRIGHT);
                    canvas.fill(rim, y1.saturating_sub(one), width.saturating_sub(rim), y1, CYAN_DIM);
                }
            }
            Band::Selected => {
                let left = px(sb_u + look.margin / 2 + if panel.sidebar.is_some() { 5 } else { 0 });
                let right = width.saturating_sub(px(look.margin / 2 + if panel.sidebar.is_some() { 5 } else { 0 }));
                canvas.fill_gradient_x(left, y0, right, y1, [16, 66, 98], [10, 40, 64]);
                // Glowing cyan outline + 4px solid left bar + right inner bracket (matching Image 1!)
                canvas.fill(left, y0, left + px(4).max(one), y1, CYAN_BRIGHT);
                canvas.fill(left, y0, right, y0 + one, CYAN_BRIGHT);
                canvas.fill(left, y1.saturating_sub(one), right, y1, CYAN_BRIGHT);
                canvas.fill(right.saturating_sub(one), y0, right, y1, CYAN_MID);
                canvas.draw_brackets(
                    left + px(4),
                    y0 + px(4),
                    right.saturating_sub(px(4)),
                    y1.saturating_sub(px(4)),
                    px(12).max(6),
                    one,
                    CYAN_BRIGHT,
                    0b0010, // Inner top-right tactical bracket inside selected row
                );
            }
            Band::Rule => {
                if panel.sidebar.is_none() {
                    let line = px(y + rh / 2);
                    let l = px(look.margin);
                    let r = width.saturating_sub(l);
                    canvas.fill(l, line, r, line + one, RULE_LINE);
                }
            }
            Band::Bars(bars) => {
                let (left, right) = (content_x0_u, w - look.margin);
                let base = y + rh - 1;
                canvas.fill(px(left), px(base), px(right), y1, RULE_LINE);
                let shown = bars.len().min(((right - left) / 3) as usize);
                let mut x = right - shown as u32 * 3;
                for &(tall, tone_of) in &bars[bars.len() - shown..] {
                    let bar = (u32::from(tall) * (rh - 2) / 255).max(u32::from(tall > 0));
                    canvas.fill(px(x), px(base - bar), px(x + 2), px(base), tone(tone_of));
                    x += 3;
                }
                y += rh;
                continue;
            }
            Band::Meter { parts, mark, thick } => {
                let (left, right) = (px(content_x0_u), px(w - look.margin));
                let (top_px, bottom_px) = (px(y + 1), px(y + 1 + u32::from(*thick)).max(px(y + 1) + 1));
                canvas.fill(left, top_px, right, bottom_px, BG_RAIL_BTN);
                let along = |at: u64| left + (at * u64::from(right - left) / u64::from(u16::MAX)) as u32;
                let mut at = 0u64;
                for &(len, colour) in parts {
                    let next = (at + u64::from(len)).min(u64::from(u16::MAX));
                    canvas.fill(along(at), top_px, along(next), bottom_px, colour);
                    at = next;
                }
                if let Some(mark) = mark {
                    let x = along(u64::from(*mark)).min(right - one);
                    canvas.fill(x, y0, x + one, y1, WHITE_PURE);
                }
                y += rh;
                continue;
            }
            Band::Plain | Band::Head | Band::CardStart { .. } | Band::CardEnd | Band::TelemetryHero { .. } | Band::SegmentedBar { .. } | Band::CompilerBody { .. } => {}
        }

        let head = row.band == Band::Head;
        let is_title = row.band == Band::Title;
        let is_section = row.band == Band::Section;
        let first = y + rh.saturating_sub(GLYPH_H * if head { 2 } else { 1 }) / 2;
        let base_x_u = if is_title { look.margin } else { content_x0_u };
        let max_x_u = if is_title { w.saturating_sub(look.margin) } else { content_max_u };
        for (n, span) in row.spans.iter().enumerate() {
            let (big, at) = match (head, n) {
                (true, 0) => (2, first),
                (true, _) => (1, first + 14),
                (false, _) => (1, first),
            };
            texts.push(TextCmd {
                x_u: base_x_u + u32::from(span.column) * CELL_W,
                y_u: at,
                max_x_u,
                big,
                bold: (is_title && n == 0) || (is_section && n == 0) || (head && n == 0),
                sans: false,
                text: span.text.clone(),
                colour: tone(span.tone),
            });
        }
        y += rh;
    }

    // Outer tactical cyan border (clean thin cyan frame matching Image 1)
    if look.border {
        canvas.fill(0, 0, width, rim, CYAN_MID);
        canvas.fill(0, height.saturating_sub(rim), width, height, CYAN_MID);
        canvas.fill(0, 0, rim, height, CYAN_MID);
        canvas.fill(width.saturating_sub(rim), 0, width, height, CYAN_MID);
        // Subtle glowing cyan outer accent at the top bar corners
        canvas.draw_brackets(0, 0, width, height, px(18).max(8), rim, CYAN_BRIGHT, 0b0011);
    }

    draw_texts(&mut canvas, &look, &texts);
    Picture { width, height, pixels: canvas.pixels, opaque: canvas.opaque }
}

/// How a back buffer's texel is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Texel {
    Rgba8,
    Bgra8,
    Rgb10a2,
    /// Four half floats; the colours are made linear.
    Rgba16f,
}

impl Texel {
    pub(crate) fn bytes(self) -> usize {
        if self == Texel::Rgba16f { 8 } else { 4 }
    }
}

/// An f32 in [0, 1] as an IEEE half (normal values and zero only).
fn half(v: f32) -> u16 {
    if v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    if exp <= 0 {
        return 0;
    }
    ((exp as u16) << 10) | ((bits >> 13) & 0x3FF) as u16
}

/// Writes `picture` into `to`, rows `pitch` bytes apart, as `texel`s.
///
/// # Safety
/// `to` must be writable for `pitch * picture.height` bytes, and `pitch`
/// at least `picture.width * texel.bytes()`.
pub(crate) unsafe fn encode(picture: &Picture, texel: Texel, to: *mut u8, pitch: usize) {
    let linear = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    for y in 0..picture.height as usize {
        let row = &picture.pixels[y * picture.width as usize..(y + 1) * picture.width as usize];
        // SAFETY: inside the caller's rows.
        let out = unsafe { to.add(y * pitch) };
        for (x, &[r, g, b]) in row.iter().enumerate() {
            // SAFETY: as above; `x` is below the width.
            unsafe {
                match texel {
                    Texel::Rgba8 => out.add(4 * x).cast::<[u8; 4]>().write_unaligned([r, g, b, 255]),
                    Texel::Bgra8 => out.add(4 * x).cast::<[u8; 4]>().write_unaligned([b, g, r, 255]),
                    Texel::Rgb10a2 => {
                        let ten = |v: u8| u32::from(v) * 1023 / 255;
                        let v = ten(r) | ten(g) << 10 | ten(b) << 20 | 3 << 30;
                        out.add(4 * x).cast::<u32>().write_unaligned(v);
                    }
                    Texel::Rgba16f => {
                        let v = [half(linear(r)), half(linear(g)), half(linear(b)), half(1.0)];
                        out.add(8 * x).cast::<[u16; 4]>().write_unaligned(v);
                    }
                }
            }
        }
    }
}

const CORNER_INSET: u32 = 18;

struct Prepared {
    number: u64,
    output: (u32, u32, i32),
    width: u32,
    height: u32,
    pitch: u32,
    inset: u32,
    bytes: Vec<u8>,
    rects: Vec<[u32; 4]>,
}

static PREPARED: [Mutex<Option<Prepared>>; 3] = [const { Mutex::new(None) }; 3];
static TARGET_OUTPUT: Mutex<Option<(u32, u32, i32, Texel)>> = Mutex::new(None);
static WORKER_DIRTY: Mutex<[bool; 3]> = Mutex::new([false; 3]);
static WORKER_WAKE: Condvar = Condvar::new();

fn corner_scale(back_height: u32) -> f32 {
    const AT_96_DPI: f32 = 0.75;
    let (dpi, client_height) = crate::host::shown_dpi().unwrap_or((96, back_height));
    let stretch = if client_height > 0 { back_height as f32 / client_height as f32 } else { 1.0 };
    ((dpi as f32 / 96.0 * AT_96_DPI * stretch * 8.0).round() / 8.0).clamp(0.5, 4.0)
}

fn look_for(place: Place, panel: &Panel, width: u32, height: u32) -> Option<Look> {
    match place {
        Place::Middle => {
            let s = scale(panel, width, height);
            (s > 0).then(|| Look::menu(s))
        }
        Place::Corner | Place::Top => {
            let look = Look::corner(corner_scale(height));
            let (w, h) = size(panel, &look);
            (look.px(w + 2 * CORNER_INSET) <= width && look.px(h + 2 * CORNER_INSET) <= height).then_some(look)
        }
    }
}

fn prepare_one(
    place: Place,
    number: u64,
    panel: &Panel,
    output: (u32, u32, i32),
    texel: Texel,
) -> Option<Prepared> {
    const PITCH_ALIGN: u64 = 256;
    let (width, height, _) = output;
    let look = look_for(place, panel, width, height)?;
    let picture = raster(panel, look);
    let pitch = (u64::from(picture.width) * texel.bytes() as u64).next_multiple_of(PITCH_ALIGN);
    let total = usize::try_from(pitch).ok()?.checked_mul(picture.height as usize)?;
    let mut bytes = vec![0u8; total];
    // SAFETY: `bytes` has `pitch * picture.height` writable bytes and `pitch >= width * texel.bytes()`.
    unsafe { encode(&picture, texel, bytes.as_mut_ptr(), pitch as usize) };
    let rects = opaque_rects(&picture);
    let inset = if place == Place::Middle { 0 } else { look.px(CORNER_INSET) };
    Some(Prepared {
        number,
        output,
        width: picture.width,
        height: picture.height,
        pitch: pitch as u32,
        inset,
        bytes,
        rects,
    })
}

fn wake_raster(place: Place) {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let _ = std::thread::Builder::new().name("jaxe-overlay-raster".into()).spawn(raster_worker);
    });
    let mut dirty = WORKER_DIRTY.lock().unwrap_or_else(|e| e.into_inner());
    dirty[place as usize] = true;
    drop(dirty);
    WORKER_WAKE.notify_one();
}

fn sync_output(width: u32, height: u32, format_raw: i32, texel: Texel) {
    let next = (width, height, format_raw, texel);
    let mut target = TARGET_OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
    if *target == Some(next) {
        return;
    }
    *target = Some(next);
    drop(target);
    let mut dirty = WORKER_DIRTY.lock().unwrap_or_else(|e| e.into_inner());
    let mut any = false;
    for place in PLACES {
        if SLOTS[place as usize].shown.load(Ordering::Acquire) {
            dirty[place as usize] = true;
            any = true;
        }
    }
    drop(dirty);
    if any {
        WORKER_WAKE.notify_one();
    }
}

pub(crate) fn output_size() -> Option<(u32, u32)> {
    TARGET_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).map(|(w, h, _, _)| (w, h))
}

fn raster_worker() {
    loop {
        let dirty = {
            let mut d = WORKER_DIRTY.lock().unwrap_or_else(|e| e.into_inner());
            while *d == [false; 3] {
                d = WORKER_WAKE.wait(d).unwrap_or_else(|e| e.into_inner());
            }
            let cur = *d;
            *d = [false; 3];
            cur
        };
        let Some((width, height, format_raw, texel)) = *TARGET_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) else {
            continue;
        };
        let output = (width, height, format_raw);
        for (idx, &place) in PLACES.iter().enumerate() {
            if !dirty[idx] || !SLOTS[idx].shown.load(Ordering::Acquire) {
                continue;
            }
            let latest = SLOTS[idx].panel.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let Some((number, panel)) = latest else {
                continue;
            };
            {
                let cur = PREPARED[idx].lock().unwrap_or_else(|e| e.into_inner());
                if cur.as_ref().is_some_and(|p| p.output == output && p.number >= number) {
                    continue;
                }
            }
            if let Some(prep) = prepare_one(place, number, &panel, output, texel) {
                let mut dst = PREPARED[idx].lock().unwrap_or_else(|e| e.into_inner());
                if dst.as_ref().is_none_or(|old| old.output != output || old.number < prep.number) {
                    *dst = Some(prep);
                }
            }
        }
    }
}

fn take_or_prepare(place: Place, drawn_number: u64, output: (u32, u32, i32), texel: Texel, allow_sync: bool) -> Option<Prepared> {
    {
        let mut slot = PREPARED[place as usize].lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = slot.as_ref() {
            if p.output != output {
                *slot = None;
            } else if p.number > drawn_number {
                return slot.take();
            }
        }
    }
    if !allow_sync {
        return None;
    }
    let (number, panel) = {
        let panel = SLOTS[place as usize].panel.lock().unwrap_or_else(|e| e.into_inner());
        let (number, panel) = panel.as_ref()?;
        if *number <= drawn_number {
            return None;
        }
        (*number, panel.clone())
    };
    prepare_one(place, number, &panel, output, texel)
}

pub(crate) use copy::record;

/// The copy of the drawn panel into the back buffer (D3D12).
mod copy {
    use std::sync::Mutex;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    use super::{PLACES, Place, Prepared, SLOTS, Texel, sync_output, take_or_prepare};

    const UPLOAD_RING: usize = 4;

    struct MappedPtr(*mut u8);
    // SAFETY: only touched under the per-place `DRAWN` mutex.
    unsafe impl Send for MappedPtr {}

    struct Drawn {
        output: (u32, u32, i32),
        host_ptr: usize,
        upload_ring: [Option<(ID3D12Resource, MappedPtr, u64)>; UPLOAD_RING],
        ring_next: usize,
        buffer: Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, Vec<[u32; 4]>)>,
        number: u64,
        inset: u32,
    }

    static DRAWN: [Mutex<Option<Drawn>>; 3] = [const { Mutex::new(None) }; 3];

    fn upload_prepared(host: &crate::host::Host, d: &mut Drawn, format: DXGI_FORMAT, prep: Prepared) -> Option<()> {
        let needed = prep.bytes.len() as u64;
        let slot_idx = d.ring_next;
        d.ring_next = (d.ring_next + 1) % UPLOAD_RING;
        let need_alloc = d.upload_ring[slot_idx].as_ref().is_none_or(|(_, _, cap)| *cap < needed);
        if need_alloc {
            let (resource, data) = host.upload_buffer(crate::hostmem::Pool::Upload, needed)?;
            d.upload_ring[slot_idx] = Some((resource, MappedPtr(data), needed));
        }
        let (resource, mapped, _) = d.upload_ring[slot_idx].as_ref()?;
        // SAFETY: `mapped.0` stays valid while `resource` lives in `upload_ring`, and `cap >= prep.bytes.len()`.
        unsafe { std::ptr::copy_nonoverlapping(prep.bytes.as_ptr(), mapped.0, prep.bytes.len()) };
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                Format: format,
                Width: prep.width,
                Height: prep.height,
                Depth: 1,
                RowPitch: prep.pitch,
            },
        };
        d.buffer = Some((resource.clone(), footprint, prep.rects));
        d.number = prep.number;
        d.inset = prep.inset;
        Some(())
    }

    fn texel(format: DXGI_FORMAT) -> Option<Texel> {
        Some(match format {
            DXGI_FORMAT_R8G8B8A8_UNORM => Texel::Rgba8,
            DXGI_FORMAT_B8G8R8A8_UNORM => Texel::Bgra8,
            DXGI_FORMAT_R10G10B10A2_UNORM => Texel::Rgb10a2,
            DXGI_FORMAT_R16G16B16A16_FLOAT => Texel::Rgba16f,
            _ => return None,
        })
    }

    pub(crate) fn record(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Option<Vec<ID3D12Resource>> {
        let texel = texel(format)?;
        sync_output(width, height, format.0, texel);
        let buffers: Vec<ID3D12Resource> = PLACES
            .iter()
            .filter(|&&place| SLOTS[place as usize].shown.load(std::sync::atomic::Ordering::Acquire))
            .filter_map(|&place| record_one(host, list, back, format, texel, width, height, place))
            .collect();
        (!buffers.is_empty()).then_some(buffers)
    }

    #[allow(clippy::too_many_arguments)]
    fn record_one(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        texel: Texel,
        width: u32,
        height: u32,
        place: Place,
    ) -> Option<ID3D12Resource> {
        let mut drawn = DRAWN[place as usize].lock().unwrap_or_else(|e| e.into_inner());
        let output = (width, height, format.0);
        let host_ptr = std::ptr::from_ref(host) as usize;
        if drawn.as_ref().is_some_and(|d| d.output != output || d.host_ptr != host_ptr) {
            *drawn = None;
        }
        let d = drawn.get_or_insert_with(|| Drawn {
            output,
            host_ptr,
            upload_ring: [None, None, None, None],
            ring_next: 0,
            buffer: None,
            number: 0,
            inset: 0,
        });
        if let Some(prep) = take_or_prepare(place, d.number, output, texel, d.buffer.is_none()) {
            upload_prepared(host, d, format, prep)?;
        }
        let (buffer, footprint, rects) = d.buffer.as_ref()?;
        let f = footprint.Footprint;
        let inset = d.inset;
        if f.Width + inset > width || f.Height + inset > height {
            return None;
        }
        let (x, y) = match place {
            Place::Middle => ((width - f.Width) / 2, (height - f.Height) / 2),
            Place::Corner => (inset, inset),
            Place::Top => (width.saturating_sub(f.Width + inset), inset),
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *footprint },
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(back) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        for &[rx0, ry0, rx1, ry1] in rects {
            let src_box = D3D12_BOX {
                left: rx0,
                top: ry0,
                front: 0,
                right: rx1,
                bottom: ry1,
                back: 1,
            };
            // SAFETY: an open list; back buffer is COPY_DEST; src_box is inside footprint and dest fits.
            unsafe { list.CopyTextureRegion(&to, x + rx0, y + ry0, 0, &from, Some(&src_box)) };
        }
        Some(buffer.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_bmp(pic: &Picture, bg: [u8; 3], path: &std::path::Path) {
        let row_stride = (pic.width * 3).next_multiple_of(4);
        let img_size = row_stride * pic.height;
        let file_size = 54 + img_size;
        let mut buf = Vec::with_capacity(file_size as usize);
        buf.extend_from_slice(b"BM");
        buf.extend_from_slice(&file_size.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&54u32.to_le_bytes());
        buf.extend_from_slice(&40u32.to_le_bytes());
        buf.extend_from_slice(&(pic.width as i32).to_le_bytes());
        buf.extend_from_slice(&(-(pic.height as i32)).to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&24u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&img_size.to_le_bytes());
        buf.extend_from_slice(&2835i32.to_le_bytes());
        buf.extend_from_slice(&2835i32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        for y in 0..pic.height as usize {
            for x in 0..pic.width as usize {
                let idx = y * pic.width as usize + x;
                let [r, g, b] = if pic.opaque[idx] { pic.pixels[idx] } else { bg };
                buf.extend_from_slice(&[b, g, r]);
            }
            let pad = row_stride as usize - pic.width as usize * 3;
            buf.extend(std::iter::repeat_n(0u8, pad));
        }
        std::fs::write(path, buf).expect("write bmp");
    }

    #[test]
    fn opaque_rects_coalesces_chamfered_cards() {
        let panel = Panel {
            columns: 40,
            sidebar: None,
            rows: vec![
                Row {
                    band: Band::CardStart {
                        prefix: "00 // ".into(),
                        title: "PIPELINE COMPILER".into(),
                        status_dot: None,
                        gap: false,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::CompilerBody {
                        label: "Compiling pipelines".into(),
                        count: "4048 / 112744".into(),
                        frac: 2621,
                        pct: "~4%".into(),
                        subtitle: "You can continue once the pipelines are compiled.".into(),
                    },
                    spans: Vec::new(),
                },
                Row { band: Band::CardEnd, spans: Vec::new() },
            ],
        };
        let pic = raster(&panel, Look::corner(1.0));
        let rects = opaque_rects(&pic);
        // Chamfered corners must remain transparent!
        assert!(!pic.opaque[0], "top-left pixel outside 45-degree chamfer must be transparent");
        assert!(!pic.opaque[(pic.width - 1) as usize], "top-right pixel outside chamfer must be transparent");
        assert!(rects.len() < 40, "merged rects should stay compact, got {}", rects.len());
    }

    #[test]
    #[ignore = "writes visual preview BMPs to FOOLERY_PREVIEW_DIR for inspection"]
    fn dump_visual_previews() {
        let dir = std::path::PathBuf::from(
            std::env::var("FOOLERY_PREVIEW_DIR").unwrap_or_else(|_| ".".to_owned()),
        );
        std::fs::create_dir_all(&dir).unwrap();

        // 1) F3 Hub Preview (Image 1)
        let hub = Panel {
            columns: 69,
            sidebar: Some(Sidebar {
                width_cols: 22,
                active: 0,
                items: vec![
                    "01 // CHEAT MENU".into(),
                    "02 // DISPLAY & TEX".into(),
                    "03 // PERF & RAM".into(),
                    "04 // KEYBINDS".into(),
                ],
                footer: vec![
                    ("CHEAT ENGINE".into(), Tone::Dim),
                    ("KEROSENE [ONLINE]".into(), Tone::Now),
                    ("ACTIVE ENGINE".into(), Tone::Dim),
                    ("Thanos Larp.exe".into(), Tone::Now),
                ],
            }),
            rows: vec![
                Row {
                    band: Band::Title,
                    spans: vec![
                        Span { column: 2, text: "THANOS LARP".into(), tone: Tone::Heading },
                        Span { column: 17, text: "[TACTICAL RUNTIME // IN-GAME HUB]".into(), tone: Tone::Text },
                        Span { column: 74, text: "F3 HUB | F5 CHEAT".into(), tone: Tone::Dim },
                    ],
                },
                Row {
                    band: Band::Section,
                    spans: vec![
                        Span { column: 0, text: "01 // CHEAT MENU".into(), tone: Tone::Heading },
                        Span { column: 65, text: "1/6".into(), tone: Tone::Dim },
                    ],
                },
                Row { band: Band::Rule, spans: Vec::new() },
                Row {
                    band: Band::Selected,
                    spans: vec![
                        Span { column: 2, text: "> Open Cheat Menu".into(), tone: Tone::Heading },
                        Span { column: 33, text: "Launch (F5)".into(), tone: Tone::Value },
                        Span { column: 57, text: "action".into(), tone: Tone::Now },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 2, text: "  Cheat Engine Status".into(), tone: Tone::Text },
                        Span { column: 33, text: "ONLINE".into(), tone: Tone::Value },
                        Span { column: 57, text: "status".into(), tone: Tone::Now },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 2, text: "  Visual Design".into(), tone: Tone::Text },
                        Span { column: 33, text: "Thanos Larp Cyan".into(), tone: Tone::Value },
                        Span { column: 57, text: "theme".into(), tone: Tone::Dim },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 2, text: "  Performance Panel (F9)".into(), tone: Tone::Text },
                        Span { column: 33, text: "Toggle".into(), tone: Tone::Value },
                        Span { column: 57, text: "now".into(), tone: Tone::Now },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 2, text: "  First-Person View (F7)".into(), tone: Tone::Text },
                        Span { column: 33, text: "off".into(), tone: Tone::Value },
                        Span { column: 57, text: "now".into(), tone: Tone::Now },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 2, text: "  Quit to Desktop".into(), tone: Tone::Text },
                        Span { column: 33, text: "Exit Game".into(), tone: Tone::Value },
                        Span { column: 57, text: "action".into(), tone: Tone::Now },
                    ],
                },
                Row { band: Band::Plain, spans: Vec::new() },
                Row { band: Band::Plain, spans: Vec::new() },
                Row { band: Band::Plain, spans: Vec::new() },
                Row { band: Band::Plain, spans: Vec::new() },
                Row { band: Band::Plain, spans: Vec::new() },
                Row { band: Band::Plain, spans: Vec::new() },
                Row { band: Band::Rule, spans: Vec::new() },
                Row {
                    band: Band::Plain,
                    spans: vec![Span { column: 1, text: "Opens the Thanos Larp Cheat Menu directly in-game. Press F5 anytime".into(), tone: Tone::Text }],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![Span { column: 1, text: "to jump straight to it.".into(), tone: Tone::Text }],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![Span { column: 1, text: "Press Enter on Open Cheat Menu or press F5 to open the cheat menu.".into(), tone: Tone::Now }],
                },
                Row { band: Band::Plain, spans: Vec::new() },
                Row {
                    band: Band::Plain,
                    spans: vec![Span { column: 1, text: "F3 / F10 Hub  |  F5 Direct Cheat Menu  |  F9 Perf Overlay".into(), tone: Tone::Later }],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![Span { column: 1, text: "Up/Down move  Left/Right module  Enter select  Esc close  F3 hide".into(), tone: Tone::Dim }],
                },
            ],
        };
        write_bmp(&raster(&hub, Look::menu(1)), [4, 9, 16], &dir.join("preview_hub.bmp"));

        // 2) Pipeline Compiler Preview (Image 2 right)
        let compiler = Panel {
            columns: 50,
            sidebar: None,
            rows: vec![
                Row {
                    band: Band::CardStart {
                        prefix: "00 // ".into(),
                        title: "PIPELINE COMPILER".into(),
                        status_dot: None,
                        gap: false,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::CompilerBody {
                        label: "Compiling pipelines".into(),
                        count: "4048 / 112744".into(),
                        frac: 2621,
                        pct: "~4%".into(),
                        subtitle: "You can continue once the pipelines are compiled.".into(),
                    },
                    spans: Vec::new(),
                },
                Row { band: Band::CardEnd, spans: Vec::new() },
            ],
        };
        write_bmp(&raster(&compiler, Look::corner(1.0)), [4, 9, 16], &dir.join("preview_compiler.bmp"));

        // 3) F9 4-Card Telemetry HUD Preview (Image 2 left)
        let bars: Vec<(u8, Tone)> = (0..120)
            .map(|i| {
                let h = match i % 17 {
                    0 => 220,
                    5 => 165,
                    11 => 140,
                    _ => 75 + ((i * 29) % 55) as u8,
                };
                (h, Tone::Rgb([44, 232, 255]))
            })
            .collect();
        let perf = Panel {
            columns: 40,
            sidebar: None,
            rows: vec![
                Row {
                    band: Band::CardStart {
                        prefix: "01 // ".into(),
                        title: "TRIGGER CORE".into(),
                        status_dot: Some(GREEN_TRION),
                        gap: false,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "AMD Ryzen 7 5700X".into(), tone: Tone::Text },
                        Span { column: 22, text: "3.6 GB".into(), tone: Tone::Rgb(CYAN_BRIGHT) },
                        Span { column: 33, text: "16.7 MS".into(), tone: Tone::Rgb(CYAN_BRIGHT) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "16 GB RAM".into(), tone: Tone::Text },
                        Span { column: 25, text: "98%".into(), tone: Tone::Rgb(AMBER_WARN) },
                        Span { column: 33, text: "15.5 GB".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "Radeon RX 9060 XT".into(), tone: Tone::Text },
                        Span { column: 26, text: "6%".into(), tone: Tone::Rgb(CYAN_BRIGHT) },
                        Span { column: 34, text: "1.3 GB".into(), tone: Tone::Rgb(CYAN_BRIGHT) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "SESSION".into(), tone: Tone::Dim },
                        Span { column: 33, text: "0:00:23".into(), tone: Tone::Text },
                    ],
                },
                Row { band: Band::CardEnd, spans: Vec::new() },
                Row {
                    band: Band::CardStart {
                        prefix: "02 // ".into(),
                        title: "FRAME TELEMETRY".into(),
                        status_dot: None,
                        gap: true,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::TelemetryHero {
                        fps: "60".into(),
                        fg: None,
                        ms: "16.7 MS".into(),
                        bars,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "1% low".into(), tone: Tone::Text },
                        Span { column: 23, text: "2 fps".into(), tone: Tone::Dim },
                        Span { column: 34, text: "504 ms".into(), tone: Tone::Rgb(MAGENTA_FPS) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "0.1% low".into(), tone: Tone::Text },
                        Span { column: 23, text: "1 fps".into(), tone: Tone::Dim },
                        Span { column: 33, text: "1019 ms".into(), tone: Tone::Rgb(MAGENTA_FPS) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "longest".into(), tone: Tone::Text },
                        Span { column: 23, text: "1 fps".into(), tone: Tone::Dim },
                        Span { column: 33, text: "1019 ms".into(), tone: Tone::Rgb(AMBER_WARN) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "GPU".into(), tone: Tone::Text },
                        Span { column: 26, text: "6%".into(), tone: Tone::Text },
                        Span { column: 30, text: "0 MB/frame".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "RAM".into(), tone: Tone::Text },
                        Span { column: 34, text: "3.6 GB".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "VRAM".into(), tone: Tone::Text },
                        Span { column: 20, text: "1.3 / 14.1 / 15.1 GB".into(), tone: Tone::Text },
                    ],
                },
                Row { band: Band::CardEnd, spans: Vec::new() },
                Row {
                    band: Band::CardStart {
                        prefix: "03 // ".into(),
                        title: "MEMORY ALLOCATION".into(),
                        status_dot: None,
                        gap: true,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::SegmentedBar {
                        parts: vec![
                            (29000, [34, 212, 246]),
                            (11000, [255, 146, 72]),
                            (9500, [236, 206, 76]),
                            (8000, [86, 156, 255]),
                            (5500, [112, 132, 162]),
                        ],
                        mark: None,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "named by no pool".into(), tone: Tone::Text },
                        Span { column: 34, text: "581 MB".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "heaps' free space".into(), tone: Tone::Text },
                        Span { column: 34, text: "244 MB".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "texture objects".into(), tone: Tone::Text },
                        Span { column: 34, text: "196 MB".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "fed graphics heap".into(), tone: Tone::Text },
                        Span { column: 34, text: "174 MB".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "streamed textures".into(), tone: Tone::Text },
                        Span { column: 35, text: "91 MB".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "the smaller ones".into(), tone: Tone::Text },
                        Span { column: 35, text: "16 MB".into(), tone: Tone::Text },
                    ],
                },
                Row { band: Band::CardEnd, spans: Vec::new() },
                Row {
                    band: Band::CardStart {
                        prefix: "04 // ".into(),
                        title: "PIPELINE & UPSCALE".into(),
                        status_dot: None,
                        gap: true,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "RT".into(), tone: Tone::Text },
                        Span { column: 36, text: "IDLE".into(), tone: Tone::Dim },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "UPSCALER".into(), tone: Tone::Text },
                        Span { column: 27, text: "FSR 3.1 (3.1)".into(), tone: Tone::Rgb(CYAN_BRIGHT) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "FRAME GEN".into(), tone: Tone::Text },
                        Span { column: 37, text: "OFF".into(), tone: Tone::Rgb(MAGENTA_FPS) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "ANTI-LAG 2".into(), tone: Tone::Text },
                        Span { column: 34, text: "ON (0)".into(), tone: Tone::Rgb(GREEN_TRION) },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "pipelines".into(), tone: Tone::Text },
                        Span { column: 36, text: "2310".into(), tone: Tone::Text },
                    ],
                },
                Row {
                    band: Band::Plain,
                    spans: vec![
                        Span { column: 0, text: "compiling".into(), tone: Tone::Text },
                        Span { column: 19, text: "12 now, 108703 queued".into(), tone: Tone::Rgb(AMBER_WARN) },
                    ],
                },
                Row { band: Band::CardEnd, spans: Vec::new() },
            ],
        };
        write_bmp(&raster(&perf, Look::corner(1.0)), [4, 9, 16], &dir.join("preview_perf.bmp"));
    }

    #[test]
    fn prepare_one_matches_encode_and_opaque_rects() {
        let panel = Panel {
            columns: 36,
            sidebar: None,
            rows: vec![
                Row {
                    band: Band::CardStart {
                        prefix: "01 // ".into(),
                        title: "TEST".into(),
                        status_dot: Some(GREEN_TRION),
                        gap: false,
                    },
                    spans: Vec::new(),
                },
                Row {
                    band: Band::Plain,
                    spans: vec![Span { column: 0, text: "FPS".into(), tone: Tone::Text }],
                },
                Row { band: Band::CardEnd, spans: Vec::new() },
            ],
        };
        let prep = prepare_one(Place::Corner, 7, &panel, (1920, 1080, 28), Texel::Rgba8).unwrap();
        let look = look_for(Place::Corner, &panel, 1920, 1080).unwrap();
        let pic = raster(&panel, look);
        assert_eq!(prep.width, pic.width);
        assert_eq!(prep.height, pic.height);
        assert_eq!(prep.rects, opaque_rects(&pic));
        let mut expected = vec![0u8; prep.bytes.len()];
        unsafe { encode(&pic, Texel::Rgba8, expected.as_mut_ptr(), prep.pitch as usize) };
        assert_eq!(prep.bytes, expected);
    }
}
