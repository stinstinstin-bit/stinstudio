//! Keystone's factory presets ("Start here", by style). Stored as degrees and roles, so they
//! play in the song's key. None claims an artist's patch.

use super::super::kit::SuitePreset;
use super::styles::{arp, bass, play, prog};

const fn p(name: &'static str, tags: &'static [&'static str], start_here: bool, values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here, values }
}

const B: f32 = 2.0; // generator: Bass
const P: f32 = 1.0; // generator: Progression
const M: f32 = 3.0; // generator: Melody

pub static PRESETS: [SuitePreset; 26] = [
    // Rolling tech house
    p(
        "Rolling Bass Gap",
        &["Start here", "tech house", "bass"],
        true,
        &[("gen", B), ("bass_style", bass::ROLLING as f32), ("kick_mode", 2.0), ("slides", 1.0), ("range", 0.25), ("density", 0.6)],
    ),
    p(
        "Dub Stab Offbeat",
        &["tech house", "chords"],
        false,
        &[("gen", P), ("play_style", play::DUB_STAB as f32), ("slot_a", prog::MINOR_VAMP as f32), ("complexity", 0.7)],
    ),
    p(
        "Low Organ Bounce",
        &["tech house", "chords"],
        false,
        &[("gen", P), ("play_style", play::GARAGE_ORGAN as f32), ("slot_a", prog::MINOR_VAMP as f32), ("range", 0.3), ("voicing", 5.0)],
    ),
    // Bass house
    p(
        "Offbeat Growl Line",
        &["Start here", "bass house", "bass"],
        true,
        &[("gen", B), ("bass_style", bass::GROWL as f32), ("kick_mode", 2.0), ("movement", 0.7), ("range", 0.25)],
    ),
    p(
        "Detroit Minor 9 Stabs",
        &["bass house", "chords"],
        false,
        &[("gen", P), ("play_style", play::OFFBEAT_STAB as f32), ("slot_a", prog::DETROIT as f32), ("complexity", 0.6)],
    ),
    // UKG and speed garage
    p(
        "Two-Step Organ",
        &["Start here", "ukg", "chords"],
        true,
        &[
            ("gen", P),
            ("play_style", play::GARAGE_ORGAN as f32),
            ("slot_a", prog::GARAGE_SEVENTHS as f32),
            ("groove_on", 1.0),
            ("swing", 58.0),
            ("push_ms", -14.0),
        ],
    ),
    p(
        "Skippy Sub",
        &["ukg", "bass"],
        false,
        &[("gen", B), ("bass_style", bass::TWO_STEP as f32), ("groove_on", 1.0), ("template", 4.0), ("range", 0.25), ("kick_mode", 1.0)],
    ),
    p(
        "Garage Piano Shuffle",
        &["ukg", "chords"],
        false,
        &[
            ("gen", P),
            ("play_style", play::TWO_STEP as f32),
            ("slot_a", prog::SOULFUL as f32),
            ("scale", 0.0),
            ("groove_on", 1.0),
            ("template", 4.0),
        ],
    ),
    // Bassline
    p(
        "Wobble Octaves",
        &["Start here", "bassline", "bass"],
        true,
        &[("gen", B), ("bass_style", bass::UK_BASSLINE as f32), ("kick_mode", 3.0), ("range", 0.3)],
    ),
    p("Bleep Answer", &["bassline", "lead"], false, &[("gen", M), ("form", 5.0), ("range", 0.7), ("density", 0.5)]),
    // Dubstep
    p(
        "Half-Time Roots",
        &["Start here", "dubstep", "bass"],
        true,
        &[("gen", B), ("bass_style", bass::DUB_ROOTS as f32), ("slides", 1.0), ("slot_a", prog::DARK_HALF as f32), ("range", 0.2)],
    ),
    p("Minor Drop Riff", &["dubstep", "lead"], false, &[("gen", M), ("form", 1.0), ("range", 0.35), ("movement", 0.6), ("tension", 0.4)]),
    // Melodic house
    p(
        "Rising Arp 1/16",
        &["Start here", "melodic house", "arp"],
        true,
        &[
            ("gen", P),
            ("arp_on", 1.0),
            ("arp_order", arp::CONVERGE as f32),
            ("arp_rate", 4.0),
            ("arp_octaves", 2.0),
            ("slot_a", prog::EPIC_MINOR as f32),
        ],
    ),
    p(
        "Pad Warm 9ths",
        &["melodic house", "chords"],
        false,
        &[("gen", P), ("play_style", play::PAD_SWELL as f32), ("slot_a", prog::DEEP_SWAY as f32), ("complexity", 0.7), ("voicing", 4.0)],
    ),
    p("Hook Builder", &["melodic house", "lead"], false, &[("gen", M), ("form", 4.0), ("range", 0.6), ("tension", 0.35)]),
    // Deep and piano house
    p(
        "Piano House Bounce",
        &["Start here", "piano house", "chords"],
        true,
        &[("gen", P), ("play_style", play::PIANO_BOUNCE as f32), ("slot_a", prog::PIANO_ANTHEM as f32), ("scale", 0.0), ("key", 0.0)],
    ),
    p(
        "Deep Pad Shells",
        &["deep house", "chords"],
        false,
        &[("gen", P), ("play_style", play::PAD_TOP as f32), ("slot_a", prog::DEEP_SWAY as f32), ("voicing", 5.0), ("complexity", 0.6)],
    ),
    // Acid
    p(
        "Acid Line Writer",
        &["Start here", "acid", "bass"],
        true,
        &[
            ("gen", B),
            ("bass_style", bass::ACID as f32),
            ("slides", 1.0),
            ("kick_mode", 1.0),
            ("complexity", 0.6),
            ("slot_a", prog::ONE_CHORD as f32),
            ("range", 0.3),
        ],
    ),
    p(
        "Acid Stab Answer",
        &["acid", "chords"],
        false,
        &[("gen", P), ("play_style", play::ACID_STAB as f32), ("slot_a", prog::ONE_CHORD as f32)],
    ),
    // Afro, Latin and amapiano
    p(
        "Log Walk 113",
        &["Start here", "amapiano", "bass"],
        true,
        &[
            ("gen", B),
            ("bass_style", bass::LOG_WALK as f32),
            ("scale", 0.0),
            ("slot_a", prog::AMAPIANO_MAJOR as f32),
            ("groove_on", 1.0),
            ("template", 7.0),
            ("range", 0.25),
        ],
    ),
    p(
        "Samba House Keys",
        &["latin", "chords"],
        false,
        &[
            ("gen", P),
            ("play_style", play::MONTUNO as f32),
            ("slot_a", prog::MONTUNO as f32),
            ("scale", 7.0),
            ("groove_on", 1.0),
            ("template", 5.0),
        ],
    ),
    p(
        "Afro Anticipated Bass",
        &["afro house", "bass"],
        false,
        &[("gen", B), ("bass_style", bass::ANTICIPATED as f32), ("slot_a", prog::AFRO as f32), ("range", 0.25)],
    ),
    // Learn
    p("Just in Key", &["Start here", "learn"], true, &[("scale_on", 1.0), ("chords_on", 0.0)]),
    p("One Finger Chords", &["Start here", "learn"], true, &[("chords_on", 1.0), ("layout", 0.0), ("teach", 1.0)]),
    // Chain examples
    p("Strummed Keys", &["chords"], false, &[("chords_on", 1.0), ("strum_on", 1.0), ("strum_ms", 40.0), ("strum_ramp", 0.3)]),
    p(
        "Echo Pluck Arp",
        &["arp"],
        false,
        &[
            ("chords_on", 1.0),
            ("arp_on", 1.0),
            ("arp_rate", 4.0),
            ("reshape_on", 1.0),
            ("echo", 3.0),
            ("echo_time", 2.0),
            ("echo_pitch", 2.0),
        ],
    ),
];
