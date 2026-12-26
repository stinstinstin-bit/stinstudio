//! Chop's parameter table. The first 8 rows are the main face's 8 big controls in the design's
//! order (the Slice column: tape strip start, slice by, pitch, formant, play mode, roll, snap ↔
//! swell, era); the other modes read the same positions as the design's table says (Classic's
//! Root/Tune and Filter, Loop's stretch and key live in their own deep rows below). Modes,
//! play modes, stretch algorithms and the rest of the choices are pick rows.

use crate::catalog::ParamDef;
use crate::dsp::shared::modbank::shape;
use crate::dsp::suite::kit::{knob, logknob, pick, toggle};

pub const MODES: [&str; 5] = ["Slice", "Multi", "Classic", "Loop", "Vocal"];
pub const MODE_SLICE: usize = 0;
pub const MODE_MULTI: usize = 1;
pub const MODE_CLASSIC: usize = 2;
pub const MODE_LOOP: usize = 3;
pub const MODE_VOCAL: usize = 4;

pub const SLICE_BY: [&str; 6] = ["Transient", "Beat", "Even", "Manual", "Syllable", "Markers"];
pub const PLAY: [&str; 4] = ["Choke", "Poly", "Thru", "Legato"];
pub const PLAY_CHOKE: usize = 0;
pub const PLAY_POLY: usize = 1;
pub const PLAY_THRU: usize = 2;
pub const PLAY_LEGATO: usize = 3;
pub const ROLL: [&str; 7] = ["Off", "1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32"];
/// Each roll choice's step in beats (Off = 0).
pub const ROLL_BEATS: [f64; 7] = [0.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125];
pub const ERA: [&str; 4] = ["Clean", "12-bit 26k", "12-bit 40k", "8-bit"];
pub const PITCH_MODE: [&str; 2] = ["Tape", "Hold"];
pub const INTERP: [&str; 3] = ["Eco", "Quality", "Best"];
pub const FILTER: [&str; 6] = ["Off", "Low pass", "Band pass", "High pass", "Notch", "Peak"];
pub const LFO_SYNC: [&str; 6] = ["Free", "1/1", "1/2", "1/4", "1/8", "1/16"];
/// Beats per LFO cycle for each synced choice (Free = 0).
pub const LFO_SYNC_BEATS: [f64; 6] = [0.0, 4.0, 2.0, 1.0, 0.5, 0.25];
pub const MOD_TYPE: [&str; 4] = ["Off", "FM", "AM", "Ring"];
pub const TRIGGER: [&str; 2] = ["Gate", "One-shot"];
pub const STRETCH: [&str; 6] = ["Tape", "Beats", "Tonal", "Texture", "Formant", "Studio"];
pub const ST_TAPE: usize = 0;
pub const ST_BEATS: usize = 1;
pub const ST_TONAL: usize = 2;
pub const ST_TEXTURE: usize = 3;
pub const ST_FORMANT: usize = 4;
pub const ST_STUDIO: usize = 5;
pub const LOOP_START: [&str; 2] = ["Bar-locked", "From note"];
pub const SRC_KEY: [&str; 13] = ["Detected", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub const SONG_KEY: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// Key-fit scales, mapped to [`crate::pitch::scale_mask`] ids by [`SCALE_IDS`].
pub const SCALE: [&str; 5] = ["Major", "Minor", "Dorian", "Minor pent.", "Chromatic"];
pub const SCALE_IDS: [u32; 5] = [1, 2, 7, 4, 0];
pub const KIND: [&str; 8] = ["All", "Adlibs", "Shouts", "Breaths", "Vowels", "Chops", "Phrases", "Ear candy"];
pub const THROW_ON: [&str; 4] = ["Word ends", "Every hit", "1 in 2", "1 in 4"];
/// Multi's round-robin order ([`super::multi::RoundRobin`]).
pub const RR_ORDER: [&str; 3] = ["Forward", "Random", "No repeat"];

// Row indices (checked against the ids by the tests).
pub const START: usize = 0;
pub const SLICE_BY_ROW: usize = 1;
pub const PITCH: usize = 2;
pub const FORMANT: usize = 3;
pub const PLAY_ROW: usize = 4;
pub const ROLL_ROW: usize = 5;
pub const SNAP: usize = 6;
pub const ERA_ROW: usize = 7;
pub const MODE: usize = 8;
pub const SENS: usize = 9;
pub const BEAT_GRID: usize = 10;
pub const EVEN_N: usize = 11;
pub const GLIDE: usize = 12;
pub const RAMP: usize = 13;
pub const PITCH_MODE_ROW: usize = 14;
pub const TUNE: usize = 15;
pub const VARY: usize = 16;
pub const INTERP_ROW: usize = 17;
pub const GAIN: usize = 18;
pub const PAN: usize = 19;
pub const VEL_AMT: usize = 20;
pub const ATTACK: usize = 21;
pub const HOLD: usize = 22;
pub const DECAY: usize = 23;
pub const SUSTAIN: usize = 24;
pub const RELEASE: usize = 25;
pub const FILTER_ROW: usize = 26;
pub const CUTOFF: usize = 27;
pub const RESO: usize = 28;
pub const FENV_AMT: usize = 29;
pub const FENV_DECAY: usize = 30;
pub const PENV_AMT: usize = 31;
pub const PENV_DECAY: usize = 32;
pub const LFO_SHAPE: usize = 33;
pub const LFO_RATE: usize = 34;
pub const LFO_SYNC_ROW: usize = 35;
pub const LFO_PITCH: usize = 36;
pub const LFO_CUT: usize = 37;
pub const LFO_AMP: usize = 38;
pub const LFO_PAN: usize = 39;
pub const MOD_TYPE_ROW: usize = 40;
pub const MOD_RATIO: usize = 41;
pub const MOD_AMT: usize = 42;
pub const TRIGGER_ROW: usize = 43;
pub const TONE: usize = 44;
pub const STRETCH_ROW: usize = 45;
pub const LOOP_START_ROW: usize = 46;
pub const KEY_FOLLOW: usize = 47;
pub const SRC_KEY_ROW: usize = 48;
pub const SONG_KEY_ROW: usize = 49;
pub const SCALE_ROW: usize = 50;
pub const LOOP_BEATS: usize = 51;
pub const PERFORM: usize = 52;
pub const KEY_FIT: usize = 53;
pub const CHARACTER: usize = 54;
pub const KIND_ROW: usize = 55;
pub const DENSITY: usize = 56;
pub const SPREAD: usize = 57;
pub const PITCH_RANGE: usize = 58;
pub const FORMANT_RANGE: usize = 59;
pub const VEL_RANGE: usize = 60;
pub const AVOID: usize = 61;
pub const PHRASE_ENDS: usize = 62;
pub const SEED: usize = 63;
pub const THROW: usize = 64;
pub const THROW_ON_ROW: usize = 65;
pub const ALLOW_OFF: usize = 66;
pub const ALLOW_AND4: usize = 67;
pub const ALLOW_PICKUP: usize = 68;
pub const ALLOW_ENDS: usize = 69;
pub const RR_ROW: usize = 70;
pub const MORPH: usize = 71;
pub const LAYER: usize = 72;
pub const COUNT: usize = 73;

static PARAMS: [ParamDef; COUNT] = [
    // the face
    knob("start", "Start", 0.0, 100.0, 0.0, "%"),
    pick("slice_by", "Slice by", 0.0, &SLICE_BY),
    knob("pitch", "Pitch", -48.0, 48.0, 0.0, "st"),
    knob("formant", "Formant", -24.0, 24.0, 0.0, "st"),
    pick("play", "Play mode", 0.0, &PLAY),
    pick("roll", "Roll rate", 0.0, &ROLL),
    knob("snap", "Snap ↔ Swell", -100.0, 100.0, 0.0, ""),
    pick("era", "Era", 0.0, &ERA),
    // deep pages
    pick("mode", "Mode", 0.0, &MODES),
    knob("sens", "Sensitivity", 0.0, 100.0, 50.0, "%"),
    pick("beat_grid", "Beat grid", 3.0, &["1 bar", "1/2", "1/4", "1/8", "1/16", "1/32"]),
    knob("even_n", "Even slices", 1.0, 128.0, 16.0, ""),
    knob("glide", "Glide", 0.0, 2000.0, 0.0, "ms"),
    knob("ramp", "Roll ramp", -100.0, 100.0, 0.0, ""),
    pick("pitch_mode", "Pitch mode", 0.0, &PITCH_MODE),
    knob("tune", "Tune", -100.0, 100.0, 0.0, "ct"),
    knob("vary", "Vary (fake round robin)", 0.0, 100.0, 0.0, "%"),
    pick("interp", "Interpolation", 1.0, &INTERP),
    knob("gain", "Level", -36.0, 12.0, 0.0, "dB"),
    knob("pan", "Pan", -100.0, 100.0, 0.0, ""),
    knob("vel_amt", "Velocity", 0.0, 100.0, 100.0, "%"),
    logknob("attack", "Attack", 0.1, 10_000.0, 0.1, "ms"),
    knob("hold", "Hold", 0.0, 5000.0, 0.0, "ms"),
    logknob("decay", "Decay", 1.0, 20_000.0, 1000.0, "ms"),
    knob("sustain", "Sustain", 0.0, 100.0, 100.0, "%"),
    logknob("release", "Release", 1.0, 20_000.0, 20.0, "ms"),
    pick("filter", "Filter", 0.0, &FILTER),
    logknob("cutoff", "Cutoff", 20.0, 20_000.0, 20_000.0, "Hz"),
    knob("reso", "Resonance", 0.0, 100.0, 0.0, "%"),
    knob("fenv_amt", "Filter env", -48.0, 48.0, 0.0, "st"),
    logknob("fenv_decay", "Filter env decay", 1.0, 20_000.0, 300.0, "ms"),
    knob("penv_amt", "Pitch env", -48.0, 48.0, 0.0, "st"),
    logknob("penv_decay", "Pitch env decay", 1.0, 20_000.0, 100.0, "ms"),
    pick("lfo_shape", "LFO shape", 0.0, &shape::NAMES),
    logknob("lfo_rate", "LFO rate", 0.05, 40.0, 4.0, "Hz"),
    pick("lfo_sync", "LFO sync", 0.0, &LFO_SYNC),
    knob("lfo_pitch", "LFO → pitch", 0.0, 12.0, 0.0, "st"),
    knob("lfo_cut", "LFO → cutoff", 0.0, 48.0, 0.0, "st"),
    knob("lfo_amp", "LFO → level", 0.0, 100.0, 0.0, "%"),
    knob("lfo_pan", "LFO → pan", 0.0, 100.0, 0.0, "%"),
    pick("mod_type", "Mod osc", 0.0, &MOD_TYPE),
    logknob("mod_ratio", "Mod ratio", 0.25, 16.0, 1.0, "×"),
    knob("mod_amt", "Mod amount", 0.0, 100.0, 0.0, "%"),
    pick("trigger", "Trigger", 0.0, &TRIGGER),
    knob("tone", "Tone", -100.0, 100.0, 0.0, ""),
    pick("stretch", "Stretch", 0.0, &STRETCH),
    pick("loop_start", "Start", 0.0, &LOOP_START),
    toggle("key_follow", "Follow song key", false),
    pick("src_key", "Loop key", 0.0, &SRC_KEY),
    pick("song_key", "Song key", 0.0, &SONG_KEY),
    pick("scale", "Song scale", 0.0, &SCALE),
    knob("loop_beats", "Loop length", 0.0, 64.0, 0.0, "beats"),
    toggle("perform", "Perform keys", true),
    toggle("key_fit", "Key fit", false),
    knob("character", "Character", -100.0, 100.0, 0.0, ""),
    pick("kind", "Kind", 0.0, &KIND),
    knob("density", "Scatter density", 0.0, 100.0, 50.0, "%"),
    knob("spread", "Spread", 0.0, 100.0, 30.0, "%"),
    knob("pitch_range", "Pitch range", 0.0, 12.0, 0.0, "st"),
    knob("formant_range", "Formant range", 0.0, 6.0, 0.0, "st"),
    knob("vel_range", "Velocity range", 0.0, 100.0, 20.0, "%"),
    toggle("avoid", "Avoid", true),
    toggle("phrase_ends", "Phrase ends only", false),
    knob("seed", "Seed", 0.0, 9999.0, 1.0, ""),
    knob("throw", "Throw", 0.0, 100.0, 0.0, "%"),
    pick("throw_on", "Throw on", 0.0, &THROW_ON),
    toggle("allow_off", "Off-beats", true),
    toggle("allow_and4", "And of 4", true),
    toggle("allow_pickup", "16th pickups", false),
    toggle("allow_ends", "Phrase ends", true),
    pick("rr_mode", "Round robin", 0.0, &RR_ORDER),
    knob("morph", "Velocity Morph", 0.0, 100.0, 0.0, "%"),
    knob("layer", "Layer", 0.0, 127.0, 0.0, ""),
];

pub fn params() -> &'static [ParamDef] {
    &PARAMS
}

pub fn index_of(id: &str) -> Option<usize> {
    PARAMS.iter().position(|d| d.id == id)
}

/// (index, id) for every named index constant, for the tests.
pub const NAMED: [(usize, &str); 33] = [
    (START, "start"),
    (PITCH, "pitch"),
    (FORMANT, "formant"),
    (PLAY_ROW, "play"),
    (ROLL_ROW, "roll"),
    (SNAP, "snap"),
    (ERA_ROW, "era"),
    (MODE, "mode"),
    (GLIDE, "glide"),
    (PITCH_MODE_ROW, "pitch_mode"),
    (VARY, "vary"),
    (GAIN, "gain"),
    (RELEASE, "release"),
    (FILTER_ROW, "filter"),
    (CUTOFF, "cutoff"),
    (PENV_DECAY, "penv_decay"),
    (LFO_PAN, "lfo_pan"),
    (MOD_AMT, "mod_amt"),
    (TRIGGER_ROW, "trigger"),
    (TONE, "tone"),
    (STRETCH_ROW, "stretch"),
    (LOOP_BEATS, "loop_beats"),
    (PERFORM, "perform"),
    (KEY_FIT, "key_fit"),
    (CHARACTER, "character"),
    (SEED, "seed"),
    (THROW, "throw"),
    (THROW_ON_ROW, "throw_on"),
    (ALLOW_ENDS, "allow_ends"),
    (SCALE_ROW, "scale"),
    (RR_ROW, "rr_mode"),
    (MORPH, "morph"),
    (LAYER, "layer"),
];
