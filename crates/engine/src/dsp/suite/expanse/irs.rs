//! Convolve's factory impulse responses, built from code at the session's rate (nothing recorded,
//! nothing to license). Off the audio thread only.
//!
//! - **Rooms, halls, chambers**: early reflections from an image-source shoebox (orders 1–3,
//!   each reflection a small jittered cluster, darker with every bounce, so no flutter or comb
//!   tone), then a late tail of decorrelated Gaussian noise split into nine octave bands
//!   (zero-phase, subtractive, so the bands add back to the noise exactly), each band on its own
//!   exponential decay (bass multiply, highs damped above a corner), faded in over the build-up
//!   time. Noise has no modes, so tails never ring metallic.
//! - **Plates**: the same tail, dense from the first milliseconds, no reflections, bright and
//!   lean in the lows.
//! - **Springs**: an impulse in a loop through a dispersive chain of first-order all-passes (the
//!   chirp), damped and band-limited, two springs of different length for left and right, with a
//!   little noise tail under them to soften the ring.
//! - **Gear**: an echo chamber (band-limited, mid-forward), an 80s digital unit (band-limited,
//!   12-bit grain and sample-and-hold on the tail) and a lo-fi box.
//!
//! Every response is true stereo: four paths, (in, out) = (L, L), (R, L), (L, R), (R, R), the
//! cross paths decorrelated from the direct ones, and normalised to the same energy.

use std::f64::consts::PI;

/// Longest factory response (s).
pub const MAX_S: f32 = 10.0;
/// Energy of each output (−6 dB): the wet then sits near the Room mode's level.
pub const TARGET_ENERGY: f64 = 0.25;

#[derive(Clone, Copy, Debug)]
enum Kind {
    /// Reflections and tail.
    Space,
    /// Dense tail from the start.
    Plate,
    /// Dispersive loop: round trip (ms) per side, all-pass stages, coefficient.
    Spring { loop_ms: [f32; 2], stages: usize, coef: f32 },
}

#[derive(Clone, Copy, Debug)]
struct Def {
    kind: Kind,
    /// Mid RT60 (s).
    rt: f32,
    /// RT60 multiplier at 63 Hz (blended up to 500 Hz).
    bass: f32,
    /// Where the RT60 halves (Hz).
    hf: f32,
    /// Tail starts (ms) and builds over (ms).
    gap_ms: f32,
    build_ms: f32,
    /// Room (m): length, width, height; wall reflection gain; early level against the tail.
    dims: [f32; 3],
    refl: f32,
    early: f32,
    /// Band limits of the whole response (Hz).
    lo: f32,
    hi: f32,
    /// Cross paths' level against the direct ones.
    cross: f32,
    /// A bell at 1.5 kHz (dB): a chamber's mid push.
    mid_db: f32,
    /// 80s grain: bits on the tail (0 = clean) and sample-and-hold factor.
    bits: u32,
    hold: usize,
    seed: u32,
}

const fn space(rt: f32, bass: f32, hf: f32, gap_ms: f32, build_ms: f32, dims: [f32; 3], refl: f32, early: f32, seed: u32) -> Def {
    Def {
        kind: Kind::Space,
        rt,
        bass,
        hf,
        gap_ms,
        build_ms,
        dims,
        refl,
        early,
        lo: 40.0,
        hi: 18_000.0,
        cross: 0.75,
        mid_db: 0.0,
        bits: 0,
        hold: 1,
        seed,
    }
}

const fn plate(rt: f32, bass: f32, hf: f32, lo: f32, seed: u32) -> Def {
    Def {
        kind: Kind::Plate,
        rt,
        bass,
        hf,
        gap_ms: 0.5,
        build_ms: 4.0,
        dims: [0.0; 3],
        refl: 0.0,
        early: 0.0,
        lo,
        hi: 16_000.0,
        cross: 0.85,
        mid_db: 0.0,
        bits: 0,
        hold: 1,
        seed,
    }
}

const fn spring(loop_ms: [f32; 2], rt: f32, coef: f32, seed: u32) -> Def {
    Def {
        kind: Kind::Spring { loop_ms, stages: 28, coef },
        rt,
        bass: 0.9,
        hf: 3500.0,
        gap_ms: 0.0,
        build_ms: 2.0,
        dims: [0.0; 3],
        refl: 0.0,
        early: 0.0,
        lo: 120.0,
        hi: 5000.0,
        cross: 0.45,
        mid_db: 0.0,
        bits: 0,
        hold: 1,
        seed,
    }
}

/// The factory set, in [`super::params::IRS`] order.
const DEFS: [Def; 16] = {
    let mut chamber = space(1.5, 1.1, 5000.0, 6.0, 25.0, [5.5, 4.0, 3.2], 0.82, 0.7, 14);
    chamber.lo = 150.0;
    chamber.hi = 8000.0;
    chamber.mid_db = 3.0;
    let mut digital = space(1.7, 1.0, 7000.0, 8.0, 20.0, [18.0, 14.0, 8.0], 0.7, 0.4, 15);
    digital.hi = 10_000.0;
    digital.bits = 12;
    digital.hold = 2;
    let mut lofi = space(0.45, 0.9, 3000.0, 2.0, 8.0, [2.5, 2.0, 1.8], 0.7, 0.9, 16);
    lofi.lo = 300.0;
    lofi.hi = 6000.0;
    lofi.cross = 0.95;
    lofi.bits = 10;
    let mut stair = space(1.9, 0.9, 7500.0, 10.0, 60.0, [3.0, 2.4, 14.0], 0.9, 0.8, 4);
    stair.hi = 16_000.0;
    let mut clap = space(0.3, 0.8, 6500.0, 2.5, 6.0, [4.5, 3.6, 2.8], 0.72, 1.0, 1);
    clap.lo = 90.0;
    [
        clap,
        space(0.55, 0.9, 6000.0, 4.0, 12.0, [6.0, 4.5, 3.2], 0.75, 0.85, 2),
        space(0.7, 1.0, 5000.0, 5.0, 18.0, [5.0, 4.2, 2.7], 0.7, 0.7, 3),
        stair,
        space(2.6, 1.15, 3800.0, 22.0, 90.0, [40.0, 25.0, 9.0], 0.8, 0.45, 5),
        plate(1.7, 0.75, 8500.0, 110.0, 6),
        plate(1.1, 0.6, 12_000.0, 160.0, 7),
        plate(2.6, 0.9, 4200.0, 70.0, 8),
        space(1.5, 1.2, 5500.0, 12.0, 45.0, [20.0, 14.0, 9.0], 0.78, 0.5, 9),
        space(2.4, 1.3, 4800.0, 20.0, 70.0, [38.0, 24.0, 15.0], 0.8, 0.4, 10),
        space(6.0, 1.3, 3500.0, 35.0, 140.0, [70.0, 30.0, 28.0], 0.85, 0.3, 11),
        spring([33.0, 41.0], 1.6, 0.62, 12),
        spring([47.0, 59.0], 2.8, 0.66, 13),
        chamber,
        digital,
        lofi,
    ]
};

/// A response: four paths (in, out) = (0,0), (1,0), (0,1), (1,1), at `sr`.
pub struct Raw {
    pub sr: f32,
    pub paths: Vec<(usize, usize, Vec<f32>)>,
}

impl Raw {
    pub fn len(&self) -> usize {
        self.paths.iter().map(|p| p.2.len()).max().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Scales every path so each output gets [`TARGET_ENERGY`] (the louder one, when they differ).
    pub fn normalise(&mut self) {
        let mut e = [0.0f64; 2];
        for (_, o, h) in &self.paths {
            e[*o] += h.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>();
        }
        let m = e[0].max(e[1]);
        if m > 1e-20 {
            let g = (TARGET_ENERGY / m).sqrt() as f32;
            for (_, _, h) in &mut self.paths {
                h.iter_mut().for_each(|x| *x *= g);
            }
        }
    }
}

/// How many factory responses there are.
pub const COUNT: usize = DEFS.len();

// ------------------------------------------------------------------ helpers

struct Rng(u32);

impl Rng {
    fn uni(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX)
    }
    /// Roughly Gaussian (sum of four uniforms), unit variance.
    fn gauss(&mut self) -> f64 {
        (self.uni() + self.uni() + self.uni() + self.uni() - 2.0) * 3.0f64.sqrt()
    }
}

#[derive(Clone, Copy)]
struct Bq {
    b: [f64; 3],
    a: [f64; 2],
}

impl Bq {
    fn lp(f: f64, sr: f64, q: f64) -> Bq {
        let w = 2.0 * PI * (f / sr).min(0.49);
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        let a0 = 1.0 + al;
        Bq { b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0], a: [-2.0 * c / a0, (1.0 - al) / a0] }
    }
    fn hp(f: f64, sr: f64, q: f64) -> Bq {
        let w = 2.0 * PI * (f / sr).min(0.49);
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        let a0 = 1.0 + al;
        Bq { b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0], a: [-2.0 * c / a0, (1.0 - al) / a0] }
    }
    fn bell(f: f64, sr: f64, q: f64, db: f64) -> Bq {
        let w = 2.0 * PI * (f / sr).min(0.49);
        let a = 10f64.powf(db / 40.0);
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        let a0 = 1.0 + al / a;
        Bq { b: [(1.0 + al * a) / a0, -2.0 * c / a0, (1.0 - al * a) / a0], a: [-2.0 * c / a0, (1.0 - al / a) / a0] }
    }
    fn run(&self, x: &mut [f64]) {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in x.iter_mut() {
            let y = self.b[0] * *v + self.b[1] * x1 + self.b[2] * x2 - self.a[0] * y1 - self.a[1] * y2;
            x2 = x1;
            x1 = *v;
            y2 = y1;
            y1 = y;
            *v = y;
        }
    }
    /// Forward and backward: zero phase, the magnitude squared.
    fn zero_phase(&self, x: &mut [f64]) {
        self.run(x);
        x.reverse();
        self.run(x);
        x.reverse();
    }
}

/// Octave band edges of the tail (Hz).
const EDGES: [f64; 8] = [88.0, 177.0, 354.0, 707.0, 1414.0, 2828.0, 5657.0, 11_314.0];

/// RT60 at `f` for `d`.
fn rt_at(d: &Def, f: f64) -> f64 {
    let rt = f64::from(d.rt);
    let lo = if f < 500.0 {
        let t = ((500.0 / f.max(63.0)).ln() / (500.0f64 / 63.0).ln()).clamp(0.0, 1.0);
        1.0 + (f64::from(d.bass) - 1.0) * t
    } else {
        1.0
    };
    let hi = 1.0 / (1.0 + (f / f64::from(d.hf)).powi(2));
    (rt * lo * hi).max(0.03)
}

fn longest_rt(d: &Def) -> f64 {
    [63.0, 125.0, 250.0, 500.0, 1000.0].iter().map(|&f| rt_at(d, f)).fold(0.0, f64::max)
}

/// A decaying noise tail of `n` samples, nine bands on their own decay, faded in.
fn tail(d: &Def, sr: f64, n: usize, rng: &mut Rng) -> Vec<f64> {
    let noise: Vec<f64> = (0..n).map(|_| rng.gauss()).collect();
    let mut out = vec![0.0f64; n];
    let mut prev = vec![0.0f64; n];
    let nyq = sr * 0.45;
    let mut lo_f = 0.0;
    for (b, &edge) in EDGES.iter().chain(std::iter::once(&f64::INFINITY)).enumerate() {
        // band = lp(edge) - lp(previous edge): the bands add back to the noise exactly
        let cur = if edge.is_finite() && edge < nyq {
            let mut x = noise.clone();
            Bq::lp(edge, sr, std::f64::consts::FRAC_1_SQRT_2).zero_phase(&mut x);
            x
        } else {
            noise.clone()
        };
        let centre = if b == 0 {
            63.0
        } else if edge.is_finite() {
            (lo_f * edge).sqrt()
        } else {
            (lo_f * 2.0).min(nyq)
        };
        let r = (-6.907_755 / (rt_at(d, centre) * sr)).exp();
        let mut env = 1.0f64;
        for ((o, c), p) in out.iter_mut().zip(&cur).zip(&prev) {
            *o += (c - p) * env;
            env *= r;
        }
        prev = cur;
        lo_f = if edge.is_finite() { edge } else { lo_f };
        if !edge.is_finite() || edge >= nyq {
            break;
        }
    }
    // the build-up after the gap
    let gap = (f64::from(d.gap_ms) * 1e-3 * sr) as usize;
    let build = (f64::from(d.build_ms) * 1e-3 * sr).max(1.0);
    for (t, o) in out.iter_mut().enumerate() {
        let g = if t < gap { 0.0 } else { (((t - gap) as f64 / build).min(1.0) * PI / 2.0).sin().powi(2) };
        *o *= g;
    }
    out
}

/// Early reflections for input `i` heard at output `o`: image sources up to order 3.
fn early(d: &Def, sr: f64, n: usize, i: usize, o: usize, rng: &mut Rng) -> Vec<f64> {
    const C: f64 = 343.0;
    let [lx, ly, lz] = d.dims.map(f64::from);
    // sources left and right of centre, a spaced pair of mics nearer the back
    let src = [lx * 0.3, ly * (if i == 0 { 0.38 } else { 0.62 }), lz * 0.45];
    let mic = [lx * 0.68, ly * (if o == 0 { 0.44 } else { 0.56 }), lz * 0.5];
    let mut by_order = [vec![0.0f64; n], vec![0.0f64; n], vec![0.0f64; n]];
    let refl = f64::from(d.refl);
    for a in -3i32..=3 {
        for b in -3i32..=3 {
            for c in -3i32..=3 {
                let order = (a.abs() + b.abs() + c.abs()) as usize;
                if order == 0 || order > 3 {
                    continue;
                }
                let img = |k: i32, s: f64, l: f64| if k % 2 == 0 { f64::from(k) * l + s } else { f64::from(k + 1) * l - s };
                let p = [img(a, src[0], lx), img(b, src[1], ly), img(c, src[2], lz)];
                let dist = ((p[0] - mic[0]).powi(2) + (p[1] - mic[1]).powi(2) + (p[2] - mic[2]).powi(2)).sqrt();
                let g = refl.powi(order as i32) / dist.max(0.5);
                // a small cluster: diffuse walls, no single sharp spike to comb with
                for _ in 0..3 {
                    let t = (dist / C + (rng.uni() - 0.5) * 0.0012) * sr;
                    if t >= 1.0 && (t as usize) + 1 < n {
                        let w = g / 3.0 * (0.7 + 0.6 * rng.uni()) * if rng.uni() < 0.5 { -1.0 } else { 1.0 };
                        let (k, fr) = (t as usize, t.fract());
                        by_order[order - 1][k] += w * (1.0 - fr);
                        by_order[order - 1][k + 1] += w * fr;
                    }
                }
            }
        }
    }
    let mut out = vec![0.0f64; n];
    for (k, mut x) in by_order.into_iter().enumerate() {
        // every bounce darker
        Bq::lp(f64::from(d.hf) * 2.2 * 0.6f64.powi(k as i32), sr, 0.6).zero_phase(&mut x);
        for (o, v) in out.iter_mut().zip(x) {
            *o += v;
        }
    }
    out
}

/// One spring: an impulse through a damped dispersive loop.
fn spring_path(d: &Def, sr: f64, n: usize, loop_ms: f32, stages: usize, coef: f32, rng: &mut Rng) -> Vec<f64> {
    let t = ((f64::from(loop_ms) * 1e-3 * sr) as usize).max(stages + 2);
    let g = 10f64.powf(-3.0 * (t as f64 / sr) / f64::from(d.rt));
    let a = f64::from(coef);
    let mut ap = vec![(0.0f64, 0.0f64); stages];
    let mut line = vec![0.0f64; t];
    let mut lp = 0.0f64;
    let kd = 1.0 - (-2.0 * PI * f64::from(d.hf) / sr).exp();
    let mut y = vec![0.0f64; n];
    for (k, yk) in y.iter_mut().enumerate() {
        let x = if k == 0 { 1.0 } else { 0.0 };
        let fb = line[k % t];
        // dispersion: first-order all-passes in series
        let mut s = fb;
        for st in ap.iter_mut() {
            let o = -a * s + st.0 + a * st.1;
            st.0 = s;
            st.1 = o;
            s = o;
        }
        lp += (s - lp) * kd;
        let w = x + g * lp;
        line[k % t] = w;
        *yk = s;
    }
    // a soft noise bed under the chirps
    let bed = tail(d, sr, n, rng);
    let e1: f64 = y.iter().map(|v| v * v).sum::<f64>().max(1e-20);
    let e2: f64 = bed.iter().map(|v| v * v).sum::<f64>().max(1e-20);
    let k = (0.08 * e1 / e2).sqrt();
    for (v, b) in y.iter_mut().zip(bed) {
        *v += b * k;
    }
    y
}

/// Off the audio thread: factory response `index` at `sr`.
pub fn render(index: usize, sr: f32) -> Raw {
    let d = DEFS[index.min(COUNT - 1)];
    let srd = f64::from(sr.max(8000.0));
    let len_s = (longest_rt(&d) * 1.5 + f64::from(d.gap_ms) * 1e-3 + 0.05).min(f64::from(MAX_S));
    let n = (len_s * srd) as usize;
    let mut rng = Rng(0x9e37_79b9 ^ d.seed.wrapping_mul(0x85eb_ca6b));
    let order = [(0usize, 0usize), (1, 0), (0, 1), (1, 1)];
    let mut paths = Vec::with_capacity(4);
    for (k, &(i, o)) in order.iter().enumerate() {
        let cross = i != o;
        let mut h = match d.kind {
            Kind::Space => {
                let mut t = tail(&d, srd, n, &mut rng);
                let e = early(&d, srd, n, i, o, &mut rng);
                let et: f64 = t.iter().map(|v| v * v).sum::<f64>().max(1e-20);
                let ee: f64 = e.iter().map(|v| v * v).sum::<f64>().max(1e-20);
                let ge = (f64::from(d.early) * et / ee).sqrt() * 0.5;
                for (a, b) in t.iter_mut().zip(e) {
                    *a += b * ge;
                }
                t
            }
            Kind::Plate => tail(&d, srd, n, &mut rng),
            Kind::Spring { loop_ms, stages, coef } => {
                // the left spring feeds the left, the right one the right; crossed, the other one
                let side = if k == 1 || k == 2 { 1 - o } else { o };
                spring_path(&d, srd, n, loop_ms[side], stages, coef, &mut rng)
            }
        };
        Bq::hp(f64::from(d.lo), srd, std::f64::consts::FRAC_1_SQRT_2).zero_phase(&mut h);
        if f64::from(d.hi) < srd * 0.45 {
            Bq::lp(f64::from(d.hi), srd, std::f64::consts::FRAC_1_SQRT_2).zero_phase(&mut h);
        }
        if d.mid_db != 0.0 {
            Bq::bell(1500.0, srd, 0.8, f64::from(d.mid_db)).run(&mut h);
        }
        if d.hold > 1 {
            for c in h.chunks_mut(d.hold) {
                let v = c[0];
                c.iter_mut().for_each(|x| *x = v);
            }
        }
        if d.bits > 0 {
            // grain relative to the start, so the tail gets grittier as it falls
            let peak = h.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-12);
            let q = peak / f64::from(1u32 << (d.bits - 1));
            h.iter_mut().for_each(|x| *x = (*x / q).round() * q);
        }
        // the end fades out over its last 5 %
        let f = (n / 20).max(1);
        for t in 0..f.min(n) {
            h[n - 1 - t] *= (t as f64 / f as f64 * PI / 2.0).sin().powi(2);
        }
        let g = if cross { f64::from(d.cross) } else { 1.0 };
        paths.push((i, o, h.into_iter().map(|v| (v * g) as f32).collect()));
    }
    let mut raw = Raw { sr, paths };
    raw.normalise();
    if matches!(d.kind, Kind::Spring { .. }) {
        // a spring's energy sits in its band: as loud as the rest, it would jump out
        raw.paths.iter_mut().for_each(|p| p.2.iter_mut().for_each(|x| *x *= 0.7));
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RT60 from the Schroeder backward integral (−5 to −25 dB, doubled).
    fn rt60(h: &[f32], sr: f32) -> f32 {
        let mut e: Vec<f64> = h.iter().map(|v| f64::from(*v) * f64::from(*v)).collect();
        for i in (0..e.len() - 1).rev() {
            e[i] += e[i + 1];
        }
        let tot = e[0];
        let db = |i: usize| 10.0 * (e[i] / tot).log10();
        let a = (0..e.len()).find(|&i| db(i) < -5.0).unwrap_or(0);
        let b = (0..e.len()).find(|&i| db(i) < -25.0).unwrap_or(e.len() - 1);
        3.0 * (b - a) as f32 / sr
    }

    #[test]
    fn every_factory_response_is_finite_normalised_and_decays_as_designed() {
        for i in 0..COUNT {
            let r = render(i, 48_000.0);
            assert_eq!(r.paths.len(), 4);
            let mut e = [0.0f64; 2];
            for (_, o, h) in &r.paths {
                assert!(h.iter().all(|v| v.is_finite()), "{i}");
                e[*o] += h.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
            }
            let d = DEFS[i];
            let want = if matches!(d.kind, Kind::Spring { .. }) { TARGET_ENERGY * 0.49 } else { TARGET_ENERGY };
            assert!((e[0].max(e[1]) - want).abs() < 1e-3, "{i}: {e:?}");
            if matches!(d.kind, Kind::Spring { .. }) || d.bits > 0 {
                continue;
            }
            let rt = rt60(&r.paths[0].2, 48_000.0);
            let want = rt_at(&d, 1000.0) as f32;
            assert!(rt > want * 0.6 && rt < want * 1.4, "{i}: RT60 {rt} for {want}");
        }
    }

    #[test]
    fn responses_follow_the_rate() {
        let a = render(0, 44_100.0);
        let b = render(0, 192_000.0);
        let ta = a.len() as f32 / 44_100.0;
        let tb = b.len() as f32 / 192_000.0;
        assert!((ta - tb).abs() < 0.01, "{ta} {tb}");
    }
}
