//! Trance Gate: a step gate on the clock. Each step of the selected pattern (`data.rs`: up to 64
//! steps, per-step level and length, a left and a right row) opens for its length × GATE,
//! with attack and release set by SHAPE, down to FLOOR between steps; on the whole sound or one
//! band (complementary split, so the bands always sum back to the input).
//!
//! - **Euclidean fill**: with Euclid pulses > 0 the pattern is replaced by `pulses` hits spread
//!   evenly over `steps`, rotated; **Density** drops steps (a fixed hash per step, so it does
//!   not flicker); **velocity** (MIDI page) scales how far it opens.
//! - Swing comes from the clock; stopped (Sync), the gate glides open.

use super::clock::Tick;
use super::data::{Patterns, Step, MAX_STEPS};
use super::params::*;
use super::util::{approach, Lat};
use crate::dsp::flush;
use crate::dsp::shared::bands::{Splitter, Topology, MAX_BANDS};
use crate::dsp::suite::kit::choice;

#[derive(Clone, Copy, Debug, Default)]
pub struct GateSet {
    pub step: f64,
    pub gate: f32,
    pub shape: f32,
    pub floor: f32,
    pub band: usize,
    pub euclid: usize,
    pub rotate: usize,
    pub count: usize,
    pub density: f32,
    pub stereo: bool,
    pub vel_amt: f32,
    pub xlo: f32,
    pub xhi: f32,
}

impl GateSet {
    pub fn from(v: &[f32; N]) -> Self {
        GateSet {
            step: GATE_STEP_BEATS[choice(v[idx::G_STEPS], GATE_STEP_BEATS.len())],
            gate: v[idx::G_LEN] / 100.0,
            shape: v[idx::G_SHAPE] / 100.0,
            floor: v[idx::G_FLOOR] / 100.0,
            band: choice(v[idx::G_BAND], BANDS.len()),
            euclid: v[idx::G_EUCLID].round().max(0.0) as usize,
            rotate: v[idx::G_ROTATE].round().max(0.0) as usize,
            count: (v[idx::G_COUNT].round().max(1.0) as usize).min(MAX_STEPS),
            density: v[idx::G_DENSITY] / 100.0,
            stereo: v[idx::G_STEREO] >= 0.5,
            vel_amt: v[idx::VEL] / 100.0,
            xlo: v[idx::XLO],
            xhi: v[idx::XHI].max(v[idx::XLO] * 2.0),
        }
    }
}

/// Whether Euclidean step `i` of `count` with `pulses` hits is on.
#[inline]
pub fn euclid(i: usize, pulses: usize, count: usize) -> bool {
    let n = count.max(1);
    let p = pulses.min(n);
    p > 0 && (i % n * p) % n < p
}

#[inline]
fn hash01(k: u64) -> f32 {
    let mut z = k.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

pub struct GateMode {
    split: [Splitter; 2],
    split_f: (f32, f32),
    lat: Lat<{ super::draw::LAT }>,
    env: [f32; 2],
    w: [f32; 4],
    w_step: f32,
    sr: f32,
    pub meter: [f32; 2],
}

impl Default for GateMode {
    fn default() -> Self {
        GateMode {
            split: [Splitter::default(); 2],
            split_f: (0.0, 0.0),
            lat: Lat::default(),
            env: [1.0; 2],
            w: [1.0, 0.0, 0.0, 0.0],
            w_step: 1.0,
            sr: 48_000.0,
            meter: [1.0; 2],
        }
    }
}

impl GateMode {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.w_step = 1.0 / (0.01 * sr);
        self.split_f = (0.0, 0.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        for s in &mut self.split {
            s.reset();
        }
        self.lat.reset();
        self.env = [1.0; 2];
        self.w = [1.0, 0.0, 0.0, 0.0];
    }

    pub fn control(&mut self, s: &GateSet) {
        if self.split_f != (s.xlo, s.xhi) {
            self.split_f = (s.xlo, s.xhi);
            let f = [s.xlo as f64, s.xhi as f64];
            for sp in &mut self.split {
                sp.set(3, &f, 3, Topology::Complementary, self.sr as f64);
            }
        }
    }

    /// The step at clock beat `t` for channel `c`: (level, length) and where in it we are.
    #[inline]
    fn step_at(t: f64, c: usize, s: &GateSet, pats: &Patterns, pat: usize) -> (Step, f32) {
        let q = t / s.step;
        let k = q.floor().max(0.0) as u64;
        let pos = (q - q.floor()) as f32;
        let g = &pats.gate[pat];
        let (n, mut st) = if s.euclid > 0 {
            let n = s.count;
            let i = (k as usize + s.rotate) % n;
            (n, if euclid(i, s.euclid, n) { Step { level: 1.0, len: 1.0 } } else { Step { level: 0.0, len: 1.0 } })
        } else {
            let n = g.count.max(1) as usize;
            let i = k as usize % n;
            (n, if s.stereo && c == 1 { g.r[i] } else { g.l[i] })
        };
        if s.density < 1.0 && hash01(k % n as u64) >= s.density {
            st.level = 0.0;
        }
        (st, pos)
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2], ck: &Tick, s: &GateSet, pats: &Patterns, pat: usize) -> [f32; 2] {
        let x = self.lat.tick(x);
        let vel = 1.0 - s.vel_amt * (1.0 - ck.vel);
        let step_s = s.step * ck.spb / self.sr as f64;
        let mut g = [1.0f32; 2];
        for c in 0..2 {
            let (target, open_s) = if ck.active {
                let (st, pos) = Self::step_at(ck.t, c, s, pats, pat);
                let open = (st.len * s.gate).clamp(0.0, 1.0);
                (if pos < open { st.level * vel } else { 0.0 }, open as f64 * step_s)
            } else {
                (1.0, step_s)
            };
            // attack and release: 1 ms … half the open time
            let ms = 1.0 + s.shape * (0.5 * open_s as f32 * 1000.0).max(0.0);
            let k = 1.0 - (-1.0 / (ms * 0.001 * self.sr)).exp();
            self.env[c] = flush(self.env[c] + (target - self.env[c]) * k);
            g[c] = s.floor + (1.0 - s.floor) * self.env[c];
        }
        self.meter = g;
        for p in 0..4 {
            self.w[p] = approach(self.w[p], if p == s.band { 1.0 } else { 0.0 }, self.w_step);
        }
        if self.w[0] >= 1.0 {
            return [x[0] * g[0], x[1] * g[1]];
        }
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            let mut b = [0.0f64; MAX_BANDS];
            self.split[c].split(x[c] as f64, &mut b);
            for p in 1..4 {
                let w = (self.w[0] + self.w[p]).min(1.0);
                y[c] += b[p - 1] as f32 * (1.0 + (g[c] - 1.0) * w);
            }
        }
        y
    }
}
