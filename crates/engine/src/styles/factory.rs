//! The factory "Start here" Styles, one per genre (`styles.md`), built only from the suite's own
//! presets and kits: a Pulse kit for the drums, Vertex patches played by Keystone for the bass,
//! the chords and a lead, suite effect presets on their inserts and the master, a Compass
//! Blueprint, a key and the mix targets of a Lens preset. Named by style, never by artist.
//!
//! Also [`auto_macros`]: the 8 Style macros ("Grit", "Swing", "Space", "Darkness", "Bounce",
//! "Width", "Age", "Energy") mapped onto the rows a Style's parts have.

use std::collections::BTreeMap;

use super::{
    capture::{face_macros, groove_of},
    Feel, InsertSound, Instrument, MacroTarget, MixTargets, Part, Role, SongSettings, Spot, Style, StyleMacro, Theory,
};
use crate::dsp::suite::keystone::library;
use crate::dsp::suite::pulse::{genres, presets as ppre};
use crate::dsp::suite::{kstudio, pstudio, studio, vertex, vstudio};
use crate::model::{ChanFunc, ChannelSrc, Fx, FxKind, Project, PulseState, SynthState, VertexState, VOL_UNITY};

/// A melodic part: a Vertex preset, the Keystone genre and part (0 bass, 1 chords, 2 arp,
/// 3 hook) that plays it, its insert effects (kind, preset) and fader.
struct Voice {
    vertex: &'static str,
    keystone: (&'static str, u8),
    fx: &'static [(FxKind, &'static str)],
    vol: f32,
}

struct Def {
    name: &'static str,
    tags: &'static [&'static str],
    notes: &'static str,
    bpm: f64,
    range: (f64, f64),
    feel: Feel,
    /// 0 = C … 11 = B, and the project scale id (1 major, 2 minor, 7 dorian).
    key: u8,
    scale: u32,
    blueprint: &'static str,
    contrast: f32,
    /// A Pulse preset or genre style, and the drums' insert effects.
    drums: (&'static str, &'static [(FxKind, &'static str)]),
    bass: Voice,
    chords: Option<Voice>,
    lead: Option<Voice>,
    master: &'static [(FxKind, &'static str)],
    /// The Lens preset whose targets are the mix targets.
    lens: &'static str,
}

use FxKind::{Carve, Contour, Crest, Expanse, Forge, Grip, Gyre};

const fn v(vertex: &'static str, genre: &'static str, part: u8, fx: &'static [(FxKind, &'static str)], vol: f32) -> Voice {
    Voice { vertex, keystone: (genre, part), fx, vol }
}

const MINOR: u32 = 2;
const DORIAN: u32 = 7;

#[rustfmt::skip]
const DEFS: &[Def] = &[
    Def {
        name: "Rolling Tech House 126", tags: &["tech house", "club"], bpm: 126.0, range: (124.0, 128.0), feel: Feel::Straight,
        notes: "One rolling 16th groove under a talking bass and short stabs. Grit and Bounce are the first knobs to reach for.",
        key: 9, scale: MINOR, blueprint: "tech-house-roller", contrast: 0.5,
        drums: ("Bermondsey Roll", &[(Grip, "Drum Bus Glue")]),
        bass: v("Rolling Tech Bass", "Rolling tech house", 0, &[(Forge, "Roller Weight"), (Carve, "Roller Bass Shape")], 0.74),
        chords: Some(v("Tech Piano Stab", "Rolling tech house", 1, &[(Expanse, "Stab Throw 1/8")], 0.62)),
        lead: Some(v("Talk Stab", "Bass-led UK tech house", 3, &[(Contour, "Talk Filter")], 0.58)),
        master: &[(Crest, "Club Master")], lens: "Club Ready",
    },
    Def {
        name: "Swung Minimal 130", tags: &["minimal", "rominimal"], bpm: 130.0, range: (126.0, 132.0), feel: Feel::Shuffle,
        notes: "Clicky swung drums, a dubby snaking bass and long loops that shift slowly. Less is more: Age and Swing first.",
        key: 2, scale: MINOR, blueprint: "minimal-extended", contrast: 0.35,
        drums: ("Dust & Swing", &[(Forge, "Shuffle Grit")]),
        bass: v("Smoke Rollers", "Rominimal", 0, &[(Forge, "Groove Bump")], 0.74),
        chords: Some(v("Dub Chord", "Minimal", 1, &[(Expanse, "Warehouse Dub Stab")], 0.58)),
        lead: Some(v("Minimal Ping", "Microhouse", 2, &[(Expanse, "Groove Plate Short")], 0.52)),
        master: &[(Crest, "Groove Master")], lens: "Club Ready",
    },
    Def {
        name: "Two-Step Garage 132", tags: &["ukg", "garage", "2-step"], bpm: 132.0, range: (130.0, 135.0), feel: Feel::Shuffle,
        notes: "Skippy 2-step drums with selective swing, a wobbling sub bass and soul organ chords with garage echo skips.",
        key: 5, scale: MINOR, blueprint: "ukg", contrast: 0.55,
        drums: ("Two-Step Pirate", &[(Grip, "Shuffle Hats Forward")]),
        bass: v("Two-Step Wobble", "UKG 2-step", 0, &[(Forge, "Garage Reese Glide"), (Gyre, "Bass Mono 120 Hz")], 0.74),
        chords: Some(v("Sunday Organ Stab", "UKG 2-step", 1, &[(Gyre, "Organ Phase 2-Step"), (Expanse, "Garage Skip")], 0.6)),
        lead: Some(v("Skip Stab", "UKG 2-step", 3, &[(Contour, "Two-Step Skip")], 0.54)),
        master: &[(Crest, "Garage Shine")], lens: "Club Ready",
    },
    Def {
        name: "Speed Garage Organ", tags: &["speed garage", "garage"], bpm: 134.0, range: (130.0, 136.0), feel: Feel::Shuffle,
        notes: "4x4 garage with shuffled 16ths and a barking organ bass. Grit opens the bark, Space the spring.",
        key: 7, scale: MINOR, blueprint: "ukg", contrast: 0.55,
        drums: ("Northern Organ Drums", &[]),
        bass: v("Organ Pressure", "Speed garage", 0, &[(Forge, "Organ Bark"), (Carve, "Organ Bark Focus")], 0.74),
        chords: Some(v("Niche Organ", "Speed garage", 1, &[(Expanse, "Organ Spring Splash")], 0.58)),
        lead: None,
        master: &[(Crest, "Garage Shine")], lens: "Club Ready",
    },
    Def {
        name: "Bassline Pressure", tags: &["bassline", "niche"], bpm: 138.0, range: (135.0, 142.0), feel: Feel::Shuffle,
        notes: "Pumping 4x4 under a talking wob bass that carries the tune. The bass is the lead: Grit and Energy drive it.",
        key: 4, scale: MINOR, blueprint: "bassline", contrast: 0.6,
        drums: ("Bassline Pressure", &[]),
        bass: v("Wob Talker", "Bassline", 0, &[(Forge, "Bassline Wobble"), (Contour, "Bassline Step Filter")], 0.76),
        chords: Some(v("Sunday Organ Stab", "Bassline", 1, &[(Expanse, "Organ Spring Splash")], 0.56)),
        lead: None,
        master: &[(Crest, "Loud and Gritty")], lens: "Club Ready",
    },
    Def {
        name: "Bass House Growl", tags: &["bass house"], bpm: 126.0, range: (124.0, 128.0), feel: Feel::Straight,
        notes: "A growling off-beat bass over rolling house drums, stabs answering it. Grit and Darkness shape the growl.",
        key: 7, scale: MINOR, blueprint: "bass-house", contrast: 0.6,
        drums: ("Bass house", &[(Grip, "Drum Bus Glue")]),
        bass: v("Growl Tech Bass", "Bass house", 0, &[(Forge, "Growl Throat"), (Carve, "Growl Resonance Smoother")], 0.74),
        chords: Some(v("Fat Stab", "Bass house", 1, &[(Expanse, "Stab Throw 1/8")], 0.58)),
        lead: None,
        master: &[(Crest, "Big Room Bass Master")], lens: "Club Ready",
    },
    Def {
        name: "Afro Latin Tech 124", tags: &["afro", "latin", "tech house"], bpm: 124.0, range: (122.0, 126.0), feel: Feel::Straight,
        notes: "A samba push over four-to-the-floor, percussion-led, an anticipated bass and plucked hooks.",
        key: 9, scale: MINOR, blueprint: "afro-latin-tech", contrast: 0.45,
        drums: ("Samba Under House", &[(Expanse, "Percussion Air")]),
        bass: v("Round Pluck Bass", "Latin and Brazilian tech house", 0, &[(Forge, "Groove Bump")], 0.74),
        chords: Some(v("Kalimba Glass", "Afro and percussive tech house", 1, &[(Expanse, "Groove Plate Short")], 0.56)),
        lead: Some(v("Kora Pluck", "Afro and percussive tech house", 3, &[(Expanse, "Stab Throw 1/8")], 0.52)),
        master: &[(Crest, "Groove Master")], lens: "Club Ready",
    },
    Def {
        name: "Amapiano Log 113", tags: &["amapiano"], bpm: 113.0, range: (110.0, 115.0), feel: Feel::Shuffle,
        notes: "Shakers and a walking log drum under jazzy keys. Bounce moves the log, Space opens the keys.",
        key: 5, scale: DORIAN, blueprint: "amapiano", contrast: 0.4,
        drums: ("Log and Shaker 113", &[]),
        bass: v("Log Drum", "Amapiano", 0, &[(Forge, "Roller Weight")], 0.74),
        chords: Some(v("Yanos Keys", "Amapiano", 1, &[(Expanse, "Groove Plate Short")], 0.58)),
        lead: None,
        master: &[(Crest, "Groove Master")], lens: "Club Ready",
    },
    Def {
        name: "Acid Warehouse 132", tags: &["acid", "techno"], bpm: 132.0, range: (128.0, 136.0), feel: Feel::Straight,
        notes: "A squelching acid line with slide and accent over a machine-room kit, pedal grit and a dotted echo.",
        key: 9, scale: MINOR, blueprint: "acid", contrast: 0.55,
        drums: ("Acid Machine Room", &[]),
        bass: v("Warehouse Acid", "Acid house", 0, &[(Forge, "Acid Pedal"), (Expanse, "Acid Echo Dotted")], 0.72),
        chords: Some(v("Dub Techno Chord", "Acid techno", 1, &[(Expanse, "Warehouse Dub Stab")], 0.54)),
        lead: None,
        master: &[(Forge, "Acid Bus Tape"), (Crest, "Club Master")], lens: "Club Ready",
    },
    Def {
        name: "Melodic Wash 122", tags: &["melodic house"], bpm: 122.0, range: (118.0, 124.0), feel: Feel::Straight,
        notes: "Soft drums under a warm bass, wide pads and an arp that washes into long reverbs.",
        key: 2, scale: MINOR, blueprint: "melodic-house", contrast: 0.55,
        drums: ("Melodic house", &[(Grip, "Drum Bus Glue")]),
        bass: v("Velour Bass", "Melodic house", 0, &[(Carve, "Sub Clean Split")], 0.72),
        chords: Some(v("Sunday Pad", "Melodic house", 1, &[(Expanse, "Swell Bed")], 0.58)),
        lead: Some(v("Afterglow Arp", "Melodic house", 2, &[(Expanse, "Halo Rise")], 0.54)),
        master: &[(Crest, "Wide and Open")], lens: "Stream Check",
    },
    Def {
        name: "Riddim Weight 140", tags: &["riddim", "dubstep"], bpm: 140.0, range: (138.0, 150.0), feel: Feel::Halftime,
        notes: "Half-time weight, a chewed square riddim bass on gated 16ths, and space between the hits.",
        key: 5, scale: MINOR, blueprint: "dubstep", contrast: 0.7,
        drums: ("Halftime Weight", &[]),
        bass: v("Gesture Riddim", "Riddim", 0, &[(Forge, "Riddim Chew"), (Contour, "Riddim Gate 1/16")], 0.76),
        chords: None,
        lead: Some(v("Riddim Square", "Riddim", 3, &[(Expanse, "Riddim Reverse Swell")], 0.52)),
        master: &[(Crest, "Loud and Gritty")], lens: "Club Ready",
    },
    Def {
        name: "Jungle Roller 174", tags: &["jungle", "drum and bass"], bpm: 174.0, range: (170.0, 176.0), feel: Feel::Straight,
        notes: "A cut-up break rolling over a deep sub and liquid pads. Energy and Space carry the roll.",
        key: 9, scale: MINOR, blueprint: "dnb", contrast: 0.6,
        drums: ("Jungle Cutup", &[]),
        bass: v("Jungle Sub", "Jungle", 0, &[(Gyre, "Bass Mono 120 Hz")], 0.76),
        chords: Some(v("Liquid Pad", "Liquid drum and bass", 1, &[(Expanse, "Swell Bed")], 0.56)),
        lead: None,
        master: &[(Crest, "Club Master")], lens: "Club Ready",
    },
    Def {
        name: "Hard Rumble 155", tags: &["hard techno"], bpm: 155.0, range: (150.0, 160.0), feel: Feel::Straight,
        notes: "A distorted kick with the rumble under it, off-beat hats and an iron stab. Grit and Darkness first.",
        key: 5, scale: MINOR, blueprint: "hard-techno", contrast: 0.6,
        drums: ("Rumble Room 155", &[(Forge, "Kick Distort Chain")]),
        bass: v("Diode Rumble", "Hard techno with rumble", 0, &[(Forge, "Rumble Grit")], 0.68),
        chords: None,
        lead: Some(v("Iron Stab", "Hard techno with rumble", 3, &[(Expanse, "Warehouse Dub Stab")], 0.54)),
        master: &[(Crest, "Loud and Gritty")], lens: "Club Ready",
    },
    Def {
        name: "Trance Gate 138", tags: &["trance"], bpm: 138.0, range: (136.0, 140.0), feel: Feel::Straight,
        notes: "Gated supersaws, a rolling off-beat bass and a pluck arp, built for long builds.",
        key: 9, scale: MINOR, blueprint: "trance", contrast: 0.7,
        drums: ("Gate Floor 138", &[]),
        bass: v("Arp Bass Pulse", "Uplifting trance", 0, &[(Carve, "Sub Clean Split")], 0.72),
        chords: Some(v("Gate Supersaw", "Uplifting trance", 1, &[(Contour, "Pad Gate Soft"), (Expanse, "Halo Rise")], 0.58)),
        lead: Some(v("Trance Pluck Lead", "Uplifting trance", 2, &[(Expanse, "Stab Throw 1/8")], 0.54)),
        master: &[(Crest, "Wide and Open")], lens: "Club Ready",
    },
    Def {
        name: "Jersey Bounce 140", tags: &["jersey club"], bpm: 140.0, range: (136.0, 145.0), feel: Feel::Straight,
        notes: "Bouncing triplet kicks, a gliding 808 and plastic stabs. Bounce is the knob.",
        key: 2, scale: MINOR, blueprint: "jersey-club", contrast: 0.55,
        drums: ("Jersey Bounce 140", &[]),
        bass: v("Warm 808 Glide", "Jersey club", 0, &[(Forge, "Roller Weight")], 0.74),
        chords: Some(v("Plastic Stab", "Jersey club", 1, &[(Expanse, "Stab Throw 1/8")], 0.56)),
        lead: None,
        master: &[(Crest, "Club Master")], lens: "Club Ready",
    },
];

/// The factory Styles' names, in browser order.
pub fn names() -> Vec<&'static str> {
    DEFS.iter().map(|d| d.name).collect()
}

/// Every factory Style.
pub fn all() -> Vec<Style> {
    DEFS.iter().filter_map(|d| build(d).ok()).collect()
}

/// A factory Style by name (case ignored).
pub fn find(name: &str) -> Option<Style> {
    DEFS.iter().find(|d| d.name.eq_ignore_ascii_case(name.trim())).and_then(|d| build(d).ok())
}

/// Each factory Style built, or why it could not be (a preset that went missing): for the tests.
pub fn check_all() -> Vec<(&'static str, Result<Style, String>)> {
    DEFS.iter().map(|d| (d.name, build(d))).collect()
}

fn suite_fx(kind: FxKind, preset: &str, bpm: f64) -> Result<Fx, String> {
    let i = studio::suite_presets(kind)
        .iter()
        .position(|p| p.name == preset)
        .ok_or(format!("{} has no preset {preset}", crate::catalog::type_name(kind)))?;
    let mut fx = crate::catalog::new_fx(0, kind, bpm);
    if !crate::catalog::load_preset(&mut fx, i, bpm) {
        return Err(format!("{preset} does not load"));
    }
    Ok(fx)
}

fn chain(fx: &[(FxKind, &str)], bpm: f64) -> Result<Option<InsertSound>, String> {
    if fx.is_empty() {
        return Ok(None);
    }
    let fx = fx.iter().map(|(k, p)| suite_fx(*k, p, bpm)).collect::<Result<Vec<_>, _>>()?;
    Ok(Some(InsertSound { fx, vol: VOL_UNITY, pan: 0.0, width: 1.0, eq: Default::default(), fx_only: false }))
}

fn pulse_state(name: &str, key: u8) -> Result<PulseState, String> {
    let mut s = PulseState::default();
    if let Some(i) = ppre::PRESETS.iter().position(|p| p.name == name) {
        if pstudio::load_preset(&mut s, i) {
            return Ok(s);
        }
    }
    let gi = genres::style_index(name).ok_or(format!("Pulse has no kit or style {name}"))?;
    if !pstudio::load_style(&mut s, gi, 0, Some(key)) {
        return Err(format!("Pulse style {name} does not load"));
    }
    Ok(s)
}

fn vertex_state(name: &str) -> Result<VertexState, String> {
    let i = vertex::presets::list().position(|p| p.preset.name == name).ok_or(format!("Vertex has no preset {name}"))?;
    let mut s = VertexState::default();
    if !vstudio::load_preset(&mut s, i) {
        return Err(format!("Vertex preset {name} does not load"));
    }
    Ok(s)
}

fn voice_part(role: Role, voice: &Voice, song: &Project) -> Result<Part, String> {
    let vs = vertex_state(voice.vertex)?;
    let gi = library::find(voice.keystone.0).ok_or(format!("Keystone has no style {}", voice.keystone.0))?;
    let keystone = kstudio::style_state(gi, voice.keystone.1, 0, song);
    let inst = Instrument {
        src: ChannelSrc::Synth { synth: SynthState { vertex: Some(vs), ..SynthState::default() } },
        vol: voice.vol,
        pan: 0.0,
        root: 60,
        func: ChanFunc::default(),
    };
    Ok(Part {
        key: role.id().into(),
        role,
        name: format!("{} ({})", role.label(), voice.vertex),
        macros: face_macros(&inst),
        instrument: Some(inst),
        keystone: Some(keystone),
        insert: chain(voice.fx, song.bpm)?,
    })
}

fn build(d: &Def) -> Result<Style, String> {
    let mut song = Project::empty();
    song.key = Some(d.key);
    song.scale = d.scale;
    song.bpm = d.bpm;
    let mut s = Style::new(d.name);
    s.notes = d.notes.into();
    s.tags = std::iter::once("Start here").chain(d.tags.iter().copied()).map(String::from).collect();
    let drums = Instrument {
        src: ChannelSrc::Synth { synth: SynthState { pulse: Some(pulse_state(d.drums.0, d.key)?), ..SynthState::default() } },
        vol: VOL_UNITY,
        pan: 0.0,
        root: 60,
        func: ChanFunc::default(),
    };
    s.parts.push(Part {
        key: "drums".into(),
        role: Role::Drums,
        name: format!("Drums ({})", d.drums.0),
        macros: face_macros(&drums),
        instrument: Some(drums),
        keystone: None,
        insert: chain(d.drums.1, d.bpm)?,
    });
    s.parts.push(voice_part(Role::Bass, &d.bass, &song)?);
    if let Some(c) = &d.chords {
        s.parts.push(voice_part(Role::Chords, c, &song)?);
    }
    if let Some(l) = &d.lead {
        s.parts.push(voice_part(Role::Lead, l, &song)?);
    }
    let lens = suite_fx(FxKind::Lens, d.lens, d.bpm)?;
    let mix = MixTargets::of_lens(&lens);
    let mut master = chain(d.master, d.bpm)?.unwrap_or(InsertSound {
        fx: Vec::new(),
        vol: VOL_UNITY,
        pan: 0.0,
        width: 1.0,
        eq: Default::default(),
        fx_only: false,
    });
    master.fx.push(lens);
    s.parts.push(Part {
        key: "master".into(),
        role: Role::Master,
        name: "Master".into(),
        instrument: None,
        keystone: None,
        insert: Some(master),
        macros: Vec::new(),
    });
    let mut groove = groove_of(&s.parts);
    groove.template = Some(d.drums.0.to_string());
    s.groove = Some(groove);
    s.theory = Some(Theory { key: Some(d.key), scale: d.scale });
    s.song = Some(SongSettings {
        bpm: d.bpm,
        bpm_lo: d.range.0,
        bpm_hi: d.range.1,
        feel: d.feel,
        blueprint: Some(d.blueprint.into()),
        contrast: d.contrast,
        moves: BTreeMap::new(),
    });
    s.mix = Some(mix);
    s.macros = auto_macros(&s);
    s.check()?;
    Ok(s)
}

// ------------------------------------------------------------------ Style macros

/// What one macro target picks: the parts it fits and the spot in each, with its range.
type Pick = fn(&Part) -> Vec<(Spot, f64, f64)>;

fn kind(p: &Part) -> &'static str {
    p.instrument.as_ref().map_or("", Instrument::kind)
}

fn melodic(p: &Part) -> bool {
    matches!(p.role, Role::Bass | Role::Chords | Role::Lead)
}

fn upper(p: &Part) -> bool {
    matches!(p.role, Role::Chords | Role::Lead)
}

fn fx_spots(p: &Part, kind: FxKind, row: &str, lo: f64, hi: f64) -> Vec<(Spot, f64, f64)> {
    p.insert
        .iter()
        .flat_map(|m| m.fx.iter().enumerate())
        .filter(|(_, f)| f.kind == kind)
        .map(|(index, _)| (Spot::Fx { index, row: row.into() }, lo, hi))
        .collect()
}

fn inst(row: &str, lo: f64, hi: f64) -> Vec<(Spot, f64, f64)> {
    vec![(Spot::Inst { row: row.into() }, lo, hi)]
}

fn ks(row: &str, lo: f64, hi: f64) -> Vec<(Spot, f64, f64)> {
    vec![(Spot::Keystone { row: row.into() }, lo, hi)]
}

/// The 8 Style macros and what each moves (`styles.md`): picks run over every part.
const MACROS: [(&str, &[Pick]); 8] = [
    (
        "Grit",
        &[
            |p| if kind(p) == "pulse" { inst("drive", 0.0, 60.0) } else { vec![] },
            |p| if kind(p) == "vertex" && matches!(p.role, Role::Bass | Role::Lead) { inst("dirt", 0.0, 60.0) } else { vec![] },
        ],
    ),
    (
        "Swing",
        &[
            |p| if kind(p) == "pulse" { inst("swing", 0.0, 40.0) } else { vec![] },
            |p| if p.keystone.is_some() { ks("swing", 50.0, 66.0) } else { vec![] },
        ],
    ),
    (
        "Space",
        &[
            |p| if kind(p) == "vertex" && upper(p) { inst("space", 0.0, 70.0) } else { vec![] },
            |p| fx_spots(p, FxKind::Expanse, "mix", 5.0, 55.0),
        ],
    ),
    (
        "Darkness",
        &[
            |p| if kind(p) == "vertex" && melodic(p) { inst("cutoff", 100.0, 35.0) } else { vec![] },
            |p| if kind(p) == "pulse" { inst("tone", 0.0, -60.0) } else { vec![] },
        ],
    ),
    (
        "Bounce",
        &[
            |p| if kind(p) == "pulse" { inst("ghosts", 0.0, 60.0) } else { vec![] },
            |p| if p.keystone.is_some() && matches!(p.role, Role::Bass | Role::Chords) { ks("feel", 0.0, 1.0) } else { vec![] },
        ],
    ),
    (
        "Width",
        &[
            |p| if kind(p) == "vertex" && upper(p) { inst("spread", 0.0, 100.0) } else { vec![] },
            |p| if upper(p) && p.insert.is_some() { vec![(Spot::InsertWidth, 1.0, 1.6)] } else { vec![] },
        ],
    ),
    (
        "Age",
        &[
            |p| if kind(p) == "pulse" { inst("life", 0.0, 60.0) } else { vec![] },
            |p| if kind(p) == "vertex" && upper(p) { inst("motion", 0.0, 60.0) } else { vec![] },
        ],
    ),
    (
        "Energy",
        &[
            |p| if kind(p) == "pulse" { inst("punch", 30.0, 90.0) } else { vec![] },
            |p| if p.keystone.is_some() && melodic(p) { [ks("energy", 0.3, 1.0), ks("density", 0.3, 1.0)].concat() } else { vec![] },
        ],
    ),
];

/// The Style macros a Style's parts allow: each of the 8 that finds a row to move, every target
/// ranged so the knob's starting point is where the song already is (the first target sets the
/// starting point, the others are centred on their own values there).
pub fn auto_macros(style: &Style) -> Vec<StyleMacro> {
    let mut out = Vec::new();
    for (name, picks) in MACROS {
        let mut raw: Vec<(String, Spot, f64, f64, f64)> = Vec::new();
        for part in &style.parts {
            for pick in picks {
                for (spot, lo, hi) in pick(part) {
                    if let Some(cur) = super::apply::spot_value(part, &spot) {
                        raw.push((part.key.clone(), spot, lo, hi, cur));
                    }
                }
            }
        }
        let Some(first) = raw.first() else { continue };
        let k0 = super::apply::macro_knob(first.2, first.3, first.4);
        let targets = raw
            .into_iter()
            .map(|(part, spot, lo, hi, cur)| {
                let w = hi - lo;
                let min = cur - f64::from(k0) * w;
                MacroTarget { part, spot, min, max: min + w }
            })
            .collect();
        out.push(StyleMacro { name: name.into(), value: k0, targets });
    }
    out.truncate(super::MAX_MACROS);
    out
}
