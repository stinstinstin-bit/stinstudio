//! Standard MIDI file writer for Keystone's patterns (off the audio thread; allocates). Mirrors
//! Pulse's writer (`pulse::midi`): format 0 with one track, or format 1 with one track per part,
//! a tempo event, a 4/4 time signature and the notes at [`PPQ`] ticks per quarter note. Written
//! by hand (no crate). Slides are written as overlapping notes (the next note starts before
//! this one ends), accents as high velocities, which is how synths with glide and accent read
//! them.

use super::PatNote;

/// Ticks per quarter note.
pub const PPQ: u16 = 480;

fn push_vlq(out: &mut Vec<u8>, v: u32) {
    let mut buf = [0u8; 4];
    let mut n = 0;
    let mut v = v;
    loop {
        buf[n] = (v & 0x7f) as u8;
        n += 1;
        v >>= 7;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(buf[i] | if i > 0 { 0x80 } else { 0 });
    }
}

/// A note's start tick.
pub fn tick(beat: f64) -> u32 {
    (beat.max(0.0) * PPQ as f64).round() as u32
}

fn track(notes: &[PatNote], ch: u8, name: &str, tempo: Option<f64>) -> Vec<u8> {
    let ch = ch.min(15);
    let mut evs: Vec<(u32, u8, [u8; 3])> = Vec::with_capacity(notes.len() * 2);
    for n in notes {
        let on = tick(n.beat);
        let off = tick(n.beat + n.len).max(on + 1);
        let vel = ((n.vel.clamp(0.0, 1.0) * 127.0).round() as u8).max(1);
        let key = n.key.min(127);
        evs.push((on, 1, [0x90 | ch, key, vel]));
        evs.push((off, 0, [0x80 | ch, key, 0]));
    }
    evs.sort_by_key(|e| (e.0, e.1));
    let mut trk = Vec::with_capacity(evs.len() * 4 + 48 + name.len());
    if !name.is_empty() {
        let b = name.as_bytes();
        let l = b.len().min(127);
        trk.extend_from_slice(&[0x00, 0xff, 0x03, l as u8]);
        trk.extend_from_slice(&b[..l]);
    }
    if let Some(bpm) = tempo {
        let us = (60_000_000.0 / bpm.clamp(1.0, 999.0)).round() as u32;
        trk.extend_from_slice(&[0x00, 0xff, 0x51, 0x03, (us >> 16) as u8, (us >> 8) as u8, us as u8]);
        trk.extend_from_slice(&[0x00, 0xff, 0x58, 0x04, 4, 2, 24, 8]);
    }
    let mut last = 0u32;
    for (t, _, b) in &evs {
        push_vlq(&mut trk, t - last);
        last = *t;
        trk.extend_from_slice(b);
    }
    trk.extend_from_slice(&[0x00, 0xff, 0x2f, 0x00]);
    trk
}

fn file(format: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(14 + tracks.iter().map(|t| t.len() + 8).sum::<usize>());
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&format.to_be_bytes());
    out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
    out.extend_from_slice(&PPQ.to_be_bytes());
    for t in tracks {
        out.extend_from_slice(b"MTrk");
        out.extend_from_slice(&(t.len() as u32).to_be_bytes());
        out.extend_from_slice(t);
    }
    out
}

/// The bytes of a format-0 .mid file holding `notes` on MIDI channel `ch` (0-based) at `bpm`.
pub fn write_smf(notes: &[PatNote], bpm: f64, ch: u8) -> Vec<u8> {
    file(0, &[track(notes, ch, "", Some(bpm))])
}

/// A format-1 file: a tempo track, then one named track per part on its own channel.
pub fn write_smf_parts(parts: &[(&str, u8, &[PatNote])], bpm: f64) -> Vec<u8> {
    let mut tracks = vec![track(&[], 0, "", Some(bpm))];
    for (name, ch, notes) in parts {
        tracks.push(track(notes, *ch, name, None));
    }
    file(1, &tracks)
}

/// Header fields of a .mid file: (format, tracks, division), or `None` if malformed.
pub fn parse_header(b: &[u8]) -> Option<(u16, u16, u16)> {
    if b.len() < 14 || &b[0..4] != b"MThd" || u32::from_be_bytes([b[4], b[5], b[6], b[7]]) != 6 {
        return None;
    }
    let u = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    Some((u(8), u(10), u(12)))
}

/// A parsed note: (on tick, off tick, channel, key, velocity).
pub type MidiNote = (u32, u32, u8, u8, u8);

/// Notes of every track, sorted by start. For tests and the browser's preview.
pub fn parse_notes(b: &[u8]) -> Option<Vec<MidiNote>> {
    let (_, ntr, _) = parse_header(b)?;
    let mut i = 14;
    let mut out = Vec::new();
    for _ in 0..ntr {
        if b.get(i..i + 4)? != b"MTrk" {
            return None;
        }
        let len = u32::from_be_bytes([*b.get(i + 4)?, *b.get(i + 5)?, *b.get(i + 6)?, *b.get(i + 7)?]) as usize;
        let trk = b.get(i + 8..i + 8 + len)?;
        i += 8 + len;
        let mut j = 0;
        let mut t = 0u32;
        let mut open: Vec<(u8, u8, u32, u8)> = Vec::new();
        while j < trk.len() {
            let mut d = 0u32;
            loop {
                let c = *trk.get(j)?;
                j += 1;
                d = (d << 7) | (c & 0x7f) as u32;
                if c & 0x80 == 0 {
                    break;
                }
            }
            t += d;
            let st = *trk.get(j)?;
            if st == 0xff {
                let ty = *trk.get(j + 1)?;
                let l = *trk.get(j + 2)? as usize;
                j += 3 + l;
                if ty == 0x2f {
                    break;
                }
                continue;
            }
            let (k, v) = (*trk.get(j + 1)?, *trk.get(j + 2)?);
            let ch = st & 0x0f;
            if st & 0xf0 == 0x90 && v > 0 {
                open.push((ch, k, t, v));
            } else if st & 0xf0 == 0x80 || (st & 0xf0 == 0x90 && v == 0) {
                if let Some(p) = open.iter().position(|o| o.0 == ch && o.1 == k) {
                    let (c, kk, s, vv) = open.remove(p);
                    out.push((s, t, c, kk, vv));
                }
            }
            j += 3;
        }
    }
    out.sort_by_key(|n| (n.0, n.3));
    Some(out)
}
