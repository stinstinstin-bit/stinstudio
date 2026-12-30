//! Zero-delay band-limited fractional stereo reads for mismatched clip playback rates.
//! The immutable coefficient bank is built before the realtime renderer starts. No allocation,
//! locking, trigonometry, or sample-rate-specific setup in the callback.
use std::sync::OnceLock;
const TAPS: usize = 96;
const PHASES: usize = 256;
const BINS: usize = 128;
const ROW: usize = (PHASES + 1) * TAPS;
static BANK: OnceLock<Box<[f32]>> = OnceLock::new();

pub(super) fn warm() {
    BANK.get_or_init(|| {
        let mut bank = Vec::with_capacity(BINS * ROW);
        let half = TAPS as f64 / 2.0;
        for bin in 1..=BINS {
            let cutoff = bin as f64 / BINS as f64;
            for p in 0..=PHASES {
                let frac = p as f64 / PHASES as f64;
                let mut w = [0.0f64; TAPS];
                for (k, v) in w.iter_mut().enumerate() {
                    let d = k as f64 - half + 1.0 - frac;
                    let u = (d / half + 1.0) * 0.5;
                    let a = std::f64::consts::PI * d * cutoff;
                    let sinc = if a.abs() < 1e-12 { 1.0 } else { a.sin() / a };
                    if (0.0..=1.0).contains(&u) {
                        let phase = std::f64::consts::TAU * u;
                        *v = sinc * (0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos());
                    }
                }
                let sum = w.iter().sum::<f64>();
                bank.extend(w.into_iter().map(|v| (v / sum) as f32));
            }
        }
        bank.into_boxed_slice()
    });
}

/// Choose a conservative cutoff, never above destination Nyquist; native-rate reads retain
/// their original exact fast path in clipmix. A row uses linear phase interpolation.
pub(super) fn kernel(step: f64) -> Option<&'static [f32]> {
    if !step.is_finite() || step <= 0.0 || (step - 1.0).abs() < 1e-12 {
        return None;
    }
    #[cfg(test)]
    warm();
    let bank = BANK.get().expect("clip resampler must be warmed before audio starts");
    let bin = ((0.97 / step.max(1.0) * BINS as f64).floor() as usize).clamp(1, BINS);
    Some(&bank[(bin - 1) * ROW..bin * ROW])
}

#[inline]
pub(super) fn sample(content: &[f32], pos: f64, table: &[f32]) -> (f32, f32) {
    let frames = content.len() / 2;
    if !pos.is_finite() || pos < 0.0 || pos >= frames as f64 {
        return (0.0, 0.0);
    }
    let i = pos as isize;
    let p = (pos - i as f64) * PHASES as f64;
    let a = (p as usize).min(PHASES - 1);
    let f = (p - a as f64) as f32;
    let (s0, s1) = (&table[a * TAPS..(a + 1) * TAPS], &table[(a + 1) * TAPS..(a + 2) * TAPS]);
    let start = i - TAPS as isize / 2 + 1;
    let (mut l, mut r) = (0.0f32, 0.0f32);
    if start >= 0 && start as usize + TAPS <= frames {
        let data = &content[2 * start as usize..2 * (start as usize + TAPS)];
        for ((v, &a), &b) in data.as_chunks::<2>().0.iter().zip(s0).zip(s1) {
            let w = a + (b - a) * f;
            l += v[0] * w;
            r += v[1] * w;
        }
    } else {
        for (k, (&a, &b)) in s0.iter().zip(s1).enumerate() {
            let j = start + k as isize;
            if j >= 0 && (j as usize) < frames {
                let w = a + (b - a) * f;
                l += content[2 * j as usize] * w;
                r += content[2 * j as usize + 1] * w;
            }
        }
    }
    (l, r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;
    fn amp(y: &[(f32, f32)], freq: f64, sr: f64, right: bool) -> f64 {
        let (s, c) = y.iter().enumerate().fold((0., 0.), |(s, c), (i, &(l, r))| {
            let x = if right { r } else { l } as f64;
            let t = TAU * freq * i as f64 / sr;
            (s + x * t.sin(), c + x * t.cos())
        });
        2. * s.hypot(c) / y.len() as f64
    }
    #[test]
    fn native_path_is_not_filtered_and_edges_are_finite() {
        assert!(kernel(1.0).is_none());
        let row = kernel(96000. / 44100.).unwrap();
        let a = [0.5, -0.5].repeat(256);
        assert_eq!(sample(&a, -0.1, row), (0., 0.));
        assert_eq!(sample(&a, 256., row), (0., 0.));
        let (l, r) = sample(&a, 128.3, row);
        assert!((l - 0.5).abs() < 1e-5 && (r + 0.5).abs() < 1e-5);
        assert!(sample(&a, 0., row).0.is_finite());
    }
    #[test]
    fn downsampling_rejects_ultrasonic_aliases_and_preserves_stereo_passband() {
        for sr in [48000., 96000., 192000.] {
            let dest = 44100.;
            let step = sr / dest;
            let upper = if sr == 48000. { 23500. } else { 30000. };
            let src: Vec<f32> = (0..sr as usize)
                .flat_map(|i| {
                    let t = i as f64 / sr;
                    [
                        (0.12 * (TAU * 1000. * t).sin() + 0.22 * (TAU * upper * t).sin() + 0.07 * (TAU * 15000. * t).sin()) as f32,
                        (0.16 * (TAU * 1700. * t).sin()) as f32,
                    ]
                })
                .collect();
            let row = kernel(step).unwrap();
            let y: Vec<_> = (4410..39690).map(|i| sample(&src, i as f64 * step, row)).collect();
            let base = amp(&y, 1000., dest, false);
            let alias = amp(&y, 44100. - upper, dest, false);
            let db = 20. * (alias / base).max(1e-20).log10();
            let hf = 20. * (amp(&y, 15000., dest, false) / 0.07).log10();
            assert!((base - 0.12).abs() < 0.0005, "{sr} passband {base}");
            assert!(hf.abs() < 0.2, "{sr} high passband {hf} dB");
            assert!((amp(&y, 1700., dest, true) - 0.16).abs() < 0.0005);
            assert!(amp(&y, 1700., dest, false) < 0.0001);
            assert!(db < -60., "{sr} alias {db} dB");
            println!("{sr} alias {db:.2} dB; 15k passband {hf:.3} dB");
        }
    }
}
