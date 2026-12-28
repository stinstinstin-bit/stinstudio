//! Notes from audio in which several sound at once: Spotify's Basic Pitch (Bittner et al., ICASSP
//! 2022; code and weights Apache-2.0, see `model/`). The network (230 kB, built into the app) hears
//! two seconds at a time and tells, 86 times a second and for each of the 88 piano keys, whether a
//! note sounds and whether one starts. The rest follows the project's `inference.py` and
//! `note_creation.py` step by step: windows overlapping by 30 frames, starts also taken from jumps in
//! the notes, then each start followed until its key falls silent, and what is left picked up from
//! its loudest point outwards.

use parking_lot::Mutex;

const MODEL: &[u8] = include_bytes!("../model/basic-pitch.onnx");
pub const SR: u32 = 22050;
const HOP: usize = 256;
const KEYS: usize = 88;
/// The lowest key (A0) as a MIDI note.
const LOWEST: u8 = 21;
/// Frames the model gives per window, and samples it takes.
const FRAMES: usize = 172;
const WINDOW: usize = SR as usize * 2 - HOP;
/// Frames two windows share.
const OVERLAP: usize = 30;
/// Frames a key may stay under the threshold inside a note.
const PATIENCE: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// Seconds.
    pub start: f64,
    pub end: f64,
    pub key: u8,
    /// How sure the model was, 0..1.
    pub amount: f32,
}

/// How the notes are picked out.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// How clear a start has to be, and how clear a note to go on (0..1; lower finds more).
    pub start: f32,
    pub hold: f32,
    /// The shortest note, seconds.
    pub shortest: f64,
    pub lowest: u8,
    pub highest: u8,
}

impl Default for Options {
    /// The project's own settings.
    fn default() -> Self {
        Self { start: 0.5, hold: 0.3, shortest: 0.1277, lowest: LOWEST, highest: LOWEST + KEYS as u8 - 1 }
    }
}

/// What the network heard: `n` frames of 88 keys, notes sounding and notes starting.
pub struct Posterior {
    pub n: usize,
    pub notes: Vec<f32>,
    pub starts: Vec<f32>,
}

pub struct BasicPitch {
    session: Mutex<ort::session::Session>,
    _env: ort::environment::Environment,
}

impl BasicPitch {
    pub fn load() -> Result<Self, String> {
        let fail = |e: String| format!("The note finder could not be started: {e}");
        let env = wave_rmvpe::ort_env().map_err(fail)?;
        let threads = std::thread::available_parallelism().map(|n| n.get().saturating_sub(2).clamp(1, 4)).unwrap_or(2);
        let session = ort::session::Session::builder(&env)
            .map_err(|e| fail(e.to_string()))?
            .with_intra_threads(threads)
            .map_err(|e| fail(e.to_string()))?
            .commit_from_memory(MODEL)
            .map_err(|e| fail(e.to_string()))?;
        Ok(Self { session: Mutex::new(session), _env: env })
    }

    /// Listens to `mono` at `sr`. `go(done)` (0..1) says whether to go on; `Ok(None)`: it was stopped.
    pub fn listen(&self, mono: &[f32], sr: f64, go: &dyn Fn(f64) -> bool) -> Result<Option<Posterior>, String> {
        let x = if sr == f64::from(SR) { mono.to_vec() } else { wave_stems::resample(mono, sr, f64::from(SR)) };
        let hop = WINDOW - OVERLAP * HOP;
        let mut padded = vec![0f32; OVERLAP * HOP / 2];
        padded.extend_from_slice(&x);
        let (keep, half) = (FRAMES - OVERLAP, OVERLAP / 2);
        let (mut notes, mut starts) = (vec![], vec![]);
        for at in (0..padded.len()).step_by(hop) {
            if !go(at as f64 / padded.len() as f64) {
                return Ok(None);
            }
            let mut w = padded[at..(at + WINDOW).min(padded.len())].to_vec();
            w.resize(WINDOW, 0.0);
            let input = ort::value::Tensor::from_array(([1usize, WINDOW, 1], w)).map_err(|e| e.to_string())?;
            let mut s = self.session.lock();
            let out = s.run(ort::inputs!["serving_default_input_2:0" => input]).map_err(|e| format!("the note finder failed: {e}"))?;
            for (name, to) in [("StatefulPartitionedCall:1", &mut notes), ("StatefulPartitionedCall:2", &mut starts)] {
                let (_, v) = out[name].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
                to.extend_from_slice(&v[half * KEYS..(half + keep) * KEYS]);
            }
        }
        let n = ((x.len() as f64 / hop as f64 * keep as f64) as usize).min(notes.len() / KEYS);
        notes.truncate(n * KEYS);
        starts.truncate(n * KEYS);
        Ok(Some(Posterior { n, notes, starts }))
    }

    /// The notes in `mono`; `None` when `go` stopped it.
    pub fn notes(&self, mono: &[f32], sr: f64, o: &Options, go: &dyn Fn(f64) -> bool) -> Result<Option<Vec<Heard>>, String> {
        Ok(self.listen(mono, sr, go)?.map(|p| pick(p, o)))
    }
}

/// Seconds of frame `i` (each window's frames run a hair past its samples).
fn seconds(i: usize) -> f64 {
    let hop = HOP as f64 / f64::from(SR);
    let per_window = hop * (FRAMES as f64 - WINDOW as f64 / HOP as f64) + 0.0018;
    i as f64 * hop - per_window * (i / FRAMES) as f64
}

/// The notes of what was heard, by start.
pub fn pick(p: Posterior, o: &Options) -> Vec<Heard> {
    let Posterior { n, mut notes, mut starts } = p;
    if n < 3 {
        return vec![];
    }
    for f in 0..n {
        for k in 0..KEYS {
            if !(o.lowest..=o.highest).contains(&(LOWEST + k as u8)) {
                (notes[f * KEYS + k], starts[f * KEYS + k]) = (0.0, 0.0);
            }
        }
    }
    let at = |f: usize, k: usize| f * KEYS + k;
    // a start is also where a key gets louder over both of the last two frames
    let jump = |f: usize, k: usize| {
        if f < 2 {
            0.0
        } else {
            (notes[at(f, k)] - notes[at(f - 1, k)]).min(notes[at(f, k)] - notes[at(f - 2, k)]).max(0.0)
        }
    };
    let top = starts.iter().copied().fold(0.0, f32::max);
    let most = (0..n).flat_map(|f| (0..KEYS).map(move |k| (f, k))).map(|(f, k)| jump(f, k)).fold(0.0, f32::max);
    if most > 0.0 {
        let j: Vec<f32> = (0..n).flat_map(|f| (0..KEYS).map(move |k| (f, k))).map(|(f, k)| top * jump(f, k) / most).collect();
        starts.iter_mut().zip(j).for_each(|(s, j)| *s = s.max(j));
    }
    let shortest = (o.shortest * f64::from(SR) / HOP as f64).round() as usize;
    let mut left = notes.clone();
    let mut out: Vec<(usize, usize, usize, f32)> = vec![];
    let mean = |a: usize, b: usize, k: usize| (a..b).map(|f| notes[at(f, k)]).sum::<f32>() / (b - a) as f32;
    let hush = |left: &mut [f32], f: usize, k: usize| {
        for q in k.saturating_sub(1)..=(k + 1).min(KEYS - 1) {
            left[at(f, q)] = 0.0;
        }
    };
    for f in (1..n - 1).rev() {
        for k in (0..KEYS).rev() {
            let s = starts[at(f, k)];
            if s < o.start || s <= starts[at(f - 1, k)] || s <= starts[at(f + 1, k)] {
                continue;
            }
            let (mut i, mut quiet) = (f + 1, 0);
            while i < n - 1 && quiet < PATIENCE {
                quiet = if left[at(i, k)] < o.hold { quiet + 1 } else { 0 };
                i += 1;
            }
            i -= quiet;
            if i.saturating_sub(f) <= shortest {
                continue;
            }
            (f..i).for_each(|g| hush(&mut left, g, k));
            out.push((f, i, k, mean(f, i, k)));
        }
    }
    // what no start explained, from its clearest moment outwards
    let mut peaks: Vec<usize> = (0..left.len()).filter(|&i| left[i] > o.hold).collect();
    peaks.sort_by(|&a, &b| left[b].total_cmp(&left[a]).then(a.cmp(&b)));
    for p in peaks {
        if left[p] <= o.hold {
            continue; // taken by a louder one meanwhile
        }
        let (mid, k) = (p / KEYS, p % KEYS);
        left[p] = 0.0;
        let (mut i, mut quiet) = (mid + 1, 0);
        while i < n - 1 && quiet < PATIENCE {
            quiet = if left[at(i, k)] < o.hold { quiet + 1 } else { 0 };
            hush(&mut left, i, k);
            i += 1;
        }
        let end = i - 1 - quiet.min(i - 1);
        let (mut i, mut quiet) = (mid as isize - 1, 0);
        while i > 0 && quiet < PATIENCE as isize {
            quiet = if left[at(i as usize, k)] < o.hold { quiet + 1 } else { 0 };
            hush(&mut left, i as usize, k);
            i -= 1;
        }
        let start = (i + 1 + quiet).max(0) as usize;
        if end > start + shortest {
            out.push((start, end, k, mean(start, end, k)));
        }
    }
    let mut out: Vec<Heard> = out
        .into_iter()
        .map(|(a, b, k, amount)| Heard { start: seconds(a).max(0.0), end: seconds(b).max(0.0), key: LOWEST + k as u8, amount })
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
    out
}

/// How strong a key's pitch sounds in `x[from..to]` (seconds).
fn strength(x: &[f32], sr: f64, key: u8, from: f64, to: f64) -> f64 {
    let (a, b) = ((from.max(0.0) * sr) as usize, ((to * sr) as usize).min(x.len()));
    if b <= a {
        return 0.0;
    }
    let w = std::f64::consts::TAU * 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2() / sr;
    let n = (b - a) as f64;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x[a..b].iter().enumerate() {
        let fade = (std::f64::consts::PI * (i as f64 + 0.5) / n).sin().powi(2);
        let (s, c) = (w * i as f64).sin_cos();
        re += f64::from(*v) * c * fade;
        im += f64::from(*v) * s * fade;
    }
    re.hypot(im) / n
}

/// Puts held notes back together: a drum on top of one makes it look like two. Where a key follows
/// itself and its pitch did not get stronger, nobody played it again.
pub fn join_held(notes: Vec<Heard>, x: &[f32], sr: f64) -> Vec<Heard> {
    let mut out: Vec<Heard> = vec![];
    for n in notes {
        if let Some(p) = out.iter_mut().rev().find(|p| p.key == n.key) {
            let gap = n.start - p.end;
            if gap < 0.1 && n.start > p.start + 0.05 {
                let (before, after) =
                    (strength(x, sr, n.key, n.start - 0.11, n.start - 0.01), strength(x, sr, n.key, n.start + 0.03, n.start + 0.13));
                if after < before * 1.2 {
                    p.end = p.end.max(n.end);
                    p.amount = p.amount.max(n.amount);
                    continue;
                }
            }
        }
        out.push(n);
    }
    out
}

/// Keeps one note at a time (a bass, a lead): where two overlap the surer one stays, the other is cut short.
pub fn one_voice(mut notes: Vec<Heard>, shortest: f64) -> Vec<Heard> {
    notes.sort_by(|a, b| b.amount.total_cmp(&a.amount));
    let mut kept: Vec<Heard> = vec![];
    for mut n in notes {
        for k in &kept {
            if n.start < k.end && n.end > k.start {
                if n.start < k.start {
                    n.end = n.end.min(k.start);
                } else {
                    n.start = n.start.max(k.end);
                }
            }
        }
        if n.end - n.start >= shortest {
            kept.push(n);
        }
    }
    kept.sort_by(|a, b| a.start.total_cmp(&b.start));
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays `notes` (start, end, key) with a few harmonics and a plucked shape.
    fn play(notes: &[(f64, f64, u8)], secs: f64) -> Vec<f32> {
        let sr = 44100.0;
        let mut y = vec![0f32; (secs * sr) as usize];
        for &(a, b, key) in notes {
            let hz = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
            for i in (a * sr) as usize..((b * sr) as usize).min(y.len()) {
                let t = i as f64 / sr - a;
                let env = (t / 0.004).min(1.0) * (-t * 1.5).exp() * ((b - a - t) / 0.02).clamp(0.0, 1.0);
                y[i] +=
                    ((1..=6).map(|h| (std::f64::consts::TAU * hz * h as f64 * t).sin() / (h * h) as f64).sum::<f64>() * env * 0.25) as f32;
            }
        }
        y
    }

    /// Share of notes found (same key, start within 50 ms), and share of the found ones that are right.
    fn score(want: &[(f64, f64, u8)], got: &[Heard]) -> (f64, f64) {
        let hit = want.iter().filter(|w| got.iter().any(|g| g.key == w.2 && (g.start - w.0).abs() < 0.05)).count();
        let right = got.iter().filter(|g| want.iter().any(|w| g.key == w.2 && (g.start - w.0).abs() < 0.05)).count();
        (hit as f64 / want.len() as f64, right as f64 / got.len().max(1) as f64)
    }

    #[test]
    fn chords_a_bass_and_a_melody_come_back_as_they_were_played() {
        let m = BasicPitch::load().unwrap();
        // four bars of chords over ten seconds: past several window borders
        let chords: Vec<_> = [[57, 60, 64], [53, 57, 60], [48, 52, 55], [55, 59, 62]]
            .iter()
            .cycle()
            .take(8)
            .enumerate()
            .flat_map(|(i, c)| c.iter().map(move |k| (0.3 + i as f64 * 1.25, 0.3 + i as f64 * 1.25 + 1.1, *k as u8)))
            .collect();
        let bass: Vec<_> = [33, 33, 36, 29, 31, 33, 40, 28]
            .iter()
            .enumerate()
            .map(|(i, k)| (0.3 + i as f64 * 0.6, 0.8 + i as f64 * 0.6, *k as u8))
            .collect();
        let lead: Vec<_> = [69, 72, 76, 74, 72, 71, 69, 67, 64, 69]
            .iter()
            .enumerate()
            .map(|(i, k)| (0.3 + i as f64 * 0.35, 0.6 + i as f64 * 0.35, *k as u8))
            .collect();
        for (what, want, secs, one) in [("chords", &chords, 11.0, false), ("bass", &bass, 6.0, true), ("melody", &lead, 4.5, true)] {
            let mut got = m.notes(&play(want, secs), 44100.0, &Options::default(), &|_| true).unwrap().unwrap();
            if one {
                got = one_voice(got, 0.06);
            }
            let (found, right) = score(want, &got);
            println!("{what}: found {:.0} %, right {:.0} %, {} notes", found * 100.0, right * 100.0, got.len());
            assert!(found > 0.85 && right > 0.75, "{what}: {found} {right} {got:?}");
        }
    }

    #[test]
    fn silence_has_no_notes_and_it_can_be_stopped() {
        let m = BasicPitch::load().unwrap();
        assert!(m.notes(&vec![0.0; 44100 * 3], 44100.0, &Options::default(), &|_| true).unwrap().unwrap().is_empty());
        assert!(m.notes(&vec![0.0; 44100 * 30], 44100.0, &Options::default(), &|d| d < 0.3).unwrap().is_none());
    }

    #[test]
    fn a_held_note_is_one_and_a_repeated_one_stays_two() {
        let held = play(&[(0.2, 2.2, 57)], 2.5);
        let twice = play(&[(0.2, 1.2, 57), (1.2, 2.2, 57)], 2.5);
        let cut = |x: &[f32]| {
            let half = |start, end| Heard { start, end, key: 57, amount: 0.6 };
            join_held(vec![half(0.2, 1.17), half(1.2, 2.2)], x, 44100.0).len()
        };
        assert_eq!((cut(&held), cut(&twice)), (1, 2));
    }

    #[test]
    fn one_voice_never_overlaps() {
        let n = |start, end, key, amount| Heard { start, end, key, amount };
        let got = one_voice(vec![n(0.0, 1.0, 40, 0.5), n(0.5, 1.5, 52, 0.9), n(1.4, 2.0, 40, 0.6)], 0.05);
        assert_eq!(got.iter().map(|x| (x.start, x.end, x.key)).collect::<Vec<_>>(), [(0.0, 0.5, 40), (0.5, 1.5, 52), (1.5, 2.0, 40)]);
    }
}
