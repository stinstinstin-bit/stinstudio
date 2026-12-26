//! Forge's factory presets, by style ("Start here" first in each folder). Every preset is
//! overrides on the table's defaults; none is an artist's patch.
//!
//! Shape rows hold the index into [`super::shapes::SHAPES`] (band shape rows one more, 0 being
//! "Main"); mod routes name targets by their index in [`super::params::DEST_IDS`].

use crate::dsp::suite::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], start_here: bool, values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here, values }
}

// shapes used below
const WARM_TUBE: f32 = 0.0;
const TUBE_PUSH: f32 = 3.0;
const TAPE: f32 = 6.0;
const CASSETTE: f32 = 8.0;
const CRUNCH_AMP: f32 = 12.0;
const FUZZ_AMP: f32 = 14.0;
const BASS_AMP: f32 = 15.0;
const PEDAL: f32 = 16.0;
const TRANSFORMER: f32 = 17.0;
const SOFT: f32 = 22.0;
const CLIP: f32 = 28.0;
const FOLD: f32 = 29.0;
const DOUBLE_FOLD: f32 = 30.0;
const SINE: f32 = 31.0;
const RECT_FULL: f32 = 33.0;
const ODD: f32 = 35.0;
const FUZZ: f32 = 36.0;
const GRIT: f32 = 39.0;

// mod targets (indices into DEST_IDS)
const T_VOWEL: f32 = 13.0;
const T_B2_DRIVE: f32 = 25.0;
const T_DRIVE_TONE: f32 = 18.0;
const T_COMB_FB: f32 = 15.0;

pub static PRESETS: &[SuitePreset] = &[
    // ---- Rolling tech house
    p(
        "Roller Weight",
        &["Rolling tech house", "bass"],
        true,
        &[
            ("mode", 0.0),
            ("bass.sub", 2.0),
            ("bass.subdrive", 10.0),
            ("bass.drive", 25.0),
            ("bass.shape", TAPE),
            ("bass.squash", 25.0),
            ("bass.kick", 70.0),
            ("bass.k.src", 1.0),
            ("bass.k.rate", 2.0),
            ("bass.k.rel", 120.0),
            ("bass.width", 110.0),
        ],
    ),
    p(
        "Groove Bump",
        &["Rolling tech house", "bass"],
        false,
        &[
            ("mode", 0.0),
            ("bass.sub", 3.0),
            ("bass.xover", 90.0),
            ("bass.drive", 35.0),
            ("bass.shape", WARM_TUBE),
            ("bass.squash", 35.0),
            ("bass.kick", 45.0),
            ("bass.k.src", 1.0),
            ("bass.k.rel", 180.0),
        ],
    ),
    p(
        "Warm Drum Tape",
        &["Rolling tech house", "drums"],
        false,
        &[
            ("mode", 4.0),
            ("tape.input", 6.0),
            ("tape.speed", 2.0),
            ("tape.form", 0.0),
            ("tape.console", 40.0),
            ("tape.bump", 60.0),
            ("tape.comp", 40.0),
            ("tape.clip", 15.0),
        ],
    ),
    p(
        "Shuffle Grit",
        &["Rolling tech house", "percussion"],
        false,
        &[
            ("mode", 1.0),
            ("drive.shape", GRIT),
            ("drive.drive", 40.0),
            ("drive.bands", 1.0),
            ("drive.x1", 2500.0),
            ("drive.b1.drive", -12.0),
            ("drive.b2.width", 140.0),
            ("mix", 60.0),
        ],
    ),
    // ---- Bass house
    p(
        "Talk Box House",
        &["Bass house", "bass"],
        true,
        &[
            ("mode", 0.0),
            ("bass.shape", FOLD),
            ("bass.drive", 45.0),
            ("bass.squash", 30.0),
            ("bass.throat", 80.0),
            ("bass.th.mode", 0.0),
            ("bass.th.res", 60.0),
            ("lfo1.sync", 6.0),
            ("lfo1.shape", 1.0),
            ("mod1.src", 1.0),
            ("mod1.dst", T_VOWEL),
            ("mod1.amt", 100.0),
        ],
    ),
    p(
        "Snarl Up",
        &["Bass house", "bass"],
        false,
        &[
            ("mode", 0.0),
            ("bass.shape", CRUNCH_AMP),
            ("bass.drive", 60.0),
            ("bass.squash", 45.0),
            ("bass.throat", 40.0),
            ("bass.th.mode", 2.0),
            ("bass.th.follow", 1.0),
            ("bass.th.fb", 50.0),
        ],
    ),
    p(
        "Stab Bite",
        &["Bass house", "stabs"],
        false,
        &[
            ("mode", 1.0),
            ("drive.bands", 2.0),
            ("drive.shape", TUBE_PUSH),
            ("drive.drive", 45.0),
            ("drive.x1", 300.0),
            ("drive.x2", 3000.0),
            ("drive.b1.drive", -12.0),
            ("drive.b2.shape", CRUNCH_AMP + 1.0),
            ("drive.b3.drive", 4.0),
            ("drive.squash", 30.0),
        ],
    ),
    // ---- UKG and speed garage
    p(
        "Garage Reese Glide",
        &["UKG and speed garage", "bass"],
        true,
        &[
            ("mode", 0.0),
            ("bass.shape", ODD),
            ("bass.drive", 40.0),
            ("bass.width", 140.0),
            ("bass.squash", 30.0),
            ("lfo1.rate", 0.3),
            ("mod1.src", 1.0),
            ("mod1.dst", 6.0),
            ("mod1.amt", 25.0),
        ],
    ),
    p(
        "Organ Bark",
        &["UKG and speed garage", "keys"],
        false,
        &[("mode", 1.0), ("drive.shape", CRUNCH_AMP), ("drive.drive", 40.0), ("drive.tone", 20.0), ("drive.dynamics", 40.0)],
    ),
    p(
        "Vocal Crunch",
        &["UKG and speed garage", "vocals"],
        false,
        &[("mode", 1.0), ("drive.shape", WARM_TUBE), ("drive.drive", 45.0), ("drive.tone", 15.0), ("mix", 55.0)],
    ),
    // ---- Rap vocals
    p(
        "Rage Vocal Grit",
        &["Rap", "vocals"],
        true,
        &[("mode", 1.0), ("drive.shape", CLIP), ("drive.drive", 45.0), ("drive.tone", 20.0), ("drive.dynamics", 20.0), ("mix", 45.0)],
    ),
    p(
        "Mosh Vocal",
        &["Rap", "vocals"],
        false,
        &[("mode", 1.0), ("drive.shape", FUZZ), ("drive.drive", 55.0), ("drive.tone", 10.0), ("mix", 35.0)],
    ),
    p(
        "Dusty Tape Verse",
        &["Rap", "vocals"],
        false,
        &[("mode", 1.0), ("drive.shape", CASSETTE), ("drive.drive", 40.0), ("drive.tone", -15.0), ("mix", 70.0)],
    ),
    // ---- Bassline
    p(
        "Bassline Wobble",
        &["Bassline", "bass"],
        true,
        &[
            ("mode", 0.0),
            ("bass.shape", SINE),
            ("bass.drive", 50.0),
            ("bass.throat", 70.0),
            ("bass.th.mode", 0.0),
            ("lfo1.sync", 5.0),
            ("mod1.src", 1.0),
            ("mod1.dst", T_VOWEL),
            ("mod1.amt", 80.0),
            ("mod2.src", 1.0),
            ("mod2.dst", 2.0),
            ("mod2.amt", 20.0),
        ],
    ),
    p(
        "Reese Pressure",
        &["Bassline", "bass"],
        false,
        &[
            ("mode", 0.0),
            ("bass.shape", TRANSFORMER),
            ("bass.drive", 55.0),
            ("bass.squash", 55.0),
            ("bass.width", 150.0),
            ("bass.subdrive", 25.0),
        ],
    ),
    // ---- Dubstep
    p(
        "Riddim Chew",
        &["Dubstep", "bass"],
        true,
        &[
            ("mode", 1.0),
            ("drive.shape", DOUBLE_FOLD),
            ("drive.drive", 55.0),
            ("drive.bands", 1.0),
            ("drive.x1", 200.0),
            ("drive.b1.shape", SOFT + 1.0),
            ("drive.b1.drive", -12.0),
            ("drive.squash", 50.0),
            ("fin.clip", 30.0),
        ],
    ),
    p(
        "Growl Throat",
        &["Dubstep", "bass"],
        false,
        &[
            ("mode", 0.0),
            ("bass.shape", FUZZ),
            ("bass.drive", 60.0),
            ("bass.throat", 85.0),
            ("bass.th.mode", 2.0),
            ("bass.th.fb", 70.0),
            ("bass.th.follow", 1.0),
            ("lfo1.sync", 7.0),
            ("lfo1.shape", 6.0),
            ("mod1.src", 1.0),
            ("mod1.dst", T_VOWEL),
            ("mod1.amt", 100.0),
            ("mod2.src", 1.0),
            ("mod2.dst", T_COMB_FB),
            ("mod2.amt", 20.0),
        ],
    ),
    p(
        "Neuro Bite",
        &["Dubstep", "bass"],
        false,
        &[
            ("mode", 1.0),
            ("drive.bands", 2.0),
            ("drive.shape", FUZZ_AMP),
            ("drive.drive", 60.0),
            ("drive.feedback", 40.0),
            ("drive.b2.fbhz", 700.0),
            ("drive.b3.shape", RECT_FULL + 1.0),
            ("lfo1.sync", 6.0),
            ("mod1.src", 1.0),
            ("mod1.dst", T_B2_DRIVE),
            ("mod1.amt", 40.0),
        ],
    ),
    p(
        "Everything OTT",
        &["Dubstep", "bus"],
        false,
        &[("mode", 2.0), ("sq.depth", 100.0), ("sq.up", 130.0), ("sq.down", 120.0), ("sq.in", 3.0), ("fin.match", 0.0)],
    ),
    // ---- Melodic house
    p(
        "Phone Mic",
        &["Melodic house", "vocals"],
        true,
        &[
            ("mode", 3.0),
            ("wear.tone", 90.0),
            ("wear.tmode", 2.0),
            ("wear.drive", 30.0),
            ("wear.dshape", CLIP),
            ("wear.noise", 10.0),
            ("wear.ntype", 7.0),
        ],
    ),
    p(
        "Old Cassette Pad",
        &["Melodic house", "pads"],
        false,
        &[
            ("mode", 3.0),
            ("wear.noise", 25.0),
            ("wear.ntype", 3.0),
            ("wear.wobble", 35.0),
            ("wear.wrate", 0.5),
            ("wear.wear", 45.0),
            ("wear.tape", 0.0),
            ("wear.drive", 20.0),
            ("wear.dshape", CASSETTE),
            ("wear.tone", -20.0),
        ],
    ),
    p(
        "Dusty Keys",
        &["Melodic house", "keys"],
        false,
        &[
            ("mode", 3.0),
            ("wear.noise", 30.0),
            ("wear.ntype", 0.0),
            ("wear.wobble", 15.0),
            ("wear.digital", 25.0),
            ("wear.srate", 22_000.0),
            ("wear.bits", 12.0),
            ("wear.wear", 25.0),
        ],
    ),
    p(
        "Soft Glue",
        &["Melodic house", "bus"],
        false,
        &[
            ("mode", 2.0),
            ("sq.bands", 0.0),
            ("sq.char", 1.0),
            ("sq.b1.type", 1.0),
            ("sq.b1.thr", -20.0),
            ("sq.b1.ratio", 2.0),
            ("sq.b1.att", 20.0),
            ("sq.b1.rel", 250.0),
            ("sq.b1.gain", 2.0),
        ],
    ),
    // ---- Acid
    p(
        "Acid Pedal",
        &["Acid", "303"],
        true,
        &[
            ("mode", 1.0),
            ("drive.bands", 0.0),
            ("drive.shape", PEDAL),
            ("drive.drive", 55.0),
            ("drive.tone", 30.0),
            ("drive.dynamics", 25.0),
            ("env1.att", 1.0),
            ("env1.dec", 180.0),
            ("mod1.src", 7.0),
            ("mod1.dst", T_DRIVE_TONE),
            ("mod1.amt", 25.0),
        ],
    ),
    p(
        "Acid Crunch",
        &["Acid", "303"],
        false,
        &[
            ("mode", 1.0),
            ("drive.bands", 1.0),
            ("drive.x1", 250.0),
            ("drive.b1.shape", 0.0),
            ("drive.b1.drive", -24.0),
            ("drive.shape", CRUNCH_AMP),
            ("drive.drive", 55.0),
            ("drive.b2.fb", 50.0),
            ("drive.feedback", 30.0),
            ("drive.b2.fbhz", 900.0),
        ],
    ),
    p(
        "Acid Bus Tape",
        &["Acid", "bus"],
        false,
        &[
            ("mode", 4.0),
            ("tape.input", 8.0),
            ("tape.form", 1.0),
            ("tape.console", 50.0),
            ("tape.comp", 50.0),
            ("tape.clip", 20.0),
            ("tape.wow", 10.0),
        ],
    ),
    // ---- Hard techno
    p(
        "Kick Distort Chain",
        &["Hard techno", "kick"],
        true,
        &[
            ("mode", 1.0),
            ("drive.shape", CLIP),
            ("drive.drive", 70.0),
            ("drive.tone", -15.0),
            ("fin.clip", 60.0),
            ("fin.ceiling", -1.0),
            ("fin.squash", 30.0),
            ("fin.match", 0.0),
        ],
    ),
    p(
        "Rumble Grit",
        &["Hard techno", "rumble"],
        false,
        &[
            ("mode", 0.0),
            ("bass.shape", BASS_AMP),
            ("bass.drive", 55.0),
            ("bass.xover", 80.0),
            ("bass.kick", 80.0),
            ("bass.k.src", 1.0),
            ("bass.k.rate", 2.0),
            ("bass.k.rel", 90.0),
            ("bass.width", 60.0),
        ],
    ),
    // ---- Utility
    p("Sub Only", &["Utility"], true, &[("mode", 0.0), ("bass.top", -36.0), ("bass.drive", 0.0), ("bass.squash", 0.0)]),
    p("Glue Squash 35 %", &["Utility", "bus"], false, &[("mode", 2.0), ("sq.depth", 35.0), ("fin.match", 0.0)]),
    p("Clean OTT", &["Utility", "bus"], false, &[("mode", 2.0), ("sq.depth", 60.0), ("sq.up", 80.0), ("sq.down", 100.0)]),
    p(
        "Precise 4-Band",
        &["Utility", "bus"],
        false,
        &[
            ("mode", 2.0),
            ("sq.bands", 3.0),
            ("sq.phase", 2.0),
            ("sq.x1", 120.0),
            ("sq.x2", 800.0),
            ("sq.x3", 4000.0),
            ("sq.b1.type", 1.0),
            ("sq.b2.type", 1.0),
            ("sq.b3.type", 1.0),
            ("sq.b4.type", 1.0),
            ("sq.b1.thr", -24.0),
            ("sq.b2.thr", -24.0),
            ("sq.b3.thr", -24.0),
            ("sq.b4.thr", -24.0),
        ],
    ),
    p(
        "Drum Clipper",
        &["Utility", "drums"],
        false,
        &[
            ("mode", 4.0),
            ("tape.console", 0.0),
            ("tape.comp", 0.0),
            ("tape.bump", 0.0),
            ("tape.clip", 60.0),
            ("tape.ctype", 3.0),
            ("tape.ceiling", -0.5),
        ],
    ),
    p(
        "Bus Warmth",
        &["Utility", "bus"],
        false,
        &[("mode", 4.0), ("tape.console", 60.0), ("tape.cvoice", 1.0), ("tape.comp", 15.0), ("tape.xtalk", 20.0)],
    ),
];
