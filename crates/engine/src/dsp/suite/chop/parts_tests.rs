//! Multi's parts (design §4 "Multitimbral parts"): a single map plays bit for bit as the
//! multisample voice alone (old projects unchanged); parts pick by MIDI channel and key range;
//! transpose, level, pan, mute and solo apply; settings alone glide without a rebuild; each
//! part keeps its own round robin; fuzzed part states are refused or play finite.

use std::collections::HashMap;
use std::sync::Arc;

use super::data::ChopData;
use super::multi;
use super::params::{self as pr, COUNT};
use super::parts::{self, Parts};
use super::*;
use crate::dsp::suite::testkit::{max_diff, note_off, note_on, rms, BPM};
use crate::model::{ChopMulti, ChopPart, ChopPartSet};
use crate::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
use crate::sources::Audio;

const SR: u32 = 48_000;

fn vals() -> Vec<f32> {
    let mut v = vec![0f32; COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v[pr::MODE] = pr::MODE_MULTI as f32;
    v
}

fn sine(f: f32, secs: f32) -> Arc<Audio> {
    let n = (secs * SR as f32) as usize;
    let d = (0..n)
        .flat_map(|i| {
            let y = 0.4 * (std::f32::consts::TAU * f * i as f32 / SR as f32).sin();
            [y, y]
        })
        .collect();
    Arc::new(Audio::from_stereo(d, SR, 2))
}

/// Sources 1..=4: 220, 330, 440, 660 Hz, one second each, looped in their maps.
fn audio() -> HashMap<u64, Arc<Audio>> {
    [(1u64, 220.0f32), (2, 330.0), (3, 440.0), (4, 660.0)].into_iter().map(|(id, f)| (id, sine(f, 1.0))).collect()
}

/// One zone across the keyboard playing `src` at its own pitch on key `center`, looped.
fn map(src: u64, center: u8) -> String {
    format!("<region> sample=src{src} pitch_keycenter={center} amp_veltrack=0 loop_mode=loop_continuous loop_start=0 loop_end=47999\n")
}

fn multi(part1: (&str, ChopPartSet), more: &[(&str, ChopPartSet)]) -> ChopMulti {
    ChopMulti {
        sfz: part1.0.to_string(),
        from: None,
        part: part1.1,
        parts: more.iter().map(|(t, s)| ChopPart { set: s.clone(), sfz: t.to_string() }).collect(),
        ..Default::default()
    }
}

fn data(m: &ChopMulti, a: &HashMap<u64, Arc<Audio>>) -> ChopData {
    let built = parts::build(m, |id| a.get(&id).cloned()).unwrap().expect("all loaded");
    ChopData::from_parts(None, built, Parts::of(m))
}

fn chop(d: ChopData) -> Chop {
    let mut c = Chop::new();
    c.set_values(&vals());
    c.set_data(d);
    c.prepare(SR as f32, 1024);
    c
}

/// Renders in blocks of `bs`; `at(block, chop)` runs before each block (MIDI channels told,
/// settings swapped).
fn run(c: &mut Chop, events: &[(usize, InstMsg)], frames: usize, bs: usize, mut at: impl FnMut(usize, &mut Chop)) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    let (mut p, mut k, mut b) = (0, 0, 0);
    let mut buf = Vec::new();
    while p < frames {
        let end = (p + bs).min(frames);
        at(b, c);
        buf.clear();
        while k < events.len() && events[k].0 < end {
            buf.push(InstEvent { offset: (events[k].0.max(p) - p) as u32, msg: events[k].1 });
            k += 1;
        }
        let ctx = ProcessCtx { sample_rate: SR as f32, bpm: BPM, beat: p as f64 / SR as f64 * BPM / 60.0, playing: true };
        c.process(&buf, &mut l[p..end], &mut r[p..end], &ctx);
        p = end;
        b += 1;
    }
    (l, r)
}

/// Goertzel power of `f` in `x`.
fn power(x: &[f32], f: f32) -> f32 {
    let w = std::f32::consts::TAU * f / SR as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f32, 0f32);
    for &v in x {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0) / (x.len() * x.len()) as f32
}

/// Which of `fs` sound in `x` (power within 20 dB of the loudest).
fn heard(x: &[f32], fs: &[f32]) -> Vec<f32> {
    let p: Vec<f32> = fs.iter().map(|&f| power(x, f)).collect();
    let top = p.iter().cloned().fold(0.0, f32::max);
    if top < 1e-9 {
        return Vec::new();
    }
    fs.iter().zip(&p).filter(|(_, &q)| q > top * 0.01).map(|(&f, _)| f).collect()
}

const FS: [f32; 6] = [220.0, 330.0, 440.0, 660.0, 880.0, 110.0];

/// One held note on `key` (told MIDI channel `ch`, 0..15, when set); what sounds.
fn play(m: &ChopMulti, key: u8, ch: Option<u8>) -> Vec<f32> {
    let a = audio();
    let mut c = chop(data(m, &a));
    let (l, _) = run(&mut c, &[(0, note_on(key, 0.8, 7))], 14_400, 256, |b, c| {
        if b == 0 {
            if let Some(ch) = ch {
                Instrument::note_channel(c, 7, ch);
            }
        }
    });
    heard(&l[4800..], &FS)
}

fn set(f: impl FnOnce(&mut ChopPartSet)) -> ChopPartSet {
    let mut s = ChopPartSet::default();
    f(&mut s);
    s
}

#[test]
fn a_single_map_plays_bit_identical_to_the_multisample_voice() {
    let a = audio();
    let text = "<global> amp_veltrack=0\n<region> sample=src1 hikey=59 pitch_keycenter=57 ampeg_release=0.2\n\
                <region> sample=src2 lokey=60 pitch_keycenter=64 seq_length=2 seq_position=1\n\
                <region> sample=src3 lokey=60 pitch_keycenter=64 seq_length=2 seq_position=2\n";
    let m = ChopMulti { sfz: text.into(), ..Default::default() };
    for &bs in &[64usize, 256, 1000] {
        let ev = super::tests::classic_events(SR as f32);
        let d = data(&m, &a);
        let want = super::tests::direct(&d, 0, &ev, 48_000, bs, SR as f32);
        let mut c = chop(data(&m, &a));
        let (l, _) = run(&mut c, &ev, 48_000, bs, |_, _| {});
        assert!(rms(&want) > 1e-4);
        assert!(l == want, "block {bs}: differs by {}", max_diff(&l, &want));
        // and the single-map data an older build made plays the same
        let (bank, info) = multi::build(text, |id| a.get(&id).cloned()).unwrap().unwrap();
        let mut old = chop(ChopData::from_multi(None, bank, info));
        let (lo, _) = run(&mut old, &ev, 48_000, bs, |_, _| {});
        assert!(lo == want, "block {bs}: the old single map differs by {}", max_diff(&lo, &want));
    }
}

#[test]
fn parts_pick_by_midi_channel() {
    let (m1, m2) = (map(1, 57), map(3, 57));
    let m = multi((&m1, set(|s| s.chan = 1)), &[(&m2, set(|s| s.chan = 2))]);
    assert_eq!(play(&m, 57, None), vec![220.0], "a note it was not told about is channel 1");
    assert_eq!(play(&m, 57, Some(0)), vec![220.0]);
    assert_eq!(play(&m, 57, Some(1)), vec![440.0], "MIDI channel 2 plays part 2");
    assert!(play(&m, 57, Some(5)).is_empty(), "channel 6 reaches neither");
    // Any takes every channel; both parts on Any layer
    let any = multi((&m1, ChopPartSet::default()), &[(&m2, ChopPartSet::default())]);
    assert_eq!(play(&any, 57, Some(9)), vec![220.0, 440.0]);
}

#[test]
fn parts_pick_by_key_range() {
    let (m1, m2) = (map(1, 57), map(3, 69));
    let m = multi((&m1, set(|s| s.hikey = 59)), &[(&m2, set(|s| s.lokey = 60))]);
    assert_eq!(play(&m, 57, None), vec![220.0], "the low split");
    assert_eq!(play(&m, 69, None), vec![440.0], "the high split");
    // an overlap layers
    let m3 = map(4, 69);
    let o = multi((&m1, set(|s| s.hikey = 70)), &[(&m3, set(|s| s.lokey = 60))]);
    assert_eq!(play(&o, 69, None), vec![440.0, 660.0], "part 1 an octave up its zone, part 2 at its own");
}

#[test]
fn transpose_level_pan_mute_and_solo_apply() {
    let a = audio();
    let m1 = map(1, 57);
    // transpose: +12 plays the zone an octave up, −12 down
    assert_eq!(play(&multi((&m1, set(|s| s.transpose = 12)), &[]), 57, None), vec![440.0]);
    assert_eq!(play(&multi((&m1, set(|s| s.transpose = -12)), &[]), 57, None), vec![110.0]);
    // a key transposed off the keyboard plays nothing
    assert!(play(&multi((&m1, set(|s| s.transpose = 48)), &[]), 100, None).is_empty());
    let level = |s: ChopPartSet| {
        let mut c = chop(data(&multi((&m1, s), &[]), &a));
        let (l, r) = run(&mut c, &[(0, note_on(57, 0.8, 1))], 24_000, 256, |_, _| {});
        (rms(&l[4800..]), rms(&r[4800..]))
    };
    let (l0, r0) = level(ChopPartSet::default());
    let (l6, _) = level(set(|s| s.level = -6.0));
    assert!((20.0 * (l6 / l0).log10() + 6.0).abs() < 0.1, "−6 dB: {}", 20.0 * (l6 / l0).log10());
    let (pl, pr_) = level(set(|s| s.pan = -1.0));
    assert!(pl > 0.9 * l0 && pr_ < 1e-3 * r0, "hard left: {pl} {pr_} (centre {l0})");
    let (ml, mr) = level(set(|s| s.mute = true));
    assert!(ml == 0.0 && mr == 0.0, "muted");
    // solo: only soloed parts sound
    let m2 = map(3, 57);
    assert_eq!(play(&multi((&m1, ChopPartSet::default()), &[(&m2, set(|s| s.solo = true))]), 57, None), vec![440.0]);
    assert_eq!(play(&multi((&m1, set(|s| s.solo = true)), &[(&m2, set(|s| s.solo = true))]), 57, None), vec![220.0, 440.0]);
    // a part without zones is silent and does not stop the others
    assert_eq!(play(&multi((&m1, ChopPartSet::default()), &[("", ChopPartSet::default())]), 57, None), vec![220.0]);
    assert_eq!(play(&multi(("", ChopPartSet::default()), &[(&m2, ChopPartSet::default())]), 57, None), vec![440.0]);
}

#[test]
fn settings_alone_glide_and_keep_the_notes_playing() {
    let a = audio();
    let m1 = map(1, 57);
    let m = multi((&m1, ChopPartSet::default()), &[]);
    let mut c = chop(data(&m, &a));
    let muted = Parts::of(&multi((&m1, set(|s| s.mute = true)), &[]));
    let open = Parts::of(&m);
    let mut back = Vec::new();
    let (l, _) = run(&mut c, &[(0, note_on(57, 0.8, 1))], 48_000, 128, |b, c| {
        let p = match b {
            100 => Some(muted),
            250 => Some(open),
            _ => None,
        };
        if let Some(p) = p {
            let r = c.swap_data(Box::new(p)).expect("the box comes back");
            back.push(r.downcast::<Parts>().is_ok());
        }
    });
    assert_eq!(back, vec![true, true], "the settings box comes back for the garbage ring");
    // mute fades (no step bigger than the tone's own), reaches silence, and the held note
    // sounds again on unmute: the map was not rebuilt and the voice kept playing
    let step = l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    let tone_step = 0.4 * std::f32::consts::TAU * 220.0 / SR as f32 * 1.5;
    assert!(step < tone_step, "a click: {step} > {tone_step}");
    assert!(rms(&l[100 * 128 + 9600..250 * 128]) < 1e-4, "silent while muted");
    let before = rms(&l[4800..100 * 128]);
    let after = rms(&l[250 * 128 + 9600..]);
    assert!((after / before - 1.0).abs() < 0.05, "the held note plays on after unmute: {before} {after}");
}

#[test]
fn each_part_keeps_its_own_round_robin() {
    let a = audio();
    let rr = |s1: u64, s2: u64| {
        format!(
            "<global> amp_veltrack=0 pitch_keycenter=57\n<region> sample=src{s1} seq_length=2 seq_position=1\n<region> sample=src{s2} seq_length=2 seq_position=2\n"
        )
    };
    let (m1, m2) = (rr(1, 2), rr(3, 4));
    let m = multi((&m1, ChopPartSet::default()), &[(&m2, ChopPartSet::default())]);
    for rr_mode in [multi::RR_FORWARD, multi::RR_NO_REPEAT] {
        let mut c = chop(data(&m, &a));
        let mut v = vals();
        v[pr::RR_ROW] = rr_mode as f32;
        c.set_values(&v);
        let hit = 9600;
        let ev: Vec<(usize, InstMsg)> =
            (0..4).flat_map(|i| [(i * hit, note_on(57, 0.8, i as i32 + 1)), (i * hit + 6000, note_off(57, i as i32 + 1))]).collect();
        let (l, _) = run(&mut c, &ev, 4 * hit, 256, |_, _| {});
        let got: Vec<Vec<f32>> = (0..4).map(|i| heard(&l[i * hit + 1200..i * hit + 5800], &[220.0, 330.0, 440.0, 660.0])).collect();
        for g in &got {
            assert_eq!(g.len(), 2, "one zone of each part per note: {got:?}");
            let first = g[0] == 220.0;
            assert_eq!(g[1], if first { 440.0 } else { 660.0 }, "the parts step together, not each other: {got:?}");
        }
        if rr_mode == multi::RR_FORWARD {
            assert_eq!(got.iter().map(|g| g[0]).collect::<Vec<_>>(), vec![220.0, 330.0, 220.0, 330.0], "forward alternates");
        }
    }
}

/// A tiny seeded generator for the fuzz.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.next() % 10_000) as f32 / 10_000.0
    }
}

#[test]
fn fuzzed_part_states_are_refused_or_play_finite() {
    let a = audio();
    let mut g = Rng(0x2545_F491_4F6C_DD1D);
    let (mut ok, mut refused) = (0, 0);
    for round in 0..120 {
        // mostly in range, now and then one value out of it
        let mut s = || {
            let bad = g.next() % 12;
            let lo = (g.next() % 128) as u8;
            ChopPartSet {
                chan: if bad == 0 { 17 + (g.next() % 3) as u8 } else { (g.next() % 17) as u8 },
                lokey: lo,
                hikey: if bad == 1 { lo.saturating_sub(1 + (g.next() % 5) as u8) } else { lo + (g.next() % (128 - lo as u64)) as u8 },
                level: match bad {
                    2 => f32::NAN,
                    3 => g.f(13.0, 80.0),
                    _ => g.f(-60.0, 12.0),
                },
                pan: if bad == 4 { g.f(1.01, 3.0) } else { g.f(-1.0, 1.0) },
                transpose: if bad == 5 { 49 + (g.next() % 70) as i8 } else { (g.next() % 97) as i8 - 48 },
                mute: g.next() % 5 == 0,
                solo: g.next() % 4 == 0,
                out: None,
                unity: g.next() % 3 == 0,
            }
        };
        let n = (round % 10) as usize;
        let mut m = ChopMulti { sfz: map(1 + round as u64 % 4, 57), part: s(), ..Default::default() };
        for i in 0..n {
            let t = match i % 3 {
                0 => map(1 + i as u64 % 4, 40 + i as u8),
                1 => String::new(),
                _ => "<region> sample=src3 lokey=50 hikey=70 tune=30 pan=-50".into(),
            };
            m.parts.push(ChopPart { set: s(), sfz: t });
        }
        if parts::check(&m).is_err() {
            refused += 1;
            continue;
        }
        ok += 1;
        let mut c = chop(data(&m, &a));
        let ev: Vec<(usize, InstMsg)> =
            (0..12u8).map(|i| (i as usize * 700, note_on(30 + i * 7, 0.2 + 0.06 * i as f32, i as i32 + 1))).collect();
        let other = Parts::of(&m);
        let (l, r) = run(&mut c, &ev, 9600, 200, |b, c| {
            if b % 5 == 0 {
                Instrument::note_channel(c, b as i32 / 5 + 1, (b % 16) as u8);
            }
            if b == 20 {
                let mut p = other;
                p.p[0].mute = !p.p[0].mute;
                let _ = c.swap_data(Box::new(p));
            }
        });
        assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 8.0), "round {round}: not finite or bounded");
    }
    assert!(ok > 10 && refused > 10, "the fuzz covers both: {ok} played, {refused} refused");
    // the bad shapes each refused
    let bad = [
        set(|s| s.chan = 17),
        set(|s| {
            s.lokey = 70;
            s.hikey = 60
        }),
        set(|s| s.level = 13.0),
        set(|s| s.level = f32::INFINITY),
        set(|s| s.pan = 1.5),
        set(|s| s.transpose = 49),
    ];
    for b in bad {
        assert!(parts::check(&multi((&map(1, 57), b.clone()), &[])).is_err(), "{b:?}");
    }
    let nine = ChopMulti { sfz: map(1, 57), parts: vec![ChopPart::default(); 8], ..Default::default() };
    assert!(parts::check(&nine).is_err(), "nine parts");
    let foreign = multi((&map(1, 57), ChopPartSet::default()), &[("<region> sample=/tmp/x.wav", ChopPartSet::default())]);
    assert!(parts::check(&foreign).unwrap_err().contains("part 2"), "a part's map names a file, not a project source");
}

#[test]
fn the_studio_sends_settings_alone_and_drops_a_gone_source_per_part() {
    use crate::dsp::suite::cstudio;
    use crate::model::{Channel, ChannelSrc, ChopState};
    let mut c = Channel::sampler(5, "S", "#fff", 1);
    let m = multi((&map(1, 57), ChopPartSet::default()), &[(&map(3, 57), set(|s| s.chan = 2))]);
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(ChopState {
            params: [("mode".to_string(), pr::MODE_MULTI as f64)].into_iter().collect(),
            multi: Some(Box::new(m.clone())),
            ..Default::default()
        });
    }
    let v = cstudio::values(cstudio::full(&c).expect("plays the maps"), None);
    let k0 = cstudio::data_key(&c, &v, 120.0).unwrap();
    assert_eq!(cstudio::multi_sources(&c), vec![1, 3]);
    let edit = |c: &mut Channel, f: &dyn Fn(&mut ChopMulti)| {
        if let Some(Some(s)) = cstudio::chop_state_mut(c) {
            f(s.multi.as_deref_mut().unwrap());
        }
    };
    let mut c2 = c.clone();
    edit(&mut c2, &|m| m.parts[0].set.level = -3.0);
    let k1 = cstudio::data_key(&c2, &v, 120.0).unwrap();
    assert!(k1 != k0 && k1.same_data(&k0), "a level change is settings alone");
    let p = k1.parts_data().downcast::<Parts>().unwrap();
    assert!((p.p[1].gain - crate::dsp::db_to_gain(-3.0)).abs() < 1e-6);
    let mut c3 = c.clone();
    edit(&mut c3, &|m| m.parts[0].sfz = map(4, 57));
    assert!(!cstudio::data_key(&c3, &v, 120.0).unwrap().same_data(&k0), "a map change rebuilds");
    // a source that leaves takes only the part that plays it
    assert!(cstudio::drop_source(&mut c, 3));
    let s = cstudio::chop_state(&c).unwrap().multi.as_deref().unwrap();
    assert!(s.parts[0].sfz.is_empty() && s.parts[0].set.chan == 2 && !s.sfz.is_empty());
    cstudio::check(cstudio::chop_state(&c).unwrap()).unwrap();
    // saved and loaded: an older Multi (no part fields) is one neutral part; a new one keeps them
    let old: ChopMulti = serde_json::from_str(r#"{"sfz":"<region> sample=src1"}"#).unwrap();
    assert!(old.part.is_neutral() && old.parts.is_empty());
    assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"sfz":"<region> sample=src1"}"#, "nothing new written for it");
    let back: ChopMulti = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
}
