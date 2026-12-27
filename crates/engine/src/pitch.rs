//! Monophonic pitch: detection (YIN on a 4× decimated stream) and pitch shifting
//! (TD-PSOLA, which keeps the formants of a voice where they are).
//! Shared by the real-time corrector and the offline note editor.

use crate::dsp::{Biquad, FilterType};

pub const MIN_HZ: f32 = 60.0;
pub const MAX_HZ: f32 = 1100.0;

pub fn hz_to_midi(hz: f32) -> f32 {
    69.0 + 12.0 * (hz / 440.0).log2()
}
pub fn midi_to_hz(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}

/// Streaming YIN. Feed samples at the device rate; read `hz` / `confidence`.
pub struct Detector {
    dec: usize,
    lp1: Biquad,
    lp2: Biquad,
    phase: usize,
    buf: Vec<f32>,
    w: usize,
    win: usize,
    tau_min: usize,
    tau_max: usize,
    /// allocated maximum lag (`tau_max` can be narrowed by `set_range`)
    tau_cap: usize,
    hop: usize,
    since: usize,
    d: Vec<f32>,
    frame: Vec<f32>,
    pub hz: f32,
    pub confidence: f32,
    pub rms: f32,
    /// Pitch the caller expects (Hz, 0 = none): in frames without a clear dip the
    /// dip nearest to it wins over a louder harmonic's.
    pub hint: f32,
    sr_dec: f32,
    /// judge the newest audio instead of the middle of the buffer (see [`Detector::live`])
    newest: bool,
}

impl Detector {
    pub fn new(sr: f32) -> Self {
        let dec = ((sr / 12000.0).round() as usize).max(1);
        let sr_dec = sr / dec as f32;
        let mut lp1 = Biquad::default();
        let mut lp2 = Biquad::default();
        lp1.set(FilterType::Lowpass, sr, sr_dec * 0.4, 0.54, 0.0);
        lp2.set(FilterType::Lowpass, sr, sr_dec * 0.4, 1.31, 0.0);
        let tau_max = (sr_dec / MIN_HZ) as usize + 2;
        let tau_min = ((sr_dec / MAX_HZ) as usize).max(2);
        let win = (tau_max * 2).next_power_of_two().max(256);
        Self {
            dec,
            lp1,
            lp2,
            phase: 0,
            buf: vec![0.0; win + tau_max + 4],
            w: 0,
            win,
            tau_min,
            tau_max,
            tau_cap: tau_max,
            hop: (sr_dec * 0.004) as usize + 1,
            since: 0,
            d: vec![0.0; tau_max + 2],
            frame: vec![0.0; win + tau_max + 4],
            hz: 0.0,
            confidence: 0.0,
            hint: 0.0,
            rms: 0.0,
            sr_dec,
            newest: false,
        }
    }

    /// For hearing yourself while you sing: an estimate is about the newest sound, over half the
    /// time (21 ms), so it is some 15 ms old instead of 30. A little less sure on rough voices.
    pub fn live(sr: f32) -> Self {
        let mut d = Self::new(sr);
        d.win /= 2;
        d.newest = true;
        d
    }

    /// Back to the state right after `new` (the search range and `hint` are the caller's).
    pub fn clear(&mut self) {
        self.lp1.reset();
        self.lp2.reset();
        self.phase = 0;
        self.buf.fill(0.0);
        self.w = 0;
        self.since = 0;
        self.hz = 0.0;
        self.confidence = 0.0;
        self.rms = 0.0;
        self.hint = 0.0;
    }

    /// Latency of an estimate, in device samples (half the analysis window).
    /// Search only between `lo` and `hi` Hz (within MIN_HZ‥MAX_HZ). Latency is unchanged.
    pub fn set_range(&mut self, lo: f32, hi: f32) {
        let (lo, hi) = (lo.clamp(MIN_HZ, MAX_HZ), hi.clamp(MIN_HZ, MAX_HZ));
        self.tau_max = ((self.sr_dec / lo) as usize + 2).min(self.tau_cap);
        self.tau_min = ((self.sr_dec / hi) as usize).max(2).min(self.tau_max.saturating_sub(4));
    }

    pub fn latency(&self) -> usize {
        // (live: of a middling voice, 180 Hz)
        (self.win + if self.newest { (self.sr_dec / 180.0) as usize } else { self.tau_cap }) / 2 * self.dec
    }

    #[inline]
    pub fn push(&mut self, x: f32) -> bool {
        let y = self.lp2.tick(self.lp1.tick(x));
        self.phase += 1;
        if self.phase < self.dec {
            return false;
        }
        self.phase = 0;
        let n = self.buf.len();
        self.buf[self.w] = y;
        self.w = (self.w + 1) % n;
        self.since += 1;
        if self.since >= self.hop {
            self.since = 0;
            self.analyze();
            return true;
        }
        false
    }

    /// The difference at lag `i` as if read at the bottom of the dip there, between the lags.
    fn depth(&self, i: usize) -> f32 {
        let (a, b, c) = (self.d[i - 1], self.d[i], self.d[i + 1]);
        let den = a - 2.0 * b + c;
        if b > a || b > c || den <= 1e-9 {
            return b;
        }
        (b - (a - c) * (a - c) / (8.0 * den)).max(0.0)
    }

    /// The deepest dip within 3 lags of `i`.
    fn deepest(&self, i: usize) -> f32 {
        (i - 3..=i + 3).map(|j| self.depth(j)).fold(f32::MAX, f32::min)
    }

    fn analyze(&mut self) {
        let n = self.buf.len();
        for i in 0..n {
            // newest first when only the newest counts: what is compared is the same backwards
            let at = if self.newest { self.w + n - 1 - i } else { self.w + i };
            self.frame[i] = self.buf[at % n];
        }
        let x = &self.frame;
        let (win, tmin, tmax) = (self.win, self.tau_min, self.tau_max);
        let mut e = 0f32;
        for v in &x[..win] {
            e += v * v;
        }
        self.rms = (e / win as f32).sqrt();
        if self.rms < 1e-4 {
            self.hz = 0.0;
            self.confidence = 0.0;
            return;
        }
        // the start of a note: until it fills the window, a cycle seems shorter than it is
        if self.newest {
            let old: f32 = x[win / 2..win].iter().map(|v| v * v).sum();
            if old < 0.1 * e {
                self.hz = 0.0;
                self.confidence = 0.0;
                return;
            }
        }
        // difference function + cumulative mean normalisation
        self.d[0] = 1.0;
        let mut run = 0f32;
        for tau in 1..=tmax {
            let mut s = 0f32;
            for i in 0..win {
                let q = x[i] - x[i + tau];
                s += q * q;
            }
            run += s;
            self.d[tau] = if run > 0.0 { s * tau as f32 / run } else { 1.0 };
        }
        // first dip under the threshold, else the global minimum
        let mut best = 0;
        let mut i = tmin;
        while i < tmax {
            if self.d[i] < 0.15 {
                while i + 1 < tmax && self.d[i + 1] < self.d[i] {
                    i += 1;
                }
                best = i;
                break;
            }
            i += 1;
        }
        if best == 0 {
            best = (tmin..tmax).min_by(|&a, &b| self.d[a].total_cmp(&self.d[b])).unwrap_or(tmin);
            // no clear dip: a loud harmonic can win here; follow the line being sung instead
            if self.hint > 0.0 {
                let th = self.sr_dec / self.hint;
                let (a, b) = (((th * 0.88) as usize).max(tmin), ((th * 1.14) as usize + 1).min(tmax - 1));
                if a < b {
                    let near = (a..=b).min_by(|&x, &y| self.d[x].total_cmp(&self.d[y])).unwrap_or(best);
                    let is_dip = self.d[near] <= self.d[near - 1] && self.d[near] <= self.d[near + 1];
                    if is_dip && self.d[near] < 0.45 {
                        best = near;
                    }
                }
            }
        }
        // a breathy voice repeats after two or four cycles as well as after one, and noise decides
        // which looks best: the shortest that is nearly as good is the note
        if self.d[best] < 0.45 {
            let near = 1.4 * self.d[best] + 0.04;
            let dip = |i: usize| self.d[i] < near && self.d[i] <= self.d[i - 1] && self.d[i] <= self.d[i + 1];
            best = (tmin + 1..best).find(|&i| dip(i)).unwrap_or(best);
            // and a sudden fall by an octave or more needs to look clearly better than the line
            // being sung does
            let held = if self.hint > 0.0 { (self.sr_dec / self.hint).round() as usize } else { 0 };
            if held > tmin && best > held * 8 / 5 {
                let (a, b) = ((held * 15 / 16).max(tmin + 1), held * 17 / 16 + 2);
                let i = (a..b.min(best)).min_by(|&x, &y| self.d[x].total_cmp(&self.d[y])).unwrap_or(best);
                if self.d[i] < (2.5 * self.d[best] + 0.05).min(0.35) {
                    best = i;
                }
            }
        }
        // Harmonic lock: with a weak fundamental and one loud harmonic (phone mics,
        // low male voices) YIN can stop at T/2 or T/3. Tell them apart by the dip
        // pattern at multiples of the candidate: the true period has dips at all of
        // them, T/3 has none at 2·τ (= 2T/3) but one at 3·τ, T/2 none at 3·τ (odd
        // harmonics present) or a much deeper one at 2·τ (only the 2nd is loud).
        if best > 0 {
            let dip = |k: usize| -> Option<f32> {
                let c = best * k;
                let span = k + 1;
                if c + span >= tmax {
                    return None;
                }
                Some((c - span..=c + span).map(|j| self.d[j]).fold(f32::MAX, f32::min))
            };
            let (l2, l3, l4) = (dip(2), dip(3), dip(4));
            let low = |v: Option<f32>| v.is_some_and(|v| v < 0.25);
            let high = |v: Option<f32>| v.is_some_and(|v| v > 0.4);
            let k = if high(l2) && low(l3) {
                3
            } else if low(l2) && high(l3) && (l4.is_none() || low(l4)) {
                2
            } else if best >= 7 && self.depth(best) > 0.03 && l2.is_some() && self.deepest(best * 2) < self.depth(best) * 0.5 {
                // loud 2nd harmonic (a high voice on "ah"): T/2 and 3T/2 look alike, but the true
                // period is clearly deeper; read between the lags, which are coarse up there
                2
            } else if high(l2) && high(l3) && low(l4) {
                4
            } else {
                1
            };
            if k > 1 {
                let c = best * k;
                let span = k + 1;
                best = (c - span..=c + span).min_by(|&a, &b| self.d[a].total_cmp(&self.d[b])).unwrap_or(c);
            }
        }
        let dv = self.d[best];
        // parabolic refinement
        let (a, b, c) = (self.d[best - 1], dv, self.d[best + 1]);
        let den = a - 2.0 * b + c;
        let off = if den.abs() > 1e-9 { 0.5 * (a - c) / den } else { 0.0 };
        let tau = best as f32 + off.clamp(-1.0, 1.0);
        self.confidence = (1.0 - dv).clamp(0.0, 1.0);
        self.hz = if dv < 0.35 { self.sr_dec / tau } else { 0.0 };
    }
}

/// TD-PSOLA pitch shifter. Feed one sample, get one sample `latency()` later.
/// `period` is the input's pitch period in samples (0 = unvoiced → transparent),
/// `ratio` the pitch factor, `formant` the formant factor (1 = keep).
///
/// Analysis marks are epoch-synchronous: each one sits on the strongest peak of a
/// low-passed copy of the input, searched around one period after the previous mark,
/// so every grain is cut at the same point of the glottal cycle (grains cut at drifting
/// phases comb-filter each other — the "metallic", "robotic" sound). Synthesis marks
/// advance by the *measured* spacing of the analysis marks divided by `ratio`, so at
/// ratio 1 synthesis and analysis marks coincide and the output is the input.
pub struct Psola {
    inp: Vec<f32>,
    /// low-passed input, for picking marks on the fundamental rather than a formant ripple
    lpb: Vec<f32>,
    lp1: Biquad,
    lp2: Biquad,
    out: Vec<f32>,
    n: usize,
    tmax: usize,
    next_syn: f64,
    /// current analysis mark and the one after it (input sample positions)
    mark: f64,
    next_mark: f64,
    voiced_prev: bool,
    hann: Vec<f32>,
}

impl Psola {
    pub fn new(sr: f32) -> Self {
        Self::with_min_hz(sr, MIN_HZ)
    }

    /// Like [`Psola::new`], for voices that never go below `min_hz`: the grain bound (and so the
    /// latency, 1.5 periods of `min_hz`) shrinks with it.
    pub fn with_min_hz(sr: f32, min_hz: f32) -> Self {
        let tmax = (sr / min_hz.max(MIN_HZ) * 0.75) as usize + 1; // half-grain bound
        let len = (tmax * 8).next_power_of_two();
        let hann = (0..1025).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 1024.0).cos()).collect();
        let mut lp1 = Biquad::default();
        let mut lp2 = Biquad::default();
        lp1.set(FilterType::Lowpass, sr, 900.0, 0.6, 0.0);
        lp2.set(FilterType::Lowpass, sr, 900.0, 0.6, 0.0);
        Self {
            inp: vec![0.0; len],
            lpb: vec![0.0; len],
            lp1,
            lp2,
            out: vec![0.0; len],
            n: 0,
            tmax,
            next_syn: 0.0,
            mark: 0.0,
            next_mark: 0.0,
            voiced_prev: false,
            hann,
        }
    }

    pub fn latency(&self) -> usize {
        2 * self.tmax
    }

    /// How far back (samples) the grain being shifted right now sits in the input.
    pub fn half_grain(&self) -> usize {
        self.tmax
    }

    pub fn reset(&mut self) {
        self.inp.fill(0.0);
        self.lpb.fill(0.0);
        self.out.fill(0.0);
        self.voiced_prev = false;
    }

    /// Back to the state right after `new`.
    pub fn clear(&mut self) {
        self.reset();
        self.lp1.reset();
        self.lp2.reset();
        self.n = 0;
        self.next_syn = 0.0;
        self.mark = 0.0;
        self.next_mark = 0.0;
    }

    #[inline]
    fn win(&self, x: f32) -> f32 {
        // x in 0..1
        let p = x * 1024.0;
        let i = (p as usize).min(1023);
        let f = p - i as f32;
        self.hann[i] + (self.hann[i + 1] - self.hann[i]) * f
    }

    #[inline]
    fn read(&self, t: f64) -> f32 {
        let m = self.inp.len();
        let i = t.floor();
        let f = (t - i) as f32;
        let a = self.inp[(i as i64).rem_euclid(m as i64) as usize];
        let b = self.inp[((i as i64) + 1).rem_euclid(m as i64) as usize];
        a + (b - a) * f
    }

    /// Strongest positive peak of the low-passed input in `[c − r, c + r]`, not past `limit`.
    fn peak_near(&self, c: f64, r: f64, limit: i64) -> f64 {
        let m = self.lpb.len() as i64;
        let (a, b) = ((c - r).ceil() as i64, ((c + r).floor() as i64).min(limit));
        if b <= a {
            return c;
        }
        let mut best = (a, f32::MIN);
        for k in a..=b {
            let v = self.lpb[k.rem_euclid(m) as usize];
            if v > best.1 {
                best = (k, v);
            }
        }
        best.0 as f64
    }

    #[inline]
    pub fn process(&mut self, x: f32, period: f32, ratio: f32, formant: f32) -> f32 {
        let m = self.inp.len();
        let now = self.n;
        self.inp[now % m] = x;
        self.lpb[now % m] = self.lp2.tick(self.lp1.tick(x));
        let voiced = period >= 8.0;
        let t = if voiced { period.min(self.tmax as f32) } else { (self.tmax as f32 * 0.4).max(32.0) };
        let ratio = if voiced { ratio.clamp(0.25, 4.0) } else { 1.0 };
        let fr = if voiced { formant.clamp(0.5, 2.0) } else { 1.0 };
        let lat = self.tmax as f64;
        let limit = now as i64;
        let tf = t as f64;
        while self.next_syn <= now as f64 {
            let ts = self.next_syn;
            let c = ts - lat; // input time this grain represents
                              // (re)lock the analysis marks: at a voicing change or when they lost the grain
            if voiced != self.voiced_prev || (self.mark - c).abs() > 2.0 * tf {
                self.mark = if voiced { self.peak_near(c, tf * 0.5, limit) } else { c };
                self.next_mark = self.mark + tf;
                self.voiced_prev = voiced;
                // put the grain where its mark is (no time offset): unshifted audio stays
                // sample-exact across voicing changes instead of jumping by up to half a period
                let aligned = self.mark + lat;
                if aligned > now as f64 {
                    self.next_syn = aligned;
                    break;
                }
                self.next_syn = aligned.max(ts - tf * 0.5);
                continue;
            }
            // step to the analysis mark nearest to c
            while self.next_mark - c < c - self.mark {
                self.mark = self.next_mark;
                let guess = self.mark + tf;
                self.next_mark = if voiced { self.peak_near(guess, tf * 0.2, limit).max(self.mark + tf * 0.6) } else { guess };
            }
            // grain: two local periods, centred on the analysis mark, placed at ts
            let span = (self.next_mark - self.mark).clamp(tf * 0.6, tf * 1.4).min(self.tmax as f64);
            let half = span;
            let norm = 1.0 / ratio.max(1e-3);
            let k0 = (ts - half).ceil() as i64;
            let k1 = (ts + half).floor() as i64;
            for k in k0..=k1 {
                let u = ((k as f64 - (ts - half)) / (2.0 * half)) as f32;
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let src = self.mark + (k as f64 - ts) * fr as f64;
                let v = self.read(src) * self.win(u) * norm;
                let idx = (k.rem_euclid(m as i64)) as usize;
                self.out[idx] += v;
            }
            self.next_syn += span / ratio as f64;
        }
        // emit the sample all grains are finished with
        let e = now as i64 - self.tmax as i64;
        let y = if e >= 0 {
            let idx = (e as usize) % m;
            let v = self.out[idx];
            self.out[idx] = 0.0;
            v
        } else {
            0.0
        };
        self.n += 1;
        y
    }
}

/// Semitones from a scale's root up to the major key with the same notes: the major scale and
/// its modes and pentatonic (D dorian → C major, 10 semitones up), the natural minor (A minor → C
/// major). `None` for scales outside that family (harmonic minor, blues, phrygian dominant,
/// chromatic).
pub fn parent_major(scale: u32) -> Option<u8> {
    match scale {
        1 | 3 => Some(0),
        2 | 4 => Some(3),
        7 => Some(10),
        8 => Some(8),
        10 => Some(7),
        11 => Some(5),
        _ => None,
    }
}

/// The last scale id [`scale_mask`] knows (ids above it read as chromatic).
pub const LAST_SCALE: u32 = 11;

/// Scale masks (bit k = pitch class k above the key is allowed).
pub fn scale_mask(scale: u32) -> u16 {
    match scale {
        1 => 0b1010_1011_0101,  // major: 0 2 4 5 7 9 11
        2 => 0b0101_1010_1101,  // natural minor: 0 2 3 5 7 8 10
        3 => 0b0010_1001_0101,  // major pentatonic: 0 2 4 7 9
        4 => 0b0100_1010_1001,  // minor pentatonic: 0 3 5 7 10
        5 => 0b1001_1010_1101,  // harmonic minor: 0 2 3 5 7 8 11
        6 => 0b0100_1110_1001,  // blues: 0 3 5 6 7 10
        7 => 0b0110_1010_1101,  // dorian: 0 2 3 5 7 9 10
        8 => 0b0101_1010_1011,  // phrygian: 0 1 3 5 7 8 10
        9 => 0b0101_1011_0011,  // phrygian dominant: 0 1 4 5 7 8 10
        10 => 0b1010_1101_0101, // lydian: 0 2 4 6 7 9 11
        11 => 0b0110_1011_0101, // mixolydian: 0 2 4 5 7 9 10
        _ => 0b1111_1111_1111,
    }
}

/// Nearest allowed MIDI note to `m` for `key` (0 = C) and `mask`.
pub fn snap(m: f32, key: u32, mask: u16) -> f32 {
    let base = m.round() as i32;
    let mut best = base as f32;
    let mut bd = f32::MAX;
    for d in -6..=6 {
        let n = base + d;
        let pc = (n - key as i32).rem_euclid(12) as u16;
        if mask & (1 << pc) != 0 {
            let dist = (n as f32 - m).abs();
            if dist < bd {
                bd = dist;
                best = n as f32;
            }
        }
    }
    best
}

// -------------------------------------------------------------- offline analysis

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteBlob {
    /// Seconds into the source.
    pub start: f64,
    pub end: f64,
    /// Average pitch (MIDI, fractional).
    pub pitch: f32,
    /// Peak level 0..1, for drawing the blob's thickness.
    pub level: f32,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PitchAnalysis {
    /// Frames per second of `curve` / `levels` / `confidence`.
    pub rate: f32,
    /// MIDI pitch per frame; NaN where unvoiced (breaths, sibilants, silence).
    pub curve: Vec<f32>,
    pub levels: Vec<f32>,
    /// How sure the detector is of the pitch, 0..1 per frame.
    pub confidence: Vec<f32>,
    pub notes: Vec<NoteBlob>,
    /// Which detector produced the curve: "yin" or the estimator's name.
    pub backend: String,
    /// Which segmenter produced `notes`: "tracker" (the built-in note tracker) or the note
    /// model's name.
    pub note_backend: String,
    /// Spectral onset strength per frame (new syllables on a held pitch); not sent to the UI.
    #[serde(skip)]
    pub onsets: Vec<f32>,
}

pub const ANALYSIS_RATE: f32 = 200.0;

/// F0 per frame from an estimator other than the built-in YIN (e.g. a neural model).
pub struct F0Track {
    pub rate: f32,
    /// Hz, 0 = unvoiced.
    pub hz: Vec<f32>,
    pub confidence: Vec<f32>,
}

/// A replaceable pitch detector for offline analysis.
pub trait F0Estimator: Send + Sync {
    fn name(&self) -> &'static str;
    fn estimate(&self, mono: &[f32], sr: f32) -> Result<F0Track, String>;
}

/// A sung note as a note-segmentation model hears it (seconds, MIDI).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelNote {
    pub start: f64,
    pub end: f64,
    pub pitch: f32,
}

/// A replaceable note segmenter for offline analysis (e.g. a neural note-transcription model):
/// where each sung note starts and which key it is. The pitch curve still comes from the F0
/// detector; [`crate::note_track::from_model`] fits the model's notes to it.
pub trait NoteEstimator: Send + Sync {
    fn name(&self) -> &'static str;
    fn notes(&self, mono: &[f32], sr: f32) -> Result<Vec<ModelNote>, String>;
}

/// Analysis with the pitch detector `est` and the note model `notes` when given; each falls
/// back to the built-in one (YIN, the note tracker) when missing or failing.
pub fn analyze_full(mono: &[f32], sr: f32, est: Option<&dyn F0Estimator>, notes: Option<&dyn NoteEstimator>) -> PitchAnalysis {
    let mut a = analyze_with(mono, sr, est);
    if let Some(m) = notes {
        match m.notes(mono, sr) {
            Ok(raw) => {
                a.notes = crate::note_track::from_model(&raw, &a.curve, &a.levels, a.rate);
                a.note_backend = m.name().to_string();
            }
            Err(e) => log::warn!("{} failed ({e}); using the note tracker", m.name()),
        }
    }
    a
}

/// Analysis with `est` when given (falls back to YIN if it fails).
pub fn analyze_with(mono: &[f32], sr: f32, est: Option<&dyn F0Estimator>) -> PitchAnalysis {
    let Some(est) = est else { return analyze(mono, sr) };
    let tr = match est.estimate(mono, sr) {
        Ok(t) if !t.hz.is_empty() && t.rate > 0.0 => t,
        Ok(_) => return analyze(mono, sr),
        Err(e) => {
            log::warn!("{} failed ({e}); using YIN", est.name());
            return analyze(mono, sr);
        }
    };
    let step = (sr / ANALYSIS_RATE) as usize;
    let frames = mono.len() / step + 1;
    let levels = frame_levels(mono, sr, frames);
    let mut curve = vec![f32::NAN; frames];
    let mut confidence = vec![0f32; frames];
    for f in 0..frames {
        let x = f as f32 / ANALYSIS_RATE * tr.rate;
        let i = x.floor() as usize;
        if i >= tr.hz.len() {
            break;
        }
        let j = (i + 1).min(tr.hz.len() - 1);
        let w = x - i as f32;
        let (a, b) = (tr.hz[i], tr.hz[j]);
        confidence[f] = tr.confidence[i] + (tr.confidence[j] - tr.confidence[i]) * w;
        // interpolate in pitch, never across a voicing edge
        curve[f] = match (a > 0.0, b > 0.0) {
            (true, true) => hz_to_midi(a) + (hz_to_midi(b) - hz_to_midi(a)) * w,
            (true, false) if w < 0.5 => hz_to_midi(a),
            (false, true) if w >= 0.5 => hz_to_midi(b),
            _ => f32::NAN,
        };
    }
    let onsets = onset_strength(mono, sr, frames);
    finish(curve, levels, confidence, onsets, est.name())
}

/// Spectral flux per analysis frame: how much the log energy of 24 bands (150 Hz–7 kHz) rises
/// over 10 ms. A new syllable (consonant, vowel change) shows as a peak even where the pitch and
/// the level hold.
pub fn onset_strength(mono: &[f32], sr: f32, frames: usize) -> Vec<f32> {
    use realfft::RealFftPlanner;
    let step = (sr / ANALYSIS_RATE) as usize;
    let n = ((sr * 0.023) as usize).next_power_of_two().max(256);
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let mut buf = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
    const BANDS: usize = 24;
    let edge = |k: usize| ((150.0f32 * (7000.0f32 / 150.0).powf(k as f32 / BANDS as f32)) * n as f32 / sr) as usize;
    let edges: Vec<usize> = (0..=BANDS).map(|k| edge(k).clamp(1, n / 2)).collect();
    let mut prev: Vec<[f32; BANDS]> = vec![[0.0; BANDS]; 2];
    let mut out = vec![0f32; frames];
    for (f, o) in out.iter_mut().enumerate() {
        let c = f * step;
        for (i, (b, w)) in buf.iter_mut().zip(&win).enumerate() {
            let j = (c + i).checked_sub(n / 2);
            *b = j.and_then(|j| mono.get(j)).copied().unwrap_or(0.0) * w;
        }
        if fft.process(&mut buf, &mut spec).is_err() {
            continue;
        }
        let mut cur = [0f32; BANDS];
        for k in 0..BANDS {
            let (a, b) = (edges[k], edges[k + 1].max(edges[k] + 1));
            let e: f32 = spec[a..b].iter().map(|x| x.norm_sqr()).sum::<f32>() / (b - a) as f32;
            cur[k] = (e + 1e-9).ln();
        }
        if f >= 2 {
            *o = cur.iter().zip(&prev[0]).map(|(x, y)| (x - y).max(0.0)).sum::<f32>() / BANDS as f32;
        }
        prev[0] = prev[1];
        prev[1] = cur;
    }
    out
}

/// RMS around each analysis frame (same window length YIN's level uses).
fn frame_levels(mono: &[f32], sr: f32, frames: usize) -> Vec<f32> {
    let step = (sr / ANALYSIS_RATE) as usize;
    let half = (sr * 0.02) as usize;
    (0..frames)
        .map(|f| {
            let c = f * step;
            let (a, b) = (c.saturating_sub(half), (c + half).min(mono.len()));
            if b <= a {
                return 0.0;
            }
            (mono[a..b].iter().map(|x| x * x).sum::<f32>() / (b - a) as f32).sqrt()
        })
        .collect()
}

/// Analyses a mono signal: pitch curve every 5 ms and note segmentation.
pub fn analyze(mono: &[f32], sr: f32) -> PitchAnalysis {
    let mut det = Detector::new(sr);
    let lat = det.latency();
    let step = (sr / ANALYSIS_RATE) as usize;
    let frames = mono.len() / step + 1;
    let mut curve = vec![f32::NAN; frames];
    let mut levels = vec![0f32; frames];
    let mut confidence = vec![0f32; frames];
    let mut cur_hz = 0f32;
    let mut cur_conf = 0f32;
    let mut cur_rms = 0f32;
    let total = mono.len() + lat;
    for i in 0..total {
        let x = if i < mono.len() { mono[i] } else { 0.0 };
        if det.push(x) {
            cur_hz = det.hz;
            det.hint = if cur_hz > 0.0 { cur_hz } else { 0.0 };
            cur_conf = det.confidence;
            cur_rms = det.rms;
        }
        if i >= lat && (i - lat).is_multiple_of(step) {
            let f = (i - lat) / step;
            if f < frames {
                levels[f] = cur_rms;
                confidence[f] = if cur_hz > 0.0 { cur_conf } else { 0.0 };
                if cur_hz > 0.0 && cur_conf > 0.6 {
                    curve[f] = hz_to_midi(cur_hz);
                }
            }
        }
    }
    let onsets = onset_strength(mono, sr, frames);
    finish(curve, levels, confidence, onsets, "yin")
}

fn finish(mut curve: Vec<f32>, levels: Vec<f32>, confidence: Vec<f32>, onsets: Vec<f32>, backend: &str) -> PitchAnalysis {
    let frames = curve.len();
    // remove octave jumps lasting a few frames and single voiced frames
    for f in 1..frames.saturating_sub(1) {
        let (a, b, c) = (curve[f - 1], curve[f], curve[f + 1]);
        if !b.is_nan() && a.is_nan() && c.is_nan() {
            curve[f] = f32::NAN;
        }
        if !a.is_nan() && !b.is_nan() && !c.is_nan() && (b - a).abs() > 9.0 && (b - c).abs() > 9.0 {
            curve[f] = (a + c) * 0.5;
        }
    }
    if backend == "yin" {
        fold_octave_errors(&mut curve);
    }
    let notes = crate::note_track::track(&curve, &levels, &onsets, ANALYSIS_RATE, &Default::default());
    PitchAnalysis {
        rate: ANALYSIS_RATE,
        curve,
        levels,
        confidence,
        notes,
        backend: backend.to_string(),
        note_backend: "tracker".into(),
        onsets,
    }
}

/// Detector slips onto a harmonic (or an octave below) show up as frames far from
/// the line being sung. Each voiced frame is compared with the running median of the
/// voiced pitch around it (±0.75 s); a frame more than 9 semitones away (harmonic
/// slips are 12, 19 or 24 — real leaps of a fifth or sixth stay) is moved by the
/// octave / octave+fifth that brings it back, or dropped if none does. A voice stays
/// within about an octave and a half of its own median, so frames beyond that go too.
fn fold_octave_errors(curve: &mut [f32]) {
    let voiced: Vec<f32> = curve.iter().copied().filter(|x| !x.is_nan()).collect();
    if voiced.len() < 20 {
        return;
    }
    let mut g = voiced.clone();
    g.sort_by(f32::total_cmp);
    let global = g[g.len() / 2];
    let half = (ANALYSIS_RATE * 0.75) as usize;
    let src = curve.to_vec();
    let mut win: Vec<f32> = Vec::with_capacity(2 * half + 1);
    for f in 0..curve.len() {
        let m = src[f];
        if m.is_nan() {
            continue;
        }
        win.clear();
        win.extend(src[f.saturating_sub(half)..(f + half + 1).min(src.len())].iter().copied().filter(|x| !x.is_nan()));
        let reference = if win.len() >= 20 {
            win.sort_by(f32::total_cmp);
            win[win.len() / 2]
        } else {
            global
        };
        let mut v = m;
        if (m - reference).abs() > 9.0 {
            let best = [-24.0f32, -19.02, -12.0, 12.0, 19.02, 24.0]
                .iter()
                .map(|k| m + k)
                .min_by(|a, b| (a - reference).abs().total_cmp(&(b - reference).abs()))
                .unwrap_or(m);
            v = if (best - reference).abs() < 3.0 { best } else { f32::NAN };
        }
        if (v - global).abs() > 18.0 {
            v = f32::NAN;
        }
        curve[f] = v;
    }
}

/// Splits voiced runs into notes where the pitch moves to a new semitone and stays (40 ms).
/// For stepwise curves (a reference melody); a sung take's notes come from
/// [`crate::note_track::track`], which keeps vibrato, drift and glides inside their notes.
pub fn segment(curve: &[f32], levels: &[f32]) -> Vec<NoteBlob> {
    let dt = 1.0 / ANALYSIS_RATE as f64;
    let mut notes = vec![];
    let mut f = 0;
    while f < curve.len() {
        if curve[f].is_nan() {
            f += 1;
            continue;
        }
        let mut g = f;
        while g < curve.len() && !curve[g].is_nan() {
            g += 1;
        }
        // voiced run f..g; split on sustained semitone changes (≥ 40 ms)
        let mut start = f;
        let mut anchor = curve[f];
        let mut k = f;
        while k < g {
            let hold = 8;
            if (curve[k] - anchor).abs() > 0.75
                && k + hold < g
                && (k..k + hold).all(|j| (curve[j] - anchor).abs() > 0.75 && (curve[j] - curve[k]).abs() < 0.6)
            {
                push_note(&mut notes, curve, levels, start, k, dt);
                start = k;
                anchor = curve[k];
            }
            // let the anchor follow slow drift
            anchor += (curve[k] - anchor) * 0.02;
            k += 1;
        }
        push_note(&mut notes, curve, levels, start, g, dt);
        f = g;
    }
    notes
}

fn push_note(notes: &mut Vec<NoteBlob>, curve: &[f32], levels: &[f32], a: usize, b: usize, dt: f64) {
    if b <= a + 3 {
        return; // shorter than 20 ms: a glitch, not a note
    }
    let mut v: Vec<f32> = curve[a..b].to_vec();
    v.sort_by(|x, y| x.total_cmp(y));
    let pitch = v[v.len() / 2];
    let level = levels[a..b].iter().fold(0f32, |m, x| m.max(*x));
    notes.push(NoteBlob { start: a as f64 * dt, end: b as f64 * dt, pitch, level });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, sr: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| (std::f32::consts::TAU * hz * i as f32 / sr).sin() * 0.5).collect()
    }

    /// A voice-like tone: harmonics with falling amplitude.
    fn voice(hz: f32, sr: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (1..8).map(|k| (std::f32::consts::TAU * hz * k as f32 * i as f32 / sr).sin() / k as f32).sum::<f32>() * 0.3)
            .collect()
    }

    #[test]
    fn yin_finds_the_pitch() {
        for hz in [82.0, 110.0, 220.0, 440.0, 880.0] {
            let x = voice(hz, 48000.0, 48000);
            let mut d = Detector::new(48000.0);
            for &s in &x {
                d.push(s);
            }
            let err = 1200.0 * (d.hz / hz).log2();
            assert!(err.abs() < 15.0, "{hz} Hz detected as {} ({err:.1} cents)", d.hz);
        }
        let mut d = Detector::new(48000.0);
        let mut seed = 1u32;
        for _ in 0..48000 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            d.push((seed as f32 / u32::MAX as f32 - 0.5) * 0.5);
        }
        assert!(d.hz == 0.0 || d.confidence < 0.6, "noise read as {} Hz", d.hz);
    }

    #[test]
    fn weak_fundamental_with_a_loud_harmonic_is_not_read_as_the_harmonic() {
        // 120 Hz with almost no 1st/2nd harmonic and a huge 3rd (or 2nd) — a phone-mic male voice
        for (amps, name) in [([0.05f32, 0.1, 1.0, 0.3, 0.25, 0.1], "loud 3rd"), ([0.05, 1.0, 0.2, 0.3, 0.1, 0.1], "loud 2nd")] {
            let sr = 48000.0;
            let x: Vec<f32> = (0..24000)
                .map(|i| {
                    amps.iter()
                        .enumerate()
                        .map(|(k, a)| a * (std::f32::consts::TAU * 120.0 * (k + 1) as f32 * i as f32 / sr).sin())
                        .sum::<f32>()
                        * 0.2
                })
                .collect();
            let mut d = Detector::new(sr);
            let mut wrong = 0;
            for (i, &s) in x.iter().enumerate() {
                if d.push(s) && i > 4800 && (d.hz - 120.0).abs() > 6.0 {
                    wrong += 1;
                }
            }
            assert_eq!(wrong, 0, "{name}: read as {} Hz", d.hz);
        }
    }

    #[test]
    fn psola_shifts_by_the_ratio_and_is_transparent_at_one() {
        let sr = 48000.0;
        for (hz, ratio) in [(220.0f32, 1.0f32), (220.0, 1.12246), (200.0, 0.8909)] {
            let x = voice(hz, sr, 48000);
            let mut p = Psola::new(sr);
            let y: Vec<f32> = x.iter().map(|&s| p.process(s, sr / hz, ratio, 1.0)).collect();
            let mut d = Detector::new(sr);
            for &s in &y[10000..] {
                d.push(s);
            }
            let want = hz * ratio;
            let err = 1200.0 * (d.hz / want).log2();
            assert!(err.abs() < 20.0, "{hz}×{ratio}: got {} Hz, want {want} ({err:.1} cents)", d.hz);
            let rms_in = (x[10000..].iter().map(|v| v * v).sum::<f32>() / 38000.0).sqrt();
            let rms_out = (y[10000..].iter().map(|v| v * v).sum::<f32>() / 38000.0).sqrt();
            assert!((rms_out / rms_in - 1.0).abs() < 0.25, "level changed {rms_in} → {rms_out}");
        }
        let _ = sine;
    }

    #[test]
    fn analysis_segments_a_melody() {
        let sr = 48000.0;
        let mut x = vec![];
        for (hz, secs) in [(220.0, 0.4), (246.94, 0.4), (261.63, 0.4)] {
            x.extend(voice(hz, sr, (sr * secs) as usize));
            x.extend(vec![0.0; (sr * 0.1) as usize]);
        }
        let a = analyze(&x, sr);
        assert_eq!(a.notes.len(), 3, "{:?}", a.notes);
        for (n, want) in a.notes.iter().zip([57.0, 59.0, 60.0]) {
            assert!((n.pitch - want).abs() < 0.2, "{n:?} vs {want}");
        }
    }

    #[test]
    fn every_scale_has_its_notes() {
        let notes = |id: u32| (0..12).filter(|k| scale_mask(id) >> k & 1 == 1).collect::<Vec<_>>();
        assert_eq!(notes(1), [0, 2, 4, 5, 7, 9, 11]);
        assert_eq!(notes(2), [0, 2, 3, 5, 7, 8, 10]);
        assert_eq!(notes(5), [0, 2, 3, 5, 7, 8, 11], "harmonic minor");
        assert_eq!(notes(6), [0, 3, 5, 6, 7, 10], "blues");
        assert_eq!(notes(7), [0, 2, 3, 5, 7, 9, 10], "dorian");
        assert_eq!(notes(8), [0, 1, 3, 5, 7, 8, 10], "phrygian");
        assert_eq!(notes(9), [0, 1, 4, 5, 7, 8, 10], "phrygian dominant");
        assert_eq!(notes(10), [0, 2, 4, 6, 7, 9, 11], "lydian");
        assert_eq!(notes(11), [0, 2, 4, 5, 7, 9, 10], "mixolydian");
        assert_eq!(scale_mask(LAST_SCALE + 1), 0xfff, "unknown ids read as chromatic");
        // the modes are rotations of the major scale: D dorian has C major's notes
        let rot = |m: u16, k: u32| ((m >> k) | (m << (12 - k))) & 0xfff;
        assert_eq!(rot(scale_mask(1), 2), scale_mask(7));
        assert_eq!(rot(scale_mask(1), 4), scale_mask(8));
        assert_eq!(rot(scale_mask(1), 5), scale_mask(10));
        assert_eq!(rot(scale_mask(1), 7), scale_mask(11));
        // phrygian dominant is the fifth mode of harmonic minor
        assert_eq!(rot(scale_mask(5), 7), scale_mask(9));
    }

    #[test]
    fn snapping_follows_the_scale() {
        let maj = scale_mask(1);
        assert_eq!(snap(60.8, 0, maj), 60.0); // a flat C# → C in C major
        assert_eq!(snap(61.2, 0, maj), 62.0); // a sharp C# → D
        assert_eq!(snap(61.4, 0, scale_mask(0)), 61.0);
    }
}
