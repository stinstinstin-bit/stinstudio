//! Grove's audio callback never allocates: every preset (instrument and Audio in), every block
//! size, with notes, the wheel, bend and sustain, mid-run parameter changes (modes, layer types
//! and sources, play modes, filters, the engines), Morph snapshots, Sample recordings and a
//! drawn Path swapped in, and the Classic (Bloom) engine.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::dsp::suite::grove::found::SourceBuf;
use wave_engine::dsp::suite::grove::morph::variation_morph;
use wave_engine::dsp::suite::grove::params::{l, r, table, COUNT, L, R};
use wave_engine::dsp::suite::grove::presets::PRESETS;
use wave_engine::dsp::suite::grove::{Grove, GrovePath, GroveSamples};
use wave_engine::dsp::suite::kit::{self, to_normalized};
use wave_engine::processor::{FxData, InstEvent, InstMsg, Instrument, ParamBlock, ProcessCtx, Processor};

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

fn arm(on: bool) {
    ARMED.with(|a| a.set(on));
}

/// Mid-run changes: every mode, layer type, play mode and filter choice, and some knobs.
fn changes() -> Vec<(u32, f32)> {
    let t = table();
    let mut out = vec![];
    let mut each = |i: usize| {
        let d = &t[i];
        for k in 0..=(d.max as i32) {
            out.push((i as u32, to_normalized(d, k as f32)));
        }
    };
    for k in 0..4 {
        each(l(k, L::Kind));
        each(l(k, L::Play));
        each(l(k, L::Route));
        each(l(k, L::Wave));
        each(l(k, L::Exc));
    }
    each(r(R::F1Type));
    each(r(R::F2Type));
    each(r(R::FRoute));
    each(r(R::PathShape));
    each(r(R::GrainSteps));
    each(r(R::Mode));
    each(r(R::AiEngine));
    each(r(R::Mode));
    out.push((l(0, L::Src) as u32, 0.7));
    out.push((r(R::Haze) as u32, 0.6));
    out.push((r(R::Swell) as u32, 0.9));
    out.push((r(R::Pump) as u32, 0.8));
    out.push((r(R::FieldX) as u32, 0.1));
    out.push((r(R::FieldY) as u32, 0.9));
    out.push((r(R::Eco) as u32, 1.0));
    out
}

fn events(i: usize, n: usize) -> Vec<InstEvent> {
    let mut ev = Vec::with_capacity(8);
    let key = 40 + ((i * 5) % 36) as u8;
    match i % 6 {
        0 => {
            for (j, k) in [key, key + 7, key + 16].into_iter().enumerate() {
                ev.push(InstEvent { offset: 0, msg: InstMsg::NoteOn { key: k, vel: 0.8, id: (i * 4 + j) as i32, tuning: 0.0 } });
            }
        }
        1 => ev.push(InstEvent { offset: (n / 2) as u32, msg: InstMsg::Bend(0.8) }),
        2 => ev.push(InstEvent { offset: 0, msg: InstMsg::Control { cc: 1, value: 0.7 } }),
        3 => {
            let k = 40 + (((i - 3) * 5) % 36) as u8;
            for (j, k) in [k, k + 7, k + 16].into_iter().enumerate() {
                ev.push(InstEvent { offset: (n - 1) as u32, msg: InstMsg::NoteOff { key: k, id: ((i - 3) * 4 + j) as i32 } });
            }
        }
        4 => ev.push(InstEvent { offset: 0, msg: InstMsg::Control { cc: 64, value: (i % 12 < 6) as u8 as f32 } }),
        _ => ev.push(InstEvent { offset: 0, msg: InstMsg::Bend(0.5) }),
    }
    ev
}

#[test]
fn grove_never_allocates_in_the_audio_callback() {
    arm(true);
    std::hint::black_box(vec![1u8; 16]);
    arm(false);
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let changes = changes();
    let x: Vec<f32> = (0..8192).map(|i| 0.3 * (i as f32 * 0.031).sin() + 0.1 * (i as f32 * 0.17).sin()).collect();
    let rec: Vec<f32> = (0..44_100).map(|i| 0.4 * (i as f32 * 0.037).sin()).collect();
    let bloom = ParamBlock::default();
    for (pi, p) in PRESETS.iter().enumerate() {
        let mut v = [0.0f32; COUNT];
        kit::preset_values(table(), p, &mut v).unwrap();
        let mut g = Grove::new();
        g.set_values(&v);
        let max_block = 2048;
        Instrument::prepare(&mut g, SR, max_block);
        Processor::set_params(&mut g, &bloom);
        // everything a swap may bring, built before the audio thread
        let mut sets: Vec<FxData> = vec![
            Box::new(v),
            variation_morph(&v),
            Box::new(GroveSamples { layers: [Some(Arc::new(SourceBuf::from_f32(&rec, 44_100.0, 60.0, true))), None, None, None] }),
            Box::new(GrovePath { points: [(0.2, 0.8); 64], len: 16 }),
        ];
        let mut back: Vec<FxData> = Vec::with_capacity(16);
        let mut l = vec![0.0f32; max_block];
        let mut rr = vec![0.0f32; max_block];
        let evs: Vec<Vec<InstEvent>> = (0..64).map(|i| events(i, 16)).collect();
        let blocks = [16usize, 64, 128, 512, 1000, 2048];
        let mut at = 0usize;
        for (i, bs) in blocks.iter().cycle().take(48).enumerate() {
            let bs = *bs;
            let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat: at as f64 / SR as f64 * BPM / 60.0, playing: true };
            let ev: Vec<InstEvent> = evs[i % 64].iter().map(|e| InstEvent { offset: e.offset.min(bs as u32 - 1), msg: e.msg }).collect();
            arm(true);
            if i % 5 == 4 {
                if let Some(d) = sets.pop() {
                    if let Some(b) = Processor::swap_data(&mut g, d) {
                        back.push(b);
                    }
                }
            }
            let c = changes[(i * 7 + pi) % changes.len()];
            Instrument::set_plugin_param(&mut g, c.0, c.1);
            if i % 2 == 0 {
                Instrument::process(&mut g, &ev, &mut l[..bs], &mut rr[..bs], &ctx);
            } else {
                l[..bs].copy_from_slice(&x[..bs]);
                rr[..bs].copy_from_slice(&x[..bs]);
                Processor::process(&mut g, &mut l[..bs], &mut rr[..bs], &ctx);
            }
            arm(false);
            at += bs;
            let n = ALLOCS.with(|n| n.replace(0));
            assert_eq!(n, 0, "{}: {n} allocations in block {i} (size {bs})", p.name);
            assert!(l[..bs].iter().chain(&rr[..bs]).all(|s| s.is_finite()), "{}", p.name);
        }
        drop(back);
    }
}
