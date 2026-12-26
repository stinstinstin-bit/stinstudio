//! Vertex's parameter table (one row per user control, order = the index constants here) and
//! the modulation matrix's source and destination lists.
//!
//! The table is long (about 840 rows) and regular, so it is built once by code from the section
//! layouts below rather than written out row by row; every row is still a plain
//! [`ParamDef`](crate::catalog::ParamDef) with a stable id. The first 8 rows are the Simple
//! face's 8 big controls (Macros 1–8).

use std::sync::OnceLock;

use crate::catalog::ParamDef;
use crate::dsp::shared::modbank::shape;
use crate::dsp::shared::wavetable::FACTORY_NAMES;

use super::super::kit::{knob, logknob, pick, toggle};

pub const N_OSC: usize = 6;
pub const N_ENV: usize = 6;
pub const N_LFO: usize = 12;
pub const N_MACRO: usize = 16;
pub const N_SLOTS: usize = 128;
pub const N_FILT: usize = 2;
pub const N_OPS: usize = 4;
pub const MAX_UNISON: usize = 16;
/// Voices that can sound at once (the polyphony row's maximum), plus fade slots for steals.
pub const MAX_VOICES: usize = 32;
pub const FADE_VOICES: usize = 4;

// ------------------------------------------------------------------ layout

/// The face: Macros 1–8 (Position, Warp, Cutoff, Resonance, Motion, Spread, Dirt, Space).
pub const FACE: usize = 0;

/// Global rows.
pub const GLOBAL: usize = 8;
pub mod g {
    pub const ENGINE: usize = 0;
    pub const VOICING: usize = 1;
    pub const POLY: usize = 2;
    pub const GLIDE: usize = 3;
    pub const GLIDE_MODE: usize = 4;
    pub const GLIDE_CURVE: usize = 5;
    pub const BEND_UP: usize = 6;
    pub const BEND_DOWN: usize = 7;
    pub const VEL_AMT: usize = 8;
    pub const VEL_CURVE: usize = 9;
    pub const QUALITY: usize = 10;
    pub const TRIM: usize = 11;
    pub const DRIFT: usize = 12;
    pub const STEAL: usize = 13;
    pub const FROUTE: usize = 14;
    pub const FFEEDBACK: usize = 15;
    pub const FLINK: usize = 16;
    pub const PAN: usize = 17;
    pub const TRANSPOSE: usize = 18;
    pub const TUNE: usize = 19;
    /// Macros 9–16.
    pub const MACRO9: usize = 20;
    pub const LEN: usize = 28;
}

/// Envelopes: the amp envelope (index 0) then mod envelopes 1–6.
pub const ENVS: usize = GLOBAL + g::LEN;
pub mod e {
    pub const DELAY: usize = 0;
    pub const ATTACK: usize = 1;
    pub const HOLD: usize = 2;
    pub const DECAY: usize = 3;
    pub const SUSTAIN: usize = 4;
    pub const RELEASE: usize = 5;
    pub const A_CURVE: usize = 6;
    pub const D_CURVE: usize = 7;
    pub const R_CURVE: usize = 8;
    pub const LEN: usize = 9;
}
pub const fn env(i: usize) -> usize {
    ENVS + i * e::LEN
}

pub const LFOS: usize = ENVS + (N_ENV + 1) * e::LEN;
pub mod l {
    pub const SHAPE: usize = 0;
    pub const RATE: usize = 1;
    pub const SYNC: usize = 2;
    pub const MODE: usize = 3;
    pub const PHASE: usize = 4;
    pub const FADE: usize = 5;
    pub const SMOOTH: usize = 6;
    pub const LEN: usize = 7;
}
pub const fn lfo(i: usize) -> usize {
    LFOS + i * l::LEN
}

pub const OSCS: usize = LFOS + N_LFO * l::LEN;
pub mod o {
    pub const ON: usize = 0;
    pub const MODE: usize = 1;
    pub const LEVEL: usize = 2;
    pub const PAN: usize = 3;
    pub const OCT: usize = 4;
    pub const SEMI: usize = 5;
    pub const FINE: usize = 6;
    pub const PHASE: usize = 7;
    pub const RAND: usize = 8;
    pub const UNISON: usize = 9;
    pub const DETUNE: usize = 10;
    pub const WIDTH: usize = 11;
    pub const BLEND: usize = 12;
    pub const UMODE: usize = 13;
    pub const POS_SPREAD: usize = 14;
    pub const TABLE: usize = 15;
    pub const POS: usize = 16;
    pub const INTERP: usize = 17;
    pub const W1: usize = 18;
    pub const W1_AMT: usize = 19;
    pub const W1_MIX: usize = 20;
    pub const W2: usize = 21;
    pub const W2_AMT: usize = 22;
    pub const W2_MIX: usize = 23;
    pub const MOD_SRC: usize = 24;
    pub const WAVE: usize = 25;
    pub const PW: usize = 26;
    pub const SYNC: usize = 27;
    pub const DRIFT: usize = 28;
    pub const ALG: usize = 29;
    pub const FM_FB: usize = 30;
    /// Operator ratios 1–4, then levels 1–4, then decays 1–4.
    pub const RATIO: usize = 31;
    pub const OP_LEVEL: usize = 35;
    pub const OP_DECAY: usize = 39;
    pub const ROUTE: usize = 43;
    pub const KEYTRACK: usize = 44;
    pub const LEN: usize = 45;
}
pub const fn osc(i: usize) -> usize {
    OSCS + i * o::LEN
}

pub const SUB: usize = OSCS + N_OSC * o::LEN;
pub mod s {
    pub const ON: usize = 0;
    pub const WAVE: usize = 1;
    pub const OCT: usize = 2;
    pub const LEVEL: usize = 3;
    pub const PAN: usize = 4;
    pub const ROUTE: usize = 5;
    pub const LEN: usize = 6;
}

pub const NOISE: usize = SUB + s::LEN;
pub mod n {
    pub const ON: usize = 0;
    pub const TYPE: usize = 1;
    pub const LEVEL: usize = 2;
    pub const COLOR: usize = 3;
    pub const PAN: usize = 4;
    pub const STEREO: usize = 5;
    pub const ROUTE: usize = 6;
    pub const LEN: usize = 7;
}

pub const FILTERS: usize = NOISE + n::LEN;
pub mod f {
    pub const ON: usize = 0;
    pub const FAMILY: usize = 1;
    pub const CTYPE: usize = 2;
    pub const SLOPE: usize = 3;
    pub const MODEL: usize = 4;
    pub const AMODE: usize = 5;
    pub const CUTOFF: usize = 6;
    pub const RES: usize = 7;
    pub const DRIVE: usize = 8;
    pub const KEYTRACK: usize = 9;
    pub const MIX: usize = 10;
    pub const PAN: usize = 11;
    pub const GAIN: usize = 12;
    pub const SCREAM: usize = 13;
    pub const LEN: usize = 14;
}
pub const fn filt(i: usize) -> usize {
    FILTERS + i * f::LEN
}

/// The Main bus (the old synth's effect chain, `poly::fx`, plus a width utility).
pub const BUS: usize = FILTERS + N_FILT * f::LEN;
pub mod b {
    pub const ON: usize = 0;
    pub const DRIVE: usize = 1;
    pub const DIM: usize = 2;
    pub const CHORUS: usize = 3;
    pub const CTYPE: usize = 4;
    pub const DELAY: usize = 5;
    pub const DTIME: usize = 6;
    pub const DFB: usize = 7;
    pub const REVERB: usize = 8;
    pub const RSIZE: usize = 9;
    pub const RTONE: usize = 10;
    pub const AIR: usize = 11;
    pub const WIDTH: usize = 12;
    pub const LEN: usize = 13;
}

pub const ARP: usize = BUS + b::LEN;
pub mod a {
    pub const MODE: usize = 0;
    pub const RATE: usize = 1;
    pub const OCT: usize = 2;
    pub const GATE: usize = 3;
    pub const SWING: usize = 4;
    pub const LEN: usize = 5;
}

pub const MATRIX: usize = ARP + a::LEN;
pub mod m {
    pub const SRC: usize = 0;
    pub const AUX: usize = 1;
    pub const DST: usize = 2;
    pub const AMT: usize = 3;
    pub const POL: usize = 4;
    pub const LEN: usize = 5;
}
pub const fn slot(i: usize) -> usize {
    MATRIX + i * m::LEN
}

// ------------------------------------------------------------------ M2 sections (appended)
//
// Every M2 row comes after M1's rows (the matrix grew from 64 to 128 slots at its end), and
// every M2 default changes nothing, so M1 patches keep their sound bit for bit.

/// Voice-level M2 rows: the Acid voice, the voice sub split, the note module pick, the key.
pub const VOICE2: usize = MATRIX + N_SLOTS * m::LEN;
pub mod v2 {
    pub const ACID: usize = 0;
    pub const ACCENT: usize = 1;
    pub const ACC_THRESH: usize = 2;
    pub const SLIDE: usize = 3;
    pub const DECAY: usize = 4;
    pub const ACC_DECAY: usize = 5;
    pub const ENVMOD: usize = 6;
    pub const SWEEP: usize = 7;
    pub const DRAIN: usize = 8;
    pub const TAIL: usize = 9;
    pub const MUFFLER: usize = 10;
    pub const FFM: usize = 11;
    pub const VSPLIT: usize = 12;
    pub const VSPLIT_HZ: usize = 13;
    pub const NOTE_MODE: usize = 14;
    pub const BUS_ROUTE: usize = 15;
    pub const KEY_ROOT: usize = 16;
    pub const KEY_SCALE: usize = 17;
    pub const LEN: usize = 18;
}

/// The Acid note module: a 16–64 step line (note as a scale degree, octave, kind, accent,
/// slide, gate, chance per step).
pub const ACIDSEQ: usize = VOICE2 + v2::LEN;
pub const ACID_STEPS: usize = 64;
pub mod q {
    pub const LENGTH: usize = 0;
    pub const RATE: usize = 1;
    pub const SWING: usize = 2;
    pub const TRANSPOSE: usize = 3;
    pub const BASE: usize = 4;
    pub const PATTERN: usize = 5;
    pub const CHAIN: usize = 6;
    pub const STEPS: usize = 7;
    pub const S_DEG: usize = 0;
    pub const S_OCT: usize = 1;
    pub const S_KIND: usize = 2;
    pub const S_ACC: usize = 3;
    pub const S_SLIDE: usize = 4;
    pub const S_GATE: usize = 5;
    pub const S_CHANCE: usize = 6;
    pub const S_LEN: usize = 7;
    pub const LEN: usize = STEPS + super::ACID_STEPS * S_LEN;
}
pub const fn acid_step(i: usize, k: usize) -> usize {
    ACIDSEQ + q::STEPS + i * q::S_LEN + k
}

/// The Steps note module: 16 steps that replay the held keys (on, transpose, velocity, gate,
/// chance).
pub const NSTEPS: usize = ACIDSEQ + q::LEN;
pub const N_NSTEPS: usize = 16;
pub mod ns {
    pub const LENGTH: usize = 0;
    pub const RATE: usize = 1;
    pub const SWING: usize = 2;
    pub const STEPS: usize = 3;
    pub const S_ON: usize = 0;
    pub const S_SEMI: usize = 1;
    pub const S_VEL: usize = 2;
    pub const S_GATE: usize = 3;
    pub const S_CHANCE: usize = 4;
    pub const S_LEN: usize = 5;
    pub const LEN: usize = STEPS + super::N_NSTEPS * S_LEN;
}
pub const fn nstep(i: usize, k: usize) -> usize {
    NSTEPS + ns::STEPS + i * ns::S_LEN + k
}

/// Steps lanes: 8 stepped modulation sources, each with its own length (polyrhythms), rate,
/// glide and chance.
pub const LANES: usize = NSTEPS + ns::LEN;
pub const N_LANES: usize = 8;
pub const LANE_STEPS: usize = 16;
pub mod ln {
    pub const LENGTH: usize = 0;
    pub const RATE: usize = 1;
    pub const SMOOTH: usize = 2;
    pub const CHANCE: usize = 3;
    pub const VALUES: usize = 4;
    pub const LEN: usize = VALUES + super::LANE_STEPS;
}
pub const fn lane(i: usize) -> usize {
    LANES + i * ln::LEN
}

/// Chord memory and Strum.
pub const CHORD: usize = LANES + N_LANES * ln::LEN;
pub const CHORD_NOTES: usize = 6;
pub mod ch {
    pub const TYPE: usize = 0;
    pub const VOICING: usize = 1;
    pub const LEAD: usize = 2;
    pub const IN_KEY: usize = 3;
    pub const STRUM: usize = 4;
    pub const DIR: usize = 5;
    pub const TILT: usize = 6;
    pub const HUMANIZE: usize = 7;
    /// Custom chord: 6 intervals (−25 = unused).
    pub const CUSTOM: usize = 8;
    pub const LEN: usize = CUSTOM + super::CHORD_NOTES;
}

/// Gesture lanes: 8 drawn modulation shapes, picked by keyswitches.
pub const GESTURE: usize = CHORD + ch::LEN;
pub const N_GESTURES: usize = 8;
pub const GESTURE_POINTS: usize = 16;
pub mod gs {
    pub const ON: usize = 0;
    pub const LENGTH: usize = 1;
    pub const KEY_LOW: usize = 2;
    pub const SMOOTH: usize = 3;
    pub const POINTS: usize = 4;
    pub const LEN: usize = POINTS + super::N_GESTURES * super::GESTURE_POINTS;
}
pub const fn gesture_point(g: usize, k: usize) -> usize {
    GESTURE + gs::POINTS + g * GESTURE_POINTS + k
}

/// Buses A and B: a send from the voices, a band split, 10 module slots, a return level.
pub const BUSES: usize = GESTURE + gs::LEN;
pub const N_BUSES: usize = 2;
pub const BUS_SLOTS: usize = 10;
pub mod bx {
    pub const SEND: usize = 0;
    pub const LEVEL: usize = 1;
    pub const SPLIT: usize = 2;
    pub const SPLIT_HZ: usize = 3;
    pub const SLOTS: usize = 4;
    pub const S_TYPE: usize = 0;
    pub const S_A: usize = 1;
    pub const S_B: usize = 2;
    pub const S_MIX: usize = 3;
    pub const S_LEN: usize = 4;
    pub const LEN: usize = SLOTS + super::BUS_SLOTS * S_LEN;
}
pub const fn busx(i: usize) -> usize {
    BUSES + i * bx::LEN
}
pub const fn bus_slot(i: usize, s: usize, k: usize) -> usize {
    busx(i) + bx::SLOTS + s * bx::S_LEN + k
}

/// Per filter, the M2 families' rows.
pub const FILT2: usize = BUSES + N_BUSES * bx::LEN;
pub const DRAW_BANDS: usize = 8;
pub mod f2 {
    pub const MORPH: usize = 0;
    pub const COMB: usize = 1;
    pub const FORMANT: usize = 2;
    pub const CHAR: usize = 3;
    pub const CLUSTER: usize = 4;
    pub const EQ: usize = 5;
    pub const X: usize = 6;
    pub const Y: usize = 7;
    pub const DRAW: usize = 8;
    pub const LEN: usize = DRAW + super::DRAW_BANDS;
}
pub const fn filt2(i: usize) -> usize {
    FILT2 + i * f2::LEN
}

/// Per oscillator, the M2 modes' rows.
pub const OSC2: usize = FILT2 + N_FILT * f2::LEN;
pub mod o2 {
    /// Mode controls 1–3 (their meaning depends on the mode).
    pub const M1: usize = 0;
    pub const M2: usize = 1;
    pub const M3: usize = 2;
    pub const SHAPE: usize = 3;
    pub const PHYS: usize = 4;
    pub const SPEC: usize = 5;
    pub const SOURCE: usize = 6;
    pub const LOOP: usize = 7;
    pub const SLICES: usize = 8;
    pub const WINDOW: usize = 9;
    pub const DIR: usize = 10;
    pub const LEN: usize = 11;
}
pub const fn osc2(i: usize) -> usize {
    OSC2 + i * o2::LEN
}

/// The Clips module: which of the 12 clips plays.
pub const CLIPS: usize = OSC2 + N_OSC * o2::LEN;
pub mod cl {
    pub const SLOT: usize = 0;
    pub const LEN: usize = 1;
}

/// Rows in the table.
/// M3 rows (appended; every default changes nothing): MPE, tuning, Layers and Morph, the
/// Input mode's gain.
pub const M3: usize = CLIPS + cl::LEN;
pub mod m3 {
    pub const MPE: usize = 0;
    pub const MPE_ZONE: usize = 1;
    pub const MPE_CHANNELS: usize = 2;
    pub const MPE_BEND: usize = 3;
    pub const TUNING: usize = 4;
    pub const TUNING_AMT: usize = 5;
    pub const LAYER_MODE: usize = 6;
    pub const LAYER_SPLIT: usize = 7;
    pub const LAYER_VEL: usize = 8;
    pub const LAYER_CHAN: usize = 9;
    pub const LAYER_A_LEVEL: usize = 10;
    pub const LAYER_B_LEVEL: usize = 11;
    pub const MORPH: usize = 12;
    pub const NOTE_FEED: usize = 13;
    pub const INPUT_GAIN: usize = 14;
    /// Suite slots 1–3: place, then mix (see `suite_slot`).
    pub const SUITE: usize = 15;
    /// Suite slots 1–3: the suite engine each one hosts ([`super::SUITE_ENGINES`]).
    pub const SUITE_ENGINE: usize = SUITE + 2 * 3;
    pub const LEN: usize = SUITE_ENGINE + 3;
}

pub const COUNT: usize = M3 + m3::LEN;

// ------------------------------------------------------------------ choices

pub const ENGINES: &[&str] = &["Full", "Classic"];
pub const MPE_ZONES: &[&str] = &["Lower", "Upper"];
pub const TUNINGS: &[&str] = &["Equal", "Loaded table", "Just", "Pythagorean", "Meantone", "Werckmeister III", "Septimal"];
pub const LAYER_MODES: &[&str] = &["Single", "Split", "Stack", "Velocity", "Channel", "Morph"];
pub const SUITE_PLACES: &[&str] = &["Off", "Main", "Bus A", "Bus B"];
/// What a Suite slot hosts: nothing, or one of the suite's own engines at its default sound.
pub const SUITE_ENGINES: &[&str] = &["None", "Forge", "Expanse", "Contour", "Gyre"];
pub const VOICINGS: &[&str] = &["Poly", "Mono", "Legato"];
pub const GLIDE_MODES: &[&str] = &["Always", "Legato"];
pub const GLIDE_CURVES: &[&str] = &["Exponential", "Linear"];
pub const QUALITIES: &[&str] = &["Eco", "Quality", "High"];
pub const STEALS: &[&str] = &["Oldest", "Quietest"];
pub const FROUTES: &[&str] = &["Serial", "Parallel", "Split", "Feedback"];
pub const LFO_SYNCS: &[&str] = &[
    "Hz", "8/1", "4/1", "2/1", "1/1", "1/2", "1/4", "1/8", "1/16", "1/32", "1/2T", "1/4T", "1/8T", "1/16T", "1/2D", "1/4D", "1/8D", "1/16D",
];
/// Beats per cycle of each [`LFO_SYNCS`] entry (0 = free).
pub const LFO_SYNC_BEATS: [f32; 18] =
    [0.0, 32.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 4.0 / 3.0, 2.0 / 3.0, 1.0 / 3.0, 1.0 / 6.0, 3.0, 1.5, 0.75, 0.375];
pub const LFO_MODES: &[&str] = &["Global", "Voice", "Retrigger", "One shot"];
/// Oscillator modes (indices kept stable; Input joins in M3).
pub const OSC_MODES: &[&str] =
    &["Wavetable", "Analog", "FM", "Sample", "Multisample", "Granular", "Spectral", "Physical", "Additive", "Shape", "Input"];
pub const UNISON_MODES: &[&str] = &["Linear", "Super", "Stack", "Fifths", "Chord"];
pub const INTERPS: &[&str] = &["Linear", "Stepped"];
pub const WARPS: &[&str] = &[
    "Off", "Sync", "Window", "Bend +", "Bend -", "Pulse", "Asym +", "Asym -", "Flip", "Mirror", "Quantize", "Remap", "Fold", "Squeeze",
    "PD", "FM", "PM", "AM", "RM",
];
pub const MOD_SRCS: &[&str] = &["Osc A", "Osc B", "Osc C", "Osc D", "Osc E", "Osc F", "Sub", "Noise"];
pub const WAVES: &[&str] = &["Saw", "Square", "Pulse", "Triangle", "Sine", "Acid square"];
pub const ALGS: &[&str] = &[
    "4>3>2>1",
    "3+4>2>1",
    "4>3, 2>1",
    "2+3+4>1",
    "2>1, 4>3",
    "4>1+2+3",
    "3>2>1, 4",
    "2>1, 3, 4",
    "4>2>1, 4>3",
    "4>2+3>1",
    "4>1+2, 3",
    "1+2+3+4",
];
pub const ROUTES: &[&str] = &["Filter 1", "Filter 2", "Both", "Direct"];
pub const SUB_WAVES: &[&str] = &["Sine", "Triangle", "Square", "Saw"];
pub const SUB_OCTS: &[&str] = &["-2", "-1", "0"];
pub const NOISES: &[&str] = &["White", "Pink", "Brown", "Crackle", "Digital"];
pub const FAMILIES: &[&str] = &["Clean", "Analog", "Morph", "Comb", "Formant", "Character", "Cluster", "EQ", "Drawn"];
pub const CTYPES: &[&str] = &["Low pass", "High pass", "Band pass", "Notch", "Peak", "All pass"];
pub const SLOPES: &[&str] = &["6 dB", "12 dB", "24 dB", "36 dB", "48 dB"];
pub const MODELS: &[&str] = &["Ladder", "Cascade", "Bite", "Diode", "Acid", "State", "Dirty"];
pub const AMODES: &[&str] = &["LP 12", "LP 24", "Band pass", "High pass", "Notch"];
pub const CHORUSES: &[&str] = &["Classic", "Juno", "Ensemble"];
pub const DELAY_TIMES: &[&str] = &["1/16", "1/8T", "1/8", "1/8D", "1/4", "1/4D", "1/2"];
pub const ARP_MODES: &[&str] = &["Off", "Up", "Down", "Up/Down", "Random", "Sparkle", "As played"];
pub const ARP_RATES: &[&str] = &["1/4", "1/8", "1/8D", "1/8T", "1/16", "1/16T", "1/32"];
pub const ARP_BEATS: [f64; 7] = [1.0, 0.5, 0.75, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125];
pub const ARP_OCTS: &[&str] = &["1 oct", "2 oct", "3 oct", "4 oct"];
pub const POLARITIES: &[&str] = &["Normal", "Bipolar", "Unipolar"];
pub const NOTE_MODES: &[&str] = &["Arp", "Steps", "Acid", "Clips", "Chord", "Strum"];
pub const BUS_ROUTES: &[&str] = &["Parallel", "A into B"];
pub const KEYS: &[&str] = &["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub const SCALES: &[&str] = &[
    "Chromatic",
    "Major",
    "Minor",
    "Dorian",
    "Phrygian",
    "Lydian",
    "Mixolydian",
    "Harmonic minor",
    "Melodic minor",
    "Minor pentatonic",
    "Major pentatonic",
    "Blues",
];
/// Semitones of each [`SCALES`] entry's degrees.
pub const SCALE_STEPS: [&[i32]; 12] = [
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    &[0, 2, 4, 5, 7, 9, 11],
    &[0, 2, 3, 5, 7, 8, 10],
    &[0, 2, 3, 5, 7, 9, 10],
    &[0, 1, 3, 5, 7, 8, 10],
    &[0, 2, 4, 6, 7, 9, 11],
    &[0, 2, 4, 5, 7, 9, 10],
    &[0, 2, 3, 5, 7, 8, 11],
    &[0, 2, 3, 5, 7, 9, 11],
    &[0, 3, 5, 7, 10],
    &[0, 2, 4, 7, 9],
    &[0, 3, 5, 6, 7, 10],
];
pub const STEP_RATES: &[&str] = &["1/4", "1/8", "1/8D", "1/8T", "1/16", "1/16T", "1/32"];
pub const STEP_KINDS: &[&str] = &["Note", "Rest", "Tie"];
pub const LANE_RATES: &[&str] = &["1/1", "1/2", "1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32"];
pub const LANE_BEATS: [f64; 8] = [4.0, 2.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125];
pub const CHORD_TYPES: &[&str] =
    &["Major", "Minor", "7", "Minor 7", "Major 7", "Sus 2", "Sus 4", "Add 9", "Minor 9", "Power", "Octaves", "Minor 11", "Custom"];
pub const CHORD_VOICINGS: &[&str] = &["Close", "Open", "Drop 2", "Spread"];
pub const STRUM_DIRS: &[&str] = &["Up", "Down", "Alternate", "Random"];
pub const GESTURE_LENGTHS: &[&str] = &["1/4", "1/2", "1 bar", "2 bars", "4 bars"];
pub const GESTURE_BEATS: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
pub const SPLITS: &[&str] = &["Full", "Low band", "High band", "Mid", "Side"];
pub const MODULES: &[&str] = &[
    "Off",
    "Drive",
    "Crush",
    "Low pass",
    "High pass",
    "Band pass",
    "Tilt EQ",
    "Comb",
    "Chorus",
    "Phaser",
    "Delay",
    "Reverb",
    "Width",
    "Squash",
    "Gain",
];
/// Sample, Granular and Spectral sources: the oscillator's table, the loaded sample, or one of
/// the code-made factory samples.
pub const SOURCES: &[&str] = &["Table", "Loaded sample", "Breath", "Vox", "Pluck", "Metal", "Noise sweep"];
pub const MORPHS: &[&str] = &["LP-BP-HP", "XY"];
pub const COMBS: &[&str] = &["Comb +", "Comb -", "Distorted comb", "Flanger", "Phaser"];
pub const FORMANTS: &[&str] = &["Vowel", "Vowel bright", "Throat"];
pub const CHARS: &[&str] = &["Ring", "Sample and hold", "Lo-fi", "DJ isolator", "Scream", "Diffusor", "Add bass"];
pub const CLUSTERS: &[&str] = &["Cluster 4", "Cluster 8", "Cluster spread"];
pub const EQS: &[&str] = &["Low shelf", "High shelf", "Tilt", "Bell"];
pub const SHAPE_MODELS: &[&str] = &["Chord", "Swarm", "Vowel", "Pluck", "Bell", "Alias", "Organ"];
pub const PHYS_MODELS: &[&str] = &["String", "Bar", "Plate", "Membrane", "Tube"];
pub const ADD_SPECS: &[&str] = &["Saw", "Square", "Triangle", "Organ", "Comb", "Formant"];
pub const LOOPS: &[&str] = &["Off", "Forward", "Ping-pong"];
pub const WINDOWS: &[&str] = &["Hann", "Gauss", "Triangle", "Tukey", "Decay"];
pub const DIRS: &[&str] = &["Forward", "Reverse", "Random"];

// ------------------------------------------------------------------ matrix sources

pub mod src {
    use super::{N_ENV, N_LFO};
    pub const OFF: usize = 0;
    /// Mod envelopes 1–6.
    pub const ENV1: usize = 1;
    pub const AMP_ENV: usize = ENV1 + N_ENV;
    pub const LFO1: usize = AMP_ENV + 1;
    pub const VELOCITY: usize = LFO1 + N_LFO;
    pub const NOTE: usize = VELOCITY + 1;
    pub const WHEEL: usize = NOTE + 1;
    pub const BEND: usize = WHEEL + 1;
    pub const RANDOM: usize = BEND + 1;
    pub const ALTERNATE: usize = RANDOM + 1;
    pub const GATE: usize = ALTERNATE + 1;
    pub const CC2: usize = GATE + 1;
    pub const CC4: usize = CC2 + 1;
    pub const CC11: usize = CC4 + 1;
    pub const CC74: usize = CC11 + 1;
    pub const MACRO1: usize = CC74 + 1;
    // M2 sources (appended)
    /// The Acid voice's filter envelope, the note's accent (0/1) and the accent sweep.
    pub const ACID_ENV: usize = MACRO1 + super::N_MACRO;
    pub const ACCENT: usize = ACID_ENV + 1;
    pub const SWEEP: usize = ACCENT + 1;
    /// Steps lanes 1–8 (−1..1).
    pub const STEPS1: usize = SWEEP + 1;
    /// The Gesture lane playing (−1..1).
    pub const GESTURE: usize = STEPS1 + super::N_LANES;
    // M3 sources (appended): per-note expression (MPE or poly aftertouch) and channel pressure
    /// Per-note pressure (0..1).
    pub const PRESSURE: usize = GESTURE + 1;
    /// Per-note timbre, MPE's CC 74 (0..1).
    pub const TIMBRE: usize = PRESSURE + 1;
    /// Per-note pitch bend (−1..1 of the MPE bend range).
    pub const NOTE_BEND: usize = TIMBRE + 1;
    /// The note's release velocity (0..1, after its note-off).
    pub const REL_VEL: usize = NOTE_BEND + 1;
    /// Channel pressure (aftertouch for the whole instrument, 0..1).
    pub const AFTERTOUCH: usize = REL_VEL + 1;
    pub const COUNT: usize = AFTERTOUCH + 1;
}

/// Whether source `s` is bipolar by nature (−1..1): LFOs and the pitch bend.
pub fn src_bipolar(s: usize) -> bool {
    (src::LFO1..src::LFO1 + N_LFO).contains(&s) || s == src::BEND || (src::STEPS1..=src::GESTURE).contains(&s) || s == src::NOTE_BEND
}

// ------------------------------------------------------------------ matrix destinations

pub mod dst {
    use super::N_LFO;
    pub const NONE: usize = 0;
    pub const PITCH: usize = 1;
    pub const FINE: usize = 2;
    pub const AMP: usize = 3;
    pub const PAN: usize = 4;
    /// Filter 1: cutoff, resonance, drive, mix, pan; then Filter 2.
    pub const F1: usize = 5;
    pub const F_LEN: usize = 5;
    pub const FCUT: usize = 0;
    pub const FRES: usize = 1;
    pub const FDRIVE: usize = 2;
    pub const FMIX: usize = 3;
    pub const FPAN: usize = 4;
    pub const FFEEDBACK: usize = F1 + 2 * F_LEN;
    pub const SUB_LEVEL: usize = FFEEDBACK + 1;
    pub const NOISE_LEVEL: usize = SUB_LEVEL + 1;
    pub const NOISE_COLOR: usize = NOISE_LEVEL + 1;
    /// Global-only destinations (the bus): evaluated once per control step.
    pub const BUS_DRIVE: usize = NOISE_COLOR + 1;
    pub const BUS_DIM: usize = BUS_DRIVE + 1;
    pub const BUS_CHORUS: usize = BUS_DIM + 1;
    pub const BUS_DELAY: usize = BUS_CHORUS + 1;
    pub const BUS_REVERB: usize = BUS_DELAY + 1;
    pub const BUS_WIDTH: usize = BUS_REVERB + 1;
    pub const LFO_RATE: usize = BUS_WIDTH + 1;
    /// Per oscillator: [`O_LEN`] destinations each.
    pub const OSC: usize = LFO_RATE + N_LFO;
    pub const O_PITCH: usize = 0;
    pub const O_FINE: usize = 1;
    pub const O_LEVEL: usize = 2;
    pub const O_PAN: usize = 3;
    pub const O_POS: usize = 4;
    pub const O_WARP1: usize = 5;
    pub const O_WARP2: usize = 6;
    pub const O_PW: usize = 7;
    pub const O_DETUNE: usize = 8;
    pub const O_WIDTH: usize = 9;
    pub const O_SYNC: usize = 10;
    pub const O_FM: usize = 11;
    pub const O_FB: usize = 12;
    pub const O_LEN: usize = 13;
    // M2 destinations (appended)
    /// Buses A and B: send and return level (instrument-wide).
    pub const BUSA_SEND: usize = OSC + super::N_OSC * O_LEN;
    pub const BUSB_SEND: usize = BUSA_SEND + 1;
    pub const BUSA_LEVEL: usize = BUSB_SEND + 1;
    pub const BUSB_LEVEL: usize = BUSA_LEVEL + 1;
    /// Per filter: the M2 families' X control.
    pub const F1X: usize = BUSB_LEVEL + 1;
    /// Per oscillator: mode controls 1–3.
    pub const OSC2: usize = F1X + super::N_FILT;
    /// The Acid voice: env mod (+0..1), decay (×8 per unit) and accent (+0..1), per voice.
    pub const ACID_ENVMOD: usize = OSC2 + super::N_OSC * 3;
    pub const ACID_DECAY: usize = ACID_ENVMOD + 1;
    pub const ACID_ACCENT: usize = ACID_DECAY + 1;
    pub const COUNT: usize = ACID_ACCENT + 1;

    pub const fn osc2(i: usize, k: usize) -> usize {
        OSC2 + i * 3 + k
    }

    pub const fn osc(i: usize, d: usize) -> usize {
        OSC + i * O_LEN + d
    }
    pub const fn filt(i: usize, d: usize) -> usize {
        F1 + i * F_LEN + d
    }
}

/// How far a full-scale (100 %) route moves destination `d`, in its own unit: semitones for
/// pitch, octaves for cutoffs and LFO rates, 0..1 fractions for levels and amounts.
pub fn dst_scale(d: usize) -> f32 {
    use dst::*;
    match d {
        PITCH => 48.0,
        FINE => 1.0,
        x if (F1..F1 + 2 * F_LEN).contains(&x) && (x - F1) % F_LEN == FCUT => 10.0,
        x if (LFO_RATE..LFO_RATE + N_LFO).contains(&x) => 4.0,
        x if (OSC..BUSA_SEND).contains(&x) => match (x - OSC) % O_LEN {
            O_PITCH => 48.0,
            O_FINE => 1.0,
            O_SYNC => 15.0,
            O_DETUNE => 100.0,
            _ => 1.0,
        },
        _ => 1.0,
    }
}

/// Whether `d` is evaluated once for the whole instrument rather than per voice.
pub fn dst_global(d: usize) -> bool {
    (dst::BUS_DRIVE..=dst::BUS_WIDTH).contains(&d) || (dst::BUSA_SEND..=dst::BUSB_LEVEL).contains(&d)
}

// ------------------------------------------------------------------ the table

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn leak_list(v: Vec<String>) -> &'static [&'static str] {
    Box::leak(v.into_iter().map(leak).collect::<Vec<_>>().into_boxed_slice())
}

/// Matrix source names (index = [`src`] constant).
pub fn src_names() -> &'static [&'static str] {
    static N: OnceLock<&'static [&'static str]> = OnceLock::new();
    N.get_or_init(|| {
        let mut v = vec!["Off".to_string()];
        v.extend((1..=N_ENV).map(|i| format!("Env {i}")));
        v.push("Amp env".into());
        v.extend((1..=N_LFO).map(|i| format!("LFO {i}")));
        for s in [
            "Velocity",
            "Note",
            "Mod wheel",
            "Pitch bend",
            "Random",
            "Alternate",
            "Gate",
            "Breath (CC 2)",
            "Foot (CC 4)",
            "Expression (CC 11)",
            "Brightness (CC 74)",
        ] {
            v.push(s.into());
        }
        v.extend((1..=N_MACRO).map(|i| format!("Macro {i}")));
        for s in ["Acid envelope", "Accent", "Accent sweep"] {
            v.push(s.into());
        }
        v.extend((1..=N_LANES).map(|i| format!("Steps lane {i}")));
        v.push("Gesture".into());
        for s in ["Pressure", "Timbre", "Note bend", "Release velocity", "Aftertouch"] {
            v.push(s.into());
        }
        assert_eq!(v.len(), src::COUNT);
        leak_list(v)
    })
}

/// Matrix destination names (index = [`dst`] constant).
pub fn dst_names() -> &'static [&'static str] {
    static N: OnceLock<&'static [&'static str]> = OnceLock::new();
    N.get_or_init(|| {
        let mut v: Vec<String> = ["None", "Pitch", "Fine pitch", "Amp level", "Pan"].iter().map(|s| s.to_string()).collect();
        for i in 1..=N_FILT {
            for p in ["cutoff", "resonance", "drive", "mix", "pan"] {
                v.push(format!("Filter {i} {p}"));
            }
        }
        for s in [
            "Filter feedback",
            "Sub level",
            "Noise level",
            "Noise color",
            "Bus drive",
            "Bus dimension",
            "Bus chorus",
            "Bus delay",
            "Bus reverb",
            "Width",
        ] {
            v.push(s.into());
        }
        v.extend((1..=N_LFO).map(|i| format!("LFO {i} rate")));
        for i in 0..N_OSC {
            let o = (b'A' + i as u8) as char;
            for p in [
                "pitch",
                "fine",
                "level",
                "pan",
                "position",
                "warp 1",
                "warp 2",
                "pulse width",
                "detune",
                "width",
                "sync",
                "FM",
                "feedback",
            ] {
                v.push(format!("Osc {o} {p}"));
            }
        }
        for s in ["Bus A send", "Bus B send", "Bus A level", "Bus B level"] {
            v.push(s.into());
        }
        v.extend((1..=N_FILT).map(|i| format!("Filter {i} X")));
        for i in 0..N_OSC {
            let o = (b'A' + i as u8) as char;
            v.extend((1..=3).map(|k| format!("Osc {o} mode control {k}")));
        }
        for s in ["Acid env mod", "Acid decay", "Acid accent"] {
            v.push(s.into());
        }
        assert_eq!(v.len(), dst::COUNT);
        leak_list(v)
    })
}

/// Wavetable choices for an oscillator (the factory tables; user tables join later).
pub const TABLES: &[&str] = &FACTORY_NAMES;
/// Table choices: the factory tables, then the 8 user tables (`table_edit::UserTables`).
pub fn table_names() -> &'static [&'static str] {
    static N: OnceLock<&'static [&'static str]> = OnceLock::new();
    N.get_or_init(|| {
        let mut v: Vec<String> = FACTORY_NAMES.iter().map(|s| s.to_string()).collect();
        v.extend((1..=8).map(|i| format!("User {i}")));
        leak_list(v)
    })
}

/// Every row of the table, built once.
pub fn params() -> &'static [ParamDef] {
    static P: OnceLock<Vec<ParamDef>> = OnceLock::new();
    P.get_or_init(build)
}

fn build() -> Vec<ParamDef> {
    let mut v: Vec<ParamDef> = Vec::with_capacity(COUNT);
    let mut push = |at: usize, d: ParamDef| {
        assert_eq!(v.len(), at, "row {} out of place", d.id);
        v.push(d);
    };
    // the face
    let face: [(&str, &str, f64); 8] = [
        ("position", "Position", 0.0),
        ("warp", "Warp", 0.0),
        ("cutoff", "Cutoff", 100.0),
        ("resonance", "Resonance", 10.0),
        ("motion", "Motion", 0.0),
        ("spread", "Spread", 25.0),
        ("dirt", "Dirt", 0.0),
        ("space", "Space", 15.0),
    ];
    for (i, (id, label, def)) in face.iter().enumerate() {
        push(FACE + i, knob(id, label, 0.0, 100.0, *def, "%"));
    }
    // global
    push(GLOBAL + g::ENGINE, pick("engine", "Engine", 0.0, ENGINES));
    push(GLOBAL + g::VOICING, pick("voicing", "Voicing", 0.0, VOICINGS));
    push(GLOBAL + g::POLY, knob("voices", "Voices", 1.0, MAX_VOICES as f64, 16.0, ""));
    push(GLOBAL + g::GLIDE, knob("glide", "Glide", 0.0, 2000.0, 0.0, "ms"));
    push(GLOBAL + g::GLIDE_MODE, pick("glide_mode", "Glide mode", 0.0, GLIDE_MODES));
    push(GLOBAL + g::GLIDE_CURVE, pick("glide_curve", "Glide curve", 0.0, GLIDE_CURVES));
    push(GLOBAL + g::BEND_UP, knob("bend_up", "Bend up", 0.0, 48.0, 2.0, "st"));
    push(GLOBAL + g::BEND_DOWN, knob("bend_down", "Bend down", 0.0, 48.0, 2.0, "st"));
    push(GLOBAL + g::VEL_AMT, knob("vel_amt", "Velocity", 0.0, 100.0, 60.0, "%"));
    push(GLOBAL + g::VEL_CURVE, knob("vel_curve", "Velocity curve", -100.0, 100.0, 0.0, "%"));
    push(GLOBAL + g::QUALITY, pick("quality", "Quality", 1.0, QUALITIES));
    push(GLOBAL + g::TRIM, knob("trim", "Trim", -30.0, 12.0, 0.0, "dB"));
    push(GLOBAL + g::DRIFT, knob("drift", "Drift", 0.0, 100.0, 0.0, "%"));
    push(GLOBAL + g::STEAL, pick("steal", "Steal", 0.0, STEALS));
    push(GLOBAL + g::FROUTE, pick("filter_route", "Filter routing", 0.0, FROUTES));
    push(GLOBAL + g::FFEEDBACK, knob("filter_feedback", "Filter feedback", 0.0, 100.0, 0.0, "%"));
    push(GLOBAL + g::FLINK, toggle("filter_link", "Link cutoffs", false));
    push(GLOBAL + g::PAN, knob("pan", "Pan", -100.0, 100.0, 0.0, "%"));
    push(GLOBAL + g::TRANSPOSE, knob("transpose", "Transpose", -48.0, 48.0, 0.0, "st"));
    push(GLOBAL + g::TUNE, knob("tune", "Tune", -100.0, 100.0, 0.0, "ct"));
    for i in 0..8 {
        push(GLOBAL + g::MACRO9 + i, knob(leak(format!("macro{}", i + 9)), leak(format!("Macro {}", i + 9)), 0.0, 100.0, 0.0, "%"));
    }
    // envelopes
    for i in 0..=N_ENV {
        let (pre, name) = if i == 0 { ("amp".to_string(), "Amp".to_string()) } else { (format!("env{i}"), format!("Env {i}")) };
        let id = |p: &str| leak(format!("{pre}_{p}"));
        let lb = |p: &str| leak(format!("{name} {p}"));
        let base = env(i);
        let (a, d, s, r) = if i == 0 { (2.0, 300.0, 100.0, 120.0) } else { (2.0, 400.0, 0.0, 300.0) };
        push(base + e::DELAY, knob(id("delay"), lb("delay"), 0.0, 4000.0, 0.0, "ms"));
        push(base + e::ATTACK, logknob(id("attack"), lb("attack"), 0.1, 20_000.0, a, "ms"));
        push(base + e::HOLD, knob(id("hold"), lb("hold"), 0.0, 4000.0, 0.0, "ms"));
        push(base + e::DECAY, logknob(id("decay"), lb("decay"), 1.0, 30_000.0, d, "ms"));
        push(base + e::SUSTAIN, knob(id("sustain"), lb("sustain"), 0.0, 100.0, s, "%"));
        push(base + e::RELEASE, logknob(id("release"), lb("release"), 1.0, 30_000.0, r, "ms"));
        push(base + e::A_CURVE, knob(id("acurve"), lb("attack curve"), -100.0, 100.0, 0.0, "%"));
        push(base + e::D_CURVE, knob(id("dcurve"), lb("decay curve"), -100.0, 100.0, 60.0, "%"));
        push(base + e::R_CURVE, knob(id("rcurve"), lb("release curve"), -100.0, 100.0, 60.0, "%"));
    }
    // LFOs
    for i in 0..N_LFO {
        let id = |p: &str| leak(format!("lfo{}_{p}", i + 1));
        let lb = |p: &str| leak(format!("LFO {} {p}", i + 1));
        let base = lfo(i);
        push(base + l::SHAPE, pick(id("shape"), lb("shape"), 0.0, &shape::NAMES));
        push(base + l::RATE, logknob(id("rate"), lb("rate"), 0.01, 2000.0, 2.0, "Hz"));
        push(base + l::SYNC, pick(id("sync"), lb("sync"), 0.0, LFO_SYNCS));
        push(base + l::MODE, pick(id("mode"), lb("mode"), 2.0, LFO_MODES));
        push(base + l::PHASE, knob(id("phase"), lb("phase"), 0.0, 360.0, 0.0, "°"));
        push(base + l::FADE, knob(id("fade"), lb("fade in"), 0.0, 10_000.0, 0.0, "ms"));
        push(base + l::SMOOTH, knob(id("smooth"), lb("smooth"), 0.0, 100.0, 0.0, "%"));
    }
    // oscillators
    for i in 0..N_OSC {
        let c = (b'a' + i as u8) as char;
        let cu = (b'A' + i as u8) as char;
        let id = |p: &str| leak(format!("osc{c}_{p}"));
        let lb = |p: &str| leak(format!("Osc {cu} {p}"));
        let base = osc(i);
        push(base + o::ON, toggle(id("on"), lb("on"), i == 0));
        push(base + o::MODE, pick(id("mode"), lb("mode"), 0.0, OSC_MODES));
        push(base + o::LEVEL, knob(id("level"), lb("level"), 0.0, 100.0, if i == 0 { 75.0 } else { 0.0 }, "%"));
        push(base + o::PAN, knob(id("pan"), lb("pan"), -100.0, 100.0, 0.0, "%"));
        push(base + o::OCT, knob(id("oct"), lb("octave"), -4.0, 4.0, 0.0, ""));
        push(base + o::SEMI, knob(id("semi"), lb("semitones"), -24.0, 24.0, 0.0, "st"));
        push(base + o::FINE, knob(id("fine"), lb("fine"), -100.0, 100.0, 0.0, "ct"));
        push(base + o::PHASE, knob(id("phase"), lb("phase"), 0.0, 360.0, 0.0, "°"));
        push(base + o::RAND, knob(id("rand"), lb("random phase"), 0.0, 100.0, 100.0, "%"));
        push(base + o::UNISON, knob(id("unison"), lb("unison"), 1.0, MAX_UNISON as f64, if i == 0 { 3.0 } else { 1.0 }, ""));
        push(base + o::DETUNE, knob(id("detune"), lb("detune"), 0.0, 100.0, 0.0, "ct"));
        push(base + o::WIDTH, knob(id("width"), lb("width"), 0.0, 100.0, 0.0, "%"));
        push(base + o::BLEND, knob(id("blend"), lb("blend"), 0.0, 100.0, 75.0, "%"));
        push(base + o::UMODE, pick(id("umode"), lb("unison mode"), 0.0, UNISON_MODES));
        push(base + o::POS_SPREAD, knob(id("pos_spread"), lb("position spread"), 0.0, 100.0, 0.0, "%"));
        push(base + o::TABLE, pick(id("table"), lb("table"), 0.0, table_names()));
        push(base + o::POS, knob(id("pos"), lb("position"), 0.0, 100.0, 50.0, "%"));
        push(base + o::INTERP, pick(id("interp"), lb("frame interpolation"), 0.0, INTERPS));
        push(base + o::W1, pick(id("warp1"), lb("warp 1"), 0.0, WARPS));
        push(base + o::W1_AMT, knob(id("warp1_amt"), lb("warp 1 amount"), 0.0, 100.0, 0.0, "%"));
        push(base + o::W1_MIX, knob(id("warp1_mix"), lb("warp 1 mix"), 0.0, 100.0, 100.0, "%"));
        push(base + o::W2, pick(id("warp2"), lb("warp 2"), 0.0, WARPS));
        push(base + o::W2_AMT, knob(id("warp2_amt"), lb("warp 2 amount"), 0.0, 100.0, 0.0, "%"));
        push(base + o::W2_MIX, knob(id("warp2_mix"), lb("warp 2 mix"), 0.0, 100.0, 100.0, "%"));
        push(base + o::MOD_SRC, pick(id("mod_src"), lb("mod source"), ((i + 1) % N_OSC) as f64, MOD_SRCS));
        push(base + o::WAVE, pick(id("wave"), lb("wave"), 0.0, WAVES));
        push(base + o::PW, knob(id("pw"), lb("pulse width"), 1.0, 99.0, 50.0, "%"));
        push(base + o::SYNC, knob(id("sync"), lb("sync"), 1.0, 16.0, 1.0, "x"));
        push(base + o::DRIFT, knob(id("drift"), lb("drift"), 0.0, 100.0, 0.0, "%"));
        push(base + o::ALG, pick(id("alg"), lb("FM layout"), 0.0, ALGS));
        push(base + o::FM_FB, knob(id("fm_fb"), lb("FM feedback"), 0.0, 100.0, 0.0, "%"));
        let ratios = [1.0, 1.0, 2.0, 3.0];
        for (k, &ratio) in ratios.iter().enumerate().take(N_OPS) {
            push(
                base + o::RATIO + k,
                logknob(id(&format!("op{}_ratio", k + 1)), lb(&format!("op {} ratio", k + 1)), 0.125, 32.0, ratio, "x"),
            );
        }
        for k in 0..N_OPS {
            let def = if k == 0 { 100.0 } else { 30.0 };
            push(base + o::OP_LEVEL + k, knob(id(&format!("op{}_level", k + 1)), lb(&format!("op {} level", k + 1)), 0.0, 100.0, def, "%"));
        }
        for k in 0..N_OPS {
            push(
                base + o::OP_DECAY + k,
                logknob(id(&format!("op{}_decay", k + 1)), lb(&format!("op {} decay", k + 1)), 5.0, 20_000.0, 20_000.0, "ms"),
            );
        }
        push(base + o::ROUTE, pick(id("route"), lb("route"), 0.0, ROUTES));
        push(base + o::KEYTRACK, toggle(id("keytrack"), lb("key tracking"), true));
    }
    // sub and noise
    push(SUB + s::ON, toggle("sub_on", "Sub", false));
    push(SUB + s::WAVE, pick("sub_wave", "Sub wave", 0.0, SUB_WAVES));
    push(SUB + s::OCT, pick("sub_oct", "Sub octave", 1.0, SUB_OCTS));
    push(SUB + s::LEVEL, knob("sub_level", "Sub level", 0.0, 100.0, 50.0, "%"));
    push(SUB + s::PAN, knob("sub_pan", "Sub pan", -100.0, 100.0, 0.0, "%"));
    push(SUB + s::ROUTE, pick("sub_route", "Sub route", 3.0, ROUTES));
    push(NOISE + n::ON, toggle("noise_on", "Noise", false));
    push(NOISE + n::TYPE, pick("noise_type", "Noise type", 0.0, NOISES));
    push(NOISE + n::LEVEL, knob("noise_level", "Noise level", 0.0, 100.0, 20.0, "%"));
    push(NOISE + n::COLOR, knob("noise_color", "Noise color", -100.0, 100.0, 0.0, "%"));
    push(NOISE + n::PAN, knob("noise_pan", "Noise pan", -100.0, 100.0, 0.0, "%"));
    push(NOISE + n::STEREO, knob("noise_stereo", "Noise stereo", 0.0, 100.0, 50.0, "%"));
    push(NOISE + n::ROUTE, pick("noise_route", "Noise route", 0.0, ROUTES));
    // filters
    for i in 0..N_FILT {
        let id = |p: &str| leak(format!("f{}_{p}", i + 1));
        let lb = |p: &str| leak(format!("Filter {} {p}", i + 1));
        let base = filt(i);
        push(base + f::ON, toggle(id("on"), lb("on"), i == 0));
        push(base + f::FAMILY, pick(id("family"), lb("family"), 0.0, FAMILIES));
        push(base + f::CTYPE, pick(id("ctype"), lb("type"), 0.0, CTYPES));
        push(base + f::SLOPE, pick(id("slope"), lb("slope"), 1.0, SLOPES));
        push(base + f::MODEL, pick(id("model"), lb("model"), 0.0, MODELS));
        push(base + f::AMODE, pick(id("amode"), lb("mode"), 1.0, AMODES));
        push(base + f::CUTOFF, logknob(id("cutoff"), lb("cutoff"), 20.0, 20_000.0, if i == 0 { 20.0 } else { 2000.0 }, "Hz"));
        push(base + f::RES, knob(id("res"), lb("resonance"), 0.0, 100.0, 0.0, "%"));
        push(base + f::DRIVE, knob(id("drive"), lb("drive"), 0.0, 100.0, 0.0, "%"));
        push(base + f::KEYTRACK, knob(id("keytrack"), lb("key tracking"), 0.0, 100.0, 0.0, "%"));
        push(base + f::MIX, knob(id("mix"), lb("mix"), 0.0, 100.0, 100.0, "%"));
        push(base + f::PAN, knob(id("pan"), lb("pan"), -100.0, 100.0, 0.0, "%"));
        push(base + f::GAIN, knob(id("gain"), lb("peak gain"), -24.0, 24.0, 6.0, "dB"));
        push(base + f::SCREAM, toggle(id("scream"), lb("scream"), false));
    }
    // the Main bus
    push(BUS + b::ON, toggle("bus_on", "Effects", true));
    push(BUS + b::DRIVE, knob("bus_drive", "Drive", 0.0, 100.0, 0.0, "%"));
    push(BUS + b::DIM, knob("bus_dim", "Dimension", 0.0, 100.0, 0.0, "%"));
    push(BUS + b::CHORUS, knob("bus_chorus", "Chorus", 0.0, 100.0, 0.0, "%"));
    push(BUS + b::CTYPE, pick("bus_ctype", "Chorus type", 0.0, CHORUSES));
    push(BUS + b::DELAY, knob("bus_delay", "Delay", 0.0, 100.0, 0.0, "%"));
    push(BUS + b::DTIME, pick("bus_dtime", "Delay time", 3.0, DELAY_TIMES));
    push(BUS + b::DFB, knob("bus_dfb", "Delay feedback", 0.0, 90.0, 35.0, "%"));
    push(BUS + b::REVERB, knob("bus_reverb", "Reverb", 0.0, 100.0, 0.0, "%"));
    push(BUS + b::RSIZE, logknob("bus_rsize", "Reverb decay", 0.3, 6.0, 1.8, "s"));
    push(BUS + b::RTONE, knob("bus_rtone", "Reverb tone", -100.0, 100.0, 0.0, "%"));
    push(BUS + b::AIR, knob("bus_air", "Air", -12.0, 12.0, 0.0, "dB"));
    push(BUS + b::WIDTH, knob("bus_width", "Width", 0.0, 200.0, 100.0, "%"));
    // the arp
    push(ARP + a::MODE, pick("arp_mode", "Arp", 0.0, ARP_MODES));
    push(ARP + a::RATE, pick("arp_rate", "Arp rate", 4.0, ARP_RATES));
    push(ARP + a::OCT, pick("arp_oct", "Arp octaves", 0.0, ARP_OCTS));
    push(ARP + a::GATE, knob("arp_gate", "Arp gate", 15.0, 100.0, 60.0, "%"));
    push(ARP + a::SWING, knob("arp_swing", "Arp swing", 0.0, 75.0, 0.0, "%"));
    // the matrix; slots 1–10 hold the face's routes in the default (Init) patch
    let srcs = src_names();
    let dsts = dst_names();
    for i in 0..N_SLOTS {
        let id = |p: &str| leak(format!("m{}_{p}", i + 1));
        let lb = |p: &str| leak(format!("Route {} {p}", i + 1));
        let (sv, av, dv, amt, pol) = INIT_ROUTES.get(i).copied().unwrap_or((0, 0, 0, 0.0, 0));
        let base = slot(i);
        push(base + m::SRC, pick(id("src"), lb("source"), sv as f64, srcs));
        push(base + m::AUX, pick(id("aux"), lb("scaled by"), av as f64, srcs));
        push(base + m::DST, pick(id("dst"), lb("destination"), dv as f64, dsts));
        push(base + m::AMT, knob(id("amt"), lb("amount"), -100.0, 100.0, amt, "%"));
        push(base + m::POL, pick(id("pol"), lb("polarity"), pol as f64, POLARITIES));
    }
    build_m2(&mut push);
    assert_eq!(v.len(), COUNT);
    v
}

/// The M2 rows (every default leaves an M1 patch's sound unchanged).
fn build_m2(push: &mut impl FnMut(usize, ParamDef)) {
    // the Acid voice, voice split, note module, key
    let b = VOICE2;
    push(b + v2::ACID, toggle("acid_voice", "Acid voice", false));
    push(b + v2::ACCENT, knob("acid_accent", "Accent", 0.0, 100.0, 60.0, "%"));
    push(b + v2::ACC_THRESH, knob("acid_threshold", "Accent velocity", 50.0, 100.0, 85.0, "%"));
    push(b + v2::SLIDE, logknob("acid_slide", "Slide time", 10.0, 250.0, 60.0, "ms"));
    push(b + v2::DECAY, logknob("acid_decay", "Decay", 30.0, 3000.0, 400.0, "ms"));
    push(b + v2::ACC_DECAY, logknob("acid_accent_decay", "Accent decay", 30.0, 1000.0, 120.0, "ms"));
    push(b + v2::ENVMOD, knob("acid_envmod", "Env mod", 0.0, 100.0, 50.0, "%"));
    push(b + v2::SWEEP, knob("acid_sweep", "Accent sweep", 0.0, 100.0, 50.0, "%"));
    push(b + v2::DRAIN, knob("acid_drain", "Sweep drain", 0.0, 100.0, 50.0, "%"));
    push(b + v2::TAIL, logknob("acid_tail", "Amp tail", 2.0, 200.0, 12.0, "ms"));
    push(b + v2::MUFFLER, knob("acid_muffler", "Muffler", 0.0, 100.0, 0.0, "%"));
    push(b + v2::FFM, knob("acid_filter_fm", "Filter FM", 0.0, 100.0, 0.0, "%"));
    push(b + v2::VSPLIT, toggle("voice_split", "Voice split", false));
    push(b + v2::VSPLIT_HZ, logknob("voice_split_hz", "Split frequency", 40.0, 250.0, 120.0, "Hz"));
    push(b + v2::NOTE_MODE, pick("note_mode", "Note module", 0.0, NOTE_MODES));
    push(b + v2::BUS_ROUTE, pick("bus_route", "Bus routing", 0.0, BUS_ROUTES));
    push(b + v2::KEY_ROOT, pick("key_root", "Key", 0.0, KEYS));
    push(b + v2::KEY_SCALE, pick("key_scale", "Scale", 2.0, SCALES));
    // the Acid module
    let b = ACIDSEQ;
    push(b + q::LENGTH, knob("acid_length", "Acid steps", 1.0, ACID_STEPS as f64, 16.0, ""));
    push(b + q::RATE, pick("acid_rate", "Acid rate", 4.0, STEP_RATES));
    push(b + q::SWING, knob("acid_swing", "Acid swing", 0.0, 75.0, 0.0, "%"));
    push(b + q::TRANSPOSE, knob("acid_transpose", "Acid transpose", -14.0, 14.0, 0.0, "deg"));
    push(b + q::BASE, knob("acid_base", "Acid base note", 24.0, 72.0, 36.0, ""));
    push(b + q::PATTERN, knob("acid_pattern", "Acid pattern", 0.0, 16.0, 0.0, ""));
    push(b + q::CHAIN, knob("acid_chain", "Acid chain", 1.0, 16.0, 1.0, ""));
    for i in 0..ACID_STEPS {
        let id = |p: &str| leak(format!("acid_s{}_{p}", i + 1));
        let lb = |p: &str| leak(format!("Acid step {} {p}", i + 1));
        push(acid_step(i, q::S_DEG), knob(id("deg"), lb("degree"), -7.0, 14.0, 0.0, ""));
        push(acid_step(i, q::S_OCT), knob(id("oct"), lb("octave"), -2.0, 2.0, 0.0, ""));
        push(acid_step(i, q::S_KIND), pick(id("kind"), lb("kind"), 0.0, STEP_KINDS));
        push(acid_step(i, q::S_ACC), toggle(id("acc"), lb("accent"), false));
        push(acid_step(i, q::S_SLIDE), toggle(id("slide"), lb("slide"), false));
        push(acid_step(i, q::S_GATE), knob(id("gate"), lb("gate"), 10.0, 100.0, 50.0, "%"));
        push(acid_step(i, q::S_CHANCE), knob(id("chance"), lb("chance"), 0.0, 100.0, 100.0, "%"));
    }
    // the Steps module
    let b = NSTEPS;
    push(b + ns::LENGTH, knob("steps_length", "Steps", 1.0, N_NSTEPS as f64, 16.0, ""));
    push(b + ns::RATE, pick("steps_rate", "Steps rate", 4.0, STEP_RATES));
    push(b + ns::SWING, knob("steps_swing", "Steps swing", 0.0, 75.0, 0.0, "%"));
    for i in 0..N_NSTEPS {
        let id = |p: &str| leak(format!("steps_s{}_{p}", i + 1));
        let lb = |p: &str| leak(format!("Step {} {p}", i + 1));
        push(nstep(i, ns::S_ON), toggle(id("on"), lb("on"), true));
        push(nstep(i, ns::S_SEMI), knob(id("semi"), lb("transpose"), -24.0, 24.0, 0.0, "st"));
        push(nstep(i, ns::S_VEL), knob(id("vel"), lb("velocity"), 1.0, 100.0, 80.0, "%"));
        push(nstep(i, ns::S_GATE), knob(id("gate"), lb("gate"), 5.0, 100.0, 50.0, "%"));
        push(nstep(i, ns::S_CHANCE), knob(id("chance"), lb("chance"), 0.0, 100.0, 100.0, "%"));
    }
    // Steps lanes
    for i in 0..N_LANES {
        let id = |p: &str| leak(format!("lane{}_{p}", i + 1));
        let lb = |p: &str| leak(format!("Lane {} {p}", i + 1));
        let b = lane(i);
        push(b + ln::LENGTH, knob(id("length"), lb("length"), 1.0, LANE_STEPS as f64, 16.0, ""));
        push(b + ln::RATE, pick(id("rate"), lb("rate"), 5.0, LANE_RATES));
        push(b + ln::SMOOTH, knob(id("smooth"), lb("glide"), 0.0, 100.0, 0.0, "%"));
        push(b + ln::CHANCE, knob(id("chance"), lb("chance"), 0.0, 100.0, 100.0, "%"));
        for k in 0..LANE_STEPS {
            push(b + ln::VALUES + k, knob(id(&format!("v{}", k + 1)), lb(&format!("step {}", k + 1)), -100.0, 100.0, 0.0, "%"));
        }
    }
    // chord and strum
    let b = CHORD;
    push(b + ch::TYPE, pick("chord_type", "Chord", 0.0, CHORD_TYPES));
    push(b + ch::VOICING, pick("chord_voicing", "Chord voicing", 0.0, CHORD_VOICINGS));
    push(b + ch::LEAD, toggle("chord_lead", "Voice leading", true));
    push(b + ch::IN_KEY, toggle("chord_in_key", "Chords in key", false));
    push(b + ch::STRUM, knob("strum_time", "Strum", 0.0, 400.0, 30.0, "ms"));
    push(b + ch::DIR, pick("strum_dir", "Strum direction", 0.0, STRUM_DIRS));
    push(b + ch::TILT, knob("strum_tilt", "Velocity tilt", -100.0, 100.0, 0.0, "%"));
    push(b + ch::HUMANIZE, knob("strum_humanize", "Humanize", 0.0, 100.0, 0.0, "%"));
    let custom = [0.0, 7.0, 12.0, -25.0, -25.0, -25.0];
    for (k, d) in custom.iter().enumerate() {
        push(b + ch::CUSTOM + k, knob(leak(format!("chord_note{}", k + 1)), leak(format!("Chord note {}", k + 1)), -25.0, 24.0, *d, "st"));
    }
    // gestures
    let b = GESTURE;
    push(b + gs::ON, toggle("gesture_on", "Gestures", false));
    push(b + gs::LENGTH, pick("gesture_length", "Gesture length", 2.0, GESTURE_LENGTHS));
    push(b + gs::KEY_LOW, knob("gesture_key", "Gesture keys from", 0.0, 120.0, 24.0, ""));
    push(b + gs::SMOOTH, knob("gesture_smooth", "Gesture smooth", 0.0, 100.0, 20.0, "%"));
    for g in 0..N_GESTURES {
        for k in 0..GESTURE_POINTS {
            push(
                gesture_point(g, k),
                knob(
                    leak(format!("gesture{}_p{}", g + 1, k + 1)),
                    leak(format!("Gesture {} point {}", g + 1, k + 1)),
                    -100.0,
                    100.0,
                    0.0,
                    "%",
                ),
            );
        }
    }
    // buses A and B
    for i in 0..N_BUSES {
        let c = (b'a' + i as u8) as char;
        let cu = (b'A' + i as u8) as char;
        let id = |p: &str| leak(format!("bus{c}_{p}"));
        let lb = |p: &str| leak(format!("Bus {cu} {p}"));
        let b = busx(i);
        push(b + bx::SEND, knob(id("send"), lb("send"), 0.0, 100.0, 0.0, "%"));
        push(b + bx::LEVEL, knob(id("level"), lb("level"), -24.0, 12.0, 0.0, "dB"));
        push(b + bx::SPLIT, pick(id("split"), lb("band"), 0.0, SPLITS));
        push(b + bx::SPLIT_HZ, logknob(id("split_hz"), lb("split"), 40.0, 8000.0, 250.0, "Hz"));
        for s in 0..BUS_SLOTS {
            let sid = |p: &str| leak(format!("bus{c}_s{}_{p}", s + 1));
            let slb = |p: &str| leak(format!("Bus {cu} slot {} {p}", s + 1));
            push(bus_slot(i, s, bx::S_TYPE), pick(sid("type"), slb("module"), 0.0, MODULES));
            push(bus_slot(i, s, bx::S_A), knob(sid("a"), slb("amount"), 0.0, 100.0, 50.0, "%"));
            push(bus_slot(i, s, bx::S_B), knob(sid("b"), slb("tone"), 0.0, 100.0, 50.0, "%"));
            push(bus_slot(i, s, bx::S_MIX), knob(sid("mix"), slb("mix"), 0.0, 100.0, 100.0, "%"));
        }
    }
    // filters: the M2 families
    for i in 0..N_FILT {
        let id = |p: &str| leak(format!("f{}_{p}", i + 1));
        let lb = |p: &str| leak(format!("Filter {} {p}", i + 1));
        let b = filt2(i);
        push(b + f2::MORPH, pick(id("morph_type"), lb("morph type"), 0.0, MORPHS));
        push(b + f2::COMB, pick(id("comb_type"), lb("comb type"), 0.0, COMBS));
        push(b + f2::FORMANT, pick(id("formant_type"), lb("formant type"), 0.0, FORMANTS));
        push(b + f2::CHAR, pick(id("char_type"), lb("character type"), 0.0, CHARS));
        push(b + f2::CLUSTER, pick(id("cluster_type"), lb("cluster type"), 0.0, CLUSTERS));
        push(b + f2::EQ, pick(id("eq_type"), lb("EQ type"), 0.0, EQS));
        push(b + f2::X, knob(id("x"), lb("X"), 0.0, 100.0, 50.0, "%"));
        push(b + f2::Y, knob(id("y"), lb("Y"), 0.0, 100.0, 50.0, "%"));
        for k in 0..DRAW_BANDS {
            push(b + f2::DRAW + k, knob(id(&format!("draw{}", k + 1)), lb(&format!("band {}", k + 1)), -24.0, 24.0, 0.0, "dB"));
        }
    }
    // oscillators: the M2 modes
    for i in 0..N_OSC {
        let c = (b'a' + i as u8) as char;
        let cu = (b'A' + i as u8) as char;
        let id = |p: &str| leak(format!("osc{c}_{p}"));
        let lb = |p: &str| leak(format!("Osc {cu} {p}"));
        let b = osc2(i);
        push(b + o2::M1, knob(id("m1"), lb("mode control 1"), 0.0, 100.0, 50.0, "%"));
        push(b + o2::M2, knob(id("m2"), lb("mode control 2"), 0.0, 100.0, 50.0, "%"));
        push(b + o2::M3, knob(id("m3"), lb("mode control 3"), 0.0, 100.0, 20.0, "%"));
        push(b + o2::SHAPE, pick(id("shape_model"), lb("shape model"), 0.0, SHAPE_MODELS));
        push(b + o2::PHYS, pick(id("phys_model"), lb("physical model"), 0.0, PHYS_MODELS));
        push(b + o2::SPEC, pick(id("spectrum"), lb("spectrum"), 0.0, ADD_SPECS));
        push(b + o2::SOURCE, pick(id("source"), lb("source"), 0.0, SOURCES));
        push(b + o2::LOOP, pick(id("loop"), lb("loop"), 1.0, LOOPS));
        push(b + o2::SLICES, knob(id("slices"), lb("slices"), 1.0, 64.0, 1.0, ""));
        push(b + o2::WINDOW, pick(id("window"), lb("grain window"), 0.0, WINDOWS));
        push(b + o2::DIR, pick(id("dir"), lb("grain direction"), 0.0, DIRS));
    }
    push(CLIPS + cl::SLOT, knob("clip_slot", "Clip", 1.0, 12.0, 1.0, ""));
    // M3
    let b = M3;
    push(b + m3::MPE, toggle("mpe", "MPE", false));
    push(b + m3::MPE_ZONE, pick("mpe_zone", "MPE zone", 0.0, MPE_ZONES));
    push(b + m3::MPE_CHANNELS, knob("mpe_channels", "MPE channels", 1.0, 15.0, 15.0, ""));
    push(b + m3::MPE_BEND, knob("mpe_bend", "MPE bend range", 0.0, 96.0, 48.0, "st"));
    push(b + m3::TUNING, pick("tuning", "Tuning", 0.0, TUNINGS));
    push(b + m3::TUNING_AMT, knob("tuning_amount", "Tuning amount", 0.0, 100.0, 100.0, "%"));
    push(b + m3::LAYER_MODE, pick("layer_mode", "Layers", 0.0, LAYER_MODES));
    push(b + m3::LAYER_SPLIT, knob("layer_split", "Split key", 0.0, 127.0, 60.0, ""));
    push(b + m3::LAYER_VEL, knob("layer_velocity", "Velocity split", 1.0, 127.0, 80.0, ""));
    push(b + m3::LAYER_CHAN, knob("layer_channel", "Layer B channel", 1.0, 16.0, 2.0, ""));
    push(b + m3::LAYER_A_LEVEL, knob("layer_a_level", "Layer A level", -24.0, 12.0, 0.0, "dB"));
    push(b + m3::LAYER_B_LEVEL, knob("layer_b_level", "Layer B level", -24.0, 12.0, 0.0, "dB"));
    push(b + m3::MORPH, knob("morph", "Morph", 0.0, 100.0, 0.0, "%"));
    push(b + m3::NOTE_FEED, toggle("layer_note_feed", "Layer B follows the note module", true));
    push(b + m3::INPUT_GAIN, knob("input_gain", "Input gain", -24.0, 24.0, 0.0, "dB"));
    for k in 0..3 {
        push(
            b + m3::SUITE + 2 * k,
            pick(leak(format!("suite{}_pos", k + 1)), leak(format!("Suite slot {} place", k + 1)), 0.0, SUITE_PLACES),
        );
        push(
            b + m3::SUITE + 2 * k + 1,
            knob(leak(format!("suite{}_mix", k + 1)), leak(format!("Suite slot {} mix", k + 1)), 0.0, 100.0, 100.0, "%"),
        );
    }
    for k in 0..3 {
        push(
            b + m3::SUITE_ENGINE + k,
            pick(leak(format!("suite{}_engine", k + 1)), leak(format!("Suite slot {} engine", k + 1)), 0.0, SUITE_ENGINES),
        );
    }
}

/// The Init patch's routes for the face (source, scaled by, destination, amount %, polarity):
/// Position and Warp move Osc A's position and warp 1, Cutoff opens Filter 1 over 10 octaves
/// from its 20 Hz base (fully up = open), Resonance raises it, Motion brings in LFO 1 on the
/// cutoff, Spread widens and detunes Osc A, Dirt drives the bus, Space sends to delay and
/// reverb.
pub const INIT_ROUTES: [(usize, usize, usize, f64, usize); 10] = [
    (src::MACRO1, 0, dst::osc(0, dst::O_POS), 100.0, 0),
    (src::MACRO1 + 1, 0, dst::osc(0, dst::O_WARP1), 100.0, 0),
    (src::MACRO1 + 2, 0, dst::filt(0, dst::FCUT), 100.0, 0),
    (src::MACRO1 + 3, 0, dst::filt(0, dst::FRES), 100.0, 0),
    (src::LFO1, src::MACRO1 + 4, dst::filt(0, dst::FCUT), 30.0, 0),
    (src::MACRO1 + 5, 0, dst::osc(0, dst::O_DETUNE), 40.0, 0),
    (src::MACRO1 + 5, 0, dst::osc(0, dst::O_WIDTH), 100.0, 0),
    (src::MACRO1 + 6, 0, dst::BUS_DRIVE, 100.0, 0),
    (src::MACRO1 + 7, 0, dst::BUS_DELAY, 40.0, 0),
    (src::MACRO1 + 7, 0, dst::BUS_REVERB, 60.0, 0),
];

/// Row index of `id` (off the audio thread).
pub fn index_of(id: &str) -> Option<usize> {
    params().iter().position(|d| d.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_table() {
        let p = params();
        assert_eq!(p.len(), COUNT);
        assert_eq!(p[0].id, "position");
        assert_eq!(p[7].id, "space");
        assert_eq!(p[GLOBAL + g::ENGINE].id, "engine");
        assert_eq!(p[osc(1) + o::TABLE].id, "oscb_table");
        assert_eq!(p[filt(1) + f::SCREAM].id, "f2_scream");
        assert_eq!(p[slot(63) + m::POL].id, "m64_pol");
        assert_eq!(p[slot(N_SLOTS - 1) + m::POL].id, "m128_pol");
        assert_eq!(p[VOICE2].id, "acid_voice");
        assert_eq!(p[osc2(5) + o2::DIR].id, "oscf_dir");
        assert_eq!(src_names().len(), src::COUNT);
        assert_eq!(dst_names().len(), dst::COUNT);
    }
}
