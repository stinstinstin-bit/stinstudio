//! Chop's factory Multi instruments (design `chop.md` §8, the Multi row): Felt Keys, Choir Ahh and
//! Dusty Keys load from their presets as a Chop Multi on a channel, rendered into the kits cache
//! on first use (deterministic: the same bytes every time), play finite and at a sensible level
//! across keys and velocities, morph between velocity layers (Felt Keys), take turns between
//! round robins (Choir Ahh), save with the project and open sounding the same, and a second load
//! reuses the same recordings.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Once};

use wave_engine::dsp::suite::chop::kits::{self, CHOIR_AHH, FELT_KEYS};
use wave_engine::dsp::suite::chop::presets::{kit_of, KIT_PRESETS, PRESETS};
use wave_engine::dsp::suite::chop::{multi, params as cp};
use wave_engine::dsp::suite::cstudio;
use wave_engine::*;

const SR: u32 = 48000;
const BPM: f64 = 120.0;

/// One kits cache for the whole test binary (its tests share it, as the app's channels do).
fn cache() -> std::path::PathBuf {
    static ONCE: Once = Once::new();
    let dir = std::env::temp_dir().join(format!("wave-chopkits-{}", std::process::id()));
    ONCE.call_once(|| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: set once, before any test of this binary reads it
        unsafe { std::env::set_var("WAVE_CHOP_KITS", &dir) };
    });
    dir
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-chopkits-song-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

fn preset(name: &str) -> usize {
    PRESETS.iter().position(|p| p.name == name).unwrap()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

/// An empty song at 120 BPM with a plain master.
fn song() -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = BPM;
    p.inserts[0].fx.clear();
    Engine::new(p, Arc::new(NoPlugins))
}

/// A Chop channel playing kit preset `name` as the UI makes it: the kit loaded
/// (`chop_kit_load`), the preset's values on the loaded state, notes `(beat, beats, key, vel)`.
fn add_kit_channel(e: &Engine, name: &str, notes: &[(f32, f32, u8, f32)]) -> (Id, ChopImport) {
    let i = preset(name);
    let kit = kit_of(i).unwrap();
    let r = e.chop_kit_load(kit, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    let mut st = r.chop.clone();
    assert!(cstudio::load_preset(&mut st, i));
    st.multi = r.chop.multi.clone();
    let id = e.project().next_id + 10;
    let mut c = Channel::sampler(id, &r.name, &r.color, r.source_id);
    c.root = r.root;
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(st);
    }
    let pid = id + 1;
    let pattern = Pattern {
        id: pid,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 64.0,
        min_len: 64.0,
        bar: 4.0,
        notes: notes.iter().map(|&(b, l, k, v)| Note { v, ..Note::new(id, b * 4.0, l * 4.0, Some(k)) }).collect(),
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: pid + 1,
        track: 0,
        start: 0.0,
        len: 64.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pid,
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
    e.apply(&[Op::PutChannel { channel: c, index: None }, Op::PutPattern { pattern }, Op::PutClips { clips: vec![clip] }], false, None)
        .unwrap();
    (id, r)
}

fn render(e: &Engine, beats: f64) -> Vec<f32> {
    e.render(0.0, beats, 0.5, SR).unwrap()
}

/// Interleaved frames from beat `a` to beat `b`.
fn span(x: &[f32], a: f64, b: f64) -> &[f32] {
    let f = |beat: f64| ((beat * 60.0 / BPM * f64::from(SR)) as usize * 2).min(x.len());
    &x[f(a)..f(b)]
}

fn set_param(e: &Engine, id: Id, row: &str, x: f64) {
    let mut c = e.project().channel(id).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(st), .. } = &mut c.src {
        st.params.insert(row.into(), x);
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

#[test]
fn the_kit_presets_name_kits_in_multi_mode() {
    assert_eq!(KIT_PRESETS.len(), 3);
    for (name, kit) in KIT_PRESETS {
        let i = preset(name);
        assert!(PRESETS[i].start_here, "{name}");
        assert_eq!(kit_of(i), Some(*kit));
        assert!(kits::kit(kit).is_some(), "{kit}");
        assert!(PRESETS[i].values.contains(&("mode", cp::MODE_MULTI as f32)), "{name} plays Multi");
    }
    assert_eq!(cstudio::catalog().kits.len(), 3);
    assert!(kit_of(preset("Vocal Chop")).is_none());
}

#[test]
fn a_kit_renders_the_same_bytes_every_time() {
    let a = CHOIR_AHH.render(&AtomicBool::new(false), &mut |_, _| {}).unwrap();
    let b = CHOIR_AHH.render(&AtomicBool::new(false), &mut |_, _| {}).unwrap();
    assert!(a == b, "the same recordings and map");
    assert_eq!(a.files.len(), 16 * 2 * 4, "16 keys, 2 dynamics, 4 round robins");
    for f in &a.files {
        assert!(f.data.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{}", f.file);
        assert!(f.data.iter().all(|&x| (x * 32768.0).fract() == 0.0), "{}: exact 16-bit steps", f.file);
    }
    // a cancelled render stops
    assert!(FELT_KEYS.render(&AtomicBool::new(true), &mut |_, _| {}).is_err());
}

#[test]
fn the_cache_renders_once_and_mends_itself() {
    // a cache of its own (the other tests play from the shared one)
    let base = std::env::temp_dir().join(format!("wave-chopkits-mend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let prepare = |steps: &mut Vec<(usize, usize)>| {
        Engine::chop_kit_prepare_at(&base, "felt-keys", &AtomicBool::new(false), &mut |d, t| steps.push((d, t))).unwrap()
    };
    let mut steps = vec![];
    let r = prepare(&mut steps);
    assert!(r.rendered);
    assert_eq!(r.files, 25 * 3 + 2, "25 keys × 3 velocities and two damper recordings");
    assert!(steps.last() == Some(&(25, 25)), "progress reaches the end: {steps:?}");
    let again = prepare(&mut vec![]);
    assert!(!again.rendered, "the second time it is in the cache");
    assert_eq!((again.files, again.bytes), (r.files, r.bytes));
    // a recording gone: rendered again, the same bytes
    let dir = base.join(FELT_KEYS.folder());
    let one = dir.join("felt-keys_60_v85.wav");
    let before = std::fs::read(&one).unwrap();
    std::fs::remove_file(&one).unwrap();
    let mended = prepare(&mut vec![]);
    assert!(mended.rendered);
    assert_eq!(std::fs::read(&one).unwrap(), before);
    assert!(Engine::chop_kit_prepare_at(&base, "nope", &AtomicBool::new(false), &mut |_, _| {}).is_err());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn felt_keys_plays_across_keys_and_velocities_and_morphs() {
    cache();
    let e = song();
    // one note a bar: C1 .. C7 loud, then C4 at four velocities (two between recorded layers)
    let keys = [24u8, 36, 48, 60, 72, 84, 96];
    let mut notes: Vec<(f32, f32, u8, f32)> = keys.iter().enumerate().map(|(i, &k)| (4.0 * i as f32, 2.0, k, 1.0)).collect();
    for (j, v) in [0.2f32, 0.5, 0.8, 1.0].into_iter().enumerate() {
        notes.push((4.0 * (7 + j) as f32, 2.0, 60, v));
    }
    let (id, r) = add_kit_channel(&e, "Felt Keys", &notes);
    assert_eq!(r.format, "StinStudio");
    assert_eq!(r.samples, 77);
    let c = e.project().channel(id).unwrap().clone();
    assert!(cstudio::full(&c).is_some(), "Multi with the kit's map plays a Chop instance");
    let out = render(&e, 44.0);
    assert!(out.iter().all(|x| x.is_finite()));
    assert!(out.iter().all(|x| x.abs() < 1.0), "no clipping");
    for (i, k) in keys.iter().enumerate() {
        let b = 4.0 * i as f64;
        let level = db(rms(span(&out, b, b + 0.8)));
        assert!((-34.0..=-10.0).contains(&level), "key {k} at {level:.1} dBFS");
        // a piano: it decays while held, and the damper stops it after key up
        let late = db(rms(span(&out, b + 1.6, b + 2.0)));
        assert!(late < level - 2.0, "key {k} decays: {late:.1} vs {level:.1}");
        let after = db(rms(span(&out, b + 3.2, b + 4.0)));
        assert!(after < level - 30.0, "key {k} damped after key up: {after:.1}");
    }
    let vel: Vec<f32> = (0..4).map(|j| db(rms(span(&out, 4.0 * (7 + j) as f64, 4.0 * (7 + j) as f64 + 0.8)))).collect();
    assert!(vel.windows(2).all(|w| w[1] > w[0] + 1.0), "louder as it is played harder: {vel:?}");
    assert!(vel[3] - vel[0] > 8.0, "a piano's range of loudness: {vel:?}");
    // Morph on (the preset's) against off: notes between layers sound different, recorded ones not
    set_param(&e, id, "morph", 0.0);
    let plain = render(&e, 44.0);
    let diff = |a: f64| db(rms(&span(&out, a, a + 0.8).iter().zip(span(&plain, a, a + 0.8)).map(|(x, y)| x - y).collect::<Vec<_>>()));
    assert!(diff(4.0 * 8.0) > -60.0, "v 0.5 morphs: {:.1}", diff(32.0));
    assert!(diff(4.0 * 3.0) < -90.0, "v 1.0 plays its own layer: {:.1}", diff(12.0));
}

#[test]
fn choir_ahh_sustains_takes_turns_and_reloads_the_same() {
    cache();
    let e = song();
    // the same note four times, then a held chord low to high
    let mut notes: Vec<(f32, f32, u8, f32)> = (0..4).map(|i| (2.0 * i as f32, 1.0, 64u8, 0.9)).collect();
    for k in [43u8, 55, 67, 79] {
        notes.push((8.0, 6.0, k, 0.8));
    }
    let (id, r) = add_kit_channel(&e, "Choir Ahh", &notes);
    assert_eq!(r.samples, 128);
    let out = render(&e, 16.0);
    let pk = out.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(out.iter().all(|x| x.is_finite()) && pk < 1.0, "peak {pk}");
    let hit = |i: usize| span(&out, 2.0 * i as f64 + 0.5, 2.0 * i as f64 + 0.9).to_vec();
    for i in 0..4 {
        let l = db(rms(&hit(i)));
        assert!((-34.0..=-8.0).contains(&l), "note {i} at {l:.1} dBFS");
    }
    // round robin No repeat: no two neighbours play the same take
    for i in 0..3 {
        let (a, b) = (hit(i), hit(i + 1));
        let d = db(rms(&a.iter().zip(&b).map(|(x, y)| x - y).collect::<Vec<_>>()));
        assert!(d > db(rms(&a)) - 12.0, "notes {i} and {} differ: {d:.1}", i + 1);
    }
    // held 3 s past its 2.4 s takes: the loop carries it on, level steady
    let early = db(rms(span(&out, 9.5, 10.5)));
    let late = db(rms(span(&out, 12.5, 13.5)));
    assert!((early - late).abs() < 3.0, "sustained: {early:.1} then {late:.1}");
    // a stereo section
    let s = span(&out, 9.5, 10.5);
    let (l, rr): (Vec<f32>, Vec<f32>) = s.chunks(2).map(|f| (f[0], f[1])).unzip();
    let side = db(rms(&l.iter().zip(&rr).map(|(a, b)| a - b).collect::<Vec<_>>()));
    assert!(side > early - 20.0, "wide: side {side:.1} vs {early:.1}");
    // saved and opened: the same map and sound, from the project's own media
    let path = temp("choir");
    e.save(&path).unwrap();
    let audio = path.parent().unwrap().join("p Audio");
    let m = cstudio::chop_state(e.project().channel(id).unwrap()).unwrap().multi.clone().unwrap();
    for sid in multi::sources(&m.sfz).unwrap() {
        let s = e.project().sources.iter().find(|s| s.id == sid).unwrap().clone();
        assert!(std::path::Path::new(&s.path).starts_with(&audio), "{} is the project's media", s.path);
    }
    e.open(&path).unwrap();
    assert_eq!(cstudio::chop_state(e.project().channel(id).unwrap()).unwrap().multi.as_deref(), Some(&*m));
    let again = render(&e, 16.0);
    assert!(again.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-6), "the same sound after save and open");
}

#[test]
fn dusty_keys_is_felt_keys_through_era_and_shares_its_recordings() {
    cache();
    let e = song();
    let notes = [(0.0, 2.0, 60u8, 0.9), (4.0, 2.0, 67, 0.6)];
    let (felt, a) = add_kit_channel(&e, "Felt Keys", &notes);
    let n = e.project().sources.len();
    let (dusty, b) = add_kit_channel(&e, "Dusty Keys", &notes);
    assert_eq!(e.project().sources.len(), n, "the second load reuses the project's recordings");
    let mut sa = a.sources.clone();
    let mut sb = b.sources.clone();
    sa.sort_unstable();
    sb.sort_unstable();
    assert_eq!(sa, sb);
    let solo = |id: Id| {
        let ops: Vec<Op> = e
            .project()
            .channels
            .iter()
            .map(|c| Op::PutChannel { channel: Channel { mute: c.id != id, ..c.clone() }, index: None })
            .collect();
        e.apply(&ops, false, None).unwrap();
        render(&e, 8.0)
    };
    let x = solo(felt);
    let y = solo(dusty);
    assert!(y.iter().all(|v| v.is_finite()));
    let d = db(rms(&x.iter().zip(&y).map(|(p, q)| p - q).collect::<Vec<_>>()));
    assert!(d > db(rms(&x)) - 20.0, "Era and Tone change the sound: {d:.1}");
    let ly = db(rms(span(&y, 0.0, 1.0)));
    assert!((-36.0..=-10.0).contains(&ly), "Dusty Keys at {ly:.1} dBFS");
    // two renders of the same song are the same
    let z = solo(dusty);
    assert!(z == y, "deterministic");
}
