//! Ready-made controller setups: which controller a port belongs to, what its pads, buttons,
//! knobs and faders mean, and the bytes that set its lights. Pure tables and functions; the ports
//! are opened by the app (`app/src/controllers.rs`).
//!
//! Every number comes from a published document, named beside its table:
//! * Novation "Launchpad Mini \[MK3\]", "Launchpad X" and "Launchpad Pro \[MK3\]" Programmer's
//!   reference manuals, "Launchkey \[MK3\]" and "Launchkey MK4" Programmer's Reference Guides.
//! * Ableton "Push 2 MIDI and Display Interface Manual" and its `Push2-map.json`.
//! * Push 1: the control map and colour tables on pushmod.blogspot.com, with the mode message
//!   confirmed by Ableton Live 9's Push script.
//! * Akai "APC mini mk2 Communications Protocol v1.0", "APC40 Communications Protocol rev 1" and
//!   "APC40 Mk2 Communications Protocol v1.2"; the first APC mini: Ardour's `AKAI_APCmini.map` and
//!   Ableton Live 9's APC_mini script.
//! * Akai MPK mini mk3: Spectrasonics' setup guide (knobs) and Akai's support pages (pads).

use serde::{Deserialize, Serialize};

/// Fader or endless knob 8 is the master.
pub const MASTER: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Model {
    LaunchpadMini3,
    LaunchpadX,
    LaunchpadPro3,
    Push1,
    Push2,
    ApcMini1,
    ApcMini2,
    Apc40,
    Apc40Mk2,
    Launchkey3,
    Launchkey4,
    LaunchkeyMini4,
    MpkMini3,
}

/// What one port of a known controller is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    /// The pads, buttons and lights a setup uses.
    Surface,
    /// The keys, on controllers that keep them on a port of their own.
    Keys,
    Other,
}

/// What the player did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Input {
    /// `row` 0 is the top row; `vel` 0 is a release.
    Pad {
        row: u8,
        col: u8,
        vel: u8,
    },
    /// A drum pad that already sends a MIDI key; `vel` 0 is a release.
    Key {
        key: u8,
        vel: u8,
    },
    Scene {
        index: u8,
    },
    StopTrack {
        index: u8,
    },
    StopAll,
    Play,
    Stop,
    Record,
    Nav {
        dx: i8,
        dy: i8,
    },
    Octave {
        by: i8,
    },
    /// The previous or next instrument.
    Channel {
        by: i8,
    },
    Session,
    Notes,
    Fader {
        index: u8,
        value: u8,
    },
    Knob {
        index: u8,
        value: u8,
    },
    /// An endless knob turned by `by` steps.
    Turn {
        index: u8,
        by: i8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Not the setup's: ordinary MIDI (the keys of a controller with one port).
    Other,
    /// The setup's, with nothing to do (a button let go, an unused button).
    Quiet,
    Input(Input),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Light {
    #[default]
    Off,
    /// A slot or scene that holds something.
    Clip,
    Playing,
    /// Starts at the next launch point.
    Queued,
    /// The song key's root, in notes mode.
    Root,
    Note,
    Drum,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadNote {
    /// The channel it plays.
    pub ch: u64,
    pub key: u8,
}

/// What a controller shows and plays, sent by the UI whenever it changes. Pads go row by row from
/// the top left. A pad with a note plays it at once and is not reported.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Frame {
    pub pads: Vec<Light>,
    pub notes: Vec<Option<PadNote>>,
    /// The channel [`Input::Key`] pads play (`None`: they stay ordinary MIDI).
    pub drum: Option<u64>,
    pub scenes: Vec<bool>,
    /// The columns whose track plays a clip.
    pub stops: Vec<bool>,
    pub play: bool,
    pub record: bool,
    pub notes_mode: bool,
    /// Where the knobs stand (0..=127), for controllers whose knobs take a position.
    pub knobs: Vec<u8>,
}

/// One light and the messages that set it, the first of them on the steady-light status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Led {
    pub id: u16,
    pub msgs: Vec<[u8; 3]>,
}

// ---------------------------------------------------------------- ports

/// The controller a port belongs to, by the port's name. macOS and Linux names say which port it is;
/// on Windows (`windows`) a controller's further ports are "MIDIIN2 (name)" / "MIDIOUT2 (name)".
pub fn identify(name: &str, windows: bool) -> Option<(Model, Port)> {
    use Model::*;
    let n = name.to_lowercase();
    let has = |s: &str| n.contains(s);
    let mk4 = has("mk4");
    let model = if has("lpminimk3") || has("launchpad mini mk3") {
        LaunchpadMini3
    } else if has("lppromk3") || has("launchpad pro mk3") {
        LaunchpadPro3
    } else if has("lpx") || has("launchpad x") {
        LaunchpadX
    } else if has("ableton push 2") {
        Push2
    } else if has("ableton push 3") {
        return None;
    } else if has("ableton push") {
        Push1
    } else if has("apc mini mk2") {
        ApcMini2
    } else if has("apc mini") {
        ApcMini1
    } else if has("apc40 mk2") || has("apc40 mkii") {
        Apc40Mk2
    } else if has("apc40") {
        Apc40
    } else if has("launchkey mini") {
        if !mk4 {
            return None; // no published table for the Launchkey Mini MK3 and older
        }
        LaunchkeyMini4
    } else if has("launchkey") && mk4 {
        Launchkey4
    } else if has("launchkey mk3") || has("lkmk3") {
        Launchkey3
    } else if has("mpk mini 3") || has("mpk mini mk3") {
        MpkMini3
    } else {
        return None;
    };
    // the port's number on Windows, 1 when the name carries none
    let nth = ["midiin", "midiout"].iter().find_map(|p| n.strip_prefix(p)?.split(' ').next()?.parse::<u8>().ok()).unwrap_or(1);
    let port = match model {
        // "MIDI" is the port of Programmer mode; second on Windows, on the Pro first
        LaunchpadMini3 | LaunchpadX | LaunchpadPro3 => {
            let want = if model == LaunchpadPro3 { 1 } else { 2 };
            let yes = if windows { nth == want } else { !has("daw") && !has("din") };
            if yes {
                Port::Surface
            } else {
                Port::Other
            }
        }
        // the DAW port carries the pads, knobs and buttons; the keys stay on the MIDI port
        Launchkey3 | Launchkey4 | LaunchkeyMini4 => {
            let daw = if windows { nth == 2 } else { has("daw") };
            if daw {
                Port::Surface
            } else if nth == 1 {
                Port::Keys
            } else {
                Port::Other
            }
        }
        Push1 | Push2 if has("user") || nth > 1 => Port::Other,
        ApcMini2 if has("notes") || nth > 1 => Port::Other,
        _ => Port::Surface,
    };
    Some((model, port))
}

impl Model {
    /// Rows and columns of pads (0, 0: its pads send keys).
    pub fn grid(self) -> (u8, u8) {
        use Model::*;
        match self {
            Apc40 | Apc40Mk2 => (5, 8),
            Launchkey3 | Launchkey4 | LaunchkeyMini4 => (2, 8),
            MpkMini3 => (0, 0),
            _ => (8, 8),
        }
    }

    /// The setup's own port also carries the keys.
    pub fn plays_keys(self) -> bool {
        self == Model::MpkMini3
    }

    fn launchpad_id(self) -> u8 {
        match self {
            Model::LaunchpadMini3 => 0x0D,
            Model::LaunchpadX => 0x0C,
            _ => 0x0E,
        }
    }

    /// The knobs that take a position back, as (status, first controller number).
    fn knob_echo(self) -> Option<(u8, u8)> {
        match self {
            Model::Apc40 | Model::Apc40Mk2 => Some((0xB0, 0x10)),
            Model::Launchkey4 | Model::LaunchkeyMini4 => Some((0xBF, 21)),
            _ => None,
        }
    }
}

/// The message that moves knob `index` to `value` on the controller.
pub fn knob_position(model: Model, index: u8, value: u8) -> Option<[u8; 3]> {
    model.knob_echo().filter(|_| index < 8).map(|(st, first)| [st, first + index, value.min(127)])
}

// ---------------------------------------------------------------- modes

fn launchpad_sysex(model: Model, body: &[u8]) -> Vec<u8> {
    let mut m = vec![0xF0, 0x00, 0x20, 0x29, 0x02, model.launchpad_id()];
    m.extend_from_slice(body);
    m.push(0xF7);
    m
}

/// APC40 introduction: product id, then the mode (0x40 generic, 0x41 lights by the computer), then
/// the software's version.
fn apc40_intro(product: u8, mode: u8) -> Vec<u8> {
    vec![0xF0, 0x47, 0x7F, product, 0x60, 0x00, 0x04, mode, 1, 0, 0, 0xF7]
}

/// What the controller is sent when its setup starts.
pub fn enter(model: Model) -> Vec<Vec<u8>> {
    use Model::*;
    match model {
        LaunchpadMini3 | LaunchpadX => vec![launchpad_sysex(model, &[0x0E, 0x01])],
        LaunchpadPro3 => vec![launchpad_sysex(model, &[0x00, 0x11, 0x00, 0x00])],
        Push1 => vec![vec![0xF0, 0x47, 0x7F, 0x15, 0x62, 0x00, 0x01, 0x00, 0xF7]],
        Push2 => vec![vec![0xF0, 0x00, 0x21, 0x1D, 0x01, 0x01, 0x0A, 0x00, 0xF7]],
        Apc40 => vec![apc40_intro(0x73, 0x41)],
        Apc40Mk2 => vec![apc40_intro(0x29, 0x41)],
        // DAW mode, then the pads' Session layout and the knobs' Device mode
        Launchkey3 => vec![vec![0x9F, 0x0C, 0x7F], vec![0xBF, 0x03, 0x02], vec![0xBF, 0x09, 0x02]],
        // DAW mode, then the pads' DAW layout
        Launchkey4 | LaunchkeyMini4 => vec![vec![0x9F, 0x0C, 0x7F], vec![0xB6, 0x1D, 0x02]],
        ApcMini1 | ApcMini2 | MpkMini3 => vec![],
    }
}

/// What it is sent when the setup ends: every light off, then its own mode again.
pub fn leave(model: Model) -> Vec<Vec<u8>> {
    use Model::*;
    let mut out: Vec<Vec<u8>> =
        lights(model, &Frame::default()).iter().filter_map(|l| l.msgs.first()).map(|m| vec![m[0], m[1], 0]).collect();
    match model {
        LaunchpadMini3 | LaunchpadX => out.push(launchpad_sysex(model, &[0x0E, 0x00])),
        LaunchpadPro3 => out.push(launchpad_sysex(model, &[0x00, 0x04, 0x00, 0x00])),
        Apc40 => out.push(apc40_intro(0x73, 0x40)),
        Apc40Mk2 => out.push(apc40_intro(0x29, 0x40)),
        Launchkey3 | Launchkey4 | LaunchkeyMini4 => out.push(vec![0x9F, 0x0C, 0x00]),
        Push1 | Push2 | ApcMini1 | ApcMini2 | MpkMini3 => {}
    }
    out
}

// ---------------------------------------------------------------- reading the controller

/// Turns a controller's messages into what the player did.
#[derive(Debug)]
pub struct Decoder {
    model: Model,
    /// Shift is held (APC mini).
    shift: bool,
}

impl Decoder {
    pub fn new(model: Model) -> Self {
        Self { model, shift: false }
    }

    pub fn decode(&mut self, raw: &[u8]) -> Heard {
        let &[status, a, b] = raw else { return self.unknown() };
        let ch = status & 0x0F;
        let input = match status & 0xF0 {
            0x90 => self.note(ch, a, b),
            0x80 => self.note(ch, a, 0),
            0xB0 => self.control(ch, a, b),
            0xA0 if self.model.plays_keys() && ch == 9 => None,
            _ => return self.unknown(),
        };
        match input {
            Some(Heard::Other) => self.unknown(),
            Some(h) => h,
            None => Heard::Quiet,
        }
    }

    fn unknown(&self) -> Heard {
        if self.model.plays_keys() {
            Heard::Other
        } else {
            Heard::Quiet
        }
    }

    fn note(&mut self, ch: u8, n: u8, vel: u8) -> Option<Heard> {
        use Model::*;
        let pad = |row: u8, col: u8| Some(Heard::Input(Input::Pad { row, col, vel }));
        let press = |i: Input| (vel > 0).then_some(Heard::Input(i));
        match self.model {
            LaunchpadMini3 | LaunchpadX | LaunchpadPro3 => {
                let (r, c) = (n / 10, n % 10);
                ((1..=8).contains(&r) && (1..=8).contains(&c)).then(|| pad(8 - r, c - 1)).flatten()
            }
            // below 36: the knobs and the strip being touched
            Push1 | Push2 => (36..=99).contains(&n).then(|| pad(7 - (n - 36) / 8, (n - 36) % 8)).flatten(),
            ApcMini1 | ApcMini2 => {
                if ch != 0 {
                    return None;
                }
                let (stops, scenes, shift, arrows) = apc_mini(self.model);
                if n == shift {
                    self.shift = vel > 0;
                    None
                } else if n < 64 {
                    pad(7 - n / 8, n % 8)
                } else if (stops..stops + 8).contains(&n) {
                    if !self.shift {
                        return press(Input::StopTrack { index: n - stops });
                    }
                    let (dx, dy) = *[(0, -1), (0, 1), (-1, 0), (1, 0)].get(n.checked_sub(arrows)? as usize)?;
                    press(Input::Nav { dx, dy })
                } else if (scenes..scenes + 8).contains(&n) {
                    match (self.shift, n - scenes) {
                        (false, index) => press(Input::Scene { index }),
                        (true, 7) => press(Input::StopAll),
                        _ => None,
                    }
                } else {
                    None
                }
            }
            Apc40 | Apc40Mk2 => match n {
                0x00..=0x27 if self.model == Apc40Mk2 => pad(4 - n / 8, n % 8),
                0x35..=0x39 if self.model == Apc40 && ch < 8 => pad(n - 0x35, ch),
                0x34 if ch < 8 => press(Input::StopTrack { index: ch }),
                0x52..=0x56 => press(Input::Scene { index: n - 0x52 }),
                0x51 => press(Input::StopAll),
                0x5B => press(Input::Play),
                0x5C => press(Input::Stop),
                0x5D => press(Input::Record),
                0x5E => press(Input::Nav { dx: 0, dy: -1 }),
                0x5F => press(Input::Nav { dx: 0, dy: 1 }),
                0x60 => press(Input::Nav { dx: 1, dy: 0 }),
                0x61 => press(Input::Nav { dx: -1, dy: 0 }),
                _ => None,
            },
            Launchkey3 | Launchkey4 | LaunchkeyMini4 => match (ch, n) {
                (0, 96..=103) => pad(0, n - 96),
                (0, 112..=119) => pad(1, n - 112),
                _ => None,
            },
            MpkMini3 => Some(if ch == 9 { Heard::Input(Input::Key { key: n, vel }) } else { Heard::Other }),
        }
    }

    fn control(&self, ch: u8, cc: u8, v: u8) -> Option<Heard> {
        use Model::*;
        let press = |i: Input| (v > 0).then_some(Heard::Input(i));
        let fader = |index: u8| Some(Heard::Input(Input::Fader { index, value: v }));
        let knob = |index: u8| Some(Heard::Input(Input::Knob { index, value: v }));
        match self.model {
            LaunchpadMini3 | LaunchpadX | LaunchpadPro3 => press(launchpad_button(self.model, cc)?),
            Push1 | Push2 => match cc {
                // 1..=63 to the right, 64..=127 (two's complement) to the left
                71..=79 => {
                    let by = if v < 64 { v as i8 } else { (v as i16 - 128) as i8 };
                    (by != 0).then_some(Heard::Input(Input::Turn { index: cc - 71, by }))
                }
                36..=43 => press(Input::Scene { index: 43 - cc }),
                85 => press(Input::Play),
                86 => press(Input::Record),
                29 => press(Input::StopAll),
                44 => press(Input::Nav { dx: -1, dy: 0 }),
                45 => press(Input::Nav { dx: 1, dy: 0 }),
                46 => press(Input::Nav { dx: 0, dy: -1 }),
                47 => press(Input::Nav { dx: 0, dy: 1 }),
                50 => press(Input::Notes),
                51 => press(Input::Session),
                54 => press(Input::Octave { by: -1 }),
                55 => press(Input::Octave { by: 1 }),
                _ => {
                    let first = push_stops(self.model);
                    (first..first + 8).contains(&cc).then(|| press(Input::StopTrack { index: cc - first })).flatten()
                }
            },
            ApcMini1 | ApcMini2 => (48..=56).contains(&cc).then(|| fader(cc - 48)).flatten(),
            Apc40 | Apc40Mk2 => match cc {
                0x07 if ch < 8 => fader(ch),
                0x0E => fader(MASTER),
                0x10..=0x17 => knob(cc - 0x10),
                _ => None,
            },
            Launchkey3 | Launchkey4 | LaunchkeyMini4 => {
                // on the keyboards the first fader is 53 (MK3) or 5 (MK4); the Mini has none
                let faders = match self.model {
                    Launchkey3 => 53,
                    Launchkey4 => 5,
                    _ => 128,
                };
                match (self.model, cc) {
                    (_, 21..=28) if ch == 15 => knob(cc - 21),
                    (_, c) if ch == 15 && c >= faders && c <= faders + 8 => fader(c - faders),
                    (_, 115) => press(Input::Play),
                    (Launchkey3 | Launchkey4, 116) => press(Input::Stop),
                    (_, 117) => press(Input::Record),
                    // the two guides number the Track arrows the other way round
                    (Launchkey3, 102) | (Launchkey4, 103) | (LaunchkeyMini4, 106) => press(Input::Channel { by: -1 }),
                    (Launchkey3, 103) | (Launchkey4, 102) | (LaunchkeyMini4, 107) => press(Input::Channel { by: 1 }),
                    _ => None,
                }
            }
            MpkMini3 => match cc {
                70..=77 => knob(cc - 70),
                _ => Some(Heard::Other),
            },
        }
    }
}

/// APC mini: first track button, first scene button, Shift, and the first of the track buttons that
/// are Up, Down, Left, Right while Shift is held (left four on the first model, right four on mk2).
fn apc_mini(model: Model) -> (u8, u8, u8, u8) {
    if model == Model::ApcMini2 {
        (0x64, 0x70, 0x7A, 0x68)
    } else {
        (64, 82, 98, 64)
    }
}

/// The row of Push buttons next to the pads: 102.. on the first Push, 20.. on Push 2.
fn push_stops(model: Model) -> u8 {
    if model == Model::Push1 {
        102
    } else {
        20
    }
}

/// Launchpad buttons in Programmer mode. X and Mini: the top row is Up, Down, Left, Right, then
/// Session (95); 96 is the notes mode, 97 play and 98 record, and the lowest button on the right
/// stops every clip. Pro: arrows 80, 70, 91, 92, Session 93, notes 94, Play 20, Record 10, track
/// buttons 101..=108, Stop Clip 8.
fn launchpad_button(model: Model, cc: u8) -> Option<Input> {
    let pro = model == Model::LaunchpadPro3;
    Some(match cc {
        19 if !pro => Input::StopAll,
        c if c % 10 == 9 && (1..=8).contains(&(c / 10)) => Input::Scene { index: 8 - c / 10 },
        91 if !pro => Input::Nav { dx: 0, dy: -1 },
        92 if !pro => Input::Nav { dx: 0, dy: 1 },
        93 if !pro => Input::Nav { dx: -1, dy: 0 },
        94 if !pro => Input::Nav { dx: 1, dy: 0 },
        95 if !pro => Input::Session,
        96 if !pro => Input::Notes,
        97 if !pro => Input::Play,
        98 if !pro => Input::Record,
        80 if pro => Input::Nav { dx: 0, dy: -1 },
        70 if pro => Input::Nav { dx: 0, dy: 1 },
        91 if pro => Input::Nav { dx: -1, dy: 0 },
        92 if pro => Input::Nav { dx: 1, dy: 0 },
        93 if pro => Input::Session,
        94 if pro => Input::Notes,
        20 if pro => Input::Play,
        10 if pro => Input::Record,
        101..=108 if pro => Input::StopTrack { index: cc - 101 },
        8 if pro => Input::StopAll,
        _ => return None,
    })
}

// ---------------------------------------------------------------- lights

/// The palette Novation, Akai (mk2) and the first Push share.
mod rgb {
    pub const DIM: u8 = 1;
    pub const RED: u8 = 5;
    pub const DIM_RED: u8 = 7;
    pub const YELLOW: u8 = 13;
    pub const GREEN: u8 = 21;
    pub const BLUE: u8 = 45;
}

fn palette(l: Light) -> u8 {
    match l {
        Light::Off => 0,
        Light::Clip | Light::Root => rgb::BLUE,
        Light::Playing | Light::Queued => rgb::GREEN,
        Light::Note => rgb::DIM,
        Light::Drum => rgb::YELLOW,
    }
}

/// Push 2's default palette.
fn push2(l: Light) -> u8 {
    match l {
        Light::Off => 0,
        Light::Clip | Light::Root => 125,
        Light::Playing | Light::Queued => 126,
        Light::Note => 124,
        Light::Drum => 123,
    }
}

/// The three-colour pads of the first APC mini and APC40: 1 green, 2 green blinking, 3 red, 5 yellow.
fn three_colour(l: Light) -> u8 {
    match l {
        Light::Off => 0,
        Light::Playing => 1,
        Light::Queued => 2,
        Light::Root => 3,
        Light::Clip | Light::Note | Light::Drum => 5,
    }
}

/// Every light of the controller for `f`.
pub fn lights(model: Model, f: &Frame) -> Vec<Led> {
    use Model::*;
    let mut out: Vec<Led> = Vec::new();
    // the id is the message's address, so one physical light is always one id
    let mut put = |msgs: Vec<[u8; 3]>| {
        let [st, n, _] = msgs[0];
        out.push(Led { id: u16::from(st) << 8 | u16::from(n), msgs });
    };
    let (rows, cols) = model.grid();
    let on = |list: &[bool], i: u8| list.get(i as usize).copied().unwrap_or(false);
    for row in 0..rows {
        for col in 0..cols {
            let l = f.pads.get((row * cols + col) as usize).copied().unwrap_or_default();
            // `steady` then, when waiting, off with the blinking colour over it
            let blinking = |steady: u8, blink: u8, n: u8, v: u8| {
                if l == Light::Queued {
                    vec![[steady, n, 0], [blink, n, v]]
                } else {
                    vec![[steady, n, v]]
                }
            };
            put(match model {
                LaunchpadMini3 | LaunchpadX | LaunchpadPro3 => blinking(0x90, 0x91, (8 - row) * 10 + col + 1, palette(l)),
                // its pads have no documented blink: waiting is yellow
                Push1 => vec![[0x90, 36 + (7 - row) * 8 + col, if l == Light::Queued { rgb::YELLOW } else { palette(l) }]],
                // channel 14: blinks every quarter note
                Push2 => blinking(0x90, 0x9E, 36 + (7 - row) * 8 + col, push2(l)),
                ApcMini1 => vec![[0x90, (7 - row) * 8 + col, three_colour(l)]],
                ApcMini2 => blinking(0x96, 0x9E, (7 - row) * 8 + col, palette(l)),
                Apc40 => vec![[0x90 | col, 0x35 + row, three_colour(l)]],
                Apc40Mk2 => blinking(0x90, 0x9E, (4 - row) * 8 + col, palette(l)),
                Launchkey3 | Launchkey4 | LaunchkeyMini4 => blinking(0x90, 0x91, 96 + row * 16 + col, palette(l)),
                MpkMini3 => continue,
            });
        }
    }
    let pick = |yes: bool, a: u8, b: u8| if yes { a } else { b };
    match model {
        LaunchpadMini3 | LaunchpadX | LaunchpadPro3 => {
            for cc in 1..=108 {
                let colour = match launchpad_button(model, cc) {
                    Some(Input::Scene { index }) => pick(on(&f.scenes, index), rgb::BLUE, 0),
                    Some(Input::StopTrack { index }) => pick(on(&f.stops, index), rgb::RED, 0),
                    Some(Input::StopAll) => rgb::DIM_RED,
                    Some(Input::Nav { .. }) => rgb::DIM,
                    Some(Input::Session) => pick(f.notes_mode, rgb::DIM, rgb::BLUE),
                    Some(Input::Notes) => pick(f.notes_mode, rgb::BLUE, rgb::DIM),
                    Some(Input::Play) => pick(f.play, rgb::GREEN, rgb::DIM),
                    Some(Input::Record) => pick(f.record, rgb::RED, rgb::DIM_RED),
                    _ => continue,
                };
                put(vec![[0xB0, cc, colour]]);
            }
        }
        Push1 | Push2 => {
            let first = model == Push1;
            // one-colour buttons: Push 1 has 1 dim and 4 lit, Push 2 a brightness
            let white = |lit: bool| if first { pick(lit, 4, 1) } else { pick(lit, 127, 0) };
            for i in 0..8 {
                put(vec![[0xB0, 43 - i, pick(on(&f.scenes, i), if first { 22 } else { 125 }, 0)]]);
                put(vec![[0xB0, push_stops(model) + i, pick(on(&f.stops, i), if first { rgb::RED } else { 127 }, 0)]]);
            }
            put(vec![[0xB0, 85, if first { white(f.play) } else { pick(f.play, 126, 124) }]]);
            put(vec![[0xB0, 86, if first { white(f.record) } else { pick(f.record, 127, 124) }]]);
            put(vec![[0xB0, 29, if first { white(false) } else { 124 }]]);
            for cc in 44..=47 {
                put(vec![[0xB0, cc, white(!first)]]);
            }
            put(vec![[0xB0, 50, white(f.notes_mode)]]);
            put(vec![[0xB0, 51, white(!f.notes_mode)]]);
            for cc in [54, 55] {
                put(vec![[0xB0, cc, pick(f.notes_mode, white(true), 0)]]);
            }
        }
        ApcMini1 | ApcMini2 => {
            let (stops, scenes, ..) = apc_mini(model);
            for i in 0..8 {
                put(vec![[0x90, stops + i, on(&f.stops, i) as u8]]);
                put(vec![[0x90, scenes + i, on(&f.scenes, i) as u8]]);
            }
        }
        Apc40 | Apc40Mk2 => {
            for i in 0..8 {
                put(vec![[0x90 | i, 0x34, on(&f.stops, i) as u8]]);
            }
            for i in 0..5 {
                put(vec![[0x90, 0x52 + i, pick(on(&f.scenes, i), if model == Apc40 { 1 } else { rgb::BLUE }, 0)]]);
            }
            if model == Apc40Mk2 {
                put(vec![[0x90, 0x5B, f.play as u8]]);
                put(vec![[0x90, 0x5D, f.record as u8]]);
            }
        }
        Launchkey3 | Launchkey4 | LaunchkeyMini4 | MpkMini3 => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Model::*;

    const ALL: [Model; 13] = [
        LaunchpadMini3,
        LaunchpadX,
        LaunchpadPro3,
        Push1,
        Push2,
        ApcMini1,
        ApcMini2,
        Apc40,
        Apc40Mk2,
        Launchkey3,
        Launchkey4,
        LaunchkeyMini4,
        MpkMini3,
    ];

    fn hear(m: Model, raw: &[u8]) -> Heard {
        Decoder::new(m).decode(raw)
    }
    fn input(m: Model, raw: &[u8]) -> Input {
        match hear(m, raw) {
            Heard::Input(i) => i,
            h => panic!("{m:?} {raw:?}: {h:?}"),
        }
    }

    #[test]
    fn ports_are_told_apart_by_name() {
        let mac = |n| identify(n, false);
        assert_eq!(mac("Launchpad X LPX MIDI Out"), Some((LaunchpadX, Port::Surface)));
        assert_eq!(mac("Launchpad X LPX DAW Out"), Some((LaunchpadX, Port::Other)));
        assert_eq!(mac("LPMiniMK3 MIDI In"), Some((LaunchpadMini3, Port::Surface)));
        assert_eq!(mac("LPProMK3 DIN"), Some((LaunchpadPro3, Port::Other)));
        assert_eq!(mac("Ableton Push 2 Live Port"), Some((Push2, Port::Surface)));
        assert_eq!(mac("Ableton Push 2 User Port"), Some((Push2, Port::Other)));
        assert_eq!(mac("Ableton Push Live Port"), Some((Push1, Port::Surface)));
        assert_eq!(mac("Ableton Push 3 Live Port"), None);
        assert_eq!(mac("APC MINI"), Some((ApcMini1, Port::Surface)));
        assert_eq!(mac("APC mini mk2 Control"), Some((ApcMini2, Port::Surface)));
        assert_eq!(mac("APC mini mk2 Notes"), Some((ApcMini2, Port::Other)));
        assert_eq!(mac("Akai APC40"), Some((Apc40, Port::Surface)));
        assert_eq!(mac("APC40 mkII"), Some((Apc40Mk2, Port::Surface)));
        assert_eq!(mac("Launchkey MK3 49 LKMK3 DAW Out"), Some((Launchkey3, Port::Surface)));
        assert_eq!(mac("Launchkey MK3 49 LKMK3 MIDI Out"), Some((Launchkey3, Port::Keys)));
        assert_eq!(mac("Launchkey Mini MK4 25 DAW Out"), Some((LaunchkeyMini4, Port::Surface)));
        assert_eq!(mac("Launchkey Mini MK3 DAW Port"), None, "no published table");
        assert_eq!(mac("MPK mini 3"), Some((MpkMini3, Port::Surface)));
        assert_eq!(mac("MPK mini IV"), None);
        assert_eq!(mac("Some piano"), None);
        let win = |n| identify(n, true);
        assert_eq!(win("LPX MIDI"), Some((LaunchpadX, Port::Other)));
        assert_eq!(win("MIDIIN2 (LPX MIDI)"), Some((LaunchpadX, Port::Surface)));
        assert_eq!(win("MIDIOUT2 (LPX MIDI)"), Some((LaunchpadX, Port::Surface)));
        assert_eq!(win("LPProMK3 MIDI"), Some((LaunchpadPro3, Port::Surface)));
        assert_eq!(win("Launchkey MK3 49"), Some((Launchkey3, Port::Keys)));
        assert_eq!(win("MIDIIN2 (Launchkey MK3 49)"), Some((Launchkey3, Port::Surface)));
        assert_eq!(win("Ableton Push 2"), Some((Push2, Port::Surface)));
        assert_eq!(win("MIDIIN2 (Ableton Push 2)"), Some((Push2, Port::Other)));
    }

    #[test]
    fn grids_read_from_the_top_left() {
        let pad = |row, col, vel| Input::Pad { row, col, vel };
        assert_eq!(input(LaunchpadX, &[0x90, 81, 90]), pad(0, 0, 90));
        assert_eq!(input(LaunchpadX, &[0x90, 18, 90]), pad(7, 7, 90));
        assert_eq!(input(LaunchpadX, &[0x90, 11, 0]), pad(7, 0, 0));
        assert_eq!(input(Push2, &[0x90, 92, 5]), pad(0, 0, 5));
        assert_eq!(input(Push1, &[0x80, 43, 64]), pad(7, 7, 0), "a note-off is a release");
        assert_eq!(hear(Push2, &[0x90, 3, 127]), Heard::Quiet, "a knob touched");
        assert_eq!(input(ApcMini1, &[0x90, 56, 127]), pad(0, 0, 127));
        assert_eq!(input(ApcMini2, &[0x90, 7, 127]), pad(7, 7, 127));
        assert_eq!(input(Apc40, &[0x93, 0x35, 127]), pad(0, 3, 127));
        assert_eq!(input(Apc40Mk2, &[0x90, 0x20, 127]), pad(0, 0, 127));
        assert_eq!(input(Apc40Mk2, &[0x90, 0x07, 127]), pad(4, 7, 127));
        assert_eq!(input(Launchkey3, &[0x90, 103, 80]), pad(0, 7, 80));
        assert_eq!(input(Launchkey4, &[0x90, 112, 80]), pad(1, 0, 80));
    }

    #[test]
    fn buttons_act_on_the_press_only() {
        assert_eq!(input(LaunchpadMini3, &[0xB0, 89, 127]), Input::Scene { index: 0 });
        assert_eq!(input(LaunchpadMini3, &[0xB0, 19, 127]), Input::StopAll);
        assert_eq!(input(LaunchpadPro3, &[0xB0, 19, 127]), Input::Scene { index: 7 });
        assert_eq!(input(LaunchpadPro3, &[0xB0, 20, 127]), Input::Play);
        assert_eq!(input(LaunchpadPro3, &[0xB0, 103, 127]), Input::StopTrack { index: 2 });
        assert_eq!(hear(LaunchpadX, &[0xB0, 97, 0]), Heard::Quiet);
        assert_eq!(input(Push2, &[0xB0, 43, 127]), Input::Scene { index: 0 });
        assert_eq!(input(Push1, &[0xB0, 104, 127]), Input::StopTrack { index: 2 });
        assert_eq!(input(Push2, &[0xB0, 22, 127]), Input::StopTrack { index: 2 });
        assert_eq!(input(Apc40, &[0x95, 0x34, 127]), Input::StopTrack { index: 5 });
        assert_eq!(input(Apc40, &[0x90, 0x5C, 127]), Input::Stop);
        assert_eq!(input(Launchkey3, &[0xBF, 102, 127]), Input::Channel { by: -1 });
        assert_eq!(input(Launchkey4, &[0xBF, 102, 127]), Input::Channel { by: 1 });
        assert_eq!(hear(LaunchkeyMini4, &[0xBF, 116, 127]), Heard::Quiet, "it has no Stop button");
        assert_eq!(hear(Launchkey3, &[0xBF, 104, 127]), Heard::Quiet);
    }

    #[test]
    fn shift_turns_the_apc_mini_buttons_into_arrows() {
        for (m, shift, up, stop_all) in [(ApcMini1, 98, 64, 89), (ApcMini2, 0x7A, 0x68, 0x77)] {
            let mut d = Decoder::new(m);
            assert!(matches!(d.decode(&[0x90, up, 127]), Heard::Input(Input::StopTrack { .. })));
            assert_eq!(d.decode(&[0x90, shift, 127]), Heard::Quiet);
            assert_eq!(d.decode(&[0x90, up, 127]), Heard::Input(Input::Nav { dx: 0, dy: -1 }));
            assert_eq!(d.decode(&[0x90, up + 3, 127]), Heard::Input(Input::Nav { dx: 1, dy: 0 }));
            assert_eq!(d.decode(&[0x90, stop_all, 127]), Heard::Input(Input::StopAll));
            d.decode(&[0x80, shift, 0]);
            assert_eq!(d.decode(&[0x90, stop_all, 127]), Heard::Input(Input::Scene { index: 7 }));
        }
    }

    #[test]
    fn faders_and_knobs_carry_their_place() {
        assert_eq!(input(ApcMini2, &[0xB0, 0x38, 100]), Input::Fader { index: MASTER, value: 100 });
        assert_eq!(input(Apc40, &[0xB4, 7, 3]), Input::Fader { index: 4, value: 3 });
        assert_eq!(input(Apc40Mk2, &[0xB0, 0x17, 3]), Input::Knob { index: 7, value: 3 });
        assert_eq!(input(Launchkey3, &[0xBF, 61, 3]), Input::Fader { index: MASTER, value: 3 });
        assert_eq!(input(Launchkey4, &[0xBF, 5, 3]), Input::Fader { index: 0, value: 3 });
        assert_eq!(input(Launchkey4, &[0xBF, 28, 3]), Input::Knob { index: 7, value: 3 });
        assert_eq!(hear(Launchkey3, &[0xBE, 21, 127]), Heard::Quiet, "a knob touched");
        assert_eq!(input(Push2, &[0xB0, 71, 2]), Input::Turn { index: 0, by: 2 });
        assert_eq!(input(Push2, &[0xB0, 79, 127]), Input::Turn { index: MASTER, by: -1 });
        assert_eq!(input(Push2, &[0xB0, 71, 64]), Input::Turn { index: 0, by: -64 });
        assert_eq!(knob_position(Launchkey4, 1, 64), Some([0xBF, 22, 64]));
        assert_eq!(knob_position(Launchkey3, 1, 64), None);
    }

    #[test]
    fn the_mpk_keeps_its_keys_as_ordinary_midi() {
        assert_eq!(input(MpkMini3, &[0x99, 36, 90]), Input::Key { key: 36, vel: 90 });
        assert_eq!(input(MpkMini3, &[0xB0, 70, 90]), Input::Knob { index: 0, value: 90 });
        assert_eq!(hear(MpkMini3, &[0x90, 60, 90]), Heard::Other);
        assert_eq!(hear(MpkMini3, &[0xE0, 0, 64]), Heard::Other);
        assert_eq!(hear(MpkMini3, &[0xB0, 64, 127]), Heard::Other);
    }

    #[test]
    fn a_waiting_clip_blinks_and_a_playing_one_is_green() {
        let led = |m: Model, l: Light| {
            let f = Frame { pads: vec![l], ..Default::default() };
            lights(m, &f)[0].msgs.clone()
        };
        assert_eq!(led(LaunchpadX, Light::Playing), [[0x90, 81, 21]]);
        assert_eq!(led(LaunchpadX, Light::Queued), [[0x90, 81, 0], [0x91, 81, 21]]);
        assert_eq!(led(Push2, Light::Queued), [[0x90, 92, 0], [0x9E, 92, 126]]);
        assert_eq!(led(Push1, Light::Queued), [[0x90, 92, 13]]);
        assert_eq!(led(ApcMini1, Light::Queued), [[0x90, 56, 2]]);
        assert_eq!(led(ApcMini2, Light::Clip), [[0x96, 56, 45]]);
        assert_eq!(led(Apc40, Light::Clip), [[0x90, 0x35, 5]]);
        assert_eq!(led(Launchkey3, Light::Drum), [[0x90, 96, 13]]);
    }

    #[test]
    fn every_light_has_one_address_and_goes_out_when_the_setup_ends() {
        let full = Frame {
            pads: vec![Light::Playing; 64],
            scenes: vec![true; 8],
            stops: vec![true; 8],
            play: true,
            record: true,
            notes_mode: true,
            ..Default::default()
        };
        for m in ALL {
            let leds = lights(m, &full);
            let ids: std::collections::HashSet<u16> = leds.iter().map(|l| l.id).collect();
            assert_eq!(ids.len(), leds.len(), "{m:?}");
            let bye = leave(m);
            for l in &leds {
                let [st, n, _] = l.msgs[0];
                assert!(bye.contains(&vec![st, n, 0]), "{m:?} leaves {l:?} on");
            }
            for msg in lights(m, &full).iter().flat_map(|l| &l.msgs) {
                assert!(msg[0] >= 0x80 && msg[1] < 0x80 && msg[2] < 0x80, "{m:?} {msg:?}");
            }
        }
    }

    #[test]
    fn modes_are_entered_and_left() {
        assert_eq!(enter(LaunchpadMini3), [[0xF0, 0, 0x20, 0x29, 2, 0x0D, 0x0E, 1, 0xF7]]);
        assert_eq!(leave(LaunchpadX).last().unwrap(), &[0xF0, 0, 0x20, 0x29, 2, 0x0C, 0x0E, 0, 0xF7]);
        assert_eq!(enter(LaunchpadPro3), [[0xF0, 0, 0x20, 0x29, 2, 0x0E, 0, 0x11, 0, 0, 0xF7]]);
        assert_eq!(leave(Launchkey3).last().unwrap(), &[0x9F, 0x0C, 0]);
        assert_eq!(enter(Apc40)[0][7], 0x41);
        assert_eq!(leave(Apc40).last().unwrap()[7], 0x40);
        for m in ALL {
            for s in enter(m).into_iter().chain(leave(m)).filter(|s| s[0] == 0xF0) {
                assert_eq!(s.last(), Some(&0xF7), "{m:?}");
                assert!(s[1..s.len() - 1].iter().all(|b| *b < 0x80), "{m:?}");
            }
        }
    }

    #[test]
    fn frames_and_inputs_speak_the_ui_s_json() {
        let f: Frame = serde_json::from_str(r#"{"pads":["off","queued"],"notes":[null,{"ch":3,"key":60}],"notesMode":true}"#).unwrap();
        assert_eq!(f.pads, [Light::Off, Light::Queued]);
        assert_eq!(f.notes[1], Some(PadNote { ch: 3, key: 60 }));
        assert!(f.notes_mode);
        assert_eq!(serde_json::to_string(&Input::StopTrack { index: 2 }).unwrap(), r#"{"kind":"stopTrack","index":2}"#);
        assert_eq!(serde_json::to_string(&LaunchkeyMini4).unwrap(), r#""launchkeyMini4""#);
    }
}
