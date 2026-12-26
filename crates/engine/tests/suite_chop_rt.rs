//! Chop's audio callback never allocates: every preset, every built mode, play mode, stretch
//! algorithm, Era, filter, modulation oscillator, roll and interpolation, across block sizes,
//! with notes, perform keys, bends, the pedal, parameter changes, a stretch variant arriving and
//! whole data swaps (a new recording, a sampler channel with old slices) on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::dsp::suite::chop::analysis::{self, SliceBy};
use wave_engine::dsp::suite::chop::params::{self as pr, COUNT};
use wave_engine::dsp::suite::chop::presets::PRESETS;
use wave_engine::dsp::suite::chop::{Chop, ChopData};
use wave_engine::dsp::suite::kit::{preset_values, to_normalized};
use wave_engine::model::SamplerState;
use wave_engine::processor::{FxData, InstEvent, InstMsg, Instrument, ProcessCtx};
use wave_engine::sources::Audio;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

fn note() {
    let _ = ARMED.try_with(|a| {
        if a.get() {
            ALLOCS.with(|n| n.set(n.get() + 1));
        }
    });
}

struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note();
        System.alloc_zeroed(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

const SR: f32 = 48_000.0;
const BPM: f64 = 124.0;

fn row(id: &str) -> usize {
    pr::index_of(id).unwrap_or_else(|| panic!("no row {id}"))
}

/// A vocal-like recording: six pitched syllables with gaps, then a short drum-ish tail.
fn recording(seed: u32) -> Arc<Audio> {
    let sr = SR as u32;
    let mut d = vec![];
    for (k, &m) in [57.0f32, 60.0, 64.0, 67.0, 62.0, 69.0].iter().enumerate() {
        let f = 440.0 * ((m + seed as f32 - 69.0) / 12.0).exp2();
        let n = (0.18 * SR) as usize;
        for i in 0..n {
            let t = i as f32 / SR;
            let g = (i.min(n - 1 - i) as f32 / 200.0).min(1.0) * 0.6;
            let y = g * ((std::f32::consts::TAU * f * t).sin() + 0.3 * (std::f32::consts::TAU * 2.0 * f * t).sin());
            d.push(y);
            d.push(y * if k % 2 == 0 { 0.9 } else { 1.0 });
        }
        d.extend(std::iter::repeat_n(0.0, 2 * (0.04 * SR) as usize));
    }
    for i in 0..(0.5 * SR) as usize {
        let e = (-((i % 6000) as f32) / 400.0).exp();
        let y = e * ((i as f32 * 0.37).sin() + (i as f32 * 0.05).sin());
        d.push(y * 0.5);
        d.push(y * 0.5);
    }
    Arc::new(Audio::from_stereo(d, sr, 2))
}

/// Analysed data with a stretch variant for the Loop mode's Tonal / Studio algorithms.
fn data(seed: u32) -> ChopData {
    let mut d = analysis::analyze(recording(seed), &SliceBy::Transient(0.5), 8.0);
    d.variant = analysis::render_variant(&d, 8.0, BPM, 0.0, false).ok();
    d.check().unwrap();
    d
}

/// Mid-run changes: every built mode, play mode, stretch algorithm and the other choices.
fn changes() -> Vec<(u32, f32)> {
    let mut out = vec![];
    for (id, n) in [
        ("mode", 5),
        ("play", 4),
        ("stretch", 6),
        ("era", 4),
        ("filter", 6),
        ("mod_type", 4),
        ("roll", 7),
        ("interp", 3),
        ("pitch_mode", 2),
        ("trigger", 2),
        ("loop_start", 2),
        ("throw_on", 4),
    ] {
        let d = &pr::params()[row(id)];
        let (min, max) = (d.min as i32, d.max as i32);
        for k in 0..n.min(max - min + 1) {
            out.push((row(id) as u32, to_normalized(d, (min + k) as f32)));
        }
    }
    for (id, v) in [
        ("pitch", 0.8),
        ("formant", 0.2),
        ("character", 0.9),
        ("tone", 0.1),
        ("tone", 0.9),
        ("vary", 0.7),
        ("throw", 0.8),
        ("key_fit", 1.0),
        ("key_follow", 1.0),
        ("cutoff", 0.3),
        ("ramp", 0.9),
        ("glide", 0.5),
        ("morph", 1.0),
    ] {
        out.push((row(id) as u32, v));
    }
    out
}

fn events(i: usize, n: usize) -> Vec<InstEvent> {
    let mut ev = Vec::with_capacity(8);
    let key = 36 + ((i * 5) % 12) as u8;
    let on = |k: u8, id: i32, off: usize| InstEvent { offset: off as u32, msg: InstMsg::NoteOn { key: k, vel: 0.8, id, tuning: 0.0 } };
    match i % 8 {
        0 => {
            ev.push(on(key, i as i32, 0));
            ev.push(on(60, i as i32 + 1_000_000, n / 3));
        }
        1 => ev.push(InstEvent { offset: (n / 2) as u32, msg: InstMsg::Bend(0.8) }),
        2 => ev.push(on(96 + ((i / 8) % 7) as u8, i as i32, 0)),
        3 => ev.push(InstEvent { offset: 0, msg: InstMsg::Control { cc: 64, value: (i % 16 < 8) as u8 as f32 } }),
        4 => {
            let k = 36 + (((i - 4) * 5) % 12) as u8;
            ev.push(InstEvent { offset: (n - 1) as u32, msg: InstMsg::NoteOff { key: k, id: (i - 4) as i32 } });
            ev.push(InstEvent { offset: 0, msg: InstMsg::NoteOff { key: 96 + (((i - 2) / 8) % 7) as u8, id: (i - 2) as i32 } });
        }
        5 => ev.push(InstEvent { offset: 0, msg: InstMsg::NoteOff { key: 60, id: (i - 5) as i32 + 1_000_000 } }),
        _ => ev.push(InstEvent { offset: 0, msg: InstMsg::Bend(0.5) }),
    }
    ev
}

#[test]
fn chop_never_allocates_in_the_audio_callback() {
    // the counter itself works
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let defs = pr::params();
    let changes = changes();
    let sizes = [16usize, 64, 128, 512, 1000, 2048, 37];
    let mut l = vec![0f32; 2048];
    let mut r = vec![0f32; 2048];
    for (k, p) in PRESETS.iter().enumerate() {
        let mut v = vec![0f32; COUNT];
        preset_values(defs, p, &mut v).unwrap();
        let mut x = Chop::new();
        x.set_values(&v);
        x.set_data(data(0));
        x.prepare(SR, 2048);
        // everything the run hands over, made before the callback starts
        let next = &PRESETS[(k + 1) % PRESETS.len()];
        let mut vb: Box<[f32; COUNT]> = Box::new([0.0; COUNT]);
        preset_values(defs, next, &mut vb[..]).unwrap();
        let mut swaps: Vec<Option<FxData>> = vec![
            Some(Box::new(data(3))),
            Some(vb),
            Some(Box::new(ChopData::from_sampler(recording(5), &SamplerState::default(), &[0.0, 0.3, 0.6], 60, None))),
        ];
        let evs: Vec<Vec<InstEvent>> = (0..480).map(|i| events(i, sizes[i % sizes.len()])).collect();
        let mut returned = Vec::with_capacity(4);
        let mut beat = 0.0;
        ARMED.with(|a| a.set(true));
        for (i, ev) in evs.iter().enumerate() {
            let n = sizes[i % sizes.len()];
            let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: true };
            x.process(ev, &mut l[..n], &mut r[..n], &ctx);
            let _ = x.throw_bus(n);
            beat += n as f64 * BPM / (60.0 * SR as f64);
            if i % 6 == 5 {
                let (id, val) = changes[(i / 6 + k) % changes.len()];
                x.set_plugin_param(id, val);
            }
            if i % 120 == 119 {
                if let Some(d) = swaps.get_mut(i / 120).and_then(Option::take) {
                    returned.push(x.swap_data(d));
                }
            }
        }
        ARMED.with(|a| a.set(false));
        let n = ALLOCS.with(|n| n.replace(0));
        assert_eq!(n, 0, "{}: {n} allocations in the audio callback", p.name);
        assert!(l.iter().chain(r.iter()).all(|s| s.is_finite()), "{}", p.name);
        drop(returned);
    }
}

#[test]
fn the_lane_sampler_never_allocates_in_the_audio_callback() {
    use wave_engine::dsp::suite::chop::lanes::LaneSampler;
    let mut ls = LaneSampler::new();
    ls.prepare(SR, 2048);
    for lane in 0..4 {
        ls.set_lane(lane, Some(Box::new(data(lane as u32))));
    }
    let sizes = [16usize, 64, 128, 512, 1000, 2048, 37];
    let mut out = vec![0f32; 2048];
    ARMED.with(|a| a.set(true));
    for i in 0..600 {
        let n = sizes[i % sizes.len()];
        for lane in 0..5 {
            if (i + lane) % 3 == 0 {
                ls.hit(lane, (i * 7) % n, 0.9, (i % 25) as f32 - 12.0, (i % 4) as f32 * 0.2);
            }
            if (i + lane) % 7 == 0 {
                ls.choke(lane, n / 2);
            }
            ls.render(lane, &mut out[..n]);
        }
    }
    ARMED.with(|a| a.set(false));
    let n = ALLOCS.with(|n| n.replace(0));
    assert_eq!(n, 0, "{n} allocations in the lane sampler");
    assert!(out.iter().all(|s| s.is_finite()));
}
