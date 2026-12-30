//! Time-stretching in the time domain, for material the spectral stretcher softens: drum loops
//! (`beats`), single-voice lines (`tones`) and pads or noise (`texture`). Each follows the same
//! warp anchors. Transposition is a resampling of the input before the stretch, so every reader
//! below runs at the recording's own speed.
use crate::WarpAnchor;

type Stereo = Vec<[f32; 2]>;

/// The piecewise-linear map between input and output frames.
struct Map<'a>(&'a [WarpAnchor]);

impl Map<'_> {
    fn walk(&self, x: f64, from: impl Fn(&WarpAnchor) -> f64, to: impl Fn(&WarpAnchor) -> f64) -> f64 {
        let i = self.0.partition_point(|a| from(a) <= x).clamp(1, self.0.len() - 1);
        let (a, b) = (&self.0[i - 1], &self.0[i]);
        to(a) + (x - from(a)) * (to(b) - to(a)) / (from(b) - from(a))
    }
    fn out_of(&self, at: f64) -> f64 {
        self.walk(at, |a| a.at, |a| a.to)
    }
    fn in_of(&self, to: f64) -> f64 {
        self.walk(to, |a| a.to, |a| a.at)
    }
}

/// Reads `input` at `rate` frames per output frame through a windowed sinc (no aliasing when the
/// pitch goes up). `rate` 1 copies.
fn resample(input: &[f32], rate: f64) -> Stereo {
    let src = input.as_chunks::<2>().0;
    if (rate - 1.0).abs() < 1e-9 {
        return src.to_vec();
    }
    const HALF: usize = 16;
    const STEPS: usize = 256;
    let cut = (1.0 / rate).min(1.0) * 0.97;
    let reach = (HALF as f64 / cut).ceil() as isize;
    // the kernel sampled at STEPS points per input frame, read with linear interpolation
    let table: Vec<f32> = (0..=(reach as usize + 1) * STEPS)
        .map(|i| {
            let x = i as f64 / STEPS as f64;
            let w = x / reach as f64;
            if w >= 1.0 {
                return 0.0;
            }
            let sinc = if x == 0.0 { 1.0 } else { (std::f64::consts::PI * x * cut).sin() / (std::f64::consts::PI * x * cut) };
            let c = (std::f64::consts::PI * w).cos();
            (cut * sinc * (0.42 + 0.5 * c + 0.08 * (2.0 * c * c - 1.0))) as f32
        })
        .collect();
    let n = (src.len() as f64 / rate).round() as usize;
    (0..n)
        .map(|k| {
            let x = k as f64 * rate;
            let i0 = x.floor() as isize;
            let mut s = [0.0f32; 2];
            for i in (i0 - reach + 1).max(0)..=(i0 + reach).min(src.len() as isize - 1) {
                let d = (x - i as f64).abs() * STEPS as f64;
                let (j, f) = (d as usize, d.fract() as f32);
                let g = table[j] + (table[j + 1] - table[j]) * f;
                s[0] += g * src[i as usize][0];
                s[1] += g * src[i as usize][1];
            }
            s
        })
        .collect()
}

/// Where hits start, in frames: jumps of the high-frequency energy against what came just before.
fn onsets(x: &[[f32; 2]], sr: u32) -> Vec<usize> {
    let hop = (sr as usize / 250).max(1);
    let level: Vec<f32> = x
        .chunks(hop)
        .scan([0.0f32; 2], |last, c| {
            let mut e = 0.0;
            for f in c {
                for ch in 0..2 {
                    let d = f[ch] - last[ch];
                    e += d * d + 0.02 * f[ch] * f[ch];
                    last[ch] = f[ch];
                }
            }
            Some((e / c.len() as f32).sqrt())
        })
        .collect();
    let peak = level.iter().copied().fold(0.0f32, f32::max);
    if peak < 1e-6 {
        return vec![];
    }
    let (back, gap) = (6usize, 12usize); // 24 ms before, 48 ms between hits
    let mut out: Vec<usize> = vec![];
    let mut last = None;
    for i in 0..level.len() {
        let before = level[i.saturating_sub(back)..i].iter().copied().fold(0.0f32, f32::max);
        let rises = level[i] > peak * 0.03 && level[i] > before * 1.8;
        if !rises || last.is_some_and(|l| i - l < gap) {
            continue;
        }
        last = Some(i);
        // to the sample: where the hop first leaves what was there before it
        let from = i * hop;
        let part = &x[from..(from + hop).min(x.len())];
        let top = part.iter().map(|f| f[0].abs().max(f[1].abs())).fold(0.0f32, f32::max);
        let at = part.iter().position(|f| f[0].abs().max(f[1].abs()) >= top * 0.25).unwrap_or(0);
        out.push(from + at);
    }
    out
}

fn mix_in(out: &mut Stereo, at: isize, f: [f32; 2], g: f32) {
    if let Some(o) = usize::try_from(at).ok().and_then(|i| out.get_mut(i)) {
        o[0] += f[0] * g;
        o[1] += f[1] * g;
    }
}

/// Cuts at every hit and plays each piece at its own speed from where the map puts it, so attacks
/// stay as recorded. A gap that opens is filled with the piece's own ending, back and forth;
/// `tail` 0..1 is how long that filling rings.
fn beats(x: &[[f32; 2]], sr: u32, map: &Map, out_len: usize, tail: f32) -> Stereo {
    let ms = |v: f64| (sr as f64 * v / 1000.0) as usize;
    let (pre, fade, longest) = (ms(3.0).max(2), ms(2.0).max(1), ms(500.0).max(1));
    let mut hits = onsets(x, sr);
    // a warp marker holds its moment even where no hit was found
    for a in &map.0[1..map.0.len() - 1] {
        let at = a.at.round() as usize;
        if hits.iter().all(|h| h.abs_diff(at) > ms(30.0)) {
            hits.push(at);
        }
    }
    hits.retain(|&h| h > pre && h + pre < x.len());
    hits.sort_unstable();
    let mut cuts = vec![0usize];
    for h in hits.into_iter().map(|h| h - pre).chain([x.len()]) {
        // sound without hits is cut too, or it would drift from the map
        let from = *cuts.last().unwrap();
        let n = (h - from).div_ceil(longest).max(1);
        cuts.extend((1..n).map(|k| from + (h - from) * k / n));
        if h > *cuts.last().unwrap() {
            cuts.push(h);
        }
    }
    let place = |c: usize| if c == 0 { 0 } else { map.out_of((c + pre).min(x.len()) as f64).round() as isize - pre as isize };
    let mut out = vec![[0.0f32; 2]; out_len];
    for w in cuts.windows(2) {
        let (from, to) = (w[0], w[1]);
        let start = place(from);
        let last = to >= x.len();
        let stop = if last { out_len as isize } else { place(to) + fade as isize };
        // the piece reads on into the fade, which ends before the next hit
        let end = if last { x.len() } else { (to + fade).min(x.len()) };
        let have = end - from;
        let turn = (have / 2).max(ms(20.0).min(have)).max(1); // length of the part that goes back and forth
        let ring = f64::from(tail).powi(2) * 2.0 * sr as f64;
        for i in 0..(stop - start).max(0) as usize {
            let (pos, mut g) = if i < have {
                (i, 1.0f32)
            } else {
                let k = (i - have) % (2 * turn);
                let back = if k < turn { k } else { 2 * turn - 1 - k };
                (have - 1 - back, if tail >= 1.0 { 1.0 } else { (-((i - have) as f64) / ring.max(ms(4.0) as f64)).exp() as f32 })
            };
            if from > 0 && i < fade {
                g *= (i as f32 + 0.5) / fade as f32;
            }
            let left = (stop - start) as usize - i;
            if !last && left <= fade {
                g *= (left as f32 - 0.5) / fade as f32;
            }
            mix_in(&mut out, start + i as isize, x[from + pos], g);
        }
    }
    out
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / n as f32).cos()).collect()
}

/// Overlapped grains, each taken where `pick(k, ideal input frame, the end of the grain before)` says.
fn grains(x: &[[f32; 2]], map: &Map, out_len: usize, hop: usize, mut pick: impl FnMut(isize, Option<isize>) -> isize) -> Stereo {
    let win = hann(2 * hop);
    let mut out = vec![[0.0f32; 2]; out_len];
    let mut before = None;
    for k in 0..=out_len.div_ceil(hop) {
        let at = (k as isize - 1) * hop as isize;
        // the grain's middle is the moment that must be in time
        let ideal = map.in_of(((at + hop as isize).max(0) as f64).min(out_len as f64)).round() as isize - hop as isize;
        let from = pick(ideal, before.map(|b: isize| b + hop as isize));
        for (i, &g) in win.iter().enumerate() {
            if let Some(&f) = usize::try_from(from + i as isize).ok().and_then(|p| x.get(p)) {
                mix_in(&mut out, at + i as isize, f, g);
            }
        }
        before = Some(from);
    }
    out
}

/// Repeats or drops whole waves of a single voice: each grain is slid to where it continues the
/// one before (WSOLA).
fn tones(x: &[[f32; 2]], sr: u32, map: &Map, out_len: usize, size: f32) -> Stereo {
    let hop = ((sr as f32 * (0.010 + 0.030 * size)) as usize).max(16);
    let reach = (sr as usize / 80).max(8) as isize; // ±12.5 ms: a whole wave down to 40 Hz
    let mono: Vec<f32> = x.iter().map(|f| f[0] + f[1]).collect();
    let read = |i: isize| usize::try_from(i).ok().and_then(|i| mono.get(i)).copied().unwrap_or(0.0);
    let score = |a: isize, b: isize, stride: usize| {
        let (mut ab, mut bb) = (0.0f32, 1e-9f32);
        for i in (0..2 * hop as isize).step_by(stride) {
            let (p, q) = (read(a + i), read(b + i));
            ab += p * q;
            bb += q * q;
        }
        ab / bb.sqrt()
    };
    let coarse = (sr as usize / 11_000).max(1);
    grains(x, map, out_len, hop, |ideal, next| {
        let Some(next) = next else { return ideal };
        let best = |range: &mut dyn Iterator<Item = isize>, stride| {
            range.map(|c| (score(next, c, stride), c)).fold((f32::MIN, ideal), |m, v| if v.0 > m.0 { v } else { m }).1
        };
        if (next - ideal).abs() <= 1 {
            return next; // already in time: go straight on
        }
        let c = best(&mut (ideal - reach..=ideal + reach).step_by(coarse), coarse);
        best(&mut (c - coarse as isize..=c + coarse as isize), 1)
    })
}

/// A cloud of grains around the moment that is due, scattered so none repeats as a buzz.
fn texture(x: &[[f32; 2]], sr: u32, map: &Map, out_len: usize, size: f32) -> Stereo {
    let hop = ((sr as f32 * (0.015 + 0.110 * size)) as usize).max(16);
    let mut seed = 0x2545_f491u32;
    let mut out = grains(x, map, out_len, hop, |ideal, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let room = (x.len() as isize - 2 * hop as isize).max(0);
        let r = (f64::from(seed) / f64::from(u32::MAX) - 0.5) * hop as f64;
        if ideal <= 0 || ideal >= room {
            ideal
        } else {
            (ideal + r as isize).clamp(0, room)
        }
    });
    // grains that do not line up add as power, not as amplitude
    out.iter_mut().for_each(|f| *f = [f[0] * 1.155, f[1] * 1.155]);
    out
}

/// Renders `input` through `anchors` (checked by the caller) at `semitones` with one of the
/// time-domain stretches. `amount` 0..1: the ring of `beats`, the grain size of the others.
pub(super) fn render(mode: crate::Mode, input: &[f32], sr: u32, anchors: &[WarpAnchor], semitones: f32, amount: f32) -> Vec<f32> {
    let rate = 2f64.powf(f64::from(semitones) / 12.0);
    let x = resample(input, rate);
    let anchors: Vec<WarpAnchor> = anchors.iter().map(|a| WarpAnchor { at: a.at / rate, to: a.to }).collect();
    let (map, out_len) = (Map(&anchors), anchors[anchors.len() - 1].to.round() as usize);
    let amount = amount.clamp(0.0, 1.0);
    let out = match mode {
        crate::Mode::Beats => beats(&x, sr, &map, out_len, amount),
        crate::Mode::Tones => tones(&x, sr, &map, out_len, amount),
        _ => texture(&x, sr, &map, out_len, amount),
    };
    out.into_iter().flatten().map(|v| if v.is_finite() { v } else { 0.0 }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{stretch_mode_stereo, Mode};
    const SR: u32 = 48_000;

    fn stereo(n: usize, f: impl Fn(usize) -> f32) -> Vec<f32> {
        (0..n).flat_map(|i| [f(i), f(i)]).collect()
    }
    /// Four decaying noise hits, half a second apart, the first at 0.1 s.
    fn drums() -> Vec<f32> {
        stereo(SR as usize * 2, |i| {
            let t = i as f32 / SR as f32 - 0.1;
            if t < 0.0 {
                return 0.0;
            }
            let s = (i as f32 * 12.9898).sin() * 43_758.547;
            (s - s.floor() - 0.5) * (-(t % 0.5) * 30.0).exp()
        })
    }
    fn sine(hz: f32) -> Vec<f32> {
        stereo(SR as usize, |i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / SR as f32).sin())
    }
    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }
    fn hz(x: &[f32]) -> f32 {
        let m: Vec<f32> = x.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
        let mid = &m[m.len() / 4..m.len() * 3 / 4];
        mid.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32 * SR as f32 / mid.len() as f32
    }

    #[test]
    fn every_mode_has_the_exact_length_and_is_finite() {
        for mode in [Mode::Smooth, Mode::Beats, Mode::Tones, Mode::Texture, Mode::Song, Mode::Voice] {
            for n in [0usize, 1, 7, 300, 20_000] {
                for (ratio, semis) in [(0.25, 0.0), (1.37, 0.0), (4.0, -24.0), (0.8, 24.0)] {
                    let out = stretch_mode_stereo(&stereo(n, |i| (i as f32 * 0.05).sin()), SR, ratio, &[], semis, mode, 0.5);
                    let out = out.unwrap_or_else(|e| panic!("{mode:?} {n} {ratio}: {e}"));
                    assert_eq!(out.len(), crate::out_frames(n, ratio) * 2, "{mode:?} {n} {ratio}");
                    assert!(out.iter().all(|v| v.is_finite()));
                }
            }
        }
    }

    #[test]
    fn spectral_modes_accept_nonzero_input_shorter_than_the_preroll() {
        // The exact stretcher seeks through its full input latency, even when
        // the input padded for a 4x output is shorter than that latency.
        for mode in [Mode::Smooth, Mode::Song, Mode::Voice] {
            for n in [1usize, 7, 300] {
                let input: Vec<f32> = (0..n).flat_map(|_| [0.25, -0.125]).collect();
                for semis in [-24.0, 0.0, 24.0] {
                    let out = stretch_mode_stereo(&input, SR, 4.0, &[], semis, mode, 0.5).unwrap();
                    assert_eq!(out.len(), n * 4 * 2, "{mode:?} {n} {semis}");
                    assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "{mode:?} {n} {semis}");
                }
            }
        }
    }

    #[test]
    fn beats_keeps_each_hit_as_recorded_and_on_time() {
        let x = drums();
        for ratio in [0.8f64, 1.5] {
            let out = stretch_mode_stereo(&x, SR, ratio, &[], 0.0, Mode::Beats, 0.5).unwrap();
            for k in 0..4 {
                let from = (0.1 + 0.5 * k as f64) * f64::from(SR);
                let (a, b) = (from.round() as usize, (from * ratio).round() as usize);
                let n = 2400;
                // the 50 ms from the hit, at the best alignment within 2 ms
                let err = (0..=192)
                    .map(|d| {
                        let b = b + d - 96;
                        let diff: Vec<f32> = (0..2 * n).map(|i| x[2 * a + i] - out[2 * b + i]).collect();
                        rms(&diff)
                    })
                    .fold(f32::MAX, f32::min);
                assert!(err < 0.02 * rms(&x[2 * a..2 * (a + n)]), "ratio {ratio}, hit {k}: {err}");
            }
        }
    }

    #[test]
    fn beats_lets_a_gap_ring_or_stay_silent() {
        let x = drums();
        let end = |tail| {
            let out = stretch_mode_stereo(&x, SR, 2.0, &[], 0.0, Mode::Beats, tail).unwrap();
            rms(&out[2 * 52_000..2 * 57_000])
        };
        assert!(end(0.0) <= end(1.0));
    }

    #[test]
    fn tones_and_texture_hold_the_pitch_and_the_level() {
        for mode in [Mode::Tones, Mode::Texture] {
            for (ratio, semis) in [(1.6, 0.0), (0.7, 0.0), (1.0, 7.0), (1.3, -5.0)] {
                let x = sine(220.0);
                let out = stretch_mode_stereo(&x, SR, ratio, &[], semis, mode, 0.5).unwrap();
                let want = 220.0 * 2f32.powf(semis / 12.0);
                if mode == Mode::Tones {
                    assert!((hz(&out) - want).abs() < want * 0.02, "{ratio} {semis}: {} for {want}", hz(&out));
                    let mid = &out[out.len() / 4..out.len() * 3 / 4];
                    assert!((rms(mid) / 0.3536 - 1.0).abs() < 0.08, "{ratio} {semis}: level {}", rms(mid));
                }
                assert!(rms(&out) > 0.12 && rms(&out) < 0.6, "{mode:?} {ratio} {semis}: {}", rms(&out));
            }
        }
    }

    #[test]
    fn markers_hold_their_moment_in_every_time_domain_mode() {
        let x = drums();
        let n = x.len() as f64 / 2.0;
        let a = |at: f64, to: f64| WarpAnchor { at, to };
        // the third hit (1.1 s) goes to 1.4 s
        let anchors = [a(0.0, 0.0), a(1.1 * 48_000.0, 1.4 * 48_000.0), a(n, n)];
        let out = stretch_mode_stereo(&x, SR, 1.0, &anchors, 0.0, Mode::Beats, 0.0).unwrap();
        let at = 2 * (1.4 * 48_000.0) as usize;
        assert!(rms(&out[at..at + 960]) > 5.0 * rms(&out[at - 1200..at - 400]).max(1e-4));
    }
}
