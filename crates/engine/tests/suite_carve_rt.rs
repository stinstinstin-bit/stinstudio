//! Carve's audio callback never allocates: every preset and every mode and phase (Legacy and
//! Linear with kernel swaps included), every block size, with band moves, structure changes,
//! a values swap, the keyed path, Match learning and a reset on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::carve::linear;
use wave_engine::dsp::suite::carve::params::{self, idx, row, PARAMS, SLOTS};
use wave_engine::dsp::suite::carve::presets::PRESETS;
use wave_engine::dsp::suite::carve::Carve;
use wave_engine::dsp::suite::kit::{preset_values, to_normalized};
use wave_engine::processor::{FxData, ParamBlock, ProcessCtx, Processor, Sidechain};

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

fn set(fx: &mut Carve, r: usize, v: f32) {
    fx.set_plugin_param(r as u32, to_normalized(&PARAMS[r], v));
}

/// One run with the counter armed; returns the allocations seen.
fn run(start: &[f32], other: &[f32], case: usize) -> u64 {
    let mut fx = Carve::new();
    fx.set_values(start);
    let mut pb = ParamBlock::default();
    pb.values[0] = -1.0;
    pb.bands[0].on = true;
    pb.bands[0].kind = 2;
    pb.bands[0].f = 500.0;
    pb.bands[0].g = 3.0;
    pb.bands[0].q = 1.0;
    pb.bands[0].stages = 1;
    pb.bands[1] = pb.bands[0];
    pb.bands[1].dynamic = true;
    pb.bands[1].range = -6.0;
    pb.bands[1].thr = -30.0;
    fx.set_params(&pb);
    fx.prepare(SR, 4096);
    // off the audio thread: a kernel for the curve, and one for another curve
    let k1 = fx.linear_request().map(|r| linear::design(&r) as FxData);
    let mut swap = Some(boxed(other));
    let mut back: Vec<FxData> = Vec::with_capacity(8);
    let mut l = vec![0f32; 4096];
    let mut r = vec![0f32; 4096];
    let mut key = vec![0f32; 4096];
    let sizes = [64usize, 1, 37, 512, 4096, 333, 16, 2048];
    let dbeat = BPM / (60.0 * SR as f64);
    let mut beat = 0.0;
    let mut seed = 11u32 + case as u32;
    let mut k1 = k1;
    let mut k2: Option<FxData> = None;
    ARMED.with(|a| a.set(true));
    for i in 0..200 {
        let n = sizes[i % sizes.len()];
        for ((a, b), k) in l[..n].iter_mut().zip(r[..n].iter_mut()).zip(key[..n].iter_mut()) {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *a = (seed as f32 / u32::MAX as f32 - 0.5) * 0.6;
            *b = -*a * 0.8;
            *k = *a * 2.0;
        }
        let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: true };
        match i % 3 {
            1 => {
                let sc = Sidechain { mono: &key[..n], l: &key[..n], r: &key[..n] };
                fx.process_sidechain(&mut l[..n], &mut r[..n], sc, &ctx);
            }
            2 => fx.process_keyed(&mut l[..n], &mut r[..n], &key[..n], &ctx),
            _ => fx.process(&mut l[..n], &mut r[..n], &ctx),
        }
        beat += n as f64 * dbeat;
        match i {
            10 => {
                if let Some(k) = k1.take() {
                    if let Some(b) = fx.swap_data(k) {
                        back.push(b);
                    }
                }
            }
            20 => set(&mut fx, idx::B1_GAIN, 7.0),
            25 => set(&mut fx, idx::B1_FREQ, 4000.0),
            30 => set(&mut fx, idx::B1_SHAPE, 3.0),
            35 => set(&mut fx, row(0, params::F_SLOPE), 72.0),
            40 => set(&mut fx, idx::B1_MOVE, 1.0),
            50 => set(&mut fx, idx::B1_MOVE, 2.0),
            60 => set(&mut fx, idx::PHASE, ((case + 1) % 3) as f32),
            70 => {
                if let Some(d) = swap.take() {
                    if let Some(b) = fx.swap_data(d) {
                        back.push(b);
                    }
                }
            }
            80 => set(&mut fx, idx::MODE, ((case + 2) % 5) as f32),
            90 => set(&mut fx, idx::CHARACTER, ((case % 3) + 1) as f32),
            100 => set(&mut fx, idx::QUALITY, 0.0),
            110 => set(&mut fx, idx::SOLO, 1.0),
            115 => set(&mut fx, idx::AUTO_GAIN, 1.0),
            120 => set(&mut fx, idx::MODE, 1.0),
            125 => set(&mut fx, idx::MATCH_LEARN, 1.0),
            140 => set(&mut fx, idx::MODE, 3.0),
            145 => set(&mut fx, idx::BANDS_ON, 1.0),
            150 => set(&mut fx, idx::PARALLEL, 1.0),
            160 => fx.reset(),
            170 => set(&mut fx, idx::PHASE, 2.0),
            175 => {
                if let Some(k) = k2.take() {
                    if let Some(b) = fx.swap_data(k) {
                        back.push(b);
                    }
                }
            }
            180 => set(&mut fx, idx::MODE, 4.0),
            190 => set(&mut fx, idx::MODE, (case % 4) as f32),
            _ => {}
        }
        if i == 165 {
            // a second kernel designed "on the worker" while the counter is paused
            ARMED.with(|a| a.set(false));
            k2 = fx.linear_request().map(|r| linear::design(&r) as FxData);
            ARMED.with(|a| a.set(true));
        }
        let _ = fx.tail_samples();
        let _ = fx.latency_samples();
        let _ = fx.runs_in_silence(true);
    }
    ARMED.with(|a| a.set(false));
    drop(back);
    ALLOCS.with(|n| n.replace(0))
}

#[test]
fn carve_never_allocates_in_the_audio_callback() {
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
    for mode in 0..5 {
        for phase in 0..3 {
            let mut v = defaults();
            v[idx::MODE] = mode as f32;
            v[idx::PHASE] = phase as f32;
            v[idx::LIN_RES] = (mode % 3) as f32;
            starts.push((format!("mode {mode} phase {phase}"), v));
        }
    }
    let n = starts.len();
    for (k, (name, v)) in starts.iter().enumerate() {
        let other = &starts[(k + 3) % n].1;
        let allocs = run(v, other, k);
        assert_eq!(allocs, 0, "{name}: {allocs} allocations in the audio callback");
    }
}
