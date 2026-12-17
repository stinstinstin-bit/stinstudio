//! Lens's parameter table and factory presets. None of these change the sound: they choose what
//! Lens measures against (targets, thresholds), how its analyser reads, and what the face shows.
//! Rows 0–7 are the main face's eight controls in the design's order (Prism, LUFS, Peak,
//! Target, Ribbon, Health, Iris, Compare); the view switch follows. The last rows are song data
//! the engine fills (the current section and whether it is a drop, and whether the master chain
//! already has a limiter); until it does they stay at "none".

use super::super::kit::{knob, logknob, pick, toggle, ParamDef, SuitePreset};

pub mod idx {
    pub const PRISM: usize = 0;
    pub const LUFS: usize = 1;
    pub const PEAK: usize = 2;
    pub const TARGET: usize = 3;
    pub const RIBBON: usize = 4;
    pub const HEALTH: usize = 5;
    pub const IRIS: usize = 6;
    pub const COMPARE: usize = 7;
    pub const VIEW: usize = 8;
    pub const FFT: usize = 9;
    pub const BASS_FFT: usize = 10;
    pub const SMOOTH: usize = 11;
    pub const SLOPE: usize = 12;
    pub const AVERAGE: usize = 13;
    pub const AVG_INF: usize = 14;
    pub const HOLD: usize = 15;
    pub const HOLD_INF: usize = 16;
    pub const FALL: usize = 17;
    pub const MAIN: usize = 18;
    pub const SECOND: usize = 19;
    pub const FREEZE: usize = 20;
    pub const VIEW_LO: usize = 21;
    pub const VIEW_HI: usize = 22;
    pub const CUSTOM_LUFS: usize = 23;
    pub const CLUB_LO: usize = 24;
    pub const CLUB_HI: usize = 25;
    pub const KSYS: usize = 26;
    pub const LEVELS: usize = 27;
    pub const MONO_HZ: usize = 28;
    pub const PHASE_S: usize = 29;
    pub const MONO_DB: usize = 30;
    pub const SIDE_LOW: usize = 31;
    pub const SQUASH: usize = 32;
    pub const LOUD_TOL: usize = 33;
    pub const DROP_LU: usize = 34;
    pub const TONE_DB: usize = 35;
    pub const CLASH_DB: usize = 36;
    pub const ECO: usize = 37;
    pub const SONG_SECTION: usize = 38;
    pub const SONG_DROP: usize = 39;
    pub const SONG_LIMITED: usize = 40;
}

pub const N: usize = 41;

pub const PRISM_OPTS: [&str; 4] = ["Fast", "Mix", "Detail", "Custom"];
pub const VIEWS: [&str; 6] = ["Mix", "Spectrum", "Loudness", "Stereo", "Health", "Compare"];
pub const TARGETS: [&str; 5] = ["Streaming", "Club", "Broadcast", "Custom", "None"];
pub const COMPARES: [&str; 4] = ["Off", "Reference", "Kick/Bass", "Track"];
pub const FFT_SIZES: [usize; 3] = [2048, 4096, 8192];
pub const SMOOTHING: [f32; 7] = [0.0, 1.0 / 24.0, 1.0 / 12.0, 1.0 / 6.0, 1.0 / 3.0, 0.5, 1.0];
pub const SOURCES: [&str; 5] = ["Mid", "Left", "Right", "Side", "Key"];
/// Max song section index the engine passes (0 = none).
pub const SECTIONS: usize = 16;

pub static TABLE: [ParamDef; N] = [
    pick("prism", "Prism", 1.0, &PRISM_OPTS),
    pick("lufs", "LUFS", 0.0, &["Integrated", "Short-term", "Momentary"]),
    knob("peak", "Peak ceiling", -6.0, 0.0, -1.0, "dBTP"),
    pick("target", "Target", 0.0, &TARGETS),
    pick("ribbon", "Ribbon", 0.0, &["Reset on play", "Keep"]),
    pick("health", "Health", 1.0, &["Gentle", "Normal", "Strict"]),
    logknob("iris", "Iris", 50.0, 3000.0, 300.0, "ms"),
    pick("compare", "Compare", 0.0, &COMPARES),
    pick("view", "View", 0.0, &VIEWS),
    pick("fft", "FFT size", 1.0, &["2048", "4096", "8192"]),
    toggle("bassfft", "Bass FFT", true),
    pick("smooth", "Smoothing", 3.0, &["Off", "1/24 oct", "1/12 oct", "1/6 oct", "1/3 oct", "1/2 oct", "1 oct"]),
    knob("slope", "Slope", 0.0, 6.0, 4.5, "dB/oct"),
    knob("avg", "Average", 0.0, 3.0, 0.3, "s"),
    toggle("avginf", "Infinite average", false),
    knob("hold", "Peak hold", 0.0, 10.0, 2.0, "s"),
    toggle("holdinf", "Hold forever", false),
    knob("fall", "Peak fall", 3.0, 60.0, 12.0, "dB/s"),
    pick("main", "Main trace", 0.0, &["Mid", "Left", "Right", "Side"]),
    pick("second", "Second trace", 3.0, &["Off", "Left", "Right", "Side", "Mid", "Key"]),
    toggle("freeze", "Freeze", false),
    logknob("viewlo", "View from", 10.0, 1000.0, 20.0, "Hz"),
    logknob("viewhi", "View to", 1000.0, 24_000.0, 20_000.0, "Hz"),
    knob("custom", "Custom target", -36.0, -4.0, -14.0, "LUFS"),
    knob("clublo", "Club from", -16.0, -4.0, -9.0, "LUFS"),
    knob("clubhi", "Club to", -12.0, -3.0, -6.0, "LUFS"),
    pick("ksys", "K-system", 1.0, &["K-20", "K-14", "K-12"]),
    pick("levels", "Levels", 0.0, &["Standard", "K-weighted"]),
    logknob("monohz", "Mono below", 60.0, 250.0, 120.0, "Hz"),
    knob("phases", "Phase time", 0.5, 10.0, 2.0, "s"),
    knob("monodb", "Mono loss", 1.0, 12.0, 3.0, "dB"),
    knob("sidelow", "Bass side limit", -40.0, 0.0, -20.0, "dB"),
    knob("squash", "Squash below", 3.0, 12.0, 6.0, "dB PSR"),
    knob("loudtol", "Target window", 0.5, 6.0, 1.0, "LU"),
    knob("droplu", "Drop spread", 0.5, 6.0, 2.0, "LU"),
    knob("tonedb", "Tone tolerance", 2.0, 12.0, 4.0, "dB"),
    knob("clashdb", "Clash window", 3.0, 24.0, 12.0, "dB"),
    toggle("eco", "Eco", false),
    knob("section", "Song section", 0.0, SECTIONS as f64, 0.0, ""),
    toggle("drop", "Song: in a drop", false),
    toggle("limited", "Song: master limiter on", false),
];

/// "Second trace" choice → source (None = off). Sources: 0 Mid, 1 Left, 2 Right, 3 Side, 4 Key.
pub fn second_source(v: usize) -> Option<usize> {
    match v {
        1 => Some(1),
        2 => Some(2),
        3 => Some(3),
        4 => Some(0),
        5 => Some(4),
        _ => None,
    }
}

const fn p(name: &'static str, tags: &'static [&'static str], values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here: true, values }
}

/// The design's "Start here" set (section 8).
pub static PRESETS: &[SuitePreset] = &[
    // 4,096 FFT, 1/6 octave, 4.5 dB slope, Mid plus Side, Health on
    p(
        "Mix Glance",
        &["Start here", "mix"],
        &[("prism", 3.0), ("fft", 1.0), ("smooth", 3.0), ("slope", 4.5), ("main", 0.0), ("second", 3.0), ("view", 0.0)],
    ),
    p("Beginner Check", &["Start here", "beginner"], &[("view", 4.0), ("target", 0.0), ("health", 1.0)]),
    // 16,384-point bass resolution, Kick & Bass, mono meter large
    p(
        "Sub Microscope",
        &["Start here", "bass"],
        &[("prism", 2.0), ("bassfft", 1.0), ("viewlo", 20.0), ("viewhi", 1000.0), ("compare", 2.0), ("view", 3.0), ("monohz", 120.0)],
    ),
    p("Stream Check", &["Start here", "master"], &[("target", 0.0), ("peak", -1.0), ("view", 2.0)]),
    p(
        "Club Ready",
        &["Start here", "master", "club"],
        &[("target", 1.0), ("clublo", -9.0), ("clubhi", -6.0), ("peak", -0.3), ("view", 2.0), ("squash", 6.0)],
    ),
    p("Lossless Hand-off", &["Start here", "master"], &[("target", 4.0), ("peak", -0.3), ("view", 2.0)]),
    p("Ref A/B", &["Start here", "reference"], &[("compare", 1.0), ("second", 5.0), ("view", 5.0), ("avginf", 1.0)]),
    p("Side Hunter", &["Start here", "stereo"], &[("main", 3.0), ("second", 4.0), ("view", 1.0), ("sidelow", -24.0), ("monohz", 120.0)]),
    p("Drop vs Drop", &["Start here", "loudness"], &[("view", 2.0), ("lufs", 1.0), ("droplu", 2.0)]),
    p("Phase Lock", &["Start here", "bass"], &[("compare", 2.0), ("view", 5.0)]),
    p("Spectrogram Watch", &["Start here", "spectrum"], &[("view", 1.0), ("prism", 0.0), ("second", 0.0)]),
    p("Broadcast R128", &["Start here", "broadcast"], &[("target", 2.0), ("peak", -1.0), ("view", 2.0), ("loudtol", 1.0)]),
    p("Eco Glance", &["Start here", "eco"], &[("eco", 1.0), ("second", 0.0), ("view", 2.0)]),
];
