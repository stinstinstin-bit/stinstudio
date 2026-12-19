//! The Table page's engine side: everything that makes or changes a user wavetable, run off
//! the audio thread, and the user-table slot the oscillators read (`Vertex::swap_data` with a
//! `Box<UserTables>`; table choices from 17 on are the user tables).
//!
//! - **Draw** and **Harmonics**: frames from drawn single cycles or harmonic levels.
//! - **Formula**: a frame from a closure of the phase and the frame position (the UI's formula
//!   language compiles to one; the bounded Formula VM of the modulation page is M3).
//! - **Morph**: in-between frames from two or more key frames, crossfaded or spectrally
//!   interpolated (each harmonic's power glides, so a morph does not thin out in the middle).
//! - **Process**: normalise, remove DC, reverse, invert, smooth (a gentle harmonic roll-off),
//!   align phases (every harmonic in sine phase).
//! - **Import** (four modes): fixed 2048-sample cycles, cycles cut at the detected pitch, the
//!   file split into N equal frames, or the whole file as one cycle.
//! - **Export**: every frame at 2048 points, one after another (a multi-frame WAV's data).
//!
//! Every user table is a `shared::wavetable::Table` (half-octave mips, frames shrink with
//! their content: 256 frames take about 7 MB), so it plays alias-free like the factory tables.
//! Speak (text to table), Resample from a track and the baked spectral warps are not built.

use crate::dsp::shared::wavetable::{Spectrum, Table, MAX_FRAMES, MAX_H};

use super::modes::{analyse_table, MAX_PARTIALS};

/// Points per frame for drawing, formulas, import and export.
pub const FRAME_LEN: usize = 2048;

/// The user tables the oscillators can pick (table choices 17 on), with their spectra for the
/// Spectral mode. Built off the audio thread.
#[derive(Default)]
pub struct UserTables {
    pub tables: Vec<Table>,
    pub spectra: Vec<Vec<[f32; MAX_PARTIALS]>>,
}

impl UserTables {
    /// Wraps `tables` (at most 8), analysing each for the Spectral mode.
    pub fn new(tables: Vec<Table>) -> Self {
        let tables: Vec<Table> = tables.into_iter().take(8).collect();
        let spectra = tables.iter().map(analyse_table).collect();
        UserTables { tables, spectra }
    }
}

/// A table from drawn cycles (each any length ≥ 8).
pub fn from_draw(cycles: &[Vec<f32>]) -> Table {
    let c: Vec<Vec<f32>> = cycles.iter().take(MAX_FRAMES).cloned().collect();
    Table::from_cycles("User", &c)
}

/// A table from harmonic levels (each frame: levels of harmonics 1, 2, 3, … in sine phase).
pub fn from_harmonics(frames: &[Vec<f32>]) -> Table {
    let s: Vec<Spectrum> = frames.iter().take(MAX_FRAMES).map(|f| f.iter().take(MAX_H).map(|&a| (a as f64, 0.0)).collect()).collect();
    Table::from_spectra("User", &s)
}

/// A table of `frames` frames from `f(phase 0..1, frame position 0..1)`; non-finite results
/// count as 0 and the result is clamped to ±4 before building.
pub fn from_formula(frames: usize, f: impl Fn(f32, f32) -> f32) -> Table {
    let n = frames.clamp(1, MAX_FRAMES);
    let cycles: Vec<Vec<f32>> = (0..n)
        .map(|k| {
            let pos = if n > 1 { k as f32 / (n - 1) as f32 } else { 0.0 };
            (0..FRAME_LEN)
                .map(|i| {
                    let y = f(i as f32 / FRAME_LEN as f32, pos);
                    if y.is_finite() {
                        y.clamp(-4.0, 4.0)
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect();
    Table::from_cycles("User", &cycles)
}

/// How [`morph`] fills between key frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Morph {
    Crossfade,
    Spectral,
}

/// `frames` frames gliding through the key frames (each a cycle of [`FRAME_LEN`] points).
pub fn morph(keys: &[Vec<f32>], frames: usize, how: Morph) -> Vec<Vec<f32>> {
    let n = frames.clamp(2, MAX_FRAMES);
    if keys.len() < 2 {
        return keys.to_vec();
    }
    let spec: Vec<Vec<(f32, f32)>> = keys.iter().map(|k| harmonics(k)).collect();
    (0..n)
        .map(|i| {
            let x = i as f32 / (n - 1) as f32 * (keys.len() - 1) as f32;
            let a = (x as usize).min(keys.len() - 2);
            let t = x - a as f32;
            match how {
                Morph::Crossfade => (0..FRAME_LEN).map(|j| at(&keys[a], j) * (1.0 - t) + at(&keys[a + 1], j) * t).collect(),
                Morph::Spectral => {
                    // power glides (so a morph keeps its level); each harmonic keeps the phase of
                    // the nearer key
                    let mut out = vec![0f32; FRAME_LEN];
                    for (h, (pa, pb)) in spec[a].iter().zip(&spec[a + 1]).enumerate() {
                        let m = (pa.0 * pa.0 * (1.0 - t) + pb.0 * pb.0 * t).sqrt();
                        let ph = if t < 0.5 { pa.1 } else { pb.1 };
                        if m < 1e-6 {
                            continue;
                        }
                        let k = (h + 1) as f32;
                        for (j, v) in out.iter_mut().enumerate() {
                            *v += m * (std::f32::consts::TAU * k * j as f32 / FRAME_LEN as f32 + ph).sin();
                        }
                    }
                    out
                }
            }
        })
        .collect()
}

fn at(c: &[f32], j: usize) -> f32 {
    if c.is_empty() {
        return 0.0;
    }
    let x = j as f32 / FRAME_LEN as f32 * c.len() as f32;
    let i = x as usize % c.len();
    let f = x - x.floor();
    c[i] + (c[(i + 1) % c.len()] - c[i]) * f
}

/// (magnitude, phase) of harmonics 1..64 of one cycle (a plain DFT; off the audio thread).
fn harmonics(c: &[f32]) -> Vec<(f32, f32)> {
    let n = c.len().max(1);
    (1..=64)
        .map(|h| {
            let (mut re, mut im) = (0f64, 0f64);
            for (i, &v) in c.iter().enumerate() {
                let a = std::f64::consts::TAU * h as f64 * i as f64 / n as f64;
                re += v as f64 * a.sin();
                im += v as f64 * a.cos();
            }
            let m = (re * re + im * im).sqrt() * 2.0 / n as f64;
            (m as f32, im.atan2(re) as f32)
        })
        .collect()
}

/// Table processing steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Process {
    Normalize,
    RemoveDc,
    Reverse,
    Invert,
    Smooth,
    AlignPhases,
}

/// Applies `op` to every frame in place.
pub fn process(frames: &mut [Vec<f32>], op: Process) {
    for f in frames.iter_mut() {
        if f.is_empty() {
            continue;
        }
        match op {
            Process::Normalize => {
                let pk = f.iter().fold(0f32, |m, v| m.max(v.abs()));
                if pk > 1e-9 {
                    f.iter_mut().for_each(|v| *v /= pk);
                }
            }
            Process::RemoveDc => {
                let m = f.iter().sum::<f32>() / f.len() as f32;
                f.iter_mut().for_each(|v| *v -= m);
            }
            Process::Reverse => f.reverse(),
            Process::Invert => f.iter_mut().for_each(|v| *v = -*v),
            Process::Smooth => {
                // a circular three-point average, twice
                for _ in 0..2 {
                    let c = f.clone();
                    let n = c.len();
                    for i in 0..n {
                        f[i] = 0.25 * c[(i + n - 1) % n] + 0.5 * c[i] + 0.25 * c[(i + 1) % n];
                    }
                }
            }
            Process::AlignPhases => {
                let h = harmonics(f);
                let n = f.len();
                for (i, v) in f.iter_mut().enumerate() {
                    *v = h
                        .iter()
                        .enumerate()
                        .map(|(k, &(m, _))| m * (std::f32::consts::TAU * (k + 1) as f32 * i as f32 / n as f32).sin())
                        .sum();
                }
            }
        }
    }
}

/// The four import modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Import {
    /// Consecutive 2048-sample cycles.
    FixedCycles,
    /// Cycles cut at the recording's detected pitch.
    Pitch,
    /// The file split into this many equal frames.
    Split(usize),
    /// The whole file as one cycle.
    Single,
}

/// Frames from mono audio at `sr` (at most 256).
pub fn import(audio: &[f32], sr: f32, how: Import) -> Vec<Vec<f32>> {
    if audio.len() < 8 {
        return vec![vec![0.0; FRAME_LEN]];
    }
    let cut = |len: usize| -> Vec<Vec<f32>> {
        let len = len.max(8);
        let n = (audio.len() / len).clamp(1, MAX_FRAMES);
        // spread the frames over the whole file
        let step = if n > 1 { (audio.len() - len) / (n - 1) } else { 0 };
        (0..n).map(|k| audio[k * step..(k * step + len).min(audio.len())].to_vec()).collect()
    };
    match how {
        Import::FixedCycles => cut(FRAME_LEN),
        Import::Split(n) => cut(audio.len() / n.clamp(1, MAX_FRAMES)),
        Import::Single => vec![audio.to_vec()],
        Import::Pitch => cut(detect_period(audio, sr).unwrap_or(FRAME_LEN)),
    }
}

/// The period (samples) of the strongest pitch between 30 Hz and 2 kHz (autocorrelation).
pub fn detect_period(x: &[f32], sr: f32) -> Option<usize> {
    let lo = (sr / 2000.0) as usize;
    let hi = ((sr / 30.0) as usize).min(x.len() / 2);
    if hi <= lo + 2 {
        return None;
    }
    let n = (x.len() - hi).min(8192);
    let e0: f32 = x[..n].iter().map(|v| v * v).sum();
    if e0 < 1e-9 {
        return None;
    }
    let mut best = (0usize, 0f32);
    for lag in lo..hi {
        let c: f32 = (0..n).map(|i| x[i] * x[i + lag]).sum::<f32>() / e0;
        if c > best.1 * 1.02 {
            best = (lag, c);
        }
    }
    (best.1 > 0.3).then_some(best.0)
}

/// Every frame at [`FRAME_LEN`] points, one after another (a multi-frame WAV's data).
pub fn export(t: &Table) -> Vec<f32> {
    let mut out = Vec::with_capacity(t.frames() * FRAME_LEN);
    for f in 0..t.frames() {
        for i in 0..FRAME_LEN {
            out.push(t.read_level(f, 0, i as f32 / FRAME_LEN as f32));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_import_export_round_trip_within_half_a_db() {
        let cycle: Vec<f32> = (0..FRAME_LEN).map(|i| (std::f32::consts::TAU * i as f32 / FRAME_LEN as f32).sin() * 0.5).collect();
        let t = from_draw(std::slice::from_ref(&cycle));
        let out = export(&t);
        let pk = out.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!((20.0 * pk.log10()).abs() < 0.5, "a drawn sine exports at full scale: {pk}");
        // import a 110 Hz saw by pitch: the cut cycles are 48000/110 samples long
        let saw: Vec<f32> = (0..48_000).map(|i| ((i as f32 * 110.0 / 48_000.0).fract() * 2.0 - 1.0) * 0.5).collect();
        let fr = import(&saw, 48_000.0, Import::Pitch);
        let p = fr[0].len() as f32;
        assert!((p - 48_000.0 / 110.0).abs() < 2.0, "period {p}");
        assert!(import(&saw, 48_000.0, Import::Split(16)).len() == 16);
    }

    #[test]
    fn a_256_frame_table_fits_in_8_mb_and_formulas_stay_bounded() {
        let t = from_formula(256, |p, x| {
            (std::f32::consts::TAU * p).sin() * (1.0 - x) + (p * 2.0 - 1.0) * x + f32::NAN * (p > 2.0) as u8 as f32
        });
        assert_eq!(t.frames(), 256);
        assert!(t.bytes() <= 8 * 1024 * 1024, "{} bytes", t.bytes());
        let wild = from_formula(4, |p, _| 1.0 / (p - 0.5));
        assert!(export(&wild).iter().all(|v| v.is_finite() && v.abs() <= 1.01));
    }

    #[test]
    fn spectral_morph_keeps_its_level_in_the_middle() {
        let sine: Vec<f32> = (0..FRAME_LEN).map(|i| (std::f32::consts::TAU * i as f32 / FRAME_LEN as f32).sin()).collect();
        let s3: Vec<f32> = (0..FRAME_LEN).map(|i| (std::f32::consts::TAU * 3.0 * i as f32 / FRAME_LEN as f32).sin()).collect();
        let m = morph(&[sine.clone(), s3.clone()], 5, Morph::Spectral);
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let c = morph(&[sine, s3], 5, Morph::Crossfade);
        assert!(rms(&m[2]) > 0.95 * rms(&m[0]), "spectral middle {} vs {}", rms(&m[2]), rms(&m[0]));
        assert!(rms(&c[2]) < 0.8 * rms(&c[0]), "a crossfade thins out (the reason for spectral)");
    }
}
