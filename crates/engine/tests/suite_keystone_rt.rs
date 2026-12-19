//! Keystone's audio callback never allocates: every preset and every stage (all three
//! generators, arp orders and the pattern grid, strum, groove, reshape with echo and ratchets),
//! at many block sizes, with keys pressed and released, settings moving mid-run (single rows,
//! whole value sets and a prebuilt plan through `swap_data`), transport jumps, stops and resets.

#![allow(clippy::manual_is_multiple_of)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::keystone::params::{idx, N, TABLE};
use wave_engine::dsp::suite::keystone::plan::{Plan, PlanInput};
use wave_engine::dsp::suite::keystone::presets::PRESETS;
use wave_engine::dsp::suite::keystone::{Keystone, NoteBuf};
use wave_engine::dsp::suite::kit;
use wave_engine::processor::{InstEvent, InstMsg, ProcessCtx};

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

fn values(over: &[(usize, f32)]) -> [f32; N] {
    let mut v = [0.0f32; N];
    kit::defaults_into(&TABLE, &mut v);
    for &(i, x) in over {
        v[i] = x;
    }
    v
}

#[test]
fn keystone_never_allocates_in_the_audio_callback() {
    const SR: f32 = 48_000.0;
    const BPM: f64 = 126.0;
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0, "the counter works");

    // every preset, plus hand-made settings with every stage on
    let mut sets: Vec<[f32; N]> = PRESETS
        .iter()
        .map(|p| {
            let mut v = [0.0f32; N];
            kit::preset_values(&TABLE, p, &mut v).unwrap();
            v
        })
        .collect();
    for gen in 1..=3 {
        for order in [0.0, 6.0, 10.0, 11.0, 16.0, 18.0, 20.0] {
            sets.push(values(&[
                (idx::GEN, gen as f32),
                (idx::ARP_ON, if gen == 1 { 1.0 } else { 0.0 }),
                (idx::ARP_ORDER, order),
                (idx::ARP_RATE, 7.0),
                (idx::ARP_RATCHET, 3.0),
                (idx::STRUM_ON, 1.0),
                (idx::GROOVE_ON, 1.0),
                (idx::TEMPLATE, 5.0),
                (idx::HUMAN_MS, 12.0),
                (idx::RESHAPE_ON, 1.0),
                (idx::ECHO, 16.0),
                (idx::RATCHET, 4.0),
                (idx::ORNAMENT, 0.5),
                (idx::SCALE_ON, 1.0),
                (idx::HARMONY, 2.0),
                (idx::PASSING, 1.0),
                (idx::PUSH, 2.0),
                (idx::COMPLEXITY, 1.0),
                (idx::DENSITY, 1.0),
                (idx::HOLD, (order as usize % 5) as f32),
            ]));
        }
    }
    let other = values(&[(idx::GEN, 2.0), (idx::BASS_STYLE, 12.0), (idx::MOVEMENT, 0.9)]);
    let sizes = [64usize, 16, 333, 1024, 2048, 1, 128];
    let s = SR as f64 * 60.0 / BPM;
    let keys = [57u8, 60, 64, 67];
    for (k, v) in sets.iter().enumerate() {
        let mut ks = Keystone::new();
        ks.set_values(v);
        ks.prepare(SR, 2048);
        let mut out = Box::<NoteBuf>::default();
        // built off the audio thread: a value set and a plan to swap in later
        let swap_vals: Box<[f32; N]> = Box::new(other);
        let mut plan = Box::<Plan>::default();
        plan.build(&other, &PlanInput::default());
        let mut swap_vals = Some(swap_vals);
        let mut plan = Some(plan);
        let mut returned = Vec::with_capacity(4);
        let mut input: Vec<InstEvent> = Vec::with_capacity(16);
        let mut beat = 0.0f64;
        let mut i = 0usize;
        let mut id = 0i32;
        ARMED.with(|a| a.set(true));
        while beat < 48.0 {
            let n = sizes[i % sizes.len()];
            input.clear();
            if i % 9 == 0 {
                for &key in &keys {
                    id += 1;
                    input.push(InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 0.8, id, tuning: 0.0 } });
                }
            } else if i % 9 == 5 {
                for (j, &key) in keys.iter().enumerate() {
                    input.push(InstEvent { offset: 0, msg: InstMsg::NoteOff { key, id: id - 3 + j as i32 } });
                }
            }
            let playing = !(150..160).contains(&i);
            let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing };
            ks.process(&input, n, &ctx, &mut out);
            if playing {
                beat += n as f64 / s;
            }
            i += 1;
            match i {
                40 => ks.set_plugin_param(idx::COMPLEXITY as u32, 0.1),
                60 => ks.set_plugin_param(idx::BASS_STYLE as u32, 0.5),
                80 => {
                    if let Some(b) = ks.swap_data(swap_vals.take().unwrap()) {
                        returned.push(b);
                    }
                }
                100 => {
                    if let Some(b) = ks.swap_data(plan.take().unwrap()) {
                        returned.push(b);
                    }
                }
                120 => beat = 13.0,
                140 => ks.set_values(v),
                170 => ks.reset(),
                200 => ks.set_plugin_param(idx::PAGE as u32, 1.0),
                210 => ks.set_plugin_param(idx::PAGE as u32, 0.0),
                _ => {}
            }
        }
        ARMED.with(|a| a.set(false));
        drop(returned);
        let n = ALLOCS.with(|n| n.replace(0));
        assert_eq!(n, 0, "setting {k}: {n} allocations in the audio callback");
    }
}

/// CPU budget (`STIN_BENCH=1`): microseconds per 128-sample block at 48 kHz with every stage on.
#[test]
fn keystone_cpu_budget() {
    if std::env::var("STIN_BENCH").is_err() {
        return;
    }
    const SR: f32 = 48_000.0;
    let v = values(&[
        (idx::GEN, 1.0),
        (idx::ARP_ON, 1.0),
        (idx::ARP_RATE, 4.0),
        (idx::STRUM_ON, 1.0),
        (idx::GROOVE_ON, 1.0),
        (idx::RESHAPE_ON, 1.0),
        (idx::ECHO, 4.0),
        (idx::SCALE_ON, 1.0),
    ]);
    for (name, v) in [("every stage", v), ("bass", values(&[(idx::GEN, 2.0)])), ("chords + arp", values(&[(idx::ARP_ON, 1.0)]))] {
        let mut ks = Keystone::new();
        ks.set_values(&v);
        let mut out = Box::<NoteBuf>::default();
        let on: Vec<InstEvent> = [57u8, 60, 64]
            .iter()
            .enumerate()
            .map(|(i, &key)| InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 0.8, id: i as i32 + 1, tuning: 0.0 } })
            .collect();
        let s = SR as f64 * 60.0 / 126.0;
        let blocks = 20_000;
        let t = std::time::Instant::now();
        for b in 0..blocks {
            let ctx = ProcessCtx { sample_rate: SR, bpm: 126.0, beat: b as f64 * 128.0 / s, playing: true };
            ks.process(if b == 0 && name != "bass" { &on } else { &[] }, 128, &ctx, &mut out);
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / blocks as f64;
        println!("keystone {name}: {us:.2} us per 128-sample block");
        assert!(us < 40.0, "{name}: {us} us");
    }
}
