//! Expanse's audio callback never allocates: every preset and every mode (the classic voices
//! included), every block size, with settings moves, mode switches, a values swap, the keyed
//! path, the song's drop and a reset on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::expanse::params::{self, idx, PARAMS, ROOM_CLASSIC, SLOTS, VOICE_CLASSIC};
use wave_engine::dsp::suite::expanse::presets::PRESETS;
use wave_engine::dsp::suite::expanse::Expanse;
use wave_engine::dsp::suite::kit::{preset_values, to_normalized};
use wave_engine::processor::{FxData, ProcessCtx, Processor, Sidechain};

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
const BPM: f64 = 128.0;
const DROP: f64 = 24.0;

fn defaults() -> Vec<f32> {
    let mut v = vec![0.0f32; SLOTS];
    for (d, x) in PARAMS.iter().zip(v.iter_mut()) {
        *x = d.def as f32;
    }
    v
}

fn boxed(v: &[f32]) -> FxData {
    let mut b = Box::new([0.0f32; SLOTS]);
    b.copy_from_slice(&v[..SLOTS]);
    b
}

fn set(fx: &mut Expanse, row: usize, v: f32) {
    fx.set_plugin_param(row as u32, to_normalized(&PARAMS[row], v));
}

/// One run with the counter armed; returns the allocations seen.
fn run(start: &[f32], other: &[f32], case: usize) -> u64 {
    let mut fx = Expanse::new();
    fx.set_tempo(BPM);
    fx.set_values(start);
    fx.prepare(SR, 4096);
    let mut swap = Some(boxed(other));
    let mut back: Vec<FxData> = Vec::with_capacity(2);
    let mut l = vec![0f32; 4096];
    let mut r = vec![0f32; 4096];
    let mut key = vec![0f32; 4096];
    let sizes = [64usize, 1, 37, 512, 4096, 333];
    let dbeat = BPM / (60.0 * SR as f64);
    let mut beat = DROP - 8.0;
    let mut seed = 7u32 + case as u32;
    ARMED.with(|a| a.set(true));
    let mut i = 0;
    while beat < DROP + 6.0 {
        let n = sizes[i % sizes.len()];
        for ((a, b), k) in l[..n].iter_mut().zip(r[..n].iter_mut()).zip(key[..n].iter_mut()) {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *a = (seed as f32 / u32::MAX as f32 - 0.5) * 0.6;
            *b = -*a;
            *k = *a * 2.0;
        }
        let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: true };
        if i % 3 == 1 {
            let sc = Sidechain { mono: &key[..n], l: &key[..n], r: &key[..n] };
            fx.process_sidechain(&mut l[..n], &mut r[..n], sc, &ctx);
        } else {
            fx.process(&mut l[..n], &mut r[..n], &ctx);
        }
        beat += n as f64 * dbeat;
        i += 1;
        match i {
            20 => set(&mut fx, idx::MIX, 70.0),
            30 => set(&mut fx, idx::MODE, ((case + 1) % 4) as f32),
            45 => set(&mut fx, idx::FREEZE, 1.0),
            60 => set(&mut fx, idx::FREEZE, 0.0),
            70 => {
                if let Some(d) = swap.take() {
                    if let Some(b) = fx.swap_data(d) {
                        back.push(b);
                    }
                }
            }
            90 => set(&mut fx, idx::ROOM_ALGO, ROOM_CLASSIC as f32),
            110 => set(&mut fx, idx::MODE, 2.0),
            120 => set(&mut fx, idx::ECHO_VOICE, VOICE_CLASSIC as f32),
            140 => set(&mut fx, idx::ECHO_VOICE, 0.0),
            150 => set(&mut fx, idx::MODE, 3.0),
            170 => set(&mut fx, idx::REV_STYLE, 1.0),
            190 => fx.reset(),
            210 => set(&mut fx, idx::MODE, (case % 4) as f32),
            _ => {}
        }
        let _ = fx.tail_samples();
        let _ = fx.latency_samples();
    }
    ARMED.with(|a| a.set(false));
    drop(back);
    ALLOCS.with(|n| n.replace(0))
}

#[test]
fn expanse_never_allocates_in_the_audio_callback() {
    // the counter itself works
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let mut starts: Vec<(String, Vec<f32>)> = Vec::new();
    for p in PRESETS {
        let mut v = defaults();
        preset_values(PARAMS, p, &mut v).unwrap();
        starts.push((p.name.to_string(), v));
    }
    for mode in 0..4 {
        let mut v = defaults();
        v[idx::MODE] = mode as f32;
        starts.push((format!("mode {mode}"), v));
    }
    for (name, row, val) in [("classic reverb", idx::ROOM_ALGO, ROOM_CLASSIC), ("classic delay", idx::ECHO_VOICE, VOICE_CLASSIC)] {
        let mut v = defaults();
        v[idx::MODE] = if row == idx::ROOM_ALGO { 1.0 } else { 2.0 };
        v[row] = val as f32;
        starts.push((name.to_string(), v));
    }
    let n = starts.len();
    for (k, (name, v)) in starts.iter().enumerate() {
        let mut v = v.clone();
        // the song's drop falls inside the run, and something happens there
        v[idx::SONG_DROP] = DROP as f32 + 1.0;
        v[idx::AT_DROP] = (k % 4) as f32;
        v[idx::DROP_DRY] = 1.0;
        let other = &starts[(k + 1) % n].1;
        let allocs = run(&v, other, k);
        assert_eq!(allocs, 0, "{name}: {allocs} allocations in the audio callback");
    }
    const { assert!(params::COUNT <= SLOTS) };
}

/// Convolve: kernels arrive while it plays (a first one with its state, a reshaped one that
/// morphs, another impulse response that rings the old one out, one that waits for a fade), with
/// the IR's rows moved and a reset: nothing allocates, and everything let go of comes back.
#[test]
fn convolve_never_allocates_in_the_audio_callback() {
    use wave_engine::dsp::suite::expanse::convolve::{build, request};
    let mut v = defaults();
    v[idx::MODE] = params::MODE_CONVOLVE as f32;
    v[idx::CONV_IR] = 4.0;
    let req = |f: &dyn Fn(&mut Vec<f32>)| {
        let mut w = v.clone();
        f(&mut w);
        request(&w, SR, None).unwrap()
    };
    let first = build(&req(&|_| {}), true).unwrap();
    let mut packs: Vec<Option<FxData>> = vec![
        Some(build(&req(&|w| w[idx::CONV_SIZE] = 140.0), false).unwrap()),
        Some(build(&req(&|w| w[idx::CONV_DECAY] = 40.0), false).unwrap()),
        Some(build(&req(&|w| w[idx::CONV_IR] = 11.0), true).unwrap()),
        Some(build(&req(&|w| w[idx::CONV_IR] = 1.0), true).unwrap()),
        Some(build(&req(&|w| w[idx::CONV_IR] = 1.0), false).unwrap()),
    ];
    let mut fx = Expanse::new();
    fx.set_tempo(BPM);
    fx.set_values(&v);
    fx.prepare(SR, 4096);
    let mut back: Vec<FxData> = Vec::with_capacity(16);
    if let Some(b) = fx.swap_data(first) {
        back.push(b);
    }
    let mut l = vec![0f32; 4096];
    let mut r = vec![0f32; 4096];
    let sizes = [64usize, 1, 37, 512, 4096, 333];
    let mut seed = 99u32;
    let mut beat = 0.0;
    ARMED.with(|a| a.set(true));
    for i in 0..260 {
        let n = sizes[i % sizes.len()];
        for (a, b) in l[..n].iter_mut().zip(r[..n].iter_mut()) {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *a = (seed as f32 / u32::MAX as f32 - 0.5) * 0.6;
            *b = *a * 0.5;
        }
        fx.process(&mut l[..n], &mut r[..n], &ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: true });
        beat += n as f64 * BPM / (60.0 * SR as f64);
        let mut give = |k: usize, fx: &mut Expanse| {
            if let Some(d) = packs[k].take() {
                if let Some(b) = fx.swap_data(d) {
                    back.push(b);
                }
            }
        };
        match i {
            20 => give(0, &mut fx),
            21 => give(1, &mut fx), // mid-fade: it waits
            60 => give(2, &mut fx),
            100 => set(&mut fx, idx::CONV_TONE, -60.0),
            110 => set(&mut fx, idx::CONV_WIDTH, 180.0),
            120 => set(&mut fx, idx::FREEZE, 1.0),
            130 => set(&mut fx, idx::FREEZE, 0.0),
            150 => give(3, &mut fx),
            180 => fx.reset(),
            200 => give(4, &mut fx),
            220 => set(&mut fx, idx::MODE, 1.0),
            240 => set(&mut fx, idx::MODE, params::MODE_CONVOLVE as f32),
            _ => {}
        }
        assert!(l[..n].iter().chain(&r[..n]).all(|x| x.is_finite() && x.abs() <= 4.0), "block {i}");
        let _ = fx.tail_samples();
        let _ = fx.latency_samples();
    }
    ARMED.with(|a| a.set(false));
    let allocs = ALLOCS.with(|n| n.replace(0));
    assert_eq!(allocs, 0, "{allocs} allocations in the audio callback");
    assert!(back.len() >= 4, "{} packs came back", back.len());
}
