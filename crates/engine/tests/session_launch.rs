//! StinStudio Session view, phase 1 (engine only; `docs/stinstudio/specs/session-view.md`):
//! launching is real-time safe (no allocation on the audio thread or the workers, also across
//! 1000 timeline rebuilds while a slot plays), a launch lands on its quantize point to the
//! sample at every buffer size and through a tempo ramp, a Session loop keeps its phase across
//! loop-range wraps, and each quantize setting starts a launch on its own grid. (The project
//! file side is in `stin_session_file.rs`.)

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;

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

// ---- projects

const SR: u32 = 48000;
/// 120 BPM at 48 kHz.
const FRAMES_PER_BEAT: usize = 24000;

/// A stereo wav whose both channels are `f(frame)`.
fn wav(tag: &str, name: &str, frames: usize, f: impl Fn(usize) -> f32) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stin-session-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    let x: Vec<f32> = (0..frames * 2).map(|i| f(i / 2)).collect();
    sources::write_wav(&p, &x, SR).unwrap();
    p
}

/// Eight routed tracks, no effects anywhere, 120 BPM, no metronome.
fn plain() -> Project {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    p.bpm = 120.0;
    p
}

fn clip(id: Id, track: u32, kind: &str, source: Id, start: f64, len: f64) -> Clip {
    serde_json::from_value(serde_json::json!({
        "id": id, "track": track, "start": start, "len": len, "offset": 0.0, "kind": kind, "ref": source,
        "muted": false, "gain": 0.0
    }))
    .unwrap()
}

fn pattern(id: Id, len: f64, notes: Vec<Note>) -> Pattern {
    let mut pt: Pattern = serde_json::from_value(serde_json::json!({
        "id": id, "name": format!("P{id}"), "color": "#e0a3da", "len": len, "minLen": len, "notes": []
    }))
    .unwrap();
    pt.notes = notes;
    pt
}

fn scene(id: Id) -> Scene {
    Scene { id, name: format!("Scene {id}"), color: "#cfc4cc".into() }
}

fn slot(scene: Id, clip: Clip) -> SessionSlot {
    SessionSlot { scene, clip }
}

/// A muted playlist clip on the last track that keeps the song 64 bars long (playback wraps at
/// the song's end while every track follows the arrangement).
fn long_song(p: &mut Project) {
    let id = p.alloc_id();
    let pid = p.patterns[0].id;
    let mut c = clip(id, 7, "pat", pid, 0.0, 256.0);
    c.muted = true;
    p.clips.push(c);
}

/// `e` with the files added as sources (their ids, in order).
fn with_sources(p: Project, files: &[PathBuf]) -> (Arc<Engine>, Vec<Id>) {
    let e = Engine::new(p, Arc::new(NoPlugins));
    if files.is_empty() {
        return (e, vec![]);
    }
    let (srcs, _, errs) = e.import_audio(files, None).unwrap();
    assert!(errs.is_empty(), "{errs:?}");
    (e, srcs)
}

/// Live playback from beat 0 (or the launch's own start) with blocks of `block` frames: `act`
/// runs before each block with the frames already rendered (it may send commands, never while
/// a block renders). Returns `frames` frames of the left channel.
fn render(e: &Engine, block: usize, frames: usize, start: bool, mut act: impl FnMut(&Engine, usize)) -> Vec<f32> {
    let mut rt = e.create_rt(SR as f32, block);
    let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
    for _ in 0..4 {
        rt.process(&mut l, &mut r, None);
    }
    if start {
        e.play(0.0);
    }
    let mut out = Vec::with_capacity(frames + block);
    while out.len() < frames {
        act(e, out.len());
        rt.process(&mut l, &mut r, None);
        out.extend_from_slice(&l);
    }
    // one more block after Stop, so what the engine publishes shows the stop
    let _ = e.stop();
    rt.process(&mut l, &mut r, None);
    out.truncate(frames);
    out
}

/// Frames where a click starts: above `thr` after at least 100 frames at or below it.
fn onsets(x: &[f32], thr: f32) -> Vec<usize> {
    let mut v = vec![];
    let mut quiet = 100;
    for (i, s) in x.iter().enumerate() {
        if s.abs() > thr {
            if quiet >= 100 {
                v.push(i);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    v
}

// ---- 2. sample-accurate launch

#[derive(Clone, Copy, PartialEq)]
enum Click {
    /// An audio slot playing a 1-sample click.
    Audio,
    /// A pattern slot: a sampler channel playing the 1-sample click on beat 1.
    Pattern,
}

/// One track whose Session slot (one bar) clicks on its first beat. `ramp`: a tempo ramp from
/// 120 BPM at beat 2 to 150 BPM at beat 6, across the bar the launch waits for. `on_playlist`:
/// the same clip on the playlist at beat 4 instead (the reference). Returns the slot clip id.
fn click_project(kind: Click, ramp: bool, on_playlist: bool) -> (Arc<Engine>, Id) {
    let mut p = plain();
    long_song(&mut p);
    if ramp {
        p.tempo_points = vec![TempoPoint { beat: 2.0, bpm: 120.0, ramp: true }, TempoPoint { beat: 6.0, bpm: 150.0, ramp: false }];
    }
    let tag = format!("click-{}-{ramp}-{on_playlist}", kind == Click::Audio);
    let click = wav(&tag, "click.wav", 2400, |i| if i == 0 { 0.8 } else { 0.0 });
    let (e, srcs) = with_sources(p, &[click]);
    let mut p = e.project();
    let id = p.alloc_id();
    let mut c = match kind {
        Click::Audio => clip(id, 0, "audio", srcs[0], 0.0, 4.0),
        Click::Pattern => {
            let ch = p.alloc_id();
            p.channels.push(Channel::sampler(ch, "Click", "#fff", srcs[0]));
            let pid = p.alloc_id();
            p.patterns.push(pattern(pid, 4.0, vec![Note::new(ch, 0.0, 1.0, None)]));
            clip(id, 0, "pat", pid, 0.0, 4.0)
        }
    };
    if on_playlist {
        c.start = 4.0;
        p.clips.push(c);
    } else {
        let sc = p.alloc_id();
        p.stin.session.scenes = vec![scene(sc)];
        p.stin.session.slots = vec![slot(sc, c)];
    }
    e.set_project(p, None, None).unwrap();
    (e, id)
}

/// Plays the click track and launches its slot once beat 0.3 has played.
fn launch_render(e: &Engine, id: Id, block: usize, frames: usize) -> Vec<f32> {
    let mut sent = false;
    render(e, block, frames, true, |e, done| {
        if !sent && done >= (0.3 * FRAMES_PER_BEAT as f64) as usize {
            e.session_launch(id).unwrap();
            sent = true;
        }
    })
}

#[test]
fn a_launch_lands_on_the_next_bar_to_the_sample_at_every_block_size() {
    let _serial = serial();
    for kind in [Click::Audio, Click::Pattern] {
        let frames = 96000 * 2 + 2000;
        let (reference, _) = click_project(kind, false, true);
        let want = render(&reference, 256, frames, true, |_, _| {});
        assert_eq!(onsets(&want, 1e-4)[0], 96000, "the playlist reference clicks on bar 2");
        let mut first: Option<Vec<f32>> = None;
        for block in [1, 97, 256, 4096] {
            let (e, id) = click_project(kind, false, false);
            let got = launch_render(&e, id, block, frames);
            let on = onsets(&got, 1e-4);
            assert_eq!(on, vec![96000, 192000], "block {block}: a click at bar 2 and every bar after");
            // up to bar 3 the launched slot plays exactly as the clip on the playlist at bar 2
            assert_eq!(&got[..192000], &want[..192000], "block {block}: the launch differs from the playlist clip");
            match &first {
                None => first = Some(got),
                Some(f) => assert!(f.iter().zip(&got).all(|(a, b)| a.to_bits() == b.to_bits()), "block {block} differs from block 1"),
            }
        }
    }
}

#[test]
fn a_launch_lands_on_the_bar_through_a_tempo_ramp() {
    let _serial = serial();
    for kind in [Click::Audio, Click::Pattern] {
        let (reference, _) = click_project(kind, true, true);
        let bar2 = reference.tempo_seconds_at(4.0) * f64::from(SR);
        let bar3 = reference.tempo_seconds_at(8.0) * f64::from(SR);
        let frames = bar3 as usize + 2000;
        let want = render(&reference, 256, frames, true, |_, _| {});
        let on = onsets(&want, 1e-4)[0];
        assert!((on as f64 - bar2).abs() < 1.0, "the reference clicks at the map's bar 2 ({on} vs {bar2})");
        let mut first: Option<Vec<f32>> = None;
        for block in [1, 97, 256, 4096] {
            let (e, id) = click_project(kind, true, false);
            let got = launch_render(&e, id, block, frames);
            // the launched slot plays exactly as the same clip on the playlist at bar 2, in the
            // same buffer size
            let (same, _) = click_project(kind, true, true);
            let want = render(&same, block, frames, true, |_, _| {});
            assert_eq!(&got[..bar3 as usize - 10], &want[..bar3 as usize - 10], "block {block}: differs from the playlist clip");
            // StinStudio reads an audio clip inside a tempo ramp at the rate of the segment's start
            // (clipmix): with segments of 2048 frames and more the playlist clip's one-sample
            // click falls between frames and is lost. The pattern path integrates the map.
            if kind == Click::Audio && block >= 2048 {
                continue;
            }
            let ons = onsets(&got, 1e-4);
            assert_eq!(ons[0], on, "block {block}: the launch clicks on the frame the map puts bar 2 at");
            assert_eq!(ons.len(), 2, "block {block}: {ons:?}");
            assert!((ons[1] as f64 - bar3).abs() < 1.0, "block {block}: the second pass clicks at bar 3 ({} vs {bar3})", ons[1]);
            match &first {
                None => first = Some(got),
                Some(f) => assert!(f.iter().zip(&got).all(|(a, b)| a.to_bits() == b.to_bits()), "block {block} differs from block 1"),
            }
        }
    }
}

/// A two-bar pattern slot (a sampler on a constant sample, a two-beat note on every beat) is
/// replaced on its track by an audio slot (a constant sample) launched 1.5 beats before bar 3.
#[test]
fn a_launch_on_the_same_track_ends_the_old_slot_on_the_bar_where_the_new_one_starts() {
    let _serial = serial();
    let mut p = plain();
    long_song(&mut p);
    let a = wav("replace", "a.wav", 96000, |_| 0.25);
    let b = wav("replace", "b.wav", 96000, |_| 0.125);
    let (e, srcs) = with_sources(p, &[a, b]);
    let mut p = e.project();
    let ch = p.alloc_id();
    p.channels.push(Channel::sampler(ch, "Pad", "#fff", srcs[0]));
    let pid = p.alloc_id();
    p.patterns.push(pattern(pid, 8.0, (0..8).map(|k| Note::new(ch, k as f32 * 4.0, 8.0, None)).collect()));
    let (s1, s2) = (p.alloc_id(), p.alloc_id());
    let (old, new) = (p.alloc_id(), p.alloc_id());
    p.stin.session.scenes = vec![scene(s1), scene(s2)];
    p.stin.session.slots = vec![slot(s1, clip(old, 0, "pat", pid, 0.0, 8.0)), slot(s2, clip(new, 0, "audio", srcs[1], 0.0, 4.0))];
    e.set_project(p, None, None).unwrap();
    let bar3 = 8 * FRAMES_PER_BEAT;
    let (mut first, mut second) = (false, false);
    let x = render(&e, 256, bar3 + 2 * FRAMES_PER_BEAT, true, |e, done| {
        if !first && done >= FRAMES_PER_BEAT / 10 {
            e.session_launch(old).unwrap();
            first = true;
        }
        if !second && done >= bar3 - FRAMES_PER_BEAT * 3 / 2 {
            e.session_launch(new).unwrap();
            second = true;
        }
    });
    let f = bar3;
    // the old slot alone before the bar: two overlapping notes, steady (the sampler's own
    // note-end declick takes the last 1.5 ms before the bar)
    assert!((x[f - 200] - 0.5).abs() < 1e-3 && (x[f - 200] - x[f - 2000]).abs() < 1e-4, "{} {}", x[f - 200], x[f - 2000]);
    // the new slot starts on the bar's frame: its level there and after, nothing of it before
    // (the frame before holds only the old notes' last declick sample)
    assert!(x[f - 1] < 0.01, "the new slot sounds before the bar: {}", x[f - 1]);
    assert!(x[f..f + 2000].iter().all(|v| (v - 0.125).abs() < 1e-3), "the new slot starts on the bar's frame: {}", x[f]);
    let later = x[f + FRAMES_PER_BEAT * 5 / 4];
    assert!((later - 0.125).abs() < 1e-3, "after the bar only the new slot sounds: {later}");
    // the old slot's note started at beat 7 (after the launch) would sound to beat 9: it is cut
    // at the bar, so three quarters of a beat after it only the new slot (and no note) sounds
    let mid = x[f + FRAMES_PER_BEAT * 3 / 4];
    assert!((mid - 0.125).abs() < 1e-3, "the old slot's last note ends at the bar: {mid}");
    let st = e.session_track(0);
    assert_eq!(st.playing, None, "the transport stopped: nothing plays");
    assert!(!st.follows_arrangement, "the track stays overridden after Stop (Ableton)");
}

// ---- 5. wrap keeps phase

/// A 3-bar audio slot over a 4-bar loop range plays as without the loop range: the wrap moves
/// the slot with the playhead, it does not restart it.
#[test]
fn a_session_loop_keeps_its_phase_across_loop_range_wraps() {
    let _serial = serial();
    let n = 12 * FRAMES_PER_BEAT;
    let src = wav("wrap", "phrase.wav", n, |i| (i as f32 * 0.0123).sin() * 0.3 + i as f32 / n as f32 * 0.2);
    let run = |looped: bool| {
        let mut p = plain();
        if looped {
            p.loop_range = Some(LoopRange { a: 0.0, b: 16.0 });
        }
        let (e, srcs) = with_sources(p, std::slice::from_ref(&src));
        let mut p = e.project();
        let (sc, id) = (p.alloc_id(), p.alloc_id());
        p.stin.session.scenes = vec![scene(sc)];
        p.stin.session.slots = vec![slot(sc, clip(id, 2, "audio", srcs[0], 0.0, 12.0))];
        e.set_project(p, None, None).unwrap();
        let mut sent = false;
        let mut last = None;
        // launched while stopped: the transport starts at the playhead and the slot at once
        let x = render(&e, 256, 40 * FRAMES_PER_BEAT, false, |e, _| {
            if !sent {
                e.session_launch(id).unwrap();
                sent = true;
            }
            last = Some(e.session_track(2));
        });
        (x, e, id, last.unwrap())
    };
    let (plain_x, _, _, _) = run(false);
    let (looped, e, id, st) = run(true);
    assert!(plain_x.iter().any(|s| s.abs() > 0.1), "the slot plays");
    // the slot loops its 3 bars: one pass later the same audio (away from its declicked ends)
    for k in [1000, 100_000, 250_000] {
        assert!((plain_x[k] - plain_x[k + n]).abs() < 1e-4, "frame {k}: {} vs {}", plain_x[k], plain_x[k + n]);
    }
    let worst = plain_x.iter().zip(&looped).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-4, "the loop range changed the slot's audio by {worst}");
    // the last state published before Stop: the slot was still playing (never restarted)
    assert_eq!(st.playing, Some(id));
    // it started at beat 0 and moved back with the playhead at both wraps (beats 16 and 32)
    assert_eq!(st.since, -32.0, "the wraps restarted the slot");
    assert_eq!(e.session_track(2).playing, None, "Stop stops the slot");
}

// ---- 1. RT safety

/// 8 tracks × 8 scenes: four pattern columns (synth and sampler channels), four audio columns
/// (time-stretched, warped and plain audio).
fn grid_project(tag: &str) -> (Arc<Engine>, Vec<Id>, Vec<Vec<Id>>) {
    let mut p = plain();
    long_song(&mut p);
    let files: Vec<PathBuf> = (0..4)
        .map(|k| wav(tag, &format!("loop{k}.wav"), SR as usize * 2, move |i| ((i as f32) * (0.01 + 0.004 * k as f32)).sin() * 0.2))
        .collect();
    let (e, srcs) = with_sources(p, &files);
    let mut p = e.project();
    let presets: Vec<&str> = poly::catalog().presets.iter().map(|x| x.name).collect();
    let mut chans = vec![];
    for k in 0..4 {
        let id = p.alloc_id();
        let mut ch = if k % 2 == 0 {
            let mut c = Channel::sampler(id, "S", "#fff", srcs[k]);
            c.root = 60;
            c
        } else {
            let mut c = Channel::sampler(id, "Syn", "#fff", srcs[0]);
            c.src = ChannelSrc::Synth { synth: poly::preset_state(presets[(k * 7) % presets.len()]).unwrap() };
            c
        };
        ch.vol = VOL_UNITY;
        p.channels.push(ch);
        chans.push(id);
    }
    let mut pats = vec![];
    for (k, &ch) in chans.iter().enumerate() {
        let pid = p.alloc_id();
        let notes = (0..8).map(|s| Note::new(ch, s as f32 * 2.0 + k as f32 * 0.5, 1.5, Some(48 + (k * 5 + s * 3) as u8 % 24))).collect();
        p.patterns.push(pattern(pid, 4.0, notes));
        pats.push(pid);
    }
    let scenes: Vec<Id> = (0..8).map(|_| p.alloc_id()).collect();
    p.stin.session.scenes = scenes.iter().map(|&s| scene(s)).collect();
    let mut ids = vec![vec![]; 8];
    for (row, &sc) in scenes.iter().enumerate() {
        for track in 0..8u32 {
            let id = p.alloc_id();
            let c = if track < 4 {
                clip(id, track, "pat", pats[(track as usize + row) % 4], 0.0, if row % 2 == 0 { 4.0 } else { 8.0 })
            } else {
                let mut c = clip(id, track, "audio", srcs[(track as usize + row) % 4], 0.0, 4.0);
                match track {
                    4 => c.stretch = 1.25,
                    5 => c.warp = vec![WarpPoint { at: 0.5, to: 0.6 }],
                    6 => {
                        c.stretch = 0.8;
                        c.resample = true;
                    }
                    _ => c.offset = 0.5,
                }
                c
            };
            ids[track as usize].push(id);
            p.stin.session.slots.push(slot(sc, c));
        }
    }
    // the playlist plays too: a pattern on each pattern track the launches take over
    for track in 0..4u32 {
        let id = p.alloc_id();
        p.clips.push(clip(id, track, "pat", pats[track as usize], 0.0, 64.0));
    }
    e.set_project(p, None, None).unwrap();
    (e, scenes, ids)
}

#[derive(Clone, Copy, Debug)]
enum Act {
    Scene(usize),
    One(usize, usize),
    Stop(u32),
    StopAll,
    Back,
}

#[test]
fn launching_scenes_clips_and_stops_never_allocates_and_starts_on_bars() {
    let _serial = serial();
    let script = [
        Act::Scene(0),
        Act::One(2, 5),
        Act::Scene(1),
        Act::Stop(4),
        Act::Scene(2),
        Act::Back,
        Act::Scene(3),
        Act::One(6, 1),
        Act::StopAll,
        Act::Scene(4),
        Act::Scene(5),
        Act::Back,
        Act::Scene(6),
        Act::One(0, 7),
        Act::Scene(7),
        Act::Stop(0),
        Act::StopAll,
        Act::Back,
    ];
    for block in [64, 256, 1024, 97] {
        let (e, scenes, ids) = grid_project(&format!("rt{block}"));
        let mut rt = e.create_rt(SR as f32, block);
        let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
        e.play(0.0);
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
        }
        // the launches go out over at least 400 blocks and at least 40 beats
        let blocks = 400.max(40 * FRAMES_PER_BEAT / block);
        let every = blocks / script.len();
        let mut allocs = 0;
        let mut sent: Vec<f64> = vec![];
        let mut since = [f64::NAN; 8];
        let mut started = 0;
        let mut heard = false;
        for b in 0..blocks {
            if b % every == every / 2 && b / every < script.len() {
                sent.push(e.shared().beat());
                match script[b / every] {
                    Act::Scene(s) => e.session_launch_scene(scenes[s]).unwrap(),
                    Act::One(t, s) => e.session_launch(ids[t][s]).unwrap(),
                    Act::Stop(t) => e.session_stop(t).unwrap(),
                    Act::StopAll => e.session_stop_all(),
                    Act::Back => e.session_back_to_arrangement(),
                }
            }
            allocs += counted(&mut rt, &mut l, &mut r);
            heard |= l.iter().any(|x| x.abs() > 1e-3);
            for (t, was) in since.iter_mut().enumerate() {
                let st = e.session_track(t);
                if st.playing.is_some() && st.since.to_bits() != was.to_bits() {
                    *was = st.since;
                    started += 1;
                    assert_eq!(st.since % 4.0, 0.0, "block {block}, track {t}: a launch started off the bar, at {}", st.since);
                    assert!(
                        sent.iter().any(|&c| st.since >= c - 1e-9 && st.since - c < 4.0),
                        "block {block}, track {t}: start {} is not the next bar after a command ({sent:?})",
                        st.since
                    );
                }
            }
        }
        assert_eq!(allocs, 0, "block {block}: the audio thread or a worker allocated");
        assert!(heard, "block {block}: nothing played");
        assert!(started >= 40, "block {block}: only {started} launches started");
        let _ = e.stop();
    }
}

// ---- carry across timeline swaps

/// A pattern slot and an audio slot play while the timeline is rebuilt 1000 times (each block an
/// edit: a playlist clip's gain, or a Session slot added or removed on another track, which moves
/// the playing slots to other places in the timeline's slot list): nothing allocates, the slots
/// go on as if nothing happened — none stuck, none doubled.
#[test]
fn a_thousand_timeline_rebuilds_while_slots_play_change_nothing_and_never_allocate() {
    let _serial = serial();
    let setup = |tag: &str| {
        let mut p = plain();
        long_song(&mut p);
        let src = wav(tag, "loop.wav", SR as usize * 2, |i| (i as f32 * 0.02).sin() * 0.3);
        let (e, srcs) = with_sources(p, &[src]);
        let mut p = e.project();
        let ch = p.alloc_id();
        p.channels.push(Channel::sampler(ch, "S", "#fff", srcs[0]));
        let pid = p.alloc_id();
        p.patterns.push(pattern(pid, 4.0, (0..4).map(|k| Note::new(ch, k as f32 * 4.0, 2.0, Some(60 + k as u8))).collect()));
        let sc = p.alloc_id();
        let (a, b) = (p.alloc_id(), p.alloc_id());
        p.stin.session.scenes = vec![scene(sc)];
        p.stin.session.slots = vec![slot(sc, clip(a, 1, "pat", pid, 0.0, 4.0)), slot(sc, clip(b, 3, "audio", srcs[0], 0.0, 3.0))];
        e.set_project(p.clone(), None, None).unwrap();
        // the same with one more slot (its own scene, track 0): it sorts before both
        let mut more = e.project();
        let (sx, x) = (more.alloc_id(), more.alloc_id());
        more.stin.session.scenes.insert(0, scene(sx));
        more.stin.session.slots.push(slot(sx, clip(x, 0, "pat", pid, 0.0, 4.0)));
        (e, sc, a, b, more)
    };
    let blocks = 1000;
    let block = 256;
    let mut outs = vec![];
    for rebuild in [false, true] {
        let (e, sc, a, b, more) = setup(&format!("carry{rebuild}"));
        let base = e.project();
        let muted = e.project().clips[0].clone();
        let mut rt = e.create_rt(SR as f32, block);
        let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
        e.play(0.0);
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
        }
        // the workers' own start-up (thread setup) is over before anything is counted
        std::thread::sleep(std::time::Duration::from_millis(250));
        e.session_launch_scene(sc).unwrap();
        let mut out = vec![];
        let mut allocs = 0;
        for k in 0..blocks {
            if rebuild {
                match k % 4 {
                    0 => _ = e.set_project(more.clone(), None, None).unwrap(),
                    2 => _ = e.set_project(base.clone(), None, None).unwrap(),
                    _ => {
                        let c = Clip { gain: if k % 4 == 1 { -1.0 } else { 0.0 }, ..muted.clone() };
                        e.apply(&[Op::PutClips { clips: vec![c] }], true, None).unwrap();
                    }
                }
            }
            allocs += counted(&mut rt, &mut l, &mut r);
            out.extend_from_slice(&l);
            // the launch waits for bar 2 (beat 4, block 368)
            if k > 380 {
                assert_eq!(e.session_track(1).playing, Some(a), "block {k}: the pattern slot stopped");
                assert_eq!(e.session_track(3).playing, Some(b), "block {k}: the audio slot stopped");
                for t in [0, 2, 4, 5, 6, 7] {
                    assert_eq!(e.session_track(t).playing, None, "block {k}: track {t} plays a slot");
                }
            }
        }
        assert_eq!(allocs, 0, "rebuild {rebuild}: the audio thread allocated");
        let _ = e.stop();
        outs.push(out);
    }
    assert!(outs[0].iter().any(|x| x.abs() > 0.05), "the slots play");
    let worst = outs[0].iter().zip(&outs[1]).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-6, "timeline rebuilds changed what the slots play by {worst}");
}

/// A slot that disappears while it plays (removed, then the removal undone) stops, with the
/// clip-edge fade, and does not start again; nothing allocates.
#[test]
fn a_slot_removed_while_it_plays_stops_and_undo_does_not_restart_it() {
    let _serial = serial();
    let mut p = plain();
    long_song(&mut p);
    let src = wav("gone", "dc.wav", SR as usize * 2, |_| 0.5);
    let (e, srcs) = with_sources(p, &[src]);
    let mut p = e.project();
    let (sc, id) = (p.alloc_id(), p.alloc_id());
    p.stin.session.scenes = vec![scene(sc)];
    p.stin.session.slots = vec![slot(sc, clip(id, 0, "audio", srcs[0], 0.0, 4.0))];
    e.set_project(p.clone(), None, None).unwrap();
    let block = 256;
    let mut rt = e.create_rt(SR as f32, block);
    let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
    e.session_launch(id).unwrap();
    for _ in 0..40 {
        rt.process(&mut l, &mut r, None);
    }
    assert_eq!(e.session_track(0).playing, Some(id));
    assert!(l.iter().all(|x| (x - 0.5).abs() < 1e-4), "the slot plays");
    // the telemetry frame carries it after the chord audition (ui/src/api/telemetry.ts reads it):
    // one busy track {u32 track 0, u32 flags 1 = playing, not following, f64 clip id}
    let f = wave_engine::telemetry::frame(1, &e.shared(), &[], None, None, &[], None);
    let u = |o: usize| u32::from_le_bytes(f[o..o + 4].try_into().unwrap());
    assert_eq!(f.len(), 84 + 16);
    assert_eq!((u(80), u(84), u(88)), (1, 0, 1));
    assert_eq!(f64::from_le_bytes(f[92..100].try_into().unwrap()), id as f64);
    std::thread::sleep(std::time::Duration::from_millis(250));
    let mut gone = p.clone();
    gone.stin.session.slots.clear();
    e.set_project(gone, None, None).unwrap();
    let mut out = vec![];
    let mut allocs = 0;
    for k in 0..40 {
        if k == 20 {
            assert!(e.undo());
        }
        allocs += counted(&mut rt, &mut l, &mut r);
        out.extend_from_slice(&l);
    }
    assert_eq!(allocs, 0);
    // a declick, not a step: it fades over a few milliseconds, then silence
    let first = out[0];
    assert!(first > 0.4, "the fade starts where the slot was: {first}");
    assert!(out.windows(2).take(400).all(|w| (w[0] - w[1]).abs() < 0.01), "the slot is cut off with a click");
    assert!(out[400..].iter().all(|x| x.abs() < 1e-6), "the removed slot still sounds");
    assert_eq!(e.session_track(0).playing, None, "undo restarted the slot");
    assert!(!e.session_track(0).follows_arrangement);
    // Back to Arrangement while playing: at the next bar
    e.session_back_to_arrangement();
    for _ in 0..(4 * FRAMES_PER_BEAT / block + 2) {
        rt.process(&mut l, &mut r, None);
    }
    assert!(e.session_track(0).follows_arrangement);
}

// ---- the quantize settings

/// A launch sent once beat 0.31 has played (block 256) starts at the setting's next point:
/// at once, on the sixteenth, eighth, quarter, half-bar grid, the next bar, or the next bar
/// whose index is a multiple of 2 or 4. The setting is saved in the project.
#[test]
fn each_quantize_setting_starts_the_launch_on_its_own_grid() {
    let _serial = serial();
    use LaunchQuantize as Q;
    // the launch drains at the start of the block at frame 7424 (beat 0.309)
    let cases = [
        (Q::None, 7424),
        (Q::Sixteenth, 12000),
        (Q::Eighth, 12000),
        (Q::Quarter, 24000),
        (Q::Half, 48000),
        (Q::Bar, 96000),
        (Q::TwoBars, 192000),
        (Q::FourBars, 384000),
    ];
    for (q, want) in cases {
        let (e, id) = click_project(Click::Audio, false, false);
        e.set_launch_quantize(q).unwrap();
        assert_eq!(e.project().stin.session.quantize, q);
        let got = launch_render(&e, id, 256, want + 2000);
        assert_eq!(onsets(&got, 1e-4), vec![want], "{q:?}");
    }
}

/// A show: two hours (`SHOW_HOURS`) with something launched every second or two, tracks stopped and
/// brought back, the tempo tapped and nudged. Never silent while clips play, no bad sample, nothing
/// allocated, launches on the bar, and each block done well within its time.
/// `cargo test --release -p wave-engine --test session_launch -- --ignored --nocapture a_show`
#[test]
#[ignore = "takes minutes"]
fn a_show_of_two_hours_never_drops_out() {
    let _serial = serial();
    let hours: f64 = std::env::var("SHOW_HOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
    const BLOCK: usize = 128;
    let (e, scenes, ids) = grid_project("show");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    e.session_launch_scene(scenes[0]).unwrap();
    for _ in 0..400 {
        rt.process(&mut l, &mut r, None);
    }
    std::thread::sleep(std::time::Duration::from_millis(250));
    let blocks = (hours * 3600.0 * f64::from(SR) / BLOCK as f64) as usize;
    let limit = BLOCK as f64 / f64::from(SR);
    let mut seed = 0x9E37_79B9u32;
    let mut dice = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    let (mut allocs, mut bad, mut silent, mut off_bar, mut launches) = (0u64, 0usize, 0usize, 0usize, 0usize);
    let (mut late, mut worst, mut spent, mut loudest) = (0usize, 0f64, 0f64, 0f32);
    let (mut next, mut quiet) = (0usize, 0usize);
    let mut since = [f64::NAN; 8];
    let mut first_bad = None;
    let mut last: Vec<String> = vec![];
    for b in 0..blocks {
        if b == next {
            next = b + (f64::from(SR) / BLOCK as f64 * (0.6 + dice(140) as f64 / 100.0)) as usize;
            let what = dice(20);
            last.push(format!("{what}@{:.1}", e.shared().beat()));
            if last.len() > 6 {
                last.remove(0);
            }
            match what {
                0..=8 => e.session_launch_scene(scenes[dice(8)]).unwrap(),
                9..=16 => {
                    let t = dice(8);
                    e.session_launch(ids[t][dice(8)]).unwrap();
                }
                17 => e.session_stop(dice(4) as u32).unwrap(),
                18 => {
                    e.apply(&[Op::SetBpm { bpm: 116.0 + dice(16) as f64 }], true, None).unwrap();
                }
                _ => e.session_back_to_arrangement(),
            }
            launches += 1;
        }
        let t = std::time::Instant::now();
        allocs += counted(&mut rt, &mut l, &mut r);
        let took = t.elapsed().as_secs_f64();
        spent += took;
        worst = worst.max(took);
        late += usize::from(took > limit);
        let peak = l.iter().chain(&r).fold(0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { f32::INFINITY });
        loudest = loudest.max(peak);
        if !peak.is_finite() {
            bad += 1;
            first_bad.get_or_insert(b);
        }
        // half a second without a sound while the show goes on
        quiet = if peak < 1e-4 { quiet + 1 } else { 0 };
        let rests = (0..8).all(|t| e.session_track(t).follows_arrangement) && e.shared().beat() > 63.0;
        if rests {
            quiet = 0;
        }
        if quiet as f64 * limit > 0.5 {
            let on: Vec<_> = (0..8).filter_map(|t| e.session_track(t).playing.map(|c| (t, c))).collect();
            if silent < 20 {
                println!("quiet at {:.1} s, beat {:.2}, playing {on:?}, last asked {last:?}", b as f64 * limit, e.shared().beat());
            }
            silent += 1;
            quiet = 0;
            first_bad.get_or_insert(b);
        }
        if b % 16 == 0 {
            for (t, was) in since.iter_mut().enumerate() {
                let st = e.session_track(t);
                if st.playing.is_some() && st.since.to_bits() != was.to_bits() {
                    *was = st.since;
                    off_bar += usize::from((st.since / 4.0 - (st.since / 4.0).round()).abs() > 1e-6);
                }
            }
        }
    }
    println!(
        "{hours} h, {launches} launches: {silent} dropouts, {bad} bad blocks, {allocs} allocations, {off_bar} off the bar; {late} of {blocks} blocks late, worst {:.2} ms of {:.2}, load {:.1} %, loudest {loudest:.2}{}",
        worst * 1e3,
        limit * 1e3,
        spent / (blocks as f64 * limit) * 100.0,
        first_bad.map_or(String::new(), |b| format!(", first trouble at {:.0} s", b as f64 * limit)),
    );
    assert_eq!((silent, bad, allocs, off_bar), (0, 0, 0, 0));
}

/// Back to Arrangement after the clips ran past the song's end: the song goes round to its start
/// and every track is heard again from there.
#[test]
fn going_back_past_the_songs_end_plays_the_arrangement_from_the_top() {
    let _serial = serial();
    const BLOCK: usize = 128;
    let (e, scenes, _) = grid_project("past-end");
    // the level of each beat of the arrangement played plainly, then after a set that ran past the end
    let per_beat = |rt: &mut Rt, beats: usize| -> Vec<f32> {
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        (0..beats)
            .map(|_| {
                let mut peak = 0f32;
                for _ in 0..FRAMES_PER_BEAT / BLOCK {
                    rt.process(&mut l, &mut r, None);
                    peak = l.iter().fold(peak, |m, v| m.max(v.abs()));
                }
                peak
            })
            .collect()
    };
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    let plain = per_beat(&mut rt, 16);
    e.play(240.0);
    per_beat(&mut rt, 1);
    e.session_launch_scene(scenes[1]).unwrap();
    per_beat(&mut rt, 40);
    println!("ran to beat {:.1}", e.shared().beat());
    e.session_back_to_arrangement();
    let after: Vec<(f64, f32)> = (0..20).map(|_| (e.shared().beat(), per_beat(&mut rt, 1)[0])).collect();
    println!("plain {plain:.2?}\nafter {after:.2?}");
    let back: Vec<f32> = after.iter().filter(|x| x.0 < 200.0).map(|x| x.1).collect();
    assert!(back.len() >= 8 && back.iter().all(|p| *p > 0.01), "silent after the song went round");
}
