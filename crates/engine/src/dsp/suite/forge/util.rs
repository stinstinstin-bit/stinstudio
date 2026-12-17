//! Small parts every Forge engine uses: per-sample ramps between control blocks, a delay line
//! with Hermite reads, a soft clip for feedback paths, and the control-block context the
//! engines read their settings from.

use super::params::N;

/// Base-rate samples per control block: settings, mod sources and coefficients are refreshed
/// on this grid (aligned to a running frame count, so results never depend on the host's block
/// size).
pub const CTRL: usize = 32;

/// What an engine needs to know at a control block.
#[derive(Clone, Copy)]
pub struct Ctl<'a> {
    /// Smoothed settings (continuous rows glide, choices are exact).
    pub v: &'a [f32; N],
    /// The rate the engine runs at (base × oversampling for the oversampled engines).
    pub sr: f32,
    /// Oversampling factor of that rate.
    pub factor: usize,
    /// Whether curves run with ADAA (factor ≥ 2).
    pub adaa: bool,
    /// High-rate samples in this control block.
    pub n: usize,
    pub bpm: f64,
    /// Beat at the start of the block.
    pub beat: f64,
    pub playing: bool,
    /// The song's key root as a pitch class 0..11, when the engine knows it.
    pub song_root: Option<u8>,
    /// The note being played (MIDI number, fractional), when the engine passes one in.
    pub note: Option<f32>,
}

impl Ctl<'_> {
    #[inline]
    pub fn get(&self, i: usize) -> f32 {
        self.v[i]
    }
    #[inline]
    pub fn pick(&self, i: usize, n: usize) -> usize {
        crate::dsp::suite::kit::choice(self.v[i], n)
    }
    #[inline]
    pub fn on(&self, i: usize) -> bool {
        self.v[i] >= 0.5
    }
    /// A percent row as 0..1 (or 0..2 for 0–200 % rows).
    #[inline]
    pub fn pct(&self, i: usize) -> f32 {
        self.v[i] * 0.01
    }
    /// A dB row as linear gain.
    #[inline]
    pub fn gain(&self, i: usize) -> f32 {
        db(self.v[i])
    }
}

#[inline]
pub fn db(x: f32) -> f32 {
    (x * (std::f32::consts::LN_10 / 20.0)).exp()
}

/// A value that moves linearly from its last target to a new one across a control block.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ramp {
    pub v: f32,
    step: f32,
    left: usize,
    target: f32,
}

impl Ramp {
    /// Glide to `t` over `n` ticks.
    #[inline]
    pub fn set(&mut self, t: f32, n: usize) {
        let t = if t.is_finite() { t } else { self.target };
        self.target = t;
        self.left = n.max(1);
        self.step = (t - self.v) / self.left as f32;
    }
    pub fn snap(&mut self, t: f32) {
        self.v = t;
        self.target = t;
        self.step = 0.0;
        self.left = 0;
    }
    #[inline]
    pub fn next(&mut self) -> f32 {
        if self.left > 0 {
            self.left -= 1;
            self.v = if self.left == 0 { self.target } else { self.v + self.step };
        }
        self.v
    }
}

/// Soft clip for feedback paths: unit slope at zero, never past ±2.
#[inline]
pub fn soft2(x: f32) -> f32 {
    2.0 * crate::dsp::saturate_tanh(0.5 * x)
}

/// A fixed-capacity delay line (power of two) with integer and Hermite reads.
#[derive(Clone, Debug, Default)]
pub struct Line {
    buf: Vec<f32>,
    mask: usize,
    w: usize,
}

impl Line {
    /// Allocates room for at least `len` samples of delay (off the audio thread).
    pub fn alloc(&mut self, len: usize) {
        let size = (len + 4).next_power_of_two();
        self.buf = vec![0.0; size];
        self.mask = size - 1;
        self.w = 0;
    }
    pub fn capacity(&self) -> usize {
        self.buf.len().saturating_sub(4)
    }
    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        if self.buf.is_empty() {
            return;
        }
        self.w = (self.w + 1) & self.mask;
        self.buf[self.w] = x;
    }
    /// The sample pushed `d` pushes ago (0 = the last one).
    #[inline]
    pub fn at(&self, d: usize) -> f32 {
        if self.buf.is_empty() {
            return 0.0;
        }
        self.buf[(self.w.wrapping_sub(d.min(self.mask))) & self.mask]
    }
    /// Fractional read `d` samples back (d ≥ 1 for the 4-point read), Hermite interpolated.
    #[inline]
    pub fn read(&self, d: f32) -> f32 {
        if self.buf.is_empty() {
            return 0.0;
        }
        let d = d.clamp(1.0, (self.capacity() - 2) as f32);
        let i = d.floor() as usize;
        let f = d - i as f32;
        let xm1 = self.at(i - 1);
        let x0 = self.at(i);
        let x1 = self.at(i + 1);
        let x2 = self.at(i + 2);
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }
}

/// Equal-gain crossfade position for a switch that lasts `ms`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fade {
    pub w: f32,
    step: f32,
}

impl Fade {
    pub fn start(&mut self, ms: f32, sr: f32) {
        self.w = 0.0;
        self.step = 1.0 / (ms * 0.001 * sr).max(1.0);
    }
    pub fn done(&self) -> bool {
        self.w >= 1.0
    }
    pub fn finish(&mut self) {
        self.w = 1.0;
    }
    #[inline]
    pub fn next(&mut self) -> f32 {
        if self.w < 1.0 {
            self.w = (self.w + self.step).min(1.0);
        }
        self.w
    }
}

/// Frequency of MIDI note `n`.
#[inline]
pub fn note_hz(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}

/// The pitch a key-tuned resonance aims at: the song root in octave `oct` (1..5, C1 = 32.7 Hz),
/// the played note, or `free` when it follows nothing.
pub fn follow_hz(mode: usize, oct: usize, free: f32, root: Option<u8>, note: Option<f32>) -> f32 {
    match (mode, root, note) {
        (1, Some(r), _) => note_hz(12.0 * (oct as f32 + 1.0) + r.min(11) as f32),
        (2, _, Some(n)) => note_hz(n),
        _ => free,
    }
}

/// Runs `x` through biquads in order.
#[inline]
pub fn chain(f: &mut [crate::dsp::shared::bands::Bq], x: f64) -> f64 {
    f.iter_mut().fold(x, |v, b| b.tick(v))
}

/// A seeded white-noise source that has a `Default` (the shared `Rng` has none).
#[derive(Clone, Copy, Debug)]
pub struct Noise(pub crate::dsp::shared::noise::Rng);

impl Default for Noise {
    fn default() -> Self {
        Noise(crate::dsp::shared::noise::Rng::new(0x1234_5678))
    }
}

impl Noise {
    pub fn new(seed: u32) -> Self {
        Noise(crate::dsp::shared::noise::Rng::new(seed))
    }
    #[inline]
    pub fn white(&mut self) -> f32 {
        self.0.white()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramps_and_lines() {
        let mut r = Ramp::default();
        r.set(1.0, 4);
        let v: Vec<f32> = (0..6).map(|_| r.next()).collect();
        assert_eq!(v, [0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
        let mut l = Line::default();
        l.alloc(64);
        for i in 0..100 {
            l.push(i as f32);
        }
        assert_eq!(l.at(0), 99.0);
        assert_eq!(l.at(10), 89.0);
        assert!((l.read(10.5) - 88.5).abs() < 1e-4);
        assert!(soft2(100.0) <= 2.0 && (soft2(0.001) - 0.001).abs() < 1e-6);
        assert!((follow_hz(1, 2, 0.0, Some(9), None) - 110.0).abs() < 0.01);
        assert!((follow_hz(2, 2, 0.0, None, Some(45.0)) - 110.0).abs() < 0.01);
        assert_eq!(follow_hz(0, 2, 77.0, Some(3), Some(50.0)), 77.0);
    }
}
