//! The Chords effect: the chords of everything a mixer insert plays, on the project's beats, so
//! its window can show the chord sounding now and the one coming next (with how to play both).
//!
//! Two kinds of material reach an insert:
//!
//! * **notes** of pattern clips (channels routed to it, or to an insert sending into it): their
//!   chords are known exactly. Each beat is named from the pitch classes sounding in it
//!   ([`name_chord`]); a beat without a chord (a rest, a melody alone) keeps the chord before
//!   it for up to a bar, the way a lead sheet holds a chord until the next one;
//! * **audio clips**: what the chord model hears ([`crate::chords`]), decoded like the
//!   *Detect tempo and key → Chords* tab does.
//!
//! Where both cover a beat the notes win (they are exact); overlapping audio clips are layered
//! longest clip first ([`uncovered`]) (the full song over a short stem). Everything here is pure: the engine
//! gathers the material ([`crate::engine::Engine::insert_chords`]).

use serde::Serialize;

use crate::chords::{chord_name, voice, ChordSegment, Detail, Quality, QUALITIES};
use crate::model::{ChannelSrc, ClipKind, Id, Project};

/// One chord of the insert's timeline.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachChord {
    /// Project beats.
    pub start: f64,
    pub end: f64,
    /// Pitch class, 0 = C.
    pub root: u8,
    pub quality: Quality,
    /// "Bbmaj7".
    pub name: String,
    /// 0..1 (1 for chords read from notes).
    pub confidence: f32,
    /// How a pianist plays it from a lead sheet ([`voice`]): the root in the bass, then the
    /// chord tones close together, each chord in the inversion nearest the one before.
    pub keys: Vec<u8>,
    /// Where it was read: "notes" or "audio".
    pub from: &'static str,
}

/// `chords_insert`: the chords an insert plays.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InsertChords {
    pub insert_id: Id,
    pub detail: Detail,
    /// Spelled with flats.
    pub flats: bool,
    pub chords: Vec<CoachChord>,
    /// Audio clips that play into the insert, and how many of them were read.
    pub audio_clips: usize,
    pub audio_read: usize,
    /// Pattern clips whose pitched notes play into the insert.
    pub pattern_clips: usize,
    /// Audio clips play into the insert but the chord model is not installed.
    pub needs_model: bool,
}

/// Whether insert `from` is heard on insert `target` through paths that carry sound: every insert
/// on the way (`from` included, `target` not) is heard (`heard`: [`crate::routing::audible`], by
/// index) with its fader up, and passes on through a send above zero or its output to the master.
pub fn feeds(p: &Project, heard: &[bool], from: Id, target: Id) -> bool {
    let master = p.inserts.first().map(|m| m.id);
    let mut stack = vec![from];
    let mut seen: Vec<Id> = vec![];
    while let Some(x) = stack.pop() {
        if x == target {
            return true;
        }
        if seen.contains(&x) {
            continue;
        }
        seen.push(x);
        let Some(i) = p.inserts.iter().position(|m| m.id == x) else { continue };
        let m = &p.inserts[i];
        if !heard.get(i).copied().unwrap_or(false) || m.vol <= 0.0 {
            continue;
        }
        stack.extend(m.sends.iter().filter(|s| s.gain > 0.0).map(|s| s.to));
        if m.master && Some(x) != master {
            stack.extend(master);
        }
    }
    false
}

/// A sounding note on the timeline: project beats, MIDI key, velocity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sounding {
    pub start: f64,
    pub end: f64,
    pub key: u8,
    pub vel: f32,
}

/// Most beats read from notes (a 1-step pattern under a 2000-bar clip says nothing new).
const MAX_BEATS: f64 = 8192.0;

/// The pitched notes the pattern clips play into `target`, as playback hears them (audible
/// tracks and channels, the pattern repeating inside each clip, channel loops expanded), and
/// how many pattern clips brought any.
pub fn sounding_notes(p: &Project, target: Id) -> (Vec<Sounding>, usize) {
    let any_track_solo = p.tracks.iter().any(|t| t.solo);
    let any_chan_solo = p.channels.iter().any(|c| c.solo);
    let heard = crate::routing::audible(p);
    let mut out = vec![];
    let mut clips = 0;
    for c in p.clips.iter().filter(|c| c.kind == ClipKind::Pat && !c.muted) {
        let Some(tr) = p.tracks.get(c.track as usize) else { continue };
        if !p.track_audible_with(tr, any_track_solo) {
            continue;
        }
        let Some(pat) = p.patterns.iter().find(|x| x.id == c.source) else { continue };
        let notes = crate::model::played_notes(pat);
        let plen = pat.len.max(0.25);
        let (from, to) = (c.offset.max(0.0), c.offset.max(0.0) + c.len.clamp(0.0, MAX_BEATS));
        let before = out.len();
        let mut k = (from / plen).floor();
        while k * plen < to {
            for n in &notes {
                let at = k * plen + f64::from(n.step) / 4.0;
                if at < from || at >= to {
                    continue;
                }
                let Some(ch) = p.channels.iter().find(|x| x.id == n.ch) else { continue };
                if ch.mute || (any_chan_solo && !ch.solo) {
                    continue;
                }
                if !feeds(p, &heard, ch.insert.filter(|id| p.insert(*id).is_some()).unwrap_or(tr.insert), target) {
                    continue;
                }
                // a note is cut at its clip's end like playback cuts it
                let start = c.start + at - from;
                let end = (start + (f64::from(n.len) / 4.0).max(1.0 / 16.0)).min(c.start + c.len);
                // what the channel's Scale and Chord make of it; outside its key range a note
                // never sounds
                let f = crate::chanfunc::resolved(p, ch);
                for &(played, vel) in crate::chanfunc::voice(&f, n.p.unwrap_or(ch.root), n.v).as_slice() {
                    let Some(key) = sounding_key(p, ch, played) else { continue };
                    out.push(Sounding { start, end, key, vel: vel.max(0.05) });
                }
            }
            k += 1.0;
        }
        if out.len() > before {
            clips += 1;
        }
    }
    (out, clips)
}

/// The key a note sounds at, when the channel plays pitches (see `project_key::pitch_class`):
/// drum and unknown samples say nothing about chords.
fn sounding_key(p: &Project, ch: &crate::model::Channel, key: u8) -> Option<u8> {
    match &ch.src {
        ChannelSrc::Sample { source, sampler, slices, .. } => {
            if !slices.is_empty() {
                return None;
            }
            let src = p.sources.iter().find(|s| s.id == *source)?;
            let f = crate::factory::embedded(&src.path).filter(|f| f.pitched)?;
            u8::try_from(f.root as i32 + key as i32 - ch.root as i32 + sampler.semi as i32).ok()
        }
        _ => Some(key),
    }
}

/// The chord a set of sounding pitch classes spells (`w`: weight per pitch class, `bass`: the
/// lowest one), or `None` for a melody, an interval or a cluster. At least three chord tones
/// must sound (the third or the suspension among them) and carry most of the weight; the bass
/// breaks ties (C E G A is C6 → C over C, Am7 over A).
pub fn name_chord(w: &[f32; 12], bass: Option<u8>) -> Option<(u8, Quality)> {
    let total: f32 = w.iter().sum();
    if total <= 0.0 || w.iter().filter(|x| **x > 0.0).count() < 3 {
        return None;
    }
    let mut best: Option<(f32, u8, Quality)> = None;
    for root in 0..12u8 {
        if w[root as usize] <= 0.0 {
            continue;
        }
        for &q in QUALITIES.iter() {
            let tones: Vec<usize> = q.intervals().iter().map(|i| (root + i) as usize % 12).collect();
            let present = tones.iter().filter(|&&t| w[t] > 0.0).count();
            // the third (or the 2nd/4th of a sus chord) defines the chord
            if present < 3 || w[tones[1]] <= 0.0 {
                continue;
            }
            let covered: f32 = tones.iter().map(|&t| w[t]).sum::<f32>() / total;
            if covered < 0.7 {
                continue;
            }
            let missing = (tones.len() - present) as f32;
            let mut score = covered - 0.15 * missing - 0.02 * tones.len() as f32;
            if bass == Some(root) {
                score += 0.1;
            }
            if best.is_none_or(|b| score > b.0 + 1e-6) {
                best = Some((score, root, q));
            }
        }
    }
    best.map(|(_, r, q)| (r, q))
}

/// The chords of `notes`, one per beat at most, held through rests and melody-only beats for up
/// to a bar (`hold` beats). `Detail::Simple` folds them to major and minor.
pub fn chords_of_notes(notes: &[Sounding], detail: Detail, flats: bool, hold: f64) -> Vec<ChordSegment> {
    let Some(first) = notes.iter().map(|n| n.start).reduce(f64::min) else { return vec![] };
    let last = notes.iter().map(|n| n.end).fold(f64::MIN, f64::max);
    let b0 = first.floor();
    let beats = (last - b0).ceil().clamp(1.0, MAX_BEATS) as usize;
    let mut w = vec![[0f32; 12]; beats];
    let mut bass: Vec<Option<u8>> = vec![None; beats];
    for n in notes {
        let i0 = ((n.start - b0).floor().max(0.0) as usize).min(beats);
        let i1 = ((n.end - b0).ceil().max(0.0) as usize).min(beats);
        for (i, wi) in w.iter_mut().enumerate().take(i1).skip(i0) {
            let (a, b) = (b0 + i as f64, b0 + i as f64 + 1.0);
            let overlap = (n.end.min(b) - n.start.max(a)).max(0.0);
            // a note needs a sixteenth of the beat to count
            if overlap < 1.0 / 16.0 - 1e-9 {
                continue;
            }
            wi[(n.key % 12) as usize] += overlap as f32 * n.vel;
            if bass[i].is_none_or(|k| n.key < k) {
                bass[i] = Some(n.key);
            }
        }
    }
    let named: Vec<Option<(u8, Quality)>> = (0..beats)
        .map(|i| name_chord(&w[i], bass[i].map(|k| k % 12)).map(|(r, q)| if detail == Detail::Simple { (r, q.simple()) } else { (r, q) }))
        .collect();
    let mut segs: Vec<ChordSegment> = vec![];
    let mut held = 0.0;
    for (i, c) in named.iter().enumerate() {
        let (a, b) = (b0 + i as f64, b0 + i as f64 + 1.0);
        match c {
            Some((root, q)) => {
                held = 0.0;
                if let Some(s) = segs.last_mut().filter(|s| s.root == *root && s.quality == *q && (s.end - a).abs() < 1e-9) {
                    s.end = b;
                } else {
                    segs.push(ChordSegment {
                        start: a,
                        end: b,
                        root: *root,
                        quality: *q,
                        name: chord_name(*root, *q, flats),
                        confidence: 1.0,
                    });
                }
            }
            None => {
                held += 1.0;
                if held <= hold {
                    if let Some(s) = segs.last_mut().filter(|s| (s.end - a).abs() < 1e-9) {
                        s.end = b;
                    }
                }
            }
        }
    }
    // a hold never runs past the last note
    if let Some(s) = segs.last_mut() {
        s.end = s.end.min(last.max(s.start + 1e-6));
    }
    segs
}

/// The parts of `fill` that `base` leaves uncovered.
pub fn uncovered(base: &[ChordSegment], fill: &[ChordSegment]) -> Vec<ChordSegment> {
    let mut add = vec![];
    for f in fill {
        let mut pieces = vec![(f.start, f.end)];
        for s in base {
            pieces = pieces
                .into_iter()
                .flat_map(|(a, b)| {
                    if s.end <= a || s.start >= b {
                        vec![(a, b)]
                    } else {
                        [(a, s.start), (s.end, b)].into_iter().filter(|(x, y)| y - x > 1e-6).collect()
                    }
                })
                .collect();
        }
        add.extend(pieces.into_iter().map(|(a, b)| ChordSegment { start: a, end: b, ..f.clone() }));
    }
    add
}

/// The timeline with piano keys: equal touching chords joined, each voiced nearest the one
/// before.
pub fn finish(segs: Vec<(ChordSegment, &'static str)>) -> Vec<CoachChord> {
    let mut out: Vec<CoachChord> = vec![];
    let mut prev: Option<Vec<u8>> = None;
    for (s, from) in segs {
        if let Some(last) = out.last_mut() {
            if last.root == s.root && last.quality == s.quality && (last.end - s.start).abs() < 1e-6 {
                last.end = s.end;
                continue;
            }
        }
        let keys = voice(s.root, s.quality, prev.as_deref());
        prev = Some(keys[1..].to_vec());
        out.push(CoachChord {
            start: s.start,
            end: s.end,
            root: s.root,
            quality: s.quality,
            name: s.name,
            confidence: s.confidence,
            keys,
            from,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, len: f64, key: u8) -> Sounding {
        Sounding { start, end: start + len, key, vel: 0.8 }
    }
    fn chord(at: f64, len: f64, keys: &[u8]) -> Vec<Sounding> {
        keys.iter().map(|&k| note(at, len, k)).collect()
    }
    fn names(s: &[ChordSegment]) -> Vec<(f64, f64, String)> {
        s.iter().map(|c| (c.start, c.end, c.name.clone())).collect()
    }
    fn pcs(keys: &[u8]) -> [f32; 12] {
        let mut w = [0f32; 12];
        for k in keys {
            w[*k as usize % 12] += 1.0;
        }
        w
    }

    #[test]
    fn names_triads_sevenths_and_inversions() {
        assert_eq!(name_chord(&pcs(&[60, 64, 67]), Some(0)), Some((0, Quality::Maj)));
        assert_eq!(name_chord(&pcs(&[57, 60, 64]), Some(9)), Some((9, Quality::Min)));
        // first inversion: still C
        assert_eq!(name_chord(&pcs(&[64, 67, 72]), Some(4)), Some((0, Quality::Maj)));
        assert_eq!(name_chord(&pcs(&[55, 59, 62, 65]), Some(7)), Some((7, Quality::Dom7)));
        assert_eq!(name_chord(&pcs(&[60, 64, 67, 71]), Some(0)), Some((0, Quality::Maj7)));
        assert_eq!(name_chord(&pcs(&[62, 65, 69, 72]), Some(2)), Some((2, Quality::Min7)));
        assert_eq!(name_chord(&pcs(&[60, 65, 67]), Some(0)), Some((0, Quality::Sus4)));
        assert_eq!(name_chord(&pcs(&[59, 62, 65]), Some(11)), Some((11, Quality::Dim)));
        // the same notes, the bass decides: A C E G over A is Am7, not C6
        assert_eq!(name_chord(&pcs(&[57, 60, 64, 67]), Some(9)), Some((9, Quality::Min7)));
        // a 7th chord without its fifth still names
        assert_eq!(name_chord(&pcs(&[55, 59, 65]), Some(7)), Some((7, Quality::Dom7)));
    }

    #[test]
    fn melodies_intervals_and_clusters_are_not_chords() {
        assert_eq!(name_chord(&pcs(&[60]), Some(0)), None);
        assert_eq!(name_chord(&pcs(&[60, 67]), Some(0)), None);
        assert_eq!(name_chord(&pcs(&[60, 61, 62, 63, 64]), Some(0)), None);
        assert_eq!(name_chord(&[0f32; 12], None), None);
    }

    #[test]
    fn chords_follow_the_beats_and_hold_through_rests() {
        // C for a stab on beat 0 (a bar of rest after it), Am at bar 2 held, F, then G7
        let mut n = chord(0.0, 0.5, &[48, 64, 67]);
        n.extend(chord(4.0, 4.0, &[45, 60, 64]));
        n.extend(chord(8.0, 4.0, &[41, 60, 65, 69]));
        n.extend(chord(12.0, 4.0, &[43, 59, 62, 65]));
        let s = chords_of_notes(&n, Detail::Full, false, 4.0);
        assert_eq!(names(&s), vec![(0.0, 4.0, "C".into()), (4.0, 8.0, "Am".into()), (8.0, 12.0, "F".into()), (12.0, 16.0, "G7".into())]);
        // simple folds G7 to G
        let s = chords_of_notes(&n, Detail::Simple, false, 4.0);
        assert_eq!(s.last().unwrap().name, "G");
    }

    #[test]
    fn a_long_rest_ends_the_chord() {
        let mut n = chord(0.0, 1.0, &[48, 64, 67]);
        n.extend(chord(12.0, 4.0, &[45, 60, 64]));
        let s = chords_of_notes(&n, Detail::Full, false, 4.0);
        assert_eq!(names(&s), vec![(0.0, 5.0, "C".into()), (12.0, 16.0, "Am".into())]);
    }

    #[test]
    fn a_melody_over_chords_does_not_change_them() {
        let mut n = chord(0.0, 4.0, &[48, 52, 55]);
        for (i, k) in [72u8, 74, 76, 77].iter().enumerate() {
            n.push(note(i as f64, 0.5, *k));
        }
        let s = chords_of_notes(&n, Detail::Full, false, 4.0);
        assert_eq!(names(&s), vec![(0.0, 4.0, "C".into())]);
    }

    #[test]
    fn audio_fills_only_what_the_notes_leave() {
        let seg = |a, b, n: &str| ChordSegment { start: a, end: b, root: 0, quality: Quality::Maj, name: n.into(), confidence: 1.0 };
        let base = vec![seg(4.0, 8.0, "N")];
        let out = uncovered(&base, &[seg(0.0, 6.0, "A1"), seg(6.0, 12.0, "A2")]);
        assert_eq!(names(&out), vec![(0.0, 4.0, "A1".into()), (8.0, 12.0, "A2".into())]);
    }

    #[test]
    fn finish_joins_equal_chords_and_voices_smoothly() {
        let seg =
            |a, b, r, q| (ChordSegment { start: a, end: b, root: r, quality: q, name: chord_name(r, q, false), confidence: 1.0 }, "notes");
        let out = finish(vec![seg(0.0, 2.0, 0, Quality::Maj), seg(2.0, 4.0, 0, Quality::Maj), seg(4.0, 8.0, 5, Quality::Maj)]);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].start, out[0].end), (0.0, 4.0));
        assert_eq!(out[0].keys[0] % 12, 0, "root in the bass");
        // F after C: the upper voices move by small steps
        let moved: i32 = out[1].keys[1..].iter().zip(&out[0].keys[1..]).map(|(a, b)| (*a as i32 - *b as i32).abs()).sum();
        assert!(moved <= 6, "{:?} → {:?}", out[0].keys, out[1].keys);
    }
}
