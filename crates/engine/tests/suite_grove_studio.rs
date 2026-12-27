//! Grove, the suite's texture instrument, in the studio: on a Synth channel (plays, saves and
//! opens, presets, one automated row, the song key in its rows, no allocation while its values
//! arrive, taken off again) and on an insert (Audio in: renders, saves and opens, presets, an
//! automated row; an older Bloom opening as Grove's Classic engine sample for sample, restored).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::dsp::suite::{gstudio, studio, vstudio};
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

/// Counts allocations on a thread while it is armed (the audio callback in these tests).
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
const LEAD: Id = 3000;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-grove-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

fn pattern(id: Id, notes: Vec<Note>) -> Pattern {
    Pattern {
        id,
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
    }
}

fn clip(id: Id, source: Id, kind: ClipKind, track: u32) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track,
        start: 0.0,
        len: 8.0,
        offset: 0.0,
        kind,
        source,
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
    }
}

/// A two-bar song: a Synth channel playing a chord and a low note.
fn song() -> Project {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.channels.push(Channel { root: 60, ..Channel::new(LEAD, "Keys", "#9b7cf8", ChannelSrc::Synth { synth: SynthState::default() }) });
    let n = |step, len, key| Note::new(LEAD, step, len, Some(key));
    p.patterns = vec![pattern(9001, vec![n(0.0, 12.0, 60), n(0.0, 12.0, 64), n(0.0, 12.0, 67), n(16.0, 12.0, 48)])];
    p.clips = vec![clip(9002, 9001, ClipKind::Pat, 0)];
    p
}

fn engine(p: Project) -> Arc<Engine> {
    Engine::new(p, Arc::new(NoPlugins))
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 1.0, SR).unwrap()
}

fn chan(e: &Engine, id: Id) -> Channel {
    e.project().channel(id).unwrap().clone()
}

fn grove_of(c: &Channel) -> Option<GroveState> {
    vstudio::synth_state(c).and_then(|s| s.grove.clone())
}

/// `c` with its Grove state set by `f` (on its first-open preset when it has none).
fn with_grove(mut c: Channel, f: impl FnOnce(&mut GroveState)) -> Channel {
    let s = vstudio::synth_state_mut(&mut c).unwrap();
    f(s.grove.get_or_insert_with(gstudio::first_open));
    c
}

fn put(e: &Engine, c: Channel) {
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

#[test]
fn a_grove_channel_plays_saves_opens_loads_presets_and_comes_off() {
    let e = engine(song());
    let synth = render(&e);
    put(&e, with_grove(chan(&e, LEAD), |_| {}));
    let v = grove_of(&chan(&e, LEAD)).unwrap();
    let grove = render(&e);
    assert!(grove.iter().all(|x| x.is_finite()));
    assert!(rms(&grove) > 1e-3, "it sounds: {}", rms(&grove));
    assert!(bits(&grove) != bits(&synth), "Grove plays the channel, not the built-in synth");
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(grove_of(&chan(&e, LEAD)), Some(v));
    assert!(bits(&render(&e)) == bits(&grove), "the same sound after save and open");
    // every channel preset loads and plays
    let cat = catalog::catalog();
    assert_eq!(cat.grove.presets.len(), cat.grove.face.presets.len());
    for i in 0..cat.grove.presets.len() {
        let mut v = GroveState::default();
        assert!(gstudio::load_preset(&mut v, i));
        put(&e, with_grove(chan(&e, LEAD), |x| *x = v.clone()));
    }
    assert!(rms(&render(&e)) > 1e-3);
    // a Grove state naming a row Grove lacks is refused
    let bad = with_grove(chan(&e, LEAD), |x| {
        x.params.insert("no_such_row".into(), 1.0);
    });
    assert!(e.apply(&[Op::PutChannel { channel: bad, index: None }], false, None).is_err());
    // taken off: the built-in synth again, sample for sample
    let mut off = chan(&e, LEAD);
    vstudio::synth_state_mut(&mut off).unwrap().grove = None;
    put(&e, off);
    assert!(bits(&render(&e)) == bits(&synth), "the synth patch is kept");
}

#[test]
fn one_grove_row_is_automated_and_the_song_key_reaches_it() {
    let e = engine(song());
    put(&e, with_grove(chan(&e, LEAD), |_| {}));
    let plain = render(&e);
    let row = studio::row(FxKind::Grove, "tone").unwrap() as u32;
    let a = Automation {
        id: 9100,
        name: "tone".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::PluginInst { chan_id: LEAD, param_id: row },
        points: vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(8.0, 0.0)],
    };
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![clip(9101, 9100, ClipKind::Auto, 1)] }], false, None)
        .unwrap();
    let dark = render(&e);
    assert!(rms(&dark) > 1e-4);
    assert!(bits(&plain) != bits(&dark), "the Tone lane changes the sound");
    // the song key and scale fill Grove's song rows on the running instance
    e.apply(&[Op::SetKey { key: Some(9), scale: 2 }], false, None).unwrap();
    let x = gstudio::values(&grove_of(&chan(&e, LEAD)).unwrap(), Some(&e.project()));
    let t = gstudio::table();
    let at = |id: &str| t.iter().position(|d| d.id == id).unwrap();
    assert_eq!((x[at("song_key")], x[at("song_scale")]), (10.0, 2.0));
    assert!(rms(&render(&e)) > 1e-4);
}

#[test]
fn grove_channel_parameter_delivery_does_not_allocate_on_the_audio_thread() {
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let e = engine(song());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    put(&e, with_grove(chan(&e, LEAD), |_| {}));
    e.play(0.0);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    for _ in 0..SR as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
    }
    let mut heard = 0f32;
    for i in 0..24 {
        put(
            &e,
            with_grove(chan(&e, LEAD), |v| {
                v.params.insert("tone".into(), -60.0 + 5.0 * f64::from(i));
            }),
        );
        ARMED.with(|a| a.set(true));
        for _ in 0..4 {
            rt.process(&mut l, &mut r, None);
        }
        ARMED.with(|a| a.set(false));
        heard = heard.max(rms(&l));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
    assert!(heard > 1e-4, "Grove plays live: {heard}");
}

// ------------------------------------------------------------------ Grove on an insert

/// A tone and a chord on track 2 (something for Audio in and Bloom to work on).
fn insert_setup(tag: &str) -> Arc<Engine> {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = std::env::temp_dir().join(format!("wave-grove-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("keys.wav");
    let x: Vec<f32> = (0..SR as usize * 10)
        .flat_map(|i| {
            let t = i as f32 / SR as f32;
            let s = 0.2
                * ((t * 261.6 * std::f32::consts::TAU).sin()
                    + (t * 329.6 * std::f32::consts::TAU).sin()
                    + (t * 392.0 * std::f32::consts::TAU).sin());
            let s = if i % (SR as usize) < 30_000 { s } else { 0.0 };
            [s, s]
        })
        .collect();
    sources::write_wav(&wav, &x, SR).unwrap();
    e.import_audio(std::slice::from_ref(&wav), Some((2, 0.0))).unwrap();
    e
}

fn put_fx(e: &Engine, fx: Fx) {
    let ins = e.project().tracks[2].insert;
    e.apply(&[Op::PutFx { insert_id: ins, fx, index: None }], false, None).unwrap();
}

fn fx(e: &Engine, id: Id) -> Fx {
    e.project().inserts.iter().flat_map(|m| m.fx.clone()).find(|f| f.id == id).unwrap()
}

#[test]
fn a_grove_insert_renders_saves_opens_loads_presets_and_automates_a_row() {
    let e = insert_setup("insert");
    let dry = render(&e);
    let mut g = new_fx(9701, FxKind::Grove, 120.0);
    assert!(!catalog::presets(FxKind::Grove).is_empty());
    assert!(catalog::load_preset(&mut g, 1, 120.0));
    put_fx(&e, g.clone());
    let wet = render(&e);
    assert!(wet.iter().all(|x| x.is_finite()) && rms(&wet) > 1e-4);
    assert!(bits(&wet) != bits(&dry), "Audio in changes the sound");
    let path = temp("insert");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    let back = fx(&e, 9701);
    assert_eq!((back.kind, &back.params, back.preset), (g.kind, &g.params, g.preset));
    assert!(bits(&render(&e)) == bits(&wet), "the same sound after save and open");
    // the insert runs Audio in, whatever its mode row says
    assert_eq!(studio::values(&g, None)[studio::row(FxKind::Grove, "mode").unwrap()], 2.0);
    let a = Automation {
        id: 9710,
        name: "tone".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::Fx { fx_id: 9701, param: "tone".into() },
        points: vec![AutoPoint::at(0.0, 0.05), AutoPoint::at(8.0, 0.05)],
    };
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![clip(9711, 9710, ClipKind::Auto, 0)] }], false, None)
        .unwrap();
    assert!(bits(&render(&e)) != bits(&wet), "the Tone lane changes the sound");
}

#[test]
fn an_older_bloom_renders_the_same_as_grove_classic_and_restored() {
    let e = insert_setup("bloom");
    // a song key and scale: Bloom's Song choices read them, so Grove's Classic must too
    e.apply(&[Op::SetKey { key: Some(2), scale: 2 }], false, None).unwrap();
    let mut b = new_fx(9721, FxKind::Bloom, 120.0);
    let _ = catalog::load_preset(&mut b, 1, 120.0);
    put_fx(&e, b);
    let path = temp("bloom");
    let backup = path.with_file_name("p.before-suite.synkopa");
    let _ = std::fs::remove_file(&backup);
    e.save(&path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    doc["project"]["stin"]["suite"] = serde_json::json!(4);
    std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    e.open(&path).unwrap();
    assert!(backup.exists(), "the file as it was is kept beside it");
    let g = fx(&e, 9721);
    assert_eq!(g.kind, FxKind::Grove);
    assert_eq!(studio::classic_kind(&g), Some(FxKind::Bloom));
    assert_eq!(e.project().stin.suite, model::SUITE_UPGRADE);
    let upgraded = render(&e);
    assert!(rms(&upgraded) > 1e-4);
    e.apply(&[Op::RestoreFx { fx_id: 9721 }], false, None).unwrap();
    assert_eq!(fx(&e, 9721).kind, FxKind::Bloom);
    let restored = render(&e);
    assert!(bits(&upgraded) == bits(&restored), "Grove's Classic engine and the old Bloom sound the same, sample for sample");
}
