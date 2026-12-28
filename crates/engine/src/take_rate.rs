//! Which take sang each line best: a suggestion for a comp, by plain measured rules, so the same
//! takes always give the same answer. A line runs from pause to pause (as most takes have them); in
//! it a take loses points for words missing, clipping, notes off pitch, a weak voice and a start
//! off the beat. Taste is not measured: the suggestion is one undo step, and every line can be
//! switched by hand in the take lanes.

use serde::Serialize;

use crate::engine::tempo::TempoMap;
use crate::model::{Comp, Id};
use crate::sources::Audio;

/// Frames per second of the level curves.
const RATE: f64 = 100.0;
/// A pause this long ends a line.
const PAUSE_S: f64 = 0.3;
/// A take this close to the best one keeps playing rather than being cut away from.
const STAY: f32 = 0.04;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineRating {
    /// Comp beats; lines touch, the cuts lie in the pauses.
    pub from: f64,
    pub to: f64,
    pub best: Id,
    /// Every take that covers the line, 0..1.
    pub scores: Vec<(Id, f32)>,
}

struct Heard {
    id: Id,
    /// Seconds in the comp where the take starts and ends.
    a: f64,
    b: f64,
    /// Its audio from there on, mono.
    x: Vec<f32>,
    sr: f64,
    /// Peak per frame, from `a`.
    level: Vec<f32>,
    top: f32,
}

impl Heard {
    fn span(&self, a: f64, b: f64) -> &[f32] {
        let at = |s: f64| (((s - self.a).max(0.0) * self.sr) as usize).min(self.x.len());
        &self.x[at(a)..at(b)]
    }
    /// Singing at second `s` of the comp; `None` outside the take.
    fn voiced(&self, s: f64) -> Option<bool> {
        let v = *self.level.get(((s - self.a) * RATE).floor().max(0.0) as usize)?;
        (s >= self.a).then_some(v > (self.top * 0.04).max(0.004))
    }
}

/// Rates the lines of `comp`, whose beat 0 lies at `origin` on the timeline. `key`: the root and
/// scale mask notes should lie in (without one, on any note). Empty with fewer than two takes.
pub(crate) fn rate(
    comp: &Comp,
    origin: f64,
    tempo: &TempoMap,
    key: Option<(u32, u16)>,
    audio: &dyn Fn(Id) -> Option<std::sync::Arc<Audio>>,
) -> Vec<LineRating> {
    let zero = tempo.seconds_at(origin.max(0.0));
    let sec = |beat: f64| tempo.seconds_at((origin + beat).max(0.0)) - zero;
    let takes: Vec<Heard> = comp
        .takes
        .iter()
        .filter_map(|t| {
            let au = audio(t.source)?;
            let sr = f64::from(au.sr);
            let (a, b) = (sec(t.start), sec(t.start + t.len));
            let skip = (t.offset * 60.0 / tempo.bpm_at((origin + t.start).max(0.0)) * sr).round() as i64;
            let c = au.content();
            let x: Vec<f32> = (0..((b - a) * sr) as i64)
                .map(|i| usize::try_from(i + skip).ok().and_then(|k| Some((c.get(k * 2)? + c.get(k * 2 + 1)?) * 0.5)).unwrap_or(0.0))
                .collect();
            let level: Vec<f32> = x.chunks((sr / RATE).max(1.0) as usize).map(|w| w.iter().fold(0f32, |m, v| m.max(v.abs()))).collect();
            let top = level.iter().copied().fold(0.0, f32::max);
            (top > 0.003).then_some(Heard { id: t.id, a, b, x, sr, level, top })
        })
        .collect();
    if takes.len() < 2 {
        return vec![];
    }
    let (lo, hi) = (takes.iter().map(|t| t.a).fold(f64::MAX, f64::min), takes.iter().map(|t| t.b).fold(0.0, f64::max));
    // where most of the takes there sing
    let sung = |s: f64| {
        let (mut yes, mut n) = (0, 0);
        for v in takes.iter().filter_map(|t| t.voiced(s)) {
            yes += usize::from(v);
            n += 1;
        }
        n > 0 && yes * 2 >= n
    };
    let mut words: Vec<(f64, f64)> = vec![];
    for i in 0..((hi - lo) * RATE) as usize {
        let s = lo + (i as f64 + 0.5) / RATE;
        if sung(s) {
            match words.last_mut() {
                Some(w) if s - w.1 < PAUSE_S => w.1 = s,
                _ => words.push((s, s)),
            }
        }
    }
    words.retain(|w| w.1 - w.0 > 0.15);
    let mut out: Vec<LineRating> = vec![];
    for (i, &(w0, w1)) in words.iter().enumerate() {
        let from = if i == 0 { lo } else { (words[i - 1].1 + w0) * 0.5 };
        let to = words.get(i + 1).map_or(hi, |n| (w1 + n.0) * 0.5);
        let here: Vec<&Heard> = takes.iter().filter(|t| t.a <= w0 + 0.05 && t.b >= w1 - 0.05).collect();
        let loud = |t: &Heard| {
            let x = t.span(w0, w1);
            (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
        };
        let most = here.iter().map(|t| loud(t)).fold(1e-6, f32::max);
        let filled = |t: &Heard| {
            let n = ((w1 - w0) * RATE) as usize;
            (0..n).filter(|k| t.voiced(w0 + *k as f64 / RATE) == Some(true)).count() as f32 / n.max(1) as f32
        };
        let full = here.iter().map(|t| filled(t)).fold(1e-6, f32::max);
        let scores: Vec<(Id, f32)> = here
            .iter()
            .map(|t| {
                let x = t.span(w0 - 0.05, w1 + 0.05);
                let missing = 1.0 - (filled(t) / full).min(1.0);
                // several samples in a row at the top: flattened, not just loud
                let flat = x.windows(3).filter(|w| w.iter().all(|v| v.abs() > 0.98)).count() as f32 / x.len().max(1) as f32;
                let weak = ((20.0 * (most / loud(t).max(1e-6)).log10() - 3.0) / 15.0).clamp(0.0, 1.0);
                let start = (0..(((w1 - w0) * RATE) as usize))
                    .map(|k| w0 - 0.1 + k as f64 / RATE)
                    .find(|s| t.voiced(*s) == Some(true))
                    .unwrap_or(w0);
                let grid: f64 = 4.0 * tempo.beat_at(start + zero);
                let late = ((grid - grid.round()).abs() * 2.0) as f32;
                let s =
                    1.0 - 0.45 * missing - 0.3 * (flat * 200.0).min(1.0) - 0.3 * off_pitch(x, t.sr as f32, key) - 0.15 * weak - 0.1 * late;
                (t.id, s.clamp(0.0, 1.0))
            })
            .collect();
        let Some(&(top, best)) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        let stay = out.last().and_then(|l| scores.iter().find(|s| s.0 == l.best)).filter(|s| s.1 >= best - STAY);
        let beat = |s: f64| tempo.beat_at(s + zero) - origin;
        out.push(LineRating { from: beat(from), to: beat(to), best: stay.map_or(top, |s| s.0), scores });
    }
    out
}

/// How far the held notes lie from the notes they should be, 0 (on them) .. 1 (between two).
/// 0 for a voice that holds none (rap): there is nothing to judge.
fn off_pitch(x: &[f32], sr: f32, key: Option<(u32, u16)>) -> f32 {
    let pa = crate::pitch::analyze(x, sr);
    let (mut off, mut n) = (0.0, 0);
    for w in pa.curve.windows(5) {
        // held: within a third of a semitone over 25 ms
        let (lo, hi) = w.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        if !(hi - lo < 0.33) || w.iter().any(|v| !v.is_finite()) {
            continue;
        }
        let m = w[2];
        let want = key.map_or(m.round(), |(root, mask)| crate::pitch::snap(m, root, mask));
        off += ((m - want).abs() * 2.0).min(1.0);
        n += 1;
    }
    if n * 4 < pa.curve.len() {
        return 0.0;
    }
    off / n as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Take;
    use std::collections::HashMap;
    use std::sync::Arc;

    const SR: u32 = 48000;

    /// Two lines, at 0..1 s and 1.5..2.5 s; each `(note, level)`, or silence.
    fn take(lines: [Option<(f32, f32)>; 2]) -> Arc<Audio> {
        let mut v = vec![0f32; SR as usize * 3 * 2];
        for (k, l) in lines.iter().enumerate() {
            let Some((note, level)) = l else { continue };
            let hz = 440.0 * 2f32.powf((note - 69.0) / 12.0);
            for i in 0..SR as usize {
                let t = i as f32 / SR as f32;
                let s: f32 = (1..=5).map(|h| (std::f32::consts::TAU * hz * h as f32 * t).sin() / h as f32).sum();
                let y = (s * level).clamp(-1.0, 1.0);
                let at = (k * SR as usize * 3 / 2 + i) * 2;
                (v[at], v[at + 1]) = (y, y);
            }
        }
        Arc::new(Audio::from_stereo(v, SR, 1))
    }

    fn rated(takes: Vec<Arc<Audio>>, key: Option<(u32, u16)>) -> Vec<LineRating> {
        let map: HashMap<Id, Arc<Audio>> = takes.into_iter().enumerate().map(|(i, a)| (i as Id + 100, a)).collect();
        let takes = (0..map.len() as Id)
            .map(|i| Take { id: i + 1, name: String::new(), source: i + 100, start: 0.0, len: 6.0, offset: 0.0, color: None })
            .collect();
        let comp = Comp { id: 9, name: String::new(), takes, regions: vec![], xfade: 0.01 };
        rate(&comp, 8.0, &TempoMap::constant(120.0), key, &|id| map.get(&id).cloned())
    }

    #[test]
    fn each_line_goes_to_the_take_that_sang_it_best() {
        // take 1 is off pitch in the first line, take 2 clips in the second, take 3 leaves a line out
        let r = rated(
            vec![
                take([Some((60.45, 0.3)), Some((62.0, 0.3))]),
                take([Some((60.0, 0.3)), Some((62.0, 3.0))]),
                take([Some((60.45, 0.3)), None]),
            ],
            None,
        );
        assert_eq!(r.len(), 2, "{r:?}");
        assert_eq!((r[0].best, r[1].best), (2, 1), "{r:?}");
        // the cut lies in the pause (1..1.5 s = beats 2..3), the lines touch and cover everything
        assert!((2.2..2.8).contains(&r[0].to) && r[0].to == r[1].from && r[0].from.abs() < 0.05 && (r[1].to - 6.0).abs() < 0.05, "{r:?}");
        assert_eq!(
            r,
            rated(
                vec![
                    take([Some((60.45, 0.3)), Some((62.0, 0.3))]),
                    take([Some((60.0, 0.3)), Some((62.0, 3.0))]),
                    take([Some((60.45, 0.3)), None])
                ],
                None
            )
        );
    }

    #[test]
    fn the_songs_key_decides_between_two_clean_notes() {
        // C# is a note, but not one of C major
        let mask = crate::pitch::scale_mask(1);
        let r = rated(vec![take([Some((61.0, 0.3)), Some((62.0, 0.3))]), take([Some((60.0, 0.3)), Some((62.0, 0.3))])], Some((0, mask)));
        assert_eq!(r[0].best, 2, "{r:?}");
        assert_eq!(r[1].best, 2, "as good: it stays with the take it is on");
    }

    #[test]
    fn one_take_or_silence_suggests_nothing() {
        assert!(rated(vec![take([Some((60.0, 0.3)), None])], None).is_empty());
        assert!(rated(vec![take([None, None]), take([None, None])], None).is_empty());
    }
}
