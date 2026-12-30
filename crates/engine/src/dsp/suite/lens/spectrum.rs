//! Lens's analyser on the shared spectrum frames (`dsp::shared::spectrum`): five sources (Mid,
//! Left, Right, Side and the sidechain Key), each with a short FFT and, below 300 Hz, a
//! decimated bass FFT with 16,384-point resolution; two display traces with averaging,
//! fractional-octave smoothing, slope, peak hold and freeze; the 2D spectrogram; the long-term
//! tone balance the Health checker reads; kick-against-bass clash stripes; and the difference
//! curve against the reference.
//!
//! Frames come on a hop of a quarter of the FFT (75 % overlap) counted in samples, so the
//! readings do not depend on the block size. FFT sizes are given at 48 kHz and scale with the
//! rate (×2 at 88.2/96 kHz, ×4 at 176.4/192 kHz), so the resolution in Hz is the same at every
//! rate. Only the sources something reads are fed and analysed.

use crate::dsp::shared::spectrum::{band_power, octave_smooth, slope_db, smoothing_half_width, BandMap, Decimator, FftBank, LogGrid, Ring};

pub const BINS: usize = 512;
pub const SOURCES: usize = 5;
pub const MID: usize = 0;
pub const KEY: usize = 4;
/// Bands below this come from the bass FFT.
pub const LONG_BELOW_HZ: f32 = 300.0;
const LONG_N: usize = 2048;
/// Spectrogram columns kept.
pub const SG_COLS: usize = 256;
/// The analysis grid.
pub const GRID_LO: f32 = 20.0;
pub const GRID_HI: f32 = 20_000.0;

/// Tone bands (Hz): sub, low, mud, mid, harsh, air.
pub const TONE: usize = 6;
pub const TONE_EDGES: [(f32, f32); TONE] =
    [(30.0, 60.0), (60.0, 200.0), (200.0, 500.0), (500.0, 2000.0), (2000.0, 5000.0), (5000.0, 16_000.0)];
pub const TONE_NAMES: [&str; TONE] = ["Sub", "Low", "Mud", "Mid", "Harsh", "Air"];
pub const TONE_MID: usize = 3;
/// The default style curve: power per octave of each tone band against the mid band (dB),
/// a −1.5 dB/oct tilt (the balance a 4.5 dB/oct analyser slope shows as flat, typical of club
/// mixes). The engine can replace it per style ([`LensSpectrum::set_style`]).
pub const STYLE_DEFAULT: [f32; TONE] = [6.84, 4.79, 2.49, 0.0, -2.49, -4.74];
const RUMBLE: (f32, f32) = (5.0, 25.0);

/// What the analyser is set to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpecSet {
    /// FFT size at 48 kHz
    pub fft: usize,
    pub long: bool,
    pub smooth_oct: f32,
    pub slope: f32,
    pub avg_s: f32,
    pub avg_inf: bool,
    pub hold_s: f32,
    pub hold_inf: bool,
    pub fall: f32,
    pub main: usize,
    pub second: Option<usize>,
    pub freeze: bool,
    pub key: bool,
    pub clash_db: f32,
}

impl Default for SpecSet {
    fn default() -> Self {
        SpecSet {
            fft: 4096,
            long: true,
            smooth_oct: 1.0 / 6.0,
            slope: 4.5,
            avg_s: 0.3,
            avg_inf: false,
            hold_s: 2.0,
            hold_inf: false,
            fall: 12.0,
            main: MID,
            second: Some(3),
            freeze: false,
            key: false,
            clash_db: 12.0,
        }
    }
}

/// The analyser's readings, written on the audio thread at each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpecReadings {
    pub frames: u64,
    /// band centres (Hz)
    pub freqs: [f32; BINS],
    /// display traces (dB, slope applied); the second is −200 when off
    pub main: [f32; BINS],
    pub second: [f32; BINS],
    pub peak: [f32; BINS],
    /// the key's spectrum (dB, same treatment as the main trace)
    pub key: [f32; BINS],
    /// long-term spectrum of the mix (dB, no slope)
    pub long_term: [f32; BINS],
    /// mix minus reference, level-matched (dB, 1/3 octave), 0 without a key
    pub diff: [f32; BINS],
    /// kick-against-bass clash per band (0..1), below 300 Hz
    pub clash: [f32; BINS],
    pub clash_max: f32,
    pub clash_hz: f32,
    /// tone balance: power per octave against the mid band (dB), of the mix and of the key
    pub tone: [f32; TONE],
    pub tone_key: [f32; TONE],
    /// seconds of audio in the tone balance (mix, key)
    pub tone_secs: f32,
    pub tone_key_secs: f32,
    /// power below 25 Hz against the whole (dB)
    pub rumble: f32,
}

impl SpecReadings {
    fn blank(grid: &LogGrid<BINS>) -> Self {
        let mut freqs = [0.0; BINS];
        for (k, f) in freqs.iter_mut().enumerate() {
            *f = grid.centre(k);
        }
        SpecReadings {
            frames: 0,
            freqs,
            main: [-200.0; BINS],
            second: [-200.0; BINS],
            peak: [-200.0; BINS],
            key: [-200.0; BINS],
            long_term: [-200.0; BINS],
            diff: [0.0; BINS],
            clash: [0.0; BINS],
            clash_max: 0.0,
            clash_hz: 0.0,
            tone: [0.0; TONE],
            tone_key: [0.0; TONE],
            tone_secs: 0.0,
            tone_key_secs: 0.0,
            rumble: -200.0,
        }
    }
}

struct Source {
    ring: Ring,
    dec: Decimator,
    lring: Ring,
    on: bool,
    /// newest frame: peak power per band (short above 300 Hz, bass FFT below)
    raw: [f32; BINS],
    lraw: [f32; BINS],
}

#[derive(Clone, Copy)]
struct Trace {
    src: Option<usize>,
    avg: [f32; BINS],
    n: u64,
    held: [f32; BINS],
    hold_left: [f32; BINS],
}

impl Trace {
    fn new() -> Self {
        Trace { src: None, avg: [0.0; BINS], n: 0, held: [-200.0; BINS], hold_left: [0.0; BINS] }
    }
}

/// Long-term sums of one source (tone bands, rumble, spectrum).
#[derive(Clone, Copy)]
struct LongTerm {
    tone: [f64; TONE],
    tone_n: [u64; TONE],
    rumble: f64,
    rumble_n: u64,
    total: f64,
    total_n: u64,
    spec: [f64; BINS],
    spec_n: u64,
    clash: [f32; BINS],
}

impl LongTerm {
    fn new() -> Self {
        LongTerm {
            tone: [0.0; TONE],
            tone_n: [0; TONE],
            rumble: 0.0,
            rumble_n: 0,
            total: 0.0,
            total_n: 0,
            spec: [0.0; BINS],
            spec_n: 0,
            clash: [0.0; BINS],
        }
    }
    fn tone_db(&self, b: usize) -> Option<f32> {
        if self.tone_n[b] == 0 || self.tone[b] <= 0.0 {
            return None;
        }
        let (lo, hi) = TONE_EDGES[b];
        Some((10.0 * (self.tone[b] / self.tone_n[b] as f64 / (hi / lo).log2() as f64).log10()) as f32)
    }
    fn tone_rel(&self, out: &mut [f32; TONE]) {
        let m = self.tone_db(TONE_MID);
        for (b, o) in out.iter_mut().enumerate() {
            *o = match (self.tone_db(b), m) {
                (Some(v), Some(m)) => v - m,
                _ => 0.0,
            };
        }
    }
    fn secs(&self, hop_s: f32) -> f32 {
        self.tone_n[TONE_MID] as f32 * hop_s
    }
}

// Globally distinct epochs prevent a reopened or replaced FX slot from inheriting old pixels.
static VISUAL_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
fn visual_epoch() -> u64 {
    VISUAL_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub struct LensSpectrum {
    sr: f32,
    mult: usize,
    grid: LogGrid<BINS>,
    bank: FftBank,
    lbank: FftBank,
    maps: [BandMap<BINS>; 3],
    lmap: BandMap<BINS>,
    long_top: usize,
    src: Vec<Source>,
    pow: Vec<f32>,
    lpow: Vec<f32>,
    traces: [Trace; 2],
    key_trace: Trace,
    lt: [LongTerm; 2],
    prefix: Vec<f64>,
    tmp: [f32; BINS],
    tmp2: [f32; BINS],
    sg: Box<[[u8; BINS]; SG_COLS]>,
    sg_head: usize,
    sg_epoch: u64,
    sg_written: u64,
    t: u64,
    set: SpecSet,
    pub out: SpecReadings,
}

/// Rate multiple for FFT sizes: 1, 2 or 4.
pub fn rate_mult(sr: f32) -> usize {
    if sr >= 160_000.0 {
        4
    } else if sr >= 80_000.0 {
        2
    } else {
        1
    }
}

const FFT48: [usize; 3] = [2048, 4096, 8192];

impl LensSpectrum {
    /// Allocates everything for `sr` (off the audio thread).
    pub fn new(sr: f32) -> Self {
        let mult = rate_mult(sr);
        let sizes = [FFT48[0] * mult, FFT48[1] * mult, FFT48[2] * mult];
        let grid = LogGrid::<BINS>::new(GRID_LO, GRID_HI.min(0.49 * sr));
        let mut maps = [BandMap::<BINS>::default(); 3];
        for (m, &n) in maps.iter_mut().zip(sizes.iter()) {
            m.build(&grid, n, sr);
        }
        let dec_factor = 8 * mult;
        let mut lmap = BandMap::<BINS>::default();
        lmap.build(&grid, LONG_N, sr / dec_factor as f32);
        let src = (0..SOURCES)
            .map(|_| Source {
                ring: Ring::new(sizes[2]),
                dec: Decimator::new(dec_factor, sr),
                lring: Ring::new(LONG_N),
                on: false,
                raw: [0.0; BINS],
                lraw: [0.0; BINS],
            })
            .collect();
        LensSpectrum {
            sr,
            mult,
            grid,
            bank: FftBank::new(&sizes),
            lbank: FftBank::new(&[LONG_N]),
            maps,
            lmap,
            long_top: grid.band_of(LONG_BELOW_HZ),
            src,
            pow: vec![0.0; sizes[2] / 2 + 1],
            lpow: vec![0.0; LONG_N / 2 + 1],
            traces: [Trace::new(); 2],
            key_trace: Trace::new(),
            lt: [LongTerm::new(); 2],
            prefix: vec![0.0; BINS + 1],
            tmp: [0.0; BINS],
            tmp2: [0.0; BINS],
            sg: Box::new([[0u8; BINS]; SG_COLS]),
            sg_head: 0,
            sg_epoch: visual_epoch(),
            sg_written: 0,
            t: 0,
            set: SpecSet::default(),
            out: SpecReadings::blank(&grid),
        }
    }

    pub fn grid(&self) -> &LogGrid<BINS> {
        &self.grid
    }

    /// New settings (no allocation). Sources that start being read begin from what they hold.
    pub fn configure(&mut self, s: SpecSet) {
        let fft = if FFT48.contains(&s.fft) { s.fft } else { 4096 };
        let next = SpecSet { fft, ..s };
        if (next.fft, next.main, next.slope, next.smooth_oct, next.long, next.avg_s, next.avg_inf)
            != (self.set.fft, self.set.main, self.set.slope, self.set.smooth_oct, self.set.long, self.set.avg_s, self.set.avg_inf)
        {
            self.reset_visual();
        }
        self.set = next;
        for (i, x) in self.src.iter_mut().enumerate() {
            x.on = i == MID || i == s.main || s.second == Some(i) || (i == KEY && s.key);
        }
    }

    fn short_n(&self) -> usize {
        self.set.fft * self.mult
    }

    fn hop(&self) -> u64 {
        (self.short_n() / 4) as u64
    }

    fn long_hop(&self) -> u64 {
        (LONG_N / 4 * self.src[0].dec.factor()) as u64
    }

    /// One sample of every source: [mid, left, right, side, key] (finite).
    #[inline]
    pub fn feed(&mut self, x: [f32; SOURCES]) {
        let long = self.set.long;
        for (s, &v) in self.src.iter_mut().zip(x.iter()) {
            if s.on {
                s.ring.push(v);
                if long {
                    if let Some(y) = s.dec.feed(v) {
                        s.lring.push(y);
                    }
                }
            }
        }
        self.t += 1;
        if long && self.t.is_multiple_of(self.long_hop()) {
            self.long_frame();
        }
        if self.t.is_multiple_of(self.hop()) {
            self.short_frame();
        }
    }

    fn long_frame(&mut self) {
        let top = self.long_top;
        for i in 0..SOURCES {
            if !self.src[i].on {
                continue;
            }
            if !self.lbank.power(&self.src[i].lring, LONG_N, &mut self.lpow) {
                continue;
            }
            let s = &mut self.src[i];
            self.lmap.peak(&self.lpow, &mut s.lraw, 0, top);
            if let Some(j) = lt_index(i) {
                let bin = self.lmap.bin_hz;
                let lt = &mut self.lt[j];
                for b in 0..2 {
                    let (lo, hi) = TONE_EDGES[b];
                    lt.tone[b] += band_power(&self.lpow, bin, lo, hi) as f64;
                    lt.tone_n[b] += 1;
                }
                lt.rumble += band_power(&self.lpow, bin, RUMBLE.0, RUMBLE.1) as f64;
                lt.rumble_n += 1;
            }
        }
    }

    fn short_frame(&mut self) {
        let n = self.short_n();
        let fi = FFT48.iter().position(|&f| f == self.set.fft).unwrap_or(1);
        let top = self.long_top;
        let long = self.set.long;
        let pow = &mut self.pow[..n / 2 + 1];
        for i in 0..SOURCES {
            if !self.src[i].on || !self.bank.power(&self.src[i].ring, n, pow) {
                continue;
            }
            let s = &mut self.src[i];
            let map = &self.maps[fi];
            if long {
                map.peak(pow, &mut s.raw, top, BINS);
                s.raw[..top].copy_from_slice(&s.lraw[..top]);
            } else {
                map.peak(pow, &mut s.raw, 0, BINS);
            }
            if let Some(j) = lt_index(i) {
                let lt = &mut self.lt[j];
                let from = if long { 2 } else { 0 };
                for b in from..TONE {
                    let (lo, hi) = TONE_EDGES[b];
                    lt.tone[b] += band_power(pow, map.bin_hz, lo, hi) as f64;
                    lt.tone_n[b] += 1;
                }
                if !long {
                    lt.rumble += band_power(pow, map.bin_hz, RUMBLE.0, RUMBLE.1) as f64;
                    lt.rumble_n += 1;
                }
                lt.total += pow[1..].iter().map(|&p| p as f64).sum::<f64>();
                lt.total_n += 1;
                for (a, &r) in lt.spec.iter_mut().zip(s.raw.iter()) {
                    *a += r as f64;
                }
                lt.spec_n += 1;
            }
        }
        self.after_frame();
    }

    fn after_frame(&mut self) {
        let hop_s = self.hop() as f32 / self.sr;
        let set = self.set;
        self.out.frames += 1;
        // clash averages (1 s) of the mix and the key, below 300 Hz
        let a = 1.0 - (-hop_s / 1.0f32).exp();
        for j in 0..2 {
            let i = if j == 0 { MID } else { KEY };
            if !self.src[i].on {
                continue;
            }
            let raw = self.src[i].raw;
            let c = &mut self.lt[j].clash;
            for k in 0..self.long_top {
                c[k] += (raw[k] - c[k]) * a;
            }
        }
        if !set.freeze {
            for t in 0..2 {
                let src = if t == 0 { Some(set.main) } else { set.second };
                let mut tr = self.traces[t];
                let mut out = [-200.0f32; BINS];
                if let Some(s) = src {
                    let raw = self.src[s].raw;
                    self.trace(&mut tr, src, &raw, hop_s, &mut out, t == 0);
                } else {
                    tr.src = None;
                }
                self.traces[t] = tr;
                if t == 0 {
                    self.out.main = out;
                    self.out.peak = tr.held;
                } else {
                    self.out.second = out;
                }
            }
            if set.key {
                let mut tr = self.key_trace;
                let mut out = [-200.0f32; BINS];
                let raw = self.src[KEY].raw;
                self.trace(&mut tr, Some(KEY), &raw, hop_s, &mut out, false);
                self.key_trace = tr;
                self.out.key = out;
            }
            // spectrogram column from the main trace
            let col = &mut self.sg[self.sg_head];
            for (c, &d) in col.iter_mut().zip(self.out.main.iter()) {
                *c = (((d + 120.0) / 120.0).clamp(0.0, 1.0) * 255.0) as u8;
            }
            self.sg_head = (self.sg_head + 1) % SG_COLS;
            self.sg_written += 1;
        }
        self.long_term_out(hop_s);
    }

    fn trace(&mut self, tr: &mut Trace, src: Option<usize>, raw: &[f32; BINS], dt: f32, out: &mut [f32; BINS], hold: bool) {
        let set = self.set;
        if tr.src != src {
            tr.src = src;
            tr.n = 0;
            tr.held = [-200.0; BINS];
            tr.hold_left = [0.0; BINS];
        }
        if tr.n == 0 {
            tr.avg = *raw;
        } else if set.avg_inf {
            let w = 1.0 / (tr.n + 1) as f32;
            for (a, &r) in tr.avg.iter_mut().zip(raw.iter()) {
                *a += (r - *a) * w;
            }
        } else if set.avg_s <= 0.0 {
            tr.avg = *raw;
        } else {
            let a = 1.0 - (-dt / set.avg_s).exp();
            for (v, &r) in tr.avg.iter_mut().zip(raw.iter()) {
                *v += (r - *v) * a;
            }
        }
        tr.n += 1;
        let half = smoothing_half_width(set.smooth_oct, self.grid.per_octave());
        octave_smooth(&tr.avg, &mut self.tmp, &mut self.prefix, half);
        for k in 0..BINS {
            let p = self.tmp[k];
            let d = if p > 1e-20 { 10.0 * p.log10() } else { -200.0 };
            out[k] = if d > -199.0 { (d + slope_db(self.grid.centre(k), set.slope)).max(-200.0) } else { -200.0 };
        }
        if hold {
            for k in 0..BINS {
                if out[k] >= tr.held[k] {
                    tr.held[k] = out[k];
                    tr.hold_left[k] = set.hold_s;
                } else if set.hold_inf {
                } else if tr.hold_left[k] > 0.0 {
                    tr.hold_left[k] -= dt;
                } else {
                    tr.held[k] = (tr.held[k] - set.fall * dt).max(out[k]);
                }
            }
        }
    }

    fn long_term_out(&mut self, hop_s: f32) {
        let lt = self.lt[0];
        if lt.spec_n > 0 {
            for k in 0..BINS {
                let p = lt.spec[k] / lt.spec_n as f64;
                self.out.long_term[k] = if p > 1e-20 { (10.0 * p.log10()) as f32 } else { -200.0 };
            }
        }
        lt.tone_rel(&mut self.out.tone);
        self.out.tone_secs = lt.secs(hop_s);
        self.out.rumble = if lt.rumble_n > 0 && lt.total_n > 0 && lt.total > 0.0 {
            let r = (lt.rumble / lt.rumble_n as f64) / (lt.total / lt.total_n as f64);
            if r > 1e-20 {
                (10.0 * r.log10()) as f32
            } else {
                -200.0
            }
        } else {
            -200.0
        };
        if self.set.key {
            let kt = self.lt[1];
            kt.tone_rel(&mut self.out.tone_key);
            self.out.tone_key_secs = kt.secs(hop_s);
            // clash stripes
            let (cm, ck) = (&self.lt[0].clash, &self.lt[1].clash);
            let top = self.long_top;
            let pk = |c: &[f32; BINS]| c[..top].iter().fold(0.0f32, |m, &v| m.max(v));
            let (pm, pkk) = (pk(cm), pk(ck));
            let rel = |v: f32, p: f32, w: f32| {
                if v < 1e-8 || p <= 0.0 {
                    0.0
                } else {
                    (1.0 - 10.0 * (p / v).log10() / w).clamp(0.0, 1.0)
                }
            };
            let (mut best, mut at) = (0.0f32, 0usize);
            for k in 0..BINS {
                let c = if k < top { rel(cm[k], pm, self.set.clash_db).min(rel(ck[k], pkk, self.set.clash_db)) } else { 0.0 };
                self.out.clash[k] = c;
                if c > best {
                    best = c;
                    at = k;
                }
            }
            self.out.clash_max = best;
            self.out.clash_hz = if best > 0.0 { self.grid.centre(at) } else { 0.0 };
        } else {
            self.out.clash = [0.0; BINS];
            self.out.clash_max = 0.0;
            self.out.clash_hz = 0.0;
            self.out.tone_key = [0.0; TONE];
            self.out.tone_key_secs = 0.0;
        }
    }

    /// The difference curve (mix minus key, `match_db` removed, 1/3 octave); called each step.
    pub fn update_diff(&mut self, match_db: f32) {
        let (a, b) = (&self.lt[0], &self.lt[1]);
        if !self.set.key || a.spec_n == 0 || b.spec_n == 0 {
            self.out.diff = [0.0; BINS];
            return;
        }
        for k in 0..BINS {
            let pa = a.spec[k] / a.spec_n as f64;
            let pb = b.spec[k] / b.spec_n as f64;
            self.tmp2[k] = if pa > 1e-20 && pb > 1e-20 { (pa / pb) as f32 } else { 1.0 };
        }
        let half = smoothing_half_width(1.0 / 3.0, self.grid.per_octave());
        octave_smooth(&self.tmp2, &mut self.tmp, &mut self.prefix, half);
        for k in 0..BINS {
            self.out.diff[k] = 10.0 * self.tmp[k].max(1e-20).log10() - match_db;
        }
    }

    /// The spectrogram (columns of 512 bands, 0 = −120 dB, 255 = 0 dB) and the next column to
    /// be written (the oldest).
    pub fn spectrogram(&self) -> (&[[u8; BINS]; SG_COLS], usize) {
        (&self.sg, self.sg_head)
    }

    /// Copy only new, contiguous time columns in chronological order into caller-owned storage.
    /// Returns (epoch, newest cursor, reset, columns, seconds/column, low Hz, high Hz).
    pub fn copy_visual(&self, epoch: Option<u64>, after: Option<u64>, dst: &mut [u8]) -> (u64, u64, bool, usize, f32, f32, f32) {
        let capacity = (dst.len() / BINS).min(SG_COLS) as u64;
        let retained = self.sg_written.min(SG_COLS as u64);
        let available = after.filter(|&n| epoch == Some(self.sg_epoch) && n <= self.sg_written).map(|n| self.sg_written - n);
        let reset = available.map_or(true, |n| n > retained || n > capacity);
        let count = if reset { retained.min(capacity) } else { available.unwrap_or(0) };
        let first = (self.sg_head + SG_COLS - count as usize) % SG_COLS;
        for i in 0..count as usize {
            dst[i * BINS..(i + 1) * BINS].copy_from_slice(&self.sg[(first + i) % SG_COLS]);
        }
        (
            self.sg_epoch,
            self.sg_written,
            reset,
            count as usize,
            self.hop() as f32 / self.sr,
            self.grid.centre(0),
            self.grid.centre(BINS - 1),
        )
    }

    fn reset_visual(&mut self) {
        self.sg_head = 0;
        self.sg_epoch = visual_epoch();
        self.sg_written = 0;
    }

    /// A new measurement: forgets the long-term sums, the averages and the holds.
    pub fn restart(&mut self) {
        self.lt = [LongTerm::new(); 2];
        for t in self.traces.iter_mut().chain(std::iter::once(&mut self.key_trace)) {
            t.n = 0;
            t.held = [-200.0; BINS];
            t.hold_left = [0.0; BINS];
        }
    }

    /// Forgets the sample histories (transport jump).
    pub fn reset(&mut self) {
        for s in self.src.iter_mut() {
            s.ring.clear();
            s.lring.clear();
            s.dec.clear();
            s.raw = [0.0; BINS];
            s.lraw = [0.0; BINS];
        }
        for t in self.traces.iter_mut().chain(std::iter::once(&mut self.key_trace)) {
            t.n = 0;
        }
        self.t = 0;
        self.reset_visual();
    }
}

fn lt_index(src: usize) -> Option<usize> {
    match src {
        MID => Some(0),
        KEY => Some(1),
        _ => None,
    }
}
