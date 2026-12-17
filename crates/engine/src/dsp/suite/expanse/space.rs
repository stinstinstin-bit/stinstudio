//! **Space**: huge reverb and echo, from clear repeats to endless wash (the Supermassive job).
//!
//! ```text
//! in ─ input line ─┬─ attack smear (8 rising taps) ─ diffusers ─┬─ tank 1 (16 lines) ─┬─ tank 2 (series, slow shapes) ─┐
//!                  └─ 4 synced taps ─────── (into the tank) ────┘   ▲ shimmer / key   └──────────────────────────────┴─ pump ─ dark ─ out
//! ```
//!
//! - **TIME** is the longest line (ms or synced); **SPREAD** fans the 16 lines from all equal
//!   (clean repeats at TIME, whatever the density) down to the shape's shortest ratio (a wash);
//!   **DENSITY** turns the mixer from identity (separate echo trains) to Hadamard and opens the
//!   input diffusers; **FEEDBACK** is the gain per pass of TIME (so the RT60 is
//!   `−3·TIME / log10(feedback)`, every line absorbing for its own length), with ∞ at 100 %:
//!   the loop goes lossless; **MOTION** is the read modulation (depth²; rate on the deep page).
//! - 16 shapes ([`SHAPES`]) set the spread range, density range, attack, pre-delay, decay
//!   scale, the second tank, damping, motion, shimmer, the ×4 length, unevenness, pump and
//!   darkness. Own names, one per Supermassive family.
//! - **Shimmer** (Halo, or the deep page): a pitch shifter in the loop; any shimmer caps the
//!   feedback at 0.98 (no ∞). **Key-tuned tail**: a resonant bank on the scale's notes filters
//!   what enters the tank and what leaves it (feed-forward, so it can never self-oscillate).
//! - **Freeze**: both tanks go lossless; Hold mutes the input over Freeze fade, Add keeps
//!   feeding at half level (the soft limiter bounds it).

use super::super::super::flush;
use super::super::super::shared::delayline::DelayLine;
use super::super::super::shared::fdn::{Decay, Fdn, LINES};
use super::super::super::shared::pitchshift::PitchShift;
use super::super::super::shared::svf::{Svf, SvfCoefs};
use super::super::kit::{beats_to_samples, choice};
use super::params::{idx, sync_beats, DIV_BEATS, PUMP_RATE_BEATS, SHAPES, SHIM_SEMITONES, SLOTS};
use super::strip::pump_curve;
use super::Ctl;

/// Longest tank line (s).
pub const MAX_LINE_S: f32 = 2.0;
/// Longest attack smear plus shape pre-delay plus synced taps (s).
const IN_LINE_S: f32 = 4.2;
const SMEAR_TAPS: usize = 8;

/// One shape's character.
#[derive(Clone, Copy, Debug)]
pub struct ShapeDef {
    /// shortest line / longest at full spread
    pub ratio: f32,
    /// spread at SPREAD 0 and 100
    pub spread: (f32, f32),
    /// mixer density at DENSITY 0 and 100
    pub dens: (f32, f32),
    /// input smear (s) and pre-delay (ms)
    pub attack_s: f32,
    pub pre_ms: f32,
    /// RT60 multiplier
    pub decay_x: f32,
    /// second tank: send 0..1 and its RT60 (s)
    pub tank2: f32,
    pub t2_s: f32,
    /// damping multiplier
    pub damp_x: f32,
    /// modulation depth at full Motion (ms), random share, rate multiplier
    pub mod_ms: f32,
    pub mod_rnd: f32,
    pub rate_x: f32,
    pub shimmer: f32,
    /// line length multiplier
    pub four: f32,
    pub uneven: f32,
    pub pump: f32,
    pub dark: f32,
}

const fn shape(ratio: f32, spread: (f32, f32), dens: (f32, f32), attack_s: f32, pre_ms: f32, decay_x: f32) -> ShapeDef {
    ShapeDef {
        ratio,
        spread,
        dens,
        attack_s,
        pre_ms,
        decay_x,
        tank2: 0.0,
        t2_s: 1.0,
        damp_x: 1.0,
        mod_ms: 0.8,
        mod_rnd: 0.0,
        rate_x: 1.0,
        shimmer: 0.0,
        four: 1.0,
        uneven: 0.0,
        pump: 0.0,
        dark: 0.0,
    }
}

/// The 16 shapes, in [`SHAPES`] order.
pub const SHAPE_DEFS: [ShapeDef; 16] = [
    // Echoes: equal lines, clear repeats softening into wash
    ShapeDef { mod_ms: 0.3, ..shape(0.5, (0.0, 0.6), (0.0, 0.35), 0.0, 0.0, 1.0) },
    // Scatter: sparse uneven reflections
    ShapeDef { mod_ms: 0.2, uneven: 0.35, ..shape(0.15, (0.4, 1.0), (0.0, 0.25), 0.0, 0.0, 1.0) },
    // Wide Hall: fast attack, natural decay
    ShapeDef { mod_ms: 0.8, ..shape(0.3, (0.6, 1.0), (0.5, 1.0), 0.0, 0.0, 1.0) },
    // Open Hall: fast build, open top, ping-pong-like at low density
    ShapeDef { mod_ms: 0.6, damp_x: 0.5, ..shape(0.45, (0.3, 1.0), (0.15, 0.9), 0.0, 0.0, 1.0) },
    // Long Drift: lush long decay
    ShapeDef { mod_ms: 1.5, mod_rnd: 0.3, ..shape(0.35, (0.4, 1.0), (0.0, 1.0), 0.0, 0.0, 1.6) },
    // Swell: slow attack, shorter decay with some sustain
    ShapeDef { tank2: 0.4, t2_s: 1.0, ..shape(0.3, (0.5, 1.0), (0.4, 1.0), 0.6, 0.0, 0.6) },
    // Slow Rise
    ShapeDef { tank2: 0.6, t2_s: 2.0, mod_ms: 1.0, ..shape(0.3, (0.5, 1.0), (0.5, 1.0), 1.2, 0.0, 1.2) },
    // Far Rise: pre-delayed slow swell
    ShapeDef { tank2: 0.7, t2_s: 3.0, mod_ms: 1.0, ..shape(0.3, (0.5, 1.0), (0.5, 1.0), 1.5, 250.0, 2.0) },
    // Abyss: very slow attack, decay into minutes
    ShapeDef { tank2: 0.8, t2_s: 6.0, mod_ms: 1.2, mod_rnd: 0.3, ..shape(0.3, (0.6, 1.0), (0.6, 1.0), 2.4, 0.0, 5.0) },
    // Sparks: stays echoes at full density
    ShapeDef { mod_ms: 0.4, ..shape(0.2, (0.5, 1.0), (0.0, 0.4), 0.0, 0.0, 1.5) },
    // Glitter: larger Sparks, chorus-like
    ShapeDef { mod_ms: 2.5, mod_rnd: 0.2, rate_x: 2.0, four: 1.5, ..shape(0.25, (0.5, 1.0), (0.0, 0.45), 0.0, 0.0, 1.5) },
    // Fourfold: four times Time
    ShapeDef { four: 4.0, ..shape(0.4, (0.0, 1.0), (0.0, 1.0), 0.0, 0.0, 1.0) },
    // Even Air: smooth everywhere
    ShapeDef { mod_ms: 0.6, ..shape(0.4, (0.5, 1.0), (0.6, 1.0), 0.0, 0.0, 1.0) },
    // Deep Field: dark, dense, moving
    ShapeDef {
        damp_x: 1.8,
        dark: 0.7,
        mod_ms: 1.8,
        mod_rnd: 0.6,
        tank2: 0.5,
        t2_s: 3.0,
        ..shape(0.3, (0.6, 1.0), (0.7, 1.0), 0.05, 0.0, 1.4)
    },
    // Halo: Wide Hall with shimmer
    ShapeDef { shimmer: 0.35, mod_ms: 0.8, ..shape(0.3, (0.6, 1.0), (0.5, 1.0), 0.0, 0.0, 1.0) },
    // Pulse: taps into the tank, wet on a synced pump
    ShapeDef { pump: 0.7, mod_ms: 0.6, ..shape(0.4, (0.5, 1.0), (0.6, 1.0), 0.0, 0.0, 1.0) },
];

const _: () = assert!(SHAPE_DEFS.len() == SHAPES.len());

/// Line order across the spread: interleaved so both sides (even lines left, odd right) span
/// short and long.
const PERM: [usize; LINES] = [0, 15, 8, 7, 4, 11, 12, 3, 2, 13, 10, 5, 6, 9, 14, 1];

/// Schroeder all-pass on a delay line.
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

const DIFF_MS: [f32; 4] = [3.1, 4.7, 6.9, 9.7];
const T2_MS: [f32; LINES] = [31.0, 37.3, 41.9, 47.7, 53.1, 59.9, 67.3, 71.9, 79.1, 87.7, 97.3, 104.9, 113.3, 121.7, 131.9, 143.3];

/// Notes of a key-tuned bank: 7 scale degrees in two octaves.
const KEY_NOTES: usize = 14;
const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

/// The frequencies of the key bank for `key` (1..=12, C..B) and `minor` (two octaves from C3).
/// Key-bank resonance; the band output peaks at Q, so each note is scaled back to unity.
const KEY_Q: f32 = 40.0;
const KEY_K: f32 = 1.0 / KEY_Q;

pub fn key_freqs(key: usize, minor: bool) -> [f32; KEY_NOTES] {
    let deg = if minor { MINOR } else { MAJOR };
    let root = 48 + (key.clamp(1, 12) as i32 - 1);
    std::array::from_fn(|i| {
        let n = root + deg[i % 7] + 12 * (i / 7) as i32;
        440.0 * 2f32.powf((n - 69) as f32 / 12.0)
    })
}

pub struct Space {
    sr: f32,
    inl: [DelayLine; 2],
    smear_at: [f32; SMEAR_TAPS],
    smear_g: [f32; SMEAR_TAPS],
    smear_n: usize,
    // the smear before a shape change, faded out over 50 ms
    smear_old: ([f32; SMEAR_TAPS], [f32; SMEAR_TAPS], usize),
    smear_xf: f32,
    smear_step: f32,
    diff: [[Allpass; 4]; 2],
    diff_g: f32,
    diff_tgt: f32,
    tank: Fdn,
    tank2: Fdn,
    t2: f32,
    t2_tgt: f32,
    /// glide of the diffusion and the second tank's send (20 ms)
    k_glide: f32,
    shim: [PitchShift; 2],
    shim_amt: f32,
    shim_fb: (f32, f32),
    key_in: [[Svf; KEY_NOTES]; 2],
    key_out: [[Svf; KEY_NOTES]; 2],
    key_c: [SvfCoefs; KEY_NOTES],
    key_amt: f32,
    taps: [(f32, f32); 4],
    tap_cur: [f32; 4],
    tap_into: bool,
    k_tap: f32,
    pump_depth: f32,
    pump_rate: f64,
    dark_a: f32,
    dark_z: [f32; 2],
    norm: f32,
    in_gain: f32,
    in_tgt: f32,
    k_in: f32,
    // applied discrete settings
    shape: usize,
    shim_st: f32,
    rt60: f32,
    infinite: bool,
    frozen: bool,
    longest_in: f32,
    clearing: usize,
    last_decay: Decay,
    last_len: [f32; LINES],
    last_t2: Decay,
}

impl Space {
    pub fn new(sr: f32) -> Self {
        let mk_diff = |scale: f32| std::array::from_fn(|i| Allpass::new(sr, DIFF_MS[i] * scale));
        let n = (IN_LINE_S * sr) as usize + 8;
        let mut s = Space {
            sr,
            inl: [DelayLine::new(n), DelayLine::new(n)],
            smear_at: [2.0; SMEAR_TAPS],
            smear_g: [0.0; SMEAR_TAPS],
            smear_n: 1,
            smear_old: ([2.0; SMEAR_TAPS], [0.0; SMEAR_TAPS], 1),
            smear_xf: 1.0,
            smear_step: 1.0 / (0.05 * sr),
            diff: [mk_diff(1.0), mk_diff(1.09)],
            diff_g: 0.0,
            diff_tgt: 0.0,
            tank: Fdn::new(sr, MAX_LINE_S),
            tank2: Fdn::new(sr, 0.16),
            t2: 0.0,
            t2_tgt: 0.0,
            k_glide: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            shim: [PitchShift::new(sr, 60.0), PitchShift::new(sr, 67.0)],
            shim_amt: 0.0,
            shim_fb: (0.0, 0.0),
            key_in: [[Svf::default(); KEY_NOTES]; 2],
            key_out: [[Svf::default(); KEY_NOTES]; 2],
            key_c: [SvfCoefs::default(); KEY_NOTES],
            key_amt: 0.0,
            taps: [(2.0, 0.0); 4],
            tap_cur: [2.0; 4],
            tap_into: true,
            k_tap: 1.0 - (-1.0 / (0.08 * sr)).exp(),
            pump_depth: 0.0,
            pump_rate: 1.0,
            dark_a: 0.0,
            dark_z: [0.0; 2],
            norm: 1.0,
            in_gain: 1.0,
            in_tgt: 1.0,
            k_in: 1.0,
            shape: usize::MAX,
            shim_st: 12.0,
            rt60: 1.0,
            infinite: false,
            frozen: false,
            longest_in: 0.0,
            clearing: 0,
            last_decay: Decay { t_mid: -1.0, ..Decay::default() },
            last_len: [0.0; LINES],
            last_t2: Decay { t_mid: -1.0, ..Decay::default() },
        };
        s.tank2.set_lengths(&T2_MS);
        s.tank2.snap();
        s.tank2.set_density(1.0);
        s
    }

    fn def(&self) -> &ShapeDef {
        &SHAPE_DEFS[self.shape.min(SHAPE_DEFS.len() - 1)]
    }

    /// Time in ms for the current settings (synced or free), before the shape's multiplier.
    pub fn time_ms(v: &[f32; SLOTS], bpm: f64) -> f32 {
        match sync_beats(v[idx::SPACE_SYNC]) {
            Some(b) => (b * 60.0 / bpm.max(1.0) * 1000.0) as f32,
            None => v[idx::SPACE_TIME],
        }
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        let sr = self.sr;
        if cx.discrete_ok {
            let sh = choice(v[idx::SPACE_SHAPE], SHAPE_DEFS.len());
            if sh != self.shape {
                // the input taps jump inside a line that holds audio: crossfade them
                self.smear_old = (self.smear_at, self.smear_g, self.smear_n);
                self.smear_xf = if self.shape == usize::MAX { 1.0 } else { 0.0 };
                self.shape = sh;
                let d = *self.def();
                // the attack smear: 8 taps on a rising slope, energy-normalised
                if d.attack_s > 0.0 {
                    self.smear_n = SMEAR_TAPS;
                    let mut e = 0.0;
                    for j in 0..SMEAR_TAPS {
                        let u = (j + 1) as f32 / SMEAR_TAPS as f32;
                        self.smear_at[j] = d.pre_ms / 1000.0 * sr + d.attack_s * sr * u.powf(1.5);
                        self.smear_g[j] = u;
                        e += u * u;
                    }
                    for g in self.smear_g.iter_mut() {
                        *g /= e.sqrt();
                    }
                } else {
                    self.smear_n = 1;
                    self.smear_at[0] = d.pre_ms / 1000.0 * sr;
                    self.smear_g[0] = 1.0;
                }
                for a in self.smear_at.iter_mut() {
                    *a = a.max(1.0);
                }
            }
            self.shim_st = SHIM_SEMITONES[choice(v[idx::SPACE_SHIM_INT], SHIM_SEMITONES.len())];
            for p in self.shim.iter_mut() {
                p.set_semitones(self.shim_st);
            }
            self.tap_into = choice(v[idx::SPACE_TAP_DEST], 2) == 0;
            let key = choice(v[idx::SONG_KEY], 13);
            if key > 0 {
                let f = key_freqs(key, choice(v[idx::SONG_SCALE], 2) == 1);
                for (c, f) in self.key_c.iter_mut().zip(f) {
                    *c = SvfCoefs::new(f, KEY_Q, sr);
                }
            }
        }
        let d = *self.def();
        self.tank.set_active(if cx.eco { 8 } else { LINES });
        self.tank2.set_active(if cx.eco { 8 } else { LINES });
        // lines
        let t_ms = (Self::time_ms(v, cx.bpm) * d.four).clamp(1.0, self.tank.max_line_ms());
        let s = (d.spread.0 + (d.spread.1 - d.spread.0) * v[idx::SPACE_SPREAD] / 100.0).clamp(0.0, 1.0);
        let mut ms = [0.0f32; LINES];
        for (k, m) in ms.iter_mut().enumerate() {
            let pos = PERM[k] as f32 / (LINES - 1) as f32;
            let jit = ((k as f32 * 0.618_034 + 0.37).fract() - 0.5) * (0.04 + d.uneven);
            *m = (t_ms * d.ratio.powf(s * pos) * (1.0 + s * jit)).max(1.0);
        }
        self.tank.set_lengths(&ms);
        if cx.snap {
            self.tank.snap();
        }
        let dens = (d.dens.0 + (d.dens.1 - d.dens.0) * v[idx::SPACE_DENSITY] / 100.0).clamp(0.0, 1.0);
        self.tank.set_density(dens);
        self.diff_tgt = 0.72 * dens;
        if cx.snap {
            self.diff_g = self.diff_tgt;
        }
        // decay
        self.shim_amt = (d.shimmer + v[idx::SPACE_SHIM] / 100.0).clamp(0.0, 0.9);
        let mut fb = (v[idx::SPACE_FB] / 100.0).clamp(0.0, 1.0);
        if self.shim_amt > 0.0 {
            fb = fb.min(0.98);
        }
        self.infinite = fb >= 0.999;
        let t_ref = t_ms / 1000.0;
        let fb_c = fb.clamp(0.001, 0.9989);
        self.rt60 = (-3.0 * t_ref / fb_c.log10() * d.decay_x).clamp(0.02, 600.0);
        let damp = (v[idx::SPACE_DAMP] / 100.0 * d.damp_x).clamp(0.0, 0.95);
        let eq = [v[idx::DEQ2], v[idx::DEQ3], v[idx::DEQ4], v[idx::DEQ5]];
        let dec = Decay {
            t_low: self.rt60 * v[idx::SPACE_BASS] * v[idx::DEQ1],
            t_mid: self.rt60,
            t_high: self.rt60 * (1.0 - 0.9 * damp) * v[idx::DEQ6],
            x_low: 250.0,
            x_high: v[idx::SPACE_XOVER],
            eq,
        };
        if dec != self.last_decay || *self.tank.lengths_samples() != self.last_len {
            self.tank.set_decay(&dec);
            self.last_decay = dec;
            self.last_len = *self.tank.lengths_samples();
        }
        self.frozen = cx.freeze;
        self.tank.set_lossless(self.infinite || cx.freeze);
        self.tank2.set_lossless(cx.freeze || (self.infinite && d.tank2 > 0.0));
        let t2 = Decay { t_low: d.t2_s, t_mid: d.t2_s, t_high: d.t2_s * 0.5, x_low: 250.0, x_high: 4000.0, eq: [1.0; 4] };
        if t2 != self.last_t2 {
            self.tank2.set_decay(&t2);
            self.last_t2 = t2;
        }
        self.t2_tgt = d.tank2;
        if cx.snap {
            self.t2 = self.t2_tgt;
        }
        // motion
        let m = v[idx::SPACE_MOTION] / 100.0;
        self.tank.set_mod(m * m * d.mod_ms, v[idx::SPACE_MOD_RATE] * d.rate_x, d.mod_rnd);
        self.tank2.set_mod(m * m * 0.5, 0.3, 0.3);
        // taps
        let mut longest = self.smear_at[self.smear_n - 1];
        for t in 0..4 {
            let b = DIV_BEATS[choice(v[idx::SPACE_TAP1_DIV + 2 * t], DIV_BEATS.len())];
            let at = (beats_to_samples(b, cx.bpm, sr) as f32).clamp(2.0, IN_LINE_S * sr - 4.0);
            let lvl = v[idx::SPACE_TAP1_LVL + 2 * t] / 100.0;
            self.taps[t] = (at, lvl);
            if lvl > 0.0 {
                longest = longest.max(at);
            }
            if cx.snap {
                self.tap_cur[t] = at;
            }
        }
        self.longest_in = longest;
        // key-tuned tail
        self.key_amt = if choice(v[idx::SONG_KEY], 13) > 0 { (v[idx::SPACE_KEY] / 100.0).clamp(0.0, 1.0) } else { 0.0 };
        // pump and darkness
        self.pump_depth = ((v[idx::SPACE_PUMP] / 100.0 + d.pump).min(1.0)) * 18.0;
        self.pump_rate = PUMP_RATE_BEATS[choice(v[idx::SPACE_PUMP_RATE], 4)];
        self.dark_a = if d.dark > 0.0 {
            let fc = 20_000.0 * (1.0 - d.dark) * (1.0 - d.dark) + 1500.0;
            (-2.0 * std::f32::consts::PI * fc.min(sr * 0.45) / sr).exp()
        } else {
            0.0
        };
        self.norm = ((self.rt60.min(60.0) / 2.0).powf(-0.25)).clamp(0.3, 1.4);
        // input: Hold freeze fades it out, Add halves it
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
    pub fn tick(&mut self, xl: f32, xr: f32, beat: f64) -> (f32, f32) {
        self.in_gain += (self.in_tgt - self.in_gain) * self.k_in;
        let clearing = self.clearing > 0;
        let (xl, xr) = if clearing {
            self.clearing -= 1;
            (0.0, 0.0)
        } else {
            (xl * self.in_gain, xr * self.in_gain)
        };
        self.inl[0].push(xl);
        self.inl[1].push(xr);
        // attack smear
        let mut a = [0.0f32; 2];
        for c in 0..2 {
            let mut s = 0.0;
            for j in 0..self.smear_n {
                s += self.inl[c].read_lin(self.smear_at[j]) * self.smear_g[j];
            }
            a[c] = s;
        }
        if self.smear_xf < 1.0 {
            self.smear_xf = (self.smear_xf + self.smear_step).min(1.0);
            let (at, g, n) = &self.smear_old;
            for c in 0..2 {
                let mut s = 0.0;
                for j in 0..*n {
                    s += self.inl[c].read_lin(at[j]) * g[j];
                }
                a[c] = s + (a[c] - s) * self.smear_xf;
            }
        }
        // synced taps
        let mut tap_out = [0.0f32; 2];
        for t in 0..4 {
            let (at, lvl) = self.taps[t];
            if lvl <= 0.0 {
                continue;
            }
            self.tap_cur[t] += (at - self.tap_cur[t]) * self.k_tap;
            let c = t & 1;
            let y = self.inl[c].read_lin(self.tap_cur[t]) * lvl;
            if self.tap_into {
                a[c] += y;
            } else {
                tap_out[c] += y;
            }
        }
        // key bank on the way in
        if self.key_amt > 0.0 {
            for c in 0..2 {
                let mut s = 0.0;
                for (f, k) in self.key_in[c].iter_mut().zip(self.key_c.iter()) {
                    s += f.tick(k, a[c]).1 * KEY_K;
                }
                a[c] += (s * 1.5 - a[c]) * self.key_amt;
            }
        }
        // diffusion
        if self.diff_g != self.diff_tgt {
            self.diff_g += (self.diff_tgt - self.diff_g) * self.k_glide;
            if (self.diff_g - self.diff_tgt).abs() < 1e-5 {
                self.diff_g = self.diff_tgt;
            }
        }
        if self.diff_g > 0.0 {
            let g = self.diff_g;
            for c in 0..2 {
                let mut x = a[c];
                for ap in self.diff[c].iter_mut() {
                    x = ap.tick(x, g);
                }
                a[c] = x;
            }
        }
        // shimmer: last sample's pitched tank output back in
        if self.shim_amt > 0.0 {
            a[0] += self.shim_fb.0 * self.shim_amt * 0.6;
            a[1] += self.shim_fb.1 * self.shim_amt * 0.6;
        }
        let (mut l, mut r) = self.tank.tick(a[0], a[1]);
        if self.shim_amt > 0.0 {
            self.shim_fb = (self.shim[0].tick(r), self.shim[1].tick(l));
        }
        if self.t2 != self.t2_tgt {
            self.t2 += (self.t2_tgt - self.t2) * self.k_glide;
            if (self.t2 - self.t2_tgt).abs() < 1e-5 {
                self.t2 = self.t2_tgt;
                if self.t2 == 0.0 {
                    // emptied while unheard, so it starts clean next time
                    self.tank2.start_clear();
                }
            }
        }
        if self.t2 > 0.0 {
            // the send ramps in with the blend, so an empty tank never starts on a step
            let feed = 0.7 * (self.t2 / 0.4).min(1.0);
            let (l2, r2) = self.tank2.tick(l * feed, r * feed);
            l += (l2 - l) * self.t2;
            r += (r2 - r) * self.t2;
        } else if self.tank2.clearing() {
            self.tank2.tick(0.0, 0.0);
        }
        l = l * self.norm + tap_out[0];
        r = r * self.norm + tap_out[1];
        if self.key_amt > 0.0 {
            let mut y = [l, r];
            for (c, y) in y.iter_mut().enumerate() {
                let mut s = 0.0;
                for (f, k) in self.key_out[c].iter_mut().zip(self.key_c.iter()) {
                    s += f.tick(k, *y).1 * KEY_K;
                }
                *y += (s * 1.5 - *y) * self.key_amt * 0.7;
            }
            l = y[0];
            r = y[1];
        }
        if self.dark_a > 0.0 {
            self.dark_z[0] = flush(l + (self.dark_z[0] - l) * self.dark_a);
            self.dark_z[1] = flush(r + (self.dark_z[1] - r) * self.dark_a);
            l = self.dark_z[0];
            r = self.dark_z[1];
        }
        if self.pump_depth > 0.0 {
            let ph = (beat / self.pump_rate).rem_euclid(1.0) as f32;
            let g = 10f32.powf(-self.pump_depth * pump_curve(0, ph) / 20.0);
            l *= g;
            r *= g;
        }
        (l, r)
    }

    /// Empty everything without a memset spike: zeros go in for one pass of the longest line.
    pub fn start_clear(&mut self) {
        self.tank.start_clear();
        self.tank2.start_clear();
        self.clearing = (self.longest_in as usize + 8).max(self.tank.longest_line() as usize);
        self.shim_fb = (0.0, 0.0);
        for p in self.shim.iter_mut() {
            p.clear();
        }
    }

    pub fn clear(&mut self) {
        for l in self.inl.iter_mut() {
            l.clear();
        }
        for ap in self.diff.iter_mut().flatten() {
            ap.line.clear();
        }
        self.tank.clear();
        self.tank2.clear();
        for p in self.shim.iter_mut() {
            p.clear();
        }
        self.shim_fb = (0.0, 0.0);
        for f in self.key_in.iter_mut().chain(self.key_out.iter_mut()).flatten() {
            f.reset();
        }
        self.dark_z = [0.0; 2];
        self.smear_xf = 1.0;
        self.diff_g = self.diff_tgt;
        self.t2 = self.t2_tgt;
        self.tap_cur = std::array::from_fn(|t| self.taps[t].0);
        self.in_gain = self.in_tgt;
        self.clearing = 0;
    }

    /// Seconds until the output falls below −90 dB after the input stops (`None`: never).
    pub fn tail_s(&self) -> Option<f32> {
        if self.infinite || self.frozen || self.shim_amt > 0.6 {
            return None;
        }
        let d = self.def();
        let rt = self.tank.decay().longest();
        let rt = if self.shim_amt > 0.0 { rt * (1.0 + 2.0 * self.shim_amt) } else { rt };
        let mut t = self.longest_in / self.sr + 1.5 * rt + 0.05;
        if d.tank2 > 0.0 {
            t += 1.5 * d.t2_s * 0.5;
        }
        Some(t)
    }
}
