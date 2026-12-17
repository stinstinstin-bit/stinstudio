//! Expanse's mod bank (the doc's shared bank: Forge, Contour and Gyre get theirs from the same
//! design; this is Expanse's private copy until the suite dedupes it): four LFOs (seven shapes,
//! free or synced to the song), two envelope followers (input, key or wet), two envelopes
//! (triggered by a transient, a note or every beat or bar), an XY pad, four macros and 50
//! routes (source → any of [`MOD_TARGETS`] rows, ± amount of the row's knob travel).
//!
//! Runs at control rate (every `CTL` samples on the absolute sample counter), so it does not
//! depend on the block size. Drawn LFO curves need the studio's curve editor (Plugging in).

use std::f64::consts::TAU;

use super::super::kit::{choice, from_normalized, to_normalized};
use super::params::{idx, LFO_SYNC_BEATS, MOD_TARGETS, PARAMS, ROUTES, SLOTS};

/// What the bank hears over one control period.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sense {
    pub input_pk: f32,
    pub key_pk: f32,
    pub wet_pk: f32,
    /// A note-on fell in this period.
    pub note: bool,
    /// Song position at the period's start (beats) and tempo.
    pub beat: f64,
    pub bpm: f64,
    pub playing: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Env {
    stage: u8,
    t: f32,
    v: f32,
    armed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ModBank {
    sr: f32,
    dt: f32,
    phase: [f64; 4],
    cycle: [i64; 4],
    held: [f32; 4],
    walk: [(f32, f32); 4],
    seed: u32,
    fol: [f32; 2],
    env: [Env; 2],
    last_beat: f64,
    /// current source values, indexed like `MOD_SOURCES` (0 = Off)
    src: [f32; 15],
}

impl Default for ModBank {
    fn default() -> Self {
        ModBank {
            sr: 48_000.0,
            dt: 0.0,
            phase: [0.0; 4],
            cycle: [-1; 4],
            held: [0.0; 4],
            walk: [(0.0, 0.0); 4],
            seed: 0x1234_5678,
            fol: [0.0; 2],
            env: [Env::default(); 2],
            last_beat: f64::NAN,
            src: [0.0; 15],
        }
    }
}

fn lcg(s: &mut u32) -> f32 {
    *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*s >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

impl ModBank {
    pub fn prepare(&mut self, sr: f32, ctl: usize) {
        *self = ModBank { sr, dt: ctl as f32 / sr, ..ModBank::default() };
    }

    pub fn reset(&mut self) {
        let (sr, dt) = (self.sr, self.dt);
        *self = ModBank { sr, dt, ..ModBank::default() };
    }

    /// Whether any route is live (a source and a non-zero amount).
    pub fn any_route(v: &[f32; SLOTS]) -> bool {
        (0..ROUTES).any(|r| {
            let b = idx::ROUTE0 + 3 * r;
            choice(v[b], 15) != 0 && v[b + 2].abs() > 1e-4
        })
    }

    /// Advances every source by one control period.
    pub fn advance(&mut self, v: &[f32; SLOTS], s: &Sense) {
        let dt = self.dt;
        // LFOs
        let lfo_rows = [idx::LFO1_SHAPE, idx::LFO2_SHAPE, idx::LFO3_SHAPE, idx::LFO4_SHAPE];
        for (i, &b) in lfo_rows.iter().enumerate() {
            let shape = choice(v[b], 7);
            let rate = v[b + 1].max(0.001) as f64;
            let sync = choice(v[b + 2], LFO_SYNC_BEATS.len());
            let off = v[b + 3] as f64 / 360.0;
            let ph = if sync > 0 && s.playing {
                s.beat / LFO_SYNC_BEATS[sync] + off
            } else {
                self.phase[i] += rate * dt as f64;
                self.phase[i] -= self.phase[i].floor();
                self.phase[i] + off
            };
            let cyc = ph.floor() as i64;
            let p = (ph - ph.floor()) as f32;
            if cyc != self.cycle[i] {
                self.cycle[i] = cyc;
                self.held[i] = lcg(&mut self.seed);
                self.walk[i] = (self.walk[i].1, self.held[i]);
            }
            self.src[1 + i] = match shape {
                0 => (TAU as f32 * p).sin(),
                1 => 1.0 - 4.0 * (p - 0.5).abs(),
                2 => 2.0 * p - 1.0,
                3 => 1.0 - 2.0 * p,
                4 => {
                    if p < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                5 => self.held[i],
                _ => {
                    let (a, b) = self.walk[i];
                    let u = 0.5 - 0.5 * (std::f32::consts::PI * p).cos();
                    a + (b - a) * u
                }
            };
        }
        // followers
        let fol_rows = [idx::FOL1_SRC, idx::FOL2_SRC];
        for (i, &b) in fol_rows.iter().enumerate() {
            let pk = match choice(v[b], 3) {
                0 => s.input_pk,
                1 => s.key_pk,
                _ => s.wet_pk,
            };
            let t = if pk > self.fol[i] { v[b + 1] } else { v[b + 2] };
            let k = 1.0 - (-dt / (t.max(0.05) * 0.001)).exp();
            self.fol[i] += (pk - self.fol[i]) * k;
            self.src[5 + i] = (self.fol[i] * v[b + 3] / 100.0).clamp(0.0, 1.0);
        }
        // envelopes
        let beat_cross =
            |div: f64| -> bool { s.playing && self.last_beat.is_finite() && (s.beat / div).floor() > (self.last_beat / div).floor() };
        let env_rows = [idx::ENV1_TRIG, idx::ENV2_TRIG];
        for (i, &b) in env_rows.iter().enumerate() {
            let thr = 10f32.powf(v[b + 4] / 20.0);
            let trig = match choice(v[b], 4) {
                0 => {
                    let above = s.input_pk > thr;
                    let t = above && self.env[i].armed;
                    if above {
                        self.env[i].armed = false;
                    } else if s.input_pk < thr * 0.5 {
                        self.env[i].armed = true;
                    }
                    t
                }
                1 => s.note,
                2 => beat_cross(1.0),
                _ => beat_cross(4.0),
            };
            let e = &mut self.env[i];
            if trig {
                e.stage = 1;
                e.t = 0.0;
            }
            let (att, hold, dec) = (v[b + 1].max(0.05) * 0.001, v[b + 2].max(0.0) * 0.001, v[b + 3].max(0.5) * 0.001);
            match e.stage {
                1 => {
                    e.t += dt;
                    e.v = (e.t / att).min(1.0);
                    if e.t >= att {
                        e.stage = 2;
                        e.t = 0.0;
                    }
                }
                2 => {
                    e.v = 1.0;
                    e.t += dt;
                    if e.t >= hold {
                        e.stage = 3;
                    }
                }
                3 => {
                    e.v *= (-dt / (dec / 4.6)).exp();
                    if e.v < 1e-4 {
                        e.v = 0.0;
                        e.stage = 0;
                    }
                }
                _ => e.v = 0.0,
            }
            self.src[7 + i] = e.v;
        }
        self.last_beat = s.beat;
        self.src[9] = v[idx::XY_X] / 100.0;
        self.src[10] = v[idx::XY_Y] / 100.0;
        for m in 0..4 {
            self.src[11 + m] = v[idx::MACRO1 + m] / 100.0;
        }
    }

    /// Source value `i` (as `MOD_SOURCES`).
    pub fn source(&self, i: usize) -> f32 {
        self.src.get(i).copied().unwrap_or(0.0)
    }

    /// `out` = `v` with every live route applied (in knob travel, clamped to each row).
    pub fn apply(&self, v: &[f32; SLOTS], out: &mut [f32; SLOTS]) {
        out.copy_from_slice(v);
        for r in 0..ROUTES {
            let b = idx::ROUTE0 + 3 * r;
            let s = choice(v[b], 15);
            let amt = v[b + 2] / 100.0;
            if s == 0 || amt.abs() < 1e-4 {
                continue;
            }
            let t = MOD_TARGETS[choice(v[b + 1], MOD_TARGETS.len())];
            let d = &PARAMS[t];
            let n = to_normalized(d, out[t]) + amt * self.src[s];
            out[t] = from_normalized(d, n.clamp(0.0, 1.0));
        }
    }
}
