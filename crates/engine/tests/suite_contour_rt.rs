//! Contour's audio callback never allocates: every mode and compat voice, every factory
//! preset, across block sizes, with rows moving (mode and voice switches that crossfade, lane
//! bands, patterns, slots, scratch, hold), whole value sets and new curves arriving by
//! `swap_data`, Warp's maps for the Classic Warp voice, keyed calls, note-ons and note events,
//! song swing / scale setters and resets on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::contour::data::Patterns;
use wave_engine::dsp::suite::contour::params::{self, idx, N};
use wave_engine::dsp::suite::contour::presets::PRESETS;
use wave_engine::dsp::suite::contour::Contour;
use wave_engine::dsp::suite::kit::{preset_values, to_normalized, values_box};
use wave_engine::processor::{FxData, ProcessCtx, Processor};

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
const SIZES: [usize; 10] = [1, 16, 37, 64, 128, 333, 512, 1000, 2048, 4096];

fn arm(on: bool) {
    ARMED.with(|a| a.set(on));
}

fn row(i: usize, value: f32) -> (u32, f32) {
    (i as u32, to_normalized(&params::PARAMS[i], value))
}

/// Runs `c` for about `seconds` of audio across every block size, calling `change(k, c)`
/// between blocks. Everything it touches is allocated up front.
fn drive(c: &mut Contour, seconds: f32, mut change: impl FnMut(usize, &mut Contour)) {
    let mut l = vec![0f32; 4096];
    let mut r = vec![0f32; 4096];
    let mut key = vec![0f32; 4096];
    let total = (seconds * SR) as usize;
    let mut done = 0usize;
    let mut k = 0usize;
    let mut beat = 0.0f64;
    let mut seed = 1u32;
    arm(true);
    while done < total {
        let n = SIZES[k % SIZES.len()].min(total - done);
        for i in 0..n {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 9) as f32 / (1u32 << 23) as f32 - 1.0;
            let t = (done + i) as f32 / SR;
            let kick = if (t * 2.0).fract() < 0.08 { (t * 60.0 * std::f32::consts::TAU).sin() } else { 0.0 };
            l[i] = 0.3 * (t * 55.0 * std::f32::consts::TAU).sin() + 0.1 * noise + 0.4 * kick;
            r[i] = 0.3 * (t * 55.0 * std::f32::consts::TAU).sin() - 0.1 * noise + 0.4 * kick;
            key[i] = kick;
        }
        let ctx = ProcessCtx { sample_rate: SR, bpm: 128.0, beat, playing: (k / 7) % 3 != 2 };
        if k & 1 == 0 {
            c.process(&mut l[..n], &mut r[..n], &ctx);
        } else {
            c.process_keyed(&mut l[..n], &mut r[..n], &key[..n], &ctx);
        }
        assert!(l[..n].iter().chain(&r[..n]).all(|x| x.is_finite()));
        change(k, c);
        beat += n as f64 / SR as f64 * 128.0 / 60.0;
        done += n;
        k += 1;
    }
    arm(false);
}

#[test]
fn contour_never_allocates_in_the_audio_callback() {
    arm(true);
    std::hint::black_box(vec![1u8; 16]);
    arm(false);
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let t = &params::PARAMS;
    // (mode, voice row, voice)
    let kinds: [(f32, Option<usize>, f32); 9] = [
        (0.0, None, 0.0),
        (1.0, None, 0.0),
        (2.0, None, 0.0),
        (3.0, None, 0.0),
        (4.0, None, 0.0),
        (1.0, Some(idx::PUMP_VOICE), 1.0),
        (2.0, Some(idx::TIME_VOICE), 1.0),
        (2.0, Some(idx::TIME_VOICE), 2.0),
        (3.0, Some(idx::FILTER_VOICE), 1.0),
    ];
    for (mode, vr, voice) in kinds {
        let mut v = values_box::<N>(t);
        v[idx::MODE] = mode;
        if let Some(i) = vr {
            v[i] = voice;
        }
        let mut sets: Vec<Option<FxData>> = (0..3)
            .map(|i| {
                let mut b = v.clone();
                b[idx::MIX] = 50.0 + 20.0 * i as f32;
                b[idx::PATTERN] = i as f32;
                Some(b as FxData)
            })
            .collect();
        let mut curves: Vec<Option<FxData>> = vec![Some(Patterns::factory() as FxData), Some(Patterns::neutral() as FxData)];
        let mut maps: Option<FxData> = Some(Box::new(wave_engine::dsp::warp::factory_maps()));
        let changes = [
            row(idx::PATTERN, 4.0),
            row(params::lane_first(params::L_VOLUME) + params::LR_BAND, 1.0),
            row(params::lane_first(params::L_FILTER), 80.0),
            row(params::lane_first(params::L_PITCH), 60.0),
            row(params::lane_first(params::L_TIME), 100.0),
            row(params::lane_first(params::L_LIQUID), 50.0),
            row(params::lane_first(params::L_CRUSH), 50.0),
            row(params::lane_first(params::L_NOISE), 50.0),
            row(idx::BAND, 3.0),
            row(idx::SQ, 60.0),
            row(idx::T_SLOT, 8.0),
            row(idx::T_SCRATCH, -50.0),
            row(idx::T_SCRATCH, 0.0),
            row(idx::T_HOLD, 1.0),
            row(idx::T_HOLD, 0.0),
            row(idx::FI_TYPE, 22.0),
            row(idx::FI2_ON, 1.0),
            row(idx::G_EUCLID, 5.0),
            row(idx::G_BAND, 2.0),
            row(idx::TRIGGER, 2.0),
            row(idx::TRIGGER, 1.0),
            row(idx::TRIGGER, 0.0),
            row(idx::ECO, 1.0),
            row(idx::MODE, (mode + 1.0) % 5.0),
            row(idx::MODE, mode),
        ];
        let mut c = Contour::new();
        c.set_values(&v[..]);
        c.prepare(SR, 4096);
        if let Some(m) = maps.take() {
            drop(c.swap_data(m));
        }
        drive(&mut c, 3.0, |k, c| {
            if k % 5 == 0 {
                let (id, x) = changes[(k / 5) % changes.len()];
                c.set_plugin_param(id, x);
            }
            if k % 23 == 11 {
                if let Some(b) = sets[(k / 23) % 3].take() {
                    drop(c.swap_data(b));
                }
            }
            if k % 41 == 13 {
                if let Some(b) = curves[(k / 41) % 2].take() {
                    drop(c.swap_data(b));
                }
            }
            if k % 13 == 6 {
                c.note_ons(&[0, 7]);
                c.note_events(&[(0, 60 + (k % 12) as u8, 0.8), (3, 61, 0.0)]);
                c.set_song_swing((k % 4) as f32 * 0.1);
                c.set_scale(Some((9, 0b1010_1101_0101)));
            }
            if k % 97 == 50 {
                c.reset();
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "mode {mode}, voice {voice}");
        drop(c);
    }

    for p in PRESETS {
        let mut v = values_box::<N>(t);
        preset_values(t, p, &mut v[..]).unwrap();
        let mut c = Contour::new();
        c.set_values(&v[..]);
        c.prepare(SR, 4096);
        drive(&mut c, 1.0, |k, c| {
            if k % 9 == 4 {
                c.set_plugin_param(idx::MIX as u32, ((k % 5) as f32) * 0.25);
                c.set_plugin_param(idx::DEPTH as u32, ((k % 3) as f32) * 0.5);
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "preset {}", p.name);
    }
}
