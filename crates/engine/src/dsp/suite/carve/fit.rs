//! Match, Sketch and the resonance finder: curves turned into real bands. All of it runs off
//! the audio thread (it allocates and iterates); the audio thread only *learns* spectra for
//! Match (see [`super::Carve::learned`]).
//!
//! Curves live on a fixed log grid ([`GRID`] points, 1/24 octave from 20 Hz). The fitter
//! takes a target curve in dB and returns up to 12 bands whose summed analog response follows
//! it: first a flat tilt by least squares (a broad slope is one band, not six), then greedy
//! bells and shelves at the largest remaining error (width read from where the error halves),
//! then a joint coordinate-descent refinement of every band's frequency, gain and width.
//!
//! - **Match**: long-term spectra of this insert (source) and the reference (the key, or a
//!   saved curve), each smoothed to 1/3–1/12 octave; the difference, scaled by Amount and with
//!   its mean over 100 Hz–10 kHz removed (Match changes tone, not level), is the target.
//! - **Sketch**: a stroke of (Hz, dB) points, interpolated in log frequency, is the target;
//!   "Draw over" adds the stroke to the current curve's own bands instead of replacing them.
//! - **Resonance finder**: the spectrum minus its one-octave average; the ringiest point
//!   between 80 Hz and 12 kHz becomes a narrow cut.

use crate::dsp::shared::eqband::{BandSpec, Design, Shape};

use super::params::*;

pub const GRID: usize = 240;

pub fn grid_hz(i: usize) -> f32 {
    20.0 * 2f32.powf(i as f32 / 24.0)
}

/// A fitted band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitBand {
    pub shape: Shape,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
}

impl FitBand {
    fn spec(&self) -> BandSpec {
        BandSpec::new(self.shape, self.freq, self.gain, self.q, 12.0)
    }
    fn response(&self, out: &mut [f32]) {
        let d = Design::new(&self.spec(), 96_000.0);
        for (i, o) in out.iter_mut().enumerate() {
            *o = d.analog_db(grid_hz(i));
        }
    }
}

/// A power spectrum (`bin_hz` apart) as dB on the grid, smoothed over `oct` octaves.
pub fn to_grid(power: &[f64], bin_hz: f64, oct: f32) -> [f32; GRID] {
    let mut out = [0.0f32; GRID];
    if power.len() < 2 || !(bin_hz > 0.0) {
        return out;
    }
    let mut prefix = vec![0.0f64; power.len() + 1];
    for (i, p) in power.iter().enumerate() {
        prefix[i + 1] = prefix[i] + if p.is_finite() { p.max(0.0) } else { 0.0 };
    }
    let half = 2f64.powf(oct as f64 / 2.0);
    for (i, o) in out.iter_mut().enumerate() {
        let f = grid_hz(i) as f64;
        let lo = (f / half / bin_hz).floor().max(1.0) as usize;
        let hi = ((f * half / bin_hz).ceil() as usize).clamp(lo, power.len() - 1);
        let mean = (prefix[hi + 1] - prefix[lo]) / (hi + 1 - lo) as f64;
        *o = (10.0 * mean.max(1e-30).log10()) as f32;
    }
    out
}

/// Match's target: `amount` (0..1) of reference minus source, mean over 100 Hz–10 kHz removed.
pub fn match_target(src: &[f32; GRID], reference: &[f32; GRID], amount: f32) -> [f32; GRID] {
    let mut d = [0.0f32; GRID];
    for i in 0..GRID {
        d[i] = reference[i] - src[i];
    }
    let (mut s, mut n) = (0.0f32, 0);
    for (i, v) in d.iter().enumerate() {
        let f = grid_hz(i);
        if (100.0..=10_000.0).contains(&f) {
            s += v;
            n += 1;
        }
    }
    let mean = if n > 0 { s / n as f32 } else { 0.0 };
    for v in d.iter_mut() {
        *v = (*v - mean) * amount.clamp(0.0, 1.0);
    }
    d
}

/// Sketch's target from a stroke of (Hz, dB) points (any order); 0 outside the stroke.
/// Returns the curve and the stroke's grid range.
pub fn sketch_target(points: &[(f32, f32)]) -> ([f32; GRID], usize, usize) {
    let mut pts: Vec<(f32, f32)> = points.iter().copied().filter(|p| p.0.is_finite() && p.1.is_finite() && p.0 > 0.0).collect();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = [0.0f32; GRID];
    if pts.is_empty() {
        return (out, 0, 0);
    }
    let (mut lo, mut hi) = (GRID, 0);
    for (i, o) in out.iter_mut().enumerate() {
        let f = grid_hz(i);
        if f < pts[0].0 || f > pts[pts.len() - 1].0 {
            continue;
        }
        lo = lo.min(i);
        hi = hi.max(i);
        let j = pts.iter().position(|p| p.0 >= f).unwrap_or(pts.len() - 1);
        *o = if j == 0 {
            pts[0].1
        } else {
            let (a, b) = (pts[j - 1], pts[j]);
            let t = ((f / a.0).ln() / (b.0 / a.0).ln().max(1e-9)).clamp(0.0, 1.0);
            a.1 + (b.1 - a.1) * t
        };
    }
    if lo > hi {
        return (out, 0, 0);
    }
    (out, lo, hi)
}

fn err(target: &[f32; GRID], model: &[f32], lo: usize, hi: usize) -> f32 {
    (lo..=hi).map(|i| (target[i] - model[i]).powi(2)).sum()
}

/// Fits up to `max_bands` (≤ 12) bands to `target` between grid points `lo..=hi`.
pub fn fit(target: &[f32; GRID], max_bands: usize, lo: usize, hi: usize) -> Vec<FitBand> {
    let max_bands = max_bands.clamp(1, 12);
    let hi = hi.min(GRID - 1);
    if lo >= hi {
        return Vec::new();
    }
    let mut bands: Vec<FitBand> = Vec::new();
    let mut resp: Vec<[f32; GRID]> = Vec::new();
    let mut model = [0.0f32; GRID];
    // 1. a flat tilt for the broad slope
    {
        let n = (hi - lo + 1) as f32;
        let xs: Vec<f32> = (lo..=hi).map(|i| i as f32 / 24.0).collect();
        let mx = xs.iter().sum::<f32>() / n;
        let my = (lo..=hi).map(|i| target[i]).sum::<f32>() / n;
        let (mut sxy, mut sxx) = (0.0, 0.0);
        for (k, i) in (lo..=hi).enumerate() {
            sxy += (xs[k] - mx) * (target[i] - my);
            sxx += (xs[k] - mx).powi(2);
        }
        let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        if (slope * 10.0).abs() > 0.5 {
            let b = FitBand { shape: Shape::FlatTilt, freq: 1000.0, gain: (slope * 10.0).clamp(-30.0, 30.0), q: 0.707 };
            let mut r = [0.0; GRID];
            b.response(&mut r);
            let mut trial = model;
            for i in 0..GRID {
                trial[i] += r[i];
            }
            if err(target, &trial, lo, hi) < err(target, &model, lo, hi) {
                model = trial;
                bands.push(b);
                resp.push(r);
            }
        }
    }
    // 2. greedy bells / shelves, 3. joint refinement after each
    while bands.len() < max_bands {
        let mut best = lo;
        for i in lo..=hi {
            if (target[i] - model[i]).abs() > (target[best] - model[best]).abs() {
                best = i;
            }
        }
        let peak = target[best] - model[best];
        if peak.abs() < 0.15 {
            break;
        }
        let half = peak.abs() / 2.0;
        let mut l = best;
        while l > lo && (target[l] - model[l]) * peak.signum() > half {
            l -= 1;
        }
        let mut r = best;
        while r < hi && (target[r] - model[r]) * peak.signum() > half {
            r += 1;
        }
        let shape = if l == lo && best - lo < 12 {
            Shape::LowShelf
        } else if r == hi && hi - best < 12 {
            Shape::HighShelf
        } else {
            Shape::Bell
        };
        let bw = ((r - l).max(2) as f32 / 24.0).max(0.1);
        let q = match shape {
            Shape::Bell => (2f32.powf(bw).sqrt() / (2f32.powf(bw) - 1.0)).clamp(0.3, 12.0),
            _ => 0.707,
        };
        let freq = match shape {
            Shape::LowShelf => grid_hz(r),
            Shape::HighShelf => grid_hz(l),
            _ => grid_hz(best),
        };
        let b = FitBand { shape, freq, gain: peak.clamp(-30.0, 30.0), q };
        let mut rr = [0.0; GRID];
        b.response(&mut rr);
        for i in 0..GRID {
            model[i] += rr[i];
        }
        bands.push(b);
        resp.push(rr);
        refine(target, &mut bands, &mut resp, &mut model, lo, hi, 6);
    }
    refine(target, &mut bands, &mut resp, &mut model, lo, hi, 20);
    bands
}

fn refine(
    target: &[f32; GRID],
    bands: &mut [FitBand],
    resp: &mut [[f32; GRID]],
    model: &mut [f32; GRID],
    lo: usize,
    hi: usize,
    sweeps: usize,
) {
    let mut steps: Vec<[f32; 3]> = vec![[0.25, 1.0, 0.3]; bands.len()];
    let mut cur = err(target, model, lo, hi);
    let mut trial_r = [0.0f32; GRID];
    let mut trial_m = [0.0f32; GRID];
    for _ in 0..sweeps {
        for j in 0..bands.len() {
            for p in 0..3 {
                if bands[j].shape == Shape::FlatTilt && p != 1 {
                    continue;
                }
                let mut improved = false;
                for dir in [1.0f32, -1.0] {
                    let mut b = bands[j];
                    let st = steps[j][p] * dir;
                    match p {
                        0 => b.freq = (b.freq * 2f32.powf(st)).clamp(20.0, 20_000.0),
                        1 => b.gain = (b.gain + st).clamp(-30.0, 30.0),
                        _ => b.q = (b.q * 2f32.powf(st)).clamp(0.3, 12.0),
                    }
                    b.response(&mut trial_r);
                    for i in 0..GRID {
                        trial_m[i] = model[i] - resp[j][i] + trial_r[i];
                    }
                    let e = err(target, &trial_m, lo, hi);
                    if e < cur {
                        cur = e;
                        bands[j] = b;
                        resp[j] = trial_r;
                        *model = trial_m;
                        improved = true;
                        break;
                    }
                }
                if !improved {
                    steps[j][p] *= 0.5;
                }
            }
        }
    }
}

/// The summed analog response of `bands` on the grid.
pub fn curve_of(bands: &[FitBand]) -> [f32; GRID] {
    let mut m = [0.0f32; GRID];
    let mut r = [0.0f32; GRID];
    for b in bands {
        b.response(&mut r);
        for i in 0..GRID {
            m[i] += r[i];
        }
    }
    m
}

/// Writes `bands` into the first free (off) band slots of `values`, static, on. Returns how
/// many it placed (it stops when the 24 bands are full).
pub fn write_bands(values: &mut [f32], bands: &[FitBand]) -> usize {
    let mut placed = 0;
    let mut b = 0;
    for fb in bands {
        while b < BANDS && values[row(b, F_ON)] >= 0.5 {
            b += 1;
        }
        if b >= BANDS {
            break;
        }
        values[row(b, F_ON)] = 1.0;
        values[row(b, F_SHAPE)] = fb.shape.index() as f32;
        values[row(b, F_FREQ)] = fb.freq.clamp(10.0, 22_000.0);
        values[row(b, F_GAIN)] = fb.gain.clamp(-30.0, 30.0);
        values[row(b, F_Q)] = fb.q.clamp(0.025, 40.0);
        values[row(b, F_SLOPE)] = 12.0;
        values[row(b, F_MOVE)] = MOVE_STATIC as f32;
        values[row(b, F_PLACE)] = 0.0;
        values[row(b, F_CLASSIC)] = 0.0;
        placed += 1;
        b += 1;
    }
    placed
}

/// The ringiest frequency of a power spectrum (80 Hz–12 kHz) as a suggested narrow cut.
pub fn find_resonance(power: &[f64], bin_hz: f64) -> Option<FitBand> {
    let fine = to_grid(power, bin_hz, 1.0 / 24.0);
    let coarse = to_grid(power, bin_hz, 1.0);
    let mut best: Option<(usize, f32)> = None;
    for i in 0..GRID {
        let f = grid_hz(i);
        if !(80.0..=12_000.0).contains(&f) {
            continue;
        }
        let ex = fine[i] - coarse[i];
        if best.map(|b| ex > b.1).unwrap_or(true) {
            best = Some((i, ex));
        }
    }
    let (i, ex) = best?;
    if ex < 3.0 {
        return None;
    }
    let half = ex / 2.0;
    let mut l = i;
    while l > 0 && fine[l] - coarse[l] > half {
        l -= 1;
    }
    let mut r = i;
    while r + 1 < GRID && fine[r] - coarse[r] > half {
        r += 1;
    }
    let bw = ((r - l).max(1) as f32 / 24.0).max(1.0 / 24.0);
    let q = (2f32.powf(bw).sqrt() / (2f32.powf(bw) - 1.0)).clamp(2.0, 16.0);
    Some(FitBand { shape: Shape::Bell, freq: grid_hz(i), gain: (-ex * 0.7).max(-18.0), q })
}
