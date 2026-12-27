//! Chop part 2, joined (build 5): the features of the four part-2 lanes working together
//! through the studio's real paths (the engine, its render, a recorded take, save and open, undo):
//! a recorded controller lane drives Chop's Layer select in playback and in a bounce; a note's
//! MIDI channel picks a group by its `lochan`/`hichan`; a zone at volume 0 plays at its
//! recording's level (older maps exactly as before); a backward loop crossfades its wrap; Felt
//! Keys' Velocity Morph rises to its top layer without a step; saving links a factory kit's
//! recordings; and a pattern's channels and controller lanes go through a MIDI file and back.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Once};

use wave_engine::dsp::suite::chop::presets::{kit_of, PRESETS};
use wave_engine::dsp::suite::chop::{multi, params as cp, Chop, ChopData};
use wave_engine::dsp::suite::cstudio;
use wave_engine::midi::MidiMsg;
use wave_engine::midi_file::{self, OutTrack, SmfCc, SmfNote, TrackMore};
use wave_engine::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
use wave_engine::rt::Rt;
use wave_engine::sources::Audio;
use wave_engine::*;

const SR: u32 = 48_000;
const BLOCK: usize = 256;
/// Seconds per beat at 120 BPM.
const SPB: f64 = 0.5;
const CH: Id = 9100;
const PAT: Id = 9200;

/// One kits cache for the whole test binary.
fn kits_cache() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let dir = std::env::temp_dir().join(format!("wave-chop5b-kits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: set once, before any test of this binary reads it
        unsafe { std::env::set_var("WAVE_CHOP_KITS", &dir) };
    });
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wave-chop5b-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn frames(beats: f64) -> usize {
    (beats * SPB * f64::from(SR)) as usize
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

/// Goertzel power of `hz` in the left channel of interleaved `x`.
fn power(x: &[f32], hz: f32) -> f32 {
    let w = std::f32::consts::TAU * hz / SR as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f32, 0f32);
    let mut n = 0;
    for v in x.chunks(2).map(|f| f[0]) {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
        n += 1;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0) / (n * n).max(1) as f32
}

/// Interleaved frames of beats `[a, b)` of a render from beat 0.
fn span(x: &[f32], a: f64, b: f64) -> &[f32] {
    &x[(2 * frames(a)).min(x.len())..(2 * frames(b)).min(x.len())]
}

fn sine_wav(path: &Path, hz: f32, amp: f32, secs: f32) {
    let data: Vec<f32> = (0..(secs * SR as f32) as usize)
        .flat_map(|i| {
            let y = amp * (std::f32::consts::TAU * hz * i as f32 / SR as f32).sin();
            [y, y]
        })
        .collect();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    wave_engine::sources::write_wav(path, &data, SR).unwrap();
}

fn clip(id: Id, track: u32, source: Id, len: f64) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track,
        start: 0.0,
        len,
        offset: 0.0,
        kind: ClipKind::Pat,
        source,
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
    }
}

fn pattern(notes: Vec<Note>) -> Pattern {
    Pattern {
        id: PAT,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    }
}

/// An empty song at 120 BPM (a plain master; track 1 armed) holding two recordings, 220 Hz
/// and 660 Hz, and a Chop Multi channel playing `map(low, high)` (the sources' names) with
/// `notes` from a 16-beat clip on track 0.
fn studio(tag: &str, map: impl Fn(Id, Id) -> String, notes: impl Fn(Id) -> Vec<Note>, unity: bool) -> (Arc<Engine>, PathBuf) {
    let d = dir(tag);
    let (lo, hi) = (d.join("low.wav"), d.join("high.wav"));
    sine_wav(&lo, 220.0, 0.25, 3.0);
    sine_wav(&hi, 660.0, 0.25, 3.0);
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    p.tracks[1].arm = true;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (ids, _, errs) = e.import_audio(&[lo, hi], None).unwrap();
    assert!(errs.is_empty(), "{errs:?}");
    let chop = ChopState {
        params: [(cp::params()[cp::MODE].id.to_string(), cp::MODE_MULTI as f64)].into_iter().collect(),
        multi: Some(Box::new(ChopMulti { sfz: map(ids[0], ids[1]), unity, ..Default::default() })),
        ..Default::default()
    };
    let mut c = Channel::sampler(CH, "Chop", "#ffd3e6", ids[0]);
    c.root = 60;
    if let ChannelSrc::Sample { chop: slot, .. } = &mut c.src {
        *slot = Some(chop);
    }
    e.apply(
        &[
            Op::PutChannel { channel: c, index: None },
            Op::PutPattern { pattern: pattern(notes(CH)) },
            Op::PutClips { clips: vec![clip(PAT + 1, 0, PAT, 16.0)] },
        ],
        false,
        None,
    )
    .unwrap();
    assert!(cstudio::full(e.project().channel(CH).unwrap()).is_some(), "the map plays a Chop instance");
    (e, d)
}

fn render(e: &Engine, beats: f64) -> Vec<f32> {
    let out = e.render(0.0, beats, 0.0, SR).unwrap();
    assert!(out.iter().all(|x| x.is_finite()));
    out
}

/// `n` frames of the audio thread, block by block; `before(beat)` before each block.
fn run_rt(rt: &mut Rt, n: usize, mut before: impl FnMut(f64)) -> Vec<f32> {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(2 * n);
    let mut done = 0;
    while done < n {
        let k = BLOCK.min(n - done);
        before(done as f64 / f64::from(SR) / SPB);
        rt.process(&mut l[..k], &mut r[..k], None);
        for i in 0..k {
            out.push(l[i]);
            out.push(r[i]);
        }
        done += k;
    }
    out
}

/// Which recording note `i` (one a beat, at beat `i`) plays: true for 660 Hz.
fn high(out: &[f32], i: usize) -> bool {
    let s = span(out, i as f64 + 0.25, i as f64 + 0.75);
    let (a, b) = (power(s, 220.0), power(s, 660.0));
    assert!(a + b > 1e-6, "note {i} sounds");
    b > a
}

/// Layer select on CC 20 (a controller at 0 until moved): 220 Hz below the middle, 660 Hz from it.
fn layered(lo: Id, hi: Id) -> String {
    format!(
        "<control> chop_layer_cc=20 chop_layer_src=cc\n<global> ampeg_release=0.02\n\
         <region> sample=src{lo} pitch_keycenter=60 locc20=0 hicc20=63\n\
         <region> sample=src{hi} pitch_keycenter=60 locc20=64 hicc20=127\n"
    )
}

fn one_a_beat(ch: Id) -> Vec<Note> {
    (0..16).map(|i| Note::new(ch, 4.0 * i as f32, 2.0, Some(60))).collect()
}

#[test]
fn a_recorded_cc_lane_drives_layer_select_in_playback_and_in_a_bounce() {
    let (e, d) = studio("layercc", layered, one_a_beat, true);
    let before = render(&e, 8.0);
    assert!((0..8).all(|i| !high(&before, i)), "CC 20 at rest: the low layer");
    // a take: the controller (a pedal resting at 0, touched before the take) goes up between
    // beats 3 and 4 and stays there
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(CH), true);
    e.midi_event(MidiMsg::Controller { ch: 0, cc: 20, value: 0 });
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    let mut sent = false;
    let _ = run_rt(&mut rt, frames(8.0), |beat| {
        if !sent && beat >= 3.4 {
            e.midi_event(MidiMsg::Controller { ch: 0, cc: 20, value: 110 });
            sent = true;
        }
    });
    let _ = e.stop();
    e.set_transport(None, None, Some(false), None);
    let p = e.project();
    let take = p.clips.iter().find(|c| c.track == 1 && c.kind == ClipKind::Pat).expect("the take");
    let lane = p.patterns.iter().find(|x| x.id == take.source).unwrap().cc_lane(CH, 20).expect("a CC 20 lane").clone();
    assert!(lane.value_at(1.0).unwrap() < 0.01, "the lane holds where the pedal stood up to its move");
    // the bounce: notes after the move play the high layer, the ones before it the low one
    let out = render(&e, 8.0);
    assert!((0..3).all(|i| !high(&out, i)), "before the move");
    assert!((4..8).all(|i| high(&out, i)), "after it: the lane picks the layer");
    // a bounce that starts after the move starts where the knob was
    let late = e.render(5.0, 7.0, 0.0, SR).unwrap();
    let s = &late[2 * frames(0.25)..2 * frames(0.75)];
    assert!(power(s, 660.0) > power(s, 220.0), "chased into the late bounce");
    // the take is one undo step
    assert!(e.undo());
    assert!((0..8).all(|i| !high(&render(&e, 8.0), i)));
    assert!(e.redo());
    // saved and opened: the same lane, the same layers
    let f = d.join("song.synkopa");
    e.save(&f).unwrap();
    e.open(&f).unwrap();
    assert_eq!(e.project().patterns.iter().find(|x| x.id == take.source).unwrap().cc_lane(CH, 20), Some(&lane));
    let again = render(&e, 8.0);
    assert!((4..8).all(|i| high(&again, i)) && (0..3).all(|i| !high(&again, i)));
}

#[test]
fn a_notes_midi_channel_picks_a_group_by_its_lochan_through_the_engine() {
    let map = |lo: Id, hi: Id| {
        format!(
            "<global> ampeg_release=0.02\n<group> lochan=1 hichan=1\n<region> sample=src{lo} pitch_keycenter=60\n\
             <group> lochan=2 hichan=16\n<region> sample=src{hi} pitch_keycenter=60\n"
        )
    };
    // notes alternate MIDI channel 1 and 2 (mch 0 and 1)
    let notes = |ch: Id| (0..8).map(|i| Note { mch: (i % 2) as u8, ..Note::new(ch, 4.0 * i as f32, 2.0, Some(60)) }).collect();
    let (e, d) = studio("lochan", map, notes, true);
    let out = render(&e, 8.0);
    for i in 0..8 {
        assert_eq!(high(&out, i), i % 2 == 1, "note {i} on channel {}", i % 2 + 1);
    }
    let f = d.join("song.synkopa");
    e.save(&f).unwrap();
    e.open(&f).unwrap();
    let again = render(&e, 8.0);
    assert!(again.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-6), "the same after save and open");
    // an edit moving every note to channel 1 is one undo step
    let mut pat = e.project().patterns.iter().find(|x| x.id == PAT).unwrap().clone();
    pat.notes.iter_mut().for_each(|n| n.mch = 0);
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    assert!((0..8).all(|i| !high(&render(&e, 8.0), i)));
    assert!(e.undo());
    assert!(high(&render(&e, 8.0), 1));
}

#[test]
fn a_zone_at_volume_0_plays_at_its_recordings_level_and_older_maps_play_as_before() {
    let map = |lo: Id, _: Id| format!("<region> sample=src{lo} pitch_keycenter=60 amp_veltrack=0 ampeg_release=0.02\n");
    let held = |ch: Id| vec![Note::new(ch, 0.0, 16.0, Some(60))];
    let file = 0.25 / 2f32.sqrt();
    let (e, d) = studio("unity", map, held, true);
    let out = render(&e, 4.0);
    let level = db(rms(span(&out, 0.5, 3.5)) / file);
    assert!(level.abs() < 0.1, "at the file's level: {level:.2} dB");
    // saved and opened, it stays so
    let f = d.join("song.synkopa");
    e.save(&f).unwrap();
    e.open(&f).unwrap();
    assert!(cstudio::chop_state(e.project().channel(CH).unwrap()).unwrap().multi.as_ref().unwrap().unity);
    assert!(render(&e, 4.0).iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-6));
    // an older map (no `unity` in the file) plays 12 dB under, exactly as it always did
    let (old, _) = studio("unity-old", map, held, false);
    let o = render(&old, 4.0);
    let ol = db(rms(span(&o, 0.5, 3.5)) / file);
    assert!((ol + 12.0).abs() < 0.1, "an older map: {ol:.2} dB");
    let json = serde_json::to_string(cstudio::chop_state(old.project().channel(CH).unwrap()).unwrap()).unwrap();
    assert!(!json.contains("unity"), "an older map writes nothing new: {json}");
    // an imported SFZ is a new map: at the file's level
    let sfz = d.join("Lib/One.sfz");
    sine_wav(&d.join("Lib/one.wav"), 220.0, 0.25, 3.0);
    std::fs::write(&sfz, "<region> sample=one.wav pitch_keycenter=60 amp_veltrack=0\n").unwrap();
    let r = e.chop_import(&sfz, None).unwrap();
    assert!(r.chop.multi.as_ref().unwrap().unity);
}

/// A recording whose loop holds a 1 kHz sine that does not fit the loop's length (a jump at
/// every wrap), 3 kHz past it.
fn loop_rec() -> Arc<Audio> {
    let data: Vec<f32> = (0..48_000)
        .flat_map(|i| {
            let t = i as f32 / SR as f32;
            let y = if i < 24_000 {
                0.5 * (std::f32::consts::TAU * 1000.0 * t).sin()
            } else {
                0.5 * (std::f32::consts::TAU * 3000.0 * t).sin()
            };
            [y, y]
        })
        .collect();
    Arc::new(Audio::from_stereo(data, SR, 2))
}

/// Chop playing `text` (sources `src1`) for `n` frames from a note at frame 0 (left channel).
fn held_chop(text: &str, audio: &Arc<Audio>, n: usize) -> Vec<f32> {
    let (bank, info) = multi::build(text, |id| (id == 1).then(|| audio.clone())).unwrap().expect("loaded");
    let mut c = Chop::new();
    let mut v: Vec<f32> = cp::params().iter().map(|d| d.def as f32).collect();
    v[cp::MODE] = cp::MODE_MULTI as f32;
    v[cp::VEL_AMT] = 0.0;
    c.set_values(&v);
    let _ = c.set_data(ChopData::from_multi(None, bank, info));
    c.prepare(SR as f32, BLOCK);
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    let mut at = 0;
    while at < n {
        let end = (at + BLOCK).min(n);
        let ev = [InstEvent { offset: 0, msg: InstMsg::NoteOn { key: 60, vel: 1.0, id: 1, tuning: 0.0 } }];
        let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: 0.0, playing: true };
        c.process(if at == 0 { &ev } else { &[] }, &mut l[at..end], &mut r[at..end], &ctx);
        at = end;
    }
    l
}

fn biggest_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_backward_loop_crossfades_its_wrap_like_a_forward_one() {
    let a = loop_rec();
    let n = 90_000;
    let plain = held_chop("<region> sample=src1 pitch_keycenter=60\n", &a, 20_000);
    let peak = plain[2000..20_000].iter().fold(0f32, |m, x| m.max(x.abs()));
    let smooth = peak * std::f32::consts::TAU * 1000.0 / SR as f32 * 1.05;
    let back = held_chop(
        "<region> sample=src1 pitch_keycenter=60 loop_mode=loop_continuous loop_type=backward loop_start=4000 loop_end=10011\n",
        &a,
        n,
    );
    assert!(biggest_step(&back[12_000..]) > 2.0 * smooth, "a plain backward loop jumps at its wrap");
    let xf = held_chop(
        "<region> sample=src1 pitch_keycenter=60 loop_mode=loop_continuous loop_type=backward loop_crossfade=0.02 loop_start=4000 loop_end=10011\n",
        &a,
        n,
    );
    assert!(rms(&xf[80_000..]) > 0.5 * rms(&plain[2000..20_000]), "still looping at 1.7 s");
    assert!(biggest_step(&xf[12_000..]) <= 1.6 * smooth, "the crossfade hides the wrap: {} vs {smooth}", biggest_step(&xf[12_000..]));
    // the map writes the crossfade out and reads it back
    let text = "<region> sample=src1 loop_mode=loop_continuous loop_type=backward loop_crossfade=0.02 loop_start=4000 loop_end=10011\n";
    let inst = wave_engine::sfz::parse_chop(text, Path::new("")).unwrap();
    assert!((inst.regions[0].loop_crossfade - 0.02).abs() < 1e-6);
}

/// A Chop channel playing kit preset `name` with `notes` `(beat, beats, key, vel)`.
fn kit_channel(e: &Engine, name: &str, notes: &[(f32, f32, u8, f32)]) -> Id {
    let i = PRESETS.iter().position(|p| p.name == name).unwrap();
    let r = e.chop_kit_load(kit_of(i).unwrap(), &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    assert!(r.chop.multi.as_ref().unwrap().unity, "a kit is a new map");
    let mut st = r.chop.clone();
    assert!(cstudio::load_preset(&mut st, i));
    st.multi = r.chop.multi.clone();
    let mut c = Channel::sampler(CH, &r.name, &r.color, r.source_id);
    c.root = r.root;
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(st);
    }
    let ns = notes.iter().map(|&(b, l, k, v)| Note { v, ..Note::new(CH, b * 4.0, l * 4.0, Some(k)) }).collect();
    e.apply(
        &[
            Op::PutChannel { channel: c, index: None },
            Op::PutPattern { pattern: Pattern { len: 64.0, min_len: 64.0, ..pattern(ns) } },
            Op::PutClips { clips: vec![clip(PAT + 1, 0, PAT, 64.0)] },
        ],
        false,
        None,
    )
    .unwrap();
    CH
}

fn song() -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    Engine::new(p, Arc::new(NoPlugins))
}

#[test]
fn felt_keys_morph_rises_to_its_top_layer_without_a_step_and_saving_links_its_recordings() {
    kits_cache();
    let e = song();
    // C4 every two beats from velocity 100 up to 127
    let vels: Vec<f32> = (100..=127).step_by(3).chain([127]).map(|v| v as f32 / 127.0).collect();
    let notes: Vec<(f32, f32, u8, f32)> = vels.iter().enumerate().map(|(i, &v)| (2.0 * i as f32, 1.0, 60, v)).collect();
    let id = kit_channel(&e, "Felt Keys", &notes);
    let beats = 2.0 * vels.len() as f64 + 2.0;
    let out = render(&e, beats);
    // each note's opening (its first 0.2 s)
    let open: Vec<f32> = (0..vels.len()).map(|i| db(rms(span(&out, 2.0 * i as f64, 2.0 * i as f64 + 0.4)))).collect();
    for w in open.windows(2) {
        assert!(w[1] - w[0] > -0.3 && w[1] - w[0] < 1.5, "Morph rises smoothly to the top layer: {open:?}");
    }
    // saved from an unsaved song: the project's copies of the kit are links of the cache's files
    let d = dir("felt-save");
    let f = d.join("p.synkopa");
    e.save(&f).unwrap();
    let m = cstudio::chop_state(e.project().channel(id).unwrap()).unwrap().multi.clone().unwrap();
    let sid = multi::sources(&m.sfz).unwrap()[0];
    let path = e.project().sources.iter().find(|s| s.id == sid).unwrap().path.clone();
    assert!(Path::new(&path).starts_with(d.join("p Audio")), "{path} is the project's media");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert!(std::fs::metadata(&path).unwrap().nlink() >= 2, "linked, not copied");
    }
    e.open(&f).unwrap();
    let again = render(&e, beats);
    assert!(again.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-6), "the same after save and open");
}

#[test]
fn a_patterns_channels_and_controller_lanes_survive_a_midi_file() {
    // the multitimbral song: notes on MIDI channels 1 and 2, a CC 20 lane jumping up at beat 3.5
    let notes = |ch: Id| (0..8).map(|i| Note { mch: u8::from(i >= 4), ..Note::new(ch, 4.0 * i as f32, 2.0, Some(60)) }).collect();
    let (e, _) = studio("midifile", layered, notes, true);
    let mut pat = e.project().patterns.iter().find(|x| x.id == PAT).unwrap().clone();
    pat.cc = vec![CcLane {
        ch: CH,
        cc: 20,
        points: vec![
            AutoPoint::at(0.0, 0.1),
            AutoPoint::at(3.5, 0.1),
            AutoPoint { t: 3.5, v: 0.9, tension: 0.0, shape: CurveShape::Hold },
            AutoPoint::at(16.0, 0.9),
        ],
    }];
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    let out = render(&e, 8.0);
    assert!((0..3).all(|i| !high(&out, i)) && (4..8).all(|i| high(&out, i)));
    // written as the app's export writes a pattern: each note on its own channel, the lane as CCs
    let ns: Vec<(SmfNote, u8)> = pat
        .notes
        .iter()
        .map(|n| (SmfNote { key: 60, vel: 127, start: f64::from(n.step) / 4.0, len: f64::from(n.len) / 4.0 }, n.mch))
        .collect();
    let ccs: Vec<SmfCc> = wave_engine::midi::cc_lane_events(&pat.cc[0].points, 0.0, pat.len)
        .into_iter()
        .map(|(beat, value)| SmfCc { beat, cc: 20, value })
        .collect();
    let tracks = [OutTrack { name: "Chop".into(), channel: 0, program: None, notes: ns.iter().map(|n| n.0).collect() }];
    let more = [TrackMore { note_channels: ns.iter().map(|n| n.1).collect(), ccs }];
    let f = midi_file::parse(&midi_file::write_more(&[(0.0, 120.0)], "Song", &tracks, &[], &more).unwrap()).unwrap();
    assert_eq!(f.parts.iter().map(|p| p.channel).collect::<Vec<_>>(), [0, 1], "the two MIDI channels come back");
    // read back as the app's Import into the channel reads it: every note with its part's
    // channel, every part's moves as the channel's lanes
    let mut back = pattern(vec![]);
    for part in &f.parts {
        back.notes.extend(
            part.notes
                .iter()
                .map(|n| Note { mch: part.channel, ..Note::new(CH, (n.start * 4.0) as f32, (n.len * 4.0) as f32, Some(n.key)) }),
        );
    }
    let mut moves: Vec<SmfCc> = f.parts.iter().flat_map(|p| p.ccs.iter().copied()).collect();
    moves.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    back.cc = wave_engine::midi::file_cc_lanes(&moves, CH);
    assert_eq!(back.cc.len(), 1);
    e.apply(&[Op::PutPattern { pattern: back }], false, None).unwrap();
    let again = render(&e, 8.0);
    for i in 0..8 {
        assert_eq!(high(&again, i), high(&out, i), "note {i} plays the same layer after the round trip");
    }
    let d = db(rms(&again.iter().zip(&out).map(|(a, b)| a - b).collect::<Vec<_>>()));
    assert!(d < db(rms(&out)) - 40.0, "and sounds the same: {d:.1} dB of difference");
}
