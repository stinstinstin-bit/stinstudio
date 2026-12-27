use super::*;
use crate::model::{Channel, ChannelSrc, Pattern};
use serde_json::json;

const SYNTH: Id = 5001;

fn project() -> Project {
    let mut p = Project::routed();
    p.clips.clear();
    p.patterns.clear();
    p.channels.retain(|_| false);
    p.channels.push(Channel::new(SYNTH, "Lead", "#c4a9ee", ChannelSrc::Synth { synth: Default::default() }));
    p.key = None;
    p
}

/// A pattern of chords: each chord a bar of whole notes (MIDI keys), on the synth.
fn add_chords(p: &mut Project, id: Id, chords: &[&[u8]]) {
    let notes: Vec<_> = chords
        .iter()
        .enumerate()
        .flat_map(|(i, ch)| ch.iter().map(move |k| json!({ "ch": SYNTH, "step": i * 16, "len": 16, "p": k })))
        .collect();
    let mut pat: Pattern = serde_json::from_value(json!({ "id": id, "name": "Chords", "color": "#e0a3da", "notes": notes })).unwrap();
    pat.fit_len();
    p.patterns.push(pat);
}

fn place(p: &mut Project, id: Id, pattern: Id, track: u32, start: f64, len: f64) {
    p.clips.push(
        serde_json::from_value(json!({ "id": id, "track": track, "start": start, "len": len, "offset": 0, "kind": "pat", "ref": pattern, "muted": false, "gain": 0, "fadeIn": 0, "fadeOut": 0, "pan": 0, "norm": false, "rev": false })).unwrap(),
    );
}

fn guess(p: &Project) -> ProjectKey {
    decide(p, note_chroma(p), ([0.0; 12], 0, 0), 0.0)
}

// i–iv–v–i in A minor and I–IV–V–I in C major / D minor, with the melody's notes
const A_MINOR: [&[u8]; 4] = [&[57, 60, 64, 69], &[50, 57, 62, 65], &[52, 59, 64, 68], &[57, 60, 64, 72]];
const C_MAJOR: [&[u8]; 4] = [&[48, 60, 64, 67], &[53, 60, 65, 69], &[55, 59, 62, 67], &[48, 60, 64, 72]];
const D_MINOR: [&[u8]; 4] = [&[50, 62, 65, 69], &[55, 62, 67, 70], &[57, 61, 64, 69], &[50, 62, 65, 74]];

#[test]
fn a_song_with_no_key_is_offered_the_key_its_chords_are_in() {
    let mut p = project();
    add_chords(&mut p, 1, &A_MINOR);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    let k = guess(&p);
    assert_eq!(k.suggestion, Some(KeyName { root: 9, minor: true }), "{k:?}");
    assert_eq!(k.current, None);
    assert_eq!(k.notes, 16);
}

#[test]
fn the_key_that_is_set_and_fits_is_left_alone() {
    let mut p = project();
    add_chords(&mut p, 1, &C_MAJOR);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    p.key = Some(0);
    p.scale = 1;
    assert_eq!(guess(&p).suggestion, None);
    // a pentatonic of the same key and mode counts as the same key
    p.scale = 3;
    assert_eq!(guess(&p).suggestion, None);
}

#[test]
fn a_song_that_moves_to_another_key_gets_the_update() {
    let mut p = project();
    add_chords(&mut p, 1, &C_MAJOR);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    p.key = Some(0);
    p.scale = 1;
    assert_eq!(guess(&p).suggestion, None);
    // the song grows: the new section in D minor is most of it now
    add_chords(&mut p, 2, &D_MINOR);
    for (i, at) in [16.0, 32.0, 48.0].into_iter().enumerate() {
        place(&mut p, 20 + i as Id, 2, 0, at, 16.0);
    }
    let k = guess(&p);
    assert_eq!(k.suggestion, Some(KeyName { root: 2, minor: true }), "{k:?}");
    assert_eq!(k.current, Some(KeyName { root: 0, minor: false }));
    // muting the new section's track... it is on the same track: mute the clips instead
    for c in p.clips.iter_mut().filter(|c| c.source == 2) {
        c.muted = true;
    }
    assert_eq!(guess(&p).suggestion, None, "muted clips are not heard");
}

#[test]
fn patterns_not_on_the_playlist_count_until_something_is_placed() {
    let mut p = project();
    add_chords(&mut p, 1, &A_MINOR);
    // nothing placed: the Rack's patterns are the song so far
    assert_eq!(guess(&p).suggestion, Some(KeyName { root: 9, minor: true }));
    // once the Playlist has the C major pattern, the unplaced A minor one no longer counts
    add_chords(&mut p, 2, &C_MAJOR);
    place(&mut p, 10, 2, 0, 0.0, 16.0);
    assert_eq!(guess(&p).suggestion, Some(KeyName { root: 0, minor: false }));
}

#[test]
fn drums_and_too_few_notes_suggest_nothing() {
    let mut p = project();
    // a kick of the standard library on every beat
    let kick = crate::factory::source(&mut p, "kick-studio.flac").unwrap();
    p.channels.push(Channel::sampler(5002, "Kick", "#e0a3da", kick));
    let notes: Vec<_> = (0..16).map(|i| json!({ "ch": 5002, "step": i * 4, "len": 1 })).collect();
    let mut pat: Pattern = serde_json::from_value(json!({ "id": 1, "name": "Beat", "color": "#e0a3da", "notes": notes })).unwrap();
    pat.fit_len();
    p.patterns.push(pat);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    let k = guess(&p);
    assert_eq!((k.key.is_none(), k.suggestion, k.notes), (true, None, 0), "{k:?}");
    // three notes of a melody: not enough to tell
    add_chords(&mut p, 2, &[&[57, 60, 64]]);
    place(&mut p, 11, 2, 1, 0.0, 4.0);
    assert_eq!(guess(&p).suggestion, None);
}

#[test]
fn a_pitch_correct_key_is_the_current_one_when_none_is_set() {
    let mut p = project();
    add_chords(&mut p, 1, &A_MINOR);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    let fx: crate::model::Fx =
        serde_json::from_value(json!({ "id": 900, "type": "tune", "bypass": false, "params": { "key": 9, "scale": 2 } })).unwrap();
    p.inserts[1].fx.push(fx);
    let k = guess(&p);
    assert_eq!(k.current, Some(KeyName { root: 9, minor: true }));
    assert_eq!(k.suggestion, None);
}

/// The demo song (OBSIDIAN 2093) is set to D# minor; its own notes agree, so no update shows.
#[test]
fn the_demo_song_is_not_told_to_change_its_key() {
    let p = crate::demo::obsidian_project();
    let k = guess(&p);
    let est = k.key.as_ref().expect("the demo has melodies");
    eprintln!("demo: set {:?} {} found {} {} conf {:.2} notes {}", p.key, p.scale, est.root, est.minor, est.confidence, k.notes);
    assert_eq!(k.suggestion, None, "{k:?}");
    // with its key cleared, the notes alone find D# minor again
    let mut q = p.clone();
    q.key = None;
    q.inserts.iter_mut().for_each(|i| i.fx.retain(|f| f.kind != FxKind::Tune));
    assert_eq!(guess(&q).suggestion, Some(KeyName { root: 3, minor: true }));
}

/// Review: muting every pattern clip does not bring the Rack's patterns back into the analysis.
#[test]
fn muted_clips_do_not_bring_the_rack_back() {
    let mut p = project();
    add_chords(&mut p, 1, &A_MINOR);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    p.clips[0].muted = true;
    let k = guess(&p);
    assert_eq!((k.notes, k.suggestion), (0, None), "{k:?}");
}

/// Review: notes nobody hears (muted notes, channels silenced by another channel's Solo) do not count.
#[test]
fn unheard_notes_do_not_count() {
    let mut p = project();
    add_chords(&mut p, 1, &A_MINOR);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    for n in p.patterns[0].notes.iter_mut() {
        n.muted = true;
    }
    assert_eq!(guess(&p).notes, 0);
    for n in p.patterns[0].notes.iter_mut() {
        n.muted = false;
    }
    // another channel soloed: the synth is silent
    p.channels.push(Channel::new(5003, "Bass", "#c4a9ee", ChannelSrc::Synth { synth: Default::default() }));
    p.channels[1].solo = true;
    assert_eq!(guess(&p).notes, 0);
}

/// Review: a clip trimmed to one section counts only the notes it plays.
#[test]
fn a_trimmed_clip_counts_only_its_own_section() {
    let mut p = project();
    // bars 1–4 in C major, bars 5–8 in D minor, one pattern
    let both: Vec<&[u8]> = C_MAJOR.iter().chain(D_MINOR.iter()).copied().collect();
    add_chords(&mut p, 1, &both);
    p.key = Some(0);
    p.scale = 1;
    // the clip plays only the first 16 beats (the C major half)
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    let k = guess(&p);
    assert_eq!(k.notes, 16, "{k:?}");
    assert_eq!(k.suggestion, None);
    // the same pattern from its D minor half (offset 16), played three times over
    p.clips.clear();
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    p.clips[0].offset = 16.0;
    assert_eq!(guess(&p).suggestion, Some(KeyName { root: 2, minor: true }));
}

/// Review: a song set to a mode is not told to move to the key that shares its notes (D dorian
/// music sounds like C major / A minor to the key profiles).
#[test]
fn a_mode_is_not_nagged_towards_its_parent_major() {
    let mut p = project();
    add_chords(&mut p, 1, &C_MAJOR);
    place(&mut p, 10, 1, 0, 0.0, 16.0);
    p.key = Some(2);
    p.scale = 7; // D dorian: C major's notes
    assert_eq!(guess(&p).suggestion, None, "{:?}", guess(&p));
    // E phrygian, F lydian, G mixolydian likewise
    for (root, scale) in [(4, 8), (5, 10), (7, 11)] {
        p.key = Some(root);
        p.scale = scale;
        assert_eq!(guess(&p).suggestion, None, "scale {scale}");
    }
    // but a mode of another major still gets the update
    p.key = Some(1);
    p.scale = 7; // C# dorian: B major's notes
    assert!(guess(&p).suggestion.is_some());
}
