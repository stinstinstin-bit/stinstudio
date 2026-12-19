//! Lyric's audio callback never allocates: every mode, the Tune, Voice, Clean and Talk
//! variants, every Legacy flavour and factory preset, across block sizes, with row changes (mode
//! and flavour switches, look-ahead, engines, Live), whole value sets and Edit renders arriving
//! by `swap_data`, MIDI notes, keyed and sidechain calls and resets on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::kit::{preset_values, to_normalized, values_box};
use wave_engine::dsp::suite::lyric::edit::EditTake;
use wave_engine::dsp::suite::lyric::params::{self, idx, N};
use wave_engine::dsp::suite::lyric::presets::PRESETS;
use wave_engine::dsp::suite::lyric::Lyric;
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
/// `change(block_index, lyric)` between blocks. Everything it touches is allocated up front.
fn drive(f: &mut Lyric, seconds: f32, mut change: impl FnMut(usize, &mut Lyric)) {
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
            let f0 = 220.0 * (1.0 + 0.02 * (t * 5.5 * std::f32::consts::TAU).sin()) * if (t * 0.7).fract() < 0.5 { 1.0 } else { 1.26 };
            let voice = 0.3 * (t * f0 * std::f32::consts::TAU).sin()
                + 0.12 * (t * 2.0 * f0 * std::f32::consts::TAU).sin()
                + 0.06 * (t * 3.0 * f0 * std::f32::consts::TAU).sin();
            l[i] = voice + 0.01 * noise + 0.1 * kick;
            r[i] = voice - 0.01 * noise + 0.1 * kick;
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
fn lyric_never_allocates_in_the_audio_callback() {
    // the counter itself works
    arm(true);
    std::hint::black_box(vec![1u8; 16]);
    arm(false);
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let table = params::table();
    // a render for Edit, made off the audio thread
    let take: Vec<f32> = (0..48_000).map(|i| 0.3 * (i as f32 * 220.0 / SR * std::f32::consts::TAU).sin()).collect();
    let mut t = EditTake::analyze(&take, &take, SR);
    if let Some(n) = t.notes.first_mut() {
        n.shift = 150.0;
    }
    let render = t.to_render(0.0, 128.0);
    // (mode, extra rows): every mode, the Tune and Talk variants, every Legacy flavour
    let setups: Vec<(usize, Vec<(usize, f32)>)> = vec![
        (0, vec![]),
        (0, vec![(idx::DETECT, 1.0), (idx::FLAVOUR, 1.0)]),
        (0, vec![(idx::NOTES, 1.0), (idx::MV_DEPTH, 60.0), (idx::CHORD, 100.0), (idx::SONG_CHORD, 145.0)]),
        (1, vec![]),
        (2, vec![(idx::V_HARMONY, 80.0), (idx::V_LOOSE, 50.0), (idx::V_DRIVE, 12.0)]),
        (2, vec![(idx::V_HARMONY, 80.0), (params::hrow(0, idx::H_TYPE), 3.0), (params::hrow(1, idx::H_TYPE), 2.0), (idx::QUALITY, 1.0)]),
        (3, vec![]),
        (3, vec![(idx::L_LOOK, 2.0), (idx::L_MUSIC, 80.0)]),
        (4, vec![(idx::C_HUM, 100.0), (idx::C_CLICKS, 100.0), (idx::C_BREATHS, 6.0)]),
        (4, vec![(idx::C_LISTEN, 1.0), (idx::C_LEARN, 1.0)]),
        (5, vec![(idx::T_ENGINE, 0.0)]),
        (5, vec![(idx::T_ENGINE, 1.0), (idx::T_CARRIER, 5.0)]),
        (5, vec![(idx::T_ENGINE, 2.0)]),
        (5, vec![(idx::T_ENGINE, 3.0)]),
        (5, vec![(idx::T_ENGINE, 4.0), (idx::T_CARRIER, 6.0)]),
        (6, vec![(idx::LEGACY, 0.0)]),
        (6, vec![(idx::LEGACY, 1.0)]),
        (6, vec![(idx::LEGACY, 2.0)]),
        (6, vec![(idx::LEGACY, 3.0)]),
        (6, vec![(idx::LEGACY, 4.0)]),
    ];
    for (mode, extra) in setups {
        let mut v = values_box::<N>(table);
        v[idx::MODE] = mode as f32;
        v[idx::TH_SEND] = 25.0;
        for (r, x) in &extra {
            v[*r] = *x;
        }
        let mut sets: Vec<Option<FxData>> = (0..4)
            .map(|i| {
                let mut b = v.clone();
                b[idx::MIX] = 40.0 + 20.0 * i as f32;
                b[idx::SPEED] = 5.0 + 30.0 * i as f32;
                Some(b as FxData)
            })
            .collect();
        let mut renders: Vec<Option<FxData>> = (0..2).map(|_| Some(Box::new(render.clone()) as FxData)).collect();
        let changes = [
            row(idx::SPEED, 0.0),
            row(idx::MODE, ((mode + 1) % 7) as f32),
            row(idx::MODE, mode as f32),
            row(idx::V_HARMONY, 50.0),
            row(idx::T_ENGINE, 3.0),
            row(idx::C_N1 + 2, 9.0),
            row(idx::L_LOOK, 1.0),
            row(idx::DETECT, 1.0),
            row(idx::TH_STYLE, 4.0),
            row(idx::LEGACY, 4.0),
            row(params::L_RIDER + 8, 1.0),
            row(idx::QUALITY, 1.0),
            row(idx::SONG_KEY, 5.0),
        ];
        let mut g = Lyric::new();
        g.set_values(&v[..]);
        g.prepare(SR, 4096);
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
            if k % 41 == 7 {
                if let Some(b) = renders[(k / 41) % 2].take() {
                    drop(g.swap_data(b));
                }
            }
            if k % 3 == 0 {
                g.note_on(60 + (k % 12) as u8);
            }
            if k % 3 == 1 {
                g.note_off(60 + ((k + 6) % 12) as u8);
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
        let mut g = Lyric::new();
        g.set_values(&v[..]);
        g.prepare(SR, 4096);
        drive(&mut g, 1.0, |k, g| {
            if k % 7 == 3 {
                let (id, x) = row(idx::MIX, 30.0 + (k % 70) as f32);
                g.set_plugin_param(id, x);
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "{}", p.name);
    }
}
