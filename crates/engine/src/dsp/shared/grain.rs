//! The shared grain engine: a fixed pool of grains reading any source, for every granular
//! sound of the suite (Vertex's Granular oscillator today; Grove's grain layers and Chop's
//! Texture can use the same engine later, so grains sound alike everywhere).
//!
//! A [`GrainPool`] spawns grains at a density (grains per second), each a window-shaped read
//! of the source starting near a scan position (plus a random spray), at a pitch (plus a random
//! spread), panned across a stereo width, playing forward, backward or either at random. The
//! source is anything that implements [`GrainSource`] (a recording, a wavetable's frames).
//!
//! Real-time rules: the pool is a fixed array (no allocation after it is made); spawning is
//! deterministic for a given seed and sample clock, so the same settings render the same
//! samples whatever the block size; the number of live grains is capped (`max`), the oldest
//! grain making way when the pool is full.

/// The most grains a pool holds.
pub const MAX_GRAINS: usize = 256;

/// What grains read: `len` samples, read at any fractional position (cubic or better is the
/// source's choice). `inc` is the grain's read speed (source samples per output sample), for a
/// source that band-limits itself (a mip-mapped table).
pub trait GrainSource {
    fn len(&self) -> f64;
    fn is_empty(&self) -> bool {
        self.len() <= 0.0
    }
    fn read(&self, pos: f64, inc: f32) -> f32;
}

/// Grain window shapes.
pub mod window {
    pub const HANN: u8 = 0;
    pub const GAUSS: u8 = 1;
    pub const TRIANGLE: u8 = 2;
    pub const TUKEY: u8 = 3;
    pub const DECAY: u8 = 4;
}

/// Grain directions.
pub mod dir {
    pub const FORWARD: u8 = 0;
    pub const REVERSE: u8 = 1;
    pub const RANDOM: u8 = 2;
}

/// The window's level at `x` (0..1 through the grain).
#[inline]
pub fn window_at(shape: u8, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    match shape {
        window::GAUSS => {
            let d = (x - 0.5) * 6.0;
            (-0.5 * d * d).exp()
        }
        window::TRIANGLE => 1.0 - (2.0 * x - 1.0).abs(),
        window::TUKEY => {
            let e = 0.25;
            if x < e {
                0.5 - 0.5 * (std::f32::consts::PI * x / e).cos()
            } else if x > 1.0 - e {
                0.5 - 0.5 * (std::f32::consts::PI * (1.0 - x) / e).cos()
            } else {
                1.0
            }
        }
        window::DECAY => {
            // a 2 ms-ish attack then an exponential fall
            let a = (x * 40.0).min(1.0);
            a * (-5.0 * x).exp()
        }
        _ => 0.5 - 0.5 * (std::f32::consts::TAU * x).cos(),
    }
}

/// The settings for one stretch of time.
#[derive(Clone, Copy, Debug)]
pub struct GrainParams {
    /// Grains per second.
    pub density: f32,
    /// Grain length (samples of output).
    pub size: f32,
    /// Scan position 0..1 through the source.
    pub position: f32,
    /// Random position spread 0..1 (of the source).
    pub spray: f32,
    /// Read speed (source samples per output sample) at the grain's centre pitch.
    pub speed: f32,
    /// Random pitch spread (± semitones).
    pub pitch_spread: f32,
    /// Stereo spread 0..1.
    pub width: f32,
    pub window: u8,
    pub dir: u8,
    /// Live grains allowed (≤ [`MAX_GRAINS`]).
    pub max: usize,
    /// The output sample rate.
    pub sr: f32,
}

impl Default for GrainParams {
    fn default() -> Self {
        GrainParams {
            density: 40.0,
            size: 4800.0,
            position: 0.5,
            spray: 0.05,
            speed: 1.0,
            pitch_spread: 0.0,
            width: 0.5,
            window: window::HANN,
            dir: dir::FORWARD,
            max: 64,
            sr: 48_000.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Grain {
    on: bool,
    pos: f64,
    inc: f32,
    age: f32,
    len: f32,
    gl: f32,
    gr: f32,
    born: u64,
}

/// A pool of grains.
#[derive(Clone, Debug)]
pub struct GrainPool {
    grains: [Grain; MAX_GRAINS],
    /// Samples until the next spawn.
    wait: f32,
    rng: u32,
    clock: u64,
    /// One past the highest slot ever filled since the last reset: slots above it are all off,
    /// so `tick` and `live` stop there (the same grains summed in the same order, only faster).
    hi: usize,
    /// Pitch steps (Grove): when non-zero, each grain's random pitch offset snaps to the nearest
    /// interval whose pitch class (semitones mod 12) has its bit set (bit 0 = unison).
    steps: u16,
    /// Ring mode (Grove's Audio in): positions wrap modulo the source length, so grains may
    /// read across the end of a circular recording.
    ring: bool,
}

impl Default for GrainPool {
    fn default() -> Self {
        GrainPool { grains: [Grain::default(); MAX_GRAINS], wait: 0.0, rng: 0x6A41_5EED, clock: 0, hi: 0, steps: 0, ring: false }
    }
}

impl GrainPool {
    /// Empties the pool and restarts its random sequence from `seed` (a new note).
    pub fn reset(&mut self, seed: u32) {
        for g in self.grains[..self.hi].iter_mut() {
            g.on = false;
        }
        self.hi = 0;
        self.wait = 0.0;
        self.rng = seed | 1;
        self.clock = 0;
    }

    #[inline]
    fn rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Live grains (meters, tests).
    pub fn live(&self) -> usize {
        self.grains[..self.hi].iter().filter(|g| g.on).count()
    }

    /// Pitch steps for the random pitch spread: a pitch-class mask (bit k = k semitones above
    /// unison, octaves repeat), 0 for a continuous spread (the default).
    pub fn set_pitch_steps(&mut self, mask: u16) {
        self.steps = mask & 0x0FFF;
    }

    /// Ring mode: read positions wrap modulo the source length (a circular recording whose
    /// write head the caller keeps ahead of the grains). Off by default.
    pub fn set_ring(&mut self, on: bool) {
        self.ring = on;
    }

    /// `semis` snapped to the nearest allowed interval of `mask` (ties go down).
    fn snap_steps(semis: f32, mask: u16) -> f32 {
        let c = semis.round() as i32;
        let mut best = c;
        let mut best_dist = f32::INFINITY;
        for k in (c - 12)..=(c + 12) {
            let dist = (k as f32 - semis).abs();
            if mask & (1 << k.rem_euclid(12)) != 0 && dist < best_dist {
                best = k;
                best_dist = dist;
            }
        }
        best as f32
    }

    fn spawn<S: GrainSource>(&mut self, p: &GrainParams, src: &S) {
        let len = src.len().max(1.0);
        let r1 = self.rand();
        let r2 = self.rand();
        let r3 = self.rand();
        let r4 = self.rand();
        let at = p.position + (r1 - 0.5) * p.spray;
        // a ring wraps round its end; anything else stops at its ends
        let at = if self.ring { at.rem_euclid(1.0) } else { at.clamp(0.0, 1.0) };
        let pos = (at as f64) * (len - 1.0);
        let mut semis = (r2 * 2.0 - 1.0) * p.pitch_spread;
        if self.steps != 0 {
            semis = Self::snap_steps(semis, self.steps);
        }
        let mut inc = p.speed * (semis / 12.0).exp2();
        let reverse = match p.dir {
            dir::REVERSE => true,
            dir::RANDOM => r3 < 0.5,
            _ => false,
        };
        if reverse {
            inc = -inc;
        }
        let pan = (r4 * 2.0 - 1.0) * p.width.clamp(0.0, 1.0);
        let g = Grain {
            on: true,
            pos,
            inc,
            age: 0.0,
            len: p.size.max(16.0),
            gl: (1.0 - pan).min(1.0),
            gr: (1.0 + pan).min(1.0),
            born: self.clock,
        };
        let live = self.live();
        let slot = if live >= p.max.clamp(1, MAX_GRAINS) {
            // the oldest live grain makes way
            self.grains[..self.hi].iter().enumerate().filter(|(_, g)| g.on).min_by_key(|(_, g)| g.born).map(|(i, _)| i)
        } else {
            self.grains.iter().position(|g| !g.on)
        };
        if let Some(i) = slot {
            self.grains[i] = g;
            self.hi = self.hi.max(i + 1);
        }
    }

    /// One stereo output sample.
    #[inline]
    pub fn tick<S: GrainSource>(&mut self, p: &GrainParams, src: &S) -> (f32, f32) {
        self.wait -= 1.0;
        if self.wait <= 0.0 {
            self.spawn(p, src);
            let jitter = 0.75 + 0.5 * self.rand();
            self.wait += jitter * p.sr / p.density.max(0.1);
        }
        self.clock += 1;
        let len = src.len();
        let mut l = 0.0;
        let mut r = 0.0;
        let ring = self.ring;
        for g in self.grains[..self.hi].iter_mut() {
            if !g.on {
                continue;
            }
            let w = window_at(p.window, g.age / g.len);
            if ring && len > 0.0 && (g.pos < 0.0 || g.pos >= len) {
                g.pos = g.pos.rem_euclid(len);
            }
            let y = if g.pos >= 0.0 && g.pos < len { src.read(g.pos, g.inc.abs()) } else { 0.0 };
            l += y * w * g.gl;
            r += y * w * g.gr;
            g.pos += g.inc as f64;
            g.age += 1.0;
            if g.age >= g.len {
                g.on = false;
            }
        }
        // overlapping grains add up: scale by the expected overlap so density changes keep the
        // level (√ for uncorrelated grains)
        let overlap = (p.density * p.size / p.sr).max(1.0);
        let k = 1.0 / overlap.sqrt();
        (l * k, r * k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sine(f64);
    impl GrainSource for Sine {
        fn len(&self) -> f64 {
            self.0
        }
        fn read(&self, pos: f64, _inc: f32) -> f32 {
            ((pos * 0.05).sin()) as f32
        }
    }

    #[test]
    fn windows_start_and_end_at_zero() {
        for w in 0..5u8 {
            assert!(window_at(w, 0.0) < 0.03, "{w}");
            assert!(window_at(w, 1.0) < 0.03, "{w}");
            assert!(window_at(w, 0.5) > 0.05 || w == window::DECAY, "{w}");
        }
    }

    #[test]
    fn the_pool_is_deterministic_and_bounded() {
        let src = Sine(48_000.0);
        let p = GrainParams { density: 200.0, size: 2400.0, spray: 0.5, pitch_spread: 7.0, max: 128, ..Default::default() };
        let run = || {
            let mut g = GrainPool::default();
            g.reset(7);
            let mut out = vec![];
            let mut most = 0;
            for _ in 0..48_000 {
                let (l, r) = g.tick(&p, &src);
                out.push(l + r);
                most = most.max(g.live());
            }
            (out, most)
        };
        let (a, most) = run();
        let (b, _) = run();
        assert_eq!(a, b);
        assert!(most <= 128 && most > 4, "{most}");
        assert!(a.iter().all(|x| x.is_finite() && x.abs() < 8.0));
    }

    #[test]
    fn pitch_steps_snap_to_the_mask() {
        let fifths = 0b1000_0001u16;
        assert_eq!(GrainPool::snap_steps(5.0, fifths), 7.0);
        assert_eq!(GrainPool::snap_steps(-4.0, fifths), -5.0);
        assert_eq!(GrainPool::snap_steps(2.0, fifths), 0.0);
        assert_eq!(GrainPool::snap_steps(11.0, 1), 12.0);
        let major = crate::pitch::scale_mask(1);
        for s in -24..=24 {
            let v = GrainPool::snap_steps(s as f32 + 0.3, major) as i32;
            assert!(major & (1 << v.rem_euclid(12)) != 0, "{s} -> {v}");
        }
    }

    #[test]
    fn ring_mode_reads_across_the_end() {
        let src = Sine(1000.0);
        let p = GrainParams { density: 100.0, size: 800.0, position: 0.99, spray: 0.0, max: 8, ..Default::default() };
        let mut g = GrainPool::default();
        g.reset(3);
        g.set_ring(true);
        let tail: f32 = (0..2000).map(|_| g.tick(&p, &src).0.abs()).skip(400).sum();
        assert!(tail > 1.0, "{tail}");
    }
}
