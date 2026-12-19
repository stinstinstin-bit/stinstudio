//! Gyre's factory presets: the design's "Start here" set by style (never an artist's patch),
//! as overrides on the table's defaults.

use super::super::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here: true, values }
}

pub const PRESETS: &[SuitePreset] = &[
    // Rolling tech house
    p(
        "Hat Jet",
        &["Rolling tech house", "flange"],
        &[
            ("mode", 1.0),
            ("flange.style", 0.0),
            ("lfo.sync", 1.0),
            ("lfo.div", 10.0),
            ("flange.depth", 80.0),
            ("flange.fb", 60.0),
            ("flange.center", 1.5),
            ("band", 3.0),
            ("band.hi", 4000.0),
            ("mix", 50.0),
        ],
    ),
    p(
        "Wide Tops Mono Lows",
        &["Rolling tech house", "width"],
        &[("mode", 6.0), ("width.width", 150.0), ("width.spread", 35.0), ("width.bass", 140.0), ("mix", 100.0)],
    ),
    p(
        "Shaker Autopan 1/8",
        &["Rolling tech house", "tremolo"],
        &[("mode", 4.0), ("trem.type", 1.0), ("lfo.sync", 1.0), ("lfo.div", 5.0), ("trem.depth", 70.0), ("mix", 100.0)],
    ),
    // Bass house
    p(
        "Metal Talk",
        &["Bass house", "shift"],
        &[
            ("mode", 5.0),
            ("shift.type", 1.0),
            ("shift.key", 1.0),
            ("song_key", 6.0),
            ("shift.octave", 0.0),
            ("shift.carrier", 0.0),
            ("mix", 60.0),
        ],
    ),
    p(
        "Reese Top Chorus",
        &["Bass house", "chorus"],
        &[
            ("mode", 0.0),
            ("chorus.style", 5.0),
            ("chorus.voices", 4.0),
            ("chorus.depth", 55.0),
            ("chorus.rate", 0.4),
            ("band", 3.0),
            ("band.hi", 1200.0),
            ("mix", 60.0),
        ],
    ),
    p(
        "Phased Stab",
        &["Bass house", "phase"],
        &[
            ("mode", 2.0),
            ("phase.stages", 3.0),
            ("lfo.sync", 1.0),
            ("lfo.div", 11.0),
            ("phase.fb", 55.0),
            ("phase.center", 1200.0),
            ("mix", 50.0),
        ],
    ),
    // UKG and speed garage
    p(
        "Organ Phase 2-Step",
        &["UKG and speed garage", "phase"],
        &[
            ("mode", 2.0),
            ("phase.move", 1.0),
            ("lfo.sync", 1.0),
            ("lfo.div", 5.0),
            ("phase.stages", 5.0),
            ("phase.fb", 40.0),
            ("mix", 50.0),
        ],
    ),
    p(
        "Vocal Double",
        &["UKG and speed garage", "chorus"],
        &[
            ("mode", 0.0),
            ("chorus.style", 3.0),
            ("chorus.detune", 8.0),
            ("chorus.delay", 28.0),
            ("chorus.char", 1.0),
            ("chorus.focus_lo", 150.0),
            ("mix", 45.0),
        ],
    ),
    p(
        "Garage Pad Ensemble",
        &["UKG and speed garage", "chorus"],
        &[
            ("mode", 0.0),
            ("chorus.style", 1.0),
            ("chorus.depth", 50.0),
            ("chorus.rate", 0.5),
            ("chorus.width", 140.0),
            ("safe_bass", 1.0),
            ("mix", 55.0),
        ],
    ),
    // Bassline
    p(
        "Rotary Organ Fast",
        &["Bassline", "rotary"],
        &[("mode", 3.0), ("rot.speed", 1.0), ("rot.drive", 35.0), ("rot.cab", 1.0), ("mix", 100.0)],
    ),
    p(
        "Wobble Trem 1/4",
        &["Bassline", "tremolo"],
        &[
            ("mode", 4.0),
            ("trem.type", 0.0),
            ("lfo.sync", 1.0),
            ("lfo.div", 8.0),
            ("trem.depth", 85.0),
            ("trem.shape", 40.0),
            ("mix", 100.0),
        ],
    ),
    // Dubstep
    p(
        "Barberpole Rise",
        &["Dubstep", "flange"],
        &[
            ("mode", 1.0),
            ("flange.style", 2.0),
            ("lfo.sync", 1.0),
            ("lfo.div", 11.0),
            ("flange.fb", 70.0),
            ("flange.depth", 80.0),
            ("mix", 50.0),
        ],
    ),
    p(
        "Shifted Screech",
        &["Dubstep", "shift"],
        &[("mode", 5.0), ("shift.type", 0.0), ("shift.amount", 420.0), ("shift.dir", 0.0), ("mix", 70.0)],
    ),
    p(
        "Ring Growl",
        &["Dubstep", "shift"],
        &[
            ("mode", 5.0),
            ("shift.type", 1.0),
            ("shift.key", 2.0),
            ("shift.octave", -1.0),
            ("shift.carrier", 1.0),
            ("shift.tone", 6000.0),
            ("mix", 80.0),
        ],
    ),
    // Melodic house
    p(
        "Big Pad Ensemble",
        &["Melodic house", "chorus"],
        &[
            ("mode", 0.0),
            ("chorus.style", 5.0),
            ("chorus.voices", 6.0),
            ("chorus.depth", 45.0),
            ("chorus.rate", 0.3),
            ("chorus.delay", 16.0),
            ("chorus.spread", 100.0),
            ("safe_bass", 1.0),
            ("mix", 55.0),
        ],
    ),
    p(
        "Dimension 2 Keys",
        &["Melodic house", "chorus", "mono-safe"],
        &[("mode", 0.0), ("chorus.style", 4.0), ("chorus.dim1", 0.0), ("chorus.dim2", 1.0), ("mix", 100.0)],
    ),
    p(
        "Slow Phase Bed",
        &["Melodic house", "phase"],
        &[
            ("mode", 2.0),
            ("phase.stages", 7.0),
            ("phase.rate", 0.08),
            ("phase.depth", 80.0),
            ("phase.fb", 30.0),
            ("phase.spacing", 40.0),
            ("mix", 45.0),
        ],
    ),
    p(
        "Shifting Echo Air",
        &["Melodic house", "shift"],
        &[
            ("mode", 5.0),
            ("shift.type", 2.0),
            ("shift.amount", 7.0),
            ("shift.dir", 2.0),
            ("shift.fb", 70.0),
            ("shift.sync", 1.0),
            ("shift.div", 6.0),
            ("shift.lowcut", 300.0),
            ("shift.highcut", 9000.0),
            ("mix", 30.0),
        ],
    ),
    // Utility
    p("Make Mono", &["Utility", "width"], &[("mode", 6.0), ("width.width", 0.0), ("mix", 100.0)]),
    p("Bass Mono 120 Hz", &["Utility", "width", "mono-safe"], &[("mode", 6.0), ("width.bass", 120.0), ("mix", 100.0)]),
    p("Safe Spread 50 %", &["Utility", "width", "mono-safe"], &[("mode", 6.0), ("width.spread", 50.0), ("mix", 100.0)]),
    p(
        "Classic Chorus",
        &["Utility", "chorus"],
        &[("mode", 0.0), ("chorus.style", 0.0), ("chorus.depth", 40.0), ("chorus.rate", 0.6), ("mix", 50.0)],
    ),
    p(
        "Classic Phaser",
        &["Utility", "phase"],
        &[("mode", 2.0), ("phase.stages", 1.0), ("phase.rate", 0.4), ("phase.fb", 20.0), ("mix", 50.0)],
    ),
    p(
        "Haas Safe",
        &["Utility", "width", "mono-safe"],
        &[("mode", 6.0), ("width.haas", 1.0), ("width.haas_ms", 12.0), ("width.haas_mix", 60.0), ("mix", 100.0)],
    ),
];
