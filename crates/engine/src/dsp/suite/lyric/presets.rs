//! Lyric's factory presets: the doc's "Start here" set by use (none claims an artist's setting),
//! plus Start here vocals for house, UK garage and Afro house.

use crate::dsp::suite::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here: true, values }
}

pub const PRESETS: &[SuitePreset] = &[
    // ---- Tune
    p("Natural Pop Polish", &["Start here", "tune", "natural"], &[("tune.speed", 40.0), ("tune.humanize", 40.0), ("tune.flex", 20.0)]),
    p("Tight House Topline", &["Start here", "tune", "house"], &[("tune.speed", 20.0), ("tune.flex", 30.0)]),
    p(
        "Hard Tune Effect",
        &["Start here", "tune", "effect"],
        &[("tune.speed", 0.0), ("tune.flavour", 1.0), ("tune.flex", 0.0), ("tune.vibrato", -100.0)],
    ),
    p("Garage Chop Snap", &["Start here", "tune", "ukg"], &[("tune.speed", 5.0), ("tune.chord", 100.0), ("tune.flex", 10.0)]),
    // ---- Voice
    p("Pitched-Down Garage Hook", &["Start here", "voice", "ukg"], &[("mode", 2.0), ("voice.pitch", -5.0), ("voice.formant", -2.0)]),
    p("Chipmunk Up", &["Start here", "voice"], &[("mode", 2.0), ("voice.pitch", 7.0), ("voice.link", 1.0)]),
    p("Robot Monotone", &["Start here", "voice", "effect"], &[("mode", 2.0), ("voice.style", 2.0)]),
    p(
        "Octave Stack",
        &["Start here", "voice", "harmony"],
        &[
            ("mode", 2.0),
            ("voice.harmony", 70.0),
            ("h1.type", 1.0),
            ("h1.interval", -12.0),
            ("h1.level", -6.0),
            ("h2.type", 1.0),
            ("h2.interval", 12.0),
            ("h2.level", -9.0),
            ("h2.formant", -2.0),
        ],
    ),
    p(
        "House Vocal Fifths",
        &["Start here", "voice", "harmony", "house"],
        &[("mode", 2.0), ("voice.harmony", 60.0), ("h1.interval", 4.0), ("h1.pan", -30.0), ("h2.on", 0.0), ("voice.loose", 20.0)],
    ),
    p(
        "Chord Choir",
        &["Start here", "voice", "harmony"],
        &[
            ("mode", 2.0),
            ("voice.harmony", 70.0),
            ("h1.type", 2.0),
            ("h1.interval", 1.0),
            ("h2.type", 2.0),
            ("h2.interval", 2.0),
            ("h3.on", 1.0),
            ("h3.type", 2.0),
            ("h3.interval", -1.0),
            ("h4.on", 1.0),
            ("h4.type", 2.0),
            ("h4.interval", -2.0),
            ("voice.loose", 25.0),
            ("harm.attack", 40.0),
        ],
    ),
    // ---- Level
    p("Lead Vocal Even", &["Start here", "level"], &[("mode", 3.0), ("level.auto", 1.0)]),
    p("Rap Rider", &["Start here", "level", "rap"], &[("mode", 3.0), ("level.speed", 1.0), ("level.amount", 85.0)]),
    p("Ride With the Beat", &["Start here", "level", "house"], &[("mode", 3.0), ("level.music", 60.0)]),
    // ---- Clean
    p("Bedroom Hiss Out", &["Start here", "clean"], &[("mode", 4.0), ("clean.amount", 15.0), ("clean.hiss", 80.0)]),
    p("Fan and Hum Out", &["Start here", "clean"], &[("mode", 4.0), ("clean.amount", 18.0), ("clean.hiss", 60.0), ("clean.hum", 100.0)]),
    p("Breaths Down 6 dB", &["Start here", "clean"], &[("mode", 4.0), ("clean.amount", 6.0), ("clean.breaths", 6.0)]),
    // ---- Talk
    p("Classic Robot Vocoder", &["Start here", "talk"], &[("mode", 5.0), ("talk.engine", 0.0), ("talk.bands", 1.0), ("talk.carrier", 0.0)]),
    p("Talkbox Funk", &["Start here", "talk", "funk"], &[("mode", 5.0), ("talk.engine", 1.0), ("talk.carrier", 5.0), ("talk.cons", 60.0)]),
    p("Choir Pad Voice", &["Start here", "talk"], &[("mode", 5.0), ("talk.engine", 3.0), ("talk.release", 150.0), ("talk.width", 80.0)]),
    p("Speech Synth Bits", &["Start here", "talk", "effect"], &[("mode", 5.0), ("talk.engine", 2.0), ("talk.step", 1.0)]),
    // ---- genre starts: tuning plus a throw
    p(
        "House Vocal Start",
        &["Start here", "house", "tune"],
        &[
            ("tune.speed", 25.0),
            ("tune.flex", 30.0),
            ("tune.humanize", 25.0),
            ("throw.send", 15.0),
            ("throw.style", 0.0),
            ("throw.duck", 12.0),
        ],
    ),
    p(
        "UKG Vocal Start",
        &["Start here", "ukg", "tune"],
        &[("tune.speed", 8.0), ("tune.chord", 60.0), ("tune.flex", 15.0), ("throw.send", 20.0), ("throw.style", 1.0), ("throw.duck", 15.0)],
    ),
    p(
        "Afro House Vocal Start",
        &["Start here", "afro house", "tune"],
        &[
            ("tune.speed", 45.0),
            ("tune.humanize", 40.0),
            ("tune.flex", 35.0),
            ("throw.send", 18.0),
            ("throw.style", 4.0),
            ("throw.fb", 50.0),
        ],
    ),
];
