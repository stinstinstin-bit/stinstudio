//! Chop's Multi mode in the studio: a Synth channel auto-sampled through the engine's offline
//! render into a new sampler channel with Chop in Multi mode (its takes as project media), which
//! plays like the source (pitch and level), saves and opens sounding the same, undoes as one
//! step, loses its map when a take is removed, and plays and takes new maps on the audio thread
//! without allocating.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wave_engine::dsp::suite::chop::autosample::Spec;
use wave_engine::dsp::suite::chop::{multi, params as cp, Chop, ChopData};
use wave_engine::dsp::suite::cstudio;
use wave_engine::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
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
const SYN: Id = 4100;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-chopmulti-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

/// Dominant frequency by the interpolated upward zero crossings of the left channel.
fn freq(x: &[f32]) -> f64 {
    let l: Vec<f32> = x.chunks(2).map(|f| f[0]).collect();
    let mut c = vec![];
    for i in 1..l.len() {
        if l[i - 1] < 0.0 && l[i] >= 0.0 {
            c.push((i - 1) as f64 + f64::from(-l[i - 1] / (l[i] - l[i - 1])));
        }
    }
    (c.len() - 1) as f64 * f64::from(SR) / (c[c.len() - 1] - c[0])
}

/// A song with one Synth channel (a sine patch, so its pitch reads cleanly) and a pattern of
/// two notes held 6 beats (3 s, longer than the 2 s takes).
fn song() -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut synth = SynthState::default();
    synth.params.insert("o1_wave".into(), 0.0);
    let channel = Channel { root: 60, ..Channel::new(SYN, "Pad", "#9b7cf8", ChannelSrc::Synth { synth }) };
    let n = |step, len, key| Note::new(SYN, step, len, Some(key));
    let pattern = Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![n(0.0, 24.0, 60), n(32.0, 24.0, 66)],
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
        id: 2,
        track: 0,
        start: 0.0,
        len: 16.0,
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
    e
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 16.0, 0.5, SR).unwrap()
}

/// Mutes every channel but `id`.
fn solo(e: &Engine, id: Id) {
    let ops: Vec<Op> =
        e.project().channels.iter().map(|c| Op::PutChannel { channel: Channel { mute: c.id != id, ..c.clone() }, index: None }).collect();
    e.apply(&ops, false, None).unwrap();
}

/// The auto-sampled channel added as the UI adds it (its notes: the source's, copied).
fn add_sampled(e: &Engine, r: &AutoSample) -> Id {
    let id = e.project().next_id + 10;
    let mut c = Channel::sampler(id, &r.name, &r.color, r.source_id);
    c.root = r.root;
    (c.vol, c.pan) = (r.vol, r.pan);
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(r.chop.clone());
    }
    let mut pt = e.project().patterns[0].clone();
    let copies: Vec<Note> = pt.notes.iter().filter(|n| n.ch == SYN).map(|n| Note { ch: id, ..n.clone() }).collect();
    pt.notes.extend(copies);
    e.apply(&[Op::PutChannel { channel: c, index: None }, Op::PutPattern { pattern: pt }], false, None).unwrap();
    id
}

fn spec() -> Spec {
    Spec { lo: 48, hi: 72, step: 6, layers: 2, rr: 1, hold: 2.0, tail: 0.5 }
}

#[test]
fn a_synth_auto_samples_into_a_chop_multi_that_sounds_like_it() {
    let e = song();
    let sources_before = e.project().sources.len();
    let r = e.auto_sample(SYN, &spec(), &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    assert_eq!(r.keys, 5);
    assert_eq!(r.takes, 10);
    assert_eq!(r.looped, 10, "a held synth note loops in its sustain");
    assert_eq!(e.project().sources.len(), sources_before + 10, "the takes are project media");
    let m = r.chop.multi.as_deref().unwrap();
    assert_eq!(multi::sources(&m.sfz).unwrap().len(), 10);
    let id = add_sampled(&e, &r);
    let c = e.project().channel(id).unwrap().clone();
    assert!(cstudio::full(&c).is_some(), "Multi with a map plays a Chop instance");
    // the source alone, then the Multi alone: the same pitch, close in level
    solo(&e, SYN);
    let src = render(&e);
    solo(&e, id);
    let multi = render(&e);
    assert!(multi.iter().all(|x| x.is_finite()));
    let beat = |b: f64| (b * 0.5 * f64::from(SR)) as usize * 2;
    for (a, b) in [(0.5, 2.5), (8.5, 10.5)] {
        let (s, m) = (&src[beat(a)..beat(b)], &multi[beat(a)..beat(b)]);
        let (fs, fm) = (freq(s), freq(m));
        assert!((1200.0 * (fm / fs).log2()).abs() < 5.0, "pitch {fm} vs the source's {fs}");
        assert!(db(rms(m) / rms(s)).abs() < 1.5, "level {} dB from the source", db(rms(m) / rms(s)));
    }
    // held past the recording (6 beats = 3 s of a 2 s take): the loop carries it, still sounding
    assert!(rms(&multi[beat(4.5)..beat(5.5)]) > 0.5 * rms(&multi[beat(1.0)..beat(2.0)]));
    // saved and opened: the same map, the same sound (the takes read back from their files)
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(cstudio::chop_state(e.project().channel(id).unwrap()).cloned(), Some(r.chop.clone()));
    let again = render(&e);
    let same = again.iter().zip(&multi).all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(same, "the same sound after save and open");
    // a take removed: the map goes, the channel plays its own recording (no error)
    let gone = multi::sources(&m.sfz).unwrap().into_iter().find(|s| *s != r.source_id).unwrap();
    e.apply(&[Op::RemoveSource { id: gone }], false, None).unwrap();
    let c = e.project().channel(id).unwrap().clone();
    assert!(cstudio::chop_state(&c).unwrap().multi.is_none());
}

#[test]
fn the_channel_and_its_takes_are_one_undo_step() {
    let e = song();
    let before = e.project().sources.len();
    let r = e.auto_sample(SYN, &Spec { lo: 60, hi: 60, layers: 1, ..spec() }, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    add_sampled(&e, &r);
    assert_eq!(e.project().sources.len(), before + 1);
    assert!(e.undo());
    assert_eq!(e.project().sources.len(), before, "one undo takes the channel and its takes");
    assert!(e.project().channels.iter().all(|c| cstudio::chop_state(c).is_none()));
    // a cancelled run adds nothing; a bad plan is refused
    let stop = AtomicBool::new(true);
    assert!(e.auto_sample(SYN, &spec(), &stop, &mut |_, _| {}).is_err());
    assert_eq!(e.project().sources.len(), before);
    assert!(e.auto_sample(SYN, &Spec { step: 0, ..spec() }, &AtomicBool::new(false), &mut |_, _| {}).is_err());
    assert!(e.auto_sample(999, &spec(), &AtomicBool::new(false), &mut |_, _| {}).is_err());
}

#[test]
fn a_map_naming_a_missing_source_is_refused() {
    let e = song();
    let id = e.project().next_id + 5;
    let mut c = Channel::sampler(id, "M", "#fff", e.project().sources.first().map_or(1, |s| s.id));
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(ChopState {
            params: [("mode".to_string(), cp::MODE_MULTI as f64)].into_iter().collect(),
            multi: Some(Box::new(ChopMulti { sfz: "<region> sample=src987654".into(), ..Default::default() })),
            ..Default::default()
        });
    }
    assert!(e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).is_err());
}

fn tone(f: f32, secs: f32) -> Arc<Audio> {
    let n = (secs * SR as f32) as usize;
    let d = (0..n)
        .flat_map(|i| {
            let y = 0.4 * (std::f32::consts::TAU * f * i as f32 / SR as f32).sin();
            [y, y]
        })
        .collect();
    Arc::new(Audio::from_stereo(d, SR, 2))
}

#[test]
fn multi_plays_and_takes_new_maps_without_allocating() {
    let audio: HashMap<u64, Arc<Audio>> =
        [(1, tone(220.0, 1.0)), (2, tone(440.0, 1.0)), (3, tone(330.0, 0.3)), (4, tone(660.0, 1.0))].into_iter().collect();
    // round robins, a loop and release samples; velocity layers for Morph; the filter with its
    // envelope, the pitch envelope and live CC modulations of level, pan, pitch and filter
    let text = "<global> amp_veltrack=0\n<region> sample=src1 hikey=63 pitch_keycenter=57 seq_length=2 seq_position=1 loop_mode=loop_continuous loop_start=0 loop_end=47999 hivel=80\n\
                <region> sample=src2 hikey=63 pitch_keycenter=69 seq_length=2 seq_position=2 hivel=80 fil_type=bpf_1p cutoff=900\n\
                <region> sample=src4 hikey=63 pitch_keycenter=69 lovel=81 fil_type=lpf_2p cutoff=400 resonance=9 fil_veltrack=1200 fil_keytrack=50 \
                fileg_attack=0.01 fileg_decay=0.2 fileg_depth=2400 pitcheg_decay=0.05 pitcheg_depth=-200 cutoff_oncc74=2400 resonance_oncc71=6 \
                amplitude_oncc11=100 volume_oncc7=-6 pan_oncc10=50 pitch_oncc1=100 cutoff_smoothcc74=30\n\
                <region> sample=src3 lokey=64 trigger=release fil_type=hpf_2p cutoff=300\n";
    let build = || {
        let (bank, info) = multi::build(text, |id| audio.get(&id).cloned()).unwrap().unwrap();
        ChopData::from_multi(None, bank, info)
    };
    let mut v = vec![0f32; cp::COUNT];
    for (i, d) in cp::params().iter().enumerate() {
        v[i] = d.def as f32;
    }
    v[cp::MODE] = cp::MODE_MULTI as f32;
    v[cp::RR_ROW] = 2.0;
    v[cp::SNAP] = 30.0;
    v[cp::MORPH] = 100.0;
    let mut c = Chop::new();
    c.set_values(&v);
    let _ = c.set_data(build());
    c.prepare(SR as f32, 256);
    let spare: Box<dyn std::any::Any + Send> = Box::new(build());
    let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
    let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: 0.0, playing: true };
    let mut spare = Some(spare);
    let mut back = None;
    ARMED.with(|a| a.set(true));
    for b in 0..200 {
        let k = 50 + (b % 20) as u8;
        let cc = [74u8, 71, 11, 7, 10, 1, 121][b as usize % 7];
        let evs = [
            InstEvent { offset: 3, msg: InstMsg::NoteOn { key: k, vel: 0.2 + 0.79 * ((b * 37) % 100) as f32 / 100.0, id: b, tuning: 0.0 } },
            InstEvent { offset: 100, msg: InstMsg::Control { cc, value: ((b * 13) % 128) as f32 / 127.0 } },
            InstEvent { offset: 200, msg: InstMsg::NoteOff { key: k, id: b } },
        ];
        if b == 100 {
            back = c.swap_data(spare.take().unwrap());
        }
        c.process(&evs, &mut l, &mut r, &ctx);
    }
    ARMED.with(|a| a.set(false));
    assert!(back.is_some(), "the old map comes back for the garbage ring");
    assert_eq!(
        ALLOCS.with(|n| n.get()),
        0,
        "no allocation while playing, picking round robins, morphing, following CCs or taking a new map"
    );
    assert!(l.iter().all(|x| x.is_finite()));
}

#[test]
fn velocity_morph_reaches_the_channel_and_saves_with_the_project() {
    let e = song();
    let r = e.auto_sample(SYN, &Spec { lo: 60, hi: 66, step: 6, layers: 3, ..spec() }, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    let id = add_sampled(&e, &r);
    // the Multi's notes between two recorded velocities
    let mut pt = e.project().patterns[0].clone();
    for n in pt.notes.iter_mut().filter(|n| n.ch == id) {
        n.v = 0.55;
    }
    e.apply(&[Op::PutPattern { pattern: pt }], false, None).unwrap();
    solo(&e, id);
    let plain = render(&e);
    let mut c = e.project().channel(id).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(st), .. } = &mut c.src {
        st.params.insert("morph".into(), 100.0);
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    let morphed = render(&e);
    assert!(morphed.iter().all(|x| x.is_finite()));
    let diff: Vec<f32> = morphed.iter().zip(&plain).map(|(a, b)| a - b).collect();
    assert!(rms(&diff) > 0.03 * rms(&plain), "Morph changes the notes between layers: {} vs {}", rms(&diff), rms(&plain));
    let path = temp("morph");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    let st = cstudio::chop_state(e.project().channel(id).unwrap()).cloned().unwrap();
    assert_eq!(st.params.get("morph"), Some(&100.0));
    let again = render(&e);
    assert!(again.iter().zip(&morphed).all(|(a, b)| (a - b).abs() < 1e-6), "the same sound after save and open");
}

#[test]
fn parts_play_pick_and_take_new_settings_without_allocating() {
    use wave_engine::dsp::suite::chop::parts::{self, Parts};
    use wave_engine::model::{ChopMulti, ChopPart, ChopPartSet};
    let audio: HashMap<u64, Arc<Audio>> = [(1, tone(220.0, 1.0)), (2, tone(440.0, 1.0)), (3, tone(330.0, 1.0))].into_iter().collect();
    let m = ChopMulti {
        sfz: "<region> sample=src1 pitch_keycenter=57 seq_length=2 seq_position=1\n<region> sample=src3 pitch_keycenter=57 seq_length=2 seq_position=2\n".into(),
        part: ChopPartSet { hikey: 70, level: -3.0, ..Default::default() },
        parts: vec![
            ChopPart { set: ChopPartSet { chan: 2, transpose: -12, pan: 0.5, ..Default::default() }, sfz: "<region> sample=src2 pitch_keycenter=69\n".into() },
            ChopPart { set: ChopPartSet { lokey: 60, solo: false, ..Default::default() }, sfz: "<region> sample=src3 trigger=release\n".into() },
            ChopPart { set: ChopPartSet::default(), sfz: String::new() },
        ],
        ..Default::default()
    };
    parts::check(&m).unwrap();
    let build = || ChopData::from_parts(None, parts::build(&m, |id| audio.get(&id).cloned()).unwrap().unwrap(), Parts::of(&m));
    let mut v = vec![0f32; cp::COUNT];
    for (i, d) in cp::params().iter().enumerate() {
        v[i] = d.def as f32;
    }
    v[cp::MODE] = cp::MODE_MULTI as f32;
    v[cp::RR_ROW] = 1.0;
    let mut c = Chop::new();
    c.set_values(&v);
    let _ = c.set_data(build());
    c.prepare(SR as f32, 256);
    // settings boxes and a new map, made off the audio thread
    let mut settings: Vec<Box<dyn std::any::Any + Send>> = (0..4)
        .map(|i| {
            let mut p = Parts::of(&m);
            p.p[i % 3].mute = i % 2 == 0;
            p.p[1].solo = i == 3;
            Box::new(p) as Box<dyn std::any::Any + Send>
        })
        .collect();
    let mut spare = Some(Box::new(build()) as Box<dyn std::any::Any + Send>);
    let mut back = Vec::with_capacity(8);
    let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
    let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: 0.0, playing: true };
    ARMED.with(|a| a.set(true));
    for b in 0..240 {
        let k = 48 + (b % 30) as u8;
        // a MIDI device's channel told for the note before it arrives
        Instrument::note_channel(&mut c, b + 1, (b % 3) as u8);
        let evs = [
            InstEvent { offset: 3, msg: InstMsg::NoteOn { key: k, vel: 0.7, id: b + 1, tuning: 0.0 } },
            InstEvent { offset: 200, msg: InstMsg::NoteOff { key: k, id: b + 1 } },
        ];
        if b % 50 == 25 {
            if let Some(s) = settings.pop() {
                back.push(c.swap_data(s));
            }
        }
        if b == 120 {
            back.push(c.swap_data(spare.take().unwrap()));
        }
        c.process(&evs, &mut l, &mut r, &ctx);
    }
    ARMED.with(|a| a.set(false));
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "no allocation while parts pick, glide, swap settings or take a new map");
    assert!(back.len() == 5 && back.iter().all(Option::is_some), "every box comes back for the garbage ring");
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
}
