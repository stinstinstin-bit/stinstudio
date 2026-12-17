//! Level detection and gain computing for dynamics: envelope followers (peak or RMS, with
//! attack and release in milliseconds at any sample rate), static gain curves with soft knees
//! for every common dynamics type, and a gain smoother in dB with an optional
//! program-dependent ("auto") release.
//!
//! ```text
//! x ─ Follower (peak | RMS, attack, release) ─ level dB ─ gain curve (down, up, expand, gate,
//!   limit) ─ GainSmoother (attack toward more reduction, release back; auto: slower after
//!   long reduction) ─ gain dB
//! ```
//!
//! Characters ([`Character`]) bundle detector settings that behave like familiar compressor
//! families (clean RMS, optical, bus, fast peak), so a device offers one choice instead of
//! six knobs. All of it is allocation-free and per sample.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

/// One-pole coefficient reaching 63 % of a step in `ms` at `sr`.
#[inline]
pub fn coef(ms: f32, sr: f32) -> f32 {
    let n = (ms.max(0.0) * 0.001 * sr).max(1.0);
    1.0 - (-1.0 / n).exp()
}

/// dB of a linear level (−200 for silence).
#[inline]
pub fn to_db(x: f32) -> f32 {
    if x > 1e-10 {
        20.0 * x.log10()
    } else {
        -200.0
    }
}

/// Linear gain of `db`.
#[inline]
pub fn from_db(db: f32) -> f32 {
    (db * (std::f32::consts::LN_10 / 20.0)).exp()
}

/// How a [`Follower`] measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Detect {
    /// Rectified peak with attack and release.
    #[default]
    Peak,
    /// Mean square smoothed by the attack/release one-poles, read as RMS.
    Rms,
}

/// An envelope follower on a linear level (feed it `|x|`, or the louder of two channels for
/// stereo link).
#[derive(Clone, Copy, Debug, Default)]
pub struct Follower {
    pub mode: Detect,
    att: f32,
    rel: f32,
    env: f32,
}

impl Follower {
    pub fn new(mode: Detect, attack_ms: f32, release_ms: f32, sr: f32) -> Self {
        let mut f = Follower { mode, ..Default::default() };
        f.set(attack_ms, release_ms, sr);
        f
    }
    pub fn set(&mut self, attack_ms: f32, release_ms: f32, sr: f32) {
        self.att = coef(attack_ms, sr);
        self.rel = coef(release_ms, sr);
    }
    /// One sample of the level `a` (≥ 0); returns the envelope, linear.
    #[inline]
    pub fn tick(&mut self, a: f32) -> f32 {
        let v = if self.mode == Detect::Rms { a * a } else { a };
        let k = if v > self.env { self.att } else { self.rel };
        self.env += (v - self.env) * k;
        if self.env < 1e-24 {
            self.env = 0.0;
        }
        self.value()
    }
    #[inline]
    pub fn value(&self) -> f32 {
        if self.mode == Detect::Rms {
            self.env.sqrt()
        } else {
            self.env
        }
    }
    pub fn reset(&mut self) {
        self.env = 0.0;
    }
}

/// What a band or a compressor does with its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GainType {
    /// Compress above the threshold.
    #[default]
    Down,
    /// Lift below the threshold (upward compression).
    Up,
    /// Push below the threshold further down (downward expansion).
    Expand,
    /// Close below the threshold (by the range).
    Gate,
    /// Infinite ratio above the threshold.
    Limit,
}

/// A static gain curve: level `x` dB in, gain dB out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub ty: GainType,
    pub thr: f32,
    /// Ratio (≥ 1). For Expand it is the expansion ratio (1:R below the threshold).
    pub ratio: f32,
    /// Knee width, dB.
    pub knee: f32,
    /// Most gain change, dB (> 0; gates close by this much).
    pub range: f32,
}

impl Default for Curve {
    fn default() -> Self {
        Curve { ty: GainType::Down, thr: -18.0, ratio: 4.0, knee: 6.0, range: 24.0 }
    }
}

/// A soft-knee hinge: 0 below `-knee/2`, `slope·o` above `+knee/2`, quadratic between (`o` the
/// overshoot past the threshold, dB).
#[inline]
pub fn hinge(o: f32, slope: f32, knee: f32) -> f32 {
    if knee <= 1e-3 {
        return if o > 0.0 { slope * o } else { 0.0 };
    }
    if 2.0 * o <= -knee {
        0.0
    } else if 2.0 * o < knee {
        let u = o + knee / 2.0;
        slope * u * u / (2.0 * knee)
    } else {
        slope * o
    }
}

impl Curve {
    /// Gain in dB for level `x` dB.
    #[inline]
    pub fn gain(&self, x: f32) -> f32 {
        let r = self.ratio.max(1.0);
        let range = self.range.max(0.0);
        match self.ty {
            GainType::Down => hinge(x - self.thr, 1.0 / r - 1.0, self.knee).max(-range),
            GainType::Limit => hinge(x - self.thr, -1.0, self.knee).max(-range),
            GainType::Up => hinge(self.thr - x, 1.0 - 1.0 / r, self.knee).min(range),
            GainType::Expand => hinge(self.thr - x, -(r - 1.0), self.knee).max(-range),
            GainType::Gate => {
                // a steep expander that bottoms out at the range: 10:1 slope into the floor
                hinge(self.thr - x, -10.0, self.knee).max(-range)
            }
        }
    }
}

/// Smooths a gain in dB: toward more reduction (or less lift) at the attack time, back at the
/// release time. With `auto`, the release slows the longer the reduction has been held (a
/// fast release after a transient, a slow one under sustained reduction, like an optical cell),
/// between the set release and 5 × it.
#[derive(Clone, Copy, Debug, Default)]
pub struct GainSmoother {
    att: f32,
    rel: f32,
    rel_slow: f32,
    /// memory of held reduction 0..1 (auto release)
    hold: f32,
    hold_k: f32,
    pub auto: bool,
    g: f32,
}

impl GainSmoother {
    pub fn set(&mut self, attack_ms: f32, release_ms: f32, auto: bool, sr: f32) {
        self.att = coef(attack_ms, sr);
        self.rel = coef(release_ms, sr);
        self.rel_slow = coef(release_ms * 5.0, sr);
        self.hold_k = coef(400.0, sr);
        self.auto = auto;
    }
    /// One sample toward `target` dB; returns the smoothed gain, dB.
    #[inline]
    pub fn tick(&mut self, target: f32) -> f32 {
        let k = if target < self.g {
            self.att
        } else if self.auto {
            self.rel + (self.rel_slow - self.rel) * self.hold
        } else {
            self.rel
        };
        if self.auto {
            let busy = if self.g < -1.0 { 1.0 } else { 0.0 };
            self.hold += (busy - self.hold) * self.hold_k;
        }
        self.g += (target - self.g) * k;
        if self.g.abs() < 1e-9 {
            self.g = 0.0;
        }
        self.g
    }
    #[inline]
    pub fn value(&self) -> f32 {
        self.g
    }
    pub fn reset(&mut self) {
        self.g = 0.0;
        self.hold = 0.0;
    }
}

/// Detector families a dynamics device offers as one choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Character {
    /// RMS over 5 ms, times as set: even and transparent.
    #[default]
    Clean,
    /// Peak-ish with a slow, program-dependent release and a wide knee: an optical cell.
    Opto,
    /// RMS over 10 ms, a wider knee and an auto release: glue for a bus.
    Bus,
    /// Peak detection, a quarter of the set attack: catches transients.
    Fast,
}

/// The detector settings a [`Character`] stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterSet {
    pub detect: Detect,
    /// Detector smoothing, ms (RMS window, or the peak follower's release).
    pub window_ms: f32,
    pub attack_scale: f32,
    pub release_scale: f32,
    pub knee_add: f32,
    pub auto: bool,
}

impl Character {
    pub const NAMES: [&'static str; 4] = ["Clean", "Opto", "Bus", "Fast"];

    pub fn from_index(i: usize) -> Self {
        [Character::Clean, Character::Opto, Character::Bus, Character::Fast][i.min(3)]
    }

    pub fn settings(self) -> CharacterSet {
        match self {
            Character::Clean => {
                CharacterSet { detect: Detect::Rms, window_ms: 5.0, attack_scale: 1.0, release_scale: 1.0, knee_add: 0.0, auto: false }
            }
            Character::Opto => {
                CharacterSet { detect: Detect::Peak, window_ms: 20.0, attack_scale: 2.0, release_scale: 1.5, knee_add: 6.0, auto: true }
            }
            Character::Bus => {
                CharacterSet { detect: Detect::Rms, window_ms: 10.0, attack_scale: 1.0, release_scale: 1.0, knee_add: 3.0, auto: true }
            }
            Character::Fast => {
                CharacterSet { detect: Detect::Peak, window_ms: 2.0, attack_scale: 0.25, release_scale: 0.6, knee_add: 0.0, auto: false }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follower_times_are_in_milliseconds_at_any_rate() {
        for sr in [44_100.0, 96_000.0, 192_000.0] {
            let mut f = Follower::new(Detect::Peak, 10.0, 100.0, sr);
            let n = (0.010 * sr) as usize;
            for _ in 0..n {
                f.tick(1.0);
            }
            assert!((f.value() - 0.632).abs() < 0.01, "{sr} attack {}", f.value());
            let m = (0.100 * sr) as usize;
            let top = f.value();
            for _ in 0..m {
                f.tick(0.0);
            }
            assert!((f.value() / top - 0.368).abs() < 0.01, "{sr} release");
        }
        // RMS of a full-scale sine reads 0.707
        let mut f = Follower::new(Detect::Rms, 5.0, 5.0, 48_000.0);
        for i in 0..48_000 {
            f.tick((i as f32 * 0.05).sin().abs());
        }
        assert!((f.value() - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
    }

    #[test]
    fn curves_have_the_designed_slopes() {
        let d = Curve { ty: GainType::Down, thr: -20.0, ratio: 4.0, knee: 0.0, range: 60.0 };
        assert_eq!(d.gain(-30.0), 0.0);
        assert!((d.gain(-8.0) - (-9.0)).abs() < 1e-5);
        let l = Curve { ty: GainType::Limit, ..d };
        assert!((l.gain(-8.0) + 12.0).abs() < 1e-5);
        let u = Curve { ty: GainType::Up, ratio: 2.0, range: 18.0, ..d };
        assert!((u.gain(-30.0) - 5.0).abs() < 1e-5);
        assert_eq!(u.gain(-80.0), 18.0);
        assert_eq!(u.gain(-10.0), 0.0);
        let e = Curve { ty: GainType::Expand, ratio: 2.0, ..d };
        assert!((e.gain(-30.0) + 10.0).abs() < 1e-5);
        let g = Curve { ty: GainType::Gate, range: 40.0, ..d };
        assert_eq!(g.gain(-50.0), -40.0);
        assert_eq!(g.gain(-10.0), 0.0);
        // the knee is continuous and meets both lines
        let k = Curve { knee: 10.0, ..d };
        assert!(k.gain(-25.0).abs() < 1e-6);
        assert!((k.gain(-15.0) - d.gain(-15.0)).abs() < 1e-5);
        let mut prev = k.gain(-40.0);
        let mut x = -40.0;
        while x < 0.0 {
            x += 0.01;
            let g = k.gain(x);
            assert!((g - prev).abs() < 0.01);
            prev = g;
        }
    }

    #[test]
    fn auto_release_slows_under_long_reduction() {
        let sr = 48_000.0;
        let release_after = |hold_s: f32| {
            let mut g = GainSmoother::default();
            g.set(1.0, 50.0, true, sr);
            for _ in 0..(hold_s * sr) as usize {
                g.tick(-12.0);
            }
            let mut n = 0;
            while g.tick(0.0) < -4.4 {
                n += 1;
            }
            n
        };
        assert!(release_after(2.0) > 2 * release_after(0.02));
    }
}
