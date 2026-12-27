//! Controller lanes end to end through the studio: CC moves played on a MIDI controller while
//! recording land as a controller lane of the armed channel (thinned), play back into a Chop
//! Multi's `cutoff_oncc74` as they sounded live, bounce exactly as they play (a bounce that
//! starts after the lane starts at the lane's last value, not the default), save and open, undo
//! as one step, overdub a pattern loop pass by pass, and never allocate on the audio thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;

use wave_engine::dsp::suite::chop::params as cp;
use wave_engine::midi::MidiMsg;
use wave_engine::*;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

fn note_alloc() {
    let _ = ARMED.try_with(|a| {
        if a.get() {
            ALLOCS.with(|n| n.set(n.get() + 1));
        }
    });
}

struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note_alloc();
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note_alloc();
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note_alloc();
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const SR: u32 = 48_000;
const BLOCK: usize = 256;
const CH: Id = 9200;
const NOTES: Id = 9300;
/// 120 BPM: a beat is half a second.
const SPB: f64 = 0.5;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stin-cc-lanes-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn frames(beats: f64) -> usize {
    (beats * SPB * f64::from(SR)) as usize
}

/// A Chop Multi channel whose low-pass opens with CC 74 (named "Bright" by the map), playing a
/// short C4 on every beat for 16 beats from track 0; track 1 is armed and the keyboard plays the
/// channel.
fn studio(tag: &str) -> (Arc<Engine>, PathBuf) {
    let d = dir(tag);
    let path = d.join("bright.wav");
    let data: Vec<f32> = (0..96_000)
        .flat_map(|n| {
            let t = n as f32 / 48_000.0;
            let y = 0.25 * (std::f32::consts::TAU * 261.63 * t).sin() + 0.25 * (std::f32::consts::TAU * 3000.0 * t).sin();
            [y, y]
        })
        .collect();
    wave_engine::sources::write_wav(&path, &data, 48_000).unwrap();
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    assert!(p.tracks.len() >= 2);
    p.tracks[1].arm = true;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (ids, _, errs) = e.import_audio(&[path], None).unwrap();
    assert!(errs.is_empty());
    let src = ids[0];
    let chop = ChopState {
        params: [(cp::params()[cp::MODE].id.to_string(), cp::MODE_MULTI as f64)].into_iter().collect(),
        multi: Some(Box::new(ChopMulti {
            sfz: format!(
                "<control> label_cc74=Bright\n<region> sample=src{src} pitch_keycenter=60 ampeg_release=0.03 \
                 fil_type=lpf_2p cutoff=250 cutoff_oncc74=6000\n"
            ),
            ..Default::default()
        })),
        ..Default::default()
    };
    let mut c = Channel::sampler(CH, "Bright", "#ffd3e6", src);
    c.root = 60;
    if let ChannelSrc::Sample { chop: slot, .. } = &mut c.src {
        *slot = Some(chop);
    }
    let pat = Pattern {
        id: NOTES,
        name: "Notes".into(),
        color: "#e0a3da".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: (0..16).map(|i| Note::new(CH, 4.0 * i as f32, 2.0, Some(60))).collect(),
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = clip(NOTES + 1, 0, NOTES, 0.0, 16.0);
    e.apply(
        &[Op::PutChannel { channel: c, index: None }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip] }],
        false,
        None,
    )
    .unwrap();
    (e, d)
}

fn clip(id: Id, track: u32, source: Id, start: f64, len: f64) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track,
        start,
        len,
        offset: 0.0,
        kind: ClipKind::Pat,
        source,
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
    }
}

/// The knob: up from 0 to 127 over beats 1..5, down to 30 by beat 7, then still.
fn knob(beat: f64) -> u8 {
    if beat < 1.0 {
        0
    } else if beat < 5.0 {
        ((beat - 1.0) / 4.0 * 127.0).round() as u8
    } else if beat < 7.0 {
        (127.0 - (beat - 5.0) / 2.0 * 97.0).round() as u8
    } else {
        30
    }
}

/// `n` frames of the audio thread, block by block (interleaved stereo); before each block,
/// `before(beat at its start)`.
fn run(rt: &mut Rt, n: usize, mut before: impl FnMut(f64)) -> Vec<f32> {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(2 * n);
    let mut done = 0;
    while done < n {
        let k = BLOCK.min(n - done);
        before(done as f64 / f64::from(SR) / SPB);
        rt.process(&mut l[..k], &mut r[..k], None);
        for i in 0..k {
            out.push(l[i]);
            out.push(r[i]);
        }
        done += k;
    }
    out
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// RMS of the difference relative to the RMS of `a`.
fn rel(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    let d: Vec<f32> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    rms(&d) / rms(a).max(1e-12)
}

/// Interleaved frames of beats `[a, b)` of a render that starts at beat `from`.
fn span(x: &[f32], from: f64, a: f64, b: f64) -> &[f32] {
    &x[2 * frames(a - from)..2 * frames(b - from)]
}

/// Records the knob live over 12 beats (the notes playing from their clip) and returns what was heard.
fn record_live(e: &Engine) -> Vec<f32> {
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(CH), true);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let mut last = 255u8;
    let out = run(&mut rt, frames(12.0), |beat| {
        let v = knob(beat);
        if v != last {
            e.midi_event(MidiMsg::Controller { ch: 0, cc: 74, value: v });
            last = v;
        }
    });
    let _ = e.stop();
    e.set_transport(None, None, Some(false), None);
    out
}

fn play_back(e: &Engine, from: f64, beats: f64) -> Vec<f32> {
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(from);
    let out = run(&mut rt, frames(beats), |_| {});
    let _ = e.stop();
    out
}

#[test]
fn a_recorded_knob_plays_and_bounces_as_it_sounded_saves_opens_and_undoes() {
    let (e, d) = studio("main");
    let dull = e.render(0.0, 12.0, 0.0, SR).unwrap();
    let live = record_live(&e);
    // the take: a clip on the armed track whose pattern holds the channel's CC 74 lane
    let p = e.project();
    let take = p.clips.iter().find(|c| c.track == 1 && c.kind == ClipKind::Pat).expect("the take's clip");
    assert_eq!((take.start, take.len), (0.0, 8.0), "the bars the knob moved in");
    let pat = p.patterns.iter().find(|x| x.id == take.source).unwrap();
    assert!(pat.notes.is_empty(), "knob moves alone");
    let lane = pat.cc_lane(CH, 74).expect("a CC 74 lane of the played channel");
    let moves = (1..frames(7.0) / BLOCK)
        .filter(|k| knob((k * BLOCK) as f64 / f64::from(SR) / SPB) != knob(((k - 1) * BLOCK) as f64 / f64::from(SR) / SPB))
        .count();
    assert!(lane.points.len() * 4 < moves, "thinned: {} points for {moves} moves", lane.points.len());
    for b in [1.5, 3.0, 4.9, 6.0, 7.5] {
        let v = lane.value_at(b).unwrap() * 127.0;
        assert!((v - f32::from(knob(b))).abs() <= 1.5, "beat {b}: {v} for {}", knob(b));
    }
    // played back, it sounds as it did live (and not as the default does)
    // (from beat 1: the first beat of any start fades in from the stop, lanes or not)
    let back = play_back(&e, 0.0, 12.0);
    let (err, off) =
        (rel(span(&live, 0.0, 1.0, 12.0), span(&back, 0.0, 1.0, 12.0)), rel(span(&live, 0.0, 1.0, 12.0), span(&dull, 0.0, 1.0, 12.0)));
    eprintln!("playback vs live {err:.5}, default vs live {off:.5}");
    assert!(off > 0.3, "the knob is heard: {off}");
    assert!(err < 0.015, "playback matches the live take: {err}");
    // the bounce is the playback
    let bounce = e.render(0.0, 12.0, 0.0, SR).unwrap();
    let b_err = rel(span(&back, 0.0, 1.0, 12.0), span(&bounce, 0.0, 1.0, 12.0));
    eprintln!("bounce vs playback {b_err:.6}");
    assert!(b_err < 1e-3, "bounce equals playback: {b_err}");
    // a bounce from beat 10 (after the lane's clip) starts at the knob's last value, as playing on does
    let late = e.render(10.0, 12.0, 0.0, SR).unwrap();
    let (l_err, l_off) =
        (rel(span(&back, 0.0, 11.0, 11.5), span(&late, 10.0, 11.0, 11.5)), rel(span(&back, 0.0, 11.0, 11.5), span(&dull, 0.0, 11.0, 11.5)));
    eprintln!("late bounce vs playback {l_err:.6} (default {l_off:.4})");
    assert!(l_off > 0.1 && l_err < 1e-3, "chased: {l_err} (the default is {l_off} off)");
    // and from inside the sweep
    let mid = e.render(3.0, 6.0, 0.0, SR).unwrap();
    let m_err = rel(span(&back, 0.0, 4.0, 5.5), span(&mid, 3.0, 4.0, 5.5));
    eprintln!("mid bounce vs playback {m_err:.6}");
    assert!(m_err < 1e-3, "from inside the lane: {m_err}");
    // the take is one undo step: the song sounds as it did before; redo brings it back
    assert!(e.undo());
    assert!(e.project().clips.iter().all(|c| c.track != 1));
    let undone = e.render(0.0, 12.0, 0.0, SR).unwrap();
    assert!(rel(&dull, &undone) < 1e-6, "undo takes the lane back");
    assert!(e.redo());
    // saved and opened: the same lane, the same sound
    let f = d.join("song.synkopa");
    e.save(&f).unwrap();
    e.open(&f).unwrap();
    let again = e.project();
    assert_eq!(again.patterns.iter().find(|x| x.id == take.source).unwrap().cc_lane(CH, 74), Some(lane));
    let reopened = e.render(0.0, 12.0, 0.0, SR).unwrap();
    assert!(rel(&bounce, &reopened) < 1e-6, "the same after save and open");
}

#[test]
fn a_drawn_lane_plays_in_the_pattern_loop_and_old_songs_sound_the_same() {
    let (e, _d) = studio("drawn");
    let plain = e.render(0.0, 8.0, 0.0, SR).unwrap();
    // a lane added to the notes' own pattern (as the Piano roll draws it): wide open on beats 4..8
    let mut pat = e.project().patterns.iter().find(|x| x.id == NOTES).unwrap().clone();
    pat.cc = vec![CcLane {
        ch: CH,
        cc: 74,
        points: vec![AutoPoint::at(0.0, 0.0), AutoPoint { t: 4.0, v: 1.0, tension: 0.0, shape: CurveShape::Hold }],
    }];
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    let open = e.render(0.0, 8.0, 0.0, SR).unwrap();
    assert!(rel(span(&plain, 0.0, 0.0, 3.5), span(&open, 0.0, 0.0, 3.5)) < 1e-6, "at 0 the lane sends what nobody turned: the same");
    assert!(rel(span(&plain, 0.0, 4.0, 7.5), span(&open, 0.0, 4.0, 7.5)) > 0.3, "from beat 4 the filter is open");
    // the pattern loop (PAT mode) plays it too
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.pattern_play(Some(NOTES), 0.0, None).unwrap();
    let looped = run(&mut rt, frames(8.0), |_| {});
    e.pattern_play(None, 0.0, None).unwrap();
    // (PAT mode's own note timing may sit a sample off the song's: compare level and highs)
    let high = |x: &[f32]| {
        let d: Vec<f32> = x.chunks(2).collect::<Vec<_>>().windows(2).map(|w| w[1][0] - w[0][0]).collect();
        rms(&d)
    };
    for (a, b) in [(1.0, 3.5), (4.0, 7.5)] {
        let (s, l) = (span(&open, 0.0, a, b), span(&looped, 0.0, a, b));
        assert!(
            (rms(l) / rms(s) - 1.0).abs() < 0.01 && (high(l) / high(s) - 1.0).abs() < 0.02,
            "PAT mode plays the lane as the song does ({a}..{b})"
        );
    }
    // a refused lane: a CC that may not have one, a missing channel
    let mut bad = e.project().patterns.iter().find(|x| x.id == NOTES).unwrap().clone();
    bad.cc[0].cc = 64;
    assert!(e.apply(&[Op::PutPattern { pattern: bad.clone() }], false, None).is_err());
    bad.cc[0] = CcLane { ch: 77, cc: 74, points: vec![AutoPoint::at(0.0, 0.5)] };
    assert!(e.apply(&[Op::PutPattern { pattern: bad }], false, None).is_err());
    // removing the channel takes its lanes
    e.apply(&[Op::RemoveChannel { id: CH }], false, None).unwrap();
    assert!(e.project().patterns.iter().all(|p| p.cc.is_empty()));
}

#[test]
fn a_pattern_take_overdubs_the_loop_where_the_knob_moved() {
    let (e, _d) = studio("pat");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(CH), true);
    e.set_transport(None, Some(false), Some(true), None);
    // a 4-beat loop range over the 16-beat pattern; the knob moves on the second pass only
    e.pattern_play(Some(NOTES), 0.0, Some((0.0, 4.0))).unwrap();
    let mut last = 255u8;
    run(&mut rt, frames(8.0), |beat| {
        if !(5.0..7.0).contains(&beat) {
            return;
        }
        let v = (((beat - 5.0) / 2.0) * 127.0).round() as u8;
        if v != last {
            e.midi_event(MidiMsg::Controller { ch: 0, cc: 74, value: v });
            last = v;
        }
    });
    e.pattern_play(None, 0.0, None).unwrap();
    let p = e.project();
    assert!(p.clips.iter().all(|c| c.track != 1), "PAT mode records into the pattern");
    let pat = p.patterns.iter().find(|x| x.id == NOTES).unwrap();
    let lane = pat.cc_lane(CH, 74).expect("the lane");
    let first = lane.points.first().unwrap().t;
    let last_t = lane.points.last().unwrap().t;
    assert!((first - 1.0).abs() < 0.05 && (last_t - 3.0).abs() < 0.05, "folded into the loop: {first}..{last_t}");
    assert!((lane.value_at(2.0).unwrap() - 0.5).abs() < 0.02);
    assert_eq!(pat.len, 16.0, "the pattern keeps its length");
    assert!(e.undo());
    assert!(e.project().patterns.iter().find(|x| x.id == NOTES).unwrap().cc.is_empty());
}

#[test]
fn playing_lanes_never_allocates_on_the_audio_thread() {
    let (e, _d) = studio("alloc");
    let mut pat = e.project().patterns.iter().find(|x| x.id == NOTES).unwrap().clone();
    pat.cc = (0..4)
        .map(|k| CcLane {
            ch: CH,
            cc: 70 + k,
            points: (0..64).map(|i| AutoPoint::at(f64::from(i) * 0.25, ((i * 7 + k as i32) % 128) as f32 / 127.0)).collect(),
        })
        .collect();
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(2.0);
    run(&mut rt, frames(1.0), |_| {});
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    ALLOCS.with(|n| n.set(0));
    ARMED.with(|a| a.set(true));
    for _ in 0..frames(6.0) / BLOCK {
        rt.process(&mut l, &mut r, None);
    }
    ARMED.with(|a| a.set(false));
    let n = ALLOCS.with(|n| n.get());
    let _ = e.stop();
    assert_eq!(n, 0, "the audio thread allocated {n} times");
}
