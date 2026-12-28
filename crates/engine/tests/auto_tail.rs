//! The automatic export tail (`RenderTail::Decay`): the file runs on after the end just as long
//! as the last reverb or delay is audible, and no built-in effect — Patina's record noise, a
//! never-ending delay — keeps it rendering past the limit or longer than its sound.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wave_engine::catalog::{load_preset, new_fx, presets};
use wave_engine::*;

const SR: u32 = 48000;

/// Every built-in effect. The `match` stops compiling when a kind is added, so a new effect
/// gets this check too.
fn builtin_kinds() -> Vec<FxKind> {
    use FxKind::*;
    let all = [
        Eq, Comp, Sat, Delay, Reverb, Limit, Fet, Deess, Tune, Denoise, Voice, Rider, Half, Warp, Pump, Chorus, Phaser, Gate, Filter,
        Stereo, Analyzer, Multiband, Enhance, Patina, Bloom, Master, Chords, Vocoder, Build, Forge, Expanse, Lens, Contour, Grip, Carve, Crest,
        Keystone, Gyre, Lyric, Grove, Rack,
    ];
    for k in all {
        match k {
            Eq | Comp | Sat | Delay | Reverb | Limit | Fet | Deess | Tune | Denoise | Voice | Rider | Half | Warp | Pump | Chorus
            | Phaser | Gate | Filter | Stereo | Analyzer | Multiband | Enhance | Patina | Bloom | Master | Chords | Vocoder | Build | Forge
            | Expanse | Lens | Contour | Grip | Carve | Crest | Keystone | Gyre | Lyric | Grove | Rack | Plugin => {}
        }
    }
    all.to_vec()
}

/// A project with a 1 s tone on track 2 (song end at 2 beats = 1 s at 120 BPM) and no effects.
fn tone(tag: &str) -> (Arc<Engine>, u64) {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = std::env::temp_dir().join(format!("wave-autotail-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("tone.wav");
    let x: Vec<f32> = (0..SR as usize)
        .flat_map(|i| {
            let s = 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / SR as f32).sin();
            [s, s]
        })
        .collect();
    sources::write_wav(&wav, &x, SR).unwrap();
    e.import_audio(std::slice::from_ref(&wav), Some((2, 0.0))).unwrap();
    let ins = e.project().tracks[2].insert;
    (e, ins)
}

/// The automatic tail of the whole song, seconds, and whether it stopped at its limit.
fn auto_tail(e: &Engine) -> (f64, bool) {
    let end = e.project().song_end();
    let (out, r) = e
        .render_bounce_report(None, None, 0.0, end, RenderTail::Decay { max: AUTO_TAIL_MAX_S }, SR, &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    assert!(out.iter().all(|v| v.is_finite()));
    (out.len() as f64 / 2.0 / f64::from(SR) - r.play_s, r.limited)
}

fn auto_tail_s(e: &Engine) -> f64 {
    auto_tail(e).0
}

#[test]
fn a_dry_song_ends_where_its_sound_ends() {
    let (e, _) = tone("dry");
    let t = auto_tail_s(&e);
    assert!(t.abs() < 0.05, "dry tail {t}");
}

#[test]
fn a_reverb_keeps_its_tail_and_the_file_ends_on_its_last_audible_sample() {
    let (e, ins) = tone("verb");
    let id = e.project().next_id;
    let mut f = new_fx(id, FxKind::Reverb, 120.0);
    f.params.insert("mix".into(), 50.0);
    f.params.insert("size".into(), 2.0);
    e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    let (t, limited) = auto_tail(&e);
    assert!(t > 0.3 && !limited, "reverb tail {t}");
}

#[test]
fn a_delay_that_never_dies_out_stops_at_the_limit() {
    let (e, ins) = tone("forever");
    let id = e.project().next_id;
    let mut f = new_fx(id, FxKind::Delay, 120.0);
    f.params.insert("fb".into(), 100.0);
    f.params.insert("mix".into(), 100.0);
    e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    let (t, limited) = auto_tail(&e);
    assert!(limited && t <= AUTO_TAIL_MAX_S + 0.01, "tail {t}");
}

/// Every preset of every built-in effect (Patina's vinyl, tape and hum among them) on the tone:
/// the tail ends on silence, short of the limit, except for the effects whose sound is a tail
/// (reverb, delay, Bloom's feedback network, Grove's swell and shimmer) — and even those stop at the limit.
#[test]
fn no_built_in_effect_keeps_the_export_running() {
    let mut report = vec![];
    for kind in builtin_kinds() {
        let n = presets(kind).len().max(1);
        for i in 0..n {
            let (e, ins) = tone(&format!("{kind:?}-{i}"));
            let id = e.project().next_id;
            let mut f = new_fx(id, kind, 120.0);
            let name = if presets(kind).is_empty() {
                "default".to_string()
            } else {
                assert!(load_preset(&mut f, i, 120.0));
                presets(kind)[i].name.to_string()
            };
            e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
            let t = auto_tail_s(&e);
            assert!(t <= AUTO_TAIL_MAX_S + 0.01, "{kind:?} '{name}': tail {t} past the limit");
            let tail_fx = matches!(kind, FxKind::Reverb | FxKind::Delay | FxKind::Bloom | FxKind::Expanse | FxKind::Grove);
            if !tail_fx {
                // a few seconds at most: Patina's 'Rozmarzony pad' (noise into Wobble and Drive)
                // rings at about -89.5 dBFS for 4.4 s on Linux (0.2 s on Windows, float rounding),
                // just above the -90 dB floor; it dies away, it never keeps an export running
                assert!(t < 6.0, "{kind:?} '{name}': {t:.2} s of tail after a dry tone");
            }
            report.push(format!("{kind:?} '{name}': {t:.2} s"));
        }
    }
    println!("{}", report.join("\n"));
}

/// Two fully wet 4 s delays in series: nothing is heard for 8 s after the song's last sound,
/// then the echo comes. The tail waits for it (the silence that ends it grows with the delays).
#[test]
fn an_echo_after_a_long_silence_of_chained_delays_is_kept() {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    p.bpm = 60.0;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = std::env::temp_dir().join(format!("wave-autotail-chain-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("tone.wav");
    let x: Vec<f32> = (0..SR as usize)
        .flat_map(|i| {
            let s = 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / SR as f32).sin();
            [s, s]
        })
        .collect();
    sources::write_wav(&wav, &x, SR).unwrap();
    e.import_audio(std::slice::from_ref(&wav), Some((2, 0.0))).unwrap();
    let ins = e.project().tracks[2].insert;
    for k in 0..2 {
        let mut f = new_fx(e.project().next_id + k, FxKind::Delay, 60.0);
        for (key, v) in [("sync", 0.0), ("beats", 4.0), ("model", 0.0), ("fb", 0.0), ("mix", 100.0), ("dry", 0.0)] {
            f.params.insert(key.into(), v);
        }
        e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    }
    // the song is the 1 s tone (beat 0..1); the echo arrives 8 s later
    let (out, r) = e
        .render_bounce_report(None, None, 0.0, 1.0, RenderTail::Decay { max: AUTO_TAIL_MAX_S }, SR, &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    let tail = out.len() as f64 / 2.0 / f64::from(SR) - r.play_s;
    assert!(tail > 8.0, "the echo 8 s later is cut: tail {tail:.2} s");
    let echo = &out[(8.5 * SR as f64) as usize * 2..(9.0 * SR as f64) as usize * 2];
    assert!(echo.iter().any(|x| x.abs() > 0.05), "the echo is in the file");
}

/// The auto tail of the whole song with the frames the render went through (seconds after
/// the song's end), besides the kept tail and the limit flag.
fn auto_tail_rendered(e: &Engine) -> (f64, bool, f64) {
    let end = e.project().song_end();
    let mut rendered = 0usize;
    let (out, r) = e
        .render_bounce_report(None, None, 0.0, end, RenderTail::Decay { max: AUTO_TAIL_MAX_S }, SR, &AtomicBool::new(false), &mut |p| {
            if let RenderProgress::Rendering { done, .. } = p {
                rendered = rendered.max(done);
            }
        })
        .unwrap();
    (out.len() as f64 / 2.0 / f64::from(SR) - r.play_s, r.limited, rendered as f64 / f64::from(SR) - r.play_s)
}

/// Seven short delays: their echoes die out in moments. The closing silence the render waits
/// for is capped, so the export neither renders half a minute of silence nor calls a tail
/// that ended long before the limit "cut".
#[test]
fn many_delays_end_on_their_last_echo_without_rendering_the_whole_limit() {
    let (e, ins) = tone("many-delays");
    for _ in 0..7 {
        let mut f = new_fx(e.project().next_id, FxKind::Delay, 120.0);
        for (key, v) in [("sync", 0.0), ("beats", 0.25), ("model", 0.0), ("fb", 20.0), ("mix", 50.0)] {
            f.params.insert(key.into(), v);
        }
        e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    }
    assert!(decay_hold_s(&e.project()) <= 12.5 + 1e-9, "the closing silence is capped");
    let (t, limited, rendered) = auto_tail_rendered(&e);
    println!("tail {t:.2} s, rendered {rendered:.2} s, limited {limited}");
    assert!(!limited, "a tail that ended after {t:.2} s is not cut at the limit");
    assert!(t > 0.1 && t < 5.0, "tail {t:.2} s");
    assert!(rendered < t + 13.5 && rendered < AUTO_TAIL_MAX_S, "rendered {rendered:.2} s after the end for a {t:.2} s tail");
}

/// A long reverb after three 2 s echoes falls below the floor a few seconds before the limit: it
/// is kept whole and not flagged as cut. Confirming its closing silence (12.5 s, for the three
/// delays) runs past the limit, but none of that silence is kept.
#[test]
fn a_long_reverb_that_ends_before_the_limit_is_not_flagged() {
    let (e, ins) = tone("long-verb");
    for _ in 0..3 {
        let mut f = new_fx(e.project().next_id, FxKind::Delay, 120.0);
        for (key, v) in [("sync", 0.0), ("beats", 4.0), ("model", 0.0), ("fb", 0.0), ("mix", 100.0), ("dry", 0.0)] {
            f.params.insert(key.into(), v);
        }
        e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    }
    let mut f = new_fx(e.project().next_id, FxKind::Reverb, 120.0);
    f.params.insert("mix".into(), 100.0);
    f.params.insert("size".into(), 20.0);
    e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    let (t, limited, rendered) = auto_tail_rendered(&e);
    println!("tail {t:.2} s, rendered {rendered:.2} s, limited {limited}");
    assert!(t > 24.0 && t < AUTO_TAIL_MAX_S, "tail {t:.2} s");
    assert!(t + decay_hold_s(&e.project()) > AUTO_TAIL_MAX_S, "the closing silence reaches past the limit");
    assert!(!limited, "the {t:.2} s tail ended before the limit");
    assert!(rendered > AUTO_TAIL_MAX_S, "the closing silence was confirmed past the limit");
}
