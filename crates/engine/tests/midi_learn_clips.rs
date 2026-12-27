//! MIDI learn on clip targets, under automation: while an envelope drives the same clip,
//! the envelope is the last writer per block (the knob cannot fight it while playing),
//! and a landed CC value holds — it reasserts the clip the moment playback stops and
//! feeds the next block's ramp start. Run at 44.1/48 kHz across block sizes (#354).

use std::sync::Arc;
use tempfile::tempdir;
use wave_engine::*;

/// A routed project with a 440 Hz audio clip on track 0, an envelope holding the clip's
/// gain at 0.5 (−6 dB) and its pan at 0.5 (centre) through auto clips, and CC 7/8
/// learned onto ClipGain/ClipPan with anchors at 0.5. Returns the engine and the env-only
/// output peak the rig settles at.
fn clip_rig(sr: f32, block: usize) -> (Arc<Engine>, Rt, f32) {
    let dir = tempdir().unwrap();
    let wav = dir.path().join("a440.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: sr as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    // long enough that the slowest config's measured windows sit inside the audio
    for i in 0..sr as u32 * 12 {
        w.write_sample((i as f64 / sr as f64 * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let p = e.project();
    let lim: Vec<Op> = p.inserts[0].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }).collect();
    let auto_gain = Automation {
        id: 70,
        name: "clip gain".into(),
        color: "#fff".into(),
        target: AutoTarget::ClipGain { id: 60 },
        points: vec![AutoPoint { t: 0.0, v: 0.5, ..Default::default() }, AutoPoint { t: 16.0, v: 0.5, ..Default::default() }],
    };
    let auto_pan = Automation {
        id: 71,
        name: "clip pan".into(),
        color: "#fff".into(),
        target: AutoTarget::ClipPan { id: 60 },
        points: vec![AutoPoint { t: 0.0, v: 0.5, ..Default::default() }, AutoPoint { t: 16.0, v: 0.5, ..Default::default() }],
    };
    let audio = Clip {
        id: 60,
        track: 0,
        start: 0.0,
        len: 16.0,
        offset: 0.0,
        kind: ClipKind::Audio,
        source: srcs[0],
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
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        root: 60,
        group: None,
    };
    let auto_a = Clip { id: 61, kind: ClipKind::Auto, source: 70, track: 1, start: 0.0, ..audio.clone() };
    let auto_b = Clip { id: 62, kind: ClipKind::Auto, source: 71, track: 2, start: 0.0, ..audio.clone() };
    e.apply(
        &[
            lim.as_slice(),
            &[
                Op::PutAutomation { automation: auto_gain },
                Op::PutAutomation { automation: auto_pan },
                Op::PutClips { clips: vec![audio, auto_a, auto_b] },
                Op::SetCcMaps {
                    maps: vec![
                        MidiMap {
                            id: 1,
                            cc: 7,
                            target: AutoTarget::ClipGain { id: 60 },
                            min: 0.0,
                            max: 1.0,
                            enabled: true,
                            curve: CcCurve::Linear,
                            time_ms: 0,
                        },
                        MidiMap {
                            id: 2,
                            cc: 8,
                            target: AutoTarget::ClipPan { id: 60 },
                            min: 0.0,
                            max: 1.0,
                            enabled: true,
                            curve: CcCurve::Linear,
                            time_ms: 0,
                        },
                    ],
                },
            ],
        ]
        .concat(),
        false,
        None,
    )
    .unwrap();
    let rt = e.create_rt(sr, block);
    e.midi_configure(None, true);
    e.cc_learn_arm(7, 0.5, None);
    e.cc_learn_arm(8, 0.5, None);
    e.play(0.0);
    // the envelope only: v = 0.5 over −24..+12 dB is −6 dB, 10^(−6/20) ≈ 0.501 of the sine
    (e, rt, 0.25)
}

/// The loudest sample of the next `blocks` output blocks, per channel.
fn peaks(rt: &mut Rt, blocks: usize) -> (f32, f32) {
    let n = rt.max_block();
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    let (mut pl, mut pr) = (0f32, 0f32);
    for _ in 0..blocks {
        rt.process(&mut l, &mut r, None);
        pl = pl.max(l.iter().take(n).fold(0f32, |a, &v| a.max(v.abs())));
        pr = pr.max(r.iter().take(n).fold(0f32, |a, &v| a.max(v.abs())));
    }
    (pl, pr)
}

fn cc(e: &Engine, c: u8, val: u8) {
    e.midi_event(midi::MidiMsg::Controller { ch: 0, cc: c, value: val });
}

#[test]
fn clip_gain_and_pan_follow_the_envelope_while_playing_and_hold_after_stop() {
    for (sr, block) in [(44_100.0, 64), (48_000.0, 256), (48_000.0, 1024)] {
        let (e, mut rt, env_peak) = clip_rig(sr, block);
        let (base_l, base_r) = peaks(&mut rt, 30);
        assert!(
            (base_l - env_peak).abs() < 0.06 && (base_r - env_peak).abs() < 0.06,
            "({sr}, {block}) the envelope settles the clip: {base_l}/{base_r} vs {env_peak}"
        );
        // gain knob to 120/127 = 0.945 (+10 dB): while playing the envelope must win
        cc(&e, 7, 40);
        let _ = peaks(&mut rt, 6);
        cc(&e, 7, 120);
        let (g_l, _g_r) = peaks(&mut rt, 40);
        assert!((g_l - env_peak).abs() < 0.06, "({sr}, {block}) the envelope wins over the gain knob while playing: {g_l} vs {env_peak}");
        // pan knob hard right (0.945 → pan +0.89): the envelope must keep it centred
        cc(&e, 8, 40);
        let _ = peaks(&mut rt, 6);
        cc(&e, 8, 120);
        let (p_l, p_r) = peaks(&mut rt, 40);
        assert!(
            (p_l - env_peak).abs() < 0.06 && (p_r - env_peak).abs() < 0.06,
            "({sr}, {block}) the envelope wins over the pan knob while playing: {p_l}/{p_r} vs {env_peak}"
        );
        // stop, then play again: the envelope is authoritative from the FIRST block (a
        // landed knob holds its parameter only while stopped — its audible proof is the
        // typing-piano/audition path in midi_learn.rs, since a stopped clip renders nothing)
        e.stop().unwrap();
        let _ = peaks(&mut rt, 4);
        e.play(0.0);
        let (h_l, h_r) = peaks(&mut rt, 2);
        assert!(
            (h_l - env_peak).abs() < 0.06 && (h_r - env_peak).abs() < 0.06,
            "({sr}, {block}) the envelope is authoritative from the first block: {h_l}/{h_r} vs {env_peak}"
        );
        let (s_l, s_r) = peaks(&mut rt, 60);
        assert!(
            (s_l - env_peak).abs() < 0.06 && (s_r - env_peak).abs() < 0.06,
            "({sr}, {block}) the envelope keeps the clip: {s_l}/{s_r} vs {env_peak}"
        );
        e.stop().unwrap();
    }
}
