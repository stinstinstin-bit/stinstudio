//! The strip every mode shares: input cuts and drive, the wet-out chain (cuts, 6-band M/S EQ,
//! Thickness, width with phase-true bass mono), the ducker (dry, key or a synced curve; full band
//! or lows only) and the tail gate. All allocation-free; coefficients are refreshed at control
//! rate from smoothed values, gains glide per sample.

use std::f32::consts::PI;

use super::super::super::xover::{Ap2, Lr4};
use super::super::super::{flush, Biquad, FilterType};
use super::super::kit::choice;
use super::params::{idx, PUMP_RATE_BEATS};

/// Butterworth section Qs for 2nd, 4th and 8th order.
const Q2: [f32; 1] = [std::f32::consts::FRAC_1_SQRT_2];
const Q4: [f32; 2] = [0.541_196_1, 1.306_563];
const Q8: [f32; 4] = [0.509_795_6, 0.601_344_9, 0.899_976_2, 2.562_915_4];

/// A low or high cut of 6, 12, 24 or 48 dB/oct on one channel; off at the range's end.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cut {
    bq: [Biquad; 4],
    /// one-pole (6 dB/oct)
    a: f32,
    z: f32,
    slope: usize,
    on: bool,
    high: bool,
}

impl Cut {
    /// `high`: a high cut (low-pass), else a low cut. `slope` 0..3 = 6/12/24/48 dB/oct.
    pub fn set(&mut self, high: bool, f: f32, slope: usize, sr: f32) {
        let on = if high { f < 19_900.0 && f < sr * 0.45 } else { f > 20.5 };
        if slope != self.slope || high != self.high || on != self.on {
            self.reset();
        }
        self.high = high;
        self.slope = slope.min(3);
        self.on = on;
        if !on {
            return;
        }
        let f = f.clamp(10.0, sr * 0.45);
        let t = if high { FilterType::Lowpass } else { FilterType::Highpass };
        match self.slope {
            0 => self.a = (-2.0 * PI * f / sr).exp(),
            1 => self.bq[0].set(t, sr, f, Q2[0], 0.0),
            2 => {
                for (b, q) in self.bq.iter_mut().zip(Q4) {
                    b.set(t, sr, f, q, 0.0);
                }
            }
            _ => {
                for (b, q) in self.bq.iter_mut().zip(Q8) {
                    b.set(t, sr, f, q, 0.0);
                }
            }
        }
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        if !self.on {
            return x;
        }
        match self.slope {
            0 => {
                self.z = flush(x + (self.z - x) * self.a);
                if self.high {
                    self.z
                } else {
                    x - self.z
                }
            }
            1 => self.bq[0].tick(x),
            2 => {
                let y = self.bq[0].tick(x);
                self.bq[1].tick(y)
            }
            _ => {
                let mut y = x;
                for b in self.bq.iter_mut() {
                    y = b.tick(y);
                }
                y
            }
        }
    }

    pub fn reset(&mut self) {
        for b in self.bq.iter_mut() {
            b.reset();
        }
        self.z = 0.0;
    }
}

/// Input stage: low and high cut and drive, per channel.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    lo: [Cut; 2],
    hi: [Cut; 2],
    drive: f32,
}

impl Input {
    pub fn control(&mut self, v: &[f32], sr: f32) {
        let ls = choice(v[idx::IN_LO_SLOPE], 4);
        let hs = choice(v[idx::IN_HI_SLOPE], 4);
        for c in 0..2 {
            self.lo[c].set(false, v[idx::IN_LO], ls, sr);
            self.hi[c].set(true, v[idx::IN_HI], hs, sr);
        }
        self.drive = (v[idx::DRIVE] / 100.0).clamp(0.0, 1.0);
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        let mut y = [xl, xr];
        for (c, s) in y.iter_mut().enumerate() {
            *s = self.hi[c].tick(self.lo[c].tick(*s));
            if self.drive > 0.0 {
                let k = 1.0 + 6.0 * self.drive;
                // unity small-signal gain; loud parts flatten into grit
                *s = *s * (1.0 - self.drive) + self.drive * (k * *s).tanh() / k * (1.0 + self.drive);
            }
        }
        (y[0], y[1])
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.lo[c].reset();
            self.hi[c].reset();
        }
    }
}

/// One EQ band's channel target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Target {
    #[default]
    Stereo,
    Mid,
    Side,
}

/// The wet-out chain: cuts, 6-band EQ, Thickness, width and bass mono.
#[derive(Clone, Copy, Debug, Default)]
pub struct WetOut {
    lo: [Cut; 2],
    hi: [Cut; 2],
    eq: [[Biquad; 2]; 6],
    eq_on: [bool; 6],
    eq_to: [Target; 6],
    thick: f32,
    thick_f: [Biquad; 2],
    width: f32,
    mono_split: Lr4,
    mono_ap: Ap2,
    mono_f: f32,
    mono_tgt: f32,
    mono_b: f32,
    k_mono: f32,
}

impl WetOut {
    pub fn prepare(&mut self, sr: f32) {
        self.k_mono = 1.0 - (-1.0 / (0.02 * sr)).exp();
        self.thick_f = [Biquad::default(); 2];
        for b in self.thick_f.iter_mut() {
            b.set(FilterType::Lowpass, sr, 900.0, 0.7, 0.0);
        }
    }

    pub fn control(&mut self, v: &[f32], sr: f32) {
        let s = choice(v[idx::WET_SLOPE], 4);
        for c in 0..2 {
            self.lo[c].set(false, v[idx::WET_LO], s, sr);
            self.hi[c].set(true, v[idx::WET_HI], s, sr);
        }
        let bands = [
            (idx::WEQ1_FREQ, idx::WEQ1_GAIN, None, idx::WEQ1_CH),
            (idx::WEQ2_FREQ, idx::WEQ2_GAIN, Some(idx::WEQ2_Q), idx::WEQ2_CH),
            (idx::WEQ3_FREQ, idx::WEQ3_GAIN, Some(idx::WEQ3_Q), idx::WEQ3_CH),
            (idx::WEQ4_FREQ, idx::WEQ4_GAIN, Some(idx::WEQ4_Q), idx::WEQ4_CH),
            (idx::WEQ5_FREQ, idx::WEQ5_GAIN, Some(idx::WEQ5_Q), idx::WEQ5_CH),
            (idx::WEQ6_FREQ, idx::WEQ6_GAIN, None, idx::WEQ6_CH),
        ];
        for (b, &(fi, gi, qi, ci)) in bands.iter().enumerate() {
            let g = v[gi];
            let to = match choice(v[ci], 3) {
                0 => Target::Stereo,
                1 => Target::Mid,
                _ => Target::Side,
            };
            let on = g.abs() > 0.01;
            if !on || to != self.eq_to[b] {
                for f in self.eq[b].iter_mut() {
                    f.reset();
                }
            }
            self.eq_on[b] = on;
            self.eq_to[b] = to;
            if on {
                let t = match b {
                    0 => FilterType::LowShelf,
                    5 => FilterType::HighShelf,
                    _ => FilterType::Peak,
                };
                let q = qi.map_or(0.707, |q| v[q]);
                for f in self.eq[b].iter_mut() {
                    f.set(t, sr, v[fi], q, g);
                }
            }
        }
        self.thick = (v[idx::THICK] / 100.0).clamp(0.0, 1.0);
        self.width = (v[idx::WIDTH] / 100.0).clamp(-1.0, 2.0);
        let mf = v[idx::MONO_HZ].clamp(20.0, 1000.0);
        if (mf - self.mono_f).abs() > 0.01 {
            self.mono_f = mf;
            self.mono_split.set(mf as f64, sr as f64);
            self.mono_ap.set(mf as f64, sr as f64);
        }
        self.mono_tgt = if choice(v[idx::MONO], 2) == 1 { 1.0 } else { 0.0 };
    }

    /// Wet width as set (for the width smoother outside).
    pub fn width(&self) -> f32 {
        self.width
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32, width: f32) -> (f32, f32) {
        let mut l = self.hi[0].tick(self.lo[0].tick(l));
        let mut r = self.hi[1].tick(self.lo[1].tick(r));
        for b in 0..6 {
            if !self.eq_on[b] {
                continue;
            }
            match self.eq_to[b] {
                Target::Stereo => {
                    l = self.eq[b][0].tick(l);
                    r = self.eq[b][1].tick(r);
                }
                Target::Mid => {
                    let (m, s) = ((l + r) * 0.5, (l - r) * 0.5);
                    let m = self.eq[b][0].tick(m);
                    l = m + s;
                    r = m - s;
                }
                Target::Side => {
                    let (m, s) = ((l + r) * 0.5, (l - r) * 0.5);
                    let s = self.eq[b][0].tick(s);
                    l = m + s;
                    r = m - s;
                }
            }
        }
        if self.thick > 0.0 {
            let t = self.thick;
            let lm = [self.thick_f[0].tick(l), self.thick_f[1].tick(r)];
            l += t * 0.6 * (2.0 * lm[0]).tanh() + t * 0.15 * (1.5 * l).tanh();
            r += t * 0.6 * (2.0 * lm[1]).tanh() + t * 0.15 * (1.5 * r).tanh();
        }
        let m = (l + r) * 0.5;
        let s = (l - r) * 0.5;
        self.mono_b += (self.mono_tgt - self.mono_b) * self.k_mono;
        if self.mono_b < 1e-5 && self.mono_tgt == 0.0 {
            self.mono_b = 0.0;
        }
        let (m, s) = if self.mono_b > 0.0 {
            // phase-true: the mid runs through the same all-pass the side's split sums to
            let ma = self.mono_ap.run(m as f64) as f32;
            let (_, sh) = self.mono_split.split(s as f64);
            let b = self.mono_b;
            (m + (ma - m) * b, s + (sh as f32 - s) * b)
        } else {
            (m, s)
        };
        let s = s * width;
        (m + s, m - s)
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.lo[c].reset();
            self.hi[c].reset();
            self.thick_f[c].reset();
        }
        for b in self.eq.iter_mut().flatten() {
            b.reset();
        }
        self.mono_split.clear();
        self.mono_ap.clear();
        self.mono_b = self.mono_tgt;
    }
}

/// A synced duck curve: how far down (0..1 of the depth) at `phase` 0..1 of the cycle.
#[inline]
pub fn pump_curve(curve: usize, phase: f32) -> f32 {
    let p = phase.clamp(0.0, 1.0);
    match curve {
        // Smooth: a cosine release over 70 % of the cycle
        0 => {
            let u = (p / 0.7).min(1.0);
            let c = (0.5 * PI * u).cos();
            c * c
        }
        // Hard: flat down for a quarter, then a fast release
        1 => {
            if p < 0.25 {
                1.0
            } else {
                (1.0 - (p - 0.25) / 0.15).max(0.0)
            }
        }
        // Long: releases across the whole cycle
        2 => (1.0 - p).powf(1.5),
        // Short: a quick dip
        _ => (-p * 14.0).exp() * (1.0 - p),
    }
}

/// The ducker on the wet: dry or key follower, or a synced curve; full band or lows only.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ducker {
    depth_db: f32,
    src: usize,
    curve: usize,
    rate_beats: f64,
    env: f32,
    k_att: f32,
    k_rel: f32,
    gain: f32,
    target: f32,
    k_glide_down: f32,
    k_glide_up: f32,
    lows: bool,
    split: [Lr4; 2],
    xover: f32,
    sr: f32,
}

impl Ducker {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.gain = 1.0;
        self.target = 1.0;
        self.k_glide_down = 1.0 - (-1.0 / (0.004 * sr)).exp();
        self.k_glide_up = 1.0 - (-1.0 / (0.03 * sr)).exp();
    }

    pub fn control(&mut self, v: &[f32], sr: f32) {
        self.depth_db = v[idx::DUCK].clamp(0.0, 40.0);
        self.src = choice(v[idx::DUCK_SRC], 3);
        self.curve = choice(v[idx::DUCK_CURVE], 4);
        self.rate_beats = PUMP_RATE_BEATS[choice(v[idx::DUCK_RATE], 4)];
        self.k_att = 1.0 - (-1.0 / (v[idx::DUCK_ATT].max(0.1) * 0.001 * sr)).exp();
        self.k_rel = 1.0 - (-1.0 / (v[idx::DUCK_REL].max(1.0) * 0.001 * sr)).exp();
        let lows = choice(v[idx::DUCK_BAND], 2) == 1;
        let x = v[idx::DUCK_XOVER].clamp(20.0, 2000.0);
        if lows != self.lows || (x - self.xover).abs() > 0.01 {
            self.xover = x;
            for s in self.split.iter_mut() {
                if lows != self.lows {
                    s.clear();
                }
                s.set(x as f64, sr as f64);
            }
        }
        self.lows = lows;
    }

    /// Ducking source this sample: the dry input's and the key's peak; `beat` for the curve.
    /// Returns the wet gain.
    #[inline]
    pub fn gain(&mut self, dry_pk: f32, key_pk: f32, beat: f64, recompute: bool) -> f32 {
        if self.depth_db <= 0.0 {
            self.target = 1.0;
        } else if self.src == 2 {
            let ph = (beat / self.rate_beats).rem_euclid(1.0) as f32;
            self.target = 10f32.powf(-self.depth_db * pump_curve(self.curve, ph) / 20.0);
        } else {
            let pk = if self.src == 1 { key_pk } else { dry_pk };
            let k = if pk > self.env { self.k_att } else { self.k_rel };
            self.env = flush(self.env + (pk - self.env) * k);
            if recompute {
                let lvl = 20.0 * (self.env + 1e-9).log10();
                let amt = ((lvl + 45.0) / 30.0).clamp(0.0, 1.0);
                self.target = 10f32.powf(-self.depth_db * amt / 20.0);
            }
        }
        let k = if self.target < self.gain { self.k_glide_down } else { self.k_glide_up };
        self.gain += (self.target - self.gain) * k;
        if (self.gain - self.target).abs() < 1e-7 {
            self.gain = self.target;
        }
        self.gain
    }

    /// Applies gain `g` to the wet (all of it, or only below the crossover).
    #[inline]
    pub fn apply(&mut self, l: f32, r: f32, g: f32) -> (f32, f32) {
        if !self.lows {
            return (l * g, r * g);
        }
        let (ll, lh) = self.split[0].split(l as f64);
        let (rl, rh) = self.split[1].split(r as f64);
        ((ll as f32) * g + lh as f32, (rl as f32) * g + rh as f32)
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.gain = 1.0;
        self.target = 1.0;
        for s in self.split.iter_mut() {
            s.clear();
        }
    }
}

/// The tail gate (Pro-R 2's auto gate): the wet stays open while the dry plays and for Hold
/// after it, then closes over Release.
#[derive(Clone, Copy, Debug, Default)]
pub struct TailGate {
    on: bool,
    thr: f32,
    hold: u32,
    left: u32,
    env: f32,
    k_env: f32,
    gain: f32,
    k_open: f32,
    k_close: f32,
}

impl TailGate {
    pub fn prepare(&mut self, sr: f32) {
        self.gain = 1.0;
        self.k_env = 1.0 - (-1.0 / (0.05 * sr)).exp();
        self.k_open = 1.0 - (-1.0 / (0.001 * sr)).exp();
    }

    pub fn control(&mut self, v: &[f32], sr: f32) {
        self.on = choice(v[idx::GATE], 2) == 1;
        self.thr = 10f32.powf(v[idx::GATE_THR] / 20.0);
        self.hold = (v[idx::GATE_HOLD].max(0.0) * 0.001 * sr) as u32;
        self.k_close = 1.0 - (-1.0 / (v[idx::GATE_REL].max(1.0) * 0.001 * sr)).exp();
    }

    #[inline]
    pub fn gain(&mut self, dry_pk: f32) -> f32 {
        if !self.on {
            self.gain += (1.0 - self.gain) * self.k_open;
            return self.gain;
        }
        self.env = if dry_pk > self.env { dry_pk } else { flush(self.env + (dry_pk - self.env) * self.k_env) };
        if self.env > self.thr {
            self.left = self.hold;
            self.gain += (1.0 - self.gain) * self.k_open;
        } else if self.left > 0 {
            self.left -= 1;
            self.gain += (1.0 - self.gain) * self.k_open;
        } else {
            self.gain = flush(self.gain * (1.0 - self.k_close));
        }
        self.gain
    }

    /// Whether the gate holds the wet shut now.
    pub fn closed(&self) -> bool {
        self.on && self.left == 0 && self.gain < 1e-4
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.left = 0;
        self.gain = if self.on { 0.0 } else { 1.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_have_their_slopes() {
        let sr = 48_000.0;
        for (s, want) in [(0usize, 6.0f32), (1, 12.0), (2, 24.0), (3, 48.0)] {
            let mut c = Cut::default();
            c.set(false, 1000.0, s, sr);
            // level of a 125 Hz sine (3 octaves below) after settling
            let mut pk = 0.0f32;
            for i in 0..48_000 {
                let y = c.tick((2.0 * PI * 125.0 * i as f32 / sr).sin());
                if i > 24_000 {
                    pk = pk.max(y.abs());
                }
            }
            let db = 20.0 * pk.log10();
            // 48 dB/oct meets f32's floor before its −144 dB
            let ok = if want >= 48.0 { db < -80.0 } else { (db + 3.0 * want).abs() < 4.0 };
            assert!(ok, "slope {s}: {db} dB");
        }
    }

    #[test]
    fn pump_curves_start_down_and_release() {
        for c in 0..4 {
            assert!(pump_curve(c, 0.0) > 0.9);
            assert!(pump_curve(c, 0.999) < 0.05, "{c}");
        }
    }
}
