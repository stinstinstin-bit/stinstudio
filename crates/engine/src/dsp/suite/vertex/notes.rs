//! Vertex's other note modules: **Steps** (a 16-step sequencer that replays the held keys),
//! **Chord** (chord memory: one key plays a voice-led chord, in key or by chord type) and
//! **Strum** (the chord's notes spread in time, with direction, velocity tilt and humanize).
//!
//! All three are sample-accurate and allocation-free: Steps runs on its own clock started by
//! the first key (like the arp); Chord and Strum schedule their notes in a fixed queue. The
//! full chord and progression engine is Keystone's (another suite plugin); these are the
//! patch-embedded versions a Vertex preset carries (see the module docs' "Plugging in").
//!
//! **Clips** loops one of 12 clips (notes sorted by start) while a key is held, transposed by
//! the key; the clips come from StinStudio's Piano Roll (a [`ClipBank`] swapped in), with four
//! factory figures until then.

use super::acid::{degree_semis, semis_degree, Rand};
use super::arp::ArpOut;
use super::params::{self as pr, ch, ns, nstep, ARP_BEATS, CHORD, CHORD_NOTES, NSTEPS, N_NSTEPS, SCALE_STEPS};

const MAX_HELD: usize = 16;
const MAX_OUT: usize = 64;

// ------------------------------------------------------------------ Steps

/// The Steps module's settings for one stretch of time.
#[derive(Clone, Copy, Debug)]
pub struct StepsSet {
    pub step_samples: f64,
    pub swing: f32,
    pub len: usize,
}

impl StepsSet {
    pub fn from_values(v: &[f32], bpm: f64, sr: f32) -> Self {
        let rate = (v[NSTEPS + ns::RATE].round() as usize).min(ARP_BEATS.len() - 1);
        StepsSet {
            step_samples: (ARP_BEATS[rate] * 60.0 / bpm.clamp(20.0, 999.0) * sr as f64).max(16.0),
            swing: (v[NSTEPS + ns::SWING] * 0.01).clamp(0.0, 0.75),
            len: v[NSTEPS + ns::LENGTH].round().clamp(1.0, N_NSTEPS as f32) as usize,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    key: u8,
    vel: f32,
    tuning: f32,
}

/// The Steps sequencer.
#[derive(Clone, Debug)]
pub struct StepSeq {
    held: [Held; MAX_HELD],
    nheld: usize,
    t: f64,
    next_step: f64,
    off_at: Option<f64>,
    step: u64,
    /// Notes of the step sounding now (key, id), and how many of them still owe an off.
    playing: [(u8, i32); MAX_HELD],
    nplaying: usize,
    /// Notes of the step about to start, emitted one per poll.
    pending: [(u8, f32, f32); MAX_HELD],
    npending: usize,
    rng: Rand,
    id: i32,
    pub running: bool,
}

impl Default for StepSeq {
    fn default() -> Self {
        StepSeq {
            held: [Held::default(); MAX_HELD],
            nheld: 0,
            t: 0.0,
            next_step: 0.0,
            off_at: None,
            step: 0,
            playing: [(0, 0); MAX_HELD],
            nplaying: 0,
            pending: [(0, 0.0, 0.0); MAX_HELD],
            npending: 0,
            rng: Rand(0x57E9_5EED),
            id: -2_000_000,
            running: false,
        }
    }
}

impl StepSeq {
    pub fn key_down(&mut self, key: u8, vel: f32, tuning: f32) {
        self.key_up(key);
        if self.nheld == MAX_HELD {
            self.held.copy_within(1.., 0);
            self.nheld -= 1;
        }
        self.held[self.nheld] = Held { key, vel, tuning };
        self.nheld += 1;
        if !self.running {
            self.running = true;
            self.t = 0.0;
            self.next_step = 0.0;
            self.step = 0;
            self.rng = Rand(0x57E9_5EED);
        }
    }

    pub fn key_up(&mut self, key: u8) {
        if let Some(i) = self.held[..self.nheld].iter().position(|h| h.key == key) {
            self.held.copy_within(i + 1..self.nheld, i);
            self.nheld -= 1;
        }
    }

    pub fn clear(&mut self) {
        self.nheld = 0;
    }

    pub fn until_next(&self) -> Option<u32> {
        if !self.running {
            return None;
        }
        let mut t = self.next_step;
        if let Some(o) = self.off_at {
            t = t.min(o);
        }
        Some(((t - self.t).ceil().max(1.0)).min(u32::MAX as f64) as u32)
    }

    pub fn advance(&mut self, n: u32) {
        if self.running {
            self.t += n as f64;
        }
    }

    fn pop_off(&mut self) -> Option<ArpOut> {
        if self.nplaying == 0 {
            return None;
        }
        self.nplaying -= 1;
        let (key, id) = self.playing[self.nplaying];
        Some(ArpOut::Off { key, id })
    }

    pub fn poll(&mut self, set: &StepsSet, v: &[f32]) -> Option<ArpOut> {
        if !self.running {
            return None;
        }
        if self.npending > 0 {
            self.npending -= 1;
            let (key, vel, tuning) = self.pending[self.npending];
            self.id = self.id.wrapping_sub(1).min(-2_000_000);
            if self.nplaying < MAX_HELD {
                self.playing[self.nplaying] = (key, self.id);
                self.nplaying += 1;
            }
            return Some(ArpOut::On { key, vel, tuning, id: self.id });
        }
        if let Some(o) = self.off_at {
            if self.t >= o {
                if let Some(e) = self.pop_off() {
                    return Some(e);
                }
                self.off_at = None;
            }
        }
        if self.t < self.next_step {
            return None;
        }
        // a new step: the last step's notes end first
        if let Some(e) = self.pop_off() {
            return Some(e);
        }
        if self.nheld == 0 {
            self.running = false;
            return None;
        }
        let k = self.step;
        let i = (k as usize) % set.len;
        let l = set.step_samples;
        let pair = (k / 2) as f64 * 2.0 * l;
        let end = pair + if (k + 1) % 2 == 1 { l * (1.0 + set.swing as f64 * 0.5) } else { 2.0 * l };
        let this_len = end - self.t;
        self.step = k + 1;
        self.next_step = end;
        let on = v[nstep(i, ns::S_ON)] >= 0.5;
        let chance = v[nstep(i, ns::S_CHANCE)];
        if !on || (chance < 100.0 && self.rng.unit() * 100.0 >= chance) {
            self.off_at = None;
            return None;
        }
        let semi = v[nstep(i, ns::S_SEMI)].round() as i32;
        let vel = (v[nstep(i, ns::S_VEL)] * 0.01).clamp(0.01, 1.0);
        let gate = (v[nstep(i, ns::S_GATE)] * 0.01).clamp(0.05, 1.0);
        self.off_at = Some(self.t + (this_len * gate as f64).max(8.0));
        for h in self.held[..self.nheld].iter().rev() {
            let key = (h.key as i32 + semi).clamp(0, 127) as u8;
            self.pending[self.npending] = (key, (h.vel * vel / 0.8).clamp(0.01, 1.0), h.tuning);
            self.npending += 1;
        }
        self.poll(set, v)
    }

    pub fn stop(&mut self) -> Option<ArpOut> {
        self.nheld = 0;
        self.npending = 0;
        self.off_at = None;
        let e = self.pop_off();
        if self.nplaying == 0 {
            self.running = false;
        }
        e
    }
}

// ------------------------------------------------------------------ Chord and Strum

/// Intervals (semitones above the played key) of each [`pr::CHORD_TYPES`] entry but Custom.
const CHORDS: [&[i32]; 12] = [
    &[0, 4, 7],
    &[0, 3, 7],
    &[0, 4, 7, 10],
    &[0, 3, 7, 10],
    &[0, 4, 7, 11],
    &[0, 2, 7],
    &[0, 5, 7],
    &[0, 4, 7, 14],
    &[0, 3, 7, 10, 14],
    &[0, 7, 12],
    &[0, 12, 24],
    &[0, 3, 7, 10, 14, 17],
];
/// How many scale thirds each chord type stacks when the chord is built in key.
const IN_KEY_NOTES: [usize; 12] = [3, 3, 4, 4, 4, 3, 3, 4, 5, 2, 1, 6];

/// The chord settings.
#[derive(Clone, Copy, Debug)]
pub struct ChordSet {
    pub ctype: usize,
    pub voicing: u8,
    pub lead: bool,
    pub in_key: bool,
    pub root: i32,
    pub scale: usize,
    pub custom: [i32; CHORD_NOTES],
    /// Strum: total spread (samples), direction, velocity tilt (−1..1), humanize (0..1).
    pub spread: f64,
    pub dir: u8,
    pub tilt: f32,
    pub humanize: f32,
    /// Humanize's largest timing jitter (samples).
    pub jitter: f64,
}

impl ChordSet {
    pub fn from_values(v: &[f32], sr: f32, strum: bool) -> Self {
        let mut custom = [0i32; CHORD_NOTES];
        for (k, c) in custom.iter_mut().enumerate() {
            *c = v[CHORD + ch::CUSTOM + k].round() as i32;
        }
        ChordSet {
            ctype: v[CHORD + ch::TYPE].round().max(0.0) as usize,
            voicing: v[CHORD + ch::VOICING].round() as u8,
            lead: v[CHORD + ch::LEAD] >= 0.5,
            in_key: v[CHORD + ch::IN_KEY] >= 0.5,
            root: v[pr::VOICE2 + pr::v2::KEY_ROOT].round() as i32,
            scale: v[pr::VOICE2 + pr::v2::KEY_SCALE].round().max(0.0) as usize,
            custom,
            spread: if strum { (v[CHORD + ch::STRUM] * 0.001 * sr) as f64 } else { 0.0 },
            dir: v[CHORD + ch::DIR].round() as u8,
            tilt: if strum { (v[CHORD + ch::TILT] * 0.01).clamp(-1.0, 1.0) } else { 0.0 },
            humanize: if strum { (v[CHORD + ch::HUMANIZE] * 0.01).clamp(0.0, 1.0) } else { 0.0 },
            jitter: if strum { (v[CHORD + ch::HUMANIZE] * 0.01).clamp(0.0, 1.0) as f64 * 0.02 * sr as f64 } else { 0.0 },
        }
    }
}

/// The keys of the chord on `key` (sorted, at most [`CHORD_NOTES`]), voiced and, when `prev`
/// holds the last chord and leading is on, moved by octaves to the inversion nearest it.
pub fn chord_keys(set: &ChordSet, key: u8, prev: &[i32]) -> ([i32; CHORD_NOTES], usize) {
    let mut out = [0i32; CHORD_NOTES];
    let mut n = 0;
    let k = key as i32;
    if set.in_key && set.scale < SCALE_STEPS.len() && set.scale > 0 {
        let count = IN_KEY_NOTES[set.ctype.min(IN_KEY_NOTES.len() - 1)];
        let (d0, _) = semis_degree(k - set.root, set.scale);
        // the key itself may sit off the scale: keep it as the bass, stack thirds from its degree
        let off = k - set.root - degree_semis(d0, set.scale);
        for j in 0..count.min(CHORD_NOTES) {
            out[n] = set.root + degree_semis(d0 + 2 * j as i32, set.scale) + off;
            n += 1;
        }
    } else if set.ctype >= CHORDS.len() {
        for &c in set.custom.iter() {
            if c >= -24 && n < CHORD_NOTES {
                out[n] = k + c;
                n += 1;
            }
        }
        if n == 0 {
            out[0] = k;
            n = 1;
        }
    } else {
        for &c in CHORDS[set.ctype] {
            out[n] = k + c;
            n += 1;
        }
    }
    out[..n].sort_unstable();
    // voicing
    match set.voicing {
        1 if n >= 3 => out[1] += 12,
        2 if n >= 3 => out[n - 2] -= 12,
        3 => {
            for (j, x) in out[..n].iter_mut().enumerate() {
                if j % 2 == 1 {
                    *x += 12;
                }
            }
        }
        _ => {}
    }
    out[..n].sort_unstable();
    // voice leading: the bass stays; the upper notes take the octave placement nearest the last
    // chord's upper notes
    if set.lead && n >= 3 && prev.len() >= 2 {
        let centre = prev[1..].iter().sum::<i32>() as f32 / (prev.len() - 1) as f32;
        let bass = out[0];
        for x in out[1..n].iter_mut() {
            while (*x as f32) - centre > 6.0 && *x - 12 > bass {
                *x -= 12;
            }
            while centre - (*x as f32) > 6.0 {
                *x += 12;
            }
        }
        out[..n].sort_unstable();
    }
    for x in out[..n].iter_mut() {
        *x = (*x).clamp(0, 127);
    }
    (out, n)
}

#[derive(Clone, Copy, Debug, Default)]
struct Pending {
    at: f64,
    key: u8,
    vel: f32,
    tuning: f32,
    id: i32,
    /// The host key this note belongs to.
    owner: u8,
}

/// Chord and Strum: each host key becomes a chord of notes; Strum schedules them apart.
#[derive(Clone, Debug)]
pub struct ChordPlayer {
    t: f64,
    queue: [Pending; MAX_OUT],
    nq: usize,
    /// Sounding notes: (key, id, owner).
    sounding: [(u8, i32, u8); MAX_OUT],
    ns: usize,
    /// Offs owed (emitted one per poll).
    offs: [(u8, i32); MAX_OUT],
    noffs: usize,
    prev: [i32; CHORD_NOTES],
    nprev: usize,
    alt: bool,
    rng: Rand,
    id: i32,
}

impl Default for ChordPlayer {
    fn default() -> Self {
        ChordPlayer {
            t: 0.0,
            queue: [Pending::default(); MAX_OUT],
            nq: 0,
            sounding: [(0, 0, 0); MAX_OUT],
            ns: 0,
            offs: [(0, 0); MAX_OUT],
            noffs: 0,
            prev: [0; CHORD_NOTES],
            nprev: 0,
            alt: false,
            rng: Rand(0xC40D_5EED),
            id: -3_000_000,
        }
    }
}

impl ChordPlayer {
    /// A host key went down: its chord is queued (at once, or strummed).
    pub fn key_down(&mut self, set: &ChordSet, key: u8, vel: f32, tuning: f32) {
        let (keys, n) = chord_keys(set, key, &self.prev[..self.nprev]);
        self.prev[..n].copy_from_slice(&keys[..n]);
        self.nprev = n;
        let down = match set.dir {
            1 => true,
            2 => {
                self.alt = !self.alt;
                !self.alt
            }
            3 => self.rng.unit() < 0.5,
            _ => false,
        };
        for j in 0..n {
            let order = if down { n - 1 - j } else { j };
            let frac = if n > 1 { order as f64 / (n - 1) as f64 } else { 0.0 };
            let jitter = if set.humanize > 0.0 { (self.rng.unit() as f64 - 0.5) * set.jitter } else { 0.0 };
            let at = self.t + (set.spread * frac + jitter.max(0.0)).max(0.0);
            let tilt = 1.0 + set.tilt * (frac as f32 - 0.5);
            let hv = if set.humanize > 0.0 { 1.0 + (self.rng.unit() - 0.5) * 0.3 * set.humanize } else { 1.0 };
            self.id = self.id.wrapping_sub(1).min(-3_000_000);
            if self.nq < MAX_OUT {
                self.queue[self.nq] =
                    Pending { at, key: keys[j] as u8, vel: (vel * tilt * hv).clamp(0.01, 1.0), tuning, id: self.id, owner: key };
                self.nq += 1;
            }
        }
    }

    /// A host key went up: its notes end; any not yet strummed are dropped.
    pub fn key_up(&mut self, key: u8) {
        let mut i = 0;
        while i < self.nq {
            if self.queue[i].owner == key {
                self.queue[i] = self.queue[self.nq - 1];
                self.nq -= 1;
            } else {
                i += 1;
            }
        }
        let mut i = 0;
        while i < self.ns {
            if self.sounding[i].2 == key {
                let (k, id, _) = self.sounding[i];
                if self.noffs < MAX_OUT {
                    self.offs[self.noffs] = (k, id);
                    self.noffs += 1;
                }
                self.sounding[i] = self.sounding[self.ns - 1];
                self.ns -= 1;
            } else {
                i += 1;
            }
        }
    }

    pub fn clear(&mut self) {
        self.nq = 0;
        while self.ns > 0 {
            self.ns -= 1;
            let (k, id, _) = self.sounding[self.ns];
            if self.noffs < MAX_OUT {
                self.offs[self.noffs] = (k, id);
                self.noffs += 1;
            }
        }
    }

    pub fn until_next(&self) -> Option<u32> {
        if self.noffs > 0 {
            return Some(1);
        }
        let t = self.queue[..self.nq].iter().map(|p| p.at).fold(f64::INFINITY, f64::min);
        if t.is_finite() {
            Some(((t - self.t).ceil().max(1.0)).min(u32::MAX as f64) as u32)
        } else {
            None
        }
    }

    pub fn advance(&mut self, n: u32) {
        self.t += n as f64;
    }

    pub fn busy(&self) -> bool {
        self.nq > 0 || self.ns > 0 || self.noffs > 0
    }

    pub fn poll(&mut self) -> Option<ArpOut> {
        if self.noffs > 0 {
            self.noffs -= 1;
            let (key, id) = self.offs[self.noffs];
            return Some(ArpOut::Off { key, id });
        }
        // the earliest due note
        let mut best: Option<usize> = None;
        for (i, p) in self.queue[..self.nq].iter().enumerate() {
            if p.at <= self.t && best.is_none_or(|b| p.at < self.queue[b].at) {
                best = Some(i);
            }
        }
        let i = best?;
        let p = self.queue[i];
        self.queue[i] = self.queue[self.nq - 1];
        self.nq -= 1;
        if self.ns < MAX_OUT {
            self.sounding[self.ns] = (p.key, p.id, p.owner);
            self.ns += 1;
        }
        Some(ArpOut::On { key: p.key, vel: p.vel, tuning: p.tuning, id: p.id })
    }
}

// ------------------------------------------------------------------ Clips

/// Notes a clip holds.
pub const CLIP_NOTES: usize = 64;
/// Clip slots in a bank.
pub const CLIP_SLOTS: usize = 12;

/// A clip's note: start and length in beats, key offset from the clip's root, velocity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipNote {
    pub start: f64,
    pub len: f64,
    pub key: i8,
    pub vel: f32,
}

/// A looped clip (written in StinStudio's Piano Roll; played by the Clips module).
#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub notes: [ClipNote; CLIP_NOTES],
    pub n: usize,
    /// Loop length in beats.
    pub len: f64,
}

impl Default for Clip {
    fn default() -> Self {
        Clip { notes: [ClipNote::default(); CLIP_NOTES], n: 0, len: 4.0 }
    }
}

/// 12 clips (built off the audio thread, swapped in through `swap_data`).
#[derive(Clone, Debug)]
pub struct ClipBank {
    pub clips: [Clip; CLIP_SLOTS],
}

impl Default for ClipBank {
    /// The factory clips: house bass and stab figures to start from (slot 1 an off-beat
    /// bassline, 2 a rolling sixteenth bass, 3 a two-chord stab, 4 a garage skip).
    fn default() -> Self {
        let mut b = ClipBank { clips: [Clip::default(); CLIP_SLOTS] };
        let figs: [&[(f64, f64, i8, f32)]; 4] = [
            &[(0.5, 0.25, 0, 0.9), (1.5, 0.25, 0, 0.8), (2.5, 0.25, 0, 0.9), (3.25, 0.2, 12, 0.7), (3.5, 0.25, 0, 0.8)],
            &[
                (0.0, 0.2, 0, 0.9),
                (0.25, 0.2, 0, 0.6),
                (0.5, 0.2, 12, 0.8),
                (0.75, 0.2, 0, 0.6),
                (1.0, 0.2, 3, 0.9),
                (1.25, 0.2, 0, 0.6),
                (1.5, 0.2, 7, 0.8),
                (1.75, 0.2, 0, 0.6),
            ],
            &[(0.0, 0.3, 0, 0.9), (0.0, 0.3, 3, 0.8), (0.0, 0.3, 7, 0.8), (1.5, 0.3, -2, 0.9), (1.5, 0.3, 2, 0.8), (1.5, 0.3, 5, 0.8)],
            &[(0.0, 0.4, 0, 0.9), (0.75, 0.2, 0, 0.7), (1.5, 0.3, 7, 0.8), (2.0, 0.4, 0, 0.9), (2.75, 0.2, 3, 0.7), (3.5, 0.3, 5, 0.8)],
        ];
        for (k, f) in figs.iter().enumerate() {
            let c = &mut b.clips[k];
            for (i, &(start, len, key, vel)) in f.iter().enumerate() {
                c.notes[i] = ClipNote { start, len, key, vel };
            }
            c.n = f.len();
            c.len = if k == 1 { 2.0 } else { 4.0 };
        }
        b
    }
}

/// The Clips module: holding a key loops the chosen clip, transposed by the key's distance
/// from the clip root row; sample-accurate on its own clock (like the arp).
#[derive(Clone, Debug)]
pub struct ClipPlayer {
    held: [u8; MAX_HELD],
    nheld: usize,
    t: f64,
    /// Sounding notes: (key, id, off time).
    sounding: [(u8, i32, f64); MAX_OUT],
    ns: usize,
    /// The loop and the note index next due in it.
    lap: u64,
    next: usize,
    id: i32,
    pub running: bool,
}

impl Default for ClipPlayer {
    fn default() -> Self {
        ClipPlayer {
            held: [0; MAX_HELD],
            nheld: 0,
            t: 0.0,
            sounding: [(0, 0, 0.0); MAX_OUT],
            ns: 0,
            lap: 0,
            next: 0,
            id: -4_000_000,
            running: false,
        }
    }
}

impl ClipPlayer {
    pub fn key_down(&mut self, key: u8) {
        self.key_up(key);
        if self.nheld < MAX_HELD {
            self.held[self.nheld] = key;
            self.nheld += 1;
        }
        if !self.running {
            self.running = true;
            self.t = 0.0;
            self.lap = 0;
            self.next = 0;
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

    pub fn advance(&mut self, n: u32) {
        if self.running {
            self.t += n as f64;
        }
    }

    /// The time (samples) of note `i` of lap `lap`.
    fn at(c: &Clip, lap: u64, i: usize, spb: f64) -> f64 {
        (lap as f64 * c.len.max(0.25) + c.notes[i].start) * spb
    }

    pub fn until_next(&self, c: &Clip, spb: f64) -> Option<u32> {
        if !self.running {
            return None;
        }
        let mut t = f64::INFINITY;
        if c.n > 0 {
            t = Self::at(c, self.lap, self.next.min(c.n - 1), spb);
        }
        for s in &self.sounding[..self.ns] {
            t = t.min(s.2);
        }
        Some(((t - self.t).ceil().max(1.0)).min(u32::MAX as f64) as u32)
    }

    pub fn poll(&mut self, c: &Clip, spb: f64) -> Option<ArpOut> {
        if !self.running {
            return None;
        }
        // offs first
        if let Some(i) = self.sounding[..self.ns].iter().position(|s| s.2 <= self.t) {
            let (key, id, _) = self.sounding[i];
            self.sounding[i] = self.sounding[self.ns - 1];
            self.ns -= 1;
            return Some(ArpOut::Off { key, id });
        }
        if self.nheld == 0 {
            if self.ns == 0 {
                self.running = false;
            } else {
                // the phrase ended: what still sounds ends now
                for s in self.sounding[..self.ns].iter_mut() {
                    s.2 = self.t;
                }
                return self.poll(c, spb);
            }
            return None;
        }
        if c.n == 0 {
            return None;
        }
        if self.next >= c.n {
            self.next = 0;
            self.lap += 1;
        }
        let at = Self::at(c, self.lap, self.next, spb);
        if at > self.t {
            return None;
        }
        let nt = c.notes[self.next];
        self.next += 1;
        let held = self.held[self.nheld - 1] as i32;
        let key = (held + nt.key as i32).clamp(0, 127) as u8;
        self.id = self.id.wrapping_sub(1).min(-4_000_000);
        if self.ns < MAX_OUT {
            self.sounding[self.ns] = (key, self.id, at + (nt.len * spb).max(8.0));
            self.ns += 1;
        }
        Some(ArpOut::On { key, vel: nt.vel.clamp(0.01, 1.0), tuning: 0.0, id: self.id })
    }

    pub fn stop(&mut self) -> Option<ArpOut> {
        self.nheld = 0;
        if self.ns > 0 {
            self.ns -= 1;
            let (key, id, _) = self.sounding[self.ns];
            return Some(ArpOut::Off { key, id });
        }
        self.running = false;
        None
    }
}

// ------------------------------------------------------------------ Steps lane generator

/// What [`generate_lane`] writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneGen {
    /// Random values.
    Random,
    /// A rising ramp over the lane's length.
    Ramp,
    /// A Euclidean rhythm of `hits` full-scale steps among zeros.
    Euclid(usize),
    /// Alternating up and down.
    Alternate,
}

/// The Steps lane generator (off the audio thread, like Roll): fills lane `lane`'s first
/// `length` values in `v` (the parameter values).
pub fn generate_lane(v: &mut [f32], lane: usize, kind: LaneGen, seed: u32) {
    let b = pr::lane(lane.min(pr::N_LANES - 1));
    let len = v[b + pr::ln::LENGTH].round().clamp(1.0, pr::LANE_STEPS as f32) as usize;
    let mut r = Rand(seed ^ 0x1A2E_0001);
    for k in 0..len {
        v[b + pr::ln::VALUES + k] = match kind {
            LaneGen::Random => (r.unit() * 200.0 - 100.0).round(),
            LaneGen::Ramp => (-100.0 + 200.0 * k as f32 / (len.max(2) - 1) as f32).round(),
            LaneGen::Euclid(h) => {
                let h = h.min(len);
                if (k * h) % len < h {
                    100.0
                } else {
                    0.0
                }
            }
            LaneGen::Alternate => {
                if k % 2 == 0 {
                    100.0
                } else {
                    -100.0
                }
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ctype: usize) -> ChordSet {
        ChordSet {
            ctype,
            voicing: 0,
            lead: false,
            in_key: false,
            root: 0,
            scale: 2,
            custom: [0, 7, 12, -25, -25, -25],
            spread: 0.0,
            dir: 0,
            tilt: 0.0,
            humanize: 0.0,
            jitter: 0.0,
        }
    }

    #[test]
    fn chords_are_built_by_type_and_in_key() {
        let (k, n) = chord_keys(&set(0), 60, &[]);
        assert_eq!(&k[..n], &[60, 64, 67]);
        let (k, n) = chord_keys(&set(3), 57, &[]);
        assert_eq!(&k[..n], &[57, 60, 64, 67]);
        let (k, n) = chord_keys(&set(12), 48, &[]);
        assert_eq!(&k[..n], &[48, 55, 60]);
        // in C minor, D gives the diminished triad D F Ab; Eb gives Eb G Bb
        let s = ChordSet { in_key: true, ..set(0) };
        assert_eq!(&chord_keys(&s, 62, &[]).0[..3], &[62, 65, 68]);
        assert_eq!(&chord_keys(&s, 63, &[]).0[..3], &[63, 67, 70]);
    }

    #[test]
    fn voice_leading_keeps_upper_notes_close() {
        let s = ChordSet { lead: true, ..set(0) };
        let (a, n) = chord_keys(&s, 60, &[]);
        let (b, m) = chord_keys(&s, 65, &a[..n]);
        // F major after C major: the upper notes stay within a fifth of where they were
        let ca = a[1..n].iter().sum::<i32>() as f32 / (n - 1) as f32;
        let cb = b[1..m].iter().sum::<i32>() as f32 / (m - 1) as f32;
        assert!((ca - cb).abs() <= 6.0, "{:?} -> {:?}", &a[..n], &b[..m]);
        assert_eq!(b[0], 65);
    }

    #[test]
    fn strum_spreads_notes_in_order() {
        let mut p = ChordPlayer::default();
        let s = ChordSet { spread: 300.0, tilt: 0.5, ..set(0) };
        p.key_down(&s, 60, 0.8, 0.0);
        let mut ons = vec![];
        for _ in 0..400 {
            while let Some(e) = p.poll() {
                if let ArpOut::On { key, vel, .. } = e {
                    ons.push((p.t, key, vel));
                }
            }
            p.advance(1);
        }
        assert_eq!(ons.iter().map(|o| o.1).collect::<Vec<_>>(), vec![60, 64, 67]);
        assert_eq!(ons[0].0, 0.0);
        assert!((ons[2].0 - 300.0).abs() < 1.0);
        assert!(ons[2].2 > ons[0].2);
        p.key_up(60);
        let mut offs = 0;
        while let Some(e) = p.poll() {
            assert!(matches!(e, ArpOut::Off { .. }));
            offs += 1;
        }
        assert_eq!(offs, 3);
    }
}
