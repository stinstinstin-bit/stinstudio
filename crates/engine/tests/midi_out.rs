//! MIDI out (issue #477): routed channels leave as note bytes instead of voices, the
//! transport speaks clock (FA / F2+FB / F8 at 24 PPQ / FC with the stop flush), and the
//! audio output stays silent for a channel that plays OUT. The sink here is the seam the
//! app's device manager fills.

use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use wave_engine::*;

const SR: f32 = 48000.0;
const BLOCK: usize = 256;

/// Everything the sink received, in send order.
type Events = Arc<Mutex<Vec<(std::time::Instant, u64, [u8; 3])>>>;

fn sink_events() -> Events {
    Arc::new(Mutex::new(vec![]))
}

fn wire_sink(e: &Engine, events: &Events) {
    let ev = events.clone();
    e.set_midi_out_sink(Box::new(move |out| {
        if std::env::var("MOUT_DEBUG").is_ok() {
            eprintln!("mout chan={:x} bytes={:x?} due_age={:?}", out.chan, out.bytes, out.due.elapsed());
        }
        ev.lock().unwrap().push((out.due, out.chan, out.bytes));
    }));
}

/// A sink whose Nth message stalls the drain thread for `ms` milliseconds: the ring fills
/// while it sleeps, which is how a full ring at transport stop is built deterministically.
/// The trigger is a call COUNT, not a one-shot: create_rt's own initial flush consumes the
/// earliest calls, so the stall must land past it, during playback.
fn wire_stalled_sink(e: &Engine, events: &Events, ms: u64, at_call: u32) {
    let ev = events.clone();
    let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
    e.set_midi_out_sink(Box::new(move |out| {
        let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n + 1 == at_call {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        ev.lock().unwrap().push((out.due, out.chan, out.bytes));
    }));
}

/// Waits until `want` holds (the sink runs on its own thread) or panics after 2 s.
fn until(want: impl Fn() -> bool) {
    for _ in 0..200 {
        if want() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the sink never saw it");
}

/// A 1 s 440 Hz tone (peak 0.5) as `a440.wav` in `dir`.
fn a440_wav(dir: &std::path::Path) -> std::path::PathBuf {
    let wav = dir.join("a440.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: SR as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..SR as u32 {
        w.write_sample((i as f64 / SR as f64 * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
    wav
}

/// A routed song with the tone (its channel is `id`, returned): a 16-beat note, pattern 50,
/// its clip on track 0, master limiter removed. `out`: the channel plays OUT over MIDI on
/// this channel number instead of sounding.
fn routed_tone(e: &Engine, wav: &std::path::Path, out: Option<u8>) -> Id {
    let owned = wav.to_path_buf();
    let (srcs, ..) = e.import_audio(std::slice::from_ref(&owned), None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        id,
        name: "A440".into(),
        color: "#ffc2de".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        harmony_of: None,
        midi_out: out.map(|n| MidiOut { device: "Test Out".into(), chan: n }),
        frozen: false,
    };
    let pat = Pattern {
        id: 50,
        name: "tone".into(),
        color: "#fff".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![Note::new(id, 0.0, 16.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let lim: Vec<Op> = p.inserts[0].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }).collect();
    let clip = Clip {
        id: 60,
        track: 0,
        start: 0.0,
        len: 16.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 50,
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
    e.apply(
        &[
            lim.as_slice(),
            &[Op::PutChannel { channel: ch, index: None }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip] }],
        ]
        .concat(),
        false,
        None,
    )
    .unwrap();
    id
}

/// The loudest sample of the next `blocks` output blocks.
fn peak_of(rt: &mut Rt, blocks: usize) -> f32 {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut peak = 0f32;
    for _ in 0..blocks {
        rt.process(&mut l, &mut r, None);
        peak = peak.max(l.iter().fold(0f32, |a, &v| a.max(v.abs())));
    }
    peak
}

#[test]
fn playing_from_zero_sends_start_then_24ppq_clock_and_stop_flushes() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let _id = routed_tone(&e, &wav, None);
    let events = sink_events();
    wire_sink(&e, &events);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    let _ = peak_of(&mut rt, 60); // 0.32 s at routed()'s 128 BPM ≈ 16 pulses (51.2/s)
    e.stop().unwrap();
    let _ = peak_of(&mut rt, 4); // the callback drains Cmd::Stop, which speaks FC
                                 // wait for the run's OWN start and the whole stop flush (the create-time flush is
                                 // already in the list, so FC alone proves nothing)
    until(|| {
        let l = events.lock().unwrap();
        l.iter().any(|(_, _, b)| b[0] == 0xFA)
            && l.iter().filter(|(_, _, b)| b[0] & 0xF0 == 0xB0 && b[1] == 123).count() >= 32
            && l.iter().filter(|(_, _, b)| b[0] & 0xF0 == 0xB0 && b[1] == 64).count() >= 32
    });
    // the drain's due order can hold the last pulses behind the stop's FC (a fast render
    // inverts cross-callback dues): wait for the stream to settle before reading counts
    let mut last = events.lock().unwrap().len();
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let now = events.lock().unwrap().len();
        if now == last {
            break;
        }
        last = now;
    }

    let got = events.lock().unwrap().clone();
    // a fast test render compresses the transport into a few ms of wall, so the drain
    // thread's wall-due order interleaves the stop flush with the last pulses: assert on
    // sets and the one ordering that matters (the start precedes the pulses it starts)
    let fa = got.iter().position(|(_, _, b)| b[0] == 0xFA).expect("the transport start");
    let first_f8 = got.iter().position(|(_, _, b)| b[0] == 0xF8).expect("the pulses");
    assert!(fa < first_f8, "the start speaks before its first pulse");
    assert!(!got.iter().any(|(_, _, b)| b[0] == 0xF2), "no song position from beat 0");
    let ticks = got.iter().filter(|(_, _, b)| b[0] == 0xF8).count();
    assert!((13..=19).contains(&ticks), "0.32 s at 128 BPM is ~16 pulses: {ticks}");
    // (the pulse CADENCE itself is the drain thread's pacing contract; a test render runs
    // faster than the wall clock, so absolute due deltas mean nothing here)
    // stop: two FCs in the whole stream (the create-time flush and the transport stop),
    // then all-notes-off AND sustain-off on all 16 channels from both
    assert_eq!(got.iter().filter(|(_, _, b)| b[0] == 0xFC).count(), 2, "create flush + transport stop");
    for n in 0..16u8 {
        assert!(
            got.iter().filter(|(_, _, b)| *b == midi::MidiOutEv::all_notes_off(n)).count() >= 2,
            "CC 123 on channel {n} from both flushes"
        );
        assert!(got.iter().filter(|(_, _, b)| *b == [0xB0 | n, 64, 0]).count() >= 2, "sustain off on channel {n} from both flushes");
    }
}

#[test]
fn starting_away_from_zero_announces_the_position() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let _id = routed_tone(&e, &wav, None);
    let events = sink_events();
    wire_sink(&e, &events);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(4.0); // 4 beats in = 16 sixteenths
    let _ = peak_of(&mut rt, 20);
    e.stop().unwrap();
    until(|| events.lock().unwrap().iter().any(|(_, _, b)| b[0] == 0xF2));
    // wait for the whole pair before reading (the drain thread sends them one by one)
    until(|| events.lock().unwrap().iter().any(|(_, _, b)| b[0] == 0xFB));
    let got = events.lock().unwrap().clone();
    let f2 = got.iter().position(|(_, _, b)| b[0] == 0xF2).expect("the song position");
    assert_eq!(got[f2].2, midi::MidiOutEv::song_position(16), "SPP at 16 sixteenths");
    assert_eq!(got[f2 + 1].2, [0xFB, 0, 0], "continue after the position");
    assert!(!got.iter().any(|(_, _, b)| b[0] == 0xFA), "no plain start away from zero");
}

#[test]
fn a_routed_channel_emits_notes_and_renders_silence() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let id = routed_tone(&e, &wav, Some(2)); // MIDI channel 3
    let events = sink_events();
    wire_sink(&e, &events);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    // The hardware callback supplies a monotonic clock. Processing hundreds of
    // blocks in a tight loop gives overlapping wall-clock intervals (especially
    // on Windows), so later clock pulses can have earlier wall due times than a
    // note-off from the previous block. Keep the artificial callback cadence
    // deliberately *slower* than transport (10/12 ms vs 5.33 ms per block) to test
    // actual sample-relative note timing, not wall-clock duration. A wall-timed
    // note-off would occur much too early in the transport and fail the same
    // pulse-count assertion below. The real-time sink still paces every event.
    let mut heard = 0.0f32;
    for i in 0..460 {
        heard = heard.max(peak_of(&mut rt, 1));
        std::thread::sleep(std::time::Duration::from_millis(if i % 2 == 0 { 10 } else { 12 }));
    }
    e.stop().unwrap();
    let _ = peak_of(&mut rt, 4);
    // wait for the note-on AND its parked note-off (~1.875 s of transport in) before
    // cloning: the drain thread sends them as their wall time comes
    until(|| {
        let l = events.lock().unwrap();
        l.iter().any(|(_, _, b)| b[0] == 0x92) && l.iter().any(|(_, _, b)| b[0] == 0x82)
    });

    assert!(heard < 1e-4, "the routed channel renders silence locally: {heard}");
    let got = events.lock().unwrap().clone();
    let on = got.iter().find(|(_, _, b)| b[0] & 0xF0 == 0x90).unwrap();
    assert_eq!(on.1, id, "the event names the StinStudio channel so the app can route it");
    assert_eq!(on.2, [0x90 | 2, 60, 127], "note-on, MIDI channel 3, root key, full velocity");
    let off_at = got.iter().position(|(_, _, b)| b[0] & 0xF0 == 0x80).expect("the note-off leaves");
    assert_eq!(got[off_at].2, [0x80 | 2, 60, 0]);
    // transport-relative timing: the off comes after ~4 beats of pulses (24 per beat at
    // 128 BPM through the map), not 4 ms of render time — wall deltas mean nothing when
    // a test renders faster than realtime
    let pulses_before = got[..off_at].iter().filter(|(_, _, b)| b[0] == 0xF8).count();
    // ~4 beats of pulses (96 at 128 BPM) trail the onset before the off — the point is
    // transport-relative timing, not wall-clock: an off paced by render time would trail
    // ~none, one paced a callback late would trail the whole song's. Cross-batch jitter at
    // the boundary strays a few pulses either side.
    assert!((55..=115).contains(&pulses_before), "the off trails ~4 beats of pulses: {pulses_before}");
}

#[test]
fn an_unrouted_channel_still_makes_sound_and_sends_nothing() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let _id = routed_tone(&e, &wav, None);
    let events = sink_events();
    wire_sink(&e, &events);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    let heard = peak_of(&mut rt, 20);
    e.stop().unwrap();
    let _ = peak_of(&mut rt, 4);
    assert!(heard > 0.05, "the built-in instrument still sounds: {heard}");
    until(|| events.lock().unwrap().iter().any(|(_, _, b)| b[0] == 0xFC));
    assert!(
        !events.lock().unwrap().iter().any(|(_, ch, b)| *ch != midi::MIDI_OUT_ALL && b[0] & 0xF0 == 0x90),
        "no note bytes leave for an unrouted channel"
    );
}

#[test]
fn live_keys_on_a_routed_channel_leave_as_midi_too() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let id = routed_tone(&e, &wav, Some(0));
    let events = sink_events();
    wire_sink(&e, &events);
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(Some(id), true); // live keys play the routed channel
                                      // a live note-on while stopped (the typing piano path rides the same ring)
    e.midi_event(midi::MidiMsg::NoteOn { ch: 0, key: 64, vel: 100 });
    let _ = peak_of(&mut rt, 4); // the callback drains the live-key ring
    until(|| events.lock().unwrap().iter().any(|(_, _, b)| b[0] == 0x90));
    let got = events.lock().unwrap().clone();
    let on = got.iter().find(|(_, _, b)| b[0] == 0x90).unwrap();
    assert_eq!(on.2, [0x90, 64, 100], "live note-on, velocity scaled 0..1 to 1..127");
    assert_eq!(on.1, id);
    e.midi_event(midi::MidiMsg::NoteOff { ch: 0, key: 64 });
    let _ = peak_of(&mut rt, 4);
    until(|| events.lock().unwrap().iter().any(|(_, _, b)| b[0] == 0x80));
    e.stop().unwrap();
}

#[test]
fn a_channel_route_validates_and_survives_a_round_trip() {
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let p = e.project();
    let mut ch = p.channels[0].clone();
    ch.midi_out = Some(MidiOut { device: "Synth".into(), chan: 16 });
    let err = e.apply(&[Op::PutChannel { channel: ch.clone(), index: None }], false, None).unwrap_err();
    assert!(err.to_string().contains("0..15"), "channel number above 15 refused: {err}");
    ch.midi_out = Some(MidiOut { device: "  ".into(), chan: 0 });
    let err = e.apply(&[Op::PutChannel { channel: ch, index: None }], false, None).unwrap_err();
    assert!(err.to_string().contains("1..60"), "an empty device name refused: {err}");
    // a valid route saves and loads (serde default keeps old files loading)
    let dir = tempdir().unwrap();
    let path = dir.path().join("song.synkopa");
    let mut ch = e.project().channels[0].clone();
    ch.midi_out = Some(MidiOut { device: "Synth".into(), chan: 5 });
    e.apply(&[Op::PutChannel { channel: ch, index: None }], false, None).unwrap();
    e.save(&path).unwrap();
    let loaded = Engine::new(Project::routed(), Arc::new(NoPlugins));
    loaded.open(&path).unwrap();
    let out = loaded.project().channels[0].midi_out.clone().expect("the route round-trips");
    assert_eq!(out, MidiOut { device: "Synth".into(), chan: 5 });
}

#[test]
fn a_stop_flush_survives_a_full_ring_and_delivers_when_the_sink_resumes() {
    // the review's scenario: the sink stalls, the ring fills with routed notes, the
    // transport stops inside that window — the flush cannot enter, and the old code
    // dropped it along with the parked note-offs, leaving the gear sounding forever.
    // A dense pattern (a note per step per key) keeps the ring full for as long as the
    // sink stays stalled.
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(std::slice::from_ref(&wav), None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        id,
        name: "A440".into(),
        color: "#ffc2de".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        midi_out: Some(MidiOut { device: "Test Out".into(), chan: 0 }),
        frozen: false,
        harmony_of: None,
    };
    let notes: Vec<Note> = (0..3000).flat_map(|step| [60, 61, 62, 63].map(|key| Note::new(id, step as f32, 1.0, Some(key)))).collect();
    let pat = Pattern {
        id: 50,
        name: "wall".into(),
        color: "#fff".into(),
        len: 750.0,
        min_len: 750.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        id: 60,
        track: 0,
        start: 0.0,
        len: 750.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 50,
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
    e.apply(
        &[Op::PutChannel { channel: ch, index: None }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip] }],
        false,
        None,
    )
    .unwrap();
    let events = sink_events();
    // create_rt's initial flush takes ~33 calls; stall at 40, during playback
    wire_stalled_sink(&e, &events, 1500, 40);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    // render through the stall (2.5 s) and past it: the ring fills, the transport stops
    // inside that window, and the pending flush delivers once the drain thread resumes
    let mut flushed = false;
    for _ in 0..3000 {
        peak_of(&mut rt, 50);
        e.stop().unwrap(); // idempotent for the transport; keeps arming the flush retry
        e.play(0.0);
        let l = events.lock().unwrap();
        flushed = l.iter().filter(|(_, _, b)| b[0] == 0xFC).count() >= 2
            && (0..16u8).all(|n| l.iter().any(|(_, _, b)| *b == midi::MidiOutEv::all_notes_off(n)));
        drop(l);
        if flushed {
            break;
        }
    }
    assert!(flushed, "the stop flush reaches the gear despite the full ring");
    e.stop().unwrap();
    let _ = peak_of(&mut rt, 4);
}

#[test]
fn a_delayed_clock_resumes_at_the_current_interval_without_historical_pulses() {
    // miskibin's check on #481: while a pending flush holds the clock, the transport keeps
    // playing — when the flush finally clears, the clock must resume from the CURRENT
    // interval (song position + continue), never retro-firing the pulses the gear missed.
    // The old code measured from the old downbeat and burst-fired every skipped pulse.
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(std::slice::from_ref(&wav), None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        id,
        name: "A440".into(),
        color: "#ffc2de".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        midi_out: Some(MidiOut { device: "Test Out".into(), chan: 0 }),
        frozen: false,
        harmony_of: None,
    };
    // dense enough to refill the ring during the stall
    let notes: Vec<Note> = (0..3000).flat_map(|step| [60, 61, 62, 63].map(|key| Note::new(id, step as f32, 1.0, Some(key)))).collect();
    let pat = Pattern {
        id: 50,
        name: "wall".into(),
        color: "#fff".into(),
        len: 750.0,
        min_len: 750.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        id: 60,
        track: 0,
        start: 0.0,
        len: 750.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 50,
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
    e.apply(
        &[Op::PutChannel { channel: ch, index: None }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip] }],
        false,
        None,
    )
    .unwrap();
    let events = sink_events();
    wire_stalled_sink(&e, &events, 1500, 40);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    // render for ~1.2 s of wall while the sink is stalled (~1.5 s): the ring fills with
    // the dense pattern and stays full
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1200);
    while std::time::Instant::now() < deadline {
        peak_of(&mut rt, 50);
    }
    // stop inside the stalled window: the flush cannot enter the full ring and stays
    // pending; resume the transport mid-song BEFORE the sink un-stalls, so the transport
    // runs far past beat 8 while the flush waits — the clock must then re-position to the
    // CURRENT interval when the pending flush lands
    e.stop().unwrap();
    e.play(8.0);
    let mut resumed = false;
    for _ in 0..3000 {
        peak_of(&mut rt, 20);
        if events.lock().unwrap().iter().any(|(_, _, b)| b[0] == 0xF2) {
            resumed = true;
            break;
        }
    }
    assert!(resumed, "the clock resumes once the pending flush lands");
    let got = events.lock().unwrap().clone();
    // the initial start (at the downbeat) precedes the resume; the resume itself
    // re-positions to the CURRENT interval and never sends a stale FA behind it
    let fa = got.iter().position(|(_, _, b)| b[0] == 0xFA).expect("the initial start");
    let f2 = got.iter().position(|(_, _, b)| b[0] == 0xF2).expect("the resume");
    assert!(fa < f2, "the initial start came first");
    assert!(!got[f2..].iter().any(|(_, _, b)| b[0] == 0xFA), "no stale FA after the resume");
    let spp_bytes = got[f2].2;
    let spp = spp_bytes[1] as usize | ((spp_bytes[2] as usize) << 7);
    assert!(spp > 32, "the position is the current interval, not the old downbeat's 32: {spp}");
    // no historical burst: the whole stream stays at played-rate (~51 pulses/s of
    // transport), never the skipped beats' worth
    let f8 = got.iter().filter(|(_, _, b)| b[0] == 0xF8).count();
    assert!(f8 < 2000, "no burst of historical pulses: {f8}");
    e.stop().unwrap();
    let _ = peak_of(&mut rt, 4);
}

#[test]
fn the_count_in_downbeat_pulse_fires_with_the_start() {
    // miskibin's follow-up: the pass split at the count-in downbeat rounds to whole
    // frames, and the next pass could start a sub-frame PAST the downbeat — whose pulse
    // then fell below the ceil walk's lower bound and never fired. The start and the
    // downbeat pulse must land together.
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    routed_tone(&e, &wav, None);
    // a tempo whose count-in is NOT a whole number of frames (128/48k divides exactly and
    // never rounds): 4 beats at 137.5 are 83781.8 frames, so the split overshoots a fifth
    // of a frame past the downbeat — exactly the rounding the review flagged
    e.apply(&[Op::SetBpm { bpm: 137.5 }], false, None).unwrap();
    // the count-in only arms when a take is (play(): rec_track.is_some() &&
    // transport.count_in) — without recording, play(0.0) starts AT the downbeat exactly
    // and the split never runs (greptile's catch on 801f1c12)
    e.set_transport(Some(false), Some(true), Some(true), Some(false));
    let events = sink_events();
    wire_sink(&e, &events);
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    // render past the count-in (83782 frames = ~328 blocks of 256) and a beat beyond
    let _ = peak_of(&mut rt, 450);
    // the drain paces delivery by wall-clock due — wait for the start AND the first pulse
    // before reading, so sender timing cannot flake the assertions
    until(|| {
        let got = events.lock().unwrap();
        got.iter().any(|(_, _, b)| b[0] == 0xFA) && got.iter().any(|(_, _, b)| b[0] == 0xF8)
    });
    let got = events.lock().unwrap().clone();
    let fa = got.iter().position(|(_, _, b)| b[0] == 0xFA).expect("the start at the count-in downbeat");
    let fa_due = got[fa].0;
    // transport truth lives in the DUES, not the delivery order: the drain sorts by wall
    // due, and a fast render compresses transport so a pulse pushed by a LATER callback
    // can carry an earlier wall due than the start (measured ~44 samples of inversion,
    // against 300 allowed here). A pulse from the count-in would be due ~84000 samples
    // before the start; the start itself must own a pulse due at the same instant.
    let slack = std::time::Duration::from_secs_f64(300.0 / f64::from(SR));
    let early: Vec<[u8; 3]> = got
        .iter()
        .filter(|(_, _, b)| (*b)[0] == 0xF8 || (*b)[0] == 0xFB || (*b)[0] == 0xF2)
        .filter(|(due, _, _)| *due < fa_due - slack)
        .map(|(_, _, b)| *b)
        .collect();
    assert!(early.is_empty(), "no clock due before the downbeat: {early:?}");
    // the downbeat pulse is due exactly WITH the start — the same callback, the same frame
    // offset, so exact equality, never a wall-time window: a fast render compresses a
    // missed pulse's 1/24-beat lag to ~100 samples, inside any window wide enough to
    // forgive the drain's cross-callback due inversions
    assert!(got.iter().any(|(due, _, b)| b[0] == 0xF8 && *due == fa_due), "the downbeat pulse is due exactly with the start");
    e.stop().unwrap();
    let _ = peak_of(&mut rt, 4);
}
