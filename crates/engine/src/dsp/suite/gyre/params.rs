//! Gyre's parameter table: one row per user control, one table for every mode.
//!
//! - Rows 0–7 are the main face of **Chorus** (the first mode); every mode's face is in
//!   [`FACES`] (slot 8 is always Mix). Row 8 is the mode switch.
//! - Ids are namespaced by mode (`chorus.rate`, `flange.rate`); shared rows have no prefix.
//! - [`idx`] holds every row's index, resolved at compile time from its id ([`row`]).
//! - Song data the engine fills later rides in rows: `song_key` (the key's root, 0 = none) and
//!   `midi_note` (the last played note, for MIDI-tracked ring mod and flanging).
//! - `voice` picks Gyre's own engine or the **Classic** compat voice (the untouched engine
//!   Chorus, Phaser or Stereo with their own parameter blocks) in Chorus, Phase and Width.

use super::super::kit::{knob, logknob, pick, toggle, ParamDef};

pub const MODES: [&str; 7] = ["Chorus", "Flange", "Phase", "Rotary", "Tremolo", "Shift", "Width"];
pub const MODE_CHORUS: usize = 0;
pub const MODE_FLANGE: usize = 1;
pub const MODE_PHASE: usize = 2;
pub const MODE_ROTARY: usize = 3;
pub const MODE_TREMOLO: usize = 4;
pub const MODE_SHIFT: usize = 5;
pub const MODE_WIDTH: usize = 6;

/// Mix the UI should load when the user switches to each mode (Width, Rotary and Tremolo are
/// whole-signal processors; the rest blend with the dry).
pub const MODE_MIX_DEFAULT: [f32; 7] = [50.0, 50.0, 50.0, 100.0, 100.0, 50.0, 100.0];

pub const VOICES: [&str; 2] = ["Gyre", "Classic"];
pub const QUALITY: [&str; 2] = ["Quality", "Eco"];

pub const CHORUS_STYLES: [&str; 6] = ["Chorus", "Ensemble", "Vibrato", "Doubler", "Dimension", "Multi"];
pub const DOUBLER_CHARS: [&str; 3] = ["Tight", "Wide", "Thick"];
pub const FLANGE_STYLES: [&str; 5] = ["Classic", "Through-zero", "Barberpole up", "Barberpole down", "Multi-voice"];
pub const FLANGE_MOVES: [&str; 4] = ["LFO", "Step", "Envelope", "Random"];
pub const PHASE_MOVES: [&str; 6] = ["LFO", "Rhythm", "Step", "Random", "Envelope", "MIDI"];
pub const PHASE_STAGES: [&str; 12] = ["2", "4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24"];
pub const PHASE_CHARS: [&str; 6] = ["Classic", "Deep", "Resonant", "Notch spread", "Vintage drift", "Barberpole"];
pub const ROT_SPEEDS: [&str; 3] = ["Slow", "Fast", "Brake"];
pub const ROT_CABS: [&str; 4] = ["Off", "Open", "Closed", "Small"];
pub const TREM_TYPES: [&str; 3] = ["Tremolo", "Autopan", "Harmonic"];
pub const PAN_LAWS: [&str; 2] = ["Equal power", "Linear"];
pub const SHIFT_TYPES: [&str; 3] = ["Shift", "Ring", "Echo"];
pub const DIRECTIONS: [&str; 3] = ["Up", "Down", "Both"];
pub const KEY_TRACK: [&str; 3] = ["Off", "Song key", "MIDI note"];
pub const CARRIERS: [&str; 3] = ["Sine", "Triangle", "Square"];
pub const WIDTH_BANDS: [&str; 4] = ["1", "2", "3", "4"];
pub const SPREAD_METHODS: [&str; 2] = ["Velvet", "Comb pair"];
pub const HAAS: [&str; 3] = ["Off", "Safe", "Plain"];
pub const SIDES: [&str; 2] = ["Left", "Right"];
pub const BAND_TARGETS: [&str; 4] = ["All", "Lows", "Mids", "Highs"];
pub const DUCK_SRC: [&str; 2] = ["Self", "Key"];
pub const SYNCS: [&str; 2] = ["Hz", "Tempo"];
pub const RETRIG: [&str; 3] = ["Free", "Bar", "Note"];
pub const KEYS: [&str; 13] = ["None", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub use super::lfo::{DIVS, SHAPES};

pub const PARAMS: &[ParamDef] = &[
    // ---- Chorus face (rows 0-7)
    pick("chorus.style", "Style", 0.0, &CHORUS_STYLES),
    logknob("chorus.rate", "Rate", 0.02, 10.0, 0.6, "Hz"),
    knob("chorus.depth", "Depth", 0.0, 100.0, 40.0, "%"),
    knob("chorus.delay", "Delay", 1.0, 50.0, 12.0, "ms"),
    knob("chorus.voices", "Voices", 1.0, 8.0, 2.0, ""),
    knob("chorus.width", "Width", 0.0, 200.0, 100.0, "%"),
    logknob("chorus.tone", "Tone", 1000.0, 20_000.0, 12_000.0, "Hz"),
    knob("mix", "Mix", 0.0, 100.0, 50.0, "%"),
    // ---- shared
    pick("mode", "Mode", 0.0, &MODES),
    pick("voice", "Voice", 0.0, &VOICES),
    pick("quality", "Quality", 0.0, &QUALITY),
    toggle("safe", "Mono safe", false),
    knob("out", "Output", -24.0, 12.0, 0.0, "dB"),
    // LFO page
    pick("lfo.shape", "LFO shape", 0.0, &SHAPES),
    pick("lfo.sync", "LFO sync", 0.0, &SYNCS),
    pick("lfo.div", "LFO division", 11.0, &DIVS),
    pick("lfo.retrig", "Retrigger", 0.0, &RETRIG),
    knob("lfo.smooth", "LFO smoothing", 0.0, 100.0, 0.0, "%"),
    // rhythm steps (Phase Rhythm move; step length = LFO division)
    knob("rhythm.steps", "Rhythm steps", 1.0, 8.0, 8.0, ""),
    knob("rhythm.s1", "Step 1", 0.0, 100.0, 100.0, "%"),
    knob("rhythm.s2", "Step 2", 0.0, 100.0, 0.0, "%"),
    knob("rhythm.s3", "Step 3", 0.0, 100.0, 60.0, "%"),
    knob("rhythm.s4", "Step 4", 0.0, 100.0, 0.0, "%"),
    knob("rhythm.s5", "Step 5", 0.0, 100.0, 100.0, "%"),
    knob("rhythm.s6", "Step 6", 0.0, 100.0, 30.0, "%"),
    knob("rhythm.s7", "Step 7", 0.0, 100.0, 80.0, "%"),
    knob("rhythm.s8", "Step 8", 0.0, 100.0, 0.0, "%"),
    // Bands page
    toggle("safe_bass", "Safe bass", false),
    logknob("safe_hz", "Safe bass below", 40.0, 500.0, 150.0, "Hz"),
    pick("band", "Act on", 0.0, &BAND_TARGETS),
    logknob("band.lo", "Low crossover", 60.0, 1500.0, 250.0, "Hz"),
    logknob("band.hi", "High crossover", 1000.0, 12_000.0, 3000.0, "Hz"),
    // Duck page
    knob("duck", "Duck", 0.0, 100.0, 0.0, "%"),
    pick("duck.src", "Duck source", 0.0, &DUCK_SRC),
    logknob("duck.release", "Duck release", 20.0, 1000.0, 150.0, "ms"),
    // song data (the engine fills these)
    pick("song_key", "Song key", 0.0, &KEYS),
    knob("midi_note", "MIDI note", 0.0, 127.0, 60.0, ""),
    // ---- Chorus deep page
    knob("chorus.fb", "Feedback", -90.0, 90.0, 0.0, "%"),
    knob("chorus.spread", "Voice spread", 0.0, 100.0, 70.0, "%"),
    toggle("chorus.dim1", "Dimension 1", true),
    toggle("chorus.dim2", "Dimension 2", false),
    toggle("chorus.dim3", "Dimension 3", false),
    toggle("chorus.dim4", "Dimension 4", false),
    pick("chorus.char", "Doubler character", 0.0, &DOUBLER_CHARS),
    knob("chorus.detune", "Doubler detune", 0.0, 50.0, 9.0, "cents"),
    logknob("chorus.focus_lo", "Focus low", 20.0, 2000.0, 20.0, "Hz"),
    logknob("chorus.focus_hi", "Focus high", 1000.0, 20_000.0, 20_000.0, "Hz"),
    // ---- Flange
    pick("flange.style", "Style", 0.0, &FLANGE_STYLES),
    logknob("flange.rate", "Rate", 0.01, 10.0, 0.15, "Hz"),
    knob("flange.depth", "Depth", 0.0, 100.0, 70.0, "%"),
    logknob("flange.center", "Center", 0.2, 20.0, 2.5, "ms"),
    knob("flange.fb", "Feedback", -95.0, 95.0, 50.0, "%"),
    knob("flange.spread", "Spread", 0.0, 180.0, 90.0, "°"),
    pick("flange.move", "Move", 0.0, &FLANGE_MOVES),
    logknob("flange.range", "Delay range", 2.0, 60.0, 10.0, "ms"),
    knob("flange.voices", "Voices", 1.0, 4.0, 2.0, ""),
    knob("flange.spacing", "Voice spacing", 0.0, 100.0, 35.0, "%"),
    pick("flange.key", "Key-tuned", 0.0, &KEY_TRACK),
    knob("flange.octave", "Comb octave", -2.0, 4.0, 1.0, ""),
    knob("flange.diffuse", "Diffusion", 0.0, 100.0, 0.0, "%"),
    // ---- Phase
    pick("phase.stages", "Stages", 1.0, &PHASE_STAGES),
    logknob("phase.rate", "Rate", 0.01, 10.0, 0.4, "Hz"),
    knob("phase.depth", "Depth", 0.0, 100.0, 70.0, "%"),
    logknob("phase.center", "Center", 50.0, 12_000.0, 800.0, "Hz"),
    knob("phase.fb", "Feedback", -95.0, 95.0, 0.0, "%"),
    knob("phase.stereo", "Stereo", 0.0, 180.0, 90.0, "°"),
    pick("phase.move", "Move", 0.0, &PHASE_MOVES),
    pick("phase.char", "Character", 0.0, &PHASE_CHARS),
    knob("phase.spacing", "Stage spacing", 0.0, 100.0, 0.0, "%"),
    knob("phase.colour", "Colour", -100.0, 100.0, 0.0, "%"),
    // ---- Rotary
    pick("rot.speed", "Speed", 0.0, &ROT_SPEEDS),
    knob("rot.accel", "Accel", 0.0, 100.0, 50.0, "%"),
    knob("rot.balance", "Balance", -100.0, 100.0, 0.0, "%"),
    knob("rot.distance", "Distance", 0.0, 100.0, 40.0, "%"),
    knob("rot.drive", "Drive", 0.0, 100.0, 20.0, "%"),
    knob("rot.spread", "Spread", 0.0, 100.0, 70.0, "%"),
    pick("rot.cab", "Cabinet", 1.0, &ROT_CABS),
    knob("rot.horn_slow", "Horn slow", 0.3, 2.0, 0.83, "Hz"),
    knob("rot.horn_fast", "Horn fast", 4.0, 9.0, 6.75, "Hz"),
    knob("rot.drum_slow", "Drum slow", 0.2, 2.0, 0.67, "Hz"),
    knob("rot.drum_fast", "Drum fast", 3.0, 8.0, 5.9, "Hz"),
    logknob("rot.brake", "Brake time", 0.3, 10.0, 2.0, "s"),
    // ---- Tremolo
    pick("trem.type", "Type", 0.0, &TREM_TYPES),
    logknob("trem.rate", "Rate", 0.05, 20.0, 4.0, "Hz"),
    knob("trem.depth", "Depth", 0.0, 100.0, 60.0, "%"),
    knob("trem.shape", "Shape", 0.0, 100.0, 0.0, "%"),
    knob("trem.stereo", "Stereo", 0.0, 180.0, 0.0, "°"),
    knob("trem.follow", "Follow", 0.0, 100.0, 0.0, "%"),
    logknob("trem.xover", "Harmonic crossover", 150.0, 4000.0, 800.0, "Hz"),
    pick("trem.law", "Pan law", 0.0, &PAN_LAWS),
    // ---- Shift
    pick("shift.type", "Type", 0.0, &SHIFT_TYPES),
    logknob("shift.amount", "Amount", 0.1, 5000.0, 100.0, "Hz"),
    pick("shift.dir", "Direction", 0.0, &DIRECTIONS),
    knob("shift.fb", "Feedback", -110.0, 110.0, 0.0, "%"),
    logknob("shift.delay", "Delay", 1.0, 2000.0, 250.0, "ms"),
    pick("shift.key", "Key", 0.0, &KEY_TRACK),
    logknob("shift.tone", "Tone", 1000.0, 20_000.0, 20_000.0, "Hz"),
    pick("shift.carrier", "Carrier", 0.0, &CARRIERS),
    knob("shift.octave", "Carrier octave", -3.0, 4.0, 0.0, ""),
    logknob("shift.lowcut", "Echo low cut", 20.0, 2000.0, 60.0, "Hz"),
    logknob("shift.highcut", "Echo high cut", 1000.0, 20_000.0, 12_000.0, "Hz"),
    toggle("shift.sync", "Echo sync", false),
    pick("shift.div", "Echo division", 6.0, &DIVS),
    toggle("shift.monoin", "Mono in", false),
    // ---- Width
    knob("width.width", "Width", 0.0, 200.0, 100.0, "%"),
    knob("width.spread", "Spread", 0.0, 100.0, 0.0, "%"),
    knob("width.bass", "Bass mono", 0.0, 500.0, 0.0, "Hz"),
    pick("width.bands", "Bands", 0.0, &WIDTH_BANDS),
    knob("width.mid", "Mid", -24.0, 12.0, 0.0, "dB"),
    knob("width.side", "Side", -24.0, 12.0, 0.0, "dB"),
    knob("width.pan", "Pan", -100.0, 100.0, 0.0, "%"),
    knob("width.b1", "Band 1 width", 0.0, 200.0, 100.0, "%"),
    knob("width.b2", "Band 2 width", 0.0, 200.0, 100.0, "%"),
    knob("width.b3", "Band 3 width", 0.0, 200.0, 100.0, "%"),
    knob("width.b4", "Band 4 width", 0.0, 200.0, 100.0, "%"),
    logknob("width.x1", "Crossover 1", 40.0, 1000.0, 200.0, "Hz"),
    logknob("width.x2", "Crossover 2", 300.0, 6000.0, 2000.0, "Hz"),
    logknob("width.x3", "Crossover 3", 2000.0, 16_000.0, 8000.0, "Hz"),
    pick("width.method", "Spread method", 0.0, &SPREAD_METHODS),
    pick("width.haas", "Haas", 0.0, &HAAS),
    logknob("width.haas_ms", "Haas time", 0.5, 30.0, 8.0, "ms"),
    pick("width.haas_side", "Haas side", 1.0, &SIDES),
    knob("width.haas_mix", "Haas amount", 0.0, 100.0, 50.0, "%"),
    logknob("width.sidecut", "Side low cut", 20.0, 1000.0, 20.0, "Hz"),
    toggle("width.pol_l", "Invert left", false),
    toggle("width.pol_r", "Invert right", false),
    toggle("width.swap", "Swap", false),
    knob("width.gain", "Gain", -24.0, 24.0, 0.0, "dB"),
];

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

/// The row of `id` (compile time; panics on an unknown id, so a typo fails the build).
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

/// Rows in the table.
pub const COUNT: usize = PARAMS.len();
/// The value-set size Gyre takes through `swap_data` (`[f32; SLOTS]`).
pub const SLOTS: usize = 192;
const _: () = assert!(COUNT <= SLOTS);

pub mod idx {
    use super::row;
    pub const CH_STYLE: usize = row("chorus.style");
    pub const CH_RATE: usize = row("chorus.rate");
    pub const CH_DEPTH: usize = row("chorus.depth");
    pub const CH_DELAY: usize = row("chorus.delay");
    pub const CH_VOICES: usize = row("chorus.voices");
    pub const CH_WIDTH: usize = row("chorus.width");
    pub const CH_TONE: usize = row("chorus.tone");
    pub const MIX: usize = row("mix");
    pub const MODE: usize = row("mode");
    pub const VOICE: usize = row("voice");
    pub const QUALITY: usize = row("quality");
    pub const SAFE: usize = row("safe");
    pub const OUT: usize = row("out");
    pub const LFO_SHAPE: usize = row("lfo.shape");
    pub const LFO_SYNC: usize = row("lfo.sync");
    pub const LFO_DIV: usize = row("lfo.div");
    pub const LFO_RETRIG: usize = row("lfo.retrig");
    pub const LFO_SMOOTH: usize = row("lfo.smooth");
    pub const RH_STEPS: usize = row("rhythm.steps");
    pub const RH_S1: usize = row("rhythm.s1");
    pub const SAFE_BASS: usize = row("safe_bass");
    pub const SAFE_HZ: usize = row("safe_hz");
    pub const BAND: usize = row("band");
    pub const BAND_LO: usize = row("band.lo");
    pub const BAND_HI: usize = row("band.hi");
    pub const DUCK: usize = row("duck");
    pub const DUCK_SRC: usize = row("duck.src");
    pub const DUCK_REL: usize = row("duck.release");
    pub const SONG_KEY: usize = row("song_key");
    pub const MIDI_NOTE: usize = row("midi_note");
    pub const CH_FB: usize = row("chorus.fb");
    pub const CH_SPREAD: usize = row("chorus.spread");
    pub const CH_DIM1: usize = row("chorus.dim1");
    pub const CH_CHAR: usize = row("chorus.char");
    pub const CH_DETUNE: usize = row("chorus.detune");
    pub const CH_FOCUS_LO: usize = row("chorus.focus_lo");
    pub const CH_FOCUS_HI: usize = row("chorus.focus_hi");
    pub const FL_STYLE: usize = row("flange.style");
    pub const FL_RATE: usize = row("flange.rate");
    pub const FL_DEPTH: usize = row("flange.depth");
    pub const FL_CENTER: usize = row("flange.center");
    pub const FL_FB: usize = row("flange.fb");
    pub const FL_SPREAD: usize = row("flange.spread");
    pub const FL_MOVE: usize = row("flange.move");
    pub const FL_RANGE: usize = row("flange.range");
    pub const FL_VOICES: usize = row("flange.voices");
    pub const FL_SPACING: usize = row("flange.spacing");
    pub const FL_KEY: usize = row("flange.key");
    pub const FL_OCTAVE: usize = row("flange.octave");
    pub const FL_DIFFUSE: usize = row("flange.diffuse");
    pub const PH_STAGES: usize = row("phase.stages");
    pub const PH_RATE: usize = row("phase.rate");
    pub const PH_DEPTH: usize = row("phase.depth");
    pub const PH_CENTER: usize = row("phase.center");
    pub const PH_FB: usize = row("phase.fb");
    pub const PH_STEREO: usize = row("phase.stereo");
    pub const PH_MOVE: usize = row("phase.move");
    pub const PH_CHAR: usize = row("phase.char");
    pub const PH_SPACING: usize = row("phase.spacing");
    pub const PH_COLOUR: usize = row("phase.colour");
    pub const ROT_SPEED: usize = row("rot.speed");
    pub const ROT_ACCEL: usize = row("rot.accel");
    pub const ROT_BALANCE: usize = row("rot.balance");
    pub const ROT_DISTANCE: usize = row("rot.distance");
    pub const ROT_DRIVE: usize = row("rot.drive");
    pub const ROT_SPREAD: usize = row("rot.spread");
    pub const ROT_CAB: usize = row("rot.cab");
    pub const ROT_HORN_SLOW: usize = row("rot.horn_slow");
    pub const ROT_HORN_FAST: usize = row("rot.horn_fast");
    pub const ROT_DRUM_SLOW: usize = row("rot.drum_slow");
    pub const ROT_DRUM_FAST: usize = row("rot.drum_fast");
    pub const ROT_BRAKE: usize = row("rot.brake");
    pub const TR_TYPE: usize = row("trem.type");
    pub const TR_RATE: usize = row("trem.rate");
    pub const TR_DEPTH: usize = row("trem.depth");
    pub const TR_SHAPE: usize = row("trem.shape");
    pub const TR_STEREO: usize = row("trem.stereo");
    pub const TR_FOLLOW: usize = row("trem.follow");
    pub const TR_XOVER: usize = row("trem.xover");
    pub const TR_LAW: usize = row("trem.law");
    pub const SH_TYPE: usize = row("shift.type");
    pub const SH_AMOUNT: usize = row("shift.amount");
    pub const SH_DIR: usize = row("shift.dir");
    pub const SH_FB: usize = row("shift.fb");
    pub const SH_DELAY: usize = row("shift.delay");
    pub const SH_KEY: usize = row("shift.key");
    pub const SH_TONE: usize = row("shift.tone");
    pub const SH_CARRIER: usize = row("shift.carrier");
    pub const SH_OCTAVE: usize = row("shift.octave");
    pub const SH_LOWCUT: usize = row("shift.lowcut");
    pub const SH_HIGHCUT: usize = row("shift.highcut");
    pub const SH_SYNC: usize = row("shift.sync");
    pub const SH_DIV: usize = row("shift.div");
    pub const SH_MONOIN: usize = row("shift.monoin");
    pub const W_WIDTH: usize = row("width.width");
    pub const W_SPREAD: usize = row("width.spread");
    pub const W_BASS: usize = row("width.bass");
    pub const W_BANDS: usize = row("width.bands");
    pub const W_MID: usize = row("width.mid");
    pub const W_SIDE: usize = row("width.side");
    pub const W_PAN: usize = row("width.pan");
    pub const W_B1: usize = row("width.b1");
    pub const W_X1: usize = row("width.x1");
    pub const W_METHOD: usize = row("width.method");
    pub const W_HAAS: usize = row("width.haas");
    pub const W_HAAS_MS: usize = row("width.haas_ms");
    pub const W_HAAS_SIDE: usize = row("width.haas_side");
    pub const W_HAAS_MIX: usize = row("width.haas_mix");
    pub const W_SIDECUT: usize = row("width.sidecut");
    pub const W_POL_L: usize = row("width.pol_l");
    pub const W_POL_R: usize = row("width.pol_r");
    pub const W_SWAP: usize = row("width.swap");
    pub const W_GAIN: usize = row("width.gain");
}

/// Each mode's eight face controls, in the design's order (slot 8 is Mix). Tremolo's slot 7 is
/// the shared Duck row.
pub const FACES: [[usize; 8]; 7] = [
    [idx::CH_STYLE, idx::CH_RATE, idx::CH_DEPTH, idx::CH_DELAY, idx::CH_VOICES, idx::CH_WIDTH, idx::CH_TONE, idx::MIX],
    [idx::FL_STYLE, idx::FL_RATE, idx::FL_DEPTH, idx::FL_CENTER, idx::FL_FB, idx::FL_SPREAD, idx::FL_MOVE, idx::MIX],
    [idx::PH_STAGES, idx::PH_RATE, idx::PH_DEPTH, idx::PH_CENTER, idx::PH_FB, idx::PH_STEREO, idx::PH_MOVE, idx::MIX],
    [idx::ROT_SPEED, idx::ROT_ACCEL, idx::ROT_BALANCE, idx::ROT_DISTANCE, idx::ROT_DRIVE, idx::ROT_SPREAD, idx::ROT_CAB, idx::MIX],
    [idx::TR_TYPE, idx::TR_RATE, idx::TR_DEPTH, idx::TR_SHAPE, idx::TR_STEREO, idx::TR_FOLLOW, idx::DUCK, idx::MIX],
    [idx::SH_TYPE, idx::SH_AMOUNT, idx::SH_DIR, idx::SH_FB, idx::SH_DELAY, idx::SH_KEY, idx::SH_TONE, idx::MIX],
    [idx::W_WIDTH, idx::W_SPREAD, idx::W_BASS, idx::W_BANDS, idx::W_MID, idx::W_SIDE, idx::W_PAN, idx::MIX],
];

/// The face's plain-words tooltips (the design's wording).
pub fn tooltip(row: usize) -> Option<&'static str> {
    Some(match row {
        idx::CH_DEPTH => "how much it wobbles",
        idx::CH_TONE => "darker, like old gear",
        idx::FL_CENTER => "where the sweep sits",
        idx::FL_FB => "more metal",
        idx::ROT_ACCEL => "how fast it speeds up",
        idx::ROT_DISTANCE => "mic closer or further",
        idx::TR_SHAPE => "smooth to choppy",
        idx::TR_FOLLOW => "faster when louder",
        idx::SH_KEY => "follow the song's key",
        idx::W_WIDTH => "narrow to wide",
        idx::W_SPREAD => "wider, still safe in mono",
        idx::SAFE => "keeps the mono sum exactly as it was",
        idx::SAFE_BASS => "keeps the lows out of the effect",
        idx::DUCK => "effect dips on each hit, so drums keep their punch",
        _ => return None,
    })
}
