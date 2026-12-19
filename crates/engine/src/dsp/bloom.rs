//! Bloom: a creative effect that turns what goes in (chords, mostly) into something else. Three
//! stages, each with its own mix, in one of three routings, under four macros.
//!
//! ```text
//!  Serial:   in ─ Grains ─ Resonate ─ Shimmer ─┐
//!  Modal:    in ─ Resonate ─ Grains ─ Shimmer ─┼─ low/high cut ─ duck ─ leveler ─ safety ─ out
//!  Parallel: in ─ (Grains ∥ Resonate) ─ Shimmer┘
//! ```
//!
//! - **Grains**: a 4 s record of the input, read by up to 32 windowed grains. Pitch-up grains
//!   read from low-passed copies of the record (½ band for up to an octave, ¼ band for up to two),
//!   so a grain played 4× faster folds nothing back below Nyquist: a 4-point Hermite read of the
//!   raw record would alias everything above fs/8 at full level. Pitch spray is quantized
//!   (octaves, octaves and fifths, detune, free). Every grain is at least 15 ms apart from the
//!   others and a few cents off, so a zero-spray cloud never combs. The bus is normalized by the
//!   expected overlap (rate × size × window energy), more strongly when the grains are coherent.
//!   Hold stops recording: the cloud keeps playing the last 4 s.
//! - **Resonate**: up to 16 modes per channel (24 slots, so retuned modes ring out while new ones
//!   start), each a zero-delay-feedback state-variable band-pass normalized to 0 dB at its centre.
//!   They are tuned to the song's key and scale (or a chosen one): a band-pass only rings where
//!   the input has energy, so a bank tuned to the scale follows the chord being played, like
//!   sympathetic strings. Voicing picks the notes (root and fifth, the tonic triad, or the whole
//!   scale, in C3–C5) and how many partials each gets; Inharmonicity bends the partials from a
//!   stiff string to bell and metal-bar ratios; Brightness shortens the upper partials.
//! - **Shimmer**: an 8-line feedback delay network (Householder feedback matrix, a 4-step
//!   Hadamard diffuser on the way in) with a two-tap splice pitch shifter in every line. Low
//!   Diffusion keeps the lines equal: pitched echoes; high Diffusion spreads them: a wash. Each
//!   pass is low-passed before the shifter (so octave-up repeats cannot climb past Nyquist),
//!   damped, high-passed (no sub build-up from −12 st) and soft-clipped; feedback stays ≤ 0.98.
//!
//! Macros (−100…+100 %, 0 = the preset as designed) move several parameters of every stage at
//! once: Density (grain rate, resonator decay, grain feedback), Pitch (pitch spray, shimmer
//! amount, brightness), Motion (position spray, reverse, pan, drift) and Space (shimmer mix,
//! feedback and diffusion). [`effective`] is the one place that mapping lives (the UI mirrors it
//! in `ui/src/lib/bloom.ts`).
//!
//! A **Pulse** (a tempo-synced LFO: sine, triangle, ramp, square or stepped random) moves one
//! target: the wet low-pass's cutoff (down to four octaves below its setting), the wet level (a
//! pump), whether grains may start (a rhythmic gate) or the grains' pitch, in steps of the scale
//! (a melody over the chord). The wet path has a resonant low-pass and a drive (tanh, unity for
//! small signals) before the cuts' conditioning ends.
//!
//! The wet path ends in a ducker keyed by the input, a slow leveler that holds the output near
//! the input's loudness (−12…+18 dB, so presets and macro moves stay level-matched) and a soft safety
//! clip above −1 dBFS.
//!
//! Real time: everything is allocated in `prepare`; `process` neither allocates nor locks.
//! Zero latency: no stage looks ahead.

use super::{flush, saturate_tanh};
use crate::processor::{ParamBlock, ProcessCtx, Processor, METERS};
use std::f32::consts::PI;

/// Order of the parameter list in `catalog::params(FxKind::Bloom)`.
pub mod idx {
    pub const ROUTE: usize = 0;
    pub const G_MIX: usize = 1;
    pub const G_SIZE: usize = 2;
    pub const G_DENS: usize = 3;
    pub const G_SYNC: usize = 4;
    pub const G_SPRAY: usize = 5;
    pub const G_PITCH: usize = 6;
    pub const G_PMODE: usize = 7;
    pub const G_PSPRAY: usize = 8;
    pub const G_REV: usize = 9;
    pub const G_PAN: usize = 10;
    pub const G_FB: usize = 11;
    pub const G_HOLD: usize = 12;
    pub const R_MIX: usize = 13;
    pub const R_KEY: usize = 14;
    pub const R_SCALE: usize = 15;
    pub const R_VOICE: usize = 16;
    pub const R_DECAY: usize = 17;
    pub const R_BRIGHT: usize = 18;
    pub const R_INHARM: usize = 19;
    pub const S_MIX: usize = 20;
    pub const S_PITCH: usize = 21;
    pub const S_AMT: usize = 22;
    pub const S_FB: usize = 23;
    pub const S_DIFF: usize = 24;
    pub const S_TIME: usize = 25;
    pub const S_SYNC: usize = 26;
    pub const S_DAMP: usize = 27;
    pub const M_DENSITY: usize = 28;
    pub const M_PITCH: usize = 29;
    pub const M_MOTION: usize = 30;
    pub const M_SPACE: usize = 31;
    pub const DUCK: usize = 32;
    pub const LOWCUT: usize = 33;
    pub const HIGHCUT: usize = 34;
    pub const L_RATE: usize = 35;
    pub const L_SHAPE: usize = 36;
    pub const L_DEPTH: usize = 37;
    pub const L_TARGET: usize = 38;
    pub const F_CUT: usize = 39;
    pub const F_RES: usize = 40;
    pub const DRIVE: usize = 41;
    pub const COUNT: usize = 42;
    /// Not parameters: the song's key (1..=12 = C..B, 0 = the song has no key) and scale
    /// (1..=12: `pitch::scale_mask` id + 1), written by `catalog::param_block_in`. `R_KEY`/`R_SCALE` at 0 (Song) read these,
    /// so automation that moves the raw slots still resolves Song.
    pub const SONG_KEY: usize = 42;
    pub const SONG_SCALE: usize = 43;
    /// Slots the processor reads.
    pub const RAW: usize = 44;
}

pub const ROUTES: [&str; 3] = ["Serial", "Modal", "Parallel"];
pub const G_SYNCS: [&str; 7] = ["Free", "1/32", "1/16", "1/8", "1/4", "1/2", "1 bar"];
const G_SYNC_BEATS: [f64; 7] = [0.0, 0.125, 0.25, 0.5, 1.0, 2.0, 4.0];
pub const PMODES: [&str; 5] = ["Octaves", "Oct + 5th", "Detune", "Free", "Scale"];
pub const L_RATES: [&str; 7] = ["Off", "1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars"];
const L_RATE_BEATS: [f64; 7] = [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
pub const L_SHAPES: [&str; 5] = ["Sine", "Triangle", "Ramp", "Square", "Random"];
/// What the Pulse moves: the wet filter's cutoff, the wet level, whether grains start, their pitch.
pub const L_TARGETS: [&str; 4] = ["Filter", "Pump", "Grains", "Pitch"];
/// Index 0 follows the song's key (`Project::key`); 1..=12 are C..B.
pub const KEYS: [&str; 13] = ["Song", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// Index 0 follows the song's scale; 1..=5 are `pitch::scale_mask` ids 0..4.
pub const SCALES: [&str; 6] = ["Song", "Chromatic", "Major", "Minor", "Maj pent", "Min pent"];
pub const VOICINGS: [&str; 3] = ["Fifths", "Triad", "Scale"];
pub const S_PITCHES: [&str; 7] = ["+12", "+7", "−12", "+24", "±12", "Detune", "Rev +12"];
pub const S_SYNCS: [&str; 7] = ["Free", "1/16", "1/8", "1/8.", "1/4", "1/4.", "1/2"];
const S_SYNC_BEATS: [f64; 7] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

/// Meter slots (see docs/architecture.md).
pub mod meter {
    /// Grains playing now, the first `GRAINS`: `±(pitch_st + 48 + back / 4 s · 0.999)`,
    /// negative when the grain plays backwards, 0 = no grain.
    pub const GRAIN0: usize = 0;
    pub const GRAINS: usize = 12;
    /// Resonator modes ringing now: `round(midi · 10) + level` (level 0..0.999, 0 dB = 0.999,
    /// −60 dB = 0), 0 = no mode.
    pub const MODE0: usize = 12;
    pub const MODES: usize = 16;
    /// Shimmer output, peak, linear.
    pub const SHIMMER: usize = 28;
    /// Grain bus, peak, linear.
    pub const GRAIN_LEVEL: usize = 29;
    /// Leveler gain, dB.
    pub const LEVELER: usize = 30;
    /// Ducker gain, dB (≤ 0).
    pub const DUCK: usize = 31;
}

const BUF_S: f32 = 4.0;
const MAX_GRAINS: usize = 32;
const SLOTS: usize = 24;
const MAX_MODES: usize = 16;
const N: usize = 8;
/// Control rate: coefficients are refreshed every `CTRL` samples, counted across blocks so the
/// result does not depend on the host block size.
const CTRL: u32 = 32;
const SHIFT_WIN_S: f32 = 0.055;
const MAX_TIME_S: f32 = 1.5;
const MIN_JITTER_S: f32 = 0.015;
/// Fade per side of a synced grain, as a fraction of its length.
const SYNC_TAPER: f32 = 0.25;

// ---------------------------------------------------------------------------------------------
// Effective parameters: raw values with the macros applied

/// Parameters after the macros, in natural units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eff {
    pub route: u8,
    pub g_mix: f32,
    pub g_size: f32,
    /// Grains per second (free) …
    pub g_rate: f32,
    /// … or beats between grains (synced, > 0).
    pub g_beats: f64,
    pub g_spray: f32,
    pub g_pitch: f32,
    pub g_pmode: u8,
    pub g_pspray: f32,
    pub g_rev: f32,
    pub g_pan: f32,
    pub g_fb: f32,
    pub g_hold: bool,
    pub r_mix: f32,
    /// 0..11, or −1: the song has no key.
    pub r_key: i8,
    /// `pitch::scale_mask` id.
    pub r_scale: u8,
    pub r_voice: u8,
    pub r_decay: f32,
    pub r_bright: f32,
    pub r_inharm: f32,
    pub s_mix: f32,
    pub s_pitch: u8,
    pub s_amt: f32,
    pub s_fb: f32,
    pub s_diff: f32,
    pub s_time: f32,
    pub s_beats: f64,
    pub s_damp: f32,
    pub drift: f32,
    pub duck: f32,
    pub lowcut: f32,
    pub highcut: f32,
    /// Pulse period in beats (0 = off).
    pub l_beats: f64,
    pub l_shape: u8,
    pub l_depth: f32,
    pub l_target: u8,
    pub f_cut: f32,
    /// 0..1
    pub f_res: f32,
    /// 0..1
    pub drive: f32,
}

fn c01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

/// The macro mapping, from raw parameter values (`catalog` order). Pure: the UI mirrors it.
pub fn effective(v: &[f32]) -> Eff {
    let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
    let pc = |i: usize| at(i) / 100.0;
    let (d, p, m, s) = (pc(idx::M_DENSITY), pc(idx::M_PITCH), pc(idx::M_MOTION), pc(idx::M_SPACE));
    let sync = (at(idx::G_SYNC).round() as usize).min(G_SYNC_BEATS.len() - 1);
    // Density doubles the synced rate per half of its travel, in whole steps (1/16 → 1/32)
    let beats = if sync == 0 { 0.0 } else { G_SYNC_BEATS[sync] / 2f64.powi((d * 2.0).round() as i32) };
    let ssync = (at(idx::S_SYNC).round() as usize).min(S_SYNC_BEATS.len() - 1);
    // Song (0) takes the song's key and scale from the engine's slots
    let key = if at(idx::R_KEY) < 0.5 { at(idx::SONG_KEY) } else { at(idx::R_KEY) };
    let scale = (if at(idx::R_SCALE) < 0.5 { at(idx::SONG_SCALE) } else { at(idx::R_SCALE) }).round() as i32;
    Eff {
        route: (at(idx::ROUTE).round() as i32).clamp(0, 2) as u8,
        g_mix: c01(pc(idx::G_MIX)),
        g_size: (at(idx::G_SIZE) / 1000.0).clamp(0.01, 0.8),
        g_rate: (at(idx::G_DENS) * 4f32.powf(d)).clamp(0.5, 48.0),
        g_beats: beats,
        g_spray: (at(idx::G_SPRAY) * 2f32.powf(m * 1.5) + m.max(0.0) * 0.3).clamp(0.0, 4.0),
        g_pitch: at(idx::G_PITCH).clamp(-24.0, 24.0),
        g_pmode: (at(idx::G_PMODE).round() as i32).clamp(0, 4) as u8,
        g_pspray: c01(pc(idx::G_PSPRAY) + 0.5 * p),
        g_rev: c01(pc(idx::G_REV) + 0.4 * m),
        g_pan: c01(pc(idx::G_PAN) + 0.4 * m),
        g_fb: (pc(idx::G_FB) + 0.3 * d).clamp(0.0, 0.8),
        g_hold: at(idx::G_HOLD) >= 0.5,
        r_mix: c01(pc(idx::R_MIX)),
        // 1..=12 = C..B; 0 here = no key at all (Song, and the song has none): C, chromatic
        r_key: if key < 0.5 { -1 } else { (key.round() as i32 - 1).clamp(0, 11) as i8 },
        // the song's scale may be any `pitch::scale_mask` id (Dorian …); Bloom's own choices are 0..=4
        r_scale: if key < 0.5 || scale <= 0 { 0 } else { (scale - 1).clamp(0, crate::pitch::LAST_SCALE as i32) as u8 },
        r_voice: (at(idx::R_VOICE).round() as i32).clamp(0, 2) as u8,
        r_decay: (at(idx::R_DECAY) * 3f32.powf(d)).clamp(0.02, 12.0),
        r_bright: c01(pc(idx::R_BRIGHT) + 0.3 * p),
        r_inharm: c01(pc(idx::R_INHARM)),
        s_mix: c01(pc(idx::S_MIX) + 0.4 * s),
        s_pitch: (at(idx::S_PITCH).round() as i32).clamp(0, 6) as u8,
        s_amt: c01(pc(idx::S_AMT) + 0.5 * p),
        s_fb: (1.0 - (1.0 - pc(idx::S_FB)) * 2f32.powf(-1.5 * s)).clamp(0.0, 0.98),
        s_diff: c01(pc(idx::S_DIFF) + 0.3 * s),
        s_time: (at(idx::S_TIME) / 1000.0).clamp(0.015, MAX_TIME_S),
        s_beats: S_SYNC_BEATS[ssync],
        s_damp: at(idx::S_DAMP).clamp(800.0, 16000.0),
        drift: c01(0.25 + 0.5 * m),
        duck: c01(pc(idx::DUCK)),
        lowcut: at(idx::LOWCUT).clamp(20.0, 1000.0),
        highcut: at(idx::HIGHCUT).clamp(1000.0, 20000.0),
        l_beats: L_RATE_BEATS[(at(idx::L_RATE).round() as usize).min(L_RATE_BEATS.len() - 1)],
        l_shape: (at(idx::L_SHAPE).round() as i32).clamp(0, 4) as u8,
        l_depth: c01(pc(idx::L_DEPTH)),
        l_target: (at(idx::L_TARGET).round() as i32).clamp(0, 3) as u8,
        f_cut: at(idx::F_CUT).clamp(200.0, 20000.0),
        f_res: c01(pc(idx::F_RES)),
        drive: c01(pc(idx::DRIVE)),
    }
}

// ---------------------------------------------------------------------------------------------
// Small parts

/// xorshift32: cheap, deterministic, no allocation.
#[derive(Clone, Copy)]
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// 0..1
    fn uni(&mut self) -> f32 {
        (self.next() >> 8) as f32 / 16_777_216.0
    }
    /// −1..1
    fn bi(&mut self) -> f32 {
        self.uni() * 2.0 - 1.0
    }
}

/// 4-point Hermite read at absolute position `pos` of a power-of-two ring.
#[inline]
fn hermite(buf: &[f32], mask: usize, pos: f64) -> f32 {
    let i = pos.floor();
    let f = (pos - i) as f32;
    let i = i as i64 as usize;
    let xm1 = buf[i.wrapping_sub(1) & mask];
    let x0 = buf[i & mask];
    let x1 = buf[i.wrapping_add(1) & mask];
    let x2 = buf[i.wrapping_add(2) & mask];
    let c = (x1 - xm1) * 0.5;
    let v = x0 - x1;
    let w = c + v;
    let a = w + v + (x2 - x0) * 0.5;
    let b = w + a;
    ((a * f - b) * f + c) * f + x0
}

/// RBJ biquad, transposed direct form II, one channel.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl Biquad {
    fn set(&mut self, sr: f32, f: f32, q: f32, high: bool) {
        let w = 2.0 * PI * (f / sr).clamp(1e-5, 0.49);
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        let a0 = 1.0 + al;
        let (b0, b1) = if high { ((1.0 + c) / 2.0, -(1.0 + c)) } else { ((1.0 - c) / 2.0, 1.0 - c) };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b0 / a0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - al) / a0;
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = flush(self.b1 * x - self.a1 * y + self.z2);
        self.z2 = flush(self.b2 * x - self.a2 * y);
        y
    }
    fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// One-pole low-pass / its complement.
#[derive(Clone, Copy, Default)]
struct OnePole {
    a: f32,
    z: f32,
}
impl OnePole {
    fn set(&mut self, sr: f32, f: f32) {
        self.a = 1.0 - (-2.0 * PI * f / sr).exp();
    }
    #[inline]
    fn lp(&mut self, x: f32) -> f32 {
        self.z = flush(self.z + self.a * (x - self.z));
        self.z
    }
    #[inline]
    fn hp(&mut self, x: f32) -> f32 {
        x - self.lp(x)
    }
}

/// Coefficient for a one-pole smoother with time constant `t` seconds, run every `every` samples.
fn smooth_coef(sr: f32, t: f32, every: f32) -> f32 {
    1.0 - (-every / (t * sr).max(1.0)).exp()
}

/// Windowed-sinc (Kaiser, β = 8, ≈ −80 dB stop band) low-pass of odd length `taps`, cut off at
/// `fc` (fraction of the sample rate, the −6 dB point). Symmetric: only the first half plus the
/// centre are stored.
fn kaiser_lowpass(taps: usize, fc: f64) -> Vec<f32> {
    fn i0(x: f64) -> f64 {
        let (mut s, mut t) = (1.0, 1.0);
        for k in 1..40 {
            t *= (x / 2.0 / k as f64).powi(2);
            s += t;
        }
        s
    }
    let beta = 8.0;
    let m = (taps - 1) as f64;
    let mut h: Vec<f64> = (0..taps)
        .map(|n| {
            let x = n as f64 - m / 2.0;
            let sinc = if x == 0.0 { 2.0 * fc } else { (2.0 * std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * x) };
            let r = 2.0 * n as f64 / m - 1.0;
            sinc * i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0(beta)
        })
        .collect();
    let sum: f64 = h.iter().sum();
    h.iter_mut().for_each(|x| *x /= sum);
    h.truncate(taps / 2 + 1);
    h.into_iter().map(|x| x as f32).collect()
}

/// Transpositions (semitones, −12..12) that land on the scale of `e`'s tuning, as intervals from
/// its key: the steps a Scale spray or a Pitch pulse may take. Chromatic when the song has no key.
fn scale_steps(e: &Eff, out: &mut [i8; 25]) -> usize {
    let mask = crate::pitch::scale_mask(if e.r_key < 0 { 0 } else { e.r_scale as u32 });
    let mut n = 0;
    for d in -12i8..=12 {
        if mask & (1 << d.rem_euclid(12)) != 0 {
            out[n] = d;
            n += 1;
        }
    }
    n
}

/// The highest scale step at or below `st` (0..12).
fn snap_down(e: &Eff, st: f32) -> f32 {
    let mut steps = [0i8; 25];
    let n = scale_steps(e, &mut steps);
    steps[..n].iter().map(|&d| d as f32).filter(|&d| d >= 0.0 && d <= st + 1e-4).fold(0.0, f32::max)
}

/// Taps of the two anti-alias copies: ½ band (pitch up to +12 st) and ¼ band (up to +24 st).
const AA_TAPS: [usize; 2] = [63, 127];
/// Their −6 dB points: the stop band starts at fs/4 and fs/8 (transition ≈ 0.08 fs and 0.04 fs).
const AA_FC: [f64; 2] = [0.209, 0.105];

// ---------------------------------------------------------------------------------------------
// Grains

#[derive(Clone, Copy, Default)]
struct Grain {
    on: bool,
    /// Absolute read position, in input samples.
    pos: f64,
    /// Read step per output sample (negative = backwards).
    step: f64,
    /// Which copy of the record it reads (0 raw, 1 ½ band, 2 ¼ band).
    level: u8,
    len: u32,
    t: u32,
    /// Tukey taper per side, as a fraction of the length (0.5 = Hann).
    taper: f32,
    gl: f32,
    gr: f32,
    /// Fading out after being stolen: samples left (0 = not fading) and of how many.
    kill: u32,
    kill_len: u32,
    /// Semitones and the start distance from the record head (for the meters).
    st: f32,
    back: f32,
}

impl Grain {
    #[inline]
    fn window(&self) -> f32 {
        let u = self.t as f32 / self.len as f32;
        let a = self.taper;
        let w = if u < a {
            0.5 - 0.5 * (PI * u / a).cos()
        } else if u > 1.0 - a {
            0.5 - 0.5 * (PI * (1.0 - u) / a).cos()
        } else {
            1.0
        };
        if self.kill > 0 {
            w * self.kill as f32 / self.kill_len as f32
        } else {
            w
        }
    }
}

struct Grains {
    /// The record: [level][channel], power-of-two rings indexed by absolute sample number.
    buf: [[Vec<f32>; 2]; 3],
    mask: usize,
    /// Absolute index of the next sample to write.
    w: u64,
    /// Samples written since the record was (re)started.
    hist: u64,
    /// Group delays of the anti-alias copies.
    gd: [usize; 2],
    aa: [Vec<f32>; 2],
    voices: [Grain; MAX_GRAINS],
    /// Samples until the next free-running grain.
    next: f64,
    /// Grid cell of the last synced grain.
    last_cell: i64,
    fb_lp: [OnePole; 2],
    fb_hp: [OnePole; 2],
    fb: [f32; 2],
    peak: f32,
    rng: Rng,
}

impl Grains {
    fn new() -> Self {
        let e = || [Vec::new(), Vec::new()];
        Self {
            buf: [e(), e(), e()],
            mask: 0,
            w: 0,
            hist: 0,
            gd: [(AA_TAPS[0] - 1) / 2, (AA_TAPS[1] - 1) / 2],
            aa: [kaiser_lowpass(AA_TAPS[0], AA_FC[0]), kaiser_lowpass(AA_TAPS[1], AA_FC[1])],
            voices: [Grain::default(); MAX_GRAINS],
            next: 0.0,
            last_cell: i64::MIN,
            fb_lp: [OnePole::default(); 2],
            fb_hp: [OnePole::default(); 2],
            fb: [0.0; 2],
            peak: 0.0,
            rng: Rng(0x9E37_79B9),
        }
    }

    fn prepare(&mut self, sr: f32) {
        let size = ((BUF_S * sr) as usize + AA_TAPS[1] + 64).next_power_of_two();
        self.mask = size - 1;
        for lv in &mut self.buf {
            for ch in lv.iter_mut() {
                *ch = vec![0.0; size];
            }
        }
        for f in &mut self.fb_lp {
            f.set(sr, 4000.0);
        }
        for f in &mut self.fb_hp {
            f.set(sr, 30.0);
        }
        self.reset();
    }

    fn reset(&mut self) {
        for lv in &mut self.buf {
            for ch in lv.iter_mut() {
                ch.iter_mut().for_each(|x| *x = 0.0);
            }
        }
        self.reset_state();
    }

    /// [`Self::reset`] without zeroing the record (megabytes at high rates, too slow for the
    /// audio thread): `hist = 0` already keeps every read off what was recorded before.
    fn reset_state(&mut self) {
        self.hist = 0;
        self.voices = [Grain::default(); MAX_GRAINS];
        self.next = 0.0;
        self.last_cell = i64::MIN;
        self.fb = [0.0; 2];
        for f in self.fb_lp.iter_mut().chain(&mut self.fb_hp) {
            f.z = 0.0;
        }
        self.rng = Rng(0x9E37_79B9);
    }

    /// Writes one input frame into the record (and the anti-alias copies).
    #[inline]
    fn record(&mut self, x: [f32; 2], fb_amt: f32) {
        let i = (self.w as usize) & self.mask;
        for (ch, &xc) in x.iter().enumerate() {
            let fb = self.fb_hp[ch].hp(self.fb_lp[ch].lp(self.fb[ch])) * fb_amt;
            self.buf[0][ch][i] = xc + saturate_tanh(fb);
        }
        // the copies at index w hold the filtered record centred `gd` samples earlier
        for k in 0..2 {
            let h = &self.aa[k];
            let half = h.len() - 1; // centre tap index
            for ch in 0..2 {
                let raw = &self.buf[0][ch];
                let mut acc = h[half] * raw[(i.wrapping_sub(half)) & self.mask];
                for (j, &c) in h[..half].iter().enumerate() {
                    acc += c * (raw[i.wrapping_sub(j) & self.mask] + raw[i.wrapping_sub(2 * half - j) & self.mask]);
                }
                self.buf[k + 1][ch][i] = acc;
            }
        }
        self.w += 1;
        self.hist += 1;
    }

    /// Starts a grain, if one fits in the record.
    fn spawn(&mut self, e: &Eff, sr: f32, drift: f32, pulse_st: f32) {
        let rng = &mut self.rng;
        // pitch: base, the Pulse's scale step, the quantized spray, a few cents of life
        let mut st = e.g_pitch + pulse_st;
        if rng.uni() < e.g_pspray {
            st += match e.g_pmode {
                0 => {
                    let r = rng.uni();
                    if r < 0.45 {
                        12.0
                    } else if r < 0.8 {
                        -12.0
                    } else {
                        24.0
                    }
                }
                1 => [12.0, 7.0, -12.0, 19.0][(rng.next() % 4) as usize],
                2 => rng.bi() * 0.3,
                3 => rng.bi() * 12.0 * e.g_pspray,
                // a scale step within ±12 st (wider as the spray grows)
                _ => {
                    let mut steps = [0i8; 25];
                    let n = scale_steps(e, &mut steps);
                    let reach = (12.0 * e.g_pspray).max(2.0);
                    let mut pick = 0.0;
                    for _ in 0..4 {
                        let d = steps[(rng.next() as usize) % n.max(1)] as f32;
                        if d != 0.0 && d.abs() <= reach {
                            pick = d;
                            break;
                        }
                    }
                    pick
                }
            };
        }
        st += rng.bi() * 0.04;
        let st = st.clamp(-36.0, 24.0);
        let ratio = 2f64.powf(st as f64 / 12.0);
        let level: u8 = if ratio <= 1.0001 {
            0
        } else if ratio <= 2.0001 {
            1
        } else {
            2
        };
        let len = (e.g_size * sr).max(32.0) as u32;
        let reverse = rng.uni() < e.g_rev;
        let head_speed = if e.g_hold { 0.0 } else { 1.0 };
        let gd = if level == 0 { 0 } else { self.gd[level as usize - 1] } as f64;
        let guard = 4.0 + gd;
        // a forward grain faster than the head would catch it: start far enough back
        let travel = ratio * len as f64;
        let min_back = guard + if reverse { 0.0 } else { (ratio - head_speed).max(0.0) * len as f64 };
        // two limits over the grain's life: it must not read before the record began (the
        // history grows with the head, so only its own travel counts), and it must stay behind
        // the head by less than the ring, or it reads audio being overwritten
        let ring = (self.mask as u64 - 64) as f64;
        let valid = (self.hist as f64).min(ring);
        let head = head_speed * len as f64;
        let by_hist = valid - guard - if reverse { travel } else { 0.0 };
        let by_ring = ring - guard - if reverse { travel + head } else { (head - travel).max(0.0) };
        let max_back = by_hist.min(by_ring);
        if max_back <= min_back {
            return;
        }
        let jitter = (MIN_JITTER_S * sr) as f64 * rng.uni() as f64;
        let spray = (e.g_spray * sr) as f64 * rng.uni() as f64;
        let wander = (drift.max(0.0) * 0.25 * sr) as f64;
        let back = (min_back + jitter + spray + wander).min(max_back);
        let pos = self.w as f64 - back + gd;
        let pan = rng.bi() * e.g_pan;
        let a = (pan + 1.0) * PI / 4.0;
        let (gl, gr) = (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2);
        // synced grains keep their attack (shorter fades, at least 4 ms), free ones are Hann-shaped
        let min_taper = (0.004 * sr / len as f32).min(0.5);
        let taper = if e.g_beats > 0.0 { min_taper.max(SYNC_TAPER) } else { 0.5 };
        let g = Grain {
            on: true,
            pos,
            step: if reverse { -ratio } else { ratio },
            level,
            len,
            t: 0,
            taper,
            gl,
            gr,
            kill: 0,
            kill_len: 0,
            st,
            back: back as f32,
        };
        if let Some(v) = self.voices.iter_mut().find(|v| !v.on) {
            *v = g;
        } else {
            // full: fade the oldest out (5 ms) and drop this one, so the rate throttles itself
            let kill = (0.005 * sr) as u32;
            if let Some(v) = self.voices.iter_mut().filter(|v| v.kill == 0).max_by_key(|v| v.t) {
                v.kill = kill.max(1);
                v.kill_len = kill.max(1);
            }
        }
    }

    /// Sum of the grains for one frame.
    #[inline]
    fn play(&mut self) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        for v in self.voices.iter_mut().filter(|v| v.on) {
            let w = v.window();
            let b = &self.buf[v.level as usize];
            let l = hermite(&b[0], self.mask, v.pos);
            let r = hermite(&b[1], self.mask, v.pos);
            out[0] += l * w * v.gl;
            out[1] += r * w * v.gr;
            v.pos += v.step;
            v.t += 1;
            if v.kill > 0 {
                v.kill -= 1;
                if v.kill == 0 {
                    v.on = false;
                }
            }
            if v.t >= v.len {
                v.on = false;
            }
        }
        out
    }

    /// Bus gain for the overlap the settings ask for: uncorrelated grains add in power,
    /// coherent ones (no spray, no pitch spray) in amplitude.
    fn norm_target(e: &Eff, bpm: f64) -> f32 {
        let rate = if e.g_beats > 0.0 { (bpm / 60.0 / e.g_beats) as f32 } else { e.g_rate };
        let taper = if e.g_beats > 0.0 { SYNC_TAPER } else { 0.5 };
        let energy = 1.0 - 1.25 * taper; // mean of w² for a Tukey window with this taper
        let overlap = (rate * e.g_size * energy).max(0.25);
        let coherent = (1.0 - (e.g_spray / 0.03).min(1.0)) * (1.0 - e.g_pspray);
        overlap.powf(-(0.5 + 0.5 * coherent))
    }
}

// ---------------------------------------------------------------------------------------------
// Resonate

/// A mode the bank should ring: identity (MIDI note × 8 + partial), frequency, weight, T60.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModeSpec {
    pub id: u16,
    pub midi: f32,
    pub hz: f32,
    pub gain: f32,
    pub t60: f32,
    /// −1..1
    pub pan: f32,
}

/// The notes a voicing rings, in C3–C5, for `key` (0..11, or −1 = no key: C, chromatic).
pub fn voicing_notes(key: i8, scale: u8, voice: u8, out: &mut [u8; 16]) -> usize {
    let (k, mask) = if key < 0 { (0u8, crate::pitch::scale_mask(0)) } else { (key as u8, crate::pitch::scale_mask(scale as u32)) };
    let r3 = 48 + k;
    let has = |iv: u8| mask & (1 << (iv % 12)) != 0;
    let mut n = 0;
    let mut push = |m: u8, out: &mut [u8; 16]| {
        if n < 16 && !out[..n].contains(&m) {
            out[n] = m;
            n += 1;
        }
    };
    match voice {
        0 => {
            for m in [r3, r3 + 7, r3 + 12, r3 + 19, r3 + 24] {
                push(m, out);
            }
        }
        1 => {
            let third = if has(4) {
                4
            } else if has(3) {
                3
            } else {
                5
            };
            for m in [r3, r3 + third, r3 + 7, r3 + 12, r3 + 12 + third, r3 + 19] {
                push(m, out);
            }
        }
        _ => {
            for iv in 0..12u8 {
                if has(iv) {
                    push(r3 + 12 + iv, out);
                }
            }
        }
    }
    n
}

/// Partial ratios of a mode family: stiff string (Inharmonicity 0–40 %), church bell (75 %),
/// free metal bar (100 %), morphed in log-ratio space in between.
pub fn partial_ratio(j: usize, inharm: f32) -> f32 {
    const BELL: [f32; 4] = [1.0, 1.2, 1.5, 2.0];
    const BAR: [f32; 4] = [1.0, 2.756, 5.404, 8.933];
    let k = (j + 1) as f32;
    // stiff string, normalized so the fundamental stays on the note
    let string = |b: f32| k * ((1.0 + b * k * k) / (1.0 + b)).sqrt();
    let h = inharm.clamp(0.0, 1.0);
    if h <= 0.4 {
        string(0.015 * (h / 0.4).powi(2))
    } else if h <= 0.75 {
        let t = (h - 0.4) / 0.35;
        (string(0.015).ln() * (1.0 - t) + BELL[j.min(3)].ln() * t).exp()
    } else {
        let t = (h - 0.75) / 0.25;
        (BELL[j.min(3)].ln() * (1.0 - t) + BAR[j.min(3)].ln() * t).exp()
    }
}

/// The modes the bank should ring for these settings (at most 16), below 0.45 · `sr`.
pub fn plan_modes(e: &Eff, sr: f32, out: &mut [ModeSpec; MAX_MODES]) -> usize {
    let mut notes = [0u8; 16];
    let nn = voicing_notes(e.r_key, e.r_scale, e.r_voice, &mut notes);
    let partials = (MAX_MODES / nn.max(1)).clamp(1, 4);
    let mut n = 0;
    for (i, &m) in notes[..nn].iter().enumerate() {
        let f0 = 440.0 * 2f32.powf((m as f32 - 69.0) / 12.0);
        for j in 0..partials {
            let hz = f0 * partial_ratio(j, e.r_inharm);
            if hz > 0.45 * sr || hz > 16_000.0 || n >= MAX_MODES {
                break;
            }
            // upper partials quieter and shorter, less so when bright
            let gain = 1.0 / ((j + 1) as f32).powf(1.0 - 0.7 * e.r_bright);
            let t60 = (e.r_decay * (f0 / hz).powf(0.3 + 0.9 * (1.0 - e.r_bright))).max(0.02);
            out[n] = ModeSpec {
                id: m as u16 * 8 + j as u16,
                midi: 69.0 + 12.0 * (hz / 440.0).log2(),
                hz,
                gain,
                t60,
                pan: if i % 2 == 0 { -0.35 } else { 0.35 } * if j % 2 == 0 { 1.0 } else { -1.0 },
            };
            n += 1;
        }
    }
    n
}

/// Zero-delay-feedback state-variable band-pass (Cytomic), both channels sharing coefficients.
#[derive(Clone, Copy, Default)]
struct Mode {
    state: u8, // 0 free, 1 ringing, 2 releasing
    id: u16,
    midi: f32,
    hz: f32,
    t60: f32,
    gain: f32,
    /// Smoothed input gain: 0 while releasing.
    inp: f32,
    gl: f32,
    gr: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    ic1: [f32; 2],
    ic2: [f32; 2],
    env: f32,
    /// Samples spent releasing.
    rel: u32,
}

impl Mode {
    fn coefs(&mut self, sr: f32) {
        let g = (PI * (self.hz / sr).min(0.49)).tan();
        // Q from the decay: σ = ln 1000 / T60, Q = π f / σ
        let q = (PI * self.hz * self.t60 / 6.907_755).max(0.5);
        self.k = 1.0 / q;
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }
    #[inline]
    fn tick(&mut self, ch: usize, x: f32) -> f32 {
        let v3 = x - self.ic2[ch];
        let v1 = self.a1 * self.ic1[ch] + self.a2 * v3;
        let v2 = self.ic2[ch] + self.a2 * self.ic1[ch] + self.a3 * v3;
        self.ic1[ch] = flush(2.0 * v1 - self.ic1[ch]);
        self.ic2[ch] = flush(2.0 * v2 - self.ic2[ch]);
        self.k * v1
    }
}

pub(crate) struct Resonate {
    slots: [Mode; SLOTS],
    plan: [ModeSpec; MAX_MODES],
    nplan: usize,
    planned: bool,
    hp: [OnePole; 2],
    makeup: f32,
}

impl Resonate {
    pub(crate) fn new() -> Self {
        Self {
            slots: [Mode::default(); SLOTS],
            plan: [ModeSpec::default(); MAX_MODES],
            nplan: 0,
            planned: false,
            hp: [OnePole::default(); 2],
            makeup: 1.0,
        }
    }
    pub(crate) fn prepare(&mut self, sr: f32) {
        for f in &mut self.hp {
            f.set(sr, 80.0);
        }
        self.reset();
    }
    pub(crate) fn reset(&mut self) {
        self.slots = [Mode::default(); SLOTS];
        self.planned = false;
        for f in &mut self.hp {
            f.z = 0.0;
        }
    }

    /// Moves the bank to `e`'s modes: modes that stay keep ringing (and glide to new values),
    /// modes that go ring out in 250 ms, new ones take free slots.
    pub(crate) fn retune(&mut self, e: &Eff, sr: f32) {
        let mut plan = [ModeSpec::default(); MAX_MODES];
        let n = plan_modes(e, sr, &mut plan);
        let ids_same = self.planned && n == self.nplan && plan[..n].iter().zip(&self.plan[..n]).all(|(a, b)| a.id == b.id);
        self.plan = plan;
        self.nplan = n;
        self.planned = true;
        let fresh = !self.slots.iter().any(|s| s.state != 0);
        for s in self.slots.iter_mut().filter(|s| s.state == 1) {
            if let Some(p) = plan[..n].iter().find(|p| p.id == s.id) {
                // keeps ringing; frequency and decay move with the control-rate smoother
                s.gain = p.gain;
                s.midi = p.midi;
                let a = (p.pan + 1.0) * PI / 4.0;
                s.gl = a.cos() * std::f32::consts::SQRT_2;
                s.gr = a.sin() * std::f32::consts::SQRT_2;
            } else {
                s.state = 2;
                s.rel = 0;
            }
        }
        if ids_same {
            return;
        }
        for p in &plan[..n] {
            if self.slots.iter().any(|s| s.state == 1 && s.id == p.id) {
                continue;
            }
            // a free slot, else the quietest releasing one
            let slot = match self.slots.iter().position(|s| s.state == 0) {
                Some(i) => i,
                None => match self
                    .slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.state == 2)
                    .min_by(|a, b| a.1.env.total_cmp(&b.1.env))
                    .map(|(i, _)| i)
                {
                    Some(i) => i,
                    None => continue,
                },
            };
            let a = (p.pan + 1.0) * PI / 4.0;
            let mut m = Mode {
                state: 1,
                id: p.id,
                midi: p.midi,
                hz: p.hz,
                t60: p.t60,
                gain: p.gain,
                inp: if fresh { 1.0 } else { 0.0 },
                gl: a.cos() * std::f32::consts::SQRT_2,
                gr: a.sin() * std::f32::consts::SQRT_2,
                ..Mode::default()
            };
            m.coefs(sr);
            self.slots[slot] = m;
        }
    }

    /// Control-rate update: glide kept modes to the plan, shorten releasing ones, free the done.
    fn control(&mut self, sr: f32, every: u32, decay: f32, inharm: f32) {
        let a = smooth_coef(sr, 0.04, every as f32);
        let ai = smooth_coef(sr, 0.01, every as f32);
        for s in self.slots.iter_mut() {
            match s.state {
                1 => {
                    if let Some(p) = self.plan[..self.nplan].iter().find(|p| p.id == s.id) {
                        s.hz += (p.hz - s.hz) * a;
                        s.t60 += (p.t60 - s.t60) * a;
                    }
                    s.inp += (1.0 - s.inp) * ai;
                    s.coefs(sr);
                }
                2 => {
                    s.inp += (0.0 - s.inp) * ai;
                    s.t60 = s.t60.min(0.25);
                    s.coefs(sr);
                    s.rel += every;
                    if s.rel as f32 > sr || (s.rel as f32 > 0.05 * sr && s.env < 1e-5) {
                        *s = Mode::default();
                    }
                }
                _ => {}
            }
            s.env *= 0.5;
        }
        // A mode normalized to 0 dB at its centre passes a sustained in-tune tone at full level,
        // but only a sliver of a plucked one: its band narrows as the decay grows (white noise
        // through it loses 10 dB per decade of T60). Half of that comes back, in dB, so a
        // sustained tone is not blown up and a pluck is not lost; the leveler does the rest.
        // Short, percussive banks get up to +6 dB.
        let long = (decay / 0.1).max(1.0).powf(0.25).min(4.0);
        let short = 1.0 + ((0.1 - decay) / 0.08).clamp(0.0, 1.0);
        // Bell and bar partials sit off the scale: only the input's transients reach them
        let off = 1.0 + 3.0 * ((inharm - 0.4) / 0.6).clamp(0.0, 1.0);
        self.makeup = long * short * off;
    }

    #[inline]
    pub(crate) fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let xl = self.hp[0].hp(x[0]);
        let xr = self.hp[1].hp(x[1]);
        let mut out = [0.0f32; 2];
        let mut n = 0;
        for s in self.slots.iter_mut().filter(|s| s.state != 0) {
            let l = s.tick(0, xl * s.inp) * s.gain;
            let r = s.tick(1, xr * s.inp) * s.gain;
            s.env = s.env.max(l.abs().max(r.abs()));
            out[0] += l * s.gl;
            out[1] += r * s.gr;
            n += (s.state == 1) as u32;
        }
        let norm = self.makeup / (n.max(1) as f32).sqrt();
        [out[0] * norm, out[1] * norm]
    }
}

// ---------------------------------------------------------------------------------------------
// Shimmer

/// Two-tap splice pitch shifter: two read heads, half a cycle apart, each faded with a sine
/// window (the two windows' squares sum to 1). Each head starts its cycle a random few ms
/// further back, so the splice rate never repeats exactly.
#[derive(Default)]
struct Shifter {
    buf: Vec<f32>,
    mask: usize,
    w: u64,
    phase: f32,
    off: [f32; 2],
}

impl Shifter {
    #[inline]
    fn tick(&mut self, x: f32, ratio: f32, reverse: bool, win: f32, rng: &mut Rng) -> f32 {
        let i = self.w as usize & self.mask;
        self.buf[i] = x;
        self.w += 1;
        let speed = if reverse { 1.0 + ratio } else { (1.0 - ratio).abs() };
        if speed < 1e-6 {
            return x;
        }
        let prev = self.phase;
        self.phase += speed / win;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.off[0] = rng.uni() * 0.2 * win;
        }
        if prev < 0.5 && self.phase >= 0.5 {
            self.off[1] = rng.uni() * 0.2 * win;
        }
        let mut out = 0.0;
        for (k, ph) in [self.phase, (self.phase + 0.5).fract()].into_iter().enumerate() {
            // ratio > 1: the delay shrinks; < 1 or reverse: it grows
            let d = if !reverse && ratio > 1.0 { (1.0 - ph) * win } else { ph * win };
            let pos = self.w as f64 - 3.0 - (d + self.off[k]) as f64;
            out += hermite(&self.buf, self.mask, pos) * (PI * ph).sin();
        }
        out
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
        self.phase = 0.0;
        self.off = [0.0; 2];
    }
}

/// Fast 8-point Hadamard transform, scaled to keep energy.
#[inline]
fn hadamard8(x: &mut [f32; N]) {
    let mut h = 1;
    while h < N {
        for i in (0..N).step_by(h * 2) {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
        }
        h *= 2;
    }
    let s = 1.0 / (N as f32).sqrt();
    x.iter_mut().for_each(|v| *v *= s);
}

/// Loop delay spread per line at full Diffusion (mutually unrelated ratios).
const SPREAD: [f32; N] = [-0.31, 0.27, -0.19, 0.33, -0.07, 0.11, -0.26, 0.04];
/// Input diffuser: step lengths (s), per-line polarity and shuffle.
const DIFF_STEPS: [f32; 4] = [0.008, 0.016, 0.032, 0.064];
const DIFF_SHUFFLE: [usize; N] = [3, 6, 0, 5, 2, 7, 4, 1];

struct Shimmer {
    loop_buf: [Vec<f32>; N],
    loop_mask: usize,
    w: u64,
    diff_buf: [[Vec<f32>; N]; 4],
    diff_mask: usize,
    diff_len: [[usize; N]; 4],
    diff_flip: [[f32; N]; 4],
    shift: [Shifter; N],
    pre: [Biquad; N],
    damp: [OnePole; N],
    hp: [OnePole; N],
    /// Smoothed loop time, samples.
    time: f32,
    lfo: [f32; 3],
    fb: [f32; N],
    peak: f32,
    rng: Rng,
    ratio_set: u8,
}

impl Shimmer {
    fn new() -> Self {
        Self {
            loop_buf: Default::default(),
            loop_mask: 0,
            w: 0,
            diff_buf: Default::default(),
            diff_mask: 0,
            diff_len: [[1; N]; 4],
            diff_flip: [[1.0; N]; 4],
            shift: Default::default(),
            pre: [Biquad::default(); N],
            damp: [OnePole::default(); N],
            hp: [OnePole::default(); N],
            time: 0.0,
            lfo: [0.0; 3],
            fb: [0.0; N],
            peak: 0.0,
            rng: Rng(0x2545_F491),
            ratio_set: u8::MAX,
        }
    }

    fn prepare(&mut self, sr: f32) {
        let size = ((MAX_TIME_S * 1.4 + 0.01) * sr) as usize;
        let size = size.next_power_of_two();
        self.loop_mask = size - 1;
        for b in &mut self.loop_buf {
            *b = vec![0.0; size];
        }
        let dsize = ((DIFF_STEPS[3] * sr) as usize + 4).next_power_of_two();
        self.diff_mask = dsize - 1;
        let mut rng = Rng(0x1234_5678);
        for (s, step) in self.diff_buf.iter_mut().enumerate() {
            for (c, b) in step.iter_mut().enumerate() {
                *b = vec![0.0; dsize];
                // each line's delay inside its own slice of the step's range
                let lo = DIFF_STEPS[s] * c as f32 / N as f32;
                let hi = DIFF_STEPS[s] * (c + 1) as f32 / N as f32;
                self.diff_len[s][c] = ((lo + (hi - lo) * rng.uni()) * sr).max(1.0) as usize;
                self.diff_flip[s][c] = if rng.next() & 1 == 0 { 1.0 } else { -1.0 };
            }
        }
        let ssize = ((SHIFT_WIN_S * 1.3 * sr) as usize + 8).next_power_of_two();
        for s in &mut self.shift {
            s.buf = vec![0.0; ssize];
            s.mask = ssize - 1;
        }
        for h in &mut self.hp {
            h.set(sr, 150.0);
        }
        self.ratio_set = u8::MAX;
        self.reset();
    }

    fn reset(&mut self) {
        for b in &mut self.loop_buf {
            b.iter_mut().for_each(|x| *x = 0.0);
        }
        self.reset_state();
    }

    /// [`Self::reset`] without zeroing the feedback loop (megabytes at high rates, too slow
    /// for the audio thread): only for a parked chain, whose tail already decayed it to silence.
    fn reset_state(&mut self) {
        for step in &mut self.diff_buf {
            for b in step.iter_mut() {
                b.iter_mut().for_each(|x| *x = 0.0);
            }
        }
        for s in &mut self.shift {
            s.clear();
        }
        for f in &mut self.pre {
            f.clear();
        }
        for f in self.damp.iter_mut().chain(&mut self.hp) {
            f.z = 0.0;
        }
        self.time = 0.0;
        self.fb = [0.0; N];
        self.rng = Rng(0x2545_F491);
    }

    /// Ratio per line for an interval choice.
    fn ratio(sel: u8, line: usize) -> (f32, bool) {
        let up = line.is_multiple_of(2);
        match sel {
            0 => (2.0, false),
            1 => (1.498_307, false),
            2 => (0.5, false),
            3 => (4.0, false),
            4 => (if up { 2.0 } else { 0.5 }, false),
            5 => (if up { 1.006_956 } else { 0.993_092 }, false),
            _ => (2.0, true),
        }
    }

    fn control(&mut self, e: &Eff, sr: f32) {
        if self.ratio_set != e.s_pitch {
            self.ratio_set = e.s_pitch;
            for (i, f) in self.pre.iter_mut().enumerate() {
                let (r, _) = Self::ratio(e.s_pitch, i);
                f.set(sr, (0.45 * sr / r.max(1.0)).min(18_000.0), std::f32::consts::FRAC_1_SQRT_2, false);
            }
        }
        for f in &mut self.damp {
            f.set(sr, e.s_damp);
        }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], e: &Eff, time_s: f32, sr: f32, drift: f32) -> [f32; 2] {
        // smoothed loop time: a change glides like tape instead of jumping
        let target = time_s * sr;
        if self.time <= 0.0 {
            self.time = target;
        }
        self.time += (target - self.time) * (1.0 / (0.15 * sr));
        let g = e.s_fb;
        let input_gain = (1.0 - g * g).sqrt().max(0.3);
        // input: L/R alternating over the lines, then (blended by Diffusion) the diffuser
        let mut v = [0.0f32; N];
        for (c, s) in v.iter_mut().enumerate() {
            *s = x[c % 2] * input_gain;
        }
        let direct = v;
        let di = self.w as usize;
        for s in 0..4 {
            for (c, val) in v.iter_mut().enumerate() {
                let b = &mut self.diff_buf[s][c];
                b[di & self.diff_mask] = *val;
                *val = b[di.wrapping_sub(self.diff_len[s][c]) & self.diff_mask] * self.diff_flip[s][c];
            }
            let mut sh = [0.0f32; N];
            for c in 0..N {
                sh[DIFF_SHUFFLE[c]] = v[c];
            }
            v = sh;
            hadamard8(&mut v);
        }
        let d = e.s_diff;
        for c in 0..N {
            v[c] = direct[c] * (1.0 - d) + v[c] * d;
        }
        // read the lines (3 of them slowly modulated), filter, shift
        let w = self.w;
        let mut y = [0.0f32; N];
        let win = SHIFT_WIN_S * sr;
        let mod_depth = 0.0008 * sr * drift;
        for (c, out) in y.iter_mut().enumerate() {
            let len = (self.time * (1.0 + d * SPREAD[c])).max(8.0);
            let m = if c < 3 { self.lfo[c].sin() * mod_depth } else { 0.0 };
            let pos = w as f64 - (len + m) as f64;
            let mut s = hermite(&self.loop_buf[c], self.loop_mask, pos);
            s = self.damp[c].lp(s);
            s = self.hp[c].hp(s);
            let (r, rev) = Self::ratio(e.s_pitch, c);
            let shifted = self.shift[c].tick(self.pre[c].tick(s), r, rev, win, &mut self.rng);
            *out = s + (shifted - s) * e.s_amt;
        }
        for (k, ph) in self.lfo.iter_mut().enumerate() {
            *ph = (*ph + 2.0 * PI * [0.23, 0.31, 0.41][k] / sr) % (2.0 * PI);
        }
        // Householder feedback (−1 so equal lines keep their polarity), soft-clipped
        let sum: f32 = y.iter().sum::<f32>() * (2.0 / N as f32);
        let wi = w as usize & self.loop_mask;
        for c in 0..N {
            let fbv = soft(-(y[c] - sum) * g);
            self.fb[c] = fbv;
            self.loop_buf[c][wi] = flush(v[c] + fbv);
        }
        self.w += 1;
        let l = (y[0] + y[2] + y[4] + y[6]) * 0.5;
        let r = (y[1] + y[3] + y[5] + y[7]) * 0.5;
        self.peak = self.peak.max(l.abs().max(r.abs()));
        [l, r]
    }
}

/// Linear to ±0.5, then a tanh knee to ±1: the loop is untouched at normal levels.
#[inline]
fn soft(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.5 {
        x
    } else {
        x.signum() * (0.5 + 0.5 * saturate_tanh((a - 0.5) * 2.0))
    }
}

/// Output safety: linear to −1 dBFS, then a soft knee that never exceeds 0 dBFS.
#[inline]
fn safety(x: f32) -> f32 {
    const T: f32 = 0.891;
    let a = x.abs();
    if a <= T {
        x
    } else {
        x.signum() * (T + (1.0 - T) * saturate_tanh((a - T) / (1.0 - T)))
    }
}

// ---------------------------------------------------------------------------------------------
// The effect

pub struct Bloom {
    sr: f32,
    raw: [f32; idx::RAW],
    e: Eff,
    grains: Grains,
    res: Resonate,
    shim: Shimmer,
    /// Smoothed stage mixes.
    mg: f32,
    mr: f32,
    ms: f32,
    /// Route in use and the fade between routes (1 = full, falls to 0, switches, rises).
    route: u8,
    xf: f32,
    gnorm: f32,
    lc: [Biquad; 2],
    hc: [Biquad; 2],
    cut_set: (f32, f32),
    duck_env: f32,
    duck_gain: f32,
    dry_pow: f32,
    wet_pow: f32,
    lev: f32,
    drift: f32,
    drift_target: f32,
    rng: Rng,
    ctrl: u32,
    bpm: f64,
    prepared: bool,
    /// Pulse: free-running phase (beats) while the song is stopped, its cycle, its held random
    /// value, and the smoothed 0..1 output.
    l_free: f64,
    l_cycle: i64,
    l_rand: f32,
    l_u: f32,
    /// Wet filter (ZDF state-variable low-pass) and how often its coefficients refresh.
    f_ic: [[f32; 2]; 2],
    f_g: f32,
    f_k: f32,
    /// Smoothed colour: cutoff (log2 Hz), resonance, drive, and the low/high cuts (Hz).
    c_cut: f32,
    c_res: f32,
    c_drive: f32,
    c_lc: f32,
    c_hc: f32,
    /// Sample clock of the filter's coefficient refresh (independent of block boundaries).
    f_clk: u32,
    /// How far the filter is engaged, 0..1.
    f_on: f32,
}

impl Default for Bloom {
    fn default() -> Self {
        let mut raw = [0.0; idx::RAW];
        raw[idx::G_SIZE] = 120.0;
        raw[idx::G_DENS] = 12.0;
        raw[idx::R_DECAY] = 1.5;
        raw[idx::S_TIME] = 180.0;
        raw[idx::S_DAMP] = 8000.0;
        raw[idx::LOWCUT] = 20.0;
        raw[idx::HIGHCUT] = 20000.0;
        let e = effective(&raw);
        Self {
            sr: 48_000.0,
            raw,
            e,
            grains: Grains::new(),
            res: Resonate::new(),
            shim: Shimmer::new(),
            mg: 0.0,
            mr: 0.0,
            ms: 0.0,
            route: 0,
            xf: 1.0,
            gnorm: 1.0,
            lc: [Biquad::default(); 2],
            hc: [Biquad::default(); 2],
            cut_set: (0.0, 0.0),
            duck_env: 0.0,
            duck_gain: 1.0,
            dry_pow: 0.0,
            wet_pow: 0.0,
            lev: 1.0,
            drift: 0.0,
            drift_target: 0.0,
            rng: Rng(0xC0FF_EE11),
            ctrl: 0,
            bpm: 120.0,
            prepared: false,
            l_free: 0.0,
            l_cycle: i64::MIN,
            l_rand: 0.5,
            l_u: 1.0,
            f_ic: [[0.0; 2]; 2],
            f_g: 1.0,
            f_k: 2.0,
            c_cut: e.f_cut.log2(),
            c_res: e.f_res,
            c_drive: e.drive,
            c_lc: e.lowcut,
            c_hc: e.highcut,
            f_clk: 0,
            f_on: 0.0,
        }
    }
}

impl Bloom {
    /// The effective parameters in use (tests, demos).
    pub fn eff(&self) -> Eff {
        self.e
    }

    /// The state a silent stretch leaves (everything but the delay lines and the leveler).
    fn settle(&mut self) {
        self.res.reset();
        for f in self.lc.iter_mut().chain(&mut self.hc) {
            f.clear();
        }
        self.mg = self.e.g_mix;
        self.mr = self.e.r_mix;
        self.ms = self.e.s_mix;
        self.route = self.e.route;
        self.xf = 1.0;
        self.gnorm = Grains::norm_target(&self.e, self.bpm);
        self.duck_env = 0.0;
        self.duck_gain = 1.0;
        self.dry_pow = 0.0;
        self.wet_pow = 0.0;
        self.drift = 0.0;
        self.drift_target = 0.0;
        self.rng = Rng(0xC0FF_EE11);
        self.ctrl = 0;
        self.l_free = 0.0;
        self.l_cycle = i64::MIN;
        self.l_rand = 0.5;
        self.l_u = 1.0;
        self.f_ic = [[0.0; 2]; 2];
        self.f_clk = 0;
        self.f_on = if self.e.f_cut < 19_900.0 { 1.0 } else { 0.0 };
        self.c_cut = self.e.f_cut.log2();
        self.c_res = self.e.f_res;
        self.c_drive = self.e.drive;
        self.c_lc = self.e.lowcut;
        self.c_hc = self.e.highcut;
        self.cut_set = (0.0, 0.0);
    }

    fn control(&mut self) {
        let sr = self.sr;
        let e = self.e;
        let a = smooth_coef(sr, 0.03, CTRL as f32);
        self.mg += (e.g_mix - self.mg) * a;
        self.mr += (e.r_mix - self.mr) * a;
        self.ms += (e.s_mix - self.ms) * a;
        if self.mg < 1e-4 && e.g_mix == 0.0 {
            self.mg = 0.0;
        }
        if self.mr < 1e-4 && e.r_mix == 0.0 {
            self.mr = 0.0;
        }
        if self.ms < 1e-4 && e.s_mix == 0.0 {
            self.ms = 0.0;
        }
        let gt = Grains::norm_target(&e, self.bpm);
        self.gnorm += (gt - self.gnorm) * a;
        if e.r_mix > 0.0 || self.mr > 0.0 {
            self.res.control(sr, CTRL, e.r_decay, e.r_inharm);
        }
        self.shim.control(&e, sr);
        // the cuts glide to a new setting (in octaves, about 20 ms) instead of jumping
        let ca = smooth_coef(sr, 0.02, CTRL as f32);
        let glide = |c: &mut f32, t: f32| {
            let next = (c.log2() + (t.log2() - c.log2()) * ca).exp2();
            *c = if (next / t - 1.0).abs() < 1e-4 { t } else { next };
        };
        glide(&mut self.c_lc, e.lowcut);
        glide(&mut self.c_hc, e.highcut);
        if self.cut_set != (self.c_lc, self.c_hc) {
            self.cut_set = (self.c_lc, self.c_hc);
            for f in &mut self.lc {
                f.set(sr, self.c_lc, std::f32::consts::FRAC_1_SQRT_2, true);
            }
            for f in &mut self.hc {
                f.set(sr, self.c_hc, std::f32::consts::FRAC_1_SQRT_2, false);
            }
        }
        // drift: a slow random walk, new target about every 2 s
        if self.rng.uni() < CTRL as f32 / (2.0 * sr) {
            self.drift_target = self.rng.bi();
        }
        self.drift += (self.drift_target - self.drift) * smooth_coef(sr, 0.8, CTRL as f32);
        // leveler: hold the wet output near the input's loudness, only while there is input
        if self.dry_pow > 1e-5 && self.wet_pow > 1e-9 {
            let want = (self.dry_pow / self.wet_pow).sqrt().clamp(0.25, 8.0);
            let t = if want < self.lev { 0.4 } else { 0.8 };
            self.lev += (want - self.lev) * smooth_coef(sr, t, CTRL as f32);
        }
        // a route change dips the output for 15 ms each way
        if self.route != e.route {
            self.xf -= CTRL as f32 / (0.015 * sr);
            if self.xf <= 0.0 {
                self.xf = 0.0;
                self.route = e.route;
                self.shim.reset();
                self.res.reset();
                self.res.retune(&e, sr);
            }
        } else if self.xf < 1.0 {
            self.xf = (self.xf + CTRL as f32 / (0.015 * sr)).min(1.0);
        }
    }

    #[inline]
    fn grains(&mut self, x: [f32; 2], beat: Option<f64>) -> [f32; 2] {
        let e = &self.e;
        // the Pulse on Grains lets grains start only while it is up; on Pitch it steps them
        let pulse_on = e.l_beats > 0.0 && e.l_depth > 0.0;
        let gate = !(pulse_on && e.l_target == 2 && self.l_u < e.l_depth * 0.95);
        let pulse_st = if pulse_on && e.l_target == 3 { snap_down(e, self.l_u * 12.0 * e.l_depth) } else { 0.0 };
        if !e.g_hold {
            self.grains.record(x, e.g_fb);
        }
        // spawn: on the grid while the song plays, free-running otherwise
        if e.g_beats > 0.0 {
            match beat {
                Some(b) => {
                    let cell = (b / e.g_beats).floor() as i64;
                    if cell != self.grains.last_cell {
                        self.grains.last_cell = cell;
                        if gate {
                            self.grains.spawn(e, self.sr, self.drift * e.drift, pulse_st);
                        }
                    }
                }
                None => {
                    self.grains.next -= 1.0;
                    if self.grains.next <= 0.0 {
                        self.grains.next += e.g_beats * 60.0 / self.bpm * self.sr as f64;
                        if gate {
                            self.grains.spawn(e, self.sr, self.drift * e.drift, pulse_st);
                        }
                    }
                }
            }
        } else {
            self.grains.next -= 1.0;
            if self.grains.next <= 0.0 {
                let jitter = 1.0 + 0.2 * self.rng.bi();
                self.grains.next += (self.sr / e.g_rate * jitter).max(1.0) as f64;
                if gate {
                    self.grains.spawn(e, self.sr, self.drift * e.drift, pulse_st);
                }
            }
        }
        let y = self.grains.play();
        let y = [y[0] * self.gnorm, y[1] * self.gnorm];
        self.grains.fb = y;
        self.grains.peak = self.grains.peak.max(y[0].abs().max(y[1].abs()));
        y
    }
}

impl Bloom {
    /// Advances the Pulse one sample: on the song's beat while it plays, free-running at its
    /// tempo while it is stopped. Edges (Square, Random) are smoothed over ~2 ms.
    #[inline]
    fn pulse(&mut self, beat: Option<f64>, beats_per_sample: f64) {
        let e = &self.e;
        if e.l_beats <= 0.0 || e.l_depth <= 0.0 {
            self.l_u = 1.0;
            return;
        }
        let b = match beat {
            Some(b) => {
                self.l_free = b;
                b
            }
            None => {
                self.l_free += beats_per_sample;
                self.l_free
            }
        };
        let pos = b / e.l_beats;
        let cycle = pos.floor() as i64;
        let ph = (pos - pos.floor()) as f32;
        if cycle != self.l_cycle {
            self.l_cycle = cycle;
            self.l_rand = self.rng.uni();
        }
        let u = match e.l_shape {
            0 => 0.5 - 0.5 * (2.0 * PI * ph).cos(),
            1 => 1.0 - (2.0 * ph - 1.0).abs(),
            // falls from 1 to 0 and jumps back: a sidechain pump when it moves the level
            2 => 1.0 - ph,
            3 => {
                if ph < 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            _ => self.l_rand,
        };
        // the ramp's own jump is the musical point (an attack): smoothed less
        let t = if e.l_shape == 2 { 0.001 } else { 0.002 };
        self.l_u += (u - self.l_u) * smooth_coef(self.sr, t, 1.0);
    }

    /// The wet path's colour: a resonant low-pass (moved by the Pulse on Filter), then drive.
    #[inline]
    fn color(&mut self, x: [f32; 2]) -> [f32; 2] {
        let e = self.e;
        // cutoff, resonance and drive glide (about 20 ms) so edits and automation never click
        let a = smooth_coef(self.sr, 0.02, 1.0);
        self.c_cut += (e.f_cut.log2() - self.c_cut) * a;
        self.c_res += (e.f_res - self.c_res) * a;
        self.c_drive += (e.drive - self.c_drive) * a;
        if e.drive == 0.0 && self.c_drive < 1e-5 {
            self.c_drive = 0.0;
        }
        let swept = e.l_beats > 0.0 && e.l_depth > 0.0 && e.l_target == 0;
        let cut = self.c_cut.exp2();
        let clk = self.f_clk;
        self.f_clk = (clk + 1) & 7;
        let mut y = x;
        // the filter fades in (10 ms) when it engages and out when it opens fully, so its
        // state starting from rest never steps the output
        let want = cut < 19_900.0 || swept;
        if want || self.f_on > 0.0 {
            let fade = 1.0 / (0.01 * self.sr);
            self.f_on = if want { (self.f_on + fade).min(1.0) } else { (self.f_on - fade).max(0.0) };
            if clk == 0 || self.f_on <= fade {
                let f = if swept { cut * 2f32.powf(-4.0 * e.l_depth * (1.0 - self.l_u)) } else { cut };
                self.f_g = (PI * (f / self.sr).clamp(1e-4, 0.45)).tan();
                // Q from 0.5 (no peak) to about 12
                self.f_k = 2.0 - 1.92 * self.c_res;
            }
            let (g, k) = (self.f_g, self.f_k);
            let a1 = 1.0 / (1.0 + g * (g + k));
            let a2 = g * a1;
            let a3 = g * a2;
            for (ch, v) in y.iter_mut().enumerate() {
                let [ic1, ic2] = &mut self.f_ic[ch];
                let v3 = *v - *ic2;
                let v1 = a1 * *ic1 + a2 * v3;
                let v2 = *ic2 + a2 * *ic1 + a3 * v3;
                *ic1 = flush(2.0 * v1 - *ic1);
                *ic2 = flush(2.0 * v2 - *ic2);
                *v += (v2 - *v) * self.f_on;
            }
            if self.f_on == 0.0 {
                self.f_ic = [[0.0; 2]; 2];
            }
        }
        let d = self.c_drive;
        if d > 0.0 {
            // unity for small signals, rounding the loud ones; the leveler restores the level
            let g = 1.0 + 7.0 * d;
            for v in &mut y {
                *v = saturate_tanh(*v * g) / g * (1.0 + d);
            }
        }
        y
    }
}

#[inline]
fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

impl Processor for Bloom {
    fn prepare(&mut self, sr: f32, _max_block: usize) {
        self.sr = sr;
        self.grains.prepare(sr);
        self.res.prepare(sr);
        self.shim.prepare(sr);
        self.cut_set = (0.0, 0.0);
        self.prepared = true;
        self.reset();
    }

    fn set_params(&mut self, p: &ParamBlock) {
        self.raw.copy_from_slice(&p.values[..idx::RAW]);
        let e = effective(&self.raw);
        let retune = !self.res.planned
            || (e.r_key, e.r_scale, e.r_voice) != (self.e.r_key, self.e.r_scale, self.e.r_voice)
            || e.r_inharm != self.e.r_inharm
            || e.r_bright != self.e.r_bright
            || e.r_decay != self.e.r_decay;
        self.e = e;
        if retune && self.prepared {
            self.res.retune(&e, self.sr);
        }
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = crate::processor::NoDenormals::new();
        self.bpm = if ctx.bpm > 1.0 { ctx.bpm } else { 120.0 };
        if !self.res.planned {
            let e = self.e;
            self.res.retune(&e, self.sr);
        }
        let beats_per_sample = self.bpm / 60.0 / self.sr as f64;
        let duck_a = smooth_coef(self.sr, 0.005, 1.0);
        let duck_r = smooth_coef(self.sr, 0.25, 1.0);
        let pow_a = smooth_coef(self.sr, 0.8, 1.0);
        // meter peaks fall by half in about 100 ms
        let fall = (-(l.len() as f32) / (0.15 * self.sr)).exp();
        self.grains.peak *= fall;
        self.shim.peak *= fall;
        for i in 0..l.len() {
            if self.ctrl == 0 {
                self.control();
            }
            self.ctrl = (self.ctrl + 1) % CTRL;
            let e = self.e;
            let x = [l[i], r[i]];
            let beat = ctx.playing.then_some(ctx.beat + i as f64 * beats_per_sample);
            self.pulse(beat, beats_per_sample);
            let use_g = self.mg > 0.0;
            let use_r = self.mr > 0.0;
            let (mg, mr, ms) = (self.mg, self.mr, self.ms);
            let mid = match self.route {
                // Modal: Resonate, then Grains
                1 => {
                    let a = if use_r { lerp2(x, self.res.process(x), mr) } else { x };
                    if use_g {
                        let g = self.grains(a, beat);
                        lerp2(a, g, mg)
                    } else {
                        a
                    }
                }
                // Parallel: both from the input
                2 => {
                    let g = if use_g { self.grains(x, beat) } else { [0.0; 2] };
                    let rr = if use_r { self.res.process(x) } else { [0.0; 2] };
                    let both = if mg > 0.0 && mr > 0.0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
                    let keep = 1.0 - mg.max(mr);
                    [x[0] * keep + (g[0] * mg + rr[0] * mr) * both, x[1] * keep + (g[1] * mg + rr[1] * mr) * both]
                }
                // Serial: Grains, then Resonate
                _ => {
                    let a = if use_g {
                        let g = self.grains(x, beat);
                        lerp2(x, g, mg)
                    } else {
                        x
                    };
                    if use_r {
                        lerp2(a, self.res.process(a), mr)
                    } else {
                        a
                    }
                }
            };
            let out = if ms > 0.0 {
                let t = if e.s_beats > 0.0 { (e.s_beats * 60.0 / self.bpm) as f32 } else { e.s_time };
                let t = t.clamp(0.015, MAX_TIME_S);
                let s = self.shim.process(mid, &e, t, self.sr, e.drift);
                lerp2(mid, s, ms)
            } else {
                mid
            };
            // wet conditioning: cuts, duck, leveler, route fade, safety
            let mut y = [self.hc[0].tick(self.lc[0].tick(out[0])), self.hc[1].tick(self.lc[1].tick(out[1]))];
            y = self.color(y);
            let dry_peak = x[0].abs().max(x[1].abs());
            let k = if dry_peak > self.duck_env { duck_a } else { duck_r };
            self.duck_env += (dry_peak - self.duck_env) * k;
            let env_db = 20.0 * self.duck_env.max(1e-6).log10();
            let amount = ((env_db + 40.0) / 34.0).clamp(0.0, 1.0);
            self.duck_gain = 1.0 - e.duck * amount * 0.75;
            self.dry_pow += (0.5 * (x[0] * x[0] + x[1] * x[1]) - self.dry_pow) * pow_a;
            self.wet_pow += (0.5 * (y[0] * y[0] + y[1] * y[1]) - self.wet_pow) * pow_a;
            let pump = if e.l_beats > 0.0 && e.l_target == 1 { 1.0 - e.l_depth * 0.9 * (1.0 - self.l_u) } else { 1.0 };
            let gain = self.duck_gain * self.lev * self.xf * pump;
            y[0] = safety(y[0] * gain);
            y[1] = safety(y[1] * gain);
            l[i] = y[0];
            r[i] = y[1];
        }
        // the record keeps nothing while the grains are off: turning them on starts afresh
        if self.mg == 0.0 && self.e.g_mix == 0.0 && self.grains.hist > 0 {
            self.grains.hist = 0;
            self.grains.voices = [Grain::default(); MAX_GRAINS];
        }
        if self.ms == 0.0 && self.e.s_mix == 0.0 && self.shim.time > 0.0 {
            self.shim.reset();
        }
    }

    fn reset(&mut self) {
        self.grains.reset();
        self.shim.reset();
        self.lev = 1.0;
        self.settle();
    }

    /// After a silence longer than every tail: the delay lines already hold (near) zeros, so
    /// they are not zeroed again (tens of MB at 192 kHz, an xrun in one callback), and the
    /// leveler keeps the gain it learnt — it only adapts while there is input, so silence
    /// would have left it where it was.
    fn park(&mut self) {
        self.grains.reset_state();
        self.shim.reset_state();
        self.settle();
    }

    fn latency_samples(&self) -> usize {
        0
    }

    fn tail_samples(&self) -> Option<usize> {
        let e = &self.e;
        if e.g_hold && e.g_mix > 0.0 {
            return None; // a held record plays on by itself
        }
        let sr = self.sr;
        let mut t = 0.1f32;
        if e.g_mix > 0.0 {
            // grains keep reading the last seconds of the record, and feed back into it
            t = t.max(BUF_S + e.g_size + if e.g_fb > 0.0 { 2.0 } else { 0.0 });
        }
        if e.r_mix > 0.0 {
            t = t.max(e.r_decay * 2.4);
        }
        if e.s_mix > 0.0 {
            let loop_t = if e.s_beats > 0.0 { (e.s_beats * 60.0 / self.bpm) as f32 } else { e.s_time };
            let g = e.s_fb.max(1e-3);
            // passes until −140 dB, through the line length
            t = t.max(loop_t * 1.35 * (-7.0 / g.log10()).min(2000.0) + SHIFT_WIN_S);
        }
        Some((t * 2.0 * sr) as usize)
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        let buf_len = BUF_S * self.sr;
        let mut k = 0;
        for v in self.grains.voices.iter().filter(|v| v.on) {
            if k >= meter::GRAINS {
                break;
            }
            let val = (v.st.round() + 48.0).max(1.0) + (v.back / buf_len).clamp(0.0, 0.999);
            out[meter::GRAIN0 + k] = if v.step < 0.0 { -val } else { val };
            k += 1;
        }
        for o in &mut out[meter::GRAIN0 + k..meter::GRAIN0 + meter::GRAINS] {
            *o = 0.0;
        }
        let mut k = 0;
        for s in self.res.slots.iter().filter(|s| s.state == 1) {
            if k >= meter::MODES {
                break;
            }
            let db = 20.0 * s.env.max(1e-9).log10();
            let lvl = ((db + 60.0) / 60.0).clamp(0.0, 0.999);
            out[meter::MODE0 + k] = (s.midi * 10.0).round() + lvl;
            k += 1;
        }
        for o in &mut out[meter::MODE0 + k..meter::MODE0 + meter::MODES] {
            *o = 0.0;
        }
        out[meter::SHIMMER] = self.shim.peak;
        out[meter::GRAIN_LEVEL] = self.grains.peak;
        out[meter::LEVELER] = 20.0 * self.lev.max(1e-6).log10();
        out[meter::DUCK] = 20.0 * self.duck_gain.max(1e-6).log10();
    }
}

#[cfg(test)]
#[path = "bloom_tests.rs"]
mod tests;
