//! Pulse's synthesized drum voices: every factory sound is made here, from oscillators, noise
//! and filters (no samples ship).
//!
//! One [`Src`] plays one hit of one voice family. The family and its variant are picked per
//! lane (and per layer); the lane's Tune, Decay, Tone, Character and Bend reach every family,
//! each in its own way (the table in the module docs of [`super`]). Parameters are latched at
//! the hit, as on a drum machine; only glide moves a sounding hit's pitch.
//!
//! Oscillators read the shared sine table ([`fast_sin`]); square waves (hats, cymbals, cowbell)
//! are polyBLEP band-limited; filters are the shared [`Svf`]. Every envelope is exponential in
//! samples with its time in seconds, so the sound is the same at every sample rate.

use crate::dsp::flush;
use crate::dsp::shared::noise::Rng;
use crate::dsp::shared::osc::{fast_sin, poly_blep, SINE_N};
use crate::dsp::shared::svf::{Svf, SvfCoefs};

use super::kick::KickSpec;

pub type Sine = [f32; SINE_N + 1];

/// The voice families (row option lists; index = [`v`] constant).
pub const VOICES: [&str; 18] = [
    "Off", "Boom", "Thump", "Kick", "Snap", "Clap", "Tom", "Tok", "Bell", "Hat", "Ride", "Crash", "Shake", "Hand", "Friction", "Jingle",
    "Log", "Zap",
];

pub mod v {
    pub const OFF: usize = 0;
    /// Long resonant boom kick (808-style); plays as a tuned bass with glide.
    pub const BOOM: usize = 1;
    /// Swept punchy kick (909-style): Tune, Attack (Character), Decay, Sweep (Bend).
    pub const THUMP: usize = 2;
    /// The kick designer's five layers (Kick mode's sound).
    pub const KICK: usize = 3;
    /// Tone-plus-noise snare: Tune, Tone, Snappy (Character).
    pub const SNAP: usize = 4;
    /// Clap: 1–8 noise bursts and a tail: Spread (Character), Decay, Tone.
    pub const CLAP: usize = 5;
    /// Toms and congas: pitched pings with bend.
    pub const TOM: usize = 6;
    /// Rim shot, claves, clicks, wood block.
    pub const TOK: usize = 7;
    /// Cowbell (two squares through a band-pass), agogô two-tone, FM bell.
    pub const BELL: usize = 8;
    /// Closed, open, pedal, sizzle hats: six inharmonic squares and noise.
    pub const HAT: usize = 9;
    pub const RIDE: usize = 10;
    pub const CRASH: usize = 11;
    /// Shakers and maracas: noise grains with a shake curve.
    pub const SHAKE: usize = 12;
    /// Hand drum with four strokes (open, slap, mute, heel).
    pub const HAND: usize = 13;
    /// Friction drum (cuíca-style squeak and moan).
    pub const FRICTION: usize = 14;
    /// Tambourine and pandeiro jingles, optional skin.
    pub const JINGLE: usize = 15;
    /// Amapiano log drum: FM knock, pitch blip, glide.
    pub const LOG: usize = 16;
    /// Laser and sweep FX hits.
    pub const ZAP: usize = 17;
}

/// What each variant (1–4) of a family is, for the lane page.
pub const VARIANT_NAMES: [[&str; 4]; 18] = [
    ["-", "-", "-", "-"],
    ["Long 808", "Short 808", "Distorted 808", "Pure sub"],
    ["909", "Hard", "Short", "Deep"],
    ["Designer", "Designer", "Designer", "Designer"],
    ["Snare", "Rim snare", "Brush", "Piccolo"],
    ["Classic", "Tight", "Big", "Snap"],
    ["Tom", "Conga", "Timbale", "Bongo"],
    ["Rim", "Clave", "Click", "Wood block"],
    ["Cowbell", "Agogô high", "Agogô low", "FM bell"],
    ["Closed", "Open", "Pedal", "Sizzle"],
    ["Ride", "Bell", "Dark ride", "Wash"],
    ["Crash", "China", "Splash", "Reverse"],
    ["Shaker", "Maracas", "Cabasa", "Egg"],
    ["Open", "Slap", "Mute", "Heel"],
    ["Squeak up", "Moan down", "Up and down", "Wobble"],
    ["Tambourine", "Pandeiro", "Sleigh", "Shaken"],
    ["Classic log", "Woody", "Deep", "Hollow"],
    ["Down", "Up", "Noise sweep", "Pew"],
];

/// Swing and pump families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Low = 0,
    Snare = 1,
    Hats = 2,
    Perc = 3,
    Fx = 4,
}

pub fn family(kind: usize) -> Family {
    match kind {
        v::BOOM | v::THUMP | v::KICK | v::LOG => Family::Low,
        v::SNAP | v::CLAP => Family::Snare,
        v::HAT | v::RIDE | v::CRASH | v::SHAKE | v::JINGLE => Family::Hats,
        v::ZAP => Family::Fx,
        _ => Family::Perc,
    }
}

/// The family's natural pitch at Tune 0 (Hz). Kicks take the face's Kick Pitch instead.
pub fn base_freq(kind: usize, var: usize) -> f32 {
    match kind {
        v::BOOM | v::THUMP | v::KICK => 49.0,
        v::SNAP => [185.0, 230.0, 185.0, 250.0][var & 3],
        v::CLAP => 1100.0,
        v::TOM => [110.0, 210.0, 330.0, 400.0][var & 3],
        v::TOK => [1650.0, 2500.0, 4000.0, 800.0][var & 3],
        v::BELL => [540.0, 900.0, 675.0, 700.0][var & 3],
        v::HAT | v::RIDE | v::CRASH => 400.0,
        v::SHAKE => [6500.0, 8000.0, 9500.0, 5000.0][var & 3],
        v::HAND => 200.0,
        v::FRICTION => 500.0,
        v::JINGLE => 7500.0,
        v::LOG => 98.0,
        v::ZAP => 300.0,
        _ => 100.0,
    }
}

/// Whether a family has a musical pitch worth snapping to the song key.
pub fn pitched(kind: usize) -> bool {
    matches!(kind, v::BOOM | v::THUMP | v::KICK | v::TOM | v::BELL | v::HAND | v::LOG | v::FRICTION)
}

/// A hit's sound, resolved when it is triggered.
#[derive(Clone, Copy, Debug)]
pub struct HitSpec {
    pub kind: usize,
    pub var: usize,
    /// Fundamental (Hz), tune, key and age applied.
    pub freq: f32,
    /// Decay multiplier (0.1..10).
    pub decay: f32,
    /// -1..1
    pub tone: f32,
    /// Character 0..1 (family-specific: snappy, attack, spread, density…).
    pub chr: f32,
    /// Bend / sweep depth 0..1.
    pub bend: f32,
    /// Linear amplitude.
    pub amp: f32,
    /// Start from this pitch and glide to `freq` (Hz; 0 = no glide).
    pub glide_from: f32,
    pub glide_ms: f32,
    pub seed: u32,
}

impl Default for HitSpec {
    fn default() -> Self {
        HitSpec {
            kind: 0,
            var: 0,
            freq: 100.0,
            decay: 1.0,
            tone: 0.0,
            chr: 0.5,
            bend: 0.3,
            amp: 1.0,
            glide_from: 0.0,
            glide_ms: 0.0,
            seed: 1,
        }
    }
}

/// Per-sample multiplier of an exponential that falls 60 dB in `secs`.
#[inline]
pub fn t60(secs: f32, sr: f32) -> f32 {
    (-6.907_755 / (secs.max(1e-4) * sr)).exp()
}

/// Per-sample multiplier of an exponential with time constant `tau` seconds.
#[inline]
pub fn tau_k(tau: f32, sr: f32) -> f32 {
    (-1.0 / (tau.max(1e-5) * sr)).exp()
}

/// The square wave of the metal bank (polyBLEP band-limited), phase in cycles.
#[inline]
fn square(ph: f32, dt: f32) -> f32 {
    let mut s = if ph < 0.5 { 1.0 } else { -1.0 };
    s += poly_blep(ph, dt);
    let p2 = ph + 0.5;
    s -= poly_blep(p2 - p2.floor(), dt);
    s
}

/// The 808-style metal bank's ratios (to 400 Hz).
const METAL: [f32; 6] = [0.513_25, 0.761, 0.924, 1.306_75, 1.35, 2.0];

/// Circular-membrane mode ratios for the Hand voice.
const MEMBRANE: [f32; 5] = [1.0, 1.59, 2.14, 2.30, 2.65];

/// One sounding layer of a hit.
#[derive(Clone, Copy, Debug)]
pub struct Src {
    pub on: bool,
    kind: usize,
    var: usize,
    t: u32,
    isr: f32,
    sr: f32,
    /// Current base frequency and its glide target.
    f: f32,
    f_tgt: f32,
    f_k: f32,
    ph: [f32; 6],
    rat: [f32; 6],
    am: [f32; 6],
    mk: [f32; 6],
    pe: f32,
    pe_k: f32,
    pe2: f32,
    pe2_k: f32,
    pe_st: f32,
    lin: f32,
    lin_step: f32,
    a: f32,
    a_k: f32,
    b: f32,
    b_k: f32,
    c: f32,
    c_k: f32,
    att: f32,
    att_step: f32,
    n: Rng,
    s1: Svf,
    s2: Svf,
    c1: SvfCoefs,
    c2: SvfCoefs,
    x: [f32; 16],
    cnt: u32,
    nxt: u32,
    sp: u32,
    hold: f32,
    grain: f32,
    gain: f32,
}

impl Default for Src {
    fn default() -> Self {
        Src {
            on: false,
            kind: 0,
            var: 0,
            t: 0,
            isr: 1.0 / 48_000.0,
            sr: 48_000.0,
            f: 100.0,
            f_tgt: 100.0,
            f_k: 0.0,
            ph: [0.0; 6],
            rat: [1.0; 6],
            am: [0.0; 6],
            mk: [1.0; 6],
            pe: 0.0,
            pe_k: 0.0,
            pe2: 0.0,
            pe2_k: 0.0,
            pe_st: 0.0,
            lin: 0.0,
            lin_step: 0.0,
            a: 0.0,
            a_k: 0.0,
            b: 0.0,
            b_k: 0.0,
            c: 0.0,
            c_k: 0.0,
            att: 1.0,
            att_step: 0.0,
            n: Rng::new(1),
            s1: Svf::default(),
            s2: Svf::default(),
            c1: SvfCoefs::default(),
            c2: SvfCoefs::default(),
            x: [0.0; 16],
            cnt: 0,
            nxt: 0,
            sp: 0,
            hold: 0.0,
            grain: 0.0,
            gain: 1.0,
        }
    }
}

impl Src {
    pub fn kind(&self) -> usize {
        self.kind
    }

    /// The pitch the layer sounds now (Hz, for glides that start from it).
    pub fn pitch(&self) -> f32 {
        self.f
    }

    /// Moves the sounding pitch's target (808 bass glide, legato).
    pub fn glide_to(&mut self, freq: f32, ms: f32) {
        self.f_tgt = freq.clamp(5.0, 0.45 * self.sr);
        self.f_k = 1.0 - tau_k(ms.max(0.5) * 0.001 / 3.0, self.sr);
    }

    /// Starts a hit.
    pub fn trigger(&mut self, h: &HitSpec, kick: &KickSpec, sr: f32) {
        let sr = sr.max(8000.0);
        *self = Src { on: true, kind: h.kind, var: h.var & 3, sr, isr: 1.0 / sr, n: Rng::new(h.seed | 1), ..Src::default() };
        let freq = h.freq.clamp(5.0, 0.45 * sr);
        self.f_tgt = freq;
        if h.glide_from > 0.0 && h.glide_ms > 0.0 {
            self.f = h.glide_from.clamp(5.0, 0.45 * sr);
            self.f_k = 1.0 - tau_k(h.glide_ms * 0.001 / 3.0, sr);
        } else {
            self.f = freq;
        }
        let d = h.decay.clamp(0.05, 20.0);
        let (tone, chr, bend) = (h.tone.clamp(-1.0, 1.0), h.chr.clamp(0.0, 1.0), h.bend.clamp(0.0, 1.0));
        let var = self.var;
        self.gain = h.amp.max(0.0);
        self.a = 1.0;
        match h.kind {
            v::BOOM => {
                self.pe = 1.0;
                self.pe_st = 2.0 + bend * 10.0;
                self.pe_k = tau_k(0.012, sr);
                self.a_k = t60([1.1, 0.35, 0.9, 1.4][var] * d, sr);
                self.b = chr * 0.5;
                self.b_k = t60(0.004, sr);
                self.x[0] = if var == 2 { 3.0 + tone.max(0.0) * 3.0 } else { tone.max(0.0) * 2.0 };
                self.gain *= 0.9;
            }
            v::THUMP => {
                self.pe = 1.0;
                self.pe_st = 24.0 + bend * 24.0;
                self.pe_k = tau_k([0.010, 0.008, 0.006, 0.016][var], sr);
                self.a_k = t60([0.5, 0.45, 0.22, 0.8][var] * d, sr);
                self.b = chr;
                self.b_k = t60(0.006, sr);
                self.c1 = SvfCoefs::new(3000.0 * 2f32.powf(tone), 0.7, sr);
                self.x[0] = if var == 1 { 2.5 } else { tone.max(0.0) * 1.5 };
                self.gain *= 0.9;
            }
            v::KICK => self.kick_trigger(kick, d, sr),
            v::SNAP => {
                let f = if var == 3 { 1.35 } else { 1.0 };
                self.f *= f;
                self.f_tgt *= f;
                self.rat[1] = 1.78;
                self.pe = 1.0;
                self.pe_st = bend * 7.0;
                self.pe_k = tau_k(0.02, sr);
                self.a_k = t60([0.16, 0.09, 0.05, 0.11][var] * d, sr);
                self.x[0] = if var == 2 { 0.0 } else { 1.0 };
                self.b = if var == 2 { 1.0 } else { 0.35 + chr * 0.65 };
                self.b_k = t60([0.22, 0.12, 0.3, 0.15][var] * (0.5 + chr) * d, sr);
                self.c1 = SvfCoefs::new(1200.0 * 2f32.powf(tone * 1.5), 0.7, sr);
                self.c2 = SvfCoefs::new(9000.0 * 2f32.powf(tone), 0.7, sr);
                if var == 2 {
                    self.att = 0.0;
                    self.att_step = 1.0 / (0.012 * sr);
                }
            }
            v::CLAP => {
                let nb = [3 + (chr * 2.0).round() as u32, 2, 5 + (chr * 3.0).round() as u32, 1][var];
                let sp_ms = [6.0 + chr * 8.0, 4.0, 7.0 + chr * 8.0, 1.0][var];
                self.cnt = nb;
                self.sp = (sp_ms * 0.001 * sr).max(1.0) as u32;
                self.nxt = 0;
                self.a = 0.0;
                self.a_k = t60([0.18, 0.12, 0.4, 0.09][var] * d, sr);
                self.b_k = tau_k(0.003, sr);
                let fc = 1100.0 * 2f32.powf(tone * 1.2) * if var == 3 { 1.8 } else { 1.0 };
                self.c1 = SvfCoefs::new(fc, 1.2, sr);
                self.c2 = SvfCoefs::new(500.0, 0.7, sr);
                self.gain *= 1.6;
            }
            v::TOM => {
                let (rat, am): ([f32; 3], [f32; 3]) = match var {
                    0 => ([1.0, 1.5, 2.0], [1.0, 0.25, 0.05]),
                    1 => ([1.0, 1.59, 2.14], [1.0, 0.45, 0.2]),
                    2 => ([1.0, 2.3, 3.5], [1.0, 0.5, 0.35]),
                    _ => ([1.0, 1.59, 2.0], [1.0, 0.35, 0.1]),
                };
                let bright = 1.0 + tone;
                for i in 0..3 {
                    self.rat[i] = rat[i];
                    self.am[i] = am[i] * if i > 0 { bright } else { 1.0 };
                    self.mk[i] = t60([0.45, 0.28, 0.4, 0.16][var] * d / (1.0 + i as f32 * 0.6), sr);
                }
                self.pe = 1.0;
                self.pe_st = bend * 8.0;
                self.pe_k = tau_k(0.05, sr);
                self.a_k = t60([0.45, 0.28, 0.4, 0.16][var] * d, sr);
                self.b = 0.3 * chr + if var == 2 { 0.2 } else { 0.0 };
                self.b_k = t60(if var == 2 { 0.08 } else { 0.01 }, sr);
                self.c1 = SvfCoefs::new(3000.0, 0.8, sr);
                self.gain *= 0.85;
            }
            v::TOK => {
                let (rat, am, dec): ([f32; 3], [f32; 3], f32) = match var {
                    0 => ([1.0, 2.37, 0.0], [1.0, 0.4, 0.0], 0.035),
                    1 => ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.07),
                    2 => ([1.0, 0.0, 0.0], [0.4, 0.0, 0.0], 0.008),
                    _ => ([1.0, 1.63, 2.6], [1.0, 0.4, 0.2], 0.06),
                };
                self.rat[..3].copy_from_slice(&rat);
                self.am[..3].copy_from_slice(&am);
                self.a_k = t60(dec * d, sr);
                self.b = [0.6, 0.1, 1.0, 0.2][var] * (0.4 + chr);
                self.b_k = t60([0.002, 0.002, 0.004, 0.003][var], sr);
                self.c1 = SvfCoefs::new((self.f * 1.2).clamp(500.0, 0.45 * sr) * 2f32.powf(tone * 0.5), 1.5, sr);
                self.gain *= 0.8;
            }
            v::BELL => match var {
                0 => {
                    self.rat[1] = 1.48;
                    self.c1 = SvfCoefs::new(2600.0 * 2f32.powf(tone), 2.0, sr);
                    self.b = 0.6;
                    self.b_k = t60(0.05, sr);
                    self.a_k = t60(0.35 * d, sr);
                    self.gain *= 1.3;
                }
                1 | 2 => {
                    self.rat[..3].copy_from_slice(&[1.0, 2.76, 5.4]);
                    self.am[..3].copy_from_slice(&[1.0, 0.4 * (1.0 + tone), 0.15 * (1.0 + tone)]);
                    self.a_k = t60(0.5 * d, sr);
                    for i in 0..3 {
                        self.mk[i] = t60(0.5 * d / (1.0 + i as f32), sr);
                    }
                    self.gain *= 0.6;
                }
                _ => {
                    self.rat[1] = 3.5;
                    self.a_k = t60(0.9 * d, sr);
                    self.c = 1.0;
                    self.c_k = t60(0.3 * d, sr);
                    self.x[0] = 1.0 + chr * 3.0;
                    self.gain *= 0.5;
                }
            },
            v::HAT | v::RIDE | v::CRASH => {
                let scale = self.f / 400.0 * [1.0, 1.15, 1.3][h.kind - v::HAT];
                for i in 0..6 {
                    self.rat[i] = METAL[i] * scale * 400.0;
                }
                let (bp, hp, q) = match h.kind {
                    v::HAT => (10_000.0, 7000.0, 0.8),
                    v::RIDE => (8000.0, 4000.0, 1.0),
                    _ => (7000.0, 3500.0, 0.5),
                };
                let tf = 2f32.powf(tone * 0.5);
                self.c1 = SvfCoefs::new(bp * tf, q, sr);
                self.c2 = SvfCoefs::new(hp * tf, 0.7, sr);
                let dec = match h.kind {
                    v::HAT => [0.06, 0.45, 0.035, 0.8][var],
                    v::RIDE => [1.6, 1.2, 1.0, 2.2][var],
                    _ => [2.4, 1.8, 0.8, 0.08][var],
                };
                self.a_k = t60(dec * d, sr);
                // metal versus noise
                self.x[0] = match h.kind {
                    v::HAT => (0.3 + 0.6 * chr) * if var == 3 { 0.5 } else { 1.0 },
                    v::RIDE => 0.5 + 0.4 * chr,
                    _ => 0.2 + 0.4 * chr,
                };
                // ride bell partials
                self.x[1] = if h.kind == v::RIDE && var == 1 { 0.5 } else { 0.0 };
                self.x[2] = if h.kind == v::CRASH && var == 1 { 2.0 } else { 0.0 };
                if h.kind == v::HAT && var == 2 {
                    self.att = 0.0;
                    self.att_step = 1.0 / (0.002 * sr);
                    self.gain *= 0.6;
                }
                if h.kind == v::CRASH && var == 3 {
                    self.att = 0.0;
                    self.att_step = 1.0 / (0.4 * d * sr);
                } else if h.kind == v::CRASH {
                    self.att = 0.0;
                    self.att_step = 1.0 / (0.002 * sr);
                }
                self.gain *= match h.kind {
                    v::HAT => 2.2,
                    v::RIDE => 1.6,
                    _ => 1.5,
                };
            }
            v::SHAKE => {
                self.att = 0.0;
                self.att_step = 1.0 / ((0.005 + chr * 0.03) * sr);
                self.a_k = t60([0.06, 0.05, 0.12, 0.09][var] * d, sr);
                self.c1 = SvfCoefs::new(self.f * 2f32.powf(tone), 1.5, sr);
                self.c2 = SvfCoefs::new(3000.0, 0.7, sr);
                self.hold = 1.0;
                self.gain *= 2.0;
            }
            v::HAND => {
                let (am, dec, noise, pitch): ([f32; 5], f32, f32, f32) = match var {
                    0 => ([1.0, 0.5, 0.3, 0.2, 0.1], 0.45, 0.15, 0.0),
                    1 => ([0.6, 0.7, 0.8, 0.7, 0.6], 0.12, 0.8, 0.0),
                    2 => ([1.0, 0.3, 0.1, 0.0, 0.0], 0.06, 0.1, 0.0),
                    _ => ([1.0, 0.15, 0.0, 0.0, 0.0], 0.15, 0.05, -3.0),
                };
                let pf = 2f32.powf(pitch / 12.0);
                self.f *= pf;
                self.f_tgt *= pf;
                for i in 0..5 {
                    self.rat[i] = MEMBRANE[i];
                    self.am[i] = am[i] * if i > 0 { 1.0 + tone * 0.6 } else { 1.0 };
                    self.mk[i] = t60(dec * d / (1.0 + i as f32 * 0.5), sr);
                }
                self.pe = 1.0;
                self.pe_st = bend * if var == 3 { 4.0 } else { 2.0 };
                self.pe_k = tau_k(0.02, sr);
                self.a_k = t60(dec * d, sr);
                self.b = noise * (0.5 + chr);
                self.b_k = t60(if var == 1 { 0.006 } else { 0.01 }, sr);
                self.c1 = SvfCoefs::new(if var == 3 { 900.0 } else { 2500.0 }, 0.7, sr);
                self.x[0] = if var == 3 { 1.0 } else { 0.0 };
                self.gain *= 0.55;
            }
            v::FRICTION => {
                let dur = 0.35 * d;
                self.x[0] = (dur * sr).max(1.0);
                self.x[1] = 4.0 + bend * 16.0;
                self.att = 0.0;
                self.att_step = 1.0 / (0.015 * sr);
                self.a_k = t60(0.4 * dur, sr);
                self.c1 = SvfCoefs::new((self.f * 2.0).min(0.45 * sr), 4.0 + chr * 6.0, sr);
                self.x[2] = 0.1 + tone.max(0.0) * 0.2;
                self.gain *= 0.7;
            }
            v::JINGLE => {
                let (nb, sp_ms, dec) = [(2, 12.0, 0.18), (2, 10.0, 0.16), (5, 30.0, 0.12), (1, 0.0, 0.3)][var];
                self.cnt = nb;
                self.sp = (sp_ms * 0.001 * sr).max(1.0) as u32;
                self.b_k = t60(dec * d * 0.5, sr);
                self.a = 0.0;
                self.a_k = t60(dec * d, sr);
                let tf = 2f32.powf(tone * 0.5);
                self.c1 = SvfCoefs::new(7500.0 * tf, 3.0, sr);
                self.c2 = SvfCoefs::new((11_000.0 * tf).min(0.45 * sr), 3.0, sr);
                if var == 3 {
                    self.att = 0.0;
                    self.att_step = 1.0 / (0.04 * sr);
                }
                // skin
                self.c = if var == 1 { 0.8 } else { 0.0 };
                self.c_k = t60(0.12 * d, sr);
                self.x[0] = 180.0 * 2f32.powf(bend * 0.5);
                self.hold = 1.0;
                self.gain *= 2.2 * (0.5 + chr);
            }
            v::LOG => {
                self.rat[1] = [1.0, 2.0, 0.5, 3.0][var];
                self.pe = 1.0;
                self.pe_st = 5.0 + bend * 12.0;
                self.pe_k = tau_k(0.012, sr);
                self.c = 1.0;
                self.c_k = tau_k(0.03, sr);
                self.x[0] = 1.5 + chr * 3.0;
                self.a_k = t60(0.28 * d, sr);
                self.c1 = SvfCoefs::new((2500.0 * 2f32.powf(tone * 1.5)).min(0.45 * sr), 0.7, sr);
                self.gain *= 0.9;
            }
            v::ZAP => {
                let dur = 0.15 * d;
                self.pe = 1.0;
                self.pe_st = 24.0 + bend * 24.0;
                self.pe_k = tau_k(dur / 3.0, sr);
                self.a_k = t60(dur, sr);
                self.x[0] = chr * 3.0;
                self.c1 = SvfCoefs::new(2000.0, 4.0, sr);
                self.gain *= 0.6;
            }
            _ => self.on = false,
        }
    }

    fn kick_trigger(&mut self, k: &KickSpec, d: f32, sr: f32) {
        self.pe = 1.0;
        self.pe2 = 1.0;
        self.pe_st = k.start_st;
        let tau = (k.sweep_s / 3.0).max(1e-4);
        self.pe_k = tau_k(tau, sr);
        let c = k.curve.clamp(-1.0, 1.0);
        self.pe2_k = tau_k(tau / (1.0 + c.abs() * 2.0), sr);
        self.lin = 1.0;
        self.lin_step = 1.0 / (k.sweep_s.max(1e-3) * 2.0 * sr);
        self.x[0] = k.body;
        self.x[1] = k.sub;
        self.x[2] = 1.0 + k.subharm * 4.0;
        self.x[3] = k.click;
        self.x[4] = k.knock;
        self.x[5] = c;
        // a following click or knock moves with the played pitch (over the kick's own)
        let follow = if k.ref_hz > 0.0 { (self.f / k.ref_hz).clamp(0.125, 8.0) } else { 1.0 };
        let knock_mul = if k.track_knock { follow } else { 1.0 };
        let click_mul = if k.track_click { follow } else { 1.0 };
        self.x[6] = (k.knock_freq * knock_mul).clamp(20.0, 0.45 * sr);
        self.x[7] = (k.click_type % 12) as f32;
        self.x[8] = (k.click_type / 12) as f32;
        self.x[9] = if k.gate > 0.0 { (k.decay_s * d * (1.0 - 0.9 * k.gate) * sr).max(64.0) } else { f32::MAX };
        self.x[10] = 1.0;
        self.a_k = t60(k.decay_s * d, sr);
        self.c = 1.0;
        self.c_k = t60(k.subdecay_s * d, sr);
        self.b = 1.0;
        let click_len = [0.0015, 0.003, 0.006, 0.004, 0.010][(k.click_type / 12).min(4)];
        self.b_k = t60(click_len, sr);
        let colour = 1000.0 * 2f32.powf((k.click_type % 12) as f32 / 4.0) * 2f32.powf(k.click_tone) * click_mul;
        self.c1 = SvfCoefs::new(colour.min(0.45 * sr), 0.9, sr);
        self.c2 = SvfCoefs::new(self.x[6], 6.0, sr);
        self.mk[0] = t60(k.knock_decay_s, sr);
        self.am[0] = 1.0;
        self.gain *= 0.95;
    }

    /// Fades out quickly (a choke or a steal is handled by the hit; this ends a layer).
    pub fn stop(&mut self) {
        self.on = false;
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, sine: &Sine) -> f32 {
        if !self.on {
            return 0.0;
        }
        let isr = self.isr;
        if self.f_k > 0.0 {
            self.f += (self.f_tgt - self.f) * self.f_k;
        }
        if self.att < 1.0 {
            self.att = (self.att + self.att_step).min(1.0);
        }
        let mut y = match self.kind {
            v::BOOM => {
                let fr = self.f * pow2(self.pe_st * self.pe / 12.0);
                self.pe *= self.pe_k;
                self.ph[0] = wrap(self.ph[0] + fr * isr);
                self.ph[1] = wrap(self.ph[1] + fr * 4.0 * isr);
                let mut s = fast_sin(sine, self.ph[0]) * self.a;
                s += self.b * (0.5 * self.n.white() + 0.5 * fast_sin(sine, self.ph[1]));
                if self.x[0] > 0.0 {
                    let g = 1.0 + self.x[0];
                    s = (s * g).tanh() / g.tanh();
                }
                s
            }
            v::THUMP => {
                let fr = self.f * pow2(self.pe_st * self.pe / 12.0);
                self.pe *= self.pe_k;
                self.ph[0] = wrap(self.ph[0] + fr * isr);
                let click = self.s1.tick(&self.c1, self.n.white()).2 * self.b;
                let mut s = fast_sin(sine, self.ph[0]) * self.a + click * 0.5;
                if self.x[0] > 0.0 {
                    let g = 1.0 + self.x[0];
                    s = (s * g).tanh() / g.tanh();
                }
                s
            }
            v::KICK => self.kick_tick(sine),
            v::SNAP => {
                let fr = self.f * pow2(self.pe_st * self.pe / 12.0);
                self.pe *= self.pe_k;
                self.ph[0] = wrap(self.ph[0] + fr * isr);
                self.ph[1] = wrap(self.ph[1] + fr * self.rat[1] * isr);
                let body = (fast_sin(sine, self.ph[0]) + 0.6 * fast_sin(sine, self.ph[1])) * 0.6 * self.a * self.x[0];
                let hp = self.s1.tick(&self.c1, self.n.white()).2;
                let nz = self.s2.tick(&self.c2, hp).0;
                body + nz * self.b * 0.8
            }
            v::CLAP => {
                if self.cnt > 0 && self.t >= self.nxt {
                    self.b = 1.0;
                    self.cnt -= 1;
                    self.nxt = self.t + self.sp;
                    if self.cnt == 0 {
                        self.a = 1.0;
                    }
                }
                let bp = self.s1.tick(&self.c1, self.n.white()).1;
                let nz = self.s2.tick(&self.c2, bp).2;
                nz * (self.b + self.a * 0.7)
            }
            v::TOM => {
                let fr = self.f * pow2(self.pe_st * self.pe / 12.0);
                self.pe *= self.pe_k;
                let mut s = 0.0;
                for i in 0..3 {
                    self.ph[i] = wrap(self.ph[i] + fr * self.rat[i] * isr);
                    s += fast_sin(sine, self.ph[i]) * self.am[i];
                    self.am[i] *= self.mk[i];
                }
                let nz = self.s1.tick(&self.c1, self.n.white()).1 * self.b;
                s * 0.8 + nz
            }
            v::TOK => {
                let mut s = 0.0;
                for i in 0..3 {
                    if self.am[i] > 0.0 {
                        self.ph[i] = wrap(self.ph[i] + self.f * self.rat[i] * isr);
                        s += fast_sin(sine, self.ph[i]) * self.am[i];
                    }
                }
                let nz = self.s1.tick(&self.c1, self.n.white()).1 * self.b * 2.0;
                s * self.a + nz
            }
            v::BELL => match self.var {
                0 => {
                    let dt0 = self.f * isr;
                    let dt1 = self.f * self.rat[1] * isr;
                    self.ph[0] = wrap(self.ph[0] + dt0);
                    self.ph[1] = wrap(self.ph[1] + dt1);
                    let sq = 0.5 * (square(self.ph[0], dt0) + square(self.ph[1], dt1));
                    let bp = self.s1.tick(&self.c1, sq).1;
                    bp * (0.6 * self.b + 0.4 * self.a)
                }
                1 | 2 => {
                    let mut s = 0.0;
                    for i in 0..3 {
                        self.ph[i] = wrap(self.ph[i] + self.f * self.rat[i] * isr);
                        s += fast_sin(sine, self.ph[i]) * self.am[i];
                        self.am[i] *= self.mk[i];
                    }
                    s
                }
                _ => {
                    self.ph[1] = wrap(self.ph[1] + self.f * self.rat[1] * isr);
                    let m = fast_sin(sine, self.ph[1]) * self.x[0] * self.c;
                    self.ph[0] = wrap(self.ph[0] + self.f * isr);
                    fast_sin(sine, self.ph[0] + m * 0.159_155) * self.a
                }
            },
            v::HAT | v::RIDE | v::CRASH => {
                let mut m = 0.0;
                for i in 0..6 {
                    let dt = self.rat[i] * isr;
                    self.ph[i] = wrap(self.ph[i] + dt);
                    m += square(self.ph[i], dt);
                }
                m *= 1.0 / 6.0;
                let mut s = m * self.x[0] + self.n.white() * (1.0 - self.x[0]);
                if self.x[2] > 0.0 {
                    s = (s * (1.0 + self.x[2])).tanh();
                }
                let bp = self.s1.tick(&self.c1, s).1;
                let mut out = self.s2.tick(&self.c2, bp).2;
                if self.x[1] > 0.0 {
                    self.x[3] = wrap(self.x[3] + self.rat[3] * 0.574 * isr);
                    self.x[4] = wrap(self.x[4] + self.rat[5] * 0.55 * isr);
                    let bell = fast_sin(sine, self.x[3]) + fast_sin(sine, self.x[4]);
                    out += bell * self.x[1] * 0.15;
                }
                out * self.a
            }
            v::SHAKE => {
                self.grains(0.0007, 0.002);
                let bp = self.s1.tick(&self.c1, self.n.white()).1;
                let nz = self.s2.tick(&self.c2, bp).2;
                nz * self.a * self.grain
            }
            v::HAND => {
                let fr = self.f * pow2(self.pe_st * self.pe / 12.0);
                self.pe *= self.pe_k;
                let mut s = 0.0;
                for i in 0..5 {
                    if self.am[i] > 1e-6 {
                        self.ph[i] = wrap(self.ph[i] + fr * self.rat[i] * isr);
                        s += fast_sin(sine, self.ph[i]) * self.am[i];
                        self.am[i] *= self.mk[i];
                    }
                }
                let o = self.s1.tick(&self.c1, self.n.white());
                let nz = if self.x[0] > 0.0 { o.0 } else { o.2 } * self.b;
                s * 0.7 + nz
            }
            v::FRICTION => {
                let x = (self.t as f32 / self.x[0]).min(1.0);
                let depth = self.x[1];
                let st = match self.var {
                    0 => depth * x - depth * 0.3,
                    1 => depth * (1.0 - x) - depth * 0.3,
                    2 => depth * fast_sin(sine, x * 0.5) - depth * 0.3,
                    _ => depth * 0.5 * fast_sin(sine, x * 6.0),
                };
                let fr = self.f * pow2(st / 12.0);
                self.ph[0] = wrap(self.ph[0] + fr * isr);
                let tone = fast_sin(sine, self.ph[0]) + 0.4 * fast_sin(sine, self.ph[0] * 2.0);
                let breath = self.s1.tick(&self.c1, self.n.white()).1 * self.x[2];
                let env = if self.t as f32 > 0.6 * self.x[0] {
                    self.a *= self.a_k;
                    self.a
                } else {
                    1.0
                };
                (tone * 0.6 + breath) * env
            }
            v::JINGLE => {
                if self.cnt > 0 && self.t >= self.nxt {
                    self.b = 1.0;
                    self.cnt -= 1;
                    self.nxt = self.t + self.sp;
                    if self.cnt == 0 {
                        self.a = 1.0;
                    }
                }
                self.grains(0.0004, 0.0015);
                let w = self.n.white();
                let j = self.s1.tick(&self.c1, w).1 + self.s2.tick(&self.c2, w).1;
                let mut s = j * (self.b * 0.7 + self.a * 0.5) * self.grain;
                if self.c > 1e-5 {
                    self.ph[0] = wrap(self.ph[0] + self.x[0] * (1.0 + self.c) * isr);
                    s += fast_sin(sine, self.ph[0]) * self.c * 0.25;
                    self.c *= self.c_k;
                }
                s
            }
            v::LOG => {
                let fr = self.f * pow2(self.pe_st * self.pe / 12.0);
                self.pe *= self.pe_k;
                self.ph[1] = wrap(self.ph[1] + fr * self.rat[1] * isr);
                let m = fast_sin(sine, self.ph[1]) * self.x[0] * self.c;
                self.c *= self.c_k;
                self.ph[0] = wrap(self.ph[0] + fr * isr);
                let s = fast_sin(sine, self.ph[0] + m * 0.159_155) * self.a;
                self.s1.tick(&self.c1, s).0
            }
            v::ZAP => {
                let st = match self.var {
                    1 => self.pe_st * (1.0 - self.pe) - 12.0,
                    _ => self.pe_st * self.pe - 12.0,
                };
                self.pe *= self.pe_k;
                let fr = (self.f * pow2(st / 12.0)).min(0.45 / isr);
                self.ph[0] = wrap(self.ph[0] + fr * isr);
                match self.var {
                    2 => {
                        if self.t % 32 == 0 {
                            self.c1 = SvfCoefs::new(fr * 4.0, 4.0, 1.0 / isr);
                        }
                        self.s1.tick(&self.c1, self.n.white()).1 * self.a * 2.0
                    }
                    3 => {
                        self.ph[1] = wrap(self.ph[1] + fr * 2.0 * isr);
                        let m = fast_sin(sine, self.ph[1]) * self.x[0];
                        fast_sin(sine, self.ph[0] + m * 0.159_155) * self.a
                    }
                    _ => fast_sin(sine, self.ph[0]) * self.a,
                }
            }
            _ => 0.0,
        };
        // envelopes common to most families (Friction runs its own)
        if self.kind != v::FRICTION && self.kind != v::KICK {
            self.a = flush(self.a * self.a_k);
        }
        self.b = flush(self.b * self.b_k);
        if !matches!(self.kind, v::LOG | v::JINGLE | v::KICK) {
            self.c = flush(self.c * self.c_k);
        }
        y *= self.gain * self.att;
        self.t = self.t.wrapping_add(1);
        let alive = self.a > 1e-4
            || self.b > 1e-4
            || self.cnt > 0
            || (self.kind == v::KICK && self.c > 1e-4)
            || (self.kind == v::FRICTION && (self.t as f32) < self.x[0]);
        if !alive || self.t as f32 > 20.0 * self.sr {
            self.on = false;
        }
        if !y.is_finite() {
            self.on = false;
            return 0.0;
        }
        flush(y)
    }

    /// Random amplitude grains (shakers, jingles): a new level every `min..max` seconds,
    /// smoothed.
    #[inline]
    fn grains(&mut self, min: f32, max: f32) {
        if self.t as f32 >= self.x[15] {
            let r = 0.5 + 0.5 * self.n.white();
            self.hold = 0.35 + 0.65 * r;
            let gap = min + (max - min) * (0.5 + 0.5 * self.n.white());
            self.x[15] = self.t as f32 + (gap * self.sr).floor() + 1.0;
        }
        self.grain += (self.hold - self.grain) * 0.08;
    }

    #[inline]
    fn kick_tick(&mut self, sine: &Sine) -> f32 {
        let isr = self.isr;
        let c = self.x[5];
        let shape = if c >= 0.0 { (1.0 - c) * self.pe + c * self.lin } else { (1.0 + c) * self.pe + (-c) * self.pe2 };
        self.pe *= self.pe_k;
        self.pe2 *= self.pe2_k;
        self.lin = (self.lin - self.lin_step).max(0.0);
        let fr = self.f * pow2(self.pe_st * shape / 12.0);
        // body
        self.ph[0] = wrap(self.ph[0] + fr * isr);
        let body = fast_sin(sine, self.ph[0]) * self.a * self.x[0];
        // sub: the tail note with harmonics from a gentle shaper
        self.ph[1] = wrap(self.ph[1] + self.f * isr);
        let g = self.x[2];
        let sub = (fast_sin(sine, self.ph[1]) * g).tanh() / g.tanh() * self.c * self.x[1];
        // click
        let mut click = 0.0;
        if self.b > 1e-5 {
            let kind = self.x[8] as usize;
            let w = self.n.white();
            click = match kind {
                0 => self.s1.tick(&self.c1, w).2,
                1 => self.s1.tick(&self.c1, w).1 * 2.0,
                2 => {
                    self.ph[2] = wrap(self.ph[2] + self.c1_freq_hint() * isr);
                    fast_sin(sine, self.ph[2])
                }
                3 => {
                    let cf = self.c1_freq_hint() * (1.0 + 6.0 * self.b);
                    self.ph[2] = wrap(self.ph[2] + cf.min(0.45 / isr) * isr);
                    fast_sin(sine, self.ph[2])
                }
                _ => self.s1.tick(&self.c1, w * w * w * 3.0).0,
            } * self.b
                * self.x[3];
        }
        // knock: a resonant mid peak, rung by the start of the hit
        let mut knock = 0.0;
        if self.x[4] > 0.0 && self.am[0] > 1e-5 {
            let exc = if self.t < 8 { 1.0 } else { 0.0 };
            knock = self.s2.tick(&self.c2, exc).1 * self.am[0] * self.x[4] * 3.0;
            self.am[0] *= self.mk[0];
        }
        self.a = flush(self.a * self.a_k);
        self.c = flush(self.c * self.c_k);
        if self.t as f32 > self.x[9] {
            self.x[10] = flush(self.x[10] * 0.995);
        }
        (body + sub + click + knock) * self.x[10]
    }

    #[inline]
    fn c1_freq_hint(&self) -> f32 {
        1000.0 * pow2(self.x[7] / 4.0)
    }
}

#[inline]
fn wrap(p: f32) -> f32 {
    if p >= 1.0 {
        p - p.floor()
    } else {
        p
    }
}

/// 2^x, fast enough for per-sample pitch envelopes.
#[inline]
pub fn pow2(x: f32) -> f32 {
    x.exp2()
}

/// Hz of a MIDI note (A4 = 440).
#[inline]
pub fn note_hz(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

/// MIDI note (fractional) of a frequency.
#[inline]
pub fn hz_note(hz: f32) -> f32 {
    69.0 + 12.0 * (hz.max(1e-3) / 440.0).log2()
}

/// The note nearest `note` that is the key's root or fifth (`key` 0 = C … 11 = B).
pub fn snap_to_key(note: f32, key: usize) -> f32 {
    let mut best = note;
    let mut bd = f32::MAX;
    for oct in -1..11 {
        for iv in [0.0f32, 7.0] {
            let cand = key as f32 + iv + 12.0 * oct as f32;
            let d = (cand - note).abs();
            if d < bd {
                bd = d;
                best = cand;
            }
        }
    }
    best
}
