//! The Chords effect's timeline (`Engine::insert_chords`): the chords of what an insert plays,
//! following the mixer routing, mutes and pattern repeats; audio asks for the model.

use std::sync::Arc;

use wave_engine::chords::Detail;
use wave_engine::*;

/// (bar, keys): one chord per bar, a whole bar long.
const SONG: &[(f32, &[u8])] = &[(0.0, &[48, 64, 67, 72]), (1.0, &[45, 60, 64, 69]), (2.0, &[41, 60, 65, 69]), (3.0, &[43, 59, 62, 65])];

/// A synth channel playing [`SONG`] (a four-bar pattern) into insert `ins` (None: the track's),
/// from a clip `bars` long on track 0. Inserts 1 sends to 2.
fn engine(ins: Option<usize>, bars: f64) -> (Arc<Engine>, Vec<Id>) {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let ids: Vec<Id> = p.inserts.iter().map(|m| m.id).collect();
    p.inserts[1].sends = vec![InsertSend { to: ids[2], gain: 1.0 }];
    p.inserts[1].master = false;
    p.tracks[0].insert = ids[3];
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut q = e.project();
    let ch = q.alloc_id();
    let mut channel = Channel::new(ch, "Keys", "#4f8ef7", ChannelSrc::Synth { synth: SynthState::default() });
    channel.insert = ins.map(|i| ids[i]);
    let pattern = Pattern {
        id: q.alloc_id(),
        name: "Song".into(),
        color: "#4f8ef7".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: SONG.iter().flat_map(|(bar, keys)| keys.iter().map(move |&k| Note::new(ch, bar * 16.0, 16.0, Some(k)))).collect(),
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: q.alloc_id(),
        track: 0,
        start: 0.0,
        len: bars * 4.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pattern.id,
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
    e.apply(&[Op::PutChannel { channel, index: None }, Op::PutPattern { pattern }, Op::PutClips { clips: vec![clip] }], false, None)
        .unwrap();
    (e, ids)
}

fn names(e: &Engine, insert: Id, detail: Detail) -> Vec<(f64, f64, String)> {
    e.insert_chords(insert, detail).unwrap().chords.iter().map(|c| (c.start, c.end, c.name.clone())).collect()
}

#[test]
fn the_insert_a_channel_plays_into_shows_its_chords() {
    let (e, ids) = engine(Some(1), 4.0);
    let want: Vec<(f64, f64, String)> =
        vec![(0.0, 4.0, "C".into()), (4.0, 8.0, "Am".into()), (8.0, 12.0, "F".into()), (12.0, 16.0, "G7".into())];
    assert_eq!(names(&e, ids[1], Detail::Full), want);
    // insert 1 sends to 2, and everything reaches the master
    assert_eq!(names(&e, ids[2], Detail::Full), want);
    assert_eq!(names(&e, ids[0], Detail::Full), want);
    // the track's insert (3) hears nothing: the channel is routed elsewhere
    assert!(names(&e, ids[3], Detail::Full).is_empty());
    let r = e.insert_chords(ids[1], Detail::Simple).unwrap();
    assert_eq!(r.chords.last().unwrap().name, "G");
    assert_eq!(r.pattern_clips, 1);
    assert!(!r.needs_model);
    // piano keys: the root in the bass
    assert!(r.chords.iter().all(|c| c.keys[0] % 12 == c.root && c.from == "notes"));
}

#[test]
fn a_channel_without_its_own_insert_plays_through_the_track() {
    let (e, ids) = engine(None, 4.0);
    assert_eq!(names(&e, ids[3], Detail::Full).len(), 4);
    assert!(names(&e, ids[1], Detail::Full).is_empty());
}

#[test]
fn a_repeating_pattern_repeats_its_chords_and_a_muted_track_has_none() {
    let (e, ids) = engine(Some(1), 8.0);
    let n = names(&e, ids[1], Detail::Full);
    assert_eq!(n.len(), 8);
    assert_eq!(n[4], (16.0, 20.0, "C".into()));
    let mut p = e.project();
    p.tracks[0].muted = true;
    e.apply(&[Op::PutTrack { track: p.tracks[0].clone() }], false, None).unwrap();
    assert!(names(&e, ids[1], Detail::Full).is_empty());
}

#[test]
fn audio_without_the_model_asks_for_it_and_bad_inserts_are_refused() {
    let (e, ids) = engine(Some(1), 4.0);
    let dir = std::env::temp_dir().join(format!("wave-coach-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("song.wav");
    let x: Vec<f32> = (0..48000).flat_map(|i| [0.1 * (i as f32 * 0.05).sin(); 2]).collect();
    sources::write_wav(&wav, &x, 48000).unwrap();
    e.import_audio(std::slice::from_ref(&wav), Some((2, 0.0))).unwrap();
    let audio_ins = e.project().tracks[2].insert;
    let r = e.insert_chords(audio_ins, Detail::Full).unwrap();
    assert!(r.needs_model && r.audio_clips == 1 && r.audio_read == 0 && r.chords.is_empty());
    // the master hears both: the notes still name their chords
    let m = e.insert_chords(ids[0], Detail::Full).unwrap();
    assert!(m.needs_model && m.chords.len() == 4);
    assert!(e.insert_chords(999_999, Detail::Full).is_err());
}

#[test]
fn only_paths_that_carry_sound_count() {
    let (e, ids) = engine(Some(1), 4.0);
    let put = |f: &dyn Fn(&mut Insert)| {
        let mut m = e.project().insert(ids[1]).unwrap().clone();
        f(&mut m);
        e.apply(&[Op::PutInsert { insert: m }], false, None).unwrap();
    };
    // a send at zero carries nothing: insert 2 and the master go quiet, insert 1 still hears it
    put(&|m| m.sends[0].gain = 0.0);
    assert!(names(&e, ids[2], Detail::Full).is_empty());
    assert!(names(&e, ids[0], Detail::Full).is_empty());
    assert_eq!(names(&e, ids[1], Detail::Full).len(), 4);
    // a muted insert passes nothing on, but its own Chords effect still follows it
    put(&|m| {
        m.sends[0].gain = 1.0;
        m.muted = true;
    });
    assert!(names(&e, ids[0], Detail::Full).is_empty());
    assert_eq!(names(&e, ids[1], Detail::Full).len(), 4);
    // straight to the master when it does not route only to its send
    put(&|m| {
        m.muted = false;
        m.sends.clear();
        m.master = true;
    });
    assert_eq!(names(&e, ids[0], Detail::Full).len(), 4);
    assert!(names(&e, ids[2], Detail::Full).is_empty());
}

#[test]
fn notes_outside_the_channels_key_range_never_sound() {
    let (e, ids) = engine(Some(1), 4.0);
    let mut ch = e.project().channels.last().unwrap().clone();
    // only the bass notes (41..48) are in range: single notes name no chord
    ch.func.key_hi = 50;
    e.apply(&[Op::PutChannel { channel: ch, index: None }], false, None).unwrap();
    assert!(names(&e, ids[1], Detail::Full).is_empty());
}
