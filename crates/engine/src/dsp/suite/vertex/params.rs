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
pub const N_SLOTS: usize = 64;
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

/// Rows in the table.
pub const COUNT: usize = MATRIX + N_SLOTS * m::LEN;

// ------------------------------------------------------------------ choices

pub const ENGINES: &[&str] = &["Full", "Classic"];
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
/// Oscillator modes built so far; Sample, Multisample, Granular, Spectral, Physical,
/// Additive, Shape and Input join this list in later milestones (indices kept stable).
pub const OSC_MODES: &[&str] = &["Wavetable", "Analog", "FM"];
pub const UNISON_MODES: &[&str] = &["Linear", "Super", "Stack", "Fifths", "Chord"];
pub const INTERPS: &[&str] = &["Linear", "Stepped"];
pub const WARPS: &[&str] = &[
    "Off", "Sync", "Window", "Bend +", "Bend -", "Pulse", "Asym +", "Asym -", "Flip", "Mirror", "Quantize", "Remap", "Fold", "Squeeze",
    "PD", "FM", "PM", "AM", "RM",
];
pub const MOD_SRCS: &[&str] = &["Osc A", "Osc B", "Osc C", "Osc D", "Osc E", "Osc F", "Sub", "Noise"];
pub const WAVES: &[&str] = &["Saw", "Square", "Pulse", "Triangle", "Sine"];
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
pub const FAMILIES: &[&str] = &["Clean", "Analog"];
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
    pub const COUNT: usize = MACRO1 + super::N_MACRO;
}

/// Whether source `s` is bipolar by nature (−1..1): LFOs and the pitch bend.
pub fn src_bipolar(s: usize) -> bool {
    (src::LFO1..src::LFO1 + N_LFO).contains(&s) || s == src::BEND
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
    pub const COUNT: usize = OSC + super::N_OSC * O_LEN;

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
        x if (OSC..COUNT).contains(&x) => match (x - OSC) % O_LEN {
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
    (dst::BUS_DRIVE..=dst::BUS_WIDTH).contains(&d)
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
        assert_eq!(v.len(), dst::COUNT);
        leak_list(v)
    })
}

/// Wavetable choices for an oscillator (the factory tables; user tables join later).
pub const TABLES: &[&str] = &FACTORY_NAMES;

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
        push(base + o::TABLE, pick(id("table"), lb("table"), 0.0, TABLES));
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
    assert_eq!(v.len(), COUNT);
    v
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
        assert_eq!(p[slot(N_SLOTS - 1) + m::POL].id, "m64_pol");
        assert_eq!(src_names().len(), src::COUNT);
        assert_eq!(dst_names().len(), dst::COUNT);
    }
}
