//! A channel's "Miscellaneous functions" (FL Studio's Channel settings): key range, mono with
//! glide, the arpeggiator, note echo and swing, for every kind of channel.
//!
//! Pattern notes are transformed when the timeline is built ([`apply`]), off the audio thread:
//! the song, the pattern loop and every offline render play the same, deterministic notes.
//! Live notes (MIDI keys, the typing piano, auditions) go through [`Live`] on the audio thread,
//! which keeps its held keys and pending echoes in fixed-size slots (no allocation).
//!
//! Semantics, in the order they apply:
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

use crate::model::{ChanFunc, Id, RATE_BEATS};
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

/// Whether a channel of this kind can glide a sounding note to a new pitch.
pub fn can_glide(kind: VoiceKind) -> bool {
    matches!(kind, VoiceKind::Sample | VoiceKind::Keys | VoiceKind::MusicBox | VoiceKind::Resonator | VoiceKind::Synth)
}

/// Applies key range, the arpeggiator, echo and mono to one pattern's notes (swing is applied
/// before, on the grid). `funcs[i]`: the functions of channel `i`; `glides[i]`: whether channel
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
pub const LIVE_SLOTS: usize = 16;
/// Keys held on one such channel at once (more drop the oldest).
pub const HELD: usize = 16;
/// Pending echo repeats of one channel.
pub const ECHOES: usize = 128;

const NO_CHAN: Id = Id::MAX;

#[derive(Clone, Copy)]
struct Held {
    key: u8,
    vel: f32,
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
        let h = Held { key: 0, vel: 0.0, at: 0, until: u64::MAX };
        let e = EchoEv { at: 0, key: 0, vel: 0.0, len: 0, step: 0, src: (0, 0) };
        Self {
            chan: NO_CHAN,
            dest: Dest::Insert(0),
            held: [h; HELD],
            n: 0,
            step_i: 0,
            next: f64::NAN,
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

impl Default for Live {
    fn default() -> Self {
        Self { slots: (0..LIVE_SLOTS).map(|_| Slot::empty()).collect(), clock: 0 }
    }
}

/// Whether a channel's live notes go through [`Live`] (else they play as they come).
pub fn follows(f: &ChanFunc) -> bool {
    f.mono || f.arp.mode != 0 || f.echo.on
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

    /// A live key went down on channel `idx` (`ch`), playing into `dest`. `len`: an audition's
    /// length in seconds (it ends by itself), `None` for a key that comes up with
    /// [`Self::key_up`]. Returns false when every slot is taken (the caller plays it plainly).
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
        bps: f64,
    ) -> bool {
        let Some(ch) = chans.get(idx) else { return false };
        let Some(si) = self.slot(ch.id) else { return false };
        let clock = self.clock;
        let f = ch.func;
        let s = &mut self.slots[si];
        s.dest = dest;
        let until = len.map_or(u64::MAX, |l| clock + (l.max(0.0) * o.sr) as u64);
        // the same key again replaces its entry; a full slot drops its oldest key
        if let Some(j) = s.held[..s.n].iter().position(|h| h.key == key) {
            s.held.copy_within(j + 1..s.n, j);
            s.n -= 1;
        }
        if s.n == HELD {
            s.held.copy_within(1..HELD, 0);
            s.n -= 1;
        }
        let was_empty = s.n == 0;
        s.held[s.n] = Held { key, vel, at: clock, until };
        s.n += 1;
        if f.arp.mode != 0 {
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
            crate::rt::play(o.voices, o.synths, o.plugs, ch, idx, dest, 0, NoteEnd::Release(l), key, vel, 1.0, 0.0, 0.0, 0, o.sr);
            s.voice = None;
            s.sounding = None;
        } else if f.mono {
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
                key_on(o, ch, idx, dest, key, vel);
                s.voice = Some(key);
                s.sounding = Some(key);
            }
        } else {
            key_on(o, ch, idx, dest, key, vel);
        }
        if f.echo.on {
            let mut v = vel;
            for k in 1..=f.echo.times.clamp(1, 8) as u64 {
                v *= f.echo.fade.clamp(0.0, 1.0);
                if v < AUDIBLE {
                    break;
                }
                s.push_echo(EchoEv { at: clock + k * echo_step as u64, key, vel: v, len: known, step: echo_step, src: (key, clock) });
            }
        }
        true
    }

    /// A live key came up on channel `ch` (one [`Self::owns`]).
    pub fn key_up(&mut self, o: &mut Out, chans: &[ChanRt], chan: Id, key: u8) {
        let Some(si) = self.slots.iter().position(|s| s.chan == chan) else { return };
        let clock = self.clock;
        let s = &mut self.slots[si];
        let Some(j) = s.held[..s.n].iter().position(|h| h.key == key) else {
            // a key this slot never took (played while the functions were off, its echoes still
            // pending) or pushed out of a full `held`: its voice sounds all the same, release it
            o.voices.note_off(chans, chan, key);
            o.synths.key_up(chan, key);
            o.plugs.key_up(chan, key);
            return;
        };
        let h = s.held[j];
        s.held.copy_within(j + 1..s.n, j);
        s.n -= 1;
        // its echoes now know their length
        for e in s.echoes[..s.ne].iter_mut().filter(|e| e.src == (key, h.at) && e.len == 0) {
            e.len = (clock.saturating_sub(h.at) as u32).max(1);
        }
        let ch = chans.iter().find(|c| c.id == chan);
        match ch {
            Some(c) if c.func.arp.mode != 0 => {}
            Some(c) if c.func.mono || s.voice.is_some() => {
                if s.sounding == Some(key) {
                    // the newest key still held (not an audition) takes over, as on a monosynth
                    let back = s.held[..s.n].iter().rev().find(|h| h.until == u64::MAX).map(|h| (h.key, h.vel));
                    let idx = chans.iter().position(|x| x.id == chan);
                    match (back, idx) {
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
                            key_on(o, c, i, s.dest, k, v);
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
            }
            Some(c) if h.until == u64::MAX => release(o, chans, c, key),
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
    /// of the rate (playing), else they count from the first key.
    pub fn run(&mut self, o: &mut Out, chans: &[ChanRt], n: usize, beat: f64, bps: f64, grid: bool) {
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
            if f.arp.mode != 0 && s.n > 0 {
                let step = step_beats(f.arp.rate);
                let b1 = beat + n as f64 * bps;
                let next_grid = |b: f64| ((b / step - 1e-9).floor() + 1.0) * step;
                if s.next.is_nan() {
                    s.next = beat;
                } else if s.next < beat - 1e-9 || s.next > beat + step + 1e-9 {
                    // the clock jumped (a loop, a start, a stop): back in step with it
                    s.next = if grid { next_grid(beat - 1e-9) } else { beat };
                }
                let gate_s = (f.arp.gate.clamp(0.05, 1.0) as f64 * step / bps / o.sr as f64) as f32;
                while s.next < b1 {
                    let delay = (((s.next - beat) / bps).max(0.0) as u32).min(n as u32 - 1);
                    // the held keys, lowest first, over the octaves of the range
                    let mut seq = [(0u8, 0f32); HELD * 4];
                    let mut m = 0;
                    let mut keys = [(0u8, 0f32); HELD];
                    for (k, h) in keys.iter_mut().zip(&s.held[..s.n]) {
                        *k = (h.key, h.vel);
                    }
                    keys[..s.n].sort_unstable_by_key(|k| k.0);
                    for oct in 0..f.arp.range.clamp(1, 4) as u16 {
                        for &(k, v) in &keys[..s.n] {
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
                    s.next = if grid { next_grid(s.next) } else { s.next + step };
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
fn key_on(o: &mut Out, ch: &ChanRt, idx: usize, dest: Dest, key: u8, vel: f32) {
    o.voices.taps.push(dest, 0, key, vel);
    match ch.kind {
        VoiceKind::Synth => {
            if let Some(s) = o.synths.get(ch.id) {
                s.key_down(key, vel, dest);
            }
        }
        VoiceKind::Plugin => {
            if let Some(s) = o.plugs.get(ch.id) {
                s.key_down(key, vel, dest);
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
