//! A second Stop ("Stop sound", FL's Ctrl+H): what still rings after a stop — reverb and delay
//! tails, released voices, a preview — is cut at once, through a short ramp instead of a click.

use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::*;

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}

/// The demo project with a long, wet reverb and delay on every insert.
fn ringing() -> Project {
    let mut p = Project::sketch();
    let bpm = p.bpm;
    let mut next = 9000;
    for ins in p.inserts.iter_mut().skip(1) {
        for kind in [FxKind::Delay, FxKind::Reverb] {
            next += 1;
            let mut fx = new_fx(next, kind, bpm);
            fx.mix = 0.6;
            ins.fx.push(fx);
        }
    }
    p
}

const SR: f32 = 48000.0;
const BLOCK: usize = 256;

/// Plays two seconds, stops, and lets 50 ms ring: the tail is still audible.
fn stopped_while_ringing(e: &Engine) -> Box<dyn FnMut() -> (Vec<f32>, Vec<f32>)> {
    let mut rt = e.create_rt(SR, BLOCK);
    let mut run = move || {
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        rt.process(&mut l, &mut r, None);
        (l, r)
    };
    e.play(0.0);
    for _ in 0..(2 * SR as usize / BLOCK) {
        run();
    }
    let _ = e.stop();
    for _ in 0..(SR as usize / 20 / BLOCK) {
        run();
    }
    Box::new(run)
}

#[test]
fn stop_lets_tails_ring_and_a_second_stop_cuts_them() {
    // control: after a plain stop the effects keep ringing for a while
    let e = Engine::new(ringing(), Arc::new(NoPlugins));
    let mut run = stopped_while_ringing(&e);
    let ring = (0..(SR as usize / 4 / BLOCK)).map(|_| peak(&run().0)).fold(0f32, f32::max);
    assert!(ring > 1e-3, "the project must still ring after a stop ({ring})");

    let e = Engine::new(ringing(), Arc::new(NoPlugins));
    let mut run = stopped_while_ringing(&e);
    let before = peak(&run().0);
    assert!(before > 1e-3, "a tail must be sounding before the second stop ({before})");
    e.silence();
    // the cut ramps over a few milliseconds: never louder than what was heard
    let (first, _) = run();
    assert!(peak(&first) <= before * 1.05 + 1e-4, "the cut clicked: {} after {before}", peak(&first));
    // then nothing is heard any more
    let after = (0..(SR as usize / BLOCK))
        .map(|_| {
            let (l, r) = run();
            peak(&l).max(peak(&r))
        })
        .fold(0f32, f32::max);
    assert!(after < 1e-5, "still ringing after the second stop ({after})");
}

#[test]
fn a_second_stop_also_ends_a_preview() {
    let e = Engine::new(Project::sketch(), Arc::new(NoPlugins));
    let id = e.project().sources[0].id;
    let mut rt = e.create_rt(SR, BLOCK);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    e.preview_source(id).unwrap();
    let mut heard = 0f32;
    for _ in 0..40 {
        rt.process(&mut l, &mut r, None);
        heard = heard.max(peak(&l));
    }
    assert!(heard > 1e-3, "the source preview must sound ({heard})");
    e.silence();
    rt.process(&mut l, &mut r, None);
    let mut after = 0f32;
    for _ in 0..40 {
        rt.process(&mut l, &mut r, None);
        after = after.max(peak(&l));
    }
    assert!(after < 1e-6, "the preview kept playing ({after})");
    assert!(e.preview_source(u64::MAX).is_err(), "an unknown source is an error, not a panic");
}

#[test]
fn a_source_preview_plays_only_its_span() {
    let e = Engine::new(Project::sketch(), Arc::new(NoPlugins));
    let id = e.project().sources[0].id;
    let mut rt = e.create_rt(SR, BLOCK);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    // a part shorter than a few blocks: it sounds, then the preview is over
    let span = BLOCK as f64 * 4.0 / f64::from(SR);
    e.preview_source_span(id, Some((0.05, 0.05 + span))).unwrap();
    let mut heard = 0f32;
    for _ in 0..4 {
        rt.process(&mut l, &mut r, None);
        heard = heard.max(peak(&l).max(peak(&r)));
    }
    assert!(heard > 1e-4, "the span must sound ({heard})");
    let mut after = 0f32;
    for _ in 0..40 {
        rt.process(&mut l, &mut r, None);
        after = after.max(peak(&l).max(peak(&r)));
    }
    assert!(after < 1e-6, "the preview played past its span ({after})");
    assert!(e.preview_source_span(id, Some((2.0, 1.0))).is_err(), "an empty span is an error");
    assert!(e.preview_source_span(id, Some((f64::NAN, 1.0))).is_err(), "a NaN span is an error");
}

/// A Hybrid "String Machine" channel with one held note in a pattern.
fn strings() -> (Project, Id) {
    let mut p = Project::empty();
    let ch: Id = 3000;
    let hybrid = wave_engine::poly::hybrid::preset_state("String Machine").unwrap();
    p.channels.push(Channel { name: "Strings".into(), root: 60, ..Channel::new(ch, "", "#5fb8a8", ChannelSrc::Hybrid { hybrid }) });
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![Note::new(ch, 0.0, 2.0, Some(60))],
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    (p, ch)
}

fn ring_for(rt: &mut Rt, secs: f32) -> f32 {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut pk = 0f32;
    for _ in 0..(secs * SR) as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
        pk = pk.max(peak(&l)).max(peak(&r));
    }
    pk
}

#[test]
fn stopping_lets_go_of_a_key_whose_release_never_came() {
    // a piano-roll press (or a typing key) whose note-off was lost: the key is still down in the
    // engine. Stopping the pattern loop (Space) or the transport (Stop) lets go of it, so it fades
    // with its release instead of ringing on until the next Play.
    for transport in [false, true] {
        let (p, ch) = strings();
        let e = Engine::new(p, Arc::new(NoPlugins));
        let mut rt = e.create_rt(SR, BLOCK);
        if transport {
            e.play(0.0);
        } else {
            e.pattern_play(Some(1), 0.0, None).unwrap();
        }
        e.typing_note(ch, 64, 0.8, true);
        assert!(ring_for(&mut rt, 1.0) > 1e-3, "the held key must sound");
        if transport {
            let _ = e.stop();
        } else {
            e.pattern_play(None, 0.0, None).unwrap();
        }
        // the release (0.9 s) and the patch's reverb play out
        ring_for(&mut rt, 8.0);
        let after = ring_for(&mut rt, 1.0);
        assert!(after < 1e-4, "transport={transport}: the held key still rings after stopping ({after})");
    }
}

#[test]
fn stopping_a_recording_releases_a_held_key_but_punching_out_does_not() {
    use std::sync::atomic::Ordering::Relaxed;

    for stop in [true, false] {
        let (p, ch) = strings();
        let e = Engine::new(p, Arc::new(NoPlugins));
        let mut rt = e.create_rt(SR, BLOCK);
        e.set_rec_filter(Some(true), Some(false), Some(false), None);
        e.set_transport(None, Some(false), Some(true), None);
        e.play(0.0);
        e.typing_note(ch, 64, 0.8, true);
        // Feed one input block to start the take, too short to write a file at Stop.
        let input = [0.0; BLOCK];
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        rt.process(&mut l, &mut r, Some((&input, &input)));
        assert!(ring_for(&mut rt, 1.0) > 1e-3, "the held key must sound");
        assert!(e.shared().recording.load(Relaxed), "an audio take must be active");

        if stop {
            e.stop().unwrap();
        } else {
            e.set_transport(None, None, Some(false), None);
        }
        ring_for(&mut rt, 8.0);
        assert!(!e.shared().recording.load(Relaxed), "the take must end in both cases");
        let after = ring_for(&mut rt, 1.0);
        if stop {
            assert!(after < 1e-4, "the key still rings after stopping the take ({after})");
        } else {
            assert!(after > 1e-3, "punching out must not release a held key ({after})");
        }
    }
}
