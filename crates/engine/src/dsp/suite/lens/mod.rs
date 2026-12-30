//! Lens: StinStudio's meter (design: the project's `stinstudio-suite/lens.md`). Every
//! measurement, never a change: the output is the input, bit for bit, in every view and at
//! every setting (Lens never writes to the buffers it is given, so not even a non-finite
//! sample is touched; for that reason it has no output Guard, unlike the suite's other
//! plugins).
//!
//! Lens absorbs the engine's Analyzer: it runs `dsp::loudness::Loudness` unchanged (K-weighting
//! at any rate, 100 ms steps, gated integrated loudness and LRA from fixed histograms, 4× true
//! peak), so meter slots 0–9 are the Analyzer's, bit for bit, and an old project's `analyzer`
//! insert reads the same in Lens. Everything Lens adds reads that meter's numbers or measures
//! what it does not:
//!
//! - **Loudness** ([`loud`]): loudest momentary and short-term, PSR (3 s true peak minus
//!   short-term), PLR, the relative-gate indicator, targets (Streaming −14, Club band,
//!   Broadcast −23, Custom, None) with the distance to the target and each platform's
//!   turn-down, loudness per song section with the spread between drops, and the squash count.
//! - **Stats** ([`stats`]): per channel RMS now (300 ms), loudest and since the start, flat or
//!   K-weighted; sample and true peak; crest factor; clips (at or above −0.01 dBFS); DC offset;
//!   bad samples; K-20/K-14/K-12.
//! - **Stereo** ([`stereo`], on `dsp::shared::meters`): correlation over the Iris time,
//!   balance, side/mid, mono loss, per-band correlation and mono loss (below 60, 60–120,
//!   120–250 Hz, above), the band below "Mono below", how long each band has stayed out of
//!   phase, 1,024 vectorscope points.
//! - **Spectrum** ([`spectrum`], on `dsp::shared::spectrum`): FFT 2,048/4,096/8,192 at
//!   48 kHz (scaled with the rate), 4-term Blackman–Harris, 75 % overlap, a decimated bass FFT
//!   with 16,384-point resolution below 300 Hz, 512 log bands from 20 Hz to 20 kHz, averaging
//!   0–3 s or infinite, smoothing off to 1 octave, slope 0–6 dB/oct about 1 kHz, peak hold
//!   (time, forever, fall rate), freeze, Main and Second traces from Mid, Left, Right, Side or
//!   the Key, a 256-column spectrogram, the long-term tone balance, rumble.
//! - **Compare** ([`compare`]): the sidechain key through a second Loudness: match gain (what
//!   the reference needs to sound as loud), PSR/LRA/PLR differences, a level-matched difference
//!   curve; Kick/Bass: clash stripes below 300 Hz, kick onsets, the kick-against-bass phase in
//!   the 40 ms after each onset and the last onset's overlay.
//! - **Health** ([`health`]): the eight checks (Phase, Mono, Low end, Clash, Loudness, Squash,
//!   Clipping, Tone) with hysteresis, and the quiet items (DC, rumble, left-right tilt, bad
//!   samples, headroom before mastering).
//!
//! The views (Mix, Spectrum, Loudness, Stereo, Health, Compare) only choose what the face shows:
//! everything measures all the time, so a switch is instant and changes nothing.
//!
//! **Readings.** [`Lens::meters`] fills the 32 meter slots (below); [`Lens::snapshot`] copies
//! everything (spectra, stats, stereo, compare, health) as fixed-size arrays the audio thread
//! keeps current without allocating; [`Lens::spectrogram`] lends the spectrogram ring. Every
//! reading changes only at a 100 ms step or an FFT frame, both counted in samples, so the
//! readings do not depend on the block size (tested bit for bit).
//!
//! Meter slots: 0 momentary, 1 short-term, 2 integrated (LUFS, −200 = none), 3 LRA (LU, −1 =
//! none), 4 true-peak max, 5 true peak of the last step (dBTP), 6 correlation (300 ms), 7
//! balance, 8 seconds measured, 9 side/mid (dB) — the Analyzer's; 10 loudest momentary, 11
//! loudest short-term, 12 PSR, 13 PLR, 14 sample peak max (dBFS), 15 clips, 16 the LUFS
//! control's readout, 17 integrated minus the target (LU, 0 inside the band), 18 target
//! (LUFS, low end of the band; −200 = none), 19 correlation over the Iris time, 20 worst band
//! correlation, 21 side/mid below "Mono below" (dB), 22 worst band's mono loss (dB), 23 Health
//! problems (bit per check), 24 quiet items (bits), 25 compare match gain (dB), 26 key
//! integrated (LUFS), 27 kick/bass clash (0..1), 28 kick/bass onset phase (−1..1), 29 under the
//! relative gate (0/1), 30 tone: the worst band's deviation from the style (dB), 31 view.
//!
//! Real-time: nothing allocates after `prepare` (FFT plans, buffers and scratch sized for the
//! rate there); denormals are flushed; no latency, no tail. Lens's audio-thread cost is above
//! the design's 10 µs a block (it runs the FFTs on the audio thread, at hop boundaries): Eco
//! (2,048 FFT, no bass FFT, no second trace) is the light setting until "Plugging in" moves
//! the spectrum to the housekeeping thread.
//!
//! ## Plugging in
//!
//! Left for StinStudio's shared code (not built here):
//! - Catalog and device registry: Lens as the `analyzer` fx kind (so old projects open in it),
//!   `FxKind::takes_key` for its sidechain, the parameter table in the catalog, `MAX_PARAMS`.
//! - Moving the FFT work to the housekeeping thread (the design's flow: an SPSC ring of step
//!   records, `LensFrame` at ≤ 30 Hz) and a triple buffer for [`Lens::snapshot`]; 512-band
//!   telemetry frames (128 today).
//! - Song-long history and the Ribbon (records by song beat, overdub layers, merging past a
//!   cap, selection recalculation), Scan song, section colours from markers (the engine fills
//!   the section and drop rows today), PDF/SVG/PNG/CSV/JSON/text reports, file analysis and
//!   normalise on a worker, `stinstudio lens`, the reference loader (`mix_reference.rs`), playing
//!   the reference level-matched (`engine/preview.rs`, from [`compare::CompareReadings::match_db`]).
//! - Other tracks' spectra and groups (per-track taps), the Mix assistant's masking pairs for
//!   Clash beyond kick/bass (`masking.rs`), the voice-present indicator (`rider.rs`
//!   confidence), insert badges, the Fix buttons (opening Gyre, Carve, Grip, Crest), snapshots
//!   saved with the project, the faces (Prism, Iris, Facets, Ribbon, 3D terrain), a manual
//!   reset button (the engine calls [`Lens::reset_measurement`]), the style curve per style
//!   ([`Lens::set_style`]), surround.

pub mod compare;
pub mod health;
pub mod loud;
pub mod params;
pub mod spectrum;
pub mod stats;
pub mod stereo;

#[cfg(test)]
mod tests;

use super::kit::{self, choice, from_normalized};
use crate::dsp::loudness::Loudness;
use crate::dsp::shared::meters::true_peak_kernel;
use crate::processor::{FxData, NoDenormals, ProcessCtx, Processor, Sidechain, METERS};
use compare::{Compare, CompareReadings};
use health::{Health, HealthReadings, HealthSet, Inputs};
use loud::{LoudExtras, LoudReadings, LoudSet, StepIn};
use params::{idx, N, TABLE};
use spectrum::{LensSpectrum, SpecReadings, SpecSet, BINS, SG_COLS, STYLE_DEFAULT, TONE};
use stats::{ChanReadings, ChanStats};
use stereo::{StereoMeter, StereoReadings};

/// Frames Lens copies and measures at a time.
const CHUNK: usize = 256;

/// Everything Lens reads, as fixed-size arrays (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LensSnapshot {
    pub view: usize,
    /// 100 ms steps since `prepare`
    pub steps: u64,
    pub loud: LoudReadings,
    pub chans: [ChanReadings; 2],
    pub stereo: StereoReadings,
    pub spec: SpecReadings,
    pub cmp: CompareReadings,
    pub health: HealthReadings,
}

/// Fixed storage allocated by the control thread. The audio-thread probe only copies bytes.
pub struct LensVisualProbe {
    pub epoch: Option<u64>,
    pub after: Option<u64>,
    pub written: u64,
    pub reset: bool,
    pub columns: usize,
    pub history: Vec<u8>,
    pub column_seconds: f32,
    pub low_hz: f32,
    pub high_hz: f32,
    pub scope: [f32; 2 * stereo::XY],
    pub scope_count: usize,
    pub sample_rate: f32,
    pub k: [f32; 2],
}

impl LensVisualProbe {
    pub fn new(epoch: Option<u64>, after: Option<u64>) -> Self {
        Self {
            epoch,
            after,
            written: 0,
            reset: false,
            columns: 0,
            history: vec![0; BINS * if epoch.is_some() && after.is_some() { 32 } else { SG_COLS }],
            column_seconds: 0.0,
            low_hz: 0.0,
            high_hz: 0.0,
            scope: [0.0; 2 * stereo::XY],
            scope_count: 0,
            sample_rate: 0.0,
            k: [0.0; 2],
        }
    }
}

/// Settings derived from the values.
#[derive(Clone, Copy, Debug)]
struct Derived {
    spec: SpecSet,
    loud: LoudSet,
    health: HealthSet,
    headline: usize,
    keep: bool,
    iris_ms: f32,
    low_hz: f32,
    k_offset: f32,
    k_weighted: bool,
    compare: usize,
    view: usize,
}

pub struct Lens {
    v: Box<[f32; N]>,
    dirty: bool,
    sr: f32,
    d: Derived,
    style: [f32; TONE],
    loud: Loudness,
    key_loud: Loudness,
    step_len: usize,
    step_n: usize,
    buf: Box<[[f32; CHUNK]; 4]>,
    ext: LoudExtras,
    stats: [ChanStats; 2],
    stereo: StereoMeter,
    stereo_out: Box<StereoReadings>,
    spec: Box<LensSpectrum>,
    cmp: Box<Compare>,
    health: Health,
    key_tp: [f32; 30],
    key_tp_head: usize,
    was_playing: bool,
    ever_played: bool,
    steps: u64,
}

impl Default for Lens {
    fn default() -> Self {
        let sr = 48_000.0;
        let mut v = kit::values_box::<N>(&TABLE);
        kit::sanitize(&TABLE, &mut v[..]);
        let k = true_peak_kernel();
        let mut lens = Lens {
            d: derive(&v, &STYLE_DEFAULT),
            v,
            dirty: true,
            sr,
            style: STYLE_DEFAULT,
            loud: Loudness::default(),
            key_loud: Loudness::default(),
            step_len: 4800,
            step_n: 0,
            buf: Box::new([[0.0; CHUNK]; 4]),
            ext: LoudExtras::new(),
            stats: [ChanStats::new(sr, k), ChanStats::new(sr, k)],
            stereo: StereoMeter::new(sr),
            stereo_out: Box::default(),
            spec: Box::new(LensSpectrum::new(sr)),
            cmp: Box::new(Compare::new(sr)),
            health: Health::default(),
            key_tp: [0.0; 30],
            key_tp_head: 0,
            was_playing: false,
            ever_played: false,
            steps: 0,
        };
        lens.prepare(sr, 1024);
        lens
    }
}

fn derive(v: &[f32; N], style: &[f32; TONE]) -> Derived {
    let c = |i: usize, n: usize| choice(v[i], n);
    let on = |i: usize| v[i] >= 0.5;
    let eco = on(idx::ECO);
    // Prism: Fast, Mix and Detail set the analyser together; Custom uses the rows
    let (mut fft, mut long, mut smooth, mut avg) = match c(idx::PRISM, 4) {
        0 => (2048, false, 1.0 / 3.0, 0.0),
        1 => (4096, true, 1.0 / 6.0, 0.3),
        2 => (8192, true, 1.0 / 24.0, 1.0),
        _ => (params::FFT_SIZES[c(idx::FFT, 3)], on(idx::BASS_FFT), params::SMOOTHING[c(idx::SMOOTH, 7)], v[idx::AVERAGE]),
    };
    let mut second = params::second_source(c(idx::SECOND, 6));
    if eco {
        fft = 2048;
        long = false;
        second = None;
        smooth = smooth.max(1.0 / 6.0);
        avg = avg.max(0.3);
    }
    let compare = c(idx::COMPARE, 4);
    let spec = SpecSet {
        fft,
        long,
        smooth_oct: smooth,
        slope: v[idx::SLOPE],
        avg_s: avg,
        avg_inf: on(idx::AVG_INF),
        hold_s: v[idx::HOLD],
        hold_inf: on(idx::HOLD_INF),
        fall: v[idx::FALL],
        main: c(idx::MAIN, 4),
        second,
        freeze: on(idx::FREEZE),
        key: compare != 0 || second == Some(spectrum::KEY),
        clash_db: v[idx::CLASH_DB],
    };
    let target = match c(idx::TARGET, 5) {
        0 => Some((-14.0, -14.0)),
        1 => Some((v[idx::CLUB_LO].min(v[idx::CLUB_HI]), v[idx::CLUB_LO].max(v[idx::CLUB_HI]))),
        2 => Some((-23.0, -23.0)),
        3 => Some((v[idx::CUSTOM_LUFS], v[idx::CUSTOM_LUFS])),
        _ => None,
    };
    // Health sensitivity: Gentle allows 50 % more, Strict a third less
    let f = [1.5f32, 1.0, 0.67][c(idx::HEALTH, 3)];
    let health = HealthSet {
        phase_s: v[idx::PHASE_S] * f,
        mono_db: v[idx::MONO_DB] * f,
        side_low_db: v[idx::SIDE_LOW] + (f - 1.0) * 10.0,
        low_hz: v[idx::MONO_HZ],
        squash_psr: v[idx::SQUASH] - (f - 1.0) * 2.0,
        squash_share: 0.5,
        loud_tol: v[idx::LOUD_TOL] * f,
        drop_lu: v[idx::DROP_LU] * f,
        tone_db: v[idx::TONE_DB] * f,
        clash: (0.5 + (f - 1.0) * 0.3).clamp(0.3, 0.8),
        ceiling_db: v[idx::PEAK],
        kick_bass: compare == 2,
        reference: compare == 1 || compare == 3,
        limited: on(idx::SONG_LIMITED),
        style: *style,
    };
    let section = (v[idx::SONG_SECTION].round().max(0.0) as usize).min(params::SECTIONS);
    Derived {
        spec,
        loud: LoudSet { target, squash_psr: health.squash_psr, section, in_drop: on(idx::SONG_DROP) },
        health,
        headline: c(idx::LUFS, 3),
        keep: c(idx::RIBBON, 2) == 1,
        iris_ms: v[idx::IRIS],
        low_hz: v[idx::MONO_HZ],
        k_offset: [20.0, 14.0, 12.0][c(idx::KSYS, 3)],
        k_weighted: c(idx::LEVELS, 2) == 1,
        compare,
        view: c(idx::VIEW, params::VIEWS.len()),
    }
}

#[inline]
fn copy_clean(src: &[f32], dst: &mut [f32]) -> u32 {
    let mut bad = 0;
    for (d, &s) in dst.iter_mut().zip(src) {
        if s.is_finite() {
            *d = s;
        } else {
            *d = 0.0;
            bad += 1;
        }
    }
    bad
}

impl Lens {
    /// The table this plugin's values follow.
    pub fn table() -> &'static [kit::ParamDef] {
        &TABLE
    }

    /// Sets the whole value set (tests and off-thread setup); values are sanitized.
    pub fn set_values(&mut self, v: &[f32]) {
        for (d, x) in self.v.iter_mut().zip(v) {
            *d = *x;
        }
        kit::sanitize(&TABLE, &mut self.v[..]);
        self.dirty = true;
    }

    pub fn values(&self) -> &[f32; N] {
        &self.v
    }

    /// The style curve the Tone check compares against (power per octave of the six tone
    /// bands against the mid band, dB). Off the audio thread, or between blocks.
    pub fn set_style(&mut self, curve: [f32; TONE]) {
        self.style = curve;
        self.dirty = true;
    }

    /// Starts a new measurement now (the Reset button): integrated, LRA, maxima, sections,
    /// stats and Health start over at the next block.
    pub fn reset_measurement(&mut self) {
        let stop = ProcessCtx { sample_rate: self.sr, bpm: 120.0, beat: 0.0, playing: false };
        self.loud.process(&mut [], &mut [], &stop);
        self.key_loud.process(&mut [], &mut [], &stop);
        self.was_playing = false;
        self.ever_played = false;
    }

    /// Everything Lens reads, copied.
    pub fn snapshot(&self) -> LensSnapshot {
        LensSnapshot {
            view: self.d.view,
            steps: self.steps,
            loud: self.ext.out,
            chans: [self.stats[0].out, self.stats[1].out],
            stereo: *self.stereo_out,
            spec: self.spec.out,
            cmp: self.cmp.out,
            health: self.health.out,
        }
    }

    pub fn fill_visual(&self, p: &mut LensVisualProbe) {
        let (epoch, written, reset, columns, seconds, low, high) = self.spec.copy_visual(p.epoch, p.after, &mut p.history);
        p.epoch = Some(epoch);
        p.written = written;
        p.reset = reset;
        p.columns = columns;
        p.column_seconds = seconds;
        p.low_hz = low;
        p.high_hz = high;
        p.scope_count = self.stereo.copy_scope(&mut p.scope);
        p.sample_rate = self.sr;
        p.k = [self.stats[0].out.k_level, self.stats[1].out.k_level];
    }

    /// The spectrogram ring (columns of [`BINS`] bands, 0 = −120 dB, 255 = 0 dB) and the
    /// oldest column.
    pub fn spectrogram(&self) -> (&[[u8; BINS]; SG_COLS], usize) {
        self.spec.spectrogram()
    }

    fn refresh(&mut self) {
        if self.dirty {
            self.dirty = false;
            self.d = derive(&self.v, &self.style);
            self.spec.configure(self.d.spec);
            self.stereo.set(self.d.iris_ms, self.d.low_hz);
        }
    }

    fn restart(&mut self) {
        self.ext.restart();
        for s in &mut self.stats {
            s.restart();
        }
        self.spec.restart();
        self.cmp.restart();
        self.health.restart();
    }

    fn run(&mut self, l: &[f32], r: &[f32], key: Option<(&[f32], &[f32])>, ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        self.refresh();
        let playing = ctx.playing || (self.d.keep && self.ever_played);
        let lctx = ProcessCtx { playing, ..*ctx };
        if playing && !self.was_playing {
            self.restart();
        }
        self.was_playing = playing;
        self.ever_played |= ctx.playing;
        // the meters see the transport even for an empty block, so their restarts match ours
        self.loud.process(&mut [], &mut [], &lctx);
        self.key_loud.process(&mut [], &mut [], &lctx);
        let n = l.len().min(r.len());
        let key = key.filter(|(a, b)| a.len() >= n && b.len() >= n);
        let has_key = key.is_some();
        let mut at = 0;
        while at < n {
            let len = (n - at).min(CHUNK).min(self.step_len - self.step_n);
            let [bl, br, kl, kr] = &mut *self.buf;
            let bad_l = copy_clean(&l[at..at + len], &mut bl[..len]);
            let bad_r = copy_clean(&r[at..at + len], &mut br[..len]);
            for _ in 0..bad_l {
                self.stats[0].bad_sample();
            }
            for _ in 0..bad_r {
                self.stats[1].bad_sample();
            }
            if let Some((a, b)) = key {
                copy_clean(&a[at..at + len], &mut kl[..len]);
                copy_clean(&b[at..at + len], &mut kr[..len]);
            } else {
                kl[..len].fill(0.0);
                kr[..len].fill(0.0);
            }
            self.loud.process(&mut bl[..len], &mut br[..len], &lctx);
            self.key_loud.process(&mut kl[..len], &mut kr[..len], &lctx);
            for i in 0..len {
                let (a, b) = (bl[i], br[i]);
                self.stats[0].feed(a);
                self.stats[1].feed(b);
                self.stereo.feed(a, b);
                let mid = 0.5 * (a + b);
                let kmid = 0.5 * (kl[i] + kr[i]);
                self.spec.feed([mid, a, b, 0.5 * (a - b), kmid]);
                self.cmp.feed(mid, kmid, has_key);
            }
            self.step_n += len;
            at += len;
            if self.step_n >= self.step_len {
                self.step_n = 0;
                self.end_step(playing);
            }
        }
    }

    fn end_step(&mut self, counting: bool) {
        let mut mt = [0f32; METERS];
        self.loud.meters(&mut mt);
        let x = StepIn { m: mt[0], s: mt[1], i: mt[2], lra: mt[3], tp_max_db: mt[4], tp_step_db: mt[5], measured: mt[8] };
        self.ext.end_step(&x, &self.d.loud, counting);
        for s in &mut self.stats {
            s.end_step(self.step_len, self.d.k_weighted, self.d.k_offset);
        }
        self.stereo.end_step(self.step_len as f32 / self.sr, &mut self.stereo_out);
        // the key
        let mut km = [0f32; METERS];
        self.key_loud.meters(&mut km);
        self.key_tp[self.key_tp_head] = if km[5] > -199.0 { 10f32.powf(km[5] / 20.0) } else { 0.0 };
        self.key_tp_head = (self.key_tp_head + 1) % self.key_tp.len();
        let ktp3 = self.key_tp.iter().fold(0.0f32, |m, &v| m.max(v));
        let key_psr = if km[1] > -199.0 && ktp3 > 1e-10 { 20.0 * ktp3.log10() - km[1] } else { 0.0 };
        self.cmp.end_step(
            self.d.compare != 0,
            [km[0], km[1], km[2], km[3], km[4]],
            key_psr,
            [x.s, x.i, x.lra, x.tp_max_db],
            self.ext.out.psr,
        );
        self.spec.update_diff(self.cmp.out.match_db);
        let chans = [self.stats[0].out, self.stats[1].out];
        let inputs = Inputs { loud: &self.ext.out, stereo: &self.stereo_out, spec: &self.spec.out, chans: &chans, cmp: &self.cmp.out };
        self.health.update(&inputs, &self.d.health, self.step_len as f32 / self.sr);
        self.steps += 1;
    }
}

impl Processor for Lens {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let sr = if sample_rate.is_finite() { sample_rate.max(8000.0) } else { 48_000.0 };
        self.sr = sr;
        self.loud.prepare(sr, max_block);
        self.key_loud.prepare(sr, max_block);
        self.step_len = (f64::from(sr) * 0.1).round() as usize;
        self.step_n = 0;
        let k = true_peak_kernel();
        self.stats = [ChanStats::new(sr, k), ChanStats::new(sr, k)];
        self.stereo = StereoMeter::new(sr);
        *self.stereo_out = StereoReadings::default();
        *self.spec = LensSpectrum::new(sr);
        *self.cmp = Compare::new(sr);
        self.ext = LoudExtras::new();
        self.health = Health::default();
        self.key_tp = [0.0; 30];
        self.key_tp_head = 0;
        self.was_playing = false;
        self.ever_played = false;
        self.steps = 0;
        self.dirty = true;
        self.refresh();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.run(l, r, None, ctx);
    }

    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: &[f32], ctx: &ProcessCtx) {
        self.run(l, r, Some((key, key)), ctx);
    }

    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        if key.l.len() >= l.len() && key.r.len() >= l.len() {
            self.run(l, r, Some((key.l, key.r)), ctx);
        } else {
            self.run(l, r, Some((key.mono, key.mono)), ctx);
        }
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i < N {
            self.v[i] = from_normalized(&TABLE[i], normalized);
            self.dirty = true;
        }
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        // the panel's spectrum and meters ask for what Lens reads now
        let data = match data.downcast::<crate::processor::Probe>() {
            Ok(mut p) => {
                if let Some(s) = p.body.downcast_mut::<Option<LensSnapshot>>() {
                    *s = Some(self.snapshot());
                    p.answered = true;
                } else if let Some(s) = p.body.downcast_mut::<LensVisualProbe>() {
                    self.fill_visual(s);
                    p.answered = true;
                }
                return Some(p);
            }
            Err(d) => d,
        };
        let (changed, back) = kit::swap_values::<N>(&mut self.v, data);
        if changed {
            kit::sanitize(&TABLE, &mut self.v[..]);
            self.dirty = true;
        }
        back
    }

    /// A transport jump forgets filters, histories and running steps, not the song's
    /// measurement (that restarts when playback starts, as the Analyzer does).
    fn reset(&mut self) {
        self.loud.reset();
        self.key_loud.reset();
        self.step_n = 0;
        for s in &mut self.stats {
            s.reset();
        }
        self.ext.reset();
        self.stereo.reset();
        self.spec.reset();
        self.cmp.reset();
        self.key_tp = [0.0; 30];
    }

    fn latency_samples(&self) -> usize {
        0
    }

    fn tail_samples(&self) -> Option<usize> {
        Some(0)
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        self.loud.meters(out);
        let l = &self.ext.out;
        let st = &*self.stereo_out;
        let ch = [&self.stats[0].out, &self.stats[1].out];
        out[10] = l.m_max;
        out[11] = l.s_max;
        out[12] = l.psr;
        out[13] = l.plr;
        out[14] = ch[0].peak.max(ch[1].peak);
        out[15] = (ch[0].clips + ch[1].clips) as f32;
        out[16] = [out[2], out[1], out[0]][self.d.headline.min(2)];
        out[17] = l.to_target;
        out[18] = if l.has_target { l.target_lo } else { -200.0 };
        out[19] = st.corr;
        out[20] = st.bands.iter().filter(|b| !StereoMeter::quiet(b.level)).fold(1.0f32, |m, b| m.min(b.corr));
        out[21] = st.low.side_mid;
        out[22] = st.bands.iter().filter(|b| !StereoMeter::quiet(b.level)).fold(0.0f32, |m, b| m.max(b.mono_loss));
        out[23] = self.health.out.problems as f32;
        out[24] = self.health.out.quiet as f32;
        out[25] = self.cmp.out.match_db;
        out[26] = self.cmp.out.key_i;
        out[27] = self.spec.out.clash_max;
        out[28] = self.cmp.out.onset_phase;
        out[29] = f32::from(u8::from(l.below_gate));
        out[30] = self.health.out.items[health::TONE_CHECK].value;
        out[31] = self.d.view as f32;
    }
}
