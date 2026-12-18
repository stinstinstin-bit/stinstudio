//! Small cores Contour's modes share: the input follower, pan and width, the Liquid lane's
//! phaser and flanger, the Squash tool, the 2-sample latency line.
//!
//! Liquid is a private stand-in for Gyre's phaser and flanger cores (Gyre is not written yet;
//! the suite dedupes later). Squash is a private full-band compressor in place of Forge's
//! Squash core, which is tied to Forge's own value table.

use crate::dsp::flush;
use crate::dsp::shared::delayline::DelayLine;
use crate::dsp::shared::detector::{coef, from_db, to_db};

/// One-pole coefficient for a time constant in ms.
#[inline]
pub fn k_ms(ms: f32, sr: f32) -> f32 {
    coef(ms, sr)
}

/// Peak envelope follower with attack and release, reading 0..1 over −48..0 dBFS (`level`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Env {
    env: f32,
    ka: f32,
    kr: f32,
}

impl Env {
    pub fn set(&mut self, att_ms: f32, rel_ms: f32, sr: f32) {
        self.ka = coef(att_ms, sr);
        self.kr = coef(rel_ms, sr);
    }
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let a = x.abs();
        let k = if a > self.env { self.ka } else { self.kr };
        self.env = flush(self.env + (a - self.env) * k);
        self.env
    }
    /// 0..1: −48 dBFS reads 0, 0 dBFS reads 1.
    #[inline]
    pub fn level(&self) -> f32 {
        ((to_db(self.env) + 48.0) / 48.0).clamp(0.0, 1.0)
    }
    pub fn value(&self) -> f32 {
        self.env
    }
    pub fn reset(&mut self) {
        self.env = 0.0;
    }
}

/// Balance: `p` −1 (left) … 1 (right); the side it moves away from dips.
#[inline]
pub fn balance(x: [f32; 2], p: f32) -> [f32; 2] {
    let p = p.clamp(-1.0, 1.0);
    [x[0] * (1.0 - p.max(0.0)), x[1] * (1.0 + p.min(0.0))]
}

/// Mid/side width: 0 mono, 1 unchanged, 2 double side.
#[inline]
pub fn width(x: [f32; 2], w: f32) -> [f32; 2] {
    let m = 0.5 * (x[0] + x[1]);
    let s = 0.5 * (x[0] - x[1]) * w.clamp(0.0, 2.0);
    [m + s, m - s]
}

/// The Liquid lane: a 6-stage phaser (`kind` 0) or a flanger (1), swept by `u` 0..1.
#[derive(Clone)]
pub struct Liquid {
    ap: [[f32; 6]; 2],
    fb: [f32; 2],
    line: [DelayLine; 2],
    sr: f32,
}

impl Default for Liquid {
    fn default() -> Self {
        Liquid { ap: [[0.0; 6]; 2], fb: [0.0; 2], line: [DelayLine::empty(), DelayLine::empty()], sr: 48_000.0 }
    }
}

impl Liquid {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        let n = (0.012 * sr) as usize + 8;
        self.line = [DelayLine::new(n), DelayLine::new(n)];
        self.reset();
    }
    pub fn reset(&mut self) {
        self.ap = [[0.0; 6]; 2];
        self.fb = [0.0; 2];
        for l in &mut self.line {
            l.clear();
        }
    }
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], kind: usize, u: f32, fb: f32, mix: f32) -> [f32; 2] {
        let u = u.clamp(0.0, 1.0);
        let fb = fb.clamp(0.0, 0.9);
        let mut y = [0.0; 2];
        if kind == 0 {
            // all-pass sweep 150 Hz … 7 kHz
            let f = 150.0 * (u * 5.545).exp2();
            let t = (std::f32::consts::PI * f.min(0.45 * self.sr) / self.sr).tan();
            let a = (t - 1.0) / (t + 1.0);
            for c in 0..2 {
                let mut v = x[c] + fb * self.fb[c];
                for s in &mut self.ap[c] {
                    let o = a * v + *s;
                    *s = flush(v - a * o);
                    v = o;
                }
                self.fb[c] = flush(v.clamp(-4.0, 4.0));
                y[c] = v;
            }
        } else {
            let d = (0.0003 + 0.0095 * u) * self.sr;
            for c in 0..2 {
                let w = self.line[c].read_lin(d);
                self.line[c].push(flush((x[c] + fb * w).clamp(-4.0, 4.0)));
                y[c] = w;
            }
        }
        let m = mix.clamp(0.0, 1.0);
        [x[0] + (y[0] - x[0]) * m, x[1] + (y[1] - x[1]) * m]
    }
}

/// The Squash tool: a full-band peak compressor (threshold, ratio to 100:1, attack, release),
/// blended in by `amount`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Squash {
    env: f32,
    pub gr_db: f32,
}

impl Squash {
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], amount: f32, thr_db: f32, ratio: f32, ka: f32, kr: f32) -> [f32; 2] {
        let a = x[0].abs().max(x[1].abs());
        let k = if a > self.env { ka } else { kr };
        self.env = flush(self.env + (a - self.env) * k);
        let over = to_db(self.env) - thr_db;
        let gr = if over > 0.0 { over * (1.0 - 1.0 / ratio.max(1.0)) } else { 0.0 };
        self.gr_db = gr;
        let g = 1.0 + (from_db(-gr) - 1.0) * amount.clamp(0.0, 1.0);
        [x[0] * g, x[1] * g]
    }
    pub fn reset(&mut self) {
        self.env = 0.0;
        self.gr_db = 0.0;
    }
}

/// A fixed delay of `LAT` frames (the device's latency, for paths that have none of their own).
#[derive(Clone, Copy, Debug)]
pub struct Lat<const LAT: usize> {
    buf: [[f32; 2]; LAT],
    w: usize,
}

impl<const LAT: usize> Default for Lat<LAT> {
    fn default() -> Self {
        Lat { buf: [[0.0; 2]; LAT], w: 0 }
    }
}

impl<const LAT: usize> Lat<LAT> {
    #[inline]
    pub fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let y = self.buf[self.w];
        self.buf[self.w] = x;
        self.w = (self.w + 1) % LAT;
        y
    }
    pub fn reset(&mut self) {
        *self = Lat { buf: [[0.0; 2]; LAT], w: 0 };
    }
}

/// A linear fade between 0 and 1 at `step` per sample.
#[inline]
pub fn approach(cur: f32, target: f32, step: f32) -> f32 {
    if target > cur {
        (cur + step).min(target)
    } else {
        (cur - step).max(target)
    }
}
