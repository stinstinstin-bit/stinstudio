//! Every built-in instrument and effect, as the Plugins tab adds it: it loads, an instrument sounds
//! at once on a held note, an effect passes sound and does something (or is neutral by design), and
//! its settings survive save and reopen, sounding the same. `docs/stinstudio/plugin-table.md` holds
//! the result, one row each; run with `--nocapture` for the measured numbers.
//!
//! The lists come from the engine's own catalog, so a new effect is tested the day it is added.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use wave_engine::catalog::{self, new_fx, params, type_name, ParamDef, BUILTIN};
use wave_engine::dsp::suite::{cstudio, gstudio, kstudio, pstudio, vstudio};
use wave_engine::keys::{self, KeysBank, DEFAULT_INSTRUMENT};
use wave_engine::rack::{FxChain, FxRack, Macros, RackChain, RackMode, RackState};
use wave_engine::*;

const SR: u32 = 48_000;
const CH: Id = 7001;
const PART: Id = 7002;
const FX: Id = 7100;
/// The note starts on beat 2 (one second in) and lasts two beats.
const NOTE_AT: usize = SR as usize;
const NOTE_LEN: usize = SR as usize;

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
fn gap(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}
fn same(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stin-every-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every setting moved off where it starts: the next choice of a pick, a third of the way along a knob.
fn moved(table: &[ParamDef], now: &BTreeMap<String, f64>) -> BTreeMap<String, f64> {
    table
        .iter()
        .map(|d| {
            let v = now.get(d.id).copied().unwrap_or(d.def);
            let x = if d.options.is_some() {
                if v + 1.0 <= d.max {
                    v + 1.0
                } else {
                    d.min
                }
            } else {
                let step = (d.max - d.min) / 3.0;
                if v + step <= d.max {
                    v + step
                } else {
                    v - step
                }
            };
            (d.id.to_owned(), x)
        })
        .collect()
}

// ---------------------------------------------------------------- effects

/// A chord with a drum-like hit every half second, a little different on each side.
fn test_song(dir: &Path) -> PathBuf {
    let wav = dir.join("in.wav");
    let mut seed = 1u32;
    let x: Vec<f32> = (0..SR as usize * 5)
        .flat_map(|i| {
            let t = i as f32 / SR as f32;
            let tone = |hz: f32| (t * hz * std::f32::consts::TAU).sin();
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hit = (-(t % 0.5) * 30.0).exp() * (seed as f32 / u32::MAX as f32 - 0.5) * 0.6;
            [0.12 * (tone(220.0) + tone(277.2)) + hit, 0.12 * (tone(220.0) + tone(329.6)) + hit * 0.8]
        })
        .collect();
    sources::write_wav(&wav, &x, SR).unwrap();
    wav
}

fn fx_engine(dir: &Path) -> Arc<Engine> {
    let mut p = Project::routed();
    p.inserts.iter_mut().for_each(|m| m.fx.clear());
    p.bpm = 120.0;
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.import_audio(&[test_song(dir)], Some((2, 0.0))).unwrap();
    e
}

fn put_fx(e: &Engine, fx: Fx) {
    let insert_id = e.project().tracks[2].insert;
    e.apply(&[Op::PutFx { insert_id, fx, index: None }], false, None).unwrap();
}

fn fx_of(e: &Engine) -> Fx {
    e.project().inserts.iter().flat_map(|m| m.fx.clone()).find(|f| f.id == FX).unwrap()
}

/// Effects that leave the sound alone until a control is moved.
const NEUTRAL: &[(FxKind, &str)] = &[
    (FxKind::Eq, "a flat curve until a band is drawn"),
    (FxKind::Carve, "a flat curve until a band is drawn"),
    (FxKind::Build, "Build is at zero until it is raised"),
    (FxKind::Stereo, "width at 100 %"),
    (FxKind::Limit, "only peaks over its ceiling are held down"),
    (FxKind::Rack, "no chain in it yet"),
];
/// Effects whose starting sound lifts sharp hits over full scale: Multiband, the "OTT" sound at full
/// depth (a hit of 0.51 came out at 2.30).
const LOUD: &[FxKind] = &[FxKind::Multiband];
/// Effects that never change the sound.
const METERS: &[FxKind] = &[FxKind::Analyzer, FxKind::Lens, FxKind::Keystone];

#[test]
fn every_effect_passes_sound_does_something_and_keeps_its_settings() {
    let dir = temp("fx");
    let mut bad = vec![];
    for kind in BUILTIN.into_iter().chain([FxKind::Rack]) {
        let name = type_name(kind);
        let e = fx_engine(&dir);
        let render = |e: &Engine| e.render(0.0, 8.0, 0.0, SR).unwrap();
        let dry = render(&e);
        let mut fx = new_fx(FX, kind, 120.0);
        let delay = catalog::latency_at(&fx, SR as f32, 120.0);
        put_fx(&e, fx.clone());
        let wet = render(&e);
        let change = gap(&dry, &wet);
        let top = peak(&wet);
        let at = wet.iter().position(|v| v.abs() == top).unwrap_or(0);
        let rates = [44_100, 96_000].map(|sr| e.render(0.0, 8.0, 0.0, sr).unwrap());
        // every setting moved
        fx = fx_of(&e);
        fx.params = moved(params(kind), &fx.params);
        fx.preset = None;
        if kind == FxKind::Eq {
            fx.bands.as_mut().unwrap()[2].g = 9.0;
        }
        if kind == FxKind::Rack {
            let inner = Fx { id: FX + 2, ..new_fx(FX + 2, FxKind::Sat, 120.0) };
            fx.rack = Some(FxRack {
                chains: vec![FxChain { id: FX + 1, name: String::new(), vol: 0.5, pan: 0.2, muted: false, fx: vec![inner] }],
                ..Default::default()
            });
        }
        put_fx(&e, fx);
        let set = fx_of(&e);
        let edited = render(&e);
        let change_set = gap(&dry, &edited);
        let path = dir.join("p.stinstudio");
        e.save(&path).unwrap();
        let e2 = Engine::new(Project::empty(), Arc::new(NoPlugins));
        e2.open(&path).unwrap();
        let kept = fx_of(&e2) == set;
        let alike = same(&render(&e2), &edited);
        println!(
            "fx {name:22} peak {:.2} (dry {:.2}) level {:.3} (dry {:.3}) delay {delay} peak at {:.2} s change {change:.4} set {change_set:.4} kept {kept} alike {alike}",
            peak(&wet),
            peak(&dry),
            rms(&wet),
            rms(&dry),
            at as f32 / 2.0 / SR as f32
        );
        let mut fail = |ok: bool, what: &str| {
            if !ok {
                bad.push(format!("{name}: {what}"));
            }
        };
        fail(wet.iter().chain(&edited).all(|v| v.is_finite()), "not finite");
        fail(rms(&wet) > rms(&dry) * 0.05, "loses the sound as it loads");
        fail(rates.iter().all(|y| y.iter().all(|v| v.is_finite()) && rms(y) > 0.005), "does not run at 44.1 or 96 kHz");
        fail((peak(&wet) <= 1.0) != LOUD.contains(&kind), "clips as it loads, or no longer does: see LOUD");
        if METERS.contains(&kind) {
            fail(change == 0.0 && change_set == 0.0, "a meter must not change the sound");
        } else {
            let neutral = NEUTRAL.iter().any(|(k, _)| *k == kind);
            fail((change < 1e-3) == neutral, "neutral as it loads, or no longer neutral: see NEUTRAL");
            fail(change_set > 1e-3, "does nothing with its settings moved");
        }
        fail(kept, "its settings change on save and reopen");
        fail(alike, "sounds different after save and reopen");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// ---------------------------------------------------------------- instruments

struct Inst {
    name: &'static str,
    channel: Channel,
    /// Channels it plays, for a rack.
    parts: Vec<Channel>,
    key: u8,
    /// The channel with every setting moved.
    set: Channel,
}

fn chan(src: ChannelSrc) -> Channel {
    Channel { root: 60, ..Channel::new(CH, "I", "#4f8ef7", src) }
}

/// The built-in synth's settings, as its panel shows them.
fn synth_rows() -> Vec<ParamDef> {
    poly::catalog().sections.iter().flat_map(|s| s.params.to_vec()).collect()
}

fn synth(s: SynthState) -> Channel {
    chan(ChannelSrc::Synth { synth: s })
}

/// The grand piano that ships inside the app; `None` where its recordings were not fetched.
fn piano() -> Option<Arc<KeysBank>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/resources/keys");
    let info = keys::instrument(DEFAULT_INSTRUMENT).unwrap();
    if !KeysBank::present(info, &dir) {
        println!("not tested: Keys and Hybrid (the piano recordings are not in app/resources/keys)");
        return None;
    }
    Some(Arc::new(KeysBank::load_instrument(info, &dir).unwrap()))
}

/// The instruments of the Plugins tab with the settings its button gives them
/// (`ui/src/views/PluginsTab.tsx`, `instChannel`), the sampler and the instrument rack.
fn instruments(sample: Id, with_piano: bool) -> Vec<Inst> {
    let one = |name, channel: Channel, set: Channel| Inst { name, channel, parts: vec![], key: 60, set };
    let mut out = vec![];

    let mut v = VertexState::default();
    assert!(vstudio::load_preset(&mut v, 0));
    let mut w = v.clone();
    w.params = moved(vstudio::table(), &v.params);
    w.params.insert(vstudio::ENGINE.into(), 0.0);
    let on = |v| synth(SynthState { vertex: Some(v), ..Default::default() });
    out.push(one("Vertex", on(v), on(w)));

    // through its own op, which leaves Pulse's sequencer off: only the notes on the grid play
    let mut p = Project::empty();
    p.channels = vec![synth(SynthState::default())];
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.apply(&[Op::PulseKit { chan_id: CH, preset: Some(0), style: None, kit_seed: 0, groove_seed: 0 }], false, None).unwrap();
    let ChannelSrc::Synth { synth: s } = e.project().channel(CH).unwrap().src.clone() else { unreachable!() };
    let v = s.pulse.unwrap();
    let mut w = v.clone();
    w.params = moved(pstudio::table(), &v.params);
    let on = |v| synth(SynthState { pulse: Some(v), ..Default::default() });
    out.push(Inst { key: 36, ..one("Pulse", on(v), on(w)) });

    let v = gstudio::first_open();
    let mut w = v.clone();
    w.params = moved(gstudio::table(), &v.params);
    let on = |v| synth(SynthState { grove: Some(v), ..Default::default() });
    out.push(one("Grove", on(v), on(w)));

    let mut v = ChopState::default();
    assert!(cstudio::load_preset(&mut v, 0));
    let mut w = v.clone();
    w.params = moved(cstudio::table(), &v.params);
    let on = |chop| chan(ChannelSrc::Sample { source: sample, sampler: Default::default(), slices: vec![], chop });
    // its slices start on key 36; a key past the last slice is silent, and that includes the
    // channel's own root (60) for a recording of fewer than 25 slices
    out.push(Inst { key: 36, ..one("Chop", on(Some(v)), on(Some(w))) });
    let mut s = on(None);
    let ChannelSrc::Sample { sampler, .. } = &mut s.src else { unreachable!() };
    (sampler.end, sampler.reverse, sampler.semi, sampler.env, sampler.attack, sampler.release) = (0.7, true, 3, true, 20.0, 300.0);
    out.push(one("Sampler", on(None), s));

    let v = SynthState::default();
    let params = moved(&synth_rows(), &v.params);
    out.push(one("Synth", synth(v), synth(SynthState { params, ..Default::default() })));

    if with_piano {
        let on = |hybrid| chan(ChannelSrc::Hybrid { hybrid });
        let mut w = HybridState::default();
        w.synth.params = moved(&synth_rows(), &w.synth.params);
        out.push(one("Hybrid", on(HybridState::default()), on(w)));
        let on = |keys| chan(ChannelSrc::Keys { keys });
        out.push(one("Keys", on(KeysState::default()), on(KeysState { dynamics: 20.0, ..Default::default() })));
    }

    let on = |music_box| chan(ChannelSrc::MusicBox { music_box });
    let w = MusicBoxState { ring: 30.0, brightness: 20.0, body: 80.0, ..Default::default() };
    out.push(one("Music Box", on(MusicBoxState::default()), on(w)));
    let on = |resonator| chan(ChannelSrc::Resonator { resonator });
    let w = ResonatorState { material: 80.0, brightness: 20.0, space: 60.0, ..Default::default() };
    out.push(one("Resonator", on(ResonatorState::default()), on(w)));

    let part = Channel { id: PART, ..synth(SynthState::default()) };
    let on = |chain| {
        chan(ChannelSrc::Rack {
            rack: RackState { mode: RackMode::Layers, chains: vec![chain], macros: Macros::default(), ..Default::default() },
        })
    };
    let set = on(RackChain { transpose: 5, vel_lo: 0.1, ..RackChain::new(PART) });
    out.push(Inst { parts: vec![part], ..one("Instrument rack", on(RackChain::new(PART)), set) });
    out
}

/// A song of one note on the channel; `source` stays from the project it was imported into.
fn inst_engine(base: &Project, i: &Inst, channel: &Channel, key: u8, bank: &Option<Arc<KeysBank>>) -> Arc<Engine> {
    let mut p = base.clone();
    p.channels = vec![channel.clone()];
    p.channels.extend(i.parts.clone());
    p.patterns.truncate(1);
    (p.patterns[0].len, p.patterns[0].min_len) = (8.0, 8.0);
    p.patterns[0].notes = vec![Note { v: 0.8, ..Note::new(CH, 8.0, 8.0, Some(key)) }];
    let pat = p.patterns[0].id;
    p.clips.retain(|c| c.kind == ClipKind::Pat && c.source == pat);
    p.clips.truncate(1);
    p.clips[0].start = 0.0;
    p.clips[0].offset = 0.0;
    p.clips[0].len = 8.0;
    p.automations.clear();
    let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
    e.set_project(p, None, None).unwrap(); // reads the recording a sampler plays
    e.set_keys_bank(DEFAULT_INSTRUMENT, bank.clone());
    e
}

/// The strongest repeat of the left side between two times, as a frequency (70 to 1000 Hz).
fn pitch(x: &[f32], from: usize) -> f32 {
    let l: Vec<f32> = x[from * 2..(from + 12_000) * 2].iter().step_by(2).copied().collect();
    let n = l.len() - 700;
    let score = |lag: usize| {
        let (mut ab, mut bb) = (0.0f64, 1e-12f64);
        for i in 0..n {
            ab += f64::from(l[i] * l[i + lag]);
            bb += f64::from(l[i + lag] * l[i + lag]);
        }
        ab / bb.sqrt()
    };
    let s: Vec<f64> = (48..686).map(score).collect();
    let top = s.iter().copied().fold(0.0, f64::max);
    // the first repeat about as strong as the strongest: not an octave below
    let k = (1..s.len() - 1).find(|&k| s[k] > top * 0.9 && s[k] >= s[k - 1] && s[k] >= s[k + 1]).unwrap_or(0);
    SR as f32 / (k + 48) as f32
}

#[test]
fn every_instrument_sounds_at_once_in_time_and_keeps_its_settings() {
    let dir = temp("inst");
    let e = Engine::new(Project::sketch(), Arc::new(NoPlugins));
    let sample = e.import_audio(&[test_song(&dir)], None).unwrap().0[0];
    let mut base = e.project();
    base.bpm = 120.0;
    base.inserts.iter_mut().for_each(|m| m.fx.clear());
    let bank = piano();
    let mut bad = vec![];
    let render = |e: &Engine| e.render(0.0, 8.0, 0.0, SR).unwrap();
    for i in instruments(sample, bank.is_some()) {
        let e = inst_engine(&base, &i, &i.channel, i.key, &bank);
        let x = render(&e);
        let first = x.iter().position(|v| v.abs() > 1e-3).map(|k| (k / 2) as f64 / f64::from(SR) * 1e3 - 1e3);
        let held = &x[NOTE_AT * 2..(NOTE_AT + NOTE_LEN) * 2];
        let up = render(&inst_engine(&base, &i, &i.channel, i.key + 7, &bank));
        let (lo, hi) = (pitch(&x, NOTE_AT + 6000), pitch(&up, NOTE_AT + 6000));
        println!(
            "inst {:16} first sound {:?} ms after the note, before it {:.5}, peak {:.3}, held level {:.3}, end {:.4}, pitch {lo:.0} Hz, a fifth up {hi:.0} Hz",
            i.name, first, peak(&x[..NOTE_AT * 2]), peak(&x), rms(held), peak(&x[x.len() - 9600..])
        );
        let mut fail = |ok: bool, what: &str| {
            if !ok {
                bad.push(format!("{}: {what}", i.name));
            }
        };
        fail(x.iter().all(|v| v.is_finite()), "not finite");
        fail(first.is_some_and(|ms| (-1.0..100.0).contains(&ms)), "does not sound at once, on the note");
        fail(rms(held) > 0.005, "too quiet to hear on a held note");
        fail(peak(&x) <= 1.0, "clips on one note");
        fail(gap(&x, &up) > 1e-3, "another key plays the same");
        // Pulse and Chop play another drum or slice on each key, and the recording is a chord
        if !["Pulse", "Chop", "Sampler"].contains(&i.name) {
            fail((lo / 261.6 - 1.0).abs() < 0.03 && (hi / 392.0 - 1.0).abs() < 0.03, "plays the wrong pitch");
        }
        fail(peak(&x[x.len() - 9600..]) < peak(held) * 0.5, "keeps sounding two seconds after the note ends");
        for sr in [44_100, 96_000] {
            let y = e.render(0.0, 8.0, 0.0, sr).unwrap();
            fail(y.iter().all(|v| v.is_finite()) && peak(&y) > 0.01, &format!("does not play at {sr} Hz"));
        }

        // every setting moved, saved and opened
        let e = inst_engine(&base, &i, &i.set, i.key, &bank);
        let set = e.project().channel(CH).unwrap().clone();
        let edited = render(&e);
        let path = dir.join("p.stinstudio");
        e.save(&path).unwrap();
        let e2 = Engine::new(Project::empty(), Arc::new(NoPlugins));
        e2.open(&path).unwrap();
        e2.set_keys_bank(DEFAULT_INSTRUMENT, bank.clone());
        fail(edited.iter().all(|v| v.is_finite()), "not finite with its settings moved");
        fail(gap(&x, &edited) > 1e-3, "its settings change nothing");
        fail(set.src == i.set.src, "its settings are not taken as given");
        fail(e2.project().channel(CH) == Some(&set), "its settings change on save and reopen");
        fail(same(&render(&e2), &edited), "sounds different after save and reopen");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Keystone plays in front of an instrument: its style is heard at once with no notes placed.
#[test]
fn keystone_on_a_synth_plays_and_keeps_its_settings() {
    let dir = temp("key");
    let mut p = Project::routed();
    p.inserts.iter_mut().for_each(|m| m.fx.clear());
    p.channels = vec![synth(SynthState::default())];
    let e = Engine::new(p, Arc::new(NoPlugins));
    let render = |e: &Engine| e.render(0.0, 8.0, 0.0, SR).unwrap();
    assert!(peak(&render(&e)) < 1e-6);
    e.apply(&[Op::KeystoneStyle { chan_id: CH, style: Some(0), part: 1, seed: 0 }], false, None).unwrap();
    let state = e.project().stin.keystone[&CH].clone();
    let mut set = state.clone();
    let row = kstudio::table().iter().find(|d| d.id == "gate" || d.id == "vel").map(|d| d.id);
    if let Some(id) = row {
        set.params.insert(id.into(), 40.0);
    }
    e.apply(&[Op::PutKeystone { chan_id: CH, keystone: Some(set.clone()) }], false, None).unwrap();
    let x = render(&e);
    println!("keystone peak {:.3} level {:.3} moved {row:?}", peak(&x), rms(&x));
    assert!(x.iter().all(|v| v.is_finite()) && rms(&x) > 1e-3 && peak(&x) <= 1.0);
    let path = dir.join("p.stinstudio");
    e.save(&path).unwrap();
    let e2 = Engine::new(Project::empty(), Arc::new(NoPlugins));
    e2.open(&path).unwrap();
    assert_eq!(e2.project().stin.keystone[&CH], set);
    assert!(same(&render(&e2), &x));
    let _ = std::fs::remove_dir_all(&dir);
}
