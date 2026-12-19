//! Expanse's parameter table: one row per user control, in one table for every mode.
//!
//! - Rows 0–7 are the main face's eight big controls of **Space** (the first mode); every mode's
//!   face is listed in [`FACES`] (slot 7 is always Duck, slot 8 always Mix; Room's slot 4 is the
//!   shared pre-delay). Row 8 is the mode switch.
//! - Ids are namespaced by mode (`space.fb`, `echo.fb`); the shared strip's ids have no prefix.
//! - [`idx`] holds every row's index, resolved at compile time from its id ([`row`]).
//! - Song data the engine fills later rides in rows too: `song_drop` (the drop's beat + 1, 0 =
//!   none, as Build's `SONG_DROP`), `song_key` and `song_scale` (for the key-tuned tail).
//! - **Convolve** (index 4) came later: appended to [`MODES`], its rows (`conv.*`) appended at the
//!   table's end with neutral defaults, so older values and presets stay what they were.

use super::super::kit::{knob, logknob, pick, toggle, ParamDef};

pub const MODES: [&str; 5] = ["Space", "Room", "Echo", "Reverse", "Convolve"];
pub const MODE_SPACE: usize = 0;
pub const MODE_ROOM: usize = 1;
pub const MODE_ECHO: usize = 2;
pub const MODE_REVERSE: usize = 3;
/// Impulse responses: the factory set ([`IRS`]) or the user's own file.
pub const MODE_CONVOLVE: usize = 4;
/// Convolve's impulse responses: the factory set (built from code, `irs.rs`), then the user's file.
pub const IRS: [&str; 17] = [
    "Clap Room",
    "Drum Room",
    "Small Room",
    "Concrete Stairwell",
    "Warehouse",
    "Vocal Plate",
    "Bright Plate",
    "Dark Plate",
    "Small Hall",
    "Concert Hall",
    "Cathedral",
    "Short Spring",
    "Long Spring",
    "Echo Chamber",
    "80s Digital",
    "Lo-fi Box",
    "Your file",
];
/// The [`IRS`] entry that plays the user's file (`conv.file`).
pub const IR_FILE: usize = 16;
/// The largest source id `conv.file` holds exactly (an `f32`).
pub const MAX_FILE_ID: f64 = 16_777_216.0;

pub const SHAPES: [&str; 16] = [
    "Echoes",
    "Scatter",
    "Wide Hall",
    "Open Hall",
    "Long Drift",
    "Swell",
    "Slow Rise",
    "Far Rise",
    "Abyss",
    "Sparks",
    "Glitter",
    "Fourfold",
    "Even Air",
    "Deep Field",
    "Halo",
    "Pulse",
];
pub const ROOMS: [&str; 10] = ["Room", "Hall", "Plate", "Chamber", "Spring", "Ambience", "Cathedral", "Gated", "Early only", "Classic v2"];
/// Room's compat voice: the untouched Reverb v2 with its own 12 parameters.
pub const ROOM_CLASSIC: usize = 9;
pub const VOICES: [&str; 13] = [
    "Tape",
    "Worn Tape",
    "Bucket",
    "Digital",
    "Sampler",
    "Ghost",
    "Pitch",
    "Reverse",
    "Diffused",
    "Dub Spring",
    "Clean",
    "Cloud",
    "Classic",
];
/// Echo's compat voice: the untouched Delay with its own 29 parameters.
pub const VOICE_CLASSIC: usize = 12;
pub const LAYOUTS: [&str; 5] = ["Single", "Dual", "Ping-pong", "Multi-tap", "Dub"];
/// Reverse styles. "Render" (an offline render written to the timeline before the clip) needs
/// the studio's timeline-write op and comes with it.
pub const REV_STYLES: [&str; 2] = ["Live", "Backwards"];
pub const REV_LENGTHS: [&str; 6] = ["1/8", "1/4", "1/2", "1 bar", "2 bars", "4 bars"];
pub const REV_LENGTH_BEATS: [f64; 6] = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
pub const SLOPES: [&str; 4] = ["6 dB/oct", "12 dB/oct", "24 dB/oct", "48 dB/oct"];
pub const DIVS: [&str; 14] =
    ["1/64", "1/32", "1/16T", "1/16", "1/16D", "1/8T", "1/8", "1/8D", "1/4T", "1/4", "1/4D", "1/2", "1 bar", "2 bars"];
pub const DIV_BEATS: [f64; 14] = [0.0625, 0.125, 1.0 / 6.0, 0.25, 0.375, 1.0 / 3.0, 0.5, 0.75, 2.0 / 3.0, 1.0, 1.5, 2.0, 4.0, 8.0];
/// A time row's sync: "ms" (free) or one of [`DIVS`] (index − 1).
pub const SYNC: [&str; 15] =
    ["ms", "1/64", "1/32", "1/16T", "1/16", "1/16D", "1/8T", "1/8", "1/8D", "1/4T", "1/4", "1/4D", "1/2", "1 bar", "2 bars"];
pub const FREEZE_MODES: [&str; 2] = ["Hold", "Add"];
pub const DUCK_SOURCES: [&str; 3] = ["Dry", "Key", "Synced"];
pub const DUCK_BANDS: [&str; 2] = ["Full", "Lows"];
pub const DUCK_CURVES: [&str; 4] = ["Smooth", "Hard", "Long", "Short"];
pub const PUMP_RATES: [&str; 4] = ["1/8", "1/4", "1/2", "1 bar"];
pub const PUMP_RATE_BEATS: [f64; 4] = [0.5, 1.0, 2.0, 4.0];
pub const EQ_CHANNELS: [&str; 3] = ["Stereo", "Mid", "Side"];
pub const QUALITIES: [&str; 2] = ["Quality", "Eco"];
pub const AT_DROP: [&str; 4] = ["Off", "Clear", "Freeze", "Duck"];
pub const KEYS: [&str; 13] = ["None", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub const SCALES: [&str; 2] = ["Major", "Minor"];
pub const TAP_DESTS: [&str; 2] = ["Into the tank", "Out only"];
pub const SHIM_INTERVALS: [&str; 7] = ["-12", "-5", "+5", "+7", "+12", "+19", "+24"];
pub const SHIM_SEMITONES: [f32; 7] = [-12.0, -5.0, 5.0, 7.0, 12.0, 19.0, 24.0];
pub const ERAS: [&str; 3] = ["Clean", "Dark 70s", "Grainy 80s"];
pub const MOTIONS: [&str; 4] = ["Smooth", "Chorus", "Random", "Drift"];
pub const DECAY_UNITS: [&str; 2] = ["Seconds", "Beats"];
pub const LOOP_FILTERS: [&str; 5] = ["Off", "LP", "HP", "BP", "Notch"];
pub const FILTER_ROUTES: [&str; 3] = ["Serial", "Parallel", "Per channel"];
pub const TAP_GRIDS: [&str; 5] = ["1/32", "1/16T", "1/16", "1/8T", "1/8"];
pub const TAP_GRID_BEATS: [f64; 5] = [0.125, 1.0 / 6.0, 0.25, 1.0 / 3.0, 0.5];
pub const STUTTER_GRIDS: [&str; 3] = ["1/8", "1/16", "1/32"];
pub const STUTTER_GRID_BEATS: [f64; 3] = [0.5, 0.25, 0.125];
pub const LFO_SHAPES: [&str; 7] = ["Sine", "Triangle", "Saw up", "Saw down", "Square", "Sample & hold", "Smooth random"];
pub const LFO_SYNCS: [&str; 11] = ["Free", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/4T", "1/8T", "1/8D"];
pub const LFO_SYNC_BEATS: [f64; 11] = [0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 2.0 / 3.0, 1.0 / 3.0, 0.75];
pub const FOLLOW_SOURCES: [&str; 3] = ["Input", "Key", "Wet"];
pub const ENV_TRIGGERS: [&str; 4] = ["Transient", "Note", "Every beat", "Every bar"];
pub const MOD_SOURCES: [&str; 15] = [
    "Off",
    "LFO 1",
    "LFO 2",
    "LFO 3",
    "LFO 4",
    "Follower 1",
    "Follower 2",
    "Envelope 1",
    "Envelope 2",
    "XY X",
    "XY Y",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
];
pub const ROUTES: usize = 50;
pub const ECHO_TAPS: usize = 16;

/// A sync row's beats (`None` = free ms).
pub fn sync_beats(v: f32) -> Option<f64> {
    let i = super::super::kit::choice(v, SYNC.len());
    (i > 0).then(|| DIV_BEATS[i - 1])
}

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

/// The index of row `id` (a compile error when it does not exist).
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
/// The value-set size Expanse takes through `swap_data` (`[f32; SLOTS]`).
pub const SLOTS: usize = 400;
const _: () = assert!(COUNT <= SLOTS);

/// Every mode's eight face controls (row indices), in the doc's order.
pub const FACES: [[usize; 8]; 5] = [
    [idx::SPACE_SHAPE, idx::SPACE_TIME, idx::SPACE_SPREAD, idx::SPACE_DENSITY, idx::SPACE_FB, idx::SPACE_MOTION, idx::DUCK, idx::MIX],
    [idx::ROOM_ALGO, idx::ROOM_SIZE, idx::ROOM_DECAY, idx::PREDELAY, idx::ROOM_CHARACTER, idx::ROOM_TONE, idx::DUCK, idx::MIX],
    [idx::ECHO_VOICE, idx::ECHO_TIME, idx::ECHO_FB, idx::ECHO_LAYOUT, idx::ECHO_TONE, idx::ECHO_WOBBLE, idx::DUCK, idx::MIX],
    [idx::REV_STYLE, idx::REV_LENGTH, idx::REV_SPACE, idx::REV_CURVE, idx::REV_GAP, idx::REV_STUTTER, idx::DUCK, idx::MIX],
    [idx::CONV_IR, idx::CONV_SIZE, idx::CONV_DECAY, idx::PREDELAY, idx::CONV_TONE, idx::CONV_WIDTH, idx::DUCK, idx::MIX],
];

/// Plain-words tooltips for the face controls (the doc's wording), by row index.
pub fn tooltip(row: usize) -> Option<&'static str> {
    Some(match row {
        idx::SPACE_SPREAD => "echo to reverb",
        idx::SPACE_DENSITY => "separate repeats to smooth wash",
        idx::SPACE_FB => "how long it lasts",
        idx::SPACE_MOTION => "how much the tail moves",
        idx::DUCK => "gets out of the way while you play",
        idx::ROOM_CHARACTER => "clean to lively",
        idx::ROOM_TONE | idx::ECHO_TONE | idx::CONV_TONE => "dark to bright",
        idx::CONV_IR => "the space you hear: ours, or your own file",
        idx::CONV_SIZE => "shrinks or stretches the space",
        idx::CONV_DECAY => "shortens the tail",
        idx::CONV_WIDTH => "narrow to extra wide",
        idx::ECHO_FB => "how many repeats",
        idx::ECHO_WOBBLE => "tape drift",
        idx::REV_CURVE => "how it rises",
        idx::REV_GAP => "silence before the hit",
        idx::REV_SPACE => "room under the swell",
        idx::MIX => "how much of the effect you hear",
        _ => return None,
    })
}

/// Default values of every row (off the audio thread).
pub fn defaults() -> Box<[f32; SLOTS]> {
    super::super::kit::values_box::<SLOTS>(PARAMS)
}

/// Target row of mod route target `i`.
pub const MOD_TARGETS: [usize; MOD_TARGET_IDS.len()] = {
    let mut out = [0usize; MOD_TARGET_IDS.len()];
    let mut i = 0;
    while i < out.len() {
        out[i] = row(MOD_TARGET_IDS[i]);
        i += 1;
    }
    out
};

// Generated table rows (see the module docs for their meaning).
pub const PARAMS: &[ParamDef] = &[
    pick("space.shape", "Shape", 12.0, &SHAPES),
    logknob("space.time", "Time", 1.0, 2000.0, 240.0, "ms"),
    knob("space.spread", "Spread", 0.0, 100.0, 50.0, "%"),
    knob("space.density", "Density", 0.0, 100.0, 60.0, "%"),
    knob("space.fb", "Feedback", 0.0, 100.0, 55.0, "%"),
    knob("space.motion", "Motion", 0.0, 100.0, 30.0, "%"),
    knob("duck", "Duck", 0.0, 30.0, 0.0, "dB"),
    knob("mix", "Mix", 0.0, 100.0, 30.0, "%"),
    pick("mode", "Mode", 0.0, &MODES),
    pick("room.algo", "Room", 0.0, &ROOMS),
    knob("room.size", "Size", 0.0, 100.0, 50.0, "%"),
    logknob("room.decay", "Decay", 0.1, 30.0, 1.6, "s"),
    knob("room.character", "Character", 0.0, 100.0, 40.0, "%"),
    knob("room.tone", "Tone", -100.0, 100.0, 0.0, "%"),
    pick("echo.voice", "Voice", 0.0, &VOICES),
    logknob("echo.time", "Time", 1.0, 4000.0, 375.0, "ms"),
    knob("echo.fb", "Feedback", 0.0, 125.0, 40.0, "%"),
    pick("echo.layout", "Layout", 0.0, &LAYOUTS),
    knob("echo.tone", "Tone", -100.0, 100.0, 0.0, "%"),
    knob("echo.wobble", "Wobble", 0.0, 100.0, 20.0, "%"),
    pick("rev.style", "Style", 0.0, &REV_STYLES),
    pick("rev.length", "Length", 3.0, &REV_LENGTHS),
    knob("rev.space", "Space", 0.0, 100.0, 50.0, "%"),
    knob("rev.curve", "Curve", 0.0, 100.0, 50.0, "%"),
    knob("rev.gap", "Gap", 0.0, 500.0, 0.0, "ms"),
    knob("rev.stutter", "Stutter", 0.0, 100.0, 0.0, "%"),
    logknob("in_lo", "Low cut", 20.0, 2000.0, 20.0, "Hz"),
    pick("in_lo_slope", "Low cut slope", 1.0, &SLOPES),
    logknob("in_hi", "High cut", 1000.0, 20000.0, 20000.0, "Hz"),
    pick("in_hi_slope", "High cut slope", 1.0, &SLOPES),
    knob("drive", "Drive", 0.0, 100.0, 0.0, "%"),
    knob("predelay", "Pre-delay", 0.0, 1000.0, 0.0, "ms"),
    pick("pre_sync", "Pre-delay sync", 0.0, &SYNC),
    toggle("freeze", "Freeze", false),
    pick("freeze_mode", "Freeze mode", 0.0, &FREEZE_MODES),
    logknob("freeze_fade", "Freeze fade", 5.0, 2000.0, 50.0, "ms"),
    pick("duck_src", "Duck source", 0.0, &DUCK_SOURCES),
    logknob("duck_att", "Duck attack", 0.5, 100.0, 5.0, "ms"),
    logknob("duck_rel", "Duck release", 10.0, 2000.0, 250.0, "ms"),
    pick("duck_band", "Duck band", 0.0, &DUCK_BANDS),
    logknob("duck_xover", "Duck band below", 40.0, 1000.0, 200.0, "Hz"),
    pick("duck_curve", "Duck curve", 0.0, &DUCK_CURVES),
    pick("duck_rate", "Duck rate", 1.0, &PUMP_RATES),
    toggle("gate", "Tail gate", false),
    knob("gate_thr", "Gate threshold", -80.0, -20.0, -50.0, "dB"),
    knob("gate_hold", "Gate hold", 0.0, 2000.0, 150.0, "ms"),
    logknob("gate_rel", "Gate release", 10.0, 2000.0, 120.0, "ms"),
    logknob("wet_lo", "Wet low cut", 20.0, 2000.0, 20.0, "Hz"),
    logknob("wet_hi", "Wet high cut", 1000.0, 20000.0, 20000.0, "Hz"),
    pick("wet_slope", "Wet cut slope", 1.0, &SLOPES),
    logknob("weq1.freq", "Wet EQ 1 freq", 20.0, 20000.0, 100.0, "Hz"),
    knob("weq1.gain", "Wet EQ 1 gain", -18.0, 18.0, 0.0, "dB"),
    pick("weq1.ch", "Wet EQ 1 channel", 0.0, &EQ_CHANNELS),
    logknob("weq2.freq", "Wet EQ 2 freq", 20.0, 20000.0, 300.0, "Hz"),
    knob("weq2.gain", "Wet EQ 2 gain", -18.0, 18.0, 0.0, "dB"),
    logknob("weq2.q", "Wet EQ 2 Q", 0.3, 8.0, 1.0, ""),
    pick("weq2.ch", "Wet EQ 2 channel", 0.0, &EQ_CHANNELS),
    logknob("weq3.freq", "Wet EQ 3 freq", 20.0, 20000.0, 1000.0, "Hz"),
    knob("weq3.gain", "Wet EQ 3 gain", -18.0, 18.0, 0.0, "dB"),
    logknob("weq3.q", "Wet EQ 3 Q", 0.3, 8.0, 1.0, ""),
    pick("weq3.ch", "Wet EQ 3 channel", 0.0, &EQ_CHANNELS),
    logknob("weq4.freq", "Wet EQ 4 freq", 20.0, 20000.0, 3000.0, "Hz"),
    knob("weq4.gain", "Wet EQ 4 gain", -18.0, 18.0, 0.0, "dB"),
    logknob("weq4.q", "Wet EQ 4 Q", 0.3, 8.0, 1.0, ""),
    pick("weq4.ch", "Wet EQ 4 channel", 0.0, &EQ_CHANNELS),
    logknob("weq5.freq", "Wet EQ 5 freq", 20.0, 20000.0, 6000.0, "Hz"),
    knob("weq5.gain", "Wet EQ 5 gain", -18.0, 18.0, 0.0, "dB"),
    logknob("weq5.q", "Wet EQ 5 Q", 0.3, 8.0, 1.0, ""),
    pick("weq5.ch", "Wet EQ 5 channel", 0.0, &EQ_CHANNELS),
    logknob("weq6.freq", "Wet EQ 6 freq", 20.0, 20000.0, 10000.0, "Hz"),
    knob("weq6.gain", "Wet EQ 6 gain", -18.0, 18.0, 0.0, "dB"),
    pick("weq6.ch", "Wet EQ 6 channel", 0.0, &EQ_CHANNELS),
    knob("thick", "Thickness", 0.0, 100.0, 0.0, "%"),
    knob("width", "Width", -100.0, 200.0, 100.0, "%"),
    toggle("mono", "Bass mono", false),
    logknob("mono_hz", "Mono below", 40.0, 500.0, 150.0, "Hz"),
    toggle("mix_lock", "Mix lock", false),
    pick("quality", "Quality", 0.0, &QUALITIES),
    toggle("throw_mode", "Throw only", false),
    toggle("throw", "Throw", false),
    pick("at_drop", "At the drop", 0.0, &AT_DROP),
    knob("drop_dry", "Dry after drop", 0.0, 8.0, 1.0, "beats"),
    knob("song_drop", "Song drop (beat + 1)", 0.0, 1000000.0, 0.0, ""),
    pick("song_key", "Song key", 0.0, &KEYS),
    pick("song_scale", "Song scale", 0.0, &SCALES),
    logknob("deq1", "Decay EQ low", 0.25, 4.0, 1.0, "x"),
    logknob("deq2", "Decay EQ 300 Hz", 0.25, 4.0, 1.0, "x"),
    logknob("deq3", "Decay EQ 800 Hz", 0.25, 4.0, 1.0, "x"),
    logknob("deq4", "Decay EQ 2 kHz", 0.25, 4.0, 1.0, "x"),
    logknob("deq5", "Decay EQ 5 kHz", 0.25, 4.0, 1.0, "x"),
    logknob("deq6", "Decay EQ high", 0.25, 4.0, 1.0, "x"),
    pick("space.sync", "Time sync", 0.0, &SYNC),
    logknob("space.mod_rate", "Motion rate", 0.05, 8.0, 0.5, "Hz"),
    logknob("space.bass", "Bass decay", 0.25, 2.0, 1.0, "x"),
    knob("space.damp", "Damping", 0.0, 100.0, 40.0, "%"),
    logknob("space.xover", "Damping above", 1000.0, 16000.0, 5000.0, "Hz"),
    pick("space.tap1.div", "Tap 1 time", 7.0, &DIVS),
    knob("space.tap1.lvl", "Tap 1 level", 0.0, 100.0, 0.0, "%"),
    pick("space.tap2.div", "Tap 2 time", 6.0, &DIVS),
    knob("space.tap2.lvl", "Tap 2 level", 0.0, 100.0, 0.0, "%"),
    pick("space.tap3.div", "Tap 3 time", 9.0, &DIVS),
    knob("space.tap3.lvl", "Tap 3 level", 0.0, 100.0, 0.0, "%"),
    pick("space.tap4.div", "Tap 4 time", 11.0, &DIVS),
    knob("space.tap4.lvl", "Tap 4 level", 0.0, 100.0, 0.0, "%"),
    pick("space.tap_dest", "Taps go", 0.0, &TAP_DESTS),
    pick("space.shim_int", "Shimmer interval", 4.0, &SHIM_INTERVALS),
    knob("space.shim", "Shimmer", 0.0, 100.0, 0.0, "%"),
    knob("space.key", "Key-tuned tail", 0.0, 100.0, 0.0, "%"),
    knob("space.pump", "Pump", 0.0, 100.0, 0.0, "%"),
    pick("space.pump_rate", "Pump rate", 1.0, &PUMP_RATES),
    knob("room.early", "Early level", 0.0, 200.0, 100.0, "%"),
    knob("room.ediff", "Early diffusion", 0.0, 100.0, 60.0, "%"),
    knob("room.ldiff", "Late diffusion", 0.0, 100.0, 75.0, "%"),
    knob("room.attack", "Attack", 0.0, 100.0, 0.0, "%"),
    knob("room.distance", "Distance", 0.0, 100.0, 25.0, "%"),
    pick("room.era", "Era", 0.0, &ERAS),
    pick("room.motion", "Motion type", 0.0, &MOTIONS),
    logknob("room.bass", "Bass multiply", 0.25, 2.5, 1.0, "x"),
    logknob("room.bass_x", "Bass crossover", 50.0, 1000.0, 250.0, "Hz"),
    logknob("room.hi_x", "High crossover", 1000.0, 16000.0, 4000.0, "Hz"),
    knob("room.spring", "Spring tension", 0.0, 100.0, 50.0, "%"),
    logknob("room.gate_hold", "Gate time", 20.0, 1000.0, 250.0, "ms"),
    pick("room.decay_unit", "Decay in", 0.0, &DECAY_UNITS),
    logknob("room.decay_beats", "Decay (beats)", 0.25, 64.0, 4.0, "beats"),
    pick("echo.sync", "Time sync", 8.0, &SYNC),
    knob("echo.ratio", "Right time", 25.0, 200.0, 75.0, "%"),
    toggle("echo.keep", "Keep pitch", false),
    knob("echo.glide", "Time glide", 0.0, 100.0, 30.0, "%"),
    knob("echo.pitch", "Pitch", -24.0, 24.0, 0.0, "st"),
    knob("echo.sat", "Saturation", -100.0, 100.0, 0.0, "%"),
    knob("echo.diff", "Diffusion", -100.0, 100.0, 0.0, "%"),
    knob("echo.lofi", "Lo-fi", -100.0, 100.0, 0.0, "%"),
    knob("echo.age", "Age", 0.0, 100.0, 0.0, "%"),
    pick("echo.f1.type", "Loop filter 1", 0.0, &LOOP_FILTERS),
    logknob("echo.f1.freq", "Loop filter 1 freq", 20.0, 20000.0, 8000.0, "Hz"),
    knob("echo.f1.res", "Loop filter 1 resonance", 0.0, 100.0, 10.0, "%"),
    pick("echo.f2.type", "Loop filter 2", 0.0, &LOOP_FILTERS),
    logknob("echo.f2.freq", "Loop filter 2 freq", 20.0, 20000.0, 150.0, "Hz"),
    knob("echo.f2.res", "Loop filter 2 resonance", 0.0, 100.0, 10.0, "%"),
    pick("echo.f3.type", "Loop filter 3", 0.0, &LOOP_FILTERS),
    logknob("echo.f3.freq", "Loop filter 3 freq", 20.0, 20000.0, 1000.0, "Hz"),
    knob("echo.f3.res", "Loop filter 3 resonance", 0.0, 100.0, 10.0, "%"),
    pick("echo.f4.type", "Loop filter 4", 0.0, &LOOP_FILTERS),
    logknob("echo.f4.freq", "Loop filter 4 freq", 20.0, 20000.0, 2000.0, "Hz"),
    knob("echo.f4.res", "Loop filter 4 resonance", 0.0, 100.0, 10.0, "%"),
    pick("echo.f5.type", "Loop filter 5", 0.0, &LOOP_FILTERS),
    logknob("echo.f5.freq", "Loop filter 5 freq", 20.0, 20000.0, 500.0, "Hz"),
    knob("echo.f5.res", "Loop filter 5 resonance", 0.0, 100.0, 10.0, "%"),
    pick("echo.f6.type", "Loop filter 6", 0.0, &LOOP_FILTERS),
    logknob("echo.f6.freq", "Loop filter 6 freq", 20.0, 20000.0, 4000.0, "Hz"),
    knob("echo.f6.res", "Loop filter 6 resonance", 0.0, 100.0, 10.0, "%"),
    pick("echo.f_route", "Loop filter routing", 0.0, &FILTER_ROUTES),
    knob("echo.swing", "Swing", 0.0, 75.0, 0.0, "%"),
    knob("echo.feel", "Feel", -30.0, 30.0, 0.0, "ms"),
    knob("echo.accent", "Accent", -100.0, 100.0, 0.0, "%"),
    pick("echo.tap_div", "Tap grid", 2.0, &TAP_GRIDS),
    knob("echo.t1.lvl", "Tap 1 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t1.pan", "Tap 1 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t2.lvl", "Tap 2 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t2.pan", "Tap 2 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t3.lvl", "Tap 3 level", 0.0, 100.0, 100.0, "%"),
    knob("echo.t3.pan", "Tap 3 pan", -100.0, 100.0, -40.0, "%"),
    knob("echo.t4.lvl", "Tap 4 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t4.pan", "Tap 4 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t5.lvl", "Tap 5 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t5.pan", "Tap 5 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t6.lvl", "Tap 6 level", 0.0, 100.0, 70.0, "%"),
    knob("echo.t6.pan", "Tap 6 pan", -100.0, 100.0, 40.0, "%"),
    knob("echo.t7.lvl", "Tap 7 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t7.pan", "Tap 7 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t8.lvl", "Tap 8 level", 0.0, 100.0, 45.0, "%"),
    knob("echo.t8.pan", "Tap 8 pan", -100.0, 100.0, -60.0, "%"),
    knob("echo.t9.lvl", "Tap 9 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t9.pan", "Tap 9 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t10.lvl", "Tap 10 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t10.pan", "Tap 10 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t11.lvl", "Tap 11 level", 0.0, 100.0, 30.0, "%"),
    knob("echo.t11.pan", "Tap 11 pan", -100.0, 100.0, 60.0, "%"),
    knob("echo.t12.lvl", "Tap 12 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t12.pan", "Tap 12 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t13.lvl", "Tap 13 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t13.pan", "Tap 13 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t14.lvl", "Tap 14 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t14.pan", "Tap 14 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t15.lvl", "Tap 15 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t15.pan", "Tap 15 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.t16.lvl", "Tap 16 level", 0.0, 100.0, 0.0, "%"),
    knob("echo.t16.pan", "Tap 16 pan", -100.0, 100.0, 0.0, "%"),
    knob("echo.send", "Send", 0.0, 100.0, 100.0, "%"),
    knob("rev.tone", "Swell tone", -100.0, 100.0, 0.0, "%"),
    pick("rev.stutter_div", "Stutter grid", 1.0, &STUTTER_GRIDS),
    pick("lfo1.shape", "LFO 1 shape", 0.0, &LFO_SHAPES),
    logknob("lfo1.rate", "LFO 1 rate", 0.01, 20.0, 0.5, "Hz"),
    pick("lfo1.sync", "LFO 1 sync", 0.0, &LFO_SYNCS),
    knob("lfo1.phase", "LFO 1 phase", 0.0, 360.0, 0.0, "deg"),
    pick("lfo2.shape", "LFO 2 shape", 0.0, &LFO_SHAPES),
    logknob("lfo2.rate", "LFO 2 rate", 0.01, 20.0, 0.5, "Hz"),
    pick("lfo2.sync", "LFO 2 sync", 0.0, &LFO_SYNCS),
    knob("lfo2.phase", "LFO 2 phase", 0.0, 360.0, 0.0, "deg"),
    pick("lfo3.shape", "LFO 3 shape", 0.0, &LFO_SHAPES),
    logknob("lfo3.rate", "LFO 3 rate", 0.01, 20.0, 0.5, "Hz"),
    pick("lfo3.sync", "LFO 3 sync", 0.0, &LFO_SYNCS),
    knob("lfo3.phase", "LFO 3 phase", 0.0, 360.0, 0.0, "deg"),
    pick("lfo4.shape", "LFO 4 shape", 0.0, &LFO_SHAPES),
    logknob("lfo4.rate", "LFO 4 rate", 0.01, 20.0, 0.5, "Hz"),
    pick("lfo4.sync", "LFO 4 sync", 0.0, &LFO_SYNCS),
    knob("lfo4.phase", "LFO 4 phase", 0.0, 360.0, 0.0, "deg"),
    pick("fol1.src", "Follower 1 source", 0.0, &FOLLOW_SOURCES),
    logknob("fol1.att", "Follower 1 attack", 0.1, 500.0, 10.0, "ms"),
    logknob("fol1.rel", "Follower 1 release", 5.0, 5000.0, 200.0, "ms"),
    knob("fol1.gain", "Follower 1 gain", 0.0, 400.0, 100.0, "%"),
    pick("fol2.src", "Follower 2 source", 0.0, &FOLLOW_SOURCES),
    logknob("fol2.att", "Follower 2 attack", 0.1, 500.0, 10.0, "ms"),
    logknob("fol2.rel", "Follower 2 release", 5.0, 5000.0, 200.0, "ms"),
    knob("fol2.gain", "Follower 2 gain", 0.0, 400.0, 100.0, "%"),
    pick("env1.trig", "Envelope 1 trigger", 0.0, &ENV_TRIGGERS),
    logknob("env1.att", "Envelope 1 attack", 0.1, 2000.0, 5.0, "ms"),
    knob("env1.hold", "Envelope 1 hold", 0.0, 2000.0, 50.0, "ms"),
    logknob("env1.dec", "Envelope 1 decay", 1.0, 5000.0, 300.0, "ms"),
    knob("env1.thr", "Envelope 1 threshold", -60.0, 0.0, -24.0, "dB"),
    pick("env2.trig", "Envelope 2 trigger", 0.0, &ENV_TRIGGERS),
    logknob("env2.att", "Envelope 2 attack", 0.1, 2000.0, 5.0, "ms"),
    knob("env2.hold", "Envelope 2 hold", 0.0, 2000.0, 50.0, "ms"),
    logknob("env2.dec", "Envelope 2 decay", 1.0, 5000.0, 300.0, "ms"),
    knob("env2.thr", "Envelope 2 threshold", -60.0, 0.0, -24.0, "dB"),
    knob("xy.x", "XY X", 0.0, 100.0, 50.0, "%"),
    knob("xy.y", "XY Y", 0.0, 100.0, 50.0, "%"),
    knob("macro1", "Macro 1", 0.0, 100.0, 0.0, "%"),
    knob("macro2", "Macro 2", 0.0, 100.0, 0.0, "%"),
    knob("macro3", "Macro 3", 0.0, 100.0, 0.0, "%"),
    knob("macro4", "Macro 4", 0.0, 100.0, 0.0, "%"),
    pick("r1.src", "Route 1 source", 0.0, &MOD_SOURCES),
    pick("r1.dst", "Route 1 target", 0.0, &MOD_TARGET_NAMES),
    knob("r1.amt", "Route 1 amount", -100.0, 100.0, 0.0, "%"),
    pick("r2.src", "Route 2 source", 0.0, &MOD_SOURCES),
    pick("r2.dst", "Route 2 target", 0.0, &MOD_TARGET_NAMES),
    knob("r2.amt", "Route 2 amount", -100.0, 100.0, 0.0, "%"),
    pick("r3.src", "Route 3 source", 0.0, &MOD_SOURCES),
    pick("r3.dst", "Route 3 target", 0.0, &MOD_TARGET_NAMES),
    knob("r3.amt", "Route 3 amount", -100.0, 100.0, 0.0, "%"),
    pick("r4.src", "Route 4 source", 0.0, &MOD_SOURCES),
    pick("r4.dst", "Route 4 target", 0.0, &MOD_TARGET_NAMES),
    knob("r4.amt", "Route 4 amount", -100.0, 100.0, 0.0, "%"),
    pick("r5.src", "Route 5 source", 0.0, &MOD_SOURCES),
    pick("r5.dst", "Route 5 target", 0.0, &MOD_TARGET_NAMES),
    knob("r5.amt", "Route 5 amount", -100.0, 100.0, 0.0, "%"),
    pick("r6.src", "Route 6 source", 0.0, &MOD_SOURCES),
    pick("r6.dst", "Route 6 target", 0.0, &MOD_TARGET_NAMES),
    knob("r6.amt", "Route 6 amount", -100.0, 100.0, 0.0, "%"),
    pick("r7.src", "Route 7 source", 0.0, &MOD_SOURCES),
    pick("r7.dst", "Route 7 target", 0.0, &MOD_TARGET_NAMES),
    knob("r7.amt", "Route 7 amount", -100.0, 100.0, 0.0, "%"),
    pick("r8.src", "Route 8 source", 0.0, &MOD_SOURCES),
    pick("r8.dst", "Route 8 target", 0.0, &MOD_TARGET_NAMES),
    knob("r8.amt", "Route 8 amount", -100.0, 100.0, 0.0, "%"),
    pick("r9.src", "Route 9 source", 0.0, &MOD_SOURCES),
    pick("r9.dst", "Route 9 target", 0.0, &MOD_TARGET_NAMES),
    knob("r9.amt", "Route 9 amount", -100.0, 100.0, 0.0, "%"),
    pick("r10.src", "Route 10 source", 0.0, &MOD_SOURCES),
    pick("r10.dst", "Route 10 target", 0.0, &MOD_TARGET_NAMES),
    knob("r10.amt", "Route 10 amount", -100.0, 100.0, 0.0, "%"),
    pick("r11.src", "Route 11 source", 0.0, &MOD_SOURCES),
    pick("r11.dst", "Route 11 target", 0.0, &MOD_TARGET_NAMES),
    knob("r11.amt", "Route 11 amount", -100.0, 100.0, 0.0, "%"),
    pick("r12.src", "Route 12 source", 0.0, &MOD_SOURCES),
    pick("r12.dst", "Route 12 target", 0.0, &MOD_TARGET_NAMES),
    knob("r12.amt", "Route 12 amount", -100.0, 100.0, 0.0, "%"),
    pick("r13.src", "Route 13 source", 0.0, &MOD_SOURCES),
    pick("r13.dst", "Route 13 target", 0.0, &MOD_TARGET_NAMES),
    knob("r13.amt", "Route 13 amount", -100.0, 100.0, 0.0, "%"),
    pick("r14.src", "Route 14 source", 0.0, &MOD_SOURCES),
    pick("r14.dst", "Route 14 target", 0.0, &MOD_TARGET_NAMES),
    knob("r14.amt", "Route 14 amount", -100.0, 100.0, 0.0, "%"),
    pick("r15.src", "Route 15 source", 0.0, &MOD_SOURCES),
    pick("r15.dst", "Route 15 target", 0.0, &MOD_TARGET_NAMES),
    knob("r15.amt", "Route 15 amount", -100.0, 100.0, 0.0, "%"),
    pick("r16.src", "Route 16 source", 0.0, &MOD_SOURCES),
    pick("r16.dst", "Route 16 target", 0.0, &MOD_TARGET_NAMES),
    knob("r16.amt", "Route 16 amount", -100.0, 100.0, 0.0, "%"),
    pick("r17.src", "Route 17 source", 0.0, &MOD_SOURCES),
    pick("r17.dst", "Route 17 target", 0.0, &MOD_TARGET_NAMES),
    knob("r17.amt", "Route 17 amount", -100.0, 100.0, 0.0, "%"),
    pick("r18.src", "Route 18 source", 0.0, &MOD_SOURCES),
    pick("r18.dst", "Route 18 target", 0.0, &MOD_TARGET_NAMES),
    knob("r18.amt", "Route 18 amount", -100.0, 100.0, 0.0, "%"),
    pick("r19.src", "Route 19 source", 0.0, &MOD_SOURCES),
    pick("r19.dst", "Route 19 target", 0.0, &MOD_TARGET_NAMES),
    knob("r19.amt", "Route 19 amount", -100.0, 100.0, 0.0, "%"),
    pick("r20.src", "Route 20 source", 0.0, &MOD_SOURCES),
    pick("r20.dst", "Route 20 target", 0.0, &MOD_TARGET_NAMES),
    knob("r20.amt", "Route 20 amount", -100.0, 100.0, 0.0, "%"),
    pick("r21.src", "Route 21 source", 0.0, &MOD_SOURCES),
    pick("r21.dst", "Route 21 target", 0.0, &MOD_TARGET_NAMES),
    knob("r21.amt", "Route 21 amount", -100.0, 100.0, 0.0, "%"),
    pick("r22.src", "Route 22 source", 0.0, &MOD_SOURCES),
    pick("r22.dst", "Route 22 target", 0.0, &MOD_TARGET_NAMES),
    knob("r22.amt", "Route 22 amount", -100.0, 100.0, 0.0, "%"),
    pick("r23.src", "Route 23 source", 0.0, &MOD_SOURCES),
    pick("r23.dst", "Route 23 target", 0.0, &MOD_TARGET_NAMES),
    knob("r23.amt", "Route 23 amount", -100.0, 100.0, 0.0, "%"),
    pick("r24.src", "Route 24 source", 0.0, &MOD_SOURCES),
    pick("r24.dst", "Route 24 target", 0.0, &MOD_TARGET_NAMES),
    knob("r24.amt", "Route 24 amount", -100.0, 100.0, 0.0, "%"),
    pick("r25.src", "Route 25 source", 0.0, &MOD_SOURCES),
    pick("r25.dst", "Route 25 target", 0.0, &MOD_TARGET_NAMES),
    knob("r25.amt", "Route 25 amount", -100.0, 100.0, 0.0, "%"),
    pick("r26.src", "Route 26 source", 0.0, &MOD_SOURCES),
    pick("r26.dst", "Route 26 target", 0.0, &MOD_TARGET_NAMES),
    knob("r26.amt", "Route 26 amount", -100.0, 100.0, 0.0, "%"),
    pick("r27.src", "Route 27 source", 0.0, &MOD_SOURCES),
    pick("r27.dst", "Route 27 target", 0.0, &MOD_TARGET_NAMES),
    knob("r27.amt", "Route 27 amount", -100.0, 100.0, 0.0, "%"),
    pick("r28.src", "Route 28 source", 0.0, &MOD_SOURCES),
    pick("r28.dst", "Route 28 target", 0.0, &MOD_TARGET_NAMES),
    knob("r28.amt", "Route 28 amount", -100.0, 100.0, 0.0, "%"),
    pick("r29.src", "Route 29 source", 0.0, &MOD_SOURCES),
    pick("r29.dst", "Route 29 target", 0.0, &MOD_TARGET_NAMES),
    knob("r29.amt", "Route 29 amount", -100.0, 100.0, 0.0, "%"),
    pick("r30.src", "Route 30 source", 0.0, &MOD_SOURCES),
    pick("r30.dst", "Route 30 target", 0.0, &MOD_TARGET_NAMES),
    knob("r30.amt", "Route 30 amount", -100.0, 100.0, 0.0, "%"),
    pick("r31.src", "Route 31 source", 0.0, &MOD_SOURCES),
    pick("r31.dst", "Route 31 target", 0.0, &MOD_TARGET_NAMES),
    knob("r31.amt", "Route 31 amount", -100.0, 100.0, 0.0, "%"),
    pick("r32.src", "Route 32 source", 0.0, &MOD_SOURCES),
    pick("r32.dst", "Route 32 target", 0.0, &MOD_TARGET_NAMES),
    knob("r32.amt", "Route 32 amount", -100.0, 100.0, 0.0, "%"),
    pick("r33.src", "Route 33 source", 0.0, &MOD_SOURCES),
    pick("r33.dst", "Route 33 target", 0.0, &MOD_TARGET_NAMES),
    knob("r33.amt", "Route 33 amount", -100.0, 100.0, 0.0, "%"),
    pick("r34.src", "Route 34 source", 0.0, &MOD_SOURCES),
    pick("r34.dst", "Route 34 target", 0.0, &MOD_TARGET_NAMES),
    knob("r34.amt", "Route 34 amount", -100.0, 100.0, 0.0, "%"),
    pick("r35.src", "Route 35 source", 0.0, &MOD_SOURCES),
    pick("r35.dst", "Route 35 target", 0.0, &MOD_TARGET_NAMES),
    knob("r35.amt", "Route 35 amount", -100.0, 100.0, 0.0, "%"),
    pick("r36.src", "Route 36 source", 0.0, &MOD_SOURCES),
    pick("r36.dst", "Route 36 target", 0.0, &MOD_TARGET_NAMES),
    knob("r36.amt", "Route 36 amount", -100.0, 100.0, 0.0, "%"),
    pick("r37.src", "Route 37 source", 0.0, &MOD_SOURCES),
    pick("r37.dst", "Route 37 target", 0.0, &MOD_TARGET_NAMES),
    knob("r37.amt", "Route 37 amount", -100.0, 100.0, 0.0, "%"),
    pick("r38.src", "Route 38 source", 0.0, &MOD_SOURCES),
    pick("r38.dst", "Route 38 target", 0.0, &MOD_TARGET_NAMES),
    knob("r38.amt", "Route 38 amount", -100.0, 100.0, 0.0, "%"),
    pick("r39.src", "Route 39 source", 0.0, &MOD_SOURCES),
    pick("r39.dst", "Route 39 target", 0.0, &MOD_TARGET_NAMES),
    knob("r39.amt", "Route 39 amount", -100.0, 100.0, 0.0, "%"),
    pick("r40.src", "Route 40 source", 0.0, &MOD_SOURCES),
    pick("r40.dst", "Route 40 target", 0.0, &MOD_TARGET_NAMES),
    knob("r40.amt", "Route 40 amount", -100.0, 100.0, 0.0, "%"),
    pick("r41.src", "Route 41 source", 0.0, &MOD_SOURCES),
    pick("r41.dst", "Route 41 target", 0.0, &MOD_TARGET_NAMES),
    knob("r41.amt", "Route 41 amount", -100.0, 100.0, 0.0, "%"),
    pick("r42.src", "Route 42 source", 0.0, &MOD_SOURCES),
    pick("r42.dst", "Route 42 target", 0.0, &MOD_TARGET_NAMES),
    knob("r42.amt", "Route 42 amount", -100.0, 100.0, 0.0, "%"),
    pick("r43.src", "Route 43 source", 0.0, &MOD_SOURCES),
    pick("r43.dst", "Route 43 target", 0.0, &MOD_TARGET_NAMES),
    knob("r43.amt", "Route 43 amount", -100.0, 100.0, 0.0, "%"),
    pick("r44.src", "Route 44 source", 0.0, &MOD_SOURCES),
    pick("r44.dst", "Route 44 target", 0.0, &MOD_TARGET_NAMES),
    knob("r44.amt", "Route 44 amount", -100.0, 100.0, 0.0, "%"),
    pick("r45.src", "Route 45 source", 0.0, &MOD_SOURCES),
    pick("r45.dst", "Route 45 target", 0.0, &MOD_TARGET_NAMES),
    knob("r45.amt", "Route 45 amount", -100.0, 100.0, 0.0, "%"),
    pick("r46.src", "Route 46 source", 0.0, &MOD_SOURCES),
    pick("r46.dst", "Route 46 target", 0.0, &MOD_TARGET_NAMES),
    knob("r46.amt", "Route 46 amount", -100.0, 100.0, 0.0, "%"),
    pick("r47.src", "Route 47 source", 0.0, &MOD_SOURCES),
    pick("r47.dst", "Route 47 target", 0.0, &MOD_TARGET_NAMES),
    knob("r47.amt", "Route 47 amount", -100.0, 100.0, 0.0, "%"),
    pick("r48.src", "Route 48 source", 0.0, &MOD_SOURCES),
    pick("r48.dst", "Route 48 target", 0.0, &MOD_TARGET_NAMES),
    knob("r48.amt", "Route 48 amount", -100.0, 100.0, 0.0, "%"),
    pick("r49.src", "Route 49 source", 0.0, &MOD_SOURCES),
    pick("r49.dst", "Route 49 target", 0.0, &MOD_TARGET_NAMES),
    knob("r49.amt", "Route 49 amount", -100.0, 100.0, 0.0, "%"),
    pick("r50.src", "Route 50 source", 0.0, &MOD_SOURCES),
    pick("r50.dst", "Route 50 target", 0.0, &MOD_TARGET_NAMES),
    knob("r50.amt", "Route 50 amount", -100.0, 100.0, 0.0, "%"),
    // Convolve (appended: older value sets keep their rows)
    pick("conv.ir", "IR", 2.0, &IRS),
    knob("conv.size", "Size", 50.0, 200.0, 100.0, "%"),
    knob("conv.decay", "Decay", 10.0, 100.0, 100.0, "%"),
    knob("conv.tone", "Tone", -100.0, 100.0, 0.0, "%"),
    knob("conv.width", "Width", 0.0, 200.0, 100.0, "%"),
    knob("conv.start", "Trim start", 0.0, 500.0, 0.0, "ms"),
    knob("conv.end", "Trim end", 5.0, 100.0, 100.0, "%"),
    toggle("conv.reverse", "Reverse", false),
    toggle("conv.true", "True stereo", true),
    knob("conv.file", "Your IR file (source)", 0.0, MAX_FILE_ID, 0.0, ""),
];

/// Row ids a mod route can target, in the order of [`MOD_TARGET_NAMES`].
pub const MOD_TARGET_IDS: [&str; 44] = [
    "space.time",
    "space.spread",
    "space.density",
    "space.fb",
    "space.motion",
    "space.shim",
    "space.pump",
    "room.size",
    "room.decay",
    "room.character",
    "room.tone",
    "room.distance",
    "room.early",
    "echo.time",
    "echo.fb",
    "echo.tone",
    "echo.wobble",
    "echo.pitch",
    "echo.sat",
    "echo.diff",
    "echo.lofi",
    "echo.swing",
    "duck",
    "mix",
    "drive",
    "predelay",
    "width",
    "thick",
    "in_lo",
    "in_hi",
    "wet_lo",
    "wet_hi",
    "weq1.gain",
    "weq2.gain",
    "weq3.gain",
    "weq4.gain",
    "weq5.gain",
    "weq6.gain",
    "deq1",
    "deq2",
    "deq3",
    "deq4",
    "deq5",
    "deq6",
];
pub const MOD_TARGET_NAMES: [&str; 44] = [
    "Space Time",
    "Space Spread",
    "Space Density",
    "Space Feedback",
    "Space Motion",
    "Space Shimmer",
    "Space Pump",
    "Room Size",
    "Room Decay",
    "Room Character",
    "Room Tone",
    "Room Distance",
    "Room Early level",
    "Echo Time",
    "Echo Feedback",
    "Echo Tone",
    "Echo Wobble",
    "Echo Pitch",
    "Echo Saturation",
    "Echo Diffusion",
    "Echo Lo-fi",
    "Echo Swing",
    "Duck",
    "Mix",
    "Drive",
    "Pre-delay",
    "Width",
    "Thickness",
    "Low cut",
    "High cut",
    "Wet low cut",
    "Wet high cut",
    "Wet EQ 1 gain",
    "Wet EQ 2 gain",
    "Wet EQ 3 gain",
    "Wet EQ 4 gain",
    "Wet EQ 5 gain",
    "Wet EQ 6 gain",
    "Decay EQ low",
    "Decay EQ 300 Hz",
    "Decay EQ 800 Hz",
    "Decay EQ 2 kHz",
    "Decay EQ 5 kHz",
    "Decay EQ high",
];

/// Row indices.
pub mod idx {
    use super::row;
    pub const SPACE_SHAPE: usize = row("space.shape");
    pub const SPACE_TIME: usize = row("space.time");
    pub const SPACE_SPREAD: usize = row("space.spread");
    pub const SPACE_DENSITY: usize = row("space.density");
    pub const SPACE_FB: usize = row("space.fb");
    pub const SPACE_MOTION: usize = row("space.motion");
    pub const DUCK: usize = row("duck");
    pub const MIX: usize = row("mix");
    pub const MODE: usize = row("mode");
    pub const ROOM_ALGO: usize = row("room.algo");
    pub const ROOM_SIZE: usize = row("room.size");
    pub const ROOM_DECAY: usize = row("room.decay");
    pub const ROOM_CHARACTER: usize = row("room.character");
    pub const ROOM_TONE: usize = row("room.tone");
    pub const ECHO_VOICE: usize = row("echo.voice");
    pub const ECHO_TIME: usize = row("echo.time");
    pub const ECHO_FB: usize = row("echo.fb");
    pub const ECHO_LAYOUT: usize = row("echo.layout");
    pub const ECHO_TONE: usize = row("echo.tone");
    pub const ECHO_WOBBLE: usize = row("echo.wobble");
    pub const REV_STYLE: usize = row("rev.style");
    pub const REV_LENGTH: usize = row("rev.length");
    pub const REV_SPACE: usize = row("rev.space");
    pub const REV_CURVE: usize = row("rev.curve");
    pub const REV_GAP: usize = row("rev.gap");
    pub const REV_STUTTER: usize = row("rev.stutter");
    pub const IN_LO: usize = row("in_lo");
    pub const IN_LO_SLOPE: usize = row("in_lo_slope");
    pub const IN_HI: usize = row("in_hi");
    pub const IN_HI_SLOPE: usize = row("in_hi_slope");
    pub const DRIVE: usize = row("drive");
    pub const PREDELAY: usize = row("predelay");
    pub const PRE_SYNC: usize = row("pre_sync");
    pub const FREEZE: usize = row("freeze");
    pub const FREEZE_MODE: usize = row("freeze_mode");
    pub const FREEZE_FADE: usize = row("freeze_fade");
    pub const DUCK_SRC: usize = row("duck_src");
    pub const DUCK_ATT: usize = row("duck_att");
    pub const DUCK_REL: usize = row("duck_rel");
    pub const DUCK_BAND: usize = row("duck_band");
    pub const DUCK_XOVER: usize = row("duck_xover");
    pub const DUCK_CURVE: usize = row("duck_curve");
    pub const DUCK_RATE: usize = row("duck_rate");
    pub const GATE: usize = row("gate");
    pub const GATE_THR: usize = row("gate_thr");
    pub const GATE_HOLD: usize = row("gate_hold");
    pub const GATE_REL: usize = row("gate_rel");
    pub const WET_LO: usize = row("wet_lo");
    pub const WET_HI: usize = row("wet_hi");
    pub const WET_SLOPE: usize = row("wet_slope");
    pub const WEQ1_FREQ: usize = row("weq1.freq");
    pub const WEQ1_GAIN: usize = row("weq1.gain");
    pub const WEQ1_CH: usize = row("weq1.ch");
    pub const WEQ2_FREQ: usize = row("weq2.freq");
    pub const WEQ2_GAIN: usize = row("weq2.gain");
    pub const WEQ2_Q: usize = row("weq2.q");
    pub const WEQ2_CH: usize = row("weq2.ch");
    pub const WEQ3_FREQ: usize = row("weq3.freq");
    pub const WEQ3_GAIN: usize = row("weq3.gain");
    pub const WEQ3_Q: usize = row("weq3.q");
    pub const WEQ3_CH: usize = row("weq3.ch");
    pub const WEQ4_FREQ: usize = row("weq4.freq");
    pub const WEQ4_GAIN: usize = row("weq4.gain");
    pub const WEQ4_Q: usize = row("weq4.q");
    pub const WEQ4_CH: usize = row("weq4.ch");
    pub const WEQ5_FREQ: usize = row("weq5.freq");
    pub const WEQ5_GAIN: usize = row("weq5.gain");
    pub const WEQ5_Q: usize = row("weq5.q");
    pub const WEQ5_CH: usize = row("weq5.ch");
    pub const WEQ6_FREQ: usize = row("weq6.freq");
    pub const WEQ6_GAIN: usize = row("weq6.gain");
    pub const WEQ6_CH: usize = row("weq6.ch");
    pub const THICK: usize = row("thick");
    pub const WIDTH: usize = row("width");
    pub const MONO: usize = row("mono");
    pub const MONO_HZ: usize = row("mono_hz");
    pub const MIX_LOCK: usize = row("mix_lock");
    pub const QUALITY: usize = row("quality");
    pub const THROW_MODE: usize = row("throw_mode");
    pub const THROW: usize = row("throw");
    pub const AT_DROP: usize = row("at_drop");
    pub const DROP_DRY: usize = row("drop_dry");
    pub const SONG_DROP: usize = row("song_drop");
    pub const SONG_KEY: usize = row("song_key");
    pub const SONG_SCALE: usize = row("song_scale");
    pub const DEQ1: usize = row("deq1");
    pub const DEQ2: usize = row("deq2");
    pub const DEQ3: usize = row("deq3");
    pub const DEQ4: usize = row("deq4");
    pub const DEQ5: usize = row("deq5");
    pub const DEQ6: usize = row("deq6");
    pub const SPACE_SYNC: usize = row("space.sync");
    pub const SPACE_MOD_RATE: usize = row("space.mod_rate");
    pub const SPACE_BASS: usize = row("space.bass");
    pub const SPACE_DAMP: usize = row("space.damp");
    pub const SPACE_XOVER: usize = row("space.xover");
    pub const SPACE_TAP1_DIV: usize = row("space.tap1.div");
    pub const SPACE_TAP1_LVL: usize = row("space.tap1.lvl");
    pub const SPACE_TAP2_DIV: usize = row("space.tap2.div");
    pub const SPACE_TAP2_LVL: usize = row("space.tap2.lvl");
    pub const SPACE_TAP3_DIV: usize = row("space.tap3.div");
    pub const SPACE_TAP3_LVL: usize = row("space.tap3.lvl");
    pub const SPACE_TAP4_DIV: usize = row("space.tap4.div");
    pub const SPACE_TAP4_LVL: usize = row("space.tap4.lvl");
    pub const SPACE_TAP_DEST: usize = row("space.tap_dest");
    pub const SPACE_SHIM_INT: usize = row("space.shim_int");
    pub const SPACE_SHIM: usize = row("space.shim");
    pub const SPACE_KEY: usize = row("space.key");
    pub const SPACE_PUMP: usize = row("space.pump");
    pub const SPACE_PUMP_RATE: usize = row("space.pump_rate");
    pub const ROOM_EARLY: usize = row("room.early");
    pub const ROOM_EDIFF: usize = row("room.ediff");
    pub const ROOM_LDIFF: usize = row("room.ldiff");
    pub const ROOM_ATTACK: usize = row("room.attack");
    pub const ROOM_DISTANCE: usize = row("room.distance");
    pub const ROOM_ERA: usize = row("room.era");
    pub const ROOM_MOTION: usize = row("room.motion");
    pub const ROOM_BASS: usize = row("room.bass");
    pub const ROOM_BASS_X: usize = row("room.bass_x");
    pub const ROOM_HI_X: usize = row("room.hi_x");
    pub const ROOM_SPRING: usize = row("room.spring");
    pub const ROOM_GATE_HOLD: usize = row("room.gate_hold");
    pub const ROOM_DECAY_UNIT: usize = row("room.decay_unit");
    pub const ROOM_DECAY_BEATS: usize = row("room.decay_beats");
    pub const ECHO_SYNC: usize = row("echo.sync");
    pub const ECHO_RATIO: usize = row("echo.ratio");
    pub const ECHO_KEEP: usize = row("echo.keep");
    pub const ECHO_GLIDE: usize = row("echo.glide");
    pub const ECHO_PITCH: usize = row("echo.pitch");
    pub const ECHO_SAT: usize = row("echo.sat");
    pub const ECHO_DIFF: usize = row("echo.diff");
    pub const ECHO_LOFI: usize = row("echo.lofi");
    pub const ECHO_AGE: usize = row("echo.age");
    pub const ECHO_F1_TYPE: usize = row("echo.f1.type");
    pub const ECHO_F1_FREQ: usize = row("echo.f1.freq");
    pub const ECHO_F1_RES: usize = row("echo.f1.res");
    pub const ECHO_F2_TYPE: usize = row("echo.f2.type");
    pub const ECHO_F2_FREQ: usize = row("echo.f2.freq");
    pub const ECHO_F2_RES: usize = row("echo.f2.res");
    pub const ECHO_F3_TYPE: usize = row("echo.f3.type");
    pub const ECHO_F3_FREQ: usize = row("echo.f3.freq");
    pub const ECHO_F3_RES: usize = row("echo.f3.res");
    pub const ECHO_F4_TYPE: usize = row("echo.f4.type");
    pub const ECHO_F4_FREQ: usize = row("echo.f4.freq");
    pub const ECHO_F4_RES: usize = row("echo.f4.res");
    pub const ECHO_F5_TYPE: usize = row("echo.f5.type");
    pub const ECHO_F5_FREQ: usize = row("echo.f5.freq");
    pub const ECHO_F5_RES: usize = row("echo.f5.res");
    pub const ECHO_F6_TYPE: usize = row("echo.f6.type");
    pub const ECHO_F6_FREQ: usize = row("echo.f6.freq");
    pub const ECHO_F6_RES: usize = row("echo.f6.res");
    pub const ECHO_F_ROUTE: usize = row("echo.f_route");
    pub const ECHO_SWING: usize = row("echo.swing");
    pub const ECHO_FEEL: usize = row("echo.feel");
    pub const ECHO_ACCENT: usize = row("echo.accent");
    pub const ECHO_TAP_DIV: usize = row("echo.tap_div");
    pub const ECHO_SEND: usize = row("echo.send");
    pub const REV_TONE: usize = row("rev.tone");
    pub const REV_STUTTER_DIV: usize = row("rev.stutter_div");
    pub const LFO1_SHAPE: usize = row("lfo1.shape");
    pub const LFO1_RATE: usize = row("lfo1.rate");
    pub const LFO1_SYNC: usize = row("lfo1.sync");
    pub const LFO1_PHASE: usize = row("lfo1.phase");
    pub const LFO2_SHAPE: usize = row("lfo2.shape");
    pub const LFO2_RATE: usize = row("lfo2.rate");
    pub const LFO2_SYNC: usize = row("lfo2.sync");
    pub const LFO2_PHASE: usize = row("lfo2.phase");
    pub const LFO3_SHAPE: usize = row("lfo3.shape");
    pub const LFO3_RATE: usize = row("lfo3.rate");
    pub const LFO3_SYNC: usize = row("lfo3.sync");
    pub const LFO3_PHASE: usize = row("lfo3.phase");
    pub const LFO4_SHAPE: usize = row("lfo4.shape");
    pub const LFO4_RATE: usize = row("lfo4.rate");
    pub const LFO4_SYNC: usize = row("lfo4.sync");
    pub const LFO4_PHASE: usize = row("lfo4.phase");
    pub const FOL1_SRC: usize = row("fol1.src");
    pub const FOL1_ATT: usize = row("fol1.att");
    pub const FOL1_REL: usize = row("fol1.rel");
    pub const FOL1_GAIN: usize = row("fol1.gain");
    pub const FOL2_SRC: usize = row("fol2.src");
    pub const FOL2_ATT: usize = row("fol2.att");
    pub const FOL2_REL: usize = row("fol2.rel");
    pub const FOL2_GAIN: usize = row("fol2.gain");
    pub const ENV1_TRIG: usize = row("env1.trig");
    pub const ENV1_ATT: usize = row("env1.att");
    pub const ENV1_HOLD: usize = row("env1.hold");
    pub const ENV1_DEC: usize = row("env1.dec");
    pub const ENV1_THR: usize = row("env1.thr");
    pub const ENV2_TRIG: usize = row("env2.trig");
    pub const ENV2_ATT: usize = row("env2.att");
    pub const ENV2_HOLD: usize = row("env2.hold");
    pub const ENV2_DEC: usize = row("env2.dec");
    pub const ENV2_THR: usize = row("env2.thr");
    pub const XY_X: usize = row("xy.x");
    pub const XY_Y: usize = row("xy.y");
    pub const MACRO1: usize = row("macro1");
    pub const MACRO2: usize = row("macro2");
    pub const MACRO3: usize = row("macro3");
    pub const MACRO4: usize = row("macro4");
    pub const CONV_IR: usize = row("conv.ir");
    pub const CONV_SIZE: usize = row("conv.size");
    pub const CONV_DECAY: usize = row("conv.decay");
    pub const CONV_TONE: usize = row("conv.tone");
    pub const CONV_WIDTH: usize = row("conv.width");
    pub const CONV_START: usize = row("conv.start");
    pub const CONV_END: usize = row("conv.end");
    pub const CONV_REVERSE: usize = row("conv.reverse");
    pub const CONV_TRUE: usize = row("conv.true");
    pub const CONV_FILE: usize = row("conv.file");
    /// First of the 16 Echo taps (level, pan per tap).
    pub const ECHO_TAP0: usize = row("echo.t1.lvl");
    /// First of the 50 mod routes (source, target, amount per route).
    pub const ROUTE0: usize = row("r1.src");
}
