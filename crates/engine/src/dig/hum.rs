//! Hum: beatbox, tap or hum for a few seconds (into the mic, or any recorded clip) and find
//! what matches.
//!
//! - **Hits and rhythm**: every onset of the recording is classed by its sound (a low "boom"
//!   is a kick, a bright "ts" a hat, the rest a snare or clap) and placed on the sixteenth grid
//!   of the song's tempo (or of the tapping's own pulse); the grid goes to Pulse as notes on
//!   its lanes, and each role gets a library hit ([`beatbox_kit`]); loops whose rhythm is
//!   closest come up in [`match_rhythm`].
//! - **Melody**: the hummed notes (the engine's pitch tracker, [`crate::pitch::analyze`]) as
//!   steps from note to note; loops whose melody has the closest steps come first
//!   ([`match_contour`]). Steps are compared in scale steps, so neither the key you hum in nor
//!   major against minor matters. The notes themselves can go to the Piano roll.

use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use super::search::Library;
use super::{Role, STEPS};
use crate::dsp::suite::pulse::genres::{role as lane, ROLE_KEYS};
use crate::sample_info::SampleKind;

/// One hit of a beatbox or a tapped rhythm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tap {
    /// Seconds into the recording.
    pub time: f64,
    pub role: Role,
    /// Sixteenth of the bar it lands on (0…15).
    pub step: usize,
}

/// A hummed note.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumNote {
    pub start: f64,
    pub len: f64,
    /// MIDI, rounded to the nearest note.
    pub pitch: u8,
}

/// What Hum heard.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    pub taps: Vec<Tap>,
    /// Hits per sixteenth (0–9), all roles together.
    pub rhythm: Vec<u8>,
    pub notes: Vec<HumNote>,
    /// Semitone steps between the hummed notes.
    pub contour: Vec<i8>,
    /// The tempo the grid used.
    pub bpm: f64,
}

/// Onsets, in seconds: 5 ms frames whose level (of the sound, or of its first difference, which
/// hears a quiet hat under a loud kick) jumps 9 dB over the quietest of the 20 ms before and
/// sits within 45 dB of that signal's loudest, at least 70 ms apart.
fn onsets(mono: &[f32], sr: u32) -> Vec<f64> {
    let w = (sr as usize / 200).max(1);
    let db = |e: f32| 10.0 * (e + 1e-12).log10();
    let full: Vec<f32> = mono.chunks(w).map(|c| db(c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32)).collect();
    let mut prev = 0f32;
    let diff: Vec<f32> = mono
        .chunks(w)
        .map(|c| {
            let e = c
                .iter()
                .map(|v| {
                    let d = v - prev;
                    prev = *v;
                    d * d
                })
                .sum::<f32>();
            db(e / c.len() as f32)
        })
        .collect();
    let mut out: Vec<f64> = vec![];
    let gap = 70.0 / 1000.0;
    let mut last = f64::NEG_INFINITY;
    let (top_f, top_d) = (full.iter().copied().fold(-300.0f32, f32::max), diff.iter().copied().fold(-300.0f32, f32::max));
    for i in 0..full.len() {
        let lo = i.saturating_sub(4);
        // before the recording starts is silence: a hit on its first sample counts
        let before = |x: &[f32]| if i == 0 { -120.0 } else { x[lo..i].iter().copied().fold(f32::MAX, f32::min) };
        let jump = |x: &[f32], top: f32| x[i] > top - 45.0 && x[i] - before(x) >= 9.0;
        let t = (i * w) as f64 / f64::from(sr);
        if (jump(&full, top_f) || jump(&diff, top_d)) && t - last >= gap {
            out.push(t);
            last = t;
        }
    }
    out
}

/// The role a beatboxed hit sounds like, from its first 60 ms: low end → kick, bright → hat,
/// in between → snare (a clap when it rattles).
pub fn class_of(hit: &[f32], sr: u32) -> Role {
    let n = 2048usize.min(hit.len().next_power_of_two()).max(256);
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(n);
    let mut buf = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    for (i, b) in buf.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos();
        *b = hit.get(i).copied().unwrap_or(0.0) * w;
    }
    if fft.process(&mut buf, &mut spec).is_err() {
        return Role::Snare;
    }
    let bin = f64::from(sr) / n as f64;
    let (mut num, mut den, mut low) = (0f64, 0f64, 0f64);
    for (i, c) in spec.iter().enumerate().skip(1) {
        let (f, e) = (i as f64 * bin, f64::from(c.norm_sqr()));
        num += f * e;
        den += e;
        if f < 250.0 {
            low += e;
        }
    }
    if den <= 0.0 {
        return Role::Snare;
    }
    let (centroid, low) = (num / den, low / den);
    if low > 0.45 || centroid < 400.0 {
        Role::Kick
    } else if centroid > 4500.0 {
        Role::Hat
    } else {
        Role::Snare
    }
}

/// Listens to a recording (mono). `bpm`: the song's tempo for the grid; without one the
/// tapping's own pulse (the median gap between hits taken as an eighth or a sixteenth).
pub fn listen(mono: &[f32], sr: u32, bpm: Option<f64>) -> Heard {
    let sr = sr.max(1);
    let times = onsets(mono, sr);
    let bpm = bpm.filter(|b| *b > 0.0).unwrap_or_else(|| {
        let mut gaps: Vec<f64> = times.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 0.05).collect();
        gaps.sort_by(f64::total_cmp);
        let g = gaps.get(gaps.len() / 2).copied().unwrap_or(0.25);
        // the median gap as an eighth note (taps at 120 are 0.25 s apart), folded into 90…180
        let mut b = 30.0 / g;
        while b < 90.0 {
            b *= 2.0;
        }
        while b > 180.0 {
            b /= 2.0;
        }
        b
    });
    let six = 60.0 / bpm / 4.0;
    let t0 = times.first().copied().unwrap_or(0.0);
    let win = (f64::from(sr) * 0.06) as usize;
    let taps: Vec<Tap> = times
        .iter()
        .map(|&t| {
            let a = ((t - 0.005).max(0.0) * f64::from(sr)) as usize;
            let hit = &mono[a.min(mono.len())..(a + win).min(mono.len())];
            Tap { time: t, role: class_of(hit, sr), step: (((t - t0) / six).round() as i64).rem_euclid(STEPS as i64) as usize }
        })
        .collect();
    let mut grid = [0u8; STEPS];
    for t in &taps {
        grid[t.step] = 9;
    }
    let pa = crate::pitch::analyze(mono, sr as f32);
    let notes: Vec<HumNote> = pa
        .notes
        .iter()
        .filter(|n| n.end - n.start >= 0.08)
        .map(|n| HumNote { start: n.start, len: n.end - n.start, pitch: n.pitch.round().clamp(0.0, 127.0) as u8 })
        .collect();
    let contour = notes.windows(2).map(|w| (i32::from(w[1].pitch) - i32::from(w[0].pitch)).clamp(-24, 24) as i8).collect();
    Heard { taps, rhythm: if times.is_empty() { vec![] } else { grid.to_vec() }, notes, contour, bpm }
}

/// A semitone step as scale steps (a whole or half tone is one step, a third two, a fifth
/// four, an octave seven), so a line hummed in major matches the same line in minor.
fn scale_step(s: i8) -> i32 {
    let s = i32::from(s);
    let a = s.abs();
    let st = match a {
        0 => 0,
        1 | 2 => 1,
        3 | 4 => 2,
        5 => 3,
        6 | 7 => 4,
        8 | 9 => 5,
        10 | 11 => 6,
        _ => 7 + (a - 12) * 7 / 12,
    };
    st * s.signum()
}

/// How far apart two melodies' steps are (lower is closer): the best alignment of the shorter
/// inside the longer, mean difference in scale steps, at least three steps overlapping.
pub fn contour_distance(a: &[i8], b: &[i8]) -> f32 {
    let (a, b): (Vec<i32>, Vec<i32>) = (a.iter().map(|s| scale_step(*s)).collect(), b.iter().map(|s| scale_step(*s)).collect());
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    if short.len() < 3 {
        return f32::MAX;
    }
    let mut best = f32::MAX;
    for off in 0..=(long.len() - short.len()) {
        let d: f32 = short.iter().zip(&long[off..]).map(|(x, y)| ((x - y).abs().min(4)) as f32).sum::<f32>() / short.len() as f32;
        best = best.min(d);
    }
    best
}

/// The `n` tonal loops whose melody is closest to `contour`, closest first, with the distance.
pub fn match_contour(lib: &Library, contour: &[i8], n: usize) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = lib
        .sounds
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let f = s.facts().filter(|f| f.contour.len() >= 3)?;
            let d = contour_distance(contour, &f.contour);
            (d < f32::MAX).then_some((i, d))
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

/// The `n` loops whose rhythm is closest to `rhythm` (cosine similarity, 1 = the same), best
/// first; only `roles` when not empty.
pub fn match_rhythm(lib: &Library, rhythm: &[u8], roles: &[Role], n: usize) -> Vec<(usize, f32)> {
    if rhythm.len() != STEPS || rhythm.iter().all(|v| *v == 0) {
        return vec![];
    }
    let q: Vec<f32> = rhythm.iter().map(|v| f32::from(*v)).collect();
    let qn = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    let mut out: Vec<(usize, f32)> = lib
        .sounds
        .iter()
        .enumerate()
        .filter(|(_, s)| s.info.kind == SampleKind::Loop)
        .filter_map(|(i, s)| {
            let f = s.facts().filter(|f| f.rhythm.len() == STEPS && (roles.is_empty() || roles.contains(&f.role)))?;
            let r: Vec<f32> = f.rhythm.iter().map(|v| f32::from(*v)).collect();
            let rn = r.iter().map(|v| v * v).sum::<f32>().sqrt();
            let dot: f32 = q.iter().zip(&r).map(|(a, b)| a * b).sum();
            Some((i, dot / (qn * rn).max(1e-6)))
        })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

/// The Pulse lane a beatboxed role plays.
pub fn lane_of(r: Role) -> usize {
    match r {
        Role::Kick => lane::KICK,
        Role::Hat => lane::CH,
        Role::OpenHat => lane::OH,
        Role::Clap => lane::CLAP,
        _ => lane::SNARE,
    }
}

/// The tapped rhythm as Pulse notes: (sixteenth of the bar, MIDI key of the lane).
pub fn pulse_notes(h: &Heard) -> Vec<(usize, u8)> {
    let mut out: Vec<(usize, u8)> = h.taps.iter().map(|t| (t.step, ROLE_KEYS[lane_of(t.role)])).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Beatbox to kit: for each role that was beatboxed, the library one-shot of that role whose
/// brightness is closest to the median of that role's one-shots (a typical one, not an
/// oddity), so the beatbox plays back on real drums at once.
pub fn beatbox_kit(lib: &Library, h: &Heard) -> Vec<(Role, Option<usize>)> {
    let mut roles: Vec<Role> = h.taps.iter().map(|t| t.role).collect();
    roles.sort();
    roles.dedup();
    roles
        .into_iter()
        .map(|r| {
            let mut c: Vec<(f32, usize)> = lib
                .sounds
                .iter()
                .enumerate()
                .filter(|(_, s)| s.info.kind == SampleKind::OneShot && s.role() == r)
                .filter_map(|(i, s)| s.facts().map(|f| (f.bright, i)))
                .collect();
            c.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            (r, c.get(c.len() / 2).map(|x| x.1))
        })
        .collect()
}
