//! Crest's parameter table. Rows 0–7 are the main face of the default mode (Limit) in the
//! design's order (Gain, Ceiling, Style, Release, Look-ahead, Target, Link, Dither); the mode
//! switch follows. [`FACE`] lists each mode's eight face rows: Master reuses Limit's Target.
//!
//! Sections: Limit (rows 0–20, Ceiling, Target, Dither, Level match, Delta, Output and the
//! limiter's deep rows are shared with Master's last stage), Clip (21–39), Master (40–67:
//! the eight "more or less" face controls, then what the assistant sets) and Legacy (68).
//!
//! Legacy carries no rows of its own: an old project's Limit or Master keeps its parameter
//! block (`set_params`, the catalog's LIMIT / MASTER tables) and Crest hands it to the old
//! code unchanged.

use crate::dsp::suite::kit::{knob, logknob, pick, toggle, ParamDef};

pub const MODES: [&str; 4] = ["Limit", "Clip", "Master", "Legacy"];
pub const STYLES: [&str; 10] = ["Clear", "Thump", "Open", "Even", "Bite", "Dense", "Guard", "Bond", "Steady", "Sub"];
pub const SHAPES: [&str; 8] = ["Round", "Edge", "Valve", "Tape", "Germ", "Silicon", "Torn", "Amp"];
/// A band's shape: the main shape, untouched, or its own.
pub const BAND_SHAPES: [&str; 10] = ["Main", "Off", "Round", "Edge", "Valve", "Tape", "Germ", "Silicon", "Torn", "Amp"];
pub const QUALITY: [&str; 5] = ["1x", "2x", "4x", "8x", "16x"];
pub const FACTORS: [usize; 5] = [1, 2, 4, 8, 16];
pub const DITHER: [&str; 4] = ["Off", "16-bit", "20-bit", "24-bit"];
pub const DITHER_BITS: [u32; 4] = [0, 16, 20, 24];
pub const NOISE_SHAPES: [&str; 3] = ["Flat", "Gentle", "Steep"];
pub const PLATFORMS: [&str; 4] = ["Off", "Spotify", "Apple Music", "YouTube"];
/// Loudness each platform turns a louder master down to, LUFS.
pub const PLATFORM_LUFS: [f32; 4] = [0.0, -14.0, -16.0, -14.0];
pub const K_SCALES: [&str; 3] = ["K-12", "K-14", "K-20"];
pub const K_OFFSETS: [f32; 3] = [12.0, 14.0, 20.0];
pub const WHERE: [&str; 4] = ["Stereo", "Mid", "Side", "M+S"];
pub const BANDS: [&str; 4] = ["1", "2", "3", "4"];
pub const LEGACY: [&str; 2] = ["Engine Limiter", "Engine Master"];
pub const STYLE_TARGETS: [&str; 6] = ["House", "Tech house", "UKG", "Bassline", "Dubstep", "Melodic"];

pub mod idx {
    // Limit face
    pub const GAIN: usize = 0;
    pub const CEIL: usize = 1;
    pub const STYLE: usize = 2;
    pub const RELEASE: usize = 3;
    pub const LOOK: usize = 4;
    pub const TARGET: usize = 5;
    pub const LINK: usize = 6;
    pub const DITHER: usize = 7;
    pub const MODE: usize = 8;
    // Limit deep (also Master's last stage)
    pub const ATTACK: usize = 9;
    pub const LINK_REL: usize = 10;
    pub const AUTO: usize = 11;
    pub const LCLIP: usize = 12;
    pub const LQUAL: usize = 13;
    pub const DC: usize = 14;
    pub const DELTA: usize = 15;
    pub const MATCH: usize = 16;
    pub const OUT: usize = 17;
    pub const NSHAPE: usize = 18;
    pub const PLATFORM: usize = 19;
    pub const KSCALE: usize = 20;
    // Clip face
    pub const C_DRIVE: usize = 21;
    pub const C_CEIL: usize = 22;
    pub const C_SHAPE: usize = 23;
    pub const C_SOFT: usize = 24;
    pub const C_BANDS: usize = 25;
    pub const C_WHERE: usize = 26;
    pub const C_QUAL: usize = 27;
    pub const C_OUT: usize = 28;
    // Clip deep
    pub const C_X1: usize = 29;
    /// Four band drive trims (29+3 ..).
    pub const C_TRIM: usize = 32;
    /// Four band shapes.
    pub const C_BSHAPE: usize = 36;
    // Master face ("more or less" of what the assistant set; 0 = as set)
    pub const M_LOUD: usize = 40;
    pub const M_TONE: usize = 41;
    pub const M_GLUE: usize = 42;
    pub const M_WIDTH: usize = 43;
    pub const M_PUNCH: usize = 44;
    pub const M_LOW: usize = 45;
    pub const M_CLIP: usize = 46;
    // Master deep (what the assistant sets)
    pub const M_GAIN: usize = 47;
    pub const M_STYLE: usize = 48;
    /// Five tone gains: sub, low, mid, presence, air.
    pub const M_EQ: usize = 49;
    pub const M_XLO: usize = 54;
    pub const M_XHI: usize = 55;
    /// Three glue thresholds (low, mid, high band).
    pub const M_THR: usize = 56;
    pub const M_RATIO: usize = 59;
    pub const M_LOW_HZ: usize = 60;
    pub const M_LOW_CTL: usize = 61;
    pub const M_CLIP_AMT: usize = 62;
    pub const M_CLIP_SHAPE: usize = 63;
    pub const M_CLIP_Q: usize = 64;
    pub const M_LEVELER: usize = 65;
    pub const M_DROP: usize = 66;
    pub const M_STYLE_T: usize = 67;
    pub const LEGACY: usize = 68;
}

pub const N: usize = 69;

/// Each mode's eight face controls, in the design's order (Legacy shows the old device's own
/// controls instead).
pub const FACE: [[usize; 8]; 3] = [
    [idx::GAIN, idx::CEIL, idx::STYLE, idx::RELEASE, idx::LOOK, idx::TARGET, idx::LINK, idx::DITHER],
    [idx::C_DRIVE, idx::C_CEIL, idx::C_SHAPE, idx::C_SOFT, idx::C_BANDS, idx::C_WHERE, idx::C_QUAL, idx::C_OUT],
    [idx::M_LOUD, idx::M_TONE, idx::M_GLUE, idx::M_WIDTH, idx::M_PUNCH, idx::M_LOW, idx::M_CLIP, idx::TARGET],
];

pub static TABLE: [ParamDef; N] = [
    // ---- Limit face
    knob("gain", "Gain", 0.0, 24.0, 0.0, "dB"),
    knob("ceiling", "Ceiling", -12.0, 0.0, -1.0, "dBTP"),
    pick("style", "Style", 3.0, &STYLES),
    logknob("release", "Release", 1.0, 1000.0, 80.0, "ms"),
    knob("look", "Look-ahead", 1.0, 5.0, 3.0, "ms"),
    knob("target", "Target", -24.0, -5.0, -14.0, "LUFS"),
    knob("link", "Link", 0.0, 100.0, 100.0, "%"),
    pick("dither", "Dither", 0.0, &DITHER),
    pick("mode", "Mode", 0.0, &MODES),
    // ---- Limit deep
    knob("attack", "Attack", 0.0, 100.0, 100.0, "%"),
    knob("link_rel", "Link (release)", 0.0, 100.0, 100.0, "%"),
    toggle("auto", "Auto release", true),
    knob("lclip", "Clip before", 0.0, 100.0, 0.0, "%"),
    pick("lqual", "Quality", 2.0, &QUALITY),
    toggle("dc", "DC filter", false),
    toggle("delta", "Delta", false),
    toggle("match", "Level match", false),
    knob("out", "Output", -12.0, 0.0, 0.0, "dB"),
    pick("nshape", "Noise shape", 1.0, &NOISE_SHAPES),
    pick("platform", "Platform preview", 0.0, &PLATFORMS),
    pick("kscale", "K scale", 1.0, &K_SCALES),
    // ---- Clip face
    knob("c.drive", "Drive", 0.0, 36.0, 0.0, "dB"),
    knob("c.ceiling", "Ceiling", -24.0, 0.0, -0.1, "dB"),
    pick("c.shape", "Shape", 0.0, &SHAPES),
    knob("c.soft", "Softness", 0.0, 100.0, 50.0, "%"),
    pick("c.bands", "Bands", 0.0, &BANDS),
    pick("c.where", "Where", 0.0, &WHERE),
    pick("c.qual", "Quality", 2.0, &QUALITY),
    knob("c.out", "Output", -24.0, 12.0, 0.0, "dB"),
    // ---- Clip deep
    logknob("c.x1", "Crossover 1", 30.0, 500.0, 120.0, "Hz"),
    logknob("c.x2", "Crossover 2", 200.0, 5000.0, 1000.0, "Hz"),
    logknob("c.x3", "Crossover 3", 2000.0, 16000.0, 6000.0, "Hz"),
    knob("c.b1.trim", "Band 1 drive", -12.0, 12.0, 0.0, "dB"),
    knob("c.b2.trim", "Band 2 drive", -12.0, 12.0, 0.0, "dB"),
    knob("c.b3.trim", "Band 3 drive", -12.0, 12.0, 0.0, "dB"),
    knob("c.b4.trim", "Band 4 drive", -12.0, 12.0, 0.0, "dB"),
    pick("c.b1.shape", "Band 1 shape", 0.0, &BAND_SHAPES),
    pick("c.b2.shape", "Band 2 shape", 0.0, &BAND_SHAPES),
    pick("c.b3.shape", "Band 3 shape", 0.0, &BAND_SHAPES),
    pick("c.b4.shape", "Band 4 shape", 0.0, &BAND_SHAPES),
    // ---- Master face
    knob("m.loud", "Loudness", -6.0, 6.0, 0.0, "dB"),
    knob("m.tone", "Tone", 0.0, 200.0, 100.0, "%"),
    knob("m.glue", "Glue", -100.0, 100.0, 0.0, "%"),
    knob("m.width", "Width", -100.0, 100.0, 0.0, "%"),
    knob("m.punch", "Punch", -100.0, 100.0, 0.0, "%"),
    knob("m.low", "Low end", -100.0, 100.0, 0.0, "%"),
    knob("m.clip", "Clip", -100.0, 100.0, 0.0, "%"),
    // ---- Master deep
    knob("m.gain", "Limiter drive", 0.0, 24.0, 0.0, "dB"),
    pick("m.style", "Limiter style", 1.0, &STYLES),
    knob("m.eq1", "Sub", -6.0, 6.0, 0.0, "dB"),
    knob("m.eq2", "Low", -6.0, 6.0, 0.0, "dB"),
    knob("m.eq3", "Mid", -6.0, 6.0, 0.0, "dB"),
    knob("m.eq4", "Presence", -6.0, 6.0, 0.0, "dB"),
    knob("m.eq5", "Air", -6.0, 6.0, 0.0, "dB"),
    logknob("m.xlo", "Low crossover", 40.0, 500.0, 120.0, "Hz"),
    logknob("m.xhi", "High crossover", 1000.0, 10_000.0, 2500.0, "Hz"),
    knob("m.thr1", "Glue low", -30.0, 0.0, 0.0, "dB"),
    knob("m.thr2", "Glue mid", -30.0, 0.0, 0.0, "dB"),
    knob("m.thr3", "Glue high", -30.0, 0.0, 0.0, "dB"),
    knob("m.ratio", "Glue ratio", 1.0, 4.0, 1.5, ":1"),
    logknob("m.low_hz", "Low end crossover", 40.0, 300.0, 100.0, "Hz"),
    knob("m.low_ctl", "Low peak control", 0.0, 100.0, 0.0, "%"),
    knob("m.clip_amt", "Clip amount", 0.0, 100.0, 0.0, "%"),
    pick("m.clip_shape", "Clip shape", 0.0, &SHAPES),
    pick("m.clip_q", "Clip quality", 2.0, &QUALITY),
    toggle("m.leveler", "Leveler", false),
    toggle("m.drop", "Drop-aware", false),
    pick("m.style_t", "Style target", 0.0, &STYLE_TARGETS),
    // ---- Legacy
    pick("legacy", "Legacy device", 0.0, &LEGACY),
];

pub fn table() -> &'static [ParamDef] {
    &TABLE
}
