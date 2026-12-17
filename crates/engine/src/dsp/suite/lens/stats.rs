//! Per-channel statistics (the Stats panel and the K-system meters): RMS now (300 ms), loudest
//! RMS and RMS since the start, sample peak, true peak, crest factor, clip count, DC offset,
//! bad (non-finite) samples. RMS reads either flat or K-weighted (the "Levels" switch), and on
//! the AES-17 scale: a sine reads its peak level, so a full-scale sine is 0 dB RMS and the
//! K-20 meter reads +20 for pink noise at −20 dBFS RMS.

use crate::dsp::loudness::{k_weighting, Bq};
use crate::dsp::shared::meters::{TpKernel, TruePeak};

/// A sample at or above −0.01 dBFS counts as a clip.
pub const CLIP: f32 = 0.998_849_3;
/// +3.01 dB: the AES-17 offset that makes a sine's RMS read its peak.
const AES17_DB: f32 = 3.010_3;
/// RMS "now" spans this many 100 ms steps.
const NOW_STEPS: usize = 3;

pub fn db(p: f64) -> f32 {
    if p > 1e-20 {
        (10.0 * p.log10()) as f32
    } else {
        -200.0
    }
}

pub fn db_amp(a: f32) -> f32 {
    if a > 1e-10 {
        20.0 * a.log10()
    } else {
        -200.0
    }
}

/// One channel's readings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChanReadings {
    /// RMS of the last 300 ms, dB (AES-17)
    pub rms_now: f32,
    pub rms_max: f32,
    /// since the start
    pub rms_total: f32,
    /// sample peak, dBFS, since the start
    pub peak: f32,
    /// true peak, dBTP, since the start
    pub true_peak: f32,
    /// sample peak minus RMS since the start (dB)
    pub crest: f32,
    pub clips: u32,
    /// mean since the start (linear) and over about the last second
    pub dc: f32,
    pub dc_now: f32,
    /// K-system reading (RMS now + 20, 14 or 12)
    pub k_level: f32,
    pub bad: u32,
}

#[derive(Clone, Copy)]
pub struct ChanStats {
    kw: (Bq, Bq),
    tp: TruePeak,
    // since the start
    peak: f32,
    tp_max: f32,
    clips: u32,
    bad: u32,
    sum: f64,
    sum_sq: f64,
    sum_sq_k: f64,
    count: u64,
    // the running step
    step_sq: f64,
    step_sq_k: f64,
    // last steps' mean squares (flat, K)
    ring: [[f64; 2]; NOW_STEPS],
    head: usize,
    filled: usize,
    rms_max: [f64; 2],
    dc_ema: f64,
    dc_k: f64,
    pub out: ChanReadings,
}

impl ChanStats {
    pub fn new(sr: f32, kernel: TpKernel) -> Self {
        ChanStats {
            kw: k_weighting(sr as f64),
            tp: TruePeak::new(kernel),
            peak: 0.0,
            tp_max: 0.0,
            clips: 0,
            bad: 0,
            sum: 0.0,
            sum_sq: 0.0,
            sum_sq_k: 0.0,
            count: 0,
            step_sq: 0.0,
            step_sq_k: 0.0,
            ring: [[0.0; 2]; NOW_STEPS],
            head: 0,
            filled: 0,
            rms_max: [0.0; 2],
            dc_ema: 0.0,
            dc_k: 1.0 - (-1.0 / sr.max(1.0) as f64).exp(),
            out: ChanReadings {
                rms_now: -200.0,
                rms_max: -200.0,
                rms_total: -200.0,
                peak: -200.0,
                true_peak: -200.0,
                ..Default::default()
            },
        }
    }

    /// `x` is already finite (non-finite samples are counted with [`ChanStats::bad_sample`]
    /// and arrive as 0).
    #[inline]
    pub fn feed(&mut self, x: f32) {
        let a = x.abs();
        if a > self.peak {
            self.peak = a;
        }
        if a >= CLIP {
            self.clips = self.clips.saturating_add(1);
        }
        let t = self.tp.feed(x);
        if t > self.tp_max {
            self.tp_max = t;
        }
        let xd = x as f64;
        let k = self.kw.1.run(self.kw.0.run(xd));
        self.sum += xd;
        self.sum_sq += xd * xd;
        self.sum_sq_k += k * k;
        self.count += 1;
        self.step_sq += xd * xd;
        self.step_sq_k += k * k;
        self.dc_ema += (xd - self.dc_ema) * self.dc_k;
    }

    pub fn bad_sample(&mut self) {
        self.bad = self.bad.saturating_add(1);
    }

    /// Closes a 100 ms step of `len` samples and refreshes the readings.
    pub fn end_step(&mut self, len: usize, k_weighted: bool, k_offset: f32) {
        let n = len.max(1) as f64;
        self.ring[self.head] = [self.step_sq / n, self.step_sq_k / n];
        self.head = (self.head + 1) % NOW_STEPS;
        self.filled = (self.filled + 1).min(NOW_STEPS);
        self.step_sq = 0.0;
        self.step_sq_k = 0.0;
        let mut now = [0.0f64; 2];
        for r in &self.ring[..self.filled] {
            now[0] += r[0];
            now[1] += r[1];
        }
        for (j, v) in now.iter_mut().enumerate() {
            *v /= self.filled as f64;
            if *v > self.rms_max[j] {
                self.rms_max[j] = *v;
            }
        }
        let w = usize::from(k_weighted);
        let total = if self.count > 0 { (if k_weighted { self.sum_sq_k } else { self.sum_sq }) / self.count as f64 } else { 0.0 };
        let o = &mut self.out;
        o.rms_now = db(now[w]) + AES17_DB;
        o.rms_max = db(self.rms_max[w]) + AES17_DB;
        o.rms_total = db(total) + AES17_DB;
        o.peak = db_amp(self.peak);
        o.true_peak = db_amp(self.tp_max);
        let flat_total = if self.count > 0 { self.sum_sq / self.count as f64 } else { 0.0 };
        o.crest = if flat_total > 1e-20 { db_amp(self.peak) - db(flat_total) } else { 0.0 };
        o.clips = self.clips;
        o.dc = if self.count > 0 { (self.sum / self.count as f64) as f32 } else { 0.0 };
        o.dc_now = self.dc_ema as f32;
        // K-system meters are flat RMS on the AES-17 scale
        o.k_level = db(now[0]) + AES17_DB + k_offset;
        o.bad = self.bad;
    }

    /// Forgets the "since the start" readings (a new measurement).
    pub fn restart(&mut self) {
        self.peak = 0.0;
        self.tp_max = 0.0;
        self.clips = 0;
        self.bad = 0;
        self.sum = 0.0;
        self.sum_sq = 0.0;
        self.sum_sq_k = 0.0;
        self.count = 0;
        self.rms_max = [0.0; 2];
    }

    /// Forgets filters and the running step (transport jump); keeps the song's statistics.
    pub fn reset(&mut self) {
        self.kw.0.z = [0.0; 2];
        self.kw.1.z = [0.0; 2];
        self.tp.clear();
        self.step_sq = 0.0;
        self.step_sq_k = 0.0;
        self.ring = [[0.0; 2]; NOW_STEPS];
        self.head = 0;
        self.filled = 0;
        self.dc_ema = 0.0;
    }

    /// True peak since the start (linear).
    pub fn true_peak(&self) -> f32 {
        self.tp_max
    }
}
