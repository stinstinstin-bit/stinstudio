//! Long-session soak: drives the realtime engine the way the audio callback does for many
//! simulated hours and reports where the output goes silent.
//!
//! Ignored by default (it takes minutes). Run in release:
//! `SOAK_HOURS=10 cargo test --release -p wave-engine --test soak_hours -- --ignored --nocapture`

use std::sync::Arc;

use wave_engine::*;

fn hours() -> f64 {
    std::env::var("SOAK_HOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(10.0)
}

fn project_with(clean: bool, rich: bool) -> Project {
    let mut p = Project::routed();
    if clean {
        for m in p.inserts.iter_mut() {
            m.fx.clear();
        }
    }
    let kick = p.channels.iter().find(|c| c.name == "Kick").unwrap().id;
    let hat = p.channels.iter().find(|c| c.name == "Hat").unwrap().id;
    let mut notes = Vec::new();
    for b in 0..4 {
        notes.push(Note::trigger(kick, b as f32 * 4.0, None));
        notes.push(Note::trigger(hat, b as f32 * 4.0 + 2.0, None));
    }
    if rich {
        let mut add = |name: &str, src: ChannelSrc, keys: &[(f32, f32, u8)]| {
            let id = p.alloc_id();
            p.channels.push(Channel::new(id, name, "#9b7cf8", src));
            for &(s, l, k) in keys {
                notes.push(Note::new(id, s, l, Some(k)));
            }
        };
        add("Bass", ChannelSrc::Synth { synth: poly::preset_state("Supersaw Hymn").unwrap() }, &[(0.0, 2.0, 48), (8.0, 2.0, 51)]);
        add("Pad", ChannelSrc::Synth { synth: poly::preset_state("Pad Warm").unwrap() }, &[(0.0, 15.0, 60)]);
        add("Box", ChannelSrc::MusicBox { music_box: Default::default() }, &[(4.0, 1.0, 72), (12.0, 1.0, 76)]);
        add("Res", ChannelSrc::Resonator { resonator: Default::default() }, &[(6.0, 1.0, 55)]);
    }
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    p.clips = (0..4)
        .map(|k| Clip {
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            id: 100 + k,
            track: 0,
            start: k as f64 * 4.0,
            len: 4.0,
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
        })
        .collect();
    p
}

/// mode 0: song loops continuously; 1: pattern mode; 2: song with a stop/start every ~10 min.
fn soak(sr: u32, block: usize, clean: bool, mode: u8) {
    soak_with(sr, block, clean, mode, false)
}

fn soak_with(sr: u32, block: usize, clean: bool, mode: u8, rich: bool) {
    let e = Engine::new(project_with(clean, rich), Arc::new(NoPlugins));
    let mut rt = e.create_rt(sr as f32, block);
    if rich {
        rt.set_instant_start(Some(0.7));
        e.set_transport(Some(true), None, None, None);
    }
    let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
    rt.process(&mut l, &mut r, None);
    match mode {
        1 => e.pattern_play(Some(1), 0.0, None).unwrap(),
        _ => e.play(0.0),
    }
    let total = (hours() * 3600.0 * sr as f64) as u64;
    let win = sr as u64 * 4; // 4 s windows: at least one full pattern pass at 120 BPM
    let (mut acc, mut wn, mut frames) = (0f64, 0u64, 0u64);
    let mut silent_since: Option<u64> = None;
    let restart = sr as u64 * 600;
    let t0 = std::time::Instant::now();
    while frames < total {
        if mode == 2 && frames > 0 && frames % restart < block as u64 {
            let _ = e.stop();
            for _ in 0..(sr as usize / block) {
                rt.process(&mut l, &mut r, None);
                frames += block as u64;
            }
            e.play(0.0);
        }
        rt.process(&mut l, &mut r, None);
        for (a, b) in l.iter().zip(r.iter()) {
            acc += (*a as f64).powi(2) + (*b as f64).powi(2);
        }
        wn += block as u64;
        frames += block as u64;
        if wn >= win {
            let rms = (acc / (2 * wn) as f64).sqrt();
            if rms < 1e-6 {
                if silent_since.is_none() {
                    silent_since = Some(frames);
                    eprintln!(
                        "sr {sr} block {block} clean {clean} mode {mode}: SILENT from {:.4} h (frame {frames}, 2^{:.3}) beat {}",
                        frames as f64 / sr as f64 / 3600.0,
                        (frames as f64).log2(),
                        e.shared().heard_beat()
                    );
                }
            } else if let Some(s) = silent_since.take() {
                eprintln!("  sound back at {:.4} h (silent since {s})", frames as f64 / sr as f64 / 3600.0);
            }
            acc = 0.0;
            wn = 0;
        }
    }
    eprintln!(
        "sr {sr} block {block} clean {clean} mode {mode}: done {:.2} h in {:.1} s, silent_since {silent_since:?}",
        frames as f64 / sr as f64 / 3600.0,
        t0.elapsed().as_secs_f64()
    );
    assert!(silent_since.is_none(), "output went silent");
}

#[test]
#[ignore]
fn soak_song_48k_512() {
    soak(48000, 512, false, 0);
}

#[test]
#[ignore]
fn soak_pattern_48k_512() {
    soak(48000, 512, false, 1);
}

#[test]
#[ignore]
fn soak_song_restarts_44k_128() {
    soak(44100, 128, false, 2);
}

#[test]
#[ignore]
fn soak_rich_pattern_48k_512() {
    soak_with(48000, 512, false, 1, true);
}

#[test]
#[ignore]
fn soak_rich_song_48k_256() {
    soak_with(48000, 256, false, 0, true);
}

#[test]
#[ignore]
fn soak_rich_song_restarts_48k_512() {
    soak_with(48000, 512, false, 2, true);
}

fn rms_of(rt: &mut Rt, frames: usize, block: usize) -> f64 {
    let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
    let (mut acc, mut n) = (0f64, 0usize);
    while n < frames {
        rt.process(&mut l, &mut r, None);
        acc += l.iter().chain(r.iter()).map(|x| (*x as f64).powi(2)).sum::<f64>();
        n += block;
    }
    (acc / (2 * n) as f64).sqrt()
}

#[test]
#[ignore]
fn reopen_keeps_sound() {
    for mode in 0..2u8 {
        let e = Engine::new(project_with(false, true), Arc::new(NoPlugins));
        let mut rt = e.create_rt(48000.0, 512);
        rt.set_instant_start(Some(0.7));
        let go = |e: &Engine| match mode {
            1 => e.pattern_play(Some(1), 0.0, None).unwrap(),
            _ => e.play(0.0),
        };
        go(&e);
        eprintln!("mode {mode} before reopen: {}", rms_of(&mut rt, 48000 * 8, 512));
        drop(rt);
        let mut rt = e.create_rt(48000.0, 512);
        rt.set_instant_start(Some(0.7));
        eprintln!("mode {mode} after reopen, idle: {}", rms_of(&mut rt, 48000, 512));
        go(&e);
        eprintln!("mode {mode} after reopen, played: {}", rms_of(&mut rt, 48000 * 8, 512));
    }
}
