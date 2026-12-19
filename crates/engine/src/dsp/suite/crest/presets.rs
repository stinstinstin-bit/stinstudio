//! Crest's factory presets. "Start here" names a use and a target, never an artist's master.
//! Master-mode presets set the chain the assistant would start from; press Listen to fit it
//! to the song.

use super::params::idx;
use super::params::TABLE;
use crate::dsp::suite::kit::SuitePreset;

const fn p(name: &'static str, tags: &'static [&'static str], start_here: bool, values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here, values }
}

pub const PRESETS: &[SuitePreset] = &[
    // ---- any style
    p("Safe Ceiling", &["Start here", "any", "bus"], true, &[("style", 6.0), ("ceiling", -1.0), ("release", 150.0)]),
    p(
        "Stream Ready",
        &["Start here", "any", "streaming"],
        true,
        &[
            ("mode", 2.0),
            ("target", -14.0),
            ("ceiling", -1.0),
            ("m.style", 3.0),
            ("m.gain", 4.0),
            ("m.ratio", 1.5),
            ("m.thr2", -20.0),
            ("m.clip_amt", 15.0),
        ],
    ),
    p("Lossless for DJs", &["Start here", "any", "club"], true, &[("style", 0.0), ("ceiling", -0.3), ("release", 120.0), ("gain", 3.0)]),
    p(
        "Club Master",
        &["Start here", "club", "house"],
        true,
        &[
            ("mode", 2.0),
            ("target", -8.0),
            ("ceiling", -0.3),
            ("m.style", 1.0),
            ("m.gain", 8.0),
            ("m.clip_amt", 35.0),
            ("m.low_ctl", 30.0),
            ("m.thr1", -18.0),
            ("m.thr2", -20.0),
            ("m.ratio", 1.5),
        ],
    ),
    p("Bus Ceiling", &["Start here", "bus", "stem"], true, &[("style", 7.0), ("ceiling", -1.0), ("release", 120.0), ("link", 80.0)]),
    // ---- rolling tech house
    p(
        "Groove Master",
        &["tech house", "club"],
        false,
        &[
            ("mode", 2.0),
            ("target", -8.0),
            ("ceiling", -0.3),
            ("m.style", 1.0),
            ("m.gain", 7.0),
            ("m.thr1", -16.0),
            ("m.thr2", -18.0),
            ("m.thr3", -20.0),
            ("m.ratio", 1.5),
            ("m.low_hz", 120.0),
            ("m.low_ctl", 25.0),
            ("m.clip_amt", 25.0),
            ("m.style_t", 1.0),
        ],
    ),
    p(
        "Long Mix Master",
        &["tech house", "club", "drop-aware"],
        false,
        &[
            ("mode", 2.0),
            ("target", -8.0),
            ("ceiling", -0.3),
            ("m.style", 1.0),
            ("m.gain", 6.0),
            ("m.drop", 1.0),
            ("m.thr2", -18.0),
            ("m.clip_amt", 20.0),
            ("m.style_t", 1.0),
        ],
    ),
    // ---- bass house
    p(
        "Big Room Bass Master",
        &["bass house", "club"],
        false,
        &[
            ("mode", 2.0),
            ("target", -7.0),
            ("ceiling", -0.3),
            ("m.style", 5.0),
            ("m.gain", 9.0),
            ("m.clip_amt", 45.0),
            ("m.clip_shape", 0.0),
            ("m.low_ctl", 35.0),
            ("m.thr1", -16.0),
            ("m.ratio", 2.0),
        ],
    ),
    // ---- UKG and speed garage
    p(
        "Garage Shine",
        &["UKG", "speed garage"],
        false,
        &[
            ("mode", 2.0),
            ("target", -9.0),
            ("ceiling", -0.5),
            ("m.style", 2.0),
            ("m.gain", 6.0),
            ("m.eq4", 0.8),
            ("m.eq5", 1.5),
            ("m.clip_amt", 20.0),
            ("m.style_t", 2.0),
        ],
    ),
    // ---- bassline and dubstep
    p(
        "Loud and Gritty",
        &["bassline", "dubstep"],
        false,
        &[
            ("mode", 2.0),
            ("target", -6.0),
            ("ceiling", -0.3),
            ("m.style", 4.0),
            ("m.gain", 10.0),
            ("m.clip_amt", 60.0),
            ("m.clip_shape", 1.0),
            ("m.style_t", 4.0),
        ],
    ),
    p("Sub Protect", &["bassline", "dubstep", "bass"], false, &[("style", 9.0), ("ceiling", -0.5), ("release", 100.0), ("gain", 4.0)]),
    // ---- melodic
    p(
        "Wide and Open",
        &["melodic"],
        false,
        &[
            ("mode", 2.0),
            ("target", -10.0),
            ("ceiling", -1.0),
            ("m.style", 0.0),
            ("m.gain", 5.0),
            ("m.width", 20.0),
            ("m.clip_amt", 10.0),
            ("m.style_t", 5.0),
        ],
    ),
    // ---- clipping
    p(
        "Kick Clip",
        &["Start here", "drums", "clip"],
        true,
        &[
            ("mode", 1.0),
            ("c.drive", 4.0),
            ("c.shape", 0.0),
            ("c.soft", 40.0),
            ("c.bands", 1.0),
            ("c.x1", 150.0),
            ("c.b2.shape", 1.0),
            ("c.qual", 3.0),
        ],
    ),
    p(
        "Drum Bus Shave",
        &["Start here", "drums", "bus", "clip"],
        true,
        &[("mode", 1.0), ("c.drive", 3.0), ("c.shape", 0.0), ("c.soft", 50.0), ("c.qual", 2.0), ("c.ceiling", -1.0)],
    ),
    p(
        "Snare Crunch",
        &["drums", "clip"],
        false,
        &[("mode", 1.0), ("c.drive", 8.0), ("c.shape", 2.0), ("c.soft", 30.0), ("c.qual", 3.0), ("c.out", -2.0)],
    ),
    p(
        "Loudness Clip",
        &["clip", "master"],
        false,
        &[("mode", 1.0), ("c.drive", 3.0), ("c.shape", 1.0), ("c.soft", 25.0), ("c.bands", 2.0), ("c.qual", 4.0), ("c.ceiling", -0.3)],
    ),
];

/// Row index of a preset id (for tests and the browser).
pub fn row(id: &str) -> Option<usize> {
    TABLE.iter().position(|d| d.id == id)
}

const _: () = assert!(idx::LEGACY == super::params::N - 1);
