//! Keystone in the studio: a genre style's part in front of a channel's instrument (the built-in
//! synth or an instrument instance) plays at once
//! in the song's key, saves and opens, prints into a pattern ("Use as notes"), its rows reach the
//! running slot without allocating on the audio thread, and an older project's Chords insert
//! opens as Keystone's Read mode, sounding the same, and restores.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::dsp::suite::keystone::library;
use wave_engine::dsp::suite::kstudio;
use wave_engine::*;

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
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const SR: u32 = 48000;
const BLOCK: usize = 256;
const BASS: Id = 8101;
const KEYS: Id = 8102;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-keystone-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

/// Two Vertex (Full engine) channels with no notes of their own, the song in G minor.
fn song() -> Project {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.key = Some(7);
    p.scale = 2;
    // the bass on the built-in synth, the keys on Vertex's Full engine
    for (id, name, vertex) in [(BASS, "Bass", None), (KEYS, "Keys", Some(VertexState::default()))] {
        let synth = SynthState { vertex, ..SynthState::default() };
        p.channels.push(Channel { root: 60, ..Channel::new(id, name, "#9b7cf8", ChannelSrc::Synth { synth }) });
    }
    p
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 1.0, SR).unwrap()
}

fn style(e: &Engine, chan: Id, name: &str, part: u8) {
    let s = library::find(name).unwrap() as u32;
    e.apply(&[Op::KeystoneStyle { chan_id: chan, style: Some(s), part, seed: 0 }], false, None).unwrap();
}

#[test]
fn a_style_plays_at_once_in_the_song_key_saves_and_prints() {
    let e = Engine::new(song(), Arc::new(NoPlugins));
    let quiet = render(&e);
    assert!(rms(&quiet) < 1e-6, "no notes, no sound");
    style(&e, KEYS, "Deep house", 1);
    style(&e, BASS, "UKG 2-step", 0);
    let played = render(&e);
    assert!(rms(&played) > 1e-3, "the chords and the bass play on the channels' instruments");
    let bass_only = {
        let e2 = Engine::new(song(), Arc::new(NoPlugins));
        style(&e2, BASS, "UKG 2-step", 0);
        render(&e2)
    };
    assert!(rms(&bass_only) > 1e-4, "the built-in synth plays Keystone's bass");
    // saved and opened: the same Keystone, the same sound
    let path = temp("save");
    e.save(&path).unwrap();
    let before = e.project().stin.keystone.clone();
    e.open(&path).unwrap();
    assert_eq!(e.project().stin.keystone, before);
    assert!(bits(&render(&e)) == bits(&played), "the same sound after save and open");
    // Use as notes: a pattern in G minor, and Keystone comes off (the notes are what plays)
    e.apply(&[Op::KeystoneNotes { chan_id: KEYS, pattern_id: 8200, bars: 4 }], false, None).unwrap();
    let p = e.project();
    let pat = p.patterns.iter().find(|x| x.id == 8200).unwrap();
    assert_eq!(pat.name, "Deep house Chords");
    assert!(!pat.notes.is_empty());
    let g_minor = [7u8, 9, 10, 0, 2, 3, 5];
    assert!(pat.notes.iter().all(|n| n.ch == KEYS && n.p.is_some_and(|k| g_minor.contains(&(k % 12)))));
    assert!(!p.stin.keystone.contains_key(&KEYS));
    assert!(p.stin.keystone.contains_key(&BASS));
    // off: silence again on that channel
    e.apply(&[Op::KeystoneStyle { chan_id: BASS, style: None, part: 0, seed: 0 }], false, None).unwrap();
    assert!(rms(&render(&e)) < 1e-6);
}

#[test]
fn the_live_slot_follows_the_song_key_and_takes_its_rows_without_allocating() {
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let e = Engine::new(song(), Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR as f32, BLOCK);
    style(&e, KEYS, "Deep house", 1);
    style(&e, BASS, "UKG 2-step", 0);
    e.play(0.0);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut heard = 0f32;
    for _ in 0..SR as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
        heard = heard.max(rms(&l));
    }
    assert!(heard > 1e-4, "the live slot plays");
    let density = kstudio::table().iter().position(|d| d.id == "density").unwrap();
    for i in 0..24 {
        // off the audio thread: a row of the channel's Keystone, and now and then the song key
        let mut s = e.project().stin.keystone[&KEYS].clone();
        s.params.insert(kstudio::table()[density].id.into(), f64::from(i % 5) / 4.0);
        let mut ops = vec![Op::PutKeystone { chan_id: KEYS, keystone: Some(s) }];
        if i % 6 == 0 {
            ops.push(Op::SetKey { key: Some((i / 6) as u8), scale: 2 });
        }
        let _ = e.apply(&ops, false, None);
        ARMED.with(|a| a.set(true));
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
        }
        ARMED.with(|a| a.set(false));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
}

#[test]
fn a_synth_channel_sounds_the_same_after_keystone_comes_off() {
    let mut p = song();
    let n = |step, key| Note::new(BASS, step, 4.0, Some(key));
    p.patterns = vec![Pattern {
        id: 8400,
        name: "p".into(),
        color: "#fff".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![n(0.0, 43), n(8.0, 46), n(16.0, 50)],
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.apply(&[Op::PutClips { clips: vec![pat_clip(8401, 8400)] }], false, None).unwrap();
    let before = render(&e);
    assert!(rms(&before) > 1e-4);
    style(&e, BASS, "Deep house", 0);
    assert!(bits(&render(&e)) != bits(&before), "Keystone changes what the synth plays");
    e.apply(&[Op::KeystoneStyle { chan_id: BASS, style: None, part: 0, seed: 0 }], false, None).unwrap();
    assert!(bits(&render(&e)) == bits(&before), "off again: the synth's own path, sample for sample");
}

fn pat_clip(id: Id, source: Id) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track: 0,
        start: 0.0,
        len: 16.0,
        offset: 0.0,
        kind: ClipKind::Pat,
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

#[test]
fn an_older_chords_insert_opens_as_keystone_read_and_restores() {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = temp("chords").with_file_name("tone.wav");
    let x: Vec<f32> = (0..SR as usize * 4).flat_map(|i| [0.3 * (i as f32 * 0.03).sin(); 2]).collect();
    sources::write_wav(&dir, &x, SR).unwrap();
    e.import_audio(std::slice::from_ref(&dir), Some((2, 0.0))).unwrap();
    let ins = e.project().tracks[2].insert;
    e.apply(&[Op::PutFx { insert_id: ins, fx: new_fx(8301, FxKind::Chords, 120.0), index: None }], false, None).unwrap();
    let before = render(&e);
    let path = temp("chords");
    e.save(&path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    doc["project"]["stin"]["suite"] = serde_json::json!(3);
    std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    e.open(&path).unwrap();
    let f = e.project().find_fx(8301).unwrap().1.clone();
    assert_eq!(f.kind, FxKind::Keystone);
    assert_eq!(f.original.as_ref().map(|o| o.kind), Some(FxKind::Chords));
    assert!(bits(&render(&e)) == bits(&before), "Read passes the sound untouched");
    e.apply(&[Op::RestoreFx { fx_id: 8301 }], false, None).unwrap();
    assert_eq!(e.project().find_fx(8301).unwrap().1.kind, FxKind::Chords);
    assert!(bits(&render(&e)) == bits(&before));
}
