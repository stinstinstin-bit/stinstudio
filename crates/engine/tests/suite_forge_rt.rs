//! Forge's audio callback never allocates: every mode and Classic voice, every factory preset,
//! across block sizes, with row changes (mode switches, quality and band changes that duck),
//! whole value sets and Morph snapshots arriving by `swap_data`, keyed and sidechain calls,
//! song key / note / MIDI setters and resets on the way.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::forge::params::{self, N};
use wave_engine::dsp::suite::forge::presets::PRESETS;
use wave_engine::dsp::suite::forge::{Forge, MorphB};
use wave_engine::dsp::suite::kit::{preset_values, to_normalized, values_box};
use wave_engine::model::FxKind;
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
const SIZES: [usize; 10] = [1, 16, 37, 64, 128, 333, 512, 1000, 2048, 4096];

fn arm(on: bool) {
    ARMED.with(|a| a.set(on));
}

fn row(i: usize, value: f32) -> (u32, f32) {
    (i as u32, to_normalized(&params::table()[i], value))
}

/// Runs `f` for about `seconds` of audio on a test signal, across every block size, calling
/// `change(block_index, forge)` between blocks. Everything it touches is allocated up front.
fn drive(f: &mut Forge, seconds: f32, mut change: impl FnMut(usize, &mut Forge)) {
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
fn forge_never_allocates_in_the_audio_callback() {
    // the counter itself works
    arm(true);
    std::hint::black_box(vec![1u8; 16]);
    arm(false);
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let table = params::table();
    let kinds: [(f32, Option<usize>); 8] = [
        (0.0, None),
        (1.0, None),
        (2.0, None),
        (3.0, None),
        (4.0, None),
        (1.0, Some(params::D_VOICE)),
        (2.0, Some(params::S_VOICE)),
        (3.0, Some(params::W_VOICE)),
    ];

    // every mode and voice, with rows moving under it: the next mode, quality, bands, shapes,
    // phase and lookahead (ducks), modulation routes, Morph, Finish
    for (mode, voice) in kinds {
        let mut v = values_box::<N>(table);
        v[params::MODE] = mode;
        if let Some(vr) = voice {
            v[vr] = 1.0;
        }
        let mut sets: Vec<Option<FxData>> = (0..4)
            .map(|i| {
                let mut b = v.clone();
                b[params::OS] = i as f32;
                b[params::MIX] = 40.0 + 20.0 * i as f32;
                Some(b as FxData)
            })
            .collect();
        let mut morphs: Vec<Option<FxData>> = (0..2)
            .map(|i| {
                let mut b = v.clone();
                b[params::OUT] = -6.0 * i as f32;
                Some(Box::new(MorphB(b)) as FxData)
            })
            .collect();
        let changes = [
            row(params::OS, 4.0),
            row(params::OS, 0.0),
            row(params::D_BANDS, 5.0),
            row(params::D_SHAPE, 30.0),
            row(params::S_BANDS, 3.0),
            row(params::S_PHASE, 2.0),
            row(params::S_LOOK, 5.0),
            row(params::B_SLOPE, 7.0),
            row(params::MORPH_ON, 1.0),
            row(params::MORPH, 60.0),
            row(params::FIN_CLIP, 50.0),
            row(params::FIN_SQUASH, 50.0),
            row(params::MODE, (mode + 1.0) % 5.0),
            row(params::MODE, mode),
            row(params::OS, 2.0),
        ];
        let mut f = Forge::new();
        f.set_values(&v[..]);
        f.prepare(SR, 4096);
        f.set_song_key(Some(9));
        drive(&mut f, 3.0, |k, f| {
            if k % 5 == 0 {
                let (id, x) = changes[(k / 5) % changes.len()];
                f.set_plugin_param(id, x);
            }
            if k % 23 == 11 {
                if let Some(b) = sets[(k / 23) % 4].take() {
                    // the old set comes back: dropped (a free, not an allocation)
                    drop(f.swap_data(b));
                }
            }
            if k % 31 == 7 {
                if let Some(b) = morphs[(k / 31) % 2].take() {
                    drop(f.swap_data(b));
                }
            }
            if k % 17 == 3 {
                f.set_note(Some(40.0 + (k % 12) as f32), 0.8);
                f.set_midi(Some(1), (k % 10) as f32 * 0.1);
            }
            if k % 97 == 50 {
                f.reset();
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "mode {mode}, voice {voice:?}");
        drop(f);
    }

    // every factory preset, with a few rows moving
    for p in PRESETS {
        let mut v = values_box::<N>(table);
        preset_values(table, p, &mut v[..]).unwrap();
        let mut f = Forge::new();
        f.set_values(&v[..]);
        f.prepare(SR, 4096);
        drive(&mut f, 1.0, |k, f| {
            if k % 9 == 4 {
                f.set_plugin_param(params::MIX as u32, ((k % 5) as f32) * 0.25);
                f.set_plugin_param(params::BASS_DRIVE as u32, ((k % 3) as f32) * 0.5);
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "preset {}", p.name);
    }

    // the Classic voices as migrated inserts: the old effects' own blocks through set_params
    for kind in [FxKind::Sat, FxKind::Multiband, FxKind::Patina] {
        let defs = wave_engine::catalog::params(kind);
        let blocks: Vec<ParamBlock> = wave_engine::catalog::presets(kind)
            .iter()
            .map(|p| {
                let mut b = ParamBlock::default();
                for (i, d) in defs.iter().enumerate().take(b.values.len()) {
                    b.values[i] = p.params.get(d.id).copied().unwrap_or(d.def) as f32;
                }
                b
            })
            .collect();
        let mut f = Forge::classic(kind);
        f.prepare(SR, 4096);
        f.set_params(&blocks[0]);
        drive(&mut f, 1.0, |k, f| {
            if k % 13 == 6 {
                f.set_params(&blocks[(k / 13) % blocks.len()]);
            }
        });
        assert_eq!(ALLOCS.with(|n| n.replace(0)), 0, "{kind:?}");
    }
}
