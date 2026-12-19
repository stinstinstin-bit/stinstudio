//! Expanse's factory presets, in the doc's folders (§8). Each is a set of overrides on the
//! table's defaults ([`kit::preset_values`]). Every mode has a "Start here" preset.
//!
//! Convolve's presets come last (appended, so saved preset numbers keep pointing where they
//! did): its Start here, the doc's **Concrete Stairwell**, and IR picks for house work.
//! **Pre-Verb Swell** is the doc's rendered swell; until Reverse Render exists it plays Live
//! (the same sound, with the look-ahead reported as latency).

use super::super::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], start_here: bool, values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here, values }
}

pub const PRESETS: &[SuitePreset] = &[
    // --- Rolling tech house
    p(
        "Clap Room Tight",
        &["tech house", "drums"],
        false,
        &[
            ("mode", 1.0),
            ("room.algo", 0.0),
            ("room.size", 25.0),
            ("room.decay", 0.45),
            ("room.character", 30.0),
            ("room.tone", 10.0),
            ("predelay", 8.0),
            ("in_lo", 250.0),
            ("mix", 22.0),
        ],
    ),
    p(
        "Rolling Haze",
        &["tech house", "pads"],
        false,
        &[
            ("space.shape", 12.0),
            ("space.sync", 8.0),
            ("space.fb", 50.0),
            ("space.density", 75.0),
            ("space.motion", 35.0),
            ("duck", 9.0),
            ("in_lo", 200.0),
            ("wet_hi", 9000.0),
            ("mix", 25.0),
        ],
    ),
    p(
        "Warehouse Dub Stab",
        &["tech house", "stabs"],
        false,
        &[
            ("mode", 2.0),
            ("echo.voice", 9.0),
            ("echo.layout", 4.0),
            ("echo.sync", 8.0),
            ("echo.fb", 62.0),
            ("echo.tone", -25.0),
            ("echo.wobble", 25.0),
            ("duck", 8.0),
            ("mix", 28.0),
        ],
    ),
    p(
        "Groove Plate Short",
        &["tech house", "drums"],
        false,
        &[("mode", 1.0), ("room.algo", 2.0), ("room.decay", 0.9), ("room.size", 40.0), ("predelay", 12.0), ("in_lo", 300.0), ("mix", 18.0)],
    ),
    // --- Bass house
    p(
        "Stab Throw 1/8",
        &["bass house", "throw"],
        false,
        &[
            ("mode", 2.0),
            ("echo.voice", 3.0),
            ("echo.sync", 7.0),
            ("echo.fb", 45.0),
            ("echo.layout", 2.0),
            ("throw_mode", 1.0),
            ("in_lo", 220.0),
            ("mix", 35.0),
        ],
    ),
    p(
        "Drop Boom Abyss",
        &["bass house", "fx"],
        false,
        &[
            ("space.shape", 8.0),
            ("space.time", 900.0),
            ("space.fb", 80.0),
            ("space.density", 90.0),
            ("space.damp", 60.0),
            ("mono", 1.0),
            ("at_drop", 1.0),
            ("drop_dry", 1.0),
            ("mix", 40.0),
        ],
    ),
    p(
        "Growl Room",
        &["bass house", "bass"],
        false,
        &[
            ("mode", 1.0),
            ("room.algo", 3.0),
            ("room.decay", 0.7),
            ("room.size", 30.0),
            ("in_lo", 400.0),
            ("mono", 1.0),
            ("mono_hz", 200.0),
            ("mix", 15.0),
        ],
    ),
    // --- UKG
    p(
        "Garage Skip",
        &["ukg", "groove"],
        false,
        &[
            ("mode", 2.0),
            ("echo.voice", 0.0),
            ("echo.sync", 7.0),
            ("echo.swing", 33.0),
            ("echo.fb", 35.0),
            ("echo.accent", 25.0),
            ("echo.layout", 2.0),
            ("mix", 25.0),
        ],
    ),
    p(
        "Vocal Chop Plate",
        &["ukg", "vocals"],
        false,
        &[
            ("mode", 1.0),
            ("room.algo", 2.0),
            ("room.decay", 1.4),
            ("predelay", 30.0),
            ("room.tone", 20.0),
            ("in_lo", 250.0),
            ("duck", 6.0),
            ("mix", 24.0),
        ],
    ),
    p(
        "Organ Spring Splash",
        &["ukg", "keys"],
        false,
        &[("mode", 1.0), ("room.algo", 4.0), ("room.decay", 2.2), ("room.spring", 60.0), ("room.character", 60.0), ("mix", 30.0)],
    ),
    // --- Bassline
    p(
        "Bass Space Safe",
        &["bassline", "bass"],
        false,
        &[("space.shape", 3.0), ("space.fb", 45.0), ("in_lo", 350.0), ("mono", 1.0), ("mono_hz", 250.0), ("duck", 10.0), ("mix", 18.0)],
    ),
    p(
        "Wobble Echo Tape",
        &["bassline", "fx"],
        false,
        &[
            ("mode", 2.0),
            ("echo.voice", 1.0),
            ("echo.sync", 10.0),
            ("echo.fb", 55.0),
            ("echo.wobble", 60.0),
            ("echo.age", 40.0),
            ("mix", 30.0),
        ],
    ),
    // --- Dubstep
    p(
        "Snare Gated 80s",
        &["dubstep", "drums"],
        false,
        &[("mode", 1.0), ("room.algo", 7.0), ("room.era", 2.0), ("room.gate_hold", 280.0), ("room.size", 70.0), ("mix", 35.0)],
    ),
    p(
        "Riddim Reverse Swell",
        &["dubstep", "fx"],
        false,
        &[
            ("mode", 3.0),
            ("rev.style", 0.0),
            ("rev.length", 3.0),
            ("rev.space", 60.0),
            ("rev.curve", 65.0),
            ("rev.gap", 20.0),
            ("mix", 45.0),
        ],
    ),
    p(
        "Halo Rise",
        &["dubstep", "pads"],
        false,
        &[("space.shape", 14.0), ("space.time", 600.0), ("space.fb", 75.0), ("space.shim", 45.0), ("space.motion", 40.0), ("mix", 35.0)],
    ),
    // --- Melodic house
    p(
        "Ten-Second Sky",
        &["melodic house", "pads"],
        false,
        &[
            ("space.shape", 13.0),
            ("space.time", 1500.0),
            ("space.fb", 88.0),
            ("space.density", 85.0),
            ("space.pump", 60.0),
            ("space.pump_rate", 1.0),
            ("mix", 35.0),
        ],
    ),
    p(
        "Phrase Throw",
        &["melodic house", "throw"],
        false,
        &[("mode", 2.0), ("echo.voice", 8.0), ("echo.sync", 8.0), ("echo.fb", 50.0), ("echo.diff", 40.0), ("duck", 8.0), ("mix", 30.0)],
    ),
    p(
        "Swell Bed",
        &["melodic house", "pads"],
        false,
        &[("space.shape", 5.0), ("space.fb", 70.0), ("space.density", 80.0), ("space.motion", 45.0), ("mix", 40.0)],
    ),
    p(
        "Frozen Chord",
        &["melodic house", "fx"],
        false,
        &[("space.shape", 4.0), ("space.fb", 70.0), ("freeze", 1.0), ("freeze_fade", 400.0), ("mix", 50.0)],
    ),
    p(
        "Key-Tuned Mist",
        &["melodic house", "pads"],
        false,
        &[("space.shape", 12.0), ("space.fb", 72.0), ("space.key", 70.0), ("song_key", 10.0), ("song_scale", 1.0), ("mix", 35.0)],
    ),
    // --- Acid, Afro and vocal ear candy
    p(
        "Acid Echo Dotted",
        &["acid", "synths"],
        false,
        &[("mode", 2.0), ("echo.voice", 0.0), ("echo.layout", 2.0), ("echo.sync", 8.0), ("echo.fb", 40.0), ("duck", 9.0), ("mix", 30.0)],
    ),
    p(
        "Adlib Throw",
        &["vocals", "throw"],
        false,
        &[
            ("mode", 2.0),
            ("echo.voice", 10.0),
            ("echo.sync", 10.0),
            ("echo.fb", 35.0),
            ("echo.diff", 30.0),
            ("duck", 10.0),
            ("duck_src", 0.0),
            ("in_lo", 300.0),
            ("mix", 30.0),
        ],
    ),
    p(
        "Pre-Verb Swell",
        &["vocals", "fx"],
        false,
        &[
            ("mode", 3.0),
            ("rev.style", 0.0),
            ("rev.length", 2.0),
            ("rev.space", 50.0),
            ("rev.curve", 55.0),
            ("rev.gap", 0.0),
            ("mix", 50.0),
        ],
    ),
    p(
        "Percussion Air",
        &["afro", "drums"],
        false,
        &[("mode", 1.0), ("room.algo", 5.0), ("room.decay", 0.6), ("room.size", 35.0), ("room.tone", 25.0), ("mix", 20.0)],
    ),
    // --- Utility (and every mode's start)
    p("Space Start", &["Start here", "utility"], true, &[("space.shape", 12.0), ("mix", 30.0)]),
    p(
        "Vocal Plate Classic",
        &["Start here", "utility", "vocals"],
        true,
        &[("mode", 1.0), ("room.algo", 2.0), ("room.decay", 1.8), ("predelay", 25.0), ("in_lo", 200.0), ("mix", 20.0)],
    ),
    p(
        "Small Room",
        &["utility", "drums"],
        false,
        &[("mode", 1.0), ("room.algo", 0.0), ("room.size", 20.0), ("room.decay", 0.5), ("mix", 18.0)],
    ),
    p(
        "Big Hall",
        &["utility"],
        false,
        &[("mode", 1.0), ("room.algo", 1.0), ("room.size", 80.0), ("room.decay", 3.5), ("predelay", 20.0), ("mix", 25.0)],
    ),
    p(
        "Endless Wash",
        &["utility", "pads"],
        false,
        &[("space.shape", 4.0), ("space.fb", 100.0), ("space.density", 90.0), ("space.motion", 50.0), ("mix", 40.0)],
    ),
    p(
        "Tape Cloud",
        &["utility"],
        false,
        &[("mode", 2.0), ("echo.voice", 11.0), ("echo.sync", 10.0), ("echo.fb", 60.0), ("echo.wobble", 40.0), ("mix", 30.0)],
    ),
    p(
        "Echo Start",
        &["Start here", "utility"],
        true,
        &[("mode", 2.0), ("echo.voice", 0.0), ("echo.sync", 8.0), ("echo.fb", 40.0), ("mix", 25.0)],
    ),
    p("Reverse Start", &["Start here", "utility"], true, &[("mode", 3.0), ("rev.style", 1.0), ("rev.length", 2.0), ("mix", 40.0)]),
    p(
        "Dub Multi-tap",
        &["utility", "dub"],
        false,
        &[("mode", 2.0), ("echo.layout", 3.0), ("echo.voice", 2.0), ("echo.fb", 30.0), ("mix", 30.0)],
    ),
    // --- Convolve (our own impulse responses, built from code)
    p("Convolve Start", &["Start here", "utility"], true, &[("mode", 4.0), ("conv.ir", 2.0), ("predelay", 5.0), ("mix", 25.0)]),
    p("Concrete Stairwell", &["utility"], false, &[("mode", 4.0), ("conv.ir", 3.0), ("predelay", 10.0), ("in_lo", 150.0), ("mix", 22.0)]),
    p(
        "Clap Room IR",
        &["tech house", "drums"],
        false,
        &[("mode", 4.0), ("conv.ir", 0.0), ("conv.decay", 85.0), ("conv.tone", 10.0), ("in_lo", 250.0), ("predelay", 6.0), ("mix", 22.0)],
    ),
    p(
        "Drum Bus Glue",
        &["tech house", "drums"],
        false,
        &[("mode", 4.0), ("conv.ir", 1.0), ("conv.size", 85.0), ("in_lo", 180.0), ("wet_hi", 12_000.0), ("mix", 14.0)],
    ),
    p(
        "Lush Vocal Plate",
        &["vocals", "utility"],
        false,
        &[("mode", 4.0), ("conv.ir", 5.0), ("predelay", 35.0), ("in_lo", 250.0), ("wet_hi", 13_000.0), ("duck", 6.0), ("mix", 20.0)],
    ),
    p("Organ Spring IR", &["ukg", "keys"], false, &[("mode", 4.0), ("conv.ir", 11.0), ("in_lo", 200.0), ("mix", 24.0)]),
    p(
        "Chamber Keys",
        &["melodic house", "keys"],
        false,
        &[("mode", 4.0), ("conv.ir", 13.0), ("predelay", 15.0), ("conv.width", 130.0), ("mix", 22.0)],
    ),
    p(
        "Digital Snare 80s",
        &["dubstep", "drums"],
        false,
        &[("mode", 4.0), ("conv.ir", 14.0), ("conv.decay", 60.0), ("in_lo", 200.0), ("mix", 25.0)],
    ),
    p(
        "Reverse Hall Swell",
        &["melodic house", "vocals"],
        false,
        &[("mode", 4.0), ("conv.ir", 9.0), ("conv.reverse", 1.0), ("conv.size", 80.0), ("in_lo", 200.0), ("mix", 35.0)],
    ),
    p(
        "Warehouse Wide",
        &["tech house", "pads"],
        false,
        &[("mode", 4.0), ("conv.ir", 4.0), ("conv.width", 150.0), ("in_lo", 200.0), ("duck", 9.0), ("mix", 20.0)],
    ),
    p("Lo-fi Box Vox", &["vocals", "fx"], false, &[("mode", 4.0), ("conv.ir", 15.0), ("in_lo", 300.0), ("mix", 30.0)]),
];
