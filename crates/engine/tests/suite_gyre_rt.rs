//! Gyre's audio callback never allocates: every preset and every mode (the classic voices
//! included), every block size, with settings moves, mode and choice switches, a values swap,
//! the keyed path, note-ons, a playhead jump and a reset on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::gyre::params::{idx, PARAMS, SLOTS};
use wave_engine::dsp::suite::gyre::presets::PRESETS;
use wave_engine::dsp::suite::gyre::Gyre;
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
const BPM: f64 = 128.0;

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

fn set(fx: &mut Gyre, row: usize, v: f32) {
    fx.set_plugin_param(row as u32, to_normalized(&PARAMS[row], v));
}

/// One run with the counter armed; returns the allocations seen.
fn run(start: &[f32], other: &[f32], case: usize) -> u64 {
    let mut fx = Gyre::new();
    fx.set_values(start);
    let mut pb = ParamBlock::default();
    pb.values[..11].copy_from_slice(&[0.0, 0.0, 0.6, 4.0, 40.0, 12.0, 20.0, 100.0, 20.0, 12000.0, 50.0]);
    fx.set_classic_chorus(&pb);
    fx.prepare(SR, 4096);
    let mut swap = Some(boxed(other));
    let mut back: Vec<FxData> = Vec::with_capacity(2);
    let mut l = vec![0f32; 4096];
    let mut r = vec![0f32; 4096];
    let mut key = vec![0f32; 4096];
    let sizes = [64usize, 1, 37, 512, 4096, 333, 16, 2048];
    let dbeat = BPM / (60.0 * SR as f64);
    let mut beat = 0.0;
    let mut seed = 7u32 + case as u32;
    ARMED.with(|a| a.set(true));
    for i in 0..170 {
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
        if i % 3 == 1 {
            let sc = Sidechain { mono: &key[..n], l: &key[..n], r: &key[..n] };
            fx.process_sidechain(&mut l[..n], &mut r[..n], sc, &ctx);
        } else {
            fx.process(&mut l[..n], &mut r[..n], &ctx);
        }
        beat += n as f64 * dbeat;
        match i {
            10 => fx.note_ons(&[0, 5]),
            20 => set(&mut fx, idx::MIX, 70.0),
            25 => set(&mut fx, idx::DUCK, 80.0),
            30 => set(&mut fx, idx::MODE, ((case + 1) % 7) as f32),
            40 => set(&mut fx, idx::SAFE_BASS, 1.0),
            45 => set(&mut fx, idx::BAND, 2.0),
            50 => set(&mut fx, idx::SAFE, 1.0),
            60 => set(&mut fx, idx::LFO_SYNC, 1.0),
            70 => {
                if let Some(d) = swap.take() {
                    if let Some(b) = fx.swap_data(d) {
                        back.push(b);
                    }
                }
            }
            80 => beat += 37.0, // a playhead jump
            90 => set(&mut fx, idx::MODE, 0.0),
            95 => set(&mut fx, idx::VOICE, 1.0), // the classic chorus
            110 => set(&mut fx, idx::VOICE, 0.0),
            115 => set(&mut fx, idx::CH_STYLE, 3.0),
            125 => set(&mut fx, idx::MODE, 1.0),
            130 => set(&mut fx, idx::FL_STYLE, 1.0), // through-zero: latency change
            140 => set(&mut fx, idx::MODE, 2.0),
            145 => set(&mut fx, idx::PH_STAGES, 11.0),
            150 => fx.reset(),
            155 => set(&mut fx, idx::MODE, 6.0),
            160 => set(&mut fx, idx::W_BANDS, 3.0),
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
fn gyre_never_allocates_on_the_audio_thread() {
    let base = defaults();
    let mut sets: Vec<Vec<f32>> = Vec::new();
    for m in 0..7 {
        let mut v = base.clone();
        v[idx::MODE] = m as f32;
        sets.push(v);
    }
    for p in PRESETS {
        let mut v = vec![0.0f32; SLOTS];
        preset_values(PARAMS, p, &mut v).unwrap();
        sets.push(v);
    }
    for (case, start) in sets.iter().enumerate() {
        let other = &sets[(case + 3) % sets.len()];
        let n = run(start, other, case);
        assert_eq!(n, 0, "case {case}: {n} allocations on the audio thread");
    }
}
