//! Split mode: the sound cut into part A (plays through this insert) and part B (handed to
//! another insert), by frequency, mid/side, left/right, transient against body, or peak against
//! body. B is always the input minus A, so the parts sum back to the input exactly.
//!
//! - **Low/High**: A is a Linkwitz–Riley low-pass (12, 24 or 48 dB/oct, [`bands::Crossover`]),
//!   B the rest (a gentle +3.5 dB shoulder above the split at 24 dB, the price of an exact sum).
//! - **Mid/Side**: A the mid on both sides, B the side (`s`, `−s`).
//! - **Left/Right**: A the left channel, B the right.
//! - **Transient/Body**: a dual-envelope detector (fast minus slow, both in dB, the louder
//!   channel) gives a 0..1 transient amount; A is the signal times it. SPEED scales both times.
//! - **Peak/Body**: A is what sticks out past the threshold (`x − clamp(x, ±thr)`).

use crate::dsp::shared::bands::{self, Crossover};
use crate::dsp::shared::detector::{coef, to_db};

use super::params::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct Splitter {
    sr: f32,
    pub kind: usize,
    xo: [Crossover; 2],
    xo_f: f32,
    xo_slope: usize,
    fast: f32,
    slow: f32,
    kf: (f32, f32),
    ks: (f32, f32),
    thr: f32,
}

impl Splitter {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.xo_f = 0.0;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.xo.iter_mut().for_each(Crossover::reset);
        self.fast = 0.0;
        self.slow = 0.0;
    }

    fn set_xo(&mut self, f: f32, slope_pick: usize) {
        let db = [12.0, 24.0, 48.0][slope_pick.min(2)];
        if (f - self.xo_f).abs() > 1e-3 || slope_pick != self.xo_slope {
            for x in self.xo.iter_mut() {
                x.set(f as f64, bands::slope(db), self.sr as f64);
            }
            self.xo_f = f;
            self.xo_slope = slope_pick;
        }
    }

    /// Control rate: the split's settings (frequency already glided by the caller).
    pub fn control(&mut self, kind: usize, freq: f32, slope_pick: usize, thr_db: f32, speed: f32) {
        self.kind = kind;
        self.set_xo(freq.clamp(20.0, 0.45 * self.sr), slope_pick);
        self.thr = 10f32.powf(thr_db / 20.0);
        // speed 0..100: slower to faster detector
        let s = 2f32.powf((50.0 - speed.clamp(0.0, 100.0)) / 25.0);
        self.kf = (coef(0.3 * s, self.sr), coef(15.0 * s, self.sr));
        self.ks = (coef(15.0 * s, self.sr), coef(150.0 * s, self.sr));
    }

    /// One stereo sample: (A, B).
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> ((f32, f32), (f32, f32)) {
        let a = match self.kind {
            SPLIT_LOWHIGH => (self.xo[0].low(l as f64) as f32, self.xo[1].low(r as f64) as f32),
            SPLIT_MS => {
                let m = (l + r) * 0.5;
                (m, m)
            }
            SPLIT_LR => (l, 0.0),
            SPLIT_TRANSIENT => {
                let x = l.abs().max(r.abs());
                let x = if x.is_finite() { x } else { 0.0 };
                self.fast += (x - self.fast) * if x > self.fast { self.kf.0 } else { self.kf.1 };
                self.slow += (x - self.slow) * if x > self.slow { self.ks.0 } else { self.ks.1 };
                if self.fast < 1e-24 {
                    self.fast = 0.0;
                }
                if self.slow < 1e-24 {
                    self.slow = 0.0;
                }
                let d = to_db(self.fast) - to_db(self.slow);
                let t = ((d - 1.0) / 6.0).clamp(0.0, 1.0);
                (l * t, r * t)
            }
            _ => {
                let t = self.thr;
                (l - l.clamp(-t, t), r - r.clamp(-t, t))
            }
        };
        (a, (l - a.0, r - a.1))
    }
}
