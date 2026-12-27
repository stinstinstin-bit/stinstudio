//! Recording against a beat: takes line up with what the performer heard (device round
//! trip + plugin delay compensation), loop passes keep their boundaries, punch-in on the fly.

use std::path::Path;
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::sources::Audio;
use wave_engine::*;

const SR: u32 = 48000;
const BLOCK: usize = 256;

/// No effects anywhere, track 0 armed, no count-in, recording on.
fn armed() -> Project {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    for t in p.tracks.iter_mut() {
        t.arm = false;
    }
    p.tracks[0].arm = true;
    p
}

/// An engine whose project is saved in its own folder, so takes land there.
fn engine(p: Project, tag: &str) -> Arc<Engine> {
    let dir = std::env::temp_dir().join(format!("wave-rec-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&dir.join("song.wave")).unwrap();
    e
}

fn frames(beats: f64, bpm: f64) -> usize {
    (beats * 60.0 / bpm * SR as f64).round() as usize
}

/// Feeds `total` frames of input, `input(f)` for absolute input frame `f` (from `*at`).
fn feed(rt: &mut Rt, at: &mut usize, total: usize, input: &dyn Fn(usize) -> f32) {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let end = *at + total;
    while *at < end {
        let n = BLOCK.min(end - *at);
        let inp: Vec<f32> = (0..n).map(|i| input(*at + i)).collect();
        rt.process(&mut l[..n], &mut r[..n], Some((&inp, &inp)));
        *at += n;
    }
}

fn take_audio(p: &Project, source: Id) -> Vec<f32> {
    let s = p.sources.iter().find(|s| s.id == source).expect("take source");
    let a = Audio::load(Path::new(&s.path)).expect("take file");
    a.content().chunks(2).map(|f| f[0]).collect()
}

/// What a take plays: its file from `offset` for `len` beats (a loop pass's file also holds
/// the handles around it).
fn played_audio(p: &Project, t: &Take, bpm: f64) -> Vec<f32> {
    let a = take_audio(p, t.source);
    let from = frames(t.offset, bpm).min(a.len());
    a[from..(from + frames(t.len, bpm)).min(a.len())].to_vec()
}

#[test]
fn a_take_lines_up_with_the_beat_the_singer_heard() {
    // a pitch corrector on another track delays all playback (PDC); the device adds its own
    // round trip. A sound made exactly on beat 5 must land on beat 5 of the take.
    let mut p = armed();
    let other = p.tracks[1].insert;
    p.inserts.iter_mut().find(|m| m.id == other).unwrap().fx.push(new_fx(7000, FxKind::Tune, p.bpm));
    let bpm = p.bpm;
    let pdc = wave_engine::vocal::tune_latency(SR as f32);
    assert_eq!(wave_engine::engine::playback_latency(&p, SR as f32), pdc);
    let e = engine(p, "align");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let io = 1100usize;
    e.shared().set_io_latency(io as u32);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(4.0);
    // the singer hears beat 5 `pdc + output` frames after the engine plays it, and the
    // mic sound reaches the engine `input` frames later: `io + pdc` after beat 5 in all
    let hit = frames(1.0, bpm) + io + pdc;
    let mut at = 0;
    feed(&mut rt, &mut at, frames(3.0, bpm), &|f| if f == hit { 0.9 } else { 0.0 });
    let _ = e.stop();
    let p = e.project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Audio).expect("a take");
    assert!((clip.start - 4.0).abs() < 1e-9, "take starts at {}", clip.start);
    let audio = take_audio(&p, clip.source);
    let onset = audio.iter().position(|x| x.abs() > 0.5).expect("the hit was recorded");
    assert_eq!(onset, frames(1.0, bpm), "hit lands {} frames off beat 5", onset as i64 - frames(1.0, bpm) as i64);
}

#[test]
fn loop_passes_keep_their_boundaries_with_latency() {
    let mut p = armed();
    p.loop_range = Some(LoopRange { a: 8.0, b: 12.0 });
    let bpm = p.bpm;
    let e = engine(p, "loop");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let io = 777usize;
    e.shared().set_io_latency(io as u32);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(8.0);
    let pass = frames(4.0, bpm);
    // what the singer does during heard pass k reaches the engine `io` frames late
    let level = move |f: usize| if f < io { 0.0 } else { 0.1 * (((f - io) / pass) + 1) as f32 };
    let mut at = 0;
    feed(&mut rt, &mut at, pass * 3 + 2000, &level);
    let _ = e.stop();
    let p = e.project();
    let comp = &p.comps[0];
    assert_eq!(comp.takes.len(), 3, "the short tail is not a take");
    for (k, t) in comp.takes.iter().enumerate() {
        assert!((t.len - 4.0).abs() < 0.01, "take {k} is {} beats", t.len);
        let a = played_audio(&p, t, bpm);
        let want = 0.1 * (k + 1) as f32;
        // (the audio thread wraps on the frame at or just after the loop end, so passes
        // drift by ≤ 1 frame each against this ideal input: allow a few at the edges; a
        // misplaced boundary would be off by the whole latency, 777 frames)
        let bad = (4..a.len() - 4).find(|&i| (a[i] - want).abs() > 1e-4);
        assert_eq!(bad.map(|i| (i, a[i], a.len())), None, "take {k} plays audio of another pass (want {want})");
    }
    // ... and nothing recorded is thrown away at the wraps: each file keeps a second of the
    // performance on both sides (the last one: the short tail after its wrap, until Stop)
    let handle = SR as usize;
    for (k, t) in comp.takes.iter().enumerate() {
        let file = take_audio(&p, t.source);
        let lead = frames(t.offset, bpm);
        assert_eq!(lead, if k == 0 { 0 } else { handle }, "take {k} lead-in");
        if k > 0 {
            assert!((file[lead - 100] - 0.1 * k as f32).abs() < 1e-4, "take {k} starts with the end of the pass before");
        }
        let after = lead + frames(t.len, bpm) + 100;
        assert!((file[after] - 0.1 * (k + 2) as f32).abs() < 1e-4, "take {k} goes on into what came next");
    }
    assert_eq!(take_audio(&p, comp.takes[2].source).len(), handle + pass + 2000 - io, "the last pass keeps its tail");
}

#[test]
fn arming_while_playing_punches_in_at_the_playhead() {
    let p = armed();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(2.0);
    let mut at = 0;
    feed(&mut rt, &mut at, BLOCK * 300, &|_| 0.3);
    let punch = e.shared().beat();
    e.set_transport(None, None, Some(true), None);
    feed(&mut rt, &mut at, SR as usize, &|_| 0.3);
    // punch out keeps the transport running and lands the take
    e.set_transport(None, None, Some(false), None);
    assert!(e.state().transport.playing);
    let p = e.project();
    let clips: Vec<_> = p.clips.iter().filter(|c| c.kind == ClipKind::Audio).collect();
    assert_eq!(clips.len(), 1, "punch-in recorded nothing");
    assert!((clips[0].start - punch).abs() < 1e-9, "take starts at {} instead of {punch}", clips[0].start);
    let secs = clips[0].len * 60.0 / p.bpm;
    assert!((secs - 1.0).abs() < 0.02, "take is {secs} s");
    let _ = e.stop();
}

/// `armed()` with nothing armed and a 4-beat pattern clip on each track in `busy`, from `at`.
fn unarmed(busy: &[u32], at: f64) -> Project {
    let mut p = armed();
    p.tracks[0].arm = false;
    p.patterns = vec![Pattern {
        id: 9000,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    for (k, &t) in busy.iter().enumerate() {
        p.clips.push(Clip {
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            id: 9001 + k as Id,
            track: t,
            start: at,
            len: 4.0,
            offset: 0.0,
            kind: ClipKind::Pat,
            source: 9000,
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
        });
    }
    p
}

/// Records one second of input from beat 0 and stops.
fn record_second(e: &Engine) {
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let mut at = 0;
    feed(&mut rt, &mut at, SR as usize, &|_| 0.3);
    let _ = e.stop();
}

fn take_track(p: &Project) -> Option<u32> {
    p.clips.iter().find(|c| c.kind == ClipKind::Audio).map(|c| c.track)
}

#[test]
fn with_nothing_armed_a_take_goes_to_the_first_free_track() {
    // track 0 holds a clip where the take is: the take goes to track 1
    let e = engine(unarmed(&[0], 0.0), "free");
    record_second(&e);
    assert_eq!(take_track(&e.project()), Some(1));
}

#[test]
fn a_take_stays_on_the_track_it_was_recorded_on() {
    // track 0 is busy from beat 32 on: no room "for good" from beat 0, so the take records on
    // track 1, and lands there (where it was drawn while recording), though it would have fit
    let e = engine(unarmed(&[0], 32.0), "later");
    record_second(&e);
    assert_eq!(take_track(&e.project()), Some(1));
}

#[test]
fn with_every_track_busy_a_take_gets_a_new_track_and_undo_removes_both() {
    let n = armed().tracks.len() as u32;
    let all: Vec<u32> = (0..n).collect();
    let e = engine(unarmed(&all, 0.0), "full");
    record_second(&e);
    let p = e.project();
    assert_eq!(p.tracks.len() as u32, n + 1, "no track was added");
    assert_eq!(take_track(&p), Some(n));
    assert!(e.undo());
    let p = e.project();
    assert_eq!(p.tracks.len() as u32, n, "undoing the take leaves its empty track behind");
    assert_eq!(take_track(&p), None);
}

#[test]
fn a_track_added_for_a_take_that_recorded_nothing_goes_away() {
    let n = armed().tracks.len() as u32;
    let all: Vec<u32> = (0..n).collect();
    let e = engine(unarmed(&all, 0.0), "none");
    let _rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    assert_eq!(e.project().tracks.len() as u32, n + 1, "the track to record on exists while recording");
    let _ = e.stop();
    assert_eq!(e.project().tracks.len() as u32, n);
}

#[test]
fn arming_while_playing_with_nothing_armed_punches_in_on_a_free_track() {
    let e = engine(unarmed(&[0], 0.0), "punch");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    let mut at = 0;
    feed(&mut rt, &mut at, BLOCK * 20, &|_| 0.3);
    e.set_transport(None, None, Some(true), None);
    feed(&mut rt, &mut at, SR as usize, &|_| 0.3);
    let _ = e.stop();
    assert_eq!(take_track(&e.project()), Some(1));
}

/// Like `feed`, but the device layer reports `io` as the measured round trip of every
/// callback (as `wave-audio-io` does once real input flows), before the block is processed.
fn feed_measured(e: &Engine, rt: &mut Rt, at: &mut usize, total: usize, io: u32, input: &dyn Fn(usize) -> f32) {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let end = *at + total;
    while *at < end {
        let n = BLOCK.min(end - *at);
        let inp: Vec<f32> = (0..n).map(|i| input(*at + i)).collect();
        e.shared().add_take_latency(io);
        rt.process(&mut l[..n], &mut r[..n], Some((&inp, &inp)));
        *at += n;
    }
}

fn first_take_onset(e: &Engine) -> (f64, usize) {
    let p = e.project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Audio).expect("a take");
    let audio = take_audio(&p, clip.source);
    (clip.start, audio.iter().position(|x| x.abs() > 0.5).expect("the hit was recorded"))
}

const MS1: i64 = SR as i64 / 1000;

/// The estimate at the start of a take is stale (`at_start`: the input was just opened, so
/// nothing was measured yet) while the device measures `io` during the take: the take lines
/// up with what was measured during it, with and without count-in.
fn record_with_stale_start(tag: &str, at_start: u32, count_in: bool) {
    let p = armed();
    let bpm = p.bpm;
    let e = engine(p, tag);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let io = 1700u32;
    e.shared().set_io_latency(at_start);
    e.set_transport(None, Some(count_in), Some(true), None);
    e.play(4.0);
    let lead = if count_in { frames(4.0, bpm) } else { 0 };
    // a hit sung exactly when beat 5 is heard reaches the engine `io` frames later
    let hit = lead + frames(1.0, bpm) + io as usize;
    let mut at = 0;
    feed_measured(&e, &mut rt, &mut at, lead + frames(3.0, bpm), io, &|f| if f == hit { 0.9 } else { 0.0 });
    let _ = e.stop();
    let (start, onset) = first_take_onset(&e);
    assert!((start - 4.0).abs() < 1e-9, "take starts at {start}");
    let off = onset as i64 - frames(1.0, bpm) as i64;
    assert!(off.abs() <= MS1, "{tag}: hit lands {off} frames off beat 5");
}

#[test]
fn a_take_started_before_the_round_trip_was_measured_still_lines_up() {
    record_with_stale_start("stale0", 0, false); // fresh stream: nothing published yet
    record_with_stale_start("stale512", 512, false); // one buffer guessed for the input
    record_with_stale_start("staleci", 0, true); // count-in: measured after the count
}

#[test]
fn a_running_input_lines_up_as_before() {
    record_with_stale_start("settled", 1700, false);
    record_with_stale_start("settledci", 1700, true);
}

#[test]
fn punch_in_with_an_input_opened_at_the_punch_lines_up() {
    // monitoring off: the input opens only when record is armed during playback, so the
    // estimate at the punch is the output-only guess; the take uses what was measured after
    let p = armed();
    let bpm = p.bpm;
    let e = engine(p, "punchio");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let io = 1300u32;
    e.shared().set_io_latency(600);
    e.play(2.0);
    let mut at = 0;
    feed(&mut rt, &mut at, frames(1.0, bpm), &|_| 0.0);
    e.set_transport(None, None, Some(true), None);
    let punch_at = at;
    let punch = e.shared().beat();
    // a hit sung when beat (punch + 2) is heard
    let hit = punch_at + frames(2.0, bpm) + io as usize;
    feed_measured(&e, &mut rt, &mut at, frames(3.0, bpm), io, &|f| if f == hit { 0.9 } else { 0.0 });
    e.set_transport(None, None, Some(false), None);
    let (start, onset) = first_take_onset(&e);
    assert!((start - punch).abs() < 1e-9, "take starts at {start} instead of {punch}");
    let want = ((punch + 2.0 - start) * 60.0 / bpm * SR as f64).round() as i64;
    let off = onset as i64 - want;
    assert!(off.abs() <= MS1, "punch-in hit lands {off} frames off");
}

#[test]
fn stopping_on_the_wrap_keeps_the_delayed_last_sample_of_each_pass() {
    let mut p = armed();
    p.bpm = 120.0;
    p.loop_range = Some(LoopRange { a: 8.0, b: 12.0 });
    let e = engine(p, "loop-stop");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let io = 2048;
    e.shared().set_io_latency(io as u32);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(9.0); // the second pass must also capture beats 8..9
    let partial = frames(3.0, 120.0);
    let full = frames(4.0, 120.0);
    let input = |f| match f {
        f if f == io => 0.5,
        f if f == io + partial - 1 => 0.6,
        f if f == io + partial => 0.7,
        f if f == io + partial + full - 1 => 0.8,
        f if f >= io + partial + full => 0.9,
        _ => 0.0,
    };
    let mut at = 0;
    feed(&mut rt, &mut at, partial + full, &input);
    std::thread::scope(|scope| {
        let stop = scope.spawn(|| {
            let _ = e.stop();
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while e.state().transport.playing {
            assert!(std::time::Instant::now() < deadline, "Stop was not sent");
            std::thread::yield_now();
        }
        feed(&mut rt, &mut at, io + BLOCK, &input);
        stop.join().unwrap();
    });
    let p = e.project();
    let takes = &p.comps[0].takes;
    assert_eq!(takes.len(), 2);
    assert_eq!(takes[0].len, 3.0);
    assert_eq!(takes[1].len, 4.0);
    for (take, expected) in takes.iter().zip([(partial, 0.5, 0.6), (full, 0.7, 0.8)]) {
        let audio = played_audio(&p, take, 120.0);
        assert_eq!((audio.len(), audio[0], *audio.last().unwrap()), expected);
        assert!(audio[1..audio.len() - 1].iter().all(|&sample| sample == 0.0));
    }
}

#[test]
fn the_recording_filter_leaves_audio_out_and_keeps_one_kind_on() {
    let e = engine(unarmed(&[], 0.0), "filter");
    // notes only: the input's audio is not taken
    let t = e.set_rec_filter(Some(false), None, None, None);
    assert!(!t.rec_audio && t.rec_notes);
    record_second(&e);
    assert_eq!(take_track(&e.project()), None, "audio was recorded with Audio unticked");
    // unticking the last input kind is refused while automation is off too: one kind stays on
    let t = e.set_rec_filter(None, Some(false), Some(false), None);
    assert!(!t.rec_audio && t.rec_notes, "with automation off, the filter keeps one input kind on");
    // with automation capturing, both input kinds may rest
    let t = e.set_rec_filter(None, Some(false), Some(true), None);
    assert!(!t.rec_audio && !t.rec_notes && t.rec_automation, "automation alone may capture");
    // audio back on: it records again
    e.set_rec_filter(Some(true), None, None, None);
    record_second(&e);
    assert_eq!(take_track(&e.project()), Some(0));
}

#[test]
fn a_new_project_is_refused_while_a_take_is_active() {
    // Ctrl+N during a recording take must be refused (the app keeps the crash-recovery copy
    // of the still-unsaved project and reports the refusal), not silently ignored.
    let mut p = armed();
    p.bpm = 97.0;
    let e = engine(p, "newproj");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let mut at = 0;
    feed(&mut rt, &mut at, BLOCK * 4, &|_| 0.3);
    assert!(e.new_project(Project::empty()).is_err(), "a take is active: the reset must be refused");
    assert_eq!(e.project().bpm, 97.0, "the refused reset must leave the project alone");
    let _ = e.stop();
    e.new_project(Project::empty()).expect("the take is over: the reset must work");
    assert!(e.project().clips.is_empty() && e.project().bpm != 97.0, "the new project replaced the old one");
}

#[test]
fn a_notes_only_take_refuses_new_project_too() {
    // `play` starts a MIDI take with Notes on and Audio off: it lives outside the audio
    // take, and a reset would let it finish into the new project (its old track index and
    // channel id) — the same refusal must cover it, and the reset must work after Stop.
    let mut p = armed();
    p.bpm = 97.0;
    let e = engine(p, "newproj-notes");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, Some(false), Some(true), None); // record on
    e.set_rec_filter(Some(false), Some(true), None, None); // notes only: no audio take, `c.take` stays None
    e.play(0.0);
    let mut at = 0;
    feed(&mut rt, &mut at, BLOCK * 4, &|_| 0.0);
    let refused = e.new_project(Project::empty()).unwrap_err();
    assert!(refused.to_string().contains("recording"), "{refused}");
    assert_eq!(e.project().bpm, 97.0, "the refused reset must leave the project alone");
    let _ = e.stop();
    e.new_project(Project::empty()).expect("the take is over: the reset must work");
    assert!(e.project().bpm != 97.0, "the new project replaced the old one");
}

#[test]
fn a_count_in_crosses_beat_zero_at_its_real_pace() {
    // playing from 0 with a count-in walks negative beats: the transport must cross beat 0
    // continuously (with a constant map and with a ramp starting there) — a seconds lookup
    // that returns zero for negative beats would teleport the first block past the count
    for (tag, points, opening) in [
        ("constant", vec![], 120.0),
        ("ramped", vec![TempoPoint { beat: 0.0, bpm: 90.0, ramp: true }, TempoPoint { beat: 4.0, bpm: 180.0, ramp: false }], 90.0),
    ] {
        let mut p = armed();
        p.bpm = 120.0;
        p.tempo_points = points;
        let e = engine(p, "countin");
        let mut rt = e.create_rt(SR as f32, BLOCK);
        e.set_transport(None, Some(true), Some(true), None);
        e.play(0.0);
        let total = frames(6.0, 120.0);
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        let (mut at, mut jump, mut crossed_at) = (0usize, 0usize, None);
        let mut prev = f64::NAN; // set from the first block, once Cmd::Play has landed
        while at < total {
            let n = BLOCK.min(total - at);
            rt.process(&mut l[..n], &mut r[..n], None);
            let b = e.shared().beat();
            if prev.is_finite() && (b - prev).abs() > 1.0 {
                jump += 1;
            }
            if (b - prev).abs() > 1.0 {
                jump += 1;
            }
            if crossed_at.is_none() && prev.is_finite() && prev < 0.0 && b >= 0.0 {
                crossed_at = Some(at);
            }
            prev = b;
            at += n;
        }
        assert_eq!(jump, 0, "{tag}: the transport jumped a beat in one block");
        let want = frames(4.0, opening);
        let got = crossed_at.expect("the count-in crossed beat 0");
        assert!((got as i64 - want as i64).abs() <= (2 * BLOCK) as i64, "{tag}: beat 0 crossed at frame {got}, want ~{want}");
        let _ = e.stop();
    }
}

#[test]
fn a_take_lands_on_the_beats_its_seconds_really_are() {
    // recording under a mapped tempo: the take's clip length goes through the map's
    // seconds->beats, not the base tempo (8 beats at a mapped 90 with base 120 would
    // land as 10.67 beats)
    let mut p = armed();
    p.bpm = 120.0;
    p.tempo_points = vec![TempoPoint { beat: 0.0, bpm: 90.0, ramp: false }];
    let e = engine(p, "takemap");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let mut at = 0;
    feed(&mut rt, &mut at, frames(8.0, 90.0), &|_| 0.0); // 8 beats at the mapped 90
    let _ = e.stop();
    let p = e.project();
    let take = p.clips.iter().find(|c| c.kind == ClipKind::Audio).expect("the take clip");
    assert!((take.len - 8.0).abs() < 0.1, "the take is {} beats, want 8 (8 beats at the mapped 90)", take.len);
}

// ------------------------------------------------------------------ a take is never lost

fn stem(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("wave-take-safety-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("1-2-3")
}

fn wait(what: &str, ok: impl Fn() -> bool) {
    let t = std::time::Instant::now();
    while !ok() {
        assert!(t.elapsed().as_secs() < 10, "waited too long: {what}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_take_survives_the_app_being_killed_in_the_middle_of_it() {
    let stem = stem("killed");
    let song = unarmed(&[], 0.0);
    {
        let e = engine(song.clone(), "safety-killed");
        e.set_take_safety(stem.clone());
        let mut rt = e.create_rt(SR as f32, BLOCK);
        e.set_transport(None, Some(false), Some(true), None);
        e.play(0.0);
        let mut at = 0;
        feed(&mut rt, &mut at, SR as usize, &|i| (i as f32 * 0.05).sin() * 0.4);
        assert!(e.taking());
        let f = stem.with_extension("take");
        // one second in stereo, 4 bytes a sample
        wait("the copy on disk", || std::fs::metadata(&f).is_ok_and(|m| m.len() >= SR as u64 * 8));
        // no stop: the app is gone
        std::mem::forget(e);
    }
    let e = engine(song, "safety-back");
    assert!(e.recover_take(&stem).unwrap());
    let p = e.project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Audio).expect("the take is on the timeline");
    assert_eq!(clip.start, 0.0);
    let got = take_audio(&p, clip.source);
    assert!((got.len() as i64 - SR as i64).abs() < SR as i64 / 10, "{} frames", got.len());
    assert!((got[1000] - (1000.0f32 * 0.05).sin() * 0.4).abs() < 1e-6, "sample for sample what was sung");
    assert!(!stem.with_extension("take").exists() && !stem.with_extension("take.json").exists());
    assert!(!e.recover_take(&stem).unwrap(), "only once");
}

#[test]
fn the_safety_copy_goes_when_the_take_has_landed_and_the_next_take_gets_its_own() {
    let stem = stem("landed");
    let e = engine(unarmed(&[], 0.0), "safety-landed");
    e.set_take_safety(stem.clone());
    for _ in 0..2 {
        record_second(&e);
        assert!(take_track(&e.project()).is_some() && !e.taking());
        assert!(!stem.with_extension("take").exists());
    }
}

/// Beats 0..16 of track 0 hold one earlier take: a constant 0.2.
fn with_old_take(tag: &str) -> (Arc<Engine>, Rt, usize) {
    let e = engine(armed(), tag);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let mut at = 0;
    let bpm = e.project().bpm;
    feed(&mut rt, &mut at, frames(16.0, bpm), &|_| 0.2);
    let _ = e.stop();
    (e, rt, at)
}

#[test]
fn a_redo_keeps_only_its_spot_and_stops_by_itself() {
    let (e, mut rt, _) = with_old_take("redo");
    let (io, bpm) = (777usize, e.project().bpm);
    e.shared().set_io_latency(io as u32);
    // a loop range elsewhere must not pull the song away
    e.apply(&[Op::SetLoop { range: Some(LoopRange { a: 0.0, b: 2.0 }) }], false, None).unwrap();
    e.redo_spot(0, 8.0, 10.0, 4.0).unwrap();
    // the singer raps 0.5 on the spot (heard `io` later) and coughs 0.9 before and after it
    let (f0, f1) = (frames(4.0, bpm) + io, frames(6.0, bpm) + io);
    let mut at = 0;
    for _ in 0..4000 {
        feed(&mut rt, &mut at, BLOCK, &|f| if f < f0 || f >= f1 { 0.9 } else { 0.5 });
        // the engine's own housekeeping notices that the spot is over
        std::thread::sleep(std::time::Duration::from_millis(1));
        // (the transport stops first, the take lands a moment later)
        if !e.state().transport.playing && !e.project().comps.is_empty() {
            break;
        }
    }
    assert!(!e.state().transport.playing, "it stops by itself");
    let p = e.project();
    let comp = &p.comps[0];
    assert_eq!(comp.takes.len(), 2, "the old take stays");
    let new = &comp.takes[1];
    assert!((new.start - 8.0).abs() < 1e-6 && (new.len - 2.0).abs() < 1e-6, "{} + {}", new.start, new.len);
    let a = played_audio(&p, new, bpm);
    let bad = (4..a.len() - 4).find(|&i| (a[i] - 0.5).abs() > 1e-3);
    assert_eq!(bad.map(|i| (i, a[i])), None, "the take holds something from outside the spot");
    // the old take still plays before and after it
    let plays = |beat: f64| comp.regions.iter().find(|r| beat >= r.from && beat < r.to).map(|r| r.take);
    assert_eq!([plays(7.9), plays(9.0), plays(10.1)], [Some(comp.takes[0].id), Some(new.id), Some(comp.takes[0].id)]);
    assert_eq!(e.state().transport.start_beat, 8.0);
}

#[test]
fn the_old_take_is_silent_only_while_its_spot_is_recorded() {
    let (e, mut rt, _) = with_old_take("redo-quiet");
    let bpm = e.project().bpm;
    e.redo_spot(0, 8.0, 10.0, 4.0).unwrap();
    // beats 4..11, without a tick: the transport goes on past the spot
    let n = frames(7.0, bpm);
    let (mut out, zero) = (vec![0f32; n], vec![0f32; BLOCK]);
    let mut r = vec![0f32; BLOCK];
    for ch in out.chunks_mut(BLOCK) {
        let k = ch.len();
        rt.process(ch, &mut r[..k], Some((&zero[..k], &zero[..k])));
    }
    let peak = |a: f64, b: f64| out[frames(a - 4.0, bpm)..frames(b - 4.0, bpm)].iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak(6.0, 7.5) > 0.05, "heard on the way in: {}", peak(6.0, 7.5));
    assert!(peak(8.5, 9.8) < 0.01, "silent on the spot: {}", peak(8.5, 9.8));
    assert!(peak(10.4, 10.9) > 0.05, "heard again after it: {}", peak(10.4, 10.9));
    let _ = e.stop();
}

#[test]
fn a_redo_stopped_before_its_spot_changes_nothing() {
    let (e, mut rt, _) = with_old_take("redo-early");
    let before = e.project();
    e.redo_spot(0, 8.0, 10.0, 4.0).unwrap();
    let mut at = 0;
    feed(&mut rt, &mut at, frames(2.0, before.bpm), &|_| 0.5);
    let _ = e.stop();
    let p = e.project();
    assert_eq!((p.comps.len(), p.clips.len(), p.sources.len()), (before.comps.len(), before.clips.len(), before.sources.len()));
    assert!(e.redo_spot(0, 5.0, 5.0, 4.0).is_err(), "an empty spot is refused");
}

#[test]
fn the_singers_balance_moves_the_beat_against_the_voice_only_while_a_microphone_is_heard() {
    // the beat: the old take on track 0's insert; the voice: the input through track 1's
    let (e, mut rt, _) = with_old_take("balance");
    let mut p = e.project();
    p.tracks[0].arm = false;
    p.tracks[1].arm = true;
    e.set_project(p, None, None).unwrap();
    let mut level = |mic: f32, balance: f64, monitor: bool| {
        e.set_transport(None, Some(false), Some(false), Some(monitor));
        e.set_balance(balance);
        e.play(2.0);
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        let inp = vec![mic; BLOCK];
        for _ in 0..200 {
            rt.process(&mut l, &mut r, Some((&inp, &inp)));
        }
        let v = l[BLOCK - 1];
        let _ = e.stop();
        v
    };
    let (beat, both) = (level(0.0, 0.0, true), level(0.1, 0.0, true));
    assert!(beat > 0.05 && both > beat + 0.03, "{beat} {both}");
    let voice = both - beat;
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    assert!(near(level(0.1, 1.0, true), voice), "only the voice");
    assert!(near(level(0.1, -1.0, true), beat), "only the beat");
    assert!(near(level(0.1, 0.5, true), voice + beat * 0.25), "the beat steps back");
    assert!(near(level(0.1, 1.0, false), beat), "no microphone heard: the mix as it is");
    // and never in what is exported
    e.set_transport(None, None, None, Some(true));
    e.set_balance(1.0);
    let y = e.render(2.0, 3.0, 0.0, SR).unwrap();
    assert!(near(y[y.len() / 2], beat), "{} vs {beat}", y[y.len() / 2]);
}

/// Input `c` of an 8-input device carries `level(c, frame)`.
fn feed8(rt: &mut Rt, at: &mut usize, total: usize, level: &dyn Fn(usize, usize) -> f32) {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let end = *at + total;
    while *at < end {
        let n = BLOCK.min(end - *at);
        let ch: Vec<Vec<f32>> = (0..8).map(|c| (0..n).map(|i| level(c, *at + i)).collect()).collect();
        rt.process_inputs(&mut l[..n], &mut r[..n], Some(wave_engine::rt::Inputs::device(&ch, n, 2)));
        *at += n;
    }
}

fn inputs_project() -> Project {
    let mut p = armed();
    let set = |t: &mut Track, ch, stereo| (t.arm, t.input) = (true, Some(TrackInput { ch, stereo, synth_ms: None }));
    set(&mut p.tracks[0], 0, false);
    set(&mut p.tracks[1], 4, true);
    p.tracks[2].arm = true; // no input of its own: the one from the settings (channel 2 here)
    p
}

/// Every channel at its own level, from the frame the singer heard beat 0 on.
fn eight(io: usize) -> impl Fn(usize, usize) -> f32 {
    move |c, f| if f < io { 0.0 } else { 0.05 * (c + 1) as f32 }
}

fn stereo_of(p: &Project, track: u32) -> (Vec<f32>, f64) {
    let c = p.clips.iter().find(|c| c.track == track && c.kind == ClipKind::Audio).unwrap_or_else(|| panic!("no take on track {track}"));
    let s = p.sources.iter().find(|s| s.id == c.source).unwrap();
    (Audio::load(Path::new(&s.path)).unwrap().content().to_vec(), c.start)
}

#[test]
fn every_armed_track_records_its_own_input_at_once_in_time_and_one_undo_takes_all_away() {
    let e = engine(inputs_project(), "eight");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let io = 900;
    e.shared().set_io_latency(io as u32);
    e.set_transport(None, Some(false), Some(true), None);
    let before = e.project();
    e.play(0.0);
    let mut at = 0;
    feed8(&mut rt, &mut at, frames(4.0, before.bpm), &eight(io));
    let _ = e.stop();
    let p = e.project();
    for (track, l, r) in [(0, 0.05, 0.05), (1, 0.25, 0.30), (2, 0.15, 0.15)] {
        let (a, start) = stereo_of(&p, track);
        assert_eq!(start, 0.0);
        // from its very first frame: nothing of another input, nothing from before it was heard
        let bad = a.chunks(2).position(|f| (f[0] - l).abs() > 1e-3 || (f[1] - r).abs() > 1e-3);
        assert_eq!(bad.map(|i| (track, i, a[i * 2], a[i * 2 + 1])), None);
        assert!(a.len() / 2 > frames(3.5, p.bpm));
    }
    e.undo();
    assert_eq!(e.project().clips, before.clips);
}

#[test]
fn several_tracks_keep_their_passes_apart_in_a_loop() {
    let mut p = inputs_project();
    p.loop_range = Some(LoopRange { a: 0.0, b: 2.0 });
    let e = engine(p, "eight-loop");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.shared().set_io_latency(0);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let bpm = e.project().bpm;
    let mut at = 0;
    feed8(&mut rt, &mut at, frames(6.0, bpm) + 500, &eight(0));
    let _ = e.stop();
    let p = e.project();
    assert_eq!(p.comps.iter().map(|c| c.takes.len()).collect::<Vec<_>>(), [3, 3, 3]);
}

#[test]
fn a_crash_gives_every_tracks_take_back() {
    let stem = stem("eight-crash");
    let e = engine(inputs_project(), "eight-crash");
    e.set_take_safety(stem.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let mut at = 0;
    for _ in 0..40 {
        feed8(&mut rt, &mut at, BLOCK * 8, &eight(0));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    // another start finds the copies (the first engine never stopped)
    let e2 = engine(inputs_project(), "eight-crash2");
    assert!(e2.recover_take(&stem).unwrap());
    let p = e2.project();
    for (track, l) in [(0, 0.05), (1, 0.25), (2, 0.15)] {
        let (a, _) = stereo_of(&p, track);
        assert!(a.len() > SR as usize && a.iter().step_by(2).skip(200).all(|v| (v - l).abs() < 1e-3), "track {track}");
    }
    assert!(!e2.recover_take(&stem).unwrap(), "given back once");
}

#[test]
fn a_hardware_synths_take_is_lined_up_by_its_own_measured_delay() {
    let mut p = armed();
    let sent = 1500; // frames from the note sent to its sound arriving
    p.tracks[0].input = Some(TrackInput { ch: 3, stereo: false, synth_ms: Some(sent as f32 / SR as f32 * 1000.0) });
    let e = engine(p, "synth");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.shared().set_io_latency(700);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let bpm = e.project().bpm;
    let hit = frames(1.0, bpm) + sent;
    let mut at = 0;
    feed8(&mut rt, &mut at, frames(3.0, bpm), &|c, f| if c == 3 && f == hit { 0.9 } else { 0.0 });
    let _ = e.stop();
    let (a, _) = stereo_of(&e.project(), 0);
    assert_eq!(a.chunks(2).position(|f| f[0] > 0.5), Some(frames(1.0, bpm)), "the note sent on beat 1 lies on beat 1");
}

#[test]
fn every_armed_track_is_heard_through_its_own_effects_and_only_its_own_input() {
    let mut p = inputs_project();
    // track 1 turned all the way down: its input is not heard
    let quiet = p.tracks[1].insert;
    p.inserts.iter_mut().find(|m| m.id == quiet).unwrap().vol = 0.0;
    let e = engine(p, "hear-eight");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, None, None, Some(true));
    let ch: Vec<Vec<f32>> = (0..8).map(|c| vec![0.05 * (c + 1) as f32; BLOCK]).collect();
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut hear = |ch: &[Vec<f32>]| {
        for _ in 0..200 {
            rt.process_inputs(&mut l, &mut r, Some(wave_engine::rt::Inputs::device(ch, BLOCK, 2)));
        }
        l[BLOCK - 1]
    };
    // channel 1 on track 0 (0.05) and the settings' channel 3 on track 2 (0.15)
    let v = hear(&ch);
    assert!((v - 0.20).abs() < 0.02, "{v}");
    // a device with fewer channels: the missing ones are silence, nothing breaks
    let v = hear(&ch[..1]);
    assert!(v.is_finite() && v < 0.2);
}

#[test]
fn a_hardware_synth_is_timed_by_its_own_notes() {
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
    let mut p = armed();
    p.tracks[0].input = Some(TrackInput { ch: 1, stereo: false, synth_ms: None });
    let (track, chan) = (p.tracks[0].id, p.channels[0].id);
    let e = engine(p, "synth-time");
    assert!(e.measure_synth(track, chan).is_err(), "it plays no synth yet");
    let mut c = e.project().channels[0].clone();
    c.midi_out = Some(MidiOut { device: "Synth".into(), chan: 0 });
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    // the synth: every note-on that leaves sounds 1000 frames later on input 2, for 50 ms
    let notes = Arc::new(AtomicU64::new(0));
    let n = notes.clone();
    e.set_midi_out_sink(Box::new(move |ev| {
        if ev.bytes[0] & 0xF0 == 0x90 && ev.bytes[2] > 0 {
            n.fetch_add(1, SeqCst);
        }
    }));
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (stop, heard) = (done.clone(), notes.clone());
    let device = std::thread::spawn(move || {
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        let (mut seen, mut since) = (0, usize::MAX / 2);
        while !stop.load(SeqCst) {
            let sound: Vec<f32> = (0..BLOCK).map(|i| if (1000..3400).contains(&(since + i)) { 0.3 } else { 0.0 }).collect();
            rt.process_inputs(&mut l, &mut r, Some(wave_engine::rt::Inputs::device(&[vec![0.0; BLOCK], sound], BLOCK, 0)));
            // (the note leaves a moment after the block it was played in)
            std::thread::sleep(std::time::Duration::from_micros(5333));
            since = since.saturating_add(BLOCK);
            if heard.load(SeqCst) > seen {
                seen = heard.load(SeqCst);
                since = BLOCK;
            }
        }
    });
    let ms = e.measure_synth(track, chan);
    done.store(true, SeqCst);
    device.join().unwrap();
    let (ms, want) = (ms.unwrap(), 1000.0 / SR as f32 * 1000.0);
    assert!((ms - want).abs() < 2.5 * BLOCK as f32 / SR as f32 * 1000.0, "{ms} ms, not {want}");
}

#[test]
fn a_punch_in_goes_on_until_it_is_stopped_and_keeps_what_lies_after_it() {
    let (e, mut rt, _) = with_old_take("punch");
    let bpm = e.project().bpm;
    e.shared().set_io_latency(0);
    e.redo_spot(0, 8.0, 4000.0, 4.0).unwrap();
    let mut at = 0;
    // four beats in, then three beats of a line
    feed(&mut rt, &mut at, frames(7.0, bpm), &|_| 0.5);
    assert!(e.state().transport.playing, "it does not stop by itself");
    let _ = e.stop();
    let p = e.project();
    let comp = &p.comps[0];
    let new = &comp.takes[1];
    assert!((new.start - 8.0).abs() < 1e-6 && (new.len - 3.0).abs() < 0.05, "{} + {}", new.start, new.len);
    let plays = |beat: f64| comp.regions.iter().find(|r| beat >= r.from && beat < r.to).map(|r| r.take);
    assert_eq!([plays(7.9), plays(9.0), plays(12.0)], [Some(comp.takes[0].id), Some(new.id), Some(comp.takes[0].id)]);
}
