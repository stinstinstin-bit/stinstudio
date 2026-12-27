//! Pitch shifter for hearing yourself tuned while you rap: no fixed delay.
//!
//! [`crate::pitch::Psola`] needs one and a half periods of its lowest voice before it can play a
//! grain (15 ms down to 100 Hz, 25 ms down to 60 Hz), whoever sings. This one never waits. It
//! overlaps the same two-period grains, but starts each while its second half is still being sung:
//! a grain is only the input played a little later, and every sample it needs is there by the time
//! it plays. What is left is what changing the pitch costs by nature: raising it plays faster
//! than the voice comes in, so now and then a cycle is played twice, and lowering it leaves one
//! out. The delay therefore moves between nothing and one cycle of the note: half a cycle on
//! average (110 Hz: 4.5 ms, 220 Hz: 2.3 ms). Consonants, breaths and silence pass at once, so
//! the attack of a word is never late.
//!
//! Grains keep the formants (the throat), as PSOLA does. Cycles are matched on the input itself
//! (the newest cycle against the one before), so an estimate of the pitch that is some
//! milliseconds old, as in a slide, only has to be near.

use crate::dsp::{Biquad, FilterType};
use crate::pitch::MIN_HZ;

/// Grains sounding at once: two periods long, up to two octaves up.
const GRAINS: usize = 12;
/// Correlation of the newest cycle with the one before under which the sound is not a note.
const VOICED_CORR: f32 = 0.45;
/// Least delay of a grain (samples): the interpolation reads two ahead.
const LEAD: f64 = 2.0;
/// The window sum a grain gap is made up to: deep downward shifts keep their natural dips.
const MIN_WEIGHT: f32 = 0.35;

#[derive(Clone, Copy, Default)]
struct Grain {
    on: bool,
    /// centre in the output, half length, and the input position played at the centre
    ts: f64,
    half: f64,
    mark: f64,
    formant: f64,
}

pub struct LiveShift {
    inp: Vec<f32>,
    /// low-passed input, for matching cycles and finding their peaks
    low: Vec<f32>,
    lp1: Biquad,
    lp2: Biquad,
    n: i64,
    t_max: f64,
    grains: [Grain; GRAINS],
    /// the last grain of the note being sung
    last: Grain,
    singing: bool,
    /// centre of the current note's first grain: the voice itself plays until then
    first: f64,
    /// the measured cycle (samples), 0 when nothing is sung
    cycle: f64,
}

impl LiveShift {
    pub fn new(sr: f32) -> Self {
        let t_max = (sr / MIN_HZ) as f64 * 1.2;
        let len = (t_max as usize * 5).next_power_of_two();
        let lp = || {
            let mut f = Biquad::default();
            f.set(FilterType::Lowpass, sr, 900.0, 0.6, 0.0);
            f
        };
        LiveShift {
            inp: vec![0.0; len],
            low: vec![0.0; len],
            lp1: lp(),
            lp2: lp(),
            n: 0,
            t_max,
            grains: [Grain::default(); GRAINS],
            last: Grain::default(),
            singing: false,
            first: 0.0,
            cycle: 0.0,
        }
    }

    /// Back to the state right after `new`.
    pub fn clear(&mut self) {
        self.inp.fill(0.0);
        self.low.fill(0.0);
        self.lp1.reset();
        self.lp2.reset();
        self.n = 0;
        self.grains = [Grain::default(); GRAINS];
        self.singing = false;
        self.cycle = 0.0;
    }

    #[inline]
    fn at(buf: &[f32], i: i64) -> f32 {
        buf[i as usize & (buf.len() - 1)]
    }

    /// The input at a fractional position (cubic; a whole position is exact).
    #[inline]
    fn read(&self, t: f64) -> f32 {
        let i = t.floor();
        let f = (t - i) as f32;
        let i = i as i64;
        let b = Self::at(&self.inp, i);
        if f < 1e-4 {
            return b;
        }
        let (a, c, d) = (Self::at(&self.inp, i - 1), Self::at(&self.inp, i + 1), Self::at(&self.inp, i + 2));
        let (c1, c2) = (0.5 * (c - a), a - 2.5 * b + 2.0 * c - 0.5 * d);
        let c3 = 0.5 * (d - a) + 1.5 * (b - c);
        ((c3 * f + c2) * f + c1) * f + b
    }

    /// How alike the newest `len` samples and those `lag` earlier are (−1..1), every `step`th.
    fn alike(&self, lag: i64, len: i64, step: usize) -> f32 {
        let (mut ab, mut aa, mut bb) = (0f32, 1e-9f32, 1e-9f32);
        for k in (0..len).step_by(step) {
            let (a, b) = (Self::at(&self.low, self.n - k), Self::at(&self.low, self.n - k - lag));
            ab += a * b;
            aa += a * a;
            bb += b * b;
        }
        ab / (aa * bb).sqrt()
    }

    /// The cycle being sung now, near `seed`, and how sure that is.
    fn measure(&self, seed: f64) -> (f64, f32) {
        let len = (seed * 1.1) as i64;
        let (lo, hi) = ((seed * 0.84) as i64, (seed * 1.19) as i64 + 1);
        let step = ((seed / 60.0) as usize).clamp(1, 8);
        let score = |lag: i64, step| {
            let off = (lag as f64 / seed - 1.0).abs() as f32;
            self.alike(lag, len, step) - 0.12 * off
        };
        let mut best = (seed as i64, f32::MIN);
        for lag in (lo..=hi).step_by(step) {
            let s = score(lag, step);
            if s > best.1 {
                best = (lag, s);
            }
        }
        let c = best.0;
        best.1 = f32::MIN;
        for lag in c - step as i64..=c + step as i64 {
            let s = score(lag, 1.max(step / 2));
            if s > best.1 {
                best = (lag, s);
            }
        }
        let c = best.0;
        let f = |lag| self.alike(lag, len, 1);
        let (a, b, d) = (f(c - 1), f(c), f(c + 1));
        let den = a - 2.0 * b + d;
        let off = if den < -1e-9 { (0.5 * (a - d) / den).clamp(-0.5, 0.5) } else { 0.0 };
        (c as f64 + off as f64, b)
    }

    /// The strongest peak of the last full cycle.
    fn peak(&self, cycle: f64) -> f64 {
        let mut best = (0i64, f32::MIN);
        for k in 1..=cycle as i64 {
            let v = Self::at(&self.low, self.n - k);
            if v > best.1 {
                best = (k, v);
            }
        }
        (self.n - best.0) as f64
    }

    fn start(&mut self, g: Grain) {
        if let Some(slot) = self.grains.iter_mut().find(|s| !s.on) {
            *slot = g;
        }
        self.last = g;
    }

    /// Starts the next grain when its time has come.
    fn schedule(&mut self, period: f64, ratio: f64, formant: f64) {
        let now = self.n as f64;
        if !self.singing {
            if period < 8.0 {
                return;
            }
            let (t, sure) = self.measure(period.min(self.t_max / 1.2));
            if sure < VOICED_CORR {
                return;
            }
            // the first grain sits on a cycle's peak still to come and plays nearly in step with
            // the voice, so it takes over from the voice itself without a seam
            let lead = LEAD + t * (formant - 1.0).abs();
            let mut mark = self.peak(t);
            while mark + lead < now + t {
                mark += t;
            }
            self.cycle = t;
            self.singing = true;
            self.first = mark + lead;
            self.start(Grain { on: true, ts: self.first, half: t, mark, formant });
            return;
        }
        let hop = self.cycle / ratio;
        // (up to a sample early: grains fall between samples, and waiting would flatten the pitch)
        if now < self.last.ts + hop - self.cycle - 1.0 {
            return;
        }
        // follow the cycle; the detector's word counts when it says something else entirely
        let seed = if period >= 8.0 && !(0.75..1.33).contains(&(period / self.cycle)) { period } else { self.cycle };
        let (t, sure) = self.measure(seed.min(self.t_max / 1.2));
        if sure < VOICED_CORR {
            self.singing = false; // the last grain fades out, the voice itself in
            return;
        }
        self.cycle = t;
        let ts = (self.last.ts + t / ratio).max(now + t - 1.0);
        let least = LEAD + t * (formant - 1.0).abs();
        let mut mark = self.last.mark + t;
        // stay on the peaks: over a long note the marks may wander off them, a little at a time
        let e = (self.peak(t) - mark) / t;
        let e = e - e.round();
        if e.abs() > 0.1 {
            mark += e.signum() * 0.004 * t;
        }
        while ts - mark < least {
            mark -= t; // this cycle once more
        }
        while ts - mark > least + 1.02 * t {
            mark += t; // leave one out
        }
        self.start(Grain { on: true, ts, half: t, mark, formant });
    }

    /// One sample in, one out. `period`: the voice's cycle in samples (0 = not a note, passes as
    /// it is), `ratio` the pitch factor, `formant` the throat's (1 = keep).
    #[inline]
    pub fn process(&mut self, x: f32, period: f32, ratio: f32, formant: f32) -> f32 {
        let k = self.inp.len() - 1;
        self.inp[self.n as usize & k] = x;
        self.low[self.n as usize & k] = self.lp2.tick(self.lp1.tick(x));
        self.schedule(period as f64, ratio.clamp(0.25, 4.0) as f64, formant.clamp(0.5, 2.0) as f64);
        let now = self.n as f64;
        let (mut y, mut w) = (0f32, 0f32);
        for i in 0..GRAINS {
            let g = self.grains[i];
            if !g.on {
                continue;
            }
            let u = now - g.ts;
            if u >= g.half {
                self.grains[i].on = false;
            } else if u > -g.half {
                let win = 0.5 + 0.5 * (std::f64::consts::PI * u / g.half).cos() as f32;
                y += win * self.read(g.mark + u * g.formant);
                w += win;
            }
        }
        // the voice itself fills up what the first grain of a note has not reached yet, and what
        // the last one leaves
        let own = if !self.singing || now < self.first { (1.0 - w).max(0.0) } else { 0.0 };
        self.n += 1;
        (y + own * x) / (w + own).max(MIN_WEIGHT)
    }
}
