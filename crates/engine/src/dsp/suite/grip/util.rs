//! Small parts: a fixed delay line, a per-sample linear ramp between control blocks, and the
//! control-block size.

/// Base-rate samples per control block: smoothed rows, coefficients and ramps are refreshed on
/// this grid, counted from `reset`, so output never depends on the host's block size.
pub const CTRL: usize = 32;

/// A fixed-capacity delay line (power of two), integer delays.
#[derive(Clone, Debug, Default)]
pub struct Delay {
    buf: Vec<f32>,
    mask: usize,
    w: usize,
}

impl Delay {
    /// Room for at least `len` samples of delay (off the audio thread).
    pub fn alloc(&mut self, len: usize) {
        let size = (len + 2).next_power_of_two();
        self.buf = vec![0.0; size];
        self.mask = size - 1;
        self.w = 0;
    }
    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
    }
    /// Pushes `x` and returns the sample pushed `d` pushes before it (`d` = 0: `x` itself).
    #[inline]
    pub fn tick(&mut self, x: f32, d: usize) -> f32 {
        if self.buf.is_empty() {
            return x;
        }
        self.w = (self.w + 1) & self.mask;
        self.buf[self.w] = x;
        self.buf[self.w.wrapping_sub(d.min(self.mask)) & self.mask]
    }
}

/// A value moving linearly to a new target across a control block.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ramp {
    pub v: f32,
    step: f32,
    left: usize,
    target: f32,
}

impl Ramp {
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
