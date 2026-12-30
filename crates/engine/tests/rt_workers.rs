//! Multi-core playback: a stream whose synth instances and insert chains run on worker
//! threads sounds exactly like a single-threaded one, and neither the audio thread nor the
//! workers allocate while it plays.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::*;

// ---- allocation counter: the test thread (the "callback") and the pool's `wave-audio-*` threads
static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicU64 = AtomicU64::new(0);
/// The tests of this file take turns: they share the counter.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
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

const SR: f32 = 48000.0;
const BLOCK: usize = 256;

/// 8 synth channels on 8 inserts with effect chains, plus the master chain.
fn project() -> Project {
    let mut p = Project::routed();
    let presets: Vec<&str> = poly::catalog().presets.iter().map(|x| x.name).collect();
    let chains: [&[FxKind]; 4] =
        [&[FxKind::Eq, FxKind::Comp], &[FxKind::Sat, FxKind::Delay], &[FxKind::Chorus, FxKind::Reverb], &[FxKind::Eq, FxKind::Limit]];
    while p.inserts.len() < 9 {
        let id = p.alloc_id();
        p.inserts.push(Insert {
            id,
            name: format!("Bus {id}"),
            color: "#e0a3da".into(),
            vol: VOL_UNITY,
            pan: 0.0,
            width: 1.0,
            muted: false,
            solo: false,
            fx: vec![],
            sends: vec![],
            master: true,
            eq: Default::default(),
        });
    }
    for k in 1..9 {
        let fx: Vec<Fx> = chains[k % 4].iter().map(|kind| new_fx(p.alloc_id(), *kind, p.bpm)).collect();
        p.inserts[k].fx = fx;
    }
    // one insert's effects in an effect rack, a slow chain beside a fast one
    let mut rack = new_fx(p.alloc_id(), FxKind::Rack, p.bpm);
    let mut slow = new_fx(p.alloc_id(), FxKind::Sat, p.bpm);
    slow.params.insert("hq".into(), 1.0);
    let ids = [p.alloc_id(), p.alloc_id()];
    let chain = |id, fx| wave_engine::rack::FxChain { id, name: String::new(), vol: VOL_UNITY, pan: 0.2, muted: false, fx };
    rack.rack = Some(wave_engine::rack::FxRack {
        chains: vec![chain(ids[0], std::mem::take(&mut p.inserts[2].fx)), chain(ids[1], vec![slow])],
        ..Default::default()
    });
    p.inserts[2].fx = vec![rack];
    let mut notes = vec![];
    for k in 0..8 {
        let id = p.alloc_id();
        let name = presets[(k * 5) % presets.len()];
        p.channels.push(Channel {
            func: Default::default(),
            midi_out: None,
            frozen: false,
            id,
            name: name.into(),
            color: "#9b7cf8".into(),
            src: ChannelSrc::Synth { synth: poly::preset_state(name).unwrap() },
            vol: VOL_UNITY,
            pan: (k as f32 - 3.5) / 4.0,
            mute: false,
            solo: false,
            insert: Some(p.inserts[1 + k].id),
            root: 60,
            group: None,
            harmony_of: None,
        });
        for s in 0..8 {
            notes.push(Note::new(id, (s * 4) as f32, 3.0, Some(48 + ((k * 3 + s * 5) % 24) as u8)));
        }
    }
    let pid = p.alloc_id();
    p.patterns = vec![Pattern {
        id: pid,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    let cid = p.alloc_id();
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: cid,
        track: 0,
        start: 0.0,
        len: 8.0,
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
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: 60,
        group: None,
    }];
    p
}

/// Plays the project from the start for `blocks` blocks on a stream with `workers` threads.
fn play(workers: usize, blocks: usize, count: bool) -> (Vec<f32>, u64, usize) {
    play_project(project(), workers, blocks, count)
}

fn play_project(project: Project, workers: usize, blocks: usize, count: bool) -> (Vec<f32>, u64, usize) {
    let e = Engine::new(project, Arc::new(NoPlugins));
    e.set_render_workers(workers);
    let mut rt = e.create_rt(SR, BLOCK);
    let pool_threads = rt.workers();
    e.play(0.0);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    // the first blocks take in the graph and the instances (and may warm up lazily)
    for _ in 0..8 {
        rt.process(&mut l, &mut r, None);
    }
    // the pool's threads allocate while they start (Windows converts the thread name for
    // SetThreadDescription): on a busy machine that can happen after the warm-up blocks, so
    // give them time to start and warm up again before anything is counted
    std::thread::sleep(std::time::Duration::from_millis(250));
    for _ in 0..8 {
        rt.process(&mut l, &mut r, None);
    }
    let mut out = Vec::with_capacity(blocks * BLOCK * 2);
    let mut allocs = 0;
    for _ in 0..blocks {
        if count {
            ALLOCS.store(0, SeqCst);
            ARMED.with(|a| a.set(true));
            COUNTING.store(true, SeqCst);
        }
        rt.process(&mut l, &mut r, None);
        if count {
            COUNTING.store(false, SeqCst);
            ARMED.with(|a| a.set(false));
            allocs += ALLOCS.load(SeqCst);
        }
        out.extend_from_slice(&l);
        out.extend_from_slice(&r);
    }
    let _ = e.stop();
    (out, allocs, pool_threads)
}

#[test]
fn workers_sound_exactly_like_one_thread() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let blocks = (SR as usize * 4) / BLOCK; // 4 s: notes start, sustain, release, effect tails
    let (one, _, t1) = play(1, blocks, false);
    let (many, _, t4) = play(4, blocks, false);
    assert_eq!(t1, 0);
    assert_eq!(t4, 3);
    assert!(one.iter().any(|x| x.abs() > 1e-3), "the project is silent");
    let diff = one.iter().zip(&many).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    assert_eq!(diff, 0, "{diff} samples differ between 1 and 4 threads");
}

#[test]
fn workers_do_not_allocate_while_playing() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, allocs, threads) = play(4, 400, true);
    assert_eq!(threads, 3);
    assert_eq!(allocs, 0, "the audio thread or a worker allocated");
}

/// Native Full Vertex is hosted through PlugBank, rather than the legacy poly bank.
/// This fixture exercises the new native-only parallel path with actual factory DSP,
/// shaped notes, panned channels, insert chains and tails.
#[test]
fn full_vertex_workers_match_serial_and_do_not_allocate() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    use wave_engine::dsp::suite::vstudio;
    let mut p = project();
    let indices: Vec<_> =
        p.channels.iter().enumerate().filter(|(_, ch)| vstudio::synth_state(ch).is_some()).map(|(i, _)| i).take(4).collect();
    assert_eq!(indices.len(), 4);
    // Two Vertex instances sum on the same insert, verifying deterministic addition order.
    p.channels[indices[1]].insert = p.channels[indices[0]].insert;
    let mut native_ids = Vec::new();
    for (i, ix) in indices.into_iter().enumerate() {
        let ch = &mut p.channels[ix];
        let synth = vstudio::synth_state_mut(ch).unwrap();
        let mut v = VertexState::default();
        assert!(vstudio::load_preset(&mut v, i + 1));
        synth.vertex = Some(v);
        assert!(vstudio::full(ch).is_some());
        native_ids.push(ch.id);
    }
    // The audible mix must come from actual Full instruments, not legacy/sample channels.
    for pat in &mut p.patterns {
        pat.notes.retain(|n| native_ids.contains(&n.ch));
    }
    let blocks = 400;
    let (one, _, t1) = play_project(p.clone(), 1, blocks, false);
    let (many, allocs, t4) = play_project(p, 4, blocks, true);
    assert_eq!(t1, 0);
    assert_eq!(t4, 3);
    assert!(one.iter().all(|x| x.is_finite()));
    assert!(one.iter().any(|x| x.abs() > 1e-3), "the project is silent");
    let diff = one.iter().zip(&many).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    assert_eq!(diff, 0, "{diff} samples differ between serial and parallel Full Vertex");
    assert_eq!(allocs, 0, "the callback or a native Vertex worker allocated");
}

/// Starting and stopping the live transport during an offline export changes only its
/// scheduling budget, not the sample count, values, routing or effect tails.
#[test]
fn offline_export_matches_when_live_transport_starts_mid_render() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let e = Engine::new(project(), Arc::new(NoPlugins));
    e.set_render_workers(1);
    let serial = e.render(0.0, 2.0, 0.0, SR as u32).unwrap();
    e.set_render_workers(4);
    let parallel = e.render(0.0, 2.0, 0.0, SR as u32).unwrap();
    let _rt = e.create_rt(SR, BLOCK); // isolated runtime, no device and no mic
    let mut stage = 0;
    let mixed = e
        .render_export_with(None, 0.0, 2.0, RenderTail::Seconds(0.0), SR as u32, &AtomicBool::new(false), &mut |progress| {
            if let RenderProgress::Rendering { done, total, .. } = progress {
                if stage == 0 && done >= total / 4 {
                    e.play(0.0);
                    stage = 1;
                } else if stage == 1 && done >= 3 * total / 4 {
                    e.stop().unwrap();
                    stage = 2;
                }
            }
        })
        .unwrap();
    assert_eq!(stage, 2);
    assert!(serial.iter().any(|x| x.abs() > 1e-3));
    assert_eq!(serial.len(), parallel.len());
    assert_eq!(serial.len(), mixed.len());
    assert!(serial.iter().zip(&parallel).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert!(serial.iter().zip(&mixed).all(|(a, b)| a.to_bits() == b.to_bits()));
}

/// A key held on a rack of 16 channels, each with Scale, Chord and the arpeggiator on.
#[test]
fn live_scale_chord_and_arpeggio_do_not_allocate() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    use wave_engine::rack::{Macros, RackChain, RackMode, RackState};
    let mut p = project();
    p.clips.clear();
    p.key = Some(0);
    p.scale = 2;
    let func = ChanFunc {
        scale: ScaleFx { on: true, ..ScaleFx::default() },
        chord: ChordFx { on: true, ..ChordFx::default() },
        arp: Arp { mode: 1, rate: 7, range: 4, gate: 0.5 },
        ..ChanFunc::default()
    };
    let mut chains = vec![];
    for k in 0..16 {
        let id = p.alloc_id();
        let synth = poly::preset_state(poly::catalog().presets[k].name).unwrap();
        let mut ch = Channel::new(id, "S", "#9b7cf8", ChannelSrc::Synth { synth });
        ch.func = func;
        p.channels.push(ch);
        chains.push(RackChain::new(id));
    }
    let rack = p.alloc_id();
    let state = RackState { mode: RackMode::Layers, chains, macros: Macros::default(), ..Default::default() };
    let mut ch = Channel::new(rack, "Rack", "#9b7cf8", ChannelSrc::Rack { rack: state });
    ch.func = ChanFunc { arp: Arp::default(), ..func };
    p.channels.push(ch);
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.set_render_workers(1);
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(Some(rack), true);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    for _ in 0..8 {
        rt.process(&mut l, &mut r, None);
    }
    let (mut allocs, mut loud) = (0, 0f32);
    for i in 0..200u32 {
        // three keys down, up again, over and over
        let key = 60 + (i / 10 % 3) as u8;
        match i % 60 {
            0 | 10 | 20 => e.midi_event(midi::MidiMsg::NoteOn { ch: 0, key, vel: 100 }),
            30 | 40 | 50 => e.midi_event(midi::MidiMsg::NoteOff { ch: 0, key }),
            _ => {}
        }
        ALLOCS.store(0, SeqCst);
        ARMED.with(|a| a.set(true));
        COUNTING.store(true, SeqCst);
        rt.process(&mut l, &mut r, None);
        COUNTING.store(false, SeqCst);
        ARMED.with(|a| a.set(false));
        allocs += ALLOCS.load(SeqCst);
        loud = l.iter().fold(loud, |m, x| m.max(x.abs()));
    }
    assert!(loud > 1e-3, "nothing played");
    assert_eq!(allocs, 0, "the audio thread allocated");
}
