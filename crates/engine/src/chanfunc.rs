//! A channel's "Miscellaneous functions" (FL Studio's Channel settings): key range, mono with
//! glide, the arpeggiator, note echo and swing, for every kind of channel.
//!
//! Pattern notes are transformed when the timeline is built ([`apply`]), off the audio thread:
//! the song, the pattern loop and every offline render play the same, deterministic notes.
//! Live notes (MIDI keys, the typing piano, auditions) go through [`Live`] on the audio thread,
//! which keeps its held keys and pending echoes in fixed-size slots (no allocation).
//!
//! Semantics, in the order they apply:
//! 0. Scale, then Chord ([`voice`]): each note moves into the scale (the song's key, or one of
//!    its own; nothing moves while the song has no key), then plays with the chord's notes on
//!    top, each at its share of the velocity. The chord keeps its shape: its notes are not put
//!    in the scale again. One key starts once at one moment; a slide note moves into the scale
//!    and brings no chord. Channels whose keys are pads or slices skip both ([`keys_are_pads`]).
//! 1. Key range: notes whose key is outside `key_lo..=key_hi` never sound on the channel —
//!    the notes it is given and the arpeggiator's octaves alike.
//! 2. Swing (pattern notes): the channel's swing is added to the pattern's (capped at 1).
//! 3. Arpeggiator: while notes are held, the chord plays one note at a time. A step plays at
//!    the moment a chord starts from silence, then on every multiple of the rate from the
//!    pattern start (the song or pattern position while playing; live and stopped, from the
//!    first key). The held keys, lowest first, are repeated an octave up for each octave of
//!    the range; up walks them upwards, down downwards, up-down bounces without repeating
//!    the ends, random picks one by a fixed seed. Each step sounds `gate` of a step at the
//!    velocity of the key it plays. A chord that follows without a gap continues the walk; a
//!    chord after silence starts it over.
//! 4. Echo: every note (each arpeggio step too) repeats `times` times, one rate apart, each
//!    repeat `fade` times as loud as the one before, the same length as the note; a repeat
//!    quieter than −60 dB and the ones after it are dropped.
//! 5. Mono: a new note stops the channel's sounding note. With glide on a built-in instrument,
//!    a note that starts while the previous one is still held (legato) does not restart: the
//!    sounding note glides to its pitch over `glide` ms and lasts to its end. Plugin
//!    instruments cannot glide: their previous note gets its note-off at the new note-on.

use crate::model::{ChanFunc, Channel, ChannelSrc, Id, Project, ScaleFx, SnapMode, RATE_BEATS};
use crate::plug::PlugBank;
use crate::poly::SynthBank;
use crate::rt::{ChanRt, NoteRt};
use crate::synth::{Dest, NoteEnd, VoiceKind, VoicePool};

/// Echo repeats quieter than this velocity (−60 dB) are not played.
pub const AUDIBLE: f32 = 0.001;

const EPS: f64 = 1e-6;

/// Whether `key` sounds on a channel with these functions.
#[inline]
pub fn in_range(f: &ChanFunc, key: u8) -> bool {
    (f.key_lo..=f.key_hi).contains(&key)
}

/// Whether the channel's keys pick sounds instead of pitches (a drum rack, Pulse, a sliced
/// sample): Scale and Chord leave its notes alone.
pub fn keys_are_pads(c: &Channel) -> bool {
    match &c.src {
        ChannelSrc::Rack { rack } => rack.mode == crate::rack::RackMode::Drums,
        ChannelSrc::Sample { .. } => crate::dsp::suite::cstudio::keys_are_slices(c),
        _ => crate::dsp::suite::pstudio::full(c).is_some(),
    }
}

/// The channel's functions as they play in `p`: a Scale that follows the song holds the song's
/// key, and is off while the song has none.
pub fn resolved(p: &Project, c: &Channel) -> ChanFunc {
    let mut f = c.func;
    if keys_are_pads(c) {
        f.scale.on = false;
        f.chord.on = false;
    }
    if f.scale.on && f.scale.follow {
        match p.key {
            Some(k) => (f.scale.key, f.scale.scale) = (k, p.scale),
            None => f.scale.on = false,
        }
    }
    f
}

/// The most notes one key plays: itself and a full chord.
pub const VOICES: usize = 7;

/// The keys one played key sounds, its own first, with their velocities.
#[derive(Clone, Copy, Debug)]
pub struct Voicing {
    notes: [(u8, f32); VOICES],
    n: usize,
}

impl Voicing {
    const NONE: Self = Self { notes: [(0, 0.0); VOICES], n: 0 };

    fn push(&mut self, key: u8, vel: f32) {
        if self.n < VOICES {
            self.notes[self.n] = (key, vel);
            self.n += 1;
        }
    }
    fn one(key: u8, vel: f32) -> Self {
        let mut v = Self::NONE;
        v.push(key, vel);
        v
    }
    pub fn as_slice(&self) -> &[(u8, f32)] {
        &self.notes[..self.n]
    }
    fn has(&self, key: u8) -> bool {
        self.as_slice().iter().any(|n| n.0 == key)
    }
    fn first(&self) -> Option<(u8, f32)> {
        self.as_slice().first().copied()
    }
    fn without(&self, drop: impl Fn(u8) -> bool) -> Self {
        let mut v = Self::NONE;
        for &(k, x) in self.as_slice().iter().filter(|n| !drop(n.0)) {
            v.push(k, x);
        }
        v
    }
    /// Its highest note alone (mono: notes that start together keep the highest).
    fn top(&self) -> Self {
        self.as_slice().iter().copied().max_by_key(|n| n.0).map_or(Self::NONE, |(k, v)| Self::one(k, v))
    }
}

/// `key` moved into the scale, by its rule (the other way where the keyboard ends).
pub fn snap_key(s: &ScaleFx, key: u8) -> u8 {
    let mask = crate::pitch::scale_mask(s.scale);
    let (k, root) = (i32::from(key), i32::from(s.key));
    let has = |n: &i32| (0..=127).contains(n) && mask >> (n - root).rem_euclid(12) & 1 == 1;
    let down = (0..12).map(|d| k - d).find(has);
    let up = (0..12).map(|d| k + d).find(has);
    let n = match (s.mode, down, up) {
        (SnapMode::Nearest, Some(d), Some(u)) => {
            if k - d <= u - k {
                d
            } else {
                u
            }
        }
        (SnapMode::Up, d, u) => u.or(d).unwrap_or(k),
        (_, d, u) => d.or(u).unwrap_or(k),
    };
    n.clamp(0, 127) as u8
}

/// What a played key sounds on a channel with these ([`resolved`]) functions: Scale, Chord, then
/// the key range.
pub fn voice(f: &ChanFunc, key: u8, vel: f32) -> Voicing {
    let root = if f.scale.on { snap_key(&f.scale, key) } else { key };
    let mut v = Voicing::NONE;
    if in_range(f, root) {
        v.push(root, vel);
    }
    if f.chord.on {
        for c in f.chord.used() {
            let k = i16::from(root) + i16::from(c.semi);
            let x = vel * c.vel.clamp(0.0, 1.0);
            if (0..=127).contains(&k) && in_range(f, k as u8) && x >= AUDIBLE && !v.has(k as u8) {
                v.push(k as u8, x);
            }
        }
    }
    v
}

fn voices(f: &ChanFunc) -> bool {
    f.scale.on || f.chord.on
}

/// Scale and Chord on pattern notes. `funcs[i]`: the [`resolved`] functions of channel `i`. The
/// notes of channels without either come back as they are.
pub fn voiced(notes: Vec<NoteRt>, funcs: &[ChanFunc]) -> Vec<NoteRt> {
    if !funcs.iter().any(voices) {
        return notes;
    }
    let (mut out, mut made) = (Vec::with_capacity(notes.len()), Vec::new());
    for n in notes {
        let Some(f) = funcs.get(n.chan).filter(|f| voices(f)) else {
            out.push(n);
            continue;
        };
        if n.slide {
            let key = if f.scale.on { snap_key(&f.scale, n.key) } else { n.key };
            out.push(NoteRt { key, ..n });
            continue;
        }
        for &(key, vel) in voice(f, n.key, n.vel).as_slice() {
            made.push(NoteRt { key, vel, ..n.clone() });
        }
    }
    // one key at one start plays once, as the first of them and as long as the longest
    made.sort_by(|a, b| (a.chan, a.key).cmp(&(b.chan, b.key)).then(a.beat.total_cmp(&b.beat)));
    made.dedup_by(|b, a| {
        let same = a.chan == b.chan && a.key == b.key && (b.beat - a.beat).abs() < EPS;
        if same {
            a.len = a.len.max(b.len);
        }
        same
    });
    made.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    out.append(&mut made);
    out
}

/// Whether a channel of this kind can glide a sounding note to a new pitch.
pub fn can_glide(kind: VoiceKind) -> bool {
    matches!(kind, VoiceKind::Sample | VoiceKind::Keys | VoiceKind::MusicBox | VoiceKind::Resonator | VoiceKind::Synth)
}

/// Applies Scale, Chord, key range, the arpeggiator, echo and mono to one pattern's notes (swing
/// is applied before, on the grid). `funcs[i]`: the [`resolved`] functions of channel `i`; `glides[i]`: whether channel
/// `i` can glide; `ids[i]` its id (the random arpeggio's seed); `len` the pattern length in
/// beats. Each returned note's `origin` is the beat of the note it was made from (an echo's
/// source; every other note its own beat), so a repeat can play past the pattern end while
/// belonging to the pass that played its source. The result is in no particular order.
pub fn apply(notes: Vec<NoteRt>, funcs: &[ChanFunc], glides: &[bool], ids: &[Id], len: f64) -> Vec<NoteRt> {
    let mut notes = notes;
    for n in &mut notes {
        n.origin = n.beat;
    }
    if funcs.iter().all(|f| *f == ChanFunc::default()) {
        return notes;
    }
    notes = voiced(notes, funcs);
    // key range (slide notes start no sound: they keep bending what plays)
    notes.retain(|n| n.slide || funcs.get(n.chan).is_none_or(|f| in_range(f, n.key)));
    let mut out = Vec::with_capacity(notes.len());
    let mut chans: Vec<usize> = notes.iter().map(|n| n.chan).collect();
    chans.sort_unstable();
    chans.dedup();
    for ci in chans {
        let f = funcs.get(ci).copied().unwrap_or_default();
        let (mut mine, slides): (Vec<NoteRt>, Vec<NoteRt>) = notes.iter().filter(|n| n.chan == ci).cloned().partition(|n| !n.slide);
        if f.arp.mode != 0 {
            mine = arpeggiate(&mine, &f, ids.get(ci).copied().unwrap_or_default(), len);
            // the range's octaves above the key range do not sound either
            mine.retain(|n| in_range(&f, n.key));
        }
        if f.echo.on {
            mine = echo(mine, &f);
        }
        if f.mono {
            mine = mono(mine, &f, glides.get(ci).copied().unwrap_or(false), len);
        }
        out.extend(mine);
        out.extend(slides);
    }
    out
}

/// The arpeggio of a channel's notes: one note per step (see the module docs).
fn arpeggiate(src: &[NoteRt], f: &ChanFunc, seed: Id, len: f64) -> Vec<NoteRt> {
    let a = f.arp;
    let step = RATE_BEATS[(a.rate as usize).min(RATE_BEATS.len() - 1)];
    let gate = (a.gate as f64).clamp(0.05, 1.0) * step;
    let held_at = |t: f64| src.iter().filter(move |n| n.beat <= t + EPS && t < n.beat + n.len - EPS);
    // the steps: every grid point inside the pattern, and every chord start
    let mut times: Vec<f64> = src.iter().map(|n| n.beat).filter(|b| *b < len).collect();
    let mut k = 0u64;
    while (k as f64) * step < len {
        times.push(k as f64 * step);
        k += 1;
    }
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < EPS);
    let mut out = Vec::new();
    let mut seq: Vec<(u8, usize)> = Vec::new();
    let mut i = 0u64;
    for t in times {
        if held_at(t).next().is_none() {
            i = 0;
            continue;
        }
        // a chord after silence starts the walk over (and steps at once); a note added to a
        // sounding chord joins it on the next grid step, as the live arpeggio does
        let on_grid = ((t / step).round() * step - t).abs() < EPS;
        if held_at(t - 10.0 * EPS).next().is_none() {
            i = 0;
        } else if !on_grid {
            continue;
        }
        chord(src, &held_at(t).collect::<Vec<_>>(), a.range, &mut seq);
        let Some(pick) = pick(a.mode, seq.len(), i, || splitmix(seed ^ ((t / step * 16.0).round() as i64 as u64).rotate_left(17) ^ i))
        else {
            continue;
        };
        let (key, si) = seq[pick];
        let s = &src[si];
        out.push(NoteRt { beat: t, origin: t, len: gate, key, glide: 0.0, slide: false, ..s.clone() });
        i += 1;
    }
    out
}

/// The keys a chord plays in order, lowest first, repeated an octave up for each octave of
/// `range` (keys above 127 are left out), each with the index of the note it comes from.
fn chord(src: &[NoteRt], held: &[&NoteRt], range: u8, seq: &mut Vec<(u8, usize)>) {
    seq.clear();
    let mut keys: Vec<(u8, usize)> = held.iter().map(|h| (h.key, src.iter().position(|n| std::ptr::eq(n, *h)).unwrap_or(0))).collect();
    keys.sort_by_key(|k| k.0);
    keys.dedup_by_key(|k| k.0);
    for o in 0..range.clamp(1, 4) as u16 {
        for &(k, si) in &keys {
            let key = k as u16 + 12 * o;
            if key <= 127 {
                seq.push((key as u8, si));
            }
        }
    }
}

/// The index of the `i`-th step of an arpeggio over `n` keys, or `None` when there are none.
pub fn pick(mode: u8, n: usize, i: u64, rand: impl FnOnce() -> u64) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let n64 = n as u64;
    Some(match mode {
        2 => (n64 - 1 - i % n64) as usize,
        3 if n > 1 => {
            let p = 2 * n64 - 2;
            let j = i % p;
            (if j < n64 { j } else { p - j }) as usize
        }
        3 => 0,
        4 => (rand() % n64) as usize,
        _ => (i % n64) as usize,
    })
}

/// A 64-bit mix (SplitMix64's finalizer): deterministic, well spread.
pub fn splitmix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The notes and their echo repeats.
fn echo(src: Vec<NoteRt>, f: &ChanFunc) -> Vec<NoteRt> {
    let e = f.echo;
    let d = RATE_BEATS[(e.rate as usize).min(RATE_BEATS.len() - 1)];
    let mut out = Vec::with_capacity(src.len() * (e.times as usize + 1));
    for n in src {
        let mut vel = n.vel;
        for k in 1..=e.times.clamp(1, 8) {
            vel *= e.fade.clamp(0.0, 1.0);
            if vel < AUDIBLE {
                break;
            }
            out.push(NoteRt { beat: n.beat + k as f64 * d, vel, ..n.clone() });
        }
        out.push(n);
    }
    out
}

/// One note at a time (see the module docs). Notes that start together keep the highest.
fn mono(mut src: Vec<NoteRt>, f: &ChanFunc, glide: bool, len: f64) -> Vec<NoteRt> {
    src.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(b.key.cmp(&a.key)));
    src.dedup_by(|b, a| (b.beat - a.beat).abs() < EPS);
    let glide_s = if glide { f.glide.max(0.0) / 1000.0 } else { 0.0 };
    let mut cur: Option<usize> = None;
    for j in 0..src.len() {
        let Some(c) = cur else {
            cur = Some(j);
            continue;
        };
        let (b_beat, b_end) = (src[j].beat, src[j].beat + src[j].len);
        let c_end = src[c].beat + src[c].len;
        if b_beat < c_end - EPS && glide_s > 0.0 {
            // legato: the sounding note glides there and lasts to this note's end
            src[c].len = c_end.max(b_end) - src[c].beat;
            src[j].slide = true;
            src[j].glide = glide_s;
            continue;
        }
        if b_beat < c_end - EPS {
            cut(&mut src[c], b_beat);
        }
        cur = Some(j);
    }
    // a loop: nothing of this pass sounds into the next pass's first note (an echo that rings
    // past the end, the last note) — one note at a time across the seam too
    if let (Some(_), Some(first)) = (cur, src.iter().find(|n| !n.slide).map(|n| n.beat)) {
        let next = first + len;
        src.retain(|n| n.beat < next - EPS);
        for n in src.iter_mut() {
            if n.beat + n.len > next + EPS {
                cut(n, next);
            }
        }
    }
    src
}

fn cut(n: &mut NoteRt, at: f64) {
    n.len = (at - n.beat).max(EPS);
    // a sampler trigger rings to its end: stopped, it is a timed note
    if n.sampler_trigger == Some(true) {
        n.sampler_trigger = Some(false);
    }
}

// ------------------------------------------------------------------ live notes

/// Channels whose live notes the functions can follow at once.
pub const LIVE_SLOTS: usize = 32;
/// Keys held on one such channel at once (more drop the oldest).
pub const HELD: usize = 16;
/// Pending echo repeats of one channel.
pub const ECHOES: usize = 256;

const NO_CHAN: Id = Id::MAX;

#[derive(Clone, Copy)]
struct Held {
    /// The key played, and what it sounds: its key-up lets go of exactly these, whatever the
    /// scale or the chord became meanwhile.
    key: u8,
    v: Voicing,
    /// Its notes were started as live keys and wait for its key-up (not an arpeggio's, a mono
    /// voice's or an audition's).
    on: bool,
    /// Sample clock of the key-down.
    at: u64,
    /// When an audition ends by itself (`u64::MAX`: when its key comes up).
    until: u64,
}

#[derive(Clone, Copy)]
struct EchoEv {
    at: u64,
    key: u8,
    vel: f32,
    /// Length in samples (0: its key is still down; it then lasts `step`).
    len: u32,
    step: u32,
    /// The key-down it repeats (its key and sample clock), to learn its length at the key-up.
    src: (u8, u64),
}

struct Slot {
    chan: Id,
    dest: Dest,
    held: [Held; HELD],
    n: usize,
    /// Arpeggio: steps since the chord started, and the next step on the live clock (beats;
    /// NaN = at once).
    step_i: u64,
    next: f64,
    /// The live clock at the start of the last block: going back means a loop or a jump.
    seen: f64,
    /// Mono: the key label of the sounding live note (it keeps its first key while it glides),
    /// and the key that note plays now.
    voice: Option<u8>,
    sounding: Option<u8>,
    echoes: [EchoEv; ECHOES],
    ne: usize,
    rng: u64,
}

impl Slot {
    fn empty() -> Self {
        let h = Held { key: 0, v: Voicing::NONE, on: false, at: 0, until: u64::MAX };
        let e = EchoEv { at: 0, key: 0, vel: 0.0, len: 0, step: 0, src: (0, 0) };
        Self {
            chan: NO_CHAN,
            dest: Dest::Insert(0),
            held: [h; HELD],
            n: 0,
            step_i: 0,
            next: f64::NAN,
            seen: 0.0,
            voice: None,
            sounding: None,
            echoes: [e; ECHOES],
            ne: 0,
            rng: 0x2545_F491_4F6C_DD1D,
        }
    }

    fn idle(&self) -> bool {
        self.n == 0 && self.ne == 0 && self.voice.is_none()
    }

    fn find(&self, key: u8) -> Option<usize> {
        self.held[..self.n].iter().position(|h| h.key == key)
    }

    fn take(&mut self, j: usize) -> Held {
        let h = self.held[j];
        self.held.copy_within(j + 1..self.n, j);
        self.n -= 1;
        h
    }

    /// Whether a held key still sounds `key`.
    fn sounds(&self, key: u8) -> bool {
        self.held[..self.n].iter().any(|h| h.on && h.v.has(key))
    }

    fn push_echo(&mut self, e: EchoEv) {
        if self.ne < ECHOES {
            self.echoes[self.ne] = e;
            self.ne += 1;
        }
    }
}

/// What live notes play into.
pub struct Out<'a> {
    pub voices: &'a mut VoicePool,
    pub synths: &'a mut SynthBank,
    pub plugs: &'a mut PlugBank,
    pub sr: f32,
}

/// The live-note side of the channel functions: held keys, the arpeggiator's clock, mono's
/// sounding note and pending echoes, per channel, in fixed-size slots (allocated once).
pub struct Live {
    slots: Vec<Slot>,
    /// Samples rendered so far.
    clock: u64,
}

/// Where the live arpeggios are at a block's start (see [`Live::run`]).
#[derive(Clone, Copy)]
pub struct LiveClock {
    pub beat: f64,
    pub bps: f64,
    pub grid: bool,
    pub wrap: Option<(f64, f64)>,
}

/// The most arpeggio steps a channel starts in one block. Never reached by a real tempo and
/// rate; whatever goes wrong with the numbers, the audio thread gets out of the loop.
const MAX_STEPS: u32 = 256;

impl Default for Live {
    fn default() -> Self {
        Self { slots: (0..LIVE_SLOTS).map(|_| Slot::empty()).collect(), clock: 0 }
    }
}

/// Whether a channel's live notes go through [`Live`] (else they play as they come).
pub fn follows(f: &ChanFunc) -> bool {
    f.mono || f.arp.mode != 0 || f.echo.on || voices(f)
}

fn step_beats(rate: u8) -> f64 {
    RATE_BEATS[(rate as usize).min(RATE_BEATS.len() - 1)]
}

impl Live {
    pub fn owns(&self, chan: Id) -> bool {
        self.slots.iter().any(|s| s.chan == chan)
    }

    fn slot(&mut self, chan: Id) -> Option<usize> {
        if let Some(i) = self.slots.iter().position(|s| s.chan == chan) {
            return Some(i);
        }
        let i = self.slots.iter().position(|s| s.chan == NO_CHAN)?;
        let s = &mut self.slots[i];
        s.chan = chan;
        s.n = 0;
        s.ne = 0;
        s.voice = None;
        s.sounding = None;
        s.step_i = 0;
        s.next = f64::NAN;
        s.rng = splitmix(chan ^ self.clock);
        Some(i)
    }

    pub fn holds(&self, chan: Id, key: u8) -> bool {
        self.slots.iter().any(|s| s.chan == chan && s.find(key).is_some())
    }

    /// A live key of a channel that sounds elsewhere (a rack's chains, MIDI out): the keys to
    /// start there, Scale, Chord and the key range applied. [`Self::let_go`] gives the ones to
    /// stop. A key that is down already must be let go first.
    pub fn hold(&mut self, chan: Id, f: &ChanFunc, key: u8, vel: f32) -> Voicing {
        let v = voice(f, key, vel);
        if v.n == 0 || !voices(f) {
            return v;
        }
        // no room to remember what it starts: it does not start
        let Some(si) = self.slot(chan).filter(|&i| self.slots[i].n < HELD) else { return Voicing::NONE };
        let clock = self.clock;
        let s = &mut self.slots[si];
        let now = v.without(|k| s.held[..s.n].iter().any(|h| h.on && h.at == clock && h.v.has(k)));
        s.held[s.n] = Held { key, v, on: true, at: clock, until: u64::MAX };
        s.n += 1;
        now
    }

    /// The keys to stop when `key`, held with [`Self::hold`] or never taken, comes up.
    pub fn let_go(&mut self, chan: Id, key: u8) -> Voicing {
        let Some(s) = self.slots.iter_mut().find(|s| s.chan == chan) else { return Voicing::one(key, 0.0) };
        let v = s.find(key).map_or(Voicing::one(key, 0.0), |j| s.take(j).v);
        let v = v.without(|k| s.sounds(k));
        if s.idle() {
            s.chan = NO_CHAN;
        }
        v
    }

    /// A live key went down on channel `idx` (`ch`), playing into `dest`. `mch`: the MIDI channel
    /// it came on. `len`: an audition's length in seconds (it ends by itself), `None` for a key
    /// that comes up with [`Self::key_up`]. Returns false when every slot is taken (the caller plays it plainly).
    #[allow(clippy::too_many_arguments)]
    pub fn key_down(
        &mut self,
        o: &mut Out,
        chans: &[ChanRt],
        idx: usize,
        dest: Dest,
        key: u8,
        vel: f32,
        len: Option<f32>,
        mch: u8,
        bps: f64,
    ) -> bool {
        let Some(ch) = chans.get(idx) else { return false };
        let f = ch.func;
        let arp = f.arp.mode != 0;
        let mut v = voice(&f, key, vel);
        if v.n == 0 {
            // outside the key range: nothing to play
            return true;
        }
        if f.mono && !arp {
            v = v.top();
        }
        let Some(si) = self.slot(ch.id) else { return false };
        let clock = self.clock;
        let s = &mut self.slots[si];
        s.dest = dest;
        let until = len.map_or(u64::MAX, |l| clock + (l.max(0.0) * o.sr) as u64);
        // the same key again replaces its entry; a full slot drops its oldest key
        let on = len.is_none() && !f.mono && !arp;
        if let Some(j) = s.find(key) {
            // what it sounded and does not start again ends
            let old = s.take(j);
            if old.on {
                for &(k, _) in old.v.without(|k| (on && v.has(k)) || s.sounds(k)).as_slice() {
                    o.voices.taps.push_off(s.dest, 0, k);
                    release(o, chans, ch, k);
                }
            }
        }
        if s.n == HELD {
            let old = s.take(0);
            // its own key-up still ends a plain note; a moved key or a chord would be lost
            if old.on && (old.v.n != 1 || !old.v.has(old.key)) {
                for &(k, _) in old.v.without(|k| s.sounds(k)).as_slice() {
                    o.voices.taps.push_off(s.dest, 0, k);
                    release(o, chans, ch, k);
                }
            }
        }
        let was_empty = s.n == 0;
        // a key another key of this moment already starts is not started twice
        let start = v.without(|k| s.held[..s.n].iter().any(|h| h.on && h.at == clock && h.v.has(k)));
        s.held[s.n] = Held { key, v, on, at: clock, until };
        s.n += 1;
        if arp {
            if was_empty {
                s.step_i = 0;
                s.next = f64::NAN;
            }
            return true;
        }
        let echo_step = (step_beats(f.echo.rate) / bps.max(1e-12)) as u32;
        let known = len.map_or(0, |l| ((l * o.sr) as u32).max(1));
        if let Some(l) = len {
            // an audition: a note of known length (mono stops what sounds, see `play`); the
            // live key that sounded is let go too, or its note would ring on unowned
            if f.mono {
                if let Some(v) = s.voice.take() {
                    release(o, chans, ch, v);
                }
            }
            for &(k, x) in v.as_slice() {
                crate::rt::play(o.voices, o.synths, o.plugs, ch, idx, dest, 0, NoteEnd::Release(l), k, x, 1.0, 0.0, 0.0, 0, o.sr);
            }
            s.voice = None;
            s.sounding = None;
        } else if let (true, Some((key, vel))) = (f.mono, v.first()) {
            let legato = s.voice.is_some() && s.sounding.is_some();
            if legato && f.glide > 0.0 && can_glide(ch.kind) {
                // the sounding note glides to the new key instead of starting again
                let samples = (f.glide / 1000.0 * o.sr) as u32;
                match ch.kind {
                    VoiceKind::Synth => {
                        if let Some(x) = o.synths.get(ch.id) {
                            x.slide(0, key, samples);
                        }
                    }
                    _ => o.voices.slide(ch.id, 0, key, samples),
                }
                s.sounding = Some(key);
            } else {
                if let Some(v) = s.voice.take() {
                    release(o, chans, ch, v);
                }
                o.voices.cut_chan(ch.id, 0);
                key_on(o, ch, idx, dest, key, vel, mch);
                s.voice = Some(key);
                s.sounding = Some(key);
            }
        } else {
            for &(k, x) in start.as_slice() {
                key_on(o, ch, idx, dest, k, x, mch);
            }
        }
        if f.echo.on {
            for &(ek, ev) in start.as_slice() {
                let mut v = ev;
                for k in 1..=f.echo.times.clamp(1, 8) as u64 {
                    v *= f.echo.fade.clamp(0.0, 1.0);
                    if v < AUDIBLE {
                        break;
                    }
                    let at = clock + k * echo_step as u64;
                    s.push_echo(EchoEv { at, key: ek, vel: v, len: known, step: echo_step, src: (key, clock) });
                }
            }
        }
        true
    }

    /// A live key came up on channel `ch` (one [`Self::owns`]).
    pub fn key_up(&mut self, o: &mut Out, chans: &[ChanRt], chan: Id, key: u8) {
        let Some(si) = self.slots.iter().position(|s| s.chan == chan) else { return };
        let clock = self.clock;
        let s = &mut self.slots[si];
        let Some(j) = s.find(key) else {
            // another held key's chord sounds it: that key's end is not this one's
            if s.sounds(key) {
                return;
            }
            // a key this slot never took (played while the functions were off, its echoes still
            // pending) or pushed out of a full `held`: its voice sounds all the same, release it
            o.voices.taps.push_off(s.dest, 0, key);
            o.voices.note_off(chans, chan, key);
            o.synths.key_up(chan, key);
            o.plugs.key_up(chan, key);
            return;
        };
        let h = s.take(j);
        // what it alone still sounds
        let ends = h.v.without(|k| s.sounds(k));
        for &(k, _) in ends.as_slice() {
            o.voices.taps.push_off(s.dest, 0, k);
        }
        // its echoes now know their length
        for e in s.echoes[..s.ne].iter_mut().filter(|e| e.src == (key, h.at) && e.len == 0) {
            e.len = (clock.saturating_sub(h.at) as u32).max(1);
        }
        let ch = chans.iter().find(|c| c.id == chan);
        match ch {
            Some(c) if h.on => {
                for &(k, _) in ends.as_slice() {
                    release(o, chans, c, k);
                }
            }
            Some(c) if c.func.arp.mode != 0 => {}
            Some(c) if (c.func.mono || s.voice.is_some()) && s.sounding.is_some() && s.sounding == h.v.first().map(|n| n.0) => {
                // the newest key still held (not an audition) takes over, as on a monosynth
                let back = s.held[..s.n].iter().rev().find(|h| h.until == u64::MAX).and_then(|h| h.v.first());
                let idx = chans.iter().position(|x| x.id == chan);
                match (back, idx) {
                    // it sounds the same key: nothing changes
                    (Some((k, _)), Some(_)) if c.func.mono && s.sounding == Some(k) => {}
                    (Some((k, _)), Some(_)) if c.func.mono && c.func.glide > 0.0 && can_glide(c.kind) && s.voice.is_some() => {
                        let samples = (c.func.glide / 1000.0 * o.sr) as u32;
                        match c.kind {
                            VoiceKind::Synth => {
                                if let Some(x) = o.synths.get(c.id) {
                                    x.slide(0, k, samples);
                                }
                            }
                            _ => o.voices.slide(c.id, 0, k, samples),
                        }
                        s.sounding = Some(k);
                    }
                    (Some((k, v)), Some(i)) if c.func.mono => {
                        if let Some(old) = s.voice.take() {
                            release(o, chans, c, old);
                        }
                        key_on(o, c, i, s.dest, k, v, 0);
                        s.voice = Some(k);
                        s.sounding = Some(k);
                    }
                    _ => {
                        if let Some(v) = s.voice.take() {
                            release(o, chans, c, v);
                        }
                        s.sounding = None;
                    }
                }
            }
            _ => {}
        }
        if s.n == 0 {
            s.step_i = 0;
            s.next = f64::NAN;
        }
        if s.idle() {
            s.chan = NO_CHAN;
        }
    }

    /// Every live key let go and every pending echo dropped (panic, device gone).
    pub fn all_off(&mut self) {
        for s in self.slots.iter_mut() {
            *s = Slot { rng: s.rng, ..Slot::empty() };
        }
    }

    /// The transport started or jumped: the instruments dropped what sounded, so no live note
    /// is sounding to glide from any more.
    pub fn voices_gone(&mut self) {
        for s in self.slots.iter_mut() {
            s.voice = None;
            s.sounding = None;
            if s.idle() {
                s.chan = NO_CHAN;
            }
        }
    }

    /// One block of `n` samples: arpeggio steps and echoes due in it. `beat`: the live clock at
    /// the block start in beats (the song or pattern position while playing; a free-running
    /// count while stopped), `bps` beats per sample, `grid`: steps lock to the clock's multiples
    /// of the rate (playing), else they count from the first key. `wrap`: where the clock jumps
    /// back inside or after this block, `(start, end)`, when it plays round and round.
    pub fn run(&mut self, o: &mut Out, chans: &[ChanRt], n: usize, live: LiveClock, parts: &crate::part::Parts) {
        let LiveClock { beat, bps, grid, wrap } = live;
        let clock = self.clock;
        let end = clock + n as u64;
        for si in 0..self.slots.len() {
            if self.slots[si].chan == NO_CHAN {
                continue;
            }
            let Some(idx) = chans.iter().position(|c| c.id == self.slots[si].chan) else {
                self.slots[si] = Slot { rng: self.slots[si].rng, ..Slot::empty() };
                continue;
            };
            let ch = &chans[idx];
            let Some(_inside) = parts.enter(ch.id) else { continue };
            let f = ch.func;
            // auditions held by the arpeggiator end by themselves
            let mut j = 0;
            while j < self.slots[si].n {
                if self.slots[si].held[j].until < end {
                    let s = &mut self.slots[si];
                    s.held.copy_within(j + 1..s.n, j);
                    s.n -= 1;
                } else {
                    j += 1;
                }
            }
            let s = &mut self.slots[si];
            if s.n == 0 {
                s.step_i = 0;
                s.next = f64::NAN;
            }
            // its keys sound elsewhere (see `hold`): only remembered here
            if ch.midi_out.is_some() || !ch.rack.is_empty() {
                if s.idle() {
                    s.chan = NO_CHAN;
                }
                continue;
            }
            if f.arp.mode != 0 && s.n > 0 {
                let step = step_beats(f.arp.rate);
                // this pass of the loop: from beat `b0`, `at` samples into the block, up to `b1`
                let (mut b0, mut at) = (beat, 0.0);
                let mut b1 = beat + n as f64 * bps;
                let wrap = wrap.filter(|&(ls, le)| grid && le > ls && beat < le);
                let mut left = MAX_STEPS;
                // the first grid step at or after `b`, and the first one after it. The second must
                // move on from a step it is given exactly, else the loop below never ends and the
                // whole engine stops with it
                let grid_from = |b: f64| (b / step - 1e-6).ceil() * step;
                let grid_after = |b: f64| ((b / step + 1e-6).floor() + 1.0) * step;
                if s.next.is_nan() {
                    s.next = beat;
                } else if beat < s.seen || s.next < beat - 1e-9 || s.next > beat + step + 1e-9 {
                    // the clock jumped (a loop, a start, a stop): back in step with it. Going back
                    // counts by itself: a loop shorter than a step never reaches the next one
                    s.next = if grid { grid_from(beat) } else { beat };
                }
                s.seen = beat;
                let gate_s = (f.arp.gate.clamp(0.05, 1.0) as f64 * step / bps / o.sr as f64) as f32;
                while left > 0 {
                    left -= 1;
                    let pass_end = wrap.map_or(b1, |(_, le)| b1.min(le));
                    if s.next.is_nan() || s.next >= pass_end {
                        // the loop ends inside this block: on from its start, where a step may be due
                        match wrap.filter(|&(_, le)| b1 > le) {
                            Some((ls, le)) => {
                                at += (le - b0) / bps;
                                b1 = ls + (b1 - le);
                                b0 = ls;
                                s.next = grid_from(ls);
                                s.seen = ls;
                                continue;
                            }
                            None => break,
                        }
                    }
                    let delay = ((at + (s.next - b0) / bps).max(0.0) as u32).min(n as u32 - 1);
                    // the held keys, lowest first, over the octaves of the range
                    let mut seq = [(0u8, 0f32); HELD * VOICES * 4];
                    let mut m = 0;
                    let mut keys = [(0u8, 0f32); HELD * VOICES];
                    let mut kn = 0;
                    for h in &s.held[..s.n] {
                        for &(k, v) in h.v.as_slice() {
                            // a key two held keys sound is one step, at the first one's velocity
                            if !keys[..kn].iter().any(|x| x.0 == k) {
                                keys[kn] = (k, v);
                                kn += 1;
                            }
                        }
                    }
                    keys[..kn].sort_unstable_by_key(|k| k.0);
                    for oct in 0..f.arp.range.clamp(1, 4) as u16 {
                        for &(k, v) in &keys[..kn] {
                            if k as u16 + 12 * oct <= 127 {
                                seq[m] = ((k as u16 + 12 * oct) as u8, v);
                                m += 1;
                            }
                        }
                    }
                    let rng = &mut s.rng;
                    if let Some(p) = pick(f.arp.mode, m, s.step_i, || {
                        *rng = splitmix(*rng);
                        *rng
                    }) {
                        let (key, vel) = seq[p];
                        if f.mono {
                            if let Some(v) = s.voice.take() {
                                release(o, chans, ch, v);
                            }
                            s.sounding = None;
                        }
                        crate::rt::play(
                            o.voices,
                            o.synths,
                            o.plugs,
                            ch,
                            idx,
                            s.dest,
                            delay,
                            NoteEnd::Release(gate_s),
                            key,
                            vel,
                            1.0,
                            0.0,
                            0.0,
                            0,
                            o.sr,
                        );
                        if f.echo.on {
                            let d = (step_beats(f.echo.rate) / bps) as u64;
                            let mut v = vel;
                            for k in 1..=f.echo.times.clamp(1, 8) as u64 {
                                v *= f.echo.fade.clamp(0.0, 1.0);
                                if v < AUDIBLE {
                                    break;
                                }
                                let len = ((gate_s * o.sr) as u32).max(1);
                                s.push_echo(EchoEv {
                                    at: clock + delay as u64 + k * d,
                                    key,
                                    vel: v,
                                    len,
                                    step: d as u32,
                                    src: (key, u64::MAX),
                                });
                            }
                        }
                    }
                    s.step_i += 1;
                    s.next = if grid { grid_after(s.next) } else { s.next + step };
                }
            }
            // echoes due in this block
            let mut k = 0;
            while k < s.ne {
                let e = s.echoes[k];
                if e.at >= end {
                    k += 1;
                    continue;
                }
                let delay = e.at.saturating_sub(clock) as u32;
                let len = if e.len > 0 { e.len } else { e.step.max(1) };
                if f.mono {
                    if let Some(v) = s.voice.take() {
                        release(o, chans, ch, v);
                    }
                    s.sounding = None;
                }
                crate::rt::play(
                    o.voices,
                    o.synths,
                    o.plugs,
                    ch,
                    idx,
                    s.dest,
                    delay,
                    NoteEnd::Release(len as f32 / o.sr),
                    e.key,
                    e.vel,
                    1.0,
                    0.0,
                    0.0,
                    0,
                    o.sr,
                );
                s.ne -= 1;
                s.echoes[k] = s.echoes[s.ne];
            }
            if s.idle() {
                s.chan = NO_CHAN;
            }
        }
        self.clock = end;
    }
}

/// Starts a live note the way a plain live key does.
fn key_on(o: &mut Out, ch: &ChanRt, idx: usize, dest: Dest, key: u8, vel: f32, mch: u8) {
    o.voices.taps.push(dest, 0, key, vel);
    match ch.kind {
        VoiceKind::Synth => {
            if let Some(s) = o.synths.get(ch.id) {
                s.key_down(key, vel, dest);
            }
        }
        VoiceKind::Plugin => {
            if let Some(s) = o.plugs.get(ch.id) {
                s.key_down_on(key, vel, dest, mch);
            }
        }
        _ => {
            o.voices.note_on(ch, idx, dest, key, vel);
        }
    }
}

/// Lets go of the live note labelled `key` on channel `ch`.
fn release(o: &mut Out, chans: &[ChanRt], ch: &ChanRt, key: u8) {
    o.voices.note_off(chans, ch.id, key);
    o.synths.key_up(ch.id, key);
    o.plugs.key_up(ch.id, key);
}
