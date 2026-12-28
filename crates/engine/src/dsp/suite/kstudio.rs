//! The studio side of Keystone on a channel: the note slot in front of the channel's
//! instrument. A channel's Keystone lives in the project ([`crate::model::StinProject::keystone`],
//! by channel id); the engine runs it inside the channel's instrument instance
//! ([`crate::plug::PlugInst`]: hosted plugins, Vertex's Full engine, Pulse, Chop), where the
//! channel's notes pass through it on their way to the instrument. Everything is built here, off
//! the audio thread, and reaches the instance as [`SlotData`] through `Cmd::PlugData`.
//!
//! The style browser: a genre style and a part (bass, chords, arp, hook) set the channel's
//! Keystone ([`style_state`]), in the song's key (the Follow-song-key row on, the song key handed
//! over with [`slot`]); it plays at once on the channel's instrument while the song plays, and
//! "Use as notes" prints it into a pattern ([`pattern_notes`]), which the MIDI export writes out.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::keystone::library::{self, Part, GENRES, PARTS};
use super::keystone::params::{idx, N, TABLE};
use super::keystone::theory::{self, Key};
use super::keystone::{Keystone, LinkBus, NoteBuf};
use super::kit::{self, ParamDef};
use crate::model::{Id, KeystoneState, Project};
use crate::processor::FxData;

/// Keystone's parameter table.
pub fn table() -> &'static [ParamDef] {
    &TABLE
}

/// A channel's Keystone, if it has one.
pub fn state(p: &Project, chan: Id) -> Option<&KeystoneState> {
    p.stin.keystone.get(&chan)
}

/// The song key as Keystone reads it; `None` when the song has none.
pub fn song_key(p: &Project) -> Option<Key> {
    p.key.map(|k| Key::new(k, theory::from_project_scale(p.scale)))
}

/// The values `s` stands for, in row order: its saved values by row id, defaults for the rest,
/// each made safe for its row.
pub fn values(s: &KeystoneState) -> Vec<f32> {
    TABLE.iter().map(|d| kit::sanitize_one(d, s.params.get(d.id).copied().unwrap_or(d.def) as f32)).collect()
}

/// The part a state's style plays (`KeystoneState::part`).
fn part_of(i: u8) -> Part {
    PARTS[(i as usize).min(PARTS.len() - 1)]
}

/// The channel Keystone for genre style `gi`'s part `part` with `seed`, in the song's key: its
/// root (A when the song has no key) and, with a song key, the Follow-song-key row on so the
/// progression follows the song's scale too.
pub fn style_state(gi: usize, part: u8, seed: u32, p: &Project) -> KeystoneState {
    let root = p.key.unwrap_or(9);
    let mut v = library::genre_values(gi, part_of(part), root, seed);
    v[idx::FOLLOW_KEY] = if p.key.is_some() { 1.0 } else { 0.0 };
    let params: BTreeMap<String, f64> = TABLE
        .iter()
        .zip(v.iter())
        .filter(|(d, x)| (f64::from(**x) - d.def).abs() > 1e-9)
        .map(|(d, x)| (d.id.to_owned(), f64::from(*x)))
        .collect();
    KeystoneState { params, style: Some(gi.min(GENRES.len() - 1) as u32), part, seed }
}

/// What the note slot of an instrument instance takes (`Cmd::PlugData`): a whole slot to put in
/// front of the instrument, a new value set, the song key, or the slot to take away. What the
/// instance hands back (the old slot or value set) rides back in the same box, so nothing is
/// allocated or freed on the audio thread.
pub enum SlotData {
    Attach(Box<NoteSlot>),
    Values(FxData),
    Key(Option<Key>),
    Detach,
    /// What came back.
    Old(Option<Box<NoteSlot>>),
    OldValues(Option<FxData>),
}

/// Keystone in front of an instrument, with its output buffer.
pub struct NoteSlot {
    pub ks: Keystone,
    pub out: NoteBuf,
}

/// A ready slot for Keystone state `s` in project `p` (off the audio thread).
///
/// `link` is the song's one Link bus: a Leader publishes the chord it plays there, a Follower
/// plays over it (an Off slot ignores it).
pub fn slot(s: &KeystoneState, p: &Project, link: &Arc<LinkBus>) -> Box<NoteSlot> {
    let mut ks = Keystone::new();
    ks.set_link(Some(link.clone()));
    ks.set_values(&values(s));
    ks.set_song_key(song_key(p));
    if let Some(gi) = s.style {
        ks.set_kick_mask(GENRES[(gi as usize).min(GENRES.len() - 1)].kick);
    }
    Box::new(NoteSlot { ks, out: NoteBuf::default() })
}

/// Instrument `inst` for channel `chan` as an instance, with the channel's Keystone in front of
/// it when it has one (an offline render's own instances).
pub fn instance(
    chan: Id,
    inst: Box<dyn crate::processor::Instrument>,
    max_block: usize,
    p: &Project,
    link: &Arc<LinkBus>,
) -> Box<crate::plug::PlugInst> {
    let mut pi = crate::plug::PlugInst::new(chan, inst, max_block);
    if let Some(s) = state(p, chan) {
        pi.set_notes(Some(slot(s, p, link)));
    }
    Box::new(pi)
}

/// `v` (from [`values`]) as the data a running slot takes.
pub fn values_data(v: &[f32]) -> FxData {
    let mut b = kit::values_box::<N>(&TABLE);
    let n = v.len().min(N);
    b[..n].copy_from_slice(&v[..n]);
    Box::new(SlotData::Values(b))
}

/// `bars` bars of channel `chan`'s Keystone as Piano roll notes on that channel, from the song
/// start, played as the live slot plays them (its style's kick figure, the song key and tempo).
pub fn pattern_notes(s: &KeystoneState, p: &Project, chan: Id, bars: u32) -> Vec<crate::model::Note> {
    let input = s.style.map(|gi| library::genre_input(gi as usize)).unwrap_or_default();
    let notes = Keystone::print(&values(s), song_key(p), input, bars.clamp(1, 16), p.bpm.clamp(20.0, 999.0), &[]);
    library::to_model_notes(&notes, chan)
}

/// One bar of the Teach overlay: what channel `chan`'s Keystone plays there, named.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeachBar {
    /// The chord (or, for a line of single notes, the notes) it plays, as "Am" or "A C E".
    pub name: String,
    /// The chord's numeral in the key ("i", "VI", "iv°"), when its root is in the key.
    pub numeral: Option<String>,
}

/// The Teach overlay: the key Keystone plays in and its first `bars` bars, each bar's chord and
/// numeral in that key (the same notes as [`pattern_notes`]).
pub fn teach(s: &KeystoneState, p: &Project, chan: Id, bars: u32) -> (String, Vec<TeachBar>) {
    const NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
    let v = values(s);
    let key = match song_key(p) {
        Some(k) if v[idx::FOLLOW_KEY] > 0.5 => k,
        _ => Key::new(v[idx::KEY].round() as u8, v[idx::SCALE].round() as usize),
    };
    let minor = key.contains(i32::from(key.root) + 3) && !key.contains(i32::from(key.root) + 4);
    let key_name = format!("{} {}", NAMES[usize::from(key.root % 12)], if minor { "minor" } else { "major" });
    let notes = pattern_notes(s, p, chan, bars);
    let out = (0..bars.clamp(1, 16))
        .map(|b| {
            let mut ps: Vec<u8> = notes.iter().filter(|n| (n.step / 16.0).floor() as u32 == b).filter_map(|n| n.p).collect();
            ps.sort_unstable();
            ps.dedup();
            match theory::name_notes(&ps).filter(|_| ps.len() >= 3) {
                Some((root, q)) => {
                    let m = q.suffix().starts_with('m') && !q.suffix().starts_with("maj");
                    let dim = q.suffix().contains("dim");
                    let (d, exact) = key.degree_of(i32::from(root) + 60);
                    let numeral = (exact && key.len() == 7).then(|| {
                        let r = ["I", "II", "III", "IV", "V", "VI", "VII"][d.rem_euclid(7) as usize];
                        if dim {
                            format!("{}°", r.to_lowercase())
                        } else if m {
                            r.to_lowercase()
                        } else {
                            r.to_string()
                        }
                    });
                    TeachBar { name: format!("{}{}", NAMES[usize::from(root % 12)], q.suffix()), numeral }
                }
                None => {
                    let mut pcs: Vec<u8> = ps.iter().map(|p| p % 12).collect();
                    pcs.dedup();
                    pcs.truncate(4);
                    let name = if pcs.is_empty() {
                        "—".to_string()
                    } else {
                        pcs.iter().map(|p| NAMES[usize::from(*p)]).collect::<Vec<_>>().join(" ")
                    };
                    TeachBar { name, numeral: None }
                }
            }
        })
        .collect();
    (key_name, out)
}

/// [`pattern_notes`] as new pattern `id` of `bars` bars, named after the style and part.
pub fn pattern(s: &KeystoneState, p: &Project, chan: Id, id: Id, bars: u32) -> crate::model::Pattern {
    let bars = bars.clamp(1, 16);
    let name = match s.style {
        Some(gi) => format!("{} {}", GENRES[(gi as usize).min(GENRES.len() - 1)].name, part_of(s.part).name()),
        None => "Keystone".to_owned(),
    };
    crate::model::Pattern {
        id,
        name,
        color: "#c4a9ee".into(),
        len: f64::from(bars) * 4.0,
        min_len: f64::from(bars) * 4.0,
        bar: 4.0,
        notes: pattern_notes(s, p, chan, bars),
        swing: 0.0,
        channel_loops: BTreeMap::new(),
        channel_rates: BTreeMap::new(),
        channel_loop_modes: BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }
}

/// What the studio's style browser lists.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeystoneCatalog {
    pub params: &'static [ParamDef],
    pub styles: Vec<StyleInfo>,
    pub parts: Vec<&'static str>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleInfo {
    pub name: &'static str,
    pub family: &'static str,
    pub bpm: f32,
}

pub fn catalog() -> KeystoneCatalog {
    KeystoneCatalog {
        params: table(),
        styles: GENRES.iter().map(|g| StyleInfo { name: g.name, family: g.family, bpm: g.bpm }).collect(),
        parts: PARTS.iter().map(|p| p.name()).collect(),
    }
}

/// Channels whose Keystone runs live: those with an instrument instance (hosted plugin, Vertex's
/// Full engine, Pulse, Grove, Chop) and built-in Synth channels with a Keystone ([`synth_patch`]).
/// Other channels' Keystone (samplers, Keys, Hybrid) still prints its notes.
pub fn runs_live(c: &crate::model::Channel, p: &Project) -> bool {
    !c.frozen
        && (matches!(c.src, crate::model::ChannelSrc::Plugin { .. })
            || super::vstudio::full(c).is_some()
            || super::pstudio::full(c).is_some()
            || super::gstudio::full(c).is_some()
            || super::cstudio::full(c).is_some()
            || synth_patch(c, p).is_some())
}

/// The built-in synth patch of a Synth channel with a Keystone (Vertex's Classic engine
/// included): such a channel plays its synth as an instrument instance ([`SynthInstrument`]) so
/// its notes can pass through Keystone first. `None` for every other channel (a Hybrid keeps
/// its synth path: its sample layer lives on the audio thread's keys bank).
pub fn synth_patch(c: &crate::model::Channel, p: &Project) -> Option<crate::poly::Patch> {
    if !p.stin.keystone.contains_key(&c.id)
        || super::vstudio::full(c).is_some()
        || super::pstudio::full(c).is_some()
        || super::gstudio::full(c).is_some()
    {
        return None;
    }
    match &c.src {
        crate::model::ChannelSrc::Synth { synth } => Some(crate::poly::params::resolve(synth)),
        _ => None,
    }
}

/// The built-in synth as an instrument: notes become its keys at their sample offsets (the
/// block is rendered in pieces between events), a `Box<Patch>` through `swap_data` is a patch
/// edit. Lets a Synth channel play through Keystone's note slot.
pub struct SynthInstrument {
    synth: crate::poly::SynthInst,
    /// Note id → key, for note-offs (live keys are by key in the synth).
    ids: [(i32, u8); 64],
}

impl SynthInstrument {
    pub fn new(synth: crate::poly::SynthInst) -> Self {
        Self { synth, ids: [(0, 0); 64] }
    }

    fn render(&mut self, a: usize, b: usize, l: &mut [f32], r: &mut [f32], bpm: f64) {
        if b <= a {
            return;
        }
        let (l, r) = (&mut l[a..b], &mut r[a..b]);
        self.synth.process(b - a, bpm, 1.0, 1.0, |off, x, y| {
            let n = x.len().min(l.len().saturating_sub(off));
            l[off..off + n].copy_from_slice(&x[..n]);
            r[off..off + n].copy_from_slice(&y[..n]);
        });
    }
}

impl crate::processor::Instrument for SynthInstrument {
    fn prepare(&mut self, _sample_rate: f32, _max_block: usize) {}

    fn process(&mut self, events: &[crate::processor::InstEvent], l: &mut [f32], r: &mut [f32], ctx: &crate::processor::ProcessCtx) {
        use crate::processor::InstMsg;
        let n = l.len().min(r.len());
        l[..n].fill(0.0);
        r[..n].fill(0.0);
        let mut at = 0;
        for e in events {
            let off = (e.offset as usize).min(n);
            self.render(at, off, l, r, ctx.bpm);
            at = at.max(off);
            match e.msg {
                InstMsg::NoteOn { key, vel, id, .. } => {
                    if let Some(slot) = self.ids.iter_mut().find(|s| s.0 == 0) {
                        *slot = (id, key);
                    }
                    self.synth.key_down(key, vel, crate::synth::Dest::Track(0));
                }
                InstMsg::NoteOff { key, id } => {
                    let k = match self.ids.iter_mut().find(|s| s.0 == id) {
                        Some(s) => {
                            s.0 = 0;
                            s.1
                        }
                        None => key,
                    };
                    self.synth.key_up(k);
                }
                InstMsg::Control { cc, value } if cc == crate::plug::CC_SUSTAIN => self.synth.sustain(value >= 0.5),
                InstMsg::Control { cc, value } if cc == crate::plug::CC_MOD_WHEEL => self.synth.set_wheel(value),
                InstMsg::Bend(v) => self.synth.set_bend((v - 0.5) * 2.0 * crate::midi::BEND_RANGE),
                _ => {}
            }
        }
        self.render(at, n, l, r, ctx.bpm);
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        match data.downcast::<crate::poly::Patch>() {
            Ok(p) => {
                self.synth.set_patch(&p);
                Some(p)
            }
            Err(d) => Some(d),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_state_is_in_the_song_key_and_prints_notes() {
        let mut p = crate::demo::empty_project();
        p.key = Some(7); // G
        p.scale = 2; // minor
        let deep = library::find("Deep house").unwrap();
        let s = style_state(deep, 1, 0, &p);
        assert_eq!(s.style, Some(deep as u32));
        let v = values(&s);
        assert_eq!(v[idx::FOLLOW_KEY], 1.0);
        let notes = pattern_notes(&s, &p, 5, 4);
        assert!(!notes.is_empty());
        let g_minor = [7u8, 9, 10, 0, 2, 3, 5];
        assert!(notes.iter().all(|n| n.p.is_some_and(|k| g_minor.contains(&(k % 12)))), "every note in G minor");
        assert!(notes.iter().all(|n| n.ch == 5));
    }
}
