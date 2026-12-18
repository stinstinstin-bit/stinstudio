//! The fourteen Compress models. Each is a set of choices around one shared core (the
//! detector, the static curve and the gain smoother in [`crate::dsp::shared::detector`]):
//! how it listens (peak or RMS, its window, a tilt that makes it hear the top end more),
//! whether it is feed-forward or feedback, how its curve bends (soft knee, vari-mu, the FET
//! curve with its all-buttons plateau, the bus ratios), how it lets go ([`Release`]), whether
//! the first part of a hit passes ("Snap"), and the character it adds by default.
//!
//! All original: these are behaviours, tuned by measured curves, not copies of any unit.

use crate::dsp::shared::detector::{Detect, Release};

/// How a model's static curve bends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Law {
    /// Soft-knee downward curve at the set ratio.
    Soft,
    /// Ratio grows with the depth of reduction (tube).
    VariMu,
    /// The FET curve: knee width by ratio, ratio snapped to 4/8/12/20, all-buttons plateau.
    Fet,
    /// Bus ratios 2, 4, 10.
    Bus,
    /// Half soft-knee, half vari-mu (opto-tube).
    Blend,
}

/// The default saturation a model brings ([`super::params::CHAR_NAMES`] index minus 1, so 0 =
/// Off).
pub const CH_OFF: usize = 0;
pub const CH_VALVE: usize = 1;
pub const CH_DIODE: usize = 2;
pub const CH_AIR: usize = 3;
pub const CH_TAPE: usize = 4;
pub const CH_FET: usize = 5;

/// What one model is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelSet {
    pub detect: Detect,
    /// Detector window (RMS) or peak hold-release, ms.
    pub window_ms: f32,
    pub feedback: bool,
    pub law: Law,
    /// Added to the Knee row, dB.
    pub knee_add: f32,
    pub attack_scale: f32,
    pub release_scale: f32,
    pub release: Release,
    /// "Let the hit through": the first part of each attack (as a share of the attack time,
    /// at least 3 ms) moves slowly.
    pub snap: bool,
    /// High-shelf boost in the detector at 4 kHz, dB (hears bright parts more).
    pub tilt_db: f32,
    /// Forces full stereo link.
    pub link_all: bool,
    /// Default character ([`CH_OFF`] …).
    pub character: usize,
    /// Default drive of that character, 0..1 (scaled by the Drive row around 30 %).
    pub drive: f32,
    /// Runs as three bands with gentle up and down (Tri).
    pub tri: bool,
}

const BASE: ModelSet = ModelSet {
    detect: Detect::Peak,
    window_ms: 5.0,
    feedback: false,
    law: Law::Soft,
    knee_add: 0.0,
    attack_scale: 1.0,
    release_scale: 1.0,
    release: Release::Plain,
    snap: false,
    tilt_db: 0.0,
    link_all: false,
    character: CH_OFF,
    drive: 0.0,
    tri: false,
};

pub const GLASS: usize = 0;
pub const EVEN: usize = 1;
pub const VELVET: usize = 2;
pub const SPARK: usize = 3;
pub const GLOW: usize = 4;
pub const RAIL: usize = 5;
pub const VALVE: usize = 6;
pub const OPAL: usize = 7;
pub const LEAD: usize = 8;
pub const SHEER: usize = 9;
pub const WELD: usize = 10;
pub const SNAP: usize = 11;
pub const BREATHE: usize = 12;
pub const TRI: usize = 13;

/// The model at index `i` (see [`super::params::MODEL_NAMES`]).
pub fn model(i: usize) -> ModelSet {
    match i {
        // transparent feed-forward peak: the plain curve, nothing added
        GLASS => ModelSet { window_ms: 2.0, ..BASE },
        // versatile: RMS-ish body, a touch of knee, program-dependent release
        EVEN => ModelSet { detect: Detect::Rms, window_ms: 3.0, knee_add: 2.0, release: Release::Auto, ..BASE },
        // low-ratio long glue: slow RMS, wide knee, slower times
        VELVET => ModelSet {
            detect: Detect::Rms,
            window_ms: 30.0,
            knee_add: 8.0,
            attack_scale: 2.0,
            release_scale: 1.6,
            release: Release::Auto,
            ..BASE
        },
        // FET: fast peak, bright, the engine FET's curve and colour
        SPARK => {
            ModelSet { window_ms: 0.5, law: Law::Fet, attack_scale: 0.5, release: Release::Auto, character: CH_FET, drive: 0.4, ..BASE }
        }
        // opto: feedback, peak-ish, wide knee, two-stage program release
        GLOW => ModelSet {
            window_ms: 15.0,
            feedback: true,
            knee_add: 10.0,
            attack_scale: 1.5,
            release: Release::Opto,
            character: CH_VALVE,
            drive: 0.1,
            ..BASE
        },
        // VCA bus: RMS, bus ratios, auto release by crest factor, linked
        RAIL => ModelSet {
            detect: Detect::Rms,
            window_ms: 8.0,
            law: Law::Bus,
            knee_add: 1.0,
            release: Release::Crest,
            link_all: true,
            character: CH_DIODE,
            drive: 0.1,
            ..BASE
        },
        // vari-mu tube: feedback, ratio grows with depth, slow, warm
        VALVE => ModelSet {
            detect: Detect::Rms,
            window_ms: 12.0,
            feedback: true,
            law: Law::VariMu,
            knee_add: 6.0,
            attack_scale: 1.5,
            release: Release::Auto,
            character: CH_VALVE,
            drive: 0.3,
            ..BASE
        },
        // opto-tube blend
        OPAL => ModelSet {
            window_ms: 12.0,
            feedback: true,
            law: Law::Blend,
            knee_add: 8.0,
            attack_scale: 1.5,
            release: Release::Opto,
            character: CH_VALVE,
            drive: 0.2,
            ..BASE
        },
        // vocal: RMS, smooth knee, hears the top a little more (gentle on the highs)
        LEAD => ModelSet { detect: Detect::Rms, window_ms: 10.0, knee_add: 8.0, release: Release::Auto, tilt_db: 3.0, ..BASE },
        // mastering: very smooth RMS, wide knee, program release, no colour
        SHEER => ModelSet {
            detect: Detect::Rms,
            window_ms: 20.0,
            knee_add: 10.0,
            attack_scale: 1.5,
            release_scale: 1.5,
            release: Release::Auto,
            ..BASE
        },
        // drum and mix bus: linked RMS, crest-switched release
        WELD => ModelSet { detect: Detect::Rms, window_ms: 10.0, knee_add: 3.0, release: Release::Crest, link_all: true, ..BASE },
        // lets the hit through, then clamps
        SNAP => ModelSet { window_ms: 1.0, snap: true, attack_scale: 0.3, ..BASE },
        // exaggerated pumping release for house: swelling S-curve
        BREATHE => ModelSet { window_ms: 3.0, knee_add: 2.0, release: Release::Swell, ..BASE },
        // three bands, gentle up and down
        _ => ModelSet { detect: Detect::Rms, window_ms: 10.0, knee_add: 6.0, release: Release::Auto, tri: true, ..BASE },
    }
}

/// Tri's fixed crossovers, Hz.
pub const TRI_XO: [f64; 2] = [150.0, 2500.0];
/// Tri's caps: depth (share of the downward reduction) and upward lift.
pub const TRI_DEPTH: f32 = 0.5;
pub const TRI_UP_DB: f32 = 6.0;

/// The FET's ratio for a requested one (4, 8, 12 or 20).
#[inline]
pub fn fet_ratio(r: f32) -> f32 {
    if r < 6.0 {
        4.0
    } else if r < 10.0 {
        8.0
    } else if r < 16.0 {
        12.0
    } else {
        20.0
    }
}

/// The FET's static gain (the engine FET's curve, with a free threshold): knee by ratio, and
/// the all-buttons plateau that over-compresses just above the threshold.
#[inline]
pub fn fet_gain(x: f32, thr: f32, ratio: f32, all: bool) -> f32 {
    let over = x - thr;
    let knee = if all {
        2.0
    } else if ratio <= 4.0 {
        8.0
    } else {
        4.0
    };
    let ratio = if all { 20.0 } else { ratio };
    let slope = 1.0 / ratio - 1.0;
    let mut gr = if over <= -knee / 2.0 {
        0.0
    } else if over >= knee / 2.0 {
        slope * over
    } else {
        let t = over + knee / 2.0;
        slope * t * t / (2.0 * knee)
    };
    if all && over > 0.0 {
        gr -= 4.0 * (over / 6.0).min(1.0) * (1.0 - (over / 30.0).min(1.0));
    }
    gr
}
