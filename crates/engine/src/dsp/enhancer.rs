//! Enhancer: one knob that makes any sound fuller and louder, in four characters.
//!
//! ```text
//! in ─ three bands ─ leveler per band ─ tone ─ warmth ─ push ─ limiter ─ (same loudness) ─ out
//! ```
//!
//! The leveler lifts what is quiet in a band and holds what is loud, towards a balance a finished
//! song has; the tone and the saturation (the Saturator's core, oversampled) give each character its
//! color; the true-peak limiter keeps the result under −0.3 dB whatever comes in. "Same loudness"
//! turns the result down to how loud the sound came in, so switching the effect off and on compares
//! the sound and not the volume.
//!
//! Real time: everything is allocated in `prepare`.

use super::limiter_v2::{self, LimiterV2};
use super::saturator::{self, Core, Settings};
use super::xover::{Ap2, Lr4};
use super::{db_to_gain, gain_to_db, Biquad, FilterType};
use crate::processor::{ParamBlock, ProcessCtx, Processor, METERS};

/// Parameter order (= catalog `ENHANCE`).
pub mod idx {
    pub const MODE: usize = 0;
    pub const AMOUNT: usize = 1;
    pub const MATCH: usize = 2;
}
pub const MODES: [&str; 4] = ["Clean", "Warm", "Bright", "Smash"];
pub mod meter {
    /// What the leveler does to the low, middle and high band, dB.
    pub const LOW: usize = 0;
    pub const MID: usize = 1;
    pub const HIGH: usize = 2;
    /// How far "Same loudness" turns the result down, dB (0 = off).
    pub const MATCH: usize = 3;
}

const LOOK_MS: f32 = 2.0;
const CEILING_DB: f32 = -0.3;
const SPLITS: [f64; 2] = [160.0, 2500.0];
/// Samples per control step.
const STEP: usize = 16;
/// Level each band is brought towards, dB (RMS).
const BALANCE: [f32; 3] = [-19.0, -21.0, -30.0];

/// A character at full amount.
struct Character {
    /// Share of the way to the balance, and the most a band is lifted (dB).
    level: f32,
    lift: f32,
    tone: [f32; 3],
    push: f32,
    style: usize,
    drive: f32,
    mix: f32,
}

const fn character(mode: usize) -> Character {
    match mode {
        0 => Character { level: 0.35, lift: 8.0, tone: [1.5, 0.0, 1.5], push: 5.0, style: 0, drive: 0.0, mix: 0.0 },
        1 => Character { level: 0.4, lift: 8.0, tone: [3.0, 1.0, -1.0], push: 5.0, style: 0, drive: 0.55, mix: 0.85 },
        2 => Character { level: 0.4, lift: 9.0, tone: [0.5, 0.5, 5.0], push: 5.0, style: 1, drive: 0.35, mix: 0.5 },
        _ => Character { level: 0.65, lift: 14.0, tone: [3.0, 1.5, 3.0], push: 9.0, style: 4, drive: 0.6, mix: 0.9 },
    }
}

pub fn latency_samples(sr: f32) -> usize {
    saturator::latency_samples(false) + limiter_v2::latency_samples(LOOK_MS, sr)
}

/// Loudness over the last seconds of sound (silence does not count).
#[derive(Default)]
struct Ear {
    shelf: [Biquad; 2],
    cut: [Biquad; 2],
    mean: f64,
    heard: f64,
}

impl Ear {
    fn prepare(&mut self, sr: f32) {
        for c in 0..2 {
            // close to the K weighting of BS.1770
            self.shelf[c].set(FilterType::HighShelf, sr, 1700.0, 0.71, 4.0);
            self.cut[c].set(FilterType::Highpass, sr, 38.0, 0.5, 0.0);
        }
        (self.mean, self.heard) = (0.0, 0.0);
    }
    /// `sum`: the mean square of a step of both channels.
    fn add(&mut self, sum: f64, sr: f32) {
        if sum > 1e-6 {
            let step = STEP as f64 / f64::from(sr);
            self.heard = (self.heard + step).min(3.0);
            self.mean += (sum - self.mean) * (step / self.heard).min(1.0);
        }
    }
    #[inline]
    fn square(&mut self, l: f32, r: f32) -> f64 {
        let l = self.cut[0].tick(self.shelf[0].tick(l));
        let r = self.cut[1].tick(self.shelf[1].tick(r));
        f64::from(l * l + r * r)
    }
}

pub struct Enhancer {
    sr: f32,
    mode: usize,
    amount: f32,
    matched: bool,
    split: [[Lr4; 2]; 2],
    align: [Ap2; 2],
    env: [f32; 3],
    acc: [f32; 3],
    /// Gain of each band now and where the step takes it.
    gain: [f32; 3],
    slope: [f32; 3],
    /// Smoothed: level, lift, tone ×3, push.
    set: [f32; 6],
    n: usize,
    core: Core,
    limiter: LimiterV2,
    ears: [Ear; 2],
    /// How loud each sample of the block came in.
    came: Vec<f64>,
    ear_acc: [f64; 2],
    /// Match gain now.
    turn: f32,
    m: usize,
    shown: [f32; 3],
}

impl Default for Enhancer {
    fn default() -> Self {
        Self {
            sr: 48000.0,
            mode: 0,
            amount: 0.0,
            matched: false,
            split: Default::default(),
            align: Default::default(),
            env: [0.0; 3],
            acc: [0.0; 3],
            gain: [1.0; 3],
            slope: [0.0; 3],
            set: [0.0; 6],
            n: 0,
            core: Core::default(),
            limiter: LimiterV2::default(),
            ears: Default::default(),
            came: vec![],
            ear_acc: [0.0; 2],
            turn: 1.0,
            m: 0,
            shown: [0.0; 3],
        }
    }
}

impl Enhancer {
    fn goal(&self) -> [f32; 6] {
        let (c, a) = (character(self.mode), self.amount);
        [c.level * a, c.lift * a, c.tone[0] * a, c.tone[1] * a, c.tone[2] * a, c.push * a]
    }
    fn aim_core(&mut self) {
        let c = character(self.mode);
        self.core.set(&Settings {
            style: c.style,
            drive: c.drive * (0.4 + 0.6 * self.amount),
            mix: c.mix * self.amount,
            ..Default::default()
        });
    }
    /// Where the bands' gains go over the next step.
    fn aim_bands(&mut self) {
        let k = 1.0 - (-(STEP as f32) / (0.02 * self.sr)).exp();
        let goal = self.goal();
        self.set.iter_mut().zip(goal).for_each(|(s, g)| *s += (g - *s) * k);
        let [level, lift, tone @ .., push] = self.set;
        for b in 0..3 {
            let now = self.acc[b] / (2 * STEP) as f32;
            self.acc[b] = 0.0;
            let secs = if now > self.env[b] { [0.03, 0.012, 0.006][b] } else { [0.25, 0.18, 0.12][b] };
            self.env[b] += (now - self.env[b]) * (1.0 - (-(STEP as f32) / (secs * self.sr)).exp());
            let db = gain_to_db(self.env[b].max(1e-12).sqrt());
            // a pause is not lifted: from −45 dB down to −65 the leveler lets go
            let sound = ((db + 65.0) / 20.0).clamp(0.0, 1.0);
            let g = ((BALANCE[b] - db) * level).clamp(-12.0, lift) * sound;
            self.shown[b] = g;
            self.slope[b] = (db_to_gain(g + tone[b] + push) - self.gain[b]) / STEP as f32;
        }
    }
}

impl Processor for Enhancer {
    fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        for c in 0..2 {
            self.split[c][0].set(SPLITS[0], f64::from(sr));
            self.split[c][1].set(SPLITS[1], f64::from(sr));
            self.align[c].set(SPLITS[1], f64::from(sr));
            self.ears[c].prepare(sr);
        }
        self.came = vec![0.0; max_block];
        self.core.prepare(sr, 2);
        self.limiter.prepare(sr, max_block);
        let mut p = ParamBlock::default();
        let v = &mut p.values;
        v[limiter_v2::idx::CEIL] = CEILING_DB;
        v[limiter_v2::idx::REL] = 90.0;
        v[limiter_v2::idx::AUTO] = 1.0;
        v[limiter_v2::idx::LOOK] = LOOK_MS;
        v[limiter_v2::idx::LINK] = 100.0;
        self.limiter.set_params(&p);
        self.reset();
    }

    fn set_params(&mut self, p: &ParamBlock) {
        let v = &p.values;
        self.mode = (v[idx::MODE].round().max(0.0) as usize).min(MODES.len() - 1);
        self.amount = (v[idx::AMOUNT] / 100.0).clamp(0.0, 1.0);
        self.matched = v[idx::MATCH] >= 0.5;
        self.aim_core();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        for (i, (l, r)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
            // one bad sample must not stay in the filters for good
            let x = [if l.is_finite() { *l } else { 0.0 }, if r.is_finite() { *r } else { 0.0 }];
            self.came[i] = self.ears[0].square(x[0], x[1]);
            let mut y = [0f32; 2];
            for c in 0..2 {
                let (low, rest) = self.split[c][0].split(f64::from(x[c]));
                let (mid, high) = self.split[c][1].split(rest);
                let bands = [self.align[c].run(low) as f32, mid as f32, high as f32];
                for b in 0..3 {
                    self.acc[b] += bands[b] * bands[b];
                    y[c] += bands[b] * self.gain[b];
                }
            }
            (*l, *r) = (y[0], y[1]);
            for b in 0..3 {
                self.gain[b] += self.slope[b];
            }
            self.n += 1;
            if self.n == STEP {
                self.n = 0;
                self.aim_bands();
            }
        }
        self.core.process(l, Some(r));
        self.limiter.process(l, r, ctx);
        let k = 1.0 - (-1.0 / (0.05 * self.sr)).exp();
        for ((l, r), came) in l.iter_mut().zip(r.iter_mut()).zip(&self.came) {
            self.ear_acc[0] += came;
            self.ear_acc[1] += self.ears[1].square(*l, *r);
            let want = if self.matched && self.ears[1].mean > 0.0 {
                (self.ears[0].mean / self.ears[1].mean).sqrt().clamp(0.03, 1.0) as f32
            } else {
                1.0
            };
            self.turn += (want - self.turn) * k;
            *l *= self.turn;
            *r *= self.turn;
            self.m += 1;
            if self.m == STEP {
                self.m = 0;
                for (ear, sum) in self.ears.iter_mut().zip(&mut self.ear_acc) {
                    ear.add(*sum / STEP as f64, self.sr);
                    *sum = 0.0;
                }
            }
        }
    }

    fn reset(&mut self) {
        for c in 0..2 {
            self.split[c].iter_mut().for_each(Lr4::clear);
            self.align[c].clear();
            self.ears[c].prepare(self.sr);
        }
        (self.env, self.acc, self.slope, self.shown) = ([0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]);
        (self.n, self.m, self.ear_acc, self.turn) = (0, 0, [0.0; 2], 1.0);
        self.set = self.goal();
        let push = self.set[5];
        for b in 0..3 {
            self.gain[b] = db_to_gain(self.set[2 + b] + push);
        }
        self.core.reset();
        self.limiter.reset();
    }

    fn latency_samples(&self) -> usize {
        latency_samples(self.sr)
    }

    fn tail_samples(&self) -> Option<usize> {
        Some((self.sr * 3.0) as usize)
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        out[..3].copy_from_slice(&self.shown);
        out[meter::MATCH] = gain_to_db(self.turn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48000.0;

    fn run(mode: usize, amount: f32, same: bool, x: &[f32], block: usize) -> Vec<f32> {
        let mut e = Enhancer::default();
        e.prepare(SR, 512);
        let mut p = ParamBlock::default();
        p.values[..3].copy_from_slice(&[mode as f32, amount, f32::from(u8::from(same))]);
        e.set_params(&p);
        e.reset();
        let ctx = ProcessCtx { sample_rate: SR, bpm: 120.0, beat: 0.0, playing: true };
        let (mut l, mut r) = (x.to_vec(), x.to_vec());
        for (l, r) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            e.process(l, r, &ctx);
        }
        l
    }

    /// Pink noise in bursts over a deep note: a little song.
    fn song(level: f32) -> Vec<f32> {
        let n = SR as usize * 8;
        let noise = saturator::pink_noise(n, -20.0, 5);
        (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                let hit = (-(t % 0.5) * 7.0).exp();
                (noise[i] * (0.3 + 1.6 * hit) + (std::f32::consts::TAU * 55.0 * t).sin() * 0.14) * level
            })
            .collect()
    }

    fn lufs(x: &[f32]) -> f64 {
        let mut ear = Ear::default();
        ear.prepare(SR);
        let v: Vec<f64> = x.iter().map(|v| ear.square(*v, *v)).collect();
        let half = &v[v.len() / 2..];
        10.0 * (half.iter().sum::<f64>() / half.len() as f64).log10()
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    #[test]
    fn every_character_is_louder_and_none_clips() {
        for (mode, name) in MODES.iter().enumerate() {
            let x = song(1.0);
            let before = lufs(&x);
            let steps: Vec<f64> = [25.0, 50.0, 100.0].iter().map(|a| lufs(&run(mode, *a, false, &x, 512)) - before).collect();
            println!("{name}: louder by {:.1}, {:.1}, {:.1} dB at 25, 50, 100 %", steps[0], steps[1], steps[2]);
            assert!(steps[0] > 0.8 && steps[1] > steps[0] && steps[2] > steps[1] + 0.5, "{name} {steps:?}");
            for level in [0.05, 1.0, 8.0] {
                let y = run(mode, 100.0, false, &song(level), 512);
                assert!(y.iter().all(|v| v.is_finite()) && peak(&y) <= db_to_gain(CEILING_DB) + 1e-4, "{name} at {level}: {}", peak(&y));
            }
        }
    }

    #[test]
    fn same_loudness_is_the_same_loudness() {
        for (mode, name) in MODES.iter().enumerate() {
            for level in [0.3, 1.0] {
                let x = song(level);
                let off = lufs(&run(mode, 80.0, true, &x, 512)) - lufs(&x);
                println!("{name} at {level}: {off:+.2} dB");
                assert!(off.abs() < 0.5, "{name} at {level}: {off}");
            }
        }
    }

    #[test]
    fn at_zero_the_sound_is_left_alone() {
        let x: Vec<f32> = (0..48000).map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin() * 0.3).collect();
        let y = run(0, 0.0, false, &x, 512);
        assert!((lufs(&y) - lufs(&x)).abs() < 0.05);
        assert!(run(3, 100.0, false, &[0.0; 9600], 512).iter().all(|v| *v == 0.0));
    }

    #[test]
    fn the_characters_differ_and_blocks_do_not_matter() {
        let x = song(1.0);
        let out: Vec<Vec<f32>> = (0..4).map(|m| run(m, 70.0, true, &x, 512)).collect();
        // highs against lows: Bright is the brightest, Warm the darkest
        let tilt = |y: &[f32]| {
            let (mut hi, mut lo) = (Biquad::default(), Biquad::default());
            hi.set(FilterType::Highpass, SR, 5000.0, 0.7, 0.0);
            lo.set(FilterType::Lowpass, SR, 200.0, 0.7, 0.0);
            let s = y.iter().fold((0.0, 0.0), |a, v| (a.0 + hi.tick(*v).powi(2), a.1 + lo.tick(*v).powi(2)));
            10.0 * (s.0 / s.1).log10()
        };
        let t: Vec<f32> = out.iter().map(|y| tilt(y)).collect();
        println!("tilt {t:?}");
        assert!(t[2] > t[0] + 1.0 && t[1] < t[0] - 1.0, "{t:?}");
        for (m, expected) in out.iter().enumerate() {
            let small = run(m, 70.0, true, &x[..48000], 37);
            let diff = small.iter().zip(expected).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(diff < 1e-3, "{m}: {diff}");
        }
    }
}
