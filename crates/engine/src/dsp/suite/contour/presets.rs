//! Contour's factory presets, by style (the design's "Start here" set, §8). Every preset is
//! overrides on the table's defaults; none is an artist's patch. Draw presets pick one of the
//! 12 factory patterns (`data.rs`) and turn on the lanes they use by their depth (Volume is on
//! by default, so a preset that should not duck sets `volume.depth` to 0). Time presets pick
//! Warp's factory slots (`data.rs`: 1 half-time bar, 8 tape stop, 10 reverse quarters, ...).

use crate::dsp::suite::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here: true, values }
}

// modes
const DRAW: f32 = 0.0;
const PUMP: f32 = 1.0;
const TIME: f32 = 2.0;
const FILTER: f32 = 3.0;
const GATE: f32 = 4.0;
// Length (pattern) rows
const L_QUARTER: f32 = 4.0;
const L_BAR: f32 = 8.0;
const L_2BARS: f32 = 9.0;
// lane length rows ("Pattern", "Free Hz", then the lengths)
const LL_3_16: f32 = 5.0;
// Time mode's length
const T_BAR: f32 = 2.0;

pub static PRESETS: &[SuitePreset] = &[
    // ---- Rolling tech house
    p(
        "Off-Beat Opener",
        &["Start here", "rolling tech house", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 0.0),
            ("length", L_QUARTER),
            ("volume.depth", 0.0),
            ("filter.depth", 80.0),
            ("filter.type", 1.0),
            ("filter.res", 30.0),
            ("filter.smooth", 10.0),
        ],
    ),
    p(
        "Low-End Breathe",
        &["Start here", "rolling tech house", "pump"],
        &[
            ("mode", PUMP),
            ("trigger", 2.0),
            ("det", 1.0),
            ("det.src", 0.0),
            ("pump.curve", 3.0),
            ("pump.low", 100.0),
            ("pump.high", 15.0),
            ("mix", 85.0),
        ],
    ),
    p(
        "Hat Roll Pan",
        &["Start here", "rolling tech house", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 1.0),
            ("length", L_BAR),
            ("volume.depth", 0.0),
            ("pan.depth", 70.0),
            ("pan.len", LL_3_16),
            ("pan.band", 3.0),
            ("pan.smooth", 8.0),
        ],
    ),
    p(
        "Rolling Filter 1 Bar",
        &["Start here", "rolling tech house", "filter"],
        &[
            ("mode", FILTER),
            ("flt.type", 2.0),
            ("flt.cutoff", 900.0),
            ("flt.res", 35.0),
            ("flt.move", 2.5),
            ("flt.rate", 5.0),
            ("flt.shape", 0.0),
        ],
    ),
    // ---- Bass house
    p(
        "Talk Filter",
        &["Start here", "bass house", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 2.0),
            ("length", L_BAR),
            ("volume.depth", 0.0),
            ("filter.depth", 90.0),
            ("filter.type", 6.0),
            ("filter.res", 55.0),
            ("drive.depth", 60.0),
            ("drive.max", 18.0),
        ],
    ),
    p(
        "Pump Classic 1/4",
        &["Start here", "bass house", "pump"],
        &[("mode", PUMP), ("pump.curve", 2.0), ("pump.rate", 2.0), ("mix", 100.0)],
    ),
    p(
        "Growl Steps",
        &["Start here", "bass house", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 3.0),
            ("length", L_BAR),
            ("volume.depth", 35.0),
            ("filter.depth", 90.0),
            ("filter.type", 1.0),
            ("filter.res", 60.0),
            ("drive.depth", 70.0),
            ("drive.shape", 1.0),
            ("crush.depth", 40.0),
            ("crush.band", 3.0),
        ],
    ),
    // ---- UKG and speed garage
    p(
        "Garage Chop",
        &["Start here", "ukg", "speed garage", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 4.0),
            ("length", L_BAR),
            ("volume.depth", 100.0),
            ("volume.smooth", 4.0),
            ("time.depth", 100.0),
            ("swing", 30.0),
        ],
    ),
    p(
        "Two-Step Skip",
        &["Start here", "ukg", "speed garage", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 5.0),
            ("length", L_BAR),
            ("volume.depth", 100.0),
            ("volume.smooth", 6.0),
            ("pan.depth", 30.0),
            ("swing", 25.0),
        ],
    ),
    p(
        "Organ Gate Mids",
        &["Start here", "ukg", "speed garage", "trance gate"],
        &[
            ("mode", GATE),
            ("pattern", 2.0),
            ("gate.steps", 1.0),
            ("gate.band", 2.0),
            ("gate.len", 60.0),
            ("gate.shape", 15.0),
            ("swing", 20.0),
        ],
    ),
    // ---- Bassline
    p(
        "Wobble 1/4",
        &["Start here", "bassline", "filter"],
        &[
            ("mode", FILTER),
            ("flt.type", 18.0),
            ("flt.cutoff", 300.0),
            ("flt.res", 55.0),
            ("flt.move", 3.0),
            ("flt.rate", 3.0),
            ("flt.drive", 6.0),
        ],
    ),
    p(
        "Bassline Step Filter",
        &["Start here", "bassline", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 6.0),
            ("length", L_BAR),
            ("volume.depth", 0.0),
            ("filter.depth", 85.0),
            ("filter.type", 1.0),
            ("filter.res", 45.0),
            ("drive.depth", 30.0),
        ],
    ),
    // ---- Dubstep
    p("Half-Speed Bar", &["Start here", "dubstep", "time"], &[("mode", TIME), ("time.slot", 1.0), ("time.length", T_BAR)]),
    p(
        "Tape Stop Drop",
        &["Start here", "dubstep", "time"],
        &[("mode", TIME), ("time.slot", 8.0), ("time.length", T_BAR), ("time.rel", 20.0)],
    ),
    p("Reverse Stab", &["Start here", "dubstep", "time"], &[("mode", TIME), ("time.slot", 10.0), ("time.length", T_BAR)]),
    p(
        "Riddim Gate 1/16",
        &["Start here", "dubstep", "trance gate"],
        &[("mode", GATE), ("pattern", 1.0), ("gate.steps", 1.0), ("gate.len", 55.0), ("gate.shape", 5.0), ("gate.floor", 0.0)],
    ),
    // ---- Melodic house
    p(
        "Phrase Repeat",
        &["Start here", "melodic house", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 7.0),
            ("length", L_2BARS),
            ("volume.depth", 0.0),
            ("time.depth", 100.0),
            ("width.depth", 80.0),
            ("width.smooth", 30.0),
        ],
    ),
    p(
        "Pad Gate Soft",
        &["Start here", "melodic house", "trance gate"],
        &[("mode", GATE), ("pattern", 0.0), ("gate.steps", 0.0), ("gate.len", 70.0), ("gate.shape", 60.0), ("gate.floor", 25.0)],
    ),
    p(
        "Breathing Pad",
        &["Start here", "melodic house", "pump"],
        &[("mode", PUMP), ("pump.curve", 3.0), ("pump.rate", 3.0), ("pump.slope", 40.0), ("mix", 60.0)],
    ),
    // ---- Live banks (notes from C3 switch patterns on the 1/16 grid)
    p(
        "Live Chops",
        &["Start here", "live", "draw"],
        &[
            ("mode", DRAW),
            ("length", L_BAR),
            ("volume.depth", 100.0),
            ("volume.smooth", 4.0),
            ("time.depth", 100.0),
            ("midi.switch", 1.0),
            ("midi.quant", 1.0),
        ],
    ),
    p(
        "Groove Moves",
        &["Start here", "live", "draw"],
        &[
            ("mode", DRAW),
            ("pattern", 10.0),
            ("length", L_BAR),
            ("volume.depth", 0.0),
            ("filter.depth", 70.0),
            ("pan.depth", 50.0),
            ("midi.switch", 1.0),
            ("midi.quant", 1.0),
        ],
    ),
];
