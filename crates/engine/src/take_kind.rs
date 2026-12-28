//! Fast offline vocal-vs-instrument classification for freshly recorded takes.
//!
//! Runs in `finalize_take` (off the audio thread) on at most the first ~8 seconds of active
//! audio so long recordings stay instant. Distinguishes:
//! - speech / rap (gliding pitch, short voiced runs) → [`TakeRole::Vocal`],
//! - singing (voiced pitch in human vocal range with natural vibrato/micro-glide and energy
//!   concentrated in the 300–3400 Hz formant band) → [`TakeRole::Vocal`],
//! - steady/wideband/percussive instruments (piano, synth, acoustic/electric guitar, drums) →
//!   [`TakeRole::Instrument`].

use std::f32::consts::TAU;
use std::sync::Arc;

use realfft::RealFftPlanner;

use crate::pitch;

/// Semantic role inferred for an unnamed recording track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeRole {
    Vocal,
    Instrument,
}

/// Rose/coral vocal shades — matches `ROLE_PALETTES.vocal` in `ui/src/lib/color.ts`.
pub const VOCAL_PALETTE: &[&str] = &["#ff8fc4", "#ff8fc4", "#ff8fc4", "#ff8fc4"];
/// Emerald/leaf instrument shades — matches `ROLE_PALETTES.guitar` in `ui/src/lib/color.ts`.
pub const INSTRUMENT_PALETTE: &[&str] = &["#d7b8f0", "#ffc2de", "#ffc2de"];

impl TakeRole {
    pub fn palette(self) -> &'static [&'static str] {
        match self {
            TakeRole::Vocal => VOCAL_PALETTE,
            TakeRole::Instrument => INSTRUMENT_PALETTE,
        }
    }

    pub fn track_base_name(self) -> &'static str {
        match self {
            TakeRole::Vocal => "Vocals",
            TakeRole::Instrument => "Instrument",
        }
    }

    pub fn take_prefix(self) -> &'static str {
        match self {
            TakeRole::Vocal => "Vocal Take",
            TakeRole::Instrument => "Instrument Take",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            TakeRole::Vocal => "vocal",
            TakeRole::Instrument => "guitar",
        }
    }
}

/// Whether `name` is an auto-generated default track name ("Track 7", or blank).
pub fn is_default_track_name(name: &str) -> bool {
    let s = name.trim();
    if s.is_empty() {
        return true;
    }
    let Some((prefix, num)) = s.rsplit_once(' ') else {
        return false;
    };
    let p = prefix.trim().to_lowercase();
    matches!(p.as_str(), "track" | "ścieżka" | "spur" | "дорожка") && !num.is_empty() && num.chars().all(|c| c.is_ascii_digit())
}

/// Picks the least-used shade in `palette` given colours already used on tracks.
pub fn next_palette_color(palette: &[&'static str], used: &[&str]) -> &'static str {
    let last = used.last().map(|s| s.to_ascii_lowercase());
    let mut best = palette[0];
    let mut best_n = usize::MAX;
    for &c in palette {
        if palette.len() > 1 && last.as_deref() == Some(c) {
            continue;
        }
        let n = used.iter().filter(|u| u.eq_ignore_ascii_case(c)).count();
        if n < best_n {
            best = c;
            best_n = n;
        }
    }
    best
}

const ANALYSIS_SR: u32 = 16_000;
const MAX_ANALYSIS_S: f32 = 8.0;
const HELD_S: f32 = 0.30;
const SPEECH_MAX_HELD: f32 = 0.14;

/// Downsamples interleaved stereo audio to mono at [`ANALYSIS_SR`], starting from the first
/// active audio (skipping silent lead-in) and capped at [`MAX_ANALYSIS_S`].
fn to_mono_16k(stereo: &[f32], sr: u32) -> Vec<f32> {
    let frames = stereo.len() / 2;
    if frames == 0 || sr == 0 {
        return Vec::new();
    }
    // Skip silent lead-in so recordings with >8s of pre-roll still classify the actual performance.
    let block = ((sr as usize) / 100).max(1); // ~10ms
    let mut active_start: Option<usize> = None;
    let mut pos = 0usize;
    while pos < frames {
        let end = (pos + block).min(frames);
        let mut energy = 0.0f32;
        for f in pos..end {
            let m = 0.5 * (stereo[f * 2] + stereo[f * 2 + 1]);
            energy += m * m;
        }
        if (energy / (end - pos) as f32).sqrt() > 2e-3 {
            let preroll = (sr as usize) / 20; // 50ms before onset
            active_start = Some(pos.saturating_sub(preroll));
            break;
        }
        pos = end;
    }
    let Some(start_frame) = active_start else {
        return Vec::new();
    };
    let avail = frames - start_frame;
    let max_in = ((MAX_ANALYSIS_S * sr as f32) as usize).min(avail);
    let step = sr as f64 / ANALYSIS_SR as f64;
    let out_len = ((max_in as f64 / step).floor() as usize).max(1);
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let rel = (i as f64 * step) as usize;
        let idx = start_frame + rel.min(max_in - 1);
        let l = stereo[idx * 2];
        let r = stereo[idx * 2 + 1];
        out.push(0.5 * (l + r));
    }
    out
}

/// Fraction of active spectral energy falling in the 300–3400 Hz vocal formant band.
fn vocal_band_ratio(mono: &[f32], sr: u32) -> f32 {
    const N: usize = 1024;
    const HOP: usize = 512;
    if mono.len() < N {
        return 0.0;
    }
    let mut planner = RealFftPlanner::<f32>::new();
    let fft: Arc<dyn realfft::RealToComplex<f32>> = planner.plan_fft_forward(N);
    let mut buf = vec![0.0f32; N];
    let mut spec = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let win: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (TAU * i as f32 / N as f32).cos()).collect();

    let bin_hz = sr as f32 / N as f32;
    let lo = (300.0 / bin_hz).round() as usize;
    let hi = ((3400.0 / bin_hz).round() as usize).min(spec.len().saturating_sub(1));

    let mut band = 0.0f64;
    let mut total = 0.0f64;
    let mut pos = 0usize;
    while pos + N <= mono.len() {
        let rms: f32 = (mono[pos..pos + N].iter().map(|&x| x * x).sum::<f32>() / N as f32).sqrt();
        if rms > 2e-3 {
            for i in 0..N {
                buf[i] = mono[pos + i] * win[i];
            }
            if fft.process_with_scratch(&mut buf, &mut spec, &mut scratch).is_ok() {
                for (k, c) in spec.iter().enumerate().skip(1) {
                    let p = f64::from(c.re * c.re + c.im * c.im);
                    total += p;
                    if k >= lo && k <= hi {
                        band += p;
                    }
                }
            }
        }
        pos += HOP;
    }
    if total <= 1e-12 {
        0.0
    } else {
        (band / total) as f32
    }
}

/// Classifies an interleaved stereo recording as [`TakeRole::Vocal`] or [`TakeRole::Instrument`].
pub fn classify_take(stereo: &[f32], sr: u32) -> TakeRole {
    let mono = to_mono_16k(stereo, sr);
    if mono.len() < 1024 {
        return TakeRole::Instrument;
    }
    let a = pitch::analyze(&mono, ANALYSIS_SR as f32);
    let curve = &a.curve;
    let live = a.levels.iter().filter(|&&l| l > 1e-3).count();
    if live == 0 {
        return TakeRole::Instrument;
    }

    let mut voiced_pitches = Vec::new();
    let mut jitter_sum = 0.0f32;
    let mut jitter_n = 0usize;
    let mut prev_voiced: Option<f32> = None;

    let min_run = (HELD_S * a.rate) as usize;
    let (mut held, mut start, mut sum) = (0usize, 0usize, 0.0f32);
    let close = |held: &mut usize, start: usize, end: usize| {
        if end.saturating_sub(start) >= min_run {
            *held += end - start;
        }
    };

    for (i, &c) in curve.iter().enumerate() {
        if c.is_finite() {
            voiced_pitches.push(c);
            if let Some(p) = prev_voiced {
                let d = (c - p).abs();
                if d < 2.0 {
                    jitter_sum += d;
                    jitter_n += 1;
                }
            }
            prev_voiced = Some(c);
        } else {
            prev_voiced = None;
        }

        let n = (i - start) as f32;
        let inside = c.is_finite() && (n == 0.0 || (c - sum / n).abs() <= 1.0);
        if inside {
            sum += c;
        } else {
            close(&mut held, start, i);
            start = i;
            sum = 0.0;
            if c.is_finite() {
                sum = c;
            } else {
                start = i + 1;
            }
        }
    }
    close(&mut held, start.min(curve.len()), curve.len());

    let voiced = voiced_pitches.len();
    let voiced_share = voiced as f32 / live as f32;
    if voiced == 0 || voiced_share < 0.08 {
        return TakeRole::Instrument;
    }

    let held_share = held as f32 / voiced as f32;
    if held_share < SPEECH_MAX_HELD {
        return TakeRole::Vocal;
    }

    voiced_pitches.sort_by(|x, y| x.total_cmp(y));
    let median_midi = voiced_pitches[voiced / 2];
    let in_vocal_range = (40.0..=76.0).contains(&median_midi);
    let jitter = if jitter_n > 0 { jitter_sum / jitter_n as f32 } else { 0.0 };
    let formant_ratio = vocal_band_ratio(&mono, ANALYSIS_SR);

    if in_vocal_range && formant_ratio >= 0.55 && jitter >= 0.015 {
        TakeRole::Vocal
    } else {
        TakeRole::Instrument
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_stereo(sr: u32, secs: f32, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
        let n = (sr as f32 * secs) as usize;
        let mut out = Vec::with_capacity(n * 2);
        for i in 0..n {
            let v = f(i as f32 / sr as f32);
            out.push(v);
            out.push(v);
        }
        out
    }

    #[test]
    fn speech_like_glides_resolve_as_vocal() {
        let sr = 44_100;
        let mut ph = 0.0f32;
        let stereo = synth_stereo(sr, 3.0, |t| {
            let f0 = 150.0 + 45.0 * (t * 8.0).sin() + 18.0 * (t * 21.0).sin();
            ph += f0 / sr as f32;
            if (t % 0.22) >= 0.16 {
                return 0.0;
            }
            (1..7).map(|k| (TAU * ph * k as f32).sin() / k as f32).sum::<f32>() * 0.25
        });
        assert_eq!(classify_take(&stereo, sr), TakeRole::Vocal);
    }

    #[test]
    fn singing_with_vibrato_and_formants_resolves_as_vocal() {
        let sr = 48_000;
        let mut ph = 0.0f32;
        let stereo = synth_stereo(sr, 3.0, |t| {
            let base = [220.0, 247.0, 262.0, 294.0][(t as usize) % 4];
            // 5.5 Hz ±45 ct vocal vibrato with energy emphasised in formant harmonics 2..6
            let f0 = base * 2.0f32.powf(0.45 / 12.0 * (TAU * 5.5 * t).sin());
            ph += f0 / sr as f32;
            (2..7).map(|k| (TAU * ph * k as f32).sin() / (k as f32 - 1.0)).sum::<f32>() * 0.18
        });
        assert_eq!(classify_take(&stereo, sr), TakeRole::Vocal);
    }

    #[test]
    fn steady_low_bass_or_synth_resolves_as_instrument() {
        let sr = 48_000;
        // Steady 65 Hz (C2) bass tone with zero pitch vibrato
        let stereo = synth_stereo(sr, 3.0, |t| (TAU * 65.4 * t).sin() * 0.4 + (TAU * 130.8 * t).sin() * 0.2);
        assert_eq!(classify_take(&stereo, sr), TakeRole::Instrument);
    }

    #[test]
    fn late_vocal_after_silent_lead_in_resolves_as_vocal() {
        let sr = 48_000;
        let mut ph = 0.0f32;
        // 9.0 seconds of silence before the singer starts — exceeds the 8s window from start.
        let stereo = synth_stereo(sr, 12.0, |t| {
            if t < 9.0 {
                return 0.0;
            }
            let lt = t - 9.0;
            let base = [220.0, 247.0, 262.0, 294.0][(lt as usize) % 4];
            let f0 = base * 2.0f32.powf(0.45 / 12.0 * (TAU * 5.5 * lt).sin());
            ph += f0 / sr as f32;
            (2..7).map(|k| (TAU * ph * k as f32).sin() / (k as f32 - 1.0)).sum::<f32>() * 0.18
        });
        assert_eq!(classify_take(&stereo, sr), TakeRole::Vocal);
    }

    #[test]
    fn default_track_name_detection() {
        assert!(is_default_track_name("Track 1"));
        assert!(is_default_track_name("Ścieżka 4"));
        assert!(is_default_track_name("   "));
        assert!(!is_default_track_name("Lead Vocal"));
    }
}
