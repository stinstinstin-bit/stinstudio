//! Live MIDI input: keys sound through the audio thread and release, the sustain pedal holds
//! them, and a take played while recording lands as a pattern clip on the armed track.

use std::sync::Arc;

use wave_engine::midi::MidiMsg;
use wave_engine::*;

const SR: u32 = 48000;
const BLOCK: usize = 256;

fn engine(p: Project) -> Arc<Engine> {
    // one directory per engine: tests run in parallel and each saves a song
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir =
        std::env::temp_dir().join(format!("wave-midi-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&dir.join("song.wave")).unwrap();
    e
}

/// Renders `frames` of output and returns the peak of the master bus.
fn run(rt: &mut Rt, frames: usize) -> f32 {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut peak = 0f32;
    let mut done = 0;
    while done < frames {
        let n = BLOCK.min(frames - done);
        rt.process(&mut l[..n], &mut r[..n], None);
        peak = l[..n].iter().chain(r[..n].iter()).fold(peak, |a, x| a.max(x.abs()));
        done += n;
    }
    peak
}

/// A channel that sounds for as long as its key is held: the 808 bass sample with its envelope on.
fn held_bass(p: &mut Project) -> Id {
    let id = p.factory_channel("bass-808.flac").unwrap();
    if let ChannelSrc::Sample { sampler, .. } = &mut p.channels.iter_mut().find(|c| c.id == id).unwrap().src {
        sampler.env = true;
    }
    id
}

fn on(key: u8) -> MidiMsg {
    MidiMsg::NoteOn { ch: 0, key, vel: 100 }
}
fn off(key: u8) -> MidiMsg {
    MidiMsg::NoteOff { ch: 0, key }
}

#[test]
fn a_held_key_sounds_until_released() {
    let mut p = Project::routed();
    let bass = held_bass(&mut p);
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(bass), true);
    assert_eq!(run(&mut rt, SR as usize / 10), 0.0);
    e.midi_event(on(33));
    // still sounding a full second later: not a fixed-length audition
    assert!(run(&mut rt, SR as usize) > 0.01);
    assert!(run(&mut rt, SR as usize / 2) > 0.01);
    e.midi_event(off(33));
    run(&mut rt, SR as usize / 10); // release
    assert_eq!(run(&mut rt, SR as usize / 10), 0.0);
}

#[test]
fn sustain_pedal_holds_released_keys() {
    let mut p = Project::routed();
    let bass = held_bass(&mut p);
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(bass), true);
    e.midi_event(MidiMsg::Sustain { ch: 0, down: true });
    e.midi_event(on(33));
    e.midi_event(off(33));
    run(&mut rt, SR as usize / 10);
    assert!(run(&mut rt, SR as usize / 2) > 0.01, "pedal down: the note keeps sounding");
    e.midi_event(MidiMsg::Sustain { ch: 0, down: false });
    run(&mut rt, SR as usize / 10);
    assert_eq!(run(&mut rt, SR as usize / 10), 0.0);
}

#[test]
fn panic_and_disconnect_silence_everything() {
    let mut p = Project::routed();
    let bass = held_bass(&mut p);
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(bass), true);
    e.midi_event(on(33));
    run(&mut rt, SR as usize / 10);
    e.midi_configure(Some(bass), false); // device gone
    run(&mut rt, SR as usize / 10);
    assert_eq!(run(&mut rt, SR as usize / 10), 0.0);
    // events while no device is connected are ignored
    e.midi_event(on(33));
    assert_eq!(run(&mut rt, SR as usize / 10), 0.0);
}

#[test]
fn a_recorded_take_becomes_a_pattern_clip_on_the_armed_track() {
    let mut p = Project::routed();
    p.tracks[2].arm = true;
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(4.0);
    run(&mut rt, beat(0.5)); // playhead at 4.5
    e.midi_event(on(48));
    run(&mut rt, beat(0.5)); // 5.0
    e.midi_event(off(48));
    run(&mut rt, beat(1.0)); // 6.0
    e.midi_event(on(52)); // still held at stop
    run(&mut rt, beat(0.5)); // 6.5
    let _ = e.stop();
    let p = e.project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Pat).expect("a pattern clip");
    assert_eq!(clip.track, 2);
    assert_eq!(clip.start, 4.0);
    assert_eq!(clip.len, 4.0);
    let pat = p.patterns.iter().find(|x| x.id == clip.source).unwrap();
    assert_eq!(pat.len, 4.0);
    assert_eq!(pat.notes.len(), 2);
    let a = &pat.notes[0];
    assert_eq!(a.p, Some(48));
    assert!((a.step - 2.0).abs() < 0.2, "starts at step {}", a.step); // 0.5 beat in = step 2
    assert!((a.len - 2.0).abs() < 0.2, "{} steps long", a.len);
    let b = &pat.notes[1];
    assert_eq!(b.p, Some(52));
    assert!((b.step - 8.0).abs() < 0.2, "starts at step {}", b.step);
    assert!(b.len > 1.0, "the held note ends at the stop");
    // the take is one undo step
    assert!(e.undo());
    assert!(e.project().clips.iter().all(|c| c.kind != ClipKind::Pat));
}

#[test]
fn nothing_played_adds_nothing() {
    let mut p = Project::routed();
    p.tracks[0].arm = true;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    run(&mut rt, SR as usize / 2);
    let _ = e.stop();
    assert!(e.project().clips.is_empty());
}

#[test]
fn not_armed_or_not_recording_plays_but_does_not_record() {
    let mut p = Project::routed();
    p.tracks[0].arm = true;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(None, true);
    e.play(0.0); // rec off
    run(&mut rt, 1000);
    e.midi_event(on(45));
    assert!(run(&mut rt, 4000) > 0.0);
    let _ = e.stop();
    assert!(e.project().clips.is_empty());
}

#[test]
fn keys_follow_project_edits_and_stream_restarts_without_the_core_lock() {
    let mut p = Project::routed();
    p.tracks[2].arm = true;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(None, true);
    // the project is edited from another thread all the time; keys must keep working
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (e2, s2) = (e.clone(), stop.clone());
    let editor = std::thread::spawn(move || {
        let mut k = 0u32;
        while !s2.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = e2.apply(&[Op::SetBpm { bpm: 100.0 + (k % 20) as f64 }], false, None);
            k += 1;
        }
    });
    let mut worst = std::time::Duration::ZERO;
    for k in 0..200u8 {
        let t = std::time::Instant::now();
        e.midi_event(on(40 + k % 12));
        e.midi_event(off(40 + k % 12));
        worst = worst.max(t.elapsed());
        run(&mut rt, BLOCK);
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    editor.join().unwrap();
    assert!(worst < std::time::Duration::from_millis(50), "keyboard events waited {worst:?}");
    // a new stream (device change) gets the keyboard too
    let mut rt2 = e.create_rt(SR as f32, BLOCK);
    e.midi_event(on(45));
    assert!(run(&mut rt2, SR as usize / 10) > 0.01);
    e.midi_event(off(45));
}

#[test]
fn live_keys_play_where_the_song_plays_the_channel_not_through_the_armed_track() {
    // the armed track is a vocal track: its chain (compressor, pitch correction) pumped and
    // mangled chords played on the keyboard that sounded right in the piano roll
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let id = held_bass(&mut p);
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![Note::new(id, 0.0, 4.0, Some(45))],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 2,
        track: 0,
        start: 0.0,
        len: 4.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 1,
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
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: 60,
        group: None,
    }];
    p.tracks[5].arm = true;
    let vocal = p.tracks[5].insert;
    p.inserts.iter_mut().find(|m| m.id == vocal).unwrap().muted = true;
    let heard = |p: Project, key: u8| {
        let e = engine(p);
        let mut rt = e.create_rt(SR as f32, BLOCK);
        e.typing_note(id, key, 0.8, true);
        run(&mut rt, SR as usize / 4)
    };
    assert!(heard(p.clone(), 45) > 0.01, "the channel's track (the piano roll's path) is silent");
    // a channel the song does not play yet still sounds through the armed track
    let mut q = p;
    q.patterns[0].notes.clear();
    assert_eq!(heard(q, 45), 0.0);
}

/// `Project::routed()` with one 4-beat pattern holding a kick on beat 0.
fn with_pattern() -> (Project, Id) {
    let mut p = Project::routed();
    let ch = p.channels[0].id;
    p.patterns = vec![Pattern {
        id: 7000,
        name: "Beat".into(),
        color: "#e0a3da".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![Note::trigger(ch, 0.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    (p, 7000)
}

#[test]
fn pat_mode_recording_extends_the_pattern_instead_of_wrapping() {
    // FL's pattern recording: without a loop range the pattern plays on past its end while
    // the take runs, so what is played in bar 2 lands in bar 2 (it used to wrap and overdub
    // bar 1); when recording stops the pattern is whole bars over what was played
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(1.0));
    e.midi_event(on(48)); // beat 1
    run(&mut rt, beat(0.5));
    e.midi_event(off(48));
    run(&mut rt, beat(4.0)); // beat 5.5: past the 4-beat pattern's end
    assert!(e.shared().pat_beat() > 5.0, "the loop did not wrap: {}", e.shared().pat_beat());
    e.midi_event(on(50));
    run(&mut rt, beat(0.25));
    e.midi_event(off(50));
    run(&mut rt, beat(4.0)); // into the third bar, playing nothing
    assert!(e.shared().pat_beat() > 9.0, "still extending: {}", e.shared().pat_beat());
    e.pattern_play(None, 0.0, None).unwrap();
    let p = e.project();
    assert!(p.clips.is_empty(), "PAT mode records into the pattern, not the playlist");
    let pat = p.patterns.iter().find(|x| x.id == pid).unwrap();
    assert_eq!(pat.notes.len(), 3, "the kick stays and the two notes join it");
    let at = |key: u8| pat.notes.iter().find(|n| n.p == Some(key)).map(|n| (n.step, n.len)).expect("a recorded note");
    let (s48, l48) = at(48);
    assert!((s48 - 4.0).abs() < 0.2 && (l48 - 2.0).abs() < 0.2, "48 at step {s48}, {l48} long");
    let (s50, _) = at(50);
    assert!((s50 - 22.0).abs() < 0.2, "the note of bar 2 stays in bar 2, at step {s50}");
    assert_eq!(pat.len, 8.0, "two whole bars over the notes (the silent third bar is not kept)");
    // one undo step takes the recording back: the kick and the one-bar length return
    assert!(e.undo());
    let back = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    assert_eq!(back.notes.len(), 1);
    assert_eq!(back.len, 4.0);
}

#[test]
fn pat_mode_recording_with_a_loop_range_overdubs_the_range() {
    // a loop range set on the Piano roll's ruler: the recording cycles over it (one pass after
    // another, overdubbing), as FL loops a time selection
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, Some((0.0, 4.0))).unwrap();
    run(&mut rt, beat(1.0));
    e.midi_event(on(48)); // beat 1 of the first pass
    run(&mut rt, beat(0.5));
    e.midi_event(off(48));
    run(&mut rt, beat(4.0)); // beat 1.5 of the second pass
    e.midi_event(on(50));
    run(&mut rt, beat(0.25));
    e.midi_event(off(50));
    run(&mut rt, beat(0.25));
    e.pattern_play(None, 0.0, None).unwrap();
    let pat = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    assert_eq!(pat.notes.len(), 3);
    let s50 = pat.notes.iter().find(|n| n.p == Some(50)).unwrap().step;
    assert!((s50 - 6.0).abs() < 0.2, "the second pass's note folds into the range, at step {s50}");
    assert_eq!(pat.len, 4.0);
    assert!(e.undo());
    assert_eq!(e.project().patterns[0].notes.len(), 1);
}

#[test]
fn pat_mode_recording_counts_in_one_bar_first() {
    // the toolbar's count-in (1 BAR) works for pattern recording as for the song: one bar of
    // clicks with the pattern silent and parked at its start, keys played then are dropped
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(true), Some(true), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    let click = run(&mut rt, beat(0.5));
    assert!(click > 0.0, "the count-in clicks");
    let shared = e.shared();
    assert!((shared.pat_count() - 3.5).abs() < 0.05, "3.5 beats of count-in left, got {}", shared.pat_count());
    assert_eq!(shared.pat_beat(), 0.0, "the pattern waits at its start");
    e.midi_event(on(40)); // during the count-in: not recorded
    run(&mut rt, beat(0.5));
    e.midi_event(off(40));
    run(&mut rt, beat(3.0) + BLOCK); // the count-in is over
    assert_eq!(shared.pat_count(), 0.0);
    assert!(shared.pat_beat() < 0.1, "the pattern starts from its start after the count-in, at {}", shared.pat_beat());
    run(&mut rt, beat(1.0));
    e.midi_event(on(48)); // pattern beat ~1
    run(&mut rt, beat(0.5));
    e.midi_event(off(48));
    e.pattern_play(None, 0.0, None).unwrap();
    let pat = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    assert!(pat.notes.iter().all(|n| n.p != Some(40)), "a key played during the count-in is not recorded");
    let s48 = pat.notes.iter().find(|n| n.p == Some(48)).expect("the take after the count-in").step;
    assert!((s48 - 4.0).abs() < 0.3, "counted from the end of the count-in, at step {s48}");
}

#[test]
fn stopping_during_the_count_in_records_nothing_and_a_ruler_jump_does_not_count_again() {
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(true), Some(true), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(1.0));
    e.midi_event(on(40));
    e.pattern_play(None, 0.0, None).unwrap();
    run(&mut rt, BLOCK);
    assert_eq!(e.shared().pat_count(), 0.0, "stopped: no count-in left");
    assert_eq!(e.project().patterns[0].notes.len(), 1, "nothing recorded");
    assert!(!e.undo(), "and no undo step");
    // a click on the ruler while the recording loop plays jumps without counting in again
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(4.0) + BLOCK);
    assert_eq!(e.shared().pat_count(), 0.0);
    e.pattern_play(Some(pid), 2.0, None).unwrap();
    run(&mut rt, BLOCK);
    assert_eq!(e.shared().pat_count(), 0.0, "a jump carries on at once");
    assert!(e.shared().pat_beat() >= 2.0);
    e.pattern_play(None, 0.0, None).unwrap();
}

#[test]
fn the_live_view_gets_finished_notes_once_and_held_ones_growing() {
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    assert!(e.pat_rec_frame().is_none(), "no take, nothing to show");
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(1.0));
    e.midi_event(on(48));
    run(&mut rt, beat(1.0));
    let f = e.pat_rec_frame().expect("a take runs");
    assert_eq!(f.pattern, pid);
    assert!(f.done.is_empty());
    assert_eq!(f.held.len(), 1, "the held key shows before it is let go");
    assert!((f.held[0].step - 4.0).abs() < 0.2 && (f.held[0].len - 4.0).abs() < 0.3, "grows with the playhead: {:?}", f.held[0]);
    e.midi_event(off(48));
    run(&mut rt, beat(4.0)); // past the pattern's first bar
    e.midi_event(on(50));
    run(&mut rt, beat(0.5));
    e.midi_event(off(50));
    let f2 = e.pat_rec_frame().unwrap();
    assert_eq!((f2.serial, f2.offset, f2.done.len()), (f.serial, 0, 2), "both finished notes, from the take's start");
    assert!((f2.done[1].step - 24.0).abs() < 0.3, "where it lands in the extended pattern: {}", f2.done[1].step);
    let f3 = e.pat_rec_frame().unwrap();
    assert_eq!((f3.offset, f3.done.len()), (2, 0), "sent once");
    // nothing is in the project until the take ends
    assert_eq!(e.project().patterns[0].notes.len(), 1);
    e.pattern_play(None, 0.0, None).unwrap();
    assert!(e.pat_rec_frame().is_none());
    assert_eq!(e.project().patterns[0].notes.len(), 3);
}

#[test]
fn a_typed_key_before_the_new_loop_is_live_is_not_recorded() {
    // switching from one looping pattern to another with Record armed: until the audio thread
    // runs the new loop (and its count-in), the shared position is the old loop's — a key
    // typed in that gap must not land in the new take
    let (mut p, pid) = with_pattern();
    let mut other = p.patterns[0].clone();
    other.id = 7001;
    other.name = "Other".into();
    p.patterns.push(other);
    let ch = p.channels[1].id;
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.set_transport(None, Some(true), Some(false), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(2.0));
    e.set_transport(None, None, Some(true), None);
    e.pattern_play(None, 0.0, None).unwrap();
    e.pattern_play(Some(7001), 0.0, None).unwrap();
    // no block has run: the audio thread still answers for the first loop
    e.typing_note(ch, 64, 0.8, true);
    run(&mut rt, beat(0.5));
    e.typing_note(ch, 64, 0.0, false);
    e.pattern_play(None, 0.0, None).unwrap();
    let p = e.project();
    for id in [pid, 7001] {
        let pat = p.patterns.iter().find(|x| x.id == id).unwrap();
        assert!(pat.notes.iter().all(|n| n.p != Some(64)), "the early key landed in pattern {id}");
    }
}

#[test]
fn a_key_held_across_the_loop_wrap_keeps_its_length() {
    // a loop range: the playhead wraps while the key stays down and nothing else is played;
    // the live view and the landed note must count that pass
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, Some((0.0, 4.0))).unwrap();
    run(&mut rt, beat(1.0));
    e.midi_event(on(48));
    // the telemetry tick reads the take about every half beat here
    let mut held = 0.0;
    for _ in 0..7 {
        run(&mut rt, beat(0.5));
        held = e.pat_rec_frame().unwrap().held[0].len;
    }
    assert!((held - 14.0).abs() < 0.5, "held 3.5 beats across the wrap, shows {held} steps");
    run(&mut rt, beat(0.5));
    e.midi_event(off(48));
    e.pattern_play(None, 0.0, None).unwrap();
    let pat = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    let n = pat.notes.iter().find(|n| n.p == Some(48)).unwrap();
    assert!((n.step - 4.0).abs() < 0.3 && (n.len - 16.0).abs() < 0.3, "held for the whole loop: {n:?}");
}

#[test]
fn an_extending_take_stops_at_the_end_of_the_song() {
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), TOTAL_BEATS - 0.5, None).unwrap();
    run(&mut rt, beat(1.0));
    assert_eq!(e.shared().pat_beat(), TOTAL_BEATS, "held at the song's end, not wrapped to its start");
    e.midi_event(on(48));
    run(&mut rt, beat(0.25));
    e.midi_event(off(48));
    e.pattern_play(None, 0.0, None).unwrap();
    assert!(e.project().patterns[0].notes.iter().all(|n| n.p != Some(48)), "nothing lands past the song");
}

#[test]
fn a_new_telemetry_subscriber_gets_the_whole_take_again() {
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(1.0));
    e.midi_event(on(48));
    run(&mut rt, beat(0.5));
    e.midi_event(off(48));
    assert_eq!(e.pat_rec_frame().unwrap().done.len(), 1);
    assert!(e.pat_rec_frame().unwrap().done.is_empty(), "sent once");
    // the UI reloaded: its new channel has seen nothing of this take
    e.set_frame_sink(None);
    let f = e.pat_rec_frame().unwrap();
    assert_eq!((f.offset, f.done.len()), (0, 1));
    e.pattern_play(None, 0.0, None).unwrap();
}

#[test]
fn record_turned_off_while_the_pattern_extends_lands_the_take_and_loops_again() {
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(false), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(1.0));
    // punch in: Record on while the loop plays (no count-in), the pattern extends from here
    e.set_transport(None, None, Some(true), None);
    run(&mut rt, beat(4.0)); // pattern beat 5
    e.midi_event(on(52));
    run(&mut rt, beat(0.5));
    e.midi_event(off(52));
    assert!(e.shared().pat_beat() > 5.0, "extending, not wrapping");
    e.set_transport(None, None, Some(false), None);
    // the playhead past the old end carries on into the landed, longer pattern
    run(&mut rt, BLOCK);
    assert!(e.shared().pat_beat() > 5.0, "not snapped back to bar 1: {}", e.shared().pat_beat());
    let pat = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    assert_eq!(pat.len, 8.0);
    assert!((pat.notes.iter().find(|n| n.p == Some(52)).unwrap().step - 20.0).abs() < 0.3);
    // the loop plays on and wraps at the new end
    run(&mut rt, beat(4.0));
    assert!(e.shared().pat_beat() < 8.0, "loops the 8 beats again: {}", e.shared().pat_beat());
}

#[test]
fn pat_mode_records_nothing_with_notes_unticked_and_starts_when_record_is_turned_on() {
    let (p, pid) = with_pattern();
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(None, true);
    // Notes unticked: the keys play, nothing is recorded
    e.set_rec_filter(None, Some(false), None, None);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, 4000);
    e.midi_event(on(48));
    run(&mut rt, 4000);
    e.midi_event(off(48));
    e.pattern_play(None, 0.0, None).unwrap();
    assert_eq!(e.project().patterns[0].notes.len(), 1);
    // Notes ticked, Record off while the loop plays; turning Record on records from there
    e.set_rec_filter(None, Some(true), None, None);
    e.set_transport(None, None, Some(false), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, 4000);
    e.set_transport(None, None, Some(true), None);
    e.midi_event(on(55));
    run(&mut rt, 4000);
    e.midi_event(off(55));
    // turning Record off lands the notes (the loop goes on)
    e.set_transport(None, None, Some(false), None);
    assert_eq!(e.project().patterns[0].notes.len(), 2);
    assert!(e.state().transport.rec_notes);
}

#[test]
fn the_computer_keyboard_records_without_a_midi_device_and_input_quantize_snaps_starts() {
    // no MIDI device: the computer keyboard (typing_note) records into the looping pattern,
    // on the channel it plays, with starts quantized to steps
    let (mut p, pid) = with_pattern();
    let other = p.channels[1].id;
    p.tracks[0].arm = false;
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    let t = e.set_rec_quantize(0.25);
    assert_eq!(t.rec_quantize, 0.25);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, beat(1.07)); // a little late for beat 1
    e.typing_note(other, 60, 0.8, true);
    run(&mut rt, beat(0.5));
    e.typing_note(other, 60, 0.0, false);
    run(&mut rt, beat(0.2));
    e.pattern_play(None, 0.0, None).unwrap();
    let pat = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    let n = pat.notes.iter().find(|n| n.p == Some(60)).expect("the typed note was recorded");
    assert_eq!(n.ch, other, "recorded on the channel the keyboard played");
    // it lands as played, and the channel gets the input quantize as its own, in one undo step
    assert!((n.step - 4.28).abs() < 0.1 && n.step != 4.0, "played a little after step 4, got {}", n.step);
    let q = wave_engine::feel::Quantize { grid: 1.0, amount: 1.0, ends: false };
    assert_eq!(pat.feel.quantize, [(other, q)].into());
    let before = pat.notes.len();
    assert!(e.undo());
    let back = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    assert!(back.feel.is_empty() && back.notes.len() == before - 1);
    assert!((n.len - 2.0).abs() < 0.2, "length kept, got {}", n.len);
}

#[test]
fn the_computer_keyboard_records_a_midi_take_in_the_song() {
    let mut p = Project::routed();
    for t in p.tracks.iter_mut() {
        t.arm = false;
    }
    let ch = p.channels[0].id;
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.set_rec_filter(Some(false), None, None, None); // notes only: no audio take
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    run(&mut rt, beat(2.0));
    e.typing_note(ch, 64, 1.0, true);
    run(&mut rt, beat(1.0));
    e.typing_note(ch, 64, 0.0, false);
    run(&mut rt, beat(0.5));
    let _ = e.stop();
    let p = e.project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Pat).expect("a MIDI take clip");
    let pat = p.patterns.iter().find(|x| x.id == clip.source).unwrap();
    assert_eq!(pat.notes.len(), 1);
    assert_eq!(pat.notes[0].p, Some(64));
}

#[test]
fn starting_the_song_ends_a_pat_mode_take_and_lands_its_notes() {
    let (p, pid) = with_pattern();
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(None, true);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, 4000);
    e.midi_event(on(48));
    run(&mut rt, 4000);
    e.midi_event(off(48));
    // the song starts straight from the looping pattern (no stop first)
    e.play(0.0);
    assert!(e.state().transport.playing, "the song starts instead of being refused");
    assert_eq!(e.project().patterns[0].notes.len(), 2, "the loop's notes joined the pattern");
    let _ = e.stop();
}

#[test]
fn a_pattern_loop_cannot_start_during_a_notes_only_song_recording() {
    let (p, pid) = with_pattern();
    let e = engine(p);
    let _rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(None, true);
    e.set_rec_filter(Some(false), Some(true), None, None);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    assert!(e.pattern_play(Some(pid), 0.0, None).is_err(), "the song take keeps running");
    let _ = e.stop();
}

#[test]
fn pat_mode_quantize_snaps_to_the_pattern_grid_on_later_passes() {
    // a 1.125-beat loop is not a whole number of quarter beats: a note at beat 0.5 of the
    // second pass must still land on step 2, not on the grid of the unwrapped beat
    let (p, pid) = with_pattern();
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.midi_configure(None, true);
    e.set_rec_quantize(0.25);
    e.set_transport(None, Some(false), Some(true), None);
    e.pattern_play(Some(pid), 0.0, Some((0.0, 1.125))).unwrap();
    run(&mut rt, beat(1.125 + 0.52));
    e.midi_event(on(48));
    run(&mut rt, beat(0.2));
    e.midi_event(off(48));
    e.pattern_play(None, 0.0, None).unwrap();
    let pat = e.project().patterns.into_iter().find(|x| x.id == pid).unwrap();
    let n = pat.notes.iter().find(|n| n.p == Some(48)).expect("the recorded note");
    assert!((n.step - 2.08).abs() < 0.1 && n.step != 2.0, "lands as played, at step {}", n.step);
    let at = wave_engine::feel::Placed { step: f64::from(n.step), len: 1.0, vel: 1.0 };
    let to = wave_engine::feel::Placer::new(&e.project(), &pat).place(n.ch, 48, 0.0, at);
    assert_eq!(to.step, 2.0, "and plays on the pattern's grid");
}

#[test]
fn a_midi_take_under_seven_eight_keeps_the_bar_it_was_played_in() {
    // 7/8 from beat 0 (bars at 0, 3.5, 7 …): a note played at beat 4.5 is in bar 1, so the
    // take starts at 3.5 and its pattern counts 3.5-beat bars, not 4/4's
    let mut p = Project::routed();
    for t in p.tracks.iter_mut() {
        t.arm = false;
    }
    p.sig_points = vec![SigPoint { beat: 0.0, num: 7, den: 8 }];
    let ch = p.channels[0].id;
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.set_rec_filter(Some(false), None, None, None);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    run(&mut rt, beat(4.5));
    e.typing_note(ch, 64, 1.0, true);
    run(&mut rt, beat(3.5)); // held to beat 8: past the 7.0 bar line
    e.typing_note(ch, 64, 0.0, false);
    run(&mut rt, beat(0.5));
    let _ = e.stop();
    let p = e.project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Pat).expect("a MIDI take clip");
    let pat = p.patterns.iter().find(|x| x.id == clip.source).unwrap();
    assert!((clip.start - 3.5).abs() < 1e-9, "the take starts on the 7/8 bar line, got {}", clip.start);
    assert_eq!(pat.bar, 3.5, "the pattern keeps the 7/8 bar");
    assert!((pat.len - 7.0).abs() < 1e-9, "two whole 7/8 bars, got {}", pat.len);
    assert!((clip.len - pat.len).abs() < 1e-9);
}

#[test]
fn a_midi_take_shrinks_when_its_last_notes_are_deleted() {
    let mut p = Project::routed();
    for t in p.tracks.iter_mut() {
        t.arm = false;
    }
    p.tracks[0].arm = true;
    let ch = p.channels[0].id;
    let bpm = p.bpm;
    let e = engine(p);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let beat = |b: f64| (b * 60.0 / bpm * SR as f64) as usize;
    e.set_rec_filter(Some(false), None, None, None);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    e.typing_note(ch, 60, 1.0, true);
    run(&mut rt, beat(1.0));
    e.typing_note(ch, 60, 0.0, false);
    run(&mut rt, beat(6.0));
    e.typing_note(ch, 64, 1.0, true); // beat 7: bar 2
    run(&mut rt, beat(1.0));
    e.typing_note(ch, 64, 0.0, false);
    let _ = e.stop();
    let mut pat = e.project().patterns.into_iter().find(|x| x.name.starts_with("MIDI take")).unwrap();
    assert_eq!(pat.len, 8.0);
    pat.notes.retain(|n| n.p != Some(64)); // the user deletes the late note
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    let pat = e.project().patterns.into_iter().find(|x| x.id == pat.id).unwrap();
    assert_eq!(pat.len, 4.0, "the pattern follows its notes again");
}
