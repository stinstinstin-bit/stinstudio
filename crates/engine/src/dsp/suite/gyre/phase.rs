//! Phase mode, and [`PhaseCore`]: the suite's one phaser engine (Vertex, Grove and Contour's
//! Liquid lane run this struct), 2 to 24 first-order all-pass stages.
//!
//! The stages' break frequencies are worked out at control rate (every [`super::CTL`] frames,
//! on the absolute frame count) and their coefficients glide linearly in between, so a sweep is
//! smooth, costs no `tan` per sample, and does not depend on the host's block size. Feedback
//! (±95 %) passes a soft clip and a Colour tilt (negative darker, positive brighter). Stage
//! spacing spreads the stages up to ±¾ octave around the sweep (wider, uneven notches).
//!
//! **Characters**: Classic; Deep (4½ octaves of sweep); Resonant (feedback pushed into the
//! resonant range); Notch spread (spacing opened up); Vintage drift (each stage a little off
//! and wandering slowly, like ageing parts); Barberpole (two chains on staggered ramps, faded
//! with sin² windows, so the notches keep rising). **Move** (the source of the sweep) is Gyre's:
//! LFO, Rhythm steps, random Step, smooth Random, Envelope or a MIDI trigger.

use std::f32::consts::PI;

use super::super::super::flush;
use super::super::kit::{choice, Smooth};
use super::lfo::hash_bi;
use super::params::{idx, PHASE_CHARS, SLOTS};
use super::util::{ceiling, clip, window};
use super::{Ctl, Mod, CTL};

pub const MAX_STAGES: usize = 24;
pub const ECO_STAGES: usize = 12;
const CH_DEEP: usize = 1;
const CH_RESONANT: usize = 2;
const CH_SPREAD: usize = 3;
const CH_DRIFT: usize = 4;
const CH_BARBER: usize = 5;

/// First-order all-pass coefficient for break frequency `f`.
#[inline]
pub fn allpass_coef(f: f32, sr: f32) -> f32 {
    let t = (PI * f / sr).tan();
    (t - 1.0) / (t + 1.0)
}

/// One channel of 2..=24 all-pass stages with feedback (see the module docs).
#[derive(Clone, Copy, Debug)]
pub struct PhaseCore {
    sr: f32,
    x1: [f32; MAX_STAGES],
    y1: [f32; MAX_STAGES],
    a: [f32; MAX_STAGES],
    da: [f32; MAX_STAGES],
    left: usize,
    stages: usize,
    last: f32,
    tilt: f32,
    primed: bool,
}

impl Default for PhaseCore {
    fn default() -> Self {
        PhaseCore {
            sr: 48_000.0,
            x1: [0.0; MAX_STAGES],
            y1: [0.0; MAX_STAGES],
            a: [0.0; MAX_STAGES],
            da: [0.0; MAX_STAGES],
            left: 0,
            stages: 4,
            last: 0.0,
            tilt: 0.0,
            primed: false,
        }
    }
}

impl PhaseCore {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.reset();
    }

    /// New break frequencies: stage `k` sits at `f0 · spread_k · drift[k]`; the coefficients
    /// glide there over `steps` samples.
    pub fn set_sweep(&mut self, f0: f32, spacing: f32, drift: &[f32; MAX_STAGES], stages: usize, steps: usize) {
        let n = stages.clamp(2, MAX_STAGES);
        if n != self.stages {
            // stages that are not run keep no signal
            for k in n..MAX_STAGES {
                self.x1[k] = 0.0;
                self.y1[k] = 0.0;
            }
            self.stages = n;
        }
        let fmax = 0.45 * self.sr;
        for k in 0..n {
            let rel = if n > 1 { k as f32 / (n - 1) as f32 - 0.5 } else { 0.0 };
            let f = (f0 * (spacing * 1.5 * rel).exp2() * drift[k]).clamp(20.0, fmax);
            let target = allpass_coef(f, self.sr);
            if self.primed {
                self.da[k] = (target - self.a[k]) / steps.max(1) as f32;
            } else {
                self.a[k] = target;
                self.da[k] = 0.0;
            }
        }
        self.primed = true;
        self.left = steps;
    }

    /// One sample through the stages; returns the all-passed signal (mix it with the dry for
    /// notches).
    #[inline]
    pub fn tick(&mut self, x: f32, fb: f32, colour: f32) -> f32 {
        // Colour: the feedback tilted darker (low-passed) or brighter (high-passed)
        self.tilt += (self.last - self.tilt) * 0.2;
        let fbs = if colour < 0.0 { self.last + (self.tilt - self.last) * -colour } else { self.last - self.tilt * colour };
        let mut u = x + fb.clamp(-0.95, 0.95) * clip(fbs);
        let step = self.left > 0;
        for k in 0..self.stages {
            if step {
                self.a[k] += self.da[k];
            }
            let a = self.a[k];
            let y = flush(a * u + self.x1[k] - a * self.y1[k]);
            self.x1[k] = u;
            self.y1[k] = y;
            u = y;
        }
        if step {
            self.left -= 1;
        }
        self.last = flush(u);
        u
    }

    pub fn reset(&mut self) {
        self.x1 = [0.0; MAX_STAGES];
        self.y1 = [0.0; MAX_STAGES];
        self.last = 0.0;
        self.tilt = 0.0;
        self.left = 0;
        self.primed = false;
    }
}

/// Phase mode: a core per channel (two per channel for Barberpole).
#[derive(Clone, Debug, Default)]
pub struct Phase {
    sr: f32,
    core: [[PhaseCore; 2]; 2],
    stages: usize,
    character: usize,
    center: Smooth,
    depth: Smooth,
    fb: Smooth,
    colour: Smooth,
    spacing: f32,
    drift_pos: f64,
}

impl Phase {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        for ch in &mut self.core {
            for c in ch.iter_mut() {
                c.prepare(sr);
            }
        }
        // control-rate smoothers (stepped once per control tick)
        let ctl_sr = sr / CTL as f32;
        self.center = Smooth::new(20.0, ctl_sr);
        self.depth = Smooth::new(20.0, ctl_sr);
        self.fb = Smooth::new(20.0, sr);
        self.colour = Smooth::new(20.0, sr);
        self.reset();
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl, m: &Mod) {
        if cx.discrete_ok {
            let mut st = 2 * (choice(v[idx::PH_STAGES], 12) + 1);
            if cx.eco {
                st = st.min(ECO_STAGES);
            }
            self.stages = st;
            self.character = choice(v[idx::PH_CHAR], PHASE_CHARS.len());
        }
        let ch = self.character;
        let fb = v[idx::PH_FB] * 0.01;
        let fb = if ch == CH_RESONANT { (0.45 * fb + 0.5 * if fb < 0.0 { -1.0 } else { 1.0 }).clamp(-0.95, 0.95) } else { fb };
        self.fb.set(fb.clamp(-0.95, 0.95));
        self.colour.set(v[idx::PH_COLOUR] * 0.01);
        self.center.set(v[idx::PH_CENTER].ln());
        self.depth.set(v[idx::PH_DEPTH] * 0.01);
        self.spacing = v[idx::PH_SPACING] * 0.01 + if ch == CH_SPREAD { 0.6 } else { 0.0 };
        if cx.snap {
            for s in [&mut self.center, &mut self.depth, &mut self.fb, &mut self.colour] {
                s.snap(s.target());
            }
        }
        let center = self.center.next().exp();
        let depth = self.depth.next();
        let oct = if ch == CH_DEEP { 4.5 } else { 3.0 };
        let mut drift = [1.0f32; MAX_STAGES];
        if ch == CH_DRIFT {
            self.drift_pos += CTL as f64 * 0.13 / self.sr as f64;
            let cyc = self.drift_pos.floor();
            let t = (self.drift_pos - cyc) as f32;
            for (k, d) in drift.iter_mut().enumerate() {
                let a = hash_bi(cyc as i64 * 31 + k as i64, 9);
                let b = hash_bi((cyc as i64 + 1) * 31 + k as i64, 9);
                let wander = a + (b - a) * (0.5 - 0.5 * (PI * t).cos());
                *d = (1.0 + 0.06 * hash_bi(k as i64, 5) + 0.03 * wander).max(0.5);
            }
        }
        for c in 0..2 {
            if ch == CH_BARBER {
                let ramp = if c == 0 { m.pos_l } else { m.pos_r };
                for h in 0..2 {
                    let p = (ramp + 0.5 * h as f64).fract() as f32;
                    let f0 = center * (oct * depth.max(0.2) * 2.0 * (p - 0.5)).exp2();
                    self.core[c][h].set_sweep(f0, self.spacing, &drift, self.stages, CTL);
                }
            } else {
                let val = if c == 0 { m.val_l } else { m.val_r };
                let f0 = center * (oct * depth * val).exp2();
                self.core[c][0].set_sweep(f0, self.spacing, &drift, self.stages, CTL);
            }
        }
    }

    /// One frame: the all-passed signal per channel.
    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32, m: &Mod) -> (f32, f32) {
        let fb = self.fb.next();
        let colour = self.colour.next();
        let mut out = [0.0f32; 2];
        let x = [xl, xr];
        for c in 0..2 {
            if self.character == CH_BARBER {
                let ramp = if c == 0 { m.pos_l } else { m.pos_r };
                let mut s = 0.0;
                for h in 0..2 {
                    let p = (ramp + 0.5 * h as f64).fract() as f32;
                    s += self.core[c][h].tick(x[c], fb, colour) * window(p);
                }
                out[c] = s;
            } else {
                out[c] = self.core[c][0].tick(x[c], fb, colour);
            }
        }
        (ceiling(out[0]), ceiling(out[1]))
    }

    pub fn reset(&mut self) {
        for ch in &mut self.core {
            for c in ch.iter_mut() {
                c.reset();
            }
        }
        self.drift_pos = 0.0;
    }

    pub fn tail_s(&self) -> f32 {
        let fb = self.fb.target().abs().max(self.fb.value().abs()).clamp(1e-3, 0.95);
        let repeats = (140.0 / (-20.0 * fb.log10())).clamp(1.0, 400.0);
        self.stages.max(2) as f32 / (std::f32::consts::TAU * 20.0) * repeats + 0.05
    }
}
