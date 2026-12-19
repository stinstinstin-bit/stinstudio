//! The time engine: a rolling stereo buffer read back through a moving read head, so audio can be
//! stuttered, repeated, reversed, slowed (half and quarter speed), stopped and restarted like
//! tape, scratched, or varispeeded. Contour's Time mode and Time lane run on it; Build's Stutter
//! and Forge's Wear varispeed are meant to call it too.
//!
//! ```text
//! in ─ ring (absolute sample index, history since the last forget) ─ head at now − delay ─ out
//!                                            jump? keep the old trajectory running and crossfade (3 ms)
//! ```
//!
//! Every effect is a **delay generator**: something that says, per sample, how far behind the
//! live input the head reads ([`TimeFx::tick`] takes that delay in samples). A constant
//! [`LATENCY`] plays the input back unchanged, 2 samples late (the Hermite interpolator reads
//! around the position); a delay that grows by one sample per sample freezes the sound; grows by
//! two plays it backwards; grows by a half plays half speed; a sudden change is a jump, which
//! the head crossfades from the old trajectory (kept running at its old speed) to the new one
//! ([`XFADE_MS`], or [`XFADE_ATTACK_MS`] with attack protect so a jump onto a drum hit keeps its
//! attack). The buffer only holds what was heard since the last [`TimeFx::forget`]: reading
//! further back gives silence, never stale audio.
//!
//! Generators, all in beats (multiply by samples per beat):
//! - [`stutter`]: repeat the slice that started at the stutter's start; [`reverse`]: play each
//!   previous slice backwards.
//! - [`slow`]: half or quarter speed within a window that restarts on the grid.
//! - [`tape_stop`] / [`tape_start`]: speed ramps to a stop or up from one (linear or eased).
//! - [`Scratch`]: a velocity-driven head with inertia that snaps back to the grid on release.
//! - [`Varispeed`]: free speed around a centre delay, spliced back when it drifts out of range
//!   (Forge's Wear: wow, flutter and pitch drift; latency = the centre).
//!
//! Build's Stutter module maps onto [`BuildStutter::tick`] (slice, tape, reverse, half-time,
//! start beat, the song's beat and tempo). Memory is sized in `prepare`; nothing allocates while
//! processing.

use super::super::flush;

/// The head's own delay: a neutral delay of this many samples is the input, unchanged.
pub const LATENCY: usize = 2;
/// Jump crossfade, ms.
pub const XFADE_MS: f32 = 3.0;
/// Jump crossfade with attack protect, ms.
pub const XFADE_ATTACK_MS: f32 = 0.5;

/// The rolling buffer: stereo, power-of-two, addressed by absolute sample index.
#[derive(Default)]
pub struct TimeRing {
    buf: Vec<[f32; 2]>,
    mask: u64,
    /// samples written so far (the next write's index)
    abs: u64,
    /// the oldest index that holds audio heard since the last forget
    valid_from: u64,
    /// while frozen, writes are skipped and nothing at or after this index is read
    frozen_at: Option<u64>,
}

impl TimeRing {
    /// Sizes the buffer for `seconds` at `sr` (the only allocation).
    pub fn prepare(&mut self, seconds: f32, sr: f32) {
        let n = ((seconds.max(0.01) * sr.max(1.0)) as usize + 8).next_power_of_two();
        self.buf = vec![[0.0; 2]; n];
        self.mask = n as u64 - 1;
        self.abs = 0;
        self.valid_from = 0;
        self.frozen_at = None;
    }

    /// Samples the buffer holds.
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    /// Index the last written frame has (`now`).
    #[inline]
    pub fn now(&self) -> u64 {
        self.abs.saturating_sub(1)
    }

    #[inline]
    pub fn push(&mut self, x: [f32; 2]) {
        if self.buf.is_empty() {
            return;
        }
        if self.frozen_at.is_none() {
            self.buf[(self.abs & self.mask) as usize] = [flush(x[0]), flush(x[1])];
        }
        self.abs += 1;
    }

    /// Whether absolute position `pos` can be read (inside the history, not overwritten).
    #[inline]
    pub fn readable(&self, pos: f64) -> bool {
        let n = self.buf.len() as f64;
        let top = match self.frozen_at {
            Some(f) => f as f64 - 3.0,
            None => self.abs as f64 - 1.0 - LATENCY as f64,
        };
        n >= 8.0 && pos >= self.valid_from as f64 + 1.0 && pos <= top && pos >= self.abs as f64 - n + 3.0
    }

    /// 4-point Hermite read at absolute position `pos`; silence outside the history.
    #[inline]
    pub fn read(&self, pos: f64) -> [f32; 2] {
        if !self.readable(pos) {
            return [0.0; 2];
        }
        let i = pos.floor();
        let f = (pos - i) as f32;
        let i = i as u64;
        let m = self.mask;
        let at = |k: u64| self.buf[(k & m) as usize];
        let (xm1, x0, x1, x2) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let mut y = [0.0; 2];
        for c in 0..2 {
            y[c] = super::delayline::hermite(f, xm1[c], x0[c], x1[c], x2[c]);
        }
        y
    }

    /// Forget the history (transport jump, start, the end of a hold).
    pub fn forget(&mut self) {
        self.valid_from = self.abs;
        self.frozen_at = None;
    }

    /// Stop (or resume) writing: a held loop survives while time goes on. Resuming forgets.
    pub fn set_frozen(&mut self, on: bool) {
        match (on, self.frozen_at) {
            (true, None) => self.frozen_at = Some(self.abs),
            (false, Some(_)) => self.forget(),
            _ => {}
        }
    }

    pub fn frozen(&self) -> bool {
        self.frozen_at.is_some()
    }

    pub fn clear(&mut self) {
        self.buf.fill([0.0; 2]);
        self.abs = 0;
        self.valid_from = 0;
        self.frozen_at = None;
    }
}

/// The read head: follows the position it is given, crossfading over jumps.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimeHead {
    prev_pos: f64,
    prev_speed: f64,
    has_prev: bool,
    old_pos: f64,
    old_speed: f64,
    xf_left: f32,
    xf_len: f32,
}

impl TimeHead {
    /// Reads `ring` at `pos`. `xf` is the jump crossfade in samples (0 = hard jumps).
    #[inline]
    pub fn tick(&mut self, ring: &TimeRing, pos: f64, xf: f32) -> [f32; 2] {
        let expect = self.prev_pos + self.prev_speed;
        if self.has_prev && (pos - expect).abs() > 1.0 {
            if xf >= 1.0 {
                // a jump: the old trajectory keeps running while the new one fades in
                if self.xf_left <= 0.0 {
                    self.old_pos = expect;
                    self.old_speed = self.prev_speed;
                }
                self.xf_left = xf;
                self.xf_len = xf;
            }
            // after a jump the speed is unknown for one sample: assume normal play
            self.prev_speed = 1.0;
        } else if self.has_prev {
            self.prev_speed = pos - self.prev_pos;
        } else {
            self.prev_speed = 1.0;
        }
        self.prev_pos = pos;
        self.has_prev = true;
        let y = ring.read(pos);
        if self.xf_left > 0.0 {
            let w = self.xf_left / self.xf_len;
            let o = ring.read(self.old_pos);
            self.old_pos += self.old_speed;
            self.xf_left -= 1.0;
            [y[0] * (1.0 - w) + o[0] * w, y[1] * (1.0 - w) + o[1] * w]
        } else {
            y
        }
    }

    /// Whether a jump crossfade is running.
    pub fn fading(&self) -> bool {
        self.xf_left > 0.0
    }

    pub fn reset(&mut self) {
        *self = TimeHead::default();
    }
}

/// Ring plus head: the whole engine for one read position.
#[derive(Default)]
pub struct TimeFx {
    pub ring: TimeRing,
    head: TimeHead,
    xf: f32,
    xf_attack: f32,
    sr: f32,
    /// the delay the last frame read at, samples
    last_delay: f64,
}

impl TimeFx {
    /// Sizes the buffer for `seconds` of history at `sr` (off the audio thread).
    pub fn prepare(&mut self, sr: f32, seconds: f32) {
        self.sr = sr;
        self.ring.prepare(seconds, sr);
        self.xf = XFADE_MS * 0.001 * sr;
        self.xf_attack = XFADE_ATTACK_MS * 0.001 * sr;
        self.head.reset();
        self.last_delay = LATENCY as f64;
    }

    /// Longest delay that can be read, samples.
    pub fn max_delay(&self) -> f64 {
        self.ring.capacity() as f64 - 8.0
    }

    /// One frame: writes `x`, reads `delay` samples behind it (clamped to at least [`LATENCY`]).
    /// `attack_protect` shortens a jump's crossfade to 0.5 ms.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], delay: f64, attack_protect: bool) -> [f32; 2] {
        self.ring.push(x);
        let d = if delay.is_finite() { delay.clamp(LATENCY as f64, self.max_delay().max(LATENCY as f64)) } else { LATENCY as f64 };
        self.last_delay = d;
        let pos = self.ring.now() as f64 - d;
        let xf = if attack_protect { self.xf_attack } else { self.xf };
        self.head.tick(&self.ring, pos, xf)
    }

    /// The delay the last frame read at, samples.
    pub fn last_delay(&self) -> f64 {
        self.last_delay
    }

    pub fn fading(&self) -> bool {
        self.head.fading()
    }

    /// Forget the history (transport jump, start).
    pub fn forget(&mut self) {
        self.ring.forget();
    }

    /// Forget the history and recentre the head. Cheap (no buffer clear: reads before the
    /// forget point are silence), so it is safe on the audio thread.
    pub fn reset(&mut self) {
        self.ring.forget();
        self.head.reset();
        self.last_delay = LATENCY as f64;
    }
}

// ---------------------------------------------------------------- generators (beats)

/// Stutter: from the start (`local` beats since it), repeat the first `slice` beats. Delay,
/// beats.
#[inline]
pub fn stutter(local: f64, slice: f64) -> f64 {
    if slice <= 0.0 {
        return 0.0;
    }
    let l = local.max(0.0);
    l - l.rem_euclid(slice)
}

/// Reverse: each slice plays the slice before it backwards. Delay, beats.
#[inline]
pub fn reverse(local: f64, slice: f64) -> f64 {
    if slice <= 0.0 {
        return 0.0;
    }
    2.0 * local.max(0.0).rem_euclid(slice)
}

/// Slow: every `window` beats the head restarts at the live input and plays at 1/`div` speed
/// (2 = half, 4 = quarter). Delay, beats.
#[inline]
pub fn slow(local: f64, window: f64, div: f64) -> f64 {
    if window <= 0.0 || div <= 1.0 {
        return 0.0;
    }
    local.max(0.0).rem_euclid(window) * (1.0 - 1.0 / div)
}

/// Tape stop over `dur` beats: the speed falls from 1 to 0, linearly (`ease` 0) or easing in
/// (`ease` 1: slow start, a heavy reel). Returns (delay in beats, gain): after the stop the
/// sound is held silent.
#[inline]
pub fn tape_stop(local: f64, dur: f64, ease: f64) -> (f64, f32) {
    if dur <= 0.0 {
        return (0.0, 1.0);
    }
    let t = local.max(0.0);
    let u = (t / dur).min(1.0);
    let e = ease.clamp(0.0, 1.0);
    // speed s(u) = 1 − ((1 − e)·u + e·u²); position = ∫ s dt
    let pos_at = |u: f64| dur * (u - (1.0 - e) * u * u / 2.0 - e * u * u * u / 3.0);
    let pos = pos_at(u);
    let delay = t - pos;
    let gain = if u >= 1.0 { 0.0 } else { (1.0 - u * u * u).clamp(0.0, 1.0) as f32 };
    (delay, gain)
}

/// Tape start over `dur` beats: from a stop up to speed 1, linearly. Delay, beats (it settles
/// at `dur / 2` behind the input; a later jump back to the live input is crossfaded).
#[inline]
pub fn tape_start(local: f64, dur: f64) -> (f64, f32) {
    if dur <= 0.0 {
        return (0.0, 1.0);
    }
    let t = local.max(0.0);
    let u = (t / dur).min(1.0);
    let pos = dur * u * u / 2.0 + (t - dur).max(0.0);
    let gain = (u * 4.0).min(1.0) as f32;
    (t - pos, gain)
}

// ---------------------------------------------------------------- stateful heads

/// A scratch head: while held it moves at a target speed (−2..2; 1 = forward at normal speed,
/// 0 = stopped, negative = backwards) with inertia; released, it jumps back onto the live grid
/// (the head's crossfade makes that a 3 ms glide).
#[derive(Clone, Copy, Debug)]
pub struct Scratch {
    delay: f64,
    vel: f64,
    k: f64,
}

impl Default for Scratch {
    fn default() -> Self {
        Scratch { delay: LATENCY as f64, vel: 1.0, k: 1.0 }
    }
}

impl Scratch {
    /// `inertia_ms`: how long the platter takes to follow the hand.
    pub fn set(&mut self, inertia_ms: f32, sr: f32) {
        self.k = 1.0 - (-1.0 / (inertia_ms.max(0.1) as f64 * 0.001 * sr as f64)).exp();
    }

    /// One sample: `held` the target speed while the pad is held, `None` once released.
    /// Returns the delay, samples (clamped to `max`).
    #[inline]
    pub fn next(&mut self, held: Option<f32>, max: f64) -> f64 {
        match held {
            Some(v) => {
                self.vel += (v.clamp(-2.0, 2.0) as f64 - self.vel) * self.k;
                self.delay = (self.delay + 1.0 - self.vel).clamp(LATENCY as f64, max.max(LATENCY as f64));
            }
            None => {
                self.vel = 1.0;
                self.delay = LATENCY as f64;
            }
        }
        self.delay
    }

    pub fn reset(&mut self) {
        self.delay = LATENCY as f64;
        self.vel = 1.0;
    }
}

/// Free speed around a centre delay (samples): the delay drifts by `1 − speed` per sample and is
/// spliced back to the centre (crossfaded by the head) when it leaves `centre ± range`. Speeds
/// that average 1 (wow, flutter) never splice. Latency = the centre.
#[derive(Clone, Copy, Debug, Default)]
pub struct Varispeed {
    pub centre: f64,
    pub range: f64,
    delay: f64,
}

impl Varispeed {
    pub fn new(centre: f64, range: f64) -> Self {
        let c = centre.max(LATENCY as f64 + 1.0);
        Varispeed { centre: c, range: range.max(1.0).min(c - LATENCY as f64), delay: c }
    }

    /// One sample at `speed` (1 = unchanged): the delay to read at, samples.
    #[inline]
    pub fn next(&mut self, speed: f32) -> f64 {
        let s = if speed.is_finite() { speed.clamp(0.0, 4.0) as f64 } else { 1.0 };
        self.delay += 1.0 - s;
        if (self.delay - self.centre).abs() > self.range {
            self.delay = self.centre;
        }
        self.delay
    }

    pub fn reset(&mut self) {
        self.delay = self.centre;
    }
}

/// Build's Stutter module on the time engine: per frame, its targets (see `build::hooks`)
/// become a delay and a gain.
#[derive(Default)]
pub struct BuildStutter {
    pub fx: TimeFx,
    tape_delay: f64,
}

impl BuildStutter {
    /// Off the audio thread: 4 s of history (a 1/4-note slice at 40 bpm with room to spare).
    pub fn prepare(&mut self, sr: f32) {
        self.fx.prepare(sr, 4.0);
        self.tape_delay = 0.0;
    }

    /// One frame. `slice` beats (0 = no stutter), `tape` 0..1 through a stop, `rev` plays every
    /// second slice backwards, `half` = inside the half-time bar, `from` the stutter's start
    /// beat, `beat` and `bpm` the song's.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, x: [f32; 2], slice: f64, tape: f32, rev: bool, half: bool, from: f64, beat: f64, bpm: f64) -> [f32; 2] {
        let spb = 60.0 / bpm.max(1.0) * self.fx.sr as f64;
        let local = (beat - from).max(0.0);
        let mut d = 0.0;
        if slice > 0.0 {
            let k = (local / slice).floor() as i64;
            d = if rev && k % 2 == 1 { reverse(local, slice) } else { stutter(local, slice) };
        } else if half {
            d = slow(beat.rem_euclid(4.0), 4.0, 2.0);
        }
        // the tape stop slows the read head: the delay grows by the speed lost
        let t = tape.clamp(0.0, 1.0) as f64;
        self.tape_delay = if t > 0.0 { self.tape_delay + t } else { 0.0 };
        let g = (1.0 - t * t * t) as f32;
        let y = self.fx.tick(x, LATENCY as f64 + d * spb + self.tape_delay, false);
        [y[0] * g, y[1] * g]
    }

    pub fn reset(&mut self) {
        self.fx.reset();
        self.tape_delay = 0.0;
    }

    pub fn latency_samples(&self) -> usize {
        LATENCY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(n: usize) -> Vec<f32> {
        (0..n).map(|i| ((i * 37) % 1000) as f32 / 1000.0 - 0.5).collect()
    }

    #[test]
    fn neutral_delay_is_the_input_two_samples_late() {
        let mut t = TimeFx::default();
        t.prepare(48_000.0, 1.0);
        let x = ramp(5000);
        for i in 0..x.len() {
            let y = t.tick([x[i], -x[i]], LATENCY as f64, false);
            // the first frame after a forget has no sample before it to interpolate from
            let want = if i > LATENCY { x[i - LATENCY] } else { y[0] };
            assert!((y[0] - want).abs() < 1e-6 && (y[1] + want).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn stutter_repeats_the_first_slice_and_reverse_runs_backwards() {
        assert_eq!(stutter(0.3, 0.25), 0.25);
        assert_eq!(stutter(0.1, 0.25), 0.0);
        assert!((reverse(0.3, 0.25) - 0.1).abs() < 1e-12);
        assert!((slow(1.5, 1.0, 2.0) - 0.25).abs() < 1e-12);
        let (d, g) = tape_stop(2.0, 1.0, 0.0);
        assert!((d - 1.5).abs() < 1e-12 && g == 0.0);
        let (d, _) = tape_start(1.0, 1.0);
        assert!((d - 0.5).abs() < 1e-12);
        // a stutter at sample level: after the first slice the input's start comes again
        let sr = 48_000.0;
        let mut t = TimeFx::default();
        t.prepare(sr, 1.0);
        let x = ramp(2000);
        let slice = 500.0;
        let mut out = vec![0.0; 2000];
        for i in 0..2000 {
            let d = stutter(i as f64, slice);
            out[i] = t.tick([x[i], x[i]], LATENCY as f64 + d, false)[0];
        }
        // well past the crossfade, the second repeat equals the first pass (2 samples late)
        for i in 1300..1400 {
            assert!((out[i] - x[i - 1000 - LATENCY]).abs() < 1e-6);
        }
    }

    #[test]
    fn scratch_returns_to_the_grid_within_3_ms() {
        let sr = 48_000.0;
        let mut t = TimeFx::default();
        t.prepare(sr, 2.0);
        let mut s = Scratch::default();
        s.set(20.0, sr);
        let x: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
        let mut last = 0.0;
        for i in 0..20_000 {
            let held = if i < 10_000 { Some(-1.0) } else { None };
            let d = s.next(held, t.max_delay());
            let y = t.tick([x[i], x[i]], d, false);
            if i == 10_000 + (0.003 * sr) as usize {
                last = (y[0] - x[i - LATENCY]).abs();
            }
        }
        assert!(last < 1e-6, "{last}");
    }

    #[test]
    fn varispeed_wobble_never_splices_and_jumps_crossfade() {
        let sr = 48_000.0;
        let mut v = Varispeed::new(480.0, 400.0);
        let mut max_dev = 0.0f64;
        for i in 0..96_000 {
            let s = 1.0 + 0.01 * (i as f32 * std::f32::consts::TAU * 0.5 / sr).sin();
            let d = v.next(s);
            max_dev = max_dev.max((d - 480.0).abs());
        }
        assert!(max_dev < 400.0 && max_dev > 10.0, "{max_dev}");
        // a jump on a sine is smoothed: no sample-to-sample step larger than the sine's own
        let mut t = TimeFx::default();
        t.prepare(sr, 1.0);
        let mut prev = 0.0f32;
        let mut worst = 0.0f32;
        for i in 0..4800 {
            let x = (i as f32 * std::f32::consts::TAU * 200.0 / sr).sin();
            let d = if i < 2400 { LATENCY as f64 } else { 1000.0 };
            let y = t.tick([x, x], d, false)[0];
            if i > 10 {
                worst = worst.max((y - prev).abs());
            }
            prev = y;
        }
        assert!(worst < 0.05, "{worst}");
    }
}
