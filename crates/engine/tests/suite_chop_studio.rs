//! Chop on sampler channels: Slice plays a Chop instance from the channel's own values and its
//! recording's slices (added, rendered, saved and opened, presets, one row automated, values
//! and new slices delivered to the running audio thread without allocating), and an older
//! project's sampler channels open in Chop's Classic mode sounding the same, sample for sample,
//! with "Restore original sound".

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::dsp::suite::chop::params as cp;
use wave_engine::dsp::suite::cstudio;
use wave_engine::*;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

fn note_alloc() {
    let _ = ARMED.try_with(|a| {
        if a.get() {
            ALLOCS.with(|n| n.set(n.get() + 1));
        }
    });
}

struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note_alloc();
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note_alloc();
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note_alloc();
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const SR: u32 = 48000;
const BLOCK: usize = 256;
const CH: Id = 4000;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-chop-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

/// A one-bar drum-like loop at 120 BPM: eight decaying hits of different pitch.
fn loop_wav(tag: &str) -> std::path::PathBuf {
    let path = temp(tag).with_file_name("loop.wav");
    let n = SR as usize * 2;
    let hit = SR as usize / 4;
    let x: Vec<f32> = (0..n)
        .flat_map(|i| {
            let (k, t) = (i / hit, (i % hit) as f32 / SR as f32);
            let f = 80.0 + 60.0 * k as f32;
            let s = 0.5 * (-t * 18.0).exp() * (std::f32::consts::TAU * f * t).sin();
            [s, s]
        })
        .collect();
    sources::write_wav(&path, &x, SR).unwrap();
    path
}

/// A two-bar song: one sampler channel playing keys 36.. (Chop's first slices) and 60.
fn song(tag: &str) -> (Arc<Engine>, Id) {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[loop_wav(tag)], None).unwrap();
    let channel = Channel {
        root: 60,
        ..Channel::new(
            CH,
            "Loop",
            "#4f8ef7",
            ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        )
    };
    let n = |step, len, key| Note::new(CH, step, len, Some(key));
    let notes =
        vec![n(0.0, 2.0, 36), n(2.0, 2.0, 37), n(4.0, 2.0, 38), n(6.0, 2.0, 39), n(8.0, 4.0, 60), n(12.0, 2.0, 40), n(14.0, 2.0, 62)];
    let pattern = Pattern {
        id: 1,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 2,
        track: 0,
        start: 0.0,
        len: 8.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 1,
        muted: false,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        pan: 0.0,
        norm: false,
        rev: false,
        tune: None,
        stretch: 1.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: 60,
        group: None,
    };
    e.apply(&[Op::PutChannel { channel, index: None }, Op::PutPattern { pattern }, Op::PutClips { clips: vec![clip] }], false, None)
        .unwrap();
    (e, CH)
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 1.0, SR).unwrap()
}

fn chan(e: &Engine, id: Id) -> Channel {
    e.project().channel(id).unwrap().clone()
}

fn chop_of(c: &Channel) -> Option<ChopState> {
    cstudio::chop_state(c).cloned()
}

/// `c` with its Chop state set by `f` (put on first when it has none).
fn with_chop(mut c: Channel, f: impl FnOnce(&mut ChopState)) -> Channel {
    let s = cstudio::chop_state_mut(&mut c).unwrap();
    f(s.get_or_insert_with(ChopState::default));
    c
}

fn put(e: &Engine, c: Channel) {
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

fn save_as_older(e: &Engine, path: &std::path::Path) {
    e.save(path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    if let Some(stin) = doc["project"]["stin"].as_object_mut() {
        stin.remove("suite");
    }
    std::fs::write(path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
}

#[test]
fn a_chop_channel_slices_plays_saves_opens_and_loads_presets() {
    let (e, ch) = song("play");
    let sampler = render(&e);
    assert!(rms(&sampler) > 1e-3);
    // Slice mode, by transient: the loop's hits on keys 36 and up
    put(
        &e,
        with_chop(chan(&e, ch), |v| {
            v.params.insert("mode".into(), cp::MODE_SLICE as f64);
        }),
    );
    let v = chop_of(&chan(&e, ch)).unwrap();
    assert!(cstudio::full(&chan(&e, ch)).is_some());
    let sliced = render(&e);
    assert!(sliced.iter().all(|x| x.is_finite()));
    assert!(rms(&sliced) > 1e-3, "it sounds: {}", rms(&sliced));
    assert!(bits(&sliced) != bits(&sampler), "Chop plays its slices, not the plain sampler");
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(chop_of(&chan(&e, ch)), Some(v));
    assert!(bits(&render(&e)) == bits(&sliced), "the same sound after save and open");
    // every preset is in the catalog and loads into the channel
    let cat = catalog::catalog();
    assert_eq!(cat.chop.presets.len(), cat.chop.face.presets.len());
    for i in 0..cat.chop.presets.len() {
        let mut v = ChopState::default();
        assert!(cstudio::load_preset(&mut v, i));
        put(&e, with_chop(chan(&e, ch), |x| *x = v.clone()));
    }
    assert!(rms(&render(&e)) > 1e-4);
    let bad = with_chop(chan(&e, ch), |x| {
        x.params.insert("no_such_row".into(), 1.0);
    });
    assert!(e.apply(&[Op::PutChannel { channel: bad, index: None }], false, None).is_err());
}

#[test]
fn one_chop_row_is_automated() {
    let (e, ch) = song("auto");
    put(
        &e,
        with_chop(chan(&e, ch), |v| {
            v.params.insert("mode".into(), cp::MODE_SLICE as f64);
        }),
    );
    let plain = render(&e);
    let row = cp::GAIN as u32;
    let a = Automation {
        id: 9100,
        name: "level".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::PluginInst { chan_id: ch, param_id: row },
        points: vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(8.0, 0.0)],
    };
    let mut clip = e.project().clips[0].clone();
    clip.id = 9101;
    clip.kind = ClipKind::Auto;
    clip.source = 9100;
    clip.track = 1;
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![clip] }], false, None).unwrap();
    let low = render(&e);
    let (a, b) = (rms(&plain), rms(&low));
    assert!(a > 1e-3, "{a}");
    assert!(b < a * 0.25, "the automated level turns it down: {a} → {b}");
}

#[test]
fn an_older_project_opens_in_classic_bit_identical_and_restores() {
    let (e, ch) = song("upgrade");
    // an old slice channel too: its slices play through the same sampler path
    let mut c = chan(&e, ch);
    if let ChannelSrc::Sample { slices, .. } = &mut c.src {
        *slices = vec![0.0, 0.25, 0.5, 0.75];
    }
    put(&e, c);
    let before = render(&e);
    assert!(rms(&before) > 1e-3);
    assert!(chop_of(&chan(&e, ch)).is_none(), "a project built in code is left alone");
    let path = temp("upgrade");
    save_as_older(&e, &path);
    e.open(&path).unwrap();
    assert_eq!(e.project().stin.suite, SUITE_UPGRADE);
    let v = chop_of(&chan(&e, ch)).expect("the sampler opens in Chop");
    assert!(!cstudio::is_full(&v), "in Classic, on the sampler's own path");
    assert!(bits(&render(&e)) == bits(&before), "Classic sounds as the sampler did, sample for sample");
    // saved and opened again: nothing upgrades twice; restored, the same sound, and it stays so
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    let mut c = chan(&e, ch);
    assert!(cstudio::restore(&mut c));
    put(&e, c);
    assert!(bits(&render(&e)) == bits(&before), "restored sounds the same");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert!(chop_of(&chan(&e, ch)).is_none(), "a restored channel stays restored");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn values_and_new_slices_reach_the_audio_thread_without_allocating() {
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let (e, ch) = song("alloc");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    put(
        &e,
        with_chop(chan(&e, ch), |v| {
            v.params.insert("mode".into(), cp::MODE_SLICE as f64);
        }),
    );
    e.play(0.0);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    for _ in 0..SR as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
    }
    let mut heard = 0f32;
    for i in 0..16 {
        // off the audio thread: a pitch edit (values) or a sensitivity edit (new slices too)
        let (row, x) = if i % 2 == 0 { ("pitch", f64::from(i % 5)) } else { ("sens", 30.0 + 4.0 * f64::from(i)) };
        put(
            &e,
            with_chop(chan(&e, ch), |v| {
                v.params.insert(row.into(), x);
            }),
        );
        ARMED.with(|a| a.set(true));
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
            heard = heard.max(rms(&l));
        }
        ARMED.with(|a| a.set(false));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
    assert!(heard > 1e-4, "Chop plays live: {heard}");
}
