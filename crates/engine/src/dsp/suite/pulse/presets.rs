//! Pulse's factory presets (pulse.md §8): original kits and grooves named by style, none claims
//! an artist's patch. A kit preset starts from a genre style's curated kit and its groove bank
//! ([`super::genres`]) and adds its own overrides; Kick-mode presets and the Init Kit start from
//! the table's defaults. Lane ids follow the genre kit's roles: `l1` kick, `l2` clap, `l3`
//! snare, `l4` closed hat, `l5` open hat, `l6` ride, `l7` tom, `l8` shaker, `l9` rim, `l10` bell,
//! `l11` hand, `l12` jingle, `l13` crash, `l14` perc, `l15` bass, `l16` FX.

use super::super::kit::{self, SuitePreset};
use super::genres::{groove_bank, kit_values, style_index};
use super::params::{self as pr, COUNT};
use super::pattern::PatternBank;

const fn p(name: &'static str, tags: &'static [&'static str], start_here: bool, values: &'static [(&'static str, f32)]) -> SuitePreset {
    SuitePreset { name, tags, start_here, values }
}

#[rustfmt::skip]
pub const PRESETS: &[SuitePreset] = &[
    // rolling tech house
    p("Up the Warehouse", &["Start here", "tech house"], true, &[]),
    p("Bermondsey Roll", &["Start here", "tech house"], true, &[("ghosts", 40.0), ("l11.voice", 13.0), ("l11.level", -10.0), ("l9.level", -12.0), ("pattern", 1.0)]),
    p("Low Ceiling", &["tech house"], false, &[("tail", 85.0), ("k.decay", 900.0), ("pattern", 2.0)]),
    // minimal
    p("Dust & Swing", &["Start here", "minimal"], true, &[("swing", 35.0), ("l2.send_a", 60.0), ("l14.crush", 40.0)]),
    // UKG / 2-step
    p("Two-Step Pirate", &["Start here", "ukg"], true, &[]),
    p("Selective Shuffle", &["ukg"], false, &[("swing", 30.0), ("ghosts", 45.0), ("sw_perc", 0.0)]),
    p("Late Night 2-Step", &["ukg"], false, &[("life", 30.0), ("swing", 25.0), ("tone", -15.0)]),
    // speed garage / bassline
    p("Northern Organ Drums", &["speed garage"], false, &[("tail", 25.0), ("k.decay", 220.0)]),
    p("Bassline Pressure", &["Start here", "bassline"], true, &[("pump", 25.0)]),
    // dubstep
    p("Halftime Weight", &["Start here", "dubstep"], true, &[("l3.b_voice", 5.0), ("l3.b_level", -8.0)]),
    // melodic / sample-built house
    p("Table Tap House", &["house"], false, &[("l1.b_voice", 7.0), ("l1.b_level", -12.0), ("life", 25.0)]),
    // classic machines
    p("Boom Room", &["Start here", "classic"], true, &[("l1.voice", 1.0)]),
    p("Thump Room", &["Start here", "classic"], true, &[("l1.voice", 2.0)]),
    // Kick mode
    p("Tuned Sub Kick", &["Start here", "kick"], true, &[("mode", 1.0), ("k.sub", 80.0), ("k.click", 20.0), ("k.decay", 700.0)]),
    p("Clicky House Kick", &["kick"], false, &[("mode", 1.0), ("k.click", 85.0), ("k.decay", 300.0), ("punch", 75.0)]),
    p("808 Glide Bass", &["Start here", "kick", "bass"], true, &[("mode", 1.0), ("k.bassvoice", 1.0), ("k.glide", 120.0), ("k.legato", 1.0), ("tail", 80.0)]),
    // Perform
    p("Pad Session", &["perform"], false, &[("mode", 2.0), ("perf_rate", 4.0)]),
    // Added Dec 16 (signatures.md)
    p("Acid Machine Room", &["acid"], false, &[("aw_4", 40.0)]),
    p("Samba Under House", &["latin", "tech house"], false, &[("l11.voice", 13.0), ("l14.voice", 7.0), ("l16.voice", 14.0), ("l16.level", -14.0)]),
    p("Afro Ritual 124", &["afro", "tech house"], false, &[]),
    p("Baile Bounce Tech", &["latin", "tech house"], false, &[("pump", 20.0)]),
    p("Log and Shaker 113", &["Start here", "amapiano"], true, &[]),
    p("Jersey Bounce 140", &["jersey club"], false, &[]),
    p("Rumble Room 155", &["Start here", "techno"], true, &[("k.rumble", 60.0), ("l1.voice", 2.0)]),
    p("Two-Step 174", &["dnb"], false, &[]),
    p("Jungle Cutup", &["dnb", "jungle"], false, &[("life", 25.0)]),
    p("Gate Floor 138", &["trance"], false, &[("fill_every", 2.0)]),
    p("Click Beads", &["minimal"], false, &[("l14.decay", 0.4)]),
    p("Init Kit", &["Start here", "init"], true, &[]),
];

/// The genre style each kit preset starts from (presets not listed start from the defaults).
const BASES: &[(&str, &str)] = &[
    ("Up the Warehouse", "Rolling tech house"),
    ("Bermondsey Roll", "Rolling tech house"),
    ("Low Ceiling", "Rolling tech house"),
    ("Dust & Swing", "Minimal"),
    ("Two-Step Pirate", "UKG 2-step"),
    ("Selective Shuffle", "UKG 2-step"),
    ("Late Night 2-Step", "UKG 2-step"),
    ("Northern Organ Drums", "Speed garage"),
    ("Bassline Pressure", "Bassline"),
    ("Halftime Weight", "Dubstep"),
    ("Table Tap House", "Deep house"),
    ("Boom Room", "Baltimore club"),
    ("Thump Room", "Classic Chicago house"),
    ("Acid Machine Room", "Acid house"),
    ("Samba Under House", "Latin tech house (samba)"),
    ("Afro Ritual 124", "Afro tech house"),
    ("Baile Bounce Tech", "Baile funk"),
    ("Log and Shaker 113", "Amapiano"),
    ("Jersey Bounce 140", "Jersey club"),
    ("Rumble Room 155", "Hard techno with rumble"),
    ("Two-Step 174", "Rolling drum and bass"),
    ("Jungle Cutup", "Jungle"),
    ("Gate Floor 138", "Uplifting trance"),
    ("Click Beads", "Rominimal"),
];

pub fn find(name: &str) -> Option<&'static SuitePreset> {
    PRESETS.iter().find(|p| p.name == name)
}

/// The genre style (index into [`super::genres::STYLES`]) a preset starts from.
pub fn base_style(name: &str) -> Option<usize> {
    BASES.iter().find(|b| b.0 == name).and_then(|b| style_index(b.1))
}

/// Every value of a preset: its base style's curated kit (or the defaults), then its overrides.
/// Errors on an unknown id or an out-of-range value. Off the audio thread.
pub fn values(p: &SuitePreset) -> Result<Vec<f32>, String> {
    let defs = pr::params();
    let mut out = vec![0.0f32; COUNT];
    kit::preset_values(defs, p, &mut out)?;
    if let Some(si) = base_style(p.name) {
        out = kit_values(si, 0, None);
        for (id, v) in p.values {
            let i = kit::index_of(defs, id).ok_or_else(|| format!("preset {}: unknown parameter {id}", p.name))?;
            out[i] = kit::sanitize_one(&defs[i], *v);
        }
    }
    Ok(out)
}

/// A preset's patterns: its base style's groove bank (A–D = Main, Busy, Sparse, Fill), or an
/// empty bank.
pub fn pattern_for(name: &str) -> PatternBank {
    base_style(name).map(groove_bank).unwrap_or_default()
}
