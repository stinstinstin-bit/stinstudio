//! Everything Chop works out about a recording, off the audio thread: where to slice it
//! (transient, beat grid snapped to hits, even, manual, syllable, embedded markers), each
//! slice's note and whether it ends a word, the PSOLA pitch marks, the hits Loop's Beats stretch
//! uses, the key, "Find hits", "Tidy on load", Re-chop, the Tonal/Studio stretch variant, and
//! Vocal mode's Scatter (the pattern writer). Nothing here runs on the audio thread.

use std::sync::Arc;

use crate::dsp::{Biquad, FilterType};
use crate::model::SamplerState;
use crate::pitch::{midi_to_hz, PitchAnalysis, ANALYSIS_RATE};
use crate::sources::Audio;
use wave_audio_file::PAD_LEAD;

use super::data::{ChopData, Hosted, SliceDef, Variant, MAX_SLICES};

/// Shortest slice any method keeps (shorter ones merge into the one before).
pub const MIN_SLICE_S: f64 = 0.06;

/// How to slice.
#[derive(Clone, Debug, PartialEq)]
pub enum SliceBy {
    /// Onsets at or above the sensitivity's threshold (0..1, higher = more slices).
    Transient(f32),
    /// A grid of `grid` beats over a loop of `beats` beats, each line snapped to a hit nearby.
    Beat {
        grid: f64,
        beats: f64,
    },
    Even(usize),
    Manual(Vec<usize>),
    Syllable,
    /// Embedded cue / region markers (frames), see [`read_wav_cues`].
    Markers(Vec<usize>),
}

pub fn mono(a: &Audio) -> Vec<f32> {
    (0..a.frames).map(|i| 0.5 * (a.data[2 * (PAD_LEAD + i)] + a.data[2 * (PAD_LEAD + i) + 1])).collect()
}

/// Onsets as frames with their strengths, strongest = 1 (the engine's SuperFlux detector).
pub fn onsets(a: &Audio) -> Vec<(usize, f32)> {
    crate::slices::onsets(a).into_iter().map(|o| ((o.pos as f64 * a.frames as f64).round() as usize, o.strength)).collect()
}

/// The strength threshold for a sensitivity 0..1.
pub fn threshold(sens: f32) -> f32 {
    let s = sens.clamp(0.0, 1.0);
    (1.0 - s).powi(2) * 0.9 + 0.005
}

pub fn transient_points(a: &Audio, sens: f32) -> Vec<usize> {
    let thr = threshold(sens);
    let mut p = vec![0];
    p.extend(onsets(a).into_iter().filter(|o| o.1 >= thr).map(|o| o.0));
    p
}

/// Kick onsets: rises in the band under 150 Hz, each placed where the hit's own wave first
/// reaches a tenth of its peak. The broadband detector can miss a clean sine kick (or place it
/// a frame early), and Beats must start every kick on time.
pub fn low_onsets(a: &Audio) -> Vec<usize> {
    let sr = a.sr.max(1) as f32;
    let m = mono(a);
    let mut lp = [Biquad::default(); 2];
    for b in lp.iter_mut() {
        b.set(FilterType::Lowpass, sr, 150.0, 0.707, 0.0);
    }
    let hop = ((0.0025 * sr) as usize).max(1);
    let env: Vec<f32> = m
        .chunks(hop)
        .map(|c| {
            c.iter()
                .map(|&x| {
                    let y = lp.iter_mut().fold(x, |y, b| b.tick(y));
                    y * y
                })
                .sum::<f32>()
                / c.len() as f32
        })
        .collect();
    let top = env.iter().copied().fold(0.0f32, f32::max);
    if top <= 1e-12 {
        return vec![];
    }
    let floor = top * 1e-3;
    let look = ((0.02 * sr) as usize / hop).max(1);
    let gap = ((0.06 * sr) as usize / hop).max(1);
    let mut out = vec![];
    let mut last: Option<usize> = None;
    for i in 1..env.len() {
        if env[i] < floor || env[i] <= env[i - 1] || last.is_some_and(|l| i - l < gap) {
            continue;
        }
        let lo = env[i.saturating_sub(look)..i].iter().copied().fold(f32::INFINITY, f32::min);
        if env[i] < lo * 4.0 {
            continue;
        }
        last = Some(i);
        let w0 = i.saturating_sub(2) * hop;
        let w1 = ((i + 4) * hop).min(m.len());
        let pk = m[w0..w1].iter().fold(0.0f32, |p, x| p.max(x.abs()));
        let at = m[w0..w1].iter().position(|x| x.abs() >= 0.1 * pk).map_or(w0, |p| w0 + p);
        out.push(at);
    }
    out
}

/// Hits for the Beats stretch: the broadband onsets at a middle sensitivity plus the kick
/// onsets, a kick replacing a broadband onset within 30 ms of it; the first at 0.
pub fn beat_hits(a: &Audio) -> Vec<usize> {
    let near = (0.03 * a.sr as f32) as usize;
    let kicks = low_onsets(a);
    let mut hits: Vec<usize> =
        transient_points(a, 0.5).into_iter().filter(|&o| o == 0 || !kicks.iter().any(|&k| k.abs_diff(o) < near)).collect();
    hits.extend(kicks);
    hits.sort_unstable();
    hits.dedup();
    if hits.first() != Some(&0) {
        hits.insert(0, 0);
    }
    hits
}

pub fn even_points(frames: usize, n: usize) -> Vec<usize> {
    let n = n.clamp(1, MAX_SLICES);
    (0..n).map(|k| (k as f64 * frames as f64 / n as f64).round() as usize).collect()
}

pub fn beat_points(a: &Audio, grid: f64, beats: f64) -> Vec<usize> {
    let frames = a.frames as f64;
    let fpb = frames / beats.max(1e-3);
    let step = (grid * fpb).max(1.0);
    let hits = onsets(a);
    let win = (0.25 * step).min(0.03 * a.sr as f64);
    let mut p = vec![];
    let mut x = 0.0;
    while x < frames - 1.0 && p.len() < MAX_SLICES {
        let snapped = hits
            .iter()
            .map(|h| h.0 as f64)
            .filter(|h| (h - x).abs() <= win)
            .min_by(|a, b| (a - x).abs().partial_cmp(&(b - x).abs()).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(x);
        p.push(snapped.round() as usize);
        x += step;
    }
    p
}

/// Slices from cut points: sorted, inside the file, the shortest merged away.
pub fn points_to_slices(points: &[usize], frames: usize, sr: u32) -> Vec<SliceDef> {
    let mut p: Vec<usize> = points.iter().copied().filter(|&x| x < frames).collect();
    p.sort_unstable();
    p.dedup();
    let min = (MIN_SLICE_S * 0.25 * sr as f64) as usize;
    let mut keep: Vec<usize> = vec![];
    for x in p {
        if keep.last().is_none_or(|&l| x >= l + min.max(1)) {
            keep.push(x);
        }
    }
    keep.truncate(MAX_SLICES);
    keep.iter()
        .enumerate()
        .map(|(i, &s)| SliceDef::new(s, keep.get(i + 1).copied().unwrap_or(frames)))
        .filter(|s| s.end > s.start)
        .collect()
}

/// Syllables: voiced runs of the pitch analysis (200 frames/s), split at deep energy valleys,
/// each starting with the unvoiced consonant before it; shorter than 60 ms merges into the one
/// before. Each slice gets its median note and whether a pause follows (a word end).
pub fn syllable_slices(a: &Audio, pa: &PitchAnalysis) -> Vec<SliceDef> {
    let step = (a.sr as f32 / ANALYSIS_RATE) as usize;
    let n = pa.curve.len().min(pa.levels.len());
    if n == 0 || step == 0 {
        return vec![];
    }
    let top = pa.levels.iter().copied().fold(0f32, f32::max);
    if top <= 0.0 {
        return vec![];
    }
    let floor = top * 0.05;
    let voiced: Vec<bool> = (0..n).map(|f| pa.curve[f].is_finite() && pa.levels[f] > floor).collect();
    // voiced runs, gaps of two frames bridged
    let mut runs: Vec<(usize, usize)> = vec![];
    let mut f = 0;
    while f < n {
        if !voiced[f] {
            f += 1;
            continue;
        }
        let s = f;
        let mut e = f;
        while e < n && (voiced[e] || (e + 2 < n && (voiced[e + 1] || voiced[e + 2]))) {
            e += 1;
        }
        runs.push((s, e));
        f = e + 1;
    }
    // split at deep valleys (both sides at least 60 ms)
    let minf = (MIN_SLICE_S * ANALYSIS_RATE as f64) as usize;
    let mut split: Vec<(usize, usize)> = vec![];
    for (s, e) in runs {
        let mut from = s;
        let mut k = s + minf;
        while k + minf < e {
            let lv = pa.levels[k];
            let left = pa.levels[from..k].iter().copied().fold(0f32, f32::max);
            let right = pa.levels[k + 1..(k + minf).min(e)].iter().copied().fold(0f32, f32::max);
            let is_min = pa.levels[k - 1] >= lv && pa.levels[k + 1] >= lv;
            if is_min && lv < 0.3 * left.min(right) {
                split.push((from, k));
                from = k;
                k += minf;
            } else {
                k += 1;
            }
        }
        split.push((from, e));
    }
    // starts: back over the consonant before each voiced run
    let mut syl: Vec<(usize, usize, usize)> = vec![]; // (start, voiced start, voiced end) in frames
    let mut prev_end = 0;
    for (s, e) in split {
        let mut st = s;
        while st > prev_end && s - st < 16 && pa.levels[st - 1] > floor && !voiced[st - 1] {
            st -= 1;
        }
        syl.push((st, s, e));
        prev_end = e;
    }
    // merge the short ones
    let mut merged: Vec<(usize, usize, usize)> = vec![];
    for s in syl {
        match merged.last_mut() {
            Some(m) if s.2 - s.0 < minf => m.2 = s.2,
            _ => merged.push(s),
        }
    }
    let frames = a.frames;
    let mut out = vec![];
    for (i, &(st, vs, ve)) in merged.iter().enumerate() {
        let start = (st * step).min(frames.saturating_sub(1));
        let end = match merged.get(i + 1) {
            Some(nx) => nx.0 * step,
            None => {
                // the last one rings to where the sound ends
                let mut z = ve;
                while z < n && pa.levels[z] > floor * 0.5 {
                    z += 1;
                }
                (z + 10) * step
            }
        }
        .min(frames);
        if end <= start {
            continue;
        }
        let mut sl = SliceDef::new(start, end);
        let mut notes: Vec<f32> = (vs..ve.min(n)).filter(|&f| voiced[f]).map(|f| pa.curve[f]).collect();
        if !notes.is_empty() {
            notes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            sl.note = notes[notes.len() / 2];
        }
        sl.word_end = match merged.get(i + 1) {
            Some(nx) => nx.1.saturating_sub(ve) > 24,
            None => true,
        };
        out.push(sl);
        if out.len() >= MAX_SLICES {
            break;
        }
    }
    out
}

/// Each slice's median note from the pitch analysis (NaN where it is unvoiced).
pub fn slice_notes(a: &Audio, slices: &mut [SliceDef], pa: &PitchAnalysis) {
    let step = (a.sr as f32 / ANALYSIS_RATE).max(1.0) as usize;
    for s in slices.iter_mut() {
        let (f0, f1) = (s.start / step, (s.end / step).min(pa.curve.len()));
        let mut v: Vec<f32> = (f0..f1).map(|f| pa.curve[f]).filter(|x| x.is_finite()).collect();
        if v.len() * 3 >= (f1.saturating_sub(f0)).max(1) {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            s.note = v[v.len() / 2];
        }
    }
}

/// PSOLA analysis marks: in voiced parts one per period on the low-passed waveform's peak
/// (parabolic), each searched about one period after the last.
pub fn pitch_marks(a: &Audio, pa: &PitchAnalysis) -> Vec<f64> {
    let x = mono(a);
    let sr = a.sr as f32;
    let mut lp1 = Biquad::default();
    let mut lp2 = Biquad::default();
    lp1.set(FilterType::Lowpass, sr, 900.0, 0.6, 0.0);
    lp2.set(FilterType::Lowpass, sr, 900.0, 0.6, 0.0);
    let mut y: Vec<f32> = x.iter().map(|&v| lp2.tick(lp1.tick(v))).collect();
    // the two biquads delay the fundamental a little; align by the group delay at low pitch
    // (small against a period: marks only need to be periodic)
    y.iter_mut().for_each(|v| *v = crate::dsp::flush(*v));
    let step = sr / ANALYSIS_RATE;
    let per_at = |t: f64| -> Option<f64> {
        let f = (t / step as f64) as usize;
        let m = *pa.curve.get(f)?;
        if m.is_finite() {
            Some(sr as f64 / midi_to_hz(m) as f64)
        } else {
            None
        }
    };
    let peak = |c: f64, r: f64| -> f64 {
        let a0 = (c - r).ceil().max(1.0) as usize;
        let b0 = ((c + r).floor() as usize).min(y.len().saturating_sub(2));
        if b0 <= a0 {
            return c;
        }
        let mut best = a0;
        for k in a0..=b0 {
            if y[k] > y[best] {
                best = k;
            }
        }
        let (l, m, r2) = (y[best - 1] as f64, y[best] as f64, y[best + 1] as f64);
        let den = l - 2.0 * m + r2;
        let off = if den.abs() > 1e-12 { (0.5 * (l - r2) / den).clamp(-0.5, 0.5) } else { 0.0 };
        best as f64 + off
    };
    let mut marks = vec![];
    let mut t = 0.0f64;
    let end = x.len() as f64;
    while t < end {
        let Some(p) = per_at(t) else {
            t += step as f64;
            continue;
        };
        let mut m = peak(t + 0.5 * p, 0.5 * p);
        if marks.last().is_some_and(|&l: &f64| m <= l + 0.5 * p) {
            m = marks.last().copied().unwrap_or(0.0) + p;
        }
        marks.push(m);
        while let Some(p) = per_at(m) {
            let g = peak(m + p, 0.2 * p);
            let g = g.max(m + 0.6 * p);
            if g >= end - 2.0 {
                break;
            }
            marks.push(g);
            m = g;
        }
        t = m + step as f64;
    }
    marks.dedup_by(|a, b| *a <= *b);
    marks
}

/// Pitch class of the key the voiced notes fit best (Krumhansl–Schmuckler, major and minor
/// profiles; a minor key gives its own tonic). `None` with too little voiced sound.
pub fn detect_key(pa: &PitchAnalysis) -> Option<u8> {
    const MAJ: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MIN: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let mut h = [0f32; 12];
    let mut n = 0;
    for (c, l) in pa.curve.iter().zip(&pa.levels) {
        if c.is_finite() {
            h[(c.round() as i32).rem_euclid(12) as usize] += l.max(1e-6);
            n += 1;
        }
    }
    if n < 20 {
        return None;
    }
    let corr = |p: &[f32; 12], k: usize| {
        let mh = h.iter().sum::<f32>() / 12.0;
        let mp = p.iter().sum::<f32>() / 12.0;
        let (mut s, mut a, mut b) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let x = h[(i + k) % 12] - mh;
            let y = p[i] - mp;
            s += x * y;
            a += x * x;
            b += y * y;
        }
        s / (a * b).sqrt().max(1e-9)
    };
    (0..12)
        .flat_map(|k| [(corr(&MAJ, k), k), (corr(&MIN, k), k)])
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|b| b.1 as u8)
}

/// Cue points (sample offsets) from a WAV file's `cue ` chunk, sorted. Errors on a file that
/// is not RIFF/WAVE; a file without cues gives none.
pub fn read_wav_cues(bytes: &[u8]) -> Result<Vec<usize>, String> {
    let u32le = |b: &[u8], i: usize| -> Option<u32> { b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])) };
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut at = 12;
    let mut out = vec![];
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32le(bytes, at + 4).ok_or("truncated chunk")? as usize;
        let body = at + 8;
        if body + len > bytes.len() {
            return Err("chunk runs past the end of the file".into());
        }
        if id == b"cue " {
            let n = u32le(bytes, body).ok_or("truncated cue chunk")? as usize;
            if 4 + n * 24 > len {
                return Err("cue chunk shorter than its count".into());
            }
            for k in 0..n {
                let e = body + 4 + k * 24;
                out.push(u32le(bytes, e + 20).ok_or("truncated cue")? as usize);
            }
        }
        at = body + len + (len & 1);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// "Find hits": the `n` strongest onsets that are distinct (not within 50 ms of a chosen one
/// and not sounding like one: level, brightness and noisiness over their first 30 ms).
pub fn find_hits(a: &Audio, n: usize) -> Vec<usize> {
    let x = mono(a);
    let sr = a.sr as f64;
    let mut hits = onsets(a);
    hits.sort_by(|p, q| q.1.partial_cmp(&p.1).unwrap_or(std::cmp::Ordering::Equal));
    let feat = |at: usize| -> [f32; 3] {
        let w = (0.03 * sr) as usize;
        let seg = &x[at.min(x.len())..(at + w).min(x.len())];
        if seg.len() < 2 {
            return [0.0; 3];
        }
        let rms = (seg.iter().map(|v| v * v).sum::<f32>() / seg.len() as f32).sqrt();
        let diff = (seg.windows(2).map(|d| (d[1] - d[0]).powi(2)).sum::<f32>() / seg.len() as f32).sqrt();
        let zc = seg.windows(2).filter(|d| (d[0] >= 0.0) != (d[1] >= 0.0)).count() as f32 / seg.len() as f32;
        [20.0 * rms.max(1e-6).log10() / 60.0, diff / rms.max(1e-6), zc * 10.0]
    };
    let mut chosen: Vec<(usize, [f32; 3])> = vec![];
    for (at, _) in hits {
        let f = feat(at);
        let near = chosen.iter().any(|(c, cf)| {
            let close = (*c as f64 - at as f64).abs() < 0.05 * sr;
            let d = cf.iter().zip(&f).map(|(p, q)| (p - q).powi(2)).sum::<f32>().sqrt();
            close || d < 0.02
        });
        if !near {
            chosen.push((at, f));
        }
        if chosen.len() >= n {
            break;
        }
    }
    let mut out: Vec<usize> = chosen.into_iter().map(|c| c.0).collect();
    out.sort_unstable();
    out
}

/// "Tidy on load": where the sound starts and ends (−60 dBFS), the gain to a −1 dBFS peak and
/// the recording's note (median of its voiced pitch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tidy {
    pub start: usize,
    pub end: usize,
    pub gain_db: f32,
    pub root: Option<f32>,
}

pub fn tidy(a: &Audio, pa: &PitchAnalysis) -> Tidy {
    let x = mono(a);
    let thr = 0.001;
    let start = x.iter().position(|v| v.abs() > thr).unwrap_or(0);
    let end = x.iter().rposition(|v| v.abs() > thr).map_or(x.len(), |e| e + 1);
    let pk = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    let gain_db = if pk > 0.0 { -1.0 - 20.0 * pk.log10() } else { 0.0 };
    let mut v: Vec<f32> = pa.curve.iter().copied().filter(|c| c.is_finite()).collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Tidy { start, end, gain_db, root: v.get(v.len() / 2).copied() }
}

/// How readily a recording without words is cut at its hits (the Sensitivity row's default).
const WORDLESS_SENS: f32 = 0.5;

/// Everything at once: slices by `by`, notes, word ends, marks, hits, key and the hosted
/// sampler for Classic. `loop_beats`: the recording's length in beats (0 = unknown).
pub fn analyze(audio: Arc<Audio>, by: &SliceBy, loop_beats: f64) -> ChopData {
    let m = mono(&audio);
    let pa = crate::pitch::analyze(&m, audio.sr as f32);
    let frames = audio.frames;
    let sr = audio.sr;
    let beats = if loop_beats > 0.0 { loop_beats } else { (frames as f64 / sr.max(1) as f64 * 2.0).max(0.25) };
    let mut slices = match by {
        SliceBy::Transient(s) => points_to_slices(&transient_points(&audio, *s), frames, sr),
        SliceBy::Beat { grid, beats: b } => points_to_slices(&beat_points(&audio, *grid, if *b > 0.0 { *b } else { beats }), frames, sr),
        SliceBy::Even(n) => points_to_slices(&even_points(frames, *n), frames, sr),
        SliceBy::Manual(p) | SliceBy::Markers(p) => {
            let mut p = p.clone();
            p.push(0);
            points_to_slices(&p, frames, sr)
        }
        SliceBy::Syllable => syllable_slices(&audio, &pa),
    };
    // nothing sung in it (drums, chords, a whole beat): it is cut at its hits, not left silent
    let no_words = *by == SliceBy::Syllable && slices.is_empty();
    if no_words {
        slices = points_to_slices(&transient_points(&audio, WORDLESS_SENS), frames, sr);
    }
    if *by != SliceBy::Syllable || no_words {
        slice_notes(&audio, &mut slices, &pa);
        if let Some(l) = slices.last_mut() {
            l.word_end = true;
        }
    }
    let hits = beat_hits(&audio);
    let marks = pitch_marks(&audio, &pa);
    let t = tidy(&audio, &pa);
    let root = t.root.map_or(60, |r| r.round().clamp(0.0, 127.0) as u8);
    let smp = crate::rt::SmpRt::new(&SamplerState::default(), None);
    let chans = vec![super::data::hosted_chan(1, Some(audio.clone()), smp, None, root)];
    ChopData {
        key: detect_key(&pa),
        audio: Some(audio),
        slices,
        base_key: 36,
        root,
        marks,
        onsets: hits,
        loop_beats,
        variant: None,
        hosted: Some(Hosted { chans, base: smp, compat_slices: false }),
        ..ChopData::default()
    }
}

/// A one-shot as a drum lane's sample layer plays it: the whole recording as one slice, read
/// with Tape pitch (no pitch or hit analysis: a lane plays it from its start, resampled).
pub fn one_shot(audio: Arc<Audio>) -> ChopData {
    let frames = audio.frames;
    let mut slices = points_to_slices(&[0], frames, audio.sr);
    if let Some(l) = slices.last_mut() {
        l.word_end = true;
    }
    let smp = crate::rt::SmpRt::new(&SamplerState::default(), None);
    let chans = vec![super::data::hosted_chan(1, Some(audio.clone()), smp, None, 60)];
    ChopData {
        audio: Some(audio),
        slices,
        base_key: 36,
        root: 60,
        hosted: Some(Hosted { chans, base: smp, compat_slices: false }),
        ..ChopData::default()
    }
}

/// Re-chop: a print of Chop's own output, sliced again by transient into a new Chop.
pub fn rechop(print: Arc<Audio>, sens: f32) -> ChopData {
    analyze(print, &SliceBy::Transient(sens), 0.0)
}

/// The Tonal / Studio variant: the loop stretched with the engine's pitch-keeping stretcher to
/// exactly `beats` at `bpm`, transposed by `semis`. Studio uses the same stretcher (its larger
/// blocks are the stretcher's own setting, not exposed yet).
pub fn render_variant(d: &ChopData, beats: f64, bpm: f64, semis: f32, studio: bool) -> Result<Variant, String> {
    let a = d.audio.as_ref().ok_or("no audio")?;
    let inter: Vec<f32> = a.data[2 * PAD_LEAD..2 * (PAD_LEAD + a.frames)].to_vec();
    let out_frames = beats * 60.0 / bpm.max(1.0) * a.sr as f64;
    let ratio = out_frames / a.frames.max(1) as f64;
    let out = wave_stretch::stretch_shift_stereo(&inter, a.sr, ratio, semis)?;
    Ok(Variant { bpm, semis, studio, audio: Arc::new(Audio::from_stereo(out, a.sr, a.channels)) })
}

// ------------------------------------------------------------------ Vocal mode's Scatter

/// A song section (Compass tags) for section-aware Scatter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Section {
    Verse,
    Build,
    Drop,
    Break,
}

/// One written hit: a note on the tile `tile` (a slice) at `beat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub beat: f64,
    pub tile: usize,
    pub vel: f32,
    /// Pitch offset (whole semitones as cents), within the pitch range.
    pub cents: f32,
    pub locked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Scatter {
    pub bars: u32,
    pub tiles: Vec<usize>,
    /// 0..1
    pub density: f32,
    pub pitch_range: f32,
    pub vel_range: f32,
    pub seed: u32,
    /// Off-beats, the "and" of 4, 16th pickups, phrase ends.
    pub allow: [bool; 4],
    pub phrase_ends_only: bool,
    /// Beats where the lead, the kick or the snare are busy (start, end).
    pub avoid: Vec<(f64, f64)>,
    pub locked: Vec<Hit>,
    /// (start beat, end beat, kind).
    pub sections: Vec<(f64, f64, Section)>,
}

/// The slices Scatter may place for Kind `kind` (an index into [`super::params::KIND`]): All,
/// Adlibs (mid-length, mid-level), Shouts (the loudest), Breaths (the quietest), Vowels (held,
/// 0.25–0.8 s), Chops (short), Phrases (long), Ear candy (the shortest). Read from each slice's
/// length and level against the loudest slice; a kind no slice fits falls back to every slice.
pub fn kind_tiles(d: &ChopData, kind: usize) -> Vec<usize> {
    let all: Vec<usize> = (0..d.slices.len()).collect();
    let Some(a) = d.audio.as_ref() else { return all };
    let m = mono(a);
    let sr = a.sr.max(1) as f32;
    let facts: Vec<(f32, f32)> = d
        .slices
        .iter()
        .map(|s| {
            let (lo, hi) = (s.start.min(m.len()), s.end.min(m.len()));
            let x = &m[lo..hi.max(lo)];
            let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
            ((hi.saturating_sub(lo)) as f32 / sr, rms)
        })
        .collect();
    let loudest = facts.iter().map(|f| f.1).fold(0.0f32, f32::max).max(1e-9);
    let rel = |r: f32| 20.0 * (r / loudest).max(1e-9).log10();
    let fits = |&(dur, rms): &(f32, f32)| -> bool {
        let db = rel(rms);
        match kind {
            1 => (0.15..0.6).contains(&dur) && db > -18.0 && db < -3.0,
            2 => db >= -3.0,
            3 => db <= -18.0,
            4 => (0.25..0.8).contains(&dur) && db > -18.0,
            5 => dur < 0.25 && db > -18.0,
            6 => dur >= 0.8,
            7 => dur < 0.15 && db > -18.0,
            _ => true,
        }
    };
    let picked: Vec<usize> = facts.iter().enumerate().filter(|(_, f)| fits(f)).map(|(i, _)| i).collect();
    if picked.is_empty() {
        all
    } else {
        picked
    }
}

/// The 16th steps of bar `bar` Scatter may use, given the allowed kinds.
pub fn allowed_steps(s: &Scatter, bar: u32) -> [bool; 16] {
    let mut ok = [false; 16];
    let phrase_end_bar = bar % 4 == 3;
    if s.phrase_ends_only {
        if phrase_end_bar {
            for k in [10, 12, 14, 15] {
                ok[k] = true;
            }
        }
        return ok;
    }
    if s.allow[0] {
        for k in [2, 6, 10, 14] {
            ok[k] = true;
        }
    }
    if s.allow[1] {
        ok[14] = true;
    }
    if s.allow[2] {
        ok[15] = true;
    }
    if s.allow[3] && phrase_end_bar {
        for k in [10, 12, 14, 15] {
            ok[k] = true;
        }
    }
    ok
}

/// The density factor at `beat`: thinner in drops, fuller in breaks and in the bar before a drop.
fn section_factor(s: &Scatter, beat: f64) -> f32 {
    let mut f = 1.0;
    for &(a, b, k) in &s.sections {
        if beat >= a && beat < b {
            f = match k {
                Section::Drop => 0.35,
                Section::Break => 1.5,
                Section::Build => 1.2,
                Section::Verse => 1.0,
            };
        }
        if k == Section::Drop && beat >= a - 4.0 && beat < a {
            f = 2.0;
        }
    }
    f
}

/// Scatter: seeded hits on the allowed grid only, never inside an avoid window; locked hits
/// stay where they are and their steps are not reused. Same input, same pattern.
pub fn scatter(s: &Scatter) -> Vec<Hit> {
    let mut rng = s.seed.wrapping_mul(0x9E37_79B9) | 1;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        (rng >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut out: Vec<Hit> = s.locked.iter().map(|h| Hit { locked: true, ..*h }).collect();
    if s.tiles.is_empty() {
        return out;
    }
    for bar in 0..s.bars {
        let ok = allowed_steps(s, bar);
        for (k, &allowed) in ok.iter().enumerate() {
            // draw every step's numbers, so a lock or an avoid elsewhere never shifts the rest
            let (r0, r1, r2, r3) = (next(), next(), next(), next());
            if !allowed {
                continue;
            }
            let beat = bar as f64 * 4.0 + k as f64 * 0.25;
            if s.avoid.iter().any(|&(a, b)| beat >= a && beat < b) {
                continue;
            }
            if s.locked.iter().any(|h| (h.beat - beat).abs() < 0.25 - 1e-9) {
                continue;
            }
            if r0 >= (s.density * section_factor(s, beat)).min(1.0) {
                continue;
            }
            let tile = s.tiles[((r1 * s.tiles.len() as f32) as usize).min(s.tiles.len() - 1)];
            let vel = (1.0 - s.vel_range.clamp(0.0, 1.0) * r2).clamp(0.05, 1.0);
            let cents = ((r3 * 2.0 - 1.0) * s.pitch_range).round() * 100.0;
            out.push(Hit { beat, tile, vel, cents, locked: false });
        }
    }
    out.sort_by(|a, b| a.beat.partial_cmp(&b.beat).unwrap_or(std::cmp::Ordering::Equal));
    out
}

// ------------------------------------------------------------------ Vocal mode's Pre-verb

/// A Pre-verb hand-off: what Expanse's Reverse mode renders for one hit and where its render
/// lands. Chop only finds the hit's true onset (the first sound inside the slice, not its cut
/// point) and places the returned swell so that it ends exactly there; Expanse owns the effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preverb {
    /// The recording's frames to feed the reverb (the hit's slice).
    pub src_start: usize,
    pub src_end: usize,
    /// The hit's onset in song frames (the hit's position plus the silence before its sound).
    pub onset: u64,
    /// How long a swell to ask for, frames.
    pub swell: usize,
}

/// The job for slice `slice` played at song frame `hit_at`, asking for a swell of `swell_s`
/// seconds (sample rate of the recording; the host converts if the song runs at another).
pub fn preverb_job(d: &ChopData, slice: usize, hit_at: u64, swell_s: f32) -> Option<Preverb> {
    let a = d.audio.as_ref()?;
    let s = d.slices.get(slice)?;
    let m = mono(a);
    let seg = &m[s.start.min(m.len())..s.end.min(m.len())];
    let pk = seg.iter().fold(0f32, |p, x| p.max(x.abs()));
    // the onset: the first frame within 30 dB of the slice's peak
    let thr = pk * 0.0316;
    let lead = if pk > 0.0 { seg.iter().position(|x| x.abs() >= thr).unwrap_or(0) } else { 0 };
    let swell = (swell_s.clamp(0.05, 8.0) * a.sr as f32) as usize;
    Some(Preverb { src_start: s.start, src_end: s.end, onset: hit_at + lead as u64, swell })
}

/// Where a rendered swell of `len` frames starts so its last frame is the hit's onset (the
/// render's own trailing silence below −60 dBFS is trimmed first): `(start frame, frames used)`.
pub fn preverb_place(job: &Preverb, render: &[f32]) -> (u64, usize) {
    let used = render.iter().rposition(|x| x.abs() > 0.001).map_or(0, |e| e + 1);
    (job.onset.saturating_sub(used as u64), used)
}
