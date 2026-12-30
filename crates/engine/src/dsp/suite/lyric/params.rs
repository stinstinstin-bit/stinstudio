//! Lyric's parameter table: one row per user control, every mode in one table.
//!
//! - Rows 0–7 are the main face of **Tune** (the first mode) in the doc's order: Key, Scale,
//!   Speed, Humanize, Flex, Vibrato, Formant, Mix. [`FACES`] lists every mode's eight face rows.
//!   Row 8 is the mode switch.
//! - Ids are namespaced by mode (`tune.speed`, `level.amount`); the shared strip has no prefix.
//! - Song data the engine fills later rides in rows (as Expanse and Build do): `song_key`
//!   (0 none, 1..12 = C..B), `song_scale` (0 unknown, 1.. = `Project::scale + 1`) and
//!   `song_chord` (the chord sounding now as a 12-bit pitch-class mask, bit 0 = C; 0 = none).
//!   Song-follow choices ("Song" in Key and Scale) read them.
//! - The Legacy rows (built once, off the audio thread, by [`table`]) carry the old effects'
//!   own parameters with their catalog ranges and defaults, in catalog order (`ltune.retune`,
//!   `lrider.look` …), so an old insert maps one to one and reaches the old code unchanged.
//!   The old Leveler's look-ahead labels are shown in English (same values, same order).

use std::sync::OnceLock;

use crate::dsp::suite::kit::{knob, logknob, pick, toggle, ParamDef};
use crate::model::FxKind;

pub const MODES: [&str; 7] = ["Tune", "Edit", "Voice", "Level", "Clean", "Talk", "Legacy"];
pub const MODE_TUNE: usize = 0;
pub const MODE_EDIT: usize = 1;
pub const MODE_VOICE: usize = 2;
pub const MODE_LEVEL: usize = 3;
pub const MODE_CLEAN: usize = 4;
pub const MODE_TALK: usize = 5;
pub const MODE_LEGACY: usize = 6;

pub const KEYS: [&str; 13] = ["Song", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub const SONG_KEYS: [&str; 13] = ["None", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// Scale choices: "Song", then `pitch::scale_mask` ids 0..=11.
pub const SCALES: [&str; 13] = [
    "Song",
    "Chromatic",
    "Major",
    "Minor",
    "Maj pent",
    "Min pent",
    "Harm minor",
    "Blues",
    "Dorian",
    "Phrygian",
    "Phryg dom",
    "Lydian",
    "Mixolydian",
];
pub const SONG_SCALES: [&str; 13] = [
    "Unknown",
    "Chromatic",
    "Major",
    "Minor",
    "Maj pent",
    "Min pent",
    "Harm minor",
    "Blues",
    "Dorian",
    "Phrygian",
    "Phryg dom",
    "Lydian",
    "Mixolydian",
];
pub const FLAVOURS: [&str; 2] = ["Modern", "Classic"];
pub const DETECTS: [&str; 2] = ["Studio", "Live"];
pub const INPUTS: [&str; 7] = ["Auto", "Low male", "Male", "Female", "Soprano", "Instrument", "Bass"];
pub const NOTE_SOURCES: [&str; 2] = ["Scale", "MIDI"];
pub const VIB_SHAPES: [&str; 3] = ["Sine", "Triangle", "Square"];
pub const TOOLS: [&str; 6] = ["Pitch", "Time", "Formant", "Level", "Draw", "Split"];
pub const AB: [&str; 2] = ["Edited", "Original"];
pub const STYLES: [&str; 3] = ["Transpose", "Quantize", "Robot"];
pub const HARM_TYPES: [&str; 4] = ["Scale", "Semitones", "Chord", "MIDI"];
pub const SPEEDS: [&str; 2] = ["Sung", "Rap"];
/// Level's look-ahead, in the order shown (Live first); see [`look_value`].
pub const LOOKS: [&str; 3] = ["Live", "Short", "Long"];
pub const CLEAN_STYLES: [&str; 2] = ["Singing", "Speech"];
pub const LISTENS: [&str; 2] = ["Off", "Removed"];
pub const LEARNS: [&str; 2] = ["Adaptive", "Hold"];
pub const HUM_BASES: [&str; 3] = ["Auto", "50 Hz", "60 Hz"];
pub const ENGINES: [&str; 5] = ["Bank", "Tube", "Bits", "Choir", "Flesh"];
pub const ENG_BANK: usize = 0;
pub const ENG_TUBE: usize = 1;
pub const ENG_BITS: usize = 2;
pub const ENG_CHOIR: usize = 3;
pub const ENG_FLESH: usize = 4;
pub const CARRIERS: [&str; 7] = ["Saw", "Pulse", "Noise", "Chord", "Glottal", "MIDI", "Key"];
pub const CAR_MIDI: usize = 5;
pub const CAR_KEY: usize = 6;
pub const BAND_CHOICES: [&str; 4] = ["8", "16", "24", "32"];
pub const STEPS: [&str; 3] = ["1/8", "1/16", "1/32"];
pub const THROW_STYLES: [&str; 5] = ["Echo 1/4", "Echo 1/8 dotted", "Slap", "Plate", "Hall"];
pub const QUALITY: [&str; 2] = ["Full", "Eco"];
pub const LEGACY_NAMES: [&str; 5] = ["Engine Tune", "Engine Voice", "Engine Leveler", "Engine Denoise", "Engine Vocoder"];
/// The old Leveler's look-ahead, in its own order (values 0 short, 1 long, 2 live).
const RIDER_LOOKS: [&str; 3] = ["Short (+0.3 s delay)", "Long (+1-1.6 s delay)", "Live"];

/// Floor-curve node frequencies (Clean), Hz.
pub const NODE_HZ: [f32; 6] = [100.0, 300.0, 1000.0, 3000.0, 6000.0, 12000.0];

/// The fixed rows (everything but Legacy's catalog rows).
pub const ROWS: &[ParamDef] = &[
    // ---- Tune face (rows 0-7)
    pick("tune.key", "Key", 0.0, &KEYS),
    pick("tune.scale", "Scale", 0.0, &SCALES),
    knob("tune.speed", "Speed", 0.0, 400.0, 20.0, "ms"),
    knob("tune.humanize", "Humanize", 0.0, 100.0, 0.0, "%"),
    knob("tune.flex", "Flex", 0.0, 100.0, 30.0, "%"),
    knob("tune.vibrato", "Vibrato", -100.0, 100.0, 0.0, "%"),
    knob("tune.formant", "Formant", -12.0, 12.0, 0.0, "st"),
    knob("mix", "Mix", 0.0, 100.0, 100.0, "%"),
    // ---- shared strip
    pick("mode", "Mode", 0.0, &MODES),
    knob("out", "Output", -24.0, 12.0, 0.0, "dB"),
    pick("song_key", "Song key", 0.0, &SONG_KEYS),
    pick("song_scale", "Song scale", 0.0, &SONG_SCALES),
    knob("song_chord", "Song chord", 0.0, 4095.0, 0.0, ""),
    pick("quality", "Quality", 0.0, &QUALITY),
    // ---- Tune deep (Scale and Vibrato pages)
    pick("tune.flavour", "Flavour", 0.0, &FLAVOURS),
    pick("tune.detect", "Detector", 0.0, &DETECTS),
    pick("tune.input", "Input", 0.0, &INPUTS),
    knob("tune.ref", "Reference pitch", 415.0, 466.0, 440.0, "Hz"),
    knob("tune.transpose", "Transpose", -12.0, 12.0, 0.0, "st"),
    toggle("tune.keep", "Keep in key", true),
    knob("tune.chord", "Chord follow", 0.0, 100.0, 0.0, "%"),
    knob("tune.removed", "Removed notes", 0.0, 4095.0, 0.0, ""),
    knob("tune.through", "Let-through notes", 0.0, 4095.0, 0.0, ""),
    pick("tune.notes", "Notes from", 0.0, &NOTE_SOURCES),
    toggle("tune.fhold", "Formant hold", true),
    knob("tune.mv.depth", "Make vibrato depth", 0.0, 200.0, 0.0, "cents"),
    logknob("tune.mv.rate", "Make vibrato rate", 1.0, 12.0, 5.5, "Hz"),
    knob("tune.mv.delay", "Make vibrato delay", 0.0, 1500.0, 250.0, "ms"),
    knob("tune.mv.onset", "Make vibrato onset", 0.0, 1500.0, 300.0, "ms"),
    pick("tune.mv.shape", "Make vibrato shape", 0.0, &VIB_SHAPES),
    // ---- Edit face (macro amounts the editor applies off the audio thread; A/B plays here)
    pick("edit.tool", "Tool", 0.0, &TOOLS),
    knob("edit.tidy", "Tidy", 0.0, 100.0, 50.0, "%"),
    knob("edit.drift", "Drift", 0.0, 100.0, 0.0, "%"),
    knob("edit.wobble", "Wobble", 0.0, 200.0, 100.0, "%"),
    knob("edit.even", "Even notes", 0.0, 100.0, 0.0, "%"),
    knob("edit.snap", "Snap", 0.0, 100.0, 0.0, "%"),
    knob("edit.ref", "Reference", 0.0, 100.0, 0.0, "%"),
    pick("edit.ab", "A/B", 0.0, &AB),
    // ---- Voice face
    knob("voice.pitch", "Pitch", -24.0, 24.0, 0.0, "st"),
    knob("voice.formant", "Formant", -12.0, 12.0, 0.0, "st"),
    pick("voice.style", "Style", 0.0, &STYLES),
    knob("voice.drive", "Drive", 0.0, 30.0, 0.0, "dB"),
    knob("voice.harmony", "Harmony", 0.0, 100.0, 0.0, "%"),
    knob("voice.spread", "Spread", 0.0, 100.0, 50.0, "%"),
    knob("voice.loose", "Loose", 0.0, 100.0, 0.0, "%"),
    toggle("voice.link", "Link formant", false),
    // ---- Harmony page: 4 voices x 7 rows, then the sum
    toggle("h1.on", "Voice 1", true),
    pick("h1.type", "Voice 1 interval type", 0.0, &HARM_TYPES),
    knob("h1.interval", "Voice 1 interval", -14.0, 14.0, 2.0, ""),
    knob("h1.formant", "Voice 1 formant", -12.0, 12.0, 0.0, "st"),
    knob("h1.pan", "Voice 1 pan", -100.0, 100.0, -40.0, "%"),
    knob("h1.level", "Voice 1 level", -36.0, 6.0, -4.0, "dB"),
    toggle("h1.solo", "Voice 1 solo", false),
    toggle("h2.on", "Voice 2", true),
    pick("h2.type", "Voice 2 interval type", 0.0, &HARM_TYPES),
    knob("h2.interval", "Voice 2 interval", -14.0, 14.0, 4.0, ""),
    knob("h2.formant", "Voice 2 formant", -12.0, 12.0, 0.0, "st"),
    knob("h2.pan", "Voice 2 pan", -100.0, 100.0, 40.0, "%"),
    knob("h2.level", "Voice 2 level", -36.0, 6.0, -6.0, "dB"),
    toggle("h2.solo", "Voice 2 solo", false),
    toggle("h3.on", "Voice 3", false),
    pick("h3.type", "Voice 3 interval type", 0.0, &HARM_TYPES),
    knob("h3.interval", "Voice 3 interval", -14.0, 14.0, -3.0, ""),
    knob("h3.formant", "Voice 3 formant", -12.0, 12.0, 0.0, "st"),
    knob("h3.pan", "Voice 3 pan", -100.0, 100.0, -70.0, "%"),
    knob("h3.level", "Voice 3 level", -36.0, 6.0, -8.0, "dB"),
    toggle("h3.solo", "Voice 3 solo", false),
    toggle("h4.on", "Voice 4", false),
    pick("h4.type", "Voice 4 interval type", 0.0, &HARM_TYPES),
    knob("h4.interval", "Voice 4 interval", -14.0, 14.0, 7.0, ""),
    knob("h4.formant", "Voice 4 formant", -12.0, 12.0, 0.0, "st"),
    knob("h4.pan", "Voice 4 pan", -100.0, 100.0, 70.0, "%"),
    knob("h4.level", "Voice 4 level", -36.0, 6.0, -8.0, "dB"),
    toggle("h4.solo", "Voice 4 solo", false),
    knob("harm.attack", "Harmony attack", 0.0, 500.0, 10.0, "ms"),
    knob("harm.release", "Harmony release", 0.0, 1000.0, 120.0, "ms"),
    logknob("harm.lowcut", "Harmony low cut", 20.0, 1000.0, 120.0, "Hz"),
    logknob("harm.highcut", "Harmony high cut", 1000.0, 20000.0, 12000.0, "Hz"),
    knob("harm.gate", "Harmony gate", -80.0, -20.0, -55.0, "dB"),
    knob("harm.width", "Harmony width", 0.0, 200.0, 100.0, "%"),
    toggle("harm.latch", "MIDI latch", false),
    // ---- Level face and page
    knob("level.target", "Target", -60.0, 0.0, -24.0, "dB"),
    knob("level.amount", "Amount", 0.0, 100.0, 75.0, "%"),
    knob("level.up", "Boost max", 0.0, 12.0, 5.0, "dB"),
    knob("level.down", "Cut max", 0.0, 12.0, 6.0, "dB"),
    pick("level.speed", "Speed", 0.0, &SPEEDS),
    knob("level.music", "Music", 0.0, 100.0, 0.0, "%"),
    pick("level.look", "Look-ahead", 0.0, &LOOKS),
    toggle("level.auto", "Auto target", true),
    knob("level.phrase", "Phrase", 0.0, 100.0, 45.0, "%"),
    knob("level.floor", "Noise floor", -100.0, -20.0, -70.0, "dB"),
    knob("level.gate", "Gate", -100.0, -10.0, -60.0, "dB"),
    knob("level.sens", "Sensitivity", 0.0, 100.0, 50.0, "%"),
    // ---- Clean face and page
    knob("clean.amount", "Amount", 0.0, 40.0, 12.0, "dB"),
    knob("clean.hiss", "Hiss", 0.0, 100.0, 70.0, "%"),
    knob("clean.hum", "Hum", 0.0, 100.0, 0.0, "%"),
    knob("clean.breaths", "Breaths", 0.0, 24.0, 0.0, "dB"),
    knob("clean.clicks", "Clicks", 0.0, 100.0, 0.0, "%"),
    pick("clean.style", "Speech or singing", 0.0, &CLEAN_STYLES),
    pick("clean.listen", "Listen", 0.0, &LISTENS),
    pick("clean.learn", "Profile", 0.0, &LEARNS),
    pick("clean.humbase", "Hum base", 0.0, &HUM_BASES),
    knob("clean.sens", "Sensitivity", 0.0, 100.0, 50.0, "%"),
    knob("clean.n1", "Floor 100 Hz", -12.0, 12.0, 0.0, "dB"),
    knob("clean.n2", "Floor 300 Hz", -12.0, 12.0, 0.0, "dB"),
    knob("clean.n3", "Floor 1 kHz", -12.0, 12.0, 0.0, "dB"),
    knob("clean.n4", "Floor 3 kHz", -12.0, 12.0, 0.0, "dB"),
    knob("clean.n5", "Floor 6 kHz", -12.0, 12.0, 0.0, "dB"),
    knob("clean.n6", "Floor 12 kHz", -12.0, 12.0, 0.0, "dB"),
    // ---- Talk face and Carrier page
    pick("talk.engine", "Engine", 0.0, &ENGINES),
    pick("talk.carrier", "Carrier", 0.0, &CARRIERS),
    pick("talk.bands", "Bands", 1.0, &BAND_CHOICES),
    knob("talk.formant", "Formant", -12.0, 12.0, 0.0, "st"),
    knob("talk.cons", "Consonants", 0.0, 100.0, 40.0, "%"),
    knob("talk.width", "Width", 0.0, 100.0, 50.0, "%"),
    logknob("talk.release", "Release", 15.0, 500.0, 55.0, "ms"),
    pick("talk.note", "Note", 0.0, &KEYS),
    knob("talk.oct", "Octave", -2.0, 2.0, 0.0, "oct"),
    knob("talk.depth", "Depth", 0.0, 200.0, 100.0, "%"),
    knob("talk.drive", "Carrier drive", 0.0, 100.0, 15.0, "%"),
    pick("talk.step", "Bits step", 1.0, &STEPS),
    knob("talk.nasal", "Nasal", 0.0, 100.0, 40.0, "%"),
    // ---- Throws (every mode but Legacy): the vocal into an embedded Expanse
    knob("throw.send", "Throw", 0.0, 100.0, 0.0, "%"),
    pick("throw.style", "Throw style", 0.0, &THROW_STYLES),
    knob("throw.duck", "Throw duck", 0.0, 30.0, 12.0, "dB"),
    knob("throw.fb", "Throw feedback", 0.0, 100.0, 35.0, "%"),
    // ---- Legacy
    pick("legacy", "Legacy flavour", 0.0, &LEGACY_NAMES),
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

/// The index of fixed row `id` (a compile error when it does not exist).
pub const fn row(id: &str) -> usize {
    let mut i = 0;
    while i < ROWS.len() {
        if same(ROWS[i].id, id) {
            return i;
        }
        i += 1;
    }
    panic!("no such row")
}

pub mod idx {
    use super::row;
    pub const KEY: usize = row("tune.key");
    pub const SCALE: usize = row("tune.scale");
    pub const SPEED: usize = row("tune.speed");
    pub const HUMANIZE: usize = row("tune.humanize");
    pub const FLEX: usize = row("tune.flex");
    pub const VIBRATO: usize = row("tune.vibrato");
    pub const FORMANT: usize = row("tune.formant");
    pub const MIX: usize = row("mix");
    pub const MODE: usize = row("mode");
    pub const OUT: usize = row("out");
    pub const SONG_KEY: usize = row("song_key");
    pub const SONG_SCALE: usize = row("song_scale");
    pub const SONG_CHORD: usize = row("song_chord");
    pub const QUALITY: usize = row("quality");
    pub const FLAVOUR: usize = row("tune.flavour");
    pub const DETECT: usize = row("tune.detect");
    pub const INPUT: usize = row("tune.input");
    pub const REF: usize = row("tune.ref");
    pub const TRANSPOSE: usize = row("tune.transpose");
    pub const KEEP: usize = row("tune.keep");
    pub const CHORD: usize = row("tune.chord");
    pub const REMOVED: usize = row("tune.removed");
    pub const THROUGH: usize = row("tune.through");
    pub const NOTES: usize = row("tune.notes");
    pub const FHOLD: usize = row("tune.fhold");
    pub const MV_DEPTH: usize = row("tune.mv.depth");
    pub const MV_RATE: usize = row("tune.mv.rate");
    pub const MV_DELAY: usize = row("tune.mv.delay");
    pub const MV_ONSET: usize = row("tune.mv.onset");
    pub const MV_SHAPE: usize = row("tune.mv.shape");
    pub const E_TOOL: usize = row("edit.tool");
    pub const E_TIDY: usize = row("edit.tidy");
    pub const E_DRIFT: usize = row("edit.drift");
    pub const E_WOBBLE: usize = row("edit.wobble");
    pub const E_EVEN: usize = row("edit.even");
    pub const E_SNAP: usize = row("edit.snap");
    pub const E_REF: usize = row("edit.ref");
    pub const E_AB: usize = row("edit.ab");
    pub const V_PITCH: usize = row("voice.pitch");
    pub const V_FORMANT: usize = row("voice.formant");
    pub const V_STYLE: usize = row("voice.style");
    pub const V_DRIVE: usize = row("voice.drive");
    pub const V_HARMONY: usize = row("voice.harmony");
    pub const V_SPREAD: usize = row("voice.spread");
    pub const V_LOOSE: usize = row("voice.loose");
    pub const V_LINK: usize = row("voice.link");
    /// Harmony voice `k`'s first row (`on`); the rest follow in [`H_ON`].. order.
    pub const H1: usize = row("h1.on");
    pub const H_ROWS: usize = 7;
    pub const H_ON: usize = 0;
    pub const H_TYPE: usize = 1;
    pub const H_INTERVAL: usize = 2;
    pub const H_FORMANT: usize = 3;
    pub const H_PAN: usize = 4;
    pub const H_LEVEL: usize = 5;
    pub const H_SOLO: usize = 6;
    pub const HARM_ATTACK: usize = row("harm.attack");
    pub const HARM_RELEASE: usize = row("harm.release");
    pub const HARM_LOWCUT: usize = row("harm.lowcut");
    pub const HARM_HIGHCUT: usize = row("harm.highcut");
    pub const HARM_GATE: usize = row("harm.gate");
    pub const HARM_WIDTH: usize = row("harm.width");
    pub const HARM_LATCH: usize = row("harm.latch");
    pub const L_TARGET: usize = row("level.target");
    pub const L_AMOUNT: usize = row("level.amount");
    pub const L_UP: usize = row("level.up");
    pub const L_DOWN: usize = row("level.down");
    pub const L_SPEED: usize = row("level.speed");
    pub const L_MUSIC: usize = row("level.music");
    pub const L_LOOK: usize = row("level.look");
    pub const L_AUTO: usize = row("level.auto");
    pub const L_PHRASE: usize = row("level.phrase");
    pub const L_FLOOR: usize = row("level.floor");
    pub const L_GATE: usize = row("level.gate");
    pub const L_SENS: usize = row("level.sens");
    pub const C_AMOUNT: usize = row("clean.amount");
    pub const C_HISS: usize = row("clean.hiss");
    pub const C_HUM: usize = row("clean.hum");
    pub const C_BREATHS: usize = row("clean.breaths");
    pub const C_CLICKS: usize = row("clean.clicks");
    pub const C_STYLE: usize = row("clean.style");
    pub const C_LISTEN: usize = row("clean.listen");
    pub const C_LEARN: usize = row("clean.learn");
    pub const C_HUMBASE: usize = row("clean.humbase");
    pub const C_SENS: usize = row("clean.sens");
    pub const C_N1: usize = row("clean.n1");
    pub const T_ENGINE: usize = row("talk.engine");
    pub const T_CARRIER: usize = row("talk.carrier");
    pub const T_BANDS: usize = row("talk.bands");
    pub const T_FORMANT: usize = row("talk.formant");
    pub const T_CONS: usize = row("talk.cons");
    pub const T_WIDTH: usize = row("talk.width");
    pub const T_RELEASE: usize = row("talk.release");
    pub const T_NOTE: usize = row("talk.note");
    pub const T_OCT: usize = row("talk.oct");
    pub const T_DEPTH: usize = row("talk.depth");
    pub const T_DRIVE: usize = row("talk.drive");
    pub const T_STEP: usize = row("talk.step");
    pub const T_NASAL: usize = row("talk.nasal");
    pub const TH_SEND: usize = row("throw.send");
    pub const TH_STYLE: usize = row("throw.style");
    pub const TH_DUCK: usize = row("throw.duck");
    pub const TH_FB: usize = row("throw.fb");
    pub const LEGACY: usize = row("legacy");
}

/// Harmony voice `k`'s (0..4) row `f`.
#[inline]
pub const fn hrow(k: usize, f: usize) -> usize {
    idx::H1 + k * idx::H_ROWS + f
}

// ------------------------------------------------------------------ Legacy rows

/// First Legacy catalog row.
pub const L_BASE: usize = ROWS.len();
/// Old Tune's rows (catalog order: key, scale, retune, humanize, flex, vibrato, transpose,
/// formant, voice).
pub const L_TUNE: usize = L_BASE;
pub const L_TUNE_N: usize = 9;
/// Old Voice's rows (mode, pitch, formant, link, drive, out).
pub const L_VOICE: usize = L_TUNE + L_TUNE_N;
pub const L_VOICE_N: usize = 6;
/// Old Leveler's rows (`rider::idx`).
pub const L_RIDER: usize = L_VOICE + L_VOICE_N;
pub const L_RIDER_N: usize = 11;
/// Old Denoiser's rows (reduction, sens, smooth, learn, listen).
pub const L_DENOISE: usize = L_RIDER + L_RIDER_N;
pub const L_DENOISE_N: usize = 5;
/// Old Vocoder's rows (`dsp::vocoder::idx`, 30 of them).
pub const L_VOCODER: usize = L_DENOISE + L_DENOISE_N;
pub const L_VOCODER_N: usize = 30;

/// New rows append after all existing rows, preserving plugin automation IDs.
pub const TUNE_AMOUNT: usize = L_VOCODER + L_VOCODER_N;
/// Rows in the table.
pub const TUNE_CHARACTER: usize = TUNE_AMOUNT + 1;
pub const TUNE_CHARACTERS: [&str; 4] = ["Correction", "Robot Vocoder", "High Shift", "Deep Shift"];
pub const N: usize = TUNE_CHARACTER + 1;

/// The legacy rows' start and count for a flavour.
pub const fn legacy_rows(flavour: usize) -> (usize, usize) {
    match flavour {
        0 => (L_TUNE, L_TUNE_N),
        1 => (L_VOICE, L_VOICE_N),
        2 => (L_RIDER, L_RIDER_N),
        3 => (L_DENOISE, L_DENOISE_N),
        _ => (L_VOCODER, L_VOCODER_N),
    }
}

/// The old effect a flavour runs.
pub fn legacy_kind(flavour: usize) -> FxKind {
    [FxKind::Tune, FxKind::Voice, FxKind::Rider, FxKind::Denoise, FxKind::Vocoder][flavour.min(4)]
}

/// The flavour a legacy row belongs to.
pub fn legacy_flavour_of(i: usize) -> Option<usize> {
    (0..5).find(|&f| {
        let (at, n) = legacy_rows(f);
        i >= at && i < at + n
    })
}

const PREFIX: [&str; 5] = ["ltune", "lvoice", "lrider", "ldenoise", "lvocoder"];

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn build() -> Vec<ParamDef> {
    let mut t: Vec<ParamDef> = ROWS.to_vec();
    for f in 0..5 {
        for d in crate::catalog::params(legacy_kind(f)) {
            let mut row = ParamDef { id: leak(format!("{}.{}", PREFIX[f], d.id)), ..*d };
            if f == 2 && d.id == "look" {
                row.options = Some(&RIDER_LOOKS);
            }
            t.push(row);
        }
    }
    t.push(knob("tune.amount", "Strength", 0.0, 100.0, 100.0, "%"));
    t.push(pick("tune.character", "Character", 0.0, &TUNE_CHARACTERS));
    t
}

/// The table (built on first use, off the audio thread).
pub fn table() -> &'static [ParamDef] {
    static T: OnceLock<Vec<ParamDef>> = OnceLock::new();
    T.get_or_init(build)
}

/// Every mode's eight face rows, in the doc's order (Legacy: the flavour switch and the shared
/// strip; its own rows are the old effect's).
pub const FACES: [[usize; 8]; 7] = [
    [idx::KEY, idx::SCALE, idx::SPEED, idx::HUMANIZE, idx::FLEX, idx::VIBRATO, idx::FORMANT, TUNE_AMOUNT],
    [idx::E_TOOL, idx::E_TIDY, idx::E_DRIFT, idx::E_WOBBLE, idx::E_EVEN, idx::E_SNAP, idx::E_REF, idx::E_AB],
    [idx::V_PITCH, idx::V_FORMANT, idx::V_STYLE, idx::V_DRIVE, idx::V_HARMONY, idx::V_SPREAD, idx::V_LOOSE, idx::MIX],
    [idx::L_TARGET, idx::L_AMOUNT, idx::L_UP, idx::L_DOWN, idx::L_SPEED, idx::L_MUSIC, idx::L_LOOK, idx::OUT],
    [idx::C_AMOUNT, idx::C_HISS, idx::C_HUM, idx::C_BREATHS, idx::C_CLICKS, idx::C_STYLE, idx::C_LISTEN, idx::OUT],
    [idx::T_ENGINE, idx::T_CARRIER, idx::T_BANDS, idx::T_FORMANT, idx::T_CONS, idx::T_WIDTH, idx::T_RELEASE, idx::MIX],
    [idx::LEGACY, idx::MODE, idx::OUT, idx::MIX, idx::SONG_KEY, idx::SONG_SCALE, idx::SONG_CHORD, idx::QUALITY],
];

/// Plain-words tooltips from the doc.
pub const TIPS: [(usize, &str); 10] = [
    (TUNE_CHARACTER, "choose transparent correction, robotic vocoder, high or deep pitch; Strength blends its character"),
    (TUNE_AMOUNT, "how far the sung note moves toward its target, independent of speed"),
    (idx::SPEED, "how fast a note is pulled to the right pitch; fast is the robotic effect"),
    (idx::FLEX, "only notes sung close to a target are corrected; big bends pass untouched"),
    (idx::VIBRATO, "below zero smooths the singer's vibrato away, above zero makes it wider"),
    (idx::C_BREATHS, "makes breaths quieter, not gone"),
    (idx::L_MUSIC, "rides the vocal up when the beat gets louder and down when it thins out"),
    (idx::V_LOOSE, "small timing and pitch differences between harmony voices, like real singers"),
    (idx::TH_DUCK, "keeps the throw quiet while the voice sings, so it blooms in the gaps"),
    (idx::T_CONS, "how much of the s, t and k sounds come through the robot voice"),
];

/// Whether row `i` changes Lyric's latency (delay compensation is planned off the audio
/// thread, so automation must not move these).
pub fn sets_latency(i: usize) -> bool {
    matches!(i, idx::MODE | idx::DETECT | idx::INPUT | idx::L_LOOK | idx::L_SPEED | idx::T_ENGINE | idx::LEGACY)
        || i == L_RIDER + crate::rider::idx::LOOK
        || i == L_RIDER + crate::rider::idx::SPEED
        || i == L_VOCODER + crate::dsp::vocoder::idx::ENGINE
}

/// Level's look-ahead choice as the old Leveler's `look` value (0 short, 1 long, 2 live).
#[inline]
pub fn look_value(choice: usize) -> f32 {
    match choice {
        1 => 0.0,
        2 => 1.0,
        _ => 2.0,
    }
}

/// A mask row's value as a 12-bit mask.
#[inline]
pub fn mask_of(v: f32) -> u16 {
    if !v.is_finite() {
        return 0;
    }
    (v.round().clamp(0.0, 4095.0) as u16) & 0xfff
}
