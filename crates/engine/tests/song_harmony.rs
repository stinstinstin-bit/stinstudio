//! Auto chords: chords for what the Playlist plays in a range, from pattern notes and audio.

use std::sync::Arc;

use wave_engine::harmonize::{HarmonyStyle, KeyChoice};
use wave_engine::*;

fn pattern(id: Id, len: f64, notes: Vec<Note>) -> Pattern {
    Pattern {
        id,
        name: format!("P{id}"),
        color: "#e0a3da".into(),
        len,
        min_len: 4.0,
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

fn pat_clip(id: Id, track: u32, start: f64, len: f64, pat: Id) -> Clip {
    Clip {
        id,
        track,
        start,
        len,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pat,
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
        root: model::CLIP_ROOT,
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        group: None,
    }
}

fn note(ch: Id, step: f32, len: f32, key: u8) -> Note {
    Note::new(ch, step, len, Some(key))
}

const SYNTH: Id = 9001;
const CHORDS: Id = 9002;

/// Twinkle (C C G G | A A G– | F F E E | D D C–) on a synth, one pattern placed at bar 2, a
/// kick drum sample playing along in the same pattern, and a chord channel with a stray note.
fn twinkle_song() -> Project {
    let mut p = Project::routed();
    p.channels.push(Channel::new(SYNTH, "Lead", "#e0a3da", ChannelSrc::Synth { synth: SynthState::default() }));
    p.channels
        .push(Channel { harmony_of: Some(77), ..Channel::new(CHORDS, "Chords", "#eba9cf", ChannelSrc::Keys { keys: Default::default() }) });
    let drum = p.channels.iter().find(|c| matches!(c.src, ChannelSrc::Sample { .. })).expect("the starter kit has a drum").id;
    let mut notes = vec![];
    let mut step = 0.0;
    for (keys, len) in [
        (vec![60u8, 60, 67, 67], 4.0),
        (vec![69, 69], 4.0),
        (vec![67], 8.0),
        (vec![65, 65, 64, 64], 4.0),
        (vec![62, 62], 4.0),
        (vec![60], 8.0),
    ] {
        for k in keys {
            notes.push(note(SYNTH, step, len, k));
            step += len;
        }
    }
    for b in 0..16 {
        notes.push(note(drum, b as f32 * 4.0, 1.0, 60));
    }
    p.patterns.push(pattern(76, 16.0, notes));
    p.patterns.push(pattern(77, 16.0, vec![note(CHORDS, 0.0, 1.0, 61)]));
    let n = p.clips.len() as Id;
    p.clips.push(pat_clip(5000 + n, 0, 4.0, 16.0, 76));
    p.clips.push(pat_clip(5001 + n, 1, 4.0, 16.0, 77));
    p
}

fn engine(p: Project) -> Arc<Engine> {
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    e.set_project(p, None, None).unwrap();
    e
}

#[test]
fn the_melody_is_what_melodic_channels_play_in_the_range() {
    let e = engine(twinkle_song());
    let m = e.song_melody(4.0, 20.0);
    // the 14 Twinkle notes, from the range start; no drum hits, no chord channel notes
    assert_eq!(m.len(), 14, "{m:?}");
    assert!((m[0].start - 0.0).abs() < 1e-9 && m[0].key == 60);
    assert!(m.iter().all(|n| n.key != 61), "the chord channel is not melody");
    // only the part inside the range
    let half = e.song_melody(12.0, 20.0);
    assert_eq!(half.len(), 7);
    assert!((half[0].start - 0.0).abs() < 1e-9 && half[0].key == 65, "{half:?}");
}

#[test]
fn a_note_held_over_the_range_start_is_heard_for_what_is_left_of_it() {
    let e = engine(twinkle_song());
    // the half-note G sounds at song beats 10..12: a range from beat 11 hears its second half
    let m = e.song_melody(11.0, 20.0);
    assert_eq!(m.len(), 8, "{m:?}");
    assert!(m[0].key == 67 && m[0].start.abs() < 1e-9 && (m[0].len - 1.0).abs() < 1e-9, "{m:?}");
    // one that ended exactly at the start is not
    assert_eq!(e.song_melody(12.0, 20.0)[0].key, 65);
}

#[test]
fn a_pattern_melody_on_the_playlist_gets_tonic_chords_and_a_cadence() {
    let mut p = twinkle_song();
    p.key = Some(0);
    p.scale = 1;
    let e = engine(p);
    let plan = e.harmonize_song(4.0, 20.0, KeyChoice::Project, HarmonyStyle::Basic, 1).unwrap();
    assert_eq!((plan.root, plan.minor, plan.inferred), (0, false, false));
    assert_eq!(plan.alternatives.len(), 3);
    let best = &plan.alternatives[0];
    assert_eq!(best.chords.len(), 4);
    assert!((best.chords[0].start - 0.0).abs() < 1e-9, "beats count from the range start");
    assert_eq!(best.chords[0].roman, "I");
    assert_eq!(best.chords[3].roman, "I");
    // the notes are pattern steps from the range start
    assert!(best.notes.iter().all(|n| n.step >= 0.0 && n.step + n.len <= 64.0 + 1e-6));
}

#[test]
fn with_no_key_set_the_key_comes_from_the_song() {
    let e = engine(twinkle_song());
    let plan = e.harmonize_song(4.0, 20.0, KeyChoice::Project, HarmonyStyle::Basic, 1).unwrap();
    assert_eq!((plan.root, plan.minor), (0, false));
    assert!(plan.inferred);
}

#[test]
fn an_empty_range_is_refused_with_its_reason() {
    let e = engine(twinkle_song());
    let err = e.harmonize_song(100.0, 116.0, KeyChoice::Project, HarmonyStyle::Basic, 1).unwrap_err();
    assert!(err.to_string().contains("nothing melodic"), "{err}");
    assert!(e.harmonize_song(8.0, 4.0, KeyChoice::Project, HarmonyStyle::Basic, 1).is_err());
    assert!(e.harmonize_song(4.0, 20.0, KeyChoice::Project, HarmonyStyle::Basic, 3).is_err());
}

/// The Pluck Eerie loop (A minor) as an audio clip under an 808: its notes are heard and the
/// chords fit them — every chord of every alternative is diatonic to A minor, the best one
/// resolving to the tonic.
#[test]
fn an_audio_loop_is_harmonized_from_what_it_sounds_like() {
    let dir = std::env::temp_dir().join(format!("wave-songharm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    for (file, at) in [("loop-pluck-eerie-140-amin.ogg", 0.0), ("bass-808.flac", 0.0), ("bass-808.flac", 4.0)] {
        let f = factory::file(file).unwrap();
        let path = dir.join(format!("{at}-{file}"));
        std::fs::write(&path, f.bytes).unwrap();
        e.import_audio(&[path], Some((0, at))).unwrap();
    }
    let mut p = e.project();
    p.key = Some(9);
    p.scale = 2;
    let pluck = p.clips.iter().find(|c| c.kind == ClipKind::Audio).unwrap().clone();
    e.set_project(p, None, None).unwrap();
    let melody = e.song_melody(0.0, pluck.len);
    assert!(melody.len() > 20, "the pluck's frames are heard: {}", melody.len());
    let plan = e.harmonize_song(0.0, pluck.len, KeyChoice::Project, HarmonyStyle::Basic, 1).unwrap();
    assert_eq!((plan.root, plan.minor), (9, true));
    let a_minor = [9u8, 11, 0, 2, 4, 5, 7];
    assert_eq!(plan.alternatives[0].chords.last().unwrap().roman, "i", "{:?}", plan.alternatives[0].chords);
    for alt in &plan.alternatives {
        for n in &alt.notes {
            assert!(a_minor.contains(&(n.key % 12)), "{} is not in A minor: {:?}", n.key, alt.chords);
        }
    }
    // the loop's motif is harmonically static: the choices still move rather than hold one chord
    assert!(
        plan.alternatives.iter().all(|alt| alt.chords.windows(2).any(|w| w[0].name != w[1].name)),
        "{:?}",
        plan.alternatives.iter().map(|a| &a.roman).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_ends_where_its_trimmed_clip_does() {
    let mut p = Project::routed();
    p.channels.push(Channel::new(SYNTH, "Lead", "#e0a3da", ChannelSrc::Synth { synth: SynthState::default() }));
    // an 8-beat note in a clip trimmed to one bar
    p.patterns.push(pattern(76, 8.0, vec![note(SYNTH, 0.0, 32.0, 69)]));
    p.clips.push(pat_clip(6000, 0, 0.0, 4.0, 76));
    let e = engine(p);
    let m = e.song_melody(0.0, 16.0);
    assert_eq!(m.len(), 1);
    assert!((m[0].len - 4.0).abs() < 1e-9, "{m:?}");
}

#[test]
fn a_range_longer_than_the_harmonizer_plans_is_refused() {
    let e = engine(twinkle_song());
    let slots = wave_engine::harmonize::MAX_SLOTS as f64;
    // one chord per 4/4 bar fits MAX_SLOTS bars; two per bar half that
    let err = e.harmonize_song(4.0, 4.0 + 4.0 * slots + 4.0, KeyChoice::Project, HarmonyStyle::Basic, 1).unwrap_err();
    assert!(err.to_string().contains("too long"), "{err}");
    let err = e.harmonize_song(4.0, 4.0 + 2.0 * slots + 4.0, KeyChoice::Project, HarmonyStyle::Basic, 2).unwrap_err();
    assert!(err.to_string().contains("too long"), "{err}");
    assert!(e.harmonize_song(4.0, 4.0 + 2.0 * slots, KeyChoice::Project, HarmonyStyle::Basic, 2).is_ok());
}

/// The pluck loop as an audio clip, and the engine holding it.
fn pluck_engine(tag: &str) -> (Arc<Engine>, Clip) {
    let dir = std::env::temp_dir().join(format!("wave-songharm-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let f = factory::file("loop-pluck-eerie-140-amin.ogg").unwrap();
    let path = dir.join("pluck.ogg");
    std::fs::write(&path, f.bytes).unwrap();
    e.import_audio(&[path], Some((0, 0.0))).unwrap();
    let clip = e.project().clips.iter().find(|c| c.kind == ClipKind::Audio).unwrap().clone();
    (e, clip)
}

fn with_clip(e: &Engine, clip: Clip) {
    let mut p = e.project();
    let id = clip.id;
    *p.clips.iter_mut().find(|c| c.id == id).unwrap() = clip;
    e.set_project(p, None, None).unwrap();
}

/// Sum of heard strength per pitch class.
fn classes(m: &[wave_engine::harmonize::MelodyNote]) -> [f64; 12] {
    let mut h = [0.0; 12];
    for n in m {
        h[(n.key % 12) as usize] += n.vel;
    }
    h
}

#[test]
fn a_resampled_clip_is_heard_at_the_pitch_its_speed_gives_it() {
    let (e, clip) = pluck_engine("resample");
    let plain = classes(&e.song_melody(0.0, clip.len));
    // at two-thirds speed the loop sounds seven semitones lower
    let slow = Clip { resample: true, stretch: 1.5, len: clip.len * 1.5, ..clip.clone() };
    with_clip(&e, slow.clone());
    let heard = classes(&e.song_melody(0.0, slow.len));
    for k in 0..12 {
        let down = heard[(k + 12 - 7) % 12];
        assert!((down - plain[k]).abs() < 1e-6 * plain[k].max(1.0), "class {k}: {down} vs {}", plain[k]);
    }
}

#[test]
fn a_warped_clip_places_its_notes_where_the_markers_play_them() {
    let (e, clip) = pluck_engine("warp");
    let spb = 60.0 / e.project().bpm;
    let before = |m: &[wave_engine::harmonize::MelodyNote], beat: f64| m.iter().filter(|n| n.start < beat - 1e-9).count();
    let plain = e.song_melody(0.0, clip.len);
    // the source's first second is stretched to one and a half
    with_clip(&e, Clip { warp: vec![WarpPoint { at: 1.0, to: 1.5 }], ..clip.clone() });
    let warped = e.song_melody(0.0, clip.len);
    assert!(before(&plain, 1.0 / spb) > 0);
    assert_eq!(before(&warped, 1.5 / spb), before(&plain, 1.0 / spb));
}
