//! The mod bank: 4 LFOs (7 shapes, free or tempo-synced), 2 envelope followers (input or key),
//! 2 envelopes (triggered by a transient, the key or a note), 4 macros, an XY pad, the played
//! note and its MIDI controllers, and 50 routes from any of them to any continuous row on the
//! [`DEST_IDS`](super::params::DEST_IDS) list.
//!
//! Runs at control rate (one update per [`CTRL`](super::util::CTRL) base samples). A route adds
//! `amount × source` in the row's normalized travel (so 100 % of a bipolar LFO sweeps the
//! whole knob), clamped to the row's range. Deterministic: random shapes draw from a seeded
//! generator that `reset` rewinds.

use super::params::*;
use crate::dsp::shared::noise::Rng;
use crate::dsp::suite::kit::{choice, from_normalized, to_normalized, ParamDef};

/// What the host or the engine tells Forge about MIDI (all optional; `None` / 0 when unknown).
#[derive(Clone, Copy, Debug, Default)]
pub struct Midi {
    /// The note being played (MIDI number).
    pub note: Option<f32>,
    /// Its velocity, 0..1.
    pub velocity: f32,
    pub mod_wheel: f32,
    pub expression: f32,
    pub aftertouch: f32,
    /// Set by a note-on; the next control block's Note-triggered envelopes start from it.
    pub note_on: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Env {
    stage: u8, // 0 idle, 1 attack, 2 decay/sustain, 3 release
    level: f32,
    held: f32,
}

#[derive(Clone, Debug)]
pub struct ModBank {
    ph: [f64; LFOS],
    sh: [f32; LFOS],
    sh_from: [f32; LFOS],
    rng: Rng,
    fol: [f32; FOLLOWERS],
    env: [Env; ENVS],
    fast: f32,
    slow: f32,
    key_env: f32,
    armed: bool,
    key_armed: bool,
    pub midi: Midi,
    /// Source values, indexed like [`MOD_SOURCES`].
    pub src: [f32; MOD_SOURCES.len()],
    /// Whether any route is active (skip the work when none).
    pub any: bool,
}

impl Default for ModBank {
    fn default() -> Self {
        ModBank {
            ph: [0.0; LFOS],
            sh: [0.0; LFOS],
            sh_from: [0.0; LFOS],
            rng: Rng::new(0x5eed_f00d),
            fol: [0.0; FOLLOWERS],
            env: [Env::default(); ENVS],
            fast: 0.0,
            slow: 0.0,
            key_env: 0.0,
            armed: true,
            key_armed: true,
            midi: Midi::default(),
            src: [0.0; MOD_SOURCES.len()],
            any: false,
        }
    }
}

fn lfo_shape(shape: usize, ph: f64, sh: f32, sh_from: f32) -> f32 {
    let p = ph.fract() as f32;
    match shape {
        0 => (std::f32::consts::TAU * p).sin(),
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
        5 => sh,
        _ => {
            // smooth random: cosine glide between successive draws
            let w = 0.5 - 0.5 * (std::f32::consts::PI * p).cos();
            sh_from + (sh - sh_from) * w
        }
    }
}

impl ModBank {
    pub fn reset(&mut self) {
        let midi = self.midi;
        *self = ModBank::default();
        self.midi = Midi { note_on: false, ..midi };
    }

    /// One control block of `n` base samples at `sr`: advance every source. `in_peak` and
    /// `key_peak` are the block's peak levels of the input and the key.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, v: &[f32; N], sr: f32, n: usize, bpm: f64, beat: f64, playing: bool, in_peak: f32, key_peak: f32) {
        let mut any = false;
        for i in 0..ROUTES {
            if v[route(i, R_SRC)] >= 0.5 && v[route(i, R_DST)] >= 0.5 && v[route(i, R_AMT)] != 0.0 {
                any = true;
                break;
            }
        }
        self.any = any;
        let dt = n as f64 / sr.max(1.0) as f64;
        // LFOs
        for i in 0..LFOS {
            let shape = choice(v[lfo(i, LF_SHAPE)], LFO_SHAPES.len());
            let sync = choice(v[lfo(i, LF_SYNC)], LFO_SYNC.len());
            let off = v[lfo(i, LF_PHASE)] as f64 * 0.01;
            let old = self.ph[i];
            if sync > 0 && playing && bpm > 0.0 {
                let beats = LFO_SYNC_BEATS[sync];
                self.ph[i] = (beat / beats + off).rem_euclid(1.0) + old.floor();
                if self.ph[i] < old - 0.5 {
                    self.ph[i] += 1.0;
                }
            } else {
                let hz = if sync > 0 { bpm.max(1.0) / 60.0 / LFO_SYNC_BEATS[sync] } else { v[lfo(i, LF_RATE)] as f64 };
                self.ph[i] = old + hz * dt;
            }
            if self.ph[i].floor() != old.floor() {
                self.sh_from[i] = self.sh[i];
                self.sh[i] = self.rng.white();
            }
            if self.ph[i] > 1e6 {
                self.ph[i] = self.ph[i].fract();
            }
            self.src[1 + i] = lfo_shape(shape, self.ph[i] + if sync > 0 && playing { 0.0 } else { off }, self.sh[i], self.sh_from[i]);
        }
        // followers
        for i in 0..FOLLOWERS {
            let x = if choice(v[fol(i, FO_SRC)], 2) == 1 { key_peak } else { in_peak };
            let ms = if x > self.fol[i] { v[fol(i, FO_ATT)] } else { v[fol(i, FO_REL)] };
            let k = 1.0 - (-(dt as f32) * 1000.0 / ms.max(0.05)).exp();
            self.fol[i] += (x - self.fol[i]) * k;
            if self.fol[i] < 1e-9 {
                self.fol[i] = 0.0;
            }
            let g = super::util::db(v[fol(i, FO_GAIN)]);
            self.src[5 + i] = (self.fol[i] * g).min(1.0);
        }
        // triggers
        let kf = 1.0 - (-(dt as f32) * 1000.0 / 2.0).exp();
        let ks = 1.0 - (-(dt as f32) * 1000.0 / 120.0).exp();
        self.fast += (in_peak - self.fast) * kf;
        self.slow += (in_peak - self.slow) * ks;
        let transient = self.armed && self.fast > 2.0 * self.slow + 1e-3;
        if transient {
            self.armed = false;
        } else if self.fast < 1.2 * self.slow + 1e-4 {
            self.armed = true;
        }
        self.key_env = key_peak.max(self.key_env * 0.9);
        let key_hit = self.key_armed && key_peak > 0.03;
        if key_hit {
            self.key_armed = false;
        } else if key_peak < 0.015 {
            self.key_armed = true;
        }
        let note_hit = self.midi.note_on;
        self.midi.note_on = false;
        // envelopes
        for i in 0..ENVS {
            let trig = choice(v[env(i, EN_TRIG)], ENV_TRIG.len());
            let (hit, held) = match trig {
                0 => (transient, self.slow > 1e-3),
                1 => (key_hit, key_peak > 0.015),
                _ => (note_hit, self.midi.note.is_some()),
            };
            let e = &mut self.env[i];
            if hit {
                e.stage = 1;
            } else if !held && e.stage != 0 && e.stage != 3 && trig != 0 {
                e.stage = 3;
            }
            let rate = |ms: f32| (dt as f32 * 1000.0 / ms.max(0.1)).min(1.0);
            let sus = v[env(i, EN_SUS)] * 0.01;
            match e.stage {
                1 => {
                    e.level += rate(v[env(i, EN_ATT)]);
                    if e.level >= 1.0 {
                        e.level = 1.0;
                        e.stage = 2;
                    }
                }
                2 => {
                    let k = 1.0 - (-(dt as f32) * 1000.0 / v[env(i, EN_DEC)].max(0.1) * 3.0).exp();
                    e.level += (sus - e.level) * k;
                    // transient-triggered envelopes have no gate: they decay, then release
                    if trig == 0 && (e.level - sus).abs() < 1e-3 {
                        e.stage = 3;
                    }
                }
                3 => {
                    let k = 1.0 - (-(dt as f32) * 1000.0 / v[env(i, EN_REL)].max(0.1) * 3.0).exp();
                    e.level -= e.level * k;
                    if e.level < 1e-4 {
                        e.level = 0.0;
                        e.stage = 0;
                    }
                }
                _ => {}
            }
            e.held = e.level;
            self.src[7 + i] = e.level;
        }
        for i in 0..MACROS {
            self.src[9 + i] = v[M_MACRO0 + i] * 0.01;
        }
        self.src[13] = v[M_X] * 0.01;
        self.src[14] = v[M_Y] * 0.01;
        self.src[15] = self.midi.note.map_or(0.0, |n| ((n - 60.0) / 24.0).clamp(-1.0, 1.0));
        self.src[16] = self.midi.velocity.clamp(0.0, 1.0);
        self.src[17] = self.midi.mod_wheel.clamp(0.0, 1.0);
        self.src[18] = self.midi.expression.clamp(0.0, 1.0);
        self.src[19] = self.midi.aftertouch.clamp(0.0, 1.0);
    }

    /// Adds every active route to `eff` (which holds the unmodulated values on entry).
    pub fn apply(&self, v: &[f32; N], eff: &mut [f32; N], table: &[ParamDef], dests: &[usize; DEST_IDS.len()]) {
        if !self.any {
            return;
        }
        for i in 0..ROUTES {
            let s = choice(v[route(i, R_SRC)], MOD_SOURCES.len());
            let d = choice(v[route(i, R_DST)], DEST_IDS.len());
            let a = v[route(i, R_AMT)] * 0.01;
            if s == 0 || d == 0 || a == 0.0 {
                continue;
            }
            let row = dests[d];
            let def = &table[row];
            let n = to_normalized(def, eff[row]) + a * self.src[s];
            eff[row] = from_normalized(def, n.clamp(0.0, 1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lfo_routes_sweep_their_target() {
        let t = table();
        let mut v = defaults();
        v[route(0, R_SRC)] = 1.0; // LFO 1
        v[route(0, R_DST)] = DEST_IDS.iter().position(|d| *d == "mix").unwrap() as f32;
        v[route(0, R_AMT)] = 50.0;
        v[lfo(0, LF_RATE)] = 2.0;
        let mut m = ModBank::default();
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for _ in 0..1500 {
            m.update(&v, 48_000.0, 32, 128.0, 0.0, false, 0.0, 0.0);
            let mut e = v.clone();
            m.apply(&v, &mut e, t, dest_rows());
            lo = lo.min(e[MIX]);
            hi = hi.max(e[MIX]);
        }
        // mix 100 % sits at the top: the LFO can only pull it down, by half the travel
        assert!(hi <= 100.0 && (lo - 50.0).abs() < 1.0, "{lo} {hi}");
    }

    #[test]
    fn synced_lfo_follows_the_beat_and_envelopes_fire() {
        let mut v = defaults();
        v[lfo(0, LF_SYNC)] = 5.0; // 1/4
        v[lfo(0, LF_SHAPE)] = 2.0; // saw up
        let mut m = ModBank::default();
        m.update(&v, 48_000.0, 32, 120.0, 10.25, true, 0.0, 0.0);
        assert!((m.src[1] - (-0.5)).abs() < 1e-4, "{}", m.src[1]);
        // transient envelope
        let mut fired = false;
        for i in 0..400 {
            let x = if i == 100 {
                0.8
            } else if i > 100 {
                0.3
            } else {
                0.0
            };
            m.update(&v, 48_000.0, 32, 120.0, 0.0, false, x, 0.0);
            fired |= m.src[7] > 0.5;
        }
        assert!(fired);
    }
}
