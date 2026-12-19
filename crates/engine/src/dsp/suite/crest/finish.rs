//! The last stages Limit and Master share: level match, dither.
//!
//! **Level match** (Unity gain): K-weighted power of what goes into Crest and what comes out,
//! each averaged over about 3 s (the short-term loudness window, `dsp::loudness`'s
//! K-weighting); the output is turned by their difference (at most ±24 dB, gliding), so
//! bypassing Crest compares the master with the mix at equal loudness.
//!
//! **Dither**: TPDF noise of ±1 LSB at 16, 20 or 24 bits, quantised, with error-feedback
//! noise shaping: Flat (none), Gentle (first order, `1 − z⁻¹`: the noise leaves the low end and
//! rises 6 dB/oct) and Steep (Wannamaker's 3-tap F-weighted filter, the noise pushed above
//! 10 kHz where the ear is least sensitive). Silence stays silence: after 10 ms of exact
//! digital zeros the dither stops and its error state clears, so fades and gaps export clean.

use crate::dsp::loudness::{k_weighting, Bq};

/// Error-feedback taps per noise shape.
const SHAPES: [[f64; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.623, -0.982, 0.109]];

#[derive(Clone, Copy)]
pub struct Dither {
    bits: u32,
    shape: usize,
    err: [[f64; 3]; 2],
    seed: u32,
    zeros: usize,
    zero_len: usize,
}

impl Default for Dither {
    fn default() -> Self {
        Dither { bits: 0, shape: 0, err: [[0.0; 3]; 2], seed: 0x1234_5678, zeros: 0, zero_len: 480 }
    }
}

impl Dither {
    pub fn prepare(&mut self, sr: f32) {
        self.zero_len = (0.01 * sr) as usize;
        self.reset();
    }

    pub fn set(&mut self, bits: u32, shape: usize) {
        if bits != self.bits || shape != self.shape {
            self.err = [[0.0; 3]; 2];
        }
        self.bits = bits;
        self.shape = shape.min(2);
    }

    pub fn reset(&mut self) {
        self.err = [[0.0; 3]; 2];
        self.zeros = 0;
    }

    #[inline]
    fn rnd(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f64 / (1u32 << 24) as f64
    }

    pub fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.bits == 0 {
            return;
        }
        let q = (1u64 << (self.bits - 1)) as f64;
        let h = SHAPES[self.shape];
        for i in 0..l.len() {
            if l[i] == 0.0 && r[i] == 0.0 {
                self.zeros = self.zeros.saturating_add(1);
            } else {
                self.zeros = 0;
            }
            if self.zeros >= self.zero_len {
                self.err = [[0.0; 3]; 2];
                l[i] = 0.0;
                r[i] = 0.0;
                continue;
            }
            for c in 0..2 {
                let x = if c == 0 { l[i] } else { r[i] } as f64;
                let d = self.rnd() - self.rnd();
                let e = &mut self.err[c];
                let v = x - (h[0] * e[0] + h[1] * e[1] + h[2] * e[2]);
                let y = ((v * q + d).round() / q).clamp(-1.0, 1.0 - 1.0 / q);
                e[2] = e[1];
                e[1] = e[0];
                e[0] = y - v;
                if c == 0 {
                    l[i] = y as f32;
                } else {
                    r[i] = y as f32;
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct LevelMatch {
    kin: [(Bq, Bq); 2],
    kout: [(Bq, Bq); 2],
    pin: f64,
    pout: f64,
    k: f64,
    g: f32,
    gk: f32,
}

impl Default for LevelMatch {
    fn default() -> Self {
        let kw = k_weighting(48_000.0);
        LevelMatch { kin: [kw; 2], kout: [kw; 2], pin: 0.0, pout: 0.0, k: 0.0, g: 1.0, gk: 0.0 }
    }
}

impl LevelMatch {
    pub fn prepare(&mut self, sr: f32) {
        let kw = k_weighting(sr as f64);
        self.kin = [kw; 2];
        self.kout = [kw; 2];
        self.k = 1.0 - (-1.0 / (3.0 * sr as f64)).exp();
        self.gk = 1.0 - (-1.0 / (0.05 * sr)).exp();
        self.reset();
    }

    pub fn reset(&mut self) {
        for k in self.kin.iter_mut().chain(self.kout.iter_mut()) {
            k.0.z = [0.0; 2];
            k.1.z = [0.0; 2];
        }
        self.pin = 0.0;
        self.pout = 0.0;
        self.g = 1.0;
    }

    pub fn gain(&self) -> f32 {
        self.g
    }

    /// Feeds the input (`il`, `ir`) and turns the output (`l`, `r`) by the loudness difference
    /// when `on`.
    pub fn run(&mut self, il: &[f32], ir: &[f32], l: &mut [f32], r: &mut [f32], on: bool) {
        for i in 0..l.len() {
            let mut p = 0.0;
            for (c, x) in [il[i], ir[i]].into_iter().enumerate() {
                let (a, b) = &mut self.kin[c];
                let y = b.run(a.run(x as f64));
                p += y * y;
            }
            self.pin += (p - self.pin) * self.k;
            let mut p = 0.0;
            for (c, x) in [l[i], r[i]].into_iter().enumerate() {
                let (a, b) = &mut self.kout[c];
                let y = b.run(a.run(x as f64));
                p += y * y;
            }
            self.pout += (p - self.pout) * self.k;
            let want =
                if on && self.pout > 1e-12 && self.pin > 1e-12 { ((self.pin / self.pout).sqrt() as f32).clamp(0.063, 15.85) } else { 1.0 };
            self.g += (want - self.g) * self.gk;
            if on {
                l[i] *= self.g;
                r[i] *= self.g;
            }
        }
        for k in self.kin.iter_mut().chain(self.kout.iter_mut()) {
            for z in k.0.z.iter_mut().chain(k.1.z.iter_mut()) {
                if z.abs() < 1e-30 {
                    *z = 0.0;
                }
            }
        }
        if self.pin < 1e-30 {
            self.pin = 0.0;
        }
        if self.pout < 1e-30 {
            self.pout = 0.0;
        }
    }
}
