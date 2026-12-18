//! Genre content (plan.md, "Added Dec 16"): a curated kit for every genre and subgenre the
//! plan lists, a seeded kit generator, and a drum groove library per style. Everything is made
//! from Pulse's own synthesized voices and written from scratch: style names only, never an
//! artist's name, never a copied sample or loop.
//!
//! The data is kept compact: a style ([`STYLES`]) is one table row that picks a kit
//! *flavour* (a sound palette: [`FLAVOURS`], overrides on one base kit), a *rhythm* (a drum
//! figure written as step strings: [`RHYTHMS`]), a groove template, swing and a few mix
//! amounts. Kits and grooves are built from those rows by code, off the audio thread.
//!
//! - [`kit_values`]: the curated kit of a style (seed 0) or a generated one (any other seed:
//!   voice variants, tuning, layering, decay, tone, saturation and space varied within the
//!   style's ranges; the same seed always gives the same kit). An optional song key tunes the
//!   kick and the pitched lanes to it.
//! - [`groove_pattern`]: a groove as Pulse step data ([`VARIANTS`]: Main, Busy, Sparse, Fill;
//!   [`groove_seeded`] for endless seeded variations).
//! - [`groove_notes`]: a groove as plain note data (beats, General MIDI drum keys, velocity),
//!   with the style's groove template and swing applied, for the Piano Roll and for
//!   [`super::midi`]'s .mid writer.
//!
//! Lanes in a genre kit play fixed roles ([`role`]) on General MIDI keys ([`ROLE_KEYS`]), so a
//! groove from one style plays on any other style's kit.

use super::groove::{offset_at, swing_steps, template_index, CLASSIC, TEMPLATES};
use super::params::{self as pr, g, k, l, lane, COUNT, GLOBAL, N_LANES};
use super::pattern::{fires, hash01, FillCtx, LaneSeq, Pattern, PatternBank, Step, MAX_STEPS, RATE_16};
use super::roll::ratchet_hit;
use super::voices::v;
use crate::dsp::suite::kit;

/// Lane roles of a genre kit (lane index = role).
pub mod role {
    pub const KICK: usize = 0;
    pub const CLAP: usize = 1;
    pub const SNARE: usize = 2;
    pub const CH: usize = 3;
    pub const OH: usize = 4;
    pub const RIDE: usize = 5;
    pub const TOM: usize = 6;
    pub const SHAKER: usize = 7;
    pub const RIM: usize = 8;
    pub const BELL: usize = 9;
    pub const HAND: usize = 10;
    pub const JINGLE: usize = 11;
    pub const CRASH: usize = 12;
    pub const PERC: usize = 13;
    pub const BASS: usize = 14;
    pub const FX: usize = 15;
    pub const N: usize = 16;
}
use role::*;

/// General MIDI drum keys of the roles (the default kit's trigger keys).
pub const ROLE_KEYS: [u8; role::N] = [36, 39, 38, 42, 46, 51, 45, 70, 37, 56, 63, 54, 49, 47, 50, 64];
pub const ROLE_NAMES: [&str; role::N] = [
    "Kick",
    "Clap",
    "Snare",
    "Closed hat",
    "Open hat",
    "Ride",
    "Tom",
    "Shaker",
    "Rim",
    "Bell",
    "Hand",
    "Jingle",
    "Crash",
    "Perc",
    "Bass",
    "FX",
];

// ------------------------------------------------------------------ flavours (sound palettes)

/// One lane's sound: voice, variant, tune (st), decay (×), tone (%), character (%), level (dB).
#[derive(Clone, Copy, Debug)]
pub struct Snd {
    pub voice: u8,
    pub var: u8,
    pub tune: f32,
    pub decay: f32,
    pub tone: f32,
    pub chr: f32,
    pub level: f32,
}

const fn s(voice: usize, var: u8, tune: f32, decay: f32, tone: f32, chr: f32, level: f32) -> Snd {
    Snd { voice: voice as u8, var, tune, decay, tone, chr, level }
}

/// The kick designer and face settings of a flavour.
#[derive(Clone, Copy, Debug)]
pub struct KickCfg {
    /// Lane 1's voice: Kick (designer), Boom (808-style) or Thump (909-style).
    pub voice: u8,
    pub var: u8,
    /// Kick Pitch (MIDI note).
    pub pitch: f32,
    pub punch: f32,
    pub tail: f32,
    /// Sweep depth (st) and time (ms), body decay (ms).
    pub sweep: f32,
    pub sweep_ms: f32,
    pub decay: f32,
    pub sub: f32,
    pub click: f32,
    pub click_type: u8,
    pub knock: f32,
    pub rumble: f32,
}

#[allow(clippy::too_many_arguments)]
const fn kc(
    voice: usize,
    var: u8,
    pitch: f32,
    punch: f32,
    tail: f32,
    sweep: f32,
    sweep_ms: f32,
    decay: f32,
    sub: f32,
    click: f32,
    click_type: u8,
    knock: f32,
    rumble: f32,
) -> KickCfg {
    KickCfg { voice: voice as u8, var, pitch, punch, tail, sweep, sweep_ms, decay, sub, click, click_type, knock, rumble }
}

#[derive(Clone, Copy, Debug)]
pub struct Flavour {
    pub name: &'static str,
    pub kick: KickCfg,
    /// Overrides on [`BASE`] by role.
    pub roles: &'static [(usize, Snd)],
    /// Lo-fi on every lane (%).
    pub crush: f32,
}

const OFF: Snd = s(v::OFF, 0, 0.0, 1.0, 0.0, 50.0, -60.0);

/// The base kit (909-style house), one sound per role.
pub const BASE: [Snd; role::N] = [
    s(v::KICK, 0, 0.0, 1.0, 0.0, 50.0, -4.0),
    s(v::CLAP, 0, 0.0, 1.0, 0.0, 50.0, -8.0),
    s(v::SNAP, 0, 0.0, 1.0, 0.0, 50.0, -10.0),
    s(v::HAT, 0, 0.0, 1.0, 0.0, 50.0, -13.0),
    s(v::HAT, 1, 0.0, 1.0, 0.0, 50.0, -15.0),
    s(v::RIDE, 0, 0.0, 1.0, 0.0, 50.0, -17.0),
    s(v::TOM, 0, 0.0, 1.0, 0.0, 50.0, -12.0),
    s(v::SHAKE, 0, 0.0, 1.0, 0.0, 50.0, -17.0),
    s(v::TOK, 0, 0.0, 1.0, 0.0, 50.0, -14.0),
    s(v::BELL, 0, 0.0, 1.0, 0.0, 50.0, -19.0),
    s(v::HAND, 0, 0.0, 1.0, 0.0, 50.0, -13.0),
    s(v::JINGLE, 0, 0.0, 1.0, 0.0, 50.0, -17.0),
    s(v::CRASH, 0, 0.0, 1.0, 0.0, 50.0, -19.0),
    s(v::TOK, 1, 0.0, 1.0, 0.0, 50.0, -16.0),
    OFF,
    s(v::ZAP, 0, 0.0, 1.0, 0.0, 50.0, -21.0),
];

pub mod fl {
    pub const HOUSE909: usize = 0;
    pub const DEEP: usize = 1;
    pub const M808: usize = 2;
    pub const ACID: usize = 3;
    pub const HARD: usize = 4;
    pub const UKG: usize = 5;
    pub const AFRO: usize = 6;
    pub const PIANO: usize = 7;
    pub const DNB: usize = 8;
    pub const LOFI: usize = 9;
    pub const BASS: usize = 10;
    pub const BIG: usize = 11;
    pub const MINIMAL: usize = 12;
    pub const TRAP: usize = 13;
    pub const LATIN: usize = 14;
    pub const DISCO: usize = 15;
}

pub const FLAVOURS: [Flavour; 16] = [
    Flavour {
        name: "909 house",
        kick: kc(v::KICK, 0, 31.0, 55.0, 50.0, 30.0, 45.0, 420.0, 40.0, 50.0, 0, 20.0, 0.0),
        roles: &[],
        crush: 0.0,
    },
    Flavour {
        name: "Deep",
        kick: kc(v::KICK, 0, 31.0, 35.0, 58.0, 24.0, 55.0, 480.0, 50.0, 25.0, 24, 15.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 0, -2.0, 1.4, -25.0, 60.0, -9.0)),
            (CH, s(v::HAT, 0, 0.0, 0.8, -30.0, 40.0, -15.0)),
            (OH, s(v::HAT, 1, 0.0, 0.9, -30.0, 40.0, -17.0)),
            (RIM, s(v::TOK, 0, -3.0, 1.2, -20.0, 50.0, -15.0)),
            (SHAKER, s(v::SHAKE, 3, 0.0, 1.0, -20.0, 40.0, -18.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "808",
        kick: kc(v::BOOM, 1, 33.0, 40.0, 55.0, 12.0, 30.0, 600.0, 60.0, 20.0, 12, 0.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 0, 0.0, 1.1, -10.0, 55.0, -8.0)),
            (SNARE, s(v::SNAP, 0, 2.0, 0.9, -15.0, 65.0, -10.0)),
            (CH, s(v::HAT, 0, 2.0, 0.7, 10.0, 55.0, -14.0)),
            (OH, s(v::HAT, 1, 2.0, 1.1, 10.0, 55.0, -16.0)),
            (TOM, s(v::TOM, 1, 0.0, 1.0, -10.0, 50.0, -12.0)),
            (BELL, s(v::BELL, 0, 0.0, 1.0, 0.0, 50.0, -17.0)),
            (PERC, s(v::TOK, 1, 0.0, 1.0, 0.0, 50.0, -15.0)),
            (BASS, s(v::BOOM, 0, -12.0, 1.6, 0.0, 30.0, -7.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Acid 909",
        kick: kc(v::THUMP, 0, 31.0, 70.0, 45.0, 36.0, 35.0, 360.0, 30.0, 65.0, 1, 25.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 1, 0.0, 0.9, 10.0, 45.0, -8.0)),
            (CH, s(v::HAT, 0, 0.0, 0.8, 20.0, 60.0, -12.0)),
            (OH, s(v::HAT, 1, 0.0, 1.0, 15.0, 60.0, -14.0)),
            (RIDE, s(v::RIDE, 0, 0.0, 1.0, 10.0, 50.0, -16.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Hard techno",
        kick: kc(v::THUMP, 1, 30.0, 85.0, 45.0, 42.0, 30.0, 320.0, 45.0, 75.0, 2, 35.0, 60.0),
        roles: &[
            (CLAP, s(v::CLAP, 2, 0.0, 1.1, 10.0, 60.0, -9.0)),
            (CH, s(v::HAT, 0, 0.0, 0.7, 15.0, 65.0, -13.0)),
            (OH, s(v::HAT, 1, 0.0, 0.8, 15.0, 65.0, -13.0)),
            (PERC, s(v::TOK, 2, 0.0, 0.8, 10.0, 50.0, -16.0)),
            (FX, s(v::ZAP, 1, 0.0, 1.0, 0.0, 50.0, -20.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "UK garage",
        kick: kc(v::KICK, 0, 32.0, 60.0, 35.0, 28.0, 40.0, 300.0, 45.0, 45.0, 13, 20.0, 0.0),
        roles: &[
            (SNARE, s(v::SNAP, 1, 0.0, 0.8, 20.0, 70.0, -9.0)),
            (CLAP, s(v::CLAP, 3, 0.0, 0.8, 15.0, 45.0, -10.0)),
            (RIM, s(v::TOK, 0, 0.0, 0.9, 20.0, 50.0, -13.0)),
            (CH, s(v::HAT, 0, 0.0, 0.6, 30.0, 50.0, -14.0)),
            (SHAKER, s(v::SHAKE, 3, 0.0, 0.9, 10.0, 50.0, -17.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Afro percussion",
        kick: kc(v::KICK, 0, 31.0, 45.0, 55.0, 26.0, 50.0, 450.0, 45.0, 35.0, 26, 25.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 0, -1.0, 1.2, -10.0, 55.0, -10.0)),
            (TOM, s(v::TOM, 1, 0.0, 1.0, 0.0, 50.0, -12.0)),
            (BELL, s(v::BELL, 1, 0.0, 1.0, 0.0, 50.0, -17.0)),
            (HAND, s(v::HAND, 0, 0.0, 1.0, 0.0, 50.0, -11.0)),
            (JINGLE, s(v::JINGLE, 1, 0.0, 1.0, 0.0, 50.0, -16.0)),
            (SHAKER, s(v::SHAKE, 1, 0.0, 1.0, 0.0, 50.0, -16.0)),
            (PERC, s(v::TOK, 1, 0.0, 1.0, 0.0, 50.0, -15.0)),
            (FX, s(v::FRICTION, 0, 0.0, 1.0, 0.0, 50.0, -19.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Log drum",
        kick: kc(v::KICK, 0, 31.0, 30.0, 70.0, 20.0, 60.0, 520.0, 55.0, 20.0, 25, 10.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 0, -2.0, 1.4, -15.0, 60.0, -10.0)),
            (SHAKER, s(v::SHAKE, 0, 0.0, 1.0, 10.0, 50.0, -15.0)),
            (RIM, s(v::TOK, 0, 0.0, 1.0, 0.0, 50.0, -13.0)),
            (BASS, s(v::LOG, 0, 0.0, 1.0, 0.0, 50.0, -8.0)),
            (HAND, s(v::HAND, 1, 0.0, 1.0, 0.0, 50.0, -14.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Drum and bass",
        kick: kc(v::THUMP, 2, 36.0, 70.0, 35.0, 30.0, 25.0, 250.0, 35.0, 60.0, 3, 30.0, 0.0),
        roles: &[
            (SNARE, s(v::SNAP, 3, 2.0, 0.9, 30.0, 65.0, -6.0)),
            (CLAP, s(v::CLAP, 1, 0.0, 0.8, 20.0, 40.0, -12.0)),
            (CH, s(v::HAT, 0, 0.0, 0.7, 20.0, 55.0, -13.0)),
            (RIDE, s(v::RIDE, 0, 0.0, 1.0, 10.0, 50.0, -15.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Lo-fi",
        kick: kc(v::KICK, 0, 30.0, 30.0, 50.0, 18.0, 50.0, 380.0, 45.0, 20.0, 50, 30.0, 0.0),
        roles: &[
            (SNARE, s(v::SNAP, 2, 0.0, 1.0, -30.0, 40.0, -9.0)),
            (CLAP, s(v::CLAP, 0, 0.0, 1.0, -30.0, 50.0, -11.0)),
            (CH, s(v::HAT, 0, 0.0, 0.8, -40.0, 40.0, -15.0)),
            (OH, s(v::HAT, 1, 0.0, 0.8, -40.0, 40.0, -17.0)),
            (RIM, s(v::TOK, 3, 0.0, 1.0, -20.0, 50.0, -14.0)),
        ],
        crush: 35.0,
    },
    Flavour {
        name: "Bass weight",
        kick: kc(v::KICK, 0, 31.0, 75.0, 45.0, 34.0, 35.0, 380.0, 70.0, 60.0, 4, 30.0, 0.0),
        roles: &[
            (SNARE, s(v::SNAP, 0, -2.0, 1.2, 10.0, 70.0, -7.0)),
            (CLAP, s(v::CLAP, 2, 0.0, 1.2, 10.0, 60.0, -8.0)),
            (CH, s(v::HAT, 0, 0.0, 0.7, 10.0, 55.0, -14.0)),
            (FX, s(v::ZAP, 2, 0.0, 1.0, 0.0, 50.0, -18.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Big room",
        kick: kc(v::KICK, 0, 32.0, 80.0, 55.0, 40.0, 40.0, 450.0, 50.0, 70.0, 5, 35.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 2, 0.0, 1.5, 5.0, 65.0, -7.0)),
            (SNARE, s(v::SNAP, 0, 0.0, 1.1, 10.0, 60.0, -10.0)),
            (OH, s(v::HAT, 1, 0.0, 1.1, 10.0, 55.0, -14.0)),
            (CRASH, s(v::CRASH, 0, 0.0, 1.2, 0.0, 50.0, -16.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Minimal clicks",
        kick: kc(v::KICK, 0, 31.0, 40.0, 40.0, 22.0, 40.0, 340.0, 40.0, 60.0, 0, 15.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 1, 0.0, 0.9, 0.0, 40.0, -11.0)),
            (RIM, s(v::TOK, 2, 0.0, 0.8, 20.0, 50.0, -14.0)),
            (PERC, s(v::TOK, 3, 0.0, 0.9, 0.0, 50.0, -14.0)),
            (CH, s(v::HAT, 0, 0.0, 0.5, 40.0, 50.0, -15.0)),
            (FX, s(v::ZAP, 0, 12.0, 0.5, 0.0, 50.0, -20.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Trap 808",
        kick: kc(v::BOOM, 1, 31.0, 55.0, 50.0, 14.0, 25.0, 500.0, 60.0, 35.0, 6, 0.0, 0.0),
        roles: &[
            (CLAP, s(v::CLAP, 0, 0.0, 1.0, 0.0, 55.0, -8.0)),
            (SNARE, s(v::SNAP, 0, 2.0, 0.9, 10.0, 65.0, -10.0)),
            (CH, s(v::HAT, 0, 3.0, 0.5, 20.0, 55.0, -13.0)),
            (OH, s(v::HAT, 1, 3.0, 0.9, 20.0, 55.0, -16.0)),
            (BASS, s(v::BOOM, 0, -12.0, 2.5, 0.0, 30.0, -6.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Latin club",
        kick: kc(v::BOOM, 1, 33.0, 55.0, 45.0, 16.0, 30.0, 420.0, 50.0, 40.0, 7, 10.0, 0.0),
        roles: &[
            (SNARE, s(v::SNAP, 1, 0.0, 0.8, 10.0, 60.0, -9.0)),
            (TOM, s(v::TOM, 2, 0.0, 1.0, 0.0, 50.0, -12.0)),
            (HAND, s(v::HAND, 1, 0.0, 1.0, 0.0, 50.0, -12.0)),
            (PERC, s(v::TOK, 1, 0.0, 1.0, 0.0, 50.0, -15.0)),
            (BELL, s(v::BELL, 1, 0.0, 1.0, 0.0, 50.0, -17.0)),
            (FX, s(v::FRICTION, 2, 0.0, 1.0, 0.0, 50.0, -19.0)),
        ],
        crush: 0.0,
    },
    Flavour {
        name: "Disco",
        kick: kc(v::KICK, 0, 31.0, 45.0, 50.0, 22.0, 50.0, 400.0, 40.0, 30.0, 27, 30.0, 0.0),
        roles: &[
            (SNARE, s(v::SNAP, 0, 0.0, 1.0, -5.0, 50.0, -9.0)),
            (OH, s(v::HAT, 1, 0.0, 1.3, -10.0, 50.0, -15.0)),
            (JINGLE, s(v::JINGLE, 0, 0.0, 1.0, 0.0, 50.0, -15.0)),
            (TOM, s(v::TOM, 0, 0.0, 1.2, 0.0, 50.0, -11.0)),
        ],
        crush: 0.0,
    },
];

// ------------------------------------------------------------------ rhythms (drum figures)

/// A drum figure: per role, a step string (one character per step) and optional pitches.
///
/// Step characters: `.` none, `x` hit, `X` accent, `o` soft, `g` ghost, `h` half-chance hit,
/// `r` two-hit ratchet (1/32), `t` three-hit ratchet (spread), `f` flam. A string starting with
/// `T:` runs at 1/16T, `t:` at 1/8T, otherwise 1/16; its length is the lane's loop (1–64).
/// Pitch characters (same position): `0`–`9` up that many semitones, `a`–`l` down 1–12.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    pub name: &'static str,
    pub lines: &'static [(usize, &'static str)],
    pub pitch: &'static [(usize, &'static str)],
}

const fn rh(name: &'static str, lines: &'static [(usize, &'static str)]) -> Rhythm {
    Rhythm { name, lines, pitch: &[] }
}

pub mod rm {
    pub const FOUR: usize = 0;
    pub const DEEP: usize = 1;
    pub const ROLL: usize = 2;
    pub const MINIMAL: usize = 3;
    pub const ROMINIMAL: usize = 4;
    pub const TWOSTEP: usize = 5;
    pub const GARAGE4: usize = 6;
    pub const SPEED: usize = 7;
    pub const BASSLINE: usize = 8;
    pub const FUNKY: usize = 9;
    pub const GRIME: usize = 10;
    pub const BREAKS: usize = 11;
    pub const BASSHOUSE: usize = 12;
    pub const GHOUSE: usize = 13;
    pub const JERSEY: usize = 14;
    pub const BALTIMORE: usize = 15;
    pub const DUBSTEP: usize = 16;
    pub const RIDDIM: usize = 17;
    pub const FUTURE: usize = 18;
    pub const TECHNO: usize = 19;
    pub const HARD: usize = 20;
    pub const INDUSTRIAL: usize = 21;
    pub const ACID: usize = 22;
    pub const TRANCE: usize = 23;
    pub const BIGROOM: usize = 24;
    pub const AFRO: usize = 25;
    pub const AFRO128: usize = 26;
    pub const AMAPIANO: usize = 27;
    pub const GQOM: usize = 28;
    pub const THREESTEP: usize = 29;
    pub const BAILE: usize = 30;
    pub const DEMBOW: usize = 31;
    pub const DNB: usize = 32;
    pub const JUNGLE: usize = 33;
    pub const HALFTIME: usize = 34;
    pub const FOOTWORK: usize = 35;
    pub const TRAP: usize = 36;
    pub const DRILL: usize = 37;
    pub const BOOMBAP: usize = 38;
    pub const LOFI: usize = 39;
    pub const DISCO: usize = 40;
    pub const HYPERPOP: usize = 41;
    pub const PHONK: usize = 42;
    pub const RNB: usize = 43;
    pub const DUBTECHNO: usize = 44;
    pub const PSY: usize = 45;
    pub const SAMBA: usize = 46;
    pub const BOSSA: usize = 47;
    pub const MELODIC: usize = 48;
    pub const JACKIN: usize = 49;
}

pub const RHYTHMS: [Rhythm; 50] = [
    rh(
        "Four to the floor",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....x.......x..."),
            (OH, "..x...x...x...x."),
            (CH, "o..oo..oo..oo..o"),
            (SHAKER, ".o.o.o.o.o.o.o.o"),
        ],
    ),
    rh(
        "Deep",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....o.......o..."),
            (OH, "..o...o...o...o."),
            (SHAKER, ".o.o.o.o.o.o.o.o"),
            (RIM, "..........g....g"),
        ],
    ),
    rh(
        "Rolling",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....x.......x..."),
            (OH, "..x...x...x...x."),
            (CH, "o.......o......o"),
            (SHAKER, "xoxoxoxoxoxoxoxo"),
            (HAND, "...o..o....o.o.....o..o..o.o..t."),
            (RIM, ".......g......g........g..g...g."),
        ],
    ),
    rh(
        "Minimal",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....o.......o..."),
            (CH, "..o...o...o...o."),
            (RIM, "......g....o...."),
            (PERC, "...o......o....."),
        ],
    ),
    rh(
        "Skipping kick",
        &[
            (KICK, "x..x....x.x.x...x..x......x.x..."),
            (CH, "..o...o...o...o."),
            (RIM, ".g...g....g..g...g...g......g.g."),
            (PERC, "...o.....o.....o...o..o....o...."),
            (CLAP, "....o.......o..."),
        ],
    ),
    rh(
        "2-step",
        &[
            (KICK, "x.........x.....x.........x...x."),
            (SNARE, "....x.......x..."),
            (CH, "..x...x...x...x."),
            (RIM, "...g..g..g...g.....g..g...g..g.."),
            (SHAKER, ".o.o.o.o.o.o.o.o"),
        ],
    ),
    rh(
        "4x4 garage",
        &[
            (KICK, "x...x...x...x..."),
            (SNARE, "....x.......x..."),
            (OH, "..x...x...x...x."),
            (CH, "o..oo..oo..oo..o"),
            (RIM, "...g.....g..g..."),
        ],
    ),
    rh(
        "Speed garage",
        &[
            (KICK, "x...x...x...x..."),
            (SNARE, "....x.......x..."),
            (OH, "..x...x...x...x."),
            (CH, ".o.x.o.x.o.x.o.x"),
            (SHAKER, "xoxoxoxoxoxoxoxo"),
        ],
    ),
    rh(
        "Bassline",
        &[
            (KICK, "x...x...x...x..."),
            (SNARE, "....x.......x..."),
            (RIDE, "x.x.x.x.x.x.x.x."),
            (OH, "..x...x...x...x."),
            (PERC, "..g..g.g...g..g."),
        ],
    ),
    rh(
        "UK funky",
        &[
            (KICK, "x..x...x..x.x..."),
            (CLAP, "....x.......x..."),
            (CH, ".xx..xx..xx..xx."),
            (HAND, "..o..o.o..o..o.o"),
            (PERC, "x..x..x...x.x..."),
        ],
    ),
    rh("Grime", &[(KICK, "x.........x....."), (SNARE, "........x......."), (CH, "x.x.x.x.x.x.x.x."), (RIM, "...g..g...g...g.")]),
    rh("Breakbeat", &[(KICK, "x.........x.x..."), (SNARE, "....x..g.g..x..."), (CH, "x.x.x.x.x.x.x.x."), (OH, "..............x.")]),
    rh(
        "Bass house",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....x.......x..."),
            (SNARE, "....x.......x..."),
            (OH, "..x...x...x...x."),
            (CH, "oo.ooo.ooo.ooo.o"),
        ],
    ),
    rh(
        "G-house",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....x.......x..."),
            (RIM, "..g...g...g..g.g"),
            (OH, "..x...x...x...x."),
            (SHAKER, ".o.o.o.o.o.o.o.o"),
        ],
    ),
    rh("Jersey", &[(KICK, "x...x..x..x.x..."), (CLAP, "....x.......x..x"), (CH, "x.x.x.x.x.x.x.x."), (FX, "..............x.")]),
    rh("Baltimore", &[(KICK, "x...x...x.x.x..."), (CLAP, "....x.......x..."), (CH, "x.x.x.x.x.x.x.x."), (TOM, "..............xx")]),
    rh(
        "Dubstep",
        &[
            (KICK, "x.....x.........x..x............"),
            (SNARE, "........x...............x......."),
            (CLAP, "........x...............x......."),
            (CH, "x.x.x.x.x.x.x.x."),
            (CRASH, "x..............................."),
        ],
    ),
    rh(
        "Riddim",
        &[
            (KICK, "x...........x...x...........x..."),
            (SNARE, "........x...............x......."),
            (CH, "x...x...x...x.rrx...x...x...xrrr"),
        ],
    ),
    rh(
        "Future bass",
        &[
            (KICK, "x.....x...x....."),
            (SNARE, "........x......."),
            (CLAP, "........x......."),
            (CH, "x.x.x.x.x.x.x.x."),
            (OH, "......x.......x."),
        ],
    ),
    rh(
        "Techno",
        &[
            (KICK, "x...x...x...x..."),
            (OH, "..x...x...x...x."),
            (CH, "xx.xxx.xxx.xxx.x"),
            (CLAP, "....o.......o..."),
            (RIDE, "..x...x...x...x."),
        ],
    ),
    rh(
        "Hard techno",
        &[
            (KICK, "X...X...X...X..."),
            (OH, "..x...x...x...x."),
            (CH, "xx.xxx.xxx.xxx.x"),
            (CLAP, "....x.......x..."),
            (PERC, "...x..x....x..x."),
        ],
    ),
    rh("Industrial", &[(KICK, "x...x...x...x.x."), (SNARE, "....x.......x..."), (CH, "x.xxx.xxx.xxx.xx"), (FX, "..........x.....")]),
    rh("Acid", &[(KICK, "x...x...x...x..."), (OH, "..x...x...x...x."), (CH, "Xo.oXo.oXo.oXo.o"), (CLAP, "....x.......x...")]),
    rh(
        "Trance",
        &[
            (KICK, "x...x...x...x..."),
            (OH, "..x...x...x...x."),
            (CH, "xx.xxx.xxx.xxx.x"),
            (CLAP, "....x.......x..."),
            (CRASH, "x..............................."),
        ],
    ),
    rh(
        "Big room",
        &[
            (KICK, "X...X...X...X..."),
            (CLAP, "....x.......x..."),
            (SNARE, "....x.......x..."),
            (OH, "..x...x...x...x."),
            (CRASH, "x..............................."),
        ],
    ),
    rh(
        "Afro house",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....o.......o..."),
            (HAND, "x..o..x...o.x.o.x..o..x...o.x.oo"),
            (PERC, "x..x..x...x.x..."),
            (JINGLE, ".o.o.o.o.o.o.o.o"),
            (OH, "..x...x...x...x."),
        ],
    ),
    rh(
        "Afro 12/8",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....x.......x..."),
            (HAND, "t:x.ox.ox.ox.o"),
            (SHAKER, "t:xooxooxooxoo"),
            (BELL, "t:x.x.xx.x.x.x"),
        ],
    ),
    Rhythm {
        name: "Amapiano",
        lines: &[
            (KICK, "x.......x.......x.......x......."),
            (CLAP, "....x.......x..."),
            (SHAKER, "xoooxoooxoooxooo"),
            (RIM, "...x......x.x......x......x..x.."),
            (BASS, "x..x..x...x.x.....x..x...x.x..x."),
        ],
        pitch: &[(BASS, "0..0..3...5.7.....0..e...3.5..7.")],
    },
    rh(
        "Gqom",
        &[
            (KICK, "x..x..x...x...x.x..x..x...x....."),
            (TOM, "...x......x..x.."),
            (CH, ".x.x.x.x.x.x.x.x"),
            (CLAP, "....x.......x..."),
            (FX, "............x..."),
        ],
    ),
    rh(
        "3-step",
        &[
            (KICK, "x.....x.....x..."),
            (CLAP, "........x......."),
            (HAND, "..o..o.o..o..o.."),
            (SHAKER, "xoxoxoxoxoxoxoxo"),
            (PERC, "x..x..x...x.x..."),
        ],
    ),
    rh(
        "Baile",
        &[
            (KICK, "x..x..x...x.x..."),
            (SNARE, "...x..x....x..x."),
            (TOM, "..x....x..x....x"),
            (CH, "x.x.x.x.x.x.x.x."),
            (FX, "................x.......x......."),
        ],
    ),
    rh("Dembow", &[(KICK, "x...x...x...x..."), (SNARE, "...x..x....x..x."), (CH, "x.x.x.x.x.x.x.x."), (PERC, "x.....x...x.....")]),
    rh("Two-step DnB", &[(KICK, "x.........x....."), (SNARE, "....x.g.....x..g"), (CH, "x.x.x.x.x.x.x.x."), (RIDE, "..x...x...x...x.")]),
    rh(
        "Jungle",
        &[
            (KICK, "x.x.......xx....x.x.......x....."),
            (SNARE, "....x..x.x..x..x....x..x.x....x."),
            (CH, "x.x.x.x.x.x.x.x."),
            (RIDE, "..x...x...x...x."),
            (CRASH, "x..............................."),
        ],
    ),
    rh("Half-time", &[(KICK, "x.........x....."), (SNARE, "........x......."), (CH, "x.x.x.x.x.x.x.x."), (RIM, "......g.......g.")]),
    rh(
        "Footwork",
        &[
            (KICK, "x..x..x...x..x..x..x..x...x..x.."),
            (CLAP, "....x.......x......x.......x..."),
            (CH, "T:xoxxoxxoxxoxxoxxoxxoxxo"),
            (TOM, "..........xx..x."),
        ],
    ),
    Rhythm {
        name: "Trap",
        lines: &[
            (KICK, "x......x..x.....x.x......x......"),
            (CLAP, "........x...............x......."),
            (SNARE, "........x...............x......."),
            (CH, "x.x.x.x.x.rx.x.xx.x.x.x.ttx.x.x."),
            (OH, "..............x..............x.."),
            (BASS, "x......x..x.....x.x......x......"),
        ],
        pitch: &[(BASS, "0......0..3.....0.e......5......")],
    },
    Rhythm {
        name: "Drill",
        lines: &[
            (KICK, "x......x.....x..x.....x...x....."),
            (SNARE, "........x.............x.x......."),
            (CH, "T:x..x..x.xx..x..x..x.x.x."),
            (BASS, "x......x.....x..x.....x...x....."),
            (OH, "...........................x...."),
        ],
        pitch: &[(BASS, "0......0.....5..0.....3...e.....")],
    },
    rh("Boom bap", &[(KICK, "x......xx.x....."), (SNARE, "....x.......x..."), (CH, "x.x.x.x.x.x.x.x."), (OH, "..............x.")]),
    rh("Lo-fi hip hop", &[(KICK, "x......x..x....."), (SNARE, "....x.......x..."), (CH, "x.ox.ox.x.ox.ox."), (RIM, ".......g......g.")]),
    rh(
        "Disco",
        &[
            (KICK, "x...x...x...x..."),
            (SNARE, "....x.......x..."),
            (OH, "..x...x...x...x."),
            (CH, "xx.xxx.xxx.xxx.x"),
            (JINGLE, "....x.......x..."),
        ],
    ),
    rh("Hyperpop", &[(KICK, "x..x....x.x....."), (SNARE, "....x.......x..."), (CH, "x.x.x.x.x.x.rrtt"), (FX, "............x...")]),
    Rhythm {
        name: "Phonk",
        lines: &[(KICK, "x......x..x.x..."), (SNARE, "....x.......x..."), (CH, "x.x.x.x.x.x.x.x."), (BELL, "x..x..x...x.x...")],
        pitch: &[(BELL, "0..0..3...5.7...")],
    },
    rh("R&B", &[(KICK, "x......x..x....."), (SNARE, "....x.......x..."), (CH, "x.xxx.x.x.xxx.x."), (RIM, "...g......g....g")]),
    rh("Dub techno", &[(KICK, "x...x...x...x..."), (RIM, "..........g....."), (CH, "..o...o...o...o."), (SHAKER, ".o.o.o.o.o.o.o.o")]),
    Rhythm {
        name: "Psy",
        lines: &[
            (KICK, "x...x...x...x..."),
            (BASS, ".xxx.xxx.xxx.xxx"),
            (OH, "..x...x...x...x."),
            (CH, "xx.xxx.xxx.xxx.x"),
            (CLAP, "....x.......x..."),
        ],
        pitch: &[(BASS, ".000.000.000.000")],
    },
    rh(
        "Samba push",
        &[
            (KICK, "x...x...x...x..."),
            (HAND, "....x.......X..."),
            (PERC, "x.xx.x.xx.x.x.x."),
            (FX, "......x.......x."),
            (OH, "..x...x...x...x."),
            (JINGLE, "xoxoxoxoxoxoxoxo"),
        ],
    ),
    rh(
        "Bossa clave",
        &[
            (KICK, "x...x...x...x..."),
            (PERC, "x..x..x...x..x.."),
            (RIM, "...g..g....g..g."),
            (SHAKER, "xoxoxoxoxoxoxoxo"),
            (OH, "..o...o...o...o."),
        ],
    ),
    rh(
        "Melodic",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....o.......o..."),
            (CH, "..x...x...x...x."),
            (SHAKER, "xoxoxoxoxoxoxoxo"),
            (PERC, "......o.......o."),
        ],
    ),
    rh(
        "Jackin",
        &[
            (KICK, "x...x...x...x..."),
            (CLAP, "....x.......x..."),
            (SNARE, "....x..g....x.g."),
            (OH, "..x...x...x...x."),
            (CH, "x..xx..xx..xx..x"),
            (RIDE, "x.x.x.x.x.x.x.x."),
        ],
    ),
];

// ------------------------------------------------------------------ styles

/// One genre or subgenre: everything its kit and grooves are built from.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub name: &'static str,
    pub group: &'static str,
    pub bpm: f32,
    pub flavour: usize,
    pub rhythm: usize,
    /// Groove template name (groove.rs).
    pub groove: &'static str,
    /// Face values (Swing, Ghosts, Life, Drive, Tone, %) and the room send (%) of the clap,
    /// snare and percussion lanes.
    pub swing: f32,
    pub ghosts: f32,
    pub life: f32,
    pub drive: f32,
    pub tone: f32,
    pub room: f32,
}

#[allow(clippy::too_many_arguments)]
const fn st(
    name: &'static str,
    group: &'static str,
    bpm: f32,
    flavour: usize,
    rhythm: usize,
    groove: &'static str,
    swing: f32,
    ghosts: f32,
    life: f32,
    drive: f32,
    tone: f32,
    room: f32,
) -> Style {
    Style { name, group, bpm, flavour, rhythm, groove, swing, ghosts, life, drive, tone, room }
}

pub const GROUPS: [&str; 11] = [
    "House",
    "Tech house",
    "Minimal",
    "UK",
    "Bass",
    "Techno",
    "Acid",
    "African and Latin",
    "Breaks and fast",
    "Melodic and big room",
    "Hip hop and pop crossovers",
];

const HH: &str = "Hip hop and pop crossovers";
const MB: &str = "Melodic and big room";
const BF: &str = "Breaks and fast";
const AL: &str = "African and Latin";

/// Every genre, subgenre and style plan.md lists, by group.
#[rustfmt::skip]
pub const STYLES: [Style; 75] = [
    st("Classic Chicago house", "House", 124.0, fl::HOUSE909, rm::JACKIN, "House shuffle", 10.0, 0.0, 10.0, 15.0, 0.0, 15.0),
    st("Deep house", "House", 120.0, fl::DEEP, rm::DEEP, "Deep swing", 15.0, 20.0, 15.0, 5.0, -20.0, 30.0),
    st("Soulful house", "House", 122.0, fl::DEEP, rm::FOUR, "House shuffle", 10.0, 15.0, 20.0, 5.0, -10.0, 30.0),
    st("Jackin house", "House", 125.0, fl::HOUSE909, rm::JACKIN, "House shuffle", 20.0, 25.0, 10.0, 20.0, 10.0, 15.0),
    st("Piano house", "House", 123.0, fl::DISCO, rm::FOUR, "House shuffle", 5.0, 0.0, 10.0, 10.0, 0.0, 25.0),
    st("Vocal house", "House", 124.0, fl::HOUSE909, rm::FOUR, "House shuffle", 5.0, 10.0, 10.0, 10.0, 0.0, 25.0),
    st("Disco house", "House", 122.0, fl::DISCO, rm::DISCO, "Human", 10.0, 0.0, 25.0, 15.0, 0.0, 20.0),
    st("Nu-disco", "House", 118.0, fl::DISCO, rm::DISCO, "Human", 5.0, 0.0, 20.0, 10.0, 5.0, 20.0),
    st("French filter house", "House", 124.0, fl::DISCO, rm::DISCO, "Straight", 0.0, 0.0, 10.0, 35.0, -10.0, 10.0),
    st("Lo-fi house", "House", 120.0, fl::LOFI, rm::FOUR, "Drunk", 15.0, 10.0, 30.0, 25.0, -30.0, 25.0),
    st("Dutch rolling minimal", "House", 126.0, fl::MINIMAL, rm::ROLL, "House shuffle", 10.0, 20.0, 10.0, 10.0, 0.0, 15.0),
    st("Groovy vocal house", "House", 125.0, fl::HOUSE909, rm::ROLL, "House shuffle", 15.0, 20.0, 15.0, 10.0, 0.0, 20.0),
    st("Rolling tech house", "Tech house", 126.0, fl::HOUSE909, rm::ROLL, "House shuffle", 15.0, 25.0, 10.0, 15.0, 0.0, 15.0),
    st("Bass-led UK tech house", "Tech house", 127.0, fl::BASS, rm::BASSHOUSE, "House shuffle", 10.0, 15.0, 5.0, 25.0, 5.0, 10.0),
    st("Latin tech house (samba)", "Tech house", 126.0, fl::AFRO, rm::SAMBA, "Samba push", 0.0, 10.0, 15.0, 15.0, 0.0, 15.0),
    st("Latin tech house (bossa)", "Tech house", 125.0, fl::AFRO, rm::BOSSA, "Bossa clave", 0.0, 10.0, 15.0, 10.0, 0.0, 20.0),
    st("Afro tech house", "Tech house", 124.0, fl::AFRO, rm::AFRO, "Afro 3-2", 10.0, 15.0, 20.0, 10.0, 0.0, 20.0),
    st("Rave groovy tech house", "Tech house", 128.0, fl::ACID, rm::ROLL, "House shuffle", 10.0, 20.0, 10.0, 30.0, 10.0, 15.0),
    st("Minimal", "Minimal", 124.0, fl::MINIMAL, rm::MINIMAL, "House shuffle", 10.0, 15.0, 15.0, 5.0, 0.0, 20.0),
    st("Rominimal", "Minimal", 126.0, fl::MINIMAL, rm::ROMINIMAL, "Rominimal skip", 10.0, 20.0, 15.0, 5.0, 5.0, 15.0),
    st("Microhouse", "Minimal", 122.0, fl::MINIMAL, rm::MINIMAL, "Human", 5.0, 10.0, 25.0, 0.0, 10.0, 15.0),
    st("Dub techno", "Minimal", 120.0, fl::DEEP, rm::DUBTECHNO, "Straight", 0.0, 0.0, 10.0, 10.0, -30.0, 60.0),
    st("UKG 2-step", "UK", 132.0, fl::UKG, rm::TWOSTEP, "UKG 2-step", 20.0, 30.0, 10.0, 10.0, 10.0, 15.0),
    st("4x4 garage", "UK", 130.0, fl::UKG, rm::GARAGE4, "UKG 2-step", 15.0, 20.0, 10.0, 10.0, 5.0, 15.0),
    st("Speed garage", "UK", 132.0, fl::UKG, rm::SPEED, "Speed garage", 10.0, 15.0, 5.0, 20.0, 5.0, 10.0),
    st("Bassline", "UK", 138.0, fl::UKG, rm::BASSLINE, "Bassline", 10.0, 10.0, 5.0, 20.0, 5.0, 10.0),
    st("UK funky", "UK", 130.0, fl::AFRO, rm::FUNKY, "Afro 3-2", 15.0, 15.0, 15.0, 10.0, 0.0, 15.0),
    st("Grime", "UK", 140.0, fl::M808, rm::GRIME, "Straight", 0.0, 0.0, 5.0, 25.0, 0.0, 10.0),
    st("Breakbeat garage", "UK", 132.0, fl::UKG, rm::BREAKS, "UKG 2-step", 15.0, 20.0, 15.0, 15.0, 5.0, 15.0),
    st("Bass house", "Bass", 126.0, fl::BASS, rm::BASSHOUSE, "Straight", 5.0, 10.0, 5.0, 30.0, 10.0, 10.0),
    st("G-house", "Bass", 124.0, fl::BASS, rm::GHOUSE, "House shuffle", 10.0, 15.0, 10.0, 25.0, 0.0, 10.0),
    st("Jersey club", "Bass", 140.0, fl::TRAP, rm::JERSEY, "Jersey bounce", 0.0, 0.0, 5.0, 20.0, 10.0, 10.0),
    st("Baltimore club", "Bass", 130.0, fl::M808, rm::BALTIMORE, "Straight", 0.0, 0.0, 5.0, 20.0, 5.0, 10.0),
    st("Dubstep", "Bass", 140.0, fl::BASS, rm::DUBSTEP, "Straight", 0.0, 0.0, 5.0, 30.0, 0.0, 20.0),
    st("Riddim", "Bass", 140.0, fl::BASS, rm::RIDDIM, "Straight", 0.0, 0.0, 0.0, 40.0, 5.0, 10.0),
    st("Brostep", "Bass", 140.0, fl::BASS, rm::DUBSTEP, "Straight", 0.0, 0.0, 0.0, 45.0, 15.0, 15.0),
    st("Future bass", "Bass", 150.0, fl::BIG, rm::FUTURE, "Straight", 5.0, 0.0, 10.0, 15.0, 10.0, 30.0),
    st("Detroit techno", "Techno", 128.0, fl::ACID, rm::TECHNO, "Human", 5.0, 0.0, 20.0, 15.0, 0.0, 20.0),
    st("Berlin warehouse techno", "Techno", 132.0, fl::HARD, rm::TECHNO, "Straight", 0.0, 0.0, 10.0, 30.0, -10.0, 30.0),
    st("Hard techno with rumble", "Techno", 155.0, fl::HARD, rm::HARD, "Straight", 0.0, 0.0, 5.0, 50.0, 0.0, 15.0),
    st("Industrial techno", "Techno", 140.0, fl::HARD, rm::INDUSTRIAL, "Straight", 0.0, 0.0, 10.0, 60.0, -15.0, 25.0),
    st("Peak time techno", "Techno", 134.0, fl::HARD, rm::TECHNO, "Straight", 0.0, 0.0, 5.0, 35.0, 5.0, 20.0),
    st("Acid techno", "Techno", 140.0, fl::ACID, rm::ACID, "Acid 909", 0.0, 0.0, 5.0, 40.0, 10.0, 15.0),
    st("Melodic techno", "Techno", 124.0, fl::DEEP, rm::MELODIC, "Straight", 0.0, 0.0, 10.0, 10.0, -5.0, 35.0),
    st("Acid house", "Acid", 124.0, fl::ACID, rm::ACID, "Acid 909", 10.0, 0.0, 10.0, 20.0, 5.0, 15.0),
    st("Rave", "Acid", 135.0, fl::ACID, rm::BREAKS, "Straight", 5.0, 0.0, 10.0, 35.0, 10.0, 15.0),
    st("Afro house", AL, 122.0, fl::AFRO, rm::AFRO, "Afro 3-2", 10.0, 10.0, 20.0, 5.0, 0.0, 25.0),
    st("Afro house 12/8", AL, 120.0, fl::AFRO, rm::AFRO128, "Afro 12/8", 0.0, 0.0, 20.0, 5.0, 0.0, 25.0),
    st("Amapiano", AL, 113.0, fl::PIANO, rm::AMAPIANO, "Amapiano lazy", 10.0, 0.0, 15.0, 5.0, 0.0, 20.0),
    st("Gqom", AL, 126.0, fl::M808, rm::GQOM, "Gqom", 0.0, 0.0, 10.0, 25.0, -10.0, 25.0),
    st("3-step", AL, 120.0, fl::AFRO, rm::THREESTEP, "Afro 3-2", 10.0, 0.0, 15.0, 10.0, 0.0, 20.0),
    st("Baile funk", AL, 130.0, fl::LATIN, rm::BAILE, "Baile bounce", 0.0, 0.0, 10.0, 30.0, 10.0, 10.0),
    st("Reggaeton", AL, 95.0, fl::LATIN, rm::DEMBOW, "Dembow", 0.0, 0.0, 10.0, 15.0, 5.0, 15.0),
    st("Dembow", AL, 120.0, fl::LATIN, rm::DEMBOW, "Dembow", 0.0, 0.0, 10.0, 25.0, 10.0, 10.0),
    st("Rolling drum and bass", BF, 174.0, fl::DNB, rm::DNB, "Half-time 174", 0.0, 10.0, 10.0, 15.0, 5.0, 15.0),
    st("Liquid drum and bass", BF, 174.0, fl::DNB, rm::DNB, "Human", 5.0, 15.0, 20.0, 5.0, -10.0, 30.0),
    st("Neurofunk", BF, 174.0, fl::BASS, rm::DNB, "Straight", 0.0, 5.0, 5.0, 40.0, 10.0, 15.0),
    st("Jump-up", BF, 175.0, fl::DNB, rm::HALFTIME, "Straight", 0.0, 0.0, 5.0, 30.0, 10.0, 10.0),
    st("Jungle", BF, 165.0, fl::DNB, rm::JUNGLE, "Jungle break", 0.0, 0.0, 15.0, 20.0, 0.0, 15.0),
    st("Breaks", BF, 130.0, fl::HOUSE909, rm::BREAKS, "Broken", 10.0, 10.0, 15.0, 25.0, 5.0, 15.0),
    st("Footwork", BF, 160.0, fl::TRAP, rm::FOOTWORK, "Footwork", 0.0, 0.0, 5.0, 20.0, 5.0, 10.0),
    st("Progressive house", MB, 124.0, fl::HOUSE909, rm::MELODIC, "Straight", 0.0, 0.0, 10.0, 10.0, 0.0, 30.0),
    st("Melodic house", MB, 122.0, fl::DEEP, rm::MELODIC, "Straight", 5.0, 0.0, 15.0, 5.0, -5.0, 35.0),
    st("Uplifting trance", MB, 138.0, fl::BIG, rm::TRANCE, "Straight", 0.0, 0.0, 5.0, 15.0, 10.0, 30.0),
    st("Psytrance", MB, 142.0, fl::ACID, rm::PSY, "Straight", 0.0, 0.0, 0.0, 25.0, 10.0, 15.0),
    st("Big room", MB, 128.0, fl::BIG, rm::BIGROOM, "Straight", 0.0, 0.0, 0.0, 30.0, 10.0, 30.0),
    st("Electro house", MB, 128.0, fl::BASS, rm::BIGROOM, "Straight", 0.0, 0.0, 5.0, 35.0, 15.0, 20.0),
    st("Trap", HH, 140.0, fl::TRAP, rm::TRAP, "Trap", 0.0, 0.0, 5.0, 15.0, 5.0, 10.0),
    st("UK drill", HH, 142.0, fl::TRAP, rm::DRILL, "Drill", 0.0, 0.0, 5.0, 15.0, 0.0, 10.0),
    st("NY drill", HH, 144.0, fl::TRAP, rm::DRILL, "Drill", 0.0, 0.0, 10.0, 25.0, 5.0, 10.0),
    st("Boom bap", HH, 90.0, fl::LOFI, rm::BOOMBAP, "Boom bap", 15.0, 0.0, 20.0, 20.0, -10.0, 15.0),
    st("Lo-fi hip hop", HH, 82.0, fl::LOFI, rm::LOFI, "Drunk", 25.0, 10.0, 30.0, 15.0, -30.0, 25.0),
    st("R&B", HH, 96.0, fl::M808, rm::RNB, "Human", 10.0, 10.0, 20.0, 10.0, -5.0, 20.0),
    st("Hyperpop", HH, 160.0, fl::TRAP, rm::HYPERPOP, "Straight", 0.0, 0.0, 5.0, 50.0, 20.0, 15.0),
    st("Phonk", HH, 130.0, fl::TRAP, rm::PHONK, "Straight", 0.0, 0.0, 10.0, 45.0, -10.0, 15.0),
];

pub fn style(i: usize) -> &'static Style {
    &STYLES[i.min(STYLES.len() - 1)]
}

pub fn style_index(name: &str) -> Option<usize> {
    STYLES.iter().position(|s| s.name == name)
}

// ------------------------------------------------------------------ kits

/// A seeded random 0..1 for the generator.
fn rnd(seed: u32, a: usize, b: i64) -> f32 {
    hash01(seed, a, b, 0x6B17)
}

/// Every value of a style's kit: the curated kit (`seed` 0) or a generated one (any other
/// seed; the same seed always gives the same kit). `key` (0–11, C = 0) sets the song key, so
/// the kick and the pitched lanes tune to it. Off the audio thread.
pub fn kit_values(style_i: usize, seed: u32, key: Option<usize>) -> Vec<f32> {
    let st = style(style_i);
    let defs = pr::params();
    let mut out = vec![0.0f32; COUNT];
    kit::defaults_into(defs, &mut out);
    let fl = &FLAVOURS[st.flavour.min(FLAVOURS.len() - 1)];
    let gen = seed != 0;
    // jitter in -1..1 (0 for the curated kit)
    let j = |a: usize, b: i64| if gen { rnd(seed, a, b) * 2.0 - 1.0 } else { 0.0 };
    let mut roles = BASE;
    for &(r, snd) in fl.roles {
        roles[r] = snd;
    }
    // face
    let kc = fl.kick;
    out[pr::KICK_PITCH] = (kc.pitch + (j(90, 0) * 3.0).round()).clamp(24.0, 60.0);
    out[pr::PUNCH] = (kc.punch + j(90, 1) * 15.0).clamp(0.0, 100.0);
    out[pr::TAIL] = (kc.tail + j(90, 2) * 15.0).clamp(0.0, 100.0);
    out[pr::SWING] = st.swing;
    out[pr::GHOSTS] = st.ghosts;
    out[pr::LIFE] = st.life;
    out[pr::TONE] = (st.tone + j(90, 3) * 10.0).clamp(-100.0, 100.0);
    out[pr::DRIVE] = (st.drive + j(90, 4) * 10.0).clamp(0.0, 100.0);
    // globals
    out[GLOBAL + g::GROOVE] = template_index(st.groove).unwrap_or(0) as f32;
    out[GLOBAL + g::PUMP] = if st.drive > 25.0 { 15.0 } else { 0.0 };
    out[GLOBAL + g::GLUE] = 20.0 + st.drive * 0.3;
    out[GLOBAL + g::ROOM_DECAY] = (0.8 + st.room / 100.0 * 2.5).clamp(0.2, 8.0);
    out[GLOBAL + g::ROOM_TONE] = (st.tone - 20.0).clamp(-100.0, 100.0);
    if let Some(key) = key {
        out[GLOBAL + g::SONG_KEY] = (key % 12 + 1) as f32;
        out[GLOBAL + g::KEY_SNAP] = 1.0;
    }
    // kick designer
    let kr = |f: usize| pr::KICK + f;
    out[kr(k::START)] = (kc.sweep + j(91, 0) * 6.0).clamp(0.0, 60.0);
    out[kr(k::SWEEP)] = (kc.sweep_ms * (1.0 + j(91, 1) * 0.25)).clamp(2.0, 400.0);
    out[kr(k::DECAY)] = (kc.decay * (1.0 + j(91, 2) * 0.2)).clamp(30.0, 4000.0);
    out[kr(k::SUB)] = (kc.sub + j(91, 3) * 15.0).clamp(0.0, 100.0);
    out[kr(k::CLICK)] = (kc.click + j(91, 4) * 15.0).clamp(0.0, 100.0);
    out[kr(k::CLICKTYPE)] = if gen { (kc.click_type as f32 + (rnd(seed, 91, 5) * 12.0).floor()) % 60.0 } else { kc.click_type as f32 };
    out[kr(k::KNOCK)] = (kc.knock + j(91, 6) * 10.0).clamp(0.0, 100.0);
    out[kr(k::RUMBLE)] = kc.rumble;
    // lanes (the 16 roles; lanes 17–32 stay off)
    for (r, snd) in roles.iter().enumerate() {
        let mut snd = *snd;
        if r == KICK {
            snd.voice = kc.voice;
            snd.var = kc.var;
        }
        let row = |f: usize| lane(r, f);
        out[row(l::VOICE)] = snd.voice as f32;
        out[row(l::KEY)] = ROLE_KEYS[r] as f32;
        out[row(l::CHOKE)] = if r == CH || r == OH { 1.0 } else { 0.0 };
        if snd.voice as usize == v::OFF {
            continue;
        }
        // generator: a neighbouring variant now and then (not for the kick or bass)
        let var = if gen && r != KICK && r != BASS && rnd(seed, r, 1) < 0.3 {
            (snd.var as f32 + 1.0 + (rnd(seed, r, 2) * 2.0).floor()) % 4.0
        } else {
            snd.var as f32
        };
        out[row(l::VAR)] = var;
        let tune = snd.tune + if r != KICK && r != BASS { (j(r, 3) * 3.0).round() } else { 0.0 };
        out[row(l::TUNE)] = tune.clamp(-24.0, 24.0);
        out[row(l::DECAY)] = (snd.decay * (1.0 + j(r, 4) * 0.25)).clamp(0.1, 10.0);
        out[row(l::TONE)] = (snd.tone + j(r, 5) * 25.0).clamp(-100.0, 100.0);
        out[row(l::CHR)] = (snd.chr + j(r, 6) * 20.0).clamp(0.0, 100.0);
        out[row(l::LEVEL)] = (snd.level + j(r, 7) * 1.5).clamp(-60.0, 6.0);
        out[row(l::CRUSH)] = fl.crush;
        // a little stereo spread for the hats and percussion
        let pan = match r {
            CH | SHAKER => -15.0,
            OH | RIDE => 15.0,
            RIM | PERC => -25.0,
            HAND | BELL => 25.0,
            JINGLE | TOM => 10.0,
            _ => 0.0,
        };
        out[row(l::PAN)] = (pan + j(r, 8) * 10.0).clamp(-100.0, 100.0);
        let room = match r {
            CLAP | SNARE | RIM | PERC | HAND | BELL | FX => st.room,
            OH | RIDE | CRASH | TOM => st.room * 0.5,
            _ => 0.0,
        };
        out[row(l::SEND_A)] = (room + j(r, 9) * 10.0).clamp(0.0, 100.0);
        if r == RIM || r == PERC || r == FX {
            out[row(l::SEND_B)] = (st.room * 0.4).clamp(0.0, 100.0);
        }
        if matches!(snd.voice as usize, v::LOG | v::BOOM | v::BELL | v::HAND | v::TOM) && r != KICK {
            out[row(l::KEYTRACK)] = 1.0;
        }
        if r == BASS {
            out[row(l::GLIDE)] = 40.0;
        }
        // generator: sometimes layer the clap or snare with the other one
        if gen && (r == CLAP || r == SNARE) && rnd(seed, r, 10) < 0.35 {
            let other = if r == CLAP { roles[SNARE] } else { roles[CLAP] };
            if other.voice as usize != v::OFF {
                out[row(l::B_VOICE)] = other.voice as f32;
                out[row(l::B_VAR)] = other.var as f32;
                out[row(l::B_LEVEL)] = other.level - 6.0;
            }
        }
        if gen && r != KICK {
            out[row(l::DRIVE)] = (rnd(seed, r, 11) * st.drive * 0.6).clamp(0.0, 100.0);
        }
    }
    kit::sanitize(defs, &mut out);
    out
}

// ------------------------------------------------------------------ grooves

pub const VARIANTS: [&str; 4] = ["Main", "Busy", "Sparse", "Fill"];

fn parse_lane(src: &str, pitches: Option<&str>) -> LaneSeq {
    let mut ls = LaneSeq::default();
    let (rate, body) = if let Some(b) = src.strip_prefix("T:") {
        (4u8, b)
    } else if let Some(b) = src.strip_prefix("t:") {
        (3u8, b)
    } else {
        (RATE_16, src)
    };
    ls.rate = rate;
    let n = body.len().clamp(1, MAX_STEPS);
    ls.len = n as u8;
    let pb = pitches.map(|p| p.as_bytes());
    for (i, c) in body.bytes().take(n).enumerate() {
        let mut stp = match c {
            b'x' => Step::hit(0.85),
            b'X' => Step { accent: true, ..Step::hit(1.0) },
            b'o' => Step::hit(0.6),
            b'g' => Step { ghost: true, ..Step::hit(0.7) },
            b'h' => Step { prob: 0.5, ..Step::hit(0.7) },
            b'r' => Step { ratchet: 2, rrate: 2, ..Step::hit(0.75) },
            b't' => Step { ratchet: 3, rrate: 0, rvel: 0.3, ..Step::hit(0.7) },
            b'f' => Step { flam: 12.0, ..Step::hit(0.85) },
            _ => Step::default(),
        };
        if let Some(&p) = pb.and_then(|pb| pb.get(i)) {
            stp.pitch = match p {
                b'0'..=b'9' => (p - b'0') as f32,
                b'a'..=b'l' => -((p - b'a') as f32 + 1.0),
                _ => 0.0,
            };
        }
        ls.steps[i] = stp;
    }
    ls
}

/// A rhythm as a pattern (variant Main). The pattern's length is its longest lane in bars.
pub fn rhythm_pattern(rhythm: &Rhythm) -> Pattern {
    let mut p = Pattern::default();
    let mut bars = 1usize;
    for &(r, src) in rhythm.lines {
        if r >= N_LANES {
            continue;
        }
        let pitch = rhythm.pitch.iter().find(|(pr, _)| *pr == r).map(|(_, s)| *s);
        let ls = parse_lane(src, pitch);
        bars = bars.max(((ls.len() as f64 * ls.step_beats()) / 4.0 - 1e-9).ceil() as usize);
        p.lanes[r] = ls;
    }
    p.beats = 4.0 * bars as f64;
    p
}

/// Busy: seeded extra hats, shaker and rim hits on free steps, and ghosts by the snare.
fn busier(p: &mut Pattern, seed: u32, density: f32) {
    for r in [CH, SHAKER, RIM] {
        let ls = p.lanes[r];
        if ls.is_empty() && r != CH {
            continue;
        }
        for i in 0..ls.len() {
            let oh = &p.lanes[OH];
            let under_oh = r == CH && oh.rate == ls.rate && oh.steps[i % oh.len()].on;
            if !ls.steps[i].on && !under_oh && hash01(seed, r, i as i64, 51) < density {
                p.lanes[r].steps[i] =
                    if r == RIM { Step { ghost: true, ..Step::hit(0.6) } } else { Step::hit(0.45 + 0.2 * hash01(seed, r, i as i64, 52)) };
            }
        }
    }
    let sn = if !p.lanes[SNARE].is_empty() { SNARE } else { CLAP };
    let ls = p.lanes[sn];
    let n = ls.len();
    for i in 0..n {
        let near = ls.steps[(i + 1) % n].on || ls.steps[(i + n - 1) % n].on;
        if !ls.steps[i].on && near && hash01(seed, sn, i as i64, 53) < density * 0.8 {
            p.lanes[sn].steps[i] = Step { ghost: true, ..Step::hit(0.6) };
        }
    }
}

/// Sparse: only the core (kick, clap or snare, open hat, closed hats thinned, bass).
fn sparser(p: &mut Pattern) {
    for r in 0..N_LANES {
        match r {
            KICK | CLAP | SNARE | BASS | OH => {}
            CH => {
                let ls = &mut p.lanes[r];
                for i in (1..ls.len()).step_by(2) {
                    ls.steps[i] = Step::default();
                }
            }
            _ => p.lanes[r] = LaneSeq { len: p.lanes[r].len, rate: p.lanes[r].rate, ..LaneSeq::default() },
        }
    }
}

/// Fill: a snare roll rising into the loop's end, a tom pickup and a crash on the one.
fn filled(p: &mut Pattern) {
    let sn = if !p.lanes[SNARE].is_empty() { SNARE } else { CLAP };
    let ls = &mut p.lanes[sn];
    let n = ls.len();
    if ls.rate == RATE_16 && n >= 8 {
        for (j, i) in (n - 4..n).enumerate() {
            ls.steps[i] = Step { ratchet: 2 + j as u8 / 2, rrate: 0, rvel: 0.4, ..Step::hit(0.6 + 0.1 * j as f32) };
        }
    }
    let tm = &mut p.lanes[TOM];
    if tm.is_empty() {
        *tm = LaneSeq { len: n.max(1) as u8, rate: RATE_16, ..LaneSeq::default() };
    }
    let tn = tm.len();
    if tn >= 8 && tm.rate == RATE_16 {
        tm.steps[tn - 6] = Step { pitch: 3.0, ..Step::hit(0.8) };
        tm.steps[tn - 5] = Step::hit(0.8);
    }
    let cr = &mut p.lanes[CRASH];
    if cr.is_empty() {
        *cr = LaneSeq { len: (p.beats * 4.0).clamp(1.0, MAX_STEPS as f64) as u8, rate: RATE_16, ..LaneSeq::default() };
        cr.steps[0] = Step::hit(0.8);
    }
}

/// Groove `var` ([`VARIANTS`]) of a style, as Pulse step data.
pub fn groove_pattern(style_i: usize, var: usize) -> Pattern {
    let st = style(style_i);
    let mut p = rhythm_pattern(&RHYTHMS[st.rhythm.min(RHYTHMS.len() - 1)]);
    p.seed = 0x5EED ^ (style_i as u32).wrapping_mul(2_654_435_761);
    match var {
        1 => {
            let sd = p.seed;
            busier(&mut p, sd, 0.3)
        }
        2 => sparser(&mut p),
        3 => filled(&mut p),
        _ => {}
    }
    p
}

/// An endless supply of variations of a style's groove: the same seed always gives the same
/// pattern.
pub fn groove_seeded(style_i: usize, seed: u32) -> Pattern {
    let mut p = groove_pattern(style_i, 0);
    let d = 0.1 + 0.35 * hash01(seed, 0, 0, 61);
    busier(&mut p, seed, d);
    if hash01(seed, 0, 1, 61) < 0.3 {
        filled(&mut p);
    }
    p.seed = seed;
    p
}

/// A style's grooves as one bank: patterns A–D are the variants, and the chain plays Main,
/// Main, Busy, Fill (what "Generate > by style" loads).
pub fn groove_bank(style_i: usize) -> PatternBank {
    let mut b = PatternBank { pats: (0..VARIANTS.len()).map(|v| groove_pattern(style_i, v)).collect(), ..Default::default() };
    b.chain[..4].copy_from_slice(&[0, 0, 1, 3]);
    b.chain_len = 4;
    b
}

/// A drum note: start and length in beats, MIDI key, velocity 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrumNote {
    pub beat: f64,
    pub len: f64,
    pub key: u8,
    pub vel: f32,
}

/// A pattern played for `bars` 4/4 bars as notes on the roles' General MIDI keys, with
/// probability and conditions resolved from the pattern's seed (as playback does), ratchets
/// and flams expanded, and template `tpl` plus `swing` (0..1) applied. The Bass and Bell roles
/// carry their step pitch in the key. Sorted by time, then key.
pub fn pattern_notes(p: &Pattern, bars: u32, tpl: usize, swing: f32) -> Vec<DrumNote> {
    let total = bars.max(1) as f64 * 4.0;
    let fill = FillCtx::default();
    let mut out = Vec::new();
    for (li, ls) in p.lanes.iter().enumerate().take(role::N) {
        if ls.is_empty() {
            continue;
        }
        let sb = ls.step_beats();
        let steps = (total / sb - 1e-9).ceil() as i64;
        for kk in 0..steps {
            let tb = kk as f64 * sb;
            if !fires(p, li, kk, &fill, 0) {
                continue;
            }
            let stp = &ls.steps[kk.rem_euclid(ls.len() as i64) as usize];
            let pos16 = tb * 4.0;
            let (mut off, vf) = if tpl == CLASSIC || tpl >= TEMPLATES.len() {
                (0.0, 1.0)
            } else {
                offset_at(&TEMPLATES[tpl].timing, &TEMPLATES[tpl].vel, pos16, 1.0, 1.0)
            };
            off += swing_steps(pos16, swing);
            let t = (tb + stp.nudge as f64 * sb + off * 0.25).max(0.0);
            let vel = (stp.vel * vf * if stp.ghost { 0.45 } else { 1.0 } * if stp.accent { 1.15 } else { 1.0 }).clamp(0.05, 1.0);
            let key = (ROLE_KEYS[li] as f32 + if li == BASS || li == BELL { stp.pitch } else { 0.0 }).clamp(0.0, 127.0) as u8;
            if stp.flam > 0.0 {
                out.push(DrumNote { beat: (t - 0.03).max(0.0), len: 0.03, key, vel: vel * 0.55 });
            }
            let cnt = stp.ratchet.clamp(1, 16) as u32;
            for jj in 0..cnt {
                let h = ratchet_hit(jj, cnt, stp.rrate as usize, t, sb, stp.rvel, 0.0);
                out.push(DrumNote { beat: h.beat, len: (sb / cnt as f64).min(0.25), key, vel: (vel * h.vel).clamp(0.05, 1.0) });
            }
        }
    }
    out.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.key.cmp(&b.key)));
    out
}

/// Groove `var` of a style as notes for `bars` bars, with the style's groove and swing.
pub fn groove_notes(style_i: usize, var: usize, bars: u32) -> Vec<DrumNote> {
    let st = style(style_i);
    let p = groove_pattern(style_i, var);
    pattern_notes(&p, bars, template_index(st.groove).unwrap_or(0), st.swing / 100.0)
}

/// The library's file name for a groove: "Style - Variant.mid" (plain characters only).
pub fn groove_file_name(style_i: usize, var: usize) -> String {
    let n: String = style(style_i).name.chars().map(|c| if c.is_ascii_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    format!("{} - {}.mid", n, VARIANTS[var.min(VARIANTS.len() - 1)])
}
