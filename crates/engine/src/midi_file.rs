//! Standard MIDI files: reading the notes of a `.mid` (format 0 or 1) into parts, writing parts
//! as a format 1 file, and the General MIDI names and instrument choices an import uses.
//!
//! Pure data: no project, no engine. Times are beats (quarter notes).

use std::collections::HashMap;

use midly::num::{u15, u24, u28, u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use serde::Serialize;

/// The most notes one import takes (a whole orchestral score is a few tens of thousands).
pub const MAX_NOTES: usize = 200_000;
/// Ticks per beat of the files StinStudio writes: a 1/16 step is 240 ticks, a 1/64 triplet is exact.
pub const PPQ: u16 = 960;
/// The General MIDI drum channel (channel 10, counted from 0).
pub const DRUM_CHANNEL: u8 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SmfNote {
    pub key: u8,
    /// 1..=127.
    pub vel: u8,
    /// Beats from the start of the file.
    pub start: f64,
    /// Beats.
    pub len: f64,
}

/// A time-signature change in the file: from this beat on, a bar counts `num` units of
/// `1/den` (4 = quarter notes). Only the changes are listed — the signature the file
/// starts in is the first one, or none: 4/4 is implied, as MIDI does.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmfSig {
    pub beat: f64,
    pub num: u8,
    /// The unit's denominator (a power of two: 1, 2, 4, 8 … 64).
    pub den: u16,
}

/// A controller move in a file: CC `cc` to `value` (0..127) at `beat`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SmfCc {
    /// Beats from the start of the file.
    pub beat: f64,
    pub cc: u8,
    pub value: u8,
}

/// The most controller moves one import takes (a busy hour of a hand on two knobs).
pub const MAX_CCS: usize = 1 << 20;

/// The notes one MIDI channel plays in one track.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// Track index in the file.
    pub track: usize,
    /// MIDI channel 0..=15 (9 = drums).
    pub channel: u8,
    /// The track's name, or the instrument's when the track has none.
    pub name: String,
    /// General MIDI program of the channel's first program change.
    pub program: Option<u8>,
    pub notes: Vec<SmfNote>,
    /// The channel's controller moves in the track, in time order (not the sustain pedal 64,
    /// whose holds are not notes' lengths here, nor the channel-mode messages 120..=127).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ccs: Vec<SmfCc>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiFile {
    pub format: u8,
    /// Ticks per beat of the file.
    pub ppq: u16,
    /// The tempo the file sets at tick 0 (none = the MIDI default of 120 is implied, and a
    /// later `tempo_points` entry may change it mid-file).
    pub bpm: Option<f64>,
    /// Tempo changes after the first, as the file plays them (the number only; the map itself
    /// is [`MidiFile::tempo_points`]).
    pub tempo_changes: usize,
    /// The file's tempo changes as points for the project's tempo map (`beat` in quarters,
    /// `bpm` rounded from the event's µs). Events at tick 0 are not here — they are the base
    /// tempo (`bpm`); events that repeat the running tempo are not here either. At most
    /// [`crate::model::MAX_TEMPO_POINTS`] (a file is data: the op path's cap applies on load).
    pub tempo_points: Vec<SmfTempo>,
    /// The file's meter changes (empty = 4/4 throughout, or only the opener).
    pub sig_points: Vec<SmfSig>,
    pub parts: Vec<Part>,
    /// What the import cannot keep (tempo changes, meters finer than 1/16 …).
    pub warnings: Vec<String>,
    /// Beats, the end of the last note.
    pub end: f64,
}

/// One tempo change a MIDI file sets, for [`MidiFile::tempo_points`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SmfTempo {
    /// Beats (quarters) from the start of the file.
    pub beat: f64,
    pub bpm: f64,
}

/// Reads a standard MIDI file.
pub fn parse(bytes: &[u8]) -> Result<MidiFile, String> {
    let smf = Smf::parse(bytes).map_err(|e| format!("not a MIDI file: {e}"))?;
    let format = match smf.header.format {
        Format::SingleTrack => 0,
        Format::Parallel => 1,
        Format::Sequential => return Err("a format 2 MIDI file (independent sequences) is not supported".into()),
    };
    let ppq = match smf.header.timing {
        Timing::Metrical(t) => t.as_int(),
        Timing::Timecode(..) => return Err("a MIDI file timed in SMPTE frames is not supported (only beats)".into()),
    };
    if ppq == 0 {
        return Err("the MIDI file has 0 ticks per beat".into());
    }
    let beats = |tick: u64| tick as f64 / f64::from(ppq);
    let mut tempos: Vec<(u64, u32)> = vec![];
    let mut sigs: Vec<(u64, u8, u16)> = vec![];
    let mut too_deep = false;
    let mut parts: Vec<Part> = vec![];
    let mut total = 0usize;
    let mut total_cc = 0usize;
    for (ti, track) in smf.tracks.iter().enumerate() {
        let mut tick = 0u64;
        let mut name: Option<String> = None;
        let mut instrument: Option<String> = None;
        let mut program: HashMap<u8, u8> = HashMap::new();
        // (channel, key) → note-on (tick, velocity), oldest first: a key struck again before
        // its note-off ends the oldest one first, as synthesizers do
        let mut open: HashMap<(u8, u8), Vec<(u64, u8)>> = HashMap::new();
        let mut notes: HashMap<u8, Vec<SmfNote>> = HashMap::new();
        let mut ccs: HashMap<u8, Vec<SmfCc>> = HashMap::new();
        let close = |notes: &mut HashMap<u8, Vec<SmfNote>>, ch: u8, key: u8, on: (u64, u8), off: u64| {
            notes.entry(ch).or_default().push(SmfNote { key, vel: on.1, start: beats(on.0), len: beats(off.max(on.0 + 1) - on.0) });
        };
        for ev in track {
            tick += u64::from(ev.delta.as_int());
            match ev.kind {
                TrackEventKind::Midi { channel, message } => {
                    let ch = channel.as_int();
                    match message {
                        MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                            total += 1;
                            if total > MAX_NOTES {
                                return Err(format!("the MIDI file has more than {MAX_NOTES} notes"));
                            }
                            open.entry((ch, key.as_int())).or_default().push((tick, vel.as_int()));
                        }
                        MidiMessage::NoteOn { key, .. } | MidiMessage::NoteOff { key, .. } => {
                            let k = key.as_int();
                            if let Some(stack) = open.get_mut(&(ch, k)) {
                                if !stack.is_empty() {
                                    let on = stack.remove(0);
                                    close(&mut notes, ch, k, on, tick);
                                }
                            }
                        }
                        MidiMessage::ProgramChange { program: p } => {
                            program.entry(ch).or_insert(p.as_int());
                        }
                        MidiMessage::Controller { controller, value } if crate::model::cc_lane_ok(controller.as_int()) => {
                            total_cc += 1;
                            if total_cc <= MAX_CCS {
                                ccs.entry(ch).or_default().push(SmfCc {
                                    beat: beats(tick),
                                    cc: controller.as_int(),
                                    value: value.as_int(),
                                });
                            }
                        }
                        _ => {}
                    }
                }
                TrackEventKind::Meta(m) => match m {
                    MetaMessage::Tempo(us) => tempos.push((tick, us.as_int())),
                    MetaMessage::TrackName(b) if name.is_none() => name = text(b),
                    MetaMessage::InstrumentName(b) if instrument.is_none() => instrument = text(b),
                    MetaMessage::TimeSignature(n, d, ..) => {
                        let raw = 1u16 << d.min(6);
                        if raw > 16 {
                            too_deep = true;
                        }
                        sigs.push((tick, n.max(1), raw.min(16)));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        // notes still held at the end of the track end there
        for ((ch, key), stack) in open {
            for on in stack {
                close(&mut notes, ch, key, on, tick);
            }
        }
        let several = notes.len() > 1;
        let mut chans: Vec<u8> = notes.keys().copied().collect();
        chans.sort_unstable();
        for ch in chans {
            let mut list = notes.remove(&ch).unwrap_or_default();
            list.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
            let prog = program.get(&ch).copied();
            let fallback = if ch == DRUM_CHANNEL { "Drums".to_string() } else { prog.map(gm_name).unwrap_or("Piano").to_string() };
            // a format 0 file (or a track playing several channels) names each part by its instrument
            let name = match (&name, several) {
                (Some(n), false) => n.clone(),
                (Some(n), true) => format!("{n} · {fallback}"),
                (None, _) => instrument.clone().filter(|_| !several).unwrap_or(fallback),
            };
            // a channel's controller moves go with its notes (moves on a channel without notes have
            // nothing to play into)
            let cc = ccs.remove(&ch).unwrap_or_default();
            parts.push(Part { track: ti, channel: ch, name, program: prog, notes: list, ccs: cc });
        }
    }
    tempos.sort_by_key(|t| t.0);
    // signatures fold to their changes: per tick the last event wins, then an event is a
    // point only against the running signature — which starts at MIDI's implied 4/4. An
    // opener other than 4/4 keeps its beat-0 point (a project cannot imply a meter the
    // way a file can); a 3/4 file restamped every bar becomes that one point, not 200.
    sigs.sort_by_key(|s| s.0);
    let mut folded: Vec<(u64, u8, u16)> = vec![];
    for (tick, num, den) in sigs {
        match folded.last_mut() {
            Some(l) if l.0 == tick => *l = (tick, num, den),
            _ => folded.push((tick, num, den)),
        }
    }
    let mut running = (4u8, 4u16);
    let mut sig_points: Vec<SmfSig> = vec![];
    for (tick, num, den) in folded {
        if (num, den) != running {
            sig_points.push(SmfSig { beat: beats(tick), num, den });
            running = (num, den);
        }
    }
    let mut warnings = vec![];
    // microseconds per beat are whole numbers: 97 BPM is stored as 96.99995, read back as 97
    let us_to_bpm = |us: u32| (60_000_000_000.0 / f64::from(us.max(1))).round() / 1000.0;
    // the base tempo is what the file sets at tick 0 (last one there wins); without one the
    // MIDI default of 120 governs until the file's first change — which `tempo_points` carries
    let bpm = tempos.iter().take_while(|t| t.0 == 0).last().map(|t| us_to_bpm(t.1));
    // the changes after tick 0 become the project's tempo map: the last event at each tick
    // wins, and only changes of the running tempo become points (a tick that ends where it
    // started leaves no residue to spend the point cap on)
    let mut last_at_tick: Vec<(u64, u32)> = vec![];
    for (tick, us) in tempos.iter().filter(|t| t.0 > 0) {
        match last_at_tick.last_mut() {
            Some(l) if l.0 == *tick => l.1 = *us,
            _ => last_at_tick.push((*tick, *us)),
        }
    }
    let mut tempo_points: Vec<SmfTempo> = vec![];
    let mut running_tempo = bpm.unwrap_or(120.0);
    for (tick, us) in last_at_tick {
        let b = us_to_bpm(us);
        if b != running_tempo {
            tempo_points.push(SmfTempo { beat: beats(tick), bpm: b });
            running_tempo = b;
        }
    }
    if tempo_points.len() > crate::model::MAX_TEMPO_POINTS {
        warnings.push(format!(
            "the file has more than {} tempo changes: keeping the first {}",
            crate::model::MAX_TEMPO_POINTS,
            crate::model::MAX_TEMPO_POINTS
        ));
        tempo_points.truncate(crate::model::MAX_TEMPO_POINTS);
    }
    // the op path refuses more meters than the map holds: keep the first ones, like the tempo
    if sig_points.len() > crate::model::MAX_SIG_POINTS {
        warnings.push(format!(
            "the file has more than {} meter changes: keeping the first {}",
            crate::model::MAX_SIG_POINTS,
            crate::model::MAX_SIG_POINTS
        ));
        sig_points.truncate(crate::model::MAX_SIG_POINTS);
    }
    let tempo_changes = tempos.windows(2).filter(|w| w[0].1 != w[1].1).count();
    if too_deep {
        warnings.push("the file's meters use units finer than a 16th: those bars read as their 16th-unit length".into());
    }
    let end = parts.iter().flat_map(|p| &p.notes).map(|n| n.start + n.len).fold(0.0, f64::max);
    Ok(MidiFile { format, ppq, bpm, tempo_changes, tempo_points, sig_points, parts, warnings, end })
}

fn text(b: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(b).trim().trim_matches('\0').to_string();
    (!s.is_empty()).then_some(s)
}

/// A track of a file to write.
#[derive(Clone, Debug)]
pub struct OutTrack {
    pub name: String,
    pub channel: u8,
    pub program: Option<u8>,
    pub notes: Vec<SmfNote>,
}

/// What a track writes beyond [`OutTrack`]: each note's own MIDI channel (as many as its
/// notes, in their order; empty: every note on the track's channel) and its controller moves
/// (on the track's channel).
#[derive(Clone, Debug, Default)]
pub struct TrackMore {
    pub note_channels: Vec<u8>,
    pub ccs: Vec<SmfCc>,
}

/// [`write`] with each track's [`TrackMore`] (`more[i]` for `tracks[i]`; missing ones write
/// as [`write`] does).
pub fn write_more(
    tempo_events: &[(f64, f64)],
    title: &str,
    tracks: &[OutTrack],
    sigs: &[(f64, u8, u8)],
    more: &[TrackMore],
) -> Result<Vec<u8>, String> {
    write_inner(tempo_events, title, tracks, sigs, more)
}

/// A format 1 file: a tempo track (the tempo events, then the signatures), then one track
/// per part. `tempo_events` are `(beat, bpm)` in play order — the caller serializes the
/// project's map (holds once, ramps stepped per beat at each interval's effective BPM,
/// [`crate::engine`]'s `Project::midi_tempo_events`), so this stays pure data: the events
/// are placed at their ticks, the first must be beat 0. `sigs` are `(beat, num, den)`
/// changes (den the unit's denominator: 4/4 is `(0, 4, 4)`); an empty list, or one not
/// starting at beat 0, writes the 4/4 opener at tick 0 first.
pub fn write(tempo_events: &[(f64, f64)], title: &str, tracks: &[OutTrack], sigs: &[(f64, u8, u8)]) -> Result<Vec<u8>, String> {
    write_inner(tempo_events, title, tracks, sigs, &[])
}

fn write_inner(
    tempo_events: &[(f64, f64)],
    title: &str,
    tracks: &[OutTrack],
    sigs: &[(f64, u8, u8)],
    more: &[TrackMore],
) -> Result<Vec<u8>, String> {
    let mut smf = Smf::new(Header::new(Format::Parallel, Timing::Metrical(u15::new(PPQ))));
    let mut head: Vec<TrackEvent> = vec![];
    let names: Vec<Vec<u8>> = std::iter::once(title).chain(tracks.iter().map(|t| t.name.as_str())).map(|s| s.as_bytes().to_vec()).collect();
    head.push(meta(0, MetaMessage::TrackName(&names[0])));
    // the tempo map: one meta per event, the opener at tick 0 first
    let mut evs: Vec<(u64, TrackEventKind)> = tempo_events
        .iter()
        .map(|(beat, bpm)| {
            let us = (60_000_000.0 / bpm.clamp(10.0, 999.0)).round() as u32;
            (to_tick(*beat), TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us))))
        })
        .collect();
    // one signature meta per change (MIDI's dd is log2 of the unit; cc/bb are MIDI's
    // metronome defaults): the opener at tick 0, then every change at its tick
    let mut sigs: Vec<(u64, TrackEventKind)> = sigs
        .iter()
        .map(|&(b, n, d)| {
            let dd = match d {
                1 => 0,
                2 => 1,
                8 => 3,
                16 => 4,
                _ => 2,
            };
            (to_tick(b), TrackEventKind::Meta(MetaMessage::TimeSignature(n.clamp(1, 32), dd, 24, 8)))
        })
        .collect();
    if sigs.first().is_none_or(|s| s.0 > 0) {
        sigs.insert(0, (0, TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8))));
    }
    evs.extend(sigs);
    evs.sort_by_key(|e| e.0);
    let mut at = 0u64;
    for (tick, kind) in evs {
        let delta = u32::try_from(tick.min(u64::from(u28::max_value().as_int())) - at).unwrap_or(u28::max_value().as_int());
        head.push(TrackEvent { delta: u28::new(delta), kind });

        at = tick;
    }
    head.push(meta(0, MetaMessage::EndOfTrack));
    smf.tracks.push(head);
    for (k, t) in tracks.iter().enumerate() {
        let ch = u4::new(t.channel.min(15));
        // (tick, order, event): note-offs sort before note-ons at the same tick, so a repeated
        // key is not cut by its own previous note
        let mut evs: Vec<(u64, u8, TrackEventKind)> = vec![];
        let extra = more.get(k);
        let own = extra.map(|m| m.note_channels.as_slice()).filter(|c| c.len() == t.notes.len());
        for (j, n) in t.notes.iter().enumerate() {
            let a = to_tick(n.start);
            let b = to_tick(n.start + n.len).max(a + 1);
            let key = u7::new(n.key.min(127));
            let nch = own.map_or(ch, |c| u4::new(c[j].min(15)));
            evs.push((
                a,
                2,
                TrackEventKind::Midi { channel: nch, message: MidiMessage::NoteOn { key, vel: u7::new(n.vel.clamp(1, 127)) } },
            ));
            evs.push((b, 0, TrackEventKind::Midi { channel: nch, message: MidiMessage::NoteOff { key, vel: u7::new(64) } }));
        }
        // a controller move goes before a note that starts with it (the note hears it)
        for c in extra.map(|m| m.ccs.as_slice()).unwrap_or_default() {
            let message = MidiMessage::Controller { controller: u7::new(c.cc.min(127)), value: u7::new(c.value.min(127)) };
            evs.push((to_tick(c.beat), 1, TrackEventKind::Midi { channel: ch, message }));
        }
        evs.sort_by_key(|e| (e.0, e.1));
        let mut out: Vec<TrackEvent> = vec![meta(0, MetaMessage::TrackName(&names[k + 1]))];
        if let Some(p) = t.program {
            out.push(TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi { channel: ch, message: MidiMessage::ProgramChange { program: u7::new(p.min(127)) } },
            });
        }
        let mut at = 0u64;
        for (tick, _, kind) in evs {
            let delta = u28::try_from((tick - at).min(u64::from(u28::max_value().as_int())) as u32).unwrap_or(u28::max_value());
            out.push(TrackEvent { delta, kind });
            at = tick;
        }
        out.push(meta(0, MetaMessage::EndOfTrack));
        smf.tracks.push(out);
    }
    let mut bytes = vec![];
    smf.write_std(&mut bytes).map_err(|e| format!("writing MIDI: {e}"))?;
    Ok(bytes)
}

fn to_tick(beats: f64) -> u64 {
    (beats.max(0.0) * f64::from(PPQ)).round() as u64
}

fn meta(delta: u32, m: MetaMessage<'_>) -> TrackEvent<'_> {
    TrackEvent { delta: u28::new(delta), kind: TrackEventKind::Meta(m) }
}

// ---------------------------------------------------------------- General MIDI

const GM: [&str; 128] = [
    "Acoustic Grand Piano",
    "Bright Acoustic Piano",
    "Electric Grand Piano",
    "Honky-tonk Piano",
    "Electric Piano 1",
    "Electric Piano 2",
    "Harpsichord",
    "Clavinet",
    "Celesta",
    "Glockenspiel",
    "Music Box",
    "Vibraphone",
    "Marimba",
    "Xylophone",
    "Tubular Bells",
    "Dulcimer",
    "Drawbar Organ",
    "Percussive Organ",
    "Rock Organ",
    "Church Organ",
    "Reed Organ",
    "Accordion",
    "Harmonica",
    "Tango Accordion",
    "Nylon Guitar",
    "Steel Guitar",
    "Jazz Guitar",
    "Clean Guitar",
    "Muted Guitar",
    "Overdriven Guitar",
    "Distortion Guitar",
    "Guitar Harmonics",
    "Acoustic Bass",
    "Fingered Bass",
    "Picked Bass",
    "Fretless Bass",
    "Slap Bass 1",
    "Slap Bass 2",
    "Synth Bass 1",
    "Synth Bass 2",
    "Violin",
    "Viola",
    "Cello",
    "Contrabass",
    "Tremolo Strings",
    "Pizzicato Strings",
    "Orchestral Harp",
    "Timpani",
    "String Ensemble 1",
    "String Ensemble 2",
    "Synth Strings 1",
    "Synth Strings 2",
    "Choir Aahs",
    "Voice Oohs",
    "Synth Voice",
    "Orchestra Hit",
    "Trumpet",
    "Trombone",
    "Tuba",
    "Muted Trumpet",
    "French Horn",
    "Brass Section",
    "Synth Brass 1",
    "Synth Brass 2",
    "Soprano Sax",
    "Alto Sax",
    "Tenor Sax",
    "Baritone Sax",
    "Oboe",
    "English Horn",
    "Bassoon",
    "Clarinet",
    "Piccolo",
    "Flute",
    "Recorder",
    "Pan Flute",
    "Blown Bottle",
    "Shakuhachi",
    "Whistle",
    "Ocarina",
    "Square Lead",
    "Saw Lead",
    "Calliope Lead",
    "Chiff Lead",
    "Charang Lead",
    "Voice Lead",
    "Fifths Lead",
    "Bass + Lead",
    "New Age Pad",
    "Warm Pad",
    "Polysynth Pad",
    "Choir Pad",
    "Bowed Pad",
    "Metallic Pad",
    "Halo Pad",
    "Sweep Pad",
    "Rain FX",
    "Soundtrack FX",
    "Crystal FX",
    "Atmosphere FX",
    "Brightness FX",
    "Goblins FX",
    "Echoes FX",
    "Sci-fi FX",
    "Sitar",
    "Banjo",
    "Shamisen",
    "Koto",
    "Kalimba",
    "Bagpipe",
    "Fiddle",
    "Shanai",
    "Tinkle Bell",
    "Agogo",
    "Steel Drums",
    "Woodblock",
    "Taiko Drum",
    "Melodic Tom",
    "Synth Drum",
    "Reverse Cymbal",
    "Guitar Fret Noise",
    "Breath Noise",
    "Seashore",
    "Bird Tweet",
    "Telephone Ring",
    "Helicopter",
    "Applause",
    "Gunshot",
];

/// The General MIDI name of a program.
pub fn gm_name(program: u8) -> &'static str {
    GM[usize::from(program.min(127))]
}

/// What an imported part plays in StinStudio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Instrument {
    /// StinStudio Instruments, the sampled grand piano.
    Keys,
    /// A factory synth preset.
    Synth { preset: &'static str },
}

/// The StinStudio instrument closest to a General MIDI program (none = a piano part).
/// `keys`: StinStudio Instruments is on this computer (otherwise pianos get a synth piano).
pub fn instrument_for(program: Option<u8>, keys: bool) -> Instrument {
    let p = program.unwrap_or(0);
    let synth = |preset| Instrument::Synth { preset };
    match p {
        0..=3 if keys => Instrument::Keys,
        0..=3 => synth("Keys Soft"),
        4 | 5 => synth("EP FM"),
        6 | 7 => synth("Keys Soft"),
        11 => synth("Vibraphone"),
        12 | 13 => synth("Marimba"),
        8..=15 => synth("FM Bell"),
        16..=23 => synth("Organ"),
        24..=31 => synth("Pluck Nylon"),
        38 | 39 => synth("Click Bass"),
        32..=37 => synth("Warm Bass"),
        46 => synth("Pluck Glass"),
        40..=51 => synth("Strings"),
        52..=54 => synth("Pad Choir"),
        55..=71 => synth("Brass"),
        72..=79 => synth("Flute"),
        81 => synth("Supersaw Hymn"),
        80..=87 => synth("Lead Creamy"),
        88..=95 => synth("Pad Warm"),
        96..=103 => synth("Pad Motion"),
        104..=111 => synth("Pluck Nylon"),
        112..=119 => synth("FM Bell"),
        _ => synth("Wind Noise"),
    }
}

/// The program a StinStudio synth preset category stands for on export (the inverse of
/// [`instrument_for`], one program per category).
pub fn program_for_category(category: &str) -> u8 {
    match category {
        "808" | "Bas" => 38,
        "Pluck" => 25,
        "Lead" => 81,
        "Pad" => 89,
        "Klawisze" => 4,
        "Dzwonki" => 11,
        "Dęte/Smyczki" => 48,
        "Arp" => 81,
        "Lo-fi" => 4,
        "FX" => 99,
        _ => 0,
    }
}

/// The standard-library sample that plays a General MIDI drum key, and its GM name.
pub fn drum_for(key: u8) -> (&'static str, &'static str) {
    match key {
        35 => ("kick-studio.flac", "Acoustic Bass Drum"),
        36 => ("kick-808.flac", "Bass Drum"),
        37 => ("sidestick-studio.flac", "Side Stick"),
        38 => ("snare-studio.flac", "Snare"),
        39 => ("clap-808.flac", "Hand Clap"),
        40 => ("snare-808-snappy.flac", "Electric Snare"),
        41 => ("tom-studio-floor.flac", "Low Floor Tom"),
        42 => ("hat-808-closed.flac", "Closed Hi-hat"),
        43 => ("tom-808-low.flac", "High Floor Tom"),
        44 => ("hat-808-pedal.flac", "Pedal Hi-hat"),
        45 => ("tom-studio-low.flac", "Low Tom"),
        46 => ("hat-808-open.flac", "Open Hi-hat"),
        47 => ("tom-808-mid.flac", "Low-Mid Tom"),
        48 => ("tom-808-high.flac", "Hi-Mid Tom"),
        49 | 57 => ("crash-studio.flac", "Crash Cymbal"),
        50 => ("tom-studio-high.flac", "High Tom"),
        51 | 59 => ("ride-studio.flac", "Ride Cymbal"),
        52 => ("cymbal-808-bright.flac", "Chinese Cymbal"),
        53 => ("ride-bell-studio.flac", "Ride Bell"),
        54 => ("tambourine.flac", "Tambourine"),
        55 => ("cymbal-808-short.flac", "Splash Cymbal"),
        56 => ("cowbell-808.flac", "Cowbell"),
        58 => ("cabasa.flac", "Vibraslap"),
        60 => ("bongo-high.flac", "Hi Bongo"),
        61 => ("bongo-low.flac", "Low Bongo"),
        62 => ("conga-808-high.flac", "Mute Hi Conga"),
        63 => ("conga-808-mid.flac", "Open Hi Conga"),
        64 => ("conga-808-low.flac", "Low Conga"),
        69 => ("cabasa.flac", "Cabasa"),
        70 => ("maracas-808.flac", "Maracas"),
        75 => ("claves-808.flac", "Claves"),
        76 | 77 => ("woodblock.flac", "Wood Block"),
        80 | 81 => ("triangle.flac", "Triangle"),
        82 => ("shaker.flac", "Shaker"),
        k if k < 35 => ("kick-808-click.flac", "Percussion"),
        _ => ("conga.flac", "Percussion"),
    }
}

/// The General MIDI drum key a standard-library drum sample stands for (its group decides).
pub fn drum_key_for(file: &str) -> u8 {
    if let Some(k) = (27..=87).find(|k| drum_for(*k).0 == file) {
        return k;
    }
    let f = file.to_ascii_lowercase();
    let has = |s: &str| f.contains(s);
    if has("kick") {
        36
    } else if has("rim") || has("stick") {
        37
    } else if has("clap") {
        39
    } else if has("snare") || has("cajon") {
        38
    } else if has("hat") && has("open") {
        46
    } else if has("hat") && has("pedal") {
        44
    } else if has("hat") {
        42
    } else if has("ride") {
        51
    } else if has("crash") || has("cymbal") {
        49
    } else if has("tom") {
        45
    } else if has("cowbell") {
        56
    } else if has("conga") {
        63
    } else if has("bongo") {
        60
    } else if has("shaker") || has("maracas") {
        70
    } else if has("tambourine") {
        54
    } else if has("clave") {
        75
    } else if has("woodblock") {
        76
    } else if has("triangle") {
        81
    } else {
        39
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(key: u8, start: f64, len: f64, vel: u8) -> SmfNote {
        SmfNote { key, vel, start, len }
    }

    #[test]
    fn notes_keep_their_own_channels_and_controller_moves_round_trip() {
        // one track: notes on MIDI channels 1, 2 and 3 (a multitimbral instrument), CC 1 and CC 74
        let tracks = vec![OutTrack {
            name: "Chop".into(),
            channel: 0,
            program: None,
            notes: vec![n(48, 0.0, 1.0, 100), n(72, 1.0, 1.0, 90), n(60, 2.0, 1.0, 80)],
        }];
        let more = vec![TrackMore {
            note_channels: vec![0, 1, 2],
            ccs: vec![
                SmfCc { beat: 0.0, cc: 1, value: 10 },
                SmfCc { beat: 1.0, cc: 1, value: 100 },
                SmfCc { beat: 1.5, cc: 74, value: 64 },
                // a pedal and a channel-mode message are not lanes
                SmfCc { beat: 2.0, cc: 64, value: 127 },
                SmfCc { beat: 2.0, cc: 121, value: 0 },
            ],
        }];
        let f = parse(&write_more(&[(0.0, 120.0)], "T", &tracks, &[], &more).unwrap()).unwrap();
        let by: Vec<(u8, Vec<u8>)> = f.parts.iter().map(|p| (p.channel, p.notes.iter().map(|x| x.key).collect())).collect();
        assert_eq!(by, [(0, vec![48]), (1, vec![72]), (2, vec![60])], "each note on its own channel");
        let ccs: Vec<(f64, u8, u8)> = f.parts[0].ccs.iter().map(|c| (c.beat, c.cc, c.value)).collect();
        assert_eq!(ccs, [(0.0, 1, 10), (1.0, 1, 100), (1.5, 74, 64)], "the track's channel carries the moves");
        // without the extras a file writes as before
        assert_eq!(write_more(&[(0.0, 120.0)], "T", &tracks, &[], &[]).unwrap(), write(&[(0.0, 120.0)], "T", &tracks, &[]).unwrap());
    }

    #[test]
    fn a_lane_writes_its_moves_and_a_file_reads_back_into_the_same_lane() {
        use crate::model::{AutoPoint, CurveShape};
        // a ramp 0 → 1 over a beat, held, then a jump down at beat 3
        let pts = vec![
            AutoPoint::at(0.0, 0.0),
            AutoPoint::at(1.0, 1.0),
            AutoPoint::at(3.0, 1.0),
            AutoPoint { t: 3.0, v: 0.25, tension: 0.0, shape: CurveShape::Hold },
        ];
        let ev = crate::midi::cc_lane_events(&pts, 0.0, 4.0);
        assert_eq!(ev.first(), Some(&(0.0, 0)));
        assert!(ev.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 != w[1].1), "only changes, in time order");
        assert_eq!(ev.last(), Some(&(3.0, 32)), "the jump at beat 3 lands on 0.25");
        assert!(ev.len() >= 100, "the ramp steps through the 7-bit values: {}", ev.len());
        let moves: Vec<SmfCc> = ev.iter().map(|&(beat, value)| SmfCc { beat, cc: 74, value }).collect();
        let lanes = crate::midi::file_cc_lanes(&moves, 7);
        assert_eq!(lanes.len(), 1);
        assert_eq!((lanes[0].ch, lanes[0].cc), (7, 74));
        for t in [0.0, 0.5, 1.0, 2.0, 2.9, 3.5] {
            let a = crate::model::points_value_at(&pts, t).unwrap();
            let b = lanes[0].value_at(t).unwrap();
            assert!((a - b).abs() < 0.02, "beat {t}: {a} vs {b}");
        }
        assert!(lanes[0].points.len() < ev.len() / 4, "thinned as a take is: {} points", lanes[0].points.len());
    }

    #[test]
    fn written_files_read_back_note_for_note_with_tempo_names_and_programs() {
        let tracks = vec![
            OutTrack {
                name: "Bass".into(),
                channel: 0,
                program: Some(38),
                notes: vec![n(36, 0.0, 1.0, 100), n(36, 1.0, 0.25, 90), n(43, 2.5, 1.5, 127)],
            },
            OutTrack {
                name: "Drums".into(),
                channel: DRUM_CHANNEL,
                program: None,
                notes: vec![n(36, 0.0, 0.25, 110), n(42, 0.5, 0.25, 70)],
            },
        ];
        let bytes = write(&[(0.0, 93.5)], "Song", &tracks, &[]).unwrap();
        let f = parse(&bytes).unwrap();
        assert_eq!(f.format, 1);
        assert!((f.bpm.unwrap() - 93.5).abs() < 0.01);
        assert_eq!(f.tempo_changes, 0);
        assert!(f.tempo_points.is_empty());
        assert!(f.warnings.is_empty());
        assert!(f.sig_points.is_empty(), "4/4 throughout: the opener folds away");
        assert_eq!(f.parts.len(), 2);
        assert_eq!(f.parts[0].name, "Bass");
        assert_eq!(f.parts[0].program, Some(38));
        assert_eq!(f.parts[0].notes, tracks[0].notes);
        assert_eq!(f.parts[1].channel, DRUM_CHANNEL);
        assert_eq!(f.parts[1].notes, tracks[1].notes);
        assert_eq!(f.end, 4.0);
    }

    #[test]
    fn repeated_keys_overlaps_zero_velocity_offs_and_unended_notes() {
        let ch = u4::new(0);
        let on = |k: u8, v: u8| TrackEventKind::Midi { channel: ch, message: MidiMessage::NoteOn { key: u7::new(k), vel: u7::new(v) } };
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(480))));
        smf.tracks.push(vec![
            ev(0, on(60, 100)),
            ev(240, on(60, 80)), // the same key again before its note-off
            ev(240, on(60, 0)),  // ends the first (zero velocity = off)
            ev(240, on(60, 0)),  // ends the second
            ev(0, on(64, 50)),   // never ended: lasts to the end of the track
            ev(480, TrackEventKind::Meta(MetaMessage::EndOfTrack)),
        ]);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.bpm, None);
        assert_eq!(f.parts[0].notes, vec![n(60, 0.0, 1.0, 100), n(60, 0.5, 1.0, 80), n(64, 1.5, 1.0, 50)]);
    }

    #[test]
    fn a_format_0_file_splits_by_channel_and_reports_tempo_and_meter() {
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let note = |c: u8, k: u8, v: u8| TrackEventKind::Midi {
            channel: u4::new(c),
            message: MidiMessage::NoteOn { key: u7::new(k), vel: u7::new(v) },
        };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))));
        smf.tracks.push(vec![
            ev(0, TrackEventKind::Meta(MetaMessage::Tempo(u24::new(500_000)))),
            ev(0, TrackEventKind::Meta(MetaMessage::TimeSignature(3, 2, 24, 8))),
            ev(0, TrackEventKind::Midi { channel: u4::new(1), message: MidiMessage::ProgramChange { program: u7::new(33) } }),
            ev(0, note(1, 40, 90)),
            ev(0, note(9, 36, 90)),
            ev(96, note(1, 40, 0)),
            ev(0, note(9, 36, 0)),
            ev(0, TrackEventKind::Meta(MetaMessage::Tempo(u24::new(400_000)))),
            ev(96, TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8))),
        ]);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.format, 0);
        assert_eq!(f.bpm, Some(120.0));
        assert_eq!(f.tempo_changes, 1);
        // the tempo change after tick 0 arrives as a point of the tempo map, not a warning
        assert_eq!(f.tempo_points, vec![SmfTempo { beat: 1.0, bpm: 150.0 }]);
        // 3/4 at tick 0 is a point (a project cannot imply a meter); the mid-song 4/4 is
        // the change — and no warning at all: the tempo map and the meter map carry both
        assert!(f.warnings.is_empty(), "{:?}", f.warnings);
        assert_eq!(f.sig_points, vec![SmfSig { beat: 0.0, num: 3, den: 4 }, SmfSig { beat: 2.0, num: 4, den: 4 }]);
        assert_eq!(f.parts.iter().map(|p| (p.channel, p.name.as_str())).collect::<Vec<_>>(), vec![(1, "Fingered Bass"), (9, "Drums")]);
    }

    #[test]
    fn tempo_changes_import_as_the_maps_points() {
        // 480 ppq, absolute ticks: repeats and same-tick events fold into one map
        let tempo = |us: u32| TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us)));
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(480))));
        smf.tracks.push(vec![
            ev(0, tempo(500_000)),    // tick 0: 120 …
            ev(0, tempo(400_000)),    // … then 150: the last event at tick 0 is the base
            ev(1920, tempo(400_000)), // tick 1920 = beat 4: 150 again, no change
            ev(1920, tempo(300_000)), // tick 3840 = beat 8: 200 …
            ev(0, tempo(600_000)),    // … same tick: the last one wins → 100
            ev(1920, tempo(600_000)), // tick 5760 = beat 12: 100 again, no change
        ]);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.bpm, Some(150.0), "the last event at tick 0 is the base");
        assert_eq!(f.tempo_points, vec![SmfTempo { beat: 8.0, bpm: 100.0 }], "no-change events fold away");
        assert!(f.warnings.is_empty(), "{:?}", f.warnings);
    }

    #[test]
    fn a_tick_that_ends_where_it_started_leaves_no_point() {
        // 150 then back to 120 within one tick: the tick's last value is the running tempo,
        // so the tick leaves no point — a residue here would spend the point cap on nothing
        let tempo = |us: u32| TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us)));
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(480))));
        smf.tracks.push(vec![ev(0, tempo(500_000)), ev(480, tempo(400_000)), ev(0, tempo(500_000))]);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.bpm, Some(120.0));
        assert!(f.tempo_points.is_empty(), "{:?}", f.tempo_points);
    }

    #[test]
    fn a_first_tempo_after_tick_0_leaves_the_default_to_govern() {
        let tempo = |us: u32| TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us)));
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))));
        smf.tracks.push(vec![ev(192, tempo(500_000))]); // 120 arrives at beat 2
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.bpm, None, "beats 0..2 play MIDI's implied default, not the later tempo");
        // the event sets 120 — MIDI's implied default, so it is no change at all: no point,
        // and the import's base (`unwrap_or(120)`) plays exactly what the file plays
        assert!(f.tempo_points.is_empty());
    }

    #[test]
    fn written_tempo_events_read_back_at_their_beats() {
        let tracks = vec![OutTrack { name: "P".into(), channel: 0, program: Some(0), notes: vec![n(60, 0.0, 1.0, 100)] }];
        let events = [(0.0, 120.0), (4.0, 90.0), (10.5, 140.0)];
        let bytes = write(&events, "T", &tracks, &[]).unwrap();
        let f = parse(&bytes).unwrap();
        assert_eq!(f.bpm, Some(120.0));
        assert_eq!(f.tempo_changes, 2);
        let got: Vec<(f64, f64)> = f.tempo_points.iter().map(|t| (t.beat, t.bpm)).collect();
        assert_eq!(got, events[1..], "the changes land on their beats (the µs round-off stays inside one hundredth)");
    }

    #[test]
    fn a_meter_restamped_every_bar_is_one_point_at_its_start() {
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))));
        let mut track = vec![ev(0, TrackEventKind::Meta(MetaMessage::TimeSignature(7, 3, 24, 8)))];
        for _ in 0..8 {
            track.push(ev(7 * 48, TrackEventKind::Meta(MetaMessage::TimeSignature(7, 3, 24, 8))));
        }
        track.push(ev(0, TrackEventKind::Meta(MetaMessage::EndOfTrack)));
        smf.tracks.push(track);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert!(f.warnings.is_empty(), "{:?}", f.warnings);
        assert_eq!(f.sig_points, vec![SmfSig { beat: 0.0, num: 7, den: 8 }], "one point at beat 0: a project cannot imply 7/8");
    }

    #[test]
    fn written_signatures_read_back_at_their_beats() {
        let bytes = write(&[(0.0, 120.0)], "Song", &[], &[(0.0, 7, 8), (7.0, 3, 4)]).unwrap();
        let f = parse(&bytes).unwrap();
        assert!(f.warnings.is_empty(), "{:?}", f.warnings);
        assert_eq!(f.sig_points, vec![SmfSig { beat: 0.0, num: 7, den: 8 }, SmfSig { beat: 7.0, num: 3, den: 4 }]);
        // every legal denominator round-trips, x/16 too (its exponent is 4)
        let bytes = write(&[(0.0, 120.0)], "Song", &[], &[(0.0, 1, 1), (4.0, 3, 2), (8.0, 5, 4), (12.0, 7, 16)]).unwrap();

        let f = parse(&bytes).unwrap();
        assert_eq!(
            f.sig_points,
            vec![
                SmfSig { beat: 0.0, num: 1, den: 1 },
                SmfSig { beat: 4.0, num: 3, den: 2 },
                SmfSig { beat: 8.0, num: 5, den: 4 },
                SmfSig { beat: 12.0, num: 7, den: 16 }
            ]
        );
        // and a map without a beat-0 point writes the 4/4 opener first, which folds away
        let bytes = write(&[(0.0, 120.0)], "Song", &[], &[(8.0, 5, 4)]).unwrap();
        let f = parse(&bytes).unwrap();
        assert_eq!(f.sig_points, vec![SmfSig { beat: 8.0, num: 5, den: 4 }]);
    }

    #[test]
    fn a_unit_finer_than_a_16th_warns_and_reads_as_its_16th_meter() {
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))));
        smf.tracks.push(vec![
            ev(0, TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8))),
            ev(96, TrackEventKind::Meta(MetaMessage::TimeSignature(7, 5, 24, 8))),
            ev(0, TrackEventKind::Meta(MetaMessage::EndOfTrack)),
        ]);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.sig_points, vec![SmfSig { beat: 1.0, num: 7, den: 16 }]);
        assert_eq!(f.warnings.len(), 1, "{:?}", f.warnings);
    }

    #[test]
    fn two_signatures_at_one_tick_the_last_governs() {
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))));
        smf.tracks.push(vec![
            ev(0, TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8))),
            ev(192, TrackEventKind::Meta(MetaMessage::TimeSignature(3, 2, 24, 8))),
            ev(0, TrackEventKind::Meta(MetaMessage::TimeSignature(5, 2, 24, 8))),
            ev(0, TrackEventKind::Meta(MetaMessage::EndOfTrack)),
        ]);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.sig_points, vec![SmfSig { beat: 2.0, num: 5, den: 4 }]);
    }

    #[test]
    fn more_meters_than_the_map_holds_keep_the_first_ones_with_a_warning() {
        // a file restamping 7/8 / 4/4 every bar would otherwise fail the whole import batch
        let ev = |d: u32, kind| TrackEvent { delta: u28::new(d), kind };
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))));
        let mut t = vec![];
        for i in 0..1500u32 {
            let num = if i % 2 == 0 { 7 } else { 4 };
            t.push(ev(if i == 0 { 0 } else { 96 * 4 }, TrackEventKind::Meta(MetaMessage::TimeSignature(num, 2, 24, 8))));
        }
        t.push(ev(0, TrackEventKind::Meta(MetaMessage::EndOfTrack)));
        smf.tracks.push(t);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        let f = parse(&b).unwrap();
        assert_eq!(f.sig_points.len(), crate::model::MAX_SIG_POINTS);
        assert!(f.warnings.iter().any(|w| w.contains("meter changes")), "{:?}", f.warnings);
    }

    #[test]
    fn unsupported_files_are_errors() {
        assert!(parse(b"not midi").is_err());
        let mut smf = Smf::new(Header::new(Format::Sequential, Timing::Metrical(u15::new(96))));
        smf.tracks.push(vec![]);
        let mut b = vec![];
        smf.write_std(&mut b).unwrap();
        assert!(parse(&b).unwrap_err().contains("format 2"));
    }

    #[test]
    fn instruments_and_drums_map_both_ways() {
        assert_eq!(instrument_for(None, true), Instrument::Keys);
        assert_eq!(instrument_for(Some(0), false), Instrument::Synth { preset: "Keys Soft" });
        assert_eq!(instrument_for(Some(33), true), Instrument::Synth { preset: "Warm Bass" });
        let presets: Vec<&str> = crate::poly::presets::all().iter().map(|p| p.name).collect();
        for p in 0..=127u8 {
            if let Instrument::Synth { preset } = instrument_for(Some(p), false) {
                assert!(presets.contains(&preset), "{p}: no preset {preset}");
            }
        }
        let files: Vec<&str> = crate::factory::files().iter().map(|f| f.file).collect();
        for k in 0..=127u8 {
            let (f, _) = drum_for(k);
            assert!(files.contains(&f), "{k}: no sample {f}");
            if (35..=56).contains(&k) && ![57, 59].contains(&k) {
                assert_eq!(drum_key_for(f), k, "{k} {f}");
            }
        }
        assert_eq!(drum_key_for("kick-808-boom.flac"), 36);
        assert_eq!(drum_key_for("hat-studio-open.flac"), 46);
    }
}
