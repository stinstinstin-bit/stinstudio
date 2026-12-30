//! Racks on the audio thread: an automated macro with all its targets allocates nothing and lands
//! where separate automations would, and live keys play a drum rack's pads.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::midi::MidiMsg;
use wave_engine::rack::*;
use wave_engine::*;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}
struct Counting;
fn note_alloc() {
    let _ = COUNTING.try_with(|c| {
        if c.get() {
            ALLOCS.with(|a| a.set(a.get() + 1));
        }
    });
}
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
const RACK: Id = 7100;
const FIRST: Id = 7001;

fn synth(id: Id, root: u8) -> Channel {
    let src = ChannelSrc::Synth { synth: poly::preset_state("Pad Warm").unwrap() };
    Channel { root, ..Channel::new(id, "S", "#e0a3da", src) }
}
fn rack(chains: Vec<RackChain>, mode: RackMode, macros: Macros) -> Channel {
    Channel::new(RACK, "Rack", "#9b7cf8", ChannelSrc::Rack { rack: RackState { mode, chains, macros, ..Default::default() } })
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
fn gap(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}
/// Interleaved output of `blocks` blocks.
fn run(rt: &mut Rt, blocks: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(blocks * BLOCK * 2);
    for _ in 0..blocks {
        rt.process(&mut l, &mut r, None);
        out.extend(l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]));
    }
    out
}

/// The level and pan of eight channels: sixteen targets, every other range upside down.
fn targets() -> Vec<MacroMap> {
    (0..8)
        .flat_map(|k| {
            let id = FIRST + k;
            let (a, b) = if k % 2 == 0 { (0.1, 0.8) } else { (0.8, 0.2) };
            [(AutoTarget::ChanVol { id }, a, b), (AutoTarget::ChanPan { id }, b, a)]
        })
        .map(|(target, min, max)| MacroMap { target, min, max, curve: CcCurve::Linear })
        .collect()
}

/// Eight held notes under a ramp of four beats: of one macro, or of its sixteen targets one by one.
fn ramped(by_macro: bool) -> Project {
    let mut p = Project::sketch();
    p.inserts.iter_mut().for_each(|m| m.fx.clear());
    p.channels = (0..8).map(|k| synth(FIRST + k, 60)).collect();
    let pat = p.patterns[0].id;
    p.patterns.truncate(1);
    p.patterns[0].notes = (0..8).map(|k| Note::new(FIRST + k, 0.0, 16.0, Some(48 + k as u8 * 3))).collect();
    p.clips.retain(|c| c.kind == ClipKind::Pat && c.source == pat);
    p.clips.truncate(1);
    p.clips[0].start = 0.0;
    p.automations.clear();
    p.next_id = 9000;
    let mut ramp = |id: Id, target: AutoTarget, a: f32, b: f32| {
        let points = vec![AutoPoint::at(0.0, a), AutoPoint::at(4.0, b)];
        p.automations.push(Automation { id, name: "a".into(), color: "#eba9cf".into(), target, points });
        let mut clip = p.clips[0].clone();
        (clip.id, clip.kind, clip.source, clip.len) = (id + 100, ClipKind::Auto, id, 4.0);
        p.clips.push(clip);
    };
    if by_macro {
        ramp(8000, AutoTarget::Macro { owner: RACK, index: 0 }, 0.0, 1.0);
        let mut macros = Macros::default();
        macros.0[0].maps = targets();
        p.channels.push(rack(vec![], RackMode::Layers, macros));
    } else {
        for (i, m) in targets().into_iter().enumerate() {
            ramp(8000 + i as Id, m.target, m.min, m.max);
        }
    }
    p
}

#[test]
fn an_automated_macro_moves_sixteen_targets_without_allocating() {
    let play = |by_macro: bool| {
        let e = Engine::new(ramped(by_macro), Arc::new(NoPlugins));
        e.set_render_workers(1);
        let mut rt = e.create_rt(SR, BLOCK);
        e.play(0.0);
        // the first blocks take in the graph and the synth instances
        let mut out = run(&mut rt, 16);
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        out.reserve(300 * BLOCK * 2);
        let mut allocs = 0;
        for _ in 0..300 {
            ALLOCS.with(|a| a.set(0));
            COUNTING.with(|c| c.set(true));
            rt.process(&mut l, &mut r, None);
            COUNTING.with(|c| c.set(false));
            allocs += ALLOCS.with(|a| a.get());
            out.extend(l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]));
        }
        (out, allocs)
    };
    assert_eq!(targets().len(), MACRO_MAPS_MAX);
    let (by_macro, allocs) = play(true);
    assert_eq!(allocs, 0, "the audio thread allocated");
    // every block has the values the mapping gives: the same sound as sixteen ramps of their own
    let (one_by_one, _) = play(false);
    assert!(rms(&by_macro) > 1e-3);
    assert!(gap(&by_macro, &one_by_one) < 1e-4, "{}", gap(&by_macro, &one_by_one));
    // and the macro does move them
    let mut still = ramped(true);
    still.automations[0].points = vec![AutoPoint::at(0.0, 0.0)];
    let e = Engine::new(still, Arc::new(NoPlugins));
    e.set_render_workers(1);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    assert!(gap(&by_macro, &run(&mut rt, 316)) > 1e-3);
}

/// What `keys`, each struck on `chan` and followed by `blocks` blocks, sound like.
fn live(p: Project, chan: Id, keys: &[u8], blocks: usize) -> Vec<f32> {
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(Some(chan), true);
    run(&mut rt, 4);
    let mut out = vec![];
    for &key in keys {
        e.midi_event(MidiMsg::NoteOn { ch: 0, key, vel: 100 });
        out = run(&mut rt, blocks);
        e.midi_event(MidiMsg::NoteOff { ch: 0, key });
    }
    out
}
fn pad(chan: Id, key: u8) -> RackChain {
    RackChain { pad: Some(key), ..RackChain::new(chan) }
}

#[test]
fn live_keys_36_to_43_play_the_eight_pads_at_their_roots() {
    let song = || {
        let mut p = Project::sketch();
        p.channels = (0..8).map(|k| synth(FIRST + k, 48 + k as u8 * 2)).collect();
        let chains = (0..8).map(|k| pad(FIRST + k, 36 + k as u8)).collect();
        p.channels.push(rack(chains, RackMode::Drums, Macros::default()));
        p.next_id = 9000;
        p
    };
    for k in 0..8u8 {
        let hit = live(song(), RACK, &[36 + k], 60);
        let direct = live(song(), FIRST + Id::from(k), &[48 + k * 2], 60);
        assert!(rms(&direct) > 1e-4);
        assert!(gap(&hit, &direct) < 1e-5, "pad {}: {}", 36 + k, gap(&hit, &direct));
    }
    assert!(rms(&live(song(), RACK, &[44], 60)) < 1e-6, "no pad on this key");
}

#[test]
fn cut_groups_hold_between_live_pads() {
    // the bass rings for seconds; the closed hat is in the group that may cut it
    let tail = |cut: bool| {
        let mut p = Project::sketch();
        p.channels.clear();
        let bass = p.factory_channel("bass-808.flac").unwrap();
        let hat = p.factory_channel("hat-808-closed.flac").unwrap();
        for c in &mut p.channels {
            let ChannelSrc::Sample { sampler, .. } = &mut c.src else { unreachable!() };
            if cut && c.id == bass {
                sampler.set_cut_by(1);
            }
            if c.id == hat {
                sampler.set_cut(1);
            }
        }
        p.channels.push(rack(vec![pad(bass, 36), pad(hat, 42)], RackMode::Drums, Macros::default()));
        p.next_id = p.next_id.max(RACK + 1);
        let after = live(p, RACK, &[36, 42], 150);
        rms(&after[after.len() * 2 / 3..])
    };
    let (rings, stopped) = (tail(false), tail(true));
    assert!(rings > 1e-3, "{rings}");
    assert!(stopped < rings * 0.01, "{stopped} {rings}");
}
