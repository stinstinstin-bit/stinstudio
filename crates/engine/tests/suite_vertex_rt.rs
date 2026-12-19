//! Vertex's audio callback never allocates: every preset, every engine, oscillator mode,
//! filter family, quality, voicing, routing and arp mode, across block sizes, with notes,
//! bends, controllers, parameter changes and data swaps on the way; and the M3 features
//! (layers in every mode and Morph, per-note expression, the audio input, tuning tables, the
//! Suite slot hosting Forge, multi-out).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::kit::{preset_values, to_normalized};
use wave_engine::dsp::suite::vertex::acid::{roll, AcidBank};
use wave_engine::dsp::suite::vertex::classic::{ClassicPatch, CLASSIC_PARAM_BASE};
use wave_engine::dsp::suite::vertex::mpe::{ExprEvent, ExprKind};
use wave_engine::dsp::suite::vertex::params::{self as pr, COUNT};
use wave_engine::dsp::suite::vertex::presets::{self, PRESETS};
use wave_engine::dsp::suite::vertex::{LayerEngine, MultiOut, Vertex};
use wave_engine::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};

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

fn row(id: &str) -> usize {
    pr::index_of(id).unwrap_or_else(|| panic!("no row {id}"))
}

/// The normalized value of row `id` at plain value `v`.
fn norm(id: &str, v: f32) -> f32 {
    to_normalized(&pr::params()[row(id)], v)
}

/// Mid-run parameter changes: every mode row through its choices, and a few knobs.
fn changes() -> Vec<(u32, f32)> {
    let mut out = vec![];
    for (id, n) in [
        ("osca_mode", 11),
        ("oscb_mode", 11),
        ("tuning", 7),
        ("f1_family", 9),
        ("f2_family", 9),
        ("f1_comb_type", 5),
        ("f1_char_type", 7),
        ("note_mode", 6),
        ("busa_s1_type", 15),
        ("busb_s2_type", 15),
        ("busa_split", 5),
        ("osca_wave", 6),
        ("osca_shape_model", 7),
        ("osca_phys_model", 5),
        ("osca_source", 7),
        ("quality", 3),
        ("voicing", 3),
        ("filter_route", 4),
        ("arp_mode", 7),
        ("osca_warp1", 18),
        ("osca_unison", 16),
    ] {
        let d = &pr::params()[row(id)];
        let max = d.max as i32;
        let min = d.min as i32;
        for k in 0..n.min(max - min + 1) {
            out.push((row(id) as u32, to_normalized(d, (min + k) as f32)));
        }
    }
    out.push((row("oscb_on") as u32, 1.0));
    out.push((row("acid_voice") as u32, 1.0));
    out.push((row("voice_split") as u32, 1.0));
    out.push((row("busa_send") as u32, 0.8));
    out.push((row("busb_send") as u32, 0.6));
    out.push((row("bus_route") as u32, 1.0));
    out.push((row("gesture_on") as u32, 1.0));
    out.push((row("acid_pattern") as u32, norm("acid_pattern", 2.0)));
    out.push((row("acid_voice") as u32, 0.0));
    out.push((row("sub_on") as u32, 1.0));
    out.push((row("noise_on") as u32, 1.0));
    out.push((row("bus_on") as u32, 0.0));
    out.push((row("bus_on") as u32, 1.0));
    out.push((row("cutoff") as u32, 0.2));
    out.push((row("position") as u32, 0.9));
    out.push((row("engine") as u32, norm("engine", 1.0)));
    out.push((CLASSIC_PARAM_BASE, 0.3));
    out.push((row("engine") as u32, norm("engine", 0.0)));
    out.push((row("arp_mode") as u32, 0.0));
    out
}

fn events(i: usize, n: usize) -> Vec<InstEvent> {
    let mut ev = Vec::with_capacity(8);
    let key = 36 + ((i * 7) % 48) as u8;
    match i % 6 {
        0 => {
            for (j, k) in [key, key + 4, key + 7, key + 12].into_iter().enumerate() {
                ev.push(InstEvent { offset: 0, msg: InstMsg::NoteOn { key: k, vel: 0.8, id: (i * 4 + j) as i32, tuning: 0.0 } });
            }
        }
        1 => ev.push(InstEvent { offset: (n / 2) as u32, msg: InstMsg::Bend(0.8) }),
        2 => ev.push(InstEvent { offset: 0, msg: InstMsg::Control { cc: 1, value: 0.7 } }),
        3 => {
            let k = 36 + (((i - 3) * 7) % 48) as u8;
            for (j, k) in [k, k + 4, k + 7, k + 12].into_iter().enumerate() {
                ev.push(InstEvent { offset: (n - 1) as u32, msg: InstMsg::NoteOff { key: k, id: ((i - 3) * 4 + j) as i32 } });
            }
        }
        4 => ev.push(InstEvent { offset: 0, msg: InstMsg::Control { cc: 64, value: (i % 12 < 6) as u8 as f32 } }),
        _ => ev.push(InstEvent { offset: 0, msg: InstMsg::Bend(0.5) }),
    }
    ev
}

#[test]
fn vertex_never_allocates_in_the_audio_callback() {
    // the counter itself works
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let defs = pr::params();
    let changes = changes();
    let sizes = [16usize, 64, 128, 512, 1000, 2048, 37];
    let mut l = vec![0f32; 2048];
    let mut r = vec![0f32; 2048];
    let classic = wave_engine::poly::presets::all()[7].patch;
    let all: Vec<_> = presets::list().collect();
    for (k, p) in all.iter().enumerate() {
        // M3's library is long: a shorter run each (every change still comes round)
        let blocks = if k < PRESETS.len() { 400 } else { 120 };
        let mut v = vec![0f32; COUNT];
        preset_values(defs, &p.preset, &mut v).unwrap();
        let mut x = Vertex::new();
        x.set_values(&v);
        x.prepare(SR, 2048);
        // everything the run will hand over, made before the callback starts
        let next = all[(k + 1) % all.len()];
        let mut vb: Box<[f32; COUNT]> = Box::new([0.0; COUNT]);
        preset_values(defs, &next.preset, &mut vb[..]).unwrap();
        let mut bank = Box::new(AcidBank::default());
        for (j, pat) in bank.patterns.iter_mut().enumerate() {
            roll(pat, j as u32 + 1, 0.7, 0.3, 0.2, &[]);
        }
        let mut swaps: Vec<Option<wave_engine::processor::FxData>> = vec![Some(vb), Some(bank), Some(Box::new(ClassicPatch(classic)))];
        let evs: Vec<Vec<InstEvent>> = (0..blocks).map(|i| events(i, sizes[i % sizes.len()])).collect();
        let mut returned = Vec::with_capacity(8);
        let mut beat = 0.0;
        ARMED.with(|a| a.set(true));
        for (i, ev) in evs.iter().enumerate() {
            let n = sizes[i % sizes.len()];
            let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: true };
            x.process(ev, &mut l[..n], &mut r[..n], &ctx);
            beat += n as f64 * BPM / (60.0 * SR as f64);
            if i % 8 == 7 {
                let (id, val) = changes[(k * 13 + i / 8) % changes.len()];
                x.set_plugin_param(id, val);
            }
            let at = [blocks / 4, blocks / 2, 3 * blocks / 4];
            if let Some(w) = at.iter().position(|&a| a == i) {
                if let Some(d) = swaps[w].take() {
                    returned.push(x.swap_data(d));
                }
            }
        }
        ARMED.with(|a| a.set(false));
        let n = ALLOCS.with(|n| n.replace(0));
        assert_eq!(n, 0, "{}: {n} allocations in the audio callback", p.preset.name);
        assert!(l.iter().chain(r.iter()).all(|s| s.is_finite()), "{}", p.preset.name);
        drop(returned);
    }
}

/// The M3 features on the audio thread: Layer B in every mode and a morph sweep, per-note
/// expression, the audio input, a tuning table and the Suite slot (Forge) swapped in,
/// multi-out, across block sizes, with every M3 row moving.
#[test]
fn m3_features_never_allocate() {
    let defs = pr::params();
    let sizes = [16usize, 64, 128, 512, 1000, 2048, 37];
    let mut bufs = vec![vec![0f32; 2048]; 8];
    let src: Vec<f32> = (0..2048).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    for name in ["Acid Start", "Lantern Saw", "Felt Keys", "Grain Halo", "Rhodes Haze", "Wonky Bass"] {
        let p = presets::find(name).unwrap();
        let mut v = vec![0f32; COUNT];
        preset_values(defs, &p.preset, &mut v).unwrap();
        let mut x = Vertex::new();
        x.set_values(&v);
        x.prepare(SR, 2048);
        // made before the callback: Layer B, a tuning table, Forge for the Suite slot
        let mut b = Vertex::new();
        let mut vb = vec![0f32; COUNT];
        preset_values(defs, &presets::find("Acid Voice Only").unwrap().preset, &mut vb).unwrap();
        b.set_values(&vb);
        b.prepare(SR, 2048);
        let mut t = wave_engine::dsp::suite::vertex::tuning::TuningTable::default();
        wave_engine::dsp::suite::vertex::tuning::key_table(2, 2, &mut t.cents);
        let mut forge = wave_engine::dsp::suite::forge::Forge::new();
        wave_engine::processor::Processor::prepare(&mut forge, SR, wave_engine::dsp::suite::vertex::TICK);
        let slot = wave_engine::dsp::suite::vertex::suite_slot::SuiteSlotData { slot: 1, engine: Some(Box::new(forge)) };
        let mut swaps: Vec<Option<wave_engine::processor::FxData>> =
            vec![Some(Box::new(LayerEngine(Some(Box::new(b))))), Some(Box::new(t)), Some(Box::new(slot))];
        let mut changes = vec![];
        for (id, n) in [("layer_mode", 6), ("tuning", 7), ("suite2_pos", 4), ("mpe", 2), ("layer_note_feed", 2)] {
            let d = &defs[row(id)];
            for k in 0..n {
                changes.push((row(id) as u32, to_normalized(d, k as f32)));
            }
        }
        for m in [0.0, 0.3, 0.7, 1.0] {
            changes.push((row("morph") as u32, m));
        }
        changes.push((row("layer_mode") as u32, norm("layer_mode", 5.0)));
        let evs: Vec<Vec<InstEvent>> = (0..300).map(|i| events(i, sizes[i % sizes.len()])).collect();
        let exs: Vec<Vec<ExprEvent>> = (0..300)
            .map(|i| {
                let kind = [ExprKind::Pressure, ExprKind::Bend, ExprKind::Timbre, ExprKind::ReleaseVel][i % 4];
                vec![
                    ExprEvent { offset: 0, id: ((i / 6) * 24) as i32, kind, value: 0.4 },
                    ExprEvent { offset: 0, id: i32::MIN, kind: ExprKind::Pressure, value: 0.6 },
                ]
            })
            .collect();
        let mut returned = Vec::with_capacity(8);
        let mut beat = 0.0;
        ARMED.with(|a| a.set(true));
        for i in 0..300 {
            let n = sizes[i % sizes.len()];
            let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: true };
            x.set_input(&src[..n], &src[..n]);
            let [l, r, al, ar, bl, br, ll, lr] = &mut bufs[..] else { unreachable!() };
            if i % 2 == 0 {
                let mut out =
                    MultiOut { a: (&mut al[..n], &mut ar[..n]), b: (&mut bl[..n], &mut br[..n]), low: (&mut ll[..n], &mut lr[..n]) };
                x.process_multi(&evs[i], &exs[i], &mut l[..n], &mut r[..n], &mut out, &ctx);
            } else {
                x.process_expr(&evs[i], &exs[i], &mut l[..n], &mut r[..n], &ctx);
            }
            beat += n as f64 * BPM / (60.0 * SR as f64);
            if i % 5 == 4 {
                let (id, val) = changes[(i / 5) % changes.len()];
                x.set_plugin_param(id, val);
            }
            if i % 50 == 25 {
                x.set_suite_param(1, 0, 0.7);
            }
            if let Some(w) = [10usize, 20, 30].iter().position(|&a| a == i) {
                if let Some(d) = swaps[w].take() {
                    returned.push(x.swap_data(d));
                }
            }
        }
        ARMED.with(|a| a.set(false));
        let n = ALLOCS.with(|n| n.replace(0));
        assert_eq!(n, 0, "{name}: {n} allocations in the audio callback");
        assert!(bufs.iter().flatten().all(|s| s.is_finite()), "{name}");
        drop(returned);
    }
}
