use std::path::Path;

use super::search::{Aspect, Library, Query, Track};
use super::*;
use crate::sample_info::{self, SampleInfo, SampleKey, SampleKind, SampleTempo};

const SR: u32 = 48_000;

// ------------------------------------------------------------------ synthetic sounds

fn lcg(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
}

/// A kick: a sine falling from `top` Hz to `base` Hz in 60 ms, dying away, with a click.
fn kick(base: f32, top: f32, tau: f32, secs: f32) -> Vec<f32> {
    let n = (SR as f32 * secs) as usize;
    let mut ph = 0f32;
    let mut seed = 7;
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            let f = base + (top - base) * (-t / 0.02).exp();
            ph += std::f32::consts::TAU * f / SR as f32;
            let click = if t < 0.002 { lcg(&mut seed) * 0.3 } else { 0.0 };
            0.9 * ph.sin() * (-t / tau).exp() + click
        })
        .collect()
}

/// A closed hat: high-passed noise dying in `tau` seconds.
fn hat(tau: f32, secs: f32, cut: f32) -> Vec<f32> {
    let n = (SR as f32 * secs) as usize;
    let mut seed = 99;
    let a = (-std::f32::consts::TAU * cut / SR as f32).exp();
    let (mut x1, mut y1, mut x2, mut y2) = (0f32, 0f32, 0f32, 0f32);
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            let x = lcg(&mut seed);
            let y = a * (y1 + x - x1);
            x1 = x;
            y1 = y;
            let z = a * (y2 + y - x2);
            x2 = y;
            y2 = z;
            0.8 * z * (-t / tau).exp()
        })
        .collect()
}

/// A note of `harm` harmonics (amplitudes 1/k^`tilt`) at MIDI `midi`, with a linear attack,
/// a hold and a release.
fn tone(midis: &[f32], harm: usize, tilt: f32, attack: f32, hold: f32, release: f32) -> Vec<f32> {
    let n = (SR as f32 * (attack + hold + release)) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            let env = if t < attack {
                t / attack
            } else if t < attack + hold {
                1.0
            } else {
                (1.0 - (t - attack - hold) / release).max(0.0)
            };
            let mut s = 0.0;
            for (v, m) in midis.iter().enumerate() {
                let f0 = 440.0 * 2f32.powf((m - 69.0) / 12.0) * (1.0 + 0.0007 * v as f32);
                for k in 1..=harm {
                    let f = f0 * k as f32;
                    if f < SR as f32 * 0.45 {
                        s += (std::f32::consts::TAU * f * t + k as f32).sin() / (k as f32).powf(tilt);
                    }
                }
            }
            0.25 * env * s / midis.len() as f32
        })
        .collect()
}

fn clap() -> Vec<f32> {
    // three bursts 10 ms apart, then a tail: band-limited noise around 1–2 kHz
    let n = (SR as f32 * 0.3) as usize;
    let mut seed = 5;
    let (mut lp, mut hp_in, mut hp) = (0f32, 0f32, 0f32);
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            let x = lcg(&mut seed);
            lp += 0.12 * (x - lp);
            let y = 0.9 * (hp + lp - hp_in);
            hp_in = lp;
            hp = y;
            let burst = |at: f32| if t >= at { (-(t - at) / 0.004).exp() } else { 0.0 };
            let env =
                (burst(0.0) + burst(0.011) + burst(0.022)).min(1.0).max(if t > 0.022 { 0.6 * (-(t - 0.022) / 0.07).exp() } else { 0.0 });
            2.0 * y * env
        })
        .collect()
}

fn facts_of(mono: &[f32], name: &str) -> (SampleInfo, Facts) {
    let info = sample_info::analyze_mono(mono, SR, Path::new(name));
    let f = info.facts.clone().expect("facts measured");
    (info, f)
}

// ------------------------------------------------------------------ 1. analysis

#[test]
fn synthetic_sounds_get_their_roles_and_pitches() {
    let (_, k) = facts_of(&kick(48.0, 180.0, 0.11, 0.6), "x/s1.wav");
    assert_eq!(k.role, Role::Kick, "{k:?}");
    assert_eq!(k.role_from, Origin::Audio);
    assert!(k.low > 0.45 && k.attack < 0.01, "{k:?}");
    assert!(k.pitch.is_some_and(|p| p < 45.0), "a kick's tail is low: {:?}", k.pitch);

    let (_, h) = facts_of(&hat(0.025, 0.15, 7000.0), "x/s2.wav");
    assert_eq!(h.role, Role::Hat, "{h:?}");
    assert!(h.bright > 0.75 && h.tonal < facts::TONAL, "{h:?}");

    let (_, oh) = facts_of(&hat(0.12, 0.6, 7000.0), "x/s3.wav");
    assert_eq!(oh.role, Role::OpenHat, "{oh:?}");

    let (_, b) = facts_of(&tone(&[36.0], 20, 1.5, 0.004, 0.8, 0.1), "x/s4.wav");
    assert_eq!(b.role, Role::Bass, "{b:?}");
    let p = b.pitch.expect("a bass note has a pitch");
    assert!((p - 36.0).abs() < 0.3, "bass at C2 heard at {p}");
    assert!(!b.poly);

    let (_, pad) = facts_of(&tone(&[60.0, 64.0, 67.0], 10, 2.0, 0.5, 2.5, 0.5), "x/s5.wav");
    assert_eq!(pad.role, Role::Pad, "{pad:?}");
    assert!(pad.poly, "a triad is several notes");
    let p = pad.pitch.expect("a pad has a lowest note");
    assert!((p - 60.0).abs() < 0.3, "pad's lowest note C4 heard at {p}");

    let (_, lead) = facts_of(&tone(&[69.0], 12, 1.0, 0.003, 0.3, 0.1), "x/s6.wav");
    assert_eq!(lead.role, Role::Lead, "{lead:?}");
    assert!((lead.pitch.unwrap() - 69.0).abs() < 0.3);

    let (_, c) = facts_of(&clap(), "x/s7.wav");
    assert_eq!(c.role, Role::Clap, "{c:?}");
}

#[test]
fn names_come_first() {
    assert_eq!(facts::role_from_name("808 Kick 03", ""), Some(Role::Kick));
    assert_eq!(facts::role_from_name("Bass Drum Hard", ""), Some(Role::Kick));
    assert_eq!(facts::role_from_name("HH_Open_02", ""), Some(Role::OpenHat));
    assert_eq!(facts::role_from_name("Closed Hat 1", ""), Some(Role::Hat));
    assert_eq!(facts::role_from_name("Sub 808 F", ""), Some(Role::Bass));
    assert_eq!(facts::role_from_name("Vox Chop Am", ""), Some(Role::Vocal));
    assert_eq!(facts::role_from_name("Top Loop 124", ""), Some(Role::Drums));
    assert_eq!(facts::role_from_name("Organ Stab C", ""), Some(Role::Chord));
    assert_eq!(facts::role_from_name("Groove 3", "Shakers"), Some(Role::Perc));
    assert_eq!(facts::role_from_name("s1", "x"), None);
    // a hat named a kick is a kick: the name wins over the audio
    let (_, f) = facts_of(&hat(0.025, 0.15, 7000.0), "Drums/Kick 03.wav");
    assert_eq!((f.role, f.role_from), (Role::Kick, Origin::Name));
}

#[test]
fn facts_are_rate_independent_and_survive_the_cache() {
    let at = |sr: u32| {
        let n = (sr as f32 * 0.6) as usize;
        let mono: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / sr as f32;
                (0..12).map(|k| (std::f32::consts::TAU * 110.0 * (k + 1) as f32 * t).sin() / (k + 1) as f32).sum::<f32>()
                    * 0.2
                    * (-t / 0.4).exp()
            })
            .collect();
        sample_info::analyze_mono(&mono, sr, Path::new("x/s.wav")).facts.unwrap()
    };
    let (a, b) = (at(44_100), at(192_000));
    assert_eq!(a.role, b.role);
    assert!((a.pitch.unwrap() - b.pitch.unwrap()).abs() < 0.2, "{:?} vs {:?}", a.pitch, b.pitch);
    assert!((a.bright - b.bright).abs() < 0.05);
    assert!((a.loud - b.loud).abs() < 1.0);
    // the cache's JSON round trip keeps every fact
    let info = sample_info::analyze_mono(&kick(50.0, 160.0, 0.1, 0.5), SR, Path::new("k.wav"));
    let back: SampleInfo = serde_json::from_str(&serde_json::to_string(&info).unwrap()).unwrap();
    assert_eq!(back, info);
    // an old cache entry (no facts) still reads
    let old: SampleInfo = serde_json::from_str(r#"{"dur":1.0,"kind":"oneShot","feat":[]}"#).unwrap();
    assert!(old.facts.is_none());
}

#[test]
fn loops_carry_rhythm_and_melody() {
    // four bars of a four-on-the-floor kick with off-beat hats at 125 BPM
    let bpm = 125.0;
    let beat = (SR as f64 * 60.0 / bpm) as usize;
    let mut mono = vec![0f32; beat * 16];
    let k = kick(50.0, 160.0, 0.08, 0.3);
    let h = hat(0.02, 0.08, 7000.0);
    for b in 0..16 {
        for (i, v) in k.iter().enumerate() {
            if b * beat + i < mono.len() {
                mono[b * beat + i] += v;
            }
        }
        let off = b * beat + beat / 2;
        for (i, v) in h.iter().enumerate() {
            if off + i < mono.len() {
                mono[off + i] += v * 0.7;
            }
        }
    }
    let info = sample_info::analyze_mono(&mono, SR, Path::new("Loops/Groove 125.wav"));
    assert_eq!(info.kind, SampleKind::Loop);
    let f = info.facts.unwrap();
    assert_eq!(f.role, Role::Drums);
    assert_eq!(f.rhythm.len(), STEPS);
    for s in [0, 4, 8, 12] {
        assert!(f.rhythm[s] >= 6, "beats are strong: {:?}", f.rhythm);
    }
    for s in [1, 3, 5, 7] {
        assert!(f.rhythm[s] <= 3, "odd sixteenths empty: {:?}", f.rhythm);
    }

    // a melody loop: eight notes of a minor line, 0.25 s each
    let line = [57.0, 60.0, 64.0, 62.0, 60.0, 57.0, 55.0, 57.0];
    let mono = melody(&line, 0.25, 4);
    let c = facts::contour_of(&mono, SR);
    assert!(c.len() >= 6, "{c:?}");
    assert_eq!(&c[..4], &[3, 4, -2, -2], "{c:?}");
}

fn melody(line: &[f32], note: f32, reps: usize) -> Vec<f32> {
    let mut out = vec![];
    for _ in 0..reps {
        for m in line {
            out.extend(tone(&[*m], 6, 1.5, 0.01, note - 0.04, 0.03));
        }
    }
    out
}

// ------------------------------------------------------------------ a fake library

fn facts(role: Role, bright: f32, attack: f32, pitch: Option<f32>, bands: [f32; 10]) -> Facts {
    let mut timbre = vec![0.0; TIMBRE];
    for (k, t) in timbre.iter_mut().enumerate().take(12) {
        *t = bright * (k as f32 - 6.0) / 6.0;
    }
    timbre[12] = attack.log10();
    timbre[13] = -0.7;
    timbre[14] = if pitch.is_some() { 0.8 } else { 0.1 };
    timbre[15] = if pitch.is_some() { 0.05 } else { 0.5 };
    Facts {
        role,
        role_from: Origin::Name,
        pitch,
        tonal: if pitch.is_some() { 0.8 } else { 0.1 },
        poly: false,
        bright,
        attack,
        decay: 0.2,
        noise: 0.3,
        loud: -14.0,
        peak: -1.0,
        low: 0.2,
        timbre,
        rhythm: vec![],
        contour: vec![],
        bands: bands.to_vec(),
    }
}

fn one_shot(path: &str, f: Facts) -> Sound {
    Sound {
        path: path.into(),
        info: SampleInfo { dur: 0.4, kind: SampleKind::OneShot, tempo: None, key: None, feat: vec![], facts: Some(f) },
    }
}

fn a_loop(path: &str, bpm: f64, key: Option<(u8, bool)>, f: Facts) -> Sound {
    Sound {
        path: path.into(),
        info: SampleInfo {
            dur: 16.0 * 60.0 / bpm,
            kind: SampleKind::Loop,
            tempo: Some(SampleTempo { bpm, beats: 16.0, from: Origin::Name }),
            key: key.map(|(root, minor)| SampleKey { root, minor, from: Origin::Name }),
            feat: vec![],
            facts: Some(f),
        },
    }
}

const FLAT: [f32; 10] = [-20.0; 10];
const LOWS: [f32; 10] = [0.0, 0.0, -6.0, -20.0, -30.0, -40.0, -45.0, -50.0, -55.0, -60.0];
const HIGHS: [f32; 10] = [-60.0, -55.0, -50.0, -40.0, -30.0, -18.0, -10.0, -6.0, -3.0, -6.0];
const MIDS: [f32; 10] = [-50.0, -40.0, -20.0, -8.0, -4.0, -6.0, -15.0, -30.0, -40.0, -50.0];

fn library() -> Library {
    let mut v = vec![];
    for i in 0..6 {
        let b = 0.2 + i as f32 * 0.1;
        v.push(one_shot(&format!("lib/Kicks/Kick {i}.wav"), facts(Role::Kick, b, 0.002 + i as f32 * 0.002, Some(36.0 + i as f32), LOWS)));
        v.push(one_shot(&format!("lib/Claps/Clap {i}.wav"), facts(Role::Clap, b + 0.2, 0.004, None, MIDS)));
        v.push(one_shot(&format!("lib/Snares/Snare {i}.wav"), facts(Role::Snare, b + 0.2, 0.003, None, MIDS)));
        v.push(one_shot(&format!("lib/Hats/Hat {i}.wav"), facts(Role::Hat, b + 0.4, 0.001, None, HIGHS)));
        v.push(one_shot(&format!("lib/Hats/Open Hat {i}.wav"), facts(Role::OpenHat, b + 0.35, 0.001, None, HIGHS)));
        v.push(one_shot(&format!("lib/Perc/Perc {i}.wav"), facts(Role::Perc, b + 0.1, 0.002, None, MIDS)));
        v.push(one_shot(&format!("lib/Perc/Shaker {i}.wav"), facts(Role::Perc, b + 0.3, 0.01, None, HIGHS)));
        v.push(one_shot(&format!("lib/Cymbals/Ride {i}.wav"), facts(Role::Ride, b + 0.4, 0.002, None, HIGHS)));
        v.push(one_shot(&format!("lib/Cymbals/Crash {i}.wav"), facts(Role::Crash, b + 0.4, 0.002, None, HIGHS)));
    }
    v.push(one_shot("lib/Basses/Bass A.wav", facts(Role::Bass, 0.3, 0.005, Some(33.0), LOWS)));
    v.push(one_shot("lib/Basses/Bass F#.wav", facts(Role::Bass, 0.3, 0.005, Some(42.0), LOWS)));
    v.push(one_shot("lib/Dark Clap.wav", facts(Role::Clap, 0.1, 0.004, None, MIDS)));
    let keys = [(9, true), (0, false), (4, true), (6, false), (2, true), (7, false)];
    let roles = [Role::Bass, Role::Chord, Role::Vocal, Role::Lead, Role::Pad, Role::Chord];
    for (i, (k, r)) in keys.iter().zip(roles).enumerate() {
        let mut f = facts(r, 0.5, 0.01, Some(57.0), if r == Role::Bass { LOWS } else { MIDS });
        f.contour = vec![3, 4, -2, -2, -3, -3, -2, 2];
        f.contour.rotate_left(i);
        v.push(a_loop(&format!("lib/Loops/{} {i} 124.wav", r.word()), 124.0, Some(*k), f));
    }
    for (i, bpm) in [124.0, 126.0, 62.0, 140.0].iter().enumerate() {
        let mut f = facts(Role::Drums, 0.6, 0.002, None, FLAT);
        f.rhythm = (0..16)
            .map(|s| {
                if s % 4 == 0 {
                    9
                } else if s % 4 == 2 && i % 2 == 0 {
                    6
                } else {
                    0
                }
            })
            .collect();
        v.push(a_loop(&format!("lib/Loops/Top Loop {i}.wav"), *bpm, None, f));
    }
    Library::new(v)
}

fn song(key: Option<(u8, bool)>, bpm: Option<f64>) -> Song {
    let mut s = Song::default();
    s.set_key(key);
    s.set_bpm(bpm);
    s
}

// ------------------------------------------------------------------ 2. Library and Match

#[test]
fn key_codes_map_both_ways_and_friends_are_neighbours() {
    for root in 0..12u8 {
        for minor in [false, true] {
            let (n, m) = keys::code((root, minor));
            assert!((1..=12).contains(&n));
            assert_eq!(m, minor);
            assert_eq!(keys::from_code(n, m), Some((root, minor)));
            assert_eq!(keys::parse_code(&keys::code_text((root, minor))), Some((root, minor)));
        }
    }
    assert_eq!(keys::code_text((9, true)), "8A");
    assert_eq!(keys::code_text((0, false)), "8B");
    assert_eq!(keys::label((9, true)), "8A · A minor");
    let f = keys::friendly((9, true));
    assert_eq!(f.len(), 4);
    assert!(f.contains(&(0, false)) && f.contains(&(4, true)) && f.contains(&(2, true)));
    assert_eq!(keys::fit((4, true), (9, true)), keys::Fit::Friendly);
    assert_eq!(keys::fit((11, true), (9, true)), keys::Fit::Lift);
    assert_eq!(keys::fit((3, true), (9, true)), keys::Fit::Clash);
    // the smallest shift, at most 6
    for a in 0..12u8 {
        for b in 0..12u8 {
            let s = keys::shift_to((a, true), (b, true));
            assert!((-6..=5).contains(&s));
            assert_eq!((i32::from(a) + s).rem_euclid(12), i32::from(b));
        }
    }
    assert_eq!(keys::shift_to((9, true), (0, false)), 0, "A minor is C major's relative");
    assert_eq!(keys::shift_to((7, true), (9, true)), 2);
    // half and double time
    assert!(keys::tempo_fits(62.0, 124.0, 0.01));
    assert!(keys::tempo_fits(250.0, 125.0, 0.01));
    assert!(!keys::tempo_fits(140.0, 124.0, 0.06));
    assert!((keys::tempo_ratio(126.0, 124.0) - 124.0 / 126.0).abs() < 1e-9);
}

#[test]
fn library_search_filters_and_words() {
    let lib = library();
    let s = song(Some((9, true)), Some(124.0));
    let names = |hits: &[search::Hit]| hits.iter().map(|h| lib.sounds[h.index].stem().to_string()).collect::<Vec<_>>();
    let all = |q: Query| lib.search(&Query { limit: 1000, ..q }, &s);
    // words: "dark clap" finds the dark clap first, and only claps
    let r = all(Query { text: "dark clap".into(), ..Default::default() });
    assert_eq!(names(&r)[0], "Dark Clap");
    assert!(r.iter().all(|h| lib.sounds[h.index].role() == Role::Clap));
    // a tempo word, a key word and a code
    let r = all(Query { text: "124 loop".into(), ..Default::default() });
    assert!(!r.is_empty() && r.iter().all(|h| lib.sounds[h.index].info.tempo.is_some_and(|t| (t.bpm - 124.0).abs() < 3.0)));
    let r = all(Query { text: "8A".into(), ..Default::default() });
    assert_eq!(r.len(), 1);
    assert_eq!(lib.sounds[r[0].index].key(), Some((9, true)));
    let r = all(Query { text: "Am".into(), ..Default::default() });
    assert_eq!(r.len(), 1);
    // role, brightness, length and tempo filters
    let r = all(Query { roles: vec![Role::Hat, Role::OpenHat], ..Default::default() });
    assert_eq!(r.len(), 12);
    let r = all(Query { roles: vec![Role::Kick], bright: Some((0.0, 0.35)), ..Default::default() });
    assert_eq!(r.len(), 2);
    let r = all(Query { length: Some((1.0, 100.0)), ..Default::default() });
    assert!(r.iter().all(|h| lib.sounds[h.index].info.kind == SampleKind::Loop));
    let r = all(Query { bpm: Some((120.0, 128.0)), ..Default::default() });
    assert!(r.iter().all(|h| lib.sounds[h.index].info.tempo.is_some_and(|t| (120.0..=128.0).contains(&t.bpm))));
    // tempo match keeps half time (62 plays as 124) and drops 140
    let r = all(Query { kind: Some(SampleKind::Loop), tempo_match: true, ..Default::default() });
    let n = names(&r);
    assert!(n.contains(&"Top Loop 2".to_string()) && !n.contains(&"Top Loop 3".to_string()), "{n:?}");
    // FITS KEY: same keeps A minor and C major, friendly adds E minor and D minor
    let r = all(Query { kind: Some(SampleKind::Loop), key_mode: keys::KeyMode::Same, ..Default::default() });
    let keyed: Vec<_> = r.iter().filter_map(|h| lib.sounds[h.index].key()).collect();
    assert_eq!(keyed.len(), 2);
    let r = all(Query { kind: Some(SampleKind::Loop), key_mode: keys::KeyMode::Friendly, ..Default::default() });
    assert_eq!(r.iter().filter(|h| lib.sounds[h.index].key().is_some()).count(), 4);
    // TONE: brighter first
    let r = all(Query { roles: vec![Role::Kick], tone: 1.0, ..Default::default() });
    let b: Vec<f32> = r.iter().map(|h| lib.sounds[h.index].facts().unwrap().bright).collect();
    assert!(b.windows(2).all(|w| w[0] >= w[1]), "{b:?}");
}

#[test]
fn match_ranks_by_fit_and_says_why() {
    let lib = library();
    let s = song(Some((9, true)), Some(124.0));
    let r = search::rank(&lib, &Query { kind: Some(SampleKind::Loop), ..Default::default() }, &s, None);
    let keyed: Vec<_> = r.iter().filter_map(|h| lib.sounds[h.index].key().map(|k| (k, h.shift))).collect();
    // same notes first, then friendly, then the clashing F# major (shifted to fit)
    assert!(matches!(keyed[0].0, (9, true) | (0, false)), "{keyed:?}");
    assert_eq!(keyed.last().unwrap().0, (6, false));
    assert_eq!(keyed.last().unwrap().1, -6, "F# major down a tritone is C major, A minor's relative");
    assert!(r.iter().all(|h| !h.why.is_empty() || lib.sounds[h.index].key().is_none()));
    // with a bass track selected: no basses, and the mids that fill its gap come before highs
    let t = Track { key: Some((9, true)), role: Some(Role::Bass), bands: LOWS.to_vec() };
    let r = search::rank(&lib, &Query { kind: Some(SampleKind::OneShot), ..Default::default() }, &s, Some(&t));
    assert!(r.iter().all(|h| lib.sounds[h.index].role() != Role::Bass));
    assert!(r[0].why.iter().any(|w| w.contains("fills")), "{:?}", r[0].why);
    // a pitched one-shot is tuned to the tonic: the bass in F# goes up 3 to A
    let bi = lib.find("lib/Basses/Bass F#.wav").unwrap();
    assert_eq!(search::fit_hit(bi, &lib.sounds[bi], &s).shift, 3);
}

#[test]
fn search_is_quick_on_a_big_library() {
    let mut v = vec![];
    for i in 0..50_000 {
        let r = Role::ALL[i % 14];
        v.push(one_shot(&format!("lib/{}/{} {i}.wav", r.word(), r.word()), facts(r, (i % 97) as f32 / 97.0, 0.003, None, MIDS)));
    }
    let lib = Library::new(v);
    let t = std::time::Instant::now();
    let r = lib.search(&Query { text: "clap".into(), tone: -1.0, ..Default::default() }, &song(Some((0, false)), Some(124.0)));
    assert!(!r.is_empty());
    // generous for a debug build on a shared machine; the release build is ~10× quicker
    assert!(t.elapsed().as_millis() < 2000, "{:?}", t.elapsed());
}

// ------------------------------------------------------------------ 3. Map

#[test]
fn map_is_deterministic_zoned_and_drums_are_pulses() {
    let lib = library();
    let a = map::build(&lib, None);
    let b = map::build(&library(), None);
    assert_eq!(a, b, "same library, same map");
    assert_eq!(a.points.len(), lib.len());
    for p in &a.points {
        let z = a.zones.iter().find(|z| z.role == p.role).unwrap();
        assert!((p.x - z.x).abs() <= z.r + 1e-4 && (p.y - z.y).abs() <= z.r + 1e-4, "{p:?} outside {z:?}");
        assert!((0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y));
    }
    let d = map::drum_view(&a);
    assert!(!d.points.is_empty() && d.points.iter().all(|p| p.role.is_drum()));
    assert!(d.zones.iter().all(|z| z.role.is_drum()));
}

#[test]
fn big_zones_lay_out_through_landmarks() {
    let mut v = vec![];
    for i in 0..1200 {
        v.push(one_shot(
            &format!("h/Hat {i:04}.wav"),
            facts(Role::Hat, (i % 50) as f32 / 50.0, 0.001 + (i % 7) as f32 * 0.002, None, HIGHS),
        ));
    }
    let lib = Library::new(v);
    let t = std::time::Instant::now();
    let m = map::build(&lib, None);
    assert_eq!(m.points.len(), 1200);
    assert!(t.elapsed().as_secs_f32() < 20.0);
    // similar sounds land close: the two darkest hats sit nearer each other than the darkest
    // and the brightest
    let pos = |i: usize| m.points.iter().find(|p| p.index == i).map(|p| (p.x, p.y)).unwrap();
    let d = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    let (dark, dark2, bright) =
        (lib.find("h/Hat 0000.wav").unwrap(), lib.find("h/Hat 0050.wav").unwrap(), lib.find("h/Hat 0049.wav").unwrap());
    assert!(d(pos(dark), pos(dark2)) < d(pos(dark), pos(bright)));
}

#[test]
fn pitched_and_quieter_copies_are_nearest() {
    let resample = |x: &[f32], semis: f32| -> Vec<f32> {
        let r = 2f32.powf(semis / 12.0);
        let n = (x.len() as f32 / r) as usize;
        (0..n).map(|i| x[((i as f32 * r) as usize).min(x.len() - 1)]).collect()
    };
    let base = kick(50.0, 170.0, 0.1, 0.5);
    let mut v = vec![];
    let mut add = |name: &str, x: &[f32]| {
        let info = sample_info::analyze_mono(x, SR, Path::new(name));
        v.push(Sound { path: name.into(), info });
    };
    add("k/a Kick.wav", &base);
    add("k/b Kick up.wav", &resample(&base, 1.0));
    add("k/c Kick quiet.wav", &base.iter().map(|s| s * 0.7).collect::<Vec<_>>());
    add("k/d Kick long.wav", &kick(40.0, 120.0, 0.35, 1.2));
    add("k/e Kick click.wav", &kick(70.0, 300.0, 0.04, 0.3));
    add("k/f Kick hat.wav", &hat(0.05, 0.3, 3000.0));
    let lib = Library::new(v);
    let i = lib.find("k/a Kick.wav").unwrap();
    let n = map::near(&lib, i, 2, &Aspect::default(), map::Among::SameRole);
    let names: Vec<&str> = n.iter().map(|(j, _)| lib.sounds[*j].stem()).collect();
    assert!(names.contains(&"b Kick up") && names.contains(&"c Kick quiet"), "{names:?}");
    // the same order every time
    assert_eq!(n, map::near(&lib, i, 2, &Aspect::default(), map::Among::SameRole));
    // Chop's Find similar for a sound outside the library
    let f = sample_info::analyze_mono(&resample(&base, -1.0), SR, Path::new("slice.wav")).facts.unwrap();
    let n = map::near_facts(&lib, &f, SampleKind::OneShot, 1, &Aspect::default());
    assert!(
        lib.sounds[n[0].0].stem().starts_with('a')
            || lib.sounds[n[0].0].stem().starts_with('b')
            || lib.sounds[n[0].0].stem().starts_with('c')
    );
}

// ------------------------------------------------------------------ 4. Kit, Stack, Layer

#[test]
fn kits_fill_every_slot_lock_and_repeat() {
    let lib = library();
    let k = kit::roll(&lib, Some("Rolling tech house"), 8, 1, &[]);
    assert_eq!(k.slots.len(), 8);
    assert!(k.slots.iter().all(|s| s.pick.is_some()), "{k:?}");
    for s in &k.slots {
        assert_eq!(lib.sounds[s.pick.unwrap()].role(), s.role);
    }
    let picks: Vec<_> = k.slots.iter().map(|s| s.pick).collect();
    let mut uniq = picks.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), picks.len(), "no sound twice");
    assert_eq!(k, kit::roll(&lib, Some("Rolling tech house"), 8, 1, &[]), "same seed, same kit");
    // the lock holds through 1,000 rolls
    let kick = k.slots[0].pick.unwrap();
    for seed in 0..1000 {
        let r = kit::roll(&lib, Some("Rolling tech house"), 8, seed, &[(k.slots[0].lane, kick)]);
        assert_eq!(r.slots[0].pick, Some(kick));
        assert!(r.slots[0].locked);
    }
    // the Shaker lane prefers sounds named shaker
    let k = kit::roll(&lib, None, 12, 3, &[]);
    let sh = k.slots.iter().find(|s| s.name == "Shaker").unwrap();
    assert!(lib.sounds[sh.pick.unwrap()].stem().starts_with("Shaker"));
    // a dark style picks darker hats than a bright one
    let hat_bright = |style: &str| {
        (0..20)
            .map(|seed| {
                let k = kit::roll(&lib, Some(style), 8, seed, &[]);
                lib.sounds[k.slots.iter().find(|s| s.role == Role::Hat).unwrap().pick.unwrap()].facts().unwrap().bright
            })
            .sum::<f32>()
    };
    assert!(hat_bright("Lo-fi house") < hat_bright("Jackin house"));
    assert_eq!(kit::styles().len(), 75);
}

#[test]
fn swap_steps_through_the_nearest() {
    let lib = library();
    let i = lib.find("lib/Kicks/Kick 2.wav").unwrap();
    let a = kit::swap(&lib, i, 1).unwrap();
    assert_ne!(a, i);
    assert_eq!(lib.sounds[a].role(), Role::Kick);
    assert_eq!(kit::swap(&lib, i, 0), Some(i));
    // forward then back returns to the nearest
    let steps: Vec<usize> = (1..=5).map(|s| kit::swap(&lib, i, s).unwrap()).collect();
    assert_eq!(kit::swap(&lib, i, 6), Some(steps[0]), "wraps after the five other kicks");
    assert_eq!(kit::swap(&lib, i, -1), Some(*steps.last().unwrap()));
}

#[test]
fn stacks_fit_key_and_tempo_and_keep_locks() {
    let lib = library();
    let s = song(Some((9, true)), Some(124.0));
    for seed in 0..50 {
        let st = pair::stack(&lib, "Deep house", 5, seed, &[], &s);
        assert_eq!(st.layers.len(), 5);
        for i in st.layers.iter().flatten() {
            let snd = &lib.sounds[*i];
            assert!(keys::tempo_fits(snd.info.tempo.unwrap().bpm, 124.0, 0.06));
            if let Some(k) = snd.key() {
                assert!(matches!(keys::fit(k, (9, true)), keys::Fit::Same | keys::Fit::Friendly), "{k:?}");
            }
        }
    }
    let first = pair::stack(&lib, "Deep house", 4, 1, &[], &s);
    let lock = first.layers[0].unwrap();
    for seed in 0..50 {
        assert_eq!(pair::stack(&lib, "Deep house", 4, seed, &[(0, lock)], &s).layers[0], Some(lock));
    }
}

#[test]
fn layer_partner_fills_what_the_sound_lacks() {
    let lib = library();
    let i = lib.find("lib/Claps/Clap 0.wav").unwrap();
    let p = pair::layer(&lib, i, 3);
    assert!(!p.is_empty());
    let mine = lib.sounds[i].facts().unwrap().bands.clone();
    for c in &p {
        let theirs = lib.sounds[c.index].facts().unwrap().bands.clone();
        assert!(pair::spread(&pair::combined(&mine, &theirs, 3.0)) < pair::spread(&mine), "the pair is flatter");
        assert!(pair::layer_roles(Role::Clap).contains(&lib.sounds[c.index].role()));
    }
    // Fill my mix: a section with only lows asks for highs
    let mut s = song(None, None);
    s.set_bands(&LOWS);
    let f = pair::fill(&lib, &s, &[], 3);
    assert_eq!(f.len(), 3);
    assert!(f.iter().all(|(i, _)| lib.sounds[*i].facts().unwrap().bands != LOWS.to_vec()), "never more lows");
}

#[test]
fn pair_check_aligns_and_flips() {
    let a = kick(50.0, 160.0, 0.1, 0.4);
    // the same low end 3 ms late and upside down
    let late = (SR as usize * 3) / 1000;
    let mut b = vec![0f32; late];
    b.extend(a.iter().map(|v| -0.5 * v));
    let c = pair::check(&a, &b, SR);
    assert!(c.flip, "{c:?}");
    assert!((c.offset + late as i32).abs() <= (SR as i32 / 2000), "{c:?}");
    assert!(c.low_corr > 0.9);
    // the partner sits 6 dB under: it was 6 dB down already, so its gain is about 1
    assert!((c.gain - 1.0).abs() < 0.15, "{c:?}");
}

// ------------------------------------------------------------------ 5. Hum and Make

#[test]
fn beatbox_maps_to_roles_and_pulse_notes() {
    let bpm = 120.0;
    let six = (SR as f64 * 60.0 / bpm / 4.0) as usize;
    // kick on 0 and 8, snare on 4 and 12, hats on the odd eighths
    let pattern = [
        (0, Role::Kick),
        (2, Role::Hat),
        (4, Role::Snare),
        (6, Role::Hat),
        (8, Role::Kick),
        (10, Role::Hat),
        (12, Role::Snare),
        (14, Role::Hat),
    ];
    let mut mono = vec![0f32; six * 16 + SR as usize / 2];
    for (step, r) in pattern {
        let hit = match r {
            Role::Kick => kick(60.0, 140.0, 0.05, 0.45),
            Role::Hat => hat(0.02, 0.08, 6000.0),
            _ => clap(),
        };
        for (i, v) in hit.iter().enumerate() {
            let at = step * six + SR as usize / 10 + i;
            if at < mono.len() {
                mono[at] += v;
            }
        }
    }
    let h = hum::listen(&mono, SR, Some(bpm));
    assert_eq!(h.taps.len(), pattern.len(), "{:?}", h.taps);
    let right = h.taps.iter().zip(pattern).filter(|(t, (step, r))| t.role == *r && t.step == *step).count();
    assert!(right * 10 >= pattern.len() * 9, "{right} of {} right: {:?}", pattern.len(), h.taps);
    let notes = hum::pulse_notes(&h);
    assert!(notes.contains(&(0, 36)) && notes.contains(&(4, 38)) && notes.contains(&(2, 42)));
    let lib = library();
    let kit = hum::beatbox_kit(&lib, &h);
    assert!(kit.iter().all(|(r, i)| i.is_some_and(|i| lib.sounds[i].role() == *r)));
    // the tapped rhythm finds the four-on-the-floor tops first
    let r = hum::match_rhythm(&lib, &[9, 0, 0, 0, 9, 0, 0, 0, 9, 0, 0, 0, 9, 0, 0, 0], &[], 2);
    assert!(r[0].1 > 0.7);
}

#[test]
fn a_hummed_line_finds_its_loop() {
    let lib = library();
    // hummed in another key, a little out of tune
    let line = [62.3, 65.2, 69.4, 67.1, 65.0, 62.2, 60.3, 62.0];
    let h = hum::listen(&melody(&line, 0.3, 1), SR, None);
    assert!(h.notes.len() >= 6, "{:?}", h.notes);
    let r = hum::match_contour(&lib, &h.contour, 3);
    let top: Vec<&str> = r.iter().map(|(i, _)| lib.sounds[*i].stem()).collect();
    assert!(top.contains(&"bass 0 124"), "{top:?} for {:?}", h.contour);
    // the same steps in minor and major are a match too (scale steps)
    assert!(hum::contour_distance(&[3, 4, -2, -2], &[4, 3, -2, -1]) < 0.01);
}

#[test]
fn make_renders_with_the_suite_and_lands_in_the_library() {
    let s = song(Some((9, true)), Some(124.0));
    let k = make::render(Role::Kick, Some("Rolling tech house"), &s, 1, SR).unwrap();
    assert!(k.pcm.len() > 2000 && k.pcm.iter().all(|v| v.is_finite()));
    let peak = k.pcm.iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!((peak - 10f32.powf(-1.0 / 20.0)).abs() < 1e-3);
    // analysed by sound alone (no telling name), Pulse's kick is a kick
    let mono: Vec<f32> = k.pcm.chunks(2).map(|c| (c[0] + c[1]) * 0.5).collect();
    let f = sample_info::analyze_mono(&mono, SR, Path::new("x/made.wav")).facts.unwrap();
    assert_eq!(f.role, Role::Kick, "{f:?}");
    let b = make::render(Role::Bass, None, &s, 0, SR).unwrap();
    let mono: Vec<f32> = b.pcm.chunks(2).map(|c| (c[0] + c[1]) * 0.5).collect();
    let f = sample_info::analyze_mono(&mono, SR, Path::new("x/made2.wav")).facts.unwrap();
    assert!(f.pitch.is_some_and(|p| (p.round() as i32).rem_euclid(12) == 9), "a bass on the tonic A: {:?}", f.pitch);
    let dir = tempfile::tempdir().unwrap();
    let p1 = make::write(dir.path(), &k).unwrap();
    let p2 = make::write(dir.path(), &k).unwrap();
    assert_ne!(p1, p2, "never replaces a file");
    let a = crate::sources::Audio::load(&p1).unwrap();
    assert_eq!(a.frames, k.pcm.len() / 2);
    let r = make::request("dark organ", Some(Role::Chord), &s);
    assert_eq!(r.prompt, "dark organ chords");
    assert_eq!(r.bpm, 124.0);
    assert_eq!(r.key.as_deref(), Some("A minor"));
}

// ------------------------------------------------------------------ audition

#[test]
fn audition_plans_tempo_key_and_level() {
    let lib = library();
    let s = song(Some((9, true)), Some(124.0));
    let i = lib.find("lib/Loops/Top Loop 2.wav").unwrap(); // 62 BPM: plays as 124
    let p = audition::plan(&lib.sounds[i], &s, true, true);
    assert!((p.stretch - 1.0).abs() < 1e-9);
    assert!((p.beats.unwrap() - 32.0).abs() < 1e-6, "16 beats at 62 are 32 at 124");
    let i = lib.find("lib/Loops/Top Loop 1.wav").unwrap(); // 126 BPM
    let p = audition::plan(&lib.sounds[i], &s, true, true);
    assert!((p.stretch - 126.0 / 124.0).abs() < 1e-9);
    assert!((p.gain - 10f32.powf(-4.0 / 20.0)).abs() < 1e-4, "−14 LUFS sits at −18");
    let i = lib.find("lib/Loops/lead 3 124.wav").unwrap(); // F# major
    let p = audition::plan(&lib.sounds[i], &s, true, true);
    assert_eq!(p.semis, -6.0);
    assert_eq!(audition::plan(&lib.sounds[i], &s, false, true).semis, 0.0);
    // the audio: stretched to the plan's length
    let pcm: Vec<f32> = (0..SR as usize * 2).flat_map(|i| [(i as f32 * 0.01).sin() * 0.3; 2]).collect();
    let a = crate::sources::Audio::from_stereo(pcm, SR, 2);
    let out = audition::render(&a, &audition::Plan { stretch: 1.25, semis: 2.0, gain: 1.0, beats: Some(4.0) }).unwrap();
    assert_eq!(out.frames, wave_stretch::out_frames(a.frames, 1.25));
    // phase locked to the song grid
    assert_eq!(audition::anchor(true), Some(0.0));
    assert_eq!(audition::anchor(false), None);
    assert!((audition::phase_at(17.0, 16.0) - 1.0 / 16.0).abs() < 1e-12);
}

// ------------------------------------------------------------------ the index

#[test]
fn index_rescans_incrementally_and_relinks_moved_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    std::fs::create_dir_all(root.join("Kicks")).unwrap();
    std::fs::create_dir_all(root.join(".hidden")).unwrap();
    let write = |p: &Path, x: &[f32]| {
        let pcm: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
        crate::sources::write_wav(p, &pcm, SR).unwrap();
    };
    write(&root.join("Kicks/Kick 1.wav"), &kick(50.0, 160.0, 0.1, 0.3));
    write(&root.join("Kicks/Kick 2.wav"), &kick(55.0, 170.0, 0.1, 0.3));
    write(&root.join("Hat.wav"), &hat(0.02, 0.1, 7000.0));
    write(&root.join(".hidden/x.wav"), &hat(0.02, 0.1, 7000.0));
    std::fs::write(root.join("notes.txt"), "not audio").unwrap();
    // the app lists the library (kits and folders); the test walks its folder the same way
    fn walk(d: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "wav") {
                out.push(p.display().to_string());
            }
        }
    }
    let listing = || {
        let mut v = vec![];
        walk(&root, &mut v);
        index::stamps(&v)
    };
    let hash = |p: &str| index::content_hash(Path::new(p)).ok();

    let mut ix = index::Index::new();
    let r = ix.rescan(&listing(), &hash);
    assert_eq!(r.analyse.len(), 3, "{r:?}");
    for p in &r.analyse {
        ix.set_hash(p, hash(p).unwrap());
    }
    // nothing changed: nothing to analyse
    let r = ix.rescan(&listing(), &hash);
    assert_eq!((r.analyse.len(), r.kept, r.gone.len(), r.moved.len()), (0, 3, 0, 0));
    // a changed file is analysed again, a removed one is gone
    std::thread::sleep(std::time::Duration::from_millis(20));
    write(&root.join("Hat.wav"), &hat(0.03, 0.12, 7000.0));
    std::fs::remove_file(root.join("Kicks/Kick 2.wav")).unwrap();
    let r = ix.rescan(&listing(), &hash);
    assert_eq!(r.analyse.len(), 1);
    assert!(r.analyse[0].ends_with("Hat.wav"));
    assert_eq!(r.gone.len(), 1);
    // a moved file keeps its analysis
    std::fs::create_dir_all(root.join("Moved")).unwrap();
    std::fs::rename(root.join("Kicks/Kick 1.wav"), root.join("Moved/Kick One.wav")).unwrap();
    let r = ix.rescan(&listing(), &hash);
    assert_eq!(r.moved.len(), 1, "{r:?}");
    assert!(r.moved[0].0.ends_with("Kick 1.wav") && r.moved[0].1.ends_with("Kick One.wav"));
    assert!(r.analyse.is_empty() && r.gone.is_empty());
    // saved atomically and read back; an old or damaged file is rebuilt, never trusted
    let f = dir.path().join("dig-index.json");
    ix.save(&f).unwrap();
    assert_eq!(index::Index::load(&f), ix);
    assert!(!f.with_extension("tmp").exists());
    let mut old = ix.clone();
    old.version = 1;
    old.save(&f).unwrap();
    assert!(index::Index::load(&f).files.is_empty());
    std::fs::write(&f, "{ damaged").unwrap();
    assert!(index::Index::load(&f).files.is_empty());
}

#[test]
fn analysis_runs_off_the_audio_thread_in_bounded_time() {
    // a one-shot's analysis (fingerprint and facts) stays well inside the worker's budget
    let x = kick(50.0, 160.0, 0.1, 0.5);
    let t = std::time::Instant::now();
    for _ in 0..5 {
        let _ = sample_info::analyze_mono(&x, SR, Path::new("k.wav"));
    }
    // 30 ms each in release; generous for an unoptimised test build on a shared machine
    assert!(t.elapsed().as_millis() < 5 * 800, "{:?}", t.elapsed());
}

// ------------------------------------------------------------------ the service the app calls

mod served {
    use super::*;
    use crate::dig::service::{Dig, Host};
    use parking_lot::Mutex;
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A host whose "background" analysis runs at once, on request.
    struct Fake {
        root: PathBuf,
        made: PathBuf,
        cache: Mutex<HashMap<String, SampleInfo>>,
        gen: AtomicU64,
        relinked: Mutex<Vec<(String, String)>>,
    }

    impl Host for Fake {
        fn library_paths(&self) -> Vec<String> {
            let mut v: Vec<String> = [&self.root, &self.made]
                .iter()
                .filter_map(|d| std::fs::read_dir(d).ok())
                .flat_map(|rd| rd.flatten().map(|e| e.path().display().to_string()))
                .filter(|p| p.ends_with(".wav"))
                .collect();
            v.sort();
            v
        }
        fn analyses(&self, paths: &[String]) -> Vec<(String, SampleInfo)> {
            let c = self.cache.lock();
            paths.iter().filter_map(|p| c.get(p).map(|i| (p.clone(), i.clone()))).collect()
        }
        fn generation(&self) -> u64 {
            self.gen.load(Ordering::SeqCst)
        }
        fn request(&self, paths: &[String]) -> usize {
            let mut n = 0;
            for p in paths {
                if self.cache.lock().contains_key(p) {
                    continue;
                }
                let a = crate::sources::Audio::load(Path::new(p)).unwrap();
                let info = sample_info::analyze(&a, Path::new(p));
                self.cache.lock().insert(p.clone(), info);
                self.gen.fetch_add(1, Ordering::SeqCst);
                n += 1;
            }
            n
        }
        fn relink(&self, from: &str, to: &str) {
            self.relinked.lock().push((from.into(), to.into()));
            let mut c = self.cache.lock();
            if let Some(i) = c.remove(from) {
                c.insert(to.into(), i);
            }
        }
        fn engine(&self) -> Option<&crate::engine::Engine> {
            None
        }
        fn made_dir(&self) -> PathBuf {
            self.made.clone()
        }
        fn index_file(&self) -> Option<PathBuf> {
            Some(self.root.parent().unwrap().join("dig-index.json"))
        }
    }

    fn write(p: &Path, x: &[f32]) {
        let pcm: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
        crate::sources::write_wav(p, &pcm, SR).unwrap();
    }

    fn run(d: &Dig, h: &Fake, v: Value) -> Value {
        d.run(h, &v).unwrap_or_else(|e| panic!("{v}: {e}"))
    }

    #[test]
    fn every_op_answers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        std::fs::create_dir_all(&root).unwrap();
        write(&root.join("s1.wav"), &kick(48.0, 180.0, 0.11, 0.6));
        write(&root.join("s2.wav"), &kick(55.0, 200.0, 0.09, 0.5));
        write(&root.join("s3.wav"), &hat(0.025, 0.15, 7000.0));
        write(&root.join("s4.wav"), &hat(0.03, 0.15, 8000.0));
        write(&root.join("s5.wav"), &tone(&[36.0], 20, 1.5, 0.004, 0.8, 0.1));
        write(&root.join("s6.wav"), &tone(&[60.0, 64.0, 67.0], 10, 2.0, 0.5, 2.5, 0.5));
        write(&root.join("s7.wav"), &clap());
        let h = Fake {
            root: root.clone(),
            made: dir.path().join("made"),
            cache: Mutex::default(),
            gen: AtomicU64::new(0),
            relinked: Mutex::default(),
        };
        let d = Dig::new();
        let song = json!({ "key": [9, true], "bpm": 124.0 });

        let r = run(&d, &h, json!({ "op": "scan" }));
        assert_eq!(r["files"], 7);
        assert_eq!(r["analyse"], 7);
        let r = run(&d, &h, json!({ "op": "scan" }));
        assert_eq!(
            (r["analyse"].as_u64(), r["kept"].as_u64(), r["queued"].as_u64()),
            (Some(0), Some(7), Some(0)),
            "a second scan does nothing"
        );

        let r = run(&d, &h, json!({ "op": "search", "query": { "roles": ["kick"] }, "song": song }));
        assert_eq!(r["hits"].as_array().unwrap().len(), 2, "{r}");
        assert_eq!(r["hits"][0]["role"], "kick");
        let r = run(&d, &h, json!({ "op": "search", "query": { "text": "bass" }, "song": song }));
        let hit = &r["hits"][0];
        assert!(hit["path"].as_str().unwrap().ends_with("s5.wav"), "{r}");
        assert_eq!(hit["shift"], -3, "the C bass tunes down to A");

        let r = run(&d, &h, json!({ "op": "match", "query": {}, "song": song, "track": { "role": "kick" } }));
        assert!(r["hits"].as_array().unwrap().iter().all(|x| x["role"] != "kick"));

        let r = run(&d, &h, json!({ "op": "map" }));
        assert_eq!(r["points"].as_array().unwrap().len(), 7);
        let r = run(&d, &h, json!({ "op": "map", "drums": true }));
        assert!(r["points"].as_array().unwrap().iter().all(|p| p["role"] != "bass" && p["role"] != "pad"));

        let k1 = root.join("s1.wav").display().to_string();
        let r = run(&d, &h, json!({ "op": "near", "path": k1, "n": 3 }));
        assert_eq!(r.as_array().unwrap().len(), 1, "one other kick: {r}");
        let r = run(&d, &h, json!({ "op": "swap", "path": k1, "step": 1 }));
        assert!(r["path"].as_str().unwrap().ends_with("s2.wav"));

        let r =
            run(&d, &h, json!({ "op": "kit", "style": "Rolling tech house", "size": 8, "seed": 4, "locks": [{ "lane": 0, "path": k1 }] }));
        assert_eq!(r["slots"].as_array().unwrap().len(), 8);
        assert_eq!(r["slots"][0]["sound"]["path"], k1.as_str());
        assert_eq!(r["slots"][0]["locked"], true);

        let r = run(&d, &h, json!({ "op": "layer", "path": root.join("s7.wav").display().to_string() }));
        assert!(r.is_array());
        let r = run(&d, &h, json!({ "op": "check", "a": k1, "b": root.join("s2.wav").display().to_string() }));
        assert!(r["gain"].as_f64().unwrap() > 0.0);
        let r = run(&d, &h, json!({ "op": "stack", "genre": "Deep house", "layers": 3, "song": song }));
        assert_eq!(r["layers"].as_array().unwrap().len(), 3);
        let r = run(&d, &h, json!({ "op": "fill", "song": { "bands": LOWS } }));
        assert!(r.is_array());

        // Make: a clap from Pulse lands in the library and is found
        let r = run(&d, &h, json!({ "op": "make", "role": "clap", "style": "UK garage", "song": song }));
        let made = r["path"].as_str().unwrap().to_string();
        assert!(Path::new(&made).is_file());
        let r = run(&d, &h, json!({ "op": "search", "query": { "text": "dig clap" }, "song": song }));
        assert!(r["hits"].as_array().unwrap().iter().any(|x| x["path"] == made.as_str()), "{r}");
        let r = run(&d, &h, json!({ "op": "makeRequest", "text": "garage organ", "role": "chord", "song": song }));
        assert_eq!(r["key"], "A minor");

        // Hum: a recorded beatbox
        let rec = dir.path().join("rec.wav");
        let mut x = kick(60.0, 140.0, 0.05, 0.45);
        x.extend(hat(0.02, 0.25, 6000.0));
        x.extend(kick(60.0, 140.0, 0.05, 0.45));
        write(&rec, &x);
        let r = run(&d, &h, json!({ "op": "hum", "path": rec.display().to_string(), "song": song }));
        assert!(r["heard"]["taps"].as_array().unwrap().len() >= 3, "{r}");

        let r = run(&d, &h, json!({ "op": "audition", "path": k1, "song": song }));
        assert!(r["beats"].is_null(), "a one-shot plays once");
        assert!(run(&d, &h, json!({ "op": "options" }))["kitStyles"].as_array().unwrap().len() == 75);
        assert!(d.run(&h, &json!({ "op": "nope" })).is_err());
        assert!(d.run(&h, &json!({})).is_err());

        // a moved file keeps its analysis through a rescan
        std::fs::rename(root.join("s3.wav"), root.join("moved hat.wav")).unwrap();
        let r = run(&d, &h, json!({ "op": "scan" }));
        assert_eq!(r["moved"], 1, "{r}");
        assert_eq!(r["queued"], 0, "nothing analysed again");
        assert_eq!(h.relinked.lock().len(), 1);
    }
}
