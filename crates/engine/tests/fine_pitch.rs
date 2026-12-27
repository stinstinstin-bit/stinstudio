//! Per-note fine pitch (FL Studio's): a note sounds `fine` cents off its key for its whole
//! life, on top of slides and pitch bend.

use std::path::PathBuf;
use std::sync::Arc;

use wave_engine::poly::{lab, params, SynthInst};
use wave_engine::synth::Dest;
use wave_engine::*;

const SR: u32 = 48000;

/// One second of a 440 Hz sine at 0.5: a sampler channel's sample (root C4 = 60 plays 440 Hz).
fn sine_wav(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wave-fine-{}-{}", std::process::id(), name));
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("sine.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..SR {
        w.write_sample((0.5 * (std::f64::consts::TAU * 440.0 * i as f64 / SR as f64).sin()) as f32).unwrap();
    }
    w.finalize().unwrap();
    path
}

#[derive(Clone, Copy)]
enum Kind {
    Sampler,
    Synth,
    MusicBox,
}

/// (step, length in steps, key, slide, fine in cents)
type N = (f32, f32, u8, bool, f32);

/// An engine at 120 BPM (a step is 1/8 s) with one channel of `kind` playing `notes` from a
/// two-bar pattern clip.
fn engine(name: &str, kind: Kind, notes: &[N]) -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let src = match kind {
        Kind::Sampler => {
            let (srcs, ..) = e.import_audio(&[sine_wav(name)], None).unwrap();
            ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None }
        }
        Kind::Synth => ChannelSrc::Synth { synth: SynthState::default() },
        Kind::MusicBox => ChannelSrc::MusicBox { music_box: MusicBoxState::default() },
    };
    let mut q = e.project();
    let ch = q.alloc_id();
    let pattern = Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes: notes.iter().map(|&(s, l, k, slide, fine)| Note { slide, fine, ..Note::new(ch, s, l, Some(k)) }).collect(),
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

fn render(e: &Engine, beats: f64) -> Vec<f32> {
    e.render(0.0, beats, 0.0, SR).unwrap().as_chunks::<2>().0.iter().map(|f| f[0] + f[1]).collect()
}

/// Frequency of `x` between two times (seconds), from the period of its autocorrelation peak.
fn hz(x: &[f32], a: f64, b: f64) -> f64 {
    let x = &x[(a * SR as f64) as usize..(b * SR as f64) as usize];
    let ac = |lag: usize| x.iter().zip(&x[lag..]).map(|(p, q)| (p * q) as f64).sum::<f64>() / (x.len() - lag) as f64;
    // 60 Hz .. 2 kHz; the first lag that is a local maximum above half the energy
    let e0 = ac(0);
    let (lo, hi) = (SR as usize / 2000, SR as usize / 60);
    let lag = (lo..hi).find(|&l| ac(l) > 0.5 * e0 && ac(l) >= ac(l - 1) && ac(l) >= ac(l + 1)).expect("no period");
    // parabolic interpolation around the peak
    let (y0, y1, y2) = (ac(lag - 1), ac(lag), ac(lag + 1));
    let d = 0.5 * (y0 - y2) / (y0 - 2.0 * y1 + y2);
    SR as f64 / (lag as f64 + d)
}

/// The distance from `base` to `got`, in cents.
fn cents(got: f64, base: f64) -> f64 {
    (got / base).log2() * 1200.0
}

/// The pitch of one long note of `kind` with fine pitch `fine`.
fn held(kind: Kind, fine: f32) -> f64 {
    // A3 (220 Hz on the synth and the music box): plenty of periods in the window
    let key = if matches!(kind, Kind::Sampler) { 60 } else { 57 };
    let out = render(&engine(&format!("held{fine}"), kind, &[(0.0, 16.0, key, false, fine)]), 2.0);
    hz(&out, 0.1, 0.5)
}

#[test]
fn a_sampler_note_sounds_its_fine_pitch_away_from_its_key() {
    let base = held(Kind::Sampler, 0.0);
    assert!(cents(base, 440.0).abs() < 3.0, "{base}");
    for fine in [100.0, -50.0, 1200.0, -1200.0] {
        let got = cents(held(Kind::Sampler, fine), base);
        assert!((got - fine as f64).abs() < 3.0, "fine {fine}: {got} cents");
    }
}

#[test]
fn a_synth_note_sounds_its_fine_pitch_away_from_its_key() {
    let base = held(Kind::Synth, 0.0);
    assert!(cents(base, 220.0).abs() < 8.0, "{base}");
    for fine in [100.0, -50.0, 700.0] {
        let got = cents(held(Kind::Synth, fine), base);
        assert!((got - fine as f64).abs() < 5.0, "fine {fine}: {got} cents");
    }
}

#[test]
fn a_music_box_note_sounds_its_fine_pitch_away_from_its_key() {
    let base = held(Kind::MusicBox, 0.0);
    for fine in [100.0, -50.0] {
        let got = cents(held(Kind::MusicBox, fine), base);
        assert!((got - fine as f64).abs() < 5.0, "fine {fine}: {got} cents");
    }
}

#[test]
fn a_slide_keeps_the_sounding_notes_fine_pitch_and_ignores_its_own() {
    // C4 +100 cents; a slide to C5 (with a fine pitch of its own, which means nothing) at 0.25 s
    for slide_fine in [0.0, 500.0] {
        let out = render(&engine("slide", Kind::Sampler, &[(0.0, 16.0, 60, false, 100.0), (2.0, 2.0, 72, true, slide_fine)]), 2.0);
        let (before, after) = (hz(&out, 0.05, 0.24), hz(&out, 0.52, 0.9));
        assert!((cents(before, 440.0) - 100.0).abs() < 4.0, "{before}");
        assert!((cents(after, 880.0) - 100.0).abs() < 4.0, "{after}");
    }
    // the synth: A3 -50 cents glides to A4 -50 cents
    let sr = SR as f32;
    let tuned = |fine: f32| {
        let mut s = SynthInst::new(1, params::defaults(), sr);
        s.note_fine(0, (1.0 * sr) as u32, 57, 0.8, Dest::Click, 0.0, fine);
        s.slide((0.25 * sr) as u32, 69, (0.25 * sr) as u32);
        let (l, _) = lab::run(&mut s, 1.0, sr);
        (hz(&l, 0.1, 0.24), hz(&l, 0.55, 0.9))
    };
    let (b0, a0) = tuned(0.0);
    let (b1, a1) = tuned(-50.0);
    assert!((cents(b1, b0) + 50.0).abs() < 4.0, "{b1} vs {b0}");
    assert!((cents(a1, a0) + 50.0).abs() < 4.0, "{a1} vs {a0}");
    assert!((cents(a0, b0) - 1200.0).abs() < 8.0, "{a0} vs {b0}");
}

#[test]
fn fine_pitch_round_trips_and_is_left_out_when_zero() {
    let n = Note { fine: -37.5, ..Note::new(1, 0.0, 2.0, Some(60)) };
    let j = serde_json::to_value(&n).unwrap();
    assert_eq!(j["fine"], -37.5);
    assert_eq!(serde_json::from_value::<Note>(j).unwrap(), n);
    let j = serde_json::to_value(Note::new(1, 0.0, 2.0, Some(60))).unwrap();
    assert!(j.get("fine").is_none());
    assert_eq!(serde_json::from_value::<Note>(serde_json::json!({"ch": 1, "step": 0.0, "len": 1.0})).unwrap().fine, 0.0);
}

#[test]
fn a_fine_pitch_out_of_range_is_refused() {
    let e = engine("range", Kind::Synth, &[(0.0, 4.0, 60, false, 0.0)]);
    let put = |fine: f32| {
        let mut pt = e.project().patterns[0].clone();
        pt.notes[0].fine = fine;
        e.apply(&[Op::PutPattern { pattern: pt }], false, None)
    };
    for bad in [1200.5, -1201.0, f32::NAN, f32::INFINITY] {
        let err = put(bad).unwrap_err().to_string();
        assert!(err.contains("note fine pitch `fine` must be -1200..1200 cents"), "{bad}: {err}");
    }
    for ok in [1200.0, -1200.0, 0.0, 33.0] {
        put(ok).unwrap();
        assert_eq!(e.project().patterns[0].notes[0].fine, ok);
    }
    // a transform checks its result the same way: nothing it makes may leave the range, and
    // the notes it cuts up keep their fine pitch
    put(-25.0).unwrap();
    let mut notes = e.project().patterns[0].notes.clone();
    transform::chop(&mut notes, 1.0);
    assert_eq!(notes.len(), 4);
    assert!(notes.iter().all(|n| n.fine == -25.0));
    let roots: Vec<(Id, u8)> = e.project().channels.iter().map(|c| (c.id, c.root)).collect();
    let mut notes = e.project().patterns[0].notes.clone();
    transform::arpeggiate(&mut notes, &roots, "up", 1.0, 1.0, 1, &mut transform::SplitMix64::new(1));
    assert!(notes.len() > 1 && notes.iter().all(|n| n.fine == -25.0), "{notes:?}");
}
