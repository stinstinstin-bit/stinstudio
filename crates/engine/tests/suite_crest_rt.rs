//! Crest's audio callback never allocates: every mode and Legacy device, every factory preset,
//! across block sizes, with row changes mid-run (style, look-ahead, quality, DC, Delta, clip
//! shape / bands / Where, Master's style and clip, mode switches that duck), whole value sets
//! arriving by `swap_data`, old parameter blocks by `set_params`, resets and parks.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::catalog::{new_fx, param_block};
use wave_engine::dsp::suite::crest::params::{idx, N, TABLE};
use wave_engine::dsp::suite::crest::presets::PRESETS;
use wave_engine::dsp::suite::crest::Crest;
use wave_engine::dsp::suite::kit::{preset_values, to_normalized, values_box};
use wave_engine::model::FxKind;
use wave_engine::processor::{FxData, ParamBlock, ProcessCtx, Processor};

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
    (i as u32, to_normalized(&TABLE[i], value))
}

/// Runs `c` for about `seconds` on a test signal across every block size, calling
/// `change(block_index, crest)` between blocks. Everything it touches is allocated up front.
fn drive(c: &mut Crest, seconds: f32, mut change: impl FnMut(usize, &mut Crest)) {
    let mut l = vec![0f32; 4096];
    let mut r = vec![0f32; 4096];
    let total = (seconds * SR) as usize;
    let mut done = 0usize;
    let mut k = 0usize;
    let mut seed = 1u32;
    arm(true);
    while done < total {
        let n = SIZES[k % SIZES.len()].min(total - done);
        for i in 0..n {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 9) as f32 / (1u32 << 23) as f32 - 1.0;
            let t = (done + i) as f32 / SR;
            let kick = if (t * 2.0).fract() < 0.08 { (t * 60.0 * std::f32::consts::TAU).sin() } else { 0.0 };
            l[i] = 0.4 * (t * 55.0 * std::f32::consts::TAU).sin() + 0.15 * noise + 0.8 * kick;
            r[i] = 0.4 * (t * 55.0 * std::f32::consts::TAU).sin() - 0.15 * noise + 0.8 * kick;
        }
        let ctx = ProcessCtx { sample_rate: SR, bpm: 128.0, beat: done as f64 / SR as f64 * 128.0 / 60.0, playing: (k / 7) % 3 != 2 };
        c.process(&mut l[..n], &mut r[..n], &ctx);
        assert!(l[..n].iter().chain(&r[..n]).all(|x| x.is_finite()));
        change(k, c);
        done += n;
        k += 1;
    }
    arm(false);
}

fn blocks() -> (ParamBlock, ParamBlock) {
    let mut fx = new_fx(1, FxKind::Limit, 128.0);
    fx.params.insert("gain".into(), 6.0);
    let lim = param_block(&fx);
    let mut fx = new_fx(1, FxKind::Master, 128.0);
    fx.params.insert("drive".into(), 6.0);
    fx.params.insert("clip".into(), 50.0);
    (lim, param_block(&fx))
}

#[test]
fn crest_never_allocates_in_the_audio_callback() {
    // the counter itself works
    arm(true);
    std::hint::black_box(vec![1u8; 16]);
    arm(false);
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let (lim, mas) = blocks();
    // every mode, with the rows that switch or duck changing mid-run
    let changes: [(u32, f32); 20] = [
        row(idx::STYLE, 8.0),
        row(idx::STYLE, 1.0),
        row(idx::LOOK, 1.5),
        row(idx::LQUAL, 4.0),
        row(idx::DC, 1.0),
        row(idx::DELTA, 1.0),
        row(idx::DITHER, 1.0),
        row(idx::MATCH, 1.0),
        row(idx::PLATFORM, 2.0),
        row(idx::C_SHAPE, 6.0),
        row(idx::C_BANDS, 3.0),
        row(idx::C_WHERE, 3.0),
        row(idx::C_QUAL, 4.0),
        row(idx::C_X1, 300.0),
        row(idx::M_STYLE, 9.0),
        row(idx::M_CLIP_SHAPE, 2.0),
        row(idx::M_CLIP_Q, 0.0),
        row(idx::M_LEVELER, 1.0),
        row(idx::GAIN, 12.0),
        row(idx::M_GLUE, 80.0),
    ];
    for mode in 0..4 {
        for legacy in 0..2 {
            if mode != 3 && legacy == 1 {
                continue;
            }
            let mut v = values_box::<N>(&TABLE);
            v[idx::MODE] = mode as f32;
            v[idx::LEGACY] = legacy as f32;
            v[idx::GAIN] = 6.0;
            v[idx::M_GAIN] = 6.0;
            v[idx::C_DRIVE] = 6.0;
            let mut c = Crest::new();
            c.set_values(&v[..]);
            c.prepare(SR, 4096);
            c.set_params(if legacy == 1 { &mas } else { &lim });
            let mut sets: Vec<Option<FxData>> = (0..8)
                .map(|k| {
                    let mut b = values_box::<N>(&TABLE);
                    b[idx::MODE] = ((mode + k / 3) % 4) as f32;
                    b[idx::STYLE] = k as f32;
                    b[idx::C_SHAPE] = k as f32;
                    b[idx::M_STYLE] = (9 - k) as f32;
                    Some(b as FxData)
                })
                .collect();
            let mut back: Vec<FxData> = Vec::with_capacity(16);
            drive(&mut c, 3.0, |k, c| {
                if k % 5 == 0 {
                    let (i, x) = changes[(k / 5) % changes.len()];
                    c.set_plugin_param(i, x);
                }
                if k % 23 == 11 {
                    let ns = sets.len();
                    if let Some(d) = sets[(k / 23) % ns].take() {
                        if let Some(b) = c.swap_data(d) {
                            back.push(b);
                        }
                    }
                }
                if k % 31 == 7 {
                    c.set_params(if k % 2 == 0 { &mas } else { &lim });
                }
                if k % 97 == 50 {
                    c.reset();
                }
                if k % 131 == 70 {
                    c.park();
                }
            });
            assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "mode {mode} legacy {legacy}");
            drop(back);
        }
    }
    // every preset, with its own Delta and quality toggled
    for p in PRESETS {
        let mut v = values_box::<N>(&TABLE);
        preset_values(&TABLE, p, &mut v[..]).unwrap();
        let mut c = Crest::new();
        c.set_values(&v[..]);
        c.prepare(SR, 4096);
        drive(&mut c, 1.0, |k, c| {
            if k % 9 == 4 {
                let (i, x) = row(idx::DELTA, (k / 9 % 2) as f32);
                c.set_plugin_param(i, x);
            }
            if k % 13 == 6 {
                let (i, x) = row(idx::LQUAL, (k / 13 % 5) as f32);
                c.set_plugin_param(i, x);
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "preset {}", p.name);
    }
}
