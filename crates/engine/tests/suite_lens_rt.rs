//! Lens's audio callback never allocates: every view, every preset, at several rates, across
//! odd block sizes, with a reference on the key, settings moving while it plays (one knob at a
//! time and whole sets swapped in), transport stops and starts, resets and a measurement restart.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::kit;
use wave_engine::dsp::suite::lens::params::{self, idx, N, PRESETS, TABLE};
use wave_engine::dsp::suite::lens::Lens;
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

/// A whole parameter set, boxed off the audio thread.
fn set_box(f: impl Fn(&mut [f32; N])) -> FxData {
    let mut b = kit::values_box::<N>(&TABLE);
    f(&mut b);
    b
}

#[test]
fn lens_never_allocates_in_the_audio_callback() {
    // the counter itself works
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    // every preset, then every view and every compare mode on the defaults, with the
    // heaviest spectrum settings in the mix
    let mut runs: Vec<[f32; N]> = PRESETS
        .iter()
        .map(|p| {
            let mut v = *kit::values_box::<N>(&TABLE);
            kit::preset_values(&TABLE, p, &mut v[..]).unwrap();
            v
        })
        .collect();
    for view in 0..params::VIEWS.len() {
        for cmp in 0..params::COMPARES.len() {
            let mut v = *kit::values_box::<N>(&TABLE);
            v[idx::VIEW] = view as f32;
            v[idx::COMPARE] = cmp as f32;
            v[idx::PRISM] = (view % params::PRISM_OPTS.len()) as f32;
            v[idx::SONG_SECTION] = (view % 3) as f32;
            v[idx::SONG_DROP] = 1.0;
            runs.push(v);
        }
    }

    let sizes = [64usize, 1, 37, 512, 4096, 8192, 333];
    let mut l = vec![0f32; 8192];
    let mut r = vec![0f32; 8192];
    let mut kl = vec![0f32; 8192];
    let mut kr = vec![0f32; 8192];
    for (k, v) in runs.iter().enumerate() {
        let sr = [44_100.0f32, 48_000.0, 96_000.0, 192_000.0][k % 4];
        let mut fx = Lens::default();
        fx.set_values(&v[..]);
        fx.prepare(sr, 8192);
        // settings sets built here, off the audio thread, swapped in while it plays
        let mut next: Vec<FxData> = vec![
            set_box(|b| {
                *b = runs[(k + 1) % runs.len()];
            }),
            set_box(|b| {
                *b = *v;
                b[idx::FFT] = (params::FFT_SIZES.len() - 1) as f32;
                b[idx::BASS_FFT] = 1.0;
                b[idx::PRISM] = 3.0;
            }),
            set_box(|b| *b = *v),
        ];
        let mut back: Vec<FxData> = Vec::with_capacity(8);
        let mut seed = 1u32;
        let mut t = 0u64;
        let total = (sr * 6.0) as u64;
        let mut i = 0;
        ARMED.with(|a| a.set(true));
        while t < total {
            let n = sizes[i % sizes.len()];
            for j in 0..n {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let x = (seed as f32 / u32::MAX as f32 - 0.5) * 0.6;
                let ph = (t + j as u64) as f32 * 55.0 / sr;
                let bass = 0.4 * (std::f32::consts::TAU * ph.fract()).sin();
                l[j] = x + bass;
                r[j] = 0.5 * x - bass;
                kl[j] = 0.7 * x + bass;
                kr[j] = 0.7 * x + bass;
            }
            // the transport stops for a moment once
            let playing = !(200..220).contains(&i);
            let ctx = ProcessCtx { sample_rate: sr, bpm: 128.0, beat: t as f64 / sr as f64 * 128.0 / 60.0, playing };
            match i % 3 {
                0 => fx.process(&mut l[..n], &mut r[..n], &ctx),
                1 => {
                    let key = Sidechain { mono: &kl[..n], l: &kl[..n], r: &kr[..n] };
                    fx.process_sidechain(&mut l[..n], &mut r[..n], key, &ctx)
                }
                _ => {
                    let key = Sidechain { mono: &kl[..n], l: &[], r: &[] };
                    fx.process_sidechain(&mut l[..n], &mut r[..n], key, &ctx)
                }
            }
            if i % 2 == 0 {
                let mut m = [0f32; 32];
                fx.meters(&mut m);
                std::hint::black_box(fx.snapshot());
            }
            t += n as u64;
            i += 1;
            // settings move while it plays: knobs one at a time, whole sets, a jump, a restart
            if i % 50 == 25 {
                let p = (i / 50) % N;
                fx.set_plugin_param(p as u32, ((i * 7919) % 101) as f32 / 100.0);
            }
            if i % 120 == 60 {
                if let Some(d) = next.pop() {
                    if let Some(old) = fx.swap_data(d) {
                        back.push(old);
                    }
                }
            }
            if i == 150 {
                fx.reset();
            }
            if i == 260 {
                fx.reset_measurement();
            }
        }
        ARMED.with(|a| a.set(false));
        drop(back);
        let n = ALLOCS.with(|n| n.replace(0));
        assert_eq!(n, 0, "run {k} at {sr} Hz: {n} allocations in the audio callback");
    }
}
