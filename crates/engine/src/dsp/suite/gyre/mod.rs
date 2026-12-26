//! Gyre: every steady-cycle modulation job and the stereo image in one device (design:
//! `stinstudio-suite/gyre.md`).
//!
//! ```text
//! in ─ band router (Safe Bass / act on lows, mids or highs; LR4, parked when off) ─┬─ untouched bands ────────────────┐
//!                                                                                 └─ effect band(s) ─┬─ MODE ENGINE ─┐ │
//!                                         dry (aligned to the engine's latency) ◀─┘   (old mode fades│out 30 ms)    │ │
//!                                         mix (× duck) ─ Mono safe ─ output gain ─ guard ─ out ◀──────────────────┴─┘
//! clock (song-locked or free LFO, rhythm, step, random, envelope, MIDI trigger) ─▶ MODE ENGINE
//! ```
//!
//! **Modes** (row `mode`): **Chorus** (`chorus.rs`: Chorus, Ensemble, Vibrato, Doubler,
//! Dimension, Multi; the old engine Chorus as voice Classic), **Flange** (`flange.rs`: Classic,
//! Through-zero, Barberpole up/down, Multi-voice, key-tuned, diffusion), **Phase** (`phase.rs`:
//! 2–24 stages, 6 characters, 6 move sources; the old Phaser as voice Classic), **Rotary**
//! (`rotary.rs`: horn and drum with inertia, two mics, drive, cabinet), **Tremolo**
//! (`tremolo.rs`: tremolo, autopan, harmonic), **Shift** (`shift.rs`: Hilbert frequency
//! shifter, ring mod, shifting echo), **Width** (`width.rs`: width, 4-band width, spread, Haas,
//! bass mono, mid/side, pan, polarity, swap; the old Stereo as voice Classic).
//!
//! **Reusable engines** (other suite devices run these rather than their own copies):
//! [`width::WidthCore`] / [`width::WidthSettings`] / [`width::BassMono`] (Crest's Image, Carve,
//! Lens's Health fixes), [`flange::FlangeCore`], [`phase::PhaseCore`], [`rotary::Rotary`],
//! [`shift::FreqShifter`], [`shift::RingMod`], [`shift::Hilbert`].
//!
//! **How it runs**: the control work (engine settings, crossovers, discrete changes) happens
//! every [`CTL`] frames on the absolute frame count; LFO, smoothing and audio run per sample; the
//! clock keeps its own beat count and only follows the host on a jump. So the output does not
//! depend on the host's block size (bit-identical for any split; the compat voices, which take
//! whole host blocks, aside). A mode change hands the input to the new engine over 30 ms while
//! the old one fades out; choice changes inside a mode (style, stages, type, cabinet …) dip the
//! wet 10 ms down, switch and come back. Every engine's memory is allocated in `prepare` (sized
//! for the rate, 192 kHz included); `process` never allocates, locks or waits. Feedback paths
//! pass soft clips or limiters; the output passes [`kit::Guard`].
//!
//! **Latency**: 0, except Flange Through-zero ([`flange::TZF_LAT_S`], reported; the dry is
//! aligned and crossfades when it changes). **Tail**: the live engines' ring-out; `None` for a
//! shifting echo at or past 100 % feedback.
//!
//! **Choices made** (engineer and producer): Doubler reports no latency (its DELAY is the
//! copies' total delay, the shifter's look-back folded in: doubling is an offset anyway, and a
//! latency-free insert suits live play); chorus depth is a pitch amount so fast rates are never
//! seasick; Safe Haas is the default Haas (open question 2); bass mono uses a 48 dB/oct crossover
//! so the low end is really mono.
//!
//! # Plugging in
//!
//! What the studio has to add (none of it is sound code):
//! - **Catalog and registry**: `FxKind::Gyre` (in `takes_key` for the keyed Duck), the factory
//!   constructor, presets from [`presets::PRESETS`], values through `swap_data` (the table is
//!   [`params::PARAMS`], [`params::SLOTS`] values) or `MAX_PARAMS` 96 for the face.
//! - **UI**: the disc panel, [`params::FACES`] (each mode's 8 face controls in doc order),
//!   [`params::tooltip`], deep pages, the rhythm editor (rows `rhythm.*`), the Mono-safe badge
//!   ([`Gyre::mono_safe`]), the mix a mode switch should load ([`params::MODE_MIX_DEFAULT`]),
//!   one click to open Lens on the insert.
//! - **Project migration**: a saved `FxKind::Chorus` / `Phaser` / `Stereo` becomes Gyre Chorus /
//!   Phase / Width with `voice` = Classic, its parameter block handed over unchanged
//!   ([`Gyre::set_classic_chorus`], [`Gyre::set_classic_phaser`], [`Gyre::set_classic_stereo`] or
//!   `set_params`); "Unlock full mode" maps the old values onto Gyre's rows.
//! - **Song data**: the song key's root into `song_key`, the played note into `midi_note`
//!   (`note_events`), once the engine passes them; note-ons arrive through `note_ons` already
//!   (Note retrigger, the MIDI move).
//! - **Drawn LFO**: the shared curve editor writes a shape through [`Gyre::set_drawn_lfo`].
//! - **Mod bank**: the shared bank (the suite's private copies are not deduped yet) and the
//!   studio's "modulators on any parameter".
//! - **CPU bench** (`STIN_BENCH=1`) and the `bypass_declick` fixture.

pub mod chorus;
pub mod compat;
pub mod flange;
pub mod lfo;
pub mod params;
pub mod phase;
pub mod presets;
pub mod rotary;
pub mod shift;
pub mod tremolo;
pub mod util;
pub mod width;

#[cfg(test)]
mod tests;

use crate::processor::{FxData, NoDenormals, ParamBlock, ProcessCtx, Processor, Sidechain, METERS};

use super::super::shared::bands::{Splitter, Topology, MAX_BANDS};
use super::kit::{self, choice, from_normalized, sanitize, sanitize_one, Guard, Smooth};
use chorus::Chorus;
use compat::{ClassicChorus, ClassicPhaser, ClassicStereo};
use flange::{Flange, FlangeStyle};
use lfo::{coef_ms, hash_bi, shape, Clock, Glide, Trigger, DIV_BEATS, DRAWN_POINTS};
use params::{idx, MODES, MODE_CHORUS, MODE_FLANGE, MODE_PHASE, MODE_ROTARY, MODE_SHIFT, MODE_TREMOLO, MODE_WIDTH, PARAMS, SLOTS};
use phase::Phase;
use rotary::RotaryMode;
use shift::Shift;
use tremolo::Tremolo;
use util::Line;
use width::{Haas, SpreadMethod, WidthCore, WidthSettings};

/// Control period (frames).
pub const CTL: usize = 16;
/// Mode change: the new engine fades in, the old one out (s).
const XFADE_S: f32 = 0.03;
/// Choice change inside a mode: the wet dips this long each way (s).
const DIP_S: f32 = 0.01;
/// Compat voice in/out crossfade (s).
const COMPAT_XF_S: f32 = 0.025;
/// Latency change: the dry crossfades over this (s).
const DRY_XF_S: f32 = 0.04;
const LR4: usize = 3;

/// What every engine gets with its controls (updated each control tick).
#[derive(Clone, Copy, Debug, Default)]
pub struct Ctl {
    pub sr: f32,
    pub bpm: f64,
    /// The LFO's rate now (Hz), synced or free.
    pub rate_hz: f32,
    pub eco: bool,
    /// Jump to the targets, no glides (prepare, or an engine taking over from silence).
    pub snap: bool,
    /// Choice rows may change now.
    pub discrete_ok: bool,
    /// The song key's root (Hz, octave 4), if known.
    pub key_hz: Option<f32>,
    /// The played note (Hz).
    pub midi_hz: f32,
}

/// The modulation of one sample: LFO position (cycles; the right channel with the mode's
/// stereo offset) and the move source's value (-1..1, smoothed).
#[derive(Clone, Copy, Debug, Default)]
pub struct Mod {
    pub pos_l: f64,
    pub pos_r: f64,
    pub val_l: f32,
    pub val_r: f32,
}

/// The frequency a key-tracked engine sits on: song key or MIDI note (`track` 1 or 2).
pub fn key_freq(track: usize, cx: &Ctl) -> Option<f32> {
    match track {
        1 => cx.key_hz,
        2 => Some(cx.midi_hz),
        _ => None,
    }
}

fn note_hz(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

/// Width mode's settings from the table.
pub fn width_settings(v: &[f32; SLOTS], eco: bool) -> WidthSettings {
    let mut s = WidthSettings::neutral();
    s.width = v[idx::W_WIDTH] * 0.01;
    s.spread = v[idx::W_SPREAD] * 0.01;
    s.method = if choice(v[idx::W_METHOD], 2) == 0 { SpreadMethod::Velvet } else { SpreadMethod::CombPair };
    s.bass_hz = v[idx::W_BASS];
    s.bands = choice(v[idx::W_BANDS], 4) + 1;
    for k in 0..4 {
        s.band_width[k] = v[idx::W_B1 + k] * 0.01;
    }
    s.xovers.copy_from_slice(&v[idx::W_X1..idx::W_X1 + 3]);
    s.mid_db = v[idx::W_MID];
    s.side_db = v[idx::W_SIDE];
    s.pan = v[idx::W_PAN] * 0.01;
    s.haas = match choice(v[idx::W_HAAS], 3) {
        1 => Haas::Safe,
        2 => Haas::Plain,
        _ => Haas::Off,
    };
    s.haas_ms = v[idx::W_HAAS_MS];
    s.haas_right = choice(v[idx::W_HAAS_SIDE], 2) == 1;
    s.haas_mix = v[idx::W_HAAS_MIX] * 0.01;
    s.side_cut_hz = v[idx::W_SIDECUT];
    s.invert_l = v[idx::W_POL_L] >= 0.5;
    s.invert_r = v[idx::W_POL_R] >= 0.5;
    s.swap = v[idx::W_SWAP] >= 0.5;
    s.gain_db = v[idx::W_GAIN];
    s.eco = eco;
    s
}

/// Which compat voice runs: 0 none, 1 old Chorus, 2 old Phaser, 3 old Stereo.
fn compat_kind(v: &[f32; SLOTS]) -> u8 {
    if choice(v[idx::VOICE], 2) != 1 {
        return 0;
    }
    match choice(v[idx::MODE], MODES.len()) {
        MODE_CHORUS => 1,
        MODE_PHASE => 2,
        MODE_WIDTH => 3,
        _ => 0,
    }
}

/// The choice rows whose change dips the wet, per mode (rounded values are compared).
const DISCRETE: [&[usize]; 7] = [
    &[idx::CH_STYLE, idx::CH_VOICES, idx::CH_CHAR, idx::QUALITY],
    &[idx::FL_STYLE, idx::FL_VOICES, idx::FL_KEY],
    &[idx::PH_STAGES, idx::PH_CHAR, idx::QUALITY],
    &[idx::ROT_CAB],
    &[idx::TR_TYPE, idx::TR_LAW],
    &[idx::SH_TYPE, idx::SH_DIR, idx::SH_KEY, idx::SH_CARRIER, idx::SH_MONOIN],
    &[],
];

fn discrete_sig(mode: usize, v: &[f32; SLOTS]) -> [f32; 5] {
    let mut s = [0.0f32; 5];
    for (o, r) in s.iter_mut().zip(DISCRETE[mode].iter()) {
        *o = v[*r].round();
    }
    s
}

struct Engines {
    chorus: Chorus,
    flange: Flange,
    phase: Phase,
    rotary: RotaryMode,
    trem: Tremolo,
    shift: Shift,
    width: WidthCore,
}

impl Engines {
    fn control(&mut self, m: usize, v: &[f32; SLOTS], cx: &Ctl, md: &Mod) {
        match m {
            MODE_CHORUS => self.chorus.control(v, cx),
            MODE_FLANGE => self.flange.control(v, cx),
            MODE_PHASE => self.phase.control(v, cx, md),
            MODE_ROTARY => self.rotary.control(v, cx),
            MODE_TREMOLO => self.trem.control(v, cx),
            MODE_SHIFT => self.shift.control(v, cx),
            _ => {
                self.width.set(&width_settings(v, cx.eco));
                if cx.snap {
                    self.width.snap();
                }
            }
        }
    }

    #[inline]
    fn tick(&mut self, m: usize, xl: f32, xr: f32, md: &Mod) -> (f32, f32) {
        match m {
            MODE_CHORUS => self.chorus.tick(xl, xr, md),
            MODE_FLANGE => self.flange.tick(xl, xr, md),
            MODE_PHASE => self.phase.tick(xl, xr, md),
            MODE_ROTARY => self.rotary.tick(xl, xr),
            MODE_TREMOLO => self.trem.tick(xl, xr, md),
            MODE_SHIFT => self.shift.tick(xl, xr),
            _ => self.width.tick(xl, xr),
        }
    }

    fn reset(&mut self, m: usize) {
        match m {
            MODE_CHORUS => self.chorus.reset(),
            MODE_FLANGE => self.flange.reset(),
            MODE_PHASE => self.phase.reset(),
            MODE_ROTARY => self.rotary.reset(),
            MODE_TREMOLO => self.trem.reset(),
            MODE_SHIFT => self.shift.reset(),
            _ => self.width.reset(),
        }
    }

    fn tail_s(&self, m: usize) -> Option<f32> {
        Some(match m {
            MODE_CHORUS => self.chorus.tail_s(),
            MODE_FLANGE => self.flange.tail_s(),
            MODE_PHASE => self.phase.tail_s(),
            MODE_ROTARY => 0.2,
            MODE_TREMOLO => 0.02,
            MODE_SHIFT => return self.shift.tail_s(),
            _ => 0.05,
        })
    }

    fn latency(&self, m: usize) -> usize {
        if m == MODE_FLANGE {
            self.flange.latency()
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dip {
    Idle,
    Down,
    Up,
}

/// The Gyre device.
pub struct Gyre {
    sr: f32,
    max_block: usize,
    v: Box<[f32; SLOTS]>,
    eng: Option<Box<Engines>>,
    cx: Ctl,
    /// the engine heard, and the one fading out (if any)
    cur: usize,
    prev: Option<usize>,
    xf: f32,
    xf_step: f32,
    sig: [f32; 5],
    dip: Dip,
    dip_g: f32,
    dip_step: f32,
    first: bool,
    // modulation
    clock: Clock,
    glide: [Glide; 2],
    k_lfo: f32,
    off: f64,
    k_off: f64,
    trig: Trigger,
    env: f32,
    k_env_up: f32,
    k_env_down: f32,
    drawn: [f32; DRAWN_POINTS],
    note: bool,
    /// The last played note's key (`note_events`), over the `midi_note` row when set.
    played: Option<u8>,
    // band router
    split: [Splitter; 2],
    split_g: Smooth,
    split_cold: bool,
    band_w: [Smooth; 3],
    xo: [f32; 2],
    // duck
    duck_fast: f32,
    duck_slow: f32,
    duck_env: f32,
    duck_rel: f32,
    duck_depth: Smooth,
    duck_key: bool,
    // dry alignment
    dry: [Line; 4],
    lat: usize,
    lat_cur: usize,
    lat_old: usize,
    dry_xf: f32,
    dry_step: f32,
    // mix and output
    mix: Smooth,
    out: Smooth,
    safe: Smooth,
    guard: Guard,
    guard_c: Guard,
    // compat voices
    ch_c: ClassicChorus,
    ph_c: ClassicPhaser,
    st_c: ClassicStereo,
    cmp_cur: u8,
    cmp_g: f32,
    cmp_step: f32,
    sc_l: Vec<f32>,
    sc_r: Vec<f32>,
    frames: u64,
    meters: [f32; METERS],
}

impl Default for Gyre {
    fn default() -> Self {
        Self::new()
    }
}

impl Gyre {
    pub fn new() -> Self {
        let mut drawn = [0.0f32; DRAWN_POINTS];
        for (i, d) in drawn.iter_mut().enumerate() {
            *d = (std::f32::consts::TAU * i as f32 / DRAWN_POINTS as f32).sin();
        }
        Gyre {
            sr: 0.0,
            max_block: 0,
            v: kit::values_box::<SLOTS>(PARAMS),
            eng: None,
            cx: Ctl::default(),
            cur: 0,
            prev: None,
            xf: 1.0,
            xf_step: 0.0,
            sig: [0.0; 5],
            dip: Dip::Idle,
            dip_g: 1.0,
            dip_step: 0.0,
            first: true,
            clock: Clock::default(),
            glide: [Glide::default(); 2],
            k_lfo: 1.0,
            off: 0.0,
            k_off: 1.0,
            trig: Trigger::default(),
            env: 0.0,
            k_env_up: 1.0,
            k_env_down: 1.0,
            drawn,
            note: false,
            played: None,
            split: [Splitter::default(); 2],
            split_g: Smooth::default(),
            split_cold: true,
            band_w: [Smooth::default(); 3],
            xo: [150.0, 3000.0],
            duck_fast: 0.0,
            duck_slow: 0.0,
            duck_env: 0.0,
            duck_rel: 0.0,
            duck_depth: Smooth::default(),
            duck_key: false,
            dry: Default::default(),
            lat: 0,
            lat_cur: 0,
            lat_old: 0,
            dry_xf: 1.0,
            dry_step: 0.0,
            mix: Smooth::default(),
            out: Smooth::default(),
            safe: Smooth::default(),
            guard: Guard::default(),
            guard_c: Guard::with_ceiling(1.0e9),
            ch_c: ClassicChorus::default(),
            ph_c: ClassicPhaser::default(),
            st_c: ClassicStereo::default(),
            cmp_cur: 0,
            cmp_g: 0.0,
            cmp_step: 0.0,
            sc_l: Vec::new(),
            sc_r: Vec::new(),
            frames: 0,
            meters: [0.0; METERS],
        }
    }

    /// A whole value set (tests and off-thread setup; the audio thread uses `swap_data`).
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(SLOTS);
        self.v[..n].copy_from_slice(&v[..n]);
        sanitize(PARAMS, &mut self.v[..]);
    }

    pub fn values(&self) -> &[f32; SLOTS] {
        &self.v
    }

    /// The old Chorus's parameter block (Chorus mode, voice Classic).
    pub fn set_classic_chorus(&mut self, pb: &ParamBlock) {
        self.ch_c.set_params(pb);
    }
    /// The old Phaser's parameter block (Phase mode, voice Classic).
    pub fn set_classic_phaser(&mut self, pb: &ParamBlock) {
        self.ph_c.set_params(pb);
    }
    /// The old Stereo's parameter block (Width mode, voice Classic).
    pub fn set_classic_stereo(&mut self, pb: &ParamBlock) {
        self.st_c.set_params(pb);
    }

    /// A drawn LFO shape (one cycle, -1..1). Copy only: safe on the audio thread.
    pub fn set_drawn_lfo(&mut self, pts: &[f32; DRAWN_POINTS]) {
        for (d, p) in self.drawn.iter_mut().zip(pts) {
            *d = if p.is_finite() { p.clamp(-1.0, 1.0) } else { 0.0 };
        }
    }

    pub fn mode(&self) -> usize {
        choice(self.v[idx::MODE], MODES.len())
    }

    /// The Mono-safe badge: true when the current settings keep the mono sum unchanged (Safe on,
    /// Dimension, or a mono-safe Width setting). A promise from the settings, not a meter.
    pub fn mono_safe(&self) -> bool {
        let v = &self.v;
        if v[idx::SAFE] >= 0.5 {
            return true;
        }
        match self.mode() {
            MODE_WIDTH if compat_kind(v) == 0 => width_settings(v, false).mono_safe() && v[idx::MIX] >= 99.99,
            MODE_CHORUS => compat_kind(v) == 0 && choice(v[idx::CH_STYLE], 6) == chorus::STYLE_DIMENSION && v[idx::MIX] >= 99.99,
            _ => false,
        }
    }

    /// The rotary's live speeds (horn, drum) in Hz.
    pub fn rotary_speeds(&self) -> (f32, f32) {
        self.eng.as_ref().map(|e| e.rotary.rot.speeds()).unwrap_or((0.0, 0.0))
    }

    fn synced(&self) -> bool {
        choice(self.v[idx::LFO_SYNC], 2) == 1
    }

    /// The active mode's LFO rate (Hz, before Follow) and its stereo offset (cycles).
    fn rate_and_offset(&self, mode: usize) -> (f32, f64) {
        let v = &self.v;
        let (rate, off) = match mode {
            MODE_CHORUS => (v[idx::CH_RATE], 0.0),
            MODE_FLANGE => (v[idx::FL_RATE], v[idx::FL_SPREAD] / 360.0),
            MODE_PHASE => (v[idx::PH_RATE], v[idx::PH_STEREO] / 360.0),
            MODE_TREMOLO => (v[idx::TR_RATE], v[idx::TR_STEREO] / 360.0),
            _ => (1.0, 0.0),
        };
        (rate, off as f64)
    }

    fn make_ctl(&self, bpm: f64) -> Ctl {
        let v = &self.v;
        let mode = self.cur;
        let (rate, _) = self.rate_and_offset(mode);
        let rate_hz = if self.synced() { (bpm.max(1.0) / 60.0 / DIV_BEATS[choice(v[idx::LFO_DIV], DIV_BEATS.len())]) as f32 } else { rate };
        let key = choice(v[idx::SONG_KEY], params::KEYS.len());
        Ctl {
            sr: self.sr,
            bpm,
            rate_hz,
            eco: choice(v[idx::QUALITY], 2) == 1,
            snap: false,
            discrete_ok: false,
            key_hz: if key == 0 { None } else { Some(note_hz(59.0 + key as f32)) },
            midi_hz: note_hz(self.played.map_or(v[idx::MIDI_NOTE].round(), f32::from)),
        }
    }

    /// The modulation of this sample (advances the clock).
    #[inline]
    fn modulation(&mut self, bpm: f64, env: f32) -> Mod {
        let v = &self.v;
        let mode = self.cur;
        let (rate, off) = self.rate_and_offset(mode);
        let sync = self.synced();
        let follow = if mode == MODE_TREMOLO { 1.0 + 3.0 * v[idx::TR_FOLLOW] * 0.01 * env } else { 1.0 };
        let retrig = choice(v[idx::LFO_RETRIG], 3);
        let div = DIV_BEATS[choice(v[idx::LFO_DIV], DIV_BEATS.len())];
        // this sample's position, then the clock moves on (a bar line lands on phase 0)
        let pos_l = if sync { self.clock.beat / div } else { self.clock.free };
        // the stereo offset glides (a mode change or a knob move never jumps the right side)
        self.off += (off - self.off) * self.k_off;
        let pos_r = pos_l + self.off;
        let bar = self.clock.advance(bpm, self.sr, (rate * follow) as f64);
        if !sync && retrig == 1 && bar {
            self.clock.restart_free();
        }
        let src = match mode {
            MODE_FLANGE => [0, 2, 4, 3][choice(v[idx::FL_MOVE], 4)],
            MODE_PHASE => choice(v[idx::PH_MOVE], 6),
            _ => 0,
        };
        let shape_k = choice(v[idx::LFO_SHAPE], lfo::SHAPES.len());
        let decay = 1.0 / self.cx.rate_hz.max(0.05);
        let trig = self.trig.tick(self.sr, decay);
        let raw = |pos: f64| -> f32 {
            match src {
                1 => {
                    let n = v[idx::RH_STEPS].round().clamp(1.0, 8.0) as i64;
                    let k = (pos.floor() as i64).rem_euclid(n) as usize;
                    v[idx::RH_S1 + k] * 0.02 - 1.0
                }
                2 => hash_bi(pos.floor() as i64, 3),
                3 => shape(6, pos, &self.drawn),
                4 => 2.0 * env - 1.0,
                5 => 2.0 * trig - 1.0,
                _ => shape(shape_k, pos, &self.drawn),
            }
        };
        let (rl, rr) = (raw(pos_l), raw(pos_r));
        let k = self.k_lfo;
        let val_l = self.glide[0].tick(rl, k);
        let val_r = self.glide[1].tick(rr, k);
        Mod { pos_l, pos_r, val_l, val_r }
    }

    fn reload(&mut self) {
        let sr = self.sr;
        let v = &self.v;
        self.k_lfo = coef_ms(1.5 + 50.0 * v[idx::LFO_SMOOTH] * 0.01, sr);
        self.mix.set(v[idx::MIX] * 0.01);
        self.out.set(kit_db(v[idx::OUT]));
        self.safe.set(if v[idx::SAFE] >= 0.5 { 1.0 } else { 0.0 });
        self.duck_depth.set(v[idx::DUCK] * 0.01);
        self.duck_key = choice(v[idx::DUCK_SRC], 2) == 1;
        self.duck_rel = (-1.0 / (v[idx::DUCK_REL] * 0.001 * sr)).exp();
        // band router
        let mode = self.mode();
        let band = choice(v[idx::BAND], 4);
        let safe_bass = v[idx::SAFE_BASS] >= 0.5;
        let w = match band {
            1 => [1.0, 0.0, 0.0],
            2 => [0.0, 1.0, 0.0],
            3 => [0.0, 0.0, 1.0],
            _ => [if safe_bass { 0.0 } else { 1.0 }, 1.0, 1.0],
        };
        for (s, t) in self.band_w.iter_mut().zip(w) {
            s.set(t);
        }
        let routed = mode != MODE_WIDTH && compat_kind(v) == 0 && (band != 0 || safe_bass);
        self.split_g.set(if routed { 1.0 } else { 0.0 });
    }

    fn snap_shared(&mut self) {
        for s in [&mut self.mix, &mut self.out, &mut self.safe, &mut self.duck_depth, &mut self.split_g] {
            s.snap(s.target());
        }
        for s in self.band_w.iter_mut() {
            s.snap(s.target());
        }
        self.xo = self.xo_targets();
        self.set_split();
    }

    fn xo_targets(&self) -> [f32; 2] {
        let v = &self.v;
        let f1 = if choice(v[idx::BAND], 4) == 0 { v[idx::SAFE_HZ] } else { v[idx::BAND_LO] };
        let f1 = f1.min(0.3 * self.sr);
        let f2 = v[idx::BAND_HI].max(f1 * 1.5).min(0.45 * self.sr);
        [f1, f2]
    }

    fn set_split(&mut self) {
        let f = [self.xo[0] as f64, self.xo[1] as f64];
        for s in &mut self.split {
            s.set(3, &f, LR4, Topology::Coherent, self.sr as f64);
        }
    }

    /// Control tick: settings, mode and choice changes, crossovers.
    fn control_tick(&mut self, bpm: f64, md: &Mod, e: &mut Engines) {
        self.reload();
        let mode = self.mode();
        let mut cx = self.make_ctl(bpm);
        if self.first || mode != self.cur {
            if !self.first {
                self.prev = Some(self.cur);
                self.xf = 0.0;
            }
            self.cur = mode;
            cx = self.make_ctl(bpm);
            e.reset(mode);
            cx.snap = true;
            cx.discrete_ok = true;
            e.control(mode, &self.v, &cx, md);
            self.sig = discrete_sig(mode, &self.v);
            self.dip = Dip::Idle;
            self.dip_g = 1.0;
            self.first = false;
        } else {
            let sig = discrete_sig(mode, &self.v);
            if sig != self.sig && self.dip == Dip::Idle {
                self.dip = Dip::Down;
            }
            if self.dip == Dip::Down && self.dip_g <= 0.0 {
                cx.discrete_ok = true;
                self.sig = sig;
                e.reset(mode);
                e.control(mode, &self.v, &cx, md);
                cx.snap = true;
                self.dip = Dip::Up;
            }
            e.control(mode, &self.v, &cx, md);
        }
        self.cx = Ctl { snap: false, discrete_ok: false, ..cx };
        // latency follows the heard engine
        let lat = e.latency(self.cur);
        if lat != self.lat {
            self.lat_old = self.lat_cur;
            self.lat = lat;
            self.lat_cur = lat;
            self.dry_xf = 0.0;
        }
        // crossovers glide
        let want = self.xo_targets();
        if want != self.xo {
            let a = 1.0 - (-(CTL as f32) / (0.03 * self.sr)).exp();
            for (c, w) in self.xo.iter_mut().zip(want) {
                *c = if (*c - w).abs() < 0.05 { w } else { (c.ln() + (w.ln() - c.ln()) * a).exp() };
            }
            self.set_split();
        }
    }

    fn sample(&mut self, e: &mut Engines, xl: f32, xr: f32, kpk: f32, bpm: f64) -> (f32, f32) {
        // envelope (Envelope move, Follow)
        let lvl = 0.5 * (xl.abs() + xr.abs());
        let k = if lvl > self.env { self.k_env_up } else { self.k_env_down };
        self.env = super::super::flush(self.env + (lvl - self.env) * k);
        let env01 = ((20.0 * self.env.max(1e-6).log10() + 48.0) / 48.0).clamp(0.0, 1.0);
        let md = self.modulation(bpm, env01);
        if self.frames % CTL as u64 == 0 {
            self.control_tick(bpm, &md, e);
        }
        self.frames += 1;
        // band router
        let g = self.split_g.next();
        let w = [self.band_w[0].next(), self.band_w[1].next(), self.band_w[2].next()];
        let (mut eff, mut rest) = ([xl, xr], [0.0f32; 2]);
        if g > 0.0 || self.split_g.target() > 0.0 {
            if self.split_cold {
                for s in &mut self.split {
                    s.reset();
                }
                self.split_cold = false;
            }
            for c in 0..2 {
                let mut b = [0.0f64; MAX_BANDS];
                self.split[c].split(eff[c] as f64, &mut b);
                let mut ein = 0.0f32;
                let mut rin = 0.0f32;
                for k in 0..3 {
                    ein += b[k] as f32 * w[k];
                    rin += b[k] as f32 * (1.0 - w[k]);
                }
                let x = eff[c];
                eff[c] = x + (ein - x) * g;
                rest[c] = rin * g;
            }
        } else {
            self.split_cold = true;
        }
        // engines
        // an engine taking over (new mode, or back from a dip) gets its input faded in, so a
        // delay line that starts empty never steps in
        let in_g = if self.prev.is_some() {
            self.xf = (self.xf + self.xf_step).min(1.0);
            self.xf
        } else if self.dip == Dip::Up {
            self.dip_g
        } else {
            1.0
        };
        let (mut wl, mut wr) = e.tick(self.cur, eff[0] * in_g, eff[1] * in_g, &md);
        if let Some(p) = self.prev {
            // the old engine keeps its input and fades out
            let (pl, pr) = e.tick(p, eff[0], eff[1], &md);
            let a = self.xf;
            wl += pl * (1.0 - a);
            wr += pr * (1.0 - a);
            if a >= 1.0 {
                self.prev = None;
                e.reset(p);
            }
        }
        match self.dip {
            Dip::Down => self.dip_g = (self.dip_g - self.dip_step).max(0.0),
            Dip::Up => {
                self.dip_g = (self.dip_g + self.dip_step).min(1.0);
                if self.dip_g >= 1.0 {
                    self.dip = Dip::Idle;
                }
            }
            Dip::Idle => {}
        }
        // dry, aligned to the engine's latency
        let mut d = [eff[0], eff[1], rest[0], rest[1]];
        if self.lat_cur > 0 || self.dry_xf < 1.0 {
            for (j, x) in d.iter_mut().enumerate() {
                let a = if self.lat_cur > 0 { self.dry[j].tap(self.lat_cur) } else { *x };
                let b = if self.lat_old > 0 { self.dry[j].tap(self.lat_old) } else { *x };
                self.dry[j].push(*x);
                *x = b + (a - b) * self.dry_xf;
            }
            self.dry_xf = (self.dry_xf + self.dry_step).min(1.0);
        } else {
            for (j, x) in d.iter().enumerate() {
                self.dry[j].push(*x);
            }
        }
        // duck: effect depth dips on transients (self or key)
        let src = if self.duck_key { kpk } else { lvl };
        self.duck_fast += (src - self.duck_fast) * if src > self.duck_fast { 0.3 } else { 0.004 };
        self.duck_slow += (src - self.duck_slow) * 0.0007;
        let tr = ((self.duck_fast / (self.duck_slow + 1e-4) - 1.3) * 0.7).clamp(0.0, 1.0);
        self.duck_env = super::super::flush(tr.max(self.duck_env * self.duck_rel));
        let duck = 1.0 - self.duck_depth.next() * self.duck_env;
        let mix = self.mix.next() * duck * self.dip_g;
        let dl = d[0] + d[2];
        let dr = d[1] + d[3];
        let mut yl = d[2] + d[0] + (wl - d[0]) * mix;
        let mut yr = d[3] + d[1] + (wr - d[1]) * mix;
        let sg = self.safe.next();
        if sg > 0.0 {
            let (ym, dm) = (0.5 * (yl + yr), 0.5 * (dl + dr));
            let ys = 0.5 * (yl - yr) + (ym - dm);
            let (sl, sr) = (dm + ys, dm - ys);
            yl += (sl - yl) * sg;
            yr += (sr - yr) * sg;
        }
        let o = self.out.next();
        self.meters[1] = md.pos_l.fract() as f32;
        self.meters[2] = md.pos_r.fract() as f32;
        self.meters[3] = md.val_l;
        self.meters[4] = duck;
        (yl * o, yr * o)
    }

    fn gyre_block(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx, e: &mut Engines) {
        let bpm = ctx.bpm;
        self.clock.block(ctx.beat, bpm, self.sr, ctx.playing);
        if self.clock.jumped && !self.synced() && choice(self.v[idx::LFO_RETRIG], 3) == 1 {
            self.clock.restart_free();
        }
        if self.note {
            self.note = false;
            self.trig.fire();
            if choice(self.v[idx::LFO_RETRIG], 3) == 2 {
                self.clock.restart_free();
            }
        }
        for i in 0..l.len() {
            let kpk = key.map(|k| k[i].abs()).unwrap_or(0.0);
            let (a, b) = self.sample(e, l[i], r[i], kpk, bpm);
            l[i] = a;
            r[i] = b;
        }
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        if self.sr <= 0.0 {
            return;
        }
        let Some(mut e) = self.eng.take() else { return };
        let _ftz = NoDenormals::new();
        let n = l.len().min(r.len());
        let (l, r) = (&mut l[..n], &mut r[..n]);
        let want = compat_kind(&self.v);
        if self.cmp_cur != want && self.cmp_g <= 0.0 {
            self.cmp_cur = want;
            match want {
                1 => self.ch_c.reset(),
                2 => self.ph_c.reset(),
                3 => self.st_c.reset(),
                _ => {}
            }
        }
        let target = if want != 0 && self.cmp_cur == want { 1.0 } else { 0.0 };
        if self.cmp_cur != 0 && self.cmp_g >= 1.0 && target >= 1.0 {
            // the compat voice alone: whole host blocks, exactly as before
            self.compat_process(l, r, ctx);
            self.frames += n as u64;
            if self.guard_c.process(l, r) == kit::GuardResult::Fault {
                self.ch_c.reset();
                self.ph_c.reset();
                self.st_c.reset();
            }
            self.meters[9] = self.cmp_cur as f32;
            self.eng = Some(e);
            return;
        }
        let mixing = self.cmp_cur != 0 && (self.cmp_g > 0.0 || target > 0.0) && n <= self.sc_l.len();
        if mixing {
            self.sc_l[..n].copy_from_slice(l);
            self.sc_r[..n].copy_from_slice(r);
            let mut sl = std::mem::take(&mut self.sc_l);
            let mut sr = std::mem::take(&mut self.sc_r);
            self.compat_process(&mut sl[..n], &mut sr[..n], ctx);
            self.sc_l = sl;
            self.sc_r = sr;
        }
        self.gyre_block(l, r, key, ctx, &mut e);
        if mixing {
            for i in 0..n {
                self.cmp_g =
                    if target > self.cmp_g { (self.cmp_g + self.cmp_step).min(1.0) } else { (self.cmp_g - self.cmp_step).max(0.0) };
                let g = self.cmp_g;
                l[i] += (self.sc_l[i] - l[i]) * g;
                r[i] += (self.sc_r[i] - r[i]) * g;
            }
        }
        if self.guard.process(l, r) == kit::GuardResult::Fault {
            for m in 0..7 {
                e.reset(m);
            }
            self.reset_shared();
        }
        self.meters[0] = self.cur as f32;
        let (h, d) = e.rotary.rot.speeds();
        self.meters[5] = h;
        self.meters[6] = d;
        self.meters[7] = if self.mono_safe() { 1.0 } else { 0.0 };
        self.meters[8] = self.lat as f32;
        self.meters[9] = self.cmp_cur as f32;
        self.eng = Some(e);
    }

    fn compat_process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        match self.cmp_cur {
            1 => self.ch_c.process(l, r, ctx),
            2 => self.ph_c.process(l, r, ctx),
            _ => self.st_c.process(l, r, ctx),
        }
    }

    fn reset_shared(&mut self) {
        for d in &mut self.dry {
            d.clear();
        }
        for s in &mut self.split {
            s.reset();
        }
        self.glide = [Glide::default(); 2];
        self.off = self.rate_and_offset(self.mode()).1;
        self.trig = Trigger::default();
        self.env = 0.0;
        self.duck_fast = 0.0;
        self.duck_slow = 0.0;
        self.duck_env = 0.0;
        self.dip = Dip::Idle;
        self.dip_g = 1.0;
        self.prev = None;
        self.xf = 1.0;
        self.dry_xf = 1.0;
        self.lat_old = self.lat_cur;
    }
}

fn kit_db(db: f32) -> f32 {
    super::super::db_to_gain(db)
}

impl Processor for Gyre {
    fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.max_block = max_block.max(1);
        let eco = choice(self.v[idx::QUALITY], 2) == 1;
        let mut e = Box::new(Engines {
            chorus: Chorus::default(),
            flange: Flange::default(),
            phase: Phase::default(),
            rotary: RotaryMode::default(),
            trem: Tremolo::default(),
            shift: Shift::default(),
            width: WidthCore::default(),
        });
        e.chorus.prepare(sr);
        e.flange.prepare(sr);
        e.phase.prepare(sr);
        e.rotary.prepare(sr);
        e.trem.prepare(sr);
        e.shift.prepare(sr, eco);
        e.width.prepare(sr);
        self.xf_step = 1.0 / (XFADE_S * sr);
        self.dip_step = 1.0 / (DIP_S * sr);
        self.cmp_step = 1.0 / (COMPAT_XF_S * sr);
        self.dry_step = 1.0 / (DRY_XF_S * sr);
        self.k_env_up = coef_ms(5.0, sr);
        self.k_off = coef_ms(40.0, sr) as f64;
        self.k_env_down = coef_ms(120.0, sr);
        for s in [&mut self.mix, &mut self.out, &mut self.duck_depth] {
            *s = Smooth::new(20.0, sr);
        }
        self.safe = Smooth::new(15.0, sr);
        self.split_g = Smooth::new(15.0, sr);
        for s in self.band_w.iter_mut() {
            *s = Smooth::new(20.0, sr);
        }
        let n = (flange::TZF_LAT_S * sr) as usize + 8;
        self.dry = [Line::new(n), Line::new(n), Line::new(n), Line::new(n)];
        self.sc_l = vec![0.0; self.max_block];
        self.sc_r = vec![0.0; self.max_block];
        self.ch_c.prepare(sr, self.max_block);
        self.ph_c.prepare(sr, self.max_block);
        self.st_c.prepare(sr, self.max_block);
        self.clock.reset();
        self.frames = 0;
        self.first = true;
        self.prev = None;
        self.reload();
        self.snap_shared();
        self.reset_shared();
        // the first control tick now, so latency is known before audio
        self.cur = self.mode();
        let md = Mod::default();
        self.control_tick(120.0, &md, &mut e);
        self.lat_cur = self.lat;
        self.lat_old = self.lat;
        self.dry_xf = 1.0;
        self.eng = Some(e);
        let want = compat_kind(&self.v);
        self.cmp_cur = want;
        self.cmp_g = if want != 0 { 1.0 } else { 0.0 };
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.run(l, r, None, ctx);
    }

    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: &[f32], ctx: &ProcessCtx) {
        self.run(l, r, Some(key), ctx);
    }

    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        self.run(l, r, Some(key.mono), ctx);
    }

    /// The compat voice's parameter block: the old Chorus's in Chorus, the old Phaser's in
    /// Phase, the old Stereo's in Width.
    fn set_params(&mut self, p: &ParamBlock) {
        match self.mode() {
            MODE_CHORUS => self.ch_c.set_params(p),
            MODE_PHASE => self.ph_c.set_params(p),
            MODE_WIDTH => self.st_c.set_params(p),
            _ => {}
        }
    }

    /// Row `param_id` of [`params::PARAMS`] to `normalized` 0..1.
    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i >= params::COUNT || !normalized.is_finite() {
            return;
        }
        let d = &PARAMS[i];
        self.v[i] = sanitize_one(d, from_normalized(d, normalized.clamp(0.0, 1.0)));
    }

    /// A whole value set (`Box<[f32; SLOTS]>`, e.g. a preset from [`kit::preset_values`]).
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<SLOTS>(&mut self.v, data);
        if changed {
            sanitize(PARAMS, &mut self.v[..]);
        }
        back
    }

    fn note_ons(&mut self, offsets: &[u32]) {
        if !offsets.is_empty() {
            self.note = true;
        }
    }

    fn note_events(&mut self, ev: &[(u32, u8, f32)]) {
        // key tracking follows the last note played
        if let Some(&(_, key, _)) = ev.iter().rev().find(|e| e.2 > 0.0) {
            self.played = Some(key);
        }
    }

    fn reset(&mut self) {
        if let Some(mut e) = self.eng.take() {
            for m in 0..7 {
                e.reset(m);
            }
            self.eng = Some(e);
        }
        self.reset_shared();
        self.ch_c.reset();
        self.ph_c.reset();
        self.st_c.reset();
        self.clock.reset();
        self.note = false;
        self.frames = 0;
        self.first = true;
    }

    fn park(&mut self) {
        self.reset();
        self.ch_c.park();
        self.ph_c.park();
        self.st_c.park();
    }

    fn latency_samples(&self) -> usize {
        if self.cmp_cur != 0 && self.cmp_g >= 1.0 {
            0
        } else {
            self.lat
        }
    }

    fn tail_samples(&self) -> Option<usize> {
        if self.sr <= 0.0 {
            return Some(0);
        }
        let compat = match self.cmp_cur {
            1 => self.ch_c.tail_samples(),
            2 => self.ph_c.tail_samples(),
            3 => self.st_c.tail_samples(),
            _ => Some(0),
        };
        if self.cmp_cur != 0 && self.cmp_g >= 1.0 {
            return compat;
        }
        let e = self.eng.as_ref()?;
        let mut t = e.tail_s(self.cur)?;
        if let Some(p) = self.prev {
            t = t.max(e.tail_s(p)?);
        }
        let mut n = (t * self.sr) as usize + self.lat;
        if self.cmp_cur != 0 {
            n = n.max(compat?);
        }
        Some(n)
    }

    fn runs_in_silence(&self, keyed: bool) -> bool {
        keyed || self.synced()
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        if self.cmp_cur == 3 && self.cmp_g >= 1.0 {
            // Stereo's window keeps its readings
            self.st_c.meters(out);
            return;
        }
        if self.cmp_cur != 0 && self.cmp_g >= 1.0 {
            if self.cmp_cur == 1 {
                self.ch_c.meters(out);
            } else {
                self.ph_c.meters(out);
            }
            return;
        }
        *out = self.meters;
    }
}

/// Is the current engine a through-zero flanger (tests).
pub fn is_tzf(style: FlangeStyle) -> bool {
    style == FlangeStyle::ThroughZero
}
