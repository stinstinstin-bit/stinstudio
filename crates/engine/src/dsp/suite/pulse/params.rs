//! Pulse's parameter table: one row per user control, built once by code from the layouts
//! below (the 32 lanes repeat one layout), every row a plain [`ParamDef`] with a stable id.
//!
//! - Rows 0–7: the Kit face (Kick Pitch, Punch, Tail, Swing, Ghosts, Life, Tone, Drive).
//!   [`FACES`] lists the eight rows each mode's face shows (Kick and Perform re-point some).
//! - [`GLOBAL`]: mode, sequencer, groove pool, swing by family, song key, accent waves, fill,
//!   main chain (Pump, glue, drive, clipper, trim), sends, buses, Perform.
//! - [`KICK`]: the kick designer (five layers, Rumble tail, 808 bass use).
//! - [`LANES`]: 32 lanes of [`l::LEN`] rows (two banks of 16).
//! - Song data rides in rows: `song_key` (0 = unknown) for the key tuning.

use std::sync::OnceLock;

use crate::catalog::ParamDef;

use super::super::kit::{knob, logknob, pick, toggle};
use super::groove::TEMPLATE_NAMES;
use super::voices::VOICES;

pub const N_LANES: usize = 32;
pub const MODES: [&str; 3] = ["Kit", "Kick", "Perform"];
pub const MODE_KIT: usize = 0;
pub const MODE_KICK: usize = 1;
pub const MODE_PERFORM: usize = 2;

pub const KEYS: [&str; 13] = ["Off", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub const FILL_EVERY: [&str; 5] = ["Off", "2 bars", "4 bars", "8 bars", "16 bars"];
pub const FILL_BARS: [u32; 5] = [0, 2, 4, 8, 16];
pub const SHAPES: [&str; 4] = ["Soft", "Tape", "Hard", "Fold"];
pub const ECHO_SYNC: [&str; 6] = ["1/16", "1/8T", "1/8", "1/8D", "1/4", "1/4D"];
/// `ECHO_SYNC` as indices into Expanse's own sync list.
pub const ECHO_SYNC_EXPANSE: [f32; 6] = [4.0, 6.0, 7.0, 8.0, 10.0, 11.0];
pub const REPEAT: [&str; 8] = ["Off", "1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32", "1/32T"];
/// Note-repeat step in beats (index 0 = off).
pub const REPEAT_BEATS: [f64; 8] = [0.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125, 1.0 / 12.0];
pub const BANKS: [&str; 2] = ["A", "B"];
pub const PATTERNS: [&str; 16] = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P"];
pub const VARIANTS: [&str; 4] = ["1", "2", "3", "4"];
pub const GROUPS: [&str; 17] = ["Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];
pub const BUSES: [&str; 5] = ["Main", "Bus 1", "Bus 2", "Bus 3", "Bus 4"];
pub const FAMILIES: [&str; 6] = ["Auto", "Low", "Snare", "Hats", "Perc", "FX"];
pub const BASS_VOICES: [&str; 3] = ["Kick", "Boom", "Log"];
pub const CLICK_KINDS: [&str; 5] = ["Tick", "Snap", "Thock", "Chirp", "Dust"];
pub const N_CLICKS: usize = 60;

// ------------------------------------------------------------------ face

pub const KICK_PITCH: usize = 0;
pub const PUNCH: usize = 1;
pub const TAIL: usize = 2;
pub const SWING: usize = 3;
pub const GHOSTS: usize = 4;
pub const LIFE: usize = 5;
pub const TONE: usize = 6;
pub const DRIVE: usize = 7;

const FACE_ROWS: [ParamDef; 8] = [
    knob("kick_pitch", "Kick Pitch", 24.0, 60.0, 31.0, "note"),
    knob("punch", "Punch", 0.0, 100.0, 50.0, "%"),
    knob("tail", "Tail", 0.0, 100.0, 50.0, "%"),
    knob("swing", "Swing", 0.0, 100.0, 0.0, "%"),
    knob("ghosts", "Ghosts", 0.0, 100.0, 0.0, "%"),
    knob("life", "Life", 0.0, 100.0, 0.0, "%"),
    knob("tone", "Tone", -100.0, 100.0, 0.0, "%"),
    knob("drive", "Drive", 0.0, 100.0, 0.0, "%"),
];

// ------------------------------------------------------------------ globals

pub const GLOBAL: usize = 8;
pub mod g {
    pub const MODE: usize = 0;
    pub const SEQ: usize = 1;
    pub const GROOVE: usize = 2;
    pub const GROOVE_AMT: usize = 3;
    pub const QUANT: usize = 4;
    pub const TIMING: usize = 5;
    pub const RANDOM: usize = 6;
    pub const VEL: usize = 7;
    pub const SW_LOW: usize = 8;
    pub const SW_SNARE: usize = 9;
    pub const SW_HAT: usize = 10;
    pub const SW_PERC: usize = 11;
    pub const SW_FX: usize = 12;
    pub const SONG_KEY: usize = 13;
    pub const KEY_SNAP: usize = 14;
    pub const GHOST_LVL: usize = 15;
    pub const GHOST_TONE: usize = 16;
    pub const ACCENT: usize = 17;
    pub const AW_2: usize = 18;
    pub const AW_4: usize = 19;
    pub const AW_6: usize = 20;
    pub const AW_8: usize = 21;
    pub const AW_RAND: usize = 22;
    pub const FILL: usize = 23;
    pub const FILL_EVERY: usize = 24;
    pub const PUMP: usize = 25;
    pub const PUMP_REL: usize = 26;
    pub const GLUE: usize = 27;
    pub const SHAPE: usize = 28;
    pub const CLIP: usize = 29;
    pub const TRIM: usize = 30;
    pub const RET_A: usize = 31;
    pub const ROOM_DECAY: usize = 32;
    pub const ROOM_TONE: usize = 33;
    pub const RET_B: usize = 34;
    pub const ECHO_SYNC: usize = 35;
    pub const ECHO_FB: usize = 36;
    pub const BUS_LVL: usize = 37; // 4 rows
    pub const BUS_DRIVE: usize = 41; // 4 rows
    pub const PERF_RATE: usize = 45;
    pub const PERF_BANK: usize = 46;
    pub const PERF_REC: usize = 47;
    pub const PERF_PRESSURE: usize = 48;
    pub const PATTERN: usize = 49;
    pub const CHAIN: usize = 50;
    pub const LEN: usize = 51;
}

fn global_rows() -> Vec<ParamDef> {
    let mut v = vec![
        pick("mode", "Mode", 0.0, &MODES),
        toggle("seq", "Sequencer", true),
        pick("groove", "Groove", 0.0, TEMPLATE_NAMES),
        knob("groove_amt", "Groove amount", 0.0, 100.0, 100.0, "%"),
        knob("groove_quant", "Quantise", 0.0, 100.0, 0.0, "%"),
        knob("groove_timing", "Timing", 0.0, 100.0, 100.0, "%"),
        knob("groove_random", "Random", 0.0, 20.0, 0.0, "ms"),
        knob("groove_vel", "Velocity", 0.0, 100.0, 100.0, "%"),
        knob("sw_low", "Swing: kicks and bass", 0.0, 100.0, 100.0, "%"),
        knob("sw_snare", "Swing: snares and claps", 0.0, 100.0, 100.0, "%"),
        knob("sw_hat", "Swing: hats", 0.0, 100.0, 100.0, "%"),
        knob("sw_perc", "Swing: percussion", 0.0, 100.0, 80.0, "%"),
        knob("sw_fx", "Swing: FX", 0.0, 100.0, 50.0, "%"),
        pick("song_key", "Song key", 0.0, &KEYS),
        toggle("key_snap", "Kick follows key", true),
        knob("ghost_lvl", "Ghost level", -40.0, -3.0, -16.0, "dB"),
        knob("ghost_tone", "Ghost tone", 0.0, 100.0, 40.0, "%"),
        knob("accent", "Accent", 0.0, 12.0, 4.0, "dB"),
        knob("aw_2", "Accent wave 1/2 bar", 0.0, 100.0, 0.0, "%"),
        knob("aw_4", "Accent wave 1/4 bar", 0.0, 100.0, 0.0, "%"),
        knob("aw_6", "Accent wave 1/6 bar", 0.0, 100.0, 0.0, "%"),
        knob("aw_8", "Accent wave 1/8 bar", 0.0, 100.0, 0.0, "%"),
        knob("aw_rand", "Accent random", 0.0, 100.0, 0.0, "%"),
        toggle("fill", "Fill", false),
        pick("fill_every", "Fill every", 0.0, &FILL_EVERY),
        knob("pump", "Pump", 0.0, 100.0, 0.0, "%"),
        logknob("pump_rel", "Pump release", 30.0, 600.0, 150.0, "ms"),
        knob("glue", "Glue", 0.0, 100.0, 0.0, "%"),
        pick("shape", "Drive shape", 0.0, &SHAPES),
        toggle("clip", "Clipper", true),
        knob("trim", "Trim", -24.0, 12.0, 0.0, "dB"),
        knob("ret_a", "Room return", -60.0, 6.0, 0.0, "dB"),
        logknob("room_decay", "Room decay", 0.2, 8.0, 1.2, "s"),
        knob("room_tone", "Room tone", -100.0, 100.0, -20.0, "%"),
        knob("ret_b", "Echo return", -60.0, 6.0, 0.0, "dB"),
        pick("echo_sync", "Echo time", 3.0, &ECHO_SYNC),
        knob("echo_fb", "Echo feedback", 0.0, 90.0, 35.0, "%"),
    ];
    for (i, id) in ["bus1_lvl", "bus2_lvl", "bus3_lvl", "bus4_lvl"].iter().enumerate() {
        v.push(knob(id, BUS_LVL_LABELS[i], -60.0, 6.0, 0.0, "dB"));
    }
    for (i, id) in ["bus1_drive", "bus2_drive", "bus3_drive", "bus4_drive"].iter().enumerate() {
        v.push(knob(id, BUS_DRIVE_LABELS[i], 0.0, 100.0, 0.0, "%"));
    }
    v.extend([
        pick("perf_rate", "Repeat rate", 0.0, &REPEAT),
        pick("perf_bank", "Pad bank", 0.0, &BANKS),
        toggle("perf_rec", "Record", false),
        toggle("perf_pressure", "Pressure sets velocity", true),
        pick("pattern", "Pattern", 0.0, &PATTERNS),
        toggle("chain", "Play chain", false),
    ]);
    assert_eq!(v.len(), g::LEN);
    v
}

const BUS_LVL_LABELS: [&str; 4] = ["Bus 1 level", "Bus 2 level", "Bus 3 level", "Bus 4 level"];
const BUS_DRIVE_LABELS: [&str; 4] = ["Bus 1 drive", "Bus 2 drive", "Bus 3 drive", "Bus 4 drive"];

// ------------------------------------------------------------------ kick designer

pub const KICK: usize = GLOBAL + g::LEN;
pub mod k {
    pub const BODY: usize = 0;
    pub const START: usize = 1;
    pub const SWEEP: usize = 2;
    pub const CURVE: usize = 3;
    pub const DECAY: usize = 4;
    pub const SUB: usize = 5;
    pub const SUBHARM: usize = 6;
    pub const SUBDECAY: usize = 7;
    pub const CLICK: usize = 8;
    pub const CLICKTYPE: usize = 9;
    pub const CLICKTONE: usize = 10;
    pub const KNOCK: usize = 11;
    pub const KNOCKFREQ: usize = 12;
    pub const KNOCKDECAY: usize = 13;
    pub const SAMPLE: usize = 14;
    pub const RUMBLE: usize = 15;
    pub const RUMBLE_TONE: usize = 16;
    pub const GLIDE: usize = 17;
    pub const LEGATO: usize = 18;
    pub const BASSVOICE: usize = 19;
    pub const GATE: usize = 20;
    pub const TRACK_CLICK: usize = 21;
    pub const TRACK_KNOCK: usize = 22;
    pub const LEN: usize = 23;
}

fn kick_rows() -> Vec<ParamDef> {
    let v = vec![
        knob("k.body", "Body", -60.0, 6.0, 0.0, "dB"),
        knob("k.start", "Sweep depth", 0.0, 60.0, 30.0, "st"),
        logknob("k.sweep", "Sweep time", 2.0, 400.0, 45.0, "ms"),
        knob("k.curve", "Sweep curve", -100.0, 100.0, 0.0, "%"),
        logknob("k.decay", "Body decay", 30.0, 4000.0, 420.0, "ms"),
        knob("k.sub", "Sub", 0.0, 100.0, 40.0, "%"),
        knob("k.subharm", "Sub harmonics", 0.0, 100.0, 20.0, "%"),
        logknob("k.subdecay", "Sub decay", 30.0, 6000.0, 500.0, "ms"),
        knob("k.click", "Click", 0.0, 100.0, 50.0, "%"),
        pick("k.clicktype", "Click type", 0.0, click_names()),
        knob("k.clicktone", "Click tone", -100.0, 100.0, 0.0, "%"),
        knob("k.knock", "Knock", 0.0, 100.0, 20.0, "%"),
        logknob("k.knockfreq", "Knock freq", 80.0, 2000.0, 220.0, "Hz"),
        logknob("k.knockdecay", "Knock decay", 5.0, 300.0, 40.0, "ms"),
        knob("k.sample", "Sample layer", 0.0, 100.0, 0.0, "%"),
        knob("k.rumble", "Rumble", 0.0, 100.0, 0.0, "%"),
        knob("k.rumble_tone", "Rumble darkness", 0.0, 100.0, 50.0, "%"),
        logknob("k.glide", "Glide", 1.0, 1000.0, 60.0, "ms"),
        toggle("k.legato", "Legato", true),
        pick("k.bassvoice", "Bass voice", 0.0, &BASS_VOICES),
        knob("k.gate", "Tail gate", 0.0, 100.0, 0.0, "%"),
        toggle("k.track_click", "Click follows key", false),
        toggle("k.track_knock", "Knock follows key", false),
    ];
    assert_eq!(v.len(), k::LEN);
    v
}

/// The 60 procedural clicks' names ("Tick 01" … "Dust 12").
pub fn click_names() -> &'static [&'static str] {
    static N: OnceLock<&'static [&'static str]> = OnceLock::new();
    N.get_or_init(|| {
        let v: Vec<String> = (0..N_CLICKS).map(|i| format!("{} {:02}", CLICK_KINDS[i / 12], i % 12 + 1)).collect();
        leak_list(v)
    })
}

// ------------------------------------------------------------------ lanes

pub const LANES: usize = KICK + k::LEN;
pub mod l {
    pub const VOICE: usize = 0;
    pub const VAR: usize = 1;
    pub const KEY: usize = 2;
    pub const TUNE: usize = 3;
    pub const DECAY: usize = 4;
    pub const TONE: usize = 5;
    pub const CHR: usize = 6;
    pub const BEND: usize = 7;
    pub const LEVEL: usize = 8;
    pub const PAN: usize = 9;
    pub const DRIVE: usize = 10;
    pub const FILTER: usize = 11;
    pub const CRUSH: usize = 12;
    pub const TRANS: usize = 13;
    pub const CHOKE: usize = 14;
    pub const CUTBY: usize = 15;
    pub const SEND_A: usize = 16;
    pub const SEND_B: usize = 17;
    pub const BUS: usize = 18;
    pub const GROOVE: usize = 19;
    pub const FAMILY: usize = 20;
    pub const KEYTRACK: usize = 21;
    pub const VELSENS: usize = 22;
    pub const AGE: usize = 23;
    pub const GLIDE: usize = 24;
    pub const MUTE: usize = 25;
    pub const SOLO: usize = 26;
    pub const B_VOICE: usize = 27;
    pub const B_VAR: usize = 28;
    pub const B_TUNE: usize = 29;
    pub const B_DECAY: usize = 30;
    pub const B_TONE: usize = 31;
    pub const B_LEVEL: usize = 32;
    pub const C_VOICE: usize = 33;
    pub const C_VAR: usize = 34;
    pub const C_TUNE: usize = 35;
    pub const C_DECAY: usize = 36;
    pub const C_TONE: usize = 37;
    pub const C_LEVEL: usize = 38;
    pub const S_LEVEL: usize = 39;
    pub const S_TUNE: usize = 40;
    pub const S_START: usize = 41;
    pub const LEN: usize = 42;
}

pub const COUNT: usize = LANES + N_LANES * l::LEN;

/// Row of lane `i`'s field `f`.
#[inline]
pub const fn lane(i: usize, f: usize) -> usize {
    LANES + i * l::LEN + f
}

/// The default kit's lanes: (voice, variant, key, choke group).
pub const INIT_LANES: [(usize, usize, f32, f32); 12] = [
    (3, 0, 36.0, 0.0),  // Kick (designer)
    (5, 0, 39.0, 0.0),  // Clap
    (4, 0, 38.0, 0.0),  // Snap
    (9, 0, 42.0, 1.0),  // closed hat, chokes the open one
    (9, 1, 46.0, 1.0),  // open hat
    (10, 0, 51.0, 0.0), // ride
    (6, 0, 45.0, 0.0),  // tom
    (12, 0, 70.0, 0.0), // shaker
    (7, 0, 37.0, 0.0),  // rim
    (8, 0, 56.0, 0.0),  // cowbell
    (13, 0, 63.0, 0.0), // conga (Hand)
    (15, 0, 54.0, 0.0), // tambourine (Jingle)
];

/// Trigger keys of lanes 12–31 in the default kit.
const MORE_KEYS: [f32; 20] =
    [49.0, 47.0, 50.0, 64.0, 60.0, 61.0, 62.0, 65.0, 66.0, 67.0, 68.0, 69.0, 71.0, 72.0, 73.0, 74.0, 75.0, 76.0, 77.0, 78.0];

fn lane_rows(i: usize) -> Vec<ParamDef> {
    let p = |s: &str| leak(format!("l{}.{}", i + 1, s));
    let lbl = |s: &str| leak(format!("Lane {} {}", i + 1, s));
    let (voice, var, key, choke) = if i < INIT_LANES.len() { INIT_LANES[i] } else { (0, 0, MORE_KEYS[i - INIT_LANES.len()], 0.0) };
    let v = vec![
        pick(p("voice"), lbl("voice"), voice as f64, &VOICES),
        pick(p("var"), lbl("variant"), var as f64, &VARIANTS),
        knob(p("key"), lbl("trigger key"), 0.0, 127.0, key as f64, "note"),
        knob(p("tune"), lbl("tune"), -24.0, 24.0, 0.0, "st"),
        logknob(p("decay"), lbl("decay"), 0.1, 10.0, 1.0, "x"),
        knob(p("tone"), lbl("tone"), -100.0, 100.0, 0.0, "%"),
        knob(p("chr"), lbl("character"), 0.0, 100.0, 50.0, "%"),
        knob(p("bend"), lbl("bend"), 0.0, 100.0, 30.0, "%"),
        knob(p("level"), lbl("level"), -60.0, 6.0, -6.0, "dB"),
        knob(p("pan"), lbl("pan"), -100.0, 100.0, 0.0, "%"),
        knob(p("drive"), lbl("drive"), 0.0, 100.0, 0.0, "%"),
        knob(p("filter"), lbl("filter"), -100.0, 100.0, 0.0, "%"),
        knob(p("crush"), lbl("lo-fi"), 0.0, 100.0, 0.0, "%"),
        knob(p("trans"), lbl("transient"), -100.0, 100.0, 0.0, "%"),
        pick(p("choke"), lbl("choke group"), choke as f64, &GROUPS),
        pick(p("cutby"), lbl("cut by"), 0.0, &GROUPS),
        knob(p("send_a"), lbl("room send"), 0.0, 100.0, 0.0, "%"),
        knob(p("send_b"), lbl("echo send"), 0.0, 100.0, 0.0, "%"),
        pick(p("bus"), lbl("output"), 0.0, &BUSES),
        knob(p("groove"), lbl("groove amount"), 0.0, 100.0, 100.0, "%"),
        pick(p("family"), lbl("family"), 0.0, &FAMILIES),
        toggle(p("keytrack"), lbl("follows key"), false),
        knob(p("velsens"), lbl("velocity"), 0.0, 100.0, 70.0, "%"),
        knob(p("age"), lbl("age"), 0.0, 100.0, 0.0, "%"),
        knob(p("glide"), lbl("glide"), 0.0, 500.0, 0.0, "ms"),
        toggle(p("mute"), lbl("mute"), false),
        toggle(p("solo"), lbl("solo"), false),
        pick(p("b_voice"), lbl("layer 2 voice"), 0.0, &VOICES),
        pick(p("b_var"), lbl("layer 2 variant"), 0.0, &VARIANTS),
        knob(p("b_tune"), lbl("layer 2 tune"), -24.0, 24.0, 0.0, "st"),
        logknob(p("b_decay"), lbl("layer 2 decay"), 0.1, 10.0, 1.0, "x"),
        knob(p("b_tone"), lbl("layer 2 tone"), -100.0, 100.0, 0.0, "%"),
        knob(p("b_level"), lbl("layer 2 level"), -60.0, 6.0, -6.0, "dB"),
        pick(p("c_voice"), lbl("layer 3 voice"), 0.0, &VOICES),
        pick(p("c_var"), lbl("layer 3 variant"), 0.0, &VARIANTS),
        knob(p("c_tune"), lbl("layer 3 tune"), -24.0, 24.0, 0.0, "st"),
        logknob(p("c_decay"), lbl("layer 3 decay"), 0.1, 10.0, 1.0, "x"),
        knob(p("c_tone"), lbl("layer 3 tone"), -100.0, 100.0, 0.0, "%"),
        knob(p("c_level"), lbl("layer 3 level"), -60.0, 6.0, -6.0, "dB"),
        knob(p("s_level"), lbl("sample layer"), 0.0, 100.0, 100.0, "%"),
        knob(p("s_tune"), lbl("sample tune"), -24.0, 24.0, 0.0, "st"),
        knob(p("s_start"), lbl("sample start"), 0.0, 100.0, 0.0, "%"),
    ];
    assert_eq!(v.len(), l::LEN);
    v
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn leak_list(v: Vec<String>) -> &'static [&'static str] {
    Box::leak(v.into_iter().map(leak).collect::<Vec<_>>().into_boxed_slice())
}

/// The whole table (built once).
pub fn params() -> &'static [ParamDef] {
    static T: OnceLock<Vec<ParamDef>> = OnceLock::new();
    T.get_or_init(|| {
        let mut v: Vec<ParamDef> = FACE_ROWS.to_vec();
        v.extend(global_rows());
        v.extend(kick_rows());
        for i in 0..N_LANES {
            v.extend(lane_rows(i));
        }
        assert_eq!(v.len(), COUNT);
        v
    })
}

/// Each mode's eight face controls, in the doc's order (Kit, Kick, Perform).
pub const FACES: [[usize; 8]; 3] = [
    [KICK_PITCH, PUNCH, TAIL, SWING, GHOSTS, LIFE, TONE, DRIVE],
    [KICK_PITCH, PUNCH, TAIL, KICK + k::SUB, KICK + k::CLICKTONE, KICK + k::KNOCK, DRIVE, KICK + k::GLIDE],
    [GLOBAL + g::PERF_RATE, SWING, GHOSTS, LIFE, GLOBAL + g::ACCENT, TONE, DRIVE, GLOBAL + g::PERF_REC],
];

/// One-line plain-words tooltips for the face controls.
pub const TOOLTIPS: [(&str, &str); 12] = [
    ("kick_pitch", "Kick Pitch: the kick's note; with a song key it snaps to the key's root or fifth."),
    ("punch", "Punch: how hard the kick's click and pitch sweep hit."),
    ("tail", "Tail: how long the kick rings."),
    ("swing", "Swing: pushes the off-beat 16ths late, from straight (50 %) to heavy shuffle (75 %)."),
    ("ghosts", "Ghosts: quiet swung extra hits around the kick and clap."),
    ("life", "Life: small random changes so the loop feels played, not pasted."),
    ("tone", "Tone: tilts the whole kit darker or brighter."),
    ("drive", "Drive: warmth and grit on the whole kit."),
    ("k.sub", "Sub: the clean low layer under the kick."),
    ("k.knock", "Knock: the kick's mid-range thump."),
    ("k.glide", "Glide: how slowly the 808 bass slides between notes."),
    ("perf_rate", "Repeat rate: how fast a held pad repeats, locked to the tempo."),
];
