//! Flange mode, and [`FlangeCore`]: the suite's one flanger engine (Vertex's flanger module,
//! Grove's slot, Contour's Liquid lane and Build's Motion flanger run this struct).
//!
//! **Styles**: *Classic* (the delay swept exponentially around CENTER, feedback ±95 % through a
//! soft clip); *Through-zero* (the dry is delayed by [`TZF_LAT_S`], the wet sweeps through that
//! point with inverted polarity, so the notches sweep down to a full null and back: the one
//! style with latency, reported); *Barberpole up / down* (four voices with staggered ramps,
//! each faded in and out with a sin² window, so the sweep keeps rising or falling and never
//! resets); *Multi-voice* (up to four voices spaced apart in delay). Key-tuned: the comb's
//! fundamental sits on the song's key or the played note. Diffusion puts two short all-passes
//! in the loop (long range + diffusion = metallic, reverb-like smears).
//!
//! The core is mono; a stereo flanger runs two, with the second's LFO offset (SPREAD).

use super::super::super::flush;
use super::super::kit::{choice, Smooth};
use super::params::{idx, FLANGE_STYLES, SLOTS};
use super::util::{ceiling, clip, window, Line};
use super::{key_freq, Ctl, Mod};

/// Through-zero's latency: the sweep's zero point (s).
pub const TZF_LAT_S: f32 = 0.005;
/// Longest delay a flanger reads (s).
pub const MAX_S: f32 = 0.065;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FlangeStyle {
    #[default]
    Classic,
    ThroughZero,
    BarberUp,
    BarberDown,
    Multi,
}

impl FlangeStyle {
    pub fn from_index(i: usize) -> Self {
        match i {
            1 => FlangeStyle::ThroughZero,
            2 => FlangeStyle::BarberUp,
            3 => FlangeStyle::BarberDown,
            4 => FlangeStyle::Multi,
            _ => FlangeStyle::Classic,
        }
    }
}

/// What a [`FlangeCore`] needs for one sample (all in seconds or 0..1; the caller smooths).
#[derive(Clone, Copy, Debug)]
pub struct FlangeIn {
    pub style: FlangeStyle,
    /// Sweep centre (s); for key-tuned flanging, 1 / the comb's fundamental.
    pub center_s: f32,
    /// 0..1 how far the sweep goes (Classic: ±2 octaves of delay at 1).
    pub depth: f32,
    /// -0.95..0.95
    pub fb: f32,
    /// 1..=4 (Multi-voice)
    pub voices: usize,
    /// 0..1 delay spacing between voices
    pub spacing: f32,
    /// Longest delay the sweep may reach (s), ≤ [`MAX_S`].
    pub range_s: f32,
    /// 0..1
    pub diffuse: f32,
}

impl Default for FlangeIn {
    fn default() -> Self {
        FlangeIn {
            style: FlangeStyle::Classic,
            center_s: 0.0025,
            depth: 0.7,
            fb: 0.5,
            voices: 2,
            spacing: 0.35,
            range_s: 0.01,
            diffuse: 0.0,
        }
    }
}

/// One channel of flanging (see the module docs).
#[derive(Clone, Debug, Default)]
pub struct FlangeCore {
    sr: f32,
    line: Line,
    fb_state: f32,
    ap: [Line; 2],
}

impl FlangeCore {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.line = Line::new((MAX_S * sr) as usize + 8);
        self.ap = [Line::new((0.004 * sr) as usize + 4), Line::new((0.004 * sr) as usize + 4)];
        self.reset();
    }

    /// Latency the style needs (samples): the through-zero point, else 0.
    pub fn latency(style: FlangeStyle, sr: f32) -> usize {
        if style == FlangeStyle::ThroughZero {
            (TZF_LAT_S * sr).round() as usize
        } else {
            0
        }
    }

    /// One sample: `sweep` -1..1 (the LFO or move source), `ramp` 0..1 (barberpole position).
    /// Returns the wet (Through-zero: inverted, to meet a dry delayed by [`Self::latency`]).
    #[inline]
    pub fn tick(&mut self, x: f32, sweep: f32, ramp: f64, p: &FlangeIn) -> f32 {
        if self.sr <= 0.0 {
            return 0.0;
        }
        let sr = self.sr;
        let max_d = (p.range_s.clamp(0.001, MAX_S) * sr).min(self.line.max_delay() - 4.0);
        let fb_in = p.fb.clamp(-0.95, 0.95) * clip(self.fb_state);
        let input = x + fb_in;
        let y = match p.style {
            FlangeStyle::Classic | FlangeStyle::Multi => {
                let c = p.center_s * sr;
                let d0 = (c * (2.0 * p.depth * sweep).exp2()).clamp(2.0, max_d);
                let n = if p.style == FlangeStyle::Multi { p.voices.clamp(1, 4) } else { 1 };
                let mut sum = 0.0;
                for k in 0..n {
                    let d = (d0 * (1.0 + p.spacing * 0.6 * k as f32)).clamp(2.0, max_d);
                    sum += self.line.read_cubic(d);
                }
                sum / n as f32
            }
            FlangeStyle::ThroughZero => {
                let z = (TZF_LAT_S * sr).round();
                let reach = (p.center_s * sr).min(z - 2.0);
                let d = (z + p.depth * reach * sweep).clamp(2.0, max_d.max(2.0 * z));
                -self.line.read_cubic(d)
            }
            FlangeStyle::BarberUp | FlangeStyle::BarberDown => {
                // four voices a quarter apart; each sweeps its delay across the range and is
                // windowed out before it wraps (sin² windows a quarter apart sum to 2)
                let lo = 2.0f32.max(0.15 * p.center_s * sr);
                let hi = (p.center_s * sr * (1.0 + 6.0 * p.depth.max(0.05))).clamp(lo + 2.0, max_d);
                let ratio = hi / lo;
                let mut sum = 0.0;
                for k in 0..4 {
                    let ph = (ramp + 0.25 * k as f64).fract() as f32;
                    // up: the delay shrinks, so the notches climb
                    let t = if p.style == FlangeStyle::BarberUp { 1.0 - ph } else { ph };
                    let d = lo * ratio.powf(t);
                    sum += self.line.read_cubic(d) * window(ph);
                }
                0.5 * sum
            }
        };
        // diffusion: two short all-passes in the loop
        let mut fbv = y;
        if p.diffuse > 0.0 {
            let g = 0.65 * p.diffuse;
            for (k, a) in self.ap.iter_mut().enumerate() {
                let d = [0.00137, 0.00291][k] * sr;
                let z = a.read_lin(d.min(a.max_delay() - 1.0));
                let w = flush(fbv + g * z);
                a.push(w);
                fbv = z - g * w;
            }
        }
        self.line.push(flush(input));
        self.fb_state = flush(if p.style == FlangeStyle::ThroughZero { -fbv } else { fbv });
        y
    }

    pub fn reset(&mut self) {
        self.line.clear();
        for a in &mut self.ap {
            a.clear();
        }
        self.fb_state = 0.0;
    }
}

/// Flange mode: two cores, the second's sweep offset by SPREAD.
#[derive(Clone, Debug, Default)]
pub struct Flange {
    sr: f32,
    core: [FlangeCore; 2],
    p: FlangeIn,
    center: Smooth,
    depth: Smooth,
    fb: Smooth,
    range: Smooth,
    spacing: Smooth,
    diffuse: Smooth,
    key: usize,
    octave: f32,
}

impl Flange {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        for c in &mut self.core {
            c.prepare(sr);
        }
        for s in [&mut self.center, &mut self.depth, &mut self.fb, &mut self.range, &mut self.spacing, &mut self.diffuse] {
            *s = Smooth::new(20.0, sr);
        }
        self.reset();
    }

    pub fn style(&self) -> FlangeStyle {
        self.p.style
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        if cx.discrete_ok {
            self.p.style = FlangeStyle::from_index(choice(v[idx::FL_STYLE], FLANGE_STYLES.len()));
            self.p.voices = v[idx::FL_VOICES].round().clamp(1.0, 4.0) as usize;
            self.key = choice(v[idx::FL_KEY], 3);
        }
        self.octave = v[idx::FL_OCTAVE].round();
        let centre_s = match key_freq(self.key, cx) {
            Some(f) => 1.0 / (f * self.octave.exp2()).clamp(30.0, 8000.0),
            None => v[idx::FL_CENTER] * 0.001,
        };
        self.center.set(centre_s);
        self.depth.set(v[idx::FL_DEPTH] * 0.01);
        self.fb.set((v[idx::FL_FB] * 0.01).clamp(-0.95, 0.95));
        self.range.set((v[idx::FL_RANGE] * 0.001).max(centre_s * 1.2).min(MAX_S));
        self.spacing.set(v[idx::FL_SPACING] * 0.01);
        self.diffuse.set(v[idx::FL_DIFFUSE] * 0.01);
        if cx.snap {
            for s in [&mut self.center, &mut self.depth, &mut self.fb, &mut self.range, &mut self.spacing, &mut self.diffuse] {
                s.snap(s.target());
            }
        }
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32, m: &Mod) -> (f32, f32) {
        self.p.center_s = self.center.next();
        self.p.depth = self.depth.next();
        self.p.fb = self.fb.next();
        self.p.range_s = self.range.next();
        self.p.spacing = self.spacing.next();
        self.p.diffuse = self.diffuse.next();
        let p = self.p;
        let a = self.core[0].tick(xl, m.val_l, m.pos_l, &p);
        let b = self.core[1].tick(xr, m.val_r, m.pos_r, &p);
        (ceiling(a), ceiling(b))
    }

    pub fn latency(&self) -> usize {
        FlangeCore::latency(self.p.style, self.sr)
    }

    pub fn reset(&mut self) {
        for c in &mut self.core {
            c.reset();
        }
    }

    pub fn tail_s(&self) -> f32 {
        let fb = self.fb.target().abs().max(self.fb.value().abs()).clamp(1e-3, 0.95);
        let repeats = (140.0 / (-20.0 * fb.log10())).max(1.0);
        self.range.target().max(self.range.value()).max(0.005) * repeats + 0.05
    }
}
