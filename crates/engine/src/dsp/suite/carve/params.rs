//! Carve's parameter table: the eight face controls first (the selected band's FREQ, GAIN,
//! WIDTH, SHAPE, MOVE and WHERE — band 1 in the table, the face re-points them at whichever
//! band is selected — then CHARACTER and OUTPUT), the globals, then the 24 bands.
//!
//! Every band has the same [`NF`] fields (see `F_*`); [`row`] finds a band field's row. Band 1's
//! six face fields live at rows 0–5, its other fields right after the globals.

use super::super::kit::{knob, logknob, pick, toggle, ParamDef};
use crate::dsp::shared::eqband::SHAPE_NAMES;

pub const BANDS: usize = 24;

pub const MODES: [&str; 5] = ["EQ", "Match", "Sketch", "Split", "Legacy"];
pub const MODE_EQ: usize = 0;
pub const MODE_MATCH: usize = 1;
pub const MODE_SKETCH: usize = 2;
pub const MODE_SPLIT: usize = 3;
pub const MODE_LEGACY: usize = 4;

pub const PHASES: [&str; 3] = ["Zero latency", "Natural", "Linear"];
pub const PHASE_ZERO: usize = 0;
pub const PHASE_NATURAL: usize = 1;
pub const PHASE_LINEAR: usize = 2;

pub const RESOLUTIONS: [&str; 3] = ["Low", "Medium", "High"];
pub const QUALITIES: [&str; 2] = ["Eco", "Quality"];
pub const CHARACTERS: [&str; 4] = ["Clean", "Iron", "Ember", "Tape"];
pub const AUTO_GAIN: [&str; 3] = ["Off", "On", "Hold"];
pub const SOLO: [&str; 25] = [
    "Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23",
    "24",
];
pub const SPLITS: [&str; 5] = ["Low/High", "Mid/Side", "Left/Right", "Transient/Body", "Peak/Body"];
pub const SPLIT_LOWHIGH: usize = 0;
pub const SPLIT_MS: usize = 1;
pub const SPLIT_LR: usize = 2;
pub const SPLIT_TRANSIENT: usize = 3;
pub const SPLIT_PEAK: usize = 4;
pub const SPLIT_SLOPES: [&str; 3] = ["12 dB", "24 dB", "48 dB"];
pub const LISTEN: [&str; 3] = ["A", "B", "A+B"];
pub const BANDS_ON: [&str; 2] = ["Whole", "Part A"];
pub const SMOOTHING: [&str; 3] = ["1/3 oct", "1/6 oct", "1/12 oct"];
pub const MATCH_SOURCES: [&str; 2] = ["Key input", "Saved curve"];

pub const MOVES: [&str; 3] = ["Static", "Dynamic", "Spectral"];
pub const MOVE_STATIC: usize = 0;
pub const MOVE_DYNAMIC: usize = 1;
pub const MOVE_SPECTRAL: usize = 2;
pub const PLACES: [&str; 5] = ["Stereo", "Left", "Right", "Mid", "Side"];
pub const SOURCES: [&str; 3] = ["Own", "Key", "Beat"];
pub const SRC_OWN: usize = 0;
pub const SRC_KEY: usize = 1;
pub const SRC_BEAT: usize = 2;
pub const SC_FILTERS: [&str; 2] = ["Band", "Wide"];

/// Band fields.
pub const F_ON: usize = 0;
pub const F_FREQ: usize = 1;
pub const F_GAIN: usize = 2;
pub const F_Q: usize = 3;
pub const F_SHAPE: usize = 4;
pub const F_SLOPE: usize = 5;
pub const F_MOVE: usize = 6;
pub const F_PLACE: usize = 7;
pub const F_THR: usize = 8;
pub const F_AUTO_THR: usize = 9;
pub const F_RATIO: usize = 10;
pub const F_KNEE: usize = 11;
pub const F_ATT: usize = 12;
pub const F_REL: usize = 13;
pub const F_AUTO_REL: usize = 14;
pub const F_RANGE: usize = 15;
pub const F_SOURCE: usize = 16;
pub const F_SCF: usize = 17;
pub const F_DENSITY: usize = 18;
pub const F_CLASSIC: usize = 19;
pub const F_FOLLOW: usize = 20;
pub const NF: usize = 21;

pub mod idx {
    pub const B1_FREQ: usize = 0;
    pub const B1_GAIN: usize = 1;
    pub const B1_Q: usize = 2;
    pub const B1_SHAPE: usize = 3;
    pub const B1_MOVE: usize = 4;
    pub const B1_PLACE: usize = 5;
    pub const CHARACTER: usize = 6;
    pub const OUTPUT: usize = 7;
    pub const MODE: usize = 8;
    pub const PHASE: usize = 9;
    pub const LIN_RES: usize = 10;
    pub const QUALITY: usize = 11;
    pub const TRIM: usize = 12;
    pub const DEPTH: usize = 13;
    pub const AUTO_GAIN: usize = 14;
    pub const COLOR: usize = 15;
    pub const PARALLEL: usize = 16;
    pub const SOLO: usize = 17;
    pub const SPLIT_TYPE: usize = 18;
    pub const SPLIT_FREQ: usize = 19;
    pub const SPLIT_SLOPE: usize = 20;
    pub const SPLIT_THR: usize = 21;
    pub const SPLIT_SPEED: usize = 22;
    pub const LISTEN: usize = 23;
    pub const BANDS_ON: usize = 24;
    pub const MATCH_AMOUNT: usize = 25;
    pub const MATCH_SMOOTH: usize = 26;
    pub const MATCH_BANDS: usize = 27;
    pub const MATCH_LEARN: usize = 28;
    pub const MATCH_SOURCE: usize = 29;
    pub const SKETCH_OVER: usize = 30;
    /// Band 1's non-face fields start here.
    pub const B1_REST: usize = 31;
    /// Bands 2–24 start here.
    pub const BASE: usize = 46;
}

/// Band 1's rows, per field.
const B1: [usize; NF] = {
    let mut t = [0usize; NF];
    let mut f = 0;
    let mut next = idx::B1_REST;
    while f < NF {
        t[f] = match f {
            F_FREQ => idx::B1_FREQ,
            F_GAIN => idx::B1_GAIN,
            F_Q => idx::B1_Q,
            F_SHAPE => idx::B1_SHAPE,
            F_MOVE => idx::B1_MOVE,
            F_PLACE => idx::B1_PLACE,
            _ => {
                next += 1;
                next - 1
            }
        };
        f += 1;
    }
    t
};

/// The row of band `b` (0-based), field `f`.
#[inline]
pub const fn row(b: usize, f: usize) -> usize {
    if b == 0 {
        B1[f]
    } else {
        idx::BASE + (b - 1) * NF + f
    }
}

pub const COUNT: usize = idx::BASE + (BANDS - 1) * NF;
/// The value-set size swap_data expects (`Box<[f32; SLOTS]>`).
pub const SLOTS: usize = COUNT;

macro_rules! table {
    ($( ($n:literal, $f:expr) ),*) => {
        [
            logknob("b1_freq", "FREQ", 10.0, 22_000.0, 1000.0, "Hz"),
            knob("b1_gain", "GAIN", -30.0, 30.0, 0.0, "dB"),
            logknob("b1_q", "WIDTH", 0.025, 40.0, 1.0, "Q"),
            pick("b1_shape", "SHAPE", 0.0, &SHAPE_NAMES),
            pick("b1_move", "MOVE", 0.0, &MOVES),
            pick("b1_place", "WHERE", 0.0, &PLACES),
            pick("character", "CHARACTER", 0.0, &CHARACTERS),
            knob("output", "OUTPUT", -24.0, 24.0, 0.0, "dB"),
            pick("mode", "Mode", 0.0, &MODES),
            pick("phase", "Phase", 0.0, &PHASES),
            pick("lin_res", "Linear resolution", 1.0, &RESOLUTIONS),
            pick("quality", "Quality", 1.0, &QUALITIES),
            knob("trim", "Input trim", -24.0, 24.0, 0.0, "dB"),
            knob("depth", "Depth", -100.0, 200.0, 100.0, "%"),
            pick("auto_gain", "Auto gain", 0.0, &AUTO_GAIN),
            knob("color", "Color", 0.0, 100.0, 30.0, "%"),
            toggle("parallel", "Parallel dynamic bands", false),
            pick("solo", "Solo band", 0.0, &SOLO),
            pick("split_type", "Split by", 0.0, &SPLITS),
            logknob("split_freq", "Split frequency", 20.0, 20_000.0, 120.0, "Hz"),
            pick("split_slope", "Split slope", 1.0, &SPLIT_SLOPES),
            knob("split_thr", "Peak threshold", -60.0, 0.0, -12.0, "dB"),
            knob("split_speed", "Transient speed", 0.0, 100.0, 50.0, "%"),
            pick("listen", "Listen", 0.0, &LISTEN),
            pick("bands_on", "Bands work on", 0.0, &BANDS_ON),
            knob("match_amount", "Match amount", 0.0, 100.0, 100.0, "%"),
            pick("match_smooth", "Match smoothing", 1.0, &SMOOTHING),
            knob("match_bands", "Match bands", 1.0, 12.0, 8.0, ""),
            toggle("match_learn", "Learn", false),
            pick("match_source", "Match to", 0.0, &MATCH_SOURCES),
            toggle("sketch_over", "Draw over", false),

            toggle("b1_on", "Band 1 on", true),
            knob("b1_slope", "Band 1 slope", 3.0, 102.0, 12.0, "dB/oct"),
            knob("b1_thr", "Band 1 threshold", -80.0, 0.0, -24.0, "dB"),
            toggle("b1_auto_thr", "Band 1 auto threshold", false),
            logknob("b1_ratio", "Band 1 ratio", 1.0, 100.0, 4.0, ":1"),
            knob("b1_knee", "Band 1 knee", 0.0, 24.0, 6.0, "dB"),
            logknob("b1_att", "Band 1 attack", 0.1, 200.0, 5.0, "ms"),
            logknob("b1_rel", "Band 1 release", 5.0, 2000.0, 80.0, "ms"),
            toggle("b1_auto_rel", "Band 1 auto release", false),
            knob("b1_range", "Band 1 range", -30.0, 30.0, -6.0, "dB"),
            pick("b1_source", "Band 1 sidechain", 0.0, &SOURCES),
            pick("b1_scf", "Band 1 sidechain filter", 0.0, &SC_FILTERS),
            knob("b1_density", "Band 1 density", 0.0, 100.0, 50.0, "%"),
            toggle("b1_classic", "Band 1 classic filter", false),
            toggle("b1_follow", "Band 1 follow root", false),
            $(
            toggle(concat!("b", $n, "_on"), concat!("Band ", $n, " on"), false),
            logknob(concat!("b", $n, "_freq"), concat!("Band ", $n, " freq"), 10.0, 22_000.0, $f, "Hz"),
            knob(concat!("b", $n, "_gain"), concat!("Band ", $n, " gain"), -30.0, 30.0, 0.0, "dB"),
            logknob(concat!("b", $n, "_q"), concat!("Band ", $n, " width"), 0.025, 40.0, 1.0, "Q"),
            pick(concat!("b", $n, "_shape"), concat!("Band ", $n, " shape"), 0.0, &SHAPE_NAMES),
            knob(concat!("b", $n, "_slope"), concat!("Band ", $n, " slope"), 3.0, 102.0, 12.0, "dB/oct"),
            pick(concat!("b", $n, "_move"), concat!("Band ", $n, " move"), 0.0, &MOVES),
            pick(concat!("b", $n, "_place"), concat!("Band ", $n, " where"), 0.0, &PLACES),
            knob(concat!("b", $n, "_thr"), concat!("Band ", $n, " threshold"), -80.0, 0.0, -24.0, "dB"),
            toggle(concat!("b", $n, "_auto_thr"), concat!("Band ", $n, " auto threshold"), false),
            logknob(concat!("b", $n, "_ratio"), concat!("Band ", $n, " ratio"), 1.0, 100.0, 4.0, ":1"),
            knob(concat!("b", $n, "_knee"), concat!("Band ", $n, " knee"), 0.0, 24.0, 6.0, "dB"),
            logknob(concat!("b", $n, "_att"), concat!("Band ", $n, " attack"), 0.1, 200.0, 5.0, "ms"),
            logknob(concat!("b", $n, "_rel"), concat!("Band ", $n, " release"), 5.0, 2000.0, 80.0, "ms"),
            toggle(concat!("b", $n, "_auto_rel"), concat!("Band ", $n, " auto release"), false),
            knob(concat!("b", $n, "_range"), concat!("Band ", $n, " range"), -30.0, 30.0, -6.0, "dB"),
            pick(concat!("b", $n, "_source"), concat!("Band ", $n, " sidechain"), 0.0, &SOURCES),
            pick(concat!("b", $n, "_scf"), concat!("Band ", $n, " sidechain filter"), 0.0, &SC_FILTERS),
            knob(concat!("b", $n, "_density"), concat!("Band ", $n, " density"), 0.0, 100.0, 50.0, "%"),
            toggle(concat!("b", $n, "_classic"), concat!("Band ", $n, " classic filter"), false),
            toggle(concat!("b", $n, "_follow"), concat!("Band ", $n, " follow root"), false),
            )*
        ]
    };
}

static TABLE: [ParamDef; COUNT] = table!(
    (2, 30.0),
    (3, 60.0),
    (4, 100.0),
    (5, 160.0),
    (6, 250.0),
    (7, 400.0),
    (8, 630.0),
    (9, 1000.0),
    (10, 1600.0),
    (11, 2500.0),
    (12, 4000.0),
    (13, 6300.0),
    (14, 10_000.0),
    (15, 16_000.0),
    (16, 40.0),
    (17, 80.0),
    (18, 200.0),
    (19, 500.0),
    (20, 800.0),
    (21, 2000.0),
    (22, 3200.0),
    (23, 5000.0),
    (24, 8000.0)
);

pub static PARAMS: &[ParamDef] = &TABLE;

/// The id of band `b`'s field `f` (for presets and tests).
pub fn band_id(b: usize, f: usize) -> &'static str {
    PARAMS[row(b, f)].id
}
