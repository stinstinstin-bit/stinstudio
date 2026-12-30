//! Recording takes: audio and MIDI finalisation, live MIDI routing, pattern takes.

use super::midi_capture::CaptureEvent;
use super::*;

impl Engine {
    /// Finishes the running take: it is in the project as one undo step. `Err`: at least one
    /// recorded pass could not be written to disk yet (it plays from memory meanwhile).
    pub(crate) fn finish_take(&self) -> Result<(), EngineError> {
        let shared = self.shared();
        let mut c = self.core.lock();
        if let Some(t) = c.take.as_mut() {
            t.resolve(&shared);
        }
        for t in c.lanes.more.iter_mut() {
            t.resolve(&shared);
        }
        let written = self.finalize_take(&mut c);
        if c.graph_deferred {
            self.sync(&mut c, Dirty { timeline: false, mixer: true, params: true });
        }
        written
    }

    pub(crate) fn finalize_take(&self, c: &mut Core) -> Result<(), EngineError> {
        if c.take.is_none() {
            return Ok(());
        }
        let hushed = c.take.as_ref().is_some_and(|t| t.hushes(&c.project));
        let landed = self.land_take(c);
        if c.unwritten.is_empty() {
            self.take_safety.lock().done();
        }
        if hushed {
            // what a resample kept silent on its track plays again, whether or not a take landed
            self.sync(c, Dirty { timeline: true, ..Default::default() });
        }
        landed
    }

    fn land_take(&self, c: &mut Core) -> Result<(), EngineError> {
        let Some(mut take) = c.take.take() else { return Ok(()) };
        let mut lanes = std::mem::take(&mut c.lanes);
        // whatever is still in the ring belongs to this recording
        if let Some(w) = c.wires.as_mut() {
            while let Ok(x) = w.record.pop() {
                lanes.push(&mut take, x);
            }
        }
        if take.start.is_nan() {
            return Ok(()); // punched in, but the audio thread never started capturing
        }
        if !take.resample && self.midi_take.lock().played {
            return Ok(()); // the armed track was played on a MIDI keyboard: this is a MIDI take
        }
        let before = c.project.clone();
        let mut failures = vec![];
        let mut landed = false;
        for t in std::iter::once(take).chain(lanes.more) {
            landed |= self.land_one(c, t, &mut failures);
        }
        if !landed {
            return Ok(());
        }
        let written = match failures.first() {
            Some(e) => Err(EngineError::Msg(format!(
                "The recording is in the song, but it could not be saved to disk yet ({e}). Free some space and keep StinStudio open: it keeps trying."
            ))),
            None => Ok(()),
        };
        push_undo(c, before, Some("Record take".into()));
        c.revision += 1;
        self.sync(c, Dirty { timeline: true, ..Default::default() });
        written
    }

    /// Puts one track's recording into the song. False when there is nothing in it.
    fn land_one(&self, c: &mut Core, take: RecBuf, failures: &mut Vec<String>) -> bool {
        // one beat's worth of seconds and every beat conversion below go through the map
        // (anchored where the take plays), not the base tempo
        let tempo = c.project.tempo_map();
        let spb = 60.0 / tempo.bpm_at(take.start.max(0.0));
        let sr = take.sr as f64;
        // Latency compensation: input captured at frame `j` was sung to what was heard
        // `skip` frames earlier. Dropping the first `skip` frames moves the whole take
        // earlier; pass marks (written when the audio thread wrapped) then land exactly
        // on the loop start of what was heard, so they stay where they are.
        let skip = take.skip.min(take.frames());
        let data = &take.data[skip * 2..];
        let total = data.len() / 2;
        // one pass per loop cycle; a last pass cut off within a beat of the wrap is not a take
        let mut bounds = vec![0];
        bounds.extend(take.marks.iter().copied().take_while(|&m| m <= total));
        let complete = bounds.len() - 1;
        if bounds.last() != Some(&total) {
            bounds.push(total);
        }
        let mut passes = vec![];
        for k in 0..bounds.len() - 1 {
            let (f0, f1) = (bounds[k], bounds[k + 1]);
            let secs = f1.saturating_sub(f0) as f64 / sr;
            let cut_short = k > 0 && k >= complete;
            if secs < if cut_short { spb } else { 0.05 } {
                continue;
            }
            let start = if k == 0 { take.start } else { take.lap.map(|l| l.0).unwrap_or(take.start) };
            let full_len = take.lap.filter(|_| k < complete).map(|(_, end)| end - start);
            // Each loop boundary is rounded to a device frame. Normalize that rounding only;
            // a tempo or range edit during recording can change the actual pass length.
            let exact = full_len
                .map(|beats| {
                    let from = if k == 0 { take.start } else { take.lap.map(|l| l.0).unwrap_or(take.start) };
                    (beats, (tempo.seconds_between(from.max(0.0), from.max(0.0) + beats) * sr).round() as usize)
                })
                .filter(|(_, frames)| *frames > 0 && frames.abs_diff(f1 - f0) <= 1);
            passes.push((start, exact, f0, f1));
        }
        // a redo: its spot is the one pass, the lead-in and what follows stay in the file's handles
        if let Some(k) = take.keep {
            let end = k.fb.min(total);
            let whole = (end == k.fb).then(|| (k.b - k.a, k.fb - k.fa));
            passes = if end as f64 >= k.fa as f64 + 0.05 * sr { vec![(k.a, whole, k.fa, end)] } else { vec![] };
        }
        if passes.is_empty() {
            return false;
        }
        let dir = audio_dir(c);
        let mut landed = vec![];
        // A loop recording is one continuous performance cut at the wraps. Each pass's file
        // keeps up to a handle of it on both sides (the end of the pass before, the start
        // of the next, what came in after the last wrap until Stop); the take plays only its
        // pass (`offset` skips the lead-in). A note held over the loop end, a crossfade at a
        // comp boundary and a take slipped to fix its timing then read what was really
        // recorded there instead of silence.
        let handle = if take.lap.is_some() || take.keep.is_some() { (TAKE_HANDLE_SECONDS * sr).round() as usize } else { 0 };
        // Resolve the take's naming & colour once from the track context (if manually named) or
        // from the recorded audio itself (Vocal vs Instrument) when recording onto a default track.
        let mut resolved_track_color: Option<String> = None;
        let mut take_name_prefix = String::from("Take");
        let mut track_was_default = false;
        if let Some(tr) = c.project.tracks.get(take.track) {
            if !crate::take_kind::is_default_track_name(&tr.name) {
                take_name_prefix = format!("{} – Take", tr.name.trim());
                resolved_track_color = Some(tr.color.clone());
            } else {
                track_was_default = true;
            }
        }
        if take.resample {
            // the app's own output is no voice or guitar to guess a name from
            take_name_prefix = String::from("Resample");
            track_was_default = false;
        }
        let mut classified_role: Option<crate::take_kind::TakeRole> = None;
        let mut pending_track_update: Option<(String, String, &'static str)> = None;
        for (start, exact, f0, f1) in passes {
            let (a, b) = (f0.saturating_sub(handle), (f1 + handle).min(total));
            let mut data = data[a * 2..b * 2].to_vec();
            if let Some((_, frames)) = exact {
                let want = (f0 - a + frames) * 2;
                if data.len() < want {
                    data.resize(want, 0.0);
                }
            }
            if track_was_default && classified_role.is_none() {
                let role = crate::take_kind::classify_take(&data, take.sr);
                classified_role = Some(role);
                take_name_prefix = role.take_prefix().into();
                let used: Vec<&str> = c.project.tracks.iter().map(|t| t.color.as_str()).collect();
                let col = crate::take_kind::next_palette_color(role.palette(), &used).to_string();
                resolved_track_color = Some(col.clone());
                let base = role.track_base_name();
                let existing: Vec<String> = c.project.tracks.iter().map(|t| t.name.to_ascii_lowercase()).collect();
                let new_name = if !existing.iter().any(|n| n == &base.to_ascii_lowercase()) {
                    base.to_string()
                } else {
                    (2..)
                        .map(|k| format!("{base} {k}"))
                        .find(|cand| !existing.iter().any(|n| n == &cand.to_ascii_lowercase()))
                        .unwrap_or_else(|| base.to_string())
                };
                pending_track_update = Some((new_name, col, role.icon()));
            }
            let pass_secs = (f1 - f0) as f64 / sr;
            let offset = (f0 - a) as f64 / sr * tempo.bpm_at(start.max(0.0)) / 60.0;
            let secs = data.len() as f64 / 2.0 / sr;
            let id = c.project.alloc_id();
            let n = c.project.sources.iter().filter(|s| s.name.starts_with(&take_name_prefix)).count() + 1;
            let name = format!("{take_name_prefix} {n}");
            let stem = sanitize(&format!("{name} {id}"));
            let path = fresh_path(&dir, &stem);
            let written = write_wav(&path, &data, take.sr);
            let audio = Arc::new(Audio::from_stereo(data, take.sr, 1));
            if let Err(e) = written {
                // the take is in the project and plays from memory; its file is written as soon
                // as that is possible, and the safety copy stays until then
                log::error!("could not write recording {}: {e}", path.display());
                failures.push(e);
                c.unwritten.push((path.clone(), audio.clone(), take.sr));
            }
            c.project.sources.push(Source {
                id,
                name,
                color: resolved_track_color.clone().unwrap_or_else(|| "#ff8fc4".into()),
                path: path.display().to_string(),
                dur: secs,
                sr: take.sr,
                ch: 1,
                peak_db: crate::dsp::gain_to_db(audio.peak()),
            });
            c.sources.insert(id, audio);
            // the take's length in beats: its seconds laid on the map from where it plays
            let beats = exact
                .map_or(tempo.beat_at(tempo.seconds_at(start.max(0.0)) + pass_secs) - start.max(0.0), |(beats, _)| beats)
                .min(TOTAL_BEATS - start);
            landed.push((id, start, beats, offset));
        }
        if let Some((new_name, col, icon)) = pending_track_update {
            if let Some(tr) = c.project.tracks.get_mut(take.track) {
                tr.name = new_name;
                tr.color = col;
                if tr.icon.is_none() {
                    tr.icon = Some(icon.into());
                }
            }
        }
        crate::comp::land_takes(&mut c.project, take.track as u32, &landed);
        true
    }

    /// Plays a few notes on the hardware synth of channel `chan` and times how long their sound takes
    /// to come back on `track`'s input, ms: what [`crate::model::TrackInput::synth_ms`] holds. Takes
    /// about three seconds; the input must be open and the transport stopped. Not for the UI thread.
    pub fn measure_synth(&self, track: Id, chan: Id) -> Result<f32, EngineError> {
        let (src, sr) = {
            let c = self.core.lock();
            let t = c.project.tracks.iter().find(|t| t.id == track).ok_or_else(|| EngineError::Msg("that track is gone".into()))?;
            if c.transport.playing {
                return Err(EngineError::Msg("stop the song first".into()));
            }
            if c.project.channel(chan).is_none_or(|x| x.midi_out.is_none()) {
                return Err(EngineError::Msg("that instrument does not send its notes to a synth yet".into()));
            }
            let sr = c.wires.as_ref().map(|w| w.sr).ok_or_else(|| EngineError::Msg("the audio is not running".into()))?;
            (t.in_src(), sr)
        };
        let shared = self.shared();
        let mut heard: Vec<u32> = vec![];
        for _ in 0..5 {
            // the note before has to be gone, or it would be what is heard
            let quiet = std::time::Instant::now();
            let mut still = 0;
            while still < 8 && quiet.elapsed() < Duration::from_millis(1500) {
                shared.take_in_levels();
                std::thread::sleep(Duration::from_millis(25));
                let lv = shared.take_in_levels();
                let at = |c: u8| lv.get(usize::from(c)).copied().unwrap_or(0.0);
                let loud = if src == InSrc::SETTINGS { shared.take_in_level() } else { at(src.0).max(at(src.1)) };
                still = if loud < 0.01 { still + 1 } else { 0 };
            }
            shared.take_probe();
            send(&mut self.core.lock(), Cmd::InProbe(src));
            self.typing_note(chan, 60, 1.0, true);
            let t0 = std::time::Instant::now();
            while t0.elapsed() < Duration::from_millis(800) {
                std::thread::sleep(Duration::from_millis(5));
                if let Some(f) = shared.take_probe() {
                    heard.push(f);
                    break;
                }
            }
            self.typing_note(chan, 60, 0.0, false);
        }
        heard.sort_unstable();
        if heard.len() < 3 {
            return Err(EngineError::Msg(
                "the synth was not heard on this input. Is it on, turned up and plugged into the right input?".into(),
            ));
        }
        Ok(heard[heard.len() / 2] as f32 * 1000.0 / sr)
    }

    /// Which take of comp `id` sang each line best ([`crate::take_rate`]). Takes seconds on long
    /// takes: not for the audio or UI thread.
    pub fn rate_takes(&self, id: Id) -> Result<Vec<crate::take_rate::LineRating>, EngineError> {
        let (comp, origin, tempo, key, audio) = {
            let c = self.core.lock();
            let comp = c.project.comps.iter().find(|x| x.id == id).ok_or_else(|| EngineError::Msg("those takes are gone".into()))?.clone();
            let clip = c.project.clips.iter().find(|x| x.kind == ClipKind::Comp && x.source == id);
            let origin = clip.map_or(0.0, |x| x.start - x.offset);
            let key = c.project.key.map(|k| (u32::from(k), crate::pitch::scale_mask(c.project.scale)));
            let audio = comp_audio(&c.sources, std::slice::from_ref(&comp));
            (comp, origin, c.project.tempo_map(), key, audio)
        };
        Ok(crate::take_rate::rate(&comp, origin, &tempo, key, &|s| audio.get(&s).cloned()))
    }

    // ------------------------------------------------------------ live MIDI

    /// Sets what the MIDI keyboard plays. `target`: the channel (instrument) to play, `None` =
    /// the first pitched channel. `live`: a device is connected; without one nothing is
    /// recorded and playing stops. Anything still sounding is released when this changes.
    pub fn midi_configure(&self, target: Option<Id>, live: bool) {
        let mut c = self.core.lock();
        let changed = c.midi.target != target || c.midi.live != live;
        c.midi.target = target;
        c.midi.live = live;
        self.refresh_midi(&c);
        self.midi_fast.live.store(live, Release);
        if changed {
            self.midi_capture_clear();
            self.midi_fast.send(Cmd::MidiOff);
        }
    }

    /// The channel the keyboard plays right now (the chosen one, else the first pitched
    /// channel, else the first channel).
    pub fn midi_target(&self) -> Option<Id> {
        midi_channel(&self.core.lock())
    }

    /// A note from the computer keyboard used as a piano (FL "typing keyboard"): plays `chan`
    /// like a MIDI key, through the same lock-free ring, whether or not a MIDI device is connected.
    pub fn typing_note(&self, chan: Id, key: u8, vel: f32, on: bool) {
        self.typing_note_input(chan, key, vel, on, false);
    }

    pub fn typing_note_input(&self, chan: Id, key: u8, vel: f32, on: bool, capture: bool) {
        let now = std::time::Instant::now();
        let ins = match self.midi_fast.ins.load(Relaxed) {
            usize::MAX => None,
            i => Some(i),
        };
        let vel = if on { vel.clamp(0.0, 1.0) } else { 0.0 };
        let key = key.min(127);
        self.midi_fast.send(Cmd::MidiNote { chan, key, vel, on, ins: if on { ins } else { None }, mch: 0 });
        // while a take records notes, the computer keyboard plays into it like a MIDI keyboard
        // one snapshot, the loop generation first (as in `midi_event`): a pattern take armed
        // before the audio thread runs its loop must not timestamp keys on the previous loop
        let shared = self.shared();
        let (gen, song, pat, count) = (shared.pat_gen(), shared.beat(), shared.pat_beat(), shared.pat_count());
        let mut t = self.midi_take.lock();
        if capture {
            if let Some(cap) = t.capture.as_mut() {
                cap.event(now, CaptureEvent { target: chan, mch: 0, key, vel: (vel * 127.0).round() as u8, typing: true, on });
            }
        }
        let beat = t.beat(song, pat, count);
        let this_loop = t.pat.as_ref().is_none_or(|p| p.gen == gen);
        if let Some((r, _, _)) = t.rec.as_mut().filter(|_| this_loop || !on) {
            if on {
                r.note_on_ch(beat, key, (vel * 127.0).round() as u8, Some(chan));
                t.played = true;
            } else {
                r.note_off_ch(beat, key, Some(chan));
            }
        }
    }

    /// The computer keyboard's pedal (Tab): notes ring until it is let go, live and in the take,
    /// like a MIDI keyboard's sustain pedal.
    pub fn typing_sustain(&self, down: bool) {
        self.midi_fast.send(Cmd::MidiSustain(down));
        let shared = self.shared();
        let (gen, song, pat, count) = (shared.pat_gen(), shared.beat(), shared.pat_beat(), shared.pat_count());
        let mut t = self.midi_take.lock();
        let beat = t.beat(song, pat, count);
        let this_loop = t.pat.as_ref().is_none_or(|p| p.gen == gen);
        if let Some((r, _, _)) = t.rec.as_mut().filter(|_| this_loop) {
            r.sustain(beat, down);
        }
    }

    /// Releases every sounding keyboard note (device unplugged).
    pub fn midi_panic(&self) {
        self.midi_capture_clear();
        self.midi_fast.send(Cmd::MidiOff);
    }

    /// Publishes the channel and insert the keyboard plays for the lock-free event path.
    pub(crate) fn refresh_midi(&self, c: &Core) {
        {
            let mut t = self.midi_take.lock();
            if t.capture.as_ref().is_some_and(|cap| cap.bpm != c.project.bpm || !c.project.channels.iter().any(|ch| ch.id == cap.target)) {
                t.capture = None;
            }
        }
        self.midi_fast.chan.store(midi_channel(c).unwrap_or(u64::MAX), Relaxed);
        self.midi_fast.ins.store(armed_insert(c).unwrap_or(usize::MAX), Relaxed);
        let mut bound = [0u64; 2];
        for m in midi_cc::active_cc_maps(&c.project, &c.global_cc_maps).iter().filter(|m| m.enabled && m.cc < 128) {
            bound[(m.cc / 64) as usize] |= 1 << (m.cc % 64);
        }
        for (w, b) in self.midi_fast.bound.iter().zip(bound) {
            w.store(b, Relaxed);
        }
    }

    /// A learned binding (the project's or a global one) drives a parameter with controller `cc`.
    /// Lock-free: a controller setup asks it on the MIDI input thread before taking a knob.
    pub fn cc_is_bound(&self, cc: u8) -> bool {
        cc < 128 && self.midi_fast.bound[(cc / 64) as usize].load(Relaxed) & (1 << (cc % 64)) != 0
    }

    /// While a take records: controller `cc` moved to `value` (0..127) — kept as a move of
    /// the take's channel unless a learned binding drives a parameter with that CC.
    fn record_cc(&self, cc: u8, value: u8, gen: u64, song: f64, pat: f64, count: f64) {
        if self.cc_is_bound(cc) {
            return;
        }
        let mut t = self.midi_take.lock();
        if cc < 128 {
            t.seen.0[cc as usize] = value.min(127);
        }
        let beat = t.beat(song, pat, count);
        let this_loop = t.pat.as_ref().is_none_or(|p| p.gen == gen);
        if let Some((r, _, _)) = t.rec.as_mut().filter(|_| this_loop) {
            r.cc(beat, cc, value);
        }
    }

    /// One decoded message from the keyboard. Plays through the audio thread's MIDI ring
    /// (no allocation there) and, while a take is armed, goes into the recorder at the
    /// playhead. Cheap and never waits for the core lock (the project being edited, saved
    /// or rebuilt); safe to call from the MIDI input thread.
    pub fn midi_event(&self, m: MidiMsg) {
        let now = std::time::Instant::now();
        let mf = &self.midi_fast;
        if !mf.live.load(Acquire) {
            return;
        }
        let chan = match mf.chan.load(Relaxed) {
            u64::MAX => None,
            id => Some(id),
        };
        let ins = match mf.ins.load(Relaxed) {
            usize::MAX => None,
            i => Some(i),
        };
        // one snapshot of the audio thread's position for the whole event: beats and the loop
        // generation must answer for the same instant, and every recorder input below decides
        // on that same generation (a recorder just armed — the audio thread still plays the
        // previous loop — must not timestamp anything on the wrong loop)
        let shared = self.shared();
        let (gen, song, pat, count) = (shared.pat_gen(), shared.beat(), shared.pat_beat(), shared.pat_count());
        match m {
            MidiMsg::NoteOn { ch: mch, key, vel } => {
                let Some(chan) = chan else { return };
                mf.send(Cmd::MidiNote { chan, key, vel: MidiMsg::vel_gain(vel), on: true, ins, mch });
                let mut t = self.midi_take.lock();
                if let Some(cap) = t.capture.as_mut() {
                    cap.event(now, CaptureEvent { target: chan, mch, key, vel, typing: false, on: true });
                }
                let beat = t.beat(song, pat, count);
                let this_loop = t.pat.as_ref().is_none_or(|p| p.gen == gen);
                if let Some((r, _, _)) = t.rec.as_mut() {
                    if this_loop {
                        // the note keeps the device's MIDI channel (a Chop Multi's parts pick by it)
                        r.note_on_from(beat, key, vel, None, mch);
                        t.played = true;
                    }
                }
            }
            MidiMsg::NoteOff { ch: mch, key } => {
                let Some(chan) = chan else { return };
                mf.send(Cmd::MidiNote { chan, key, vel: 0.0, on: false, ins: None, mch });
                let mut t = self.midi_take.lock();
                if let Some(cap) = t.capture.as_mut() {
                    cap.event(now, CaptureEvent { target: chan, mch, key, vel: 0, typing: false, on: false });
                }
                let beat = t.beat(song, pat, count);
                let this_loop = t.pat.as_ref().is_none_or(|p| p.gen == gen);
                if let Some((r, _, _)) = t.rec.as_mut() {
                    if this_loop {
                        r.note_off_from(beat, key, None, mch);
                    }
                }
            }
            MidiMsg::Sustain { down, .. } => {
                mf.send(Cmd::MidiSustain(down));
                let mut t = self.midi_take.lock();
                let beat = t.beat(song, pat, count);
                let this_loop = t.pat.as_ref().is_none_or(|p| p.gen == gen);
                if let Some((r, _, _)) = t.rec.as_mut() {
                    if this_loop {
                        r.sustain(beat, down);
                    }
                }
            }
            MidiMsg::PitchBend { ch, value } => {
                mf.send(Cmd::MidiBend(MidiMsg::bend_semitones(value)));
                mf.send(Cmd::MidiExpr { ch, kind: 2, value: (f32::from(value) / 8192.0).clamp(-1.0, 1.0) });
            }
            MidiMsg::ModWheel { value, .. } => {
                mf.send(Cmd::MidiMod(value as f32 / 127.0));
                self.record_cc(1, value, gen, song, pat, count);
            }
            MidiMsg::AllNotesOff { .. } => mf.send(Cmd::MidiOff),
            MidiMsg::Controller { ch, cc, value } => {
                if cc == 74 {
                    mf.send(Cmd::MidiExpr { ch, kind: 1, value: f32::from(value) / 127.0 });
                }
                mf.send(Cmd::MidiCc { cc, val: value });
                self.record_cc(cc, value, gen, song, pat, count);
            }
            MidiMsg::Pressure { ch, value } => {
                mf.send(Cmd::MidiPressure(value as f32 / 127.0));
                mf.send(Cmd::MidiExpr { ch, kind: 0, value: f32::from(value) / 127.0 });
            }
        }
    }

    /// Arms a learned binding's pickup anchor: the parameter's normalized value read by the
    /// UI when the binding was learned (the audio thread never inverts a parameter law to
    /// get it). A binding is INERT until its anchor arrives — it engages no controller move
    /// — and takes over from that value at its first CC event. `since_revision` is the
    /// revision the caller read the value at: the anchor is dropped when a project was
    /// opened or created after it (the new project's own load path arms its bindings); an
    /// ordinary edit in between does not drop it, since every edit moves the revision and
    /// only a replacement makes the value foreign. Not for the MIDI input thread: it takes
    /// the core lock.
    pub fn cc_learn_arm(&self, cc: u8, anchor: f32, since_revision: Option<u64>) {
        // clamp passes NaN through: a non-finite anchor reads as "no anchor" (the binding
        // stays inert); a CC beyond 127 cannot come from a device, and the op refuses it
        if cc > 127 || !anchor.is_finite() {
            return;
        }
        // the check and the send share one hold of the lock, and the arm rides the COMMAND
        // ring — the audio thread drains it before the MIDI ring, so an arm queued there
        // could be processed after a project switch that began later and land in the new
        // project. Here it keeps its place: before the switch (and cleared by it) or after
        let mut c = self.core.lock();
        if read_before_replacement(&c, since_revision) {
            return;
        }
        // an anchor is the position of ONE binding: with no enabled binding on this CC there
        // is nothing to arm (a learn whose op was refused, a binding removed meanwhile), and
        // what is remembered is the binding it answers for — a stream rebuilt after the CC
        // was re-learned must not be handed this anchor for the new binding. The active
        // binding: a project's map shadows the global one on the same CC (the anchor arms
        // the winner, a shadowed global twin must not steal it back)
        let Some(m) = c
            .project
            .cc_maps
            .iter()
            .find(|m| m.enabled && m.cc == cc)
            .or_else(|| c.global_cc_maps.iter().find(|m| m.enabled && m.cc == cc))
        else {
            return;
        };
        let value = anchor.clamp(0.0, 1.0);
        c.cc_anchors[cc as usize] = Some(CcAnchor { id: m.id, target: m.target.clone(), min: m.min, max: m.max, value });
        send(&mut c, Cmd::CcArm { cc, anchor: value });
    }

    /// PAT mode with Record on and Notes ticked: what the keyboard plays over the pattern loop
    /// goes into that pattern (on the channel the keyboard plays), added to what it holds.
    /// Without a loop range the pattern plays on past its end while the take runs, so the
    /// take extends it (FL's pattern recording); with one, the passes overdub that range.
    /// `Some(grow)` when a take began (the caller tells the audio thread whether to grow).
    pub(crate) fn begin_pat_take(&self, c: &mut Core) -> Option<bool> {
        let (id, range) = c.pat_loop?;
        // a resample records what is heard of the notes, in the song
        if !(c.transport.rec && c.transport.rec_notes) || c.transport.resamples().is_some() {
            return None;
        }
        let len = c.project.patterns.iter().find(|p| p.id == id).map(|p| p.len)?;
        let ch = midi_channel(c)?;
        let grow = range.is_none();
        let (la, lb) = crate::rt::loop_span(range, len);
        let la = if grow { 0.0 } else { la };
        let mut t = self.midi_take.lock();
        if t.rec.is_some() {
            return None;
        }
        t.played = false;
        t.serial = t.serial.wrapping_add(1);
        t.sent = 0;
        // events before the take's start (a count-in) are dropped
        t.rec = Some((MidiRecorder::new(la).with_prior(&t.seen.0), usize::MAX, ch));
        t.pat = Some(PatLoopRec { id, la, span: lb - la, grow, prev: f64::NEG_INFINITY, laps: 0.0, gen: c.pat_gen });
        Some(grow)
    }

    /// Ends a take over the pattern loop: the notes played join the pattern (one undo step;
    /// its length is fitted to whole bars over them, so a take that extended the pattern
    /// leaves it as long as what was played). False when no such take runs.
    pub(crate) fn finish_pat_take(&self, c: &mut Core) -> bool {
        let shared = self.shared();
        // the playhead counts as this loop's end only while the audio thread plays it
        let pb =
            if shared.pat_gen() == self.midi_take.lock().pat.as_ref().map_or(0, |p| p.gen) { shared.pat_beat() } else { f64::NEG_INFINITY };
        let (rec, ch, mut pl) = {
            let mut t = self.midi_take.lock();
            let Some(pl) = t.pat.take() else { return false };
            t.played = false;
            t.sent = 0;
            let Some((rec, _, ch)) = t.rec.take() else { return true };
            (rec, ch, pl)
        };
        let end = pl.unwrap(pb);
        let (played, ccs) = rec.finish_all(end);
        self.land_pat_take(c, played, &ccs, &pl, ch);
        // a growing loop plays on: it wraps at the pattern's end again from here. Sent after
        // the landed pattern's timeline (same ring), so the audio thread never wraps against
        // the old length; with the controller's generation, so a PatPlay/PatRange still
        // queued keeps its own
        if pl.grow && c.pat_loop.is_some() {
            let gen = c.pat_gen;
            send(c, Cmd::PatGrow(false, gen));
        }
        true
    }

    /// Follows the pattern loop's passes from the playhead (each housekeeping tick), so a key
    /// held across a wrap, and the take's end, count the passes even while no key moves.
    pub(crate) fn track_pat_take(&self) {
        let shared = self.shared();
        let (gen, pb) = (shared.pat_gen(), shared.pat_beat());
        let mut t = self.midi_take.lock();
        if let Some(p) = t.pat.as_mut().filter(|p| p.gen == gen && !p.grow) {
            p.unwrap(pb);
        }
    }

    /// Adds a finished pattern take's notes to its pattern as one undo step (nothing played,
    /// or the pattern gone: nothing).
    fn land_pat_take(&self, c: &mut Core, played: Vec<midi::RecNote>, ccs: &[midi::RecCc], pl: &PatLoopRec, ch: Id) {
        let Some(pat) = c.project.patterns.iter().find(|p| p.id == pl.id) else { return };
        let notes = pat_take_notes(played, pl, ch, &pat.loops_16ths());
        if notes.is_empty() && ccs.is_empty() {
            return;
        }
        let mut pat = pat.clone();
        // input quantize never moves what was played: it is the channel's quantize in the
        // pattern's feel, unless the channel already has one there
        for (ch, q) in rec_feel(c.transport.rec_quantize, &notes) {
            pat.feel.quantize.entry(ch).or_insert(q);
        }
        pat.notes.extend(notes);
        pat_take_ccs(&mut pat, ccs, pl, ch);
        let before = c.project.clone();
        match ops::apply_all(&mut c.project, &[Op::PutPattern { pattern: pat }]) {
            Ok(d) => {
                push_undo(c, before, Some("Record notes".into()));
                c.revision += 1;
                self.sync(c, d);
            }
            Err(e) => log::error!("could not add the recorded notes to the pattern: {e}"),
        }
    }

    /// The pattern take's notes as the pattern will hold them, for the live view (the
    /// telemetry frame carries them): the finished ones not handed out yet (from index
    /// `offset` of the take) and the held ones, each as long as it has been held so far.
    /// `None` while no pattern take runs.
    pub fn pat_rec_frame(&self) -> Option<crate::telemetry::PatRecFrame> {
        let c = self.core.lock();
        self.pat_rec_frame_in(&c)
    }

    pub(crate) fn pat_rec_frame_in(&self, c: &Core) -> Option<crate::telemetry::PatRecFrame> {
        let shared = self.shared();
        let (gen, pb) = (shared.pat_gen(), shared.pat_beat());
        let mut t = self.midi_take.lock();
        let t = &mut *t;
        // where the take is now, its passes counted (a key held across a wrap keeps growing);
        // the playhead of another loop (this one not live yet) says nothing about this take
        let now = {
            let pl = t.pat.as_mut()?;
            if pl.gen == gen {
                pl.unwrap(pb)
            } else {
                pl.peek(-1.0)
            }
        };
        let (pl, (rec, _, ch)) = (t.pat.as_ref()?, t.rec.as_ref()?);
        let loops = &c.project.patterns.iter().find(|p| p.id == pl.id)?.loops_16ths();
        let done = rec.done();
        let offset = t.sent.min(done.len());
        let fresh = pat_take_notes(done[offset..].to_vec(), pl, *ch, loops);
        let held = rec.held().map(|mut n| {
            n.end = now.max(n.start);
            n
        });
        let held = pat_take_notes(held.collect(), pl, *ch, loops);
        t.sent = done.len();
        Some(crate::telemetry::PatRecFrame { pattern: pl.id, serial: t.serial, offset: offset as u32, done: fresh, held })
    }

    /// Starts collecting keyboard notes for a take on armed track `track` from beat `from`.
    pub(crate) fn begin_midi_take(&self, c: &mut Core, track: usize, from: f64) {
        let mut t = self.midi_take.lock();
        t.played = false;
        // notes played during a resample are in its audio: as a pattern too, they would sound twice
        if !c.transport.rec_notes || c.transport.resamples().is_some() {
            return;
        }
        if let Some(ch) = midi_channel(c) {
            t.rec = Some((MidiRecorder::new(from).with_prior(&t.seen.0), track, ch));
        }
    }

    /// Ends the MIDI take at the playhead: the played notes become a pattern and a pattern
    /// clip on the armed track (one undo step). Nothing played = nothing added.
    pub(crate) fn finish_midi_take(&self) {
        let end = self.shared().beat();
        let mut c = self.core.lock();
        if self.finish_pat_take(&mut c) {
            return;
        }
        let Some((rec, track, ch)) = ({
            let mut t = self.midi_take.lock();
            t.played = false;
            t.rec.take()
        }) else {
            return;
        };
        let (notes, ccs) = rec.finish_all(end);
        let Some(laid) = midi::layout_cc(&notes, &ccs, ch, &c.project.sig_map()) else { return };
        // knob moves past the last note keep their bars (deleting notes still shrinks to them)
        let min_len = if laid.cc.is_empty() { laid.bar } else { laid.len.max(laid.bar) };
        let color = c.project.channel(ch).map(|x| x.color.clone()).unwrap_or_else(|| "#ffd3e6".into());
        let n = c.project.patterns.iter().filter(|p| p.name.starts_with("MIDI take")).count() + 1;
        let pid = c.project.alloc_id();
        let cid = c.project.alloc_id();
        let pattern = Pattern {
            id: pid,
            name: format!("MIDI take {n}"),
            color,
            len: laid.len,
            min_len, // derived from the notes: deleting the last ones shrinks the pattern again
            bar: laid.bar,
            swing: 0.0,
            channel_loops: std::collections::BTreeMap::new(),
            channel_rates: std::collections::BTreeMap::new(),
            channel_loop_modes: std::collections::BTreeMap::new(),
            feel: crate::feel::Feel { groove: None, quantize: rec_feel(c.transport.rec_quantize, &laid.notes) },
            notes: laid.notes,
            cc: laid.cc,
        };
        let clip = Clip {
            id: cid,
            track: track as u32,
            start: laid.start,
            len: laid.len,
            offset: 0.0,
            kind: ClipKind::Pat,
            source: pid,
            muted: false,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            pan: 0.0,
            norm: false,
            rev: false,
            tune: None,
            stretch: 1.0,
            resample: false,
            stretch_mode: Default::default(),
            stretch_amount: crate::model::STRETCH_AMOUNT,
            follow_tempo: false,
            pitch: 0.0,
            insert: None,
            root: crate::model::CLIP_ROOT,
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            group: None,
        };
        if let Err(e) = self.apply_locked(c, &[Op::PutPattern { pattern }, Op::PutClips { clips: vec![clip] }], false, None, None) {
            log::error!("could not place the MIDI take: {e}");
        }
    }
}

/// True when the caller read its value before the last project replacement: what it computed
/// belongs to a project that is gone (see [`Core::replaced_at`]).
fn read_before_replacement(c: &Core, since_revision: Option<u64>) -> bool {
    since_revision.is_some_and(|rev| rev < c.replaced_at)
}

/// Input quantize (`grid` in beats, ≤ 0 = off) as the feel of the channels a take played on.
fn rec_feel(grid: f64, notes: &[Note]) -> std::collections::BTreeMap<Id, crate::feel::Quantize> {
    if !(grid.is_finite() && grid > 0.0) {
        return Default::default();
    }
    let (lo, hi) = crate::feel::QUANTIZE_GRID;
    let q = crate::feel::Quantize { grid: ((grid * 4.0) as f32).clamp(lo, hi), amount: 1.0, ends: false };
    notes.iter().map(|n| (n.ch, q)).collect()
}

/// Notes played over a pattern loop (beats counted on from its first pass), as they land in the
/// pattern: as played, folded back into the loop range (a take that extended the pattern keeps
/// them where they were played), and into their channel's loop cell.
fn pat_take_notes(mut played: Vec<midi::RecNote>, pl: &PatLoopRec, ch: Id, loops: &std::collections::BTreeMap<Id, f64>) -> Vec<Note> {
    if pl.grow {
        return clamp_loops(midi::place(&played, ch), loops);
    }
    if pl.span > 0.0 {
        for n in &mut played {
            let at = pl.la + (n.start - pl.la).rem_euclid(pl.span);
            n.end += at - n.start;
            n.start = at;
        }
    }
    clamp_loops(midi::fold_loop(&played, ch, pl.la, pl.span), loops)
}

/// A pattern take's controller moves into the pattern's lanes of `ch` (FL's and Live's
/// automation overdub): each pass over the loop writes where the controller moved, folded back
/// into the loop range, a later pass over an earlier; a take that extended the pattern keeps
/// them where they were played, and the pattern keeps the bars they reach.
fn pat_take_ccs(pat: &mut Pattern, ccs: &[midi::RecCc], pl: &PatLoopRec, ch: Id) {
    if ccs.is_empty() {
        return;
    }
    let passes: Vec<i64> = if pl.grow || pl.span <= 0.0 {
        vec![0]
    } else {
        let mut v: Vec<i64> = ccs.iter().map(|c| ((c.beat - pl.la) / pl.span).floor() as i64).collect();
        v.dedup();
        v
    };
    for pass in passes {
        let at = |b: f64| {
            if pl.grow || pl.span <= 0.0 {
                return (b < crate::model::TOTAL_BEATS).then_some(b.max(0.0));
            }
            let k = ((b - pl.la) / pl.span).floor() as i64;
            (k == pass).then(|| pl.la + (b - pl.la).rem_euclid(pl.span))
        };
        for lane in midi::cc_lanes(ccs, ch, at) {
            match pat.cc.iter_mut().find(|l| l.ch == ch && l.cc == lane.cc) {
                Some(old) => old.points = midi::overdub_cc(&old.points, lane.points),
                None => pat.cc.push(lane),
            }
        }
    }
    if pl.grow {
        let end = pat.cc.iter().filter(|l| l.ch == ch).filter_map(|l| l.points.last()).map(|p| p.t).fold(0.0, f64::max);
        let bar = pat.bar_beats();
        pat.min_len = pat.min_len.max(((end / bar - 1e-6).ceil().max(1.0) * bar).min(crate::model::TOTAL_BEATS));
    }
}

/// A channel whose loop is set folds what was played into its cell, so the take joins the
/// loop it was heard with instead of writing notes past it (which would not play).
/// `loops`: each looped channel's loop in 16ths ([`Pattern::loops_16ths`]).
fn clamp_loops(mut notes: Vec<Note>, loops: &std::collections::BTreeMap<Id, f64>) -> Vec<Note> {
    if !loops.is_empty() {
        for n in notes.iter_mut() {
            if let Some(&l) = loops.get(&n.ch) {
                if l > 0.0 {
                    n.step = (f64::from(n.step).rem_euclid(l) * 1e4).round() as f32 / 1e4;
                }
            }
        }
    }
    notes
}
