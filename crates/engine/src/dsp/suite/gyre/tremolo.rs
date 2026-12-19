//! Tremolo mode: tremolo, autopan and harmonic tremolo, synced or free.
//!
//! The LFO (Gyre's, any shape) is sharpened by SHAPE (smooth sine to a choppy, still rounded
//! square: `tanh(k·v)/tanh(k)`, never a hard edge, so it never clicks). *Tremolo* dips the level
//! by DEPTH; *Autopan* swings the sound across on an equal-power (or linear) law, unity in the
//! middle; *Harmonic* splits at the crossover (Linkwitz-Riley 24 dB/oct) and pulses the lows
//! and the highs against each other, the old amp's "harmonic vibrato". STEREO offsets the right
//! channel's LFO; FOLLOW (faster when louder) is applied to the rate by Gyre.

use super::super::super::shared::bands::Crossover;
use super::super::kit::{choice, Smooth};
use super::params::{idx, SLOTS, TREM_TYPES};
use super::{Ctl, Mod};

const LR4: usize = 3;

#[derive(Clone, Debug, Default)]
pub struct Tremolo {
    sr: f32,
    kind: usize,
    linear: bool,
    depth: Smooth,
    sharp: Smooth,
    split: [Crossover; 2],
    xover: f32,
}

impl Tremolo {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.depth = Smooth::new(20.0, sr);
        self.sharp = Smooth::new(20.0, sr);
        self.xover = 0.0;
        self.reset();
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        if cx.discrete_ok {
            self.kind = choice(v[idx::TR_TYPE], TREM_TYPES.len());
            self.linear = choice(v[idx::TR_LAW], 2) == 1;
        }
        self.depth.set(v[idx::TR_DEPTH] * 0.01);
        self.sharp.set(1.0 + 11.0 * v[idx::TR_SHAPE] * 0.01);
        if cx.snap {
            self.depth.snap(self.depth.target());
            self.sharp.snap(self.sharp.target());
        }
        let x = v[idx::TR_XOVER].min(0.4 * self.sr);
        if x != self.xover {
            // a gentle glide: the crossover keeps its state
            self.xover = if self.xover <= 0.0 || cx.snap { x } else { self.xover + (x - self.xover) * 0.2 };
            for s in &mut self.split {
                s.set(self.xover as f64, LR4, self.sr as f64);
            }
        }
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32, m: &Mod) -> (f32, f32) {
        let depth = self.depth.next();
        let k = self.sharp.next();
        let tk = k.tanh();
        let vl = (k * m.val_l).tanh() / tk;
        let vr = (k * m.val_r).tanh() / tk;
        match self.kind {
            1 => {
                // autopan: the left channel's LFO places the sound
                let p = depth * vl;
                let (gl, gr) = if self.linear { ((1.0 - p).min(1.0), (1.0 + p).min(1.0)) } else { super::chorus::pan_gains(p) };
                (xl * gl, xr * gr)
            }
            2 => {
                let (lo_l, hi_l) = self.split[0].split(xl as f64);
                let (lo_r, hi_r) = self.split[1].split(xr as f64);
                let gl_lo = 1.0 - depth * (0.5 - 0.5 * vl);
                let gl_hi = 1.0 - depth * (0.5 + 0.5 * vl);
                let gr_lo = 1.0 - depth * (0.5 - 0.5 * vr);
                let gr_hi = 1.0 - depth * (0.5 + 0.5 * vr);
                (lo_l as f32 * gl_lo + hi_l as f32 * gl_hi, lo_r as f32 * gr_lo + hi_r as f32 * gr_hi)
            }
            _ => (xl * (1.0 - depth * (0.5 - 0.5 * vl)), xr * (1.0 - depth * (0.5 - 0.5 * vr))),
        }
    }

    pub fn reset(&mut self) {
        for s in &mut self.split {
            s.reset();
        }
    }
}
