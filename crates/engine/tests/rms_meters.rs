//! Insert RMS meters: the smoothed envelope follows the mix while it plays and fades toward
//! silence once the transport stops (a stopped strip's true RMS is zero, not the last level).

use std::sync::Arc;
use wave_engine::*;

const SR: f32 = 48000.0;
const BLOCK: usize = 256;

fn routed_with_one_kick() -> Arc<Engine> {
    let mut p = Project::routed();
    let k = p.channels.iter().find(|c| c.name == "Kick").unwrap().id;
    // a 16-beat pattern with one kick on its first beat: a clip of it plays the kick once,
    // then the loop range stays silent while the transport keeps playing
    p.patterns[0].len = 16.0;
    p.patterns[0].min_len = 16.0;
    p.patterns[0].notes = vec![Note::new(k, 0.0, 1.0, None)];
    let e = Engine::new(p, Arc::new(NoPlugins));
    // one 16-beat clip of the pattern: beats 1..16 are silence, and the song keeps playing
    e.apply(
        &[Op::PutClips {
            clips: vec![Clip {
                id: 500,
                track: 0,
                start: 0.0,
                len: 16.0,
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
                warp: Vec::new(),
                polarity: false,
                swap_stereo: false,
                group: None,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    e
}

#[test]
fn rms_follows_the_mix_stays_under_the_peak_and_fades_on_stop() {
    let e = Engine::new(demo::sketch_project(), Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR, BLOCK);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    e.play(0.0);
    for _ in 0..40 {
        rt.process(&mut l, &mut r, None);
    }
    let (rl, rr) = e.shared().take_rms(0);
    assert!(rl > 1e-3 && rr > 1e-3, "master RMS after 40 blocks of the demo: ({rl}, {rr})");
    let pk = e.shared().take_meter(0).0;
    assert!(pk <= 0.0 || rl <= pk, "RMS {rl} exceeds the peak {pk}");
    e.stop().unwrap();
    // stopped, the callback keeps running and the silent strips fade the envelope
    // (an effect tail may ring on for a moment, so only the end level is checked)
    for _ in 0..(3.0 * SR / BLOCK as f32) as usize {
        rt.process(&mut l, &mut r, None);
    }
    let (last, _) = e.shared().take_rms(0);
    assert!(last < rl * 0.05, "faded well below the playing level: {last} vs {rl}");
    // reading never moves it: the meter shows what the audio thread measured
    assert_eq!(e.shared().take_rms(0), e.shared().take_rms(0));
}

#[test]
fn rms_decays_while_the_song_plays_past_its_last_note() {
    // One kick on beat 0 of a 16-beat clip: beats 1..16 are silence while the transport
    // keeps playing, and the insert parks (Gate::Idle) — the envelope must follow the
    // silence down instead of holding the kick's level until Stop.
    let e = routed_with_one_kick();
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let blocks = |secs: f64| (secs * SR as f64 / BLOCK as f64).round() as usize;
    // the kick sounds and the envelope rises in the first second
    let mut high = 0f32;
    for _ in 0..blocks(1.0) {
        rt.process(&mut l, &mut r, None);
        let (v, _) = e.shared().take_rms(0);
        high = high.max(v);
    }
    assert!(high > 1e-3, "the kick reached the master: {high}");
    // then 2 s of silence: the envelope follows it down, and stays down through the tail
    for _ in 0..blocks(2.0) {
        rt.process(&mut l, &mut r, None);
    }
    let (mid, _) = e.shared().take_rms(0);
    assert!(mid < high * 0.5, "silence decays the envelope while playing: {mid} vs {high}");
    for _ in 0..blocks(3.0) {
        rt.process(&mut l, &mut r, None);
    }
    let (end, _) = e.shared().take_rms(0);
    assert!(end < high * 0.05, "the silent tail pulls the RMS to inaudible: {end} vs {high}");
}

#[test]
fn the_frame_carries_the_rms_pair_per_insert() {
    let s = rt::Shared::new();
    let empty = telemetry::frame(1, &s, &[], None, None, &[], None);
    let f = telemetry::frame(1, &s, &[0], None, None, &[], None);
    // One insert adds its id, peak pair and RMS pair.
    assert_eq!(f.len(), empty.len() + 20);
    let base = 32 + 4;
    assert_eq!(u32::from_le_bytes(f[base..base + 4].try_into().unwrap()), 0, "insert id 0");
    let rms_at = base + 12;
    assert_eq!(f32::from_le_bytes(f[rms_at..rms_at + 4].try_into().unwrap()), 0.0);
    assert_eq!(f32::from_le_bytes(f[rms_at + 4..rms_at + 8].try_into().unwrap()), 0.0);
}
