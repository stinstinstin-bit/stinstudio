//! Keystone's tests: table and styles, theory, every stage live, generators against the kick,
//! Print equals live, block-size and sample-rate independence, no stuck notes under fuzzing,
//! bounded events, presets, extremes and random settings, Read compat, Tools compat and the
//! genre MIDI library.

use super::library::{self, Part, GENRES};
use super::params::{idx, N, TABLE};
use super::plan::{hook_score, Plan, PlanInput, Role};
use super::presets::PRESETS;
use super::styles::{self, BASS, PALETTES, PLAY};
use super::theory::{self, Build, Chord, Key};
use super::*;
use crate::dsp::suite::kit;
use crate::dsp::suite::testkit::{extremes, random_values, Lcg, BLOCKS, RATES};

type Ev = (u64, InstMsg);

fn on(key: u8, id: i32) -> InstMsg {
    InstMsg::NoteOn { key, vel: 0.8, id, tuning: 0.0 }
}
fn off(key: u8, id: i32) -> InstMsg {
    InstMsg::NoteOff { key, id }
}

fn vals(over: &[(usize, f32)]) -> [f32; N] {
    let mut v = [0.0f32; N];
    kit::defaults_into(&TABLE, &mut v);
    for &(i, x) in over {
        v[i] = x;
    }
    v
}

/// Runs `ks` for `frames` samples in blocks of `bs`, feeding `input` (absolute sample times),
/// and returns every output event at its absolute sample.
fn run(ks: &mut Keystone, input: &[Ev], frames: u64, bs: usize, sr: f32, bpm: f64, playing: bool) -> Vec<Ev> {
    let spb = sr as f64 * 60.0 / bpm;
    let mut out = Box::<NoteBuf>::default();
    let mut res = Vec::new();
    let mut pos = 0u64;
    while pos < frames {
        let n = (bs as u64).min(frames - pos) as usize;
        let inp: Vec<InstEvent> = input
            .iter()
            .filter(|e| e.0 >= pos && e.0 < pos + n as u64)
            .map(|e| InstEvent { offset: (e.0 - pos) as u32, msg: e.1 })
            .collect();
        let ctx = ProcessCtx { sample_rate: sr, bpm, beat: pos as f64 / spb, playing };
        ks.process(&inp, n, &ctx, &mut out);
        assert!(out.n <= MAX_OUT);
        let evs = out.events();
        for w in evs.windows(2) {
            assert!(w[0].offset <= w[1].offset, "output sorted by offset");
        }
        for e in evs {
            assert!((e.offset as usize) < n);
            res.push((pos + e.offset as u64, e.msg));
        }
        pos += n as u64;
    }
    res
}

/// (on, off, key, vel) of every complete note; panics on an unmatched note-off or on a
/// note-on whose id is reused while it sounds.
fn notes(evs: &[Ev]) -> (Vec<(u64, u64, u8, f32)>, usize) {
    let mut open: Vec<(i32, u8, f32, u64)> = Vec::new();
    let mut done = Vec::new();
    for &(t, m) in evs {
        match m {
            InstMsg::NoteOn { key, vel, id, .. } => {
                assert!(!open.iter().any(|o| o.0 == id), "id reused while sounding");
                assert!(vel > 0.0 && vel <= 1.0 && key <= 127);
                open.push((id, key, vel, t));
            }
            InstMsg::NoteOff { key, id } => {
                let i = open.iter().position(|o| o.0 == id && o.1 == key).expect("note-off without its note-on");
                let (_, k, v, s) = open.remove(i);
                done.push((s, t, k, v));
            }
            _ => {}
        }
    }
    done.sort_by_key(|n| (n.0, n.2));
    (done, open.len())
}

fn spb(sr: f32, bpm: f64) -> f64 {
    sr as f64 * 60.0 / bpm
}

// ---------------------------------------------------------------------------------------------
// table, styles, theory
// ---------------------------------------------------------------------------------------------

#[test]
fn table_is_valid_and_face_comes_first() {
    kit::check_table(&TABLE).unwrap();
    assert_eq!(TABLE.len(), N);
    let face: Vec<&str> = TABLE[..8].iter().map(|d| d.id).collect();
    assert_eq!(face, ["key", "complexity", "density", "energy", "movement", "feel", "range", "variation"]);
}

#[test]
fn style_strings_are_well_formed() {
    let ok = |c: u8| b".-Rr13579O8LAPNXxnbBt".contains(&c);
    for b in &BASS {
        assert!(b.steps.len() == 16 || b.steps.len() == 32, "{}: {} steps", b.name, b.steps.len());
        assert_eq!(b.flags.len(), b.steps.len(), "{} flags", b.name);
        assert!(b.steps.bytes().all(ok), "{}", b.name);
        assert!(b.flags.bytes().all(|c| b".>~*".contains(&c)), "{}", b.name);
        assert!(b.steps.bytes().any(|c| c != b'.' && c != b'-'), "{}", b.name);
    }
    for p in &PLAY {
        for s in [p.a, p.b] {
            assert!(s.is_empty() || s.len() == 16 || s.len() == 32, "{}: {}", p.name, s.len());
            assert!(s.bytes().all(ok), "{}", p.name);
        }
    }
    for p in &PALETTES {
        assert!(!p.chords.is_empty());
        assert!(p.chords.iter().all(|c| c.deg < 7 && c.beats > 0), "{}", p.name);
    }
}

#[test]
fn scales_degrees_snap_and_transpose() {
    let k = Key::new(9, theory::MIN); // A minor
    assert_eq!(k.pitch_of_degree(0), 9);
    assert_eq!(k.pitch_of_degree(7), 21);
    assert_eq!(k.pitch_of_degree(-1), 7);
    assert!(k.contains(60) && !k.contains(61));
    assert_eq!(k.snap(61), 60); // tie goes down
    assert_eq!(k.transpose(57, 2), 60); // A3 + 2 steps = C4
    for s in 0..16 {
        for r in 0..12u8 {
            let k = Key::new(r, s);
            for p in 0..128 {
                let q = k.snap(p);
                assert!(k.contains(q) && (q - p).abs() <= 2, "{s} {r} {p}");
                let (d, exact) = k.degree_of(q);
                assert!(exact);
                assert_eq!(k.pitch_of_degree(d), q);
            }
        }
    }
    // remap: white keys from middle C walk the scale
    let k = Key::new(2, theory::DOR);
    let w: Vec<i32> = [60, 62, 64, 65, 67, 69, 71, 72].iter().map(|&p| theory::remap_white(&k, p).unwrap()).collect();
    assert_eq!(w, [62, 64, 65, 67, 69, 71, 72, 74]);
    assert_eq!(theory::remap_white(&k, 61), None);
}

#[test]
fn diatonic_chords_stay_in_key_for_every_key_and_mode() {
    for s in [theory::MAJ, theory::MIN, theory::DOR, theory::PHR, theory::LYD, theory::MIX, theory::LOC, theory::HMIN, theory::MMIN] {
        for r in 0..12u8 {
            let k = Key::new(r, s);
            for d in 0..7 {
                for n in 3..=7 {
                    for b in [Build::Thirds, Build::Sus2, Build::Sus4, Build::Power] {
                        let c = theory::diatonic(&k, d, b, n);
                        for &t in c.tones() {
                            assert!(k.contains(c.root as i32 + t as i32), "{s} {r} {d} {n} {b:?}");
                        }
                    }
                }
                // the triad on the tonic of major is major, of minor is minor
                let t = theory::diatonic(&k, 0, Build::Thirds, 3);
                if s == theory::MAJ {
                    assert_eq!(t.tones(), [0, 4, 7]);
                }
                if s == theory::MIN {
                    assert_eq!(t.tones(), [0, 3, 7]);
                }
            }
        }
    }
    // the V of harmonic minor is a dominant seventh
    let v7 = theory::diatonic(&Key::new(9, theory::HMIN), 4, Build::Thirds, 4);
    assert_eq!((v7.root, v7.tones()), (4, &[0u8, 4, 7, 10][..]));
}

#[test]
fn voicings_spell_the_chord_and_voice_leading_moves_less() {
    let k = Key::new(0, theory::MAJ);
    let prog = [0, 5, 3, 4];
    for kind in 0..theory::VOICINGS.len() {
        for &d in &prog {
            let c = theory::diatonic(&k, d, Build::Thirds, 4);
            let v = theory::voice(&c, &k, kind, 0, 60);
            assert!(v.n >= 3, "{kind}");
            if kind != 6 {
                for &p in v.notes() {
                    assert!(c.has_pc(((p as i32 - c.root as i32).rem_euclid(12)) as u8), "voicing {kind} has a foreign note");
                }
            }
            assert!((v.bottom() as i32 + v.top() as i32) / 2 - 60 <= 12);
        }
    }
    let total = |lead: usize| {
        let mut prev: Option<theory::Voiced> = None;
        let mut moved = 0;
        for _ in 0..3 {
            for &d in &prog {
                let c = theory::diatonic(&k, d, Build::Thirds, 4);
                let v = theory::voice_lead(&c, &k, 0, 60, prev.as_ref(), lead);
                if let Some(p) = prev {
                    for (a, b) in v.notes().iter().zip(p.notes()) {
                        moved += (*a as i32 - *b as i32).abs();
                    }
                }
                prev = Some(v);
            }
        }
        moved
    };
    assert!(total(2) < total(1), "smooth leading moves less than none");
}

#[test]
fn find_from_notes_ranks_the_true_scale_first() {
    let mut g = Lcg(5);
    let mut root_ok = 0;
    for i in 0..200 {
        let k = Key::new((g.next_u32() % 12) as u8, if i % 2 == 0 { theory::MAJ } else { theory::MIN });
        let mut mel = vec![k.pitch_of_degree(35)];
        for d in 0..7 {
            mel.push(k.pitch_of_degree(35 + d));
        }
        for j in 0..16 {
            mel.push(k.pitch_of_degree(35 + (g.next_u32() % 9) as i32 - 2));
            if j % 4 == 0 {
                mel.push(k.pitch_of_degree(35));
            }
        }
        mel.push(k.pitch_of_degree(35));
        let top = theory::find_scales(&mel)[0].0;
        let pcs = |k: &Key| (0..12).filter(|&p| k.contains(p)).fold(0u16, |m, p| m | 1 << p);
        assert_eq!(pcs(&top), pcs(&k), "same notes as the true key");
        if top == k {
            root_ok += 1;
        }
    }
    assert!(root_ok >= 190, "{root_ok}/200 found the true root");
}

#[test]
fn key_changes_and_why_lines() {
    let a = Key::new(9, theory::MIN);
    let c = Key::new(0, theory::MAJ);
    assert_eq!(theory::relative(&a), c);
    let (ch, why) = theory::key_change(&a, &Key::new(4, theory::MIN), 1);
    assert_eq!(ch[0].root, 11);
    assert!(!why.is_empty());
    let (ch, _) = theory::key_change(&a, &c, 0);
    for &t in ch[0].tones() {
        assert!(a.contains(ch[0].root as i32 + t as i32) && c.contains(ch[0].root as i32 + t as i32));
    }
    assert!(theory::why_line(5, 3, false).contains("house"));
    let packed = Chord::from_tones(7, &[0, 4, 7, 10]);
    assert_eq!(Chord::unpack(packed.pack()), Some(packed));
}

// ---------------------------------------------------------------------------------------------
// live stages
// ---------------------------------------------------------------------------------------------

#[test]
fn scale_snaps_blocks_remaps_and_harmonizes() {
    let base = [(idx::CHORDS_ON, 0.0), (idx::SCALE_ON, 1.0), (idx::KEY, 0.0), (idx::SCALE, 0.0), (idx::FOLLOW_KEY, 0.0)];
    let play = |extra: &[(usize, f32)], key: u8| {
        let mut ks = Keystone::new();
        let mut v = vals(&base);
        for &(i, x) in extra {
            v[i] = x;
        }
        ks.set_values(&v);
        let ev = run(&mut ks, &[(10, on(key, 1)), (2000, off(key, 1))], 4000, 128, 48_000.0, 120.0, false);
        let (n, open) = notes(&ev);
        assert_eq!(open, 0);
        n.iter().map(|x| x.2).collect::<Vec<u8>>()
    };
    assert_eq!(play(&[], 61), [60]);
    assert_eq!(play(&[(idx::SNAP, 1.0)], 61), Vec::<u8>::new());
    assert_eq!(play(&[(idx::SNAP, 1.0)], 62), [62]);
    assert_eq!(play(&[(idx::TRANSPOSE, 2.0)], 60), [64]);
    assert_eq!(play(&[(idx::HARMONY, 2.0)], 60), [60, 64, 67]);
    assert_eq!(play(&[(idx::HARMONY, 1.0)], 62), [62, 65]);
}

#[test]
fn one_finger_chords_spell_every_degree_in_every_key() {
    for s in [theory::MAJ, theory::MIN, theory::DOR] {
        for r in 0..12u8 {
            let k = Key::new(r, s);
            for d in 0..7 {
                let key = k.pitch_of_degree(35 + d) as u8;
                let mut ks = Keystone::new();
                ks.set_values(&vals(&[(idx::KEY, r as f32), (idx::SCALE, s as f32), (idx::FOLLOW_KEY, 0.0), (idx::COMPLEXITY, 0.0)]));
                let ev = run(&mut ks, &[(0, on(key, 1)), (500, off(key, 1))], 1000, 64, 48_000.0, 120.0, false);
                let (n, open) = notes(&ev);
                assert_eq!(open, 0);
                let want = theory::diatonic(&k, d, Build::Thirds, 3);
                let mut pcs: Vec<u8> = n.iter().map(|x| ((x.2 as i32 - want.root as i32).rem_euclid(12)) as u8).collect();
                pcs.sort();
                pcs.dedup();
                assert_eq!(pcs, want.tones(), "key {r} scale {s} degree {d}");
            }
        }
    }
}

#[test]
fn learned_chords_zones_and_hold_modes() {
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::LAYOUT, 2.0), (idx::VOICING, 0.0), (idx::LEAD, 1.0)]));
    ks.learn((60 % 24) as usize, &[0, 3, 7, 10, 14]);
    let ev = run(&mut ks, &[(0, on(60, 1)), (100, off(60, 1))], 400, 64, 48_000.0, 120.0, false);
    let (n, _) = notes(&ev);
    let mut pcs: Vec<u8> = n.iter().map(|x| x.2 % 12).collect();
    pcs.sort();
    assert_eq!(pcs, [0, 2, 3, 7, 10]);
    // zone: above the split a single scale-locked note
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::ZONE_SPLIT, 72.0), (idx::KEY, 0.0), (idx::SCALE, 0.0), (idx::FOLLOW_KEY, 0.0)]));
    let ev = run(&mut ks, &[(0, on(73, 1)), (100, off(73, 1)), (200, on(60, 2)), (300, off(60, 2))], 400, 64, 48_000.0, 120.0, false);
    let (n, _) = notes(&ev);
    assert_eq!(n.iter().filter(|x| x.0 < 200).map(|x| x.2).collect::<Vec<_>>(), [72]);
    assert!(n.iter().filter(|x| x.0 >= 200).count() >= 3);
    // latch: the chord keeps sounding after release until the next chord
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::HOLD, 1.0)]));
    let ev = run(&mut ks, &[(0, on(60, 1)), (100, off(60, 1)), (5000, on(62, 2)), (5100, off(62, 2))], 8000, 64, 48_000.0, 120.0, false);
    let (n, open) = notes(&ev);
    assert!(n.iter().all(|x| x.0 < 5000 && x.1 == 5000), "first chord ends when the next starts");
    assert!(open >= 3, "second chord still latched");
    ks.reset();
    let ev2 = run(&mut ks, &[], 64, 64, 48_000.0, 120.0, false);
    assert_eq!(ev2.iter().filter(|e| matches!(e.1, InstMsg::NoteOff { .. })).count(), open);
    assert_eq!(ks.sounding(), 0);
    // pedal: CC64 holds releases
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::HOLD, 4.0), (idx::CHORDS_ON, 0.0)]));
    let ped = |v: f32| InstMsg::Control { cc: 64, value: v };
    let ev = run(&mut ks, &[(0, ped(1.0)), (10, on(60, 1)), (100, off(60, 1)), (3000, ped(0.0))], 4000, 64, 48_000.0, 120.0, false);
    let (n, open) = notes(&ev);
    assert_eq!((n.len(), open, n[0].1), (1, 0, 3000));
}

#[test]
fn strum_spreads_and_direction_flips() {
    let strum = |dir: f32| {
        let mut ks = Keystone::new();
        ks.set_values(&vals(&[(idx::STRUM_ON, 1.0), (idx::STRUM_MS, 30.0), (idx::STRUM_DIR, dir), (idx::COMPLEXITY, 0.34)]));
        let ev = run(&mut ks, &[(0, on(60, 1)), (20_000, off(60, 1))], 30_000, 128, 48_000.0, 120.0, false);
        notes(&ev).0
    };
    let up = strum(0.0);
    assert!(up.len() >= 4);
    for w in up.windows(2) {
        assert!(w[1].0 > w[0].0 && w[1].2 > w[0].2, "up: later notes higher");
    }
    assert!((up.last().unwrap().0 as i64 - (0.030 * 48_000.0) as i64).abs() <= 1);
    let down = strum(1.0);
    for w in down.windows(2) {
        assert!(w[1].0 > w[0].0 && w[1].2 < w[0].2, "down: later notes lower");
    }
}

#[test]
fn arp_orders_on_a_fixed_chord() {
    let seq = |order: usize| -> Vec<u8> {
        let mut ks = Keystone::new();
        ks.set_values(&vals(&[
            (idx::CHORDS_ON, 0.0),
            (idx::ARP_ON, 1.0),
            (idx::ARP_ORDER, order as f32),
            (idx::ARP_RATE, 4.0),
            (idx::COMPLEXITY, 1.0),
            (idx::VARIATION, 0.0),
        ]));
        let sr = 48_000.0;
        let s = spb(sr, 120.0) as u64;
        let ev = run(
            &mut ks,
            &[(0, on(60, 1)), (0, on(64, 2)), (0, on(67, 3)), (s * 4, off(60, 1)), (s * 4, off(64, 2)), (s * 4, off(67, 3))],
            s * 2,
            64,
            sr,
            120.0,
            true,
        );
        notes(&ev).0.iter().map(|n| n.2).collect()
    };
    assert_eq!(seq(0)[..6], [60, 64, 67, 60, 64, 67]);
    assert_eq!(seq(1)[..6], [67, 64, 60, 67, 64, 60]);
    assert_eq!(seq(2)[..6], [60, 64, 67, 64, 60, 64]);
    assert_eq!(seq(3)[..6], [60, 64, 67, 67, 64, 60]);
    assert_eq!(seq(6)[..3], [60, 67, 64]);
    assert_eq!(seq(12)[..4], [60, 67, 60, 64]);
    assert_eq!(seq(13)[..4], [67, 60, 67, 64]);
    let chord = seq(11);
    assert_eq!(chord.len() % 3, 0);
    let rnd = seq(17);
    assert!(rnd.iter().all(|k| [60, 64, 67].contains(k)));
    for o in 0..styles::ARP_ORDERS.len() {
        assert!(!seq(o).is_empty(), "order {o} plays");
    }
}

#[test]
fn arp_steps_and_ratchets_land_on_exact_samples() {
    for bpm in [120.0, 174.0] {
        let sr = 48_000.0;
        let mut ks = Keystone::new();
        ks.set_values(&vals(&[(idx::CHORDS_ON, 0.0), (idx::ARP_ON, 1.0), (idx::ARP_RATE, 4.0), (idx::ARP_RATCHET, 2.0)]));
        let s = spb(sr, bpm);
        let ev = run(&mut ks, &[(0, on(60, 1))], (s * 2.0) as u64, 100, sr, bpm, true);
        let n = notes(&ev).0;
        for (i, x) in n.iter().enumerate() {
            let want = (i as f64 * s / 8.0).ceil() as i64;
            assert!((x.0 as i64 - want).abs() <= 1, "{bpm}: step {i} at {} want {want}", x.0);
        }
    }
}

#[test]
fn pattern_grid_follows_a_chord_change_on_the_next_step() {
    let sr = 48_000.0;
    let s = spb(sr, 120.0) as u64;
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::CHORDS_ON, 0.0), (idx::ARP_ON, 1.0), (idx::ARP_ORDER, 20.0), (idx::ARP_RATE, 4.0)]));
    let steps: Vec<GridStep> = (0..4).map(|i| GridStep { rows: 1 << i, ..GridStep::default() }).collect();
    ks.set_grid(&steps);
    let q = s / 4;
    let ev = run(
        &mut ks,
        &[(0, on(60, 1)), (0, on(64, 2)), (0, on(67, 3)), (q * 2 - 100, off(60, 1)), (q * 2 - 100, on(62, 4))],
        q * 4,
        64,
        sr,
        120.0,
        true,
    );
    let n = notes(&ev).0;
    let keys: Vec<u8> = n.iter().map(|x| x.2).collect();
    assert_eq!(keys[..2], [60, 64]);
    // after the change the pool is 62 64 67: row 2 then row 3 (wraps up an octave from 62)
    assert_eq!(keys[2..4], [67, 74]);
}

#[test]
fn swing_and_template_extraction() {
    let sr = 48_000.0;
    let s = spb(sr, 120.0);
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::CHORDS_ON, 0.0), (idx::ARP_ON, 1.0), (idx::ARP_RATE, 4.0), (idx::GROOVE_ON, 1.0), (idx::SWING, 62.0)]));
    let ev = run(&mut ks, &[(0, on(60, 1))], (s * 2.0) as u64, 128, sr, 120.0, true);
    let n = notes(&ev).0;
    let shift = (0.62 - 0.5) * 0.5 * s;
    for (i, x) in n.iter().enumerate() {
        let want = i as f64 * s / 4.0 + if i % 2 == 1 { shift } else { 0.0 };
        assert!((x.0 as f64 - want).abs() <= 1.0, "16th {i}");
    }
    // extracting a template from those onsets gives the swing back within 1 ms
    let beats: Vec<f64> = n.iter().map(|x| x.0 as f64 / s).collect();
    let t = styles::extract_template(&beats, None);
    for g in 0..8 {
        let want = if g % 2 == 1 { 0.24 } else { 0.0 };
        assert!(((t.off[g] - want) as f64 * 0.25 * 0.5).abs() < 0.001, "{g}: {}", t.off[g]);
    }
    // lock to it: same timing with groove locked and swing off
    let mut ks2 = Keystone::new();
    ks2.set_values(&vals(&[(idx::CHORDS_ON, 0.0), (idx::ARP_ON, 1.0), (idx::ARP_RATE, 4.0), (idx::GROOVE_ON, 1.0)]));
    let mut lock = t;
    lock.vel = [1.0; 16];
    ks2.set_groove_lock(Some(lock));
    let n2 = notes(&run(&mut ks2, &[(0, on(60, 1))], (s * 2.0) as u64, 128, sr, 120.0, true)).0;
    for (a, b) in n.iter().zip(&n2) {
        assert!((a.0 as i64 - b.0 as i64).abs() <= 1);
    }
}

#[test]
fn reshape_echo_ratchet_chance_limit() {
    let sr = 48_000.0;
    let s = spb(sr, 120.0) as u64;
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[
        (idx::CHORDS_ON, 0.0),
        (idx::RESHAPE_ON, 1.0),
        (idx::ECHO, 3.0),
        (idx::ECHO_TIME, 1.0),
        (idx::ECHO_PITCH, 1.0),
        (idx::KEY, 0.0),
        (idx::SCALE, 0.0),
        (idx::FOLLOW_KEY, 0.0),
    ]));
    let n = notes(&run(&mut ks, &[(0, on(60, 1)), (1000, off(60, 1))], s * 3, 64, sr, 120.0, false)).0;
    assert_eq!(n.iter().map(|x| x.2).collect::<Vec<_>>(), [60, 62, 64, 65]);
    for (i, x) in n.iter().enumerate().skip(1) {
        assert_eq!(x.0, s / 2 * i as u64);
        assert!(x.3 < n[i - 1].3);
    }
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::CHORDS_ON, 0.0), (idx::RESHAPE_ON, 1.0), (idx::LIMIT_LO, 48.0), (idx::LIMIT_HI, 60.0)]));
    let n = notes(&run(&mut ks, &[(0, on(76, 1)), (100, off(76, 1))], 400, 64, sr, 120.0, false)).0;
    assert_eq!(n[0].2, 52);
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::CHORDS_ON, 0.0), (idx::RESHAPE_ON, 1.0), (idx::CHANCE, 0.0)]));
    assert!(notes(&run(&mut ks, &[(0, on(60, 1)), (100, off(60, 1))], 400, 64, sr, 120.0, false)).0.is_empty());
}

// ---------------------------------------------------------------------------------------------
// generators
// ---------------------------------------------------------------------------------------------

fn gen_notes(v: &[f32], kick: u16, bars: u32, bpm: f64, bs: usize, sr: f32) -> Vec<(u64, u64, u8, f32)> {
    let mut ks = Keystone::new();
    ks.set_values(v);
    ks.set_kick_mask(kick);
    let frames = (bars as f64 * 4.0 * spb(sr, bpm)) as u64;
    let ev = run(&mut ks, &[], frames, bs, sr, bpm, true);
    let mut ev = ev;
    ev.extend(run(&mut ks, &[], 64, 64, sr, bpm, false).into_iter().map(|(t, m)| (t + frames, m)));
    let (n, open) = notes(&ev);
    assert_eq!(open, 0, "transport stop ends every generated note");
    n
}

#[test]
fn bass_gap_never_hits_the_kick_and_lock_only_does() {
    let sr = 48_000.0;
    let bpm = 126.0;
    let s = spb(sr, bpm);
    for style in 0..BASS.len() {
        for (mode, want_gap) in [(2.0, true), (3.0, false)] {
            let v = vals(&[(idx::GEN, 2.0), (idx::BASS_STYLE, style as f32), (idx::KICK_MODE, mode), (idx::DENSITY, 0.9)]);
            let n = gen_notes(&v, 0x1111, 4, bpm, 256, sr);
            for x in &n {
                let beat = x.0 as f64 / s;
                let to_kick = (beat - beat.round()).abs() * s / sr as f64;
                if want_gap {
                    assert!(to_kick > 0.010, "style {style}: bass starts {:.1} ms from a kick", to_kick * 1000.0);
                } else {
                    assert!(to_kick < 0.002, "style {style}: lock plays off the kick");
                }
            }
        }
    }
}

#[test]
fn acid_line_writes_accents_and_slides_the_acid_voice_reads() {
    let sr = 48_000.0;
    let v = vals(&[
        (idx::GEN, 2.0),
        (idx::BASS_STYLE, styles::bass::ACID as f32),
        (idx::KICK_MODE, 1.0),
        (idx::COMPLEXITY, 0.6),
        (idx::DENSITY, 0.6),
        (idx::SLIDES, 1.0),
        (idx::VARIATION, 0.0),
    ]);
    let mut p = Plan::default();
    p.build(&v, &PlanInput::default());
    let n = gen_notes(&v, 0x1111, 1, 128.0, 128, sr);
    let evs: Vec<_> = p.ev[..p.n].iter().filter(|e| e.beat < 4.0).collect();
    assert_eq!(evs.len(), n.len());
    for (e, x) in evs.iter().zip(&n) {
        assert_eq!(e.accent, x.3 >= 0.85, "accent ↔ velocity at {}", e.beat);
    }
    for (i, e) in evs.iter().enumerate() {
        if i + 1 < n.len() {
            let overlaps = n[i].1 > n[i + 1].0;
            assert_eq!(e.slide, overlaps, "slide ↔ overlap at {}", e.beat);
        }
    }
    assert!(evs.iter().filter(|e| e.accent).count() >= 3 && evs.iter().filter(|e| e.slide).count() >= 2);
}

#[test]
fn generators_follow_the_held_chord_and_stay_in_key() {
    let sr = 48_000.0;
    let s = spb(sr, 124.0) as u64;
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::GEN, 2.0), (idx::BASS_STYLE, styles::bass::SUB_ROOTS as f32), (idx::CHORDS_ON, 0.0)]));
    // hold F A C: the bass plays F roots
    let ev = run(&mut ks, &[(0, on(65, 1)), (0, on(69, 2)), (0, on(72, 3))], s * 8, 128, sr, 124.0, true);
    let n = notes(&ev).0;
    assert!(!n.is_empty() && n.iter().all(|x| x.2 % 12 == 5));
    // own progression in A minor: every bass, chord and melody note in key
    for gen in 1..=3 {
        for slot in 0..PALETTES.len() {
            let v = vals(&[
                (idx::GEN, gen as f32),
                (idx::SLOT_A, slot as f32),
                (idx::COMPLEXITY, 0.8),
                (idx::MOOD, 0.0),
                (idx::PASSING, (slot % 2) as f32),
            ]);
            let n = gen_notes(&v, 0x1111, 4, 124.0, 512, sr);
            assert!(!n.is_empty(), "gen {gen} slot {slot}");
            let k = Key::new(9, theory::MIN);
            for x in &n {
                assert!(k.contains(x.2 as i32), "gen {gen} slot {slot}: {} out of key", x.2);
            }
        }
    }
}

#[test]
fn link_follower_plays_the_leaders_chord() {
    let sr = 48_000.0;
    let s = spb(sr, 124.0) as u64;
    let bus = Arc::new(LinkBus::default());
    let mut lead = Keystone::new();
    lead.set_values(&vals(&[(idx::GEN, 1.0), (idx::LINK, 1.0), (idx::SLOT_A, styles::prog::EPIC_MINOR as f32)]));
    lead.set_link(Some(bus.clone()));
    let mut fol = Keystone::new();
    fol.set_values(&vals(&[(idx::GEN, 2.0), (idx::LINK, 2.0), (idx::BASS_STYLE, styles::bass::SUB_ROOTS as f32)]));
    fol.set_link(Some(bus.clone()));
    let mut out = Box::<NoteBuf>::default();
    let mut roots = Vec::new();
    let mut pos = 0u64;
    while pos < s * 16 {
        let ctx = ProcessCtx { sample_rate: sr, bpm: 124.0, beat: pos as f64 / s as f64, playing: true };
        lead.process(&[], 256, &ctx, &mut out);
        fol.process(&[], 256, &ctx, &mut out);
        for e in out.events() {
            if let InstMsg::NoteOn { key, .. } = e.msg {
                roots.push((pos as f64 / s as f64, key % 12));
            }
        }
        pos += 256;
    }
    // epic minor in A: A F C G, a bar each
    let want = [9u8, 5, 0, 7];
    for (b, k) in roots {
        assert_eq!(k, want[((b / 4.0) as usize) % 4], "beat {b}");
    }
    // the leader goes away: the follower keeps its last chord, nothing sticks
    drop(lead);
    fol.reset();
    let ev = run(&mut fol, &[], 64, 64, sr, 124.0, false);
    assert!(ev.iter().all(|e| matches!(e.1, InstMsg::NoteOff { .. })));
    assert_eq!(fol.sounding(), 0);
}

#[test]
fn melody_forms_and_hook_score() {
    for form in 0..styles::MELODY_FORMS.len() {
        let v = vals(&[(idx::GEN, 3.0), (idx::FORM, form as f32)]);
        let n = gen_notes(&v, 0x1111, 8, 124.0, 256, 48_000.0);
        assert!(n.len() >= 8, "form {form}");
        let k = Key::new(9, theory::MIN);
        assert!(n.iter().all(|x| k.contains(x.2 as i32)));
    }
    // Repeat form: bar 1 and bar 5 share their rhythm
    let mut p = Plan::default();
    p.build(&vals(&[(idx::GEN, 3.0), (idx::FORM, 1.0), (idx::VARIATION, 0.0)]), &PlanInput::default());
    let bar = |b: f64| p.ev[..p.n].iter().filter(|e| e.beat >= b && e.beat < b + 4.0).map(|e| e.beat - b).collect::<Vec<_>>();
    assert_eq!(bar(0.0), bar(4.0));
    // the hook score picks a candidate at least as good as the median
    let mut scores: Vec<f32> = (0..8)
        .map(|s| {
            let mut p = Plan::default();
            p.build(&vals(&[(idx::GEN, 3.0), (idx::SEED, s as f32)]), &PlanInput::default());
            let (parts, total) = hook_score(&p);
            assert!(parts.iter().all(|x| (0.0..=1.0).contains(x)));
            total
        })
        .collect();
    scores.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(scores[7] > 0.0 && scores[7] >= scores[4]);
    let _ = Role::Root;
}

#[test]
fn print_equals_live() {
    let sr = 48_000.0;
    let bpm = 124.0;
    let mut g = Lcg(9);
    for case in 0..60 {
        let gen = 1 + case % 3;
        let mut v = vals(&[(idx::GEN, gen as f32), (idx::SEED, (case * 37) as f32)]);
        v[idx::BASS_STYLE] = (g.next_u32() % BASS.len() as u32) as f32;
        v[idx::PLAY_STYLE] = (g.next_u32() % 15) as f32;
        v[idx::SLOT_A] = (g.next_u32() % PALETTES.len() as u32) as f32;
        v[idx::GROOVE_ON] = (case % 2) as f32;
        v[idx::SWING] = 58.0;
        v[idx::ARP_ON] = (case % 5 == 0) as u8 as f32;
        let printed = Keystone::print(&v, None, PlanInput::default(), 4, bpm, &[]);
        let live = gen_notes(&v, 0x1111, 4, bpm, 1000, sr);
        let s = spb(sr, bpm);
        assert_eq!(printed.len(), live.len(), "case {case}");
        for (p, l) in printed.iter().zip(&live) {
            assert_eq!(p.key, l.2);
            assert!((p.beat * s - l.0 as f64).abs() <= 1.0);
            assert!((p.vel - l.3).abs() < 1e-6);
        }
    }
}

#[test]
fn block_size_and_sample_rate_independence() {
    let v = vals(&[
        (idx::GEN, 1.0),
        (idx::ARP_ON, 0.0),
        (idx::PLAY_STYLE, styles::play::GARAGE_ORGAN as f32),
        (idx::GROOVE_ON, 1.0),
        (idx::SWING, 60.0),
        (idx::STRUM_ON, 1.0),
    ]);
    let bpm = 128.0;
    for &sr in &RATES {
        let s = spb(sr, bpm);
        let reference = gen_notes(&v, 0x1111, 2, bpm, 64, sr);
        for &bs in &BLOCKS {
            let n = gen_notes(&v, 0x1111, 2, bpm, bs, sr);
            assert_eq!(n.len(), reference.len(), "{sr} {bs}");
            for (a, b) in n.iter().zip(&reference) {
                assert_eq!((a.2, a.3), (b.2, b.3));
                assert!((a.0 as i64 - b.0 as i64).abs() <= 1, "{sr} {bs}: {} vs {}", a.0, b.0);
            }
        }
        // the same beats at every rate
        let r48 = gen_notes(&v, 0x1111, 2, bpm, 64, 48_000.0);
        for (a, b) in reference.iter().zip(&r48) {
            let (ba, bb) = (a.0 as f64 / s, b.0 as f64 / spb(48_000.0, bpm));
            assert!((ba - bb).abs() < 2.0 / s.min(spb(48_000.0, bpm)), "{sr}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// stability
// ---------------------------------------------------------------------------------------------

/// Plays random input with random setting changes, resets and transport jumps; at every block
/// end the notes the instrument would hold equal Keystone's active table, and after a reset
/// nothing sounds.
fn fuzz(seed: u64, blocks: usize, worst: bool) {
    let mut g = Lcg(seed);
    let sr = 48_000.0;
    let bpm = 126.0;
    let s = spb(sr, bpm);
    let mut ks = Keystone::new();
    let mut v = [0.0f32; N];
    random_values(&TABLE, &mut g, &mut v);
    v[idx::PAGE] = 1.0;
    ks.set_values(&v);
    let mut out = Box::<NoteBuf>::default();
    let mut holding: Vec<(u8, i32)> = Vec::new();
    let mut inst: Vec<(u8, i32)> = Vec::new();
    let mut beat = 0.0;
    let mut id = 1;
    for b in 0..blocks {
        let n = [16usize, 64, 128, 333, 1024][(g.next_u32() % 5) as usize];
        let mut inp = Vec::new();
        let ev_count = if worst { 8 } else { 2 };
        for _ in 0..ev_count {
            if g.unit() < 0.4 {
                if g.unit() < 0.6 || holding.is_empty() {
                    let k = 30 + (g.next_u32() % 70) as u8;
                    id += 1;
                    holding.push((k, id));
                    inp.push(InstEvent { offset: g.next_u32() % n as u32, msg: on(k, id) });
                } else {
                    let i = (g.next_u32() as usize) % holding.len();
                    let (k, j) = holding.remove(i);
                    inp.push(InstEvent { offset: g.next_u32() % n as u32, msg: off(k, j) });
                }
            }
        }
        inp.sort_by_key(|e| e.offset);
        match g.next_u32() % 40 {
            0 => ks.reset(),
            1 => beat = (g.next_u32() % 64) as f64,
            2 | 3 => {
                random_values(&TABLE, &mut g, &mut v);
                v[idx::PAGE] = (g.next_u32() % 10) as f32;
                if worst {
                    v[idx::ECHO] = 16.0;
                    v[idx::RATCHET] = 8.0;
                    v[idx::RESHAPE_ON] = 1.0;
                    v[idx::ARP_RATE] = 8.0;
                    v[idx::ARP_RATCHET] = 4.0;
                    v[idx::COMPLEXITY] = 1.0;
                }
                ks.set_values(&v);
            }
            4 => {
                let i = (g.next_u32() as usize) % N;
                ks.set_plugin_param(i as u32, g.unit());
            }
            _ => {}
        }
        let playing = g.next_u32() % 50 != 0;
        let ctx = ProcessCtx { sample_rate: sr, bpm, beat, playing };
        ks.process(&inp, n, &ctx, &mut out);
        assert!(out.n <= MAX_OUT, "block {b}: {} events", out.n);
        let read = ks.values()[idx::PAGE].round() as usize == 9;
        for e in out.events() {
            match e.msg {
                InstMsg::NoteOn { key, id, vel, .. } => {
                    assert!(vel > 0.0 && vel <= 1.0 && key <= 127);
                    inst.push((key, id));
                }
                InstMsg::NoteOff { key, id } => {
                    if let Some(i) = inst.iter().position(|x| *x == (key, id)) {
                        inst.remove(i);
                    } else {
                        assert!(read, "block {b}: note-off for a note that is not sounding");
                    }
                }
                _ => {}
            }
        }
        if !read {
            assert_eq!(inst.len(), ks.sounding(), "block {b}: held set equals the active table");
        } else {
            inst.retain(|x| x.1 < 1_000_000_000 && ks.active[..ks.nact].iter().any(|a| a.id == x.1));
        }
        if playing {
            beat += n as f64 / s;
        }
    }
    ks.reset();
    let ctx = ProcessCtx { sample_rate: sr, bpm, beat, playing: false };
    ks.process(&[], 64, &ctx, &mut out);
    assert_eq!(ks.sounding(), 0);
}

#[test]
fn no_stuck_notes_under_fuzzing() {
    for seed in 0..60 {
        fuzz(seed, 170, false);
    }
}

#[test]
fn events_stay_bounded_in_the_worst_case() {
    for seed in 100..106 {
        fuzz(seed, 200, true);
    }
}

#[test]
fn presets_load_and_play() {
    for p in &PRESETS {
        let mut v = [0.0f32; N];
        kit::preset_values(&TABLE, p, &mut v).unwrap_or_else(|e| panic!("{e}"));
        let sr = 48_000.0;
        let s = spb(sr, 124.0) as u64;
        let mut ks = Keystone::new();
        ks.set_values(&v);
        let ev = run(&mut ks, &[(10, on(57, 1)), (10, on(60, 2)), (s * 7, off(57, 1)), (s * 7, off(60, 2))], s * 8, 256, sr, 124.0, true);
        let mut ev = ev;
        ev.extend(run(&mut ks, &[], 64, 64, sr, 124.0, false).into_iter().map(|(t, m)| (t + s * 8, m)));
        let (n, open) = notes(&ev);
        assert!(!n.is_empty(), "{} plays", p.name);
        assert_eq!(open, 0, "{}", p.name);
    }
    assert!(PRESETS.iter().filter(|p| p.start_here).count() >= 10);
}

#[test]
fn extremes_and_random_settings_are_safe() {
    let sr = 48_000.0;
    let s = spb(sr, 124.0) as u64;
    let input = [(5, on(60, 1)), (5, on(64, 2)), (s, off(60, 1)), (s * 2, off(64, 2))];
    for (i, x) in extremes(&TABLE) {
        let mut v = vals(&[(idx::GEN, 2.0)]);
        v[i] = x;
        let mut ks = Keystone::new();
        ks.set_values(&v);
        run(&mut ks, &input, s * 3, 333, sr, 124.0, true);
        ks.reset();
        run(&mut ks, &[], 64, 64, sr, 124.0, false);
        assert_eq!(ks.sounding(), 0, "row {} = {x}", TABLE[i].id);
    }
    let mut g = Lcg(3);
    for k in 0..2000 {
        let mut v = [0.0f32; N];
        random_values(&TABLE, &mut g, &mut v);
        if v[idx::PAGE].round() as usize == 9 {
            v[idx::PAGE] = 0.0;
        }
        let mut ks = Keystone::new();
        ks.set_values(&v);
        let ev = run(&mut ks, &input, s / 2, 512, sr, 124.0, k % 3 != 0);
        assert!(ev.len() < 20_000);
        ks.reset();
        run(&mut ks, &[], 64, 64, sr, 124.0, false);
        assert_eq!(ks.sounding(), 0, "setting {k}");
    }
}

#[test]
fn same_input_twice_gives_the_same_output() {
    let v = vals(&[
        (idx::GEN, 3.0),
        (idx::ARP_ON, 0.0),
        (idx::RESHAPE_ON, 1.0),
        (idx::CHANCE, 0.6),
        (idx::GROOVE_ON, 1.0),
        (idx::HUMAN_MS, 10.0),
        (idx::ORNAMENT, 0.4),
    ]);
    let a = gen_notes(&v, 0x1111, 4, 124.0, 128, 48_000.0);
    let b = gen_notes(&v, 0x1111, 4, 124.0, 128, 48_000.0);
    assert_eq!(a, b);
}

#[test]
fn stage_change_revoices_held_keys_without_stuck_notes() {
    let sr = 48_000.0;
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[]));
    let mut ev = run(&mut ks, &[(0, on(60, 1))], 1000, 64, sr, 120.0, false);
    assert_eq!(ks.sounding(), 4, "a seventh chord by default");
    ks.set_values(&vals(&[(idx::COMPLEXITY, 1.0)]));
    ev.extend(run(&mut ks, &[], 1000, 64, sr, 120.0, false).into_iter().map(|(t, m)| (t + 1000, m)));
    assert_eq!(ks.sounding(), 6, "re-voiced with six notes");
    ev.extend(run(&mut ks, &[(10, off(60, 1))], 1000, 64, sr, 120.0, false).into_iter().map(|(t, m)| (t + 2000, m)));
    let (_, open) = notes(&ev);
    assert_eq!((open, ks.sounding()), (0, 0));
}

// ---------------------------------------------------------------------------------------------
// compat: Read and the Tools verbs
// ---------------------------------------------------------------------------------------------

#[test]
fn read_mode_passes_audio_bit_identical_to_the_chords_insert() {
    use crate::dsp::suite::testkit::noise;
    let mut old = crate::dsp::create(crate::model::FxKind::Chords).unwrap();
    let mut new = KeystoneRead;
    let src = noise(4, 48_000, 0.7);
    for bs in [64usize, 128, 1024] {
        let mut a = src.clone();
        let mut b = src.clone();
        let (mut a2, mut b2) = (src.clone(), src.clone());
        for i in (0..src.len()).step_by(bs) {
            let e = (i + bs).min(src.len());
            let c = ProcessCtx { sample_rate: 48_000.0, bpm: 120.0, beat: 0.0, playing: true };
            old.process(&mut a[i..e], &mut a2[i..e], &c);
            new.process(&mut b[i..e], &mut b2[i..e], &c);
        }
        assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
        assert!(a2.iter().zip(&b2).all(|(x, y)| x.to_bits() == y.to_bits()));
    }
    // on a channel in Read the notes pass untouched
    let mut ks = Keystone::new();
    ks.set_values(&vals(&[(idx::PAGE, 9.0), (idx::GEN, 2.0)]));
    let ev = run(&mut ks, &[(3, on(61, 7)), (90, off(61, 7))], 256, 64, 48_000.0, 120.0, true);
    assert_eq!(ev, vec![(3, on(61, 7)), (90, off(61, 7))]);
}

#[test]
fn print_with_tools_verbs_equals_transform_notes() {
    use crate::model::Note;
    use crate::ops::{apply_all, Op};
    use crate::transform::{LfoLane, LfoShape, TransformVerb as V};
    let verbs = vec![
        V::Humanize { timing: 0.6, velocity: 0.4 },
        V::Quantize { grid: 1.0, amount: 0.8, scale_aware: true },
        V::Strum { width: 0.5, ramp: 0.3, keep_ends: true },
        V::Chord { harmony: "diatonic".into() },
        V::Chord { harmony: "min7".into() },
        V::Chop { len: 0.5 },
        V::Glue {},
        V::Arpeggiate { mode: "upDown".into(), rate: 1.0, gate: 0.8, octaves: 2 },
        V::Arpeggiate { mode: "random".into(), rate: 0.5, gate: 0.5, octaves: 1 },
        V::Lfo { shape: LfoShape::Random, rate: 1.0, depth: 0.5, center: 0.5, phase: 0.1, fade: 0.0, lane: LfoLane::Velocity },
        V::Melody { ch: 1001, bars: 2, density: 0.6, repeat: 2 },
        V::Progression { ch: 1001, bars: 4, template: "chance".into(), voice_lead: true, degrees: vec![] },
        V::Progression { ch: 1001, bars: 4, template: "pop".into(), voice_lead: false, degrees: vec![] },
        V::EuclidFill { ch: 1001, k: 5, n: 16, rotate: 2, vel: 0.7 },
    ];
    let project = || {
        let mut p = crate::demo::routed_project();
        p.key = Some(9);
        p.scale = 2;
        p.patterns[0].notes = vec![
            Note::new(1001, 0.0, 4.0, Some(57)),
            Note::new(1001, 0.0, 4.0, Some(60)),
            Note::new(1001, 0.0, 4.0, Some(64)),
            Note::new(1001, 4.3, 2.0, Some(62)),
            Note::new(1001, 8.0, 3.0, Some(65)),
            Note::new(1001, 11.0, 1.0, Some(65)),
        ];
        for n in p.patterns[0].notes.iter_mut() {
            n.trig = Some(false);
        }
        p
    };
    for verb in &verbs {
        for seed in 0..25u64 {
            let mut p = project();
            let pid = p.patterns[0].id;
            apply_all(&mut p, &[Op::TransformNotes { pattern: pid, verb: verb.clone(), seed: Some(seed), select: None }])
                .unwrap_or_else(|e| panic!("{verb:?}: {e:?}"));
            let q = project();
            let ctx = tools::ToolsCtx::of(&q, 0);
            let mut target = q.patterns[0].notes.clone();
            // on a pattern, quantize's timing becomes the channel's feel; only its key snap is written
            let verb = &match verb.clone() {
                V::Quantize { grid, scale_aware, .. } => V::Quantize { grid, amount: 0.0, scale_aware },
                other => other,
            };
            tools::apply_verb(verb, &mut target, &q.patterns[0].notes, &ctx, Some(seed));
            let a = serde_json::to_vec(&p.patterns[0].notes).unwrap();
            let b = serde_json::to_vec(&target).unwrap();
            assert_eq!(a, b, "{verb:?} seed {seed}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// the genre MIDI library
// ---------------------------------------------------------------------------------------------

#[test]
fn every_genre_part_is_in_key_on_the_grid_and_in_register() {
    for (gi, g) in GENRES.iter().enumerate() {
        for root in [0u8, 9] {
            let key = library::genre_key(gi, root);
            for part in library::PARTS {
                let n = library::genre_pattern(gi, part, root, 4, 1);
                assert!(n.len() >= 2, "{} {:?}: {} notes", g.name, part, n.len());
                for x in &n {
                    assert!(key.contains(x.key as i32), "{} {:?}: {} out of key", g.name, part, x.key);
                    assert!(x.len > 0.0 && x.vel > 0.0 && x.vel <= 1.0);
                    let r = match part {
                        Part::Bass => 20..=64,
                        Part::Chords => 30..=96,
                        Part::Arp => 40..=110,
                        Part::Hook => 45..=105,
                    };
                    assert!(r.contains(&x.key), "{} {:?}: {} out of register", g.name, part, x.key);
                }
                // straight styles land on 16ths exactly (bass and chords: arp rates may be triplets)
                let straight = g.swing <= 50.0 && g.template == 0 && g.play != styles::play::AMAPIANO;
                if straight && part != Part::Arp && part != Part::Hook {
                    for x in &n {
                        let t = midi::tick(x.beat);
                        assert_eq!(t % 120, 0, "{} {:?}: off the grid at beat {}", g.name, part, x.beat);
                    }
                }
            }
        }
    }
}

#[test]
fn genre_character_checks() {
    let at = |name: &str, part: Part| library::genre_pattern(library::find(name).unwrap(), part, 9, 4, 1);
    let frac = |b: f64| b - b.floor();
    // house: the bass sits on the off-beat 8th, never on the beat
    let h = at("Piano house", Part::Bass);
    assert!(h.iter().all(|x| (frac(x.beat) - 0.0).abs() > 0.01));
    assert!(h.iter().filter(|x| (frac(x.beat) - 0.5).abs() < 0.01).count() * 10 >= h.len() * 6);
    // UKG: the 2-step shuffle pushes the odd 16ths late
    let u = at("UKG 2-step", Part::Chords);
    let late: Vec<f64> = u.iter().map(|x| frac(x.beat * 2.0)).filter(|f| *f > 0.05 && *f < 0.95).collect();
    assert!(!late.is_empty() && late.iter().all(|f| (f - 0.5).abs() > 0.05), "{late:?}");
    // deep house: sevenths and ninths (4+ notes per chord hit)
    let d = at("Deep house", Part::Chords);
    let mut by_start = std::collections::BTreeMap::new();
    for x in &d {
        *by_start.entry(midi::tick(x.beat)).or_insert(0) += 1;
    }
    assert!(by_start.values().all(|&c| c >= 4), "{by_start:?}");
    // amapiano: the log-drum bass glides (overlaps) and never starts on a kick
    let a = at("Amapiano", Part::Bass);
    assert!(a.windows(2).any(|w| w[0].beat + w[0].len > w[1].beat));
    assert!(a.iter().all(|x| frac(x.beat) > 0.01 && frac(x.beat) < 0.99));
    // dembow: the 3-3-2 bounce
    let db = at("Dembow", Part::Bass);
    let in_half: std::collections::BTreeSet<u32> = db.iter().filter(|x| x.beat < 2.0).map(|x| (x.beat * 4.0).round() as u32).collect();
    assert!(in_half.contains(&0) && in_half.contains(&3) && in_half.contains(&6));
    // deterministic, and the seed matters somewhere
    assert_eq!(at("Acid house", Part::Bass), at("Acid house", Part::Bass));
    let differs = GENRES
        .iter()
        .enumerate()
        .any(|(gi, _)| library::genre_pattern(gi, Part::Hook, 9, 4, 1) != library::genre_pattern(gi, Part::Hook, 9, 4, 2));
    assert!(differs);
}

#[test]
fn midi_files_round_trip() {
    let gi = library::find("Deep house").unwrap();
    let notes = library::genre_pattern(gi, Part::Chords, 2, 4, 3);
    let b = library::genre_smf(gi, Part::Chords, 2, 4, 3);
    assert_eq!(midi::parse_header(&b), Some((0, 1, midi::PPQ)));
    let back = midi::parse_notes(&b).unwrap();
    assert_eq!(back.len(), notes.len());
    for (x, y) in notes.iter().zip(&back) {
        assert_eq!((midi::tick(x.beat), x.key), (y.0, y.3));
        assert_eq!(y.2, Part::Chords.channel());
    }
    let pack = library::genre_pack_smf(gi, 2, 4, 3);
    assert_eq!(midi::parse_header(&pack), Some((1, 4, midi::PPQ)));
    let all = midi::parse_notes(&pack).unwrap();
    assert_eq!(all.iter().filter(|n| n.2 == 1).count(), library::genre_pattern(gi, Part::Bass, 2, 4, 3).len());
    let dir = std::env::temp_dir().join("keystone_midi_test.mid");
    library::write_genre_file(&dir, gi, Part::Bass, 2, 4, 3).unwrap();
    assert!(std::fs::read(&dir).unwrap().starts_with(b"MThd"));
    let _ = std::fs::remove_file(&dir);
    let m = library::to_model_notes(&notes, 1001);
    assert_eq!(m.len(), notes.len());
    assert!((m[0].step - notes[0].beat as f32 * 4.0).abs() < 1e-4);
}

#[test]
fn teach_roman_names_pocket_and_hook_pick() {
    let k = Key::new(9, theory::MIN);
    let am = theory::diatonic(&k, 0, Build::Thirds, 3);
    assert_eq!(theory::teach(&k, Some(&am), 64), (Some(5), theory::NoteRole::ChordTone));
    assert_eq!(theory::teach(&k, Some(&am), 62), (Some(4), theory::NoteRole::Tension));
    assert_eq!(theory::teach(&k, Some(&am), 63).1, theory::NoteRole::Outside);
    let c = Key::new(0, theory::MAJ);
    let romans: Vec<String> = (0..7).map(|d| theory::roman(&c, &theory::diatonic(&c, d, Build::Thirds, 3)).unwrap()).collect();
    assert_eq!(romans, ["I", "ii", "iii", "IV", "V", "vi", "vii°"]);
    assert_eq!(theory::name_notes(&[57, 60, 64]), Some((9, crate::chords::Quality::Min)));
    let mut gap = Plan::default();
    gap.build(&vals(&[(idx::GEN, 2.0), (idx::BASS_STYLE, styles::bass::DRIVE_8THS as f32), (idx::KICK_MODE, 2.0)]), &PlanInput::default());
    assert_eq!(plan::pocket(&gap, 0x1111), 0.0);
    let mut free = Plan::default();
    free.build(&vals(&[(idx::GEN, 2.0), (idx::BASS_STYLE, styles::bass::DRIVE_8THS as f32), (idx::KICK_MODE, 1.0)]), &PlanInput::default());
    assert!(plan::pocket(&free, 0x1111) > 0.3);
    let v = vals(&[(idx::GEN, 3.0), (idx::SEED, 10.0)]);
    let (seed, parts, total) = plan::best_hook(&v, &PlanInput::default(), 8);
    assert!((10..18).contains(&seed) && total > 0.0 && parts.iter().all(|x| (0.0..=1.0).contains(x)));
}
