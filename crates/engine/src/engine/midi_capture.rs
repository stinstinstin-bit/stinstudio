//! Explicit, volatile capture of a stopped-transport MIDI phrase. This lives on the
//! input side of the existing MIDI-take lock, never in the audio render callback.
use super::*;
use std::time::Instant;

const NOTE_LIMIT: usize = 2048;
const PHRASE_SECONDS: f64 = 30.0;
const GAP_SECONDS: f64 = 4.0;

#[derive(Clone, Copy)]
struct Held {
    key: u8,
    mch: u8,
    typing: bool,
    vel: u8,
    at: f64,
}

/// One input-side MIDI note event; keep identity, velocity and direction together.
#[derive(Clone, Copy)]
pub(super) struct CaptureEvent {
    pub(super) target: Id,
    pub(super) mch: u8,
    pub(super) key: u8,
    pub(super) vel: u8,
    pub(super) typing: bool,
    pub(super) on: bool,
}

pub(super) struct MidiCapture {
    pub(super) target: Id,
    pub(super) bpm: f64,
    clock: Instant,
    start: Option<f64>,
    last_end: f64,
    held: Vec<Held>,
    done: Vec<midi::RecNote>,
    overflow: bool,
}
impl MidiCapture {
    fn new(target: Id, bpm: f64) -> Self {
        Self {
            target,
            bpm,
            clock: Instant::now(),
            start: None,
            last_end: 0.0,
            held: Vec::with_capacity(NOTE_LIMIT),
            done: Vec::with_capacity(NOTE_LIMIT),
            overflow: false,
        }
    }
    pub(super) fn event(&mut self, now: Instant, input: CaptureEvent) {
        if let Some(elapsed) = now.checked_duration_since(self.clock) {
            self.event_at(elapsed.as_secs_f64(), input);
        }
    }
    fn event_at(&mut self, at: f64, input: CaptureEvent) {
        let CaptureEvent { target, mch, key, vel, typing, on } = input;
        if self.target != target || self.overflow {
            return;
        }
        if on && self.held.is_empty() && at - self.last_end > GAP_SECONDS {
            self.done.clear();
            self.start = None;
        }
        if !on && self.start.is_none() {
            return;
        }
        let pos = self.held.iter().position(|h| h.key == key && h.mch == mch && h.typing == typing);
        if pos.is_none() && !on {
            return;
        }
        let first = *self.start.get_or_insert(at);
        if at - first > PHRASE_SECONDS || (on && self.done.len() + self.held.len() >= NOTE_LIMIT) {
            self.overflow = true;
            return;
        }
        if let Some(i) = pos {
            // A retrigger of the same key/channel closes its previous MIDI note.
            let h = self.held.swap_remove(i);
            let beats = |s: f64| (s - first).max(0.0) * self.bpm / 60.0;
            self.done.push(midi::RecNote {
                key: h.key,
                vel: h.vel,
                start: beats(h.at),
                end: beats(at.max(h.at)),
                ch: Some(self.target),
                mch: h.mch,
            });
            self.last_end = at;
        }
        if on {
            self.held.push(Held { key, mch, typing, vel, at });
        }
    }
    fn notes(&self) -> Result<Vec<Note>, EngineError> {
        if self.overflow {
            return Err(EngineError::Msg("MIDI phrase exceeded 30 seconds or 2048 notes; arm again".into()));
        }
        if !self.held.is_empty() {
            return Err(EngineError::Msg("Release all MIDI keys before capturing the phrase".into()));
        }
        if self.done.is_empty() {
            return Err(EngineError::Msg("No captured notes yet. Play a phrase on the armed instrument".into()));
        }
        Ok(midi::place(&self.done, self.target))
    }
}
impl Engine {
    pub fn midi_capture_arm(&self, target: Id) -> Result<(), EngineError> {
        let c = self.core.lock();
        if c.transport.playing || c.transport.rec || c.pat_loop.is_some() {
            return Err(EngineError::Msg("Stop playback and recording before arming MIDI capture".into()));
        }
        if !c.project.channels.iter().any(|ch| ch.id == target) {
            return Err(EngineError::Msg("Select an instrument to capture MIDI".into()));
        }
        self.midi_take.lock().capture = Some(MidiCapture::new(target, c.project.bpm));
        Ok(())
    }
    pub fn midi_capture_clear(&self) {
        self.midi_take.lock().capture = None;
    }
    pub fn midi_capture_commit(&self) -> Result<Id, EngineError> {
        let mut c = self.core.lock();
        if c.transport.playing || c.transport.rec || c.pat_loop.is_some() {
            return Err(EngineError::Msg("Stop playback and recording before capturing MIDI".into()));
        }
        let mut t = self.midi_take.lock();
        let cap = t.capture.as_ref().ok_or_else(|| EngineError::Msg("Arm MIDI capture first".into()))?;
        if !c.project.channels.iter().any(|ch| ch.id == cap.target) || c.project.bpm != cap.bpm {
            t.capture = None;
            return Err(EngineError::Msg("MIDI target or tempo changed; arm again".into()));
        }
        let notes = cap.notes()?;
        // Same native landing primitive as the ordinary pattern take, but into a new
        // pattern. Existing patterns and the arrangement remain untouched.
        let id = c.project.next_id;
        let color = c.project.channels.iter().find(|ch| ch.id == cap.target).unwrap().color.clone();
        let pattern = Pattern {
            id,
            name: "Captured MIDI".into(),
            color,
            len: Pattern::content_len(&notes),
            min_len: 4.0,
            bar: 4.0,
            notes,
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        };
        let before = c.project.clone();
        let dirty = ops::apply_all(&mut c.project, &[Op::PutPattern { pattern }])?;
        t.capture = None; // consume only after successful landing
        drop(t);
        push_undo(&mut c, before, Some("Capture MIDI".into()));
        c.revision += 1;
        self.sync(&mut c, dirty);
        self.changed(c);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_lands_once_undoable_and_clears_on_project_switch() {
        let p = Project::starter();
        let ch = p.channels[0].id;
        let e = Engine::new(p.clone(), Arc::new(NoPlugins));
        assert!(e.midi_capture_commit().is_err());
        e.midi_capture_arm(ch).unwrap();
        assert!(e.midi_capture_commit().is_err());
        e.typing_note(ch, 60, 0.8, true); // preview/probe, not an intentional typing event
        e.typing_note(ch, 60, 0.0, false);
        assert!(e.midi_capture_commit().is_err());
        e.typing_note_input(ch, 64, 0.8, true, true);
        e.typing_note_input(ch, 64, 0.0, false, true);
        assert_eq!(e.project().patterns.len(), p.patterns.len());
        let id = e.midi_capture_commit().unwrap();
        let after = e.project();
        let notes = &after.patterns.iter().find(|p| p.id == id).unwrap().notes;
        assert_eq!(notes.len(), 1);
        assert_eq!((notes[0].ch, notes[0].p), (ch, Some(64)));
        assert_eq!(after.clips, p.clips);
        assert!(e.midi_capture_commit().is_err());
        assert!(e.undo());
        assert_eq!(e.project().patterns, p.patterns);
        e.midi_capture_arm(ch).unwrap();
        e.typing_note_input(ch, 65, 0.8, true, true);
        e.typing_note_input(ch, 65, 0.0, false, true);
        e.new_project(p).unwrap();
        assert!(e.midi_capture_commit().is_err());
    }
    #[test]
    fn captures_live_device_channels_only_when_armed() {
        let p = Project::starter();
        let ch = p.channels[0].id;
        let e = Engine::new(p, Arc::new(NoPlugins));
        e.midi_configure(Some(ch), true);
        e.midi_event(MidiMsg::NoteOn { ch: 3, key: 60, vel: 100 });
        e.midi_event(MidiMsg::NoteOff { ch: 3, key: 60 });
        assert!(e.midi_capture_commit().is_err());
        e.midi_capture_arm(ch).unwrap();
        e.midi_event(MidiMsg::NoteOn { ch: 3, key: 60, vel: 100 });
        e.midi_event(MidiMsg::NoteOn { ch: 7, key: 60, vel: 90 });
        e.midi_event(MidiMsg::NoteOff { ch: 7, key: 60 });
        e.midi_event(MidiMsg::NoteOff { ch: 3, key: 60 });
        let id = e.midi_capture_commit().unwrap();
        let p = e.project();
        let notes = &p.patterns.iter().find(|p| p.id == id).unwrap().notes;
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().any(|n| n.mch == 3));
        assert!(notes.iter().any(|n| n.mch == 7));
    }
    #[test]
    fn capture_pairs_overlapping_channels_and_retrigger() {
        let mut c = MidiCapture::new(42, 120.0);
        c.event_at(1.0, CaptureEvent { target: 42, mch: 1, key: 60, vel: 90, typing: false, on: true });
        c.event_at(1.25, CaptureEvent { target: 42, mch: 2, key: 60, vel: 110, typing: false, on: true });
        c.event_at(1.5, CaptureEvent { target: 42, mch: 1, key: 60, vel: 0, typing: false, on: false });
        assert!(c.notes().is_err());
        c.event_at(2.0, CaptureEvent { target: 42, mch: 2, key: 60, vel: 0, typing: false, on: false });
        let ns = c.notes().unwrap();
        assert_eq!(ns.len(), 2);
        assert_eq!((ns[0].step, ns[0].len, ns[0].mch), (0.0, 4.0, 1));
        assert_eq!((ns[1].step, ns[1].len, ns[1].mch), (2.0, 6.0, 2));
    }
    #[test]
    fn capture_resets_after_gap_and_ignores_unselected() {
        let mut c = MidiCapture::new(42, 90.0);
        c.event_at(0.0, CaptureEvent { target: 43, mch: 0, key: 50, vel: 100, typing: true, on: true });
        assert!(c.notes().is_err());
        c.event_at(1.0, CaptureEvent { target: 42, mch: 0, key: 50, vel: 100, typing: true, on: true });
        c.event_at(2.0, CaptureEvent { target: 42, mch: 0, key: 50, vel: 0, typing: true, on: false });
        c.event_at(7.0, CaptureEvent { target: 42, mch: 0, key: 51, vel: 100, typing: true, on: true });
        c.event_at(8.0, CaptureEvent { target: 42, mch: 0, key: 51, vel: 0, typing: true, on: false });
        let ns = c.notes().unwrap();
        assert_eq!(ns.len(), 1);
        assert_eq!((ns[0].p, ns[0].step, ns[0].len), (Some(51), 0.0, 6.0));
    }
}
