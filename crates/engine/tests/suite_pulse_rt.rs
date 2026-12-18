//! Pulse's audio callback never allocates: every preset (all three modes), across block
//! sizes, with the sequencer, live notes, pads with note repeat and recording, pressure,
//! parameter changes (mode switches included) and data swaps (values, patterns, groove).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use wave_engine::dsp::suite::kit::{index_of, to_normalized};
use wave_engine::dsp::suite::pulse::genres::groove_bank;
use wave_engine::dsp::suite::pulse::groove::UserGroove;
use wave_engine::dsp::suite::pulse::params::{self as pr, COUNT};
use wave_engine::dsp::suite::pulse::presets::{self, PRESETS};
use wave_engine::dsp::suite::pulse::Pulse;
use wave_engine::processor::{FxData, InstEvent, InstMsg, Instrument, ProcessCtx};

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
    index_of(pr::params(), id).unwrap_or_else(|| panic!("no row {id}"))
}

/// Mid-run parameter changes: every mode, the groove pool, Perform, the main chain, a lane.
fn changes() -> Vec<(u32, f32)> {
    let mut out = vec![];
    for (id, v) in [
        ("mode", 1.0),
        ("perf_rate", 4.0),
        ("mode", 2.0),
        ("perf_rec", 1.0),
        ("mode", 0.0),
        ("groove", 3.0),
        ("swing", 60.0),
        ("life", 50.0),
        ("ghosts", 50.0),
        ("fill", 1.0),
        ("chain", 1.0),
        ("pump", 40.0),
        ("glue", 60.0),
        ("shape", 3.0),
        ("song_key", 5.0),
        ("k.bassvoice", 2.0),
        ("k.rumble", 50.0),
        ("l2.send_a", 50.0),
        ("l3.send_b", 50.0),
        ("l4.voice", 13.0),
        ("l1.bus", 2.0),
        ("pattern", 3.0),
    ] {
        let d = &pr::params()[row(id)];
        out.push((row(id) as u32, to_normalized(d, v)));
    }
    out
}

fn events(i: usize, n: usize) -> Vec<InstEvent> {
    let mut ev = Vec::with_capacity(4);
    let key = 36 + ((i * 5) % 24) as u8;
    match i % 5 {
        0 => ev.push(InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 0.8, id: i as i32, tuning: 0.0 } }),
        1 => ev.push(InstEvent { offset: (n / 2) as u32, msg: InstMsg::Control { cc: 1, value: 0.6 } }),
        2 => ev.push(InstEvent {
            offset: (n / 3) as u32,
            msg: InstMsg::NoteOn { key: key + 3, vel: 1.0, id: 10_000 + i as i32, tuning: 0.0 },
        }),
        3 => {
            let k = 36 + (((i - 3) * 5) % 24) as u8;
            ev.push(InstEvent { offset: (n - 1) as u32, msg: InstMsg::NoteOff { key: k, id: (i - 3) as i32 } });
            ev.push(InstEvent { offset: (n - 1) as u32, msg: InstMsg::NoteOff { key: k + 3, id: 10_000 + (i - 1) as i32 } });
        }
        _ => {}
    }
    ev
}

#[test]
fn pulse_never_allocates_in_the_audio_callback() {
    // the counter itself works
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let changes = changes();
    let sizes = [16usize, 64, 128, 512, 1000, 2048, 37];
    let mut l = vec![0f32; 2048];
    let mut r = vec![0f32; 2048];
    for (k, p) in PRESETS.iter().enumerate() {
        let mut x = Pulse::new();
        assert!(x.load_preset(p.name));
        x.prepare(SR, 2048);
        // everything the run will hand over, made before the callback starts
        let next = &PRESETS[(k + 1) % PRESETS.len()];
        let mut vb: Box<[f32; COUNT]> = Box::new([0.0; COUNT]);
        vb.copy_from_slice(&presets::values(next).unwrap());
        let mut swaps: Vec<Option<FxData>> = vec![Some(vb), Some(Box::new(groove_bank(k * 2))), Some(Box::new(UserGroove::default()))];
        let evs: Vec<Vec<InstEvent>> = (0..400).map(|i| events(i, sizes[i % sizes.len()])).collect();
        let mut returned = Vec::with_capacity(4);
        let mut beat = 0.0;
        ARMED.with(|a| a.set(true));
        for (i, ev) in evs.iter().enumerate() {
            let n = sizes[i % sizes.len()];
            let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: i % 100 < 90 };
            x.process(ev, &mut l[..n], &mut r[..n], &ctx);
            beat += n as f64 * BPM / (60.0 * SR as f64);
            if i % 6 == 5 {
                let (id, val) = changes[(i / 6) % changes.len()];
                x.set_plugin_param(id, val);
            }
            if i == 100 || i == 200 || i == 300 {
                if let Some(d) = swaps[(i / 100) - 1].take() {
                    returned.push(x.swap_data(d));
                }
            }
        }
        ARMED.with(|a| a.set(false));
        let n = ALLOCS.with(|n| n.replace(0));
        assert_eq!(n, 0, "{}: {n} allocations in the audio callback", p.name);
        assert!(l.iter().chain(r.iter()).all(|s| s.is_finite()), "{}", p.name);
        drop(returned);
    }
}
