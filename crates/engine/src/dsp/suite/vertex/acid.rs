//! The Acid note module: a 303-style line sequencer (doc §4 "Acid line voice").
//!
//! A pattern is 1–64 steps; each step has a note (a scale degree of the song key, so a pattern
//! follows the key), an octave (±2), a kind (note, rest, tie), accent, slide, a gate length
//! and a chance. The active pattern lives in the parameter table (so presets and automation
//! carry it); a bank of 16 patterns ([`AcidBank`]) can be swapped in, played one at a time or
//! chained.
//!
//! The module speaks the same note language as the Piano Roll and Keystone: an accented step is
//! a note of velocity ≥ 0.85 ([`ACCENT_VEL`]), and a slid step's note overlaps the next note
//! (the next note starts before this one ends). The Acid voice reads exactly that, so a
//! pattern, a printed pattern ([`print`]) and a hand-written line all sound the same.
//!
//! The sequencer runs while a key is held, on its own sample clock started by the first key
//! (like the arp), so its steps fall on the same samples whatever the block size. The line is
//! written at its base note; the held key transposes it from C1 ([`HOLD_REF`]): holding C1 plays
//! it where it is written, so moving the base moves the line's register.

use super::arp::ArpOut;
use super::params::{self as pr, acid_step, q, ACIDSEQ, ACID_STEPS, ARP_BEATS, SCALE_STEPS};

/// The held key that plays a line where it is written (C1, the base note's default).
pub const HOLD_REF: i32 = 36;

/// Velocity of an accented step (Keystone's convention: accent = velocity ≥ 0.85).
pub const ACCENT_VEL: f32 = 1.0;
/// Velocity of a plain step.
pub const PLAIN_VEL: f32 = 0.6;

pub mod kind {
    pub const NOTE: u8 = 0;
    pub const REST: u8 = 1;
    pub const TIE: u8 = 2;
}

/// One step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// Scale degree (−7..14) and octave (−2..2).
    pub deg: i8,
    pub oct: i8,
    pub kind: u8,
    pub acc: bool,
    pub slide: bool,
    /// Gate in percent of the step (10..100).
    pub gate: u8,
    /// Chance in percent.
    pub chance: u8,
}

impl Default for Step {
    fn default() -> Self {
        Step { deg: 0, oct: 0, kind: kind::NOTE, acc: false, slide: false, gate: 50, chance: 100 }
    }
}

/// A pattern: up to 64 steps and its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub steps: [Step; ACID_STEPS],
    pub len: u8,
}

impl Default for Pattern {
    fn default() -> Self {
        Pattern { steps: [Step::default(); ACID_STEPS], len: 16 }
    }
}

/// A bank of 16 patterns (built off the audio thread, swapped in through `swap_data`).
#[derive(Clone, Debug, Default)]
pub struct AcidBank {
    pub patterns: [Pattern; 16],
}

/// The factory bank: sixteen 303 lines in the song key's scale (Acid pattern 1–16 plays one, Acid
/// chain runs on through the next ones). Each is 16 steps of roots, fifths and octave jumps with
/// accents, slides and rests, made from a fixed seed so a song always hears the same lines.
pub fn factory_bank() -> AcidBank {
    let mut patterns = [Pattern::default(); 16];
    for (i, p) in patterns.iter_mut().enumerate() {
        let mut r = 0x2545_F491u32.wrapping_mul(i as u32 + 1) | 1;
        let mut next = move || {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            (r >> 8) as f32 / (1u32 << 24) as f32
        };
        // the line's palette: mostly the root, then the 3rd, 5th and 7th degrees
        const DEGS: [i8; 8] = [0, 0, 0, 0, 2, 4, 6, 7];
        let len = [16u8, 16, 16, 8, 16, 16, 12, 16][i % 8];
        for (k, s) in p.steps.iter_mut().take(len as usize).enumerate() {
            let x = next();
            s.deg = DEGS[((next() * 8.0) as usize).min(7)];
            s.oct = if x < 0.12 {
                1
            } else if x > 0.94 {
                -1
            } else {
                0
            };
            s.kind = if k > 0 && next() < 0.14 {
                kind::REST
            } else if k > 0 && next() < 0.08 {
                kind::TIE
            } else {
                kind::NOTE
            };
            s.acc = k % 4 == 0 && next() < 0.6 || next() < 0.15;
            s.slide = next() < 0.2;
            s.gate = [50u8, 60, 75, 40][((next() * 4.0) as usize).min(3)];
            s.chance = 100;
        }
        p.len = len;
    }
    AcidBank { patterns }
}

/// Step `i` of the panel pattern, read from the parameter values.
pub fn panel_step(v: &[f32], i: usize) -> Step {
    let r = |k: usize| v[acid_step(i, k)];
    Step {
        deg: r(q::S_DEG).round().clamp(-7.0, 14.0) as i8,
        oct: r(q::S_OCT).round().clamp(-2.0, 2.0) as i8,
        kind: (r(q::S_KIND).round().clamp(0.0, 2.0)) as u8,
        acc: r(q::S_ACC) >= 0.5,
        slide: r(q::S_SLIDE) >= 0.5,
        gate: r(q::S_GATE).round().clamp(10.0, 100.0) as u8,
        chance: r(q::S_CHANCE).round().clamp(0.0, 100.0) as u8,
    }
}

/// The panel pattern (the one in the parameter table).
pub fn read_panel(v: &[f32]) -> Pattern {
    let mut p = Pattern { len: v[ACIDSEQ + q::LENGTH].round().clamp(1.0, ACID_STEPS as f32) as u8, ..Pattern::default() };
    for i in 0..ACID_STEPS {
        p.steps[i] = panel_step(v, i);
    }
    p
}

/// Writes `p` into the parameter values (off the audio thread: the UI, Roll, Mutate, reading
/// printed notes back).
pub fn write_panel(p: &Pattern, v: &mut [f32]) {
    v[ACIDSEQ + q::LENGTH] = p.len.clamp(1, ACID_STEPS as u8) as f32;
    for (i, s) in p.steps.iter().enumerate() {
        v[acid_step(i, q::S_DEG)] = s.deg as f32;
        v[acid_step(i, q::S_OCT)] = s.oct as f32;
        v[acid_step(i, q::S_KIND)] = s.kind as f32;
        v[acid_step(i, q::S_ACC)] = s.acc as u8 as f32;
        v[acid_step(i, q::S_SLIDE)] = s.slide as u8 as f32;
        v[acid_step(i, q::S_GATE)] = s.gate as f32;
        v[acid_step(i, q::S_CHANCE)] = s.chance as f32;
    }
}

/// Semitones of scale degree `deg` (any integer; degrees past the scale wrap into octaves).
pub fn degree_semis(deg: i32, scale: usize) -> i32 {
    let st = SCALE_STEPS[scale.min(SCALE_STEPS.len() - 1)];
    let n = st.len() as i32;
    let o = deg.div_euclid(n);
    12 * o + st[deg.rem_euclid(n) as usize]
}

/// The nearest scale degree to `semis` (semitones above the root), and whether it is exact.
pub fn semis_degree(semis: i32, scale: usize) -> (i32, bool) {
    let st = SCALE_STEPS[scale.min(SCALE_STEPS.len() - 1)];
    let n = st.len() as i32;
    let o = semis.div_euclid(12);
    let r = semis.rem_euclid(12);
    let mut best = (0i32, i32::MAX);
    for (k, s) in st.iter().enumerate() {
        let d = (r - s).abs();
        if d < best.1 {
            best = (k as i32, d);
        }
    }
    (o * n + best.0, best.1 == 0)
}

/// The key a step plays: `base` (the pattern's written C) + key root + the degree (shifted by
/// `transpose` degrees) in the scale + octaves + the held key's offset from `base`.
pub fn step_key(s: &Step, base: i32, root: i32, scale: usize, transpose: i32, held_offset: i32) -> u8 {
    (base + root + degree_semis(s.deg as i32 + transpose, scale) + 12 * s.oct as i32 + held_offset).clamp(0, 127) as u8
}

/// The spelling of `total` degrees as (degree, octave): the degree within the scale's first
/// octave, the rest in octaves (degrees past ±2 octaves reach into the degree range).
pub fn spell(total: i32, scale: usize) -> (i32, i32) {
    let n = SCALE_STEPS[scale.min(SCALE_STEPS.len() - 1)].len() as i32;
    let (mut deg, mut oct) = (total.rem_euclid(n), total.div_euclid(n));
    while oct > 2 && deg + n <= 14 {
        oct -= 1;
        deg += n;
    }
    while oct < -2 && deg - n >= -7 {
        oct += 1;
        deg -= n;
    }
    (deg, oct.clamp(-2, 2))
}

/// `p` with every note's degree spelled as [`spell`] does (the same sound).
pub fn spelled(p: &Pattern, scale: usize) -> Pattern {
    let n = SCALE_STEPS[scale.min(SCALE_STEPS.len() - 1)].len() as i32;
    let mut p = *p;
    for s in p.steps.iter_mut().filter(|s| s.kind == kind::NOTE) {
        let (d, o) = spell(s.deg as i32 + n * s.oct as i32, scale);
        s.deg = d as i8;
        s.oct = o as i8;
    }
    p
}

/// A pattern in its canonical form: rests carry no accent or slide; a step followed by a tie
/// holds its full gate; a slide only counts into a note; ties after a rest are rests. Print
/// and read-back round-trip canonical patterns exactly.
pub fn canonical(p: &mut Pattern) {
    let n = p.len.clamp(1, ACID_STEPS as u8) as usize;
    p.len = n as u8;
    for i in 0..n {
        if p.steps[i].kind == kind::TIE && (i == 0 || p.steps[i - 1].kind == kind::REST) {
            p.steps[i].kind = kind::REST;
        }
    }
    for i in 0..n {
        let next = if i + 1 < n { Some(p.steps[i + 1].kind) } else { None };
        let s = &mut p.steps[i];
        if s.kind != kind::NOTE {
            s.acc = false;
            s.deg = 0;
            s.oct = 0;
        }
        if s.kind == kind::REST {
            s.slide = false;
            s.gate = 50;
        }
        s.chance = s.chance.min(100);
        s.gate = s.gate.clamp(10, 100);
        if next == Some(kind::TIE) {
            s.gate = 100;
            s.slide = false;
        }
        if s.slide && next != Some(kind::NOTE) {
            s.slide = false;
        }
        if s.slide {
            s.gate = 100;
        }
        if s.kind == kind::TIE {
            s.slide = false;
        }
    }
}

/// A tiny deterministic random source for Roll and Mutate (off the audio thread) and step
/// chance (on it).
#[derive(Clone, Copy, Debug)]
pub struct Rand(pub u32);

impl Rand {
    pub fn next(&mut self) -> u32 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// 0..1
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Roll: a new line in key. `density`: share of steps that play (0..1); `accent` and `slide`:
/// rates (0..1); `locks[i]`: keep step `i`. The caller keeps the old pattern for undo.
pub fn roll(p: &mut Pattern, seed: u32, density: f32, accent: f32, slide: f32, locks: &[bool]) {
    let mut r = Rand(seed ^ 0xA51D_0001);
    let n = p.len as usize;
    // a line leans on the root, its octave and the fifth, with passing degrees
    const DEGS: [i8; 12] = [0, 0, 0, 7, 7, 4, 2, 5, 3, 6, 1, 0];
    for i in 0..n {
        if locks.get(i).copied().unwrap_or(false) {
            continue;
        }
        let s = &mut p.steps[i];
        let on_beat = i % 4 == 0;
        let play = r.unit() < if on_beat { (density * 1.3).min(1.0) } else { density };
        if !play {
            s.kind = if i > 0 && r.unit() < 0.25 { kind::TIE } else { kind::REST };
            continue;
        }
        s.kind = kind::NOTE;
        s.deg = DEGS[(r.next() % DEGS.len() as u32) as usize];
        s.oct = match r.next() % 10 {
            0 => -1,
            1 | 2 => 1,
            _ => 0,
        };
        s.acc = r.unit() < accent;
        s.slide = r.unit() < slide;
        s.gate = [40u8, 50, 50, 60, 75][(r.next() % 5) as usize];
        s.chance = 100;
    }
    canonical(p);
}

/// Mutate: changes `count` unlocked steps (note, octave, accent, slide or kind).
pub fn mutate(p: &mut Pattern, seed: u32, count: usize, locks: &[bool]) {
    let mut r = Rand(seed ^ 0x3017_A7E5);
    let n = p.len as usize;
    let free: usize = (0..n).filter(|&i| !locks.get(i).copied().unwrap_or(false)).count();
    if free == 0 {
        return;
    }
    for _ in 0..count {
        let mut k = (r.next() as usize) % free;
        let mut i = 0;
        for j in 0..n {
            if !locks.get(j).copied().unwrap_or(false) {
                if k == 0 {
                    i = j;
                    break;
                }
                k -= 1;
            }
        }
        let s = &mut p.steps[i];
        match r.next() % 5 {
            0 => s.deg = (s.deg as i32 + [-2, -1, 1, 2, 7][(r.next() % 5) as usize]).clamp(-7, 14) as i8,
            1 => s.oct = (s.oct as i32 + if r.unit() < 0.5 { -1 } else { 1 }).clamp(-2, 2) as i8,
            2 => s.acc = !s.acc,
            3 => s.slide = !s.slide,
            _ => s.kind = if s.kind == kind::NOTE { kind::REST } else { kind::NOTE },
        }
    }
    canonical(p);
}

/// A printed note (positions and lengths in steps).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Printed {
    pub start: f64,
    pub len: f64,
    pub key: u8,
    pub vel: f32,
}

/// How far a slid note reaches into the next one, in steps (the overlap that marks a slide).
pub const PRINT_OVERLAP: f64 = 0.125;

/// **Print**: the pattern (canonical, chance ignored) as notes, with the shared convention:
/// accent = velocity [`ACCENT_VEL`], slide = overlap into the next note.
pub fn print(p: &Pattern, base: i32, root: i32, scale: usize) -> Vec<Printed> {
    let mut p = *p;
    canonical(&mut p);
    let n = p.len as usize;
    let mut out = vec![];
    let mut i = 0;
    while i < n {
        let s = p.steps[i];
        if s.kind != kind::NOTE {
            i += 1;
            continue;
        }
        // the note holds through the ties that follow
        let mut j = i + 1;
        while j < n && p.steps[j].kind == kind::TIE {
            j += 1;
        }
        let last = p.steps[j - 1];
        let mut len = (j - 1 - i) as f64 + last.gate as f64 / 100.0;
        if s.slide && j == i + 1 && j < n && p.steps[j].kind == kind::NOTE {
            len = 1.0 + PRINT_OVERLAP;
        }
        let vel = if s.acc { ACCENT_VEL } else { PLAIN_VEL };
        out.push(Printed { start: i as f64, len, key: step_key(&s, base, root, scale, 0, 0), vel });
        i = j;
    }
    out
}

/// Reads notes back into a pattern of `len` steps (the inverse of [`print`] for canonical
/// patterns in key): starts round to steps, velocity ≥ 0.85 is an accent, a note reaching past
/// the next note's start slides into it, a note longer than a step becomes ties.
pub fn read_notes(notes: &[Printed], len: usize, base: i32, root: i32, scale: usize) -> Pattern {
    let mut p = Pattern { len: len.clamp(1, ACID_STEPS) as u8, ..Pattern::default() };
    let n = p.len as usize;
    for s in p.steps[..n].iter_mut() {
        *s = Step { kind: kind::REST, ..Step::default() };
    }
    let mut sorted: Vec<Printed> = notes.to_vec();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start));
    for (k, nt) in sorted.iter().enumerate() {
        let i = nt.start.round() as i64;
        if i < 0 || i as usize >= p.len as usize {
            continue;
        }
        let i = i as usize;
        let semis = nt.key as i32 - base - root;
        let (d, _) = semis_degree(semis, scale);
        let (deg, oct) = spell(d, scale);
        let next_start = sorted.get(k + 1).map(|x| x.start);
        let slide = next_start.is_some_and(|ns| nt.start + nt.len > ns + 1e-6);
        let s = &mut p.steps[i];
        s.kind = kind::NOTE;
        s.deg = deg as i8;
        s.oct = oct.clamp(-2, 2) as i8;
        s.acc = nt.vel >= 0.85;
        s.slide = slide;
        if slide {
            s.gate = 100;
        } else {
            let whole = (nt.len - 1e-6).floor().max(0.0) as usize;
            let frac = nt.len - whole as f64;
            if whole == 0 {
                s.gate = (frac * 100.0).round().clamp(10.0, 100.0) as u8;
            } else {
                s.gate = 100;
                for t in 1..=whole {
                    if i + t < p.len as usize {
                        let ts = &mut p.steps[i + t];
                        ts.kind = kind::TIE;
                        ts.gate = if t == whole { (frac * 100.0).round().clamp(10.0, 100.0) as u8 } else { 100 };
                    }
                }
            }
        }
    }
    canonical(&mut p);
    p
}

/// The module's settings for one stretch of time.
#[derive(Clone, Copy, Debug)]
pub struct AcidSet {
    pub step_samples: f64,
    pub swing: f32,
    pub len: usize,
    pub base: i32,
    pub root: i32,
    pub scale: usize,
    pub transpose: i32,
    /// 0 = the panel pattern, 1..16 = a bank pattern.
    pub pattern: usize,
    pub chain: usize,
}

impl AcidSet {
    pub fn from_values(v: &[f32], bpm: f64, sr: f32) -> Self {
        let rate = (v[ACIDSEQ + q::RATE].round() as usize).min(ARP_BEATS.len() - 1);
        AcidSet {
            step_samples: (ARP_BEATS[rate] * 60.0 / bpm.clamp(20.0, 999.0) * sr as f64).max(16.0),
            swing: (v[ACIDSEQ + q::SWING] * 0.01).clamp(0.0, 0.75),
            len: v[ACIDSEQ + q::LENGTH].round().clamp(1.0, ACID_STEPS as f32) as usize,
            base: v[ACIDSEQ + q::BASE].round() as i32,
            root: v[pr::VOICE2 + pr::v2::KEY_ROOT].round() as i32,
            scale: v[pr::VOICE2 + pr::v2::KEY_SCALE].round().max(0.0) as usize,
            transpose: v[ACIDSEQ + q::TRANSPOSE].round() as i32,
            pattern: v[ACIDSEQ + q::PATTERN].round().clamp(0.0, 16.0) as usize,
            chain: v[ACIDSEQ + q::CHAIN].round().clamp(1.0, 16.0) as usize,
        }
    }
}

const MAX_HELD: usize = 16;

/// The running sequencer.
#[derive(Clone, Debug)]
pub struct AcidSeq {
    held: [u8; MAX_HELD],
    nheld: usize,
    t: f64,
    next_step: f64,
    off_at: Option<f64>,
    step: u64,
    playing: Option<(u8, i32)>,
    /// An off waiting behind the next note's on (a slide, or a tie into a note).
    late_off: Option<(u8, i32)>,
    rng: Rand,
    id: i32,
    pub running: bool,
}

impl Default for AcidSeq {
    fn default() -> Self {
        AcidSeq {
            held: [0; MAX_HELD],
            nheld: 0,
            t: 0.0,
            next_step: 0.0,
            off_at: None,
            step: 0,
            playing: None,
            late_off: None,
            rng: Rand(0xAC1D_5EED),
            id: -1_000_000,
            running: false,
        }
    }
}

impl AcidSeq {
    pub fn key_down(&mut self, key: u8) {
        self.key_up(key);
        if self.nheld == MAX_HELD {
            self.held.copy_within(1.., 0);
            self.nheld -= 1;
        }
        self.held[self.nheld] = key;
        self.nheld += 1;
        if !self.running {
            self.running = true;
            self.t = 0.0;
            self.next_step = 0.0;
            self.step = 0;
            self.rng = Rand(0xAC1D_5EED);
        }
    }

    pub fn key_up(&mut self, key: u8) {
        if let Some(i) = self.held[..self.nheld].iter().position(|&h| h == key) {
            self.held.copy_within(i + 1..self.nheld, i);
            self.nheld -= 1;
        }
    }

    pub fn clear(&mut self) {
        self.nheld = 0;
    }

    /// Samples until the next action (at least 1), or None.
    pub fn until_next(&self) -> Option<u32> {
        if !self.running {
            return None;
        }
        let mut t = self.next_step;
        if let Some(o) = self.off_at {
            t = t.min(o);
        }
        if self.late_off.is_some() {
            t = t.min(self.t);
        }
        Some(((t - self.t).ceil().max(1.0)).min(u32::MAX as f64) as u32)
    }

    pub fn advance(&mut self, n: u32) {
        if self.running {
            self.t += n as f64;
        }
    }

    /// The step `k` of the playing pattern (panel or bank, through the chain).
    fn step_at(set: &AcidSet, v: &[f32], bank: Option<&AcidBank>, k: u64) -> (Step, usize) {
        match (set.pattern, bank) {
            (p, Some(b)) if p > 0 => {
                let chain_pos = (k / b.patterns[(p - 1) % 16].len.max(1) as u64) as usize % set.chain;
                let pat = &b.patterns[(p - 1 + chain_pos) % 16];
                let n = pat.len.clamp(1, ACID_STEPS as u8) as usize;
                (pat.steps[(k as usize) % n], n)
            }
            _ => (panel_step(v, (k as usize) % set.len), set.len),
        }
    }

    /// The next due action, if one is due.
    pub fn poll(&mut self, set: &AcidSet, v: &[f32], bank: Option<&AcidBank>) -> Option<ArpOut> {
        if !self.running {
            return None;
        }
        if let Some((key, id)) = self.late_off {
            if self.playing.is_some_and(|(_, pid)| pid != id) || self.playing.is_none() {
                self.late_off = None;
                return Some(ArpOut::Off { key, id });
            }
        }
        if let Some(o) = self.off_at {
            if self.t >= o {
                self.off_at = None;
                if let Some((key, id)) = self.playing.take() {
                    return Some(ArpOut::Off { key, id });
                }
            }
        }
        if self.t < self.next_step {
            return None;
        }
        if self.nheld == 0 {
            // the phrase ended: stop once the last note is off
            if let Some((key, id)) = self.playing.take() {
                self.off_at = None;
                return Some(ArpOut::Off { key, id });
            }
            self.running = false;
            return None;
        }
        let k = self.step;
        let (s, n) = Self::step_at(set, v, bank, k);
        let (next, _) = Self::step_at(set, v, bank, k + 1);
        let l = set.step_samples;
        // swing delays every second step
        let pair = (k / 2) as f64 * 2.0 * l;
        let step_end = pair + if (k + 1) % 2 == 1 { l * (1.0 + set.swing as f64 * 0.5) } else { 2.0 * l };
        let this_len = step_end - self.t;
        self.step = k + 1;
        self.next_step = step_end;
        let _ = n;
        let plays = s.kind == kind::NOTE && (s.chance >= 100 || self.rng.unit() * 100.0 < s.chance as f32);
        let holds_on = |s: &Step| next.kind == kind::TIE || (s.slide && next.kind == kind::NOTE);
        if plays {
            let held = self.held[self.nheld - 1] as i32;
            let key = step_key(&s, set.base, set.root, set.scale, set.transpose, held - HOLD_REF);
            self.id = self.id.wrapping_sub(1).min(-1_000_000);
            let id = self.id;
            // a note still sounding (slid or tied into this one) ends just after this one starts
            if let Some(prev) = self.playing.take() {
                self.late_off = Some(prev);
            }
            self.playing = Some((key, id));
            self.off_at = if holds_on(&s) { None } else { Some(self.t + (this_len * s.gate as f64 / 100.0).max(8.0)) };
            let vel = if s.acc { ACCENT_VEL } else { PLAIN_VEL };
            return Some(ArpOut::On { key, vel, tuning: 0.0, id });
        }
        if s.kind == kind::TIE && self.playing.is_some() {
            self.off_at = if next.kind == kind::TIE { None } else { Some(self.t + (this_len * s.gate as f64 / 100.0).max(8.0)) };
            return None;
        }
        // a rest (or a note that lost its chance): anything held over ends now
        self.off_at = None;
        if let Some((key, id)) = self.playing.take() {
            return Some(ArpOut::Off { key, id });
        }
        None
    }

    /// Ends the phrase now.
    pub fn stop(&mut self) -> Option<ArpOut> {
        self.nheld = 0;
        self.running = false;
        self.off_at = None;
        if let Some((key, id)) = self.late_off.take() {
            // the late off first; the playing note's off follows on the next call
            return Some(ArpOut::Off { key, id });
        }
        self.playing.take().map(|(key, id)| ArpOut::Off { key, id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pat(steps: &[(i8, u8, bool, bool, u8)]) -> Pattern {
        let mut p = Pattern { len: steps.len() as u8, ..Pattern::default() };
        for (i, &(deg, k, acc, slide, gate)) in steps.iter().enumerate() {
            p.steps[i] = Step { deg, oct: 0, kind: k, acc, slide, gate, chance: 100 };
        }
        canonical(&mut p);
        p
    }

    #[test]
    fn degrees_follow_the_scale() {
        // C minor: 0 2 3 5 7 8 10
        assert_eq!(degree_semis(0, 2), 0);
        assert_eq!(degree_semis(2, 2), 3);
        assert_eq!(degree_semis(7, 2), 12);
        assert_eq!(degree_semis(-1, 2), -2);
        assert_eq!(semis_degree(3, 2), (2, true));
        assert_eq!(semis_degree(-2, 2), (-1, true));
    }

    #[test]
    fn print_then_read_reproduces_the_pattern_exactly() {
        let n = kind::NOTE;
        let r = kind::REST;
        let t = kind::TIE;
        let a = pat(&[
            (0, n, true, false, 50),
            (0, n, false, true, 60),
            (7, n, false, false, 40),
            (0, r, false, false, 50),
            (3, n, true, false, 100),
            (0, t, false, false, 50),
            (5, n, false, true, 50),
            (6, n, true, false, 75),
            (-2, n, false, false, 30),
            (0, t, false, false, 100),
            (0, t, false, false, 20),
            (14, n, true, true, 50),
            (2, n, false, false, 50),
            (0, r, false, false, 50),
            (1, n, false, false, 90),
            (0, n, true, false, 50),
        ]);
        for scale in [0usize, 2, 9] {
            let notes = print(&a, 36, 3, scale);
            let b = read_notes(&notes, a.len as usize, 36, 3, scale);
            assert_eq!(spelled(&a, scale), b, "scale {scale}");
            assert_eq!(print(&b, 36, 3, scale), notes, "scale {scale}");
        }
        // rolled patterns too
        for seed in 1..40u32 {
            let mut p = Pattern { len: (16 + seed % 48) as u8, ..Pattern::default() };
            roll(&mut p, seed, 0.7, 0.3, 0.25, &[]);
            let b = read_notes(&print(&p, 36, 0, 2), p.len as usize, 36, 0, 2);
            assert_eq!(spelled(&p, 2), b, "seed {seed}");
        }
    }

    #[test]
    fn roll_and_mutate_keep_locked_steps() {
        let mut p = Pattern::default();
        roll(&mut p, 7, 0.8, 0.3, 0.2, &[]);
        let before = p;
        let mut locks = [false; 64];
        locks[0] = true;
        locks[5] = true;
        roll(&mut p, 99, 0.8, 0.3, 0.2, &locks);
        assert_eq!(p.steps[0], before.steps[0]);
        assert_eq!(p.steps[5], before.steps[5]);
        assert_ne!(p, before);
        let b2 = p;
        mutate(&mut p, 3, 4, &locks);
        assert_eq!(p.steps[0], b2.steps[0]);
        assert_eq!(p.steps[5], b2.steps[5]);
    }
}
