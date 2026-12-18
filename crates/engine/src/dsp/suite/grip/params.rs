//! Grip's parameter table: one row per user control. Rows 0–7 are the main face of the default
//! mode (Compress) in the design's order; [`FACE`] lists each mode's eight face rows. Then the
//! shared Detail, Sidechain, Character and Quality rows, each mode's own rows (Upward, Gate,
//! De-ess and Transient keep their own threshold and times, so a mode switch never carries a
//! compressor's settings into a gate), the band page (five crossovers, then eight rows per
//! band) and the Legacy flavours.
//!
//! The Legacy rows carry the old effects' own parameters with their ranges and defaults taken
//! from the catalog (`comp.thr`, `fet.input`, `gate.hyst`, `deess.freq` …), in the catalog's
//! order, so an old insert maps one to one and its values reach the old code unchanged.
//!
//! The table is built once, off the audio thread ([`table`]); every index below is a constant
//! checked against it by the tests.

use std::sync::OnceLock;

use crate::dsp::pump::CURVE_NAMES;
use crate::dsp::shared::bands::SLOPE_NAMES;
use crate::dsp::suite::kit::{knob, logknob, pick, toggle, ParamDef};
use crate::model::FxKind;

// ------------------------------------------------------------------ face and global

pub const THR: usize = 0;
pub const RATIO: usize = 1;
pub const ATT: usize = 2;
pub const REL: usize = 3;
pub const MODEL: usize = 4;
pub const TRIG: usize = 5;
pub const MAKEUP: usize = 6;
pub const MIX: usize = 7;
pub const MODE: usize = 8;
pub const BANDS: usize = 9;
pub const IN: usize = 10;
pub const OUT: usize = 11;
pub const KNEE: usize = 12;
pub const RANGE: usize = 13;
pub const HOLD: usize = 14;
pub const LOOK: usize = 15;
pub const AUTO_THR: usize = 16;
pub const AUTO_REL: usize = 17;
pub const AUTO_GAIN: usize = 18;
pub const GAIN_FREEZE: usize = 19;
pub const LINK: usize = 20;
pub const STEREO: usize = 21;
pub const DRY: usize = 22;
pub const WET: usize = 23;
pub const TOPO: usize = 24;
pub const DETECT: usize = 25;
pub const CHAR: usize = 26;
pub const DRIVE: usize = 27;
pub const CHAR_POS: usize = 28;
pub const DRIFT: usize = 29;
pub const OS: usize = 30;
pub const ECO: usize = 31;
pub const SC_HP: usize = 32;
pub const SC_LP: usize = 33;
pub const SC_BELL_F: usize = 34;
pub const SC_BELL_G: usize = 35;
pub const SC_LISTEN: usize = 36;
pub const BEAT_DIV: usize = 37;
pub const BEAT_CURVE: usize = 38;
pub const BEAT_OFFSET: usize = 39;
pub const BEAT_LEN: usize = 40;
pub const NOTE_LEN: usize = 41;
pub const REL_BEAT: usize = 42;
pub const SPARK_ALL: usize = 43;
pub const SC_GAIN: usize = 44;

// ------------------------------------------------------------------ Upward

pub const U_THR: usize = 45;
pub const U_LIFT: usize = 46;
pub const U_ATT: usize = 47;
pub const U_REL: usize = 48;
pub const U_FLOOR: usize = 49;
pub const U_RATIO: usize = 50;
pub const U_GHOST: usize = 51;

// ------------------------------------------------------------------ Gate

pub const G_THR: usize = 52;
pub const G_RANGE: usize = 53;
pub const G_ATT: usize = 54;
pub const G_HOLD: usize = 55;
pub const G_REL: usize = 56;
pub const G_CHAR: usize = 57;
pub const G_HYST: usize = 58;
pub const G_RATIO: usize = 59;

// ------------------------------------------------------------------ De-ess

pub const DS_THR: usize = 60;
pub const DS_RANGE: usize = 61;
pub const DS_FREQ: usize = 62;
pub const DS_DETECT: usize = 63;
pub const DS_BAND: usize = 64;
pub const DS_LISTEN: usize = 65;
pub const DS_LOOK: usize = 66;

// ------------------------------------------------------------------ Transient

pub const T_ATTACK: usize = 67;
pub const T_SUSTAIN: usize = 68;
pub const T_SPEED: usize = 69;
pub const T_FOCUS: usize = 70;
pub const T_GUARD: usize = 71;

// ------------------------------------------------------------------ Bands

/// Five crossovers, ascending (the first `bands − 1` are used).
pub const XO: usize = 72;
pub const SLOPE: usize = 77;
pub const PHASE: usize = 78;
/// First per-band row; each band has [`BAND_ROWS`] rows in the `B_*` order.
pub const B0: usize = 79;
pub const BAND_ROWS: usize = 8;
pub const B_MODE: usize = 0;
pub const B_THR: usize = 1;
pub const B_AMT: usize = 2;
pub const B_GAIN: usize = 3;
pub const B_SOLO: usize = 4;
pub const B_MUTE: usize = 5;
pub const B_PLACE: usize = 6;
pub const B_SRC: usize = 7;

/// Row of band `b`'s field `f`.
#[inline]
pub const fn brow(b: usize, f: usize) -> usize {
    B0 + b * BAND_ROWS + f
}

// ------------------------------------------------------------------ Legacy

pub const LEG: usize = 127;
/// The old Compressor's rows (catalog order: thr, ratio, att, rel, gain, det).
pub const L_COMP: usize = 128;
pub const L_COMP_N: usize = 6;
/// The old FET's rows (input, output, ratio, attack, release, mix).
pub const L_FET: usize = 134;
pub const L_FET_N: usize = 6;
/// The old Gate's rows (catalog order, `dsp::gate::idx`).
pub const L_GATE: usize = 140;
pub const L_GATE_N: usize = 13;
/// The old De-esser's rows (thr, range, freq, mode, look, listen, detect).
pub const L_DEESS: usize = 153;
pub const L_DEESS_N: usize = 7;

/// Rows in the table.
pub const N: usize = 160;

// ------------------------------------------------------------------ choices

pub const MODES: [&str; 6] = ["Compress", "Upward", "Gate", "De-ess", "Transient", "Legacy"];
pub const MODE_COMP: usize = 0;
pub const MODE_UP: usize = 1;
pub const MODE_GATE: usize = 2;
pub const MODE_DEESS: usize = 3;
pub const MODE_TRANS: usize = 4;
pub const MODE_LEGACY: usize = 5;

pub const MODEL_NAMES: [&str; 14] =
    ["Glass", "Even", "Velvet", "Spark", "Glow", "Rail", "Valve", "Opal", "Lead", "Sheer", "Weld", "Snap", "Breathe", "Tri"];
pub const TRIGGERS: [&str; 4] = ["Own", "Key", "Notes", "Beat"];
pub const TRIG_OWN: usize = 0;
pub const TRIG_KEY: usize = 1;
pub const TRIG_NOTES: usize = 2;
pub const TRIG_BEAT: usize = 3;
pub const BANDS_NAMES: [&str; 6] = ["1", "2", "3", "4", "5", "6"];
pub const STEREO_NAMES: [&str; 6] = ["Stereo", "Mid", "Side", "Left", "Right", "M+S"];
pub const TOPO_NAMES: [&str; 3] = ["Model", "Feed-forward", "Feedback"];
pub const DETECT_NAMES: [&str; 3] = ["Model", "Peak", "RMS"];
pub const CHAR_NAMES: [&str; 7] = ["Model", "Off", "Valve", "Diode", "Air", "Tape", "FET"];
pub const CHAR_POS_NAMES: [&str; 2] = ["Post", "Pre"];
pub const OS_NAMES: [&str; 5] = ["1×", "2×", "4×", "8×", "16×"];
pub const DIVS: [&str; 5] = ["1/1", "1/2", "1/4", "1/8", "1/16"];
/// Beats per [`DIVS`] entry.
pub const DIV_BEATS: [f64; 5] = [4.0, 2.0, 1.0, 0.5, 0.25];
pub const REL_BEAT_NAMES: [&str; 4] = ["Off", "1/16", "1/8", "1/4"];
/// Beats per [`REL_BEAT_NAMES`] entry (0 = off).
pub const REL_BEAT_BEATS: [f64; 4] = [0.0, 0.25, 0.5, 1.0];
pub const GATE_CHARS: [&str; 7] = ["Engine", "Hard", "Soft", "Drum", "Breath", "Lift", "Duck"];
pub const DS_DETECTS: [&str; 2] = ["Voice", "Any"];
pub const DS_BANDS: [&str; 2] = ["Whole", "Highs"];
pub const DS_LISTENS: [&str; 3] = ["Off", "S only", "Removed"];
pub const FOCUS: [&str; 4] = ["Full", "Low", "Mid", "High"];
pub const PHASES: [&str; 2] = ["Minimum", "Dynamic"];
pub const BAND_MODES: [&str; 6] = ["Same", "Compress", "Upward", "Gate", "Transient", "Off"];
pub const PLACES: [&str; 4] = ["Global", "Stereo", "Mid", "Side"];
pub const SOURCES: [&str; 3] = ["Global", "Own", "Key"];
pub const LEGACY_NAMES: [&str; 4] = ["Engine Comp", "Engine FET", "Engine Gate", "Engine De-ess"];
/// Default crossovers, Hz.
pub const XO_DEF: [f64; 5] = [120.0, 500.0, 2000.0, 6000.0, 12000.0];

/// Each mode's main face, in the design's order (Legacy: the flavour's first rows).
pub const FACE: [[usize; 8]; 5] = [
    [THR, RATIO, ATT, REL, MODEL, TRIG, MAKEUP, MIX],
    [U_THR, U_LIFT, U_ATT, U_REL, U_FLOOR, TRIG, OUT, MIX],
    [G_THR, G_RANGE, G_ATT, G_HOLD, G_REL, G_CHAR, TRIG, MIX],
    [DS_THR, DS_RANGE, DS_FREQ, DS_DETECT, DS_BAND, DS_LISTEN, DS_LOOK, MIX],
    [T_ATTACK, T_SUSTAIN, T_SPEED, T_FOCUS, T_GUARD, TRIG, OUT, MIX],
];

/// Plain-words tooltips from the design ("what you hear").
pub const TIPS: [(usize, &str); 8] = [
    (THR, "how loud a sound must be before Grip starts turning it down"),
    (RATIO, "how hard it is turned down once past the threshold"),
    (U_LIFT, "how much the quiet bits come up"),
    (U_FLOOR, "below this nothing is lifted, so silence never turns into hiss"),
    (G_RANGE, "how far the gate turns the gaps down"),
    (DS_RANGE, "how much the s sounds can be turned down"),
    (T_ATTACK, "more or less punch at the start of each hit"),
    (T_SUSTAIN, "more or less of the ring after each hit"),
];

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The table (built on first use, off the audio thread).
pub fn table() -> &'static [ParamDef] {
    static T: OnceLock<Vec<ParamDef>> = OnceLock::new();
    T.get_or_init(build)
}

fn build() -> Vec<ParamDef> {
    let mut t = vec![
        knob("thr", "Threshold", -60.0, 0.0, -18.0, "dB"),
        logknob("ratio", "Ratio", 1.0, 20.0, 4.0, ":1"),
        logknob("att", "Attack", 0.01, 250.0, 10.0, "ms"),
        logknob("rel", "Release", 5.0, 3000.0, 120.0, "ms"),
        pick("model", "Model", 1.0, &MODEL_NAMES),
        pick("trig", "Trigger", 0.0, &TRIGGERS),
        knob("makeup", "Makeup", -12.0, 24.0, 0.0, "dB"),
        knob("mix", "Mix", 0.0, 100.0, 100.0, "%"),
        pick("mode", "Mode", 0.0, &MODES),
        pick("bands", "Bands", 0.0, &BANDS_NAMES),
        knob("in", "Input", -24.0, 24.0, 0.0, "dB"),
        knob("out", "Output", -24.0, 24.0, 0.0, "dB"),
        knob("knee", "Knee", 0.0, 24.0, 6.0, "dB"),
        knob("range", "Range", 0.0, 60.0, 60.0, "dB"),
        knob("hold", "Hold", 0.0, 500.0, 0.0, "ms"),
        knob("look", "Look-ahead", 0.0, 20.0, 0.0, "ms"),
        toggle("auto_thr", "Auto threshold", false),
        toggle("auto_rel", "Auto release", false),
        toggle("auto_gain", "Auto gain", false),
        toggle("gain_freeze", "Freeze auto gain", false),
        knob("link", "Stereo link", 0.0, 100.0, 100.0, "%"),
        pick("stereo", "Stereo", 0.0, &STEREO_NAMES),
        knob("dry", "Dry level", -60.0, 12.0, 0.0, "dB"),
        knob("wet", "Wet level", -60.0, 12.0, 0.0, "dB"),
        pick("topo", "Topology", 0.0, &TOPO_NAMES),
        pick("detect", "Detection", 0.0, &DETECT_NAMES),
        pick("char", "Character", 0.0, &CHAR_NAMES),
        knob("drive", "Drive", 0.0, 100.0, 30.0, "%"),
        pick("char_pos", "Character position", 0.0, &CHAR_POS_NAMES),
        toggle("drift", "Drift", false),
        pick("os", "Oversampling", 0.0, &OS_NAMES),
        toggle("eco", "Eco", false),
        logknob("sc_hp", "Sidechain low cut", 20.0, 2000.0, 20.0, "Hz"),
        logknob("sc_lp", "Sidechain high cut", 500.0, 20000.0, 20000.0, "Hz"),
        logknob("sc_bell_f", "Sidechain bell freq", 40.0, 16000.0, 1000.0, "Hz"),
        knob("sc_bell_g", "Sidechain bell gain", -18.0, 18.0, 0.0, "dB"),
        toggle("sc_listen", "Listen to sidechain", false),
        pick("beat_div", "Beat length", 2.0, &DIVS),
        pick("beat_curve", "Beat curve", 2.0, &CURVE_NAMES),
        knob("beat_offset", "Beat offset", -50.0, 50.0, 0.0, "%"),
        knob("beat_len", "Beat shape length", 5.0, 100.0, 100.0, "%"),
        logknob("note_len", "Note hit length", 5.0, 1000.0, 150.0, "ms"),
        pick("rel_beat", "Release to the beat", 0.0, &REL_BEAT_NAMES),
        toggle("spark_all", "All buttons", false),
        knob("sc_gain", "Sidechain gain", -24.0, 24.0, 0.0, "dB"),
        // Upward
        knob("u.thr", "Threshold", -80.0, 0.0, -40.0, "dB"),
        knob("u.lift", "Lift", 0.0, 24.0, 6.0, "dB"),
        logknob("u.att", "Attack", 0.1, 250.0, 5.0, "ms"),
        logknob("u.rel", "Release", 5.0, 3000.0, 200.0, "ms"),
        knob("u.floor", "Floor", -96.0, -30.0, -60.0, "dB"),
        logknob("u.ratio", "Upward ratio", 1.0, 10.0, 2.0, ":1"),
        toggle("u.ghost", "Lift between hits only", false),
        // Gate
        knob("g.thr", "Threshold", -80.0, 0.0, -40.0, "dB"),
        knob("g.range", "Range", 0.0, 80.0, 40.0, "dB"),
        logknob("g.att", "Attack", 0.01, 100.0, 0.5, "ms"),
        knob("g.hold", "Hold", 0.0, 500.0, 30.0, "ms"),
        logknob("g.rel", "Release", 5.0, 3000.0, 120.0, "ms"),
        pick("g.char", "Character", 1.0, &GATE_CHARS),
        knob("g.hyst", "Hysteresis", 0.0, 24.0, 4.0, "dB"),
        logknob("g.ratio", "Expander ratio", 1.1, 20.0, 2.0, ":1"),
        // De-ess
        knob("ds.thr", "Threshold", -60.0, 0.0, -30.0, "dB"),
        knob("ds.range", "Range", 0.0, 24.0, 8.0, "dB"),
        logknob("ds.freq", "Frequency", 2000.0, 16000.0, 6000.0, "Hz"),
        pick("ds.detect", "Detection", 0.0, &DS_DETECTS),
        pick("ds.band", "Band", 1.0, &DS_BANDS),
        pick("ds.listen", "Listen", 0.0, &DS_LISTENS),
        knob("ds.look", "Look-ahead", 0.0, 15.0, 3.0, "ms"),
        // Transient
        knob("t.attack", "Attack", -100.0, 100.0, 0.0, "%"),
        knob("t.sustain", "Sustain", -100.0, 100.0, 0.0, "%"),
        knob("t.speed", "Speed", 0.0, 100.0, 50.0, "%"),
        pick("t.focus", "Focus", 0.0, &FOCUS),
        toggle("t.guard", "Clip guard", true),
    ];
    for (k, f) in XO_DEF.iter().enumerate() {
        t.push(logknob(leak(format!("xo{}", k + 1)), leak(format!("Crossover {}", k + 1)), 20.0, 20000.0, *f, "Hz"));
    }
    t.push(pick("slope", "Crossover slope", 3.0, &SLOPE_NAMES));
    t.push(pick("phase", "Crossover phase", 1.0, &PHASES));
    for b in 1..=6 {
        t.push(pick(leak(format!("b{b}.mode")), leak(format!("Band {b} mode")), 0.0, &BAND_MODES));
        t.push(knob(leak(format!("b{b}.thr")), leak(format!("Band {b} threshold offset")), -24.0, 24.0, 0.0, "dB"));
        t.push(knob(leak(format!("b{b}.amt")), leak(format!("Band {b} amount")), 0.0, 200.0, 100.0, "%"));
        t.push(knob(leak(format!("b{b}.gain")), leak(format!("Band {b} gain")), -24.0, 24.0, 0.0, "dB"));
        t.push(toggle(leak(format!("b{b}.solo")), leak(format!("Band {b} solo")), false));
        t.push(toggle(leak(format!("b{b}.mute")), leak(format!("Band {b} mute")), false));
        t.push(pick(leak(format!("b{b}.place")), leak(format!("Band {b} placement")), 0.0, &PLACES));
        t.push(pick(leak(format!("b{b}.src")), leak(format!("Band {b} source")), 0.0, &SOURCES));
    }
    t.push(pick("legacy", "Legacy flavour", 0.0, &LEGACY_NAMES));
    for (kind, pre) in [(FxKind::Comp, "comp"), (FxKind::Fet, "fet"), (FxKind::Gate, "gate"), (FxKind::Deess, "deess")] {
        for d in crate::catalog::params(kind) {
            t.push(ParamDef { id: leak(format!("{pre}.{}", d.id)), ..*d });
        }
    }
    t
}

/// The legacy rows' start and count for a flavour.
pub fn legacy_rows(flavour: usize) -> (usize, usize) {
    match flavour {
        0 => (L_COMP, L_COMP_N),
        1 => (L_FET, L_FET_N),
        2 => (L_GATE, L_GATE_N),
        _ => (L_DEESS, L_DEESS_N),
    }
}

/// The old effect a flavour runs.
pub fn legacy_kind(flavour: usize) -> FxKind {
    [FxKind::Comp, FxKind::Fet, FxKind::Gate, FxKind::Deess][flavour.min(3)]
}

/// Whether row `i` is continuous (smoothed) rather than a choice.
pub fn continuous(i: usize) -> bool {
    table().get(i).map(|d| d.options.is_none()).unwrap_or(false)
}
