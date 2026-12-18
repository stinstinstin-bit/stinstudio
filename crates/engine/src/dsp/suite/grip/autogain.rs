//! Ear-safe auto gain: makeup that matches the processed signal's loudness to the input's,
//! measured K-weighted (a high shelf and a high-pass, as loudness meters weight), not on
//! peaks. It never jumps: the two loudness readings are slow (about 0.4 s), the makeup follows
//! their difference over about 1.5 s and moves at most 6 dB per second, it holds while the
//! input is quiet (or suddenly 20 dB below its average) (a breakdown does not pump the makeup up), and Freeze holds it outright.

use crate::dsp::shared::bands::{Bq, Ft};
use crate::dsp::shared::detector::{coef, from_db, to_db};

#[derive(Clone, Copy, Default)]
struct KWeight {
    shelf: Bq,
    hp: Bq,
}

impl KWeight {
    fn set(&mut self, sr: f32) {
        self.shelf.set(Ft::HighShelf, 1500.0, 0.707, 4.0, sr as f64);
        self.hp.set(Ft::Highpass, 38.0, 0.5, 0.0, sr as f64);
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.hp.tick(self.shelf.tick(x as f64)) as f32
    }
    fn reset(&mut self) {
        self.shelf.reset();
        self.hp.reset();
    }
}

#[derive(Clone, Copy, Default)]
pub struct AutoGain {
    kin: [KWeight; 2],
    kout: [KWeight; 2],
    pin: f32,
    pout: f32,
    pfast: f32,
    k_fast: f32,
    k_meas: f32,
    k_follow: f32,
    step: f32,
    target: f32,
    n: u32,
    glide: bool,
    gain: f32,
    /// The makeup now, dB.
    pub db: f32,
}

impl AutoGain {
    pub fn prepare(&mut self, sr: f32) {
        for k in self.kin.iter_mut().chain(self.kout.iter_mut()) {
            k.set(sr);
        }
        self.k_meas = coef(400.0, sr);
        self.k_fast = coef(50.0, sr);
        // the target is revised every 16 samples
        self.k_follow = coef(1500.0, sr / 16.0);
        self.step = 6.0 / sr;
        self.reset();
    }

    pub fn reset(&mut self) {
        for k in self.kin.iter_mut().chain(self.kout.iter_mut()) {
            k.reset();
        }
        self.pin = 0.0;
        self.pout = 0.0;
        self.pfast = 0.0;
        self.target = 0.0;
        self.db = 0.0;
        self.n = 0;
        self.glide = false;
        self.gain = 1.0;
    }

    /// One sample: the input and the processed signal (before makeup). Returns the makeup gain,
    /// linear. With `on` false the makeup glides back to 0 dB; `freeze` holds it.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], y: [f32; 2], on: bool, freeze: bool) -> f32 {
        if !on && self.db == 0.0 {
            // off and back at 0 dB: nothing to measure or glide
            self.n = 0;
            return 1.0;
        }
        let a = [self.kin[0].tick(x[0]), self.kin[1].tick(x[1])];
        let b = [self.kout[0].tick(y[0]), self.kout[1].tick(y[1])];
        let pi = 0.5 * (a[0] * a[0] + a[1] * a[1]);
        let po = 0.5 * (b[0] * b[0] + b[1] * b[1]);
        self.pin = crate::dsp::flush(self.pin + (pi - self.pin) * self.k_meas);
        self.pout = crate::dsp::flush(self.pout + (po - self.pout) * self.k_meas);
        self.pfast = crate::dsp::flush(self.pfast + (pi - self.pfast) * self.k_fast);
        self.n = (self.n + 1) & 15;
        if self.n != 0 {
            if self.glide {
                self.step_db();
            }
            return self.gain;
        }
        let mut hold = on && freeze;
        if !on {
            self.target = 0.0;
        } else if !freeze {
            let li = 0.5 * to_db(self.pin.max(1e-20));
            let lo = 0.5 * to_db(self.pout.max(1e-20));
            let lf = 0.5 * to_db(self.pfast.max(1e-20));
            if li > -50.0 && lo > -80.0 && lf > li - 20.0 {
                let want = (li - lo).clamp(-12.0, 24.0);
                self.target += (want - self.target) * self.k_follow;
            } else {
                // quiet: hold where it is
                hold = true;
            }
        }
        self.glide = !hold;
        if self.glide {
            self.step_db();
        }
        self.gain
    }

    #[inline]
    fn step_db(&mut self) {
        let d = (self.target - self.db).clamp(-self.step, self.step);
        if d != 0.0 {
            self.db += d;
            if self.db.abs() < 1e-6 && self.target == 0.0 {
                self.db = 0.0;
            }
            self.gain = from_db(self.db);
        }
    }
}
