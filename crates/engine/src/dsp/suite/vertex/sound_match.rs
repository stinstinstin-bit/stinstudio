//! **Sound match** (doc §4 "Beyond the reference", 4): drop a one-note recording and Vertex
//! fits a patch toward it, offering three candidates with a closeness score. Offline and
//! deterministic (the same file always gives the same three patches).
//!
//! 1. [`analyse`] reads the note: its pitch (autocorrelation, refined between lags), its
//!    level envelope (attack, decay, sustain level, release), the levels of its first 64
//!    harmonics on the steady part, and how much of it is noise rather than harmonics.
//! 2. Three candidates are fitted, each with the analysed envelope and noise:
//!    - **Table**: a user wavetable built from the measured harmonics (it reaches the engine
//!      as [`super::table_edit::UserTables`] with the patch), filter open.
//!    - **Analog**: the closest band-limited wave (saw, square, triangle or sine by its
//!      harmonic profile) through the Clean low-pass, cutoff searched by rendering.
//!    - **FM**: two operators, the ratio and depth searched by rendering.
//! 3. Each is rendered at the note's pitch and compared with the recording (harmonic levels
//!    in dB and the envelope): the score is 100 for a perfect fit and falls with the distance.
//!
//! Not fitted (left at the patch defaults): unison, filter resonance and drive, effects. The
//! fit is a starting point to tweak by ear, as the doc intends.

use super::super::kit;
use super::params::{self as pr, COUNT};
use super::table_edit::{self, UserTables};
use super::Vertex;
use crate::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};

/// Harmonics read and fitted.
pub const HARMONICS: usize = 64;
const FRAME: usize = 256;

/// What [`analyse`] reads from a one-note recording.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub hz: f32,
    /// The nearest key and the offset from it.
    pub key: u8,
    pub cents: f32,
    pub attack_ms: f32,
    pub decay_ms: f32,
    /// 0..1 of the peak level.
    pub sustain: f32,
    pub release_ms: f32,
    /// How long the note is held before its tail (s).
    pub held_s: f32,
    /// Harmonic levels 1–64 (the strongest = 1).
    pub harmonics: Vec<f32>,
    /// Share of the energy that is not harmonic (0..1).
    pub noise: f32,
    /// The level envelope in [`FRAME`]-sample steps, peak = 1.
    pub env: Vec<f32>,
}

/// One fitted patch.
pub struct Candidate {
    pub name: &'static str,
    pub values: Vec<f32>,
    /// The user table the patch plays (Table candidate).
    pub tables: Option<UserTables>,
    /// Closeness, 0..100.
    pub score: f32,
}

fn fft_mag(x: &[f32]) -> Vec<f32> {
    use realfft::RealFftPlanner;
    let n = x.len();
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let mut buf: Vec<f32> =
        x.iter().enumerate().map(|(i, v)| v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())).collect();
    let mut out = fft.make_output_vec();
    fft.process(&mut buf, &mut out).expect("fft");
    out.iter().map(|c| c.norm()).collect()
}

/// The pitch of `x` from its autocorrelation, refined between lags (30 Hz – 2 kHz).
fn pitch_of(x: &[f32], sr: f32) -> Option<f32> {
    let p = table_edit::detect_period(x, sr)? as isize;
    let hi = ((sr / 30.0) as usize).min(x.len() / 2);
    let n = (x.len() - hi).min(8192);
    let ac = |lag: isize| -> f32 {
        if lag < 1 {
            return 0.0;
        }
        (0..n).map(|i| x[i] * x[i + lag as usize]).sum::<f32>()
    };
    // the detector can land on a multiple of the period; prefer the shortest strong lag
    let base = ac(0).max((0..n).map(|i| x[i] * x[i]).sum::<f32>());
    let mut p = p;
    for div in [4, 3, 2] {
        let q = p / div;
        if q >= (sr / 2000.0) as isize {
            let best = (q - 2..=q + 2).max_by(|&a, &b| ac(a).total_cmp(&ac(b))).unwrap();
            if ac(best) > 0.85 * ac(p) && ac(best) > 0.3 * base {
                p = best;
                break;
            }
        }
    }
    // climb to the autocorrelation's own peak, then interpolate between lags
    for _ in 0..8 {
        if ac(p + 1) > ac(p) {
            p += 1;
        } else if ac(p - 1) > ac(p) {
            p -= 1;
        } else {
            break;
        }
    }
    let (a, b, c) = (ac(p - 1), ac(p), ac(p + 1));
    let den = a - 2.0 * b + c;
    let d = if den.abs() > 1e-12 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
    Some(sr / (p as f32 + d))
}

/// Reads a one-note recording (mono, at `sr`).
pub fn analyse(x: &[f32], sr: f32) -> Result<Analysis, String> {
    let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    if !(peak > 1e-4) || x.len() < (0.05 * sr) as usize {
        return Err("the recording is silent or too short".into());
    }
    let env: Vec<f32> = x.chunks(FRAME).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let emax = env.iter().cloned().fold(0f32, f32::max).max(1e-9);
    let env: Vec<f32> = env.iter().map(|e| e / emax).collect();
    let fms = FRAME as f32 / sr * 1000.0;
    let pk = env.iter().position(|&e| e >= 0.999).unwrap_or(0);
    let start = env.iter().position(|&e| e >= 0.1).unwrap_or(0);
    let a90 = env.iter().position(|&e| e >= 0.9).unwrap_or(pk);
    let end = env.iter().rposition(|&e| e >= 0.05).unwrap_or(env.len() - 1).max(pk + 1);
    let attack_ms = ((a90.saturating_sub(start)) as f32 * fms).max(0.5);
    let mid = pk + (0.6 * (end - pk) as f32) as usize;
    let sustain = env[mid.min(env.len() - 1)].clamp(0.0, 1.0);
    let goal = sustain + 0.1 * (1.0 - sustain);
    let dk = env[pk..].iter().position(|&e| e <= goal).unwrap_or(end - pk);
    let decay_ms = (dk as f32 * fms).clamp(5.0, 20_000.0);
    // the tail: from the last frame near the sustain level to the end
    let tail_from = if sustain > 0.2 { env[..=end].iter().rposition(|&e| e >= 0.9 * sustain).unwrap_or(end) } else { end };
    let release_ms =
        if sustain > 0.2 { ((end - tail_from) as f32 * fms).clamp(10.0, 10_000.0) } else { (0.5 * decay_ms).clamp(10.0, 2000.0) };
    let held_s = tail_from as f32 * FRAME as f32 / sr;
    // pitch and harmonics on the steady part, just after the peak
    let s0 = ((pk * FRAME) + (0.03 * sr) as usize).min(x.len().saturating_sub(1));
    let avail = x.len() - s0;
    let n = [16384usize, 8192, 4096, 2048, 1024].into_iter().find(|&n| n <= avail).ok_or("the note is too short to read its pitch")?;
    let seg = &x[s0..s0 + n];
    let hz = pitch_of(seg, sr).ok_or("no clear pitch")?;
    let mag = fft_mag(seg);
    let bin = sr / n as f32;
    let mut h = vec![0f32; HARMONICS];
    let mut harm_e = 0.0;
    for (k, hv) in h.iter_mut().enumerate() {
        let f = hz * (k + 1) as f32;
        if f > 0.45 * sr {
            break;
        }
        let lo = ((f * 0.975) / bin).floor() as usize;
        let hi = (((f * 1.025) / bin).ceil() as usize).min(mag.len() - 1);
        let m = mag[lo.min(hi)..=hi].iter().cloned().fold(0f32, f32::max);
        *hv = m;
        harm_e += mag[lo.min(hi)..=hi].iter().map(|v| v * v).sum::<f32>();
    }
    let total: f32 = mag.iter().skip((20.0 / bin) as usize).map(|v| v * v).sum::<f32>().max(1e-20);
    let noise = (1.0 - harm_e / total).clamp(0.0, 1.0);
    let hmax = h.iter().cloned().fold(0f32, f32::max).max(1e-20);
    h.iter_mut().for_each(|v| *v /= hmax);
    let midi = 69.0 + 12.0 * (hz / 440.0).log2();
    let key = midi.round().clamp(0.0, 127.0);
    Ok(Analysis {
        hz,
        key: key as u8,
        cents: (midi - key) * 100.0,
        attack_ms,
        decay_ms,
        sustain,
        release_ms,
        held_s,
        harmonics: h,
        noise,
        env,
    })
}

fn defaults() -> Vec<f32> {
    let mut v = vec![0f32; COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v
}

fn set(v: &mut [f32], id: &str, x: f32) {
    let i = pr::index_of(id).unwrap_or_else(|| panic!("no row {id}"));
    v[i] = kit::sanitize_one(&pr::params()[i], x);
}

/// The analysed envelope, noise and tuning on a patch with its face and effects neutral.
fn base_patch(a: &Analysis) -> Vec<f32> {
    let mut v = defaults();
    for (id, x) in [("osca_unison", 1.0), ("osca_rand", 0.0), ("spread", 0.0), ("space", 0.0), ("resonance", 0.0), ("osca_level", 100.0)] {
        set(&mut v, id, x);
    }
    set(&mut v, "amp_attack", a.attack_ms);
    set(&mut v, "amp_decay", a.decay_ms);
    set(&mut v, "amp_sustain", a.sustain * 100.0);
    set(&mut v, "amp_release", a.release_ms);
    set(&mut v, "tune", a.cents);
    if a.noise > 0.08 {
        set(&mut v, "noise_on", 1.0);
        set(&mut v, "noise_level", (a.noise * 80.0).min(100.0));
    }
    v
}

/// Renders a patch playing `key` for `held` seconds plus its tail (mono).
fn render(v: &[f32], tables: Option<&UserTables>, key: u8, held: f32, total: f32, sr: f32) -> Vec<f32> {
    let mut x = Vertex::new();
    x.set_values(v);
    if let Some(t) = tables {
        x.swap_data(Box::new(UserTables::new(t.tables.clone())));
    }
    x.prepare(sr, 512);
    let ctx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: 0.0, playing: true };
    let n = (total * sr) as usize;
    let off = ((held * sr) as usize).min(n.saturating_sub(1));
    let (mut l, mut r) = (vec![0f32; 512], vec![0f32; 512]);
    let mut out = Vec::with_capacity(n);
    let mut at = 0;
    while at < n {
        let m = 512.min(n - at);
        let mut e = vec![];
        if at == 0 {
            e.push(InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 0.8, id: 1, tuning: 0.0 } });
        }
        if off >= at && off < at + m {
            e.push(InstEvent { offset: (off - at) as u32, msg: InstMsg::NoteOff { key, id: 1 } });
        }
        x.process(&e, &mut l[..m], &mut r[..m], &ctx);
        out.extend(l[..m].iter().zip(&r[..m]).map(|(a, b)| 0.5 * (a + b)));
        at += m;
    }
    out
}

/// Distance between two analyses: harmonic levels (dB, first 24, floor −60) and the envelope.
fn distance(a: &Analysis, b: &Analysis) -> f32 {
    // −40 dB floor: harmonics below it (a square's even ones) count as absent in both
    let db = |x: f32| 20.0 * x.max(1e-2).log10();
    let hd = (0..24).map(|k| (db(a.harmonics[k]) - db(b.harmonics[k])).abs()).sum::<f32>() / 24.0;
    let n = a.env.len().min(b.env.len()).max(1);
    let ed =
        (0..n).map(|i| (db(a.env.get(i).copied().unwrap_or(0.0)) - db(b.env.get(i).copied().unwrap_or(0.0))).abs()).sum::<f32>() / n as f32;
    let pd = (1200.0 * (a.hz / b.hz).log2()).abs() / 10.0;
    hd + 0.5 * ed + pd
}

fn score_of(d: f32) -> f32 {
    (100.0 * (-d / 12.0).exp()).clamp(0.0, 100.0)
}

/// Sound match: three candidate patches for a one-note recording, best first.
pub fn sound_match(x: &[f32], sr: f32) -> Result<Vec<Candidate>, String> {
    let a = analyse(x, sr)?;
    let total = (x.len() as f32 / sr).min(3.0);
    let held = a.held_s.min(total);
    let measure = |v: &[f32], t: Option<&UserTables>| -> f32 {
        let y = render(v, t, a.key, held, total, sr);
        analyse(&y, sr).map_or(f32::MAX, |b| distance(&a, &b))
    };
    let mut out = vec![];
    // Table: the measured harmonics as a user wavetable
    {
        let frame: Vec<f32> = a.harmonics.clone();
        let tables = UserTables::new(vec![table_edit::from_harmonics(&[frame])]);
        let mut v = base_patch(&a);
        set(&mut v, "osca_table", 16.0);
        set(&mut v, "osca_pos", 0.0);
        let d = measure(&v, Some(&tables));
        out.push(Candidate { name: "Table", values: v, tables: Some(tables), score: score_of(d) });
    }
    // Analog: the nearest wave, then the cutoff
    {
        let h = &a.harmonics;
        let even: f32 = h.iter().skip(1).step_by(2).take(8).sum();
        let odd: f32 = h.iter().skip(2).step_by(2).take(8).sum();
        let upper: f32 = h.iter().skip(1).take(15).sum();
        let wave = if upper < 0.05 {
            4.0 // sine
        } else if even < 0.25 * odd {
            if h.get(2).copied().unwrap_or(0.0) < 0.2 {
                3.0 // triangle (odd harmonics falling as 1/k²)
            } else {
                1.0 // square
            }
        } else {
            0.0 // saw
        };
        let mut v = base_patch(&a);
        set(&mut v, "osca_mode", 1.0);
        set(&mut v, "osca_wave", wave);
        let mut best = (f32::MAX, 100.0);
        for c in (30..=100).step_by(5) {
            set(&mut v, "cutoff", c as f32);
            let d = measure(&v, None);
            if d < best.0 {
                best = (d, c as f32);
            }
        }
        set(&mut v, "cutoff", best.1);
        out.push(Candidate { name: "Analog", values: v, tables: None, score: score_of(best.0) });
    }
    // FM: two operators
    {
        let mut v = base_patch(&a);
        set(&mut v, "osca_mode", 2.0);
        set(&mut v, "osca_alg", 0.0);
        set(&mut v, "osca_op3_level", 0.0);
        set(&mut v, "osca_op4_level", 0.0);
        let mut best = (f32::MAX, 1.0, 30.0);
        for ratio in [1.0, 2.0, 0.5, 3.0] {
            for lvl in [5.0, 15.0, 30.0, 50.0, 75.0] {
                set(&mut v, "osca_op2_ratio", ratio);
                set(&mut v, "osca_op2_level", lvl);
                let d = measure(&v, None);
                if d < best.0 {
                    best = (d, ratio, lvl);
                }
            }
        }
        set(&mut v, "osca_op2_ratio", best.1);
        set(&mut v, "osca_op2_level", best.2);
        out.push(Candidate { name: "FM", values: v, tables: None, score: score_of(best.0) });
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(sr: f32) -> (Vec<f32>, Vec<f32>) {
        // a Vertex square through a low-pass, attack 5 ms, decay 300 ms to 50 %
        let mut v = defaults();
        for (id, x) in [
            ("osca_mode", 1.0),
            ("osca_wave", 1.0),
            ("osca_unison", 1.0),
            ("osca_rand", 0.0),
            ("spread", 0.0),
            ("space", 0.0),
            ("cutoff", 65.0),
            ("resonance", 0.0),
            ("amp_attack", 5.0),
            ("amp_decay", 300.0),
            ("amp_sustain", 50.0),
            ("amp_release", 200.0),
        ] {
            set(&mut v, id, x);
        }
        (render(&v, None, 57, 1.0, 1.5, sr), v)
    }

    #[test]
    fn analysis_reads_pitch_envelope_and_harmonics() {
        let sr = 48_000.0;
        let (x, _) = target(sr);
        let a = analyse(&x, sr).unwrap();
        assert_eq!(a.key, 57);
        assert!(a.cents.abs() < 5.0, "{}", a.cents);
        assert!((a.sustain - 0.5).abs() < 0.12, "{}", a.sustain);
        assert!(a.attack_ms < 20.0, "{}", a.attack_ms);
        // a square: odd harmonics strong, even ones weak
        assert!(a.harmonics[2] > 0.15 && a.harmonics[1] < 0.1, "{:?}", &a.harmonics[..6]);
        assert!(a.noise < 0.2);
        assert!(analyse(&vec![0.0; 48_000], sr).is_err());
    }

    #[test]
    fn sound_match_offers_three_scored_candidates_and_is_deterministic() {
        let sr = 48_000.0;
        let (x, _) = target(sr);
        let c = sound_match(&x, sr).unwrap();
        assert_eq!(c.len(), 3);
        assert!(c[0].score >= c[1].score && c[1].score >= c[2].score);
        // the Analog fit finds the square it came from, and scores high
        let an = c.iter().find(|c| c.name == "Analog").unwrap();
        assert_eq!(an.values[pr::index_of("osca_wave").unwrap()], 1.0);
        assert!(an.score > 60.0, "{}", an.score);
        assert!(c[0].score > 60.0);
        let again = sound_match(&x, sr).unwrap();
        assert_eq!(c.iter().map(|c| c.score).collect::<Vec<_>>(), again.iter().map(|c| c.score).collect::<Vec<_>>());
        // the Table candidate's table repeats the measured harmonics
        let t = c.iter().find(|c| c.name == "Table").unwrap();
        assert!(t.tables.is_some() && t.score > 40.0, "{}", t.score);
    }
}
