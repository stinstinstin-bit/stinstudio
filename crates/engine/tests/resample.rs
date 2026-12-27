//! Resampling and bouncing a Session slot (`docs/stinstudio/specs/midi-effects-and-audio-workflow.md`):
//! what the master or one insert plays lands in the take on the beat it was played at, whatever
//! latency the mix and the device have; the take never holds itself; the audio thread allocates
//! nothing; a slot's bounce sounds like the slot.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::sources::Audio;
use wave_engine::*;

// ---- allocation counter: the test thread (the "callback") and the pool's `wave-audio-*` threads
static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicU64 = AtomicU64::new(0);
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    /// 0 = not looked up yet, 1 = an audio worker, 2 = another thread.
    static ROLE: Cell<u8> = const { Cell::new(0) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn note_alloc() {
    if !COUNTING.load(SeqCst) {
        return;
    }
    let _ = ROLE.try_with(|role| {
        if role.get() == 0 && !BUSY.with(|b| b.replace(true)) {
            // looking the name up may allocate itself: BUSY keeps that out of the count
            let audio = std::thread::current().name().is_some_and(|n| n.starts_with("wave-audio"));
            role.set(if audio { 1 } else { 2 });
            BUSY.with(|b| b.set(false));
        }
        if role.get() == 1 || ARMED.with(|a| a.get()) {
            ALLOCS.fetch_add(1, SeqCst);
        }
    });
}

struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note_alloc();
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note_alloc();
        System.alloc_zeroed(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note_alloc();
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

/// The tests run one at a time: another test's engine starting its `wave-audio-*` workers (or
/// playing) while one counts would be counted as this one's allocations.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs one `process` call, counting what it allocates (audio thread and workers).
fn counted(rt: &mut Rt, l: &mut [f32], r: &mut [f32]) -> u64 {
    ALLOCS.store(0, SeqCst);
    ARMED.with(|a| a.set(true));
    COUNTING.store(true, SeqCst);
    rt.process(l, r, None);
    COUNTING.store(false, SeqCst);
    ARMED.with(|a| a.set(false));
    ALLOCS.load(SeqCst)
}

const SR: u32 = 48000;
const BLOCK: usize = 256;
/// 120 BPM at 48 kHz.
const BEAT: usize = 24000;

/// No effects anywhere, 120 BPM, track 0 armed.
fn armed() -> Project {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    for t in p.tracks.iter_mut() {
        t.arm = false;
    }
    p.tracks[0].arm = true;
    p.bpm = 120.0;
    p
}

fn dir(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("stin-resample-{tag}-{}", std::process::id()))
}

/// An engine whose project is saved in its own folder, so takes and bounces land there.
fn engine(p: Project, tag: &str) -> Arc<Engine> {
    let d = dir(tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&d.join("song.wave")).unwrap();
    e
}

/// A click (100 frames of 0.4) as a clip on `track` at `beat`.
fn click(e: &Engine, tag: &str, track: u32, beat: f64) {
    let wav = dir(tag).join(format!("click-{track}-{beat}.wav"));
    let mut x = vec![0.4f32; 200];
    x.extend(std::iter::repeat_n(0.0, 2000));
    sources::write_wav(&wav, &x, SR).unwrap();
    e.import_audio(&[wav], Some((track, beat))).unwrap();
}

/// Plays `total` frames with no input device; `(left, allocations)`.
fn run(rt: &mut Rt, total: usize) -> (Vec<f32>, u64) {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(total + BLOCK);
    let mut allocs = 0;
    while out.len() < total {
        allocs += counted(rt, &mut l, &mut r);
        out.extend_from_slice(&l);
    }
    (out, allocs)
}

/// Frames where a click starts: above `thr` after at least 1000 frames at or below it.
fn onsets(x: &[f32], thr: f32) -> Vec<usize> {
    let (mut v, mut quiet) = (vec![], 1000);
    for (i, s) in x.iter().enumerate() {
        if s.abs() > thr {
            if quiet >= 1000 {
                v.push(i);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    v
}

fn left(p: &Project, source: Id) -> Vec<f32> {
    let s = p.sources.iter().find(|s| s.id == source).expect("the take's source");
    Audio::load(Path::new(&s.path)).expect("the take's file").content().chunks(2).map(|f| f[0]).collect()
}

/// The one take on track 0: its clip and its audio.
fn take(p: &Project) -> (Clip, Vec<f32>) {
    let name = |c: &&Clip| p.sources.iter().any(|s| s.id == c.source && s.name.starts_with("Resample"));
    let c = p.clips.iter().filter(|c| c.track == 0 && c.kind == ClipKind::Audio).find(name).expect("a resample take").clone();
    let a = left(p, c.source);
    (c, a)
}

fn assert_on_beats(got: &[usize], beats: &[usize], what: &str) {
    assert_eq!(got.len(), beats.len(), "{what}: clicks at {got:?}");
    for (g, b) in got.iter().zip(beats) {
        assert!(g.abs_diff(b * BEAT) <= 1, "{what}: a click at frame {g}, want {}", b * BEAT);
    }
}

/// Records track 2's and track 3's clicks (beats 5, 6, 7) from beat 4 from `source`, with a
/// device round trip of 30 ms that must not matter.
fn resample(e: &Arc<Engine>, tag: &str, source: i64) -> (Clip, Vec<f32>) {
    click(e, tag, 2, 5.0);
    click(e, tag, 3, 6.0);
    click(e, tag, 2, 7.0);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let io = SR * 30 / 1000;
    e.shared().set_io_latency(io);
    e.set_transport(Some(false), Some(false), Some(true), None);
    assert_eq!(e.set_rec_source(source).rec_source, source);
    e.play(4.0);
    run(&mut rt, BLOCK);
    e.shared().add_take_latency(io);
    run(&mut rt, 5 * BEAT);
    let _ = e.stop();
    take(&e.project())
}

#[test]
fn a_click_track_resampled_from_the_master_lands_on_its_beats() {
    let _one = serial();
    let mut p = armed();
    // latent effects on the master and on one of the tracks
    p.inserts[0].fx.push(new_fx(7000, FxKind::Limit, p.bpm));
    let ins = p.tracks[3].insert;
    let bpm = p.bpm;
    p.inserts.iter_mut().find(|m| m.id == ins).unwrap().fx.push(new_fx(7001, FxKind::Tune, bpm));
    assert!(engine::playback_latency(&p, SR as f32) > 500);
    // (the tuner is there for its latency: its track's click stays out of the count)
    p.tracks[3].muted = true;
    let e = engine(p, "master");
    let (clip, audio) = resample(&e, "master", 0);
    assert!((clip.start - 4.0).abs() < 1e-9, "the take starts at {}", clip.start);
    assert_on_beats(&onsets(&audio, 0.1), &[1, 3], "from the master");
}

#[test]
fn one_insert_is_resampled_alone_and_on_its_beats() {
    let _one = serial();
    let mut p = armed();
    // the resampled insert is earlier than the mix: another track's tuner delays everything else
    let (own, other) = (p.tracks[2].insert, p.tracks[4].insert);
    let bpm = p.bpm;
    p.inserts.iter_mut().find(|m| m.id == own).unwrap().fx.push(new_fx(7000, FxKind::Limit, bpm));
    p.inserts.iter_mut().find(|m| m.id == other).unwrap().fx.push(new_fx(7001, FxKind::Tune, bpm));
    let e = engine(p, "insert");
    let (_, audio) = resample(&e, "insert", own as i64);
    assert_on_beats(&onsets(&audio, 0.1), &[1, 3], "from one insert");
    assert_eq!(e.set_rec_source(999_999).rec_source, own as i64, "an insert that is not there is refused");
}

#[test]
fn loop_passes_of_a_resample_hold_the_same_beats() {
    let _one = serial();
    let mut p = armed();
    p.loop_range = Some(LoopRange { a: 8.0, b: 12.0 });
    p.inserts[0].fx.push(new_fx(7000, FxKind::Limit, p.bpm));
    let e = engine(p, "loop");
    click(&e, "loop", 2, 9.0);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    // the workers have started: a thread allocates as it starts, which is not the resampling's
    std::thread::sleep(std::time::Duration::from_millis(300));
    e.set_transport(Some(false), Some(false), Some(true), None);
    e.set_rec_source(0);
    e.play(8.0);
    let (_, allocs) = run(&mut rt, 12 * BEAT + 3000);
    assert_eq!(allocs, 0, "resampling allocates on the audio thread");
    let _ = e.stop();
    let p = e.project();
    let comp = &p.comps[0];
    assert_eq!(comp.takes.len(), 3);
    for (k, t) in comp.takes.iter().enumerate() {
        assert!((t.len - 4.0).abs() < 0.01, "pass {k} is {} beats", t.len);
        let from = (t.offset * BEAT as f64).round() as usize;
        let a = left(&p, t.source);
        let on = onsets(&a[from..(from + 4 * BEAT).min(a.len())], 0.1);
        assert_eq!(on.len(), 1, "pass {k}: clicks at {on:?}");
        // (the audio thread wraps on the frame at or just after the loop end)
        assert!(on[0].abs_diff(BEAT) <= 4, "pass {k}: the click is at {}", on[0]);
    }
}

#[test]
fn a_resample_does_not_hear_the_audio_on_the_track_it_records_to() {
    let _one = serial();
    let e = engine(armed(), "feedback");
    click(&e, "feedback", 0, 5.0);
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(Some(false), Some(false), Some(true), None);
    e.set_rec_source(0);
    // a resample stopped at once leaves no take, and the track plays again
    e.play(4.0);
    let _ = e.stop();
    e.set_transport(None, None, Some(false), None);
    e.play(4.0);
    let (out, _) = run(&mut rt, 2 * BEAT);
    assert_on_beats(&onsets(&out, 0.1), &[1], "the track once the resample is over");
    let _ = e.stop();
    let (_, audio) = {
        e.set_transport(None, None, Some(true), None);
        click(&e, "feedback", 2, 6.0);
        e.play(4.0);
        let (out, _) = run(&mut rt, 4 * BEAT);
        assert_on_beats(&onsets(&out, 0.1), &[2], "heard while resampling");
        let _ = e.stop();
        let p = e.project();
        let s = p.sources.iter().find(|s| s.name.starts_with("Resample")).expect("a take");
        (s.id, left(&p, s.id))
    };
    assert_on_beats(&onsets(&audio, 0.1), &[2], "in the take");
}

// ---- Bounce slot to audio

fn slot(scene: Id, id: Id, track: u32, source: Id) -> SessionSlot {
    let clip = serde_json::from_value(serde_json::json!({
        "id": id, "track": track, "start": 0.0, "len": 4.0, "offset": 0.0, "kind": "audio", "ref": source,
        "muted": false, "gain": 0.0
    }))
    .unwrap();
    SessionSlot { scene, clip }
}

/// Track 0 through a Saturator at 4x and a Gate looking 10 ms ahead, its fader and the master's
/// off unity; one-bar slots in scenes 1 and 2 of three. Returns the scene ids and the first
/// slot's clip.
fn slots(tag: &str) -> (Arc<Engine>, Vec<Id>, Id) {
    let mut p = armed();
    let ins = p.tracks[0].insert;
    let (mut sat, mut gate) = (new_fx(7000, FxKind::Sat, p.bpm), new_fx(7001, FxKind::Gate, p.bpm));
    sat.params.insert("hq".into(), 1.0);
    gate.params.insert("look".into(), 4.0);
    p.inserts.iter_mut().find(|m| m.id == ins).unwrap().fx = vec![sat, gate];
    assert!(engine::playback_latency(&p, SR as f32) > 480);
    p.tracks[0].vol = 0.6;
    p.inserts[0].vol = 0.6;
    let e = engine(p, tag);
    let wav = dir(tag).join("hits.wav");
    // four decaying hits
    let hit = |i: usize| {
        let t = (i % BEAT) as f32 / SR as f32;
        0.6 * (t * 220.0 * std::f32::consts::TAU).sin() * (-t * 12.0).exp()
    };
    let x: Vec<f32> = (0..4 * BEAT * 2).map(|i| hit(i / 2)).collect();
    sources::write_wav(&wav, &x, SR).unwrap();
    let (srcs, _, _) = e.import_audio(&[wav], None).unwrap();
    let mut p = e.project();
    let scenes: Vec<Id> = (0..3).map(|_| p.alloc_id()).collect();
    p.stin.session.scenes = scenes.iter().map(|&id| Scene { id, name: format!("S{id}"), color: "#8b93a1".into() }).collect();
    let (a, b) = (p.alloc_id(), p.alloc_id());
    p.stin.session.slots = vec![slot(scenes[0], a, 0, srcs[0]), slot(scenes[1], b, 0, srcs[0])];
    // the song is long enough for the launch to be heard
    let pid = p.patterns[0].id;
    let mut long = p.stin.session.slots[0].clip.clone();
    (long.id, long.track, long.kind, long.source, long.len, long.muted) = (p.alloc_id(), 7, ClipKind::Pat, pid, 64.0, true);
    p.clips.push(long);
    e.set_project(p, None, None).unwrap();
    (e, scenes, a)
}

fn bounce(e: &Engine, clip: Id) -> Result<SlotBounce, EngineError> {
    e.bounce_slot(clip, SR, &AtomicBool::new(false), &mut |_| {})
}

/// The first pass of slot `clip`, launched while the song plays: it starts on beat 4.
fn launched(e: &Engine, clip: Id) -> Vec<f32> {
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    run(&mut rt, BEAT / 3);
    e.session_launch(clip).unwrap();
    let (out, _) = run(&mut rt, 9 * BEAT);
    let _ = e.stop();
    // (`stop` is taken in by the next block)
    run(&mut rt, BLOCK);
    let from = 4 * BEAT - (BEAT / 3).div_ceil(BLOCK) * BLOCK + engine::playback_latency(&e.project(), SR as f32);
    out[from..from + 4 * BEAT].to_vec()
}

#[test]
fn a_bounced_slot_nulls_against_the_slot() {
    let _one = serial();
    let (e, scenes, a) = slots("null");
    let was = launched(&e, a);
    let peak = was.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.05, "the slot plays (peak {peak})");
    let b = bounce(&e, a).unwrap();
    assert_eq!((b.track, b.scene), (0, scenes[2]));
    let now = launched(&e, b.clip_id);
    // the clip's edges aside, where a cut is faded out before the effects and here after them
    let diff = was.iter().zip(&now).skip(1024).take(4 * BEAT - 2048).fold(0f32, |m, (x, y)| m.max((x - y).abs()));
    assert!(diff < 10f32.powf(-90.0 / 20.0), "the bounce differs from the slot by {diff}");
}

#[test]
fn a_bounce_fills_the_first_empty_slot_below_then_adds_a_scene() {
    let _one = serial();
    let (e, scenes, a) = slots("place");
    let before = e.project();
    let first = bounce(&e, a).unwrap();
    let p = e.project();
    assert_eq!(first.scene, scenes[2], "the scene below holds a slot of this track already");
    let s = p.stin.session.slots.iter().find(|s| s.clip.id == first.clip_id).unwrap();
    assert_eq!((s.scene, s.clip.track, s.clip.kind, s.clip.source, s.clip.len), (scenes[2], 0, ClipKind::Audio, first.source_id, 4.0));
    assert_eq!(s.clip.insert, Some(0), "its effects are in the audio");
    assert_eq!(p.stin.session.slots[..2], before.stin.session.slots[..], "the slots there stay");
    assert_eq!(p.clips, before.clips);
    // one undo step
    assert!(e.undo());
    assert_eq!(e.project().stin.session, before.stin.session);
    assert_eq!(e.project().sources, before.sources);
    // no empty slot below: a new scene
    bounce(&e, a).unwrap();
    let second = bounce(&e, a).unwrap();
    let p = e.project();
    assert_eq!(p.stin.session.scenes.len(), 4);
    assert_eq!(second.scene, p.stin.session.scenes[3].id);
}

#[test]
fn a_bounce_that_cannot_be_made_changes_nothing() {
    let _one = serial();
    let (e, _, a) = slots("refused");
    let before = e.project();
    assert!(bounce(&e, 999_999).is_err(), "no such slot");
    let cancelled = e.bounce_slot(a, SR, &AtomicBool::new(true), &mut |_| {});
    assert!(cancelled.is_err(), "cancelled");
    assert_eq!(e.project().stin.session, before.stin.session);
    let mut p = e.project();
    p.tracks[0].vol = 0.0;
    e.set_project(p, None, None).unwrap();
    assert!(bounce(&e, a).is_err(), "a track turned all the way down");
}
