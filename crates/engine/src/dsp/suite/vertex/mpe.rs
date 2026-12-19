//! MPE and per-note expression for Vertex.
//!
//! The engine's [`InstMsg`] carries notes, controllers and one pitch bend; it has no channel
//! and no per-note expression (the engine's `midi.rs` drops aftertouch today). Vertex takes
//! per-note expression as a second, sorted event list ([`ExprEvent`]) through
//! [`super::Vertex::process_expr`]: pressure, timbre (MPE's CC 74), per-note bend and release
//! velocity, each aimed at one note id, or channel pressure for every note
//! ([`ALL_NOTES`]). In the matrix they are the sources Pressure, Timbre, Note bend, Release
//! velocity and Aftertouch; the note bend also moves the note's pitch by up to the patch's MPE
//! bend range (`mpe_bend`, 48 semitones by default).
//!
//! [`MpeInput`] turns raw MIDI into both lists: in MPE mode it follows the MPE zone layout
//! (lower zone: master channel 1, member channels 2 up; upper zone: master 16, members down),
//! gives every note on a member channel its own expression, and sends the master channel's
//! bend and controllers to the whole instrument; with MPE off it maps channel pressure to
//! Aftertouch and polyphonic aftertouch to the note's Pressure. Note ids carry the MIDI
//! channel ([`note_channel`]), which the Channel layer mode reads. It allocates nothing.

use crate::processor::{InstEvent, InstMsg};

/// Expression aimed at every note: channel pressure (the Aftertouch source).
pub const ALL_NOTES: i32 = i32::MIN;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExprKind {
    /// 0..1
    Pressure,
    /// 0..1
    Timbre,
    /// −1..1 of the patch's MPE bend range.
    Bend,
    /// 0..1, sent just before the note-off.
    ReleaseVel,
}

/// Per-note expression at frame `offset` of the block it comes with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExprEvent {
    pub offset: u32,
    pub id: i32,
    pub kind: ExprKind,
    pub value: f32,
}

/// The MIDI channel (0–15) a note id from [`MpeInput`] was played on.
pub fn note_channel(id: i32) -> u8 {
    ((id >> 16) & 0x0F) as u8
}

/// MIDI to [`InstEvent`]s and [`ExprEvent`]s, MPE-aware.
pub struct MpeInput {
    pub mpe: bool,
    /// Lower zone (master channel 1) or upper (master 16).
    pub upper: bool,
    /// Member channels in the zone (1–15).
    pub members: u8,
    /// The note id held on each channel and key (0 = none).
    held: [[i32; 128]; 16],
    /// Each channel's last bend (−1..1), pressure and timbre, applied to its next note.
    bend: [f32; 16],
    press: [f32; 16],
    timbre: [f32; 16],
    serial: u16,
}

impl Default for MpeInput {
    fn default() -> Self {
        MpeInput {
            mpe: false,
            upper: false,
            members: 15,
            held: [[0; 128]; 16],
            bend: [0.0; 16],
            press: [0.0; 16],
            timbre: [0.5; 16],
            serial: 0,
        }
    }
}

impl MpeInput {
    /// MPE from the patch's rows (`mpe`, `mpe_zone`, `mpe_channels`).
    pub fn configure(&mut self, mpe: bool, upper: bool, members: u8) {
        self.mpe = mpe;
        self.upper = upper;
        self.members = members.clamp(1, 15);
    }

    fn master(&self) -> u8 {
        if self.upper {
            15
        } else {
            0
        }
    }

    fn is_member(&self, ch: u8) -> bool {
        if !self.mpe {
            return false;
        }
        if self.upper {
            ch < 15 && ch >= 15 - self.members
        } else {
            ch >= 1 && ch <= self.members
        }
    }

    /// One MIDI message (status byte and two data bytes) at `offset`: the instrument events go
    /// to `inst`, the expression to `expr`.
    pub fn midi(&mut self, offset: u32, msg: [u8; 3], mut inst: impl FnMut(InstEvent), mut expr: impl FnMut(ExprEvent)) {
        let st = msg[0] & 0xF0;
        let ch = msg[0] & 0x0F;
        let d1 = msg[1] & 0x7F;
        let d2 = msg[2] & 0x7F;
        let member = self.is_member(ch);
        let ev = |m: InstMsg| InstEvent { offset, msg: m };
        match st {
            0x90 if d2 > 0 => {
                self.serial = self.serial.wrapping_add(1).max(1);
                let id = ((ch as i32) << 16) | self.serial as i32;
                self.held[ch as usize][d1 as usize] = id;
                inst(ev(InstMsg::NoteOn { key: d1, vel: d2 as f32 / 127.0, id, tuning: 0.0 }));
                if member {
                    // a member channel's expression set before the note applies to it
                    let c = ch as usize;
                    expr(ExprEvent { offset, id, kind: ExprKind::Bend, value: self.bend[c] });
                    expr(ExprEvent { offset, id, kind: ExprKind::Pressure, value: self.press[c] });
                    expr(ExprEvent { offset, id, kind: ExprKind::Timbre, value: self.timbre[c] });
                }
            }
            0x80 | 0x90 => {
                let id = std::mem::take(&mut self.held[ch as usize][d1 as usize]);
                if id != 0 {
                    if st == 0x80 {
                        expr(ExprEvent { offset, id, kind: ExprKind::ReleaseVel, value: d2 as f32 / 127.0 });
                    }
                    inst(ev(InstMsg::NoteOff { key: d1, id }));
                }
            }
            0xA0 => {
                let id = self.held[ch as usize][d1 as usize];
                if id != 0 {
                    expr(ExprEvent { offset, id, kind: ExprKind::Pressure, value: d2 as f32 / 127.0 });
                }
            }
            0xD0 => {
                let v = d1 as f32 / 127.0;
                if member {
                    self.press[ch as usize] = v;
                    self.each_note(ch, |id| expr(ExprEvent { offset, id, kind: ExprKind::Pressure, value: v }));
                } else {
                    expr(ExprEvent { offset, id: ALL_NOTES, kind: ExprKind::Pressure, value: v });
                }
            }
            0xE0 => {
                let raw = ((d2 as u16) << 7) | d1 as u16;
                let n = raw as f32 / 16383.0;
                if member {
                    let v = (2.0 * n - 1.0).clamp(-1.0, 1.0);
                    self.bend[ch as usize] = v;
                    self.each_note(ch, |id| expr(ExprEvent { offset, id, kind: ExprKind::Bend, value: v }));
                } else if !self.mpe || ch == self.master() {
                    inst(ev(InstMsg::Bend(n)));
                }
            }
            0xB0 => {
                if member && d1 == 74 {
                    let v = d2 as f32 / 127.0;
                    self.timbre[ch as usize] = v;
                    self.each_note(ch, |id| expr(ExprEvent { offset, id, kind: ExprKind::Timbre, value: v }));
                } else if !member {
                    inst(ev(InstMsg::Control { cc: d1, value: d2 as f32 / 127.0 }));
                }
            }
            _ => {}
        }
    }

    fn each_note(&self, ch: u8, mut f: impl FnMut(i32)) {
        for &id in self.held[ch as usize].iter() {
            if id != 0 {
                f(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_channels_carry_their_own_expression() {
        let mut m = MpeInput::default();
        m.configure(true, false, 15);
        let mut inst = vec![];
        let mut expr = vec![];
        m.midi(0, [0xE1, 0x7F, 0x7F], |e| inst.push(e), |e| expr.push(e)); // ch 2 bend up, before the note
        m.midi(0, [0x91, 60, 100], |e| inst.push(e), |e| expr.push(e));
        m.midi(1, [0x92, 64, 100], |e| inst.push(e), |e| expr.push(e));
        m.midi(2, [0xD2, 90, 0], |e| inst.push(e), |e| expr.push(e));
        m.midi(3, [0xB2, 74, 20], |e| inst.push(e), |e| expr.push(e));
        m.midi(4, [0xE0, 0x00, 0x60], |e| inst.push(e), |e| expr.push(e)); // master bend: everyone
        m.midi(5, [0x82, 64, 50], |e| inst.push(e), |e| expr.push(e));
        let ids: Vec<i32> = inst.iter().filter_map(|e| if let InstMsg::NoteOn { id, .. } = e.msg { Some(id) } else { None }).collect();
        assert_eq!(ids.len(), 2);
        assert_eq!((note_channel(ids[0]), note_channel(ids[1])), (1, 2));
        // the first note got channel 2's bend (full up) at its start; the second got nothing
        assert!(expr.iter().any(|e| e.id == ids[0] && e.kind == ExprKind::Bend && e.value > 0.99));
        let second: Vec<_> = expr.iter().filter(|e| e.id == ids[1]).collect();
        assert!(second.iter().any(|e| e.kind == ExprKind::Pressure && (e.value - 90.0 / 127.0).abs() < 1e-6));
        assert!(second.iter().any(|e| e.kind == ExprKind::Timbre && (e.value - 20.0 / 127.0).abs() < 1e-6));
        assert!(second.iter().any(|e| e.kind == ExprKind::ReleaseVel));
        assert!(!expr.iter().any(|e| e.id == ids[0] && e.kind == ExprKind::Pressure && e.value > 0.5));
        assert!(inst.iter().any(|e| matches!(e.msg, InstMsg::Bend(_))));
        assert!(inst.iter().any(|e| matches!(e.msg, InstMsg::NoteOff { key: 64, .. })));
    }

    #[test]
    fn without_mpe_aftertouch_maps_to_pressure() {
        let mut m = MpeInput::default();
        let mut inst = vec![];
        let mut expr = vec![];
        m.midi(0, [0x90, 60, 100], |e| inst.push(e), |e| expr.push(e));
        m.midi(0, [0xA0, 60, 64], |e| inst.push(e), |e| expr.push(e));
        m.midi(0, [0xD0, 127, 0], |e| inst.push(e), |e| expr.push(e));
        m.midi(0, [0xE3, 0, 0x40], |e| inst.push(e), |e| expr.push(e));
        assert!(expr.iter().any(|e| e.kind == ExprKind::Pressure && e.id != ALL_NOTES));
        assert!(expr.iter().any(|e| e.id == ALL_NOTES && e.value == 1.0));
        assert_eq!(inst.iter().filter(|e| matches!(e.msg, InstMsg::Bend(_))).count(), 1);
    }
}
