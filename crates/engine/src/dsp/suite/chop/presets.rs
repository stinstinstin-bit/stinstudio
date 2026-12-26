//! Chop's factory presets: the design's "Start here" set by style (original settings, none
//! claims an artist's patch) and an Init for each built mode. Multi's presets play a factory
//! instrument ([`KIT_PRESETS`], [`super::kits`]): Felt Keys, Choir Ahh, and Dusty Keys (Felt Keys
//! through Era); the app loads the instrument's zone map with the preset's values. Pre-verb (Tech
//! Shout Drops) is Expanse's render, so the preset leaves it to the host. New presets go at the
//! end: a saved channel names its preset by index.

use crate::dsp::suite::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], start_here: bool, values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here, values }
}

pub static PRESETS: &[SuitePreset] = &[
    p("Vocal Chop", &["Start here", "vocal", "slice"], true, &[("mode", 0.0), ("slice_by", 4.0), ("play", 0.0), ("snap", -20.0)]),
    p(
        "Two-Step Skip",
        &["Start here", "UKG", "2-step"],
        true,
        &[("mode", 0.0), ("slice_by", 4.0), ("pitch", 5.0), ("pitch_mode", 1.0), ("formant", -2.0), ("play", 0.0)],
    ),
    p(
        "Night Bus Down",
        &["Start here", "UKG"],
        true,
        &[("mode", 0.0), ("slice_by", 4.0), ("pitch", -5.0), ("formant", 3.0), ("filter", 1.0), ("cutoff", 2500.0), ("reso", 15.0)],
    ),
    p(
        "Chipmunk Bounce",
        &["Start here", "bassline", "speed garage"],
        true,
        &[("mode", 0.0), ("pitch", 12.0), ("snap", -60.0), ("play", 0.0)],
    ),
    p("Organ Stab Keys", &["Start here", "bassline", "classic"], true, &[("mode", 2.0), ("snap", -30.0), ("trigger", 0.0)]),
    p("Tech Shout", &["Start here", "tech house"], true, &[("mode", 0.0), ("pitch", -2.0), ("roll", 4.0), ("snap", -40.0)]),
    p(
        "Minimal Snips",
        &["Start here", "tech house", "minimal"],
        true,
        &[("mode", 0.0), ("slice_by", 2.0), ("even_n", 16.0), ("snap", -80.0), ("release", 15.0), ("play", 1.0)],
    ),
    p(
        "Found Voice",
        &["Start here", "melodic house"],
        true,
        &[("mode", 0.0), ("slice_by", 4.0), ("play", 3.0), ("key_fit", 1.0), ("glide", 60.0), ("snap", 30.0)],
    ),
    p("Pitched Hook", &["Start here", "melodic house", "classic"], true, &[("mode", 2.0), ("snap", 10.0)]),
    p(
        "Talkbox Low",
        &["Start here", "bass house", "dubstep"],
        true,
        &[("mode", 0.0), ("pitch", -12.0), ("pitch_mode", 1.0), ("formant", -4.0), ("play", 0.0)],
    ),
    p(
        "Glitch Splice",
        &["Start here", "bass house", "dubstep"],
        true,
        &[("mode", 0.0), ("slice_by", 1.0), ("beat_grid", 5.0), ("roll", 6.0), ("ramp", 60.0), ("vary", 60.0)],
    ),
    p("Dusty Keys", &["Start here", "multi", "lo-fi"], true, &[("mode", 1.0), ("era", 1.0), ("tone", -20.0), ("morph", 100.0)]),
    p("Break Follower", &["Start here", "loop", "breaks"], true, &[("mode", 3.0), ("stretch", 1.0), ("loop_start", 0.0), ("perform", 1.0)]),
    p("Chord Loop In Key", &["Start here", "loop", "melodic house"], true, &[("mode", 3.0), ("stretch", 2.0), ("key_follow", 1.0)]),
    p(
        "Garage Adlib Scatter",
        &["Start here", "vocal", "UKG"],
        true,
        &[("mode", 4.0), ("key_fit", 1.0), ("phrase_ends", 1.0), ("throw", 40.0), ("throw_on", 3.0), ("density", 40.0)],
    ),
    p(
        "Tech Shout Drops",
        &["Start here", "vocal", "tech house"],
        true,
        &[("mode", 4.0), ("density", 15.0), ("phrase_ends", 1.0), ("pitch", -2.0), ("throw", 30.0)],
    ),
    p(
        "Breath Pulse",
        &["Start here", "vocal", "rhythm"],
        true,
        &[("mode", 4.0), ("density", 70.0), ("allow_and4", 0.0), ("allow_ends", 0.0), ("snap", -40.0)],
    ),
    p(
        "Jersey Vocal Bounce",
        &["Start here", "vocal", "jersey club"],
        true,
        &[("mode", 4.0), ("density", 60.0), ("allow_pickup", 1.0), ("snap", -50.0)],
    ),
    p(
        "Afro Chant Bed",
        &["Start here", "vocal", "afro house"],
        true,
        &[("mode", 4.0), ("spread", 90.0), ("formant_range", 2.0), ("density", 50.0), ("key_fit", 1.0)],
    ),
    p(
        "Ear Candy Sprinkle",
        &["Start here", "vocal", "ear candy"],
        true,
        &[("mode", 4.0), ("density", 20.0), ("phrase_ends", 1.0), ("spread", 70.0), ("kind", 7.0)],
    ),
    p("Init Slice", &["init"], false, &[("mode", 0.0)]),
    p("Init Classic", &["init"], false, &[("mode", 2.0)]),
    p("Init Loop", &["init"], false, &[("mode", 3.0)]),
    p("Init Vocal", &["init"], false, &[("mode", 4.0)]),
    p("Felt Keys", &["Start here", "multi", "keys"], true, &[("mode", 1.0), ("morph", 100.0)]),
    p("Choir Ahh", &["Start here", "multi", "choir"], true, &[("mode", 1.0), ("rr_mode", 2.0), ("snap", 20.0)]),
];

/// The presets that play a factory instrument: (preset name, [`super::kits::Kit`] id).
pub static KIT_PRESETS: &[(&str, &str)] = &[("Felt Keys", "felt-keys"), ("Choir Ahh", "choir-ahh"), ("Dusty Keys", "felt-keys")];

/// The factory instrument preset `index` plays, if it plays one.
pub fn kit_of(index: usize) -> Option<&'static str> {
    let name = PRESETS.get(index)?.name;
    KIT_PRESETS.iter().find(|(p, _)| *p == name).map(|(_, k)| *k)
}
