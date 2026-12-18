//! The genre pattern library: basslines, chord parts, arps (and hooks) for every genre and
//! subgenre in the plan's list, generated from one compact row per style and Keystone's own
//! seeded generators, in any key, and exported as standard .mid files ([`super::midi`]).
//!
//! Each row names a tempo, a scale, a progression palette, a bass style, a chord play style, an
//! arp setting, a groove (swing or template) and the kick figure the bass plays around; the
//! pattern is then *printed* by the live engine ([`super::Keystone::print`]), so what the
//! library writes is exactly what Keystone plays with that style loaded. Rows carry style names
//! only (never an artist's), and no pattern is copied from a record: they are written from
//! genre convention (house bass on the off-beat, garage's 2-step shuffle, deep house 7ths and
//! 9ths, amapiano's gliding log-drum bass, dembow's 3-3-2...). Drum grooves live in Pulse.
//! Everything here runs off the audio thread.

use super::midi;
use super::params::{idx, N, TABLE};
use super::plan::PlanInput;
use super::styles::{arp, bass, play, prog};
use super::theory::{Key, DOR, HMIN, MAJ, MIN, PHR};
use super::{Keystone, PatNote};
use crate::dsp::suite::kit;

/// Kick figures (bit i = 16th i of a bar).
pub mod kick {
    pub const FOUR: u16 = 0x1111;
    pub const TWO_STEP: u16 = 0x0401;
    pub const HALF: u16 = 0x0001;
    pub const TRAP: u16 = 0x0481;
    pub const DRILL: u16 = 0x0841;
    pub const JERSEY: u16 = 0x1449;
    pub const BALTIMORE: u16 = 0x1149;
    pub const GQOM: u16 = 0x0449;
    pub const THREE_STEP: u16 = 0x1041;
    pub const BAILE: u16 = 0x2449;
    pub const FOOTWORK: u16 = 0x4949;
    pub const DNB: u16 = 0x0401;
    pub const ROMINIMAL: u16 = 0x1191;
}

/// One style of the library.
#[derive(Clone, Copy, Debug)]
pub struct Genre {
    pub name: &'static str,
    pub family: &'static str,
    pub bpm: f32,
    /// theory scale index.
    pub scale: usize,
    /// styles::PALETTES index.
    pub prog: usize,
    /// styles::BASS index.
    pub bass: usize,
    /// styles::PLAY index.
    pub play: usize,
    /// (styles::ARP_ORDERS index, styles::ARP_RATES index, octaves)
    pub arp: (usize, usize, u8),
    /// Swing % (50 straight); a template (styles::TEMPLATES index, 0 none) wins over it.
    pub swing: f32,
    pub template: usize,
    pub complexity: f32,
    pub density: f32,
    pub kick: u16,
}

#[allow(clippy::too_many_arguments)]
const fn g(
    name: &'static str,
    family: &'static str,
    bpm: f32,
    scale: usize,
    prog: usize,
    bass: usize,
    play: usize,
    arp: (usize, usize, u8),
    swing: f32,
    template: usize,
    complexity: f32,
    density: f32,
    kick: u16,
) -> Genre {
    Genre { name, family, bpm, scale, prog, bass, play, arp, swing, template, complexity, density, kick }
}

const A16: usize = 4;
const A8: usize = 1;
const A8T: usize = 2;
const A32: usize = 7;
const A16T: usize = 5;
const SAMBA: usize = 5;
const LAID: usize = 7;
const GARAGE: usize = 4;
const AFRO: usize = 8;

pub const GENRES: [Genre; 72] = [
    // House
    g(
        "Chicago house",
        "House",
        124.0,
        DOR,
        prog::DORIAN_GROOVE,
        bass::OFFBEAT,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 1),
        54.0,
        0,
        0.35,
        0.6,
        kick::FOUR,
    ),
    g(
        "Deep house",
        "House",
        122.0,
        MIN,
        prog::DEEP_SWAY,
        bass::DEEP_WALK,
        play::OFFBEAT_STAB,
        (arp::UP, A8, 2),
        56.0,
        0,
        0.5,
        0.55,
        kick::FOUR,
    ),
    g(
        "Soulful house",
        "House",
        124.0,
        MAJ,
        prog::SOULFUL,
        bass::DEEP_WALK,
        play::GOSPEL_PUSH,
        (arp::UP_DOWN, A16, 2),
        54.0,
        0,
        0.55,
        0.6,
        kick::FOUR,
    ),
    g(
        "Jackin' house",
        "House",
        126.0,
        MIN,
        prog::MINOR_VAMP,
        bass::OCTAVE_BOUNCE,
        play::FUNK_CHOP,
        (arp::UP, A16, 1),
        58.0,
        0,
        0.35,
        0.65,
        kick::FOUR,
    ),
    g(
        "Piano house",
        "House",
        124.0,
        MAJ,
        prog::PIANO_ANTHEM,
        bass::OFFBEAT,
        play::PIANO_BOUNCE,
        (arp::UP_DOWN, A16, 2),
        52.0,
        0,
        0.35,
        0.6,
        kick::FOUR,
    ),
    g(
        "Vocal house",
        "House",
        124.0,
        MAJ,
        prog::SAD_LIFT,
        bass::OFFBEAT,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 2),
        52.0,
        0,
        0.4,
        0.6,
        kick::FOUR,
    ),
    g(
        "Disco and nu-disco",
        "House",
        118.0,
        MAJ,
        prog::DISCO,
        bass::DISCO_WALK,
        play::FUNK_CHOP,
        (arp::UP, A16, 2),
        54.0,
        0,
        0.5,
        0.6,
        kick::FOUR,
    ),
    g(
        "French filter house",
        "House",
        124.0,
        MAJ,
        prog::FILTER,
        bass::DISCO_WALK,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 1),
        52.0,
        0,
        0.45,
        0.6,
        kick::FOUR,
    ),
    g(
        "Lo-fi house",
        "House",
        118.0,
        MIN,
        prog::DEEP_SWAY,
        bass::DEEP_WALK,
        play::PAD_TOP,
        (arp::UP, A8, 2),
        58.0,
        LAID,
        0.5,
        0.5,
        kick::FOUR,
    ),
    g(
        "Dutch rolling minimal",
        "House",
        126.0,
        MIN,
        prog::ONE_CHORD,
        bass::ROLLING,
        play::PLUCK,
        (arp::UP, A16, 1),
        54.0,
        0,
        0.3,
        0.7,
        kick::FOUR,
    ),
    g(
        "Groovy vocal house",
        "House",
        124.0,
        DOR,
        prog::DORIAN_GROOVE,
        bass::OCTAVE_BOUNCE,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 2),
        56.0,
        0,
        0.45,
        0.6,
        kick::FOUR,
    ),
    // Tech house
    g(
        "Rolling tech house",
        "Tech house",
        126.0,
        MIN,
        prog::MINOR_VAMP,
        bass::ROLLING,
        play::DUB_STAB,
        (arp::UP, A16, 1),
        54.0,
        0,
        0.35,
        0.65,
        kick::FOUR,
    ),
    g(
        "Bass-led UK tech house",
        "Tech house",
        127.0,
        MIN,
        prog::ONE_CHORD,
        bass::GROWL,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 1),
        54.0,
        0,
        0.4,
        0.6,
        kick::FOUR,
    ),
    g(
        "Latin and Brazilian tech house",
        "Tech house",
        126.0,
        HMIN,
        prog::MONTUNO,
        bass::ANTICIPATED,
        play::MONTUNO,
        (arp::UP, A16, 2),
        50.0,
        SAMBA,
        0.4,
        0.6,
        kick::FOUR,
    ),
    g(
        "Afro and percussive tech house",
        "Tech house",
        125.0,
        MIN,
        prog::AFRO,
        bass::ANTICIPATED,
        play::PLUCK,
        (arp::UP_DOWN, A16, 1),
        55.0,
        0,
        0.4,
        0.6,
        kick::FOUR,
    ),
    g(
        "Rave-touched groovy tech house",
        "Tech house",
        128.0,
        MIN,
        prog::RAVE,
        bass::ROLLING,
        play::ACID_STAB,
        (arp::UP, A16, 1),
        56.0,
        0,
        0.35,
        0.65,
        kick::FOUR,
    ),
    // Minimal
    g("Minimal", "Minimal", 125.0, MIN, prog::ONE_CHORD, bass::MINIMAL, play::PLUCK, (arp::UP, A16, 1), 54.0, 0, 0.3, 0.5, kick::FOUR),
    g(
        "Rominimal",
        "Minimal",
        126.0,
        MIN,
        prog::ONE_CHORD,
        bass::MINIMAL,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 1),
        56.0,
        0,
        0.3,
        0.5,
        kick::ROMINIMAL,
    ),
    g(
        "Microhouse",
        "Minimal",
        124.0,
        MIN,
        prog::DEEP_SWAY,
        bass::MINIMAL,
        play::FUNK_CHOP,
        (arp::UP, A16, 1),
        56.0,
        0,
        0.45,
        0.5,
        kick::FOUR,
    ),
    g(
        "Dub techno",
        "Minimal",
        120.0,
        MIN,
        prog::DUB_TECHNO,
        bass::SUB_ROOTS,
        play::DUB_STAB,
        (arp::UP, A8, 1),
        50.0,
        0,
        0.45,
        0.6,
        kick::FOUR,
    ),
    // UK
    g(
        "UKG 2-step",
        "UK",
        132.0,
        MIN,
        prog::GARAGE_SEVENTHS,
        bass::TWO_STEP,
        play::TWO_STEP,
        (arp::UP, A16, 2),
        50.0,
        GARAGE,
        0.5,
        0.6,
        kick::TWO_STEP,
    ),
    g(
        "4x4 garage",
        "UK",
        130.0,
        MIN,
        prog::GARAGE_SEVENTHS,
        bass::OCTAVE_BOUNCE,
        play::GARAGE_ORGAN,
        (arp::UP, A16, 2),
        58.0,
        0,
        0.5,
        0.6,
        kick::FOUR,
    ),
    g(
        "Speed garage",
        "UK",
        132.0,
        MIN,
        prog::MINOR_VAMP,
        bass::SPEED_GARAGE,
        play::GARAGE_ORGAN,
        (arp::UP, A16, 1),
        56.0,
        0,
        0.4,
        0.6,
        kick::FOUR,
    ),
    g(
        "Bassline",
        "UK",
        136.0,
        MIN,
        prog::MINOR_FALL,
        bass::UK_BASSLINE,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 1),
        54.0,
        0,
        0.35,
        0.6,
        kick::FOUR,
    ),
    g("UK funky", "UK", 130.0, MIN, prog::GARAGE_SEVENTHS, bass::FUNKY, play::PLUCK, (arp::UP, A16, 1), 58.0, 0, 0.45, 0.6, kick::FOUR),
    g("Grime", "UK", 140.0, PHR, prog::ACID_SHIFT, bass::DUB_ROOTS, play::PLUCK, (arp::UP, A8, 1), 50.0, 0, 0.3, 0.5, kick::HALF),
    g(
        "Breakbeat garage",
        "UK",
        132.0,
        MIN,
        prog::GARAGE_SEVENTHS,
        bass::BREAKS,
        play::TWO_STEP,
        (arp::UP, A16, 2),
        58.0,
        0,
        0.5,
        0.6,
        kick::TWO_STEP,
    ),
    // Bass
    g("Bass house", "Bass", 126.0, MIN, prog::ONE_CHORD, bass::GROWL, play::OFFBEAT_STAB, (arp::UP, A16, 1), 52.0, 0, 0.4, 0.6, kick::FOUR),
    g(
        "G-house",
        "Bass",
        124.0,
        MIN,
        prog::MINOR_VAMP,
        bass::OFFBEAT,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 1),
        54.0,
        0,
        0.35,
        0.6,
        kick::FOUR,
    ),
    g("Jersey club", "Bass", 140.0, MIN, prog::EPIC_MINOR, bass::JERSEY, play::PLUCK, (arp::UP, A16, 2), 50.0, 0, 0.35, 0.6, kick::JERSEY),
    g(
        "Baltimore club",
        "Bass",
        130.0,
        MIN,
        prog::MINOR_VAMP,
        bass::JERSEY,
        play::FUNK_CHOP,
        (arp::UP, A16, 1),
        50.0,
        0,
        0.35,
        0.6,
        kick::BALTIMORE,
    ),
    g(
        "Dubstep",
        "Bass",
        140.0,
        MIN,
        prog::DARK_HALF,
        bass::WOBBLE_HALF,
        play::HALF_HOLD,
        (arp::UP, A16T, 1),
        50.0,
        0,
        0.35,
        0.55,
        kick::HALF,
    ),
    g("Riddim", "Bass", 140.0, MIN, prog::DRONE, bass::WOBBLE_HALF, play::ACID_STAB, (arp::UP, A16, 1), 50.0, 0, 0.2, 0.5, kick::HALF),
    g(
        "Brostep",
        "Bass",
        140.0,
        MIN,
        prog::DARK_HALF,
        bass::WOBBLE_HALF,
        play::HALF_HOLD,
        (arp::DOWN, A16, 2),
        50.0,
        0,
        0.4,
        0.6,
        kick::HALF,
    ),
    g("Future bass", "Bass", 150.0, MAJ, prog::FUTURE, bass::SUSTAIN, play::PLUCK, (arp::UP_DOWN, A16, 2), 52.0, 0, 0.6, 0.6, kick::HALF),
    // Techno
    g(
        "Detroit techno",
        "Techno",
        128.0,
        MIN,
        prog::DETROIT,
        bass::OFFBEAT,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 2),
        52.0,
        0,
        0.5,
        0.6,
        kick::FOUR,
    ),
    g(
        "Berlin warehouse techno",
        "Techno",
        132.0,
        MIN,
        prog::DRONE,
        bass::RUMBLE,
        play::DUB_STAB,
        (arp::UP, A16, 1),
        50.0,
        0,
        0.25,
        0.6,
        kick::FOUR,
    ),
    g(
        "Hard techno with rumble",
        "Techno",
        150.0,
        MIN,
        prog::DRONE,
        bass::RUMBLE,
        play::ACID_STAB,
        (arp::UP, A16, 1),
        50.0,
        0,
        0.2,
        0.7,
        kick::FOUR,
    ),
    g(
        "Industrial techno",
        "Techno",
        135.0,
        PHR,
        prog::ACID_SHIFT,
        bass::RUMBLE,
        play::PLUCK,
        (arp::RANDOM, A16, 1),
        50.0,
        0,
        0.25,
        0.6,
        kick::FOUR,
    ),
    g(
        "Peak-time techno",
        "Techno",
        132.0,
        MIN,
        prog::MELODIC_TECHNO,
        bass::ROLLING,
        play::TRANCE_GATE,
        (arp::UP, A16, 2),
        50.0,
        0,
        0.35,
        0.65,
        kick::FOUR,
    ),
    g(
        "Acid techno",
        "Techno",
        138.0,
        PHR,
        prog::ACID_SHIFT,
        bass::ACID,
        play::ACID_STAB,
        (arp::RANDOM_WALK, A16, 2),
        52.0,
        0,
        0.6,
        0.7,
        kick::FOUR,
    ),
    g(
        "Melodic techno",
        "Techno",
        124.0,
        MIN,
        prog::MELODIC_TECHNO,
        bass::ROLLING,
        play::PAD_TOP,
        (arp::UP, A16, 2),
        50.0,
        0,
        0.4,
        0.6,
        kick::FOUR,
    ),
    // Acid
    g("Acid house", "Acid", 124.0, MIN, prog::ONE_CHORD, bass::ACID, play::ACID_STAB, (arp::UP, A16, 2), 54.0, 0, 0.6, 0.7, kick::FOUR),
    g("Rave", "Acid", 135.0, MIN, prog::RAVE, bass::DRIVE_8THS, play::ACID_STAB, (arp::UP_DOWN, A16, 2), 52.0, 0, 0.35, 0.65, kick::FOUR),
    // African and Latin
    g(
        "Afro house",
        "African and Latin",
        122.0,
        MIN,
        prog::AFRO,
        bass::ANTICIPATED,
        play::PLUCK,
        (arp::PLAYED, A16, 1),
        54.0,
        0,
        0.45,
        0.6,
        kick::FOUR,
    ),
    g(
        "Amapiano",
        "African and Latin",
        113.0,
        MAJ,
        prog::AMAPIANO_MAJOR,
        bass::LOG_WALK,
        play::AMAPIANO,
        (arp::UP, A16, 2),
        56.0,
        LAID,
        0.6,
        0.6,
        kick::FOUR,
    ),
    g("Gqom", "African and Latin", 125.0, MIN, prog::DRONE, bass::GQOM, play::DUB_STAB, (arp::UP, A16, 1), 50.0, 0, 0.3, 0.5, kick::GQOM),
    g(
        "3-step",
        "African and Latin",
        120.0,
        MIN,
        prog::AFRO,
        bass::ANTICIPATED,
        play::PLUCK,
        (arp::UP, A8T, 1),
        50.0,
        AFRO,
        0.4,
        0.55,
        kick::THREE_STEP,
    ),
    g(
        "Baile funk",
        "African and Latin",
        130.0,
        MIN,
        prog::PHONK,
        bass::TRAP_808,
        play::FUNK_CHOP,
        (arp::UP, A16, 1),
        50.0,
        0,
        0.3,
        0.6,
        kick::BAILE,
    ),
    g(
        "Reggaeton",
        "African and Latin",
        95.0,
        MIN,
        prog::EPIC_MINOR,
        bass::DEMBOW,
        play::PLUCK,
        (arp::UP, A16, 1),
        50.0,
        0,
        0.35,
        0.6,
        kick::FOUR,
    ),
    g(
        "Dembow",
        "African and Latin",
        120.0,
        MIN,
        prog::MINOR_VAMP,
        bass::DEMBOW,
        play::FUNK_CHOP,
        (arp::UP, A16, 1),
        50.0,
        0,
        0.3,
        0.65,
        kick::FOUR,
    ),
    // Breaks and fast
    g(
        "Rolling drum and bass",
        "Breaks and fast",
        174.0,
        MIN,
        prog::MINOR_FALL,
        bass::ROLLING_REESE,
        play::PAD_SWELL,
        (arp::UP, A16, 2),
        50.0,
        0,
        0.4,
        0.55,
        kick::DNB,
    ),
    g(
        "Liquid drum and bass",
        "Breaks and fast",
        174.0,
        MAJ,
        prog::LIQUID,
        bass::ROLLING_REESE,
        play::PAD_TOP,
        (arp::UP_DOWN, A16, 2),
        50.0,
        0,
        0.6,
        0.55,
        kick::DNB,
    ),
    g(
        "Neurofunk",
        "Breaks and fast",
        174.0,
        PHR,
        prog::NEURO,
        bass::REESE_HOLD,
        play::ACID_STAB,
        (arp::RANDOM, A16, 1),
        50.0,
        0,
        0.3,
        0.6,
        kick::DNB,
    ),
    g(
        "Jump-up",
        "Breaks and fast",
        175.0,
        MIN,
        prog::DARK_HALF,
        bass::WOBBLE_HALF,
        play::PLUCK,
        (arp::UP, A16, 1),
        50.0,
        0,
        0.3,
        0.6,
        kick::DNB,
    ),
    g(
        "Jungle",
        "Breaks and fast",
        165.0,
        MIN,
        prog::MINOR_VAMP,
        bass::SUB_ROOTS,
        play::PAD_SWELL,
        (arp::UP, A16, 2),
        50.0,
        0,
        0.45,
        0.55,
        kick::DNB,
    ),
    g(
        "Breaks",
        "Breaks and fast",
        130.0,
        MIN,
        prog::MINOR_FALL,
        bass::BREAKS,
        play::OFFBEAT_STAB,
        (arp::UP, A16, 1),
        54.0,
        0,
        0.35,
        0.6,
        kick::TWO_STEP,
    ),
    g(
        "Footwork",
        "Breaks and fast",
        160.0,
        MIN,
        prog::SAD_LIFT,
        bass::FOOTWORK,
        play::OFFBEAT_STAB,
        (arp::UP, A16T, 1),
        50.0,
        0,
        0.35,
        0.6,
        kick::FOOTWORK,
    ),
    // Melodic and big room
    g(
        "Progressive house",
        "Melodic and big room",
        124.0,
        MIN,
        prog::PROGRESSIVE,
        bass::OFFBEAT,
        play::PLUCK,
        (arp::UP, A16, 2),
        50.0,
        0,
        0.4,
        0.6,
        kick::FOUR,
    ),
    g(
        "Melodic house",
        "Melodic and big room",
        122.0,
        MIN,
        prog::EPIC_MINOR,
        bass::ROLLING,
        play::PAD_TOP,
        (arp::CONVERGE, A16, 2),
        50.0,
        0,
        0.45,
        0.6,
        kick::FOUR,
    ),
    g(
        "Uplifting trance",
        "Melodic and big room",
        138.0,
        MIN,
        prog::TRANCE,
        bass::GALLOP,
        play::TRANCE_GATE,
        (arp::UP_DOWN, A16, 2),
        50.0,
        0,
        0.35,
        0.65,
        kick::FOUR,
    ),
    g(
        "Psytrance",
        "Melodic and big room",
        145.0,
        PHR,
        prog::DRONE,
        bass::ROLLING,
        play::PLUCK,
        (arp::RANDOM_WALK, A16, 1),
        50.0,
        0,
        0.2,
        0.7,
        kick::FOUR,
    ),
    g(
        "Big room",
        "Melodic and big room",
        128.0,
        MIN,
        prog::BIG_ROOM,
        bass::SUSTAIN,
        play::BLOCK,
        (arp::UP, A16, 2),
        50.0,
        0,
        0.3,
        0.6,
        kick::FOUR,
    ),
    g(
        "Electro house",
        "Melodic and big room",
        128.0,
        MIN,
        prog::ELECTRO,
        bass::DRIVE_8THS,
        play::PLUCK,
        (arp::UP, A16, 2),
        50.0,
        0,
        0.35,
        0.65,
        kick::FOUR,
    ),
    // Hip hop and pop crossovers
    g(
        "Trap",
        "Hip hop and pop",
        140.0,
        HMIN,
        prog::TRAP,
        bass::TRAP_808,
        play::BROKEN_UP,
        (arp::UP, A16T, 1),
        50.0,
        0,
        0.3,
        0.6,
        kick::TRAP,
    ),
    g(
        "UK drill",
        "Hip hop and pop",
        142.0,
        HMIN,
        prog::DRILL,
        bass::DRILL,
        play::BROKEN_ROLL,
        (arp::UP, A16T, 1),
        50.0,
        0,
        0.35,
        0.6,
        kick::DRILL,
    ),
    g(
        "NY drill",
        "Hip hop and pop",
        142.0,
        HMIN,
        prog::DRILL,
        bass::DRILL,
        play::HALF_HOLD,
        (arp::DOWN, A16T, 1),
        50.0,
        0,
        0.35,
        0.6,
        kick::DRILL,
    ),
    g(
        "Boom bap",
        "Hip hop and pop",
        90.0,
        DOR,
        prog::DORIAN_GROOVE,
        bass::BOOM_BAP,
        play::BROKEN_ROLL,
        (arp::UP, A8, 1),
        58.0,
        LAID,
        0.5,
        0.55,
        kick::TRAP,
    ),
    g(
        "Lo-fi hip hop",
        "Hip hop and pop",
        80.0,
        MAJ,
        prog::LOFI,
        bass::BOOM_BAP,
        play::BROKEN_ROLL,
        (arp::UP, A8, 1),
        60.0,
        LAID,
        0.55,
        0.5,
        kick::TRAP,
    ),
    g("R&B", "Hip hop and pop", 90.0, MAJ, prog::RNB, bass::DEEP_WALK, play::PAD_TOP, (arp::UP, A16, 1), 56.0, 0, 0.6, 0.55, kick::TRAP),
    g(
        "Hyperpop",
        "Hip hop and pop",
        160.0,
        MAJ,
        prog::POP,
        bass::TRAP_808,
        play::PLUCK,
        (arp::UP, A32, 2),
        50.0,
        0,
        0.35,
        0.65,
        kick::TRAP,
    ),
    g(
        "Phonk",
        "Hip hop and pop",
        130.0,
        MIN,
        prog::PHONK,
        bass::TRAP_808,
        play::BROKEN_UP,
        (arp::UP, A16T, 1),
        50.0,
        0,
        0.3,
        0.6,
        kick::TRAP,
    ),
];

/// What a pattern holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Bass,
    Chords,
    Arp,
    /// A hook in the style (Melody with form ABAC).
    Hook,
}

pub const PARTS: [Part; 4] = [Part::Bass, Part::Chords, Part::Arp, Part::Hook];

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Part::Bass => "Bass",
            Part::Chords => "Chords",
            Part::Arp => "Arp",
            Part::Hook => "Hook",
        }
    }

    /// MIDI channel (0-based) a part is written on.
    pub fn channel(self) -> u8 {
        match self {
            Part::Chords => 0,
            Part::Bass => 1,
            Part::Arp => 2,
            Part::Hook => 3,
        }
    }
}

/// Index of a style by name (case-insensitive).
pub fn find(name: &str) -> Option<usize> {
    GENRES.iter().position(|g| g.name.eq_ignore_ascii_case(name))
}

/// Keystone's parameter set for style `gi`, part `part`, in key root `root` (0 = C), seed.
pub fn genre_values(gi: usize, part: Part, root: u8, seed: u32) -> [f32; N] {
    let g = &GENRES[gi.min(GENRES.len() - 1)];
    let mut v = [0.0f32; N];
    kit::defaults_into(&TABLE, &mut v);
    v[idx::KEY] = (root % 12) as f32;
    v[idx::SCALE] = g.scale as f32;
    v[idx::FOLLOW_KEY] = 0.0;
    v[idx::CHORDS_ON] = 0.0;
    v[idx::SLOT] = 0.0;
    v[idx::SLOT_A] = g.prog as f32;
    v[idx::PLAY_STYLE] = g.play as f32;
    v[idx::BASS_STYLE] = g.bass as f32;
    v[idx::KICK_MODE] = 0.0;
    v[idx::COMPLEXITY] = g.complexity;
    v[idx::DENSITY] = g.density;
    v[idx::SEED] = (seed % 10_000) as f32;
    v[idx::VARIATION] = 0.25;
    if g.template > 0 {
        v[idx::GROOVE_ON] = 1.0;
        v[idx::TEMPLATE] = g.template as f32;
        v[idx::SWING] = 50.0;
    } else if g.swing > 50.0 {
        v[idx::GROOVE_ON] = 1.0;
        v[idx::SWING] = g.swing;
    }
    match part {
        Part::Bass => {
            v[idx::GEN] = 2.0;
            v[idx::RANGE] = 0.25;
        }
        Part::Chords => v[idx::GEN] = 1.0,
        Part::Arp => {
            v[idx::GEN] = 1.0;
            v[idx::ARP_ON] = 1.0;
            v[idx::ARP_ORDER] = g.arp.0 as f32;
            v[idx::ARP_RATE] = g.arp.1 as f32;
            v[idx::ARP_OCT] = g.arp.2 as f32;
            v[idx::ARP_GATE] = 0.55;
            v[idx::RANGE] = 0.6;
        }
        Part::Hook => {
            v[idx::GEN] = 3.0;
            v[idx::FORM] = 4.0;
            v[idx::RANGE] = 0.6;
        }
    }
    v
}

/// The song input a style's patterns are written against (its kick figure).
pub fn genre_input(gi: usize) -> PlanInput {
    PlanInput { kick: GENRES[gi.min(GENRES.len() - 1)].kick, ..PlanInput::default() }
}

/// The key a style's patterns are in, for root `root`.
pub fn genre_key(gi: usize, root: u8) -> Key {
    Key::new(root, GENRES[gi.min(GENRES.len() - 1)].scale)
}

/// `bars` bars of style `gi`'s `part` in root `root` with `seed`: notes in beats.
pub fn genre_pattern(gi: usize, part: Part, root: u8, bars: u32, seed: u32) -> Vec<PatNote> {
    let v = genre_values(gi, part, root, seed);
    Keystone::print(&v, None, genre_input(gi), bars.clamp(1, 16), GENRES[gi.min(GENRES.len() - 1)].bpm as f64, &[])
}

/// One part as .mid bytes (format 0, at the style's tempo).
pub fn genre_smf(gi: usize, part: Part, root: u8, bars: u32, seed: u32) -> Vec<u8> {
    let notes = genre_pattern(gi, part, root, bars, seed);
    midi::write_smf(&notes, GENRES[gi.min(GENRES.len() - 1)].bpm as f64, part.channel())
}

/// Bass, chords and arp of one style as one format-1 .mid file (a track each).
pub fn genre_pack_smf(gi: usize, root: u8, bars: u32, seed: u32) -> Vec<u8> {
    let b = genre_pattern(gi, Part::Bass, root, bars, seed);
    let c = genre_pattern(gi, Part::Chords, root, bars, seed);
    let a = genre_pattern(gi, Part::Arp, root, bars, seed);
    midi::write_smf_parts(&[("Bass", 1, &b), ("Chords", 0, &c), ("Arp", 2, &a)], GENRES[gi.min(GENRES.len() - 1)].bpm as f64)
}

/// Writes one part of a style to `path`.
pub fn write_genre_file(path: &std::path::Path, gi: usize, part: Part, root: u8, bars: u32, seed: u32) -> std::io::Result<()> {
    std::fs::write(path, genre_smf(gi, part, root, bars, seed))
}

/// Printed notes as Piano roll notes on channel `ch` (steps are 16ths).
pub fn to_model_notes(notes: &[PatNote], ch: crate::model::Id) -> Vec<crate::model::Note> {
    notes
        .iter()
        .map(|n| {
            let mut m = crate::model::Note::new(ch, (n.beat * 4.0) as f32, (n.len * 4.0).max(0.01) as f32, Some(n.key));
            m.v = n.vel.clamp(0.0, 1.0);
            m.trig = Some(false);
            m
        })
        .collect()
}
