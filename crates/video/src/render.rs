//! Frame rendering: the visualizer canvas — dimmed cover art (or a dark gradient), the spectrum
//! bars, an oscilloscope line and a progress line. Every frame is a pure function of
//! (frame index, analysis, options), so exports are deterministic and snapshot-testable.

use crate::analysis::{Analysis, SEGMENTS};
use tiny_skia::{
    Color, ColorU8, FillRule, GradientStop, LineCap, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect, SpreadMode, Stroke, Transform,
};

/// The dark theme's `viz` surface token (`ui/src/ui/theme.ts`); the video keeps the app's look.
const BG: [u8; 3] = [0x0f, 0x11, 0x15];
/// Response curve of the bars: expands quiet bands so the low end reads without clipping peaks.
const GAMMA: f32 = 0.7;

/// The looks the export dialog offers: each is one accent color, whose lighter companion
/// highlights. The names are the dialog's; the colors are the app theme's accents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Blue,
    Emerald,
    Amber,
    Mono,
}

impl Accent {
    /// `name` is one of `"blue" | "emerald" | "amber" | "mono"`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "blue" => Some(Self::Blue),
            "emerald" => Some(Self::Emerald),
            "amber" => Some(Self::Amber),
            "mono" => Some(Self::Mono),
            _ => None,
        }
    }

    /// `(base, highlight)` — the highlight is the same hue, lighter.
    pub fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Blue => ([0xc4, 0xa9, 0xee], [0xe2, 0xd3, 0xf8]),
            Self::Emerald => ([0xff, 0x3d, 0x9a], [0xff, 0x9a, 0xcb]),
            Self::Amber => ([0xe0, 0xa3, 0xda], [0xf1, 0xd2, 0xee]),
            Self::Mono => ([0xcf, 0xc4, 0xcc], [0xf5, 0xf0, 0xf3]),
        }
    }
}

/// Video geometry, the accent to draw with, plus the decoded cover art the renderer fits
/// behind the visuals.
pub struct VideoOptions {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub accent: Accent,
}

/// Decoded cover art pixels (RGBA8, row-major, `width * height * 4`).
#[derive(Clone, Debug)]
pub struct CoverArt {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Precomputes the layout once, then draws frames.
pub struct FrameRenderer {
    w: u32,
    h: u32,
    analysis: Analysis,
    cover: Option<Pixmap>,
    /// `(x, width)` per spectrum band.
    bars: Vec<(f32, f32)>,
    baseline: f32,
    max_bar: f32,
    scope_y: f32,
    scope_amp: f32,
    scope_span: (f32, f32),
    accent: [u8; 3],
    accent_hi: [u8; 3],
}

impl FrameRenderer {
    pub fn new(opts: &VideoOptions, analysis: Analysis, cover: Option<&CoverArt>) -> Self {
        let (w, h) = (opts.width as f32, opts.height as f32);
        let portrait = opts.height > opts.width;
        let (bar_from, bar_to) = if portrait { (0.10, 0.90) } else { (0.12, 0.88) };
        let span = w * (bar_to - bar_from);
        let bands = analysis.bands.max(1);
        let slot = span / bands as f32;
        let bars = (0..bands).map(|b| (w * bar_from + b as f32 * slot + slot * 0.18, slot * 0.64)).collect();
        let (baseline, max_bar, scope_y, scope_amp) =
            if portrait { (h * 0.58, h * 0.20, h * 0.72, h * 0.06) } else { (h * 0.62, h * 0.24, h * 0.78, h * 0.07) };
        let (accent, accent_hi) = opts.accent.colors();
        Self {
            w: opts.width,
            h: opts.height,
            cover: cover.map(|c| cover_fit(c, opts.width, opts.height)),
            analysis,
            bars,
            baseline,
            max_bar,
            scope_y,
            scope_amp,
            scope_span: (w * bar_from, w * bar_to),
            accent,
            accent_hi,
        }
    }

    pub fn frames(&self) -> usize {
        self.analysis.frames
    }

    pub fn fps(&self) -> u32 {
        self.analysis.fps
    }

    /// Draw video frame `frame` onto `pix` (its size must match the options this renderer was
    /// built with). Clamps the index so a tail race can't panic.
    pub fn draw(&self, frame: usize, pix: &mut Pixmap) {
        let frame = frame.min(self.analysis.frames - 1);
        self.background(pix);
        let bands = self.analysis.bands;
        for (band, &(x, bw)) in self.bars.iter().enumerate() {
            let v = self.analysis.spectrum[frame * bands + band];
            let bh = v.powf(GAMMA) * self.max_bar;
            if bh < 1.0 {
                continue;
            }
            let t = (x - self.scope_span.0) / (self.scope_span.1 - self.scope_span.0).max(1.0);
            let rect = Rect::from_xywh(x, self.baseline - bh, bw, bh).expect("bar rect");
            let path = PathBuilder::from_rect(rect);
            pix.fill_path(
                &path,
                &paint(lerp(&self.accent, &self.accent_hi, t.clamp(0.0, 1.0)), 0.92),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        self.scope(frame, pix);
        // progress: the audio is the timeline, so frame index is the song position
        let frac = (frame + 1) as f32 / self.analysis.frames as f32;
        let rect = Rect::from_xywh(0.0, self.h as f32 - 3.0, self.w as f32 * frac, 3.0).expect("progress rect");
        let path = PathBuilder::from_rect(rect);
        pix.fill_path(&path, &paint(self.accent_hi, 0.9), FillRule::Winding, Transform::identity(), None);
    }

    fn background(&self, pix: &mut Pixmap) {
        let (w, h) = (self.w as f32, self.h as f32);
        let rect = Rect::from_xywh(0.0, 0.0, w, h).expect("background rect");
        let path = PathBuilder::from_rect(rect);
        if let Some(cover) = &self.cover {
            pix.data_mut().copy_from_slice(cover.data());
            // dim the art so the visuals read on top of it
            pix.fill_path(&path, &paint(BG, 0.68), FillRule::Winding, Transform::identity(), None);
            return;
        }
        let mut p = paint(BG, 1.0);
        p.shader = LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, h),
            vec![stop(0.0, BG, 1.0), stop(1.0, darker(&BG, 0.45), 1.0)],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .expect("gradient");
        pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }

    /// The oscilloscope: a filled min/max ribbon (how DAWs draw waveforms, so real music reads
    /// as its envelope) with the segment midpoints stroked over it as the live line.
    fn scope(&self, frame: usize, pix: &mut Pixmap) {
        let (x0, x1) = self.scope_span;
        let step = (x1 - x0) / SEGMENTS as f32;
        let pairs = &self.analysis.scope[frame * SEGMENTS * 2..][..SEGMENTS * 2];
        let mut ribbon = PathBuilder::new();
        let mut line = PathBuilder::new();
        // screen Y grows downward, so a sample's height is `scope_y - sample * amp`: the
        // minimum lands at the bottom edge, the maximum at the top
        let at = |sample: f32| self.scope_y - sample * self.scope_amp;
        for seg in 0..SEGMENTS {
            let x = x0 + seg as f32 * step + step * 0.5;
            let top = at(pairs[seg * 2 + 1]);
            let mid = (at(pairs[seg * 2]) + top) * 0.5;
            if seg == 0 {
                ribbon.move_to(x, top);
                line.move_to(x, mid);
            } else {
                ribbon.line_to(x, top);
                line.line_to(x, mid);
            }
        }
        for seg in (0..SEGMENTS).rev() {
            let x = x0 + seg as f32 * step + step * 0.5;
            let top = at(pairs[seg * 2 + 1]);
            let bottom = at(pairs[seg * 2]).max(top + 0.75);
            ribbon.line_to(x, bottom);
        }
        ribbon.close();
        if let Some(path) = ribbon.finish() {
            pix.fill_path(&path, &paint(self.accent, 0.45), FillRule::Winding, Transform::identity(), None);
        }
        if let Some(path) = line.finish() {
            let stroke = Stroke { width: 1.6, line_cap: LineCap::Round, ..Stroke::default() };
            pix.stroke_path(&path, &paint(self.accent_hi, 0.9), &stroke, Transform::identity(), None);
        }
    }
}

fn paint(color: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(color[0], color[1], color[2], (alpha * 255.0) as u8);
    p.anti_alias = true;
    p
}

fn stop(position: f32, color: [u8; 3], alpha: f32) -> GradientStop {
    GradientStop::new(position, Color::from_rgba8(color[0], color[1], color[2], (alpha * 255.0) as u8))
}

fn darker(c: &[u8; 3], k: f32) -> [u8; 3] {
    [(c[0] as f32 * k) as u8, (c[1] as f32 * k) as u8, (c[2] as f32 * k) as u8]
}

fn lerp(a: &[u8; 3], b: &[u8; 3], t: f32) -> [u8; 3] {
    [
        (a[0] as f32 + (b[0] - a[0]) as f32 * t) as u8,
        (a[1] as f32 + (b[1] - a[1]) as f32 * t) as u8,
        (a[2] as f32 + (b[2] - a[2]) as f32 * t) as u8,
    ]
}

/// Scale `art` to cover the canvas (center crop), bilinear, over the background color.
fn cover_fit(art: &CoverArt, w: u32, h: u32) -> Pixmap {
    let mut pix = Pixmap::new(w, h).expect("canvas size");
    let (aw, ah) = (art.width.max(1) as f64, art.height.max(1) as f64);
    let scale = (f64::from(w) / aw).max(f64::from(h) / ah);
    let dx = (f64::from(w) - aw * scale) / 2.0;
    let dy = (f64::from(h) - ah * scale) / 2.0;
    let src = &art.rgba;
    let sw = art.width.max(1) as usize;
    let sh = art.height.max(1) as usize;
    for y in 0..h as usize {
        let sy = ((y as f64 - dy) / scale).clamp(0.0, (sh - 1) as f64);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = (sy - y0 as f64) as f32;
        for x in 0..w as usize {
            let sx = ((x as f64 - dx) / scale).clamp(0.0, (sw - 1) as f64);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = (sx - x0 as f64) as f32;
            let px = |xx: usize, yy: usize| {
                let o = (yy * sw + xx) * 4;
                [src[o] as f32, src[o + 1] as f32, src[o + 2] as f32, src[o + 3] as f32]
            };
            let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
            let mix = |i: usize| a[i] * (1.0 - fx) * (1.0 - fy) + b[i] * fx * (1.0 - fy) + c[i] * (1.0 - fx) * fy + d[i] * fx * fy;
            let (r, g, bl, al) = (mix(0), mix(1), mix(2), mix(3).min(255.0));
            let alpha = al / 255.0;
            let (r, g, bl) = (
                r * alpha + BG[0] as f32 * (1.0 - alpha),
                g * alpha + BG[1] as f32 * (1.0 - alpha),
                bl * alpha + BG[2] as f32 * (1.0 - alpha),
            );
            pix.pixels_mut()[y * w as usize + x] = ColorU8::from_rgba(r as u8, g as u8, bl as u8, 255).premultiply();
        }
    }
    pix
}
