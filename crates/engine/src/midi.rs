//! Live MIDI: message parsing and the recorder that turns played notes into a pattern.
//!
//! Pure data and arithmetic, no device and no engine state, so it is unit-testable without
//! hardware. The device layer (`wave-midi-in`) parses bytes with [`MidiMsg::parse`] and hands
//! the result to `Engine::midi_event`; the engine feeds a [`MidiRecorder`] while recording.

use crate::model::{Id, Note};

/// Steps (1/16 notes) per beat: the pattern/piano-roll grid unit.
pub const STEPS_PER_BEAT: f64 = 4.0;
/// Pitch-bend range in semitones (the General MIDI default of ±2).
pub const BEND_RANGE: f32 = 2.0;
/// Shortest recorded note, in steps (a very quick tap still shows up and plays).
pub const MIN_NOTE_STEPS: f32 = 0.25;
/// Pulses per quarter note of MIDI beat clock (`F8`): the standard 24.
pub const CLOCK_PPQ: f64 = 24.0;
/// The `chan` of a [`MidiOutEv`] the sink sends to **every** open output port (transport
/// start/stop/song-position and the stop flush). A channel id means that channel's routed
/// port only.
pub const MIDI_OUT_ALL: u64 = u64::MAX;

/// One MIDI message leaving the engine (issue #477). The audio thread pushes these into a
/// lock-free ring; the MIDI-out thread sends each one no earlier than `due`, so gear hears
/// the same sub-block timing the audio does. `chan` is the StinStudio channel id whose route
/// carries the bytes, or [`MIDI_OUT_ALL`] for transport messages. `len` is the real byte
/// count of `bytes` (3, or 3 with trailing zeros for a two-byte message like `FA`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidiOutEv {
    pub due: std::time::Instant,
    pub chan: u64,
    pub bytes: [u8; 3],
    pub len: u8,
}

impl MidiOutEv {
    /// `0x9n` note-on on MIDI channel `n` (0..15).
    pub fn note_on(n: u8, key: u8, vel: u8) -> [u8; 3] {
        [0x90 | n, key, vel.max(1)]
    }
    /// `0x8n` note-off on MIDI channel `n` (0..15).
    pub fn note_off(n: u8, key: u8) -> [u8; 3] {
        [0x80 | n, key, 0]
    }
    /// `F2` song position pointer at `spp` sixteenths (14-bit, little end first).
    pub fn song_position(spp: u16) -> [u8; 3] {
        [0xF2, (spp & 0x7F) as u8, ((spp >> 7) & 0x7F) as u8]
    }
    /// `0xBn` all-notes-off (CC 123) on MIDI channel `n` (0..15).
    pub fn all_notes_off(n: u8) -> [u8; 3] {
        [0xB0 | n, 123, 0]
    }
}

/// A decoded channel-voice message. `ch` is the MIDI channel 0..15.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiMsg {
    NoteOn {
        ch: u8,
        key: u8,
        vel: u8,
    },
    NoteOff {
        ch: u8,
        key: u8,
    },
    /// CC 64 (damper pedal): down at value ≥ 64.
    Sustain {
        ch: u8,
        down: bool,
    },
    /// Pitch bend in −8192..=8191 (0 = centre).
    PitchBend {
        ch: u8,
        value: i16,
    },
    /// CC 1 (mod wheel), 0..=127.
    ModWheel {
        ch: u8,
        value: u8,
    },
    /// CC 120 (all sound off) / CC 123 (all notes off); the number stays with the
    /// message (the app tells the UI which reserved CC it was while learn is armed).
    AllNotesOff {
        ch: u8,
        cc: u8,
    },
    /// Any other controller change (raw 7-bit); a learned CC map drives its parameter.
    Controller {
        ch: u8,
        cc: u8,
        value: u8,
    },
}

impl MidiMsg {
    /// Decodes one raw MIDI message. A note-on with velocity 0 is a note-off. Anything
    /// else (system messages, aftertouch, truncated data) is `None`. CC 1/64/120/123 keep
    /// their fixed meanings; every other controller decodes as [`MidiMsg::Controller`].
    pub fn parse(b: &[u8]) -> Option<Self> {
        let status = *b.first()?;
        if !(0x80..0xF0).contains(&status) {
            return None;
        }
        let ch = status & 0x0F;
        let d1 = *b.get(1)?;
        if d1 > 0x7F {
            return None;
        }
        let d2 = b.get(2).copied();
        if matches!(d2, Some(x) if x > 0x7F) {
            return None;
        }
        match status & 0xF0 {
            0x80 => Some(Self::NoteOff { ch, key: d1 }),
            0x90 => match d2? {
                0 => Some(Self::NoteOff { ch, key: d1 }),
                vel => Some(Self::NoteOn { ch, key: d1, vel }),
            },
            0xB0 => match (d1, d2?) {
                (64, v) => Some(Self::Sustain { ch, down: v >= 64 }),
                (1, v) => Some(Self::ModWheel { ch, value: v }),
                (cc @ (120 | 123), _) => Some(Self::AllNotesOff { ch, cc }),
                (cc, v) => Some(Self::Controller { ch, cc, value: v }),
            },
            0xE0 => Some(Self::PitchBend { ch, value: (((d2? as i16) << 7) | d1 as i16) - 8192 }),
            _ => None,
        }
    }

    /// Velocity 1..127 as the linear gain the pattern format uses (0..1).
    pub fn vel_gain(vel: u8) -> f32 {
        (vel as f32 / 127.0).clamp(0.0, 1.0)
    }

    /// A pitch-bend value in semitones.
    pub fn bend_semitones(value: i16) -> f32 {
        value as f32 / 8192.0 * BEND_RANGE
    }
}

/// One finished played note, in beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecNote {
    pub key: u8,
    pub vel: u8,
    pub start: f64,
    pub end: f64,
    /// The channel it was played on when that is not the take's (the computer keyboard
    /// plays the selected channel); `None` = the take's channel.
    pub ch: Option<Id>,
    /// The MIDI channel the device played it on, 0..15 (the computer keyboard: 0, channel 1).
    pub mch: u8,
}

#[derive(Clone, Copy, Debug)]
struct Open {
    key: u8,
    vel: u8,
    start: f64,
    ch: Option<Id>,
    mch: u8,
    /// Key released while the pedal was down: ends when the pedal comes up.
    sustained: bool,
}

/// Collects played notes with their beat positions. Absolute beats, so a loop that wraps
/// during recording just overdubs into the same range.
#[derive(Clone, Debug, Default)]
pub struct MidiRecorder {
    /// Events before this beat (count-in) are ignored.
    pub from: f64,
    open: Vec<Open>,
    done: Vec<RecNote>,
    pedal: bool,
}

impl MidiRecorder {
    pub fn new(from: f64) -> Self {
        Self { from, ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty() && self.done.is_empty()
    }

    /// The notes finished so far, in the order they ended (new ones are only ever appended).
    pub fn done(&self) -> &[RecNote] {
        &self.done
    }

    /// The notes still held (a key down, or let go under the pedal), each ending where it starts.
    pub fn held(&self) -> impl Iterator<Item = RecNote> + '_ {
        self.open.iter().map(|o| RecNote { key: o.key, vel: o.vel, start: o.start, end: o.start, ch: o.ch, mch: o.mch })
    }

    pub fn note_on(&mut self, beat: f64, key: u8, vel: u8) {
        self.note_on_ch(beat, key, vel, None);
    }

    /// A note played on channel `ch` (`None` = the take's channel).
    pub fn note_on_ch(&mut self, beat: f64, key: u8, vel: u8, ch: Option<Id>) {
        self.note_on_from(beat, key, vel, ch, 0);
    }

    /// [`Self::note_on_ch`] from MIDI channel `mch` (0..15) of the device: the note keeps it.
    pub fn note_on_from(&mut self, beat: f64, key: u8, vel: u8, ch: Option<Id>, mch: u8) {
        if beat < self.from {
            return;
        }
        let mch = mch & 15;
        // the same key struck again (on the same MIDI channel) ends its previous note first
        self.close(beat, key, ch, mch);
        self.open.push(Open { key, vel, start: beat, ch, mch, sustained: false });
    }

    pub fn note_off(&mut self, beat: f64, key: u8) {
        self.note_off_ch(beat, key, None);
    }

    pub fn note_off_ch(&mut self, beat: f64, key: u8, ch: Option<Id>) {
        self.note_off_from(beat, key, ch, 0);
    }

    /// A key let go on MIDI channel `mch`: ends that channel's note of the key.
    pub fn note_off_from(&mut self, beat: f64, key: u8, ch: Option<Id>, mch: u8) {
        let mch = mch & 15;
        if self.pedal {
            if let Some(o) = self.open.iter_mut().find(|o| o.key == key && o.ch == ch && o.mch == mch && !o.sustained) {
                o.sustained = true;
            }
        } else {
            self.close(beat, key, ch, mch);
        }
    }

    pub fn sustain(&mut self, beat: f64, down: bool) {
        self.pedal = down;
        if !down {
            let ending: Vec<(u8, Option<Id>, u8)> = self.open.iter().filter(|o| o.sustained).map(|o| (o.key, o.ch, o.mch)).collect();
            for (k, ch, mch) in ending {
                self.close(beat, k, ch, mch);
            }
        }
    }

    /// Closes the open note of `key` on `ch` and MIDI channel `mch`.
    fn close(&mut self, beat: f64, key: u8, ch: Option<Id>, mch: u8) {
        if let Some(i) = self.open.iter().position(|o| o.key == key && o.ch == ch && o.mch == mch) {
            let o = self.open.remove(i);
            self.done.push(RecNote { key: o.key, vel: o.vel, start: o.start, end: beat.max(o.start), ch: o.ch, mch: o.mch });
        }
    }

    /// Ends the take at `beat`: every note still held stops there. Returns the notes in
    /// start order.
    pub fn finish(mut self, beat: f64) -> Vec<RecNote> {
        for o in std::mem::take(&mut self.open) {
            self.done.push(RecNote { key: o.key, vel: o.vel, start: o.start, end: beat.max(o.start), ch: o.ch, mch: o.mch });
        }
        self.done.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
        self.done
    }
}

/// Input quantize (FL: notes recorded with the snap on Step / Beat): each note's start moves
/// to the nearest multiple of `grid` beats, its length kept. `grid` ≤ 0 leaves them as played.
pub fn quantize(notes: &mut [RecNote], grid: f64) {
    if grid <= 0.0 || !grid.is_finite() {
        return;
    }
    for n in notes {
        let s = (n.start / grid).round() * grid;
        n.end += s - n.start;
        n.start = s;
    }
}

/// A recorded take laid out as a pattern clip.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedClip {
    /// Clip start on the timeline, beats (snapped down to a bar).
    pub start: f64,
    /// Pattern and clip length in beats (whole bars of `bar`).
    pub len: f64,
    /// The bar length the pattern keeps: the signature where the take starts.
    pub bar: f64,
    pub notes: Vec<Note>,
}

/// Places `notes` (absolute beats) into a pattern for channel `ch`: the clip starts on the
/// bar of `sig` that holds the first note (7/8's second bar opens at beat 3.5) and covers
/// whole bars of that bar's signature to the last note's end — the pattern keeps that grid,
/// like any pattern created at a place. Note positions are in steps from the clip start,
/// velocity is linear gain.
pub fn layout(notes: &[RecNote], ch: Id, sig: &crate::model::SigMap) -> Option<RecordedClip> {
    let first = notes.iter().map(|n| n.start).fold(f64::INFINITY, f64::min);
    let last = notes.iter().map(|n| n.end).fold(f64::NEG_INFINITY, f64::max);
    if !first.is_finite() || !last.is_finite() {
        return None;
    }
    let start = sig.beat_at_bar(sig.bar_at(first));
    let bar = sig.bar_beats_at(start.max(0.0));
    let len = ((last - start) / bar - 1e-9).ceil().max(1.0) * bar;
    let notes = notes
        .iter()
        .map(|n| Note {
            pan: 0.0,
            fine: 0.0,
            ch: n.ch.unwrap_or(ch),
            step: ((n.start - start) * STEPS_PER_BEAT) as f32,
            len: (((n.end - n.start) * STEPS_PER_BEAT) as f32).max(MIN_NOTE_STEPS),
            p: Some(n.key),
            v: MidiMsg::vel_gain(n.vel),
            trig: Some(false),
            slide: false,
            muted: false,
            lyric: None,
            mch: n.mch,
        })
        .collect();
    Some(RecordedClip { start, len, bar, notes })
}

/// Notes played over a looping pattern, their beats counted on from the loop's first pass
/// (`la` + passes × `span`), folded back into the loop `[la, la + span)`: each lands where it
/// was heard in the pattern; one held longer than the loop is cut to its length. For overdub
/// recording into a pattern (FL's pattern-mode recording).
pub fn fold_loop(notes: &[RecNote], ch: Id, la: f64, span: f64) -> Vec<Note> {
    if span <= 0.0 {
        return vec![];
    }
    notes.iter().map(|n| pattern_note(n, ch, la + (n.start - la).rem_euclid(span), (n.end - n.start).clamp(0.0, span))).collect()
}

/// Notes played into a pattern that grew while they were played (pattern recording without a
/// loop range): each lands at the pattern beat it was played on, as long as it was held.
/// Notes are kept within the song ([`crate::model::TOTAL_BEATS`]): one starting past it is
/// dropped, one running past it is cut there.
pub fn place(notes: &[RecNote], ch: Id) -> Vec<Note> {
    let end = crate::model::TOTAL_BEATS - MIN_NOTE_STEPS as f64 / STEPS_PER_BEAT;
    notes
        .iter()
        .filter(|n| n.start.is_finite() && n.start < end)
        .map(|n| {
            let at = n.start.max(0.0);
            pattern_note(n, ch, at, (n.end - at).clamp(0.0, crate::model::TOTAL_BEATS - at))
        })
        .collect()
}

/// One recorded note in a pattern at beat `at`, `len` beats long (at least [`MIN_NOTE_STEPS`]).
fn pattern_note(n: &RecNote, ch: Id, at: f64, len: f64) -> Note {
    Note {
        pan: 0.0,
        fine: 0.0,
        ch: n.ch.unwrap_or(ch),
        step: (at * STEPS_PER_BEAT) as f32,
        len: ((len * STEPS_PER_BEAT) as f32).max(MIN_NOTE_STEPS),
        p: Some(n.key),
        v: MidiMsg::vel_gain(n.vel),
        trig: Some(false),
        slide: false,
        muted: false,
        lyric: None,
        mch: n.mch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_quantize_moves_starts_to_the_grid_and_keeps_lengths() {
        let mut n = vec![
            RecNote { key: 60, vel: 100, start: 1.1, end: 1.6, ch: None, mch: 0 },
            RecNote { key: 62, vel: 100, start: 2.13, end: 2.2, ch: Some(9), mch: 0 },
        ];
        quantize(&mut n, 0.25);
        assert!((n[0].start - 1.0).abs() < 1e-9 && (n[0].end - 1.5).abs() < 1e-9);
        assert!((n[1].start - 2.25).abs() < 1e-9 && (n[1].end - 2.32).abs() < 1e-9);
        // off: as played
        let mut m = vec![RecNote { key: 60, vel: 100, start: 1.1, end: 1.6, ch: None, mch: 0 }];
        quantize(&mut m, 0.0);
        assert_eq!(m[0].start, 1.1);
        // a note on another channel keeps it in the pattern
        let laid = layout(&n, 5, &crate::model::SigMap::constant()).unwrap();
        assert_eq!((laid.notes[0].ch, laid.notes[1].ch), (5, 9));
    }

    #[test]
    fn notes_played_over_a_looping_pattern_fold_back_into_it() {
        let rn = |start: f64, end: f64| RecNote { key: 60, vel: 127, start, end, ch: None, mch: 0 };
        // a 4-beat loop from beat 0: beat 5.5 (second pass) is beat 1.5 of the pattern; a note
        // held over the wrap keeps its length; one longer than the loop is cut to it
        let n = fold_loop(&[rn(1.0, 2.0), rn(5.5, 6.0), rn(3.5, 4.5), rn(0.0, 9.0)], 7, 0.0, 4.0);
        let at: Vec<(f32, f32)> = n.iter().map(|x| (x.step, x.len)).collect();
        assert_eq!(at, vec![(4.0, 4.0), (6.0, 2.0), (14.0, 4.0), (0.0, 16.0)]);
        assert!(n.iter().all(|x| x.ch == 7 && x.p == Some(60) && x.trig == Some(false)));
        // a loop range inside the pattern: beats [2, 4), the third pass's beat 6.5 is beat 2.5
        let n = fold_loop(&[rn(6.5, 7.0)], 7, 2.0, 2.0);
        assert_eq!(n[0].step, 10.0);
    }

    #[test]
    fn parses_note_on_off() {
        assert_eq!(MidiMsg::parse(&[0x90, 60, 100]), Some(MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 }));
        assert_eq!(MidiMsg::parse(&[0x93, 61, 1]), Some(MidiMsg::NoteOn { ch: 3, key: 61, vel: 1 }));
        assert_eq!(MidiMsg::parse(&[0x80, 60, 64]), Some(MidiMsg::NoteOff { ch: 0, key: 60 }));
        assert_eq!(MidiMsg::parse(&[0x8F, 60, 0]), Some(MidiMsg::NoteOff { ch: 15, key: 60 }));
    }

    #[test]
    fn note_on_velocity_zero_is_note_off() {
        assert_eq!(MidiMsg::parse(&[0x90, 60, 0]), Some(MidiMsg::NoteOff { ch: 0, key: 60 }));
    }

    #[test]
    fn parses_sustain_with_threshold() {
        assert_eq!(MidiMsg::parse(&[0xB0, 64, 127]), Some(MidiMsg::Sustain { ch: 0, down: true }));
        assert_eq!(MidiMsg::parse(&[0xB0, 64, 64]), Some(MidiMsg::Sustain { ch: 0, down: true }));
        assert_eq!(MidiMsg::parse(&[0xB2, 64, 63]), Some(MidiMsg::Sustain { ch: 2, down: false }));
        assert_eq!(MidiMsg::parse(&[0xB0, 64, 0]), Some(MidiMsg::Sustain { ch: 0, down: false }));
    }

    #[test]
    fn parses_pitch_bend() {
        assert_eq!(MidiMsg::parse(&[0xE0, 0x00, 0x40]), Some(MidiMsg::PitchBend { ch: 0, value: 0 }));
        assert_eq!(MidiMsg::parse(&[0xE0, 0x00, 0x00]), Some(MidiMsg::PitchBend { ch: 0, value: -8192 }));
        assert_eq!(MidiMsg::parse(&[0xE1, 0x7F, 0x7F]), Some(MidiMsg::PitchBend { ch: 1, value: 8191 }));
        assert!((MidiMsg::bend_semitones(-8192) + 2.0).abs() < 1e-6);
        assert_eq!(MidiMsg::bend_semitones(0), 0.0);
    }

    #[test]
    fn parses_all_notes_off_and_the_other_controllers() {
        assert_eq!(MidiMsg::parse(&[0xB0, 123, 0]), Some(MidiMsg::AllNotesOff { ch: 0, cc: 123 }));
        assert_eq!(MidiMsg::parse(&[0xB0, 120, 0]), Some(MidiMsg::AllNotesOff { ch: 0, cc: 120 }));
        // the volume CC now decodes (a learned map may drive a parameter with it)…
        assert_eq!(MidiMsg::parse(&[0xB0, 7, 100]), Some(MidiMsg::Controller { ch: 0, cc: 7, value: 100 }));
        assert_eq!(MidiMsg::parse(&[0xB2, 10, 0]), Some(MidiMsg::Controller { ch: 2, cc: 10, value: 0 }));
        // …while system and other non-channel-voice messages stay out
        assert_eq!(MidiMsg::parse(&[0xC0, 5]), None); // program change
        assert_eq!(MidiMsg::parse(&[0xF8]), None); // clock
        assert_eq!(MidiMsg::parse(&[0xFE]), None);
    }

    #[test]
    fn rejects_malformed() {
        assert_eq!(MidiMsg::parse(&[]), None);
        assert_eq!(MidiMsg::parse(&[0x90]), None);
        assert_eq!(MidiMsg::parse(&[0x90, 60]), None);
        assert_eq!(MidiMsg::parse(&[0x90, 200, 10]), None);
        assert_eq!(MidiMsg::parse(&[0x90, 60, 200]), None);
        assert_eq!(MidiMsg::parse(&[0x40, 60, 100]), None); // data byte first
    }

    #[test]
    fn velocity_maps_to_unit_gain() {
        assert_eq!(MidiMsg::vel_gain(127), 1.0);
        assert!((MidiMsg::vel_gain(64) - 0.5039).abs() < 1e-3);
    }

    #[test]
    fn records_a_simple_note() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(1.0, 60, 100);
        r.note_off(1.5, 60);
        assert_eq!(r.finish(4.0), vec![RecNote { key: 60, vel: 100, start: 1.0, end: 1.5, ch: None, mch: 0 }]);
    }

    #[test]
    fn held_notes_end_at_stop() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(2.0, 64, 90);
        let n = r.finish(3.25);
        assert_eq!(n, vec![RecNote { key: 64, vel: 90, start: 2.0, end: 3.25, ch: None, mch: 0 }]);
    }

    #[test]
    fn count_in_events_are_dropped() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(-2.0, 60, 100);
        r.note_off(-1.0, 60);
        assert!(r.is_empty());
        assert!(r.finish(1.0).is_empty());
    }

    #[test]
    fn sustain_extends_notes_until_pedal_up() {
        let mut r = MidiRecorder::new(0.0);
        r.sustain(0.0, true);
        r.note_on(0.5, 60, 100);
        r.note_off(1.0, 60);
        r.note_on(1.5, 62, 100);
        r.note_off(1.75, 62);
        r.sustain(3.0, false);
        let n = r.finish(8.0);
        assert_eq!(n[0], RecNote { key: 60, vel: 100, start: 0.5, end: 3.0, ch: None, mch: 0 });
        assert_eq!(n[1], RecNote { key: 62, vel: 100, start: 1.5, end: 3.0, ch: None, mch: 0 });
    }

    #[test]
    fn restriking_a_key_ends_the_previous_note() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(0.0, 60, 100);
        r.note_on(1.0, 60, 80);
        r.note_off(1.5, 60);
        let n = r.finish(4.0);
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].end, 1.0);
        assert_eq!(n[1], RecNote { key: 60, vel: 80, start: 1.0, end: 1.5, ch: None, mch: 0 });
    }

    #[test]
    fn loop_wrap_does_not_produce_negative_length() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(7.9, 60, 100);
        r.note_off(0.1, 60); // loop wrapped back to the start
        let n = r.finish(8.0);
        assert!(n[0].end >= n[0].start);
    }

    #[test]
    fn a_take_keeps_each_notes_midi_channel_and_one_key_on_two_channels_is_two_notes() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on_from(1.0, 60, 100, None, 2);
        r.note_on_from(1.5, 60, 90, None, 0);
        r.note_off_from(2.0, 60, None, 0);
        r.note_off_from(3.0, 60, None, 2);
        let n = r.finish(4.0);
        assert_eq!(n.iter().map(|x| (x.mch, x.start, x.end)).collect::<Vec<_>>(), [(2, 1.0, 3.0), (0, 1.5, 2.0)]);
        // into a song take, a pattern loop and a growing pattern alike
        let c = layout(&n, 7, &crate::model::SigMap::constant()).unwrap();
        assert_eq!(c.notes.iter().map(|x| x.mch).collect::<Vec<_>>(), [2, 0]);
        assert_eq!(fold_loop(&n, 7, 0.0, 4.0).iter().map(|x| x.mch).collect::<Vec<_>>(), [2, 0]);
        assert_eq!(place(&n, 7).iter().map(|x| x.mch).collect::<Vec<_>>(), [2, 0]);
        // the pedal holds each channel's key apart too
        let mut r = MidiRecorder::new(0.0);
        r.sustain(0.0, true);
        r.note_on_from(1.0, 62, 100, None, 4);
        r.note_off_from(1.5, 62, None, 4);
        r.sustain(2.5, false);
        assert_eq!(r.finish(4.0), vec![RecNote { key: 62, vel: 100, start: 1.0, end: 2.5, ch: None, mch: 4 }]);
    }

    #[test]
    fn layout_snaps_to_bars_and_converts_to_steps() {
        let notes = [
            RecNote { key: 60, vel: 127, start: 4.5, end: 5.0, ch: None, mch: 0 },
            RecNote { key: 64, vel: 64, start: 5.0, end: 6.25, ch: None, mch: 0 },
        ];
        let c = layout(&notes, 7, &crate::model::SigMap::constant()).unwrap();
        assert_eq!(c.start, 4.0);
        assert_eq!(c.len, 4.0); // up to 6.25 → 2.25 beats in → one bar
        assert_eq!(c.notes.len(), 2);
        assert_eq!(
            c.notes[0],
            Note {
                ch: 7,
                step: 2.0,
                len: 2.0,
                p: Some(60),
                v: 1.0,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            }
        );
        assert_eq!(c.notes[1].step, 4.0);
        assert_eq!(c.notes[1].len, 5.0);
        assert!((c.notes[1].v - 64.0 / 127.0).abs() < 1e-6);
    }

    #[test]
    fn layout_spans_extra_bars_and_enforces_min_length() {
        let notes = [
            RecNote { key: 60, vel: 100, start: 3.9, end: 3.9, ch: None, mch: 0 },
            RecNote { key: 62, vel: 100, start: 8.0, end: 9.5, ch: None, mch: 0 },
        ];
        let c = layout(&notes, 1, &crate::model::SigMap::constant()).unwrap();
        assert_eq!(c.start, 0.0);
        assert_eq!(c.len, 12.0);
        assert_eq!(c.notes[0].len, MIN_NOTE_STEPS);
        assert_eq!(c.notes[1].step, 32.0);
    }

    #[test]
    fn layout_of_nothing_is_none() {
        assert!(layout(&[], 1, &crate::model::SigMap::constant()).is_none());
    }
}
