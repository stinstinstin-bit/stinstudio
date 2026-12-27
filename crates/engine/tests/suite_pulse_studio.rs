//! Pulse on a Synth channel: a genre style plays its kit and groove at once (no notes), a new kit
//! is seeded, presets load, the channel saves and opens the same, a groove becomes the channel's
//! notes, one row is automated, and values and grooves reach the running audio thread without
//! allocating.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::dsp::suite::pstudio;
use wave_engine::dsp::suite::pulse::genres;
use wave_engine::dsp::suite::pulse::params::{g, GLOBAL};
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
const CH: Id = 5000;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-pulse-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

fn style(name: &str) -> PulseState {
    let mut v = PulseState::default();
    assert!(pstudio::load_style(&mut v, genres::style_index(name).unwrap(), 0, None));
    v
}

/// A song with one Pulse channel (a Synth channel holding a Pulse state) and nothing else.
fn song(v: PulseState) -> Arc<Engine> {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let synth = SynthState { pulse: Some(v), ..SynthState::default() };
    p.channels.push(Channel::new(CH, "Pulse", "#f08a4b", ChannelSrc::Synth { synth }));
    Engine::new(p, Arc::new(NoPlugins))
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

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 0.5, SR).unwrap()
}

fn pulse_of(e: &Engine) -> PulseState {
    pstudio::full(e.project().channel(CH).unwrap()).cloned().unwrap()
}

fn put_pulse(e: &Engine, f: impl FnOnce(&mut PulseState)) {
    let mut c = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Synth { synth } = &mut c.src {
        f(synth.pulse.get_or_insert_with(PulseState::default));
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

#[test]
fn a_genre_style_plays_its_kit_and_groove_at_once_and_saves() {
    // UK garage (UKG 2-step) and Afro house: the kit and its groove play from the style alone, no notes
    let garage = song(style("UKG 2-step"));
    let a = render(&garage);
    assert!(a.iter().all(|x| x.is_finite()));
    assert!(rms(&a) > 1e-3, "UKG 2-step plays: {}", rms(&a));
    let afro = song(style("Afro house"));
    let b = render(&afro);
    assert!(rms(&b) > 1e-3, "Afro house plays: {}", rms(&b));
    assert!(bits(&a) != bits(&b), "two styles, two kits and grooves");
    // a new kit (seeded) is another sound with the same groove
    put_pulse(&garage, |v| {
        pstudio::load_style(v, genres::style_index("UKG 2-step").unwrap(), 7, None);
    });
    assert!(bits(&render(&garage)) != bits(&a));
    // saved and opened: the same sound
    let path = temp("save");
    let before = render(&afro);
    afro.save(&path).unwrap();
    afro.open(&path).unwrap();
    assert_eq!(pulse_of(&afro), style("Afro house"));
    assert!(bits(&render(&afro)) == bits(&before), "the same sound after save and open");
    // every preset loads
    for i in 0..catalog::catalog().pulse.presets.len() {
        let mut v = PulseState::default();
        assert!(pstudio::load_preset(&mut v, i));
        put_pulse(&afro, |x| *x = v.clone());
    }
    // the first-open kit plays its grooves (Kick-mode and Init presets wait for notes)
    put_pulse(&afro, |x| *x = pstudio::first_open());
    assert!(rms(&render(&afro)) > 1e-3);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_groove_becomes_the_channels_notes() {
    let e = song(style("UKG 2-step"));
    let pid = e.project().next_id + 10;
    e.apply(&[Op::PulseGroove { chan_id: CH, pattern_id: pid, var: 0, bars: 2 }], false, None).unwrap();
    let p = e.project();
    let pat = p.patterns.iter().find(|x| x.id == pid).unwrap();
    assert!(pat.notes.len() >= 8 && pat.notes.iter().all(|n| n.ch == CH));
    let seq = pstudio::table()[GLOBAL + g::SEQ].id;
    assert_eq!(pulse_of(&e).params.get(seq), Some(&0.0), "the sequencer goes off: the notes play");
    assert!(rms(&render(&e)) < 1e-4, "no clip of it yet: silence");
    let clip = clip(pid + 1, pid, ClipKind::Pat, 0);
    e.apply(&[Op::PutClips { clips: vec![clip] }], false, None).unwrap();
    assert!(rms(&render(&e)) > 1e-3, "its notes play the kit");
    // a channel without Pulse has no groove
    assert!(e.apply(&[Op::PulseGroove { chan_id: 999_999, pattern_id: pid + 5, var: 0, bars: 2 }], false, None).is_err());
}

#[test]
fn one_pulse_row_is_automated() {
    let e = song(style("Classic Chicago house"));
    let plain = render(&e);
    let row = pstudio::table().iter().position(|d| d.id.ends_with(".level")).unwrap() as u32;
    let a = Automation {
        id: 9100,
        name: "kick".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::PluginInst { chan_id: CH, param_id: row },
        points: vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(8.0, 0.0)],
    };
    let clip = clip(9101, 9100, ClipKind::Auto, 1);
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![clip] }], false, None).unwrap();
    assert!(bits(&render(&e)) != bits(&plain), "the kick's level lane reaches the running Pulse");
}

#[test]
fn values_and_grooves_reach_the_audio_thread_without_allocating() {
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let e = song(style("Deep house"));
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    for _ in 0..SR as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
    }
    let mut heard = 0f32;
    for i in 0..12u32 {
        // off the audio thread: a face edit (values) or a new groove (a pattern bank)
        put_pulse(&e, |v| {
            if i % 2 == 0 {
                v.params.insert("swing".into(), 50.0 + f64::from(i));
            } else {
                v.groove_seed = i;
            }
        });
        ARMED.with(|a| a.set(true));
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
            heard = heard.max(rms(&l));
        }
        ARMED.with(|a| a.set(false));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
    assert!(heard > 1e-4, "Pulse plays live: {heard}");
}

#[test]
fn the_kit_op_loads_styles_presets_seeds_and_takes_pulse_off() {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.channels.push(Channel::new(CH, "Synth", "#f08a4b", ChannelSrc::Synth { synth: SynthState::default() }));
    let e = Engine::new(p, Arc::new(NoPlugins));
    assert!(rms(&render(&e)) < 1e-4, "a Synth channel without notes is silent");
    let afro = genres::style_index("Afro house").unwrap() as u32;
    e.apply(&[Op::PulseKit { chan_id: CH, preset: None, style: Some(afro), kit_seed: 0, groove_seed: 0 }], false, None).unwrap();
    let mut want = style("Afro house");
    want.params.insert(pstudio::table()[GLOBAL + g::SEQ].id.to_string(), 0.0); // a new kit waits for notes
    assert_eq!(pulse_of(&e), want);
    assert!(rms(&render(&e)) < 1e-4, "the kit plays no beat of its own");
    e.apply(&[Op::PulseKit { chan_id: CH, preset: None, style: Some(afro), kit_seed: 9, groove_seed: 3 }], false, None).unwrap();
    assert_eq!((pulse_of(&e).kit_seed, pulse_of(&e).groove_seed), (9, 3));
    e.apply(&[Op::PulseKit { chan_id: CH, preset: Some(0), style: None, kit_seed: 0, groove_seed: 0 }], false, None).unwrap();
    assert_eq!(pulse_of(&e).preset, Some(0));
    e.apply(&[Op::PulseKit { chan_id: CH, preset: None, style: None, kit_seed: 0, groove_seed: 0 }], false, None).unwrap();
    assert!(pstudio::full(e.project().channel(CH).unwrap()).is_none());
    assert!(rms(&render(&e)) < 1e-4, "Pulse off: the synth again");
    assert!(e.apply(&[Op::PulseKit { chan_id: CH, preset: None, style: Some(999), kit_seed: 0, groove_seed: 0 }], false, None).is_err());
}

/// A kit put on a channel plays only the channel's notes: its built-in groove waits for the
/// Sequencer switch, and a later kit keeps the switch as the user left it.
#[test]
fn a_new_kit_does_not_play_a_beat_of_its_own() {
    let seq = pstudio::table()[GLOBAL + g::SEQ].id;
    let mut p = Project::demo();
    let id = p.channels.iter().find(|c| matches!(c.src, ChannelSrc::Synth { .. })).expect("the demo has a synth").id;
    let kit = |preset| Op::PulseKit { chan_id: id, preset: Some(preset), style: None, kit_seed: 0, groove_seed: 0 };
    let at = |p: &Project| pstudio::full(p.channel(id).unwrap()).unwrap().params.get(seq).copied();
    ops::apply(&mut p, &kit(0)).unwrap();
    assert_eq!(at(&p), Some(0.0), "a new kit is silent until it gets notes");
    ops::apply(&mut p, &kit(1)).unwrap();
    assert_eq!(at(&p), Some(0.0), "the next kit too");
    // the switch turned on (the default, so not stored), as in songs saved before
    for c in p.channels.iter_mut().filter(|c| c.id == id) {
        if let ChannelSrc::Synth { synth } = &mut c.src {
            synth.pulse.as_mut().unwrap().params.remove(seq);
        }
    }
    ops::apply(&mut p, &kit(2)).unwrap();
    assert_eq!(at(&p), None, "a running sequencer keeps running through a kit change");
}
