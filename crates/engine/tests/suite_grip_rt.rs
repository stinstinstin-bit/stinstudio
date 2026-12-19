//! Grip's audio callback never allocates: every mode, model, gate character, Legacy flavour and
//! factory preset, across block sizes, with row changes (mode switches, band counts, look-ahead,
//! Character and oversampling: the structural ducks), whole value sets arriving by `swap_data`,
//! keyed and sidechain calls, note-ons and resets on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::grip::params::{self, N};
use wave_engine::dsp::suite::grip::presets::PRESETS;
use wave_engine::dsp::suite::grip::Grip;
use wave_engine::dsp::suite::kit::{preset_values, to_normalized, values_box};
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
const SIZES: [usize; 10] = [1, 16, 37, 64, 128, 333, 512, 1000, 2048, 4096];

fn arm(on: bool) {
    ARMED.with(|a| a.set(on));
}

fn row(i: usize, value: f32) -> (u32, f32) {
    (i as u32, to_normalized(&params::table()[i], value))
}

/// Runs `f` for about `seconds` of audio on a test signal, across every block size, calling
/// `change(block_index, grip)` between blocks. Everything it touches is allocated up front.
fn drive(f: &mut Grip, seconds: f32, mut change: impl FnMut(usize, &mut Grip)) {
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
        match k % 3 {
            0 => f.process(&mut l[..n], &mut r[..n], &ctx),
            1 => f.process_keyed(&mut l[..n], &mut r[..n], &key[..n], &ctx),
            _ => {
                let sc = Sidechain { mono: &key[..n], l: &key[..n], r: &key[..n] };
                f.process_sidechain(&mut l[..n], &mut r[..n], sc, &ctx);
            }
        }
        assert!(l[..n].iter().chain(&r[..n]).all(|x| x.is_finite()));
        change(k, f);
        beat += n as f64 / SR as f64 * 128.0 / 60.0;
        done += n;
        k += 1;
    }
    arm(false);
}

#[test]
fn grip_never_allocates_in_the_audio_callback() {
    // the counter itself works
    arm(true);
    std::hint::black_box(vec![1u8; 16]);
    arm(false);
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let table = params::table();
    // (mode, extra rows): every mode, a few models and characters, every Legacy flavour
    let setups: Vec<(f32, Vec<(usize, f32)>)> = vec![
        (0.0, vec![]),
        (0.0, vec![(params::MODEL, 4.0)]),
        (0.0, vec![(params::MODEL, 13.0)]),
        (0.0, vec![(params::MODEL, 6.0), (params::OS, 4.0)]),
        (0.0, vec![(params::BANDS, 5.0), (params::TRIG, 1.0)]),
        (0.0, vec![(params::TRIG, 3.0)]),
        (1.0, vec![(params::U_GHOST, 1.0)]),
        (2.0, vec![(params::G_CHAR, 0.0)]),
        (2.0, vec![(params::G_CHAR, 6.0), (params::TRIG, 2.0)]),
        (3.0, vec![]),
        (3.0, vec![(params::DS_BAND, 0.0)]),
        (4.0, vec![(params::T_ATTACK, 60.0)]),
        (5.0, vec![(params::LEG, 0.0)]),
        (5.0, vec![(params::LEG, 1.0)]),
        (5.0, vec![(params::LEG, 2.0)]),
        (5.0, vec![(params::LEG, 3.0)]),
    ];
    for (mode, extra) in setups {
        let mut v = values_box::<N>(table);
        v[params::MODE] = mode;
        for (r, x) in &extra {
            v[*r] = *x;
        }
        let mut sets: Vec<Option<FxData>> = (0..4)
            .map(|i| {
                let mut b = v.clone();
                b[params::MIX] = 40.0 + 20.0 * i as f32;
                b[params::THR] = -10.0 - 6.0 * i as f32;
                Some(b as FxData)
            })
            .collect();
        let changes = [
            row(params::THR, -30.0),
            row(params::BANDS, 3.0),
            row(params::LOOK, 8.0),
            row(params::CHAR, 2.0),
            row(params::OS, 3.0),
            row(params::STEREO, 5.0),
            row(params::XO + 1, 900.0),
            row(params::MODEL, 12.0),
            row(params::SC_HP, 200.0),
            row(params::DS_FREQ, 8000.0),
            row(params::MODE, (mode + 1.0) % 6.0),
            row(params::MODE, mode),
            row(params::L_COMP, -30.0),
            row(params::L_GATE + 9, 300.0),
            row(params::BANDS, 0.0),
        ];
        let mut g = Grip::new();
        g.set_values(&v[..]);
        g.prepare(SR, 4096);
        let notes = [0u32, 100, 900];
        drive(&mut g, 3.0, |k, g| {
            if k % 5 == 0 {
                let (id, x) = changes[(k / 5) % changes.len()];
                g.set_plugin_param(id, x);
            }
            if k % 23 == 11 {
                if let Some(b) = sets[(k / 23) % 4].take() {
                    drop(g.swap_data(b));
                }
            }
            if k % 3 == 0 {
                g.note_ons(&notes[..(k / 3) % 4]);
            }
            if k % 97 == 50 {
                g.reset();
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "mode {mode}, {extra:?}");
        drop(g);
    }

    // every factory preset, with a few rows moving
    for p in PRESETS {
        let mut v = values_box::<N>(table);
        preset_values(table, p, &mut v[..]).unwrap();
        let mut g = Grip::new();
        g.set_values(&v[..]);
        g.prepare(SR, 4096);
        drive(&mut g, 1.0, |k, g| {
            if k % 7 == 3 {
                let (id, x) = row(params::MIX, 30.0 + (k % 70) as f32);
                g.set_plugin_param(id, x);
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "{}", p.name);
    }
}
