//! Forge's parameter table: one row per user control, in sections (global and Finish, Bass,
//! Drive with six band strips, Squash with six band strips, Wear, Tape, the mod bank, Morph and
//! the Classic compat voices). Rows 0–7 are the main face of the default mode (Bass) in the
//! design's order, MIX in slot 8; [`FACE`] lists each mode's eight face rows.
//!
//! Ids are namespaced by mode (`drive.b3.fb`); shared ids are unprefixed. The Classic voices
//! carry the old effects' own parameter ids (`sat.drive`, `mb.depth`, `pat.noise` …) with their
//! ranges taken from the catalog, so old automation maps one to one.
//!
//! The table is built once, off the audio thread ([`table`]); every index below is a constant
//! checked against it by the tests.

use std::sync::OnceLock;

use super::shapes::{BAND_SHAPE_NAMES, SHAPE_NAMES};
use crate::dsp::shared::bands::SLOPE_NAMES;
use crate::dsp::shared::detector::Character;
use crate::dsp::suite::kit::{knob, logknob, pick, toggle, ParamDef};
use crate::model::FxKind;

// ------------------------------------------------------------------ global (rows 0..)

pub const BASS_SUB: usize = 0;
pub const BASS_DRIVE: usize = 1;
pub const BASS_SHAPE: usize = 2;
pub const BASS_SQUASH: usize = 3;
pub const BASS_THROAT: usize = 4;
pub const BASS_KICK: usize = 5;
pub const BASS_WIDTH: usize = 6;
pub const MIX: usize = 7;
pub const MODE: usize = 8;
pub const IN: usize = 9;
pub const OUT: usize = 10;
pub const OS: usize = 11;
pub const OS_RENDER: usize = 12;
pub const ECO: usize = 13;
pub const FIN_SQUASH: usize = 14;
pub const FIN_CLIP: usize = 15;
pub const FIN_CEIL: usize = 16;
pub const FIN_MATCH: usize = 17;
pub const MORPH: usize = 18;
pub const MORPH_ON: usize = 19;

// ------------------------------------------------------------------ Bass

pub const B_XOVER: usize = 20;
pub const B_SLOPE: usize = 21;
pub const B_SUBDRIVE: usize = 22;
pub const B_X1: usize = 23;
pub const B_X2: usize = 24;
pub const B_TOP: usize = 25;
/// Drive trims of the three top bands (dB).
pub const B_DRV: usize = 26;
/// Levels of the three top bands (dB).
pub const B_LVL: usize = 29;
pub const B_SQTIME: usize = 32;
pub const B_TH_MODE: usize = 33;
pub const B_TH_VOWEL: usize = 34;
pub const B_TH_RES: usize = 35;
pub const B_TH_HZ: usize = 36;
pub const B_TH_FB: usize = 37;
pub const B_TH_POS: usize = 38;
pub const B_TH_FOLLOW: usize = 39;
pub const B_TH_OCT: usize = 40;
pub const B_K_SRC: usize = 41;
pub const B_K_RATE: usize = 42;
pub const B_K_REL: usize = 43;
pub const B_K_THR: usize = 44;

// ------------------------------------------------------------------ Drive

pub const D_SHAPE: usize = 45;
pub const D_DRIVE: usize = 46;
pub const D_TONE: usize = 47;
pub const D_BANDS: usize = 48;
pub const D_FEEDBACK: usize = 49;
pub const D_DYN: usize = 50;
pub const D_SQUASH: usize = 51;
/// Five crossovers.
pub const D_X: usize = 52;
pub const D_SLOPE: usize = 57;
pub const D_FOLLOW: usize = 58;
pub const D_VOICE: usize = 59;
pub const D_BAND0: usize = 60;
pub const DB_N: usize = 18;
pub const DB_SHAPE: usize = 0;
pub const DB_DRIVE: usize = 1;
pub const DB_BIAS: usize = 2;
pub const DB_RECT: usize = 3;
pub const DB_FB: usize = 4;
pub const DB_FBHZ: usize = 5;
pub const DB_DYN: usize = 6;
pub const DB_LO: usize = 7;
pub const DB_MID: usize = 8;
pub const DB_HI: usize = 9;
pub const DB_WIDTH: usize = 10;
pub const DB_PAN: usize = 11;
pub const DB_MIX: usize = 12;
pub const DB_LEVEL: usize = 13;
pub const DB_SOLO: usize = 14;
pub const DB_MUTE: usize = 15;
pub const DB_STEREO: usize = 16;
pub const DB_SQUASH: usize = 17;

/// Row of field `f` of Drive band `b` (0-based).
pub const fn db(b: usize, f: usize) -> usize {
    D_BAND0 + b * DB_N + f
}

// ------------------------------------------------------------------ Squash

pub const S_DEPTH: usize = D_BAND0 + 6 * DB_N;
pub const S_TIME: usize = S_DEPTH + 1;
pub const S_UP: usize = S_DEPTH + 2;
pub const S_DOWN: usize = S_DEPTH + 3;
pub const S_IN: usize = S_DEPTH + 4;
pub const S_BANDS: usize = S_DEPTH + 5;
pub const S_CHAR: usize = S_DEPTH + 6;
pub const S_OUT: usize = S_DEPTH + 7;
pub const S_X: usize = S_DEPTH + 8;
pub const S_SLOPE: usize = S_DEPTH + 13;
pub const S_PHASE: usize = S_DEPTH + 14;
pub const S_LOOK: usize = S_DEPTH + 15;
pub const S_AMOUNT: usize = S_DEPTH + 16;
pub const S_FLOOR: usize = S_DEPTH + 17;
pub const S_KHP: usize = S_DEPTH + 18;
pub const S_VOICE: usize = S_DEPTH + 19;
pub const S_BAND0: usize = S_DEPTH + 20;
pub const SB_N: usize = 16;
pub const SB_TYPE: usize = 0;
pub const SB_THR: usize = 1;
pub const SB_UTHR: usize = 2;
pub const SB_RATIO: usize = 3;
pub const SB_RANGE: usize = 4;
pub const SB_KNEE: usize = 5;
pub const SB_ATT: usize = 6;
pub const SB_REL: usize = 7;
pub const SB_AUTO: usize = 8;
pub const SB_KEY: usize = 9;
pub const SB_KFREQ: usize = 10;
pub const SB_LINK: usize = 11;
pub const SB_STEREO: usize = 12;
pub const SB_GAIN: usize = 13;
pub const SB_SOLO: usize = 14;
pub const SB_MUTE: usize = 15;

/// Row of field `f` of Squash band `b` (0-based).
pub const fn sb(b: usize, f: usize) -> usize {
    S_BAND0 + b * SB_N + f
}

// ------------------------------------------------------------------ Wear

pub const W_MAG: usize = S_BAND0 + 6 * SB_N;
pub const W_NOISE: usize = W_MAG + 1;
pub const W_WOBBLE: usize = W_MAG + 2;
pub const W_DRIVE: usize = W_MAG + 3;
pub const W_DIGITAL: usize = W_MAG + 4;
pub const W_WEAR: usize = W_MAG + 5;
pub const W_TONE: usize = W_MAG + 6;
pub const W_NTYPE: usize = W_MAG + 7;
pub const W_NTONE: usize = W_MAG + 8;
pub const W_NFOLLOW: usize = W_MAG + 9;
pub const W_NROUTE: usize = W_MAG + 10;
pub const W_WRATE: usize = W_MAG + 11;
pub const W_WSYNC: usize = W_MAG + 12;
pub const W_WSHAPE: usize = W_MAG + 13;
pub const W_WARP: usize = W_MAG + 14;
pub const W_FLUTTER: usize = W_MAG + 15;
pub const W_WSTEREO: usize = W_MAG + 16;
pub const W_DSHAPE: usize = W_MAG + 17;
pub const W_DLOW: usize = W_MAG + 18;
pub const W_DHIGH: usize = W_MAG + 19;
pub const W_SRATE: usize = W_MAG + 20;
pub const W_BITS: usize = W_MAG + 21;
pub const W_SPUTTER: usize = W_MAG + 22;
pub const W_SMOOTH: usize = W_MAG + 23;
pub const W_FILTERS: usize = W_MAG + 24;
pub const W_JITTER: usize = W_MAG + 25;
pub const W_DITHER: usize = W_MAG + 26;
pub const W_TAPE: usize = W_MAG + 27;
pub const W_DROPS: usize = W_MAG + 28;
pub const W_DSTEREO: usize = W_MAG + 29;
pub const W_WANDER: usize = W_MAG + 30;
pub const W_TMODE: usize = W_MAG + 31;
pub const W_LOWCUT: usize = W_MAG + 32;
pub const W_HIGHCUT: usize = W_MAG + 33;
pub const W_WIDTH: usize = W_MAG + 34;
pub const W_ORDER: usize = W_MAG + 35;
pub const W_VOICE: usize = W_MAG + 36;

// ------------------------------------------------------------------ Tape

pub const T_INPUT: usize = W_VOICE + 1;
pub const T_SPEED: usize = T_INPUT + 1;
pub const T_FORM: usize = T_INPUT + 2;
pub const T_CONSOLE: usize = T_INPUT + 3;
pub const T_WOW: usize = T_INPUT + 4;
pub const T_HISS: usize = T_INPUT + 5;
pub const T_CLIP: usize = T_INPUT + 6;
pub const T_BIAS: usize = T_INPUT + 7;
pub const T_EQ: usize = T_INPUT + 8;
pub const T_BUMP: usize = T_INPUT + 9;
pub const T_COMP: usize = T_INPUT + 10;
pub const T_CVOICE: usize = T_INPUT + 11;
pub const T_XTALK: usize = T_INPUT + 12;
pub const T_CTYPE: usize = T_INPUT + 13;
pub const T_FLUTTER: usize = T_INPUT + 14;
pub const T_CEIL: usize = T_INPUT + 15;

// ------------------------------------------------------------------ mod bank

pub const LFOS: usize = 4;
pub const FOLLOWERS: usize = 2;
pub const ENVS: usize = 2;
pub const MACROS: usize = 4;
pub const ROUTES: usize = 50;
pub const M_LFO0: usize = T_CEIL + 1;
pub const LFO_N: usize = 4;
pub const LF_SHAPE: usize = 0;
pub const LF_RATE: usize = 1;
pub const LF_SYNC: usize = 2;
pub const LF_PHASE: usize = 3;
pub const M_FOL0: usize = M_LFO0 + LFOS * LFO_N;
pub const FOL_N: usize = 4;
pub const FO_SRC: usize = 0;
pub const FO_ATT: usize = 1;
pub const FO_REL: usize = 2;
pub const FO_GAIN: usize = 3;
pub const M_ENV0: usize = M_FOL0 + FOLLOWERS * FOL_N;
pub const ENV_N: usize = 5;
pub const EN_TRIG: usize = 0;
pub const EN_ATT: usize = 1;
pub const EN_DEC: usize = 2;
pub const EN_SUS: usize = 3;
pub const EN_REL: usize = 4;
pub const M_MACRO0: usize = M_ENV0 + ENVS * ENV_N;
pub const M_X: usize = M_MACRO0 + MACROS;
pub const M_Y: usize = M_X + 1;
pub const M_ROUTE0: usize = M_Y + 1;
pub const R_N: usize = 3;
pub const R_SRC: usize = 0;
pub const R_DST: usize = 1;
pub const R_AMT: usize = 2;

pub const fn lfo(i: usize, f: usize) -> usize {
    M_LFO0 + i * LFO_N + f
}
pub const fn fol(i: usize, f: usize) -> usize {
    M_FOL0 + i * FOL_N + f
}
pub const fn env(i: usize, f: usize) -> usize {
    M_ENV0 + i * ENV_N + f
}
pub const fn route(i: usize, f: usize) -> usize {
    M_ROUTE0 + i * R_N + f
}

// ------------------------------------------------------------------ Classic compat voices

pub const C_SAT: usize = M_ROUTE0 + ROUTES * R_N;
pub const C_SAT_N: usize = 12;
pub const C_MB: usize = C_SAT + C_SAT_N;
pub const C_MB_N: usize = 17;
pub const C_PAT: usize = C_MB + C_MB_N;
pub const C_PAT_N: usize = 28;

/// Rows in the table.
pub const N: usize = C_PAT + C_PAT_N;

// ------------------------------------------------------------------ choices

pub const MODES: [&str; 5] = ["Bass", "Drive", "Squash", "Wear", "Tape"];
pub const MODE_BASS: usize = 0;
pub const MODE_DRIVE: usize = 1;
pub const MODE_SQUASH: usize = 2;
pub const MODE_WEAR: usize = 3;
pub const MODE_TAPE: usize = 4;

/// Each mode's main face, in the design's order; slot 8 is always MIX.
pub const FACE: [[usize; 8]; 5] = [
    [BASS_SUB, BASS_DRIVE, BASS_SHAPE, BASS_SQUASH, BASS_THROAT, BASS_KICK, BASS_WIDTH, MIX],
    [D_SHAPE, D_DRIVE, D_TONE, D_BANDS, D_FEEDBACK, D_DYN, D_SQUASH, MIX],
    [S_DEPTH, S_TIME, S_UP, S_DOWN, S_IN, S_BANDS, S_CHAR, MIX],
    [W_MAG, W_NOISE, W_WOBBLE, W_DRIVE, W_DIGITAL, W_WEAR, W_TONE, MIX],
    [T_INPUT, T_SPEED, T_FORM, T_CONSOLE, T_WOW, T_HISS, T_CLIP, MIX],
];

/// Plain-words tooltips of the face controls the design gives one for.
pub const TIPS: [(usize, &str); 12] = [
    (BASS_SUB, "the clean low end"),
    (BASS_SQUASH, "louder, denser"),
    (BASS_THROAT, "makes it talk"),
    (BASS_KICK, "gets out of the kick's way"),
    (BASS_WIDTH, "tops only; the sub stays mono"),
    (D_FEEDBACK, "rings at a note"),
    (D_DYN, "drive follows how hard you play"),
    (S_UP, "lifts quiet bits"),
    (S_DOWN, "tames loud bits"),
    (W_MAG, "how old"),
    (T_INPUT, "hit the tape harder"),
    (MIX, "dry against processed"),
];

pub const OS_NAMES: [&str; 5] = ["1×", "2×", "4×", "8×", "16×"];
pub const OS_RENDER_NAMES: [&str; 4] = ["Same", "4×", "8×", "16×"];
pub const BANDS_NAMES: [&str; 6] = ["1", "2", "3", "4", "5", "6"];
pub const VOICE_DRIVE: [&str; 2] = ["Forge", "Classic"];
pub const VOICE_SQUASH: [&str; 2] = ["Forge", "Classic OTT"];
pub const VOICE_WEAR: [&str; 2] = ["Forge", "Classic"];
pub const FOLLOW_NAMES: [&str; 3] = ["Off", "Song key", "Note"];
pub const THROAT_MODES: [&str; 3] = ["Vowel", "Comb", "Both"];
pub const THROAT_POS: [&str; 2] = ["Pre", "Post"];
pub const OCTAVES: [&str; 5] = ["1", "2", "3", "4", "5"];
pub const KICK_SRC: [&str; 2] = ["Key", "Sync"];
pub const DIVS: [&str; 5] = ["1/1", "1/2", "1/4", "1/8", "1/16"];
/// Beats per [`DIVS`] entry.
pub const DIV_BEATS: [f64; 5] = [4.0, 2.0, 1.0, 0.5, 0.25];
pub const STEREO_MODES: [&str; 3] = ["Stereo", "Mid", "Side"];
pub const SQ_TYPES: [&str; 6] = ["OTT", "Down", "Up", "Expand", "Gate", "Limit"];
pub const SQ_PHASES: [&str; 3] = ["Zero-latency", "Minimum", "Linear"];
pub const PHASE_ZERO: usize = 0;
pub const PHASE_MIN: usize = 1;
pub const PHASE_LINEAR: usize = 2;
pub const SQ_KEYS: [&str; 4] = ["Self", "Key band", "Key full", "Key filter"];
pub const NOISE_TYPES: [&str; 8] = ["Vinyl", "Vinyl soft", "Shellac 78", "Cassette", "Reel", "Hum", "Room", "Radio"];
pub const NOISE_ROUTES: [&str; 2] = ["Post", "Pre"];
pub const WOB_SYNC: [&str; 8] = ["Off", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/16"];
/// Beats per wobble cycle for each [`WOB_SYNC`] entry (0 = free).
pub const WOB_SYNC_BEATS: [f64; 8] = [0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25];
pub const TAPES: [&str; 3] = ["Cassette", "Reel 7.5", "Reel 15"];
pub const DROP_STEREO: [&str; 2] = ["Mono", "Stereo"];
pub const TONE_MODES: [&str; 4] = ["Tilt", "Mid", "Small Speaker", "Old Mic"];
/// Orders of the four in-line Wear modules (Wobble, Drive, Digital, Wear): every permutation.
pub const WEAR_ORDERS: [&str; 24] = [
    "Wob Drv Dig Wr",
    "Wob Drv Wr Dig",
    "Wob Dig Drv Wr",
    "Wob Dig Wr Drv",
    "Wob Wr Drv Dig",
    "Wob Wr Dig Drv",
    "Drv Wob Dig Wr",
    "Drv Wob Wr Dig",
    "Drv Dig Wob Wr",
    "Drv Dig Wr Wob",
    "Drv Wr Wob Dig",
    "Drv Wr Dig Wob",
    "Dig Wob Drv Wr",
    "Dig Wob Wr Drv",
    "Dig Drv Wob Wr",
    "Dig Drv Wr Wob",
    "Dig Wr Wob Drv",
    "Dig Wr Drv Wob",
    "Wr Wob Drv Dig",
    "Wr Wob Dig Drv",
    "Wr Drv Wob Dig",
    "Wr Drv Dig Wob",
    "Wr Dig Wob Drv",
    "Wr Dig Drv Wob",
];
pub const SPEEDS: [&str; 4] = ["3.75 ips", "7.5 ips", "15 ips", "30 ips"];
pub const FORMULATIONS: [&str; 5] = ["Studio 456", "Hot 499", "Vintage Ferric", "Cassette I", "Cassette II"];
pub const TAPE_EQ: [&str; 2] = ["NAB", "IEC"];
pub const CONSOLE_VOICES: [&str; 4] = ["Clean", "Iron", "Bus", "Glass"];
pub const CLIP_TYPES: [&str; 4] = ["Soft", "Hard", "Knee", "Transient pass"];
pub const LFO_SHAPES: [&str; 7] = ["Sine", "Triangle", "Saw up", "Saw down", "Square", "S&H", "Smooth random"];
pub const LFO_SYNC: [&str; 13] = ["Off", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/32", "1/4T", "1/8T", "1/16T", "1/8D"];
pub const LFO_SYNC_BEATS: [f64; 13] = [0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 2.0 / 3.0, 1.0 / 3.0, 1.0 / 6.0, 0.75];
pub const FOL_SRC: [&str; 2] = ["Input", "Key"];
pub const ENV_TRIG: [&str; 3] = ["Transient", "Key", "Note"];
pub const MOD_SOURCES: [&str; 20] = [
    "Off",
    "LFO 1",
    "LFO 2",
    "LFO 3",
    "LFO 4",
    "Follower 1",
    "Follower 2",
    "Envelope 1",
    "Envelope 2",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
    "X",
    "Y",
    "Note",
    "Velocity",
    "Mod wheel",
    "Expression",
    "Aftertouch",
];

/// Rows a mod route can reach (continuous rows only), by id; a route's destination choice
/// indexes this list.
pub const DEST_IDS: [&str; 64] = [
    "none",
    "bass.sub",
    "bass.drive",
    "bass.squash",
    "bass.throat",
    "bass.kick",
    "bass.width",
    "mix",
    "in",
    "out",
    "fin.squash",
    "fin.clip",
    "bass.xover",
    "bass.th.vowel",
    "bass.th.hz",
    "bass.th.fb",
    "bass.th.res",
    "drive.drive",
    "drive.tone",
    "drive.feedback",
    "drive.dynamics",
    "drive.squash",
    "drive.x1",
    "drive.x2",
    "drive.b1.drive",
    "drive.b2.drive",
    "drive.b3.drive",
    "drive.b4.drive",
    "drive.b1.fbhz",
    "drive.b2.fbhz",
    "drive.b3.fbhz",
    "drive.b4.fbhz",
    "drive.b1.pan",
    "drive.b2.pan",
    "drive.b1.bias",
    "drive.b2.bias",
    "sq.depth",
    "sq.time",
    "sq.up",
    "sq.down",
    "sq.in",
    "sq.amount",
    "sq.x1",
    "sq.x2",
    "wear.mag",
    "wear.noise",
    "wear.wobble",
    "wear.drive",
    "wear.digital",
    "wear.wear",
    "wear.tone",
    "wear.srate",
    "wear.bits",
    "wear.wrate",
    "wear.width",
    "tape.input",
    "tape.console",
    "tape.wow",
    "tape.hiss",
    "tape.clip",
    "tape.bias",
    "morph",
    "fin.ceiling",
    "wear.sputter",
];

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn drive_band(b: usize) -> [ParamDef; DB_N] {
    let n = b + 1;
    let id = |f: &str| leak(format!("drive.b{n}.{f}"));
    let lb = |f: &str| leak(format!("Band {n} {f}"));
    [
        pick(id("shape"), lb("shape"), 0.0, &BAND_SHAPE_NAMES),
        knob(id("drive"), lb("drive"), -24.0, 24.0, 0.0, "dB"),
        knob(id("bias"), lb("bias"), -100.0, 100.0, 0.0, "%"),
        knob(id("rect"), lb("rectify"), 0.0, 100.0, 0.0, "%"),
        knob(id("fb"), lb("feedback"), 0.0, 100.0, 100.0, "%"),
        logknob(id("fbhz"), lb("feedback freq"), 20.0, 8000.0, 220.0, "Hz"),
        knob(id("dyn"), lb("dynamics"), -100.0, 100.0, 0.0, "%"),
        knob(id("lo"), lb("bass"), -12.0, 12.0, 0.0, "dB"),
        knob(id("mid"), lb("mid"), -12.0, 12.0, 0.0, "dB"),
        knob(id("hi"), lb("treble"), -12.0, 12.0, 0.0, "dB"),
        knob(id("width"), lb("width"), 0.0, 200.0, 100.0, "%"),
        knob(id("pan"), lb("pan"), -100.0, 100.0, 0.0, "%"),
        knob(id("mix"), lb("mix"), 0.0, 100.0, 100.0, "%"),
        knob(id("level"), lb("level"), -24.0, 12.0, 0.0, "dB"),
        toggle(id("solo"), lb("solo"), false),
        toggle(id("mute"), lb("mute"), false),
        pick(id("stereo"), lb("stereo"), 0.0, &STEREO_MODES),
        knob(id("squash"), lb("squash"), 0.0, 100.0, 100.0, "%"),
    ]
}

/// Engine Multiband's per-band attack and release (Time 100 %), ms: Squash's OTT defaults.
const OTT_ATT: [f64; 3] = [47.8, 22.4, 13.5];
const OTT_REL: [f64; 3] = [282.0, 282.0, 132.0];
const OTT_DOWN: [f64; 3] = [-33.8, -30.3, -35.5];
const OTT_UP: [f64; 3] = [-40.8, -41.8, -40.8];

fn squash_band(b: usize) -> [ParamDef; SB_N] {
    let n = b + 1;
    let id = |f: &str| leak(format!("sq.b{n}.{f}"));
    let lb = |f: &str| leak(format!("Band {n} {f}"));
    let k = b.min(2);
    [
        pick(id("type"), lb("type"), 0.0, &SQ_TYPES),
        knob(id("thr"), lb("threshold"), -72.0, 0.0, OTT_DOWN[k], "dB"),
        knob(id("uthr"), lb("up threshold"), -90.0, 0.0, OTT_UP[k], "dB"),
        logknob(id("ratio"), lb("ratio"), 1.0, 100.0, 4.0, ":1"),
        knob(id("range"), lb("range"), 0.0, 60.0, 24.0, "dB"),
        knob(id("knee"), lb("knee"), 0.0, 24.0, 6.0, "dB"),
        logknob(id("att"), lb("attack"), 0.1, 300.0, OTT_ATT[k], "ms"),
        logknob(id("rel"), lb("release"), 5.0, 3000.0, OTT_REL[k], "ms"),
        toggle(id("auto"), lb("auto release"), false),
        pick(id("key"), lb("key"), 0.0, &SQ_KEYS),
        logknob(id("kfreq"), lb("key filter"), 20.0, 20_000.0, 1000.0, "Hz"),
        knob(id("link"), lb("stereo link"), 0.0, 100.0, 100.0, "%"),
        pick(id("stereo"), lb("stereo"), 0.0, &STEREO_MODES),
        knob(id("gain"), lb("level"), -24.0, 24.0, 0.0, "dB"),
        toggle(id("solo"), lb("solo"), false),
        toggle(id("mute"), lb("mute"), false),
    ]
}

fn classic(kind: FxKind, prefix: &str) -> Vec<ParamDef> {
    crate::catalog::params(kind)
        .iter()
        .map(|d| {
            let mut e = d.clone();
            e.id = leak(format!("{prefix}.{}", d.id));
            e.label = leak(format!("Classic {}", d.label));
            e
        })
        .collect()
}

fn build() -> Vec<ParamDef> {
    let mut t: Vec<ParamDef> = Vec::with_capacity(N);
    let at = |t: &mut Vec<ParamDef>, i: usize, rows: &[ParamDef]| {
        assert_eq!(t.len(), i, "table section out of place at {}", rows[0].id);
        t.extend_from_slice(rows);
    };
    at(
        &mut t,
        0,
        &[
            knob("bass.sub", "Sub", -36.0, 12.0, 0.0, "dB"),
            knob("bass.drive", "Drive", 0.0, 100.0, 30.0, "%"),
            pick("bass.shape", "Shape", 6.0, &SHAPE_NAMES),
            knob("bass.squash", "Squash", 0.0, 100.0, 20.0, "%"),
            knob("bass.throat", "Throat", 0.0, 100.0, 0.0, "%"),
            knob("bass.kick", "Kick Room", 0.0, 100.0, 0.0, "%"),
            knob("bass.width", "Width", 0.0, 200.0, 100.0, "%"),
            knob("mix", "Mix", 0.0, 100.0, 100.0, "%"),
            pick("mode", "Mode", 0.0, &MODES),
            knob("in", "Input", -24.0, 24.0, 0.0, "dB"),
            knob("out", "Output", -24.0, 24.0, 0.0, "dB"),
            pick("os", "Quality", 2.0, &OS_NAMES),
            pick("os.render", "Render quality", 2.0, &OS_RENDER_NAMES),
            toggle("eco", "Eco", false),
            knob("fin.squash", "Finish squash", 0.0, 100.0, 0.0, "%"),
            knob("fin.clip", "Finish clip", 0.0, 100.0, 0.0, "%"),
            knob("fin.ceiling", "Clip ceiling", -12.0, 0.0, -0.3, "dB"),
            toggle("fin.match", "Match", true),
            knob("morph", "Morph", 0.0, 100.0, 0.0, "%"),
            toggle("morph.on", "Morph on", false),
        ],
    );
    at(
        &mut t,
        B_XOVER,
        &[
            logknob("bass.xover", "Sub crossover", 40.0, 300.0, 110.0, "Hz"),
            pick("bass.slope", "Sub slope", 3.0, &SLOPE_NAMES),
            knob("bass.subdrive", "Sub drive", 0.0, 100.0, 0.0, "%"),
            logknob("bass.x1", "Low / mid", 150.0, 2000.0, 400.0, "Hz"),
            logknob("bass.x2", "Mid / high", 800.0, 10_000.0, 2500.0, "Hz"),
            knob("bass.top", "Top level", -36.0, 12.0, 0.0, "dB"),
            knob("bass.b1.drive", "Low-mid drive", -24.0, 24.0, 0.0, "dB"),
            knob("bass.b2.drive", "Mid drive", -24.0, 24.0, 0.0, "dB"),
            knob("bass.b3.drive", "High drive", -24.0, 24.0, -6.0, "dB"),
            knob("bass.b1.level", "Low-mid level", -24.0, 12.0, 0.0, "dB"),
            knob("bass.b2.level", "Mid level", -24.0, 12.0, 0.0, "dB"),
            knob("bass.b3.level", "High level", -24.0, 12.0, 0.0, "dB"),
            logknob("bass.sqtime", "Squash time", 10.0, 1000.0, 100.0, "%"),
            pick("bass.th.mode", "Throat", 0.0, &THROAT_MODES),
            knob("bass.th.vowel", "Vowel", 0.0, 4.0, 0.0, ""),
            knob("bass.th.res", "Throat resonance", 0.0, 100.0, 50.0, "%"),
            logknob("bass.th.hz", "Comb pitch", 30.0, 2000.0, 110.0, "Hz"),
            knob("bass.th.fb", "Comb feedback", 0.0, 95.0, 60.0, "%"),
            pick("bass.th.pos", "Throat position", 1.0, &THROAT_POS),
            pick("bass.th.follow", "Comb follows", 0.0, &FOLLOW_NAMES),
            pick("bass.th.oct", "Comb octave", 1.0, &OCTAVES),
            pick("bass.k.src", "Kick Room source", 1.0, &KICK_SRC),
            pick("bass.k.rate", "Kick Room rate", 2.0, &DIVS),
            logknob("bass.k.rel", "Kick Room release", 20.0, 800.0, 150.0, "ms"),
            knob("bass.k.thr", "Kick Room threshold", -60.0, 0.0, -24.0, "dB"),
        ],
    );
    at(
        &mut t,
        D_SHAPE,
        &[
            pick("drive.shape", "Shape", 0.0, &SHAPE_NAMES),
            knob("drive.drive", "Drive", 0.0, 100.0, 35.0, "%"),
            knob("drive.tone", "Tone", -100.0, 100.0, 0.0, "%"),
            pick("drive.bands", "Bands", 0.0, &BANDS_NAMES),
            knob("drive.feedback", "Feedback", 0.0, 95.0, 0.0, "%"),
            knob("drive.dynamics", "Dynamics", -100.0, 100.0, 0.0, "%"),
            knob("drive.squash", "Squash", 0.0, 100.0, 0.0, "%"),
            logknob("drive.x1", "Crossover 1", 20.0, 20_000.0, 120.0, "Hz"),
            logknob("drive.x2", "Crossover 2", 20.0, 20_000.0, 600.0, "Hz"),
            logknob("drive.x3", "Crossover 3", 20.0, 20_000.0, 2500.0, "Hz"),
            logknob("drive.x4", "Crossover 4", 20.0, 20_000.0, 6000.0, "Hz"),
            logknob("drive.x5", "Crossover 5", 20.0, 20_000.0, 12_000.0, "Hz"),
            pick("drive.slope", "Slope", 3.0, &SLOPE_NAMES),
            pick("drive.follow", "Feedback follows", 0.0, &FOLLOW_NAMES),
            pick("drive.voice", "Voice", 0.0, &VOICE_DRIVE),
        ],
    );
    for b in 0..6 {
        let rows = drive_band(b);
        at(&mut t, db(b, 0), &rows);
    }
    at(
        &mut t,
        S_DEPTH,
        &[
            knob("sq.depth", "Depth", 0.0, 100.0, 100.0, "%"),
            logknob("sq.time", "Time", 10.0, 1000.0, 100.0, "%"),
            knob("sq.up", "Up", 0.0, 200.0, 100.0, "%"),
            knob("sq.down", "Down", 0.0, 200.0, 100.0, "%"),
            knob("sq.in", "In", -24.0, 24.0, 0.0, "dB"),
            pick("sq.bands", "Bands", 2.0, &BANDS_NAMES),
            pick("sq.char", "Character", 0.0, &Character::NAMES),
            knob("sq.out", "Out", -24.0, 24.0, 0.0, "dB"),
            logknob("sq.x1", "Crossover 1", 20.0, 20_000.0, 88.3, "Hz"),
            logknob("sq.x2", "Crossover 2", 20.0, 20_000.0, 2500.0, "Hz"),
            logknob("sq.x3", "Crossover 3", 20.0, 20_000.0, 5000.0, "Hz"),
            logknob("sq.x4", "Crossover 4", 20.0, 20_000.0, 9000.0, "Hz"),
            logknob("sq.x5", "Crossover 5", 20.0, 20_000.0, 14_000.0, "Hz"),
            pick("sq.slope", "Slope", 3.0, &SLOPE_NAMES),
            pick("sq.phase", "Phase", 1.0, &SQ_PHASES),
            knob("sq.look", "Lookahead", 0.0, 20.0, 0.0, "ms"),
            knob("sq.amount", "Dynamics amount", 0.0, 200.0, 100.0, "%"),
            knob("sq.floor", "Floor", -90.0, -30.0, -60.0, "dB"),
            logknob("sq.khp", "Key high-pass", 20.0, 500.0, 20.0, "Hz"),
            pick("sq.voice", "Voice", 0.0, &VOICE_SQUASH),
        ],
    );
    for b in 0..6 {
        let rows = squash_band(b);
        at(&mut t, sb(b, 0), &rows);
    }
    at(
        &mut t,
        W_MAG,
        &[
            knob("wear.mag", "Magnitude", 0.0, 100.0, 100.0, "%"),
            knob("wear.noise", "Noise", 0.0, 100.0, 0.0, "%"),
            knob("wear.wobble", "Wobble", 0.0, 100.0, 0.0, "%"),
            knob("wear.drive", "Drive", 0.0, 100.0, 0.0, "%"),
            knob("wear.digital", "Digital", 0.0, 100.0, 0.0, "%"),
            knob("wear.wear", "Wear", 0.0, 100.0, 0.0, "%"),
            knob("wear.tone", "Tone", -100.0, 100.0, 0.0, "%"),
            pick("wear.ntype", "Noise type", 0.0, &NOISE_TYPES),
            knob("wear.ntone", "Noise tone", -100.0, 100.0, 0.0, "%"),
            knob("wear.nfollow", "Noise follow", -100.0, 100.0, 0.0, "%"),
            pick("wear.nroute", "Noise route", 0.0, &NOISE_ROUTES),
            logknob("wear.wrate", "Wobble rate", 0.1, 8.0, 0.6, "Hz"),
            pick("wear.wsync", "Wobble sync", 0.0, &WOB_SYNC),
            knob("wear.wshape", "Wobble shape", 0.0, 100.0, 0.0, "%"),
            knob("wear.warp", "Wobble warp", -100.0, 100.0, 0.0, "%"),
            knob("wear.flutter", "Flutter", 0.0, 100.0, 25.0, "%"),
            knob("wear.wstereo", "Wobble stereo", 0.0, 100.0, 0.0, "%"),
            pick("wear.dshape", "Drive shape", 6.0, &SHAPE_NAMES),
            logknob("wear.dlow", "Focus low", 20.0, 2000.0, 20.0, "Hz"),
            logknob("wear.dhigh", "Focus high", 500.0, 20_000.0, 20_000.0, "Hz"),
            logknob("wear.srate", "Rate", 500.0, 48_000.0, 12_000.0, "Hz"),
            knob("wear.bits", "Bits", 1.0, 24.0, 12.0, "bit"),
            knob("wear.sputter", "Sputter", 0.0, 100.0, 0.0, "%"),
            knob("wear.smooth", "Smooth", 0.0, 100.0, 40.0, "%"),
            toggle("wear.filters", "Resample filters", true),
            knob("wear.jitter", "Jitter", 0.0, 100.0, 0.0, "%"),
            knob("wear.dither", "Dither", 0.0, 100.0, 0.0, "%"),
            pick("wear.tape", "Tape", 0.0, &TAPES),
            knob("wear.drops", "Dropouts", 0.0, 100.0, 0.0, "%"),
            pick("wear.dstereo", "Dropouts stereo", 0.0, &DROP_STEREO),
            knob("wear.wander", "Wander", 0.0, 100.0, 30.0, "%"),
            pick("wear.tmode", "Tone mode", 0.0, &TONE_MODES),
            logknob("wear.lowcut", "Low cut", 20.0, 1000.0, 20.0, "Hz"),
            logknob("wear.highcut", "High cut", 1000.0, 20_000.0, 20_000.0, "Hz"),
            knob("wear.width", "Width", 0.0, 200.0, 100.0, "%"),
            pick("wear.order", "Order", 0.0, &WEAR_ORDERS),
            pick("wear.voice", "Voice", 0.0, &VOICE_WEAR),
        ],
    );
    at(
        &mut t,
        T_INPUT,
        &[
            knob("tape.input", "Input", -12.0, 24.0, 0.0, "dB"),
            pick("tape.speed", "Speed", 2.0, &SPEEDS),
            pick("tape.form", "Tape", 0.0, &FORMULATIONS),
            knob("tape.console", "Console", 0.0, 100.0, 30.0, "%"),
            knob("tape.wow", "Wow", 0.0, 100.0, 0.0, "%"),
            knob("tape.hiss", "Hiss", 0.0, 100.0, 0.0, "%"),
            knob("tape.clip", "Clip", 0.0, 100.0, 0.0, "%"),
            knob("tape.bias", "Bias", -100.0, 100.0, 0.0, "%"),
            pick("tape.eq", "EQ", 0.0, &TAPE_EQ),
            knob("tape.bump", "Head bump", 0.0, 100.0, 50.0, "%"),
            knob("tape.comp", "Compression", 0.0, 100.0, 30.0, "%"),
            pick("tape.cvoice", "Console voicing", 1.0, &CONSOLE_VOICES),
            knob("tape.xtalk", "Crosstalk", 0.0, 100.0, 0.0, "%"),
            pick("tape.ctype", "Clip type", 0.0, &CLIP_TYPES),
            knob("tape.flutter", "Flutter", 0.0, 100.0, 20.0, "%"),
            knob("tape.ceiling", "Clip ceiling", -12.0, 0.0, -0.5, "dB"),
        ],
    );
    for i in 0..LFOS {
        let n = i + 1;
        at(
            &mut t,
            lfo(i, 0),
            &[
                pick(leak(format!("lfo{n}.shape")), leak(format!("LFO {n} shape")), 0.0, &LFO_SHAPES),
                logknob(leak(format!("lfo{n}.rate")), leak(format!("LFO {n} rate")), 0.01, 40.0, 1.0, "Hz"),
                pick(leak(format!("lfo{n}.sync")), leak(format!("LFO {n} sync")), 0.0, &LFO_SYNC),
                knob(leak(format!("lfo{n}.phase")), leak(format!("LFO {n} phase")), 0.0, 100.0, 0.0, "%"),
            ],
        );
    }
    for i in 0..FOLLOWERS {
        let n = i + 1;
        at(
            &mut t,
            fol(i, 0),
            &[
                pick(leak(format!("fol{n}.src")), leak(format!("Follower {n} source")), 0.0, &FOL_SRC),
                logknob(leak(format!("fol{n}.att")), leak(format!("Follower {n} attack")), 0.1, 500.0, 5.0, "ms"),
                logknob(leak(format!("fol{n}.rel")), leak(format!("Follower {n} release")), 5.0, 3000.0, 150.0, "ms"),
                knob(leak(format!("fol{n}.gain")), leak(format!("Follower {n} gain")), -24.0, 24.0, 0.0, "dB"),
            ],
        );
    }
    for i in 0..ENVS {
        let n = i + 1;
        at(
            &mut t,
            env(i, 0),
            &[
                pick(leak(format!("env{n}.trig")), leak(format!("Envelope {n} trigger")), 0.0, &ENV_TRIG),
                logknob(leak(format!("env{n}.att")), leak(format!("Envelope {n} attack")), 0.1, 2000.0, 2.0, "ms"),
                logknob(leak(format!("env{n}.dec")), leak(format!("Envelope {n} decay")), 1.0, 5000.0, 200.0, "ms"),
                knob(leak(format!("env{n}.sus")), leak(format!("Envelope {n} sustain")), 0.0, 100.0, 0.0, "%"),
                logknob(leak(format!("env{n}.rel")), leak(format!("Envelope {n} release")), 1.0, 5000.0, 150.0, "ms"),
            ],
        );
    }
    let mut mx: Vec<ParamDef> =
        (0..MACROS).map(|i| knob(leak(format!("macro{}", i + 1)), leak(format!("Macro {}", i + 1)), 0.0, 100.0, 0.0, "%")).collect();
    mx.push(knob("xy.x", "X", 0.0, 100.0, 50.0, "%"));
    mx.push(knob("xy.y", "Y", 0.0, 100.0, 50.0, "%"));
    at(&mut t, M_MACRO0, &mx);
    for i in 0..ROUTES {
        let n = i + 1;
        at(
            &mut t,
            route(i, 0),
            &[
                pick(leak(format!("mod{n}.src")), leak(format!("Mod {n} source")), 0.0, &MOD_SOURCES),
                pick(leak(format!("mod{n}.dst")), leak(format!("Mod {n} target")), 0.0, &DEST_IDS),
                knob(leak(format!("mod{n}.amt")), leak(format!("Mod {n} amount")), -100.0, 100.0, 0.0, "%"),
            ],
        );
    }
    at(&mut t, C_SAT, &classic(FxKind::Sat, "sat"));
    at(&mut t, C_MB, &classic(FxKind::Multiband, "mb"));
    at(&mut t, C_PAT, &classic(FxKind::Patina, "pat"));
    assert_eq!(t.len(), N);
    t
}

/// The table (built on first use; call it off the audio thread, `prepare` does).
pub fn table() -> &'static [ParamDef] {
    static T: OnceLock<Vec<ParamDef>> = OnceLock::new();
    T.get_or_init(build)
}

/// Rows the smoother treats as continuous (not choices).
pub fn continuous() -> &'static [bool; N] {
    static C: OnceLock<Box<[bool; N]>> = OnceLock::new();
    C.get_or_init(|| {
        let mut c = Box::new([false; N]);
        for (i, d) in table().iter().enumerate() {
            c[i] = d.options.is_none();
        }
        c
    })
}

/// Row of each [`DEST_IDS`] entry (`usize::MAX` for "none").
pub fn dest_rows() -> &'static [usize; DEST_IDS.len()] {
    static D: OnceLock<[usize; DEST_IDS.len()]> = OnceLock::new();
    D.get_or_init(|| {
        let t = table();
        let mut d = [usize::MAX; DEST_IDS.len()];
        for (i, id) in DEST_IDS.iter().enumerate().skip(1) {
            d[i] = t.iter().position(|r| r.id == *id).unwrap_or_else(|| panic!("mod target {id} is not a row"));
        }
        d
    })
}

/// Row index of `id`.
pub fn index(id: &str) -> Option<usize> {
    table().iter().position(|d| d.id == id)
}

/// The table's defaults.
pub fn defaults() -> Box<[f32; N]> {
    crate::dsp::suite::kit::values_box::<N>(table())
}
