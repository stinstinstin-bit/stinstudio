//! Keystone's style tables: bass styles and chord play styles as one- or two-bar step strings
//! (one character per 16th), arpeggiator orders, melody forms, groove templates and the
//! progression palettes. Compact, readable by a producer, and written from theory and genre
//! convention (no record's melody, no artist's name).
//!
//! Step characters (bass and play styles):
//! `.` rest, `-` tie (the note before holds), `R`/`1` root, `r` ghost root (soft, short),
//! `3` third, `5` fifth, `7` seventh, `9` ninth, `O`/`8` octave up, `L` octave down,
//! `A` approach (the scale step below the next chord's root), `P` passing (the scale step above
//! the root), `N` the next chord's root (anticipation); chords: `X` accented chord, `x` chord,
//! `n` the next chord (anticipated), `b` bass-hand root (an octave under the voicing), `B` bass
//! hand an octave higher, `t` the voicing's top note.
//! Flag characters (a second string, same length): `>` accent, `~` slide into the next note,
//! `*` both.

use super::theory::{Build, PalChord};

/// A bass style.
#[derive(Clone, Copy, Debug)]
pub struct BassStyle {
    pub name: &'static str,
    /// One or two bars of 16 steps.
    pub steps: &'static str,
    pub flags: &'static str,
    /// Note length as a share of the span to the next note (1 = legato).
    pub gate: f32,
    /// Default kick mode: 0 free, 1 gap (never on a kick), 2 lock (only on kicks).
    pub kick: u8,
}

const fn bs(name: &'static str, steps: &'static str, flags: &'static str, gate: f32, kick: u8) -> BassStyle {
    BassStyle { name, steps, flags, gate, kick }
}

pub mod bass {
    pub const OFFBEAT: usize = 0;
    pub const ROLLING: usize = 1;
    pub const OCTAVE_BOUNCE: usize = 2;
    pub const DISCO_WALK: usize = 3;
    pub const TWO_STEP: usize = 4;
    pub const SPEED_GARAGE: usize = 5;
    pub const UK_BASSLINE: usize = 6;
    pub const REESE_HOLD: usize = 7;
    pub const SUB_ROOTS: usize = 8;
    pub const DEEP_WALK: usize = 9;
    pub const GROWL: usize = 10;
    pub const DUB_ROOTS: usize = 11;
    pub const ACID: usize = 12;
    pub const LOG_WALK: usize = 13;
    pub const ANTICIPATED: usize = 14;
    pub const ROLLING_REESE: usize = 15;
    pub const JERSEY: usize = 16;
    pub const TRAP_808: usize = 17;
    pub const DRILL: usize = 18;
    pub const DEMBOW: usize = 19;
    pub const GALLOP: usize = 20;
    pub const RUMBLE: usize = 21;
    pub const BOOM_BAP: usize = 22;
    pub const GQOM: usize = 23;
    pub const FOOTWORK: usize = 24;
    pub const FUNKY: usize = 25;
    pub const SUSTAIN: usize = 26;
    pub const MINIMAL: usize = 27;
    pub const DRIVE_8THS: usize = 28;
    pub const BREAKS: usize = 29;
    pub const WOBBLE_HALF: usize = 30;
}

pub const BASS: [BassStyle; 31] = [
    bs("Off-beat house", "..R...R...R...O...R...R...5...A.", "................................", 0.55, 1),
    bs("Rolling 16ths", ".RRR.RRR.RRR.R5O.RRR.RRR.RRR.ORA", "...............~...............~", 0.6, 1),
    bs("Octave bounce", "..RO..RO..RO..RO..RO..RO..5O..AO", "................................", 0.5, 1),
    bs("Disco walk", "L.O.L.O.L.O.L.O.L.O.L.O.5.O.A.P.", "................................", 0.55, 0),
    bs("Two-step skip", "R..5..R...R.O...R..5..R...O..A..", "................................", 0.7, 0),
    bs("Speed garage wobble", "..L...O...L...O...L...O...L.O.O.", "......~.......~.......~.......~.", 0.75, 1),
    bs("UK bassline", "R...O...R...O...R...O...O...R...", "....~.......~.......~.......~...", 0.8, 2),
    bs("Reese hold", "R---------------R-----------5---", "................................", 1.0, 0),
    bs("Sub roots", "R---------------", "................", 0.95, 0),
    bs("Deep house walk", "..R...5..R...O....R...5..R..3.A.", "................................", 0.75, 0),
    bs("Bass house growl", "..R...O.R...O.5...R...O.R...5.A.", "......~.....~.........~.......~.", 0.4, 1),
    bs("Half-time dub roots", "R-----------------------5-------", "......................~.........", 1.0, 0),
    bs("Acid line", "RR.ORR5.R.OR.RP.RO.RR.5RO.R.RPA.", ">..~..>...~..>..>...~..>....>~..", 0.5, 0),
    bs("Log drum walk", "...R..R...5.R......R..O...5..R..", "......~.....~.........~......~..", 0.85, 1),
    bs("Afro/Latin anticipated", "...R...R...5...N...R...R...5...N", "................................", 0.8, 0),
    bs("Rolling reese", "R-------------5-R-------3-------", "..............~.................", 1.0, 0),
    bs("Jersey bounce bass", "R..R..O...R.5...R..R..O...R.A...", "................................", 0.6, 2),
    bs("Trap 808 glide", "R---------R-----R-----O---5--A--", "..........~...........~....~....", 1.0, 0),
    bs("Drill slide", "R-----R---O---5-R--------R----N-", "......~...~...~..........~......", 1.0, 0),
    bs("Dembow bounce", "R..R..R.R..5..O.R..R..R.R..5..A.", "................................", 0.6, 0),
    bs("Trance gallop", ".RR..RR..RR..RR..RR..RR..RR..5O.", "................................", 0.6, 1),
    bs("Techno rumble", ".rrr.rrr.rrr.rrr", "................", 0.7, 1),
    bs("Boom bap roots", "R.....R...5.....R.....R..O..A...", "................................", 0.8, 0),
    bs("Gqom sparse", "R..R......5......R..R.......O...", "................................", 0.7, 0),
    bs("Footwork stutter", "R..R..R..R..R.R.R..R..O..R..5.A.", "................................", 0.45, 0),
    bs("UK funky syncopated", "R..R..5...R..O..R..R..5...O..A..", "................................", 0.6, 0),
    bs("Sustained roots", "R-------R-------", "................", 1.0, 0),
    bs("Minimal plonk", "..R.......5..R....R.....O....A..", "................................", 0.35, 1),
    bs("Driving 8ths", "R.R.R.R.R.R.R.O.R.R.R.R.5.R.O.A.", "................................", 0.6, 0),
    bs("Breaks bass", "R.....R.R...5...R.....R.O...A...", "................................", 0.7, 0),
    bs("Half-time wobble", "R---....R---....R---....O---5---", "...~.......~.......~.......~....", 1.0, 0),
];

/// A chord play style: one or two layers of steps.
#[derive(Clone, Copy, Debug)]
pub struct PlayStyle {
    pub name: &'static str,
    pub a: &'static str,
    pub b: &'static str,
    pub gate: f32,
    /// Lay-back: every hit this many 16ths late (amapiano keys sit behind the beat).
    pub late: f32,
    /// Two echoes at 3/16 (dub stabs).
    pub echo: bool,
    /// Lowest colour the style wants (1 sevenths, 2 ninths...).
    pub min_colour: i8,
}

const fn ps(name: &'static str, a: &'static str, b: &'static str, gate: f32, late: f32, echo: bool, min_colour: i8) -> PlayStyle {
    PlayStyle { name, a, b, gate, late, echo, min_colour }
}

pub mod play {
    pub const BLOCK: usize = 0;
    pub const OFFBEAT_STAB: usize = 1;
    pub const DUB_STAB: usize = 2;
    pub const PIANO_BOUNCE: usize = 3;
    pub const GARAGE_ORGAN: usize = 4;
    pub const TWO_STEP: usize = 5;
    pub const BROKEN_UP: usize = 6;
    pub const BROKEN_ROLL: usize = 7;
    pub const PAD_SWELL: usize = 8;
    pub const PAD_TOP: usize = 9;
    pub const GOSPEL_PUSH: usize = 10;
    pub const FUNK_CHOP: usize = 11;
    pub const PLUCK: usize = 12;
    pub const TRANCE_GATE: usize = 13;
    pub const HALF_HOLD: usize = 14;
    pub const FROM_CHANNEL: usize = 15;
    pub const AMAPIANO: usize = 16;
    pub const MONTUNO: usize = 17;
    pub const ACID_STAB: usize = 18;
}

pub const PLAY: [PlayStyle; 19] = [
    ps("Block", "X---------------", "", 0.95, 0.0, false, 0),
    ps("Off-beat stab", "..x...x...x...x.", "", 0.35, 0.0, false, 1),
    ps("Dub stab with echo", "..X.......X.......X.......x..x..", "", 0.3, 0.0, true, 1),
    ps("Piano house bounce", "..X...X...X...X.", "b...B...b...B...", 0.4, 0.0, false, 0),
    ps("Garage organ shuffle", "X..x..X...x..X..X..x..X...x..x..", "", 0.45, 0.0, false, 1),
    ps("Two-step skip", "X.....x...X..x..X.....x...x..n..", "", 0.5, 0.0, false, 1),
    ps("Broken (up)", "1.3.5.8.1.3.5.8.", "", 0.9, 0.0, false, 0),
    ps("Broken (rolling)", "1.3.5.8.5.3.1.3.", "", 0.9, 0.0, false, 0),
    ps("Pad swell", "x---------------", "", 1.0, 0.0, false, 1),
    ps("Pad with top line", "x---------------", "..t...t.t...t...", 1.0, 0.0, false, 1),
    ps("Gospel push", "X.....X.......n-X.....X...X...n-", "", 0.8, 0.0, false, 1),
    ps("Funk chop", "x.x.xx.x.x.xx.x.", "", 0.25, 0.0, false, 1),
    ps("Pluck pulse", "x.x.x.x.x.x.x.x.", "", 0.4, 0.0, false, 0),
    ps("Trance gate 1/16", "xxxxxxxxxxxxxxxx", "", 0.5, 0.0, false, 0),
    ps("Half-time hold", "X-------------------------------", "", 0.95, 0.0, false, 1),
    ps("Rhythm from channel", "X---------------", "", 0.5, 0.0, false, 0),
    ps("Amapiano keys", "...x......x......x.....x........", "", 0.6, 0.35, false, 2),
    ps("Afro/Latin montuno", "1.5.3.5.1.5.3.5..5.3.5.1.5.3.5.1", "b.......b.......b.......b.......", 0.7, 0.0, false, 0),
    ps("Acid stab", "x..X..x...x..X..", "", 0.2, 0.0, false, 0),
];

/// The arpeggiator's orders (the last one plays the pattern grid).
pub const ARP_ORDERS: [&str; 21] = [
    "Up",
    "Down",
    "Up-down",
    "Up-down (repeat ends)",
    "Down-up",
    "Down-up (repeat ends)",
    "Converge",
    "Diverge",
    "Converge-diverge",
    "Inside-out",
    "Played order",
    "Chord repeat",
    "Low thumb",
    "High pinky",
    "Thumb up",
    "Pinky up",
    "Random walk",
    "Random",
    "Degree walk up",
    "Degree walk down",
    "Pattern grid",
];

pub mod arp {
    pub const UP: usize = 0;
    pub const DOWN: usize = 1;
    pub const UP_DOWN: usize = 2;
    pub const CONVERGE: usize = 6;
    pub const DIVERGE: usize = 7;
    pub const INSIDE_OUT: usize = 9;
    pub const PLAYED: usize = 10;
    pub const CHORD: usize = 11;
    pub const LOW_THUMB: usize = 12;
    pub const PINKY_UP: usize = 15;
    pub const RANDOM_WALK: usize = 16;
    pub const RANDOM: usize = 17;
    pub const DEG_UP: usize = 18;
    pub const PATTERN: usize = 20;
}

/// Arpeggiator rates: (label, length in beats).
pub const ARP_RATES: [(&str, f64); 9] = [
    ("1/4", 1.0),
    ("1/8", 0.5),
    ("1/8T", 1.0 / 3.0),
    ("1/8D", 0.75),
    ("1/16", 0.25),
    ("1/16T", 1.0 / 6.0),
    ("1/16D", 0.375),
    ("1/32", 0.125),
    ("1/64", 0.0625),
];

pub const MELODY_FORMS: [&str; 8] = ["Free", "Repeat", "ABAB", "AABA", "ABAC", "Call and response", "Sequence", "Counter"];

/// A groove template: timing offset of each 16th of a bar in 16ths (−0.5..0.5) and its
/// velocity scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Template {
    pub off: [f32; 16],
    pub vel: [f32; 16],
}

impl Template {
    pub const STRAIGHT: Template = Template { off: [0.0; 16], vel: [1.0; 16] };
}

const fn swing_t(x: f32) -> Template {
    let mut off = [0.0f32; 16];
    let mut i = 1;
    while i < 16 {
        off[i] = x;
        i += 2;
    }
    Template { off, vel: [1.0, 0.8, 0.92, 0.8, 1.0, 0.8, 0.92, 0.8, 1.0, 0.8, 0.92, 0.8, 1.0, 0.8, 0.92, 0.8] }
}

const fn per_beat(p: [f32; 4], v: [f32; 4]) -> Template {
    let mut off = [0.0f32; 16];
    let mut vel = [1.0f32; 16];
    let mut i = 0;
    while i < 16 {
        off[i] = p[i % 4];
        vel[i] = v[i % 4];
        i += 1;
    }
    Template { off, vel }
}

pub const TEMPLATE_NAMES: [&str; 9] =
    ["Straight", "Swing 54", "Swing 58", "Swing 62", "Garage shuffle", "Samba push", "Bossa", "Laid back", "Afro 12/8"];

pub const TEMPLATES: [Template; 9] = [
    Template::STRAIGHT,
    swing_t(0.08),
    swing_t(0.16),
    swing_t(0.24),
    Template {
        off: [0.0, 0.24, 0.0, 0.24, 0.02, 0.24, 0.0, 0.26, 0.0, 0.24, 0.0, 0.24, 0.02, 0.24, 0.0, 0.26],
        vel: [1.0, 0.7, 0.85, 0.75, 1.0, 0.7, 0.9, 0.8, 1.0, 0.7, 0.85, 0.75, 1.0, 0.7, 0.9, 0.8],
    },
    per_beat([0.0, 0.12, 0.08, 0.12], [1.0, 0.75, 0.9, 0.85]),
    per_beat([0.0, 0.06, 0.02, 0.06], [1.0, 0.8, 0.9, 0.8]),
    per_beat([0.06, 0.12, 0.12, 0.12], [1.0, 0.85, 0.9, 0.85]),
    swing_t(0.333),
];

// ---------------------------------------------------------------------------------------------
// progression palettes (scale degrees of the style's key; colour is added by the style)
// ---------------------------------------------------------------------------------------------

const fn c(deg: u8, beats: u8) -> PalChord {
    PalChord { deg, build: Build::Thirds, ext: 0, beats }
}
const fn cx(deg: u8, beats: u8, ext: i8) -> PalChord {
    PalChord { deg, build: Build::Thirds, ext, beats }
}
const fn sus4(deg: u8, beats: u8) -> PalChord {
    PalChord { deg, build: Build::Sus4, ext: 0, beats }
}
const fn sus2(deg: u8, beats: u8) -> PalChord {
    PalChord { deg, build: Build::Sus2, ext: 0, beats }
}
const fn pw(deg: u8, beats: u8) -> PalChord {
    PalChord { deg, build: Build::Power, ext: 0, beats }
}

/// A named progression with its mood.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub name: &'static str,
    pub mood: &'static str,
    pub chords: &'static [PalChord],
}

const fn pal(name: &'static str, mood: &'static str, chords: &'static [PalChord]) -> Palette {
    Palette { name, mood, chords }
}

pub mod prog {
    pub const MINOR_VAMP: usize = 0;
    pub const DEEP_SWAY: usize = 1;
    pub const EPIC_MINOR: usize = 2;
    pub const MINOR_FALL: usize = 3;
    pub const SAD_LIFT: usize = 4;
    pub const POP: usize = 5;
    pub const PIANO_ANTHEM: usize = 6;
    pub const GARAGE_SEVENTHS: usize = 7;
    pub const SOULFUL: usize = 8;
    pub const DISCO: usize = 9;
    pub const FILTER: usize = 10;
    pub const DETROIT: usize = 11;
    pub const ONE_CHORD: usize = 12;
    pub const DRONE: usize = 13;
    pub const MELODIC_TECHNO: usize = 14;
    pub const PROGRESSIVE: usize = 15;
    pub const TRANCE: usize = 16;
    pub const BIG_ROOM: usize = 17;
    pub const FUTURE: usize = 18;
    pub const AMAPIANO_MAJOR: usize = 19;
    pub const AMAPIANO_MINOR: usize = 20;
    pub const AFRO: usize = 21;
    pub const MONTUNO: usize = 22;
    pub const BOSSA: usize = 23;
    pub const GOSPEL: usize = 24;
    pub const ACID_SHIFT: usize = 25;
    pub const RAVE: usize = 26;
    pub const DARK_HALF: usize = 27;
    pub const LIQUID: usize = 28;
    pub const NEURO: usize = 29;
    pub const TRAP: usize = 30;
    pub const DRILL: usize = 31;
    pub const LOFI: usize = 32;
    pub const RNB: usize = 33;
    pub const PHONK: usize = 34;
    pub const TWO_CHORD_LIFT: usize = 35;
    pub const DUB_TECHNO: usize = 36;
    pub const ELECTRO: usize = 37;
    pub const DORIAN_GROOVE: usize = 38;
    pub const SUS_FLOAT: usize = 39;
}

pub const PALETTES: [Palette; 40] = [
    pal("Minor vamp i-iv", "dark", &[c(0, 4), c(3, 4)]),
    pal("Deep sway i9-iv9", "warm", &[cx(0, 4, 2), cx(3, 4, 2)]),
    pal("Epic minor i-VI-III-VII", "bright", &[c(0, 4), c(5, 4), c(2, 4), c(6, 4)]),
    pal("Minor fall i-VII-VI-VII", "tense", &[c(0, 4), c(6, 4), c(5, 4), c(6, 4)]),
    pal("Sad lift vi-IV-I-V", "warm", &[c(5, 4), c(3, 4), c(0, 4), c(4, 4)]),
    pal("Pop I-V-vi-IV", "bright", &[c(0, 4), c(4, 4), c(5, 4), c(3, 4)]),
    pal("Piano anthem IV-V-vi-I", "bright", &[c(3, 4), c(4, 4), c(5, 4), c(0, 4)]),
    pal("Garage sevenths i-iv-VI-v", "warm", &[cx(0, 4, 1), cx(3, 4, 1), cx(5, 4, 1), cx(4, 4, 1)]),
    pal("Soulful ii-V-I-vi", "warm", &[cx(1, 4, 1), cx(4, 4, 1), cx(0, 4, 1), cx(5, 4, 1)]),
    pal("Disco I-vi-ii-V", "bright", &[cx(0, 4, 1), cx(5, 4, 1), cx(1, 4, 1), cx(4, 4, 1)]),
    pal("Filter house I-IV", "bright", &[cx(0, 4, 1), cx(3, 4, 1)]),
    pal("Detroit minor stabs i-VI-iv-VII", "dark", &[cx(0, 4, 2), cx(5, 4, 2), cx(3, 4, 2), cx(6, 4, 1)]),
    pal("One chord", "dark", &[cx(0, 16, 1)]),
    pal("Drone", "dark", &[pw(0, 16)]),
    pal("Melodic techno i-VI-VII-v", "tense", &[c(0, 4), c(5, 4), c(6, 4), c(4, 4)]),
    pal("Progressive i-III-VII-VI", "bright", &[c(0, 4), c(2, 4), c(6, 4), c(5, 4)]),
    pal("Trance i-iv-VI-VII", "bright", &[c(0, 4), c(3, 4), c(5, 4), c(6, 4)]),
    pal("Big room i-VI-VII", "tense", &[c(0, 8), c(5, 4), c(6, 4)]),
    pal("Future IV-V-iii-vi", "bright", &[cx(3, 4, 2), cx(4, 4, 1), cx(2, 4, 1), cx(5, 4, 2)]),
    pal("Amapiano ii-V-I", "warm", &[cx(1, 4, 3), cx(4, 4, 2), cx(0, 8, 2)]),
    pal("Amapiano minor i-iv", "warm", &[cx(0, 4, 2), cx(3, 4, 3)]),
    pal("Afro i-VII-VI", "dark", &[cx(0, 8, 1), cx(6, 4, 0), cx(5, 4, 1)]),
    pal("Montuno i-iv-V", "tense", &[c(0, 4), c(3, 4), cx(4, 8, 1)]),
    pal("Bossa ii-V-I", "warm", &[cx(1, 4, 2), cx(4, 4, 2), cx(0, 8, 2)]),
    pal("Gospel I-IV-I-V", "bright", &[cx(0, 4, 1), cx(3, 4, 1), cx(0, 4, 1), cx(4, 4, 1)]),
    pal("Acid shift i-II", "tense", &[c(0, 8), c(1, 8)]),
    pal("Rave i-v-VI-iv", "tense", &[c(0, 4), c(4, 4), c(5, 4), c(3, 4)]),
    pal("Dark half-time i-VI", "dark", &[c(0, 8), c(5, 8)]),
    pal("Liquid ii-V-I-vi", "warm", &[cx(1, 4, 2), cx(4, 4, 2), cx(0, 4, 2), cx(5, 4, 2)]),
    pal("Neuro i-II-i-v", "dark", &[c(0, 4), c(1, 4), c(0, 4), c(4, 4)]),
    pal("Trap i-VI-V", "dark", &[c(0, 8), c(5, 4), c(4, 4)]),
    pal("Drill i-VI-iv-V", "dark", &[c(0, 4), c(5, 4), c(3, 4), c(4, 4)]),
    pal("Lo-fi IV-iii-ii-I", "warm", &[cx(3, 4, 1), cx(2, 4, 1), cx(1, 4, 1), cx(0, 4, 2)]),
    pal("R&B I-iii-IV-ii", "warm", &[cx(0, 4, 2), cx(2, 4, 1), cx(3, 4, 1), cx(1, 4, 2)]),
    pal("Phonk i-iv", "dark", &[c(0, 8), c(3, 8)]),
    pal("Two-chord lift i-VII", "bright", &[c(0, 8), c(6, 8)]),
    pal("Dub techno one chord", "dark", &[cx(0, 16, 1)]),
    pal("Electro i-VII-VI-v", "tense", &[c(0, 4), c(6, 4), c(5, 4), c(4, 4)]),
    pal("Dorian groove i-IV", "warm", &[cx(0, 4, 1), cx(3, 4, 1)]),
    pal("Sus float I-IV", "bright", &[sus2(0, 4), sus4(3, 4), sus2(5, 4), sus4(4, 4)]),
];

/// Palette names, in order (for the slot rows).
pub const PALETTE_NAMES: [&str; 40] = {
    let mut n = [""; 40];
    let mut i = 0;
    while i < 40 {
        n[i] = PALETTES[i].name;
        i += 1;
    }
    n
};

pub const BASS_NAMES: [&str; 31] = {
    let mut n = [""; 31];
    let mut i = 0;
    while i < 31 {
        n[i] = BASS[i].name;
        i += 1;
    }
    n
};

pub const PLAY_NAMES: [&str; 19] = {
    let mut n = [""; 19];
    let mut i = 0;
    while i < 19 {
        n[i] = PLAY[i].name;
        i += 1;
    }
    n
};

/// A groove template taken from onsets (beats): each onset is matched to its nearest 16th and
/// the offsets are averaged per 16th of the bar (positions without onsets stay straight).
/// Velocities, when given, are averaged the same way and scaled to the loudest. Off the audio
/// thread (Groove "Extract" from a pattern, or from audio onsets).
pub fn extract_template(onsets: &[f64], vels: Option<&[f32]>) -> Template {
    let mut sum = [0.0f64; 16];
    let mut vs = [0.0f32; 16];
    let mut n = [0u32; 16];
    for (i, &b) in onsets.iter().enumerate() {
        let q = (b * 4.0).round();
        let off = b * 4.0 - q;
        if off.abs() > 0.5 {
            continue;
        }
        let g = (q as i64).rem_euclid(16) as usize;
        sum[g] += off;
        vs[g] += vels.and_then(|v| v.get(i)).copied().unwrap_or(1.0);
        n[g] += 1;
    }
    let mut t = Template::STRAIGHT;
    let mut loud = 0.0f32;
    for g in 0..16 {
        if n[g] > 0 {
            t.off[g] = (sum[g] / n[g] as f64) as f32;
            t.vel[g] = vs[g] / n[g] as f32;
            loud = loud.max(t.vel[g]);
        }
    }
    if loud > 0.0 {
        for g in 0..16 {
            if n[g] > 0 {
                t.vel[g] /= loud;
            }
        }
    }
    t
}
