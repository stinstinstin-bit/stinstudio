//! **Room**: realistic rooms, halls, plates, chambers, springs, ambience, cathedrals, gated
//! rooms and early reflections alone, in three eras (VintageVerb, Pro-R 2, Dragonfly jobs).
//!
//! ```text
//! in ─ line ─┬─ early reflections (velvet taps, distance, diffusion, tone) ───────────────┐
//!            └─ attack smear ─ diffusers ─┬─ 16-line tank (Decay EQ, motion type) ─────────┼─ gate (Gated) ─ era ─ out
//!                                         └─ spring: dispersive all-pass chain in a loop ──┘
//! ```
//!
//! - **SIZE** scales the line lengths and the early span (×0.35 … ×2.5); **DECAY** is the mid
//!   RT60 (0.1–30 s, or in beats: "Tails in bars", following tempo changes); **CHARACTER** is
//!   clean → lively (motion depth, early level); **TONE** dark → bright (the highs' decay and
//!   crossover). Bass multiply and crossover set the low shelf; the Decay EQ's six bands scale
//!   their own band's RT60 (Pro-R 2's decay-rate EQ).
//! - **Distance** moves the source: more pre-delay, less and darker early energy, more late.
//! - **Eras**: Clean; Dark 70s (darker tail, low-passed, slightly saturated wet); Grainy 80s
//!   (brighter, 12-bit and ~25 kHz sample-and-hold on the wet).
//! - **Motion types**: Smooth, Chorus, Random (random walk), Drift (slow and deep).
//! - **Spring**: a dispersive chain of first-order all-passes (the chirp) in a loop whose length
//!   and dispersion follow Tension, over a small tank. **Gated**: a dense tank cut by a gate that
//!   holds open while the input plays and for Gate time after it. **Early only**: no tail.

use std::f32::consts::PI;

use super::super::super::flush;
use super::super::super::shared::delayline::DelayLine;
use super::super::super::shared::fdn::{Decay, Fdn, LINES};
use super::super::kit::choice;
use super::params::{idx, ROOMS, SLOTS};
use super::Ctl;

const ER_TAPS: usize = 24;
const MAX_SCALE: f32 = 2.5;
const MIN_SCALE: f32 = 0.35;
const IN_LINE_S: f32 = 1.0;
const SPRING_STAGES: usize = 24;

#[derive(Clone, Copy, Debug)]
pub struct AlgoDef {
    /// shortest and longest tank line at Size 50 % (ms)
    pub lines: (f32, f32),
    pub er_ms: f32,
    pub er_level: f32,
    /// input diffusion
    pub diff: f32,
    pub late: f32,
    pub mod_ms: f32,
    pub attack_ms: f32,
    /// the highs' RT60 as a share of the mids'
    pub hf: f32,
    pub spring: bool,
    pub gated: bool,
}

const fn algo(lines: (f32, f32), er_ms: f32, er_level: f32, diff: f32, late: f32, mod_ms: f32, attack_ms: f32, hf: f32) -> AlgoDef {
    AlgoDef { lines, er_ms, er_level, diff, late, mod_ms, attack_ms, hf, spring: false, gated: false }
}

/// The nine algorithms, in [`ROOMS`] order (Classic v2 is the compat voice, not here).
pub const ALGOS: [AlgoDef; 9] = [
    algo((7.0, 31.0), 45.0, 0.7, 0.55, 0.9, 0.4, 0.0, 0.5),
    algo((23.0, 97.0), 110.0, 0.45, 0.65, 1.0, 0.6, 5.0, 0.45),
    algo((11.0, 47.0), 0.0, 0.0, 0.75, 1.0, 0.5, 0.0, 0.75),
    algo((12.0, 55.0), 60.0, 0.8, 0.7, 0.95, 0.3, 0.0, 0.6),
    AlgoDef { spring: true, ..algo((9.0, 33.0), 0.0, 0.0, 0.5, 0.35, 0.3, 0.0, 0.5) },
    algo((5.0, 23.0), 35.0, 1.0, 0.5, 0.6, 0.3, 0.0, 0.5),
    algo((40.0, 150.0), 180.0, 0.4, 0.7, 1.0, 0.7, 40.0, 0.4),
    AlgoDef { gated: true, ..algo((11.0, 47.0), 20.0, 0.6, 0.7, 1.0, 0.3, 0.0, 0.7) },
    algo((5.0, 23.0), 90.0, 1.2, 0.5, 0.0, 0.2, 0.0, 0.5),
];
const _: () = assert!(ALGOS.len() + 1 == ROOMS.len());

/// Index of the gated and early-only algorithms.
pub const GATED: usize = 7;
pub const EARLY_ONLY: usize = 8;

const DIFF_MS: [f32; 4] = [3.13, 4.71, 7.93, 11.27];

struct Allpass {
    line: DelayLine,
    d: usize,
}

impl Allpass {
    fn new(sr: f32, ms: f32) -> Self {
        let d = ((ms / 1000.0 * sr) as usize).max(1);
        Allpass { line: DelayLine::new(d + 2), d }
    }
    #[inline]
    fn tick(&mut self, x: f32, g: f32) -> f32 {
        let z = self.line.tap(self.d);
        let y = -g * x + z;
        self.line.push(flush(x + g * y));
        y
    }
}

/// One spring: a loop of a delay, a dispersive all-pass chain and a low-pass.
struct Spring {
    line: DelayLine,
    ap: [(f32, f32); SPRING_STAGES],
    lp: f32,
    out: f32,
}

impl Spring {
    fn new(sr: f32) -> Self {
        Spring { line: DelayLine::new((0.1 * sr) as usize + 8), ap: [(0.0, 0.0); SPRING_STAGES], lp: 0.0, out: 0.0 }
    }
    /// `a`: dispersion coefficient; `d`: loop length (samples); `g`: loop gain; `lpk`: the loop
    /// low-pass coefficient; `frz`: lossless share.
    #[inline]
    fn tick(&mut self, x: f32, a: f32, d: f32, g: f32, lpk: f32, frz: f32) -> f32 {
        let fbk = self.line.read_lin(d);
        let mut v = x + fbk * g;
        // first-order all-passes: y = a·x + x1 − a·y1
        for s in self.ap.iter_mut() {
            let y = a * v + s.0 - a * s.1;
            s.0 = v;
            s.1 = flush(y);
            v = y;
        }
        self.lp = flush(self.lp + (v - self.lp) * lpk);
        let w = self.lp + (v - self.lp) * frz;
        let w = super::super::super::shared::fdn::soft_limit(w);
        self.line.push(w);
        self.out = w;
        w
    }
    fn clear(&mut self) {
        self.line.clear();
        self.ap = [(0.0, 0.0); SPRING_STAGES];
        self.lp = 0.0;
        self.out = 0.0;
    }
}

/// A linear 50 ms ramp toward on (1) or off (0).
#[inline]
fn ramp(x: f32, on: bool, step: f32) -> f32 {
    if on {
        (x + step).min(1.0)
    } else {
        (x - step).max(0.0)
    }
}

pub struct Room {
    sr: f32,
    inl: [DelayLine; 2],
    er_pos: [[f32; ER_TAPS]; 2],
    er_g: [[f32; ER_TAPS]; 2],
    er_lvl: f32,
    er_lp: [f32; 2],
    er_k: f32,
    er_diff: [[Allpass; 2]; 2],
    er_dg: f32,
    smear: [(f32, f32); 4],
    smear_n: usize,
    // the late input's taps before an algorithm change, faded out over 50 ms
    smear_old: ([(f32, f32); 4], usize),
    smear_xf: f32,
    xf_step: f32,
    diff_tgt: f32,
    /// sends into the tank and the springs: they ramp in, so an empty path never starts on a step
    tank_feed: f32,
    sp_feed: f32,
    k_glide: f32,
    late_at: f32,
    diff: [[Allpass; 4]; 2],
    diff_g: f32,
    tank: Fdn,
    late: f32,
    norm: f32,
    spring: [Spring; 2],
    sp_a: f32,
    sp_d: [f32; 2],
    sp_g: f32,
    sp_lpk: f32,
    sp_frz: f32,
    // gate
    gate_env: f32,
    gate_left: u32,
    gate_hold: u32,
    gate_g: f32,
    gate_k_env: f32,
    gate_k_open: f32,
    gate_k_close: f32,
    // era
    era: usize,
    era_lp: [[f32; 2]; 2],
    era_k: f32,
    hold_ph: f32,
    hold_step: f32,
    held: [f32; 2],
    // input gain (freeze)
    in_gain: f32,
    in_tgt: f32,
    k_in: f32,
    // applied
    algo: usize,
    scale: f32,
    distance: f32,
    frozen: bool,
    clearing: usize,
    last_decay: Decay,
    last_len: [f32; LINES],
    last_er: (usize, f32, f32),
}

impl Room {
    pub fn new(sr: f32) -> Self {
        let n = (IN_LINE_S * sr) as usize + 8;
        let mk = |sc: f32| std::array::from_fn(|i| Allpass::new(sr, DIFF_MS[i] * sc));
        Room {
            sr,
            inl: [DelayLine::new(n), DelayLine::new(n)],
            er_pos: [[2.0; ER_TAPS]; 2],
            er_g: [[0.0; ER_TAPS]; 2],
            er_lvl: 0.0,
            er_lp: [0.0; 2],
            er_k: 1.0,
            er_diff: [[Allpass::new(sr, 1.7), Allpass::new(sr, 2.9)], [Allpass::new(sr, 1.9), Allpass::new(sr, 3.3)]],
            er_dg: 0.0,
            smear: [(2.0, 0.0); 4],
            smear_n: 1,
            smear_old: ([(2.0, 0.0); 4], 1),
            smear_xf: 1.0,
            xf_step: 1.0 / (0.05 * sr),
            diff_tgt: 0.6,
            tank_feed: 1.0,
            sp_feed: 0.0,
            k_glide: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            late_at: 2.0,
            diff: [mk(1.0), mk(1.07)],
            diff_g: 0.6,
            tank: Fdn::new(sr, 0.4),
            late: 1.0,
            norm: 1.0,
            spring: [Spring::new(sr), Spring::new(sr)],
            sp_a: -0.6,
            sp_d: [1000.0; 2],
            sp_g: 0.0,
            sp_lpk: 1.0,
            sp_frz: 0.0,
            gate_env: 0.0,
            gate_left: 0,
            gate_hold: 0,
            gate_g: 0.0,
            gate_k_env: 1.0 - (-1.0 / (0.05 * sr)).exp(),
            gate_k_open: 1.0 - (-1.0 / (0.001 * sr)).exp(),
            gate_k_close: 1.0 - (-1.0 / (0.012 * sr)).exp(),
            era: 0,
            era_lp: [[0.0; 2]; 2],
            era_k: 1.0,
            hold_ph: 0.0,
            hold_step: 1.0,
            held: [0.0; 2],
            in_gain: 1.0,
            in_tgt: 1.0,
            k_in: 1.0,
            algo: usize::MAX,
            scale: 1.0,
            distance: 0.0,
            frozen: false,
            clearing: 0,
            last_decay: Decay { t_mid: -1.0, ..Decay::default() },
            last_len: [0.0; LINES],
            last_er: (usize::MAX, 0.0, 0.0),
        }
    }

    fn def(&self) -> &AlgoDef {
        &ALGOS[self.algo.min(ALGOS.len() - 1)]
    }

    /// The decay (mid RT60, s) the settings ask for: seconds, or beats at the tempo.
    pub fn decay_s(v: &[f32; SLOTS], bpm: f64) -> f32 {
        if choice(v[idx::ROOM_DECAY_UNIT], 2) == 1 {
            (v[idx::ROOM_DECAY_BEATS] as f64 * 60.0 / bpm.max(1.0)).clamp(0.1, 30.0) as f32
        } else {
            v[idx::ROOM_DECAY].clamp(0.1, 30.0)
        }
    }

    fn line_ms(d: &AlgoDef, k: usize) -> f32 {
        let (a, b) = d.lines;
        let t = k as f32 / (LINES - 1) as f32;
        let jitter = 1.0 + 0.06 * ((k as f32 * 0.618_034).fract() - 0.5);
        a * (b / a).powf(t) * jitter
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        let sr = self.sr;
        if cx.discrete_ok {
            let algo = choice(v[idx::ROOM_ALGO], ALGOS.len() + 1).min(ALGOS.len() - 1);
            if algo != self.algo && !cx.snap {
                self.smear_old = (self.smear, self.smear_n);
                self.smear_xf = 0.0;
            }
            self.algo = algo;
            self.era = choice(v[idx::ROOM_ERA], 3);
        }
        let d = *self.def();
        self.tank.set_active(if cx.eco { 8 } else { LINES });
        self.scale = MIN_SCALE * (MAX_SCALE / MIN_SCALE).powf(v[idx::ROOM_SIZE] / 100.0);
        let ch = v[idx::ROOM_CHARACTER] / 100.0;
        let tone = (v[idx::ROOM_TONE] / 100.0).clamp(-1.0, 1.0);
        self.distance = v[idx::ROOM_DISTANCE] / 100.0;
        let dist_pre = self.distance * 0.03 * sr;
        // early reflections: a velvet pattern per channel over the span
        let er_len = d.er_ms * self.scale / 1000.0 * sr;
        let key = (self.algo, er_len, dist_pre);
        if key != self.last_er {
            self.last_er = key;
            for c in 0..2 {
                let mut s = 0x9E37_79B9u32 ^ (c as u32 + 1).wrapping_mul(0x85EB_CA6B) ^ ((self.algo as u32) << 7);
                let mut sum = 0.0;
                for t in 0..ER_TAPS {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    let r1 = (s >> 8) as f32 / (1u32 << 24) as f32;
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    let r2 = (s >> 8) as f32 / (1u32 << 24) as f32;
                    let pos = (t as f32 + r1) / ER_TAPS as f32;
                    self.er_pos[c][t] = 2.0 + dist_pre + pos * er_len;
                    let g = (-2.3 * pos).exp();
                    self.er_g[c][t] = if r2 < 0.5 { -g } else { g };
                    sum += g * g;
                }
                let n = if sum > 0.0 { 1.0 / sum.sqrt() } else { 0.0 };
                for g in self.er_g[c].iter_mut() {
                    *g *= n;
                }
            }
        }
        self.er_lvl = d.er_level * v[idx::ROOM_EARLY] / 100.0 * (1.0 - 0.6 * self.distance) * (0.7 + 0.6 * ch);
        let er_fc = (3000.0 * 2f32.powf(tone * 1.5) * (1.0 - 0.6 * self.distance)).clamp(500.0, sr * 0.45);
        self.er_k = 1.0 - (-2.0 * PI * er_fc / sr).exp();
        self.er_dg = 0.65 * v[idx::ROOM_EDIFF] / 100.0;
        // attack smear and the late input's place
        let att = (d.attack_ms + v[idx::ROOM_ATTACK] * 2.0) / 1000.0 * sr;
        self.late_at = 2.0 + dist_pre + d.er_ms.min(20.0) * 0.25 / 1000.0 * sr;
        if att > 1.0 {
            self.smear_n = 4;
            let mut e = 0.0;
            for j in 0..4 {
                let u = (j + 1) as f32 / 4.0;
                self.smear[j] = (self.late_at + att * u, u);
                e += u * u;
            }
            for s in self.smear.iter_mut() {
                s.1 /= e.sqrt();
            }
        } else {
            self.smear_n = 1;
            self.smear[0] = (self.late_at, 1.0);
        }
        let ld = v[idx::ROOM_LDIFF] / 100.0;
        self.diff_tgt = d.diff * (0.4 + 0.6 * ld);
        if cx.snap {
            self.diff_g = self.diff_tgt;
            self.tank_feed = if d.late > 0.0 { 1.0 } else { 0.0 };
            self.sp_feed = if d.spring { 1.0 } else { 0.0 };
        }
        self.tank.set_density(0.55 + 0.45 * ld);
        // the tank
        let mut ms = [0.0f32; LINES];
        for (k, m) in ms.iter_mut().enumerate() {
            *m = Self::line_ms(&d, k) * self.scale;
        }
        self.tank.set_lengths(&ms);
        if cx.snap {
            self.tank.snap();
        }
        let t_mid = Self::decay_s(v, cx.bpm);
        let era_hf = match self.era {
            1 => 0.6,
            2 => 1.1,
            _ => 1.0,
        };
        let hf_ratio = (d.hf * if tone < 0.0 { 1.0 + 0.5 * tone } else { 1.0 + 0.8 * tone } * era_hf).clamp(0.08, 1.2);
        let dec = Decay {
            t_low: t_mid * v[idx::ROOM_BASS] * v[idx::DEQ1],
            t_mid,
            t_high: t_mid * hf_ratio * v[idx::DEQ6],
            x_low: v[idx::ROOM_BASS_X],
            x_high: v[idx::ROOM_HI_X] * 2f32.powf(tone * 0.5),
            eq: [v[idx::DEQ2], v[idx::DEQ3], v[idx::DEQ4], v[idx::DEQ5]],
        };
        if dec != self.last_decay || *self.tank.lengths_samples() != self.last_len {
            self.tank.set_decay(&dec);
            self.last_decay = dec;
            self.last_len = *self.tank.lengths_samples();
        }
        // motion
        let (rate, rnd, depth_x) = match choice(v[idx::ROOM_MOTION], 4) {
            0 => (0.5, 0.0, 1.0),
            1 => (1.6, 0.0, 1.6),
            2 => (0.8, 1.0, 1.2),
            _ => (0.12, 0.5, 2.0),
        };
        let era_mod = if self.era == 1 { 1.5 } else { 1.0 };
        self.tank.set_mod(d.mod_ms * (0.2 + 1.6 * ch) * depth_x * era_mod, rate, rnd);
        self.late = d.late * (1.0 + 0.3 * self.distance);
        self.norm = 0.62 * t_mid.max(0.2).powf(-0.3);
        // spring
        if d.spring {
            let t = v[idx::ROOM_SPRING] / 100.0;
            self.sp_a = -(0.45 + 0.35 * t);
            let dms = 45.0 - 25.0 * t;
            self.sp_d = [dms / 1000.0 * sr, dms * 1.13 / 1000.0 * sr];
            self.sp_g = 10f32.powf(-3.0 * (dms / 1000.0) / t_mid);
            self.sp_lpk = 1.0 - (-2.0 * PI * (4500.0 * 2f32.powf(tone)).min(sr * 0.45) / sr).exp();
        }
        // gate
        self.gate_hold = (v[idx::ROOM_GATE_HOLD] * 0.001 * sr) as u32;
        // era colour
        self.era_k = 1.0 - (-2.0 * PI * 5500.0f32.min(sr * 0.45) / sr).exp();
        self.hold_step = (25_000.0 / sr).min(1.0);
        // freeze
        self.frozen = cx.freeze;
        self.tank.set_lossless(cx.freeze);
        self.sp_frz = if cx.freeze { 1.0 } else { 0.0 };
        self.in_tgt = if cx.freeze {
            if cx.freeze_add {
                0.5
            } else {
                0.0
            }
        } else {
            1.0
        };
        self.k_in = 1.0 - (-1.0 / (cx.freeze_fade_s.max(0.001) * sr)).exp();
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        self.in_gain += (self.in_tgt - self.in_gain) * self.k_in;
        let (xl, xr) = if self.clearing > 0 {
            self.clearing -= 1;
            (0.0, 0.0)
        } else {
            (xl * self.in_gain, xr * self.in_gain)
        };
        self.inl[0].push(xl);
        self.inl[1].push(xr);
        let d = *self.def();
        let mut er = [0.0f32; 2];
        let mut late_in = [0.0f32; 2];
        for c in 0..2 {
            if self.er_lvl > 0.0 {
                let mut s = 0.0;
                for t in 0..ER_TAPS {
                    s += self.inl[c].read_lin(self.er_pos[c][t]) * self.er_g[c][t];
                }
                if self.er_dg > 0.0 {
                    for ap in self.er_diff[c].iter_mut() {
                        s = ap.tick(s, self.er_dg);
                    }
                }
                self.er_lp[c] = flush(self.er_lp[c] + (s - self.er_lp[c]) * self.er_k);
                er[c] = self.er_lp[c] * self.er_lvl;
            }
            let mut x = 0.0;
            for j in 0..self.smear_n {
                x += self.inl[c].read_lin(self.smear[j].0) * self.smear[j].1;
            }
            if self.smear_xf < 1.0 {
                let (taps, n) = &self.smear_old;
                let mut o = 0.0;
                for (at, g) in taps[..*n].iter() {
                    o += self.inl[c].read_lin(*at) * g;
                }
                x = o + (x - o) * self.smear_xf;
            }
            for ap in self.diff[c].iter_mut() {
                x = ap.tick(x, self.diff_g);
            }
            late_in[c] = x;
        }
        if self.smear_xf < 1.0 {
            self.smear_xf = (self.smear_xf + self.xf_step).min(1.0);
        }
        if self.diff_g != self.diff_tgt {
            self.diff_g += (self.diff_tgt - self.diff_g) * self.k_glide;
            if (self.diff_g - self.diff_tgt).abs() < 1e-5 {
                self.diff_g = self.diff_tgt;
            }
        }
        let (mut l, mut r) = (0.0, 0.0);
        let tank_on = d.late > 0.0;
        if tank_on || self.tank_feed > 0.0 || self.tank.clearing() {
            self.tank_feed = ramp(self.tank_feed, tank_on, self.xf_step);
            if self.tank_feed <= 0.0 && !tank_on && !self.tank.clearing() {
                self.tank.start_clear();
            }
            let f = self.tank_feed;
            let (tl, tr) = self.tank.tick(late_in[0] * f, late_in[1] * f);
            l = tl * self.late * self.norm;
            r = tr * self.late * self.norm;
        }
        if d.spring || self.sp_feed > 0.0 {
            self.sp_feed = ramp(self.sp_feed, d.spring, self.xf_step);
            let a = self.sp_a;
            let f = 0.5 * self.sp_feed;
            let sl = self.spring[0].tick(late_in[0] * f, a, self.sp_d[0], self.sp_g, self.sp_lpk, self.sp_frz);
            let sr_ = self.spring[1].tick(late_in[1] * f, a, self.sp_d[1], self.sp_g, self.sp_lpk, self.sp_frz);
            if d.spring {
                l += sl * 0.8;
                r += sr_ * 0.8;
            }
            if self.sp_feed <= 0.0 {
                for s in self.spring.iter_mut() {
                    s.clear();
                }
            }
        }
        l += er[0];
        r += er[1];
        if d.gated {
            let pk = xl.abs().max(xr.abs());
            self.gate_env = if pk > self.gate_env { pk } else { flush(self.gate_env + (pk - self.gate_env) * self.gate_k_env) };
            if self.gate_env > 0.0158 {
                self.gate_left = self.gate_hold;
                self.gate_g += (1.0 - self.gate_g) * self.gate_k_open;
            } else if self.gate_left > 0 {
                self.gate_left -= 1;
                self.gate_g += (1.0 - self.gate_g) * self.gate_k_open;
            } else {
                self.gate_g = flush(self.gate_g * (1.0 - self.gate_k_close));
            }
            l *= self.gate_g;
            r *= self.gate_g;
        }
        match self.era {
            1 => {
                let k = self.era_k;
                let mut y = [l, r];
                for (c, y) in y.iter_mut().enumerate() {
                    let a = flush(self.era_lp[c][0] + (*y - self.era_lp[c][0]) * k);
                    let b = flush(self.era_lp[c][1] + (a - self.era_lp[c][1]) * k);
                    self.era_lp[c] = [a, b];
                    *y = (1.2 * b).tanh() / 1.2;
                }
                l = y[0];
                r = y[1];
            }
            2 => {
                self.hold_ph += self.hold_step;
                if self.hold_ph >= 1.0 {
                    self.hold_ph -= 1.0;
                    const Q: f32 = 2048.0;
                    self.held = [(l * Q).round() / Q, (r * Q).round() / Q];
                }
                l = self.held[0];
                r = self.held[1];
            }
            _ => {}
        }
        (l, r)
    }

    pub fn start_clear(&mut self) {
        self.tank.start_clear();
        let longest = self.er_pos.iter().flatten().fold(0.0f32, |m, v| m.max(*v)).max(self.smear[self.smear_n - 1].0);
        self.clearing = (longest as usize + 8).max(self.tank.longest_line() as usize).max(self.sr as usize / 10);
        for s in self.spring.iter_mut() {
            s.clear();
        }
    }

    pub fn clear(&mut self) {
        for l in self.inl.iter_mut() {
            l.clear();
        }
        for ap in self.diff.iter_mut().flatten().chain(self.er_diff.iter_mut().flatten()) {
            ap.line.clear();
        }
        self.tank.clear();
        for s in self.spring.iter_mut() {
            s.clear();
        }
        self.er_lp = [0.0; 2];
        self.era_lp = [[0.0; 2]; 2];
        self.held = [0.0; 2];
        self.hold_ph = 0.0;
        self.gate_env = 0.0;
        self.gate_left = 0;
        self.gate_g = 0.0;
        self.in_gain = self.in_tgt;
        self.clearing = 0;
        self.smear_xf = 1.0;
        self.diff_g = self.diff_tgt;
        let d = *self.def();
        self.tank_feed = if d.late > 0.0 { 1.0 } else { 0.0 };
        self.sp_feed = if d.spring { 1.0 } else { 0.0 };
    }

    /// The decay the tank is designed for (the Decay EQ included).
    pub fn design_rt60(&self, f: f32) -> f32 {
        self.tank.design_rt60(f)
    }

    pub fn tail_s(&self) -> Option<f32> {
        if self.frozen {
            return None;
        }
        let d = self.def();
        let er = self.er_pos.iter().flatten().fold(0.0f32, |m, v| m.max(*v)) / self.sr;
        let pre = self.smear[self.smear_n - 1].0 / self.sr;
        if self.algo == EARLY_ONLY {
            return Some(er + 0.05);
        }
        if d.gated {
            return Some(pre + self.gate_hold as f32 / self.sr + 0.15 + 0.05);
        }
        let mut rt = self.tank.decay().longest();
        if d.spring {
            rt = rt.max(self.tank.decay().t_mid);
        }
        Some(pre.max(er) + 1.5 * rt + 0.05)
    }
}
