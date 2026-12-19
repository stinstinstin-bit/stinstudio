//! Natural phase: minimum-phase sections whose magnitude keeps its analog shape up to Nyquist
//! (no bilinear "cramping" of a bell or shelf near the top), at zero latency.
//!
//! Each second-order section of a [`Design`] becomes a biquad by *magnitude matching* (after
//! Vicanek's "matched second order" method, our own general form): the poles are the analog
//! poles mapped by impulse invariance; the numerator is solved so that the digital magnitude
//! follows the analog one across the band: with
//! `φ = sin²(ω/2)`, a biquad's squared magnitude is `B0(1−φ) + B1φ + 4B2φ(1−φ)` over the same
//! form of the denominator, linear in `B0, B1, B2`, so a weighted least-squares fit over 48
//! frequencies (relative error, DC and the pole frequency pinned) gives them; when that has no real answer the
//! three-point match (DC, Nyquist, pole frequency) is used.
//! First-order sections match at DC and Nyquist. Where the solve has no real answer (a deep
//! notch, a band pass), the section falls back to the bilinear transform, which is what
//! [`super::bands`] uses for those shapes anyway: only bells, shelves and tilts are matched.
//!
//! Runs in f64 direct form II transposed; coefficients are recomputed at the control rate.

use crate::dsp::shared::eqband::{Design, Fo, Sos, MAX_FO, MAX_SOS};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default)]
pub struct Bq {
    pub b: [f64; 3],
    pub a: [f64; 2],
}

impl Bq {
    const IDENTITY: Bq = Bq { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };
}

#[derive(Clone, Copy, Debug)]
pub struct NatCoefs {
    pub sos: [Bq; MAX_SOS],
    pub n_sos: usize,
    pub fo: [Bq; MAX_FO],
    pub n_fo: usize,
    pub gain: f64,
}

impl Default for NatCoefs {
    fn default() -> Self {
        NatCoefs { sos: [Bq::IDENTITY; MAX_SOS], n_sos: 0, fo: [Bq::IDENTITY; MAX_FO], n_fo: 0, gain: 1.0 }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NatState {
    z: [[f64; 2]; MAX_SOS],
    zf: [f64; MAX_FO],
}

impl Default for NatState {
    fn default() -> Self {
        NatState { z: [[0.0; 2]; MAX_SOS], zf: [0.0; MAX_FO] }
    }
}

/// Bilinear transform of a second-order section, prewarped at its pole (identical to the SVF).
fn blt_sos(s: &Sos, sr: f64) -> Bq {
    let w = (PI * (s.fp as f64).min(0.4999 * sr) / sr).tan();
    let c = 1.0 / w; // s = c (1 − z⁻¹)/(1 + z⁻¹)
    let k = s.k as f64;
    let (m0, m1, m2) = (s.m0 as f64, s.m1 as f64, s.m2 as f64);
    // numerator m0 s² + (m0 k + m1) s + (m0 + m2); denominator s² + k s + 1
    let (n2, n1, n0) = (m0, m0 * k + m1, m0 + m2);
    let c2 = c * c;
    let a0 = c2 + k * c + 1.0;
    let b0 = (n2 * c2 + n1 * c + n0) / a0;
    let b1 = (2.0 * n0 - 2.0 * n2 * c2) / a0;
    let b2 = (n2 * c2 - n1 * c + n0) / a0;
    let a1 = (2.0 - 2.0 * c2) / a0;
    let a2 = (c2 - k * c + 1.0) / a0;
    Bq { b: [b0, b1, b2], a: [a1, a2] }
}

fn blt_fo(s: &Fo, sr: f64) -> Bq {
    let w = (PI * (s.fp as f64).min(0.4999 * sr) / sr).tan();
    let c = 1.0 / w;
    let (m0, m1) = (s.m0 as f64, s.m1 as f64);
    // (m0 s + m0 + m1) / (s + 1)
    let a0 = c + 1.0;
    Bq { b: [(m0 * c + m0 + m1) / a0, (m0 + m1 - m0 * c) / a0, 0.0], a: [(1.0 - c) / a0, 0.0] }
}

/// |H_analog|² of a section at ω (rad/sample), pole at `wp`.
fn mag2_sos(s: &Sos, w: f64, wp: f64) -> f64 {
    s.resp(w / wp).norm_sqr()
}

pub(crate) fn matched_sos_z(s: &Sos, sr: f64, zs: f64) -> Option<Bq> {
    let wp = 2.0 * PI * s.fp as f64 / sr;
    let zeta = s.k as f64 / 2.0 * zs;
    let wp_c = wp.min(0.95 * PI);
    // poles by impulse invariance
    let r = (-zeta * wp_c).exp();
    let a1 = if zeta <= 1.0 {
        -2.0 * r * (wp_c * (1.0 - zeta * zeta).sqrt()).cos()
    } else {
        -2.0 * r * (wp_c * (zeta * zeta - 1.0).sqrt()).cosh()
    };
    let a2 = (-2.0 * zeta * wp_c).exp();
    let a0s = (1.0 + a1 + a2).powi(2);
    let a1s = (1.0 - a1 + a2).powi(2);
    let a2s = -4.0 * a2;
    let den = |phi: f64| a0s * (1.0 - phi) + a1s * phi + a2s * 4.0 * phi * (1.0 - phi);
    let t0 = mag2_sos(s, 0.0, wp);
    let tn = mag2_sos(s, PI, wp);
    let wm = wp.min(0.85 * PI);
    let tm = mag2_sos(s, wm, wp);
    let phm = (wm / 2.0).sin().powi(2);
    // weighted least squares for (B0, B1, B2) over the band, relative error, DC pinned hard;
    // the three-point match (DC, Nyquist, pole) when that has no real answer
    let ls = {
        let mut m = [[0.0f64; 3]; 3];
        let mut rhs = [0.0f64; 3];
        let mut add = |w: f64, phi: f64, t: f64| {
            let row = [1.0 - phi, phi, 4.0 * phi * (1.0 - phi)];
            let y = t * den(phi);
            let wt = w / (y * y).max(1e-300);
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += wt * row[i] * row[j];
                }
                rhs[i] += wt * row[i] * y;
            }
        };
        add(1e4, 0.0, t0);
        add(1e3, phm, tm);
        for k in 0..48 {
            let w = PI * (k as f64 + 0.5) / 48.0;
            add(1.0, (w / 2.0).sin().powi(2), mag2_sos(s, w, wp));
        }
        solve3(m, rhs)
    };
    let (b0s, b1s, b2s) = match ls {
        Some([a, b, c]) if a >= 0.0 && b >= 0.0 && (0.25 * (a.sqrt() + b.sqrt()).powi(2) + c) >= 0.0 => (a, b, c),
        _ => {
            let b0s = t0 * a0s;
            let b1s = tn * a1s;
            (b0s, b1s, (tm * den(phm) - b0s * (1.0 - phm) - b1s * phm) / (4.0 * phm * (1.0 - phm)))
        }
    };
    // signs: DC gain sign m0+m2, top sign m0 (both ≥ 0 for gain shapes)
    let sb0 = b0s.max(0.0).sqrt();
    let sb1 = b1s.max(0.0).sqrt();
    let w_ = 0.5 * (sb0 + sb1);
    let disc = w_ * w_ + b2s;
    if !(disc >= 0.0) || !disc.is_finite() {
        return None;
    }
    let b0 = 0.5 * (w_ + disc.sqrt());
    if b0.abs() < 1e-12 {
        return None;
    }
    let b1 = 0.5 * (sb0 - sb1);
    let b2 = -b2s / (4.0 * b0);
    let bq = Bq { b: [b0, b1, b2], a: [a1, a2] };
    if bq.b.iter().chain(bq.a.iter()).all(|x| x.is_finite()) {
        Some(bq)
    } else {
        None
    }
}

/// Solves a 3×3 system (Gaussian elimination with partial pivoting).
fn solve3(mut m: [[f64; 3]; 3], mut r: [f64; 3]) -> Option<[f64; 3]> {
    for c in 0..3 {
        let p = (c..3).max_by(|&a, &b| m[a][c].abs().partial_cmp(&m[b][c].abs()).unwrap_or(std::cmp::Ordering::Equal))?;
        if m[p][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, p);
        r.swap(c, p);
        for i in c + 1..3 {
            let f = m[i][c] / m[c][c];
            for j in c..3 {
                m[i][j] -= f * m[c][j];
            }
            r[i] -= f * r[c];
        }
    }
    let mut x = [0.0; 3];
    for i in (0..3).rev() {
        let mut v = r[i];
        for j in i + 1..3 {
            v -= m[i][j] * x[j];
        }
        x[i] = v / m[i][i];
    }
    if x.iter().all(|v| v.is_finite()) {
        Some(x)
    } else {
        None
    }
}

fn matched_fo(s: &Fo, sr: f64) -> Bq {
    let wp = (2.0 * PI * s.fp as f64 / sr).min(0.95 * PI);
    let p = (-wp).exp();
    let h0 = s.resp(0.0).0; // real at DC
    let wpa = 2.0 * PI * s.fp as f64 / sr;
    let hn = s.resp(PI / wpa).norm_sqr().sqrt();
    let sign = if s.m0 < 0.0 { -1.0 } else { 1.0 };
    let sum = h0 * (1.0 - p); // b0 + b1
    let dif = sign * hn * (1.0 + p); // b0 − b1
    Bq { b: [0.5 * (sum + dif), 0.5 * (sum - dif), 0.0], a: [-p, 0.0] }
}

impl NatCoefs {
    /// Matched sections for gain shapes; bilinear for the rest.
    pub fn new(d: &Design, sr: f32, matched: bool) -> NatCoefs {
        let sr = sr as f64;
        let mut c = NatCoefs { n_sos: d.n_sos, n_fo: d.n_fo, gain: d.gain as f64, ..Default::default() };
        for (o, s) in c.sos.iter_mut().zip(&d.sos[..d.n_sos]) {
            *o = if matched {
                // a bell close to Nyquist fits the analog curve best with slightly less damping
                // (measured: about 8 % less per radian above 0.8 rad, at most 15 %)
                let zs = if d.spec.shape == crate::dsp::shared::eqband::Shape::Bell {
                    let wp = 2.0 * PI * s.fp as f64 / sr;
                    (1.0 - 0.08 * (wp - 0.8).max(0.0)).max(0.85)
                } else {
                    1.0
                };
                matched_sos_z(s, sr, zs).unwrap_or_else(|| blt_sos(s, sr))
            } else {
                blt_sos(s, sr)
            };
        }
        for (o, s) in c.fo.iter_mut().zip(&d.fo[..d.n_fo]) {
            *o = if matched { matched_fo(s, sr) } else { blt_fo(s, sr) };
        }
        c
    }

    /// Digital magnitude at `f`, dB.
    pub fn response_db(&self, f: f32, sr: f32) -> f32 {
        let w = 2.0 * PI * f as f64 / sr as f64;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let mut m = self.gain * self.gain;
        for q in self.sos[..self.n_sos].iter().chain(self.fo[..self.n_fo].iter()) {
            let nr = q.b[0] + q.b[1] * c1 + q.b[2] * c2;
            let ni = -(q.b[1] * s1 + q.b[2] * s2);
            let dr = 1.0 + q.a[0] * c1 + q.a[1] * c2;
            let di = -(q.a[0] * s1 + q.a[1] * s2);
            m *= (nr * nr + ni * ni) / (dr * dr + di * di).max(1e-300);
        }
        (10.0 * m.max(1e-30).log10()) as f32
    }
}

impl NatState {
    #[inline]
    pub fn tick(&mut self, c: &NatCoefs, x: f32) -> f32 {
        let mut y = x as f64;
        for i in 0..c.n_sos {
            let q = &c.sos[i];
            let z = &mut self.z[i];
            let o = q.b[0] * y + z[0];
            z[0] = q.b[1] * y - q.a[0] * o + z[1];
            z[1] = q.b[2] * y - q.a[1] * o;
            if z[0].abs() < 1e-30 {
                z[0] = 0.0;
            }
            if z[1].abs() < 1e-30 {
                z[1] = 0.0;
            }
            y = o;
        }
        for i in 0..c.n_fo {
            let q = &c.fo[i];
            let o = q.b[0] * y + self.zf[i];
            self.zf[i] = q.b[1] * y - q.a[0] * o;
            if self.zf[i].abs() < 1e-30 {
                self.zf[i] = 0.0;
            }
            y = o;
        }
        (y * c.gain) as f32
    }

    pub fn reset(&mut self) {
        *self = NatState::default();
    }
}
