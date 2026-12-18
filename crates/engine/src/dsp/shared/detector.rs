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
//! [`DynSmoother`] adds the release behaviours of the classic compressor families (optical
//! two-stage, bus auto release by crest factor, a swelling S-curve release, a "let the hit
//! through" attack), with [`vari_mu_gain`] and [`bus_ratio`] for the tube and bus curves: Grip's
//! models are built from them.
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

/// How a [`DynSmoother`] lets go of reduction (the compressor "models" differ mostly here).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Release {
    /// One time constant.
    #[default]
    Plain,
    /// Program-dependent, as [`GainSmoother`]'s auto release: slower the longer reduction has
    /// been held (between the set release and 5 × it).
    Auto,
    /// Optical, two-stage: the first half of the recovery at the set release, the rest slow,
    /// and the slow stage longer the longer reduction has lasted (3 × to 12 × the release).
    Opto,
    /// Two time constants chosen by the material: transient material (the caller's `crest`
    /// near 1) recovers at the set release, dense material (near 0) at 4 × it. A bus
    /// compressor's auto release.
    Crest,
    /// Two cascaded one-poles on the way back: the gain starts back slowly, swells up and
    /// lands softly (an S-curve), the exaggerated "breathing" of a pumping compressor.
    Swell,
}

/// A gain smoother in dB with a choice of release behaviour ([`Release`]) and an optional
/// "let the hit through" attack (`pass`): for the first `pass` samples of each new attack the
/// gain moves at an eighth of the attack speed, then clamps. Allocation-free, per sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct DynSmoother {
    pub release: Release,
    /// Samples of slow attack at the start of each attack phase (0 = off).
    pub pass: u32,
    att: f32,
    att_slow: f32,
    rel: f32,
    rel_slow_min: f32,
    rel_slow_max: f32,
    mem_k: f32,
    mem: f32,
    g: f32,
    s: f32,
    from: f32,
    attacking: bool,
    passed: u32,
}

impl DynSmoother {
    pub fn set(&mut self, attack_ms: f32, release_ms: f32, release: Release, sr: f32) {
        self.release = release;
        self.att = coef(attack_ms, sr);
        self.att_slow = coef(attack_ms * 8.0, sr);
        let half = if release == Release::Swell { 0.5 } else { 1.0 };
        self.rel = coef(release_ms * half, sr);
        let (lo, hi) = match release {
            Release::Opto => (3.0, 12.0),
            Release::Crest => (4.0, 4.0),
            _ => (5.0, 5.0),
        };
        self.rel_slow_min = coef(release_ms * lo, sr);
        self.rel_slow_max = coef(release_ms * hi, sr);
        self.mem_k = coef(400.0, sr);
    }

    /// One sample toward `target` dB; `crest` 0..1 says how transient the material is (read by
    /// [`Release::Crest`] only). Returns the smoothed gain, dB.
    #[inline]
    pub fn tick(&mut self, target: f32, crest: f32) -> f32 {
        if target < self.g {
            if !self.attacking {
                self.attacking = true;
                self.passed = 0;
            }
            let k = if self.passed < self.pass {
                self.passed += 1;
                self.att_slow
            } else {
                self.att
            };
            self.g += (target - self.g) * k;
            self.s = self.g;
            self.from = self.g;
        } else {
            self.attacking = false;
            match self.release {
                Release::Plain => self.g += (target - self.g) * self.rel,
                Release::Auto => {
                    let k = self.rel + (self.rel_slow_min - self.rel) * self.mem;
                    self.g += (target - self.g) * k;
                }
                Release::Opto => {
                    // fast until half of the reduction at release start is back, then slow
                    let k = if self.g < 0.5 * self.from {
                        self.rel
                    } else {
                        self.rel_slow_min + (self.rel_slow_max - self.rel_slow_min) * self.mem
                    };
                    self.g += (target - self.g) * k;
                }
                Release::Crest => {
                    let c = crest.clamp(0.0, 1.0);
                    let k = self.rel_slow_min + (self.rel - self.rel_slow_min) * c;
                    self.g += (target - self.g) * k;
                }
                Release::Swell => {
                    self.s += (target - self.s) * self.rel;
                    self.g += (self.s - self.g) * self.rel;
                }
            }
        }
        let busy = if self.g < -1.0 { 1.0 } else { 0.0 };
        self.mem += (busy - self.mem) * self.mem_k;
        if self.g.abs() < 1e-9 {
            self.g = 0.0;
        }
        if self.s.abs() < 1e-9 {
            self.s = 0.0;
        }
        self.g
    }
    #[inline]
    pub fn value(&self) -> f32 {
        self.g
    }
    pub fn reset(&mut self) {
        self.g = 0.0;
        self.s = 0.0;
        self.from = 0.0;
        self.mem = 0.0;
        self.attacking = false;
        self.passed = 0;
    }
}

/// Variable-mu ("tube") gain: a downward curve whose ratio grows with the depth of reduction,
/// from 1:1 at the knee toward `ratio` at `depth_db` past the threshold and beyond (smooth and
/// monotone). `knee` dB wide.
#[inline]
pub fn vari_mu_gain(x: f32, thr: f32, ratio: f32, knee: f32) -> f32 {
    let o = x - thr;
    // the slope ramps from a quarter of the full slope to all of it over 20 dB of overshoot
    let full = 1.0 / ratio.max(1.0) - 1.0;
    let base = hinge(o, full * 0.25, knee);
    let extra = hinge(o - 10.0, full * 0.75, knee + 20.0);
    base + extra
}

/// The ratio a bus compressor snaps to (2, 4 or 10:1) for a requested one.
#[inline]
pub fn bus_ratio(r: f32) -> f32 {
    if r < 3.0 {
        2.0
    } else if r < 7.0 {
        4.0
    } else {
        10.0
    }
}

/// Crest factor of a signal from its peak and RMS envelopes, mapped to 0..1 for
/// [`Release::Crest`]: 0 at 3 dB or less (dense), 1 at 15 dB or more (transient).
#[inline]
pub fn crest01(peak: f32, rms: f32) -> f32 {
    if rms <= 1e-9 {
        return 0.0;
    }
    ((to_db(peak) - to_db(rms) - 3.0) / 12.0).clamp(0.0, 1.0)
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
    #[test]
    fn dyn_smoother_release_shapes() {
        let sr = 48_000.0;
        let back = |rel: Release, hold_s: f32| {
            let mut g = DynSmoother::default();
            g.set(1.0, 50.0, rel, sr);
            for _ in 0..(hold_s * sr) as usize {
                g.tick(-12.0, 0.0);
            }
            let mut n = 0;
            while g.tick(0.0, 0.0) < -1.0 && n < 10 * sr as usize {
                n += 1;
            }
            n
        };
        // opto: longer reduction, slower recovery; plain does not care
        assert!(back(Release::Opto, 2.0) > back(Release::Opto, 0.05));
        assert_eq!(back(Release::Plain, 2.0), back(Release::Plain, 0.05));
        // swell starts back slower than plain (S-curve)
        let mut a = DynSmoother::default();
        let mut b = DynSmoother::default();
        a.set(0.1, 100.0, Release::Plain, sr);
        b.set(0.1, 100.0, Release::Swell, sr);
        for _ in 0..4800 {
            a.tick(-12.0, 0.0);
            b.tick(-12.0, 0.0);
        }
        for _ in 0..2400 {
            a.tick(0.0, 0.0);
            b.tick(0.0, 0.0);
        }
        assert!(b.value() < a.value() - 1.0, "swell {} plain {}", b.value(), a.value());
        // crest: transient material recovers faster
        let mut c = DynSmoother::default();
        let mut d = DynSmoother::default();
        c.set(1.0, 50.0, Release::Crest, sr);
        d.set(1.0, 50.0, Release::Crest, sr);
        for _ in 0..4800 {
            c.tick(-12.0, 1.0);
            d.tick(-12.0, 0.0);
        }
        for _ in 0..2400 {
            c.tick(0.0, 1.0);
            d.tick(0.0, 0.0);
        }
        assert!(c.value() > d.value() + 2.0);
        // pass: the first part of an attack lets the hit through
        let mut p = DynSmoother::default();
        p.set(0.5, 50.0, Release::Plain, sr);
        p.pass = 480;
        let mut q = p;
        q.pass = 0;
        for _ in 0..240 {
            p.tick(-12.0, 0.0);
            q.tick(-12.0, 0.0);
        }
        assert!(p.value() > q.value() + 3.0);
    }

    #[test]
    fn vari_mu_ratio_rises_with_depth() {
        let slope = |o: f32| (vari_mu_gain(-20.0 + o + 0.5, -20.0, 4.0, 6.0) - vari_mu_gain(-20.0 + o - 0.5, -20.0, 4.0, 6.0)).abs();
        assert!(slope(4.0) < slope(12.0) && slope(12.0) < slope(30.0));
        assert!((slope(40.0) - 0.75).abs() < 0.02);
        assert_eq!(bus_ratio(1.5), 2.0);
        assert_eq!(bus_ratio(5.0), 4.0);
        assert_eq!(bus_ratio(20.0), 10.0);
        assert_eq!(crest01(1.0, 1.0), 0.0);
        assert_eq!(crest01(1.0, 0.1), 1.0);
    }
}
