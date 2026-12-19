//! Chorus mode: Chorus, Ensemble, Vibrato, Doubler, Dimension and Multi (up to 8 voices).
//!
//! Voices are Hermite reads of a delay line swept by the LFO. **Depth is a pitch amount, not a
//! time amount**: the swing is worked out from the rate so the peak pitch deviation stays at
//! the depth's cents (Chorus up to ±18 cents, Ensemble ±12, Multi ±15, Vibrato ±60), so a fast
//! rate never turns a lush chord seasick. Ensemble adds a fast shallow second LFO (string-machine
//! shimmer). **Doubler** runs two micro-pitch copies (the shared splice shifter, ±detune cents)
//! delayed and panned apart, with three characters and a Focus band (only that band is doubled);
//! its DELAY is the copies' total delay, the shifter's own look-back included, so it adds no
//! latency. **Dimension** is two triangle-swept voices in opposite phase put into the side only
//! (four combinable settings): wide and exactly mono-safe. Tone darkens the copies (BBD-style),
//! Width scales their side, feedback (±90 %) passes a soft clip.

use super::super::super::shared::pitch::PitchShifter;
use super::super::super::shared::svf::Svf;
use super::super::super::{flush, Biquad, FilterType};
use super::super::kit::{choice, Smooth};
use super::params::{idx, CHORUS_STYLES, SLOTS};
use super::util::{clip, Coefs, Line};
use super::{Ctl, Mod};

const MAX_MS: f32 = 80.0;
pub const STYLE_CHORUS: usize = 0;
pub const STYLE_ENSEMBLE: usize = 1;
pub const STYLE_VIBRATO: usize = 2;
pub const STYLE_DOUBLER: usize = 3;
pub const STYLE_DIMENSION: usize = 4;
pub const STYLE_MULTI: usize = 5;

/// Dimension's four settings: LFO rate (Hz) and swing (ms). Pressed together they combine.
const DIM: [(f32, f32); 4] = [(0.25, 0.18), (0.25, 0.32), (0.25, 0.5), (0.5, 0.62)];

#[derive(Clone, Debug, Default)]
pub struct Chorus {
    sr: f32,
    lines: [Line; 2],
    /// doubler copies' extra delay
    dly: [Line; 2],
    shift: [PitchShifter; 2],
    focus_hp: [Biquad; 2],
    focus_lp: [Biquad; 2],
    tone: [Svf; 2],
    tone_c: Coefs,
    fb_state: [f32; 2],
    shimmer: f64,
    style: usize,
    voices: usize,
    character: usize,
    dim_rate: f32,
    dim_swing: f32,
    dim_phase: f64,
    depth: Smooth,
    delay: Smooth,
    fb: Smooth,
    width: Smooth,
    spread: Smooth,
    detune: Smooth,
    tone_hz: Smooth,
    rate: Smooth,
    focus: (f32, f32),
}

impl Chorus {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        let n = (MAX_MS * 0.001 * sr) as usize + 8;
        self.lines = [Line::new(n), Line::new(n)];
        self.dly = [Line::new(n), Line::new(n)];
        for s in &mut self.shift {
            s.prepare(sr);
        }
        for s in [&mut self.depth, &mut self.delay, &mut self.fb, &mut self.width, &mut self.spread, &mut self.detune] {
            *s = Smooth::new(20.0, sr);
        }
        self.tone_hz = Smooth::new(20.0, sr);
        self.rate = Smooth::new(50.0, sr);
        self.focus = (0.0, 0.0);
        self.reset();
    }

    pub fn style(&self) -> usize {
        self.style
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        let sr = self.sr;
        if cx.discrete_ok {
            self.style = choice(v[idx::CH_STYLE], CHORUS_STYLES.len());
            self.character = choice(v[idx::CH_CHAR], 3);
            let mut n = v[idx::CH_VOICES].round().clamp(1.0, 8.0) as usize;
            if cx.eco {
                n = n.min(4);
            }
            self.voices = match self.style {
                STYLE_ENSEMBLE => n.max(3),
                STYLE_VIBRATO => 1,
                _ => n,
            };
        }
        let (mut rate, mut swing) = (0.0f32, 0.0f32);
        for k in 0..4 {
            if v[idx::CH_DIM1 + k] >= 0.5 {
                rate = rate.max(DIM[k].0);
                swing += DIM[k].1 * DIM[k].1;
            }
        }
        self.dim_rate = rate;
        self.dim_swing = swing.sqrt().min(0.9);
        self.depth.set(v[idx::CH_DEPTH] * 0.01);
        self.delay.set(v[idx::CH_DELAY]);
        self.fb.set((v[idx::CH_FB] * 0.01).clamp(-0.9, 0.9));
        self.width.set(v[idx::CH_WIDTH] * 0.01);
        self.spread.set(v[idx::CH_SPREAD] * 0.01);
        self.detune.set(v[idx::CH_DETUNE]);
        self.tone_hz.set(v[idx::CH_TONE].min(0.45 * sr));
        self.rate.set(cx.rate_hz.max(0.02));
        if cx.snap {
            for s in [
                &mut self.depth,
                &mut self.delay,
                &mut self.fb,
                &mut self.width,
                &mut self.spread,
                &mut self.detune,
                &mut self.tone_hz,
                &mut self.rate,
            ] {
                s.snap(s.target());
            }
        }
        self.tone_c = Coefs::new(self.tone_hz.value().max(500.0), 0.6, sr);
        let focus = (v[idx::CH_FOCUS_LO], v[idx::CH_FOCUS_HI]);
        if focus != self.focus {
            self.focus = focus;
            for f in &mut self.focus_hp {
                if focus.0 <= 20.5 {
                    f.bypass();
                } else {
                    f.set(FilterType::Highpass, sr, focus.0, 0.707, 0.0);
                }
            }
            for f in &mut self.focus_lp {
                if focus.1 >= 19_500.0 || focus.1 >= 0.45 * sr {
                    f.bypass();
                } else {
                    f.set(FilterType::Lowpass, sr, focus.1, 0.707, 0.0);
                }
            }
        }
    }

    /// One frame: returns the wet copies (Dimension: the dry plus its side-only voices).
    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32, m: &Mod) -> (f32, f32) {
        let sr = self.sr;
        let ms = sr * 0.001;
        let depth = self.depth.next();
        let base = self.delay.next();
        let fb = self.fb.next();
        let width = self.width.next();
        let spread = self.spread.next();
        let detune = self.detune.next();
        self.tone_hz.next();
        let rate = self.rate.next();
        let max_d = self.lines[0].max_delay() - 4.0;
        let tau = std::f32::consts::TAU;
        let (wl, wr) = match self.style {
            STYLE_DOUBLER => {
                let fl = self.focus_lp[0].tick(self.focus_hp[0].tick(xl));
                let fr = self.focus_lp[1].tick(self.focus_hp[1].tick(xr));
                let up = 2f32.powf(detune / 1200.0);
                let a = self.shift[0].tick([fl, fr], up);
                let b = self.shift[1].tick([fl, fr], 1.0 / up);
                let look = self.shift[0].delay_samples();
                let (scale, pan) = match self.character {
                    0 => (0.6, 0.55),
                    1 => (1.0, 1.0),
                    _ => (0.85, 0.8),
                };
                let da = (base * scale * ms - look).max(1.0);
                let db = (base * scale * 1.27 * ms - look).max(1.0);
                let ya = self.dly[0].read_lin(da);
                let yb = self.dly[1].read_lin(db);
                self.dly[0].push(0.5 * (a[0] + a[1]));
                self.dly[1].push(0.5 * (b[0] + b[1]));
                // copy A to the left, copy B to the right, `pan` apart
                let (gal, gar) = pan_gains(-pan);
                let (gbl, gbr) = pan_gains(pan);
                let mut l = ya * gal + yb * gbl;
                let mut r = ya * gar + yb * gbr;
                if self.character == 2 {
                    // Thick: a third, slowly chorused copy in the middle
                    let d = (base * 1.6 * ms + 3.0 * ms * (1.0 + (tau * m.pos_l as f32).sin()) * 0.5).clamp(2.0, max_d);
                    let c = 0.5 * (self.lines[0].read_cubic(d) + self.lines[1].read_cubic(d));
                    l += 0.6 * c;
                    r += 0.6 * c;
                }
                self.lines[0].push(fl);
                self.lines[1].push(fr);
                (0.75 * l, 0.75 * r)
            }
            STYLE_DIMENSION => {
                let mid = 0.5 * (xl + xr);
                self.dim_phase = (self.dim_phase + self.dim_rate as f64 / sr as f64).fract();
                let tri = |p: f64| {
                    let p = p.fract() as f32;
                    if p < 0.5 {
                        4.0 * p - 1.0
                    } else {
                        3.0 - 4.0 * p
                    }
                };
                let sw = self.dim_swing * ms;
                let da = (3.4 * ms + sw * tri(self.dim_phase)).clamp(2.0, max_d);
                let db = (4.6 * ms + sw * tri(self.dim_phase + 0.5)).clamp(2.0, max_d);
                let a = self.lines[0].read_cubic(da);
                let b = self.lines[0].read_cubic(db);
                self.lines[0].push(mid);
                self.lines[1].push(mid);
                let (s, _, _) = self.tone[0].tick(&self.tone_c.0, a - b);
                let s = 0.6 * s * width;
                return (xl + s, xr - s);
            }
            _ => {
                let n = self.voices.max(1);
                let cents = match self.style {
                    STYLE_ENSEMBLE => 2.0 + 10.0 * depth,
                    STYLE_VIBRATO => 60.0 * depth,
                    STYLE_MULTI => 3.0 + 12.0 * depth,
                    _ => 3.0 + 15.0 * depth,
                };
                let vib = self.style == STYLE_VIBRATO;
                // peak pitch deviation = 2π·f·A: the swing (s) that gives `cents` at this rate
                let mut swing = (2f32.powf(cents / 1200.0) - 1.0) / (tau * rate);
                let centre_ms = if vib { swing * 1000.0 + 1.5 } else { base };
                swing = swing.min(0.9 * centre_ms * 0.001).min(0.015);
                if !vib && depth <= 0.0 {
                    swing = 0.0;
                }
                let sh = if self.style == STYLE_ENSEMBLE {
                    let inc = (rate * 6.7).clamp(3.0, 9.0) as f64 / sr as f64;
                    self.shimmer = (self.shimmer + inc).fract();
                    (tau * self.shimmer as f32).sin() * 0.12 * swing
                } else {
                    0.0
                };
                let chan_off = match self.style {
                    STYLE_CHORUS => 0.25,
                    STYLE_ENSEMBLE => 1.0 / 6.0,
                    _ => 0.0,
                };
                let multi = self.style == STYLE_MULTI;
                let ins = [xl + fb * clip(self.fb_state[0]), xr + fb * clip(self.fb_state[1])];
                let mut out = [0.0f32; 2];
                for c in 0..2 {
                    let pos = if c == 0 { m.pos_l } else { m.pos_l + chan_off as f64 + (m.pos_r - m.pos_l) };
                    for k in 0..n {
                        let vp = pos + k as f64 / n as f64;
                        let lfo = (std::f64::consts::TAU * vp.fract()).sin() as f32;
                        let c_ms = if multi {
                            base * (0.6 + 0.8 * k as f32 / (n.max(2) - 1) as f32)
                        } else if n >= 2 && !vib {
                            base * (1.0 + 0.37 * k as f32 / (n - 1) as f32)
                        } else {
                            centre_ms
                        };
                        let d = ((c_ms * 0.001 + swing * lfo + sh) * sr).clamp(2.0, max_d);
                        let y = self.lines[c].read_cubic(d);
                        let g = if multi {
                            let p = spread * (-1.0 + 2.0 * k as f32 / (n.max(2) - 1) as f32);
                            let (gl, gr) = pan_gains(if n == 1 { 0.0 } else { p });
                            if c == 0 {
                                gl
                            } else {
                                gr
                            }
                        } else {
                            1.0
                        };
                        out[c] += y * g;
                    }
                }
                for c in 0..2 {
                    self.lines[c].push(flush(ins[c]));
                }
                let norm = if multi { 1.0 / (n as f32).sqrt() } else { 1.0 / n as f32 };
                (out[0] * norm, out[1] * norm)
            }
        };
        let (tl, _, _) = self.tone[0].tick(&self.tone_c.0, wl);
        let (tr, _, _) = self.tone[1].tick(&self.tone_c.0, wr);
        self.fb_state = [flush(tl), flush(tr)];
        let (mid, side) = (0.5 * (tl + tr), 0.5 * (tl - tr) * width);
        (mid + side, mid - side)
    }

    pub fn reset(&mut self) {
        for l in self.lines.iter_mut().chain(self.dly.iter_mut()) {
            l.clear();
        }
        for s in &mut self.shift {
            s.reset();
        }
        for f in self.focus_hp.iter_mut().chain(self.focus_lp.iter_mut()) {
            f.reset();
        }
        for t in &mut self.tone {
            t.reset();
        }
        self.fb_state = [0.0; 2];
        self.shimmer = 0.0;
        self.dim_phase = 0.0;
    }

    pub fn tail_s(&self) -> f32 {
        let fb = self.fb.target().abs().max(self.fb.value().abs()).clamp(1e-3, 0.95);
        let repeats = (140.0 / (-20.0 * fb.log10())).max(1.0);
        MAX_MS * 0.001 * repeats + 0.05
    }
}

/// Equal-power pan gains, unity in the middle (`p` -1..1).
#[inline]
pub fn pan_gains(p: f32) -> (f32, f32) {
    let a = (p.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2)
}
