//! Vertex on Synth and Hybrid channels: the Full engine plays from a channel's own values (added,
//! rendered, saved and opened, presets, one row automated, values delivered to the running audio
//! thread without allocating), and an older project's Synth and Hybrid channels open in the
//! Classic engine sounding the same, sample for sample, with "Restore original sound".

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::dsp::suite::vertex::params as vp;
use wave_engine::dsp::suite::vstudio;
use wave_engine::keys::{bank_from, KeysBank, DEFAULT_INSTRUMENT};
use wave_engine::sources::Audio;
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
const PAD: Id = 3001;
const HYB: Id = 3002;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-vertex-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

fn tone(hz: f64, amp: f32, secs: f64) -> Audio {
    let n = (SR as f64 * secs) as usize;
    let mut d = Vec::with_capacity(n * 2);
    for i in 0..n {
        let v = (i as f64 * hz * std::f64::consts::TAU / SR as f64).sin() as f32 * amp;
        d.extend([v, v]);
    }
    Audio::from_stereo(d, SR, 2)
}

/// A small sample layer for the Hybrid (C4 and D#4).
fn bank() -> Arc<KeysBank> {
    let map = "<region> sample=c lokey=0 hikey=61 pitch_keycenter=60\n<region> sample=ds lokey=62 hikey=127 pitch_keycenter=63\n";
    Arc::new(bank_from(map, vec![("c", tone(261.63, 0.4, 2.0)), ("ds", tone(311.13, 0.4, 2.0))]).unwrap())
}

fn pattern(id: Id, notes: Vec<Note>) -> Pattern {
    Pattern {
        id,
        name: "P".into(),
        color: "#e0a3da".into(),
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

/// A two-bar song: a Synth lead (a factory preset), a Synth pad and a Hybrid, with notes that
/// use what the built-in synth's own path carries (per-note pan, fine pitch and a slide).
fn song() -> Project {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let lead = poly::preset_state(poly::catalog().presets[3].name).unwrap();
    p.channels.push(Channel { root: 60, ..Channel::new(LEAD, "Lead", "#9b7cf8", ChannelSrc::Synth { synth: lead }) });
    p.channels.push(Channel { root: 60, ..Channel::new(PAD, "Pad", "#c4a9ee", ChannelSrc::Synth { synth: SynthState::default() }) });
    p.channels.push(Channel { root: 60, ..Channel::new(HYB, "Hybrid", "#5fb8a8", ChannelSrc::Hybrid { hybrid: HybridState::default() }) });
    let n = |ch, step, len, key| Note::new(ch, step, len, Some(key));
    let notes = vec![
        Note { pan: -0.6, ..n(LEAD, 0.0, 3.0, 60) },
        Note { fine: 30.0, ..n(LEAD, 4.0, 2.0, 67) },
        Note { slide: true, ..n(LEAD, 5.0, 2.0, 72) },
        n(LEAD, 8.0, 6.0, 64),
        n(PAD, 0.0, 16.0, 48),
        Note { pan: 0.5, ..n(PAD, 16.0, 12.0, 55) },
        n(HYB, 2.0, 6.0, 60),
        n(HYB, 18.0, 8.0, 63),
    ];
    p.patterns = vec![pattern(9001, notes)];
    p.clips = vec![clip(9002, 9001, ClipKind::Pat, 0)];
    p
}

fn engine(p: Project) -> Arc<Engine> {
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(bank()));
    e
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 1.0, SR).unwrap()
}

fn chan(e: &Engine, id: Id) -> Channel {
    e.project().channel(id).unwrap().clone()
}

fn vertex_of(c: &Channel) -> Option<VertexState> {
    vstudio::synth_state(c).and_then(|s| s.vertex.clone())
}

/// `c` with its Vertex state set by `f` (made Full first when it has none).
fn with_vertex(mut c: Channel, f: impl FnOnce(&mut VertexState)) -> Channel {
    let s = vstudio::synth_state_mut(&mut c).unwrap();
    f(s.vertex.get_or_insert_with(VertexState::default));
    c
}

fn put(e: &Engine, c: Channel) {
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

/// Saves `e` as an app from before Vertex would have: without the project's suite mark.
fn save_as_older(e: &Engine, path: &std::path::Path) {
    e.save(path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    if let Some(stin) = doc["project"]["stin"].as_object_mut() {
        stin.remove("suite");
    }
    std::fs::write(path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
}

#[test]
fn a_vertex_channel_plays_saves_opens_and_loads_presets() {
    let e = engine(song());
    let synth = render(&e);
    // the lead on Vertex's Full engine, a factory preset
    let mut v = VertexState::default();
    assert!(vstudio::load_preset(&mut v, 1));
    put(&e, with_vertex(chan(&e, LEAD), |x| *x = v.clone()));
    assert_eq!(vertex_of(&chan(&e, LEAD)), Some(v.clone()));
    let full = render(&e);
    assert!(full.iter().all(|x| x.is_finite()));
    assert!(rms(&full) > 1e-3, "it sounds: {}", rms(&full));
    assert!(bits(&full) != bits(&synth), "Vertex plays the lead, not the built-in synth");
    // the lead alone is louder than silence: the pad and hybrid unchanged, the lead's notes heard
    let mut solo = chan(&e, LEAD);
    solo.solo = true;
    put(&e, solo.clone());
    assert!(rms(&render(&e)) > 1e-3);
    solo.solo = false;
    put(&e, solo);
    // saved and opened: the same values, the same sound
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(bank()));
    assert_eq!(vertex_of(&chan(&e, LEAD)), Some(v));
    assert!(bits(&render(&e)) == bits(&full), "the same sound after save and open");
    // every preset is in the catalog, in browser order, and loads into a channel
    let cat = catalog::catalog();
    assert_eq!(cat.vertex.presets.len(), cat.vertex.face.face.presets.len());
    for i in 0..cat.vertex.presets.len() {
        let mut v = VertexState::default();
        assert!(vstudio::load_preset(&mut v, i));
        put(&e, with_vertex(chan(&e, PAD), |x| *x = v.clone()));
        assert_eq!(vstudio::values(vertex_of(&chan(&e, PAD)).as_ref().unwrap()).len(), vp::COUNT);
    }
    assert!(rms(&render(&e)) > 1e-3);
    // a saved state naming a row Vertex lacks is refused
    let bad = with_vertex(chan(&e, PAD), |x| {
        x.params.insert("no_such_row".into(), 1.0);
    });
    assert!(e.apply(&[Op::PutChannel { channel: bad, index: None }], false, None).is_err());
}

#[test]
fn one_vertex_row_is_automated() {
    let mut p = song();
    p.channels.retain(|c| c.id == LEAD);
    p.patterns[0].notes.retain(|n| n.ch == LEAD);
    let e = engine(p);
    put(&e, with_vertex(chan(&e, LEAD), |_| {}));
    let plain = render(&e);
    // Trim (row index) held at its lowest, −30 dB, by an automation lane
    let row = vp::index_of("trim").unwrap() as u32;
    let a = Automation {
        id: 9100,
        name: "trim".into(),
        color: "#eba9cf".into(),
        target: AutoTarget::PluginInst { chan_id: LEAD, param_id: row },
        points: vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(8.0, 0.0)],
    };
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![clip(9101, 9100, ClipKind::Auto, 1)] }], false, None)
        .unwrap();
    let low = render(&e);
    let (a, b) = (rms(&plain), rms(&low));
    assert!(a > 1e-3, "{a}");
    assert!(b < a * 0.1, "the automated trim turns it down: {a} → {b}");
}

#[test]
fn an_older_project_opens_in_classic_bit_identical_and_restores() {
    let e = engine(song());
    let before = render(&e);
    assert!(rms(&before) > 1e-3);
    // a project built in code is left alone; the upgrade is for files from before Vertex
    assert!(vertex_of(&chan(&e, LEAD)).is_none());
    let path = temp("upgrade");
    save_as_older(&e, &path);
    let saved = std::fs::read(&path).unwrap();
    let backup = path.with_file_name("p.before-suite.synkopa");
    let _ = std::fs::remove_file(&backup);
    e.open(&path).unwrap();
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(bank()));
    assert_eq!(std::fs::read(&backup).unwrap(), saved, "the file as it was is kept beside it");
    assert_eq!(e.project().stin.suite, SUITE_UPGRADE);
    for id in [LEAD, PAD, HYB] {
        let v = vertex_of(&chan(&e, id)).unwrap_or_else(|| panic!("{id} opens in Vertex"));
        assert!(!vstudio::is_full(&v), "{id} opens in the Classic engine");
    }
    let upgraded = render(&e);
    assert!(bits(&upgraded) == bits(&before), "Classic sounds as the built-in synth and Hybrid did, sample for sample");
    // saved and opened again: nothing upgrades twice
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(bank()));
    assert!(vertex_of(&chan(&e, LEAD)).is_some());
    // the Full engine on the lead changes the sound; back to Classic it is the original again
    put(
        &e,
        with_vertex(chan(&e, LEAD), |v| {
            v.params.insert(vstudio::ENGINE.into(), 0.0);
        }),
    );
    assert!(bits(&render(&e)) != bits(&before));
    put(
        &e,
        with_vertex(chan(&e, LEAD), |v| {
            v.params.insert(vstudio::ENGINE.into(), 1.0);
        }),
    );
    assert!(bits(&render(&e)) == bits(&before));
    // "Restore original sound": Vertex off, the same patch, the same sound; it stays restored
    for id in [LEAD, PAD, HYB] {
        let mut c = chan(&e, id);
        assert!(vstudio::restore(vstudio::synth_state_mut(&mut c).unwrap()));
        put(&e, c);
    }
    assert!(bits(&render(&e)) == bits(&before), "restored sounds the same");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert!([LEAD, PAD, HYB].iter().all(|id| vertex_of(&chan(&e, *id)).is_none()), "a restored channel stays restored");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_project_upgraded_before_vertex_gets_its_channels_upgraded_once() {
    let mut p = song();
    p.stin.suite = 1; // its effects were done by the first suite upgrade
    let e = engine(p);
    let path = temp("stage");
    e.save(&path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    doc["project"]["stin"]["suite"] = 1.into();
    std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    e.open(&path).unwrap();
    assert!(vertex_of(&chan(&e, LEAD)).is_some());
    assert_eq!(e.project().stin.suite, SUITE_UPGRADE);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn parameter_delivery_does_not_allocate_on_the_audio_thread() {
    // the counter itself works
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let e = engine(song());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    put(&e, with_vertex(chan(&e, LEAD), |_| {}));
    e.play(0.0);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    for _ in 0..SR as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
    }
    let cut = vp::index_of("cutoff").unwrap();
    let mut heard = 0f32;
    for i in 0..24 {
        // off the audio thread: an edit of one value (a new set goes over)
        put(
            &e,
            with_vertex(chan(&e, LEAD), |v| {
                v.params.insert(vp::params()[cut].id.into(), 20.0 + 3.0 * f64::from(i));
            }),
        );
        // on it: the set arrives and is swapped in, notes keep playing
        ARMED.with(|a| a.set(true));
        for _ in 0..4 {
            rt.process(&mut l, &mut r, None);
        }
        ARMED.with(|a| a.set(false));
        heard = heard.max(rms(&l));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
    assert!(heard > 1e-4, "the Vertex lead plays live: {heard}");
}

#[test]
fn a_layered_preset_plays_its_layer_b_and_the_song_key_reaches_the_key_rows() {
    let e = engine(song());
    // a layered factory preset: Layer B comes with it, is heard, saved and opened
    let (i, _) = vstudio::preset_layers().into_iter().next().expect("a layered preset");
    let mut v = VertexState::default();
    assert!(vstudio::load_preset(&mut v, i));
    assert!(v.layer_b.is_some());
    put(&e, with_vertex(chan(&e, LEAD), |x| *x = v.clone()));
    let both = render(&e);
    assert!(rms(&both) > 1e-3 && both.iter().all(|x| x.is_finite()));
    put(&e, with_vertex(chan(&e, LEAD), |x| x.layer_b = None));
    let a_only = render(&e);
    assert!(bits(&both) != bits(&a_only), "Layer B is heard");
    put(&e, with_vertex(chan(&e, LEAD), |x| *x = v.clone()));
    assert!(bits(&render(&e)) == bits(&both), "Layer B handed to the running instance");
    let path = temp("layers");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(bank()));
    assert_eq!(vertex_of(&chan(&e, LEAD)), Some(v));
    assert!(bits(&render(&e)) == bits(&both), "the same sound after save and open");
    // an Acid preset follows the song key
    let acid = catalog::catalog().vertex.presets.iter().position(|p| p.name == "Acid Roller").unwrap();
    let mut v = VertexState::default();
    assert!(vstudio::load_preset(&mut v, acid));
    put(&e, with_vertex(chan(&e, LEAD), |x| *x = v.clone()));
    e.apply(&[Op::SetKey { key: Some(0), scale: 2 }], false, None).unwrap();
    let in_c = render(&e);
    e.apply(&[Op::SetKey { key: Some(9), scale: 2 }], false, None).unwrap();
    let in_a = render(&e);
    assert!(rms(&in_a) > 1e-3);
    assert!(bits(&in_c) != bits(&in_a), "the song key moves the Acid line");
}
