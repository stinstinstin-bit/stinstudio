//! Filter mode: one or two filters of 36 types (`filters.rs`), in series or parallel (Morph
//! balances the two in parallel), moved by an LFO (synced or free Hz; sine, triangle, saws,
//! square, S&H, or the current pattern's drawn Filter curve; stereo phase) and an envelope
//! follower (own input or the sidechain), with pre-drive and a smooth clip after.
//!
//! - CUTOFF, MOVE (LFO depth, ±5 octaves) and FOLLOW (±6 octaves at full level) add in
//!   octaves; the cutoff is clamped to 20 Hz–20 kHz.
//! - Stopped or untriggered (Sync), the movement glides to rest (20 ms) and CUTOFF alone stays.
//! - A type change dips the filter to dry and back over 5 ms each way; Eco updates a moving
//!   cutoff every 8 samples instead of every sample.
//! - The old engine Filter plays as the compat voice "Classic" (`compat.rs`).

use super::clock::Tick;
use super::data::{self, Patterns};
use super::filters::{soft_clip, FilterCore};
use super::params::*;
use super::util::{approach, k_ms, Env, Lat};
use crate::dsp::suite::kit::choice;

#[derive(Clone, Copy, Debug, Default)]
pub struct FilterSet {
    pub t1: usize,
    pub f1: f32,
    pub r1: f32,
    pub drive: f32,
    pub move_oct: f32,
    pub rate: f64,
    pub hz: f32,
    pub shape: usize,
    pub stereo: f32,
    pub follow_oct: f32,
    pub env_att: f32,
    pub env_rel: f32,
    pub sidechain: bool,
    pub second: bool,
    pub t2: usize,
    pub f2: f32,
    pub r2: f32,
    pub parallel: bool,
    pub morph: f32,
    pub clip: bool,
    pub eco: bool,
}

impl FilterSet {
    pub fn from(v: &[f32; N]) -> Self {
        FilterSet {
            t1: choice(v[idx::FI_TYPE], FILTER_TYPES.len()),
            f1: v[idx::FI_CUTOFF],
            r1: v[idx::FI_RES] / 100.0,
            drive: crate::dsp::db_to_gain(v[idx::FI_DRIVE]),
            move_oct: v[idx::FI_MOVE],
            rate: FILTER_RATE_BEATS[choice(v[idx::FI_RATE], FILTER_RATE_BEATS.len())],
            hz: v[idx::FI_HZ],
            shape: choice(v[idx::FI_SHAPE], LFO_SHAPES.len()),
            stereo: v[idx::FI_STEREO] / 360.0,
            follow_oct: v[idx::FI_FOLLOW],
            env_att: v[idx::FI_EATT],
            env_rel: v[idx::FI_EREL],
            sidechain: choice(v[idx::FI_ESRC], 2) == 1,
            second: v[idx::FI2_ON] >= 0.5,
            t2: choice(v[idx::FI2_TYPE], FILTER_TYPES.len()),
            f2: v[idx::FI2_CUTOFF],
            r2: v[idx::FI2_RES] / 100.0,
            parallel: choice(v[idx::FI_ROUTE], 2) == 1,
            morph: v[idx::FI_MORPH] / 100.0,
            clip: v[idx::FI_CLIP] >= 0.5,
            eco: v[idx::ECO] >= 0.5,
        }
    }
}

pub struct FilterMode {
    core: [[FilterCore; 2]; 2],
    lat: Lat<{ super::draw::LAT }>,
    env: Env,
    env_set: (f32, f32),
    sr: f32,
    frames: u64,
    /// LFO and follower weight (glides to 0 when idle)
    mv: f32,
    k_mv: f32,
    /// type in use, dip gain (wet), whether a dip is running
    types: (usize, usize, bool),
    dip: f32,
    dipping: bool,
    dip_step: f32,
    second_w: f32,
    sh: [(u64, f32); 2],
    cut: [[f32; 2]; 2],
    pub meter_cut: f32,
}

impl Default for FilterMode {
    fn default() -> Self {
        FilterMode {
            core: Default::default(),
            lat: Lat::default(),
            env: Env::default(),
            env_set: (0.0, 0.0),
            sr: 48_000.0,
            frames: 0,
            mv: 0.0,
            k_mv: 1.0,
            types: (usize::MAX, usize::MAX, false),
            dip: 1.0,
            dipping: false,
            dip_step: 1.0,
            second_w: 0.0,
            sh: [(u64::MAX, 0.0); 2],
            cut: [[1000.0; 2]; 2],
            meter_cut: 1000.0,
        }
    }
}

impl FilterMode {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        for a in &mut self.core {
            for c in a.iter_mut() {
                c.prepare(sr);
            }
        }
        self.k_mv = k_ms(20.0, sr);
        self.dip_step = 1.0 / (0.005 * sr);
        self.env_set = (0.0, 0.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        for a in &mut self.core {
            for c in a.iter_mut() {
                c.reset();
            }
        }
        self.lat.reset();
        self.env.reset();
        self.mv = 0.0;
        self.types = (usize::MAX, usize::MAX, false);
        self.dip = 1.0;
        self.dipping = false;
        self.sh = [(u64::MAX, 0.0); 2];
        self.frames = 0;
    }

    pub fn control(&mut self, s: &FilterSet) {
        if self.env_set != (s.env_att, s.env_rel) {
            self.env_set = (s.env_att, s.env_rel);
            self.env.set(s.env_att, s.env_rel, self.sr);
        }
        let want = (s.t1, s.t2, s.second);
        if self.types.0 == usize::MAX {
            self.types = want;
        } else if want != self.types && !self.dipping {
            self.dipping = true;
        }
    }

    #[inline]
    fn lfo(&mut self, c: usize, ph: f64, cycle: u64, s: &FilterSet, pats: &Patterns, pat: usize) -> f32 {
        let p = (ph + c as f64 * s.stereo as f64).rem_euclid(1.0);
        match s.shape {
            5 => {
                let cyc = cycle.wrapping_add(c as u64 * 7919);
                if self.sh[c].0 != cyc {
                    self.sh[c] = (cyc, crate::dsp::filter::lfo_value(5, p as f32, cyc));
                }
                self.sh[c].1
            }
            6 => 2.0 * data::at(pats.lane(pat, L_FILTER), p, 0.0) - 1.0,
            k => crate::dsp::filter::lfo_value(k, p as f32, cycle),
        }
    }

    /// One frame; `key` is the sidechain's mono sample (or the input's when there is none).
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], key: f32, ck: &Tick, s: &FilterSet, pats: &Patterns, pat: usize) -> [f32; 2] {
        let x = self.lat.tick(x);
        let src = if s.sidechain { key } else { 0.5 * (x[0] + x[1]) };
        self.env.tick(src);
        let lvl = self.env.level();
        self.mv += ((if ck.active { 1.0 } else { 0.0 }) - self.mv) * self.k_mv;
        // dip on a type change: down, switch, up
        if self.dipping {
            self.dip = approach(self.dip, 0.0, self.dip_step);
            if self.dip <= 0.0 {
                self.types = (s.t1, s.t2, s.second);
                for a in &mut self.core {
                    for c in a.iter_mut() {
                        c.reset();
                    }
                }
                self.dipping = false;
            }
        } else {
            self.dip = approach(self.dip, 1.0, self.dip_step);
        }
        self.second_w = approach(self.second_w, if self.types.2 { 1.0 } else { 0.0 }, self.dip_step);
        let (ph, cycle) = if s.rate > 0.0 {
            let q = ck.t / s.rate;
            (q.rem_euclid(1.0), q.floor() as i64 as u64)
        } else {
            let q = self.frames as f64 / self.sr as f64 * s.hz as f64;
            (q.rem_euclid(1.0), q.floor() as u64)
        };
        let upd = !s.eco || self.frames % 8 == 0;
        self.frames += 1;
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            if upd {
                let l = self.lfo(c, ph, cycle, s, pats, pat);
                let oct = (s.move_oct * l + s.follow_oct * lvl) * self.mv;
                self.cut[c][0] = (s.f1 * oct.exp2()).clamp(20.0, 20_000.0);
                self.cut[c][1] = (s.f2 * oct.exp2()).clamp(20.0, 20_000.0);
            }
            let mut u = x[c];
            if s.drive > 1.0001 {
                u = (u * s.drive).tanh() / s.drive.sqrt();
            }
            let a = self.core[0][c].tick(self.types.0, u, self.cut[c][0], s.r1);
            let mut o = a;
            if self.second_w > 0.0 {
                let b = if s.parallel {
                    self.core[1][c].tick(self.types.1, u, self.cut[c][1], s.r2)
                } else {
                    self.core[1][c].tick(self.types.1, a, self.cut[c][1], s.r2)
                };
                let both = if s.parallel { a + (b - a) * s.morph } else { b };
                o = a + (both - a) * self.second_w;
            }
            if s.clip {
                o = soft_clip(o);
            }
            y[c] = x[c] + (o - x[c]) * self.dip;
        }
        self.meter_cut = self.cut[0][0];
        y
    }
}
