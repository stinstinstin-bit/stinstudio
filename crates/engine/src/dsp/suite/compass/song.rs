//! Song analysis: the shared groundwork the plan lists for Keystone, Compass, Dig, Lens and
//! Styles. One pass over a stereo mix (the project's own render, or a reference file) gives,
//! per bar: loudness (the engine's K-weighting, as Lens measures), busyness (the onset envelope
//! of `music.rs`), brightness, sub energy, a 9-band spectrum and a chroma; and for the song: key
//! (`music::estimate_key`), a chord per bar, sections on the phrase grid, an energy curve
//! (1–10 per bar), and the loudness summary of the engine's loudness meter (the meter Lens runs).
//!
//! Never on the audio thread: [`analyze`] allocates freely, checks `cancel` between stages, and
//! is meant to run on a worker ([`SongWorker`]) with results kept in a [`SongCache`] keyed by the
//! audio's content, so asking twice costs nothing.
//!
//! Calling it from another tool (Dig, Keystone): build a [`SongJob`] from interleaved stereo
//! and, for a project, its [`Grid`] (`Grid::of_project`); read `key`, `energy`, `sections` or
//! `bars` off the result. Without a grid the tempo and downbeat are estimated (a reference song).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use parking_lot::Mutex;
use realfft::RealFftPlanner;
use serde::Serialize;

use super::sections::{Section, SectionKind};
use crate::music::{self, KeyEstimate};
use crate::processor::{ProcessCtx, Processor, METERS};

/// Spectrum bands over time (Hz edges): sub, bass, low mids, mids, upper mids, presence, high,
/// brilliance, air.
pub const BANDS: usize = 9;
pub const BAND_EDGES: [f32; BANDS + 1] = [20.0, 60.0, 120.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 20000.0];
pub const BAND_NAMES: [&str; BANDS] = ["Sub", "Bass", "Low mids", "Mids", "Upper mids", "Presence", "High", "Brilliance", "Air"];
/// "Low end" for the energy curve: the kick's and the bass's fundamentals.
const SUB_LO: f32 = 30.0;
const SUB_HI: f32 = 120.0;
/// What reads as silence (LUFS / dB).
pub const SILENT: f32 = -70.0;
/// Shortest section the detector makes, in bars.
pub const MIN_SECTION_BARS: u32 = 4;

/// Where the bars are: the start of every bar in seconds of the audio, and the end of the last.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grid {
    /// `bars + 1` times in seconds (bar `i` is `secs[i]..secs[i + 1]`).
    pub secs: Vec<f64>,
    /// The project beat at each of those times (a reference song counts its own beats).
    pub beats: Vec<f64>,
    /// Tempo at the first bar.
    pub bpm: f64,
    pub beats_per_bar: f64,
}

impl Grid {
    /// A steady tempo from `downbeat` seconds; whole bars before it count backwards so bar 0
    /// starts within the first bar of audio, and the last bar ends at or after `duration`.
    pub fn constant(bpm: f64, downbeat: f64, beats_per_bar: f64, duration: f64) -> Grid {
        let bpm = bpm.clamp(music::MIN_BPM, music::MAX_BPM);
        let bpb = beats_per_bar.clamp(1.0, 16.0);
        let bar = 60.0 / bpm * bpb;
        // bar 0 starts within a quarter bar before the audio and three quarters after its start,
        // so a downbeat measured a hair late does not push the first bar out
        let first = downbeat - ((downbeat + 0.25 * bar) / bar).floor() * bar;
        let n = (((duration - first) / bar).ceil().max(1.0) as usize).min(20_000);
        let secs: Vec<f64> = (0..=n).map(|i| first + i as f64 * bar).collect();
        let beats = (0..=n).map(|i| i as f64 * bpb).collect();
        Grid { secs, beats, bpm, beats_per_bar: bpb }
    }

    /// The project's own bars from beat 0 to `end_beat`, through its tempo and signature maps
    /// (a tempo ramp makes bars of different lengths; a signature change makes bars of
    /// different beat counts).
    pub fn of_project(p: &crate::model::Project, end_beat: f64) -> Grid {
        let tm = p.tempo_map();
        let sm = p.sig_map();
        let mut beats = vec![0.0];
        let mut bar = 0.0;
        while *beats.last().unwrap() < end_beat - 1e-6 && beats.len() < 20_000 {
            bar += 1.0;
            beats.push(sm.beat_at_bar(bar));
        }
        if beats.len() < 2 {
            beats.push(sm.beat_at_bar(1.0));
        }
        let secs = beats.iter().map(|&b| tm.seconds_at(b)).collect();
        Grid { secs, beats, bpm: tm.bpm_at(0.0), beats_per_bar: sm.bar_beats_at(0.0) }
    }

    pub fn bars(&self) -> usize {
        self.secs.len().saturating_sub(1)
    }

    /// The bar `t` seconds fall in (clamped to the grid).
    pub fn bar_of(&self, t: f64) -> usize {
        let n = self.bars();
        if n == 0 {
            return 0;
        }
        self.secs[1..n].partition_point(|&s| s <= t)
    }
}

/// What one bar sounds like.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarFeatures {
    /// Start of the bar, seconds of the audio and project beats.
    pub start: f64,
    pub beat: f64,
    /// Mean K-weighted loudness over the bar (LUFS, ungated; [`SILENT`] at the floor).
    pub lufs: f32,
    /// Busyness: the mean onset strength (spectral flux) over the bar, 0..1 of the song's busiest bar.
    pub busy: f32,
    /// Spectral centroid (Hz).
    pub centroid: f32,
    /// Energy 30–120 Hz (dB, full scale).
    pub sub_db: f32,
    /// Level per band (dB, full scale), [`BAND_EDGES`].
    pub bands: [f32; BANDS],
    /// Playlist tracks playing in the bar (0 when the caller did not say).
    pub layers: u32,
    /// Low end (20–120 Hz) between the beats against on the beats (dB): a kick alone decays
    /// before the off-beat (far below 0), a bassline fills it (near 0).
    pub low_off: f32,
    /// The loudest band from 250 Hz to 2 kHz against the bar's loudness (dB): pitched parts.
    pub tonal: f32,
}

/// Off-beat low end above this (dB against the on-beat) is a bassline.
pub const BASS_OFF_DB: f32 = -9.0;
/// Mid bands this close to the bar's loudness (dB) are music (chords, leads, vocals).
pub const TONAL_DB: f32 = -15.0;

/// Bars quieter than this (LUFS) are silence before or after the music: 45 LU under the loudest.
pub fn live_floor(bars: &[BarFeatures]) -> f32 {
    let loudest = bars.iter().map(|b| b.lufs).fold(SILENT, f32::max);
    (loudest - 45.0).max(SILENT + 1.0)
}

impl BarFeatures {
    /// Drums only: no bassline and no pitched parts (a DJ's mix-in and mix-out bars).
    pub fn beat_only(&self) -> bool {
        self.lufs > SILENT + 1.0 && self.low_off < BASS_OFF_DB && self.tonal < TONAL_DB
    }

    pub fn has_bass(&self) -> bool {
        self.lufs > SILENT + 1.0 && self.low_off >= BASS_OFF_DB
    }
}

/// The chord a bar mostly plays.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarChord {
    pub bar: u32,
    pub root: u8,
    pub minor: bool,
    pub name: String,
    /// 0..1: how clearly the bar's pitch classes are this triad.
    pub confidence: f32,
}

/// The song's loudness, read off the engine's loudness meter after one pass (what Lens shows).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongLoudness {
    pub integrated: f32,
    pub range: f32,
    pub true_peak: f32,
    pub short_max: f32,
}

/// A detected section, with how hard it hits.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongSection {
    #[serde(flatten)]
    pub section: Section,
    /// Mean energy over its bars (1–10).
    pub energy: f32,
    /// Start in seconds of the audio.
    pub start_sec: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongAnalysis {
    pub sample_rate: u32,
    pub duration: f64,
    pub grid: Grid,
    /// The tempo was measured (a reference song) rather than taken from the project.
    pub tempo_measured: bool,
    pub bars: Vec<BarFeatures>,
    /// 1–10 per bar.
    pub energy: Vec<f32>,
    /// One number for the whole song, 1–10 (DJ software's "energy level").
    pub song_energy: u8,
    pub key: Option<KeyEstimate>,
    pub chords: Vec<Option<BarChord>>,
    pub sections: Vec<SongSection>,
    pub loudness: SongLoudness,
    /// Mean level per band relative to the song's loudness (dB): its tonal balance.
    pub tonal: [f32; BANDS],
    /// How hard the first downbeat of the music hits against the beats that follow it (onset
    /// strength ratio; under 0.5 a DJ cannot hear where the one is).
    pub first_hit: f32,
}

impl SongAnalysis {
    /// The song key as (root, minor), for tools that take one (Dig, Keystone).
    pub fn song_key(&self) -> Option<(u8, bool)> {
        self.key.as_ref().map(|k| (k.root, k.minor))
    }

    /// Energy at a bar (1 outside the song).
    pub fn energy_at(&self, bar: usize) -> f32 {
        self.energy.get(bar).copied().unwrap_or(1.0)
    }

    /// The section a bar is in.
    pub fn section_at(&self, bar: u32) -> Option<&SongSection> {
        self.sections.iter().find(|s| bar >= s.section.start_bar && bar < s.section.end_bar())
    }

    /// Chord names over bars `a..b`: one cycle of the progression the bars repeat, neighbours
    /// that are the same chord folded ("Am Dm E Am" played twice reads "Am Dm E Am").
    pub fn chords_in(&self, a: u32, b: u32) -> Vec<String> {
        let seq: Vec<Option<&str>> =
            (a..b).map(|i| self.chords.get(i as usize).and_then(|c| c.as_ref()).map(|c| c.name.as_str())).collect();
        let period = (1..=seq.len() / 2).find(|&p| (p..seq.len()).all(|i| seq[i] == seq[i % p])).unwrap_or(seq.len());
        let mut out: Vec<String> = Vec::new();
        for c in seq[..period].iter().flatten() {
            if out.last().map(String::as_str) != Some(*c) {
                out.push(c.to_string());
            }
        }
        out
    }
}

/// One analysis to run.
#[derive(Clone)]
pub struct SongJob {
    /// Interleaved stereo.
    pub audio: Arc<Vec<f32>>,
    pub sample_rate: u32,
    /// The project's bars; `None` measures tempo and downbeat (a reference).
    pub grid: Option<Grid>,
    /// Playlist tracks playing per bar, when known (adds the "layers" term to energy).
    pub layers: Option<Vec<u32>>,
}

impl SongJob {
    /// What identifies the result: the audio's content, its rate and the grid.
    pub fn key(&self) -> u64 {
        let mut h = Fnv::new();
        h.u64(self.sample_rate as u64);
        h.u64(self.audio.len() as u64);
        // every sample on short audio, a dense stride on long audio (an edit anywhere still
        // changes the mix's length or one of ~4 M samples; a project caller adds its revision)
        let stride = (self.audio.len() / 4_000_000).max(1);
        for v in self.audio.iter().step_by(stride) {
            h.u64(v.to_bits() as u64);
        }
        if let Some(g) = &self.grid {
            for v in g.secs.iter().chain(&g.beats) {
                h.u64(v.to_bits());
            }
        }
        if let Some(l) = &self.layers {
            for v in l {
                h.u64(*v as u64);
            }
        }
        h.0
    }
}

struct Fnv(u64);
impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

fn cancelled(c: &AtomicBool) -> Result<(), String> {
    if c.load(Ordering::Relaxed) {
        Err(crate::errors::ERR_CANCELLED.into())
    } else {
        Ok(())
    }
}

fn db(p: f64) -> f32 {
    if p > 1e-12 {
        ((10.0 * p.log10()) as f32).max(SILENT)
    } else {
        SILENT
    }
}

/// Analyses one song. Off the audio thread only; `Err("cancelled")` once `cancel` is set.
pub fn analyze(job: &SongJob, cancel: &AtomicBool) -> Result<SongAnalysis, String> {
    let sr = job.sample_rate.max(8000);
    let frames = job.audio.len() / 2;
    let duration = frames as f64 / sr as f64;
    let mono: Vec<f32> = job.audio.as_chunks::<2>().0.iter().map(|f| (f[0] + f[1]) * 0.5).collect();
    let mut planner = RealFftPlanner::<f32>::new();
    cancelled(cancel)?;
    let onset = Onset::of(&mono, sr, &mut planner);
    cancelled(cancel)?;
    let spec = Spectra::of(&mono, sr, &mut planner);
    cancelled(cancel)?;
    let (grid, tempo_measured) = match &job.grid {
        Some(g) if g.bars() > 0 => (g.clone(), false),
        _ => {
            let est = music::estimate_tempo(&onset.env, onset.fps, &mut planner);
            let (bpm, first_beat) = est.map_or((120.0, 0.0), |t| (t.bpm, (t.first_beat + onset.t0).max(0.0)));
            let down = downbeat(&spec, &onset, bpm, first_beat, 4);
            (Grid::constant(bpm, down, 4.0, duration), true)
        }
    };
    let n = grid.bars();
    cancelled(cancel)?;
    // per-bar loudness through the engine's K-weighting
    let lufs = bar_loudness(&job.audio, sr, &grid);
    cancelled(cancel)?;
    let loudness = song_loudness(&job.audio, sr);
    cancelled(cancel)?;
    let (chroma, chroma_rate, tuning) = music::chroma_frames(&mono, sr, &mut planner);
    drop(mono);
    // per-bar features; busyness weighs the whole onset envelope and the hats' and shakers' flux
    // alike, so a lone kick is not busy
    let onset_max = onset.env.iter().copied().fold(1e-9f32, f32::max);
    let flux_max = spec.hi_flux.iter().copied().fold(1e-9f32, f32::max);
    let mut bars = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (grid.secs[i], grid.secs[i + 1]);
        let busy = onset.mean(a, b) / onset_max + spec.flux(a, b) / flux_max;
        let (bands, centroid, sub) = spec.bar(a, b);
        let lufs_i = lufs[i];
        let tonal = bands[3..6].iter().copied().fold(SILENT, f32::max) - lufs_i.max(SILENT);
        let low_off = spec.low_off(a, b, (grid.beats[i + 1] - grid.beats[i]).round().max(1.0) as usize);
        bars.push(BarFeatures {
            start: a,
            beat: grid.beats[i],
            lufs: lufs[i],
            busy,
            centroid,
            sub_db: sub,
            bands,
            layers: job.layers.as_ref().and_then(|l| l.get(i).copied()).unwrap_or(0),
            low_off,
            tonal,
        });
    }
    let busy_max = bars.iter().map(|b| b.busy).fold(0f32, f32::max);
    if busy_max > 0.0 {
        bars.iter_mut().for_each(|b| b.busy /= busy_max);
    }
    let energy = energy_curve(&bars, job.layers.is_some());
    // key over the whole song; a chord per bar
    let src = music::SourceMusic { tempo: None, chroma, chroma_rate, tuning_cents: tuning };
    let (total, _) = src.chroma_sum(0.0, duration);
    let key = music::estimate_key(&total, tuning);
    let flats = key.as_ref().is_some_and(|k| crate::chords::key_uses_flats(k.root, k.minor));
    let chords = (0..n)
        .map(|i| {
            let (c, frames) = src.chroma_sum(grid.secs[i], grid.secs[i + 1]);
            // pitched parts above the kick (250 Hz–2 kHz) carry the harmony; a drum-only bar has none
            let tonal = bars[i].tonal > TONAL_DB;
            (frames > 0 && tonal).then(|| bar_chord(i as u32, &c, flats)).flatten()
        })
        .collect();
    cancelled(cancel)?;
    let sections = detect_sections(&bars, &energy)
        .into_iter()
        .map(|section| {
            let e = &energy[section.start_bar as usize..section.end_bar() as usize];
            let energy = e.iter().sum::<f32>() / e.len().max(1) as f32;
            let start_sec = grid.secs[section.start_bar as usize];
            SongSection { section, energy, start_sec }
        })
        .collect();
    let tonal = tonal_balance(&bars);
    let song_energy = song_energy(&energy, &loudness);
    let first_hit = first_hit(&bars, &grid, &onset);
    Ok(SongAnalysis {
        sample_rate: sr,
        duration,
        grid,
        tempo_measured,
        bars,
        energy,
        song_energy,
        key,
        chords,
        sections,
        loudness,
        tonal,
        first_hit,
    })
}

/// The first downbeat of the music's hit against the mean hit on the beats of its first 8 bars.
fn first_hit(bars: &[BarFeatures], grid: &Grid, onset: &Onset) -> f32 {
    let Some(first) = bars.iter().position(|b| b.lufs > SILENT + 1.0) else { return 0.0 };
    let peak = |t: f64| onset.peak(t - 0.04, t + 0.04);
    let end = (first + 8).min(grid.bars());
    let mut hits = vec![];
    for b in first..end {
        let beats = (grid.beats[b + 1] - grid.beats[b]).round().max(1.0) as usize;
        let len = (grid.secs[b + 1] - grid.secs[b]) / beats as f64;
        hits.extend((0..beats).map(|k| peak(grid.secs[b] + k as f64 * len)));
    }
    let mean = hits.iter().skip(1).sum::<f32>() / hits.len().saturating_sub(1).max(1) as f32;
    if mean <= 1e-9 {
        return if hits.first().is_some_and(|h| *h > 0.0) { 1.0 } else { 0.0 };
    }
    peak(grid.secs[first]) / mean
}

/// `music::onset_envelope` over the audio padded by one window, so an onset at 0 s gets its
/// frames too. Frame `i` is centred on `i / fps + t0` seconds of the audio (`t0` < 0).
struct Onset {
    env: Vec<f32>,
    fps: f64,
    t0: f64,
}

impl Onset {
    fn of(mono: &[f32], sr: u32, planner: &mut RealFftPlanner<f32>) -> Onset {
        let n_fft = if sr <= 50_000 { 2048 } else { 4096 };
        let mut padded = vec![0f32; n_fft];
        padded.extend_from_slice(mono);
        let (env, fps) = music::onset_envelope(&padded, sr, planner);
        Onset { env, fps, t0: -(n_fft as f64 / 2.0) / sr as f64 }
    }

    /// Frames from `a` to `b` seconds.
    fn span(&self, a: f64, b: f64) -> &[f32] {
        let i0 = (((a - self.t0) * self.fps).floor().max(0.0) as usize).min(self.env.len());
        let i1 = (((b - self.t0) * self.fps).ceil().max(0.0) as usize).clamp(i0, self.env.len());
        &self.env[i0..i1]
    }

    fn mean(&self, a: f64, b: f64) -> f32 {
        let s = self.span(a, b);
        if s.is_empty() {
            0.0
        } else {
            s.iter().sum::<f32>() / s.len() as f32
        }
    }

    fn peak(&self, a: f64, b: f64) -> f32 {
        self.span(a, b).iter().copied().fold(0f32, f32::max)
    }
}

/// Short-time spectra summarised per frame: band powers, centroid, sub power.
struct Spectra {
    rate: f64,
    bands: Vec<[f32; BANDS]>,
    centroid_num: Vec<f32>,
    total: Vec<f32>,
    sub: Vec<f32>,
    /// Rising magnitude above 2 kHz from the frame before (hats, shakers, snares).
    hi_flux: Vec<f32>,
}

impl Spectra {
    fn of(mono: &[f32], sr: u32, planner: &mut RealFftPlanner<f32>) -> Spectra {
        let sr_f = sr as f64;
        let n_fft = ((sr_f * 0.043) as usize).next_power_of_two().max(512);
        let hop = n_fft / 2;
        let mut s = Spectra { rate: sr_f / hop as f64, bands: vec![], centroid_num: vec![], total: vec![], sub: vec![], hi_flux: vec![] };
        if mono.len() < n_fft {
            return s;
        }
        let fft = planner.plan_fft_forward(n_fft);
        let win: Vec<f32> = (0..n_fft).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n_fft as f32).cos()).collect();
        let mut buf = fft.make_input_vec();
        let mut out = fft.make_output_vec();
        let mut scratch = fft.make_scratch_vec();
        let bin_hz = (sr_f / n_fft as f64) as f32;
        // band of each bin (BANDS = outside)
        let band_of: Vec<usize> = (0..out.len())
            .map(|k| BAND_EDGES.windows(2).position(|w| (w[0]..w[1]).contains(&(k as f32 * bin_hz))).unwrap_or(BANDS))
            .collect();
        // Hann window power, so a full-scale sine reads about 0 dB in its band
        let norm = 4.0 / (n_fft as f32 * n_fft as f32 * 0.375);
        let frames = (mono.len() - n_fft) / hop + 1;
        let hi0 = ((2000.0 / bin_hz) as usize).max(1);
        let mut prev = vec![0f32; out.len()];
        for t in 0..frames {
            for (i, b) in buf.iter_mut().enumerate() {
                *b = mono[t * hop + i] * win[i];
            }
            let mut bands = [0f32; BANDS];
            let (mut num, mut tot, mut sub, mut flux) = (0f32, 0f32, 0f32, 0f32);
            if fft.process_with_scratch(&mut buf, &mut out, &mut scratch).is_ok() {
                for (k, c) in out.iter().enumerate().skip(hi0) {
                    let m = c.norm();
                    flux += (m - prev[k]).max(0.0);
                    prev[k] = m;
                }
                for (k, c) in out.iter().enumerate().skip(1) {
                    let p = c.norm_sqr() * norm;
                    let f = k as f32 * bin_hz;
                    if band_of[k] < BANDS {
                        bands[band_of[k]] += p;
                    }
                    num += p * f;
                    tot += p;
                    if (SUB_LO..SUB_HI).contains(&f) {
                        sub += p;
                    }
                }
            }
            s.bands.push(bands);
            s.centroid_num.push(num);
            s.total.push(tot);
            s.sub.push(sub);
            s.hi_flux.push(flux);
        }
        s
    }

    fn range(&self, a: f64, b: f64) -> std::ops::Range<usize> {
        let i0 = ((a * self.rate).floor().max(0.0) as usize).min(self.total.len());
        let i1 = ((b * self.rate).ceil().max(0.0) as usize).clamp(i0, self.total.len());
        i0..i1
    }

    /// Mean high-band flux over `a..b` seconds.
    fn flux(&self, a: f64, b: f64) -> f32 {
        let r = self.range(a, b);
        let n = r.len().max(1) as f32;
        self.hi_flux[r].iter().sum::<f32>() / n
    }

    /// Band levels (dB), centroid (Hz) and sub level (dB) over `a..b` seconds.
    fn bar(&self, a: f64, b: f64) -> ([f32; BANDS], f32, f32) {
        let r = self.range(a, b);
        let n = r.len().max(1) as f64;
        let mut bands = [0f64; BANDS];
        let (mut num, mut tot, mut sub) = (0f64, 0f64, 0f64);
        for i in r {
            for (acc, v) in bands.iter_mut().zip(&self.bands[i]) {
                *acc += *v as f64;
            }
            num += self.centroid_num[i] as f64;
            tot += self.total[i] as f64;
            sub += self.sub[i] as f64;
        }
        let centroid = if tot > 1e-12 { (num / tot) as f32 } else { 0.0 };
        (bands.map(|p| db(p / n)), centroid, db(sub / n))
    }

    /// Off-beat against on-beat low end over a bar of `beats` beats (dB, see [`BarFeatures::low_off`]).
    fn low_off(&self, a: f64, b: f64, beats: usize) -> f32 {
        let beat = (b - a) / beats.max(1) as f64;
        let (mut on, mut off) = (0f64, 0f64);
        for k in 0..beats.max(1) {
            let t = a + k as f64 * beat;
            on += self.low(t, t + beat * 0.2) as f64;
            off += self.low(t + beat * 0.4, t + beat * 0.65) as f64;
        }
        if off <= 1e-9 {
            return SILENT;
        }
        (10.0 * (off / on.max(1e-12)).log10()) as f32
    }

    /// Mean power of the low two bands per window (kick and bass), for downbeat finding.
    fn low(&self, a: f64, b: f64) -> f32 {
        let r = self.range(a, b);
        let n = r.len().max(1) as f32;
        r.map(|i| self.bands[i][0] + self.bands[i][1]).sum::<f32>() / n
    }

    /// Band levels (dB) over `a..b` for change finding.
    fn levels(&self, a: f64, b: f64) -> [f32; BANDS] {
        self.bar(a, b).0
    }
}

/// The downbeat (seconds): of the `bpb` beat phases, the one where the sound changes most at
/// the bar line (new parts, chord changes and fills land on the one), with the low end's
/// weight on the beat as a tie-break.
fn downbeat(spec: &Spectra, onset: &Onset, bpm: f64, first_beat: f64, bpb: usize) -> f64 {
    let beat = 60.0 / bpm.max(1.0);
    let dur = spec.total.len() as f64 / spec.rate.max(1e-9);
    let n = ((dur - first_beat) / beat).floor().max(0.0) as usize;
    if n < bpb * 2 {
        return first_beat;
    }
    let at = |i: usize| first_beat + i as f64 * beat;
    let lv: Vec<[f32; BANDS]> = (0..n).map(|i| spec.levels(at(i), at(i + 1))).collect();
    let low: Vec<f32> = (0..n).map(|i| spec.low(at(i), at(i) + beat * 0.25)).collect();
    let hit: Vec<f32> = (0..n).map(|i| onset.mean(at(i) - beat * 0.1, at(i) + beat * 0.15)).collect();
    // change entering beat i: band levels of the bar after against the bar before
    let change = |i: usize| -> f32 {
        if i < bpb || i + bpb > n {
            return 0.0;
        }
        let mean = |r: std::ops::Range<usize>| {
            let mut m = [0f32; BANDS];
            for j in r.clone() {
                for (a, v) in m.iter_mut().zip(&lv[j]) {
                    *a += v / r.len() as f32;
                }
            }
            m
        };
        let (x, y) = (mean(i - bpb..i), mean(i..i + bpb));
        x.iter().zip(&y).map(|(a, b)| (a - b).abs()).sum::<f32>()
    };
    let lmax = low.iter().copied().fold(1e-12f32, f32::max);
    let hmax = hit.iter().copied().fold(1e-12f32, f32::max);
    let best = (0..bpb)
        .map(|p| {
            let (mut c, mut l, mut k) = (0f32, 0f32, 0usize);
            for i in (p..n).step_by(bpb) {
                c += change(i);
                l += low[i] / lmax + hit[i] / hmax;
                k += 1;
            }
            let k = k.max(1) as f32;
            (p, c / k + 0.05 * l / k)
        })
        .fold((0, f32::MIN), |m, x| if x.1 > m.1 { x } else { m });
    first_beat + best.0 as f64 * beat
}

/// Mean K-weighted loudness per bar (the engine meter's K-weighting, both channels summed).
fn bar_loudness(stereo: &[f32], sr: u32, grid: &Grid) -> Vec<f32> {
    let mut kw = [crate::dsp::loudness::k_weighting(sr as f64); 2];
    let n = grid.bars();
    let mut out = vec![SILENT; n];
    let frames = stereo.len() / 2;
    let mut bar = 0usize;
    let (mut acc, mut cnt) = (0f64, 0usize);
    let end_of = |b: usize| (grid.secs[b + 1] * sr as f64).round().max(0.0) as usize;
    let start = (grid.secs[0] * sr as f64).round().max(0.0) as usize;
    // run the filters from the top so a bar starts settled
    for (i, f) in stereo.as_chunks::<2>().0.iter().enumerate().take(frames) {
        let mut p = 0f64;
        for (c, &v) in f.iter().enumerate() {
            let (a, b) = &mut kw[c];
            let y = b.run(a.run(v as f64));
            p += y * y;
        }
        if i < start || bar >= n {
            continue;
        }
        while bar < n && i >= end_of(bar) {
            out[bar] = if cnt > 0 { lufs(acc / cnt as f64) } else { SILENT };
            (acc, cnt) = (0.0, 0);
            bar += 1;
        }
        acc += p;
        cnt += 1;
    }
    if bar < n && cnt > 0 {
        out[bar] = lufs(acc / cnt as f64);
    }
    out
}

fn lufs(power: f64) -> f32 {
    if power > 1e-12 {
        ((-0.691 + 10.0 * power.log10()) as f32).max(SILENT)
    } else {
        SILENT
    }
}

/// The engine's loudness meter over the whole song: integrated, range, true peak and the
/// loudest short-term reading, exactly as Lens and the Analyzer read them.
pub(super) fn song_loudness(stereo: &[f32], sr: u32) -> SongLoudness {
    let mut m = crate::dsp::loudness::Loudness::default();
    m.prepare(sr as f32, 4096);
    let ctx = ProcessCtx { sample_rate: sr as f32, bpm: 120.0, beat: 0.0, playing: true };
    let (mut l, mut r) = (vec![0f32; 4096], vec![0f32; 4096]);
    let mut meters = [0f32; METERS];
    let mut short_max = crate::dsp::loudness::FLOOR;
    for block in stereo.chunks(8192) {
        let k = block.len() / 2;
        for (i, f) in block.as_chunks::<2>().0.iter().enumerate() {
            l[i] = f[0];
            r[i] = f[1];
        }
        m.process(&mut l[..k], &mut r[..k], &ctx);
        m.meters(&mut meters);
        short_max = short_max.max(meters[1]);
    }
    m.meters(&mut meters);
    SongLoudness { integrated: meters[2], range: meters[3].max(0.0), true_peak: meters[4], short_max }
}

/// The triad a bar's pitch classes fit best (correlation with a 3-note template).
fn bar_chord(bar: u32, c: &[f32; 12], flats: bool) -> Option<BarChord> {
    let mx = c.iter().copied().fold(0f32, f32::max);
    if mx <= 0.0 {
        return None;
    }
    let mean = c.iter().sum::<f32>() / 12.0;
    let var: f32 = c.iter().map(|v| (v - mean) * (v - mean)).sum();
    if var <= 1e-12 {
        return None;
    }
    let mut best = (0u8, false, f32::MIN);
    for root in 0..12u8 {
        for minor in [false, true] {
            let third = if minor { 3 } else { 4 };
            let t = |k: usize| [0, third, 7].iter().any(|&d| (root as usize + d) % 12 == k);
            // Pearson with a 0/1 template whose mean is 3/12
            let (mut s, mut t2) = (0f32, 0f32);
            for (k, v) in c.iter().enumerate() {
                let tv = if t(k) { 0.75 } else { -0.25 };
                s += (v - mean) * tv;
                t2 += tv * tv;
            }
            let r = s / (var * t2).sqrt();
            if r > best.2 {
                best = (root, minor, r);
            }
        }
    }
    let (root, minor, r) = best;
    // a triad needs at least two of its notes clearly there (a bassline alone is no chord)
    let third = if minor { 3 } else { 4 };
    let clear = [0usize, third, 7].iter().filter(|&&d| c[(root as usize + d) % 12] >= 0.12 * mx).count();
    if clear < 2 {
        return None;
    }
    let q = if minor { crate::chords::Quality::Min } else { crate::chords::Quality::Maj };
    (r > 0.5).then(|| BarChord { bar, root, minor, name: crate::chords::chord_name(root, q, flats), confidence: r.clamp(0.0, 1.0) })
}

/// The per-bar energy curve, 1–10: loudness, low end, busyness, brightness and layers (playlist
/// tracks when known, else how many bands carry real level), each against the song's own range.
pub fn energy_curve(bars: &[BarFeatures], use_layers: bool) -> Vec<f32> {
    if bars.is_empty() {
        return vec![];
    }
    let lmax = bars.iter().map(|b| b.lufs).fold(SILENT, f32::max);
    let smax = bars.iter().map(|b| b.sub_db).fold(SILENT, f32::max);
    let ymax = bars.iter().map(|b| b.layers).max().unwrap_or(0).max(1) as f32;
    let mut band_max = [SILENT; BANDS];
    for b in bars {
        for (m, v) in band_max.iter_mut().zip(&b.bands) {
            *m = m.max(*v);
        }
    }
    let clamp01 = |x: f32| x.clamp(0.0, 1.0);
    // busyness against the song's busy bars (its 90th percentile), so one riser bar does not
    // flatten the rest
    let busy_ref = percentile(bars.iter().map(|b| b.busy), 0.9).max(1e-6);
    let raw: Vec<Option<f32>> = bars
        .iter()
        .map(|b| {
            if b.lufs <= SILENT + 1.0 {
                return None;
            }
            let l = clamp01((b.lufs - (lmax - 20.0)) / 20.0);
            let s = clamp01((b.sub_db - (smax - 24.0)) / 24.0);
            let d = clamp01(b.busy / busy_ref);
            let br = if b.centroid > 0.0 { clamp01((b.centroid / 150.0).log2() / (8000f32 / 150.0).log2()) } else { 0.0 };
            let y = if use_layers {
                b.layers as f32 / ymax
            } else {
                // how full the spectrum is: each band against its own loudest bar, over 24 dB
                b.bands
                    .iter()
                    .zip(&band_max)
                    .map(|(v, m)| if *m > SILENT + 1.0 { clamp01((v - (m - 24.0)) / 24.0) } else { 0.0 })
                    .sum::<f32>()
                    / BANDS as f32
            };
            Some(0.32 * l + 0.2 * s + 0.18 * d + 0.1 * br + 0.2 * y)
        })
        .collect();
    // the song's hardest-hitting stretch (its 95th percentile bar) reads 9: the curve is about
    // where the song rises and falls; how hard it hits overall is `song_energy`
    let top = percentile(raw.iter().flatten().copied(), 0.95).max(0.2);
    raw.iter().map(|c| c.map_or(1.0, |c| (1.0 + 8.0 * c / top).clamp(1.0, 10.0))).collect()
}

fn percentile(v: impl Iterator<Item = f32>, q: f32) -> f32 {
    let mut v: Vec<f32> = v.collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * q).round() as usize]
}

/// One energy number for the song: how hard its loudest stretch hits, from the curve's top
/// quarter, scaled by how loud the song is overall (a quiet demo is not a 9).
fn song_energy(energy: &[f32], loud: &SongLoudness) -> u8 {
    if energy.is_empty() {
        return 1;
    }
    let mut e = energy.to_vec();
    e.sort_by(|a, b| b.total_cmp(a));
    let top = &e[..e.len().div_ceil(4)];
    let peak = top.iter().sum::<f32>() / top.len() as f32;
    let level = ((loud.integrated + 24.0) / 16.0).clamp(0.0, 1.0);
    (1.0 + (peak - 1.0) * (0.55 + 0.45 * level)).round().clamp(1.0, 10.0) as u8
}

/// Sections: the split of the song into stretches that each sound steady or move in one
/// direction (a build is one section, not two), with cuts preferred on 8-bar phrase lines, then
/// 4-bar lines, and at least [`MIN_SECTION_BARS`] long; then a kind for each from its energy and
/// its neighbours. Silence before and after the music joins the first and last sections.
pub fn detect_sections(bars: &[BarFeatures], energy: &[f32]) -> Vec<Section> {
    let n = bars.len();
    if n == 0 {
        return vec![];
    }
    let floor = live_floor(bars);
    let live = |b: &BarFeatures| b.lufs > floor;
    let first = bars.iter().position(live).unwrap_or(0);
    let last = bars.iter().rposition(live).map_or(n, |i| i + 1);
    let mut spans = segment(&bars[first..last.max(first + 1)]);
    for s in &mut spans {
        s.0 += first;
        s.1 += first;
    }
    if let Some(s) = spans.first_mut() {
        s.0 = 0;
    }
    if let Some(s) = spans.last_mut() {
        s.1 = n;
    }
    label(&spans, bars, energy)
}

/// The cheapest split of `bars` into segments that a straight line fits per feature, each cut
/// paying a phrase-dependent price (dynamic programming over every bar line).
fn segment(bars: &[BarFeatures]) -> Vec<(usize, usize)> {
    let n = bars.len();
    let min = MIN_SECTION_BARS as usize;
    if n < 2 * min {
        return vec![(0, n)];
    }
    // standardised, weighted features
    let raw: Vec<Vec<f64>> = bars
        .iter()
        .map(|b| {
            let mut v = vec![b.lufs as f64, b.sub_db as f64, b.busy as f64, if b.centroid > 0.0 { b.centroid.log2() as f64 } else { 0.0 }];
            v.extend(b.bands.iter().map(|x| (x - b.lufs.max(SILENT)) as f64));
            v
        })
        .collect();
    let dims = raw[0].len();
    let weight = |d: usize| match d {
        0 => 2.0,
        1 | 2 => 1.5,
        3 => 1.0,
        _ => 0.5,
    };
    // the smallest spread that counts: 1.5 dB, a twentieth of the busiest bar, a tenth of an octave
    let floor = |d: usize| match d {
        2 => 0.05,
        3 => 0.1,
        _ => 1.5,
    };
    let mut z = raw.clone();
    for d in 0..dims {
        let m = raw.iter().map(|v| v[d]).sum::<f64>() / n as f64;
        let sd = (raw.iter().map(|v| (v[d] - m).powi(2)).sum::<f64>() / n as f64).sqrt().max(floor(d));
        for (zv, rv) in z.iter_mut().zip(&raw) {
            zv[d] = (rv[d] - m) / sd * weight(d);
        }
    }
    let wsum: f64 = (0..dims).map(|d| weight(d) * weight(d)).sum();
    // prefix sums for least-squares lines: x, x², and per dimension y, xy, y²
    let mut px = vec![0f64; n + 1];
    let mut pxx = vec![0f64; n + 1];
    let mut py = vec![vec![0f64; dims]; n + 1];
    let mut pxy = vec![vec![0f64; dims]; n + 1];
    let mut pyy = vec![vec![0f64; dims]; n + 1];
    for i in 0..n {
        let x = i as f64;
        px[i + 1] = px[i] + x;
        pxx[i + 1] = pxx[i] + x * x;
        for d in 0..dims {
            let y = z[i][d];
            py[i + 1][d] = py[i][d] + y;
            pxy[i + 1][d] = pxy[i][d] + x * y;
            pyy[i + 1][d] = pyy[i][d] + y * y;
        }
    }
    let cost = |a: usize, b: usize| -> f64 {
        let k = (b - a) as f64;
        let sx = px[b] - px[a];
        let sxx = pxx[b] - pxx[a] - sx * sx / k;
        (0..dims)
            .map(|d| {
                let sy = py[b][d] - py[a][d];
                let syy = pyy[b][d] - pyy[a][d] - sy * sy / k;
                let sxy = pxy[b][d] - pxy[a][d] - sx * sy / k;
                (if sxx > 1e-9 { syy - sxy * sxy / sxx } else { syy }).max(0.0)
            })
            .sum()
    };
    // a cut costs about two bars of full-scale change; less on phrase lines
    let price = |b: usize| {
        let base = 0.6 * wsum;
        base * if b % 8 == 0 {
            1.0
        } else if b % 4 == 0 {
            3.0
        } else {
            6.0
        }
    };
    let mut best = vec![f64::INFINITY; n + 1];
    let mut from = vec![0usize; n + 1];
    best[0] = 0.0;
    for b in min..=n {
        for a in (0..=b - min).filter(|&a| a == 0 || a >= min) {
            if !best[a].is_finite() || (b < n && n - b < min) {
                continue;
            }
            let c = best[a] + cost(a, b) + if a == 0 { 0.0 } else { price(a) };
            if c < best[b] {
                best[b] = c;
                from[b] = a;
            }
        }
    }
    let mut spans = vec![];
    let mut b = n;
    while b > 0 {
        let a = from[b];
        spans.push((a, b));
        b = a;
    }
    spans.reverse();
    spans
}

fn label(spans: &[(usize, usize)], bars: &[BarFeatures], energy: &[f32]) -> Vec<Section> {
    let avg = |r: std::ops::Range<usize>, f: &dyn Fn(usize) -> f32| r.clone().map(f).sum::<f32>() / r.len().max(1) as f32;
    let e: Vec<f32> = spans.iter().map(|&(a, b)| avg(a..b, &|i| energy[i])).collect();
    let sub: Vec<f32> = spans.iter().map(|&(a, b)| avg(a..b, &|i| bars[i].sub_db)).collect();
    let hi = e.iter().copied().fold(f32::MIN, f32::max);
    let lo = e.iter().copied().fold(f32::MAX, f32::min);
    let spread = hi - lo;
    let sub_hi = sub.iter().copied().fold(SILENT, f32::max);
    let last = spans.len() - 1;
    let mut kinds: Vec<SectionKind> = (0..spans.len())
        .map(|i| {
            if spread >= 1.5 && e[i] >= hi - (0.1 * spread).max(0.6) && (i > 0 || spans.len() == 1) {
                SectionKind::Drop
            } else if i == 0 && spans.len() > 1 {
                SectionKind::Intro
            } else if i == last && spans.len() > 1 {
                SectionKind::Outro
            } else if spread >= 1.5 && (e[i] <= lo + 0.35 * spread || sub[i] < sub_hi - 15.0) {
                SectionKind::Break
            } else {
                SectionKind::Groove
            }
        })
        .collect();
    // a rising stretch of at most 16 bars right before a drop is its build
    for i in 0..spans.len().saturating_sub(1) {
        let (a, b) = spans[i];
        if kinds[i + 1] == SectionKind::Drop && kinds[i] != SectionKind::Drop && kinds[i] != SectionKind::Intro && b - a <= 16 {
            let q = ((b - a) / 4).max(1);
            if avg(b - q..b, &|j| energy[j]) > avg(a..a + q, &|j| energy[j]) + 0.4 {
                kinds[i] = SectionKind::Build;
            }
        }
    }
    // "Drop", "Drop 2"…
    let mut count = std::collections::HashMap::new();
    let total = |k: SectionKind| kinds.iter().filter(|x| **x == k).count();
    spans
        .iter()
        .zip(&kinds)
        .map(|(&(a, b), &k)| {
            let c = count.entry(k).or_insert(0);
            *c += 1;
            let name = if total(k) > 1 && *c > 1 { format!("{} {}", k.title(), c) } else { k.title().to_string() };
            Section { start_bar: a as u32, bars: (b - a) as u32, kind: k, name }
        })
        .collect()
}

fn tonal_balance(bars: &[BarFeatures]) -> [f32; BANDS] {
    let live: Vec<&BarFeatures> = bars.iter().filter(|b| b.lufs > SILENT + 1.0).collect();
    if live.is_empty() {
        return [0.0; BANDS];
    }
    let mut p = [0f64; BANDS];
    let mut l = 0f64;
    for b in &live {
        for (acc, v) in p.iter_mut().zip(&b.bands) {
            *acc += 10f64.powf(*v as f64 / 10.0);
        }
        l += 10f64.powf(b.lufs as f64 / 10.0);
    }
    let ref_db = 10.0 * (l / live.len() as f64).log10();
    p.map(|x| (10.0 * (x / live.len() as f64).max(1e-12).log10() - ref_db) as f32)
}

/// Results kept by content: asking for a song that was analysed before costs a hash. Holds the
/// last few (a project's mix and its references).
pub struct SongCache {
    items: Mutex<Vec<(u64, Arc<SongAnalysis>)>>,
}

pub const CACHE_ITEMS: usize = 6;

impl Default for SongCache {
    fn default() -> Self {
        SongCache { items: Mutex::new(Vec::new()) }
    }
}

impl SongCache {
    pub fn get(&self, key: u64) -> Option<Arc<SongAnalysis>> {
        let mut it = self.items.lock();
        let i = it.iter().position(|x| x.0 == key)?;
        let hit = it.remove(i);
        let a = hit.1.clone();
        it.push(hit);
        Some(a)
    }

    pub fn put(&self, key: u64, a: Arc<SongAnalysis>) {
        let mut it = self.items.lock();
        it.retain(|x| x.0 != key);
        if it.len() >= CACHE_ITEMS {
            it.remove(0);
        }
        it.push((key, a));
    }

    /// The cached result, or a fresh analysis (stored) on this thread.
    pub fn get_or_analyze(&self, job: &SongJob, cancel: &AtomicBool) -> Result<Arc<SongAnalysis>, String> {
        let key = job.key();
        if let Some(a) = self.get(key) {
            return Ok(a);
        }
        let a = Arc::new(analyze(job, cancel)?);
        self.put(key, a.clone());
        Ok(a)
    }
}

/// The analysis worker: one background thread per job; a new job cancels the running one (an
/// edit supersedes the analysis of the song before it). Results land in the shared cache.
pub struct SongWorker {
    cache: Arc<SongCache>,
    running: Mutex<Option<Running>>,
}

struct Running {
    key: u64,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Arc<SongAnalysis>, String>>,
}

/// Where a job stands.
#[derive(Clone, Debug)]
pub enum SongStatus {
    Idle,
    Working,
    Ready(Arc<SongAnalysis>),
    Failed(String),
}

impl SongWorker {
    pub fn new(cache: Arc<SongCache>) -> Self {
        SongWorker { cache, running: Mutex::new(None) }
    }

    pub fn cache(&self) -> &Arc<SongCache> {
        &self.cache
    }

    /// Starts `job` (or finds it cached); returns its key.
    pub fn submit(&self, job: SongJob) -> u64 {
        let key = job.key();
        let mut run = self.running.lock();
        if let Some(r) = run.as_ref() {
            if r.key == key {
                return key;
            }
            r.cancel.store(true, Ordering::Relaxed);
        }
        *run = None;
        if self.cache.get(key).is_some() {
            return key;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let (c, cache) = (cancel.clone(), self.cache.clone());
        let spawned = std::thread::Builder::new().name("compass-song".into()).spawn(move || {
            let _ = tx.send(cache.get_or_analyze(&job, &c));
        });
        if spawned.is_ok() {
            *run = Some(Running { key, cancel, rx });
        }
        key
    }

    /// The state of job `key` (non-blocking).
    pub fn status(&self, key: u64) -> SongStatus {
        if let Some(a) = self.cache.get(key) {
            return SongStatus::Ready(a);
        }
        let mut run = self.running.lock();
        let Some(r) = run.as_ref().filter(|r| r.key == key) else {
            return SongStatus::Idle;
        };
        match r.rx.try_recv() {
            Ok(Ok(a)) => {
                *run = None;
                SongStatus::Ready(a)
            }
            Ok(Err(e)) => {
                *run = None;
                SongStatus::Failed(e)
            }
            Err(mpsc::TryRecvError::Empty) => SongStatus::Working,
            Err(mpsc::TryRecvError::Disconnected) => {
                *run = None;
                SongStatus::Failed("the analysis stopped".into())
            }
        }
    }

    /// Waits for job `key` (up to `timeout`).
    pub fn wait(&self, key: u64, timeout: std::time::Duration) -> SongStatus {
        let t0 = std::time::Instant::now();
        loop {
            match self.status(key) {
                SongStatus::Working if t0.elapsed() < timeout => std::thread::sleep(std::time::Duration::from_millis(5)),
                s => return s,
            }
        }
    }

    /// Stops the running job, if any.
    pub fn cancel(&self) {
        if let Some(r) = self.running.lock().take() {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }
}
