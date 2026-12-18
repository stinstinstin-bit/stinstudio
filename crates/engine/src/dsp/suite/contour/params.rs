//! Contour's parameter table: one row per user control, in one table for every mode.
//!
//! - Rows 0–7 are the main face of **Draw** (the first mode) in the design's order; every
//!   mode's face is in [`FACES`] (slot 8 is always MIX; in Pump, MIX sets the duck depth).
//!   Draw's face knobs are the pattern-wide ones: LENGTH is the pattern's length (lanes set to
//!   "Pattern" follow it), DEPTH and SMOOTH scale every lane, BAND overrides every lane's band
//!   ("Per lane" leaves them); LANE picks the lane the editor and the Lane page show.
//! - Ids are namespaced by mode or lane (`pump.curve`, `filter.depth`); shared ids have none.
//! - [`idx`] resolves every row's index at compile time from its id ([`row`]).
//! - Curves, patterns and slots are data, not parameters (see `data.rs`); the compat voices
//!   keep the old effects' own parameter blocks (`Processor::set_params`), not rows here.

use crate::dsp::shared::pumpcurve::DETECTORS;
use crate::dsp::suite::kit::{knob, logknob, pick, toggle, ParamDef};

pub const MODES: [&str; 5] = ["Draw", "Pump", "Time", "Filter", "Trance Gate"];
pub const MODE_DRAW: usize = 0;
pub const MODE_PUMP: usize = 1;
pub const MODE_TIME: usize = 2;
pub const MODE_FILTER: usize = 3;
pub const MODE_GATE: usize = 4;

pub const PATTERN_NAMES: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"];
/// The ten drawn lanes, in the order they run (Time first, full band; then per band).
pub const LANES: [&str; 10] = ["Volume", "Filter", "Pan", "Width", "Pitch", "Time", "Drive", "Noise", "Crush", "Liquid"];
pub const L_VOLUME: usize = 0;
pub const L_FILTER: usize = 1;
pub const L_PAN: usize = 2;
pub const L_WIDTH: usize = 3;
pub const L_PITCH: usize = 4;
pub const L_TIME: usize = 5;
pub const L_DRIVE: usize = 6;
pub const L_NOISE: usize = 7;
pub const L_CRUSH: usize = 8;
pub const L_LIQUID: usize = 9;

pub const LEN_NAMES: [&str; 12] = ["1/32", "1/16", "1/8", "3/16", "1/4", "3/8", "1/2", "3/4", "1 bar", "2 bars", "4 bars", "8 bars"];
pub const LEN_BEATS: [f64; 12] = [0.125, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 8.0, 16.0, 32.0];
/// A lane's own length: the pattern's, free-running Hz, or a note length.
pub const LANE_LENS: [&str; 14] =
    ["Pattern", "Free Hz", "1/32", "1/16", "1/8", "3/16", "1/4", "3/8", "1/2", "3/4", "1 bar", "2 bars", "4 bars", "8 bars"];
pub const BANDS: [&str; 4] = ["Full", "Low", "Mid", "High"];
pub const BAND_OVERRIDE: [&str; 5] = ["Per lane", "Full", "Low", "Mid", "High"];
pub const TRIGGERS: [&str; 3] = ["Sync", "MIDI", "Audio"];
pub const TRIG_SYNC: usize = 0;
pub const TRIG_MIDI: usize = 1;
pub const TRIG_AUDIO: usize = 2;
pub const PUMP_VOICES: [&str; 2] = ["Contour", "Classic"];
pub const TIME_VOICES: [&str; 3] = ["Contour", "Classic Warp", "Half-Speed"];
pub const FILTER_VOICES: [&str; 2] = ["Contour", "Classic"];
pub const SOURCES: [&str; 2] = ["Sidechain", "Own input"];
pub const OCTAVES: [&str; 11] = ["-2", "-1", "0", "1", "2", "3", "4", "5", "6", "7", "8"];
pub const QUANTS: [&str; 6] = ["Off", "1/16", "1/8", "1/4", "1/2", "1 bar"];
pub const QUANT_BEATS: [f64; 6] = [0.0, 0.25, 0.5, 1.0, 2.0, 4.0];

pub const LANE_FILTERS: [&str; 7] = ["LP 12", "LP 24", "HP 12", "HP 24", "Band", "Notch", "Ladder"];
pub const DRIVE_SHAPES: [&str; 4] = ["Soft", "Hard", "Fold", "Tube"];
pub const NOISE_TYPES: [&str; 3] = ["White", "Pink", "Crackle"];
pub const LIQUID_TYPES: [&str; 2] = ["Phaser", "Flanger"];

/// The 32 pump curves: the engine Pump's 16, then 16 new (`shared::pumpcurve`).
pub const PUMP_CURVES: [&str; 32] = [
    "Punch",
    "Dip",
    "Classic",
    "Smooth",
    "Linear",
    "Late",
    "Tight",
    "Wide",
    "Sub",
    "Sub hold",
    "Trim",
    "Trim fade",
    "Suck",
    "Swell",
    "Pulse",
    "Bounce",
    "Hard Gate",
    "Soft Gate",
    "Long Tail",
    "Short Punch",
    "Exp Fast",
    "Exp Slow",
    "Half Bar",
    "Double",
    "Triplet",
    "Offbeat",
    "Breath",
    "Ramp Up",
    "Tremolo",
    "Stutter",
    "Late Sub",
    "Swing Duck",
];
pub const PUMP_RATES: [&str; 6] = ["1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars"];
pub const PUMP_RATE_BEATS: [f64; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
pub const PUMP_SPEEDS: [&str; 3] = ["÷2", "×1", "×2"];

pub const SLOT_NAMES: [&str; 36] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24",
    "25", "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36",
];
pub const TIME_LENS: [&str; 6] = ["1 beat", "2 beats", "1 bar", "2 bars", "4 bars", "8 bars"];
pub const TIME_LEN_BEATS: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
pub const HOLDS: [&str; 3] = ["Off", "Last bar", "Next bar"];
pub const POSITIONS: [&str; 2] = ["Song", "Trigger"];

/// Filter mode's 36 types (`filter.rs`).
pub const FILTER_TYPES: [&str; 36] = [
    "LP 6",
    "LP 12",
    "LP 24",
    "LP 36",
    "LP 48",
    "HP 6",
    "HP 12",
    "HP 24",
    "HP 36",
    "HP 48",
    "BP 6",
    "BP 12",
    "BP 24",
    "Notch 12",
    "Notch 24",
    "Peak",
    "All-pass 12",
    "All-pass 24",
    "Ladder LP",
    "Ladder HP",
    "Ladder BP",
    "Diode LP",
    "Comb +",
    "Comb -",
    "Vowel A",
    "Vowel E",
    "Vowel I",
    "Vowel O",
    "Vowel U",
    "Vowel morph",
    "DJ",
    "Low shelf",
    "High shelf",
    "Acid LP",
    "Wide reject",
    "Formant pair",
];
pub const FILTER_RATES: [&str; 8] = ["Free", "1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars", "4 bars"];
pub const FILTER_RATE_BEATS: [f64; 8] = [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
pub const LFO_SHAPES: [&str; 7] = ["Sine", "Triangle", "Saw up", "Saw down", "Square", "S&H", "Drawn"];
pub const ROUTES: [&str; 2] = ["Serial", "Parallel"];
pub const ENV_SOURCES: [&str; 2] = ["Own input", "Sidechain"];

pub const GATE_STEPS: [&str; 6] = ["1/8", "1/16", "1/32", "1/64", "1/8T", "1/16T"];
pub const GATE_STEP_BEATS: [f64; 6] = [0.5, 0.25, 0.125, 0.0625, 1.0 / 3.0, 1.0 / 6.0];

/// Rows every lane has, in this order from the lane's first row.
pub const LANE_ROWS: usize = 5;
pub const LR_DEPTH: usize = 0;
pub const LR_LEN: usize = 1;
pub const LR_BAND: usize = 2;
pub const LR_SMOOTH: usize = 3;
pub const LR_FOLLOW: usize = 4;

/// Every row, in table order.
pub const PARAMS: [ParamDef; 154] = [
    // Draw's face
    pick("pattern", "Pattern", 0.0, &PATTERN_NAMES),
    pick("lane", "Lane", 0.0, &LANES),
    pick("length", "Length", 8.0, &LEN_NAMES),
    knob("depth", "Depth", 0.0, 100.0, 100.0, "%"),
    knob("smooth", "Smooth", 0.0, 100.0, 0.0, "%"),
    pick("band", "Band", 0.0, &BAND_OVERRIDE),
    pick("trigger", "Trigger", 0.0, &TRIGGERS),
    knob("mix", "Mix", 0.0, 100.0, 100.0, "%"),
    // shared
    pick("mode", "Mode", 0.0, &MODES),
    pick("pump.voice", "Pump voice", 0.0, &PUMP_VOICES),
    pick("time.voice", "Time voice", 0.0, &TIME_VOICES),
    pick("filter.voice", "Filter voice", 0.0, &FILTER_VOICES),
    knob("swing", "Swing", 0.0, 75.0, 0.0, "%"),
    toggle("swing.song", "Follow song swing", false),
    knob("out", "Output", -24.0, 12.0, 0.0, "dB"),
    toggle("eco", "Eco", false),
    knob("tension", "Tension", -100.0, 100.0, 0.0, "%"),
    // Trigger page
    pick("det", "Detector", 1.0, &DETECTORS),
    logknob("det.freq", "Detector frequency", 40.0, 12_000.0, 1000.0, "Hz"),
    knob("det.thr", "Threshold", -60.0, 0.0, -24.0, "dB"),
    logknob("det.hold", "Hold-off", 10.0, 1000.0, 60.0, "ms"),
    pick("det.src", "Listen to", 0.0, &SOURCES),
    // MIDI page
    pick("midi.oct", "Pattern octave", 5.0, &OCTAVES),
    pick("midi.quant", "Quantise", 3.0, &QUANTS),
    toggle("midi.retrig", "Retrigger", true),
    knob("midi.vel", "Velocity to depth", 0.0, 100.0, 0.0, "%"),
    toggle("midi.held", "Key-held", false),
    toggle("midi.oneshot", "One-shot", false),
    toggle("midi.switch", "Notes switch patterns", true),
    // Bands page
    logknob("xover.lo", "Low crossover", 40.0, 500.0, 200.0, "Hz"),
    logknob("xover.hi", "High crossover", 1000.0, 10_000.0, 2500.0, "Hz"),
    // Draw page
    logknob("draw.hz", "Free rate", 0.05, 20.0, 1.0, "Hz"),
    knob("squash", "Squash", 0.0, 100.0, 0.0, "%"),
    knob("squash.thr", "Squash threshold", -48.0, 0.0, -18.0, "dB"),
    logknob("squash.ratio", "Squash ratio", 1.0, 100.0, 4.0, ":1"),
    logknob("squash.att", "Squash attack", 0.1, 100.0, 5.0, "ms"),
    logknob("squash.rel", "Squash release", 5.0, 1000.0, 80.0, "ms"),
    // Lanes: depth, length, band, smooth, follow
    knob("volume.depth", "Volume depth", 0.0, 100.0, 100.0, "%"),
    pick("volume.len", "Volume length", 0.0, &LANE_LENS),
    pick("volume.band", "Volume band", 0.0, &BANDS),
    knob("volume.smooth", "Volume smooth", 0.0, 100.0, 0.0, "%"),
    knob("volume.follow", "Volume follow", -100.0, 100.0, 0.0, "%"),
    knob("filter.depth", "Filter depth", 0.0, 100.0, 0.0, "%"),
    pick("filter.len", "Filter length", 0.0, &LANE_LENS),
    pick("filter.band", "Filter band", 0.0, &BANDS),
    knob("filter.smooth", "Filter smooth", 0.0, 100.0, 0.0, "%"),
    knob("filter.follow", "Filter follow", -100.0, 100.0, 0.0, "%"),
    knob("pan.depth", "Pan depth", 0.0, 100.0, 0.0, "%"),
    pick("pan.len", "Pan length", 0.0, &LANE_LENS),
    pick("pan.band", "Pan band", 0.0, &BANDS),
    knob("pan.smooth", "Pan smooth", 0.0, 100.0, 0.0, "%"),
    knob("pan.follow", "Pan follow", -100.0, 100.0, 0.0, "%"),
    knob("width.depth", "Width depth", 0.0, 100.0, 0.0, "%"),
    pick("width.len", "Width length", 0.0, &LANE_LENS),
    pick("width.band", "Width band", 0.0, &BANDS),
    knob("width.smooth", "Width smooth", 0.0, 100.0, 0.0, "%"),
    knob("width.follow", "Width follow", -100.0, 100.0, 0.0, "%"),
    knob("pitch.depth", "Pitch depth", 0.0, 100.0, 0.0, "%"),
    pick("pitch.len", "Pitch length", 0.0, &LANE_LENS),
    pick("pitch.band", "Pitch band", 0.0, &BANDS),
    knob("pitch.smooth", "Pitch smooth", 0.0, 100.0, 0.0, "%"),
    knob("pitch.follow", "Pitch follow", -100.0, 100.0, 0.0, "%"),
    knob("time.depth", "Time depth", 0.0, 100.0, 0.0, "%"),
    pick("time.len", "Time length", 0.0, &LANE_LENS),
    pick("time.band", "Time band", 0.0, &BANDS),
    knob("time.smooth", "Time smooth", 0.0, 100.0, 0.0, "%"),
    knob("time.follow", "Time follow", -100.0, 100.0, 0.0, "%"),
    knob("drive.depth", "Drive depth", 0.0, 100.0, 0.0, "%"),
    pick("drive.len", "Drive length", 0.0, &LANE_LENS),
    pick("drive.band", "Drive band", 0.0, &BANDS),
    knob("drive.smooth", "Drive smooth", 0.0, 100.0, 0.0, "%"),
    knob("drive.follow", "Drive follow", -100.0, 100.0, 0.0, "%"),
    knob("noise.depth", "Noise depth", 0.0, 100.0, 0.0, "%"),
    pick("noise.len", "Noise length", 0.0, &LANE_LENS),
    pick("noise.band", "Noise band", 0.0, &BANDS),
    knob("noise.smooth", "Noise smooth", 0.0, 100.0, 0.0, "%"),
    knob("noise.follow", "Noise follow", -100.0, 100.0, 0.0, "%"),
    knob("crush.depth", "Crush depth", 0.0, 100.0, 0.0, "%"),
    pick("crush.len", "Crush length", 0.0, &LANE_LENS),
    pick("crush.band", "Crush band", 0.0, &BANDS),
    knob("crush.smooth", "Crush smooth", 0.0, 100.0, 0.0, "%"),
    knob("crush.follow", "Crush follow", -100.0, 100.0, 0.0, "%"),
    knob("liquid.depth", "Liquid depth", 0.0, 100.0, 0.0, "%"),
    pick("liquid.len", "Liquid length", 0.0, &LANE_LENS),
    pick("liquid.band", "Liquid band", 0.0, &BANDS),
    knob("liquid.smooth", "Liquid smooth", 0.0, 100.0, 0.0, "%"),
    knob("liquid.follow", "Liquid follow", -100.0, 100.0, 0.0, "%"),
    // Lane page details
    pick("filter.type", "Filter lane type", 1.0, &LANE_FILTERS),
    knob("filter.res", "Filter lane resonance", 0.0, 100.0, 20.0, "%"),
    pick("drive.shape", "Drive shape", 0.0, &DRIVE_SHAPES),
    knob("drive.max", "Drive amount", 0.0, 36.0, 24.0, "dB"),
    knob("pitch.range", "Pitch range", 1.0, 24.0, 12.0, "st"),
    toggle("pitch.snap", "Snap to key", false),
    pick("noise.type", "Noise type", 1.0, &NOISE_TYPES),
    knob("noise.level", "Noise level", -48.0, 0.0, -18.0, "dB"),
    knob("crush.bits", "Crush bits", 2.0, 16.0, 6.0, "bit"),
    logknob("crush.rate", "Crush lowest rate", 200.0, 20_000.0, 2000.0, "Hz"),
    pick("liquid.type", "Liquid type", 0.0, &LIQUID_TYPES),
    knob("liquid.fb", "Liquid feedback", 0.0, 90.0, 50.0, "%"),
    knob("liquid.mix", "Liquid mix", 0.0, 100.0, 50.0, "%"),
    // Pump
    pick("pump.curve", "Curve", 2.0, &PUMP_CURVES),
    pick("pump.rate", "Rate", 2.0, &PUMP_RATES),
    knob("pump.slope", "Slope", -100.0, 100.0, 0.0, "%"),
    knob("pump.low", "Low", 0.0, 100.0, 100.0, "%"),
    knob("pump.high", "High", 0.0, 100.0, 100.0, "%"),
    knob("pump.nudge", "Nudge", -50.0, 50.0, 0.0, "%"),
    logknob("pump.xover", "Pump crossover", 40.0, 1000.0, 120.0, "Hz"),
    pick("pump.speed", "Speed", 1.0, &PUMP_SPEEDS),
    knob("pump.pan", "Pump pan", 0.0, 100.0, 0.0, "%"),
    // Time
    pick("time.slot", "Time slot", 0.0, &SLOT_NAMES),
    pick("time.vslot", "Volume slot", 0.0, &SLOT_NAMES),
    pick("time.length", "Time length", 2.0, &TIME_LENS),
    pick("time.hold", "Hold", 0.0, &HOLDS),
    knob("time.scratch", "Scratch", -100.0, 100.0, 0.0, "%"),
    knob("time.att", "Attack", 0.0, 500.0, 0.0, "ms"),
    knob("time.rel", "Release", 0.0, 1000.0, 0.0, "ms"),
    knob("time.tmix", "Time mix", 0.0, 100.0, 100.0, "%"),
    knob("time.vmix", "Volume mix", 0.0, 100.0, 100.0, "%"),
    knob("time.tension", "Volume tension", -100.0, 100.0, 0.0, "%"),
    pick("time.sync", "Slot change", 0.0, &QUANTS),
    pick("time.pos", "Position", 0.0, &POSITIONS),
    toggle("time.oneshot", "Slot one-shot", false),
    toggle("time.protect", "Attack protect", true),
    logknob("time.inertia", "Scratch inertia", 1.0, 500.0, 40.0, "ms"),
    // Filter
    pick("flt.type", "Type", 1.0, &FILTER_TYPES),
    logknob("flt.cutoff", "Cutoff", 20.0, 20_000.0, 1000.0, "Hz"),
    knob("flt.res", "Resonance", 0.0, 100.0, 20.0, "%"),
    knob("flt.drive", "Drive", 0.0, 24.0, 0.0, "dB"),
    knob("flt.move", "Move", -5.0, 5.0, 0.0, "oct"),
    pick("flt.rate", "Rate", 3.0, &FILTER_RATES),
    knob("flt.follow", "Follow", -6.0, 6.0, 0.0, "oct"),
    pick("flt.shape", "LFO shape", 0.0, &LFO_SHAPES),
    logknob("flt.hz", "Free rate", 0.05, 20.0, 1.0, "Hz"),
    knob("flt.stereo", "Stereo phase", 0.0, 180.0, 0.0, "°"),
    logknob("flt.eatt", "Follow attack", 1.0, 200.0, 10.0, "ms"),
    logknob("flt.erel", "Follow release", 10.0, 1000.0, 150.0, "ms"),
    pick("flt.esrc", "Follow source", 0.0, &ENV_SOURCES),
    toggle("flt2.on", "Second filter", false),
    pick("flt2.type", "Second type", 6.0, &FILTER_TYPES),
    logknob("flt2.cutoff", "Second cutoff", 20.0, 20_000.0, 200.0, "Hz"),
    knob("flt2.res", "Second resonance", 0.0, 100.0, 20.0, "%"),
    pick("flt.route", "Routing", 0.0, &ROUTES),
    knob("flt.morph", "Morph", 0.0, 100.0, 0.0, "%"),
    toggle("flt.clip", "Soft clip", true),
    // Trance Gate
    pick("gate.steps", "Steps", 1.0, &GATE_STEPS),
    knob("gate.len", "Gate", 0.0, 100.0, 80.0, "%"),
    knob("gate.shape", "Shape", 0.0, 100.0, 20.0, "%"),
    knob("gate.floor", "Floor", 0.0, 100.0, 0.0, "%"),
    pick("gate.band", "Gate band", 0.0, &BANDS),
    knob("gate.euclid", "Euclid pulses", 0.0, 64.0, 0.0, ""),
    knob("gate.rotate", "Euclid rotate", 0.0, 63.0, 0.0, ""),
    knob("gate.count", "Euclid steps", 1.0, 64.0, 16.0, ""),
    knob("gate.density", "Density", 0.0, 100.0, 100.0, "%"),
    toggle("gate.stereo", "Left/right patterns", false),
];

/// Rows in the table (also the value-set size `swap_data` takes: `[f32; N]`).
pub const N: usize = PARAMS.len();

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Row index of `id`, at compile time.
pub const fn row(id: &str) -> usize {
    let mut i = 0;
    while i < PARAMS.len() {
        if same(PARAMS[i].id, id) {
            return i;
        }
        i += 1;
    }
    panic!("no such row")
}

pub mod idx {
    use super::row;
    pub const PATTERN: usize = row("pattern");
    pub const LANE: usize = row("lane");
    pub const LENGTH: usize = row("length");
    pub const DEPTH: usize = row("depth");
    pub const SMOOTH: usize = row("smooth");
    pub const BAND: usize = row("band");
    pub const TRIGGER: usize = row("trigger");
    pub const MIX: usize = row("mix");
    pub const MODE: usize = row("mode");
    pub const PUMP_VOICE: usize = row("pump.voice");
    pub const TIME_VOICE: usize = row("time.voice");
    pub const FILTER_VOICE: usize = row("filter.voice");
    pub const SWING: usize = row("swing");
    pub const SWING_SONG: usize = row("swing.song");
    pub const OUT: usize = row("out");
    pub const ECO: usize = row("eco");
    pub const TENSION: usize = row("tension");
    pub const DET: usize = row("det");
    pub const DET_FREQ: usize = row("det.freq");
    pub const DET_THR: usize = row("det.thr");
    pub const DET_HOLD: usize = row("det.hold");
    pub const DET_SRC: usize = row("det.src");
    pub const OCT: usize = row("midi.oct");
    pub const QUANT: usize = row("midi.quant");
    pub const RETRIG: usize = row("midi.retrig");
    pub const VEL: usize = row("midi.vel");
    pub const HELD: usize = row("midi.held");
    pub const ONESHOT: usize = row("midi.oneshot");
    pub const SWITCH: usize = row("midi.switch");
    pub const XLO: usize = row("xover.lo");
    pub const XHI: usize = row("xover.hi");
    pub const DRAW_HZ: usize = row("draw.hz");
    pub const SQ: usize = row("squash");
    pub const SQ_THR: usize = row("squash.thr");
    pub const SQ_RATIO: usize = row("squash.ratio");
    pub const SQ_ATT: usize = row("squash.att");
    pub const SQ_REL: usize = row("squash.rel");
    pub const LANE0: usize = row("volume.depth");
    pub const F_TYPE: usize = row("filter.type");
    pub const F_RES: usize = row("filter.res");
    pub const DRV_SHAPE: usize = row("drive.shape");
    pub const DRV_MAX: usize = row("drive.max");
    pub const P_RANGE: usize = row("pitch.range");
    pub const P_SNAP: usize = row("pitch.snap");
    pub const N_TYPE: usize = row("noise.type");
    pub const N_LEVEL: usize = row("noise.level");
    pub const C_BITS: usize = row("crush.bits");
    pub const C_RATE: usize = row("crush.rate");
    pub const LQ_TYPE: usize = row("liquid.type");
    pub const LQ_FB: usize = row("liquid.fb");
    pub const LQ_MIX: usize = row("liquid.mix");
    pub const PU_CURVE: usize = row("pump.curve");
    pub const PU_RATE: usize = row("pump.rate");
    pub const PU_SLOPE: usize = row("pump.slope");
    pub const PU_LOW: usize = row("pump.low");
    pub const PU_HIGH: usize = row("pump.high");
    pub const PU_NUDGE: usize = row("pump.nudge");
    pub const PU_XOVER: usize = row("pump.xover");
    pub const PU_SPEED: usize = row("pump.speed");
    pub const PU_PAN: usize = row("pump.pan");
    pub const T_SLOT: usize = row("time.slot");
    pub const V_SLOT: usize = row("time.vslot");
    pub const T_LEN: usize = row("time.length");
    pub const T_HOLD: usize = row("time.hold");
    pub const T_SCRATCH: usize = row("time.scratch");
    pub const T_ATT: usize = row("time.att");
    pub const T_REL: usize = row("time.rel");
    pub const T_TMIX: usize = row("time.tmix");
    pub const T_VMIX: usize = row("time.vmix");
    pub const T_TENSION: usize = row("time.tension");
    pub const T_SYNC: usize = row("time.sync");
    pub const T_POS: usize = row("time.pos");
    pub const T_ONESHOT: usize = row("time.oneshot");
    pub const T_PROTECT: usize = row("time.protect");
    pub const T_INERTIA: usize = row("time.inertia");
    pub const FI_TYPE: usize = row("flt.type");
    pub const FI_CUTOFF: usize = row("flt.cutoff");
    pub const FI_RES: usize = row("flt.res");
    pub const FI_DRIVE: usize = row("flt.drive");
    pub const FI_MOVE: usize = row("flt.move");
    pub const FI_RATE: usize = row("flt.rate");
    pub const FI_FOLLOW: usize = row("flt.follow");
    pub const FI_SHAPE: usize = row("flt.shape");
    pub const FI_HZ: usize = row("flt.hz");
    pub const FI_STEREO: usize = row("flt.stereo");
    pub const FI_EATT: usize = row("flt.eatt");
    pub const FI_EREL: usize = row("flt.erel");
    pub const FI_ESRC: usize = row("flt.esrc");
    pub const FI2_ON: usize = row("flt2.on");
    pub const FI2_TYPE: usize = row("flt2.type");
    pub const FI2_CUTOFF: usize = row("flt2.cutoff");
    pub const FI2_RES: usize = row("flt2.res");
    pub const FI_ROUTE: usize = row("flt.route");
    pub const FI_MORPH: usize = row("flt.morph");
    pub const FI_CLIP: usize = row("flt.clip");
    pub const G_STEPS: usize = row("gate.steps");
    pub const G_LEN: usize = row("gate.len");
    pub const G_SHAPE: usize = row("gate.shape");
    pub const G_FLOOR: usize = row("gate.floor");
    pub const G_BAND: usize = row("gate.band");
    pub const G_EUCLID: usize = row("gate.euclid");
    pub const G_ROTATE: usize = row("gate.rotate");
    pub const G_COUNT: usize = row("gate.count");
    pub const G_DENSITY: usize = row("gate.density");
    pub const G_STEREO: usize = row("gate.stereo");
}

use idx::*;

/// Each mode's main face, in the design's order; slot 8 is always MIX.
pub const FACES: [[usize; 8]; 5] = [
    [PATTERN, LANE, LENGTH, DEPTH, SMOOTH, BAND, TRIGGER, MIX],
    [PU_CURVE, PU_RATE, PU_SLOPE, TRIGGER, PU_LOW, PU_HIGH, PU_NUDGE, MIX],
    [T_SLOT, V_SLOT, T_LEN, T_HOLD, T_SCRATCH, T_ATT, T_REL, MIX],
    [FI_TYPE, FI_CUTOFF, FI_RES, FI_DRIVE, FI_MOVE, FI_RATE, FI_FOLLOW, MIX],
    [PATTERN, G_STEPS, G_LEN, G_SHAPE, SWING, G_FLOOR, G_BAND, MIX],
];

/// Plain-words tooltips the design gives.
pub const TIPS: [(usize, &str); 8] = [
    (DEPTH, "how far it moves"),
    (SMOOTH, "softer edges"),
    (PU_SLOPE, "fits a short or long kick"),
    (FI_MOVE, "LFO depth"),
    (FI_FOLLOW, "opens when it's loud"),
    (G_LEN, "how long each step stays open"),
    (G_FLOOR, "how quiet the gaps get"),
    (MIX, "in Pump: how deep it ducks"),
];

/// Lane rows `lane` has (its first row).
pub const fn lane_first(l: usize) -> usize {
    LANE0 + l * LANE_ROWS
}

/// The table's defaults, boxed for `swap_data`.
pub fn defaults() -> Box<[f32; N]> {
    crate::dsp::suite::kit::values_box::<N>(&PARAMS)
}
