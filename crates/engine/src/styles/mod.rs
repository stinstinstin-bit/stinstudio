//! Styles: your own sound as one named thing (`styles.md`). A [`Style`] holds a part per role
//! (kick, drums, bass, chords, lead, vocal, FX, buses, master: the instrument and its full patch,
//! Keystone in front of it, the insert chain and up to 8 part macros), the groove, the theory in
//! scale degrees, the song settings, the mix targets, the sounds it uses (by content hash, never
//! by copy unless their licence allows), up to 8 Style macros and your notes.
//!
//! A Style is a DAW feature, not a plugin: applying one reaches across channels, inserts, the
//! master and the song at once, as one undo step through the op batch ([`apply`]). It grows out
//! of the app's mixer FX chains (a `.wavechain` file loads as a one-part Style, [`file`]) and
//! sits beside project templates (a template is a frozen song start with its clips; a Style has
//! no clips and goes onto any song at any time).
//!
//! * [`capture`]: Save Style from a song (pick roles and layers); the roles a song's channels
//!   play, guessed and editable.
//! * [`apply`]: a part onto a channel, a whole Style onto a new song or over an existing one
//!   (Restyle, with an editable role mapping and a Strength from "suggest" to "full"), the Style
//!   macros live in the mixer header.
//! * [`blend`]: two Styles into a new one (continuous values interpolate, choices per slot).
//! * [`factory`]: the "Start here" Styles by genre, built only from the suite's own presets.
//! * [`reference`]: a draft Style from Compass's analysis of a reference (Recreate's last step).
//! * [`file`]: `.stinstyle` files (JSON, optional audio; restricted audio travels as a
//!   fingerprint only).
//! * [`api`]: the verbs for the app and the `stinstudio` CLI.
//!
//! Nothing here runs on the audio thread: a Style lands as ordinary ops, and instruments and
//! chains swap through the engine's own paths, as preset loads do.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{ChanFunc, ChannelSrc, Fx, Id, KeystoneState, StripEq};

pub mod api;
pub mod apply;
pub mod blend;
pub mod capture;
pub mod factory;
pub mod file;
pub mod reference;

/// The `format` field of a Style document.
pub const FORMAT: &str = "stinstyle";
/// The Style document version this build writes and reads.
pub const VERSION: u32 = 1;
/// The file extension.
pub const EXT: &str = "stinstyle";
/// Most macros a Style and a part hold.
pub const MAX_MACROS: usize = 8;
/// Most parts a Style holds.
pub const MAX_PARTS: usize = 32;
/// Longest Style name, in characters.
pub const MAX_NAME: usize = 80;

/// What a part does in the song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Kick,
    Drums,
    Bass,
    Chords,
    Lead,
    Vocal,
    Fx,
    Bus,
    Master,
}

impl Role {
    pub const ALL: [Role; 9] =
        [Role::Kick, Role::Drums, Role::Bass, Role::Chords, Role::Lead, Role::Vocal, Role::Fx, Role::Bus, Role::Master];

    /// The id on the wire (`"bass"`).
    pub fn id(self) -> &'static str {
        match self {
            Role::Kick => "kick",
            Role::Drums => "drums",
            Role::Bass => "bass",
            Role::Chords => "chords",
            Role::Lead => "lead",
            Role::Vocal => "vocal",
            Role::Fx => "fx",
            Role::Bus => "bus",
            Role::Master => "master",
        }
    }

    /// The name a new channel or insert of this role gets.
    pub fn label(self) -> &'static str {
        match self {
            Role::Kick => "Kick",
            Role::Drums => "Drums",
            Role::Bass => "Bass",
            Role::Chords => "Chords",
            Role::Lead => "Lead",
            Role::Vocal => "Vocal",
            Role::Fx => "FX",
            Role::Bus => "Bus",
            Role::Master => "Master",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.id().eq_ignore_ascii_case(s.trim()))
    }

    /// A role played by a Channel Rack channel (the others are mixer inserts only).
    pub fn plays(self) -> bool {
        !matches!(self, Role::Bus | Role::Master)
    }

    /// The colour a new channel of this role gets.
    pub fn color(self) -> &'static str {
        match self {
            Role::Kick => "#e0a3da",
            Role::Drums => "#e0a3da",
            Role::Bass => "#c4a9ee",
            Role::Chords => "#c4a9ee",
            Role::Lead => "#f3a8d0",
            Role::Vocal => "#ff8fc4",
            Role::Fx => "#cfc4cc",
            Role::Bus => "#cfc4cc",
            Role::Master => "#cfc4cc",
        }
    }
}

/// A Style: see the module docs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// Drafted (from a reference, or a blend not yet saved): shown as Draft until saved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
    /// Your own description.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// In the order they were saved; each `key` once.
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove: Option<Groove>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theory: Option<Theory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<SongSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<MixTargets>,
    /// The samples the parts play, by content hash (a sampler part's source is an index here).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sounds: Vec<Sound>,
    /// Up to 8 knobs that move several parts at once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<StyleMacro>,
}

impl Style {
    /// An empty Style named `name`.
    pub fn new(name: &str) -> Style {
        Style {
            format: FORMAT.into(),
            version: VERSION,
            name: name.trim().into(),
            draft: false,
            notes: String::new(),
            tags: Vec::new(),
            parts: Vec::new(),
            groove: None,
            theory: None,
            song: None,
            mix: None,
            sounds: Vec::new(),
            macros: Vec::new(),
        }
    }

    pub fn part(&self, key: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.key == key)
    }

    /// The parts of one role, in order.
    pub fn parts_of(&self, role: Role) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(move |p| p.role == role)
    }

    /// A short line for the browser: its roles and tempo.
    pub fn summary(&self) -> String {
        let roles: Vec<&str> = self.parts.iter().map(|p| p.role.label()).collect();
        match &self.song {
            Some(s) => format!("{} · {:.0} BPM", roles.join(", "), s.bpm),
            None => roles.join(", "),
        }
    }

    /// Checks what a Style document may hold: its format and version, at most [`MAX_PARTS`]
    /// parts with distinct keys, at most [`MAX_MACROS`] macros everywhere, every macro aimed at a
    /// part it has, every sound index in range and every number finite.
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err("not a StinStudio Style".into());
        }
        if self.version > VERSION {
            return Err("this Style was saved by a newer StinStudio".into());
        }
        check_name(&self.name)?;
        if self.parts.len() > MAX_PARTS {
            return Err(format!("a Style holds at most {MAX_PARTS} parts"));
        }
        let mut keys = std::collections::BTreeSet::new();
        for p in &self.parts {
            if p.key.trim().is_empty() || !keys.insert(p.key.as_str()) {
                return Err(format!("part key `{}` is empty or used twice", p.key));
            }
            if p.macros.len() > MAX_MACROS {
                return Err(format!("part {} has more than {MAX_MACROS} macros", p.key));
            }
            if let Some(i) = &p.instrument {
                if !(i.vol.is_finite() && i.pan.is_finite() && i.func.swing.is_finite()) {
                    return Err(format!("part {} has a value that is not a number", p.key));
                }
                if let Some(s) = sound_ref(&i.src) {
                    if s as usize >= self.sounds.len() {
                        return Err(format!("part {} plays sound {s}, which the Style does not list", p.key));
                    }
                }
                if !i.role_fits(p.role) {
                    return Err(format!("part {} ({}) cannot hold an instrument", p.key, p.role.id()));
                }
            }
            if let Some(k) = &p.keystone {
                if k.params.values().any(|v| !v.is_finite()) || k.part > 3 {
                    return Err(format!("part {}'s Keystone holds a value that is not a number", p.key));
                }
            }
            if let Some(ins) = &p.insert {
                if !(ins.vol.is_finite() && ins.pan.is_finite() && ins.width.is_finite()) {
                    return Err(format!("part {}'s insert has a value that is not a number", p.key));
                }
                if ins
                    .fx
                    .iter()
                    .flat_map(|f| std::iter::once(f).chain(f.inner()))
                    .any(|f| f.params.values().any(|v| !v.is_finite()) || !f.mix.is_finite())
                {
                    return Err(format!("part {}'s chain has a value that is not a number", p.key));
                }
            }
            for m in &p.macros {
                m.check_numbers()?;
            }
        }
        if self.macros.len() > MAX_MACROS {
            return Err(format!("a Style holds at most {MAX_MACROS} macros"));
        }
        for m in &self.macros {
            if !(m.value.is_finite() && (0.0..=1.0).contains(&m.value)) {
                return Err(format!("macro {} is not between 0 and 1", m.name));
            }
            for t in &m.targets {
                if self.part(&t.part).is_none() {
                    return Err(format!("macro {} moves part {}, which the Style does not have", m.name, t.part));
                }
                if !(t.min.is_finite() && t.max.is_finite()) {
                    return Err(format!("macro {} has a range that is not a number", m.name));
                }
            }
        }
        if let Some(s) = &self.song {
            if !(s.bpm.is_finite() && s.bpm_lo.is_finite() && s.bpm_hi.is_finite() && s.contrast.is_finite()) {
                return Err("the song settings hold a value that is not a number".into());
            }
        }
        if let Some(t) = &self.theory {
            if t.key.is_some_and(|k| k > 11) {
                return Err("the key is 0 (C) to 11 (B)".into());
            }
        }
        if let Some(g) = &self.groove {
            if g.swing.values().any(|v| !v.is_finite()) || g.pulse.values().any(|v| !v.is_finite()) {
                return Err("the groove holds a value that is not a number".into());
            }
        }
        if let Some(m) = &self.mix {
            if m.numbers().iter().any(|v| !v.is_finite()) || m.tonal.iter().any(|v| !v.is_finite()) {
                return Err("the mix targets hold a value that is not a number".into());
            }
        }
        Ok(())
    }

    /// The Style as JSON text (the `.stinstyle` document).
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// A Style from JSON text, checked.
    pub fn from_json(text: &str) -> Result<Style, String> {
        let head: serde_json::Value = serde_json::from_str(text).map_err(|_| "not a Style (the file is damaged)".to_string())?;
        if head.get("format").and_then(serde_json::Value::as_str) != Some(FORMAT) {
            return Err("not a StinStudio Style".into());
        }
        if head.get("version").and_then(serde_json::Value::as_u64).is_none_or(|v| v > u64::from(VERSION)) {
            return Err("this Style was saved by a newer StinStudio".into());
        }
        let s: Style = serde_json::from_value(head).map_err(|e| {
            if e.to_string().contains("unknown variant") {
                "this Style uses something this version of StinStudio does not have".to_string()
            } else {
                format!("the Style is damaged: {e}")
            }
        })?;
        s.check()?;
        Ok(s)
    }
}

/// A Style name that is also a file name everywhere: 1–80 characters, none of `<>:"/\|?*` or
/// control characters, no leading dot, no trailing dot or space.
pub fn check_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("give the Style a name".into());
    }
    if n.chars().count() > MAX_NAME {
        return Err(format!("a Style name can have at most {MAX_NAME} characters"));
    }
    if n.starts_with('.') || n.ends_with('.') || n.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c)) {
        return Err("a Style name cannot contain < > : \" / \\ | ? * or start or end with a dot".into());
    }
    Ok(n.to_string())
}

/// One role's sound: the instrument with its patch, Keystone, the insert chain and part macros.
/// A bus or the master holds only an insert.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// Its name within the Style ("bass", "bass 2"): macros and role mappings use it.
    pub key: String,
    pub role: Role,
    /// The channel's (or insert's) name it was saved from.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<Instrument>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keystone: Option<KeystoneState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert: Option<InsertSound>,
    /// Up to 8 named macros of the part (a rack's macros once racks exist).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<PartMacro>,
}

/// A channel's instrument and how it plays: everything a Channel Rack channel holds except its
/// identity (id, name, colour), its routing and its notes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instrument {
    /// The instrument (Synth with Vertex, Pulse or Grove; sampler with Chop; Keys; …). A
    /// sampler's `source` (and a Hybrid's `sample`) is an index into [`Style::sounds`].
    #[serde(flatten)]
    pub src: ChannelSrc,
    pub vol: f32,
    pub pan: f32,
    pub root: u8,
    #[serde(default)]
    pub func: ChanFunc,
}

impl Instrument {
    fn role_fits(&self, role: Role) -> bool {
        role.plays()
    }

    /// Which instrument it is, for blending: two of the same kind interpolate their values.
    pub fn kind(&self) -> &'static str {
        match &self.src {
            ChannelSrc::Sample { chop: Some(_), .. } => "chop",
            ChannelSrc::Sample { .. } => "sampler",
            ChannelSrc::Synth { synth } if synth.pulse.is_some() => "pulse",
            ChannelSrc::Synth { synth } if synth.grove.is_some() => "grove",
            ChannelSrc::Synth { synth } if synth.vertex.as_ref().is_some_and(crate::dsp::suite::vstudio::is_full) => "vertex",
            ChannelSrc::Synth { .. } => "synth",
            ChannelSrc::Keys { .. } => "keys",
            ChannelSrc::MusicBox { .. } => "musicbox",
            ChannelSrc::Resonator { .. } => "resonator",
            ChannelSrc::Hybrid { .. } => "hybrid",
            ChannelSrc::Plugin { .. } => "plugin",
            ChannelSrc::Rack { .. } => "rack",
        }
    }
}

/// The sound index a sampler or Hybrid instrument plays, if any.
pub fn sound_ref(src: &ChannelSrc) -> Option<Id> {
    match src {
        ChannelSrc::Sample { source, .. } => Some(*source),
        ChannelSrc::Hybrid { hybrid } => hybrid.sample,
        _ => None,
    }
}

/// `src` with its sound reference replaced by `f(old)`.
pub fn map_sound(src: &ChannelSrc, f: impl FnOnce(Id) -> Id) -> ChannelSrc {
    let mut s = src.clone();
    match &mut s {
        ChannelSrc::Sample { source, .. } => *source = f(*source),
        ChannelSrc::Hybrid { hybrid } => {
            if let Some(x) = hybrid.sample.as_mut() {
                *x = f(*x);
            }
        }
        _ => {}
    }
    s
}

/// A mixer insert's sound: its effects in order (ids 0, no sidechain key), fader, pan, width and
/// strip EQ. Never its name, colour, routing or automation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InsertSound {
    pub fx: Vec<Fx>,
    pub vol: f32,
    pub pan: f32,
    pub width: f32,
    #[serde(default, skip_serializing_if = "StripEq::is_flat_default")]
    pub eq: StripEq,
    /// The effects alone: applying puts the chain on an insert and leaves its fader, pan, width
    /// and EQ as they are (a mixer FX chain loaded as a Style).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fx_only: bool,
}

/// Where a macro reaches inside a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Spot {
    /// A row of the instrument (Vertex, Pulse, Grove or Chop by row id; the built-in synth by
    /// its parameter id).
    Inst {
        row: String,
    },
    /// A row of the part's Keystone.
    Keystone {
        row: String,
    },
    /// A row of effect `index` of the part's chain.
    Fx {
        index: usize,
        row: String,
    },
    /// The dry/wet of effect `index`.
    FxMix {
        index: usize,
    },
    /// The channel's fader (0..1 fader position), pan (-1..1) and swing (0..1).
    ChanVol,
    ChanPan,
    ChanSwing,
    /// The insert's fader, pan and width.
    InsertVol,
    InsertPan,
    InsertWidth,
}

/// One target of a part macro: `spot` moves from `min` (knob at 0) to `max` (knob at 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartTarget {
    pub spot: Spot,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartMacro {
    pub name: String,
    #[serde(default)]
    pub targets: Vec<PartTarget>,
}

impl PartMacro {
    fn check_numbers(&self) -> Result<(), String> {
        if self.targets.iter().any(|t| !(t.min.is_finite() && t.max.is_finite())) {
            return Err(format!("macro {} has a range that is not a number", self.name));
        }
        Ok(())
    }
}

/// One target of a Style macro: a spot of part `part` (its key).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MacroTarget {
    pub part: String,
    pub spot: Spot,
    pub min: f64,
    pub max: f64,
}

/// A knob that moves several parts at once ("Grit", "Swing", "Space" …), at `value` (0..1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleMacro {
    pub name: String,
    pub value: f32,
    #[serde(default)]
    pub targets: Vec<MacroTarget>,
}

/// The groove: the template it came from and how much swing each part takes (the channel's
/// swing for a melodic part, Pulse's Swing row for a Pulse kit), by part key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Groove {
    /// The groove template by name (a Pulse genre style's grooves), shown and blended as a choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// Channel swing 0..1 per part.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub swing: BTreeMap<String, f32>,
    /// Pulse's Swing row (0..100 %) per Pulse part.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pulse: BTreeMap<String, f64>,
}

/// The theory: the key and scale the Style was made in. Keystone's settings are kept in scale
/// degrees (Follow song key on), so they follow any song's key; a Keystone with its own fixed
/// key is moved by the distance between this key and the song's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theory {
    #[serde(default)]
    pub key: Option<u8>,
    /// The project scale id (`Project::scale`).
    pub scale: u32,
}

/// How the song moves against the beat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Feel {
    Straight,
    Halftime,
    Shuffle,
}

/// The song-wide settings: tempo and range, feel, the Compass Blueprint it links to (never its
/// sections or clips) with the contrast of its energy curve, and the Build presets it uses per
/// section kind (references, not copies).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongSettings {
    pub bpm: f64,
    pub bpm_lo: f64,
    pub bpm_hi: f64,
    pub feel: Feel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<String>,
    /// The energy curve's contrast (Compass's target curve, 0..1).
    #[serde(default = "half")]
    pub contrast: f32,
    /// Build or Wash presets by section kind (`"build"` → preset name).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub moves: BTreeMap<String, String>,
}

fn half() -> f32 {
    0.5
}

/// The mix targets, as the numbers Lens already uses: its loudness target (`target` pick and
/// the custom and club LUFS), the true-peak ceiling, mono below a frequency, the bass side limit
/// and a tonal-balance curve (Compass's 9 bands, dB against the loudness; empty: none).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixTargets {
    pub target: f64,
    pub lufs: f64,
    pub club_lo: f64,
    pub club_hi: f64,
    pub peak: f64,
    pub mono_hz: f64,
    pub side_low: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tonal: Vec<f32>,
}

impl MixTargets {
    /// The Lens rows they set, with their values.
    pub fn rows(&self) -> [(&'static str, f64); 7] {
        [
            ("target", self.target),
            ("custom", self.lufs),
            ("clublo", self.club_lo),
            ("clubhi", self.club_hi),
            ("peak", self.peak),
            ("monohz", self.mono_hz),
            ("sidelow", self.side_low),
        ]
    }

    fn numbers(&self) -> [f64; 7] {
        self.rows().map(|(_, v)| v)
    }

    /// Lens's defaults (Stream target, -14 LUFS, -1 dBTP, mono below 120 Hz).
    pub fn lens_default() -> MixTargets {
        let t = crate::dsp::suite::studio::table(crate::model::FxKind::Lens).unwrap_or(&[]);
        let d = |id: &str| t.iter().find(|r| r.id == id).map_or(0.0, |r| r.def);
        MixTargets {
            target: d("target"),
            lufs: d("custom"),
            club_lo: d("clublo"),
            club_hi: d("clubhi"),
            peak: d("peak"),
            mono_hz: d("monohz"),
            side_low: d("sidelow"),
            tonal: Vec::new(),
        }
    }

    /// The targets a Lens's rows hold (its defaults where a row is missing).
    pub fn of_lens(fx: &Fx) -> MixTargets {
        let mut m = MixTargets::lens_default();
        let g = |id: &str, d: f64| fx.params.get(id).copied().unwrap_or(d);
        m.target = g("target", m.target);
        m.lufs = g("custom", m.lufs);
        m.club_lo = g("clublo", m.club_lo);
        m.club_hi = g("clubhi", m.club_hi);
        m.peak = g("peak", m.peak);
        m.mono_hz = g("monohz", m.mono_hz);
        m.side_low = g("sidelow", m.side_low);
        m
    }
}

/// Where a sound may travel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Licence {
    /// Your own recording: may go inside a shared Style.
    Own,
    /// One of StinStudio's bundled sounds: may go inside.
    Bundled,
    /// From a pack, a sample service, a reference: travels as a fingerprint only.
    ThirdParty,
    /// Marked not to be passed on: fingerprint only.
    NoRedistribution,
    /// No known licence: fingerprint only.
    Unknown,
}

impl Licence {
    /// Whether the audio itself may go inside an exported `.stinstyle`.
    pub fn may_travel(self) -> bool {
        matches!(self, Licence::Own | Licence::Bundled)
    }
}

/// A sample a part plays: by content hash (and Dig fingerprint when Dig is there), so a missing
/// file can be found again or replaced by the nearest sound in the library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    pub name: String,
    /// FNV-1a 64 of the file's bytes, hex.
    pub hash: String,
    pub licence: Licence,
    /// Where it was when saved (a library path for a bundled sound).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Dig's fingerprint, when Dig made one (see [`SoundFinder`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<Vec<f32>>,
    /// The audio's name inside an exported `.stinstyle`, when it travels with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// Dig's side of Styles (Dig is not in this build: see "Plugging in"). A Style records each sound
/// by hash and asks Dig for a fingerprint when saving and for the nearest sound in the user's
/// library when the file is missing.
pub trait SoundFinder: Send + Sync {
    /// The fingerprint of a file, if the finder makes them.
    fn fingerprint(&self, _path: &std::path::Path) -> Option<Vec<f32>> {
        None
    }
    /// The nearest sound in the user's library to `sound` (by fingerprint), if any.
    fn nearest(&self, _sound: &Sound) -> Option<std::path::PathBuf> {
        None
    }
}

/// No finder: hashes only, no replacements (until Dig plugs in).
pub struct NoFinder;
impl SoundFinder for NoFinder {}

/// FNV-1a 64 over `bytes`, as 16 hex digits.
pub fn content_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The content hash of the file at `path` (a library path resolved first); for a file that
/// cannot be read, a hash of its path, marked so (`path:` first) it never matches real audio.
pub fn file_hash(path: &str) -> String {
    let resolved =
        if path.starts_with(crate::factory::SCHEME) { crate::factory::resolve(path) } else { Some(std::path::PathBuf::from(path)) };
    if let Some(ff) = crate::factory::embedded(path) {
        return content_hash(ff.bytes);
    }
    match resolved.and_then(|p| std::fs::read(p).ok()) {
        Some(b) => content_hash(&b),
        None => format!("path:{}", content_hash(path.as_bytes())),
    }
}

/// What a sound's licence most likely is from where it lives: a bundled library sound, a known
/// pack or sample service (third party), else unknown (the user marks their own recordings).
pub fn guess_licence(path: &str) -> Licence {
    if path.starts_with(crate::factory::SCHEME) {
        return Licence::Bundled;
    }
    let l = path.to_lowercase().replace('\\', "/");
    const THIRD: [&str; 10] =
        ["splice", "looperman", "loopmasters", "cymatics", "freesound", "sample pack", "samplepack", "/packs/", "reference", "acapella"];
    if THIRD.iter().any(|w| l.contains(w)) {
        Licence::ThirdParty
    } else {
        Licence::Unknown
    }
}

// ------------------------------------------------------------------ the applied Style

/// The Style a song was last given, kept in the project (`stin.style`) so its macros sit in the
/// mixer header and move the song: each macro's targets resolved to the song's channels, effects
/// and inserts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleLink {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<LinkedMacro>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkedMacro {
    pub name: String,
    pub value: f32,
    #[serde(default)]
    pub targets: Vec<LinkedTarget>,
}

/// A macro target in the song: an automatable row of a channel, an effect or an insert.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LinkedTarget {
    Inst { chan: Id, row: String, min: f64, max: f64 },
    Keystone { chan: Id, row: String, min: f64, max: f64 },
    Fx { fx: Id, row: String, min: f64, max: f64 },
    FxMix { fx: Id, min: f64, max: f64 },
    ChanVol { chan: Id, min: f64, max: f64 },
    ChanPan { chan: Id, min: f64, max: f64 },
    ChanSwing { chan: Id, min: f64, max: f64 },
    InsertVol { insert: Id, min: f64, max: f64 },
    InsertPan { insert: Id, min: f64, max: f64 },
    InsertWidth { insert: Id, min: f64, max: f64 },
}

impl LinkedTarget {
    pub fn range(&self) -> (f64, f64) {
        match self {
            LinkedTarget::Inst { min, max, .. }
            | LinkedTarget::Keystone { min, max, .. }
            | LinkedTarget::Fx { min, max, .. }
            | LinkedTarget::FxMix { min, max, .. }
            | LinkedTarget::ChanVol { min, max, .. }
            | LinkedTarget::ChanPan { min, max, .. }
            | LinkedTarget::ChanSwing { min, max, .. }
            | LinkedTarget::InsertVol { min, max, .. }
            | LinkedTarget::InsertPan { min, max, .. }
            | LinkedTarget::InsertWidth { min, max, .. } => (*min, *max),
        }
    }
}

impl StyleLink {
    /// Whether every number is finite and every macro value in 0..1.
    pub fn valid(&self) -> bool {
        self.macros.len() <= MAX_MACROS
            && self.macros.iter().all(|m| {
                m.value.is_finite()
                    && (0.0..=1.0).contains(&m.value)
                    && m.targets.iter().all(|t| {
                        let (a, b) = t.range();
                        a.is_finite() && b.is_finite()
                    })
            })
    }
}

#[cfg(test)]
mod tests;
