//! Keystone's parameter table. Rows 0–7 are the main face's eight big controls in the design's
//! order (KEY, COMPLEXITY, DENSITY, ENERGY, MOVEMENT, FEEL, RANGE, VARIATION); they mean the
//! nearest thing for every stage at once, so a beginner learns them once. The page row follows
//! (it only picks what the face shows, except Read), then each stage's own rows.

use super::super::kit::{knob, pick, toggle, ParamDef};
use super::styles::{ARP_ORDERS, BASS_NAMES, MELODY_FORMS, PALETTE_NAMES, PLAY_NAMES, TEMPLATE_NAMES};
use super::theory::{LEADS, SCALE_NAMES, VOICINGS};

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub const PAGES: [&str; 10] = ["Scale", "Chords", "Progression", "Bass", "Melody", "Arp", "Strum", "Groove", "Reshape", "Read"];
pub const SNAP_MODES: [&str; 3] = ["Snap", "Block", "Remap white keys"];
pub const HARMONY: [&str; 6] = ["Off", "3rd above", "3rd and 5th", "6th above", "Octave", "5th below"];
pub const LAYOUTS: [&str; 3] = ["In key (every key)", "In key (white keys)", "Learned"];
pub const HOLDS: [&str; 5] = ["Off", "Latch", "Toggle", "Momentary", "Pedal"];
pub const GENERATORS: [&str; 4] = ["Off", "Progression", "Bass", "Melody"];
pub const SLOTS: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "H"];
pub const CHORD_RATES: [&str; 4] = ["As written", "Half", "Double", "One per bar"];
pub const PUSHES: [&str; 4] = ["Off", "1/16", "1/8", "1/4"];
pub const KICK_MODES: [&str; 4] = ["Style", "Free", "Gap", "Lock"];
pub const MOTIF_LENS: [&str; 2] = ["1 bar", "2 bars"];
pub const STRUM_DIRS: [&str; 4] = ["Up", "Down", "Alternate", "Random"];
pub const SWING_GRIDS: [&str; 2] = ["1/16", "1/8"];
pub const SPEEDS: [&str; 3] = ["Normal", "Half time", "Double time"];
pub const ECHO_TIMES: [&str; 6] = ["1/16", "1/8", "3/16", "1/4", "3/8", "1/2"];
pub const SPANS: [&str; 4] = ["Off", "Staccato", "Tenuto", "Legato"];
pub const LINKS: [&str; 3] = ["Off", "Leader", "Follower"];
pub const SECTIONS: [&str; 6] = ["From song", "Intro", "Build", "Drop", "Break", "Outro"];
pub const ARP_RATE_NAMES: [&str; 9] = ["1/4", "1/8", "1/8T", "1/8D", "1/16", "1/16T", "1/16D", "1/32", "1/64"];

pub mod idx {
    pub const KEY: usize = 0;
    pub const COMPLEXITY: usize = 1;
    pub const DENSITY: usize = 2;
    pub const ENERGY: usize = 3;
    pub const MOVEMENT: usize = 4;
    pub const FEEL: usize = 5;
    pub const RANGE: usize = 6;
    pub const VARIATION: usize = 7;
    pub const PAGE: usize = 8;
    pub const SCALE: usize = 9;
    pub const FOLLOW_KEY: usize = 10;
    pub const SCALE_ON: usize = 11;
    pub const SNAP: usize = 12;
    pub const TRANSPOSE: usize = 13;
    pub const HARMONY: usize = 14;
    pub const CHORDS_ON: usize = 15;
    pub const LAYOUT: usize = 16;
    pub const VOICING: usize = 17;
    pub const INVERSION: usize = 18;
    pub const LEAD: usize = 19;
    pub const HOLD: usize = 20;
    pub const ZONE_SPLIT: usize = 21;
    pub const BASS_HAND: usize = 22;
    pub const GEN: usize = 23;
    pub const SLOT: usize = 24;
    pub const SLOT_BY_NOTE: usize = 25;
    /// Eight rows: the palette each slot A–H plays.
    pub const SLOT_A: usize = 26;
    pub const PLAY_STYLE: usize = 34;
    pub const CHORD_RATE: usize = 35;
    pub const PASSING: usize = 36;
    pub const PUSH: usize = 37;
    pub const MOOD: usize = 38;
    pub const BASS_STYLE: usize = 39;
    pub const KICK_MODE: usize = 40;
    pub const SLIDES: usize = 41;
    pub const STACCATO: usize = 42;
    pub const FORM: usize = 43;
    pub const TENSION: usize = 44;
    pub const MOTIF: usize = 45;
    pub const ARP_ON: usize = 46;
    pub const ARP_ORDER: usize = 47;
    pub const ARP_RATE: usize = 48;
    pub const ARP_GATE: usize = 49;
    pub const ARP_OCT: usize = 50;
    pub const ARP_RATCHET: usize = 51;
    pub const ARP_RETRIG: usize = 52;
    pub const STRUM_ON: usize = 53;
    pub const STRUM_MS: usize = 54;
    pub const STRUM_DIR: usize = 55;
    pub const STRUM_CURVE: usize = 56;
    pub const STRUM_RAMP: usize = 57;
    pub const GROOVE_ON: usize = 58;
    pub const SWING: usize = 59;
    pub const SWING_GRID: usize = 60;
    pub const PUSH_MS: usize = 61;
    pub const HUMAN_MS: usize = 62;
    pub const HUMAN_VEL: usize = 63;
    pub const TEMPLATE: usize = 64;
    pub const SPEED: usize = 65;
    pub const RESHAPE_ON: usize = 66;
    pub const ECHO: usize = 67;
    pub const ECHO_TIME: usize = 68;
    pub const ECHO_PITCH: usize = 69;
    pub const ECHO_DECAY: usize = 70;
    pub const RATCHET: usize = 71;
    pub const CHANCE: usize = 72;
    pub const EVERY: usize = 73;
    pub const VEL_MIN: usize = 74;
    pub const VEL_MAX: usize = 75;
    pub const SPAN: usize = 76;
    pub const LIMIT_LO: usize = 77;
    pub const LIMIT_HI: usize = 78;
    pub const FLIP: usize = 79;
    pub const ORNAMENT: usize = 80;
    pub const SEED: usize = 81;
    pub const TEACH: usize = 82;
    pub const AUDITION: usize = 83;
    pub const LINK: usize = 84;
    pub const SECTION: usize = 85;
}

/// Rows in the table.
pub const N: usize = 86;

const fn slot(id: &'static str, label: &'static str, def: f64) -> ParamDef {
    pick(id, label, def, &PALETTE_NAMES)
}

pub static TABLE: [ParamDef; N] = [
    pick("key", "Key", 9.0, &NOTE_NAMES),
    knob("complexity", "Complexity", 0.0, 1.0, 0.35, ""),
    knob("density", "Density", 0.0, 1.0, 0.6, ""),
    knob("energy", "Energy", 0.0, 1.0, 0.6, ""),
    knob("movement", "Movement", 0.0, 1.0, 0.3, ""),
    knob("feel", "Feel", 0.0, 1.0, 0.0, ""),
    knob("range", "Range", 0.0, 1.0, 0.5, ""),
    knob("variation", "Variation", 0.0, 1.0, 0.25, ""),
    pick("page", "Page", 1.0, &PAGES),
    pick("scale", "Scale", 1.0, &SCALE_NAMES),
    toggle("follow_key", "Follow song key", true),
    toggle("scale_on", "Scale", false),
    pick("snap", "Out-of-key notes", 0.0, &SNAP_MODES),
    knob("transpose", "Transpose (scale steps)", -7.0, 7.0, 0.0, "steps"),
    pick("harmony", "Harmony", 0.0, &HARMONY),
    toggle("chords_on", "Chords", true),
    pick("layout", "Layout", 0.0, &LAYOUTS),
    pick("voicing", "Voicing", 0.0, &VOICINGS),
    knob("inversion", "Inversion", 0.0, 3.0, 0.0, ""),
    pick("lead", "Voice leading", 0.0, &LEADS),
    pick("hold", "Hold", 0.0, &HOLDS),
    knob("zone_split", "Zone split", 0.0, 127.0, 0.0, "note"),
    toggle("bass_hand", "Bass hand", false),
    pick("gen", "Generator", 0.0, &GENERATORS),
    pick("slot", "Slot", 0.0, &SLOTS),
    toggle("slot_by_note", "Switch slots by note", false),
    slot("slot_a", "Slot A", 1.0),
    slot("slot_b", "Slot B", 0.0),
    slot("slot_c", "Slot C", 2.0),
    slot("slot_d", "Slot D", 7.0),
    slot("slot_e", "Slot E", 11.0),
    slot("slot_f", "Slot F", 14.0),
    slot("slot_g", "Slot G", 4.0),
    slot("slot_h", "Slot H", 12.0),
    pick("play_style", "Play style", 1.0, &PLAY_NAMES),
    pick("chord_rate", "Chord rate", 0.0, &CHORD_RATES),
    toggle("passing", "Passing chord", false),
    pick("push", "Push chords", 0.0, &PUSHES),
    knob("mood", "Mood", -1.0, 1.0, 0.0, ""),
    pick("bass_style", "Bass style", 0.0, &BASS_NAMES),
    pick("kick_mode", "Kick", 0.0, &KICK_MODES),
    toggle("slides", "Slides", true),
    toggle("staccato", "Staccato", false),
    pick("form", "Form", 4.0, &MELODY_FORMS),
    knob("tension", "Tension", 0.0, 1.0, 0.3, ""),
    pick("motif", "Motif length", 0.0, &MOTIF_LENS),
    toggle("arp_on", "Arp", false),
    pick("arp_order", "Order", 0.0, &ARP_ORDERS),
    pick("arp_rate", "Rate", 4.0, &ARP_RATE_NAMES),
    knob("arp_gate", "Gate", 0.05, 1.0, 0.6, ""),
    knob("arp_octaves", "Octaves", 1.0, 4.0, 1.0, ""),
    knob("arp_ratchet", "Ratchet", 1.0, 4.0, 1.0, ""),
    toggle("arp_retrig", "Retrigger", true),
    toggle("strum_on", "Strum", false),
    knob("strum_ms", "Strum time", 0.0, 120.0, 25.0, "ms"),
    pick("strum_dir", "Direction", 0.0, &STRUM_DIRS),
    knob("strum_curve", "Curve", -1.0, 1.0, 0.0, ""),
    knob("strum_ramp", "Velocity ramp", -1.0, 1.0, 0.0, ""),
    toggle("groove_on", "Groove", false),
    knob("swing", "Swing", 50.0, 75.0, 50.0, "%"),
    pick("swing_grid", "Swing grid", 0.0, &SWING_GRIDS),
    knob("push_ms", "Push / pull", -40.0, 40.0, 0.0, "ms"),
    knob("human_ms", "Humanize time", 0.0, 30.0, 0.0, "ms"),
    knob("human_vel", "Humanize velocity", 0.0, 1.0, 0.0, ""),
    pick("template", "Template", 0.0, &TEMPLATE_NAMES),
    pick("speed", "Half / double", 0.0, &SPEEDS),
    toggle("reshape_on", "Reshape", false),
    knob("echo", "Echo repeats", 0.0, 16.0, 0.0, ""),
    pick("echo_time", "Echo time", 2.0, &ECHO_TIMES),
    knob("echo_pitch", "Echo pitch (steps)", -7.0, 7.0, 0.0, "steps"),
    knob("echo_decay", "Echo decay", 0.0, 1.0, 0.5, ""),
    knob("ratchet", "Ratchet", 1.0, 8.0, 1.0, ""),
    knob("chance", "Chance", 0.0, 1.0, 1.0, ""),
    knob("every", "Every N", 1.0, 8.0, 1.0, ""),
    knob("vel_min", "Velocity min", 0.0, 1.0, 0.0, ""),
    knob("vel_max", "Velocity max", 0.0, 1.0, 1.0, ""),
    pick("span", "Span", 0.0, &SPANS),
    knob("limit_lo", "Lowest note", 0.0, 127.0, 0.0, "note"),
    knob("limit_hi", "Highest note", 0.0, 127.0, 127.0, "note"),
    toggle("flip", "Flip", false),
    knob("ornament", "Ornament", 0.0, 1.0, 0.0, ""),
    knob("seed", "Seed", 0.0, 9999.0, 1.0, ""),
    toggle("teach", "Teach overlay", false),
    toggle("audition", "Audition piano", false),
    pick("link", "Link", 0.0, &LINKS),
    pick("section", "Section", 0.0, &SECTIONS),
];

/// Rows that change what a generator plans (the plan is rebuilt when one moves).
pub const PLAN_ROWS: [usize; 30] = [
    idx::KEY,
    idx::COMPLEXITY,
    idx::DENSITY,
    idx::MOVEMENT,
    idx::VARIATION,
    idx::SCALE,
    idx::GEN,
    idx::SLOT,
    idx::SLOT_A,
    idx::SLOT_A + 1,
    idx::SLOT_A + 2,
    idx::SLOT_A + 3,
    idx::SLOT_A + 4,
    idx::SLOT_A + 5,
    idx::SLOT_A + 6,
    idx::SLOT_A + 7,
    idx::PLAY_STYLE,
    idx::CHORD_RATE,
    idx::PASSING,
    idx::PUSH,
    idx::MOOD,
    idx::BASS_STYLE,
    idx::KICK_MODE,
    idx::SLIDES,
    idx::STACCATO,
    idx::FORM,
    idx::TENSION,
    idx::MOTIF,
    idx::SEED,
    idx::SECTION,
];
