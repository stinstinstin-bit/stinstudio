//! Tune: live pitch correction, built on the engine corrector's algorithm (`vocal::Tune`: YIN on
//! a 4x decimated stream, note-centre tracking, note hysteresis, flex, humanize, glide and
//! periodicity easing, TD-PSOLA that keeps formants) with what Lyric adds:
//!
//! - **Song-aware**: Key and Scale can follow the song (rows `song_key`, `song_scale`); with
//!   Chord follow, notes outside the chord sounding now (`song_chord`) pull less hard (at 100 %
//!   a non-chord note gets 30 % of the pull), so passing notes stay human.
//! - **Scale strip**: notes removed from the scale are never targets; let-through notes are
//!   left as sung.
//! - **Reference pitch** (A = 415–466 Hz): targets sit on that tuning.
//! - **Classic** flavour: the older, digital sound: no glide protection and no easing on rough
//!   or breathy sound, so every note snaps.
//! - **Live** detector: heard at once, for monitoring. Pitch from the newest 21 ms, and a shifter
//!   without a fixed delay ([`LiveShift`]) instead of about 42 ms: consonants pass undelayed, notes
//!   come half a cycle late on average (110 Hz: 4.5 ms).
//! - **MIDI notes**: with Notes from MIDI, the target is the nearest held MIDI note
//!   ([`Corrector::note_on`] / [`Corrector::note_off`]).
//! - **Transpose, Keep in key**: transposing with Keep in key lands on scale notes.
//! - **Vibrato −100..+100 %**: −100 corrects every wobble (flat), 0 keeps the singer's vibrato,
//!   +100 doubles it.
//! - **Make vibrato**: an LFO on the target with depth, rate, shape, a delay after the note
//!   starts and an onset ramp.
//! - **Formant** (throat length): moves the formants on the PSOLA grains; Formant hold off lets
//!   the formants follow the correction (the varispeed sound).

use crate::live_shift::LiveShift;
use crate::pitch::{hz_to_midi, midi_to_hz, scale_mask, snap, Detector, Psola, MAX_HZ, MIN_HZ};

/// Pitch estimates (one per ~4 ms) in the note-centre average: one vibrato cycle (as the engine).
const CENTER_WIN: usize = 43;
const NOTE_HYST: f32 = 0.3;
/// Readings (4 ms each) after which a note is held against the next one.
const SETTLED: usize = 10;
/// A retune time below this (ms) is the hard-tune effect (as the engine).
pub const HARD_MS: f32 = 5.0;
/// How much of the pull a non-chord note keeps at Chord follow 100 %.
pub const CHORD_KEEP: f32 = 0.3;

/// Everything Tune reads, resolved from the rows once per block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TuneSet {
    pub key: u32,
    /// allowed pitch classes relative to `key` (scale minus removed notes)
    pub mask: u16,
    /// absolute pitch classes left as sung
    pub through: u16,
    /// absolute pitch classes of the chord sounding now (0 = none)
    pub chord: u16,
    pub chord_amt: f32,
    pub retune_ms: f32,
    /// Fraction of pitch correction; independent of how quickly it is applied.
    pub amount: f32,
    pub humanize: f32,
    pub flex: f32,
    /// −1..1
    pub vibrato: f32,
    pub formant: f32,
    pub fhold: bool,
    pub transpose: f32,
    pub keep: bool,
    pub classic: bool,
    pub live: bool,
    pub midi: bool,
    pub ref_hz: f32,
    pub range: (f32, f32),
    pub mv_depth: f32,
    pub mv_rate: f32,
    pub mv_delay: f32,
    pub mv_onset: f32,
    pub mv_shape: usize,
}

impl Default for TuneSet {
    fn default() -> Self {
        TuneSet {
            key: 0,
            mask: 0xfff,
            through: 0,
            chord: 0,
            chord_amt: 0.0,
            retune_ms: 20.0,
            amount: 1.0,
            humanize: 0.0,
            flex: 0.0,
            vibrato: 0.0,
            formant: 0.0,
            fhold: true,
            transpose: 0.0,
            keep: true,
            classic: false,
            live: false,
            midi: false,
            ref_hz: 440.0,
            range: (MIN_HZ, MAX_HZ),
            mv_depth: 0.0,
            mv_rate: 5.5,
            mv_delay: 0.25,
            mv_onset: 0.3,
            mv_shape: 0,
        }
    }
}

/// The Input menu's pitch search range (Hz).
pub fn input_range(i: usize) -> (f32, f32) {
    match i {
        1 => (50.0, 260.0),
        2 => (70.0, 400.0),
        3 => (130.0, 800.0),
        4 => (180.0, 1100.0),
        6 => (MIN_HZ, 400.0),
        _ => (MIN_HZ, MAX_HZ),
    }
}

/// Samples of delay the Studio corrector adds (the engine corrector's).
pub fn studio_latency(sr: f32) -> usize {
    crate::vocal::tune_latency(sr)
}

/// Samples of delay the Live corrector adds.
pub fn live_latency(_sr: f32) -> usize {
    0
}

fn align_delay(sr: f32) -> usize {
    Detector::new(sr).latency().saturating_sub(Psola::new(sr).half_grain())
}

/// One LFO cycle shape at phase `p` (0..1), −1..1.
#[inline]
pub fn lfo(shape: usize, p: f32) -> f32 {
    match shape {
        1 => 1.0 - 4.0 * (p - 0.5).abs(),
        2 => {
            if p < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        _ => (std::f32::consts::TAU * p).sin(),
    }
}

/// What a corrector measured this block, for meters and the plain-words line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TuneMeters {
    pub in_hz: f32,
    pub target_hz: f32,
    pub out_hz: f32,
    pub confidence: f32,
    pub cents_off: f32,
    pub corr_cents: f32,
    /// notes pulled to a target since reset, and notes left alone (flex, let-through)
    pub pulled: u32,
    pub left: u32,
}

pub struct Corrector {
    sr: f32,
    det: Option<Detector>,
    live_det: Option<Detector>,
    psola: Option<Psola>,
    live_shift: Option<LiveShift>,
    align: Vec<f32>,
    align_w: usize,
    set: TuneSet,
    period: f32,
    corr: f32,
    center: f32,
    held: f32,
    last_note: f32,
    engaged: bool,
    counted: bool,
    last_m: f32,
    jump_t: f32,
    /// how long the voice has been singing without a break (s)
    sung: f32,
    smooth_m: f32,
    speed: f32,
    cbuf: [f32; CENTER_WIN],
    cn: usize,
    cw: usize,
    csum: f32,
    periodic: f32,
    mv_phase: f32,
    /// held MIDI notes (bit k = MIDI note k), and the latched set
    held_notes: u128,
    pub m: TuneMeters,
    was_live: bool,
    /// transpose applied on top of the correction (when it does not land on targets)
    tr_out: f32,
    /// the vibrato knob's share of the correction (semitones)
    wob_corr: f32,
}

impl Default for Corrector {
    fn default() -> Self {
        Corrector {
            sr: 48_000.0,
            det: None,
            live_det: None,
            psola: None,
            live_shift: None,
            align: Vec::new(),
            align_w: 0,
            set: TuneSet::default(),
            period: 0.0,
            corr: 0.0,
            center: 0.0,
            held: 0.0,
            last_note: 0.0,
            engaged: false,
            counted: false,
            last_m: 0.0,
            jump_t: 0.0,
            sung: 0.0,
            smooth_m: 0.0,
            speed: 0.0,
            cbuf: [0.0; CENTER_WIN],
            cn: 0,
            cw: 0,
            csum: 0.0,
            periodic: 0.0,
            mv_phase: 0.0,
            held_notes: 0,
            m: TuneMeters::default(),
            was_live: false,
            tr_out: 0.0,
            wob_corr: 0.0,
        }
    }
}

impl Corrector {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.det = Some(Detector::new(sr));
        self.live_det = Some(Detector::live(sr));
        self.psola = Some(Psola::new(sr));
        self.live_shift = Some(LiveShift::new(sr));
        self.align = vec![0.0; align_delay(sr)];
        self.apply_range();
        self.reset();
    }

    pub fn set(&mut self, s: &TuneSet) {
        let range_changed = s.range != self.set.range;
        self.set = *s;
        if range_changed {
            self.apply_range();
        }
    }

    fn apply_range(&mut self) {
        let (lo, hi) = self.set.range;
        for d in [self.det.as_mut(), self.live_det.as_mut()].into_iter().flatten() {
            d.set_range(lo, hi.max(lo + 50.0));
        }
    }

    pub fn note_on(&mut self, key: u8) {
        if self.set.midi && self.held_notes == 0 {
            // a fresh MIDI phrase: let the target move at once
            self.last_note = 0.0;
        }
        self.held_notes |= 1u128 << (key & 127);
    }

    pub fn note_off(&mut self, key: u8) {
        self.held_notes &= !(1u128 << (key & 127));
    }

    pub fn held_notes(&self) -> u128 {
        self.held_notes
    }

    pub fn reset(&mut self) {
        for d in [self.det.as_mut(), self.live_det.as_mut()].into_iter().flatten() {
            d.clear();
        }
        if let Some(p) = self.psola.as_mut() {
            p.clear();
        }
        if let Some(p) = self.live_shift.as_mut() {
            p.clear();
        }
        self.align.fill(0.0);
        self.align_w = 0;
        self.period = 0.0;
        self.corr = 0.0;
        self.center = 0.0;
        self.held = 0.0;
        self.last_note = 0.0;
        self.engaged = false;
        self.counted = false;
        self.last_m = 0.0;
        self.jump_t = 0.0;
        self.sung = 0.0;
        self.smooth_m = 0.0;
        self.speed = 0.0;
        self.cn = 0;
        self.cw = 0;
        self.csum = 0.0;
        self.periodic = 0.0;
        self.mv_phase = 0.0;
        self.wob_corr = 0.0;
        self.m = TuneMeters::default();
        self.was_live = self.set.live;
    }

    /// Whether MIDI notes pick the target now.
    #[inline]
    fn midi_on(&self) -> bool {
        self.set.midi && self.held_notes != 0
    }

    /// The target note (MIDI, on the reference tuning) for `aim` (the sung pitch, transposed
    /// when the transpose lands on targets).
    fn target(&self, aim: f32) -> f32 {
        let s = &self.set;
        if self.midi_on() {
            let mut best = (f32::MAX, aim);
            let mut bits = self.held_notes;
            while bits != 0 {
                let k = bits.trailing_zeros();
                bits &= bits - 1;
                let d = (k as f32 - aim).abs();
                if d < best.0 {
                    best = (d, k as f32);
                }
            }
            return best.1;
        }
        snap(aim, s.key, if s.mask == 0 { 0xfff } else { s.mask })
    }

    #[inline]
    fn pc(note: f32) -> u32 {
        (note.round() as i32).rem_euclid(12) as u32
    }

    /// Corrects the mono sum of `l`/`r`; writes the result to both.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.set.live != self.was_live {
            // the other shifter takes over from a clean state (the host crossfades the switch)
            self.reset();
        }
        let sr = self.sr;
        let live = self.set.live;
        let s = self.set;
        // MIDI pitch of the reference tuning: a voice in tune with A = ref sits on whole numbers
        let ref_off = 12.0 * (s.ref_hz.clamp(400.0, 480.0) / 440.0).log2();
        let hop_s = 0.004f32;
        let Some(mut det) = (if live { self.live_det.take() } else { self.det.take() }) else { return };
        for i in 0..l.len() {
            let x = (l[i] + r[i]) * 0.5;
            let x = if x.is_finite() { x } else { 0.0 };
            if det.push(x) {
                let mut glitch = false;
                if det.hz > 0.0 && det.confidence > 0.55 && self.last_m > 0.0 && (hz_to_midi(det.hz) - ref_off - self.last_m).abs() > 5.0 {
                    self.jump_t += hop_s;
                    // (a note just begun may have been read wrong at first: two readings settle it)
                    glitch = self.jump_t < if live && self.sung < 0.06 { 0.006 } else { 0.04 };
                } else {
                    self.jump_t = 0.0;
                }
                if glitch {
                } else if det.hz > 0.0 && det.confidence > 0.55 {
                    let m = hz_to_midi(det.hz) - ref_off;
                    self.sung += hop_s;
                    self.last_m = m;
                    det.hint = det.hz;
                    self.period = sr / det.hz;
                    let prev = self.smooth_m;
                    self.smooth_m = if prev == 0.0 { m } else { prev + (m - prev) * (1.0 - (-hop_s / 0.05f32).exp()) };
                    let v = if prev == 0.0 { 0.0 } else { (self.smooth_m - prev).abs() / hop_s };
                    self.speed += (v - self.speed) * 0.3;
                    if self.center == 0.0 || self.speed > 20.0 || (m - self.center).abs() > 1.0 {
                        self.cn = 0;
                        self.cw = 0;
                        self.csum = 0.0;
                    }
                    if self.cn == CENTER_WIN {
                        self.csum -= self.cbuf[self.cw];
                    } else {
                        self.cn += 1;
                    }
                    self.cbuf[self.cw] = m;
                    self.cw = (self.cw + 1) % CENTER_WIN;
                    if self.cw == 0 && self.cn == CENTER_WIN {
                        self.csum = self.cbuf.iter().sum();
                    } else {
                        self.csum += m;
                    }
                    self.center = self.csum / self.cn as f32;
                    // −1: follow every wobble (flatten), 0: follow the centre (keep vibrato),
                    // +1: the wobble twice (correction adds it once more)
                    // the note is judged on its centre; the wobble around it (vibrato) is
                    // scaled on its own, at once: −1 removes it, 0 keeps it, +1 doubles it
                    let wob = m - self.center;
                    let follow = self.center;
                    // the transpose lands on targets with Keep in key or MIDI notes
                    let tr_in = if s.keep || self.midi_on() { s.transpose } else { 0.0 };
                    let aim = follow + tr_in;
                    let mut note = self.target(aim);
                    let last_held = !self.midi_on() || (self.held_notes >> (self.last_note.round().clamp(0.0, 127.0) as u32)) & 1 == 1;
                    // (not on a note's first readings: one a little off would hold the whole note
                    // a semitone out)
                    if self.last_note != 0.0
                        && self.cn > SETTLED
                        && last_held
                        && note != self.last_note
                        && (aim - self.last_note).abs() - (aim - note).abs() < NOTE_HYST
                    {
                        note = self.last_note;
                    }
                    if note != self.last_note {
                        self.last_note = note;
                        self.held = 0.0;
                        self.engaged = false;
                        self.counted = false;
                        self.mv_phase = 0.0;
                    } else {
                        self.held += hop_s;
                    }
                    let base_err = note - aim;
                    let half = 0.5 - 0.35 * s.flex;
                    if s.flex <= 0.0 || base_err.abs() <= half {
                        self.engaged = true;
                    }
                    let through = s.through & (1u16 << Self::pc(note)) != 0;
                    if !self.counted && self.held >= 0.06 {
                        self.counted = true;
                        if self.engaged && !through {
                            self.m.pulled = self.m.pulled.saturating_add(1);
                        } else {
                            self.m.left = self.m.left.saturating_add(1);
                        }
                    }
                    let hard = s.retune_ms < HARD_MS || s.classic;
                    let glide = if hard { 1.0 } else { (1.0 - (self.speed - 10.0) / 15.0).clamp(0.0, 1.0) };
                    let periodic = if hard { 1.0 } else { ((det.confidence - 0.6) / 0.2).clamp(0.0, 1.0) };
                    self.periodic = if hard { 1.0 } else { self.periodic + (periodic - self.periodic) * (1.0 - (-hop_s / 0.025f32).exp()) };
                    let mut pull = glide * self.periodic;
                    if s.chord != 0 && s.chord & (1u16 << Self::pc(note)) == 0 {
                        pull *= 1.0 - (1.0 - CHORD_KEEP) * s.chord_amt.clamp(0.0, 1.0);
                    }
                    // made vibrato rides on the target once the note has been held for Delay
                    let mut made = 0.0;
                    if s.mv_depth > 0.0 && self.held > s.mv_delay {
                        let ramp = if s.mv_onset > 0.0 { ((self.held - s.mv_delay) / s.mv_onset).min(1.0) } else { 1.0 };
                        self.mv_phase = (self.mv_phase + s.mv_rate * hop_s).fract();
                        made = s.mv_depth / 100.0 * ramp * lfo(s.mv_shape, self.mv_phase);
                    }
                    // Strength scales the correction cents, not a parallel wet/dry mix.
                    // Explicit transpose and made vibrato remain independent creative controls.
                    let want = if self.engaged && !through { tr_in + base_err * pull * s.amount.clamp(0.0, 1.0) + made } else { tr_in };
                    self.tr_out = s.transpose - tr_in;
                    let mut tau = s.retune_ms / 1000.0;
                    if !s.classic && s.humanize > 0.0 && self.held > 0.25 {
                        tau += s.humanize * 0.4 * ((self.held - 0.25) / 0.5).min(1.0);
                    }
                    let k = if tau <= 0.0005 { 1.0 } else { 1.0 - (-hop_s / tau).exp() };
                    self.corr += (want - self.corr) * k;
                    let wob_want = if self.engaged && !through {
                        s.vibrato.clamp(-1.0, 1.0) * wob * self.periodic * s.amount.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    self.wob_corr += (wob_want - self.wob_corr) * (1.0 - (-hop_s / if hard { 0.002 } else { 0.006f32 }).exp());
                    let total = self.corr + self.wob_corr + self.tr_out;
                    self.m.in_hz = det.hz;
                    self.m.target_hz = midi_to_hz(note + ref_off + self.tr_out);
                    self.m.out_hz = midi_to_hz(m + ref_off + total);
                    self.m.confidence = det.confidence;
                    self.m.cents_off = (m - note) * 100.0;
                    self.m.corr_cents = self.corr * 100.0;
                } else {
                    self.period = 0.0;
                    self.sung = 0.0;
                    let tr_in = if s.keep || (s.midi && self.held_notes != 0) { s.transpose } else { 0.0 };
                    self.corr = tr_in + (self.corr - tr_in) * 0.9;
                    self.wob_corr *= 0.9;
                    self.tr_out = s.transpose - tr_in;
                    self.center = 0.0;
                    self.last_m = 0.0;
                    det.hint = 0.0;
                    self.smooth_m = 0.0;
                    self.speed = 0.0;
                    self.m.in_hz = 0.0;
                    self.m.target_hz = 0.0;
                    self.m.out_hz = 0.0;
                    self.m.confidence = det.confidence;
                }
            }
            let total = (self.corr + self.wob_corr + self.tr_out).clamp(-24.0, 24.0);
            let ratio = (total / 12.0).exp2();
            let fst = s.formant + if s.fhold { 0.0 } else { total };
            let formant = (fst.clamp(-12.0, 12.0) / 12.0).exp2();
            let y = if live {
                match self.live_shift.as_mut() {
                    Some(p) => p.process(x, self.period, ratio, formant),
                    None => x,
                }
            } else {
                let n = self.align.len();
                let xd = if n > 0 {
                    let d = self.align[self.align_w];
                    self.align[self.align_w] = x;
                    self.align_w = (self.align_w + 1) % n;
                    d
                } else {
                    x
                };
                match self.psola.as_mut() {
                    Some(p) => p.process(xd, self.period, ratio, formant),
                    None => xd,
                }
            };
            l[i] = y;
            r[i] = y;
        }
        *(if live { &mut self.live_det } else { &mut self.det }) = Some(det);
    }
}

/// Scale mask for Lyric's rows: scale id (`pitch::scale_mask` ids) minus removed absolute pitch
/// classes, expressed relative to `key`. Never empty (falls back to chromatic).
pub fn strip_mask(key: u32, scale: u32, removed_abs: u16) -> u16 {
    let rel = scale_mask(scale);
    // removed notes are absolute pitch classes; rotate them to the key
    let mut rem_rel = 0u16;
    for pc in 0..12u32 {
        if removed_abs & (1 << pc) != 0 {
            rem_rel |= 1 << ((pc + 12 - key % 12) % 12);
        }
    }
    let m = rel & !rem_rel & 0xfff;
    if m == 0 {
        0xfff
    } else {
        m
    }
}
