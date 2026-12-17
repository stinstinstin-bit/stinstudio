//! The Finish strip, in every mode, at the oversampled rate: a bus squash (downward and a
//! little upward, floor-gated) and a clipper at the ceiling (ADAA). Plus Match, the loudness
//! matcher behind Fair A/B, at the base rate.

use super::params::*;
use super::util::{db, Ctl, Ramp};
use crate::dsp::shared::detector::{coef, from_db, hinge};
use crate::dsp::shared::shaper::{AdaaEq, Blend, Kind, Shaper};

const CLIP: Blend = Blend::one(Kind::Knee(0.5));

#[derive(Clone, Copy, Default)]
pub struct Finish {
    ms: f32,
    gdb: f32,
    g: f32,
    amt: f32,
    k: (f32, f32, f32),
    clip: [Shaper; 2],
    lin: [f32; 2],
    eq: [AdaaEq; 2],
    taps: [f32; 3],
    clip_w: Ramp,
    clip_g: Ramp,
    ceil: Ramp,
    fresh: bool,
}

impl Finish {
    pub fn reset(&mut self) {
        self.ms = 0.0;
        self.gdb = 0.0;
        self.g = 1.0;
        self.clip = [Shaper::default(); 2];
        self.lin = [0.0; 2];
        self.eq = [AdaaEq::default(); 2];
        self.fresh = true;
    }

    /// `c.sr` is the oversampled rate; `base_sr` the rate `detect` runs at.
    pub fn control(&mut self, c: &Ctl, base_sr: f32, taps: [f32; 3]) {
        self.taps = taps;
        self.amt = c.pct(FIN_SQUASH);
        self.k = (coef(5.0, base_sr), coef(8.0, base_sr), coef(140.0, base_sr));
        let clip = c.pct(FIN_CLIP);
        let steps = c.n;
        let set = |r: &mut Ramp, t: f32, fresh: bool| if fresh { r.snap(t) } else { r.set(t, steps) };
        set(&mut self.clip_w, if clip > 0.0 { 1.0 } else { 0.0 }, self.fresh);
        set(&mut self.clip_g, db(18.0 * clip), self.fresh);
        set(&mut self.ceil, c.gain(FIN_CEIL), self.fresh);
        self.fresh = false;
    }

    /// Whether the clipper is in (the output is then also held at the ceiling).
    pub fn clipping(&self) -> bool {
        self.clip_w.v > 0.0
    }

    pub fn ceiling(&self) -> f32 {
        self.ceil.v
    }

    /// Once per base-rate sample: the squash's gain from the last frame's peak.
    #[inline]
    pub fn detect(&mut self, peak: f32) {
        if self.amt <= 0.0 {
            self.gdb *= 0.99;
            if self.gdb.abs() < 1e-4 {
                self.gdb = 0.0;
            }
            self.g = from_db(self.gdb);
            return;
        }
        self.ms += (peak * peak - self.ms) * self.k.0;
        let lvl = 10.0 * (self.ms + 1e-24).log10();
        let a = self.amt;
        let thr = -8.0 - 16.0 * a;
        let down = hinge(lvl - thr, 1.0 / (1.0 + 5.0 * a) - 1.0, 6.0);
        let up = hinge(-36.0 - lvl, 0.3 * a, 6.0).min(9.0 * a);
        // nothing below −66 dBFS is lifted
        let w = ((lvl + 72.0) / 6.0).clamp(0.0, 1.0);
        let mk = -thr * (1.0 - 1.0 / (1.0 + 5.0 * a)) * 0.4;
        let target = (down + (up + mk) * w).clamp(-30.0, 18.0);
        let k = if target < self.gdb { self.k.1 } else { self.k.2 };
        self.gdb += (target - self.gdb) * k;
        self.g = from_db(self.gdb);
    }

    /// One oversampled stereo sample. Always one ADAA stage when `adaa` (clean when the clip is
    /// out), so the dry's delay never changes.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32, adaa: bool) -> (f32, f32) {
        let w = self.clip_w.next();
        let g = self.clip_g.next();
        let ceil = self.ceil.next().max(1e-3);
        let mut out = [l * self.g, r * self.g];
        for (ch, o) in out.iter_mut().enumerate() {
            let x = *o;
            let lin = if adaa { 0.5 * (x + self.lin[ch]) } else { x };
            self.lin[ch] = x;
            let y = if w > 0.0 { self.clip[ch].tick(&CLIP, 1, x * g / ceil, 0.0, adaa) * ceil } else { lin };
            let mut v = lin + w * (y - lin);
            if adaa {
                v = self.eq[ch].tick(&self.taps, v);
            }
            *o = v;
        }
        (out[0], out[1])
    }

    /// Level of the squash's gain now, dB.
    pub fn gain_db(&self) -> f32 {
        self.gdb
    }
}

/// Match: a slow loudness matcher, output to input, ±18 dB, frozen on quiet input.
#[derive(Clone, Copy, Default)]
pub struct Match {
    a: f32,
    b: f32,
    gdb: f32,
    k: f32,
    kg: f32,
    on: Ramp,
}

impl Match {
    pub fn reset(&mut self) {
        self.a = 0.0;
        self.b = 0.0;
        self.gdb = 0.0;
    }

    pub fn control(&mut self, on: bool, sr: f32, steps: usize, fresh: bool) {
        self.k = coef(300.0, sr);
        self.kg = coef(400.0, sr);
        let t = if on { 1.0 } else { 0.0 };
        if fresh {
            self.on.snap(t);
        } else {
            self.on.set(t, steps);
        }
    }

    /// `x` the input's level sample (pre-trim mono power), `y` the output's; returns the gain.
    #[inline]
    pub fn tick(&mut self, x: f32, y: f32) -> f32 {
        let w = self.on.next();
        self.a += (x - self.a) * self.k;
        self.b += (y - self.b) * self.k;
        if self.a > 1e-7 && self.b > 1e-12 {
            let t = (10.0 * (self.a / self.b).log10()).clamp(-18.0, 18.0);
            self.gdb += (t - self.gdb) * self.kg;
        }
        from_db(self.gdb * w)
    }

    pub fn gain_db(&self) -> f32 {
        self.gdb * self.on.v
    }
}
