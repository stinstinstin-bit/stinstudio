//! Factory presets: the design's "Start here" set, named by job, tuned for house, tech house,
//! UKG, bass house and bassline mixing (kick-sidechain ducking and vocals first), plus a few
//! more. Values are overrides on the table's defaults (by row id).
//!
//! Key-triggered presets ("Bass Breathes on the Kick") need the kick routed to Grip's
//! sidechain; the Beat-triggered duck works with no kick at all.

use crate::dsp::suite::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here: true, values }
}

const fn more(name: &'static str, tags: &'static [&'static str], values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here: false, values }
}

// model indices: Glass 0, Even 1, Velvet 2, Spark 3, Glow 4, Rail 5, Valve 6, Opal 7, Lead 8,
// Sheer 9, Weld 10, Snap 11, Breathe 12, Tri 13
pub const PRESETS: &[SuitePreset] = &[
    // ---------------------------------------------------------------- any style
    p(
        "Gentle Glue",
        &["Start here", "any", "bus"],
        &[("model", 2.0), ("ratio", 2.0), ("thr", -14.0), ("att", 30.0), ("rel", 200.0), ("auto_gain", 1.0)],
    ),
    p(
        "Even It Out",
        &["Start here", "any"],
        &[("model", 1.0), ("ratio", 4.0), ("thr", -20.0), ("att", 8.0), ("rel", 120.0), ("auto_gain", 1.0)],
    ),
    p(
        "Drum Bus Glue",
        &["Start here", "any", "drums", "bus"],
        &[("model", 10.0), ("ratio", 4.0), ("thr", -16.0), ("att", 10.0), ("rel_beat", 2.0), ("auto_gain", 1.0), ("mix", 80.0)],
    ),
    p(
        "Gate the Bleed",
        &["Start here", "any", "drums"],
        &[("mode", 2.0), ("g.char", 3.0), ("g.thr", -36.0), ("g.range", 30.0), ("g.att", 0.2), ("g.hold", 40.0), ("g.rel", 90.0)],
    ),
    // ---------------------------------------------------------------- rolling tech house
    p(
        "Bass Breathes on the Kick",
        &["Start here", "tech house", "house", "sidechain"],
        &[("model", 12.0), ("trig", 1.0), ("thr", -30.0), ("ratio", 8.0), ("att", 0.5), ("rel", 140.0), ("range", 18.0), ("knee", 3.0)],
    ),
    p(
        "Beat-Locked Bass Duck",
        &["Start here", "tech house", "house", "sidechain"],
        &[
            ("model", 0.0),
            ("trig", 3.0),
            ("beat_div", 2.0),
            ("beat_curve", 2.0),
            ("thr", -24.0),
            ("ratio", 10.0),
            ("att", 0.2),
            ("rel", 20.0),
            ("range", 14.0),
            ("knee", 0.0),
        ],
    ),
    p(
        "Ghost-Note Lift",
        &["Start here", "tech house", "percussion"],
        &[("mode", 1.0), ("u.thr", -32.0), ("u.lift", 6.0), ("u.ghost", 1.0), ("trig", 1.0), ("u.att", 2.0), ("u.rel", 120.0)],
    ),
    p(
        "Snappy Kick",
        &["Start here", "tech house", "house", "drums"],
        &[("mode", 4.0), ("t.attack", 45.0), ("t.sustain", -10.0), ("t.speed", 70.0), ("t.focus", 1.0)],
    ),
    // ---------------------------------------------------------------- bass house
    p(
        "Squash the Stab",
        &["Start here", "bass house"],
        &[("model", 3.0), ("spark_all", 1.0), ("thr", -24.0), ("att", 0.2), ("rel", 80.0), ("mix", 50.0), ("auto_gain", 1.0)],
    ),
    p(
        "Tight Low End",
        &["Start here", "bass house", "bass"],
        &[
            ("bands", 1.0),
            ("xo1", 120.0),
            ("b1.mode", 1.0),
            ("model", 5.0),
            ("ratio", 4.0),
            ("thr", -20.0),
            ("b2.mode", 5.0),
            ("att", 10.0),
            ("rel", 100.0),
        ],
    ),
    // ---------------------------------------------------------------- UKG and speed garage
    p(
        "Shuffle Hats Forward",
        &["Start here", "ukg", "speed garage", "percussion"],
        &[("mode", 4.0), ("t.attack", 40.0), ("t.sustain", -35.0), ("t.speed", 85.0), ("t.focus", 3.0)],
    ),
    p(
        "Vocal Chop Even",
        &["Start here", "ukg", "vocals"],
        &[("model", 8.0), ("ratio", 3.0), ("thr", -22.0), ("att", 4.0), ("rel", 90.0), ("auto_gain", 1.0)],
    ),
    // ---------------------------------------------------------------- bassline and dubstep
    p(
        "Growl Bus Control",
        &["Start here", "bassline", "dubstep", "bass"],
        &[("bands", 2.0), ("xo1", 150.0), ("xo2", 1500.0), ("model", 0.0), ("ratio", 3.0), ("thr", -22.0), ("att", 3.0), ("rel", 80.0)],
    ),
    p(
        "Snare Crack",
        &["Start here", "bassline", "dubstep", "drums"],
        &[("model", 11.0), ("ratio", 6.0), ("thr", -22.0), ("att", 5.0), ("rel", 70.0), ("auto_gain", 1.0)],
    ),
    // ---------------------------------------------------------------- melodic
    p("Pad Swell", &["Start here", "melodic"], &[("mode", 1.0), ("u.thr", -30.0), ("u.lift", 8.0), ("u.att", 40.0), ("u.rel", 900.0)]),
    p(
        "Wide Mix Bus Glue",
        &["Start here", "melodic", "bus"],
        &[("model", 6.0), ("ratio", 1.5), ("thr", -12.0), ("att", 30.0), ("rel", 300.0), ("auto_gain", 1.0)],
    ),
    // ---------------------------------------------------------------- vocals
    p(
        "Lead Vocal Smooth",
        &["Start here", "vocals"],
        &[("model", 4.0), ("ratio", 3.0), ("thr", -24.0), ("att", 10.0), ("rel", 250.0), ("auto_gain", 1.0)],
    ),
    p(
        "Vocal Bite",
        &["Start here", "vocals"],
        &[("model", 3.0), ("ratio", 4.0), ("thr", -20.0), ("att", 0.4), ("rel", 120.0), ("auto_gain", 1.0)],
    ),
    p(
        "S Tamer",
        &["Start here", "vocals"],
        &[("mode", 3.0), ("ds.detect", 0.0), ("ds.band", 1.0), ("ds.thr", -32.0), ("ds.range", 8.0), ("ds.freq", 6500.0)],
    ),
    // ---------------------------------------------------------------- more
    more(
        "Master Touch",
        &["mastering"],
        &[("model", 9.0), ("ratio", 1.5), ("thr", -10.0), ("look", 10.0), ("att", 30.0), ("rel", 400.0), ("auto_gain", 1.0)],
    ),
    more("Three-Band Glue", &["bus"], &[("model", 13.0), ("ratio", 2.0), ("thr", -18.0), ("auto_gain", 1.0)]),
    more("Vocal Gate", &["vocals"], &[("mode", 2.0), ("g.char", 4.0), ("g.thr", -48.0), ("g.ratio", 1.5)]),
    more(
        "Kick Ducks Reverb",
        &["sidechain", "house"],
        &[("mode", 2.0), ("g.char", 6.0), ("trig", 1.0), ("g.thr", -30.0), ("g.range", 12.0), ("g.att", 1.0), ("g.rel", 200.0)],
    ),
];
