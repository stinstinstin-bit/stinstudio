//! Standard MIDI file writer for Pulse's grooves (off the audio thread; allocates). Writes a
//! format-0 file: one track on channel 10 (the General MIDI drum channel), a tempo event, a 4/4
//! time signature and the notes, at [`PPQ`] ticks per quarter note. Written by hand (no crate).

use super::genres::{groove_notes, DrumNote};

/// Ticks per quarter note.
pub const PPQ: u16 = 480;
/// MIDI channel 10 (index 9).
const CH: u8 = 9;

fn push_vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut buf = [0u8; 4];
    let mut n = 0;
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

/// The bytes of a format-0 .mid file holding `notes` at `bpm`.
pub fn write_smf(notes: &[DrumNote], bpm: f64) -> Vec<u8> {
    // (tick, order, bytes): note-offs sort before note-ons at the same tick
    let mut evs: Vec<(u32, u8, [u8; 3])> = Vec::with_capacity(notes.len() * 2);
    let tick = |b: f64| (b.max(0.0) * PPQ as f64).round() as u32;
    for n in notes {
        let on = tick(n.beat);
        let off = tick(n.beat + n.len).max(on + 1);
        let vel = ((n.vel.clamp(0.0, 1.0) * 127.0).round() as u8).max(1);
        let key = n.key.min(127);
        evs.push((on, 1, [0x90 | CH, key, vel]));
        evs.push((off, 0, [0x80 | CH, key, 0]));
    }
    evs.sort_by_key(|e| (e.0, e.1));
    let mut trk = Vec::with_capacity(evs.len() * 4 + 32);
    // tempo
    let us = (60_000_000.0 / bpm.clamp(1.0, 999.0)).round() as u32;
    trk.extend_from_slice(&[0x00, 0xff, 0x51, 0x03, (us >> 16) as u8, (us >> 8) as u8, us as u8]);
    // 4/4, 24 clocks per click, 8 32nds per quarter
    trk.extend_from_slice(&[0x00, 0xff, 0x58, 0x04, 4, 2, 24, 8]);
    let mut last = 0u32;
    for (t, _, b) in &evs {
        push_vlq(&mut trk, t - last);
        last = *t;
        trk.extend_from_slice(b);
    }
    trk.extend_from_slice(&[0x00, 0xff, 0x2f, 0x00]);
    let mut out = Vec::with_capacity(trk.len() + 22);
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&PPQ.to_be_bytes());
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(trk.len() as u32).to_be_bytes());
    out.extend_from_slice(&trk);
    out
}

/// A genre groove as .mid bytes: style `style_i`, variant `var`, `bars` bars at `bpm`.
pub fn groove_smf(style_i: usize, var: usize, bars: u32, bpm: f64) -> Vec<u8> {
    write_smf(&groove_notes(style_i, var, bars), bpm)
}

/// Writes a groove to `path` (off the audio thread).
pub fn write_groove_file(path: &std::path::Path, style_i: usize, var: usize, bars: u32, bpm: f64) -> std::io::Result<()> {
    std::fs::write(path, groove_smf(style_i, var, bars, bpm))
}

/// Header fields of a .mid file: (format, tracks, division), or `None` if malformed.
pub fn parse_header(b: &[u8]) -> Option<(u16, u16, u16)> {
    if b.len() < 14 || &b[0..4] != b"MThd" || u32::from_be_bytes([b[4], b[5], b[6], b[7]]) != 6 {
        return None;
    }
    let u = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    Some((u(8), u(10), u(12)))
}

/// Note-ons of a format-0 file written by [`write_smf`]: (tick, key, velocity). For tests.
pub fn parse_notes(b: &[u8]) -> Option<Vec<(u32, u8, u8)>> {
    parse_header(b)?;
    if b.len() < 22 || &b[14..18] != b"MTrk" {
        return None;
    }
    let len = u32::from_be_bytes([b[18], b[19], b[20], b[21]]) as usize;
    let trk = b.get(22..22 + len)?;
    let mut i = 0;
    let mut t = 0u32;
    let mut out = Vec::new();
    while i < trk.len() {
        let mut d = 0u32;
        loop {
            let c = *trk.get(i)?;
            i += 1;
            d = (d << 7) | (c & 0x7f) as u32;
            if c & 0x80 == 0 {
                break;
            }
        }
        t += d;
        let st = *trk.get(i)?;
        if st == 0xff {
            let ty = *trk.get(i + 1)?;
            let l = *trk.get(i + 2)? as usize;
            i += 3 + l;
            if ty == 0x2f {
                break;
            }
        } else {
            let (k, v) = (*trk.get(i + 1)?, *trk.get(i + 2)?);
            if st & 0xf0 == 0x90 && v > 0 {
                out.push((t, k, v));
            }
            i += 3;
        }
    }
    Some(out)
}
