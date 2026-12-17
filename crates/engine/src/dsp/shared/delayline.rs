//! The shared fractional delay line: a power-of-two ring sized once (in `prepare`), read at any
//! delay with integer, linear or cubic (Hermite) interpolation. Every reverb tank, echo and
//! pitch shifter of the suite reads through it, so they all interpolate alike.
//!
//! Convention: read first, then [`DelayLine::push`] the new sample; a read at delay `d` then
//! returns the input of `d` samples ago (`d ≥ 1`; cubic reads need `d ≥ 2`, which the reads
//! clamp to).

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

/// Power-of-two ring with fractional reads. No allocation after [`DelayLine::new`].
#[derive(Clone, Debug)]
pub struct DelayLine {
    buf: Vec<f32>,
    mask: usize,
    w: usize,
}

impl Default for DelayLine {
    fn default() -> Self {
        DelayLine::empty()
    }
}

/// Cubic Hermite (Catmull–Rom) interpolation between `x0` and `x1` at `f` (0..1).
#[inline]
pub fn hermite(f: f32, xm1: f32, x0: f32, x1: f32, x2: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * f + c2) * f + c1) * f + x0
}

impl DelayLine {
    /// A line that can delay by up to `max_delay` samples (off the audio thread).
    pub fn new(max_delay: usize) -> Self {
        let n = (max_delay + 4).next_power_of_two();
        DelayLine { buf: vec![0.0; n], mask: n - 1, w: 0 }
    }

    /// A placeholder that holds nothing (before `prepare`).
    pub fn empty() -> Self {
        DelayLine { buf: vec![0.0; 4], mask: 3, w: 0 }
    }

    /// The longest delay a read can use (samples).
    #[inline]
    pub fn max_delay(&self) -> f32 {
        (self.buf.len() - 3) as f32
    }

    /// Memory held (samples).
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.len() <= 4
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.buf[self.w] = x;
        self.w = (self.w + 1) & self.mask;
    }

    /// The sample written `d` pushes ago (`d = 1`: the last one).
    #[inline]
    pub fn tap(&self, d: usize) -> f32 {
        self.buf[self.w.wrapping_sub(d) & self.mask]
    }

    /// Linear read at a fractional delay (clamped to 1..max).
    #[inline]
    pub fn read_lin(&self, d: f32) -> f32 {
        let d = d.clamp(1.0, self.max_delay());
        let di = d as usize;
        let f = d - di as f32;
        let a = self.tap(di);
        a + (self.tap(di + 1) - a) * f
    }

    /// Cubic Hermite read at a fractional delay (clamped to 2..max).
    #[inline]
    pub fn read_cubic(&self, d: f32) -> f32 {
        let d = d.clamp(2.0, self.max_delay());
        let di = d as usize;
        let f = d - di as f32;
        hermite(f, self.tap(di - 1), self.tap(di), self.tap(di + 1), self.tap(di + 2))
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_and_fractional_reads_land_where_asked() {
        let mut d = DelayLine::new(64);
        for i in 0..100 {
            d.push(i as f32);
        }
        // last pushed 99: a delay of 1 is 99, of 10 is 90
        assert_eq!(d.tap(1), 99.0);
        assert_eq!(d.tap(10), 90.0);
        assert!((d.read_lin(10.5) - 89.5).abs() < 1e-4);
        assert!((d.read_cubic(10.25) - 89.75).abs() < 1e-3);
        assert!(d.max_delay() >= 64.0);
    }
}
