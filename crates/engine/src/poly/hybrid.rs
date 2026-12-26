//! The Hybrid instrument (Channel Rack channels of kind `hybrid`): a sample layer (a StinStudio
//! Instruments instrument, a built-in texture or the user's own recording) and the synth's
//! oscillators in one voice. The layer goes through the synth's filter and envelope with the
//! oscillators (Hybrid 1's routing) or takes its own path: its filter, envelope and pan, played
//! straight or as a grain cloud. The engine is the synth's ([`super::SynthInst`] with the sample
//! layer of [`super::voice::Layer`] and [`super::voice::Grains`]); what is the Hybrid's own is
//! here: its factory presets, each naming its layer source and its four macros, and its part of
//! the catalog.
//!
//! Every preset's `fx_out` was set by measurement, like the synth's (`hybrid_lab levels`; the
//! presets on instruments other than the bundled grand piano need their kits on disk).

use std::sync::LazyLock;

use serde::Serialize;

use super::params::{self, defaults, ix, Patch, HYBRID_BASE};
use crate::model::{HybridState, SynthState};

pub const CATEGORIES: &[&str] = &["Keys", "Pads", "Plucks & Bells", "Textures", "Bass", "Leads & Winds", "FX"];

pub struct Preset {
    pub name: &'static str,
    pub category: &'static str,
    /// What the sample layer plays: a StinStudio Instruments instrument ([`crate::keys::CATALOG`]
    /// id) or a built-in texture (`tex:` id).
    pub instrument: &'static str,
    /// What Macro 1..4 do, in a word or two.
    pub macros: [&'static str; 4],
    pub patch: Patch,
}

// choices (see `params`)
const SINE: f32 = 0.0;
const TRI: f32 = 1.0;
const SAW: f32 = 2.0;
const AIR: f32 = 5.0;
const DIGITAL: f32 = 6.0;
const LP24: f32 = 1.0;
const UNI3: f32 = 1.0;
const UNI5: f32 = 2.0;
const JUNO: f32 = 1.0;
const ENSEMBLE: f32 = 2.0;
const D_1_8: f32 = 2.0;
const D_1_8D: f32 = 3.0;
const HOLLOW: f32 = 4.0;
const FORMANT: f32 = 9.0;
const WARM: f32 = 14.0;
const TINES: f32 = 15.0;
const CHOIR: f32 = 17.0;
const SOFT_FM: f32 = 18.0;
const LP12: f32 = 0.0;
const BP: f32 = 2.0;
const LADDER: f32 = 1.0;
const CASCADE: f32 = 2.0;
const D_1_4: f32 = 4.0;
const D_1_4D: f32 = 5.0;
const D_1_8T: f32 = 1.0;
const N_AIR: f32 = 2.0;
const N_TAPE: f32 = 3.0;
const MONO: f32 = 1.0;
const LEGATO: f32 = 2.0;
const W_SINE: f32 = 0.0;
const W_TRI: f32 = 1.0;
const W_WANDER: f32 = 5.0;
const ON: f32 = 1.0;
// the layer
const OWN: f32 = 1.0;
const GRAIN: f32 = 1.0;
const L_LP12: f32 = 1.0;
const L_LP24: f32 = 2.0;
const L_BP: f32 = 3.0;
const L_HP: f32 = 4.0;
const OCTAVES: f32 = 1.0;
// matrix sources and destinations
const MENV: f32 = 1.0;
const LFO1: f32 = 2.0;
const LFO2: f32 = 3.0;
const VEL: f32 = 4.0;
const MAC1: f32 = 9.0;
const LFO1W: f32 = 8.0;
const MAC3: f32 = 11.0;
const MAC4: f32 = 12.0;
const RES: f32 = 8.0;
const DET: f32 = 10.0;
const DRIVE: f32 = 11.0;
const NOISE: f32 = 13.0;
const LLVL: f32 = 16.0;
const LCUT: f32 = 17.0;
const GPOS: f32 = 18.0;
const GSIZE: f32 = 19.0;
const GDENS: f32 = 20.0;
const BAL: f32 = 21.0;
const MAC2: f32 = 10.0;
const PITCH: f32 = 0.0;
const L1: f32 = 5.0;
const L2: f32 = 6.0;
const CUT: f32 = 7.0;
const AMP: f32 = 12.0;
/// Pitch destinations: ±100 % = ±48 st.
const fn st(semis: f32) -> f32 {
    semis / 48.0 * 100.0
}
/// Cutoff destination: ±100 % = ±8 octaves.
const fn oct(o: f32) -> f32 {
    o / 8.0 * 100.0
}

/// Grain size and density destinations: ±100 % = ±3 octaves.
const fn oct3(o: f32) -> f32 {
    o / 3.0 * 100.0
}
/// Balance destination: ±100 % = across its whole range (±2).
const fn bal(b: f32) -> f32 {
    b / 2.0 * 100.0
}

type Slot = (f32, f32, f32);

fn pr(name: &'static str, category: &'static str, instrument: &'static str, kv: &[(usize, f32)], slots: &[Slot]) -> Preset {
    assert!(
        crate::keys::instrument(instrument).is_some() || super::textures::from_instrument(instrument).is_some(),
        "{name}: no instrument or texture {instrument}"
    );
    let mut patch = defaults();
    for (i, v) in HYBRID_BASE {
        patch[i] = v;
    }
    for &(i, v) in kv {
        patch[i] = v;
    }
    assert!(slots.len() <= params::SLOTS, "{name}: too many matrix slots");
    for (s, &(src, dst, amt)) in slots.iter().enumerate() {
        patch[ix::M1_SRC + 3 * s] = src;
        patch[ix::M1_DST + 3 * s] = dst;
        patch[ix::M1_AMT + 3 * s] = amt;
    }
    // Hybrid 1's presets: Macro 1 opens the filter, Macro 2 brings in more of the oscillators;
    // Macro 3 brings up the recording, Macro 4 drives the filter
    let used = slots.len();
    assert!(used + 2 <= params::SLOTS, "{name}: no room for the macro slots");
    for (s, (src, dst, amt)) in [(MAC3, LLVL, 45.0), (MAC4, DRIVE, 55.0)].into_iter().enumerate() {
        patch[ix::M1_SRC + 3 * (used + s)] = src;
        patch[ix::M1_DST + 3 * (used + s)] = dst;
        patch[ix::M1_AMT + 3 * (used + s)] = amt;
    }
    Preset { name, category, instrument, macros: ["Tone", "Synth", "Sample", "Grit"], patch }
}

/// A Hybrid 2 preset: its own macros, and the layer on its own path unless `kv` says otherwise.
fn hp(
    name: &'static str,
    category: &'static str,
    instrument: &'static str,
    macros: [&'static str; 4],
    kv: &[(usize, f32)],
    slots: &[Slot],
) -> Preset {
    assert!(
        crate::keys::instrument(instrument).is_some() || super::textures::from_instrument(instrument).is_some(),
        "{name}: no instrument or texture {instrument}"
    );
    let mut patch = defaults();
    for (i, v) in HYBRID_BASE {
        patch[i] = v;
    }
    patch[ix::SMP_ROUTE] = OWN;
    for &(i, v) in kv {
        patch[i] = v;
    }
    assert!(slots.len() <= params::SLOTS, "{name}: too many matrix slots");
    for (s, &(src, dst, amt)) in slots.iter().enumerate() {
        patch[ix::M1_SRC + 3 * s] = src;
        patch[ix::M1_DST + 3 * s] = dst;
        patch[ix::M1_AMT + 3 * s] = amt;
    }
    for (k, m) in macros.iter().enumerate() {
        let src = MAC1 + k as f32;
        assert!(slots.iter().any(|s| s.0 == src), "{name}: macro {} ({m}) moves nothing", k + 1);
    }
    Preset { name, category, instrument, macros, patch }
}

/// Each preset's output trim (`fx_out`, dB), set by measurement: `hybrid_lab levels` prints the
/// value that brings the preset's probe note to the loudness target.
const TRIMS: &[(&str, f32)] = &[
    ("Dust Piano", 6.7),
    ("Cloud Keys", 4.8),
    ("Felt Ghost", 5.1),
    ("Glass Keys", 4.7),
    ("Reverse Piano", -2.9),
    ("Glass Choir", -3.0),
    ("Frozen Oo", 2.1),
    ("Singing Bowl", -1.7),
    ("Analog Bed", -2.0),
    ("Tape Strings", -2.4),
    ("Hollow Halo", 1.0),
    ("Glass Pluck", 3.8),
    ("Metal Rain", 5.5),
    ("Tine Dream", 1.2),
    ("Felt Pluck", 2.2),
    ("Crystal Bells", 11.0),
    ("Vinyl Bed", -9.6),
    ("Wind Voices", -1.9),
    ("Bowed Steel", 2.3),
    ("Air Field", -4.7),
    ("Dark Matter", 0.6),
    ("Felt Sub", -8.6),
    ("Wood Bass", 9.9),
    ("Breath Sub", -9.5),
    ("Glass 808", -1.8),
    ("Glass Whistle", -2.5),
    ("Reverse Shimmer", 2.3),
    ("Worn Tape", -1.6),
    ("Glass Bell", 5.8),
    ("Dark Chime", -0.1),
    ("Vibe Haze", 7.6),
    ("Felt Dream", 1.1),
    ("Tape Piano", 5.9),
    ("FM Glow", 4.5),
    ("Kalimba Sky", 4.1),
    ("Marimba Sub", 5.5),
    ("Harp Glass", 8.5),
    ("Lo-Fi Flute", 7.2),
    ("Breath Pad", 3.5),
    ("String Machine", 0.7),
    ("Piano Pad", 5.6),
];

/// Every factory preset, in menu order.
pub fn all() -> &'static [Preset] {
    static ALL: LazyLock<Vec<Preset>> = LazyLock::new(|| {
        let mut v = build2();
        v.extend(build());
        v.sort_by_key(|p| CATEGORIES.iter().position(|c| *c == p.category));
        for p in v.iter_mut() {
            let trim = TRIMS.iter().find(|(n, _)| *n == p.name).unwrap_or_else(|| panic!("{}: no trim", p.name)).1;
            p.patch[ix::FX_OUT] = trim;
        }
        v
    });
    &ALL
}

pub fn by_name(name: &str) -> Option<&'static Preset> {
    all().iter().find(|p| p.name == name)
}

/// In every preset Macro 1 opens the filter and Macro 2 brings in more of the oscillator layer.
fn build() -> Vec<Preset> {
    use ix::*;
    vec![
        // ------------------------------------------------ bells
        // the glockenspiel played below its bars: dark, music-box like, over a quiet sine an octave down
        pr(
            "Glass Bell",
            "Plucks & Bells",
            "glockenspiel",
            &[
                (SMP_OSCFADE, 30.0),
                (O1_WAVE, SINE),
                (O1_LEVEL, 24.0),
                (O1_COARSE, -12.0),
                (AN_DRIFT, 20.0),
                (FLT_CUTOFF, 3600.0),
                (FLT_HPF, 240.0),
                (AMP_A, 1.0),
                (AMP_D, 1900.0),
                (AMP_S, 0.0),
                (AMP_R, 900.0),
                (FX_CHORUS, 20.0),
                (FX_REVERB, 34.0),
                (FX_RSIZE, 2.8),
            ],
            &[(VEL, CUT, oct(1.2)), (MAC1, CUT, oct(2.5)), (MAC2, L1, 50.0)],
        ),
        pr(
            "Dark Chime",
            "Plucks & Bells",
            "tubular-bells",
            &[
                (SMP_OSCFADE, 60.0),
                (O1_WAVE, TRI),
                (O1_LEVEL, 16.0),
                (AN_DRIFT, 30.0),
                (FLT_TYPE, LP24),
                (FLT_CUTOFF, 1900.0),
                (FLT_HPF, 180.0),
                (AMP_A, 8.0),
                (AMP_D, 3600.0),
                (AMP_S, 0.0),
                (AMP_R, 1800.0),
                (FX_DELAY, 12.0),
                (FX_DTIME, D_1_8D),
                (FX_REVERB, 44.0),
                (FX_RSIZE, 4.2),
            ],
            &[(VEL, CUT, oct(1.0)), (MAC1, CUT, oct(2.5)), (MAC2, L1, 45.0)],
        ),
        pr(
            "Vibe Haze",
            "Plucks & Bells",
            "vibraphone",
            &[
                (SMP_OSCFADE, 60.0),
                (O1_WAVE, SINE),
                (O1_LEVEL, 26.0),
                (O1_COARSE, 12.0),
                (AN_DRIFT, 35.0),
                (AN_VAR, 20.0),
                (FLT_CUTOFF, 4200.0),
                (FLT_HPF, 160.0),
                (AMP_A, 2.0),
                (AMP_D, 2600.0),
                (AMP_S, 0.0),
                (AMP_R, 900.0),
                (L1_RATE, 5.2),
                (FX_CHORUS, 45.0),
                (FX_CMODE, JUNO),
                (FX_REVERB, 40.0),
                (FX_RSIZE, 3.0),
            ],
            &[(LFO1, AMP, 22.0), (VEL, CUT, oct(1.0)), (MAC1, CUT, oct(2.0)), (MAC2, L1, 45.0)],
        ),
        // ------------------------------------------------ keys
        pr(
            "Felt Dream",
            "Keys",
            "upright-piano",
            &[
                (SMP_OSCFADE, 120.0),
                (O1_WAVE, SINE),
                (O1_LEVEL, 20.0),
                (AN_DRIFT, 15.0),
                (FLT_CUTOFF, 1700.0),
                (FLT_KEY, 40.0),
                (FLT_HPF, 120.0),
                (AMP_A, 4.0),
                (AMP_D, 5000.0),
                (AMP_S, 0.0),
                (AMP_R, 600.0),
                (FX_CHORUS, 12.0),
                (FX_REVERB, 44.0),
                (FX_RSIZE, 3.6),
            ],
            &[(VEL, CUT, oct(2.0)), (MAC1, CUT, oct(2.5)), (MAC2, L1, 50.0)],
        ),
        // the grand through a worn tape: slow pitch wander, soft saturation, the top rolled off
        pr(
            "Tape Piano",
            "Keys",
            "grand-piano",
            &[
                (SMP_OSCFADE, 80.0),
                (AN_DRIFT, 35.0),
                (AN_VAR, 30.0),
                (FLT_CUTOFF, 3200.0),
                (FLT_HPF, 140.0),
                (AMP_A, 2.0),
                (AMP_D, 6000.0),
                (AMP_S, 0.0),
                (AMP_R, 450.0),
                (L2_RATE, 0.6),
                (FX_DRIVE, 18.0),
                (FX_CHORUS, 22.0),
                (FX_REVERB, 14.0),
                (O1_WAVE, TRI),
            ],
            &[(LFO2, PITCH, st(0.035)), (VEL, CUT, oct(1.0)), (MAC1, CUT, oct(2.0)), (MAC2, L1, 35.0)],
        ),
        pr(
            "FM Glow",
            "Keys",
            "fm-piano",
            &[
                (SMP_OSCFADE, 250.0),
                (O1_WAVE, SAW),
                (O1_LEVEL, 7.0),
                (UNI_VOICES, UNI3),
                (UNI_DETUNE, 30.0),
                (FLT_TYPE, LP24),
                (FLT_CUTOFF, 1800.0),
                (FLT_ENV, 1.5),
                (FLT_HPF, 110.0),
                (AMP_A, 2.0),
                (AMP_D, 4500.0),
                (AMP_S, 35.0),
                (AMP_R, 500.0),
                (MOD_D, 900.0),
                (FX_CHORUS, 50.0),
                (FX_CMODE, ENSEMBLE),
                (FX_REVERB, 32.0),
            ],
            &[(VEL, CUT, oct(1.0)), (MAC1, CUT, oct(2.5)), (MAC2, L1, 40.0)],
        ),
        // ------------------------------------------------ plucks
        pr(
            "Kalimba Sky",
            "Plucks & Bells",
            "kalimba",
            &[
                (SMP_OSCFADE, 25.0),
                (O1_WAVE, TRI),
                (O1_LEVEL, 12.0),
                (O1_COARSE, 12.0),
                (FLT_CUTOFF, 6000.0),
                (FLT_HPF, 220.0),
                (AMP_A, 1.0),
                (AMP_D, 1400.0),
                (AMP_S, 0.0),
                (AMP_R, 500.0),
                (FX_DELAY, 16.0),
                (FX_DTIME, D_1_8D),
                (FX_DFB, 30.0),
                (FX_REVERB, 36.0),
            ],
            &[(VEL, CUT, oct(1.0)), (MAC1, CUT, oct(1.5)), (MAC2, L1, 45.0)],
        ),
        pr(
            "Marimba Sub",
            "Plucks & Bells",
            "marimba",
            &[
                (SMP_OSCFADE, 15.0),
                (SUB_LEVEL, 18.0),
                (FLT_CUTOFF, 5000.0),
                (AMP_A, 1.0),
                (AMP_D, 700.0),
                (AMP_S, 0.0),
                (AMP_R, 250.0),
                (FX_DRIVE, 8.0),
                (FX_REVERB, 24.0),
                (FX_CHORUS, 10.0),
                (O1_WAVE, SINE),
            ],
            &[(VEL, CUT, oct(1.0)), (MAC1, CUT, oct(2.0)), (MAC2, L1, 40.0)],
        ),
        pr(
            "Harp Glass",
            "Plucks & Bells",
            "harp",
            &[
                (SMP_OSCFADE, 25.0),
                (O1_WAVE, DIGITAL),
                (O1_SHAPE, 30.0),
                (O1_LEVEL, 14.0),
                (O1_COARSE, 12.0),
                (FLT_CUTOFF, 5600.0),
                (FLT_HPF, 150.0),
                (AMP_A, 1.0),
                (AMP_D, 2600.0),
                (AMP_S, 0.0),
                (AMP_R, 900.0),
                (FX_CHORUS, 18.0),
                (FX_DELAY, 14.0),
                (FX_DTIME, D_1_8),
                (FX_REVERB, 38.0),
            ],
            &[(VEL, CUT, oct(1.0)), (MAC1, CUT, oct(1.5)), (MAC2, L1, 45.0)],
        ),
        // ------------------------------------------------ flutes
        // a breathy lead: vibrato that comes in on held notes, a slow tape wander, echoes
        pr(
            "Lo-Fi Flute",
            "Leads & Winds",
            "flute",
            &[
                (SMP_OSCFADE, 80.0),
                // the flute's recordings are quiet next to a struck instrument's
                (SMP_LEVEL, 200.0),
                (NOISE_LEVEL, 2.0),
                (AN_DRIFT, 45.0),
                (FLT_CUTOFF, 2600.0),
                (FLT_HPF, 260.0),
                (AMP_A, 20.0),
                (AMP_D, 300.0),
                (AMP_S, 100.0),
                (AMP_R, 260.0),
                (L1_RATE, 5.3),
                (L1_RISE, 350.0),
                (L2_RATE, 0.5),
                (FX_DRIVE, 14.0),
                (FX_DELAY, 12.0),
                (FX_DTIME, D_1_8),
                (FX_DFB, 30.0),
                (FX_REVERB, 22.0),
                (O1_WAVE, SINE),
            ],
            &[(LFO1, PITCH, st(0.12)), (LFO2, PITCH, st(0.06)), (MAC1, CUT, oct(2.0)), (MAC2, L1, 35.0)],
        ),
        pr(
            "Breath Pad",
            "Leads & Winds",
            "flute",
            &[
                (SMP_LEVEL, 80.0),
                (O1_WAVE, AIR),
                (O1_LEVEL, 30.0),
                (UNI_VOICES, UNI5),
                (UNI_DETUNE, 35.0),
                (FLT_CUTOFF, 2300.0),
                (FLT_HPF, 180.0),
                (AMP_A, 380.0),
                (AMP_D, 2000.0),
                (AMP_S, 80.0),
                (AMP_R, 2000.0),
                (FX_CHORUS, 40.0),
                (FX_CMODE, ENSEMBLE),
                (FX_REVERB, 48.0),
                (FX_RSIZE, 4.0),
            ],
            &[(MAC1, CUT, oct(2.5)), (MAC2, L1, 40.0)],
        ),
        // ------------------------------------------------ pads
        pr(
            "String Machine",
            "Pads",
            "strings",
            &[
                (SMP_LEVEL, 85.0),
                (O1_WAVE, SAW),
                (O1_LEVEL, 26.0),
                (UNI_VOICES, UNI5),
                (UNI_DETUNE, 28.0),
                (UNI_WIDTH, 80.0),
                (AN_DRIFT, 25.0),
                (FLT_TYPE, LP24),
                (FLT_CUTOFF, 2800.0),
                (FLT_HPF, 200.0),
                (AMP_A, 260.0),
                (AMP_D, 1500.0),
                (AMP_S, 100.0),
                (AMP_R, 900.0),
                (FX_CHORUS, 55.0),
                (FX_CMODE, ENSEMBLE),
                (FX_REVERB, 34.0),
            ],
            &[(MAC1, CUT, oct(2.0)), (MAC2, L1, 40.0)],
        ),
        // the grand's attack swelled away, a detuned saw holding the chord after the strings fade
        pr(
            "Piano Pad",
            "Pads",
            "grand-piano",
            &[
                (O1_WAVE, SAW),
                (O1_LEVEL, 14.0),
                (UNI_VOICES, UNI3),
                (UNI_DETUNE, 26.0),
                (FLT_TYPE, LP24),
                (FLT_CUTOFF, 1400.0),
                (FLT_ENV, 1.0),
                (FLT_HPF, 120.0),
                (AMP_A, 90.0),
                (AMP_D, 4000.0),
                (AMP_S, 55.0),
                (AMP_R, 1800.0),
                (MOD_A, 400.0),
                (MOD_D, 3000.0),
                (FX_CHORUS, 30.0),
                (FX_REVERB, 50.0),
                (FX_RSIZE, 4.5),
            ],
            &[(MENV, CUT, oct(0.5)), (MAC1, CUT, oct(2.5)), (MAC2, L1, 40.0)],
        ),
    ]
}

/// Hybrid 2's presets: the layer on its own path (or through the synth's filter where it should
/// be shaped with the oscillators), textures and grain clouds, four named macros each.
fn build2() -> Vec<Preset> {
    use ix::*;
    vec![
        // ------------------------------------------------ keys
        // the grand piano through a warm low pass with tape wow and hiss
        hp(
            "Dust Piano",
            "Keys",
            "grand-piano",
            ["Tone", "Hiss", "Wow", "Grit"],
            &[
                (SMP_ROUTE, 0.0),
                (FLT_TYPE, LP12),
                (FLT_MODEL, CASCADE),
                (FLT_CUTOFF, 2350.0),
                (FLT_KEY, 30.0),
                (AMP_A, 1.0),
                (AMP_S, 72.0),
                (AMP_R, 310.0),
                (NOISE_LEVEL, 2.0),
                (NOISE_MODE, N_TAPE),
                (NOISE_COLOR, -40.0),
                (L1_WAVE, W_SINE),
                (L1_RATE, 0.55),
                (FX_CHORUS, 9.0),
                (FX_CMODE, JUNO),
                (FX_REVERB, 10.0),
                (FX_RSIZE, 2.0),
                (HY_TONE, -25.0),
                (O1_WAVE, TRI),
                (O1_LEVEL, 7.0),
                (AMP_D, 650.0),
            ],
            &[(LFO1, PITCH, st(0.1)), (MAC1, CUT, oct(2.5)), (MAC2, NOISE, 30.0), (MAC3, PITCH, st(0.25)), (MAC4, DRIVE, 60.0)],
        ),
        // the piano held into a grain cloud: it strikes, then shimmers on
        hp(
            "Cloud Keys",
            "Keys",
            "grand-piano",
            ["Tone", "Pad", "Drift", "Grain"],
            &[
                (SMP_PLAY, GRAIN),
                (GR_POS, 0.0),
                (GR_SCAN, 60.0),
                (GR_SIZE, 105.0),
                (GR_DENSITY, 20.0),
                (GR_SPRAY, 2.0),
                (GR_SPREAD, 45.0),
                (GR_SHAPE, 60.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 3000.0),
                (LA_A, 3.0),
                (LA_D, 3000.0),
                (LA_S, 55.0),
                (LA_R, 670.0),
                (O1_WAVE, WARM),
                (FLT_CUTOFF, 1800.0),
                (AMP_A, 180.0),
                (AMP_R, 820.0),
                (FX_DELAY, 7.0),
                (FX_DTIME, D_1_4D),
                (FX_DFB, 22.0),
                (FX_REVERB, 18.0),
                (FX_RSIZE, 3.0),
                (O1_LEVEL, 9.0),
            ],
            &[
                (VEL, LCUT, oct(1.0)),
                (MAC1, LCUT, oct(2.0)),
                (MAC2, L1, 35.0),
                (MAC3, GPOS, 60.0),
                (MAC4, GSIZE, oct3(-2.0)),
                (MAC4, GDENS, oct3(1.0)),
            ],
        ),
        // a felted piano over a soft warm pad
        hp(
            "Felt Ghost",
            "Keys",
            "grand-piano",
            ["Tone", "Pad", "Air", "To Pad"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 1700.0),
                (LF_RES, 5.0),
                (LF_KEY, 50.0),
                (LA_R, 430.0),
                (O1_WAVE, WARM),
                (O1_LEVEL, 12.0),
                (FLT_TYPE, LP24),
                (FLT_CUTOFF, 900.0),
                (AMP_A, 350.0),
                (AMP_D, 2000.0),
                (AMP_S, 70.0),
                (AMP_R, 780.0),
                (NOISE_MODE, N_AIR),
                (FX_CHORUS, 8.0),
                (FX_REVERB, 16.0),
                (FX_RSIZE, 2.0),
                (HY_TONE, -20.0),
            ],
            &[(MAC1, LCUT, oct(2.5)), (MAC1, CUT, oct(1.5)), (MAC2, L1, 40.0), (MAC3, NOISE, 20.0), (MAC4, BAL, bal(-1.0))],
        ),
        // the piano with a bell-like tine an octave up on the attack
        hp(
            "Glass Keys",
            "Keys",
            "grand-piano",
            ["Tone", "Bell", "Detune", "Grit"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 3000.0),
                (O1_WAVE, TINES),
                (O1_COARSE, 12.0),
                (O1_LEVEL, 9.0),
                (UNI_VOICES, UNI3),
                (UNI_DETUNE, 8.0),
                (FLT_CUTOFF, 3000.0),
                (AMP_A, 1.0),
                (AMP_D, 320.0),
                (AMP_S, 0.0),
                (AMP_R, 200.0),
                (FX_CHORUS, 11.0),
                (FX_DELAY, 6.0),
                (FX_DTIME, D_1_8D),
                (FX_REVERB, 12.0),
                (LA_R, 390.0),
            ],
            &[(VEL, L1, 20.0), (MAC1, LCUT, oct(1.5)), (MAC1, CUT, oct(1.5)), (MAC2, L1, 35.0), (MAC3, DET, 40.0), (MAC4, DRIVE, 60.0)],
        ),
        // ------------------------------------------------ pads
        // the piano read backwards in long grains: every note swells in
        hp(
            "Reverse Piano",
            "Pads",
            "grand-piano",
            ["Tone", "Pad", "Drift", "Size"],
            &[
                (GR_JITTER, 10.0),
                (GR_FREEZE, ON),
                (SMP_PLAY, GRAIN),
                (GR_POS, 0.0),
                (GR_SCAN, 0.0),
                (GR_SIZE, 420.0),
                (GR_DENSITY, 6.0),
                (GR_SPRAY, 2.0),
                (GR_REVERSE, 100.0),
                (GR_SPREAD, 60.0),
                (GR_SHAPE, 20.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 4000.0),
                (LA_A, 5.0),
                (LA_R, 1250.0),
                (O1_WAVE, WARM),
                (FLT_CUTOFF, 1500.0),
                (AMP_A, 300.0),
                (AMP_R, 890.0),
                (FX_REVERB, 26.0),
                (FX_RSIZE, 3.0),
                (O1_LEVEL, 8.0),
            ],
            &[(MAC1, LCUT, oct(2.0)), (MAC2, L1, 35.0), (MAC3, GPOS, 60.0), (MAC4, GSIZE, oct3(-1.5))],
        ),
        // a choir cloud over a warm detuned pad
        hp(
            "Glass Choir",
            "Pads",
            "tex:choir-ah",
            ["Tone", "Breath", "Drift", "Grain"],
            &[
                (SMP_PLAY, GRAIN),
                (GR_POS, 20.0),
                (GR_SCAN, 25.0),
                (GR_SIZE, 220.0),
                (GR_DENSITY, 12.0),
                (GR_SPRAY, 18.0),
                (GR_SPREAD, 60.0),
                (GR_SHAPE, 35.0),
                (LF_TYPE, L_LP24),
                (LF_CUTOFF, 1650.0),
                (LA_A, 340.0),
                (LA_D, 2000.0),
                (LA_S, 90.0),
                (LA_R, 1200.0),
                (O1_WAVE, WARM),
                (O1_LEVEL, 18.0),
                (UNI_VOICES, UNI3),
                (FLT_CUTOFF, 1400.0),
                (AMP_A, 140.0),
                (AMP_R, 750.0),
                (NOISE_MODE, N_AIR),
                (FX_CHORUS, 12.0),
                (FX_CMODE, ENSEMBLE),
                (FX_REVERB, 23.0),
                (FX_RSIZE, 2.7),
            ],
            &[(MAC1, LCUT, oct(2.0)), (MAC1, CUT, oct(1.5)), (MAC2, NOISE, 25.0), (MAC3, GPOS, 70.0), (MAC4, GSIZE, oct3(-1.5))],
        ),
        // a frozen "oo", scattered by octaves and drifting slowly
        hp(
            "Frozen Oo",
            "Pads",
            "tex:choir-oo",
            ["Tone", "Scrub", "Density", "Size"],
            &[
                (SMP_PLAY, GRAIN),
                (GR_FREEZE, ON),
                (GR_POS, 35.0),
                (GR_SIZE, 300.0),
                (GR_DENSITY, 14.0),
                (GR_SPRAY, 15.0),
                (GR_JITTER, 15.0),
                (GR_PITCH, 0.0),
                (GR_REVERSE, 0.0),
                (GR_SPREAD, 70.0),
                (GR_SHAPE, 30.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 1950.0),
                (LA_A, 450.0),
                (LA_R, 1600.0),
                (L2_WAVE, W_WANDER),
                (L2_RATE, 0.15),
                (FX_REVERB, 27.0),
                (FX_RSIZE, 3.2),
                (O1_WAVE, SINE),
                (O1_LEVEL, 8.0),
                (AMP_A, 80.0),
                (AMP_R, 580.0),
            ],
            &[(LFO2, GPOS, 25.0), (MAC1, LCUT, oct(2.0)), (MAC2, GPOS, 50.0), (MAC3, GDENS, oct3(1.5)), (MAC4, GSIZE, oct3(-2.0))],
        ),
        // a bowed singing bowl over a sine an octave down
        hp(
            "Singing Bowl",
            "Pads",
            "tex:bowed-bowl",
            ["Tone", "Sub", "Air", "Voice"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2450.0),
                (LA_A, 80.0),
                (LA_D, 3000.0),
                (LA_S, 80.0),
                (LA_R, 1450.0),
                (O1_WAVE, SINE),
                (O1_COARSE, -12.0),
                (O1_LEVEL, 9.0),
                (O2_WAVE, FORMANT),
                (FLT_CUTOFF, 2500.0),
                (AMP_A, 260.0),
                (AMP_R, 750.0),
                (NOISE_MODE, N_AIR),
                (FX_REVERB, 20.0),
                (FX_RSIZE, 4.0),
            ],
            &[(MAC1, LCUT, oct(2.0)), (MAC2, L1, 40.0), (MAC3, NOISE, 30.0), (MAC4, L2, 35.0)],
        ),
        // a resampled warm pad under a detuned saw stack through a ladder filter
        hp(
            "Analog Bed",
            "Pads",
            "tex:warm-pad",
            ["Tone", "Detune", "Resonance", "Grit"],
            &[
                (LF_TYPE, L_LP24),
                (LF_CUTOFF, 1650.0),
                (LA_A, 110.0),
                (LA_R, 880.0),
                (O1_WAVE, SAW),
                (O1_LEVEL, 18.0),
                (UNI_VOICES, UNI5),
                (UNI_DETUNE, 30.0),
                (FLT_TYPE, LP24),
                (FLT_MODEL, LADDER),
                (FLT_CUTOFF, 820.0),
                (FLT_RES, 15.0),
                (AMP_A, 50.0),
                (AMP_R, 510.0),
                (L1_WAVE, W_TRI),
                (L1_RATE, 0.15),
                (FX_CHORUS, 15.0),
                (FX_CMODE, JUNO),
                (FX_REVERB, 14.0),
                (FX_RSIZE, 3.0),
            ],
            &[
                (LFO1, CUT, oct(0.6)),
                (MAC1, CUT, oct(2.0)),
                (MAC1, LCUT, oct(2.0)),
                (MAC2, DET, 40.0),
                (MAC3, RES, 40.0),
                (MAC4, DRIVE, 50.0),
            ],
        ),
        // bowed strings on tape: wow, hiss and an ensemble
        hp(
            "Tape Strings",
            "Pads",
            "tex:bowed-strings",
            ["Tone", "Synth", "Hiss", "Grit"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2250.0),
                (LA_A, 220.0),
                (LA_R, 970.0),
                (O1_WAVE, SAW),
                (O1_LEVEL, 18.0),
                (UNI_VOICES, UNI3),
                (FLT_CUTOFF, 2400.0),
                (AMP_A, 110.0),
                (AMP_R, 640.0),
                (NOISE_LEVEL, 1.0),
                (NOISE_MODE, N_TAPE),
                (L1_WAVE, W_SINE),
                (L1_RATE, 0.5),
                (FX_CHORUS, 14.0),
                (FX_CMODE, ENSEMBLE),
                (FX_REVERB, 18.0),
                (FX_RSIZE, 3.0),
                (HY_TONE, -15.0),
            ],
            &[
                (LFO1, PITCH, st(0.08)),
                (MAC1, LCUT, oct(2.0)),
                (MAC1, CUT, oct(1.5)),
                (MAC2, L1, 35.0),
                (MAC3, NOISE, 25.0),
                (MAC4, DRIVE, 50.0),
            ],
        ),
        // a short FM attack under a slower swell of pitched air
        hp(
            "Hollow Halo",
            "Pads",
            "tex:hollow-air",
            ["Tone", "Halo", "FM", "Drift"],
            &[
                (O2_LEVEL, 3.0),
                (O2_COARSE, 19.0),
                (O2_WAVE, SINE),
                (GR_JITTER, 10.0),
                (SMP_PLAY, GRAIN),
                (GR_POS, 10.0),
                (GR_SCAN, 50.0),
                (GR_SIZE, 250.0),
                (GR_DENSITY, 20.0),
                (GR_SPRAY, 10.0),
                (GR_PITCH, 0.0),
                (GR_SPREAD, 48.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 3200.0),
                (LA_A, 390.0),
                (LA_R, 1350.0),
                (O1_WAVE, SOFT_FM),
                (O1_LEVEL, 15.0),
                (FLT_CUTOFF, 3000.0),
                (AMP_A, 38.0),
                (AMP_R, 460.0),
                (FX_REVERB, 25.0),
                (FX_RSIZE, 3.0),
                (AMP_D, 690.0),
                (AMP_S, 25.0),
            ],
            &[(MAC1, LCUT, oct(2.0)), (MAC2, GDENS, oct3(1.0)), (MAC3, L1, 30.0), (MAC4, GPOS, 60.0)],
        ),
        // ------------------------------------------------ plucks & bells
        hp(
            "Glass Pluck",
            "Plucks & Bells",
            "tex:glass-tap",
            ["Tone", "Tine", "Body", "Grit"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2400.0),
                (LA_A, 1.0),
                (LA_D, 340.0),
                (LA_S, 0.0),
                (LA_R, 140.0),
                (O1_WAVE, TINES),
                (O1_COARSE, 0.0),
                (O1_LEVEL, 32.0),
                (FLT_CUTOFF, 3500.0),
                (FLT_ENV, 2.0),
                (MOD_D, 105.0),
                (AMP_A, 1.0),
                (AMP_D, 410.0),
                (AMP_S, 0.0),
                (AMP_R, 190.0),
                (FX_DELAY, 9.0),
                (FX_DTIME, D_1_8D),
                (FX_REVERB, 11.0),
                (SMP_LEVEL, 65.0),
                (MOD_S, 0.0),
            ],
            &[
                (VEL, LCUT, oct(1.5)),
                (MAC1, LCUT, oct(1.5)),
                (MAC1, CUT, oct(1.5)),
                (MAC2, L1, 35.0),
                (MAC3, LLVL, 50.0),
                (MAC4, DRIVE, 60.0),
            ],
        ),
        // a struck metal bar falling into a dotted delay
        hp(
            "Metal Rain",
            "Plucks & Bells",
            "tex:metal-ping",
            ["Tone", "Bell", "Ring", "Sub"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 3300.0),
                (LA_D, 880.0),
                (LA_S, 0.0),
                (LA_R, 480.0),
                (O1_WAVE, SINE),
                (O1_COARSE, 12.0),
                (O1_LEVEL, 7.0),
                (O2_WAVE, SINE),
                (O2_COARSE, -12.0),
                (AMP_A, 1.0),
                (AMP_D, 700.0),
                (AMP_S, 0.0),
                (AMP_R, 500.0),
                (FX_DELAY, 19.0),
                (FX_DTIME, D_1_8D),
                (FX_DFB, 30.0),
                (FX_REVERB, 17.0),
            ],
            &[(VEL, LCUT, oct(1.5)), (MAC1, LCUT, oct(1.5)), (MAC2, L1, 25.0), (MAC3, LLVL, 40.0), (MAC4, L2, 35.0)],
        ),
        // a tine over a soft FM tone, chorused, into a dotted quarter delay
        hp(
            "Tine Dream",
            "Plucks & Bells",
            "tex:tine",
            ["Tone", "FM", "Body", "Grit"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2800.0),
                (LA_D, 1350.0),
                (LA_S, 0.0),
                (LA_R, 490.0),
                (O1_WAVE, SOFT_FM),
                (O1_LEVEL, 28.0),
                (FLT_CUTOFF, 4000.0),
                (AMP_A, 2.0),
                (AMP_D, 940.0),
                (AMP_S, 0.0),
                (AMP_R, 360.0),
                (FX_CHORUS, 16.0),
                (FX_CMODE, JUNO),
                (FX_DELAY, 8.0),
                (FX_DTIME, D_1_4D),
                (FX_REVERB, 14.0),
                (HY_TONE, -6.0),
                (O2_WAVE, SINE),
                (O2_LEVEL, 9.0),
                (O2_FINE, -5.0),
            ],
            &[(MAC1, LCUT, oct(1.5)), (MAC1, CUT, oct(1.5)), (MAC2, L1, 30.0), (MAC3, LLVL, 45.0), (MAC4, DRIVE, 60.0)],
        ),
        // a felt hammer and a soft triangle: a lo-fi pluck
        hp(
            "Felt Pluck",
            "Plucks & Bells",
            "tex:felt",
            ["Tone", "Synth", "Hiss", "Grit"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2500.0),
                (LA_D, 120.0),
                (LA_S, 0.0),
                (LA_R, 65.0),
                (O1_WAVE, TRI),
                (O1_LEVEL, 35.0),
                (FLT_CUTOFF, 980.0),
                (FLT_ENV, 2.0),
                (MOD_D, 85.0),
                (AMP_A, 1.0),
                (AMP_D, 310.0),
                (AMP_S, 0.0),
                (AMP_R, 110.0),
                (NOISE_LEVEL, 1.0),
                (NOISE_MODE, N_TAPE),
                (FX_REVERB, 8.0),
                (HY_TONE, -20.0),
                (SMP_LEVEL, 44.0),
                (MOD_S, 0.0),
            ],
            &[(MAC1, LCUT, oct(1.5)), (MAC1, CUT, oct(1.5)), (MAC2, L1, 35.0), (MAC3, NOISE, 25.0), (MAC4, DRIVE, 60.0)],
        ),
        // a tine attack followed by grains of rubbed glass, some backwards
        hp(
            "Crystal Bells",
            "Plucks & Bells",
            "tex:glass-rim",
            ["Tone", "Sparkle", "Drift", "Size"],
            &[
                (SMP_PLAY, GRAIN),
                (GR_SCAN, 100.0),
                (GR_SIZE, 145.0),
                (GR_DENSITY, 14.0),
                (GR_SPRAY, 10.0),
                (GR_PITCH, 0.0),
                (GR_REVERSE, 15.0),
                (GR_SPREAD, 50.0),
                (GR_SHAPE, 50.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2800.0),
                (LA_A, 24.0),
                (LA_D, 1030.0),
                (LA_S, 0.0),
                (LA_R, 540.0),
                (FX_DELAY, 8.0),
                (FX_DTIME, D_1_8T),
                (FX_REVERB, 19.0),
                (FX_RSIZE, 2.3),
                (SMP_LEVEL, 115.0),
                (GR_JITTER, 12.0),
                (O1_WAVE, TINES),
                (O1_LEVEL, 28.0),
                (AMP_A, 2.0),
                (AMP_D, 435.0),
                (AMP_S, 0.0),
                (AMP_R, 185.0),
                (FLT_CUTOFF, 2150.0),
            ],
            &[(MAC1, LCUT, oct(1.5)), (MAC2, GDENS, oct3(1.2)), (MAC3, GPOS, 40.0), (MAC4, GSIZE, oct3(1.5))],
        ),
        // ------------------------------------------------ textures
        // vinyl dust under a warm chord pad
        hp(
            "Vinyl Bed",
            "Textures",
            "tex:vinyl",
            ["Tone", "Crackle", "Air", "Grit"],
            &[
                (SMP_LEVEL, 15.0),
                (LA_A, 50.0),
                (LA_R, 400.0),
                (O1_WAVE, WARM),
                (O1_LEVEL, 40.0),
                (O2_WAVE, TRI),
                (O2_COARSE, 12.0),
                (O2_LEVEL, 6.0),
                (FLT_CUTOFF, 1600.0),
                (AMP_A, 95.0),
                (AMP_R, 680.0),
                (NOISE_MODE, N_AIR),
                (FX_CHORUS, 14.0),
                (FX_CMODE, JUNO),
                (FX_REVERB, 14.0),
                (HY_TONE, -25.0),
            ],
            &[(MAC1, CUT, oct(2.0)), (MAC2, LLVL, 80.0), (MAC3, NOISE, 25.0), (MAC4, DRIVE, 50.0)],
        ),
        // wind in grains around a band-passed choir wave
        hp(
            "Wind Voices",
            "Textures",
            "tex:wind",
            ["Tone", "Wind", "Voices", "Drift"],
            &[
                (SMP_LEVEL, 23.0),
                (SMP_PLAY, GRAIN),
                (GR_SIZE, 200.0),
                (GR_DENSITY, 10.0),
                (GR_SPRAY, 40.0),
                (GR_SPREAD, 80.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 1800.0),
                (LA_A, 800.0),
                (LA_R, 1400.0),
                (O1_WAVE, CHOIR),
                (O1_LEVEL, 45.0),
                (UNI_VOICES, UNI3),
                (FLT_TYPE, BP),
                (FLT_CUTOFF, 900.0),
                (FLT_RES, 20.0),
                (AMP_A, 900.0),
                (AMP_R, 1100.0),
                (L2_WAVE, W_WANDER),
                (L2_RATE, 0.2),
                (FX_REVERB, 25.0),
                (FX_RSIZE, 3.0),
            ],
            &[
                (LFO2, CUT, oct(1.0)),
                (MAC1, LCUT, oct(2.0)),
                (MAC1, CUT, oct(1.0)),
                (MAC2, LLVL, 60.0),
                (MAC3, L1, 30.0),
                (MAC4, GPOS, 60.0),
            ],
        ),
        // bowed steel in slow grains through a resonant low pass that opens over seconds
        hp(
            "Bowed Steel",
            "Textures",
            "tex:bowed-metal",
            ["Tone", "Motion", "Grain", "Sub"],
            &[
                (SMP_PLAY, GRAIN),
                (GR_SCAN, 20.0),
                (GR_SIZE, 160.0),
                (GR_DENSITY, 16.0),
                (GR_SPRAY, 25.0),
                (GR_SPREAD, 60.0),
                (LF_TYPE, L_LP24),
                (LF_CUTOFF, 900.0),
                (LF_RES, 14.0),
                (LF_ENV, 1.2),
                (MOD_A, 3000.0),
                (MOD_D, 3000.0),
                (MOD_S, 60.0),
                (MOD_R, 3000.0),
                (LA_A, 450.0),
                (LA_R, 1800.0),
                (O1_WAVE, SINE),
                (O1_COARSE, -12.0),
                (O1_LEVEL, 6.0),
                (AMP_A, 1200.0),
                (AMP_R, 3000.0),
                (FX_REVERB, 28.0),
                (FX_RSIZE, 3.5),
            ],
            &[(MAC1, LCUT, oct(2.0)), (MAC2, GPOS, 60.0), (MAC3, GSIZE, oct3(-1.5)), (MAC4, L1, 25.0)],
        ),
        // pitched air scattered across the stereo field over a hollow pad, into a dotted delay
        hp(
            "Air Field",
            "Textures",
            "tex:hollow-air",
            ["Tone", "Tone Pad", "Density", "Drift"],
            &[
                (UNI_VOICES, UNI3),
                (SMP_LEVEL, 25.0),
                (SMP_PLAY, GRAIN),
                (GR_SCAN, 30.0),
                (GR_SIZE, 120.0),
                (GR_DENSITY, 18.0),
                (GR_SPRAY, 50.0),
                (GR_REVERSE, 40.0),
                (GR_SPREAD, 80.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 3500.0),
                (LA_A, 400.0),
                (LA_R, 980.0),
                (O1_WAVE, HOLLOW),
                (O1_LEVEL, 28.0),
                (FLT_CUTOFF, 1600.0),
                (AMP_A, 400.0),
                (AMP_R, 720.0),
                (FX_DELAY, 12.0),
                (FX_DTIME, D_1_8D),
                (FX_DFB, 25.0),
                (FX_REVERB, 18.0),
            ],
            &[(MAC1, LCUT, oct(1.5)), (MAC2, L1, 30.0), (MAC3, GDENS, oct3(1.5)), (MAC4, GPOS, 60.0)],
        ),
        // a dark drone under a resonant ladder saw that wanders
        hp(
            "Dark Matter",
            "Textures",
            "tex:dark-drone",
            ["Tone", "Growl", "Resonance", "Rumble"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 900.0),
                (LA_A, 1500.0),
                (LA_R, 1900.0),
                (O1_WAVE, SAW),
                (O1_COARSE, -12.0),
                (O1_LEVEL, 10.0),
                (FLT_TYPE, LP24),
                (FLT_MODEL, LADDER),
                (FLT_CUTOFF, 500.0),
                (FLT_RES, 30.0),
                (AMP_A, 420.0),
                (AMP_R, 950.0),
                (L2_WAVE, W_WANDER),
                (L2_RATE, 0.1),
                (FX_REVERB, 24.0),
                (FX_RSIZE, 4.0),
            ],
            &[
                (LFO2, CUT, oct(1.2)),
                (MAC1, LCUT, oct(2.0)),
                (MAC1, CUT, oct(1.5)),
                (MAC2, DRIVE, 70.0),
                (MAC3, RES, 40.0),
                (MAC4, LLVL, 60.0),
            ],
        ),
        // ------------------------------------------------ bass
        // a sine bass with a felt hammer's click on top (high passed: the low end stays the sine's)
        hp(
            "Felt Sub",
            "Bass",
            "tex:felt",
            ["Click", "Drive", "Tone", "Body"],
            &[
                (SMP_LEVEL, 22.0),
                (LF_TYPE, L_HP),
                (LF_CUTOFF, 250.0),
                (LA_D, 80.0),
                (LA_S, 0.0),
                (LA_R, 40.0),
                (O1_WAVE, SINE),
                (O1_LEVEL, 70.0),
                (FLT_CUTOFF, 2000.0),
                (AMP_A, 2.0),
                (AMP_D, 900.0),
                (AMP_S, 80.0),
                (AMP_R, 75.0),
                (V_MODE, MONO),
                (O2_LEVEL, 8.0),
                (O2_WAVE, SINE),
                (O2_COARSE, 12.0),
            ],
            &[(MAC1, LLVL, 50.0), (MAC2, DRIVE, 60.0), (MAC3, CUT, oct(2.0)), (MAC4, L1, 25.0)],
        ),
        // a plucked ladder saw with a wood knock (high passed) on the attack
        hp(
            "Wood Bass",
            "Bass",
            "tex:wood",
            ["Tone", "Resonance", "Knock", "Grit"],
            &[
                (SMP_LEVEL, 32.0),
                (LF_TYPE, L_HP),
                (LF_CUTOFF, 300.0),
                (LA_D, 95.0),
                (LA_S, 0.0),
                (LA_R, 45.0),
                (O1_WAVE, SAW),
                (O1_LEVEL, 60.0),
                (FLT_TYPE, LP24),
                (FLT_MODEL, LADDER),
                (FLT_CUTOFF, 300.0),
                (FLT_ENV, 2.6),
                (MOD_A, 1.0),
                (MOD_D, 135.0),
                (MOD_S, 0.0),
                (AMP_A, 1.0),
                (AMP_D, 600.0),
                (AMP_S, 22.0),
                (AMP_R, 88.0),
                (V_MODE, MONO),
                (O2_WAVE, SINE),
                (O2_LEVEL, 20.0),
            ],
            &[(MAC1, CUT, oct(2.0)), (MAC2, RES, 40.0), (MAC3, LLVL, 50.0), (MAC4, DRIVE, 60.0)],
        ),
        // a sine sub that glides, with a breath puff on each note
        hp(
            "Breath Sub",
            "Bass",
            "tex:breath-puff",
            ["Breath", "Drive", "Tone", "Air"],
            &[
                (SMP_LEVEL, 16.0),
                (LF_TYPE, L_BP),
                (LF_CUTOFF, 900.0),
                (LA_D, 115.0),
                (LA_S, 0.0),
                (LA_R, 60.0),
                (O1_WAVE, SINE),
                (O1_LEVEL, 70.0),
                (FLT_CUTOFF, 800.0),
                (AMP_A, 15.0),
                (AMP_S, 90.0),
                (AMP_R, 115.0),
                (NOISE_MODE, N_AIR),
                (V_MODE, LEGATO),
                (V_GLIDE, 60.0),
                (NOISE_LEVEL, 0.0),
            ],
            &[(MAC1, LLVL, 60.0), (MAC2, DRIVE, 60.0), (MAC3, CUT, oct(2.0)), (MAC4, NOISE, 20.0)],
        ),
        // an 808 (a sine that drops into the note) with a glass tap on top
        hp(
            "Glass 808",
            "Bass",
            "tex:glass-tap",
            ["Glass", "Drive", "Tone", "Body"],
            &[
                (SMP_LEVEL, 13.0),
                (LF_TYPE, L_HP),
                (LF_CUTOFF, 600.0),
                (LA_D, 120.0),
                (LA_S, 0.0),
                (LA_R, 55.0),
                (O1_WAVE, SINE),
                (O1_LEVEL, 75.0),
                (FLT_CUTOFF, 1500.0),
                (FLT_DRIVE, 18.0),
                (MOD_A, 0.5),
                (MOD_D, 32.0),
                (MOD_S, 0.0),
                (AMP_A, 1.0),
                (AMP_D, 2450.0),
                (AMP_S, 0.0),
                (AMP_R, 120.0),
                (V_MODE, MONO),
                (O2_WAVE, SINE),
                (O2_COARSE, 12.0),
                (O2_LEVEL, 11.0),
            ],
            &[(MENV, PITCH, st(7.0)), (MAC1, LLVL, 60.0), (MAC2, DRIVE, 50.0), (MAC3, CUT, oct(2.0)), (MAC4, L1, 25.0)],
        ),
        // ------------------------------------------------ leads & winds
        hp(
            "Glass Whistle",
            "Leads & Winds",
            "tex:glass-rim",
            ["Tone", "Sine", "Air", "Ring"],
            &[
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2050.0),
                (LA_A, 38.0),
                (LA_R, 210.0),
                (O1_WAVE, SINE),
                (O1_LEVEL, 14.0),
                (AMP_A, 15.0),
                (AMP_R, 165.0),
                (NOISE_MODE, N_AIR),
                (L1_RATE, 5.0),
                (V_MODE, LEGATO),
                (V_GLIDE, 30.0),
                (FX_DELAY, 11.0),
                (FX_DTIME, D_1_4),
                (FX_REVERB, 16.0),
            ],
            &[(LFO1W, PITCH, st(0.35)), (MAC1, LCUT, oct(1.5)), (MAC2, L1, 30.0), (MAC3, NOISE, 25.0), (MAC4, LLVL, 45.0)],
        ),
        // ------------------------------------------------ fx
        // crystal dust read backwards in octave grains
        hp(
            "Reverse Shimmer",
            "FX",
            "tex:crystal",
            ["Tone", "Density", "Drift", "Size"],
            &[
                (SMP_PLAY, GRAIN),
                (GR_SIZE, 260.0),
                (GR_DENSITY, 14.0),
                (GR_SPRAY, 30.0),
                (GR_PITCH, 12.0),
                (GR_STEPS, OCTAVES),
                (GR_REVERSE, 100.0),
                (GR_SPREAD, 90.0),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 3900.0),
                (LA_A, 1200.0),
                (LA_R, 1850.0),
                (O1_LEVEL, 0.0),
                (FX_DELAY, 13.0),
                (FX_DTIME, D_1_4D),
                (FX_REVERB, 32.0),
                (FX_RSIZE, 3.5),
            ],
            &[(MAC1, LCUT, oct(1.5)), (MAC2, GDENS, oct3(1.2)), (MAC3, GPOS, 60.0), (MAC4, GSIZE, oct3(-1.5))],
        ),
        // a tape pad with hiss; Macro 2 brings in a warm oscillator
        hp(
            "Worn Tape",
            "Pads",
            "tex:tape-pad",
            ["Tone", "Body", "Hiss", "Grit"],
            &[
                (O1_WAVE, WARM),
                (L1_RATE, 0.6),
                (L1_WAVE, W_SINE),
                (LF_TYPE, L_LP12),
                (LF_CUTOFF, 2600.0),
                (LA_A, 160.0),
                (LA_R, 800.0),
                (NOISE_LEVEL, 1.0),
                (NOISE_MODE, N_TAPE),
                (O1_LEVEL, 11.0),
                (AMP_A, 70.0),
                (AMP_R, 500.0),
                (FX_REVERB, 13.0),
            ],
            &[(LFO1, PITCH, st(0.06)), (MAC1, LCUT, oct(2.0)), (MAC2, L1, 30.0), (MAC3, NOISE, 25.0), (MAC4, DRIVE, 60.0)],
        ),
    ]
}

/// One factory preset as the UI and the CLI see it: its layer source, its macro names and its
/// complete parameter set.
#[derive(Clone, Debug, Serialize)]
pub struct HybridPreset {
    pub name: &'static str,
    pub category: &'static str,
    pub instrument: &'static str,
    pub macros: [&'static str; 4],
    pub params: std::collections::BTreeMap<&'static str, f64>,
}

/// The Hybrid's part of the catalog. Its parameters are the synth's (`Catalog.synth.sections`)
/// plus its own `sections` (sample layer, layer filter, layer envelope, granular, sculpt);
/// `base` holds the values a Hybrid starts from where they differ from the synth's defaults
/// ([`HYBRID_BASE`]); `dests` is the first matrix destination only a Hybrid has.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HybridCatalog {
    pub sections: Vec<params::SectionDef>,
    pub base: std::collections::BTreeMap<&'static str, f64>,
    pub categories: &'static [&'static str],
    pub textures: &'static [super::textures::TextureInfo],
    pub texture_groups: &'static [&'static str],
    pub hybrid_dests: usize,
    pub presets: Vec<HybridPreset>,
}

pub fn catalog() -> HybridCatalog {
    HybridCatalog {
        sections: params::layer_sections(),
        base: HYBRID_BASE.iter().map(|&(i, v)| (params::PARAMS[i].id, v as f64)).collect(),
        categories: CATEGORIES,
        textures: super::textures::TEXTURES,
        texture_groups: super::textures::GROUPS,
        hybrid_dests: params::HYBRID_DESTS,
        presets: all()
            .iter()
            .map(|p| HybridPreset {
                name: p.name,
                category: p.category,
                instrument: p.instrument,
                macros: p.macros,
                params: super::rounded_params(&p.patch, true).collect(),
            })
            .collect(),
    }
}

/// A Hybrid state holding preset `name`: its instrument and its full parameter set.
pub fn preset_state(name: &str) -> Option<HybridState> {
    let p = by_name(name)?;
    Some(HybridState {
        instrument: p.instrument.to_owned(),
        sample: None,
        macros: p.macros.iter().map(|m| (*m).to_owned()).collect(),
        synth: SynthState {
            preset: Some(p.name.to_owned()),
            params: super::rounded_params(&p.patch, true).map(|(k, v)| (k.to_owned(), v)).collect(),
            vertex: None,
            pulse: None,
            grove: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_complete_and_named_once() {
        let mut names: Vec<&str> = all().iter().map(|p| p.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all().len(), "duplicate preset names");
        for p in all() {
            assert!(CATEGORIES.contains(&p.category), "{}: category {}", p.name, p.category);
            assert!(p.patch[ix::SMP_LEVEL] > 0.0, "{}: no sample layer", p.name);
            // a preset is a state the ops accept and that resolves back to its patch
            let s = preset_state(p.name).unwrap();
            let back = params::resolve_hybrid(&s);
            for (i, (a, b)) in back.iter().zip(p.patch.iter()).enumerate() {
                assert!((a - b).abs() < 1e-3 * b.abs().max(1.0), "{}: {} {a} != {b}", p.name, params::PARAMS[i].id);
            }
        }
        // every category has a preset
        for c in CATEGORIES {
            assert!(all().iter().any(|p| p.category == *c), "no preset in {c}");
        }
    }
}
