//! Grove's parameter table: the 8 face controls first (doc order), then the global rows, then
//! 29 rows for each of the four layers (A–D). Row indices come from the [`R`] and [`L`] enums,
//! so code and table cannot drift apart (the table is checked against them in the tests).

use std::sync::OnceLock;

use super::super::kit::{knob, logknob, pick, toggle, ParamDef};
use super::found::NAMES as FOUND_NAMES;

pub const MODES: [&str; 3] = ["Layers", "Morph", "Audio in"];
pub const MODE_LAYERS: usize = 0;
pub const MODE_MORPH: usize = 1;
pub const MODE_AUDIO_IN: usize = 2;

pub const KINDS: [&str; 4] = ["Found", "Live", "Synth", "Sample"];
pub const KIND_FOUND: u8 = 0;
pub const KIND_LIVE: u8 = 1;
pub const KIND_SYNTH: u8 = 2;
pub const KIND_SAMPLE: u8 = 3;
pub const PLAYS: [&str; 2] = ["Sample", "Grains"];
pub const ROUTES: [&str; 3] = ["Filter 1", "Filter 2", "Dry"];
pub const EXCITERS: [&str; 4] = ["Strike", "Pluck", "Bow", "Dust"];
pub const WAVES: [&str; 5] = ["Sine", "Triangle", "Saw", "Square", "Soft"];
pub const UNISON: [&str; 5] = ["1", "2", "3", "4", "5"];
pub const WINDOWS: [&str; 5] = ["Hann", "Gauss", "Triangle", "Tukey", "Decay"];
pub const STEP_MODES: [&str; 4] = ["Free", "Octaves", "Fifths", "Scale"];
pub const FILTERS: [&str; 5] = ["Off", "Low-pass", "Band-pass", "High-pass", "Notch"];
pub const FROUTES: [&str; 2] = ["Series", "Parallel"];
pub const LFO_SHAPES: [&str; 7] = ["Sine", "Triangle", "Saw up", "Saw down", "Square", "S&H", "Smooth random"];
pub const SYNCS: [&str; 11] = ["Free", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/4T", "1/8T", "1/8D"];
pub const SYNC_BEATS: [f64; 11] = [0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 2.0 / 3.0, 1.0 / 3.0, 0.75];
pub const STEP_RATES: [&str; 5] = ["1/16", "1/8", "1/4", "1/2", "1 bar"];
pub const STEP_BEATS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
pub const SOURCES: [&str; 14] =
    ["Off", "Env 2", "Env 3", "LFO 1", "LFO 2", "Step 1", "Step 2", "Velocity", "Key", "Field X", "Field Y", "Random", "Wheel", "Amp env"];
pub const DESTS: [&str; 15] = [
    "Off",
    "Field X",
    "Field Y",
    "Tone",
    "Filter 1",
    "Filter 2",
    "Level",
    "Pan",
    "Pitch",
    "A level",
    "B level",
    "C level",
    "D level",
    "Grain position",
    "Grain density",
];
pub const PUMP_CURVES: [&str; 4] = ["Classic", "Smooth", "Punch", "Sub"];
/// The `pump_curves.json` names the four choices read.
pub const PUMP_CURVE_NAMES: [&str; 4] = ["Classic", "Smooth", "Punch", "Sub"];
pub const PUMP_RATES: [&str; 4] = ["1/8", "1/4", "1/2", "1 bar"];
pub const PUMP_BEATS: [f64; 4] = [0.5, 1.0, 2.0, 4.0];
pub const PATHS: [&str; 7] = ["Off", "Circle", "Figure 8", "Sweep X", "Sweep Y", "Wander", "Drawn"];
pub const PATH_DRAWN: usize = 6;
pub const PATH_BARS: [&str; 5] = ["1", "2", "4", "8", "16"];
pub const PATH_BAR_N: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
pub const SONG_KEYS: [&str; 13] = ["None", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// `pitch::scale_mask` ids 0..=11.
pub const SONG_SCALES: [&str; 12] = [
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
pub const AI_ENGINES: [&str; 2] = ["Shared", "Classic"];
pub const AI_DIRS: [&str; 3] = ["Forward", "Reverse", "Random"];
pub const AI_KEYS: [&str; 13] = ["Song", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// Bloom's own choices: Song, then `pitch::scale_mask` ids 0..=4.
pub const AI_SCALES: [&str; 6] = ["Song", "Chromatic", "Major", "Minor", "Maj pent", "Min pent"];
pub const AI_VOICINGS: [&str; 3] = ["Fifths", "Triad", "Scale"];
pub const PULSE_RATES: [&str; 7] = ["Off", "1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars"];
pub const PULSE_BEATS: [f64; 7] = [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
pub const PULSE_SHAPES: [&str; 5] = ["Sine", "Triangle", "Ramp", "Square", "Random"];
pub const PULSE_TARGETS: [&str; 4] = ["Filter", "Pump", "Grains", "Field"];

/// Global rows, in table order (the face's 8 first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum R {
    FieldX,
    FieldY,
    Tone,
    Shape,
    Haze,
    Swell,
    Pump,
    Drift,
    Mode,
    AmpA,
    AmpH,
    AmpD,
    AmpS,
    AmpR,
    E2A,
    E2D,
    E2S,
    E2R,
    E3A,
    E3D,
    E3S,
    E3R,
    F1Type,
    F1Cut,
    F1Res,
    F1Env,
    F2Type,
    F2Cut,
    F2Res,
    FRoute,
    L1Rate,
    L1Sync,
    L1Shape,
    L1Retrig,
    L1Offset,
    L2Rate,
    L2Sync,
    L2Shape,
    L2Retrig,
    L2Offset,
    S1Rate,
    S1Glide,
    S1Step0,
    S1Step1,
    S1Step2,
    S1Step3,
    S1Step4,
    S1Step5,
    S1Step6,
    S1Step7,
    S2Rate,
    S2Glide,
    S2Step0,
    S2Step1,
    S2Step2,
    S2Step3,
    S2Step4,
    S2Step5,
    S2Step6,
    S2Step7,
    M0Src,
    M0Dst,
    M0Amt,
    M1Src,
    M1Dst,
    M1Amt,
    M2Src,
    M2Dst,
    M2Amt,
    M3Src,
    M3Dst,
    M3Amt,
    M4Src,
    M4Dst,
    M4Amt,
    M5Src,
    M5Dst,
    M5Amt,
    M6Src,
    M6Dst,
    M6Amt,
    M7Src,
    M7Dst,
    M7Amt,
    PumpCurve,
    PumpRate,
    PathShape,
    PathBars,
    PathDepth,
    GrainSteps,
    SongKey,
    SongScale,
    Eco,
    Out,
    AiEngine,
    AiGain,
    AiMix,
    AiGSize,
    AiGDens,
    AiGSpray,
    AiGSteps,
    AiGDir,
    AiFreeze,
    AiKey,
    AiScale,
    AiVoice,
    AiDecay,
    AiBright,
    AiInharm,
    AiShimmer,
    AiPulseRate,
    AiPulseShape,
    AiPulseDepth,
    AiPulseTarget,
    AiLevel,
    Count,
}

/// One layer's rows, in table order (each layer's block starts at [`layer_base`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum L {
    Kind,
    Src,
    Play,
    Level,
    Pan,
    Pitch,
    Fine,
    Tone,
    KeyTrack,
    Vel,
    Start,
    Rev,
    Loop,
    Route,
    Exc,
    Mat,
    Decay,
    Bright,
    Wave,
    Voices,
    Detune,
    GSize,
    GDens,
    GSpray,
    GScan,
    GFreeze,
    GSteps,
    GWin,
    GWidth,
    Count,
}

pub const NG: usize = R::Count as usize;
pub const NL: usize = L::Count as usize;
pub const LAYERS: usize = 4;
pub const COUNT: usize = NG + LAYERS * NL;
/// Matrix slots.
pub const SLOTS: usize = 8;

#[inline]
/// A row only the voices read (layers, envelopes, the second filter, LFOs, step sequencers,
/// the matrix, Eco): it plays on a Grove channel, not on an insert (Audio in reads none).
pub fn voice_only(id: &str) -> bool {
    let pre = |p: &str| id.starts_with(p);
    ["a_", "b_", "c_", "d_", "amp_", "e2_", "e3_", "f2_", "lfo1_", "lfo2_", "st1_", "st2_"].iter().any(|p| pre(p))
        || matches!(id, "f1_env" | "f_route" | "eco")
        || (id.starts_with('m') && id[1..].split('_').next().is_some_and(|n| n.parse::<u8>().is_ok()) && id.contains('_'))
}

pub const fn r(x: R) -> usize {
    x as usize
}
#[inline]
pub const fn layer_base(layer: usize) -> usize {
    NG + layer * NL
}
#[inline]
pub const fn l(layer: usize, x: L) -> usize {
    layer_base(layer) + x as usize
}

fn globals() -> Vec<ParamDef> {
    let mut t = vec![
        knob("field_x", "Field X", 0.0, 100.0, 50.0, "%"),
        knob("field_y", "Field Y", 0.0, 100.0, 50.0, "%"),
        knob("tone", "Tone", -100.0, 100.0, 0.0, "%"),
        knob("shape", "Shape", -100.0, 100.0, 0.0, "%"),
        knob("haze", "Haze", 0.0, 100.0, 0.0, "%"),
        knob("swell", "Swell", 0.0, 100.0, 25.0, "%"),
        knob("pump", "Pump", 0.0, 100.0, 0.0, "%"),
        knob("drift", "Drift", 0.0, 100.0, 20.0, "%"),
        pick("mode", "Mode", 0.0, &MODES),
        logknob("amp_a", "Attack", 0.5, 20_000.0, 8.0, "ms"),
        knob("amp_h", "Hold", 0.0, 2000.0, 0.0, "ms"),
        logknob("amp_d", "Decay", 1.0, 20_000.0, 800.0, "ms"),
        knob("amp_s", "Sustain", 0.0, 100.0, 85.0, "%"),
        logknob("amp_r", "Release", 1.0, 30_000.0, 900.0, "ms"),
        logknob("e2_a", "Env 2 attack", 0.5, 20_000.0, 5.0, "ms"),
        logknob("e2_d", "Env 2 decay", 1.0, 20_000.0, 600.0, "ms"),
        knob("e2_s", "Env 2 sustain", 0.0, 100.0, 0.0, "%"),
        logknob("e2_r", "Env 2 release", 1.0, 30_000.0, 600.0, "ms"),
        logknob("e3_a", "Env 3 attack", 0.5, 20_000.0, 2000.0, "ms"),
        logknob("e3_d", "Env 3 decay", 1.0, 20_000.0, 3000.0, "ms"),
        knob("e3_s", "Env 3 sustain", 0.0, 100.0, 100.0, "%"),
        logknob("e3_r", "Env 3 release", 1.0, 30_000.0, 2000.0, "ms"),
        pick("f1_type", "Filter 1", 1.0, &FILTERS),
        logknob("f1_cut", "Filter 1 cutoff", 20.0, 20_000.0, 12_000.0, "Hz"),
        knob("f1_res", "Filter 1 resonance", 0.0, 100.0, 10.0, "%"),
        knob("f1_env", "Filter 1 env 2", -100.0, 100.0, 0.0, "%"),
        pick("f2_type", "Filter 2", 0.0, &FILTERS),
        logknob("f2_cut", "Filter 2 cutoff", 20.0, 20_000.0, 300.0, "Hz"),
        knob("f2_res", "Filter 2 resonance", 0.0, 100.0, 10.0, "%"),
        pick("f_route", "Filter routing", 0.0, &FROUTES),
    ];
    for (n, rate) in [("1", 0.3), ("2", 4.0)] {
        let _ = n;
        t.push(logknob(
            if rate < 1.0 { "lfo1_rate" } else { "lfo2_rate" },
            if rate < 1.0 { "LFO 1 rate" } else { "LFO 2 rate" },
            0.02,
            30.0,
            rate,
            "Hz",
        ));
        let one = rate < 1.0;
        t.push(pick(if one { "lfo1_sync" } else { "lfo2_sync" }, if one { "LFO 1 sync" } else { "LFO 2 sync" }, 0.0, &SYNCS));
        t.push(pick(if one { "lfo1_shape" } else { "lfo2_shape" }, if one { "LFO 1 shape" } else { "LFO 2 shape" }, 0.0, &LFO_SHAPES));
        t.push(toggle(if one { "lfo1_retrig" } else { "lfo2_retrig" }, if one { "LFO 1 retrigger" } else { "LFO 2 retrigger" }, false));
        t.push(knob(
            if one { "lfo1_offset" } else { "lfo2_offset" },
            if one { "LFO 1 offset" } else { "LFO 2 offset" },
            0.0,
            100.0,
            0.0,
            "%",
        ));
    }
    const S1: [&str; 8] = ["st1_0", "st1_1", "st1_2", "st1_3", "st1_4", "st1_5", "st1_6", "st1_7"];
    const S2: [&str; 8] = ["st2_0", "st2_1", "st2_2", "st2_3", "st2_4", "st2_5", "st2_6", "st2_7"];
    const S1L: [&str; 8] = ["Step 1 · 1", "Step 1 · 2", "Step 1 · 3", "Step 1 · 4", "Step 1 · 5", "Step 1 · 6", "Step 1 · 7", "Step 1 · 8"];
    const S2L: [&str; 8] = ["Step 2 · 1", "Step 2 · 2", "Step 2 · 3", "Step 2 · 4", "Step 2 · 5", "Step 2 · 6", "Step 2 · 7", "Step 2 · 8"];
    t.push(pick("st1_rate", "Step 1 rate", 1.0, &STEP_RATES));
    t.push(knob("st1_glide", "Step 1 glide", 0.0, 100.0, 0.0, "%"));
    for k in 0..8 {
        t.push(knob(S1[k], S1L[k], -100.0, 100.0, 0.0, "%"));
    }
    t.push(pick("st2_rate", "Step 2 rate", 2.0, &STEP_RATES));
    t.push(knob("st2_glide", "Step 2 glide", 0.0, 100.0, 30.0, "%"));
    for k in 0..8 {
        t.push(knob(S2[k], S2L[k], -100.0, 100.0, 0.0, "%"));
    }
    const MS: [&str; 8] = ["m1_src", "m2_src", "m3_src", "m4_src", "m5_src", "m6_src", "m7_src", "m8_src"];
    const MD: [&str; 8] = ["m1_dst", "m2_dst", "m3_dst", "m4_dst", "m5_dst", "m6_dst", "m7_dst", "m8_dst"];
    const MA: [&str; 8] = ["m1_amt", "m2_amt", "m3_amt", "m4_amt", "m5_amt", "m6_amt", "m7_amt", "m8_amt"];
    const ML: [[&str; 3]; 8] = [
        ["Slot 1 source", "Slot 1 target", "Slot 1 amount"],
        ["Slot 2 source", "Slot 2 target", "Slot 2 amount"],
        ["Slot 3 source", "Slot 3 target", "Slot 3 amount"],
        ["Slot 4 source", "Slot 4 target", "Slot 4 amount"],
        ["Slot 5 source", "Slot 5 target", "Slot 5 amount"],
        ["Slot 6 source", "Slot 6 target", "Slot 6 amount"],
        ["Slot 7 source", "Slot 7 target", "Slot 7 amount"],
        ["Slot 8 source", "Slot 8 target", "Slot 8 amount"],
    ];
    // the default slots: the wheel is Expression (brightness and level)
    let defaults: [(f64, f64, f64); 8] = [
        (12.0, 3.0, 40.0),
        (12.0, 6.0, 15.0),
        (0.0, 0.0, 0.0),
        (0.0, 0.0, 0.0),
        (0.0, 0.0, 0.0),
        (0.0, 0.0, 0.0),
        (0.0, 0.0, 0.0),
        (0.0, 0.0, 0.0),
    ];
    for k in 0..8 {
        t.push(pick(MS[k], ML[k][0], defaults[k].0, &SOURCES));
        t.push(pick(MD[k], ML[k][1], defaults[k].1, &DESTS));
        t.push(knob(MA[k], ML[k][2], -100.0, 100.0, defaults[k].2, "%"));
    }
    t.extend([
        pick("pump_curve", "Pump curve", 0.0, &PUMP_CURVES),
        pick("pump_rate", "Pump rate", 1.0, &PUMP_RATES),
        pick("path", "Field path", 0.0, &PATHS),
        pick("path_bars", "Path length", 2.0, &PATH_BARS),
        knob("path_depth", "Path depth", 0.0, 100.0, 50.0, "%"),
        pick("grain_steps", "Grain pitch steps", 0.0, &STEP_MODES),
        pick("song_key", "Song key", 0.0, &SONG_KEYS),
        pick("song_scale", "Song scale", 1.0, &SONG_SCALES),
        toggle("eco", "Eco", false),
        knob("out", "Output", -24.0, 12.0, 0.0, "dB"),
        pick("ai_engine", "Audio in engine", 0.0, &AI_ENGINES),
        knob("ai_gain", "Input gain", -24.0, 24.0, 0.0, "dB"),
        knob("ai_mix", "Mix", 0.0, 100.0, 100.0, "%"),
        logknob("ai_gsize", "Grain size", 10.0, 800.0, 120.0, "ms"),
        logknob("ai_gdens", "Grain density", 1.0, 60.0, 12.0, "/s"),
        knob("ai_gspray", "Grain spray", 0.0, 100.0, 20.0, "%"),
        knob("ai_gsteps", "Grain pitch spread", 0.0, 24.0, 12.0, "st"),
        pick("ai_gdir", "Grain direction", 0.0, &AI_DIRS),
        toggle("ai_freeze", "Freeze", false),
        pick("ai_key", "Resonate key", 0.0, &AI_KEYS),
        pick("ai_scale", "Resonate scale", 0.0, &AI_SCALES),
        pick("ai_voice", "Resonate voicing", 0.0, &AI_VOICINGS),
        logknob("ai_decay", "Resonate decay", 0.1, 12.0, 1.5, "s"),
        knob("ai_bright", "Resonate brightness", 0.0, 100.0, 50.0, "%"),
        knob("ai_inharm", "Resonate inharmonicity", 0.0, 100.0, 0.0, "%"),
        knob("ai_shimmer", "Shimmer amount", 0.0, 100.0, 70.0, "%"),
        pick("ai_pulse_rate", "Pulse rate", 0.0, &PULSE_RATES),
        pick("ai_pulse_shape", "Pulse shape", 0.0, &PULSE_SHAPES),
        knob("ai_pulse_depth", "Pulse depth", 0.0, 100.0, 50.0, "%"),
        pick("ai_pulse_target", "Pulse target", 0.0, &PULSE_TARGETS),
        toggle("ai_level", "Leveler", true),
    ]);
    t
}

/// One layer's rows (ids `a_kind`, `b_kind`, …). Defaults: A Found "Hummed Mm", B Found
/// "Glass Rim", C a soft Synth, D a Live pluck, so Init Field plays at once.
fn layer_rows(k: usize) -> Vec<ParamDef> {
    const ID: [[&str; NL]; 4] = ids();
    const LB: [[&str; NL]; 4] = labels();
    let kind = [0.0, 0.0, 2.0, 1.0][k];
    let src = [23.0, 14.0, 0.0, 0.0][k];
    let level = [0.0, -6.0, -8.0, -6.0][k];
    let i = &ID[k];
    let b = &LB[k];
    vec![
        pick(i[0], b[0], kind, &KINDS),
        pick(i[1], b[1], src, &FOUND_NAMES),
        pick(i[2], b[2], 0.0, &PLAYS),
        knob(i[3], b[3], -60.0, 6.0, level, "dB"),
        knob(i[4], b[4], -100.0, 100.0, [-20.0, 20.0, -35.0, 35.0][k], "%"),
        knob(i[5], b[5], -24.0, 24.0, 0.0, "st"),
        knob(i[6], b[6], -100.0, 100.0, 0.0, "ct"),
        knob(i[7], b[7], -100.0, 100.0, 0.0, "%"),
        knob(i[8], b[8], 0.0, 100.0, 100.0, "%"),
        knob(i[9], b[9], 0.0, 100.0, 50.0, "%"),
        knob(i[10], b[10], 0.0, 100.0, 0.0, "%"),
        toggle(i[11], b[11], false),
        toggle(i[12], b[12], true),
        pick(i[13], b[13], 0.0, &ROUTES),
        pick(i[14], b[14], 1.0, &EXCITERS),
        knob(i[15], b[15], 0.0, 100.0, 30.0, "%"),
        logknob(i[16], b[16], 0.05, 20.0, 1.5, "s"),
        knob(i[17], b[17], 0.0, 100.0, 60.0, "%"),
        pick(i[18], b[18], 4.0, &WAVES),
        pick(i[19], b[19], 2.0, &UNISON),
        knob(i[20], b[20], 0.0, 100.0, 12.0, "ct"),
        logknob(i[21], b[21], 10.0, 1000.0, 120.0, "ms"),
        logknob(i[22], b[22], 1.0, 200.0, 24.0, "/s"),
        knob(i[23], b[23], 0.0, 100.0, 10.0, "%"),
        knob(i[24], b[24], -100.0, 100.0, 5.0, "%/s"),
        toggle(i[25], b[25], false),
        knob(i[26], b[26], 0.0, 24.0, 0.0, "st"),
        pick(i[27], b[27], 0.0, &WINDOWS),
        knob(i[28], b[28], 0.0, 100.0, 60.0, "%"),
    ]
}

macro_rules! lrow {
    ($p:literal) => {
        [
            concat!($p, "_kind"),
            concat!($p, "_src"),
            concat!($p, "_play"),
            concat!($p, "_level"),
            concat!($p, "_pan"),
            concat!($p, "_pitch"),
            concat!($p, "_fine"),
            concat!($p, "_tone"),
            concat!($p, "_keytrack"),
            concat!($p, "_vel"),
            concat!($p, "_start"),
            concat!($p, "_rev"),
            concat!($p, "_loop"),
            concat!($p, "_route"),
            concat!($p, "_exc"),
            concat!($p, "_mat"),
            concat!($p, "_decay"),
            concat!($p, "_bright"),
            concat!($p, "_wave"),
            concat!($p, "_voices"),
            concat!($p, "_detune"),
            concat!($p, "_gsize"),
            concat!($p, "_gdens"),
            concat!($p, "_gspray"),
            concat!($p, "_gscan"),
            concat!($p, "_gfreeze"),
            concat!($p, "_gsteps"),
            concat!($p, "_gwin"),
            concat!($p, "_gwidth"),
        ]
    };
}
macro_rules! llab {
    ($p:literal) => {
        [
            concat!($p, " source type"),
            concat!($p, " found source"),
            concat!($p, " play"),
            concat!($p, " level"),
            concat!($p, " pan"),
            concat!($p, " pitch"),
            concat!($p, " fine"),
            concat!($p, " tone"),
            concat!($p, " key tracking"),
            concat!($p, " velocity"),
            concat!($p, " start"),
            concat!($p, " reverse"),
            concat!($p, " loop"),
            concat!($p, " filter"),
            concat!($p, " exciter"),
            concat!($p, " material"),
            concat!($p, " decay"),
            concat!($p, " brightness"),
            concat!($p, " wave"),
            concat!($p, " unison"),
            concat!($p, " detune"),
            concat!($p, " grain size"),
            concat!($p, " grain density"),
            concat!($p, " grain spray"),
            concat!($p, " grain scan"),
            concat!($p, " freeze"),
            concat!($p, " grain pitch spread"),
            concat!($p, " grain window"),
            concat!($p, " grain width"),
        ]
    };
}
const fn ids() -> [[&'static str; NL]; 4] {
    [lrow!("a"), lrow!("b"), lrow!("c"), lrow!("d")]
}
const fn labels() -> [[&'static str; NL]; 4] {
    [llab!("Layer A"), llab!("Layer B"), llab!("Layer C"), llab!("Layer D")]
}

fn build() -> Vec<ParamDef> {
    let mut t = globals();
    for k in 0..LAYERS {
        t.extend(layer_rows(k));
    }
    t
}

/// The table (built once; call it off the audio thread first, `prepare` does).
pub fn table() -> &'static [ParamDef] {
    static T: OnceLock<Vec<ParamDef>> = OnceLock::new();
    T.get_or_init(build)
}

/// Rows that crossfade (a dip) instead of smoothing when they change: the discrete layer rows.
pub fn is_layer_switch(row: L) -> bool {
    matches!(row, L::Kind | L::Src | L::Play | L::Rev | L::Loop | L::Route | L::Exc | L::Wave | L::Voices | L::GWin | L::GFreeze)
}

/// Plain-words tooltips for the face.
pub fn tooltip(row: usize) -> &'static str {
    match row {
        0 => "Field X: blends the left layers toward the right ones (Audio in: Grains toward Resonate).",
        1 => "Field Y: blends the bottom layers toward the top ones (Audio in: Shimmer toward Through).",
        2 => "Tone: darker or brighter, and moves filter 1.",
        3 => "Shape: from a short pluck to a slow swell (Audio in: grain size and ring time).",
        4 => "Haze: makes it sound like it was recorded on a phone.",
        5 => "Swell: a wash of space behind it; shimmer above 60 %.",
        6 => "Pump: ducks the wash in time with the beat.",
        7 => "Drift: slow wandering in pitch, pan and width, like it is alive.",
        _ => "",
    }
}
