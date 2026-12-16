//! Pulse's roll clock: ratchets (a step re-triggered with velocity and pitch ramps) and
//! Perform's note repeat, both tempo-locked and computed from beat positions alone (never from
//! block boundaries), so they land on the same samples at every block size.
//!
//! This is the note-level roll engine `pulse.md` proposes for the shared `roll.rs` (Pulse its
//! owner; Chop's Roll and Build's Roll its other users). It is kept here, pure functions with no
//! Pulse state, so moving it next to [`crate::dsp::shared::roll::RollClock`] is a file move.

/// Ratchet spacing choices: "Spread" divides the step evenly by the count.
pub const RETRIG: [&str; 6] = ["Spread", "1/16", "1/32", "1/64", "1/16T", "1/32T"];
pub const RETRIG_BEATS: [f64; 6] = [0.0, 0.25, 0.125, 0.0625, 1.0 / 6.0, 1.0 / 12.0];

/// One ratchet hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollHit {
    pub beat: f64,
    pub vel: f32,
    pub semis: f32,
}

/// Hit `j` of a `count`-hit ratchet on a step at `start` (beats) that lasts `len` beats:
/// spaced by the rate (or spread over the step), velocity ramped by `rvel` (-1..1: the last hit
/// at 0..2× the first) and pitch by `rpitch` semitones at the last hit.
pub fn ratchet_hit(j: u32, count: u32, rate: usize, start: f64, len: f64, rvel: f32, rpitch: f32) -> RollHit {
    let count = count.clamp(1, 16);
    let spacing = match RETRIG_BEATS.get(rate) {
        Some(&b) if b > 0.0 => b,
        _ => len / count as f64,
    };
    let frac = if count > 1 { j.min(count - 1) as f32 / (count - 1) as f32 } else { 0.0 };
    RollHit { beat: start + j as f64 * spacing, vel: (1.0 + rvel.clamp(-1.0, 1.0) * frac).clamp(0.0, 2.0), semis: rpitch * frac }
}

/// Note repeat: the first repeat time at or after `b` (beats) on a grid of `step` beats from
/// beat 0, odd steps `swing` (0..0.5 of a step) late.
pub fn repeat_next(b: f64, step: f64, swing: f64) -> f64 {
    if step <= 0.0 {
        return f64::INFINITY;
    }
    let mut k = (b / step).floor() - 1.0;
    loop {
        let odd = (k as i64).rem_euclid(2) == 1;
        let t = k * step + if odd { swing * step } else { 0.0 };
        if t >= b - 1e-12 {
            return t;
        }
        k += 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixteenth_repeat_at_120_is_every_6000_samples_at_48k() {
        let spb = 48_000.0 * 60.0 / 120.0;
        let mut b = 0.0;
        let mut last = None;
        for _ in 0..64 {
            let t = repeat_next(b, 0.25, 0.0);
            let s = (t * spb).round() as i64;
            if let Some(p) = last {
                assert_eq!(s - p, 6000);
            }
            last = Some(s);
            b = t + 1e-9;
        }
    }

    #[test]
    fn ratchet_ramps_end_on_the_last_hit() {
        let h = ratchet_hit(3, 4, 0, 1.0, 0.25, 1.0, 12.0);
        assert_eq!(h.vel, 2.0);
        assert_eq!(h.semis, 12.0);
        assert!((h.beat - (1.0 + 3.0 * 0.0625)).abs() < 1e-12);
        let f = ratchet_hit(0, 4, 2, 1.0, 0.25, 1.0, 12.0);
        assert_eq!((f.vel, f.semis, f.beat), (1.0, 0.0, 1.0));
    }
}
