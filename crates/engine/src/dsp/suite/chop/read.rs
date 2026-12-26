//! Reading the recording: interpolated frames (Eco linear, Quality cubic, Best 8-point
//! windowed sinc), and the two grain readers built on it: buffer PSOLA (pitch and formant apart,
//! time kept or stretched; no latency, since the whole recording is at hand) and the Texture
//! stretch (overlapping jittered grains).

use crate::dsp::flush;
use crate::sources::Audio;
use wave_audio_file::PAD_LEAD;

/// Phases of the sinc table.
const SINC_PHASES: usize = 256;

/// The 8-tap Lanczos (a = 4) table for the Best quality, made in `prepare`.
pub struct Sinc {
    t: Vec<[f32; 8]>,
}

impl Sinc {
    pub fn new() -> Self {
        let lanczos = |x: f64| {
            if x.abs() < 1e-9 {
                1.0
            } else if x.abs() >= 4.0 {
                0.0
            } else {
                let px = std::f64::consts::PI * x;
                4.0 * px.sin() * (px / 4.0).sin() / (px * px)
            }
        };
        let t = (0..=SINC_PHASES)
            .map(|p| {
                let f = p as f64 / SINC_PHASES as f64;
                let mut row = [0f32; 8];
                let mut sum = 0.0;
                for (k, r) in row.iter_mut().enumerate() {
                    let w = lanczos(k as f64 - 3.0 - f);
                    *r = w as f32;
                    sum += w;
                }
                row.iter_mut().for_each(|r| *r = (*r as f64 / sum) as f32);
                row
            })
            .collect();
        Sinc { t }
    }
}

impl Sinc {
    /// The 8 tap weights (frames −3..+4 around the one before `pos`) for a fraction `f` 0..1.
    #[inline]
    pub fn row(&self, f: f32) -> [f32; 8] {
        let p = f.clamp(0.0, 1.0) * SINC_PHASES as f32;
        let pi = (p as usize).min(SINC_PHASES - 1);
        let pf = p - pi as f32;
        let (ra, rb) = (&self.t[pi], &self.t[pi + 1]);
        let mut w = [0f32; 8];
        for (k, x) in w.iter_mut().enumerate() {
            *x = ra[k] + (rb[k] - ra[k]) * pf;
        }
        w
    }
}

impl Default for Sinc {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
pub fn frame(a: &Audio, i: i64) -> [f32; 2] {
    if i < 0 || i >= a.frames as i64 {
        return [0.0; 2];
    }
    let k = 2 * (PAD_LEAD + i as usize);
    [a.data[k], a.data[k + 1]]
}

/// The recording at fractional frame `pos`: `q` 0 linear, 1 cubic (Catmull-Rom), 2 sinc.
#[inline]
pub fn read(a: &Audio, pos: f64, q: u8, sinc: &Sinc) -> [f32; 2] {
    if !pos.is_finite() {
        return [0.0; 2];
    }
    let i = pos.floor();
    let f = (pos - i) as f32;
    let i = i as i64;
    match q {
        0 => {
            let (x0, x1) = (frame(a, i), frame(a, i + 1));
            [x0[0] + (x1[0] - x0[0]) * f, x0[1] + (x1[1] - x0[1]) * f]
        }
        1 => {
            let (xm, x0, x1, x2) = (frame(a, i - 1), frame(a, i), frame(a, i + 1), frame(a, i + 2));
            let c = |m: f32, a0: f32, a1: f32, a2: f32| {
                let c1 = 0.5 * (a1 - m);
                let c2 = m - 2.5 * a0 + 2.0 * a1 - 0.5 * a2;
                let c3 = 0.5 * (a2 - m) + 1.5 * (a0 - a1);
                ((c3 * f + c2) * f + c1) * f + a0
            };
            [c(xm[0], x0[0], x1[0], x2[0]), c(xm[1], x0[1], x1[1], x2[1])]
        }
        _ => {
            let p = f * SINC_PHASES as f32;
            let pi = (p as usize).min(SINC_PHASES - 1);
            let pf = p - pi as f32;
            let (ra, rb) = (&sinc.t[pi], &sinc.t[pi + 1]);
            let mut o = [0f32; 2];
            for k in 0..8 {
                let w = ra[k] + (rb[k] - ra[k]) * pf;
                let x = frame(a, i - 3 + k as i64);
                o[0] += w * x[0];
                o[1] += w * x[1];
            }
            o
        }
    }
}

#[inline]
fn hann(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    0.5 - 0.5 * (std::f32::consts::TAU * u).cos()
}

/// Accumulator length for grains of up to `max_len` output samples.
fn acc_len(max_len: f32) -> usize {
    ((max_len.max(16.0) as usize) * 2 + 8).next_power_of_two()
}

/// Longest PSOLA period, seconds (60 Hz, the pitch detector's floor).
pub const MAX_PERIOD_S: f64 = 1.0 / 55.0;
/// Shortest PSOLA period, seconds.
pub const MIN_PERIOD_S: f64 = 0.0012;
/// The period used where the recording has no marks (unvoiced, or none analysed).
pub const DEFAULT_PERIOD_S: f64 = 0.005;

/// Buffer TD-PSOLA. Each grain is two local periods of the recording centred on the analysis
/// mark nearest to where the voice is in the recording, Hann-windowed, read `q` frames per
/// output sample (the formant factor) and placed one period / pitch ratio after the previous
/// grain. Grains are placed ahead of time into an accumulator, so the output starts at once.
pub struct Grains {
    acc: Vec<[f32; 2]>,
    mask: usize,
    /// Output time of the next grain's centre, and now (voice-local output samples).
    next: f64,
    t: u64,
}

impl Grains {
    /// Sized for output rate `sr` (the only allocation).
    pub fn new(sr: f32) -> Self {
        let n = acc_len((MAX_PERIOD_S * sr as f64 * 2.0) as f32 * 1.05);
        Grains { acc: vec![[0.0; 2]; n], mask: n - 1, next: 0.0, t: 0 }
    }

    pub fn reset(&mut self) {
        self.acc.iter_mut().for_each(|x| *x = [0.0; 2]);
        self.next = 0.0;
        self.t = 0;
    }

    /// One output sample. `pos` is where the voice is in the recording now (frames) and `adv`
    /// how far it moves per output sample; `rho` the pitch ratio, `fr` the formant ratio
    /// (both against the recording), `lo..hi` the frames it may read.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn tick(
        &mut self,
        a: &Audio,
        marks: &[f64],
        pos: f64,
        adv: f64,
        rho: f32,
        fr: f32,
        q: u8,
        sinc: &Sinc,
        sr: f32,
        lo: f64,
        hi: f64,
    ) -> [f32; 2] {
        let now = self.t as f64;
        let ssr = a.sr as f64;
        let out_per_src = sr as f64 / ssr;
        let rho = rho.clamp(0.125, 8.0) as f64;
        let fr = fr.clamp(0.25, 4.0) as f64;
        let max_half = (MAX_PERIOD_S * sr as f64).min((self.mask / 2) as f64 - 2.0);
        for _ in 0..64 {
            let pa = pos + (self.next - now) * adv;
            let (mark, per) = nearest_mark(marks, pa, ssr);
            let half = (per * out_per_src).clamp(2.0, max_half);
            if self.next - half > now {
                break;
            }
            let ts = self.next;
            let k0 = (ts - half).ceil().max(now) as i64;
            let k1 = (ts + half).floor() as i64;
            let norm = (1.0 / rho) as f32;
            let step = fr / out_per_src;
            for k in k0..=k1 {
                let u = ((k as f64 - (ts - half)) / (2.0 * half)) as f32;
                let src = mark + (k as f64 - ts) * step;
                if src < lo || src >= hi {
                    continue;
                }
                let x = read(a, src, q, sinc);
                let w = hann(u) * norm;
                let s = &mut self.acc[k as usize & self.mask];
                s[0] += x[0] * w;
                s[1] += x[1] * w;
            }
            self.next += half / rho;
        }
        let i = self.t as usize & self.mask;
        let y = self.acc[i];
        self.acc[i] = [0.0; 2];
        self.t += 1;
        [flush(y[0]), flush(y[1])]
    }
}

/// The analysis mark nearest to frame `pa` and the local period (frames). Without marks near
/// it: `pa` itself and the default period.
#[inline]
pub fn nearest_mark(marks: &[f64], pa: f64, ssr: f64) -> (f64, f64) {
    let def = DEFAULT_PERIOD_S * ssr;
    if marks.len() < 2 {
        return (pa, def);
    }
    let i = marks.partition_point(|&m| m < pa);
    let k = if i == 0 {
        0
    } else if i >= marks.len() {
        marks.len() - 1
    } else if pa - marks[i - 1] <= marks[i] - pa {
        i - 1
    } else {
        i
    };
    let per = if k + 1 < marks.len() { marks[k + 1] - marks[k] } else { marks[k] - marks[k - 1] };
    if per > MAX_PERIOD_S * ssr * 1.01 || (pa - marks[k]).abs() > per * 1.5 {
        return (pa, def);
    }
    (marks[k], per.max(MIN_PERIOD_S * ssr))
}

/// Texture stretch: grains of 100 ms every 25 ms, each anchored where the loop is in the
/// recording (plus a seeded jitter of up to 10 ms) and read at the pitch ratio.
pub struct Texture {
    acc: Vec<[f32; 2]>,
    mask: usize,
    hop: f64,
    next: f64,
    t: u64,
    rng: u32,
}

pub const TEXTURE_HOP_S: f64 = 0.025;

impl Texture {
    pub fn new(sr: f32) -> Self {
        let hop = TEXTURE_HOP_S * sr as f64;
        let n = acc_len((hop * 4.0) as f32 + 4.0);
        Texture { acc: vec![[0.0; 2]; n], mask: n - 1, hop, next: 0.0, t: 0, rng: 0x1234_5678 }
    }

    pub fn reset(&mut self) {
        self.acc.iter_mut().for_each(|x| *x = [0.0; 2]);
        self.next = 0.0;
        self.t = 0;
        self.rng = 0x1234_5678;
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn tick(&mut self, a: &Audio, pos: f64, rho: f32, q: u8, sinc: &Sinc, sr: f32, lo: f64, hi: f64) -> [f32; 2] {
        let now = self.t as f64;
        if self.next <= now {
            let len = 4.0 * self.hop;
            let mut x = self.rng;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.rng = x;
            let jit = ((x >> 8) as f64 / (1u32 << 24) as f64 - 0.5) * 0.02 * a.sr as f64;
            let step = rho.clamp(0.125, 8.0) as f64 * a.sr as f64 / sr as f64;
            // centre the grain's read on where the loop is at its middle
            let anchor = pos + jit - 0.5 * len * step;
            let k0 = self.next.ceil() as i64;
            let k1 = (self.next + len).floor() as i64;
            for k in k0..=k1 {
                let u = ((k as f64 - self.next) / len) as f32;
                let src = anchor + (k as f64 - self.next) * step;
                if src < lo || src >= hi {
                    continue;
                }
                let v = read(a, src, q, sinc);
                let w = hann(u) * 0.5;
                let s = &mut self.acc[k as usize & self.mask];
                s[0] += v[0] * w;
                s[1] += v[1] * w;
            }
            self.next += self.hop;
        }
        let i = self.t as usize & self.mask;
        let y = self.acc[i];
        self.acc[i] = [0.0; 2];
        self.t += 1;
        [flush(y[0]), flush(y[1])]
    }
}
