//! Edit: the engine side of Lyric's Melodyne-style note editor.
//!
//! Everything heavy runs **off the audio thread** on a worker:
//! - [`EditTake::analyze`]: the engine's pitch analysis (`pitch::analyze`: YIN curve, levels,
//!   confidence, the note tracker's blobs with their weighted centres) plus Lyric's sibilant
//!   map (unvoiced, bright frames inside the voice).
//! - Per-note edits ([`EditNote`]): pitch shift, Drift (flattens the slow wander toward the
//!   centre), Wobble (scales the fast pitch modulation: 0 = none, 1 = as sung, 2 = twice),
//!   formant, level, Attack (how fast the pitch moves into the note), fades, Sibilant Balance
//!   (level of the unvoiced "s" spans inside the note against its vowel) and a time move.
//! - Macros on a selection: **Tidy** (centre and drift amounts, toward the key's notes),
//!   **Even Notes** (each note's level toward the selection's mean), **Snap to Grid** (note
//!   starts toward the grid), split and join.
//! - [`EditTake::render`]: the edited take (TD-PSOLA, as `tune_render`; formants stay unless
//!   moved; unvoiced sound passes untouched), deterministic.
//!
//! On the audio thread, [`EditPlay`] holds the latest render ([`EditRender`], swapped in through
//! `swap_data` at a gesture end; the old one goes back to be dropped off the thread) and plays it
//! in place of the track's audio where it covers the song position, with 5 ms crossfades at its
//! edges and on every swap. A/B plays the original. Bounded cost: one read per sample.
//!
//! Time edits here move notes (a cut and a crossfaded paste); stretching a note's length uses
//! the engine's warp and is plugging-in work, as are reading the track's clips and the
//! note-blob screen.

use crate::pitch::{analyze, midi_to_hz, snap, PitchAnalysis, Psola};
use crate::reference::{lerp_at, smooth};

/// Shortest note a split may leave (as the clip editor).
pub const MIN_NOTE: f64 = crate::tune_edit::MIN_NOTE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditNote {
    pub start: f64,
    pub end: f64,
    /// the note's centre as analysed (MIDI)
    pub center: f32,
    /// cents
    pub shift: f32,
    /// 0..1
    pub drift: f32,
    /// 0..2 (1 = as sung)
    pub wobble: f32,
    /// cents
    pub formant: f32,
    pub gain_db: f32,
    /// ms for the pitch to move into the note (0 = as sung)
    pub attack_ms: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    /// dB on the unvoiced spans inside the note
    pub sib_db: f32,
    /// seconds the note is moved by
    pub offset: f64,
}

impl EditNote {
    pub fn new(start: f64, end: f64, center: f32) -> Self {
        EditNote {
            start,
            end,
            center,
            shift: 0.0,
            drift: 0.0,
            wobble: 1.0,
            formant: 0.0,
            gain_db: 0.0,
            attack_ms: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            sib_db: 0.0,
            offset: 0.0,
        }
    }
    /// Whether the note changes the take at all.
    pub fn edited(&self) -> bool {
        *self != EditNote::new(self.start, self.end, self.center)
    }
}

pub struct EditTake {
    pub sr: f32,
    pub l: Vec<f32>,
    pub r: Vec<f32>,
    pub analysis: PitchAnalysis,
    pub notes: Vec<EditNote>,
    /// per analysis frame: unvoiced and bright (a sibilant)
    pub sibilant: Vec<bool>,
}

fn median(v: &mut [f32]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[v.len() / 2])
}

impl EditTake {
    /// Analyses a take (off the audio thread).
    pub fn analyze(l: &[f32], r: &[f32], sr: f32) -> Self {
        let mono: Vec<f32> = l.iter().zip(r).map(|(a, b)| (a + b) * 0.5).collect();
        let a = analyze(&mono, sr);
        let notes = a.notes.iter().map(|b| EditNote::new(b.start, b.end, b.pitch)).collect();
        // sibilants: unvoiced frames whose energy is mostly above 4 kHz
        let hop = (sr / a.rate) as usize;
        let mut hp = crate::dsp::Biquad::default();
        hp.set(crate::dsp::FilterType::Highpass, sr, 4000.0, 0.707, 0.0);
        let bright: Vec<f32> = mono.iter().map(|&x| hp.tick(x)).collect();
        let sibilant = (0..a.curve.len())
            .map(|f| {
                let (i0, i1) = (f * hop, ((f + 1) * hop).min(mono.len()));
                if i0 >= i1 || !a.curve[f].is_nan() {
                    return false;
                }
                let (mut e, mut h) = (0f32, 0f32);
                for i in i0..i1 {
                    e += mono[i] * mono[i];
                    h += bright[i] * bright[i];
                }
                e > 1e-7 * (i1 - i0) as f32 && h > 0.5 * e
            })
            .collect();
        EditTake { sr, l: l.to_vec(), r: r.to_vec(), analysis: a, notes, sibilant }
    }

    fn frames_of(&self, n: &EditNote) -> (usize, usize) {
        let rate = self.analysis.rate as f64;
        let len = self.analysis.curve.len();
        (((n.start * rate) as usize).min(len), ((n.end * rate) as usize).min(len))
    }

    fn center_of(&self, start: f64, end: f64) -> f32 {
        let rate = self.analysis.rate as f64;
        let len = self.analysis.curve.len();
        let (a, b) = (((start * rate) as usize).min(len), ((end * rate) as usize).min(len));
        let mut v: Vec<f32> = self.analysis.curve[a..b].iter().copied().filter(|x| !x.is_nan()).collect();
        median(&mut v).unwrap_or(0.0)
    }

    /// Tidy: each selected note's centre moves `centre` of the way to the nearest key note, and
    /// its drift is flattened by `drift` (Melodyne's Correct Pitch macro).
    pub fn tidy(&mut self, sel: &[usize], centre: f32, drift: f32, key: u32, mask: u16) {
        for &i in sel {
            let Some(n) = self.notes.get_mut(i) else { continue };
            if n.center <= 0.0 {
                continue;
            }
            let c = n.center + n.shift / 100.0;
            let t = snap(c, key, mask);
            n.shift += (t - c) * 100.0 * centre.clamp(0.0, 1.0);
            n.drift = n.drift.max(drift.clamp(0.0, 1.0));
        }
    }

    /// Even Notes: each selected note's level moves `amount` of the way to the selection's mean
    /// (in dB, from the analysed peak levels).
    pub fn even_notes(&mut self, sel: &[usize], amount: f32) {
        let lv: Vec<(usize, f32)> = sel
            .iter()
            .filter_map(|&i| {
                let n = self.notes.get(i)?;
                let (a, b) = self.frames_of(n);
                let pk = self.analysis.levels.get(a..b)?.iter().fold(0f32, |m, v| m.max(*v));
                (pk > 1e-6).then(|| (i, 20.0 * pk.log10() + n.gain_db))
            })
            .collect();
        if lv.is_empty() {
            return;
        }
        let mean = lv.iter().map(|x| x.1).sum::<f32>() / lv.len() as f32;
        for (i, db) in lv {
            self.notes[i].gain_db = (self.notes[i].gain_db + (mean - db) * amount.clamp(0.0, 1.0)).clamp(-24.0, 12.0);
        }
    }

    /// Snap to Grid: each selected note's start moves `amount` of the way to the nearest grid
    /// line (`grid_s` seconds apart, from 0).
    pub fn snap_to_grid(&mut self, sel: &[usize], grid_s: f64, amount: f32) {
        if grid_s <= 0.0 {
            return;
        }
        for &i in sel {
            let Some(n) = self.notes.get_mut(i) else { continue };
            let s = n.start + n.offset;
            let g = (s / grid_s).round() * grid_s;
            n.offset += (g - s) * amount.clamp(0.0, 1.0) as f64;
        }
    }

    pub fn set_sibilant_balance(&mut self, sel: &[usize], db: f32) {
        for &i in sel {
            if let Some(n) = self.notes.get_mut(i) {
                n.sib_db = db.clamp(-24.0, 12.0);
            }
        }
    }

    /// Splits note `i` at `at` seconds (both parts at least [`MIN_NOTE`]).
    pub fn split(&mut self, i: usize, at: f64) -> bool {
        let Some(&n) = self.notes.get(i) else { return false };
        if at - n.start < MIN_NOTE || n.end - at < MIN_NOTE {
            return false;
        }
        let mut a = n;
        let mut b = n;
        a.end = at;
        b.start = at;
        a.center = self.center_of(a.start, a.end);
        b.center = self.center_of(b.start, b.end);
        self.notes[i] = a;
        self.notes.insert(i + 1, b);
        true
    }

    /// Joins note `i` and the next one (the first's edits win).
    pub fn join(&mut self, i: usize) -> bool {
        if i + 1 >= self.notes.len() {
            return false;
        }
        let b = self.notes.remove(i + 1);
        let a = &mut self.notes[i];
        a.end = b.end;
        let (s, e) = (a.start, a.end);
        let c = self.center_of(s, e);
        self.notes[i].center = c;
        true
    }

    /// The pitch each analysis frame renders at (NaN = unvoiced, untouched).
    pub fn curve(&self) -> Vec<f32> {
        let a = &self.analysis;
        let rate = a.rate;
        let mut out = a.curve.clone();
        // slow part of the sung pitch (drift) vs the fast part (vibrato, wobble): a ~150 ms mean
        let slow = smooth(&a.curve, (0.075 * rate) as usize);
        for n in &self.notes {
            let (f0, f1) = self.frames_of(n);
            let c = n.center;
            if c <= 0.0 {
                continue;
            }
            let att_frames = (n.attack_ms * 0.001 * rate).max(0.0);
            for f in f0..f1 {
                let x = a.curve[f];
                if x.is_nan() {
                    continue;
                }
                let s = if slow[f].is_nan() { x } else { slow[f] };
                let fast = x - s;
                let drift = s - c;
                let mut y = c + drift * (1.0 - n.drift.clamp(0.0, 1.0)) + fast * n.wobble.clamp(0.0, 2.0) + n.shift / 100.0;
                if att_frames > 0.0 {
                    // the note's own target reached over Attack from where the voice came in
                    let t = ((f - f0) as f32 / att_frames).min(1.0);
                    let start = a.curve[f0..f1].iter().copied().find(|v| !v.is_nan()).unwrap_or(x);
                    let tgt = c + n.shift / 100.0;
                    let k = 1.0 - (1.0 - t) * (1.0 - t);
                    y = start + (tgt - start) * k + (y - tgt) * t;
                }
                out[f] = y;
            }
        }
        out
    }

    /// Renders the edited take (left, right). Deterministic; same length as the take.
    pub fn render(&self) -> (Vec<f32>, Vec<f32>) {
        let a = &self.analysis;
        let sr = self.sr;
        let n = self.l.len();
        let want = self.curve();
        let delta: Vec<f32> = want.iter().zip(&a.curve).map(|(w, o)| w - o).collect();
        let delta = smooth(&delta, (0.0175 * a.rate) as usize);
        // time moves: a source map (output sample → source sample), cut and crossfaded paste
        let (mut sl, mut sr_) = (self.l.clone(), self.r.clone());
        let xf = (0.005 * sr) as usize;
        for note in self.notes.iter().filter(|n| n.offset != 0.0) {
            let (s0, s1) = ((note.start * sr as f64) as usize, ((note.end * sr as f64) as usize).min(n));
            let d = (note.offset * sr as f64).round() as i64;
            for i in s0..s1 {
                let j = i as i64 + d;
                if j < 0 || j as usize >= n {
                    continue;
                }
                let j = j as usize;
                let edge = ((i - s0).min(s1 - 1 - i) as f32 / xf.max(1) as f32).min(1.0);
                sl[j] = sl[j] * (1.0 - edge) + self.l[i] * edge;
                sr_[j] = sr_[j] * (1.0 - edge) + self.r[i] * edge;
            }
        }
        let mut ps = [Psola::new(sr), Psola::new(sr)];
        let lat = ps[0].latency();
        let (mut ol, mut or) = (vec![0f32; n], vec![0f32; n]);
        let mut ni = 0usize;
        for i in 0..n + lat {
            let t = i as f64 / sr as f64;
            let (x0, x1) = if i < n { (sl[i], sr_[i]) } else { (0.0, 0.0) };
            let fi = (t * a.rate as f64) as f32;
            let orig = lerp_at(&a.curve, fi);
            while ni < self.notes.len() && self.notes[ni].end + self.notes[ni].offset.max(0.0) <= t {
                ni += 1;
            }
            let note = self.notes.get(ni).filter(|nt| nt.start <= t && t < nt.end);
            let (mut period, mut ratio, mut formant, mut gain) = (0f32, 1f32, 1f32, 1f32);
            if !orig.is_nan() {
                period = sr / midi_to_hz(orig);
                let d = lerp_at(&delta, fi);
                if !d.is_nan() {
                    ratio = (d / 12.0).exp2();
                }
            }
            if let Some(nt) = note {
                formant = (nt.formant / 1200.0).exp2();
                let edge = ((t - nt.start).min(nt.end - t) / 0.01).clamp(0.0, 1.0) as f32;
                let mut g = 1.0 + (10f32.powf(nt.gain_db / 20.0) - 1.0) * edge;
                if nt.fade_in > 0.0 {
                    g *= ((t - nt.start) / nt.fade_in as f64).clamp(0.0, 1.0) as f32;
                }
                if nt.fade_out > 0.0 {
                    g *= ((nt.end - t) / nt.fade_out as f64).clamp(0.0, 1.0) as f32;
                }
                let f = fi as usize;
                if nt.sib_db != 0.0 && self.sibilant.get(f).copied().unwrap_or(false) {
                    g *= 10f32.powf(nt.sib_db / 20.0);
                }
                gain = g;
            }
            let y0 = ps[0].process(x0 * gain, period, ratio, formant);
            let y1 = ps[1].process(x1 * gain, period, ratio, formant);
            if i >= lat {
                ol[i - lat] = y0;
                or[i - lat] = y1;
            }
        }
        (ol, or)
    }

    /// The render, placed at `start_beat` of a song at `bpm`, ready for the audio thread.
    pub fn to_render(&self, start_beat: f64, bpm: f64) -> EditRender {
        let (l, r) = self.render();
        EditRender { start_beat, bpm, sr: self.sr, l, r }
    }
}

/// A rendered edit for playback: where it sits in the song and its audio.
#[derive(Clone, Debug)]
pub struct EditRender {
    pub start_beat: f64,
    pub bpm: f64,
    pub sr: f32,
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

/// Audio-thread playback of the latest render.
#[derive(Default)]
pub struct EditPlay {
    pub render: Option<Box<EditRender>>,
    /// crossfade position toward the render (0 = input, 1 = render)
    g: f32,
    step: f32,
    sr: f32,
}

impl EditPlay {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.step = 1.0 / (0.005 * sr).max(1.0);
        self.g = 0.0;
    }

    pub fn reset(&mut self) {
        self.g = 0.0;
    }

    /// Takes a new render; returns the old one (to be dropped off the audio thread). The
    /// crossfade starts again so the swap never clicks.
    pub fn swap(&mut self, r: Box<EditRender>) -> Option<Box<EditRender>> {
        let old = self.render.replace(r);
        self.g = self.g.min(0.0);
        old
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], beat: f64, bpm: f64, playing: bool, original: bool) {
        let Some(rd) = self.render.as_ref() else {
            self.g = 0.0;
            return;
        };
        let bpm = if rd.bpm > 0.0 { rd.bpm } else { bpm.max(1.0) };
        let pos = (beat - rd.start_beat) * 60.0 / bpm * rd.sr as f64;
        let len = rd.l.len().min(rd.r.len()) as f64;
        if len < 1.0 {
            self.g = 0.0;
            return;
        }
        for i in 0..l.len() {
            let p = pos + i as f64 * (rd.sr / self.sr.max(1.0)) as f64;
            let inside = playing && !original && p >= 0.0 && p < len;
            let tgt = if inside { 1.0 } else { 0.0 };
            if self.g < tgt {
                self.g = (self.g + self.step).min(1.0);
            } else if self.g > tgt {
                self.g = (self.g - self.step).max(0.0);
            }
            if self.g > 0.0 {
                let k = (p.max(0.0) as usize).min(len as usize - 1);
                l[i] += (rd.l[k] - l[i]) * self.g;
                r[i] += (rd.r[k] - r[i]) * self.g;
            }
        }
    }
}
