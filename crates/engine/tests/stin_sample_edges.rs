//! StinStudio regression: a clip edge or loop end that falls exactly on a sample plays on that
//! sample, in the offline export and in live playback at every buffer size.
//!
//! Before the fix, an audio clip on beat 2 (beat 1.0, 22500 frames in at 128 BPM / 48 kHz)
//! lost its first sample in the export and at some buffer sizes (128, 512, 1024, 4096, 8192)
//! but not others, a one-beat loop ran one sample long at those sizes, so playback drifted
//! a sample per pass, and a pattern note on a beat played a sample early at some sizes: the
//! export did not match what you heard. The clip's audio is a ramp,
//! so the first value heard names the first source frame that played.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wave_engine::*;

fn ramp_engine(tag: &str, sr: u32) -> Arc<Engine> {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = std::env::temp_dir().join(format!("stin-probe-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("ramp.wav");
    let frames = sr as usize; // 1 s
    let mut x = Vec::with_capacity(frames * 2);
    for k in 0..frames {
        let v = 0.25 + 0.5 * k as f32 / frames as f32;
        x.push(v);
        x.push(v);
    }
    sources::write_wav(&wav, &x, sr).unwrap();
    e.import_audio(std::slice::from_ref(&wav), Some((1, 0.0))).unwrap();
    e
}

fn first_nonzero(x: &[f32]) -> Option<(usize, f32)> {
    x.iter().enumerate().find(|(_, v)| v.abs() > 1e-7).map(|(i, v)| (i, *v))
}

#[test]
fn a_clip_on_a_beat_starts_on_its_own_sample_in_every_export_rate() {
    for sr in [44100u32, 48000, 96000] {
        let e = ramp_engine(&format!("off{sr}"), sr);
        let mut c = e.project().clips[0].clone();
        c.start = 1.0;
        e.apply(&[Op::PutClips { clips: vec![c] }], false, None).unwrap();
        let x: Vec<f32> = e
            .render_export(None, 0.0, 2.0, RenderTail::Seconds(0.0), sr, &AtomicBool::new(false))
            .unwrap()
            .chunks(2)
            .map(|f| f[0])
            .collect();
        // the first sample at or after the clip's start (44.1 kHz puts it between samples)
        let exact = 60.0 / e.project().bpm * f64::from(sr);
        let want = (exact - 1e-6).ceil() as usize;
        assert_eq!(first_nonzero(&x).map(|f| f.0), Some(want), "export at {sr} Hz starts the clip on frame {want} ({exact})");
        if (exact - exact.round()).abs() < 1e-9 {
            assert!((x[want] - 0.25).abs() < 1e-5, "export at {sr} Hz starts with the file's first frame: {}", x[want]);
        }
    }
}

fn ramp_wav(tag: &str, sr: u32) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("stin-probe-w-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("ramp.wav");
    let frames = sr as usize;
    let mut x = Vec::with_capacity(frames * 2);
    for k in 0..frames {
        let v = 0.25 + 0.5 * k as f32 / frames as f32;
        x.push(v);
        x.push(v);
    }
    sources::write_wav(&wav, &x, sr).unwrap();
    wav
}

/// A sampler channel playing the ramp from a pattern note on `step` (120 BPM: step 4 is beat
/// 1.0, frame 24000; step 6 is beat 1.5, frame 36000).
fn sampler_engine(tag: &str, sr: u32, step: f32) -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[ramp_wav(tag, sr)], None).unwrap();
    let mut q = e.project();
    let ch = q.alloc_id();
    let pattern = Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes: vec![Note::new(ch, step, 1.0, Some(60))],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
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
        len: 8.0,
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
    let src = ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None };
    e.apply(
        &[
            Op::PutChannel { channel: Channel::new(ch, "A", "#e0a3da", src), index: None },
            Op::PutPattern { pattern },
            Op::PutClips { clips: vec![clip] },
        ],
        false,
        None,
    )
    .unwrap();
    e
}

fn live(e: &Engine, sr: u32, block: usize, from: f64, frames: usize) -> Vec<f32> {
    let mut rt = e.create_rt(sr as f32, block);
    let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
    for _ in 0..4 {
        rt.process(&mut l, &mut r, None);
    }
    e.play(from);
    let mut out = vec![];
    while out.len() < frames {
        rt.process(&mut l, &mut r, None);
        out.extend_from_slice(&l);
    }
    let _ = e.stop();
    out.truncate(frames);
    out
}

fn diff(a: &[f32], b: &[f32]) -> (f32, usize) {
    let mut w = (0f32, 0usize);
    for (k, (x, y)) in a.iter().zip(b).enumerate() {
        if (x - y).abs() > w.0 {
            w = ((x - y).abs(), k);
        }
    }
    w
}

#[test]
fn edges_on_a_sample_play_on_it_at_every_buffer_size() {
    let sr = 48000u32;
    let blocks = [16usize, 64, 128, 256, 441, 512, 1024, 2048, 4096, 8192];
    // 1) sampler pattern notes that fall exactly on a sample
    for step in [4.0f32, 6.0] {
        let off: Vec<f32> =
            sampler_engine(&format!("soff{step}"), sr, step).render(0.0, 4.0, 0.0, sr).unwrap().chunks(2).map(|f| f[0]).collect();
        let want = (step as usize / 4) * 24000 + if step == 6.0 { 12000 } else { 0 };
        assert_eq!(first_nonzero(&off).map(|f| f.0), Some(want), "the export starts the note on frame {want}");
        for b in blocks {
            let x = live(&sampler_engine(&format!("s{step}-{b}"), sr, step), sr, b, 0.0, off.len());
            let (w, at) = diff(&x, &off);
            assert!(w < 1e-6, "note on step {step}, block {b}: live differs from the export by {w} at frame {at}");
        }
    }
    // 2) an audio clip on beat 1.0: it starts inside a block in live playback
    let mk = |tag: &str| {
        let e = ramp_engine(tag, sr);
        let mut c = e.project().clips[0].clone();
        c.start = 1.0;
        e.apply(&[Op::PutClips { clips: vec![c] }], false, None).unwrap();
        e
    };
    let off2: Vec<f32> = mk("moff").render(0.0, 4.0, 0.0, sr).unwrap().chunks(2).map(|f| f[0]).collect();
    // beat 1.0 at 128 BPM and 48 kHz is frame 22500 exactly
    let want = (60.0 / ramp_engine("bpm", sr).project().bpm * f64::from(sr)).round() as usize;
    assert_eq!(first_nonzero(&off2).map(|f| f.0), Some(want), "the export must start the clip on its own frame");
    assert!((off2[want] - 0.25).abs() < 1e-5, "the export must start with the file's first frame: {}", off2[want]);
    for b in blocks {
        let x = live(&mk(&format!("m{b}")), sr, b, 0.0, off2.len());
        let (w, at) = diff(&x, &off2);
        assert!(w < 1e-6, "clip on beat 1.0, block {b}: live differs from the export by {w} at frame {at}");
    }
    // 3) a one-beat loop with the clip at 0: the second pass must start on the clip's first frame
    let mkl = |tag: &str| {
        let e = ramp_engine(tag, sr);
        e.apply(&[Op::SetLoop { range: Some(LoopRange { a: 0.0, b: 1.0 }) }], false, None).unwrap();
        e
    };
    let one: Vec<f32> = mkl("loff").render(0.0, 1.0, 0.0, sr).unwrap().chunks(2).map(|f| f[0]).collect();
    let n = one.len();
    for b in blocks {
        let x = live(&mkl(&format!("l{b}")), sr, b, 0.0, n * 3);
        let (w1, a1) = diff(&x[n..2 * n], &one);
        let (w2, a2) = diff(&x[2 * n..3 * n], &one);
        assert!(w1 < 1e-6 && w2 < 1e-6, "loop, block {b}: pass 2 off by {w1} at {a1}, pass 3 by {w2} at {a2}");
    }
}
