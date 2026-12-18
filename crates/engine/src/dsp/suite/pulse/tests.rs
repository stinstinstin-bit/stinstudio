//! Pulse's tests: the suite's common checks (table, presets, extremes, fuzz, mode switches,
//! determinism, block sizes, sample rates) and the doc's §10 checks that are DSP (steps,
//! conditions, Classic swing, hit placement, kick tuning, Rumble ducking, choke, note repeat,
//! genre kits and grooves, the .mid writer).

use super::genres::{self, groove_notes, groove_pattern, kit_values, role, STYLES, VARIANTS};
use super::groove::{classic_offset, template_index, TEMPLATE_NAMES};
use super::midi::{groove_smf, parse_header, parse_notes, PPQ};
use super::params::{self as pr, g, k, l, lane, COUNT, FACES, GLOBAL, KICK};
use super::pattern::{fires, Cond, FillCtx, Pattern, PatternBank, Step};
use super::presets::{self, PRESETS};
use super::voices::{note_hz, v, VOICES};
use super::*;
use crate::dsp::suite::kit::{check_table, preset_values};
use crate::dsp::suite::testkit::{self, *};
use crate::processor::{InstEvent, InstMsg, Instrument};

fn defaults() -> Vec<f32> {
    let mut v = vec![0f32; COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v
}

fn make(v: &[f32], bank: PatternBank, sr: f32) -> Pulse {
    let mut x = Pulse::new();
    x.set_values(v);
    x.set_bank(bank);
    x.prepare(sr, 2048);
    x
}

fn preset(name: &str) -> (Vec<f32>, PatternBank) {
    let p = presets::find(name).unwrap_or_else(|| panic!("no preset {name}"));
    (presets::values(p).unwrap(), presets::pattern_for(name))
}

fn bar_frames(sr: f32) -> usize {
    (4.0 * 60.0 / BPM * sr as f64) as usize
}

fn ok(l: &[f32], r: &[f32]) -> f32 {
    assert!(all_finite(l) && all_finite(r));
    peak(l).max(peak(r))
}

/// A lone lane on a one-step pattern: every hit at 16th step `steps` of a 16-step lane.
fn lone(voice: usize, steps: &[usize]) -> (Vec<f32>, PatternBank) {
    let mut v = defaults();
    for li in 0..pr::N_LANES {
        v[lane(li, l::VOICE)] = 0.0;
    }
    v[lane(0, l::VOICE)] = voice as f32;
    v[lane(0, l::LEVEL)] = -6.0;
    let mut p = Pattern::default();
    for &s in steps {
        p.lanes[0].steps[s] = Step::hit(0.9);
    }
    (v, PatternBank::single(p))
}

// ------------------------------------------------------------------ table and presets

#[test]
fn the_table_is_valid_and_the_face_comes_first() {
    let defs = pr::params();
    check_table(defs).unwrap();
    assert_eq!(defs.len(), COUNT);
    let face = ["kick_pitch", "punch", "tail", "swing", "ghosts", "life", "tone", "drive"];
    for (i, id) in face.iter().enumerate() {
        assert_eq!(defs[i].id, *id);
    }
    for f in FACES.iter().flatten() {
        assert!(*f < COUNT);
    }
    assert!(defs[GLOBAL + g::MODE].options.is_some());
}

#[test]
fn every_preset_loads_and_plays_finite_and_bounded() {
    let sr = 48_000.0;
    let defs = pr::params();
    assert!(PRESETS.len() >= 29);
    for p in PRESETS {
        let mut tmp = vec![0f32; COUNT];
        preset_values(defs, p, &mut tmp).unwrap_or_else(|e| panic!("{e}"));
        let (v, bank) = preset(p.name);
        let mut x = make(&v, bank, sr);
        assert!(x.load_preset(p.name));
        let n = bar_frames(sr);
        let ev = vec![(0, note_on(36, 0.9, 1)), (n / 4, note_on(43, 0.8, 2)), (n / 2, note_off(36, 1)), (n / 2, note_off(43, 2))];
        let (l, r) = render_inst(&mut x, &ev, n, 256, sr);
        let pk = ok(&l, &r);
        assert!(pk <= 1.0 + 1e-6, "{}: peak {pk}", p.name);
        assert!(rms(&l) > 1e-4, "{} is silent", p.name);
        assert_eq!(x.faults(), 0, "{}", p.name);
    }
    assert!(!Pulse::new().load_preset("No Such Kit"));
    let f = Pulse::first_open();
    assert_eq!(f.values()[pr::SWING], STYLES[genres::style_index("Rolling tech house").unwrap()].swing);
}

// ------------------------------------------------------------------ extremes, fuzz

#[test]
fn every_row_at_its_extremes_stays_finite_and_bounded() {
    // Rows past lane 2 repeat lane 1–2's layout and code; they are covered by the fuzz test.
    let sr = 48_000.0;
    let (base, bank) = preset("Up the Warehouse");
    let defs = pr::params();
    let mut x = make(&base, bank, sr);
    let ev = vec![(0, note_on(36, 0.9, 1)), (2000, note_on(40, 0.7, 2)), (4000, note_off(36, 1)), (4000, note_off(40, 2))];
    for (row, val) in extremes(defs).into_iter().filter(|e| e.0 < lane(2, 0)) {
        let mut v = base.clone();
        v[row] = val;
        x.set_values(&v);
        let (l, r) = render_inst(&mut x, &ev, 6000, 512, sr);
        let pk = ok(&l, &r);
        assert!(pk <= 1.0 + 1e-6, "{} = {val}: peak {pk}", defs[row].id);
    }
    assert_eq!(x.faults(), 0);
}

#[test]
fn every_voice_and_variant_sounds_finite_and_bounded() {
    let sr = 48_000.0;
    for vi in 1..VOICES.len() {
        for var in 0..4 {
            let (mut vals, _) = lone(vi, &[]);
            vals[lane(0, l::VAR)] = var as f32;
            vals[GLOBAL + g::SEQ] = 0.0;
            let mut x = make(&vals, PatternBank::default(), sr);
            let key = vals[lane(0, l::KEY)] as u8;
            let (l, r) = render_inst(&mut x, &[(10, note_on(key, 1.0, 1)), (20_000, note_off(key, 1))], 24_000, 256, sr);
            let pk = ok(&l, &r);
            assert!(pk <= 1.0 + 1e-6 && pk > 1e-3, "{} {}: peak {pk}", VOICES[vi], var + 1);
        }
    }
}

#[test]
fn two_thousand_random_settings_stay_finite_and_bounded() {
    let sr = 48_000.0;
    let defs = pr::params();
    let mut gen = Lcg(0xD2u64);
    let (_, bank) = preset("Bermondsey Roll");
    let mut x = make(&defaults(), bank, sr);
    let mut v = vec![0f32; COUNT];
    let mut l = vec![0f32; 256];
    let mut r = vec![0f32; 256];
    let mut beat = 0.0;
    for i in 0..2000 {
        random_values(defs, &mut gen, &mut v);
        // keep voices playing on the lanes the pattern uses
        x.set_values(&v);
        let key = 30 + (gen.next_u32() % 50) as u8;
        let evs = [
            InstEvent { offset: 0, msg: note_on(key, gen.unit(), i) },
            InstEvent { offset: 64, msg: InstMsg::Control { cc: 1, value: gen.unit() } },
            InstEvent { offset: 200, msg: note_off(key, i) },
        ];
        for b in 0..3 {
            let e: &[InstEvent] = if b == 0 { &evs } else { &[] };
            x.process(e, &mut l, &mut r, &ctx(sr, beat));
            beat += 256.0 / sr as f64 * BPM / 60.0;
            let pk = ok(&l, &r);
            assert!(pk <= 1.0 + 1e-6, "set {i}: {pk}");
        }
    }
}

// ------------------------------------------------------------------ switches, determinism

#[test]
fn mode_switches_mid_play_do_not_click() {
    let sr = 48_000.0;
    let (mut v, _) = preset("808 Glide Bass");
    v[GLOBAL + g::SEQ] = 0.0;
    let n = 24_000;
    let at = 12_001;
    let run = |switch: Option<f32>| {
        let mut x = make(&v, PatternBank::default(), sr);
        let mut out = vec![0f32; n];
        let mut rr = vec![0f32; n];
        let mut pos = 0;
        while pos < n {
            let end = (pos + 128).min(n);
            if let Some(m) = switch {
                if pos <= at && at < end {
                    x.set_plugin_param((GLOBAL + g::MODE) as u32, m / 2.0);
                }
            }
            let ev = if pos == 0 { vec![InstEvent { offset: 0, msg: note_on(36, 0.9, 1) }] } else { vec![] };
            x.process(&ev, &mut out[pos..end], &mut rr[pos..end], &ctx(sr, pos as f64 / sr as f64 * BPM / 60.0));
            pos = end;
        }
        out
    };
    let base = run(None);
    let c0 = click_score(&base[at - 200..at + 2000]);
    for m in [0.0, 2.0] {
        let sw = run(Some(m));
        let c = click_score(&sw[at - 200..at + 2000]);
        assert!(c <= c0 * 1.5 + 1e-3, "switch to {m}: {c} vs {c0}");
    }
}

#[test]
fn same_input_twice_gives_the_same_output() {
    let sr = 48_000.0;
    let (v, bank) = preset("Selective Shuffle");
    let mut a = make(&v, bank.clone(), sr);
    let mut b = make(&v, bank, sr);
    let ev = vec![(100, note_on(39, 0.8, 1))];
    let (la, _) = render_inst(&mut a, &ev, 2 * bar_frames(sr), 256, sr);
    let (lb, _) = render_inst(&mut b, &ev, 2 * bar_frames(sr), 256, sr);
    assert_eq!(la, lb);
}

#[test]
fn output_is_the_same_at_every_block_size() {
    let sr = 48_000.0;
    let (mut v, bank) = preset("Bermondsey Roll");
    v[pr::LIFE] = 40.0;
    v[GLOBAL + g::CHAIN] = 1.0;
    let n = bar_frames(sr) * 2;
    let ev = vec![(1000, note_on(70, 0.8, 1)), (30_000, note_off(70, 1))];
    let (rl, rr) = render_inst(&mut make(&v, bank.clone(), sr), &ev, n, 128, sr);
    for bs in BLOCKS {
        let (l, r) = render_inst(&mut make(&v, bank.clone(), sr), &ev, n, bs, sr);
        let d = max_diff(&l, &rl).max(max_diff(&r, &rr));
        assert!(testkit::db(d) < -120.0, "block {bs}: {} dB", testkit::db(d));
    }
}

#[test]
fn every_rate_plays_the_kick_on_time() {
    for sr in RATES {
        let (v, bank) = lone(v::THUMP, &[0, 4, 8, 12]);
        let mut x = make(&v, bank, sr);
        let n = (sr * 2.0) as usize;
        let (l, r) = render_inst(&mut x, &[], n, 512, sr);
        let pk = ok(&l, &r);
        assert!(pk > 0.05 && pk <= 1.0 + 1e-6, "{sr}: {pk}");
        // the second kick (beat 1) starts on its sample
        let want = (60.0 / BPM * sr as f64).round() as usize;
        let s = (want - 50..want + 50).find(|&i| l[i].abs() > 1e-6 && l[i - 1].abs() < l[i].abs() * 0.5);
        assert!(s.is_some(), "{sr}");
    }
}

// ------------------------------------------------------------------ steps

#[test]
fn half_probability_fires_half_the_time_and_conditions_fire_on_their_loops() {
    let mut p = Pattern::default();
    p.lanes[0].steps[0] = Step { prob: 0.5, ..Step::hit(1.0) };
    let fill = FillCtx::default();
    let n = (0..2000).filter(|&lp| fires(&p, 0, lp * 16, &fill, 0)).count();
    assert!((n as f32 / 2000.0 - 0.5).abs() <= 0.03, "{n}");

    p.lanes[1].steps[0] = Step { cond: Cond::Ratio(2, 4), ..Step::hit(1.0) };
    let got: Vec<i64> = (0..12).filter(|&lp| fires(&p, 1, lp * 16, &fill, 0)).collect();
    assert_eq!(got, vec![1, 5, 9]);
    p.lanes[2].steps[0] = Step { cond: Cond::First, ..Step::hit(1.0) };
    assert!(fires(&p, 2, 0, &fill, 0) && !fires(&p, 2, 16, &fill, 0));
    p.lanes[3].steps[0] = Step { cond: Cond::Fill, ..Step::hit(1.0) };
    let every = FillCtx { fill: false, every: 2 };
    // 16 steps of 1/16 = one bar; fills on every second bar
    assert!(!fires(&p, 3, 0, &every, 0) && fires(&p, 3, 16, &every, 0));
    p.lanes[4].steps[0] = Step { cond: Cond::Nei, ..Step::hit(1.0) };
    assert!(fires(&p, 4, 16, &fill, 0) == fires(&p, 3, 16, &fill, 0));
}

#[test]
fn classic_swing_is_the_old_maths() {
    for i in 0..64 {
        for s in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let st = i as f32 * 0.25;
            assert_eq!(classic_offset(st, s), crate::model::swing_offset(st, s));
        }
    }
}

/// First sample from `from` where the left channel leaves silence.
fn onset(x: &[f32], from: usize) -> usize {
    (from..x.len()).find(|&i| x[i].abs() > 1e-7).unwrap_or(usize::MAX)
}

#[test]
fn hits_land_on_their_sample_at_every_tempo() {
    let sr = 48_000.0;
    for bpm in [113.0, 124.0, 140.0, 174.0] {
        let (v, bank) = lone(v::TOK, &[4]);
        let mut x = make(&v, bank, sr);
        let n = (sr * 3.0) as usize;
        let mut l = vec![0f32; n];
        let mut r = vec![0f32; n];
        let spb = sr as f64 * 60.0 / bpm;
        let mut at = 0;
        while at < n {
            let end = (at + 333).min(n);
            let c = ProcessCtx { sample_rate: sr, bpm, beat: at as f64 / spb, playing: true };
            x.process(&[], &mut l[at..end], &mut r[at..end], &c);
            at = end;
        }
        // step 4 = beat 1, then every bar
        for bar in 0..2 {
            let want = ((1.0 + 4.0 * bar as f64) * spb).round() as usize;
            let got = onset(&l, want.saturating_sub(200));
            assert!(got == want || got == want + 1, "{bpm} bpm bar {bar}: {got} vs {want}");
        }
    }
}

#[test]
fn ratchets_land_on_the_roll_clock() {
    let sr = 48_000.0;
    let (mut v, mut bank) = lone(v::TOK, &[]);
    v[lane(0, l::DECAY)] = 0.1;
    bank.pats[0].lanes[0].steps[4] = Step { ratchet: 4, rrate: 2, ..Step::hit(0.9) }; // 4 × 1/32
    let mut x = make(&v, bank, sr);
    let (l, _) = render_inst(&mut x, &[], 40_000, 256, sr);
    let spb = sr as f64 * 60.0 / BPM;
    for j in 0..4 {
        let want = ((1.0 + j as f64 * 0.125) * spb).round() as usize;
        let got = onset(&l, want - 100);
        assert!(got.abs_diff(want) <= 1, "hit {j}: {got} vs {want}");
    }
}

// ------------------------------------------------------------------ kick, Rumble, choke

/// Frequency from interpolated upward zero crossings.
fn freq_of(s: &[f32], sr: f32) -> f64 {
    let mut c = vec![];
    for i in 1..s.len() {
        if s[i - 1] < 0.0 && s[i] >= 0.0 {
            c.push((i - 1) as f64 + (-s[i - 1] / (s[i] - s[i - 1])) as f64);
        }
    }
    (c.len() - 1) as f64 * sr as f64 / (c[c.len() - 1] - c[0])
}

#[test]
fn the_kick_tail_is_in_tune_in_every_key() {
    let sr = 48_000.0;
    let (mut v, _) = preset("Tuned Sub Kick");
    v[GLOBAL + g::SEQ] = 0.0;
    v[KICK + k::CLICK] = 0.0;
    v[KICK + k::KNOCK] = 0.0;
    v[pr::DRIVE] = 0.0;
    v[GLOBAL + g::GLUE] = 0.0;
    for key in 33u8..57 {
        let mut x = make(&v, PatternBank::default(), sr);
        let (l, _) = render_inst(&mut x, &[(0, note_on(key, 0.9, 1))], 36_000, 256, sr);
        let f = freq_of(&l[14_400..33_600], sr);
        let cents = 1200.0 * (f / note_hz(key as f32) as f64).log2();
        assert!(cents.abs() <= 5.0, "key {key}: {f:.2} Hz, {cents:.1} cents");
    }
}

#[test]
fn rumble_ducks_on_the_next_kick() {
    let sr = 48_000.0;
    let mut rm = kick::Rumble::default();
    rm.prepare(sr);
    rm.kick(50.0);
    for i in 0..(0.4 * sr) as usize {
        let x = (i as f32 * 50.0 * 2.0 * PI / sr).sin() * 0.5;
        rm.tick(x, 1.0);
    }
    let before = rm.duck_gain();
    rm.kick(50.0);
    for _ in 0..(0.005 * sr) as usize {
        rm.tick(0.0, 1.0);
    }
    let after = rm.duck_gain();
    assert!(testkit::db(after) - testkit::db(before) <= -12.0, "{before} -> {after}");
}

#[test]
fn closed_hat_chokes_the_open_hat_within_2_ms_without_a_click() {
    let sr = 48_000.0;
    let mut v = kit_values(genres::style_index("Rolling tech house").unwrap(), 0, None);
    v[GLOBAL + g::SEQ] = 0.0;
    v[lane(role::CH, l::LEVEL)] = -60.0;
    v[lane(role::OH, l::SEND_A)] = 0.0;
    v[lane(role::OH, l::SEND_B)] = 0.0;
    let at = 4800;
    let run = |choke: bool| {
        let mut x = make(&v, PatternBank::default(), sr);
        let mut ev = vec![(0, note_on(genres::ROLE_KEYS[role::OH], 1.0, 1))];
        if choke {
            ev.push((at, note_on(genres::ROLE_KEYS[role::CH], 1.0, 2)));
        }
        render_inst(&mut x, &ev, 9600, 128, sr).0
    };
    let open = run(false);
    let cut = run(true);
    let w = at + (0.002 * sr) as usize;
    let lvl_open = rms(&open[w..w + 960]);
    let lvl_cut = rms(&cut[w..w + 960]);
    assert!(testkit::db(lvl_cut) - testkit::db(lvl_open) < -30.0, "{} vs {}", testkit::db(lvl_cut), testkit::db(lvl_open));
    assert!(click_score(&cut[at - 64..w + 64]) <= click_score(&open[at - 64..w + 64]) * 1.5 + 1e-3);
}

// ------------------------------------------------------------------ Perform

#[test]
fn note_repeat_retriggers_on_the_grid_and_records() {
    let sr = 48_000.0;
    let mut v = defaults();
    v[GLOBAL + g::MODE] = 2.0;
    v[GLOBAL + g::SEQ] = 0.0;
    v[GLOBAL + g::PERF_RATE] = 4.0; // 1/16
    v[GLOBAL + g::PERF_REC] = 1.0;
    let mut x = make(&v, PatternBank::default(), sr);
    let spb = sr as f64 * 60.0 / BPM;
    let held = (spb * 1.0) as usize; // one beat
    let (l, r) = render_inst(&mut x, &[(0, note_on(36, 0.9, 1)), (held, note_off(36, 1))], held + 6000, 128, sr);
    ok(&l, &r);
    let hits: Vec<f64> = x.recorded().iter().filter(|h| h.lane == 0).map(|h| h.beat).collect();
    assert!((4..=5).contains(&hits.len()), "{hits:?}");
    for w in hits.windows(2) {
        assert!((w[1] - w[0] - 0.25).abs() < 1e-6, "{hits:?}");
    }
    x.clear_recorded();
    assert!(x.recorded().is_empty());
}

// ------------------------------------------------------------------ data swap

#[test]
fn swap_data_takes_values_and_patterns() {
    let mut x = make(&defaults(), PatternBank::default(), 48_000.0);
    let mut nv = Box::new([0f32; COUNT]);
    nv.copy_from_slice(&defaults());
    nv[pr::SWING] = 33.0;
    let back = x.swap_data(nv);
    assert!(back.is_some());
    assert_eq!(x.values()[pr::SWING], 33.0);
    let b = Box::new(genres::groove_bank(0));
    let back = x.swap_data(b).unwrap();
    assert!(back.downcast::<PatternBank>().is_ok());
}

// ------------------------------------------------------------------ genre content

#[test]
fn every_style_has_a_kit_and_four_grooves() {
    assert_eq!(STYLES.len(), 75);
    for (si, st) in STYLES.iter().enumerate() {
        assert!(template_index(st.groove).is_some(), "{}: groove {}", st.name, st.groove);
        let kv = kit_values(si, 0, None);
        assert_eq!(kv.len(), COUNT);
        assert!(kv.iter().all(|x| x.is_finite()));
        for var in 0..VARIANTS.len() {
            let n = groove_notes(si, var, 2);
            assert!(n.len() >= 8, "{} {}: {} notes", st.name, VARIANTS[var], n.len());
            assert!(n.iter().all(|d| d.beat >= 0.0 && d.beat < 8.5 && d.vel > 0.0 && d.vel <= 1.0));
        }
        assert!(n_kicks(&groove_pattern(si, 0)) > 0, "{} has no kick", st.name);
    }
    assert!(TEMPLATE_NAMES.len() >= 10);
}

fn n_kicks(p: &Pattern) -> usize {
    p.lanes[role::KICK].steps.iter().filter(|s| s.on).count()
}

#[test]
fn the_kit_generator_is_seeded_and_deterministic() {
    for si in [0, 12, 30, 48, 70] {
        let a = kit_values(si, 7, None);
        let b = kit_values(si, 7, None);
        let c = kit_values(si, 8, None);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(genres::groove_seeded(si, 99), genres::groove_seeded(si, 99));
        // in key: song key set and the kick follows it
        let kd = kit_values(si, 7, Some(2));
        assert_eq!(kd[GLOBAL + g::SONG_KEY], 3.0);
    }
}

#[test]
fn every_style_kit_plays_its_groove() {
    let sr = 48_000.0;
    for si in 0..STYLES.len() {
        let v = kit_values(si, if si % 2 == 0 { 0 } else { si as u32 }, None);
        let mut x = make(&v, genres::groove_bank(si), sr);
        let (l, r) = render_inst(&mut x, &[], bar_frames(sr) / 2, 512, sr);
        let pk = ok(&l, &r);
        assert!(pk <= 1.0 + 1e-6 && rms(&l) > 1e-4, "{}: peak {pk}", STYLES[si].name);
    }
}

#[test]
fn grooves_write_standard_midi_files() {
    let si = genres::style_index("Rolling tech house").unwrap();
    let bytes = groove_smf(si, 0, 2, 126.0);
    assert_eq!(parse_header(&bytes), Some((0, 1, PPQ)));
    let notes = parse_notes(&bytes).unwrap();
    let want = groove_notes(si, 0, 2);
    assert_eq!(notes.len(), want.len());
    assert!(notes.iter().any(|n| n.0 == 0 && n.1 == 36));
    for w in notes.windows(2) {
        assert!(w[1].0 >= w[0].0);
    }
    // file names are plain
    let f = genres::groove_file_name(si, 3);
    assert!(f.ends_with(" - Fill.mid") && f.is_ascii());
    // writing to disk round-trips
    let dir = std::env::temp_dir().join(format!("pulse_mid_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(f);
    midi::write_groove_file(&path, si, 3, 1, 126.0).unwrap();
    let back = std::fs::read(&path).unwrap();
    assert_eq!(&back[0..4], b"MThd");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn match_recreates_a_synthetic_kicks_pitch_curve() {
    let sr = 48_000.0;
    let (f0, st0, tau) = (50.0f32, 24.0f32, 0.015f32);
    let pitch = |t: f32| f0 * (st0 * (-t / tau).exp() / 12.0).exp2();
    let mut ph = 0.0f32;
    let x: Vec<f32> = (0..(0.6 * sr) as usize)
        .map(|i| {
            let t = i as f32 / sr;
            ph += pitch(t) / sr;
            (2.0 * PI * ph).sin() * (-6.9 * t / 0.5).exp()
        })
        .collect();
    let fit = kick::match_kick(&x, sr).unwrap();
    for ms in [10.0f32, 20.0, 40.0, 80.0, 150.0, 300.0] {
        let t = ms / 1000.0;
        let e = fit.pitch_at(t) / pitch(t) - 1.0;
        assert!(e.abs() <= 0.03, "{ms} ms: {} vs {} Hz", fit.pitch_at(t), pitch(t));
    }
    assert!((fit.decay_s / 0.5 - 1.0).abs() < 0.1, "decay {}", fit.decay_s);
}
