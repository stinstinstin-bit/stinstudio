//! The built-in polyphonic synthesizer of Channel Rack channels of kind `synth`.
//!
//! One [`SynthInst`] per synth channel lives on the audio thread (in the [`SynthBank`]), made
//! off the audio thread by the engine and handed over through the command ring. Per instance:
//! 16 voices (plus 4 slots where stolen voices fade out), sample-accurate note events, two
//! global LFOs, then the global effects (drive, chorus, ping-pong delay, reverb), the
//! output trim and, for polyphonic patches, the chord headroom ([`POLY_HEADROOM`]). Voice signal flow:
//!
//! ```text
//! osc 1 ─┐ (wavetable, unison ≤ 7, detune, width)
//! osc 2 ─┤
//! sub ───┼─ drive (tanh, 2× oversampled) ─ filter (LP12/LP24/BP/HP/notch) ─ amp env × vel ─ pan
//! noise ─┘                                   Clean SVF, or Ladder / Cascade / Bite at 2×
//! ```
//!
//! Analog character: each voice slot is a *voice card* with fixed small offsets (tune, cutoff,
//! envelope times, shape, glide: Variance), notes rotate through the cards, and Drift moves
//! every voice's pitch and cutoff slowly at random. The summed voices pass a 12 dB high-pass
//! (off at its 20 Hz minimum) before the effects.
//!
//! Real time: nothing here allocates, locks or does I/O once built; the wavetables are
//! generated once (see [`tables::bank`]) when the first instance is made.

pub mod analog;
pub mod fx;
pub mod hybrid;
pub mod lab;
pub mod params;
pub mod presets;
pub mod tables;
pub mod textures;
pub mod voice;

use std::f32::consts::TAU;

use serde::Serialize;

use crate::keys::KeysBank;
use crate::model::Id;
use crate::rt::{ChanRt, InsertRt};
use crate::synth::{pan_gains, Dest};
use params::{ix, SYNC_BEATS};
pub use params::{Patch, COUNT, PARAMS};
use voice::{EnvCoef, Svf, SvfCoef, Voice, CARD};

/// A Hybrid's Envelope knob (−100..100 %) as a factor on attack and release times: ×¼..×4.
pub fn env_scale(p: &Patch) -> f32 {
    (p[ix::HY_ENV] * 0.02).exp2()
}

/// Voices that can sound at once.
pub const POLY: usize = 16;
/// Extra slots where stolen voices fade out (so a steal never clicks).
const FADES: usize = 4;
/// Control-rate chunk: modulation of everything but the per-sample paths is updated this often.
pub const CHUNK: usize = 32;
const MAX_EVENTS: usize = 1024;
/// Synth channels the audio thread can hold.
pub const MAX_SYNTHS: usize = 64;
/// The largest block a synth instance renders into its own buffer (an Rt's `max_block` is at
/// most this); larger blocks fall back to rendering one instance after another.
const OUT_CAP: usize = 8192;
/// Steal fade time.
const STEAL_S: f32 = 0.004;
/// Fade when the transport restarts.
const STOP_S: f32 = 0.006;
/// Poly notes starting within this time of the first are one chord: with glide on they all
/// slide from the note before the chord, not from each other.
const CHORD_S: f32 = 0.03;
/// Output level of a polyphonic patch (−12 dB). Presets are levelled for one note; notes add
/// up, so a six-note chord of a pluck or keys patch is 8–13 dB louder than one note. This
/// headroom keeps such a chord near full scale while every note sums linearly: no limiter
/// squashing the chord (that made it pump and change tone as keys were added). Mono and legato
/// patches play one note at a time and keep their level.
pub const POLY_HEADROOM: f32 = 0.251;

fn headroom(mode: f32) -> f32 {
    if mode as u8 == 0 {
        POLY_HEADROOM
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug)]
enum Ev {
    On {
        key: u8,
        vel: f32,
        id: u32,
        live: bool,
        pan: f32,
        /// The note's detune in semitones.
        fine: f32,
    },
    Off {
        id: u32,
    },
    /// A slide note: the sounding notes glide by the distance from the highest to `key`.
    Slide {
        key: u8,
        len: u32,
    },
}

#[derive(Clone, Copy, Debug)]
struct Event {
    at: u64,
    ev: Ev,
}

impl Event {
    /// Note-offs before note-ons at the same sample (touching notes do not slide), and slide
    /// notes after the note-ons (a slide bends a note that starts with it).
    fn key(&self) -> (u64, u8) {
        let order = match self.ev {
            Ev::Off { .. } => 0,
            Ev::On { .. } => 1,
            Ev::Slide { .. } => 2,
        };
        (self.at, order)
    }
}

#[derive(Clone, Copy, Default)]
struct Lfo {
    ph: f32,
    sh: f32,
    sh_prev: f32,
    out: f32,
    rng: u32,
}

impl Lfo {
    fn next_rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    fn fill(&mut self, wave: u8, hz: f32, sr: f32, out: &mut [f32]) {
        let dt = hz / sr;
        let slew = 1.0 - (-1.0 / (0.002 * sr)).exp();
        for o in out.iter_mut() {
            let ph = self.ph;
            let v = match wave {
                0 => (TAU * ph).sin(),
                1 => {
                    if ph < 0.25 {
                        4.0 * ph
                    } else if ph < 0.75 {
                        2.0 - 4.0 * ph
                    } else {
                        4.0 * ph - 4.0
                    }
                }
                2 => 1.0 - 2.0 * ph,
                3 => {
                    if ph < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                4 => self.sh,
                _ => {
                    // Wander: smoothstep interpolation between random targets
                    let s = ph * ph * (3.0 - 2.0 * ph);
                    self.sh_prev + (self.sh - self.sh_prev) * s
                }
            };
            // steps (square, S&H) are slewed over ~2 ms so they modulate without clicks
            self.out = if wave == 3 || wave == 4 { self.out + (v - self.out) * slew } else { v };
            *o = self.out;
            self.ph += dt;
            if self.ph >= 1.0 {
                self.ph -= 1.0;
                self.sh_prev = self.sh;
                self.sh = self.next_rand();
            }
        }
    }
}

/// One synth channel's sound engine.
pub struct SynthInst {
    pub chan: Id,
    sr: f32,
    target: Patch,
    cur: Patch,
    fresh: bool,
    voices: Vec<Voice>,
    events: Vec<Event>,
    now: u64,
    next_id: u32,
    /// Live key → note id (0 = up).
    live: [u32; 128],
    sustained: Vec<u32>,
    pedal: bool,
    /// Mono/legato: keys held, oldest first (key, note id, velocity, live).
    stack: [(u8, u32, f32, bool); 16],
    nstack: usize,
    last_st: Option<f32>,
    /// Poly glide: when the current group of notes struck together (a chord) began, and the
    /// key they all glide from (the note played before the chord).
    chord_at: Option<u64>,
    chord_from: Option<f32>,
    lfo: [Lfo; 2],
    lfo_buf: [[f32; CHUNK]; 2],
    lfo_hz: [f32; 2],
    wheel: f32,
    wheel_t: f32,
    bend: f32,
    /// Where the output goes: where the latest note was played.
    pub dest: Option<Dest>,
    fx: fx::Fx,
    bl: [f32; CHUNK],
    br: [f32; CHUNK],
    rng: u32,
    /// Matrix routing as it sounds: (source, destination, amount %). A changed source or
    /// destination first fades the old routing out, then the new one in.
    mslots: [(u8, usize, f32); params::SLOTS],
    gain: (f32, f32),
    /// Output headroom as it sounds (glides when the voice mode changes, see [`POLY_HEADROOM`]).
    hr: f32,
    quiet: usize,
    idle: bool,
    age: u64,
    /// Parallel rendering (see [`SynthBank::render`]): this instance's output of the block
    /// and whether it put any out.
    out: (Vec<f32>, Vec<f32>),
    wrote: bool,
    /// Each voice slot's fixed character (see [`voice::card`]) and where the next note looks
    /// for a free slot (notes rotate through the cards, like a polyphonic analog's voices).
    cards: [[f32; CARD]; POLY],
    next_slot: usize,
    /// The high-pass after the voices, per channel.
    hp: [Svf; 2],
    /// The Tone tilt's low band (one pole per side).
    tilt: [f32; 2],
    /// Sample layer: notes started (the round robin) and which bank the sounding layers read
    /// (its address; 0 = none). A replaced bank stops them: their zones are the old bank's.
    rr: u32,
    keys_id: usize,
    arp: Arp,
}

#[derive(Clone, Copy, Default)]
struct ArpKey {
    id: u32,
    key: u8,
    vel: f32,
    live: bool,
    pan: f32,
    fine: f32,
}

/// Built-in zero-allocation arpeggiator (active when `arp_mode > 0`).
struct Arp {
    held: [ArpKey; 16],
    n: usize,
    step: usize,
    rng: u32,
    next_on: u64,
    next_off: u64,
    cur_id: u32,
}

impl Arp {
    fn new(seed: u32) -> Self {
        Self { held: [ArpKey::default(); 16], n: 0, step: 0, rng: seed | 1, next_on: 0, next_off: u64::MAX, cur_id: 0 }
    }

    fn clear(&mut self) {
        self.n = 0;
        self.step = 0;
        self.next_off = u64::MAX;
        self.cur_id = 0;
    }

    fn push(&mut self, k: ArpKey, now: u64) {
        if let Some(i) = self.held[..self.n].iter().position(|x| x.id == k.id) {
            self.held[i] = k;
            return;
        }
        if self.n == self.held.len() {
            self.held.copy_within(1.., 0);
            self.n -= 1;
        }
        let pos = self.held[..self.n].partition_point(|x| x.key <= k.key);
        self.held.copy_within(pos..self.n, pos + 1);
        self.held[pos] = k;
        self.n += 1;
        if self.n == 1 {
            self.step = 0;
            self.next_on = now;
        }
    }

    fn remove(&mut self, id: u32) {
        if let Some(i) = self.held[..self.n].iter().position(|x| x.id == id) {
            self.held.copy_within(i + 1..self.n, i);
            self.n -= 1;
        }
    }

    fn next_rand(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }
}

impl SynthInst {
    /// A new instance for channel `chan` (allocates: call off the audio thread).
    pub fn new(chan: Id, patch: Patch, sr: f32) -> Self {
        tables::bank();
        Self {
            chan,
            sr,
            target: patch,
            cur: patch,
            fresh: false,
            voices: vec![Voice::default(); POLY + FADES],
            events: Vec::with_capacity(MAX_EVENTS),
            now: 0,
            next_id: 1,
            live: [0; 128],
            sustained: Vec::with_capacity(128),
            pedal: false,
            stack: [(0, 0, 0.0, false); 16],
            nstack: 0,
            last_st: None,
            chord_at: None,
            chord_from: None,
            lfo: [
                Lfo { rng: 0x2545_F491 ^ chan as u32 | 1, ..Default::default() },
                Lfo { rng: 0x9E37_79B9 ^ chan as u32 | 1, ..Default::default() },
            ],
            lfo_buf: [[0.0; CHUNK]; 2],
            lfo_hz: [2.0, 0.5],
            wheel: 0.0,
            wheel_t: 0.0,
            bend: 0.0,
            dest: None,
            fx: fx::Fx::new(sr, CHUNK),
            bl: [0.0; CHUNK],
            br: [0.0; CHUNK],
            rng: 0x1234_5678 ^ (chan as u32).wrapping_mul(0x9E37_79B9) | 1,
            mslots: [(0, 0, 0.0); params::SLOTS],
            gain: (0.0, 0.0),
            hr: headroom(patch[ix::V_MODE]),
            quiet: 0,
            idle: true,
            age: 0,
            out: (vec![0.0; OUT_CAP], vec![0.0; OUT_CAP]),
            wrote: false,
            cards: std::array::from_fn(|i| voice::card(0xC0FF_EE00 ^ (chan as u32).wrapping_mul(0x85EB_CA6B), i)),
            next_slot: 0,
            hp: [Svf::default(); 2],
            tilt: [0.0; 2],
            rr: 0,
            keys_id: 0,
            arp: Arp::new(0xA1B2_C3D4 ^ (chan as u32).wrapping_mul(0x9E37_79B9)),
        }
    }

    pub fn patch(&self) -> &Patch {
        &self.target
    }

    /// New parameter values. Continuous ones glide over ~12 ms on sounding notes; discrete
    /// ones (waves, filter type, unison count) apply to notes started from now on.
    pub fn set_patch(&mut self, p: &Patch) {
        self.target = *p;
        if !self.voices.iter().any(|v| v.on) {
            self.fresh = false;
        }
    }

    /// One parameter (automation): glides like an edit when it is a continuous one.
    pub fn set_param(&mut self, idx: usize, v: f32) {
        if let Some(t) = self.target.get_mut(idx) {
            *t = v;
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.on).count()
    }

    fn new_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn push(&mut self, e: Event) -> bool {
        if self.events.len() >= self.events.capacity() {
            return false;
        }
        let k = e.key();
        let at = self.events.partition_point(|x| x.key() <= k);
        self.events.insert(at, e);
        true
    }

    /// A sequenced note: starts `delay` samples from now, lasts `len` samples.
    pub fn note(&mut self, delay: u32, len: u32, key: u8, vel: f32, dest: Dest) {
        self.note_pan(delay, len, key, vel, dest, 0.0);
    }

    /// [`Self::note`] with the note's own pan (-1 = left .. 1 = right), added to the patch's.
    pub fn note_pan(&mut self, delay: u32, len: u32, key: u8, vel: f32, dest: Dest, pan: f32) {
        self.note_fine(delay, len, key, vel, dest, pan, 0.0);
    }

    /// [`Self::note_pan`] with the note's fine pitch: `fine` cents off its key for its whole
    /// life (bend, glide, slides and pitch modulation go on top).
    #[allow(clippy::too_many_arguments)]
    pub fn note_fine(&mut self, delay: u32, len: u32, key: u8, vel: f32, dest: Dest, pan: f32, fine: f32) {
        if self.events.len() + 2 > self.events.capacity() {
            return;
        }
        let id = self.new_id();
        let at = self.now + delay as u64;
        self.dest = Some(dest);
        let fine = if fine.is_finite() { fine.clamp(-1200.0, 1200.0) * 0.01 } else { 0.0 };
        self.push(Event { at, ev: Ev::On { key, vel, id, live: false, pan, fine } });
        self.push(Event { at: at + len.max(1) as u64, ev: Ev::Off { id } });
    }

    /// A slide note `delay` samples from now (see [`crate::model::Note::slide`]): the notes
    /// sounding then glide by the distance from the highest of them to `key` over `len` samples.
    pub fn slide(&mut self, delay: u32, key: u8, len: u32) {
        self.push(Event { at: self.now + delay as u64, ev: Ev::Slide { key, len } });
    }

    fn slide_now(&mut self, key: u8, len: u32) {
        let sounding = |v: &Voice| v.on && v.fade_step == 0.0 && !v.released();
        let Some(top) = self.voices[..POLY].iter().filter(|v| sounding(v)).map(|v| v.goal()).max_by(f32::total_cmp) else {
            return;
        };
        let by = key as f32 - top;
        for v in self.voices[..POLY].iter_mut().filter(|v| sounding(v)) {
            v.slide_by(by, len as f32);
        }
        self.last_st = Some(key as f32);
    }

    /// A live key went down; it sounds until [`Self::key_up`] (and the pedal).
    pub fn key_down(&mut self, key: u8, vel: f32, dest: Dest) {
        let k = key as usize & 127;
        if self.events.len() + 2 > self.events.capacity() {
            return;
        }
        if self.live[k] != 0 {
            let old = self.live[k];
            self.push(Event { at: self.now, ev: Ev::Off { id: old } });
        }
        let id = self.new_id();
        self.live[k] = id;
        self.dest = Some(dest);
        self.push(Event { at: self.now, ev: Ev::On { key, vel, id, live: true, pan: 0.0, fine: 0.0 } });
    }

    pub fn key_up(&mut self, key: u8) {
        let k = key as usize & 127;
        let id = std::mem::take(&mut self.live[k]);
        if id == 0 {
            return;
        }
        if self.pedal && self.sustained.len() < self.sustained.capacity() {
            self.sustained.push(id);
        } else {
            self.push(Event { at: self.now, ev: Ev::Off { id } });
        }
    }

    pub fn sustain(&mut self, down: bool) {
        self.pedal = down;
        if !down {
            while let Some(id) = self.sustained.pop() {
                self.push(Event { at: self.now, ev: Ev::Off { id } });
            }
        }
    }

    pub fn set_bend(&mut self, st: f32) {
        self.bend = st;
    }

    pub fn set_wheel(&mut self, v: f32) {
        self.wheel_t = v.clamp(0.0, 1.0);
    }

    /// Releases every live note and the pedal.
    pub fn all_notes_off(&mut self) {
        self.pedal = false;
        self.bend = 0.0;
        for k in 0..128 {
            let id = std::mem::take(&mut self.live[k]);
            if id != 0 {
                self.push(Event { at: self.now, ev: Ev::Off { id } });
            }
        }
        while let Some(id) = self.sustained.pop() {
            self.push(Event { at: self.now, ev: Ev::Off { id } });
        }
    }

    /// Transport restart: pending notes are dropped and everything sounding fades out fast.
    pub fn stop_all(&mut self) {
        self.events.clear();
        self.nstack = 0;
        self.arp.clear();
        self.live = [0; 128];
        self.sustained.clear();
        self.pedal = false;
        let step = 1.0 / (STOP_S * self.sr);
        for v in self.voices.iter_mut().filter(|v| v.on && v.fade_step == 0.0) {
            v.fade_step = step;
        }
    }

    /// Panic (a second Stop): no voice and no tail of the built-in effects is heard any more.
    /// The engine ramps its output away, so cutting here does not click.
    pub fn silence(&mut self) {
        self.stop_all();
        for v in self.voices.iter_mut() {
            v.on = false;
        }
        self.fx.reset();
    }

    fn glide_samples(&self) -> f32 {
        self.cur[ix::V_GLIDE] * 0.001 * self.sr
    }

    fn seed(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }

    /// Starts the sample layer of the note just started in voice `slot`: the recordings the
    /// bank plays for its key and velocity (the loudest [`voice::LAYERS`] of them). The
    /// velocity picks the recording; its level comes from the voice's own velocity curve, like the
    /// oscillators'. A keyswitch key, or no bank, leaves the oscillators alone.
    fn start_layers(&mut self, slot: usize, key: u8, vel: f32, keys: Option<&KeysBank>) {
        let Some(bank) = keys else { return };
        // a silent layer starts nothing, unless the matrix can bring it up
        let lvl_mod = self.mslots.iter().any(|s| s.0 != 0 && s.1 == voice::dst::LAYER_LEVEL && s.2 > 0.0);
        if (self.cur[ix::SMP_LEVEL] <= 0.0 && !lvl_mod) || bank.is_switch(key) {
            return;
        }
        self.rr = self.rr.wrapping_add(1);
        let rand = (self.rr.wrapping_mul(0x9E37_79B9) >> 8) as f32 / (1u32 << 24) as f32;
        let mut hits: [Option<crate::keys::Hit>; voice::LAYERS] = [None; voice::LAYERS];
        bank.pick(crate::sfz::Trigger::Attack, key, vel, self.rr, rand, None, 0.0, 0.0, |h| {
            let mut h = Some(h);
            for slot in hits.iter_mut() {
                if slot.is_none_or(|s| h.is_some_and(|n| n.gain > s.gain)) {
                    std::mem::swap(slot, &mut h);
                }
            }
        });
        let (start, sr) = (self.cur[ix::SMP_START] as f64 * 0.001, self.sr as f64);
        let v = &mut self.voices[slot];
        for (i, h) in hits.iter().flatten().enumerate() {
            let Some(z) = bank.zone(h.zone) else { continue };
            let pcm = bank.pcm(z);
            let pos = (z.offset + start * pcm.sr as f64).min(z.end);
            let ratio = pcm.sr as f64 / sr;
            v.set_layer(i, h.zone, pos, ratio * 2f64.powf(h.semis as f64 / 12.0), ratio, h.gain, h.pan);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn note_start(&mut self, key: u8, vel: f32, id: u32, live: bool, pan: f32, fine: f32, keys: Option<&KeysBank>) {
        if !self.fresh {
            self.cur = self.target;
            self.fresh = true;
        }
        self.idle = false;
        self.quiet = 0;
        self.age += 1;
        let glide = self.glide_samples();
        let mode = self.cur[ix::V_MODE] as u8;
        let seed = self.seed();
        let p = self.cur;
        if mode == 0 {
            if self.chord_at.is_none_or(|t| self.now.saturating_sub(t) > (CHORD_S * self.sr) as u64) {
                self.chord_at = Some(self.now);
                self.chord_from = self.last_st;
            }
            let from = if glide >= 1.0 { self.chord_from } else { None };
            let slot = self.free_slot();
            let card = self.cards[slot];
            self.voices[slot].start(&p, &card, id, key, vel, live, self.age, seed, from, glide);
            self.voices[slot].npan = pan;
            self.voices[slot].fine = fine;
            self.start_layers(slot, key, vel, keys);
        } else {
            // mono / legato: one voice, a stack of held keys (last note wins)
            if let Some(i) = self.stack[..self.nstack].iter().position(|s| s.1 == id) {
                self.stack.copy_within(i + 1..self.nstack, i);
                self.nstack -= 1;
            }
            if self.nstack == self.stack.len() {
                self.stack.copy_within(1.., 0);
                self.nstack -= 1;
            }
            self.stack[self.nstack] = (key, id, vel, live);
            self.nstack += 1;
            let v = &mut self.voices[0];
            let held = v.on && v.fade_step == 0.0 && !v.released();
            if held && mode == 2 {
                // legato: no retrigger, slide to the new key
                v.note = id;
                v.retarget(key, glide);
            } else {
                // a new note on the mono voice: the old one fades out in a spare slot while
                // the new one starts (from phase 0) and fades in, its envelopes continuing
                // from the old levels (retrigger from the current level)
                let (sounding, amp, menv, st) = (v.on && v.fade_step == 0.0, v.amp.v, v.menv.v, v.st);
                if v.on {
                    let f = self.fade_slot();
                    self.voices[f] = self.voices[0].clone();
                    if self.voices[f].fade_step == 0.0 {
                        self.voices[f].fade_step = 1.0 / (STEAL_S * self.sr);
                    }
                }
                let from = if glide >= 1.0 && mode == 1 {
                    if sounding {
                        Some(st)
                    } else {
                        self.last_st
                    }
                } else {
                    None
                };
                let card = self.cards[0];
                self.voices[0].start(&p, &card, id, key, vel, live, self.age, seed, from, glide);
                self.voices[0].npan = pan;
                self.voices[0].fine = fine;
                self.start_layers(0, key, vel, keys);
                if sounding && amp > 0.002 {
                    self.voices[0].take_over(amp, menv, STEAL_S * self.sr);
                }
            }
        }
        self.last_st = Some(key as f32);
    }

    fn note_stop(&mut self, id: u32) {
        let mode = self.cur[ix::V_MODE] as u8;
        if mode != 0 {
            if let Some(i) = self.stack[..self.nstack].iter().position(|s| s.1 == id) {
                self.stack.copy_within(i + 1..self.nstack, i);
                self.nstack -= 1;
            }
            let glide = self.glide_samples();
            let v = &mut self.voices[0];
            if v.on && v.note == id {
                if self.nstack > 0 {
                    // back to the last key still held, without retriggering
                    let (key, nid, _, _) = self.stack[self.nstack - 1];
                    v.note = nid;
                    v.retarget(key, glide);
                    self.last_st = Some(key as f32);
                } else {
                    v.release();
                }
                return;
            }
        }
        for v in self.voices.iter_mut().filter(|v| v.on && v.note == id) {
            v.release();
        }
    }

    /// A free voice slot, stealing (with a short fade) when all 16 sound: the oldest released
    /// voice first, else the oldest one. Free slots are taken in turn from after the last one
    /// used, so repeated notes move through the voice cards.
    fn free_slot(&mut self) -> usize {
        if let Some(i) = (0..POLY).map(|j| (self.next_slot + j) % POLY).find(|&i| !self.voices[i].on) {
            self.next_slot = (i + 1) % POLY;
            return i;
        }
        let pick = (0..POLY)
            .filter(|&i| self.voices[i].released())
            .min_by_key(|&i| self.voices[i].age)
            .or_else(|| (0..POLY).min_by_key(|&i| self.voices[i].age))
            .unwrap_or(0);
        let f = self.fade_slot();
        self.voices[f] = self.voices[pick].clone();
        let step = 1.0 / (STEAL_S * self.sr);
        let fv = &mut self.voices[f];
        if fv.fade_step == 0.0 {
            fv.fade_step = step;
        }
        self.voices[pick].on = false;
        pick
    }

    fn fade_slot(&self) -> usize {
        (POLY..POLY + FADES)
            .find(|&i| !self.voices[i].on)
            .unwrap_or_else(|| (POLY..POLY + FADES).min_by(|&a, &b| self.voices[a].fade.total_cmp(&self.voices[b].fade)).unwrap_or(POLY))
    }

    fn apply_due(&mut self, keys: Option<&KeysBank>) {
        let arp_mode = self.target[ix::ARP_MODE] as u8;
        let arp_on = arp_mode > 0;
        // Sparkle (mode 5) is a harmonic overtone layer: played chords/notes sound normally
        // while soft stereo upper harmonics (+12/+19/+24) twinkle delicately above them.
        let sparkle_layer = arp_mode == 5;
        while let Some(e) = self.events.first().copied() {
            if e.at > self.now {
                break;
            }
            self.events.remove(0);
            match e.ev {
                Ev::On { key, vel, id, live, pan, fine } => {
                    if !arp_on || sparkle_layer {
                        self.note_start(key, vel, id, live, pan, fine, keys);
                    }
                    if arp_on {
                        let was_empty = self.arp.n == 0;
                        self.arp.push(ArpKey { id, key, vel, live, pan, fine }, self.now);
                        if sparkle_layer && was_empty {
                            // Let the chord's natural attack speak first before the first harmonic shimmer grain
                            self.arp.next_on = self.now + (0.08 * self.sr) as u64;
                        }
                        self.idle = false;
                        self.quiet = 0;
                    }
                }
                Ev::Off { id } => {
                    if arp_on || self.arp.n > 0 {
                        self.arp.remove(id);
                        if self.arp.n == 0 && self.arp.cur_id != 0 {
                            let cid = self.arp.cur_id;
                            self.arp.cur_id = 0;
                            self.arp.next_off = u64::MAX;
                            self.note_stop(cid);
                        }
                    }
                    self.note_stop(id);
                }
                Ev::Slide { key, len } => self.slide_now(key, len),
            }
        }
    }

    /// Sample-accurate built-in arpeggiator step engine.
    fn tick_arp(&mut self, bpm: f64, keys: Option<&KeysBank>) {
        let mode = self.target[ix::ARP_MODE] as u8;
        if mode == 0 {
            if self.arp.cur_id != 0 {
                let cid = self.arp.cur_id;
                self.arp.clear();
                self.note_stop(cid);
            } else if self.arp.n > 0 {
                self.arp.clear();
            }
            return;
        }
        if self.arp.cur_id != 0 && self.now >= self.arp.next_off {
            let cid = self.arp.cur_id;
            self.arp.cur_id = 0;
            self.arp.next_off = u64::MAX;
            self.note_stop(cid);
        }
        if self.arp.n == 0 || self.now < self.arp.next_on {
            return;
        }
        if self.arp.cur_id != 0 {
            let cid = self.arp.cur_id;
            self.arp.cur_id = 0;
            self.note_stop(cid);
        }
        let rate_ix = (self.target[ix::ARP_RATE] as usize).min(params::ARP_BEATS.len() - 1);
        let octs = (self.target[ix::ARP_OCT] as usize + 1).clamp(1, 3);
        let gate_pct = self.target[ix::ARP_GATE].clamp(15.0, 100.0) as f64;
        let step_len = (self.sr as f64 * 60.0 / bpm.max(20.0) * params::ARP_BEATS[rate_ix]).round().max(64.0) as u64;
        let gate_len = ((step_len as f64) * (gate_pct * 0.01)).round().clamp(32.0, step_len.saturating_sub(1).max(32) as f64) as u64;

        let n = self.arp.n;
        let total = n * octs;
        let step = self.arp.step;
        let (base, semitone_add, vel_mul, pan_add) = match mode {
            // Up
            1 => {
                let idx = step % total;
                (self.arp.held[idx % n], (idx / n) as i32 * 12, 1.0f32, 0.0f32)
            }
            // Down
            2 => {
                let idx = total - 1 - (step % total);
                (self.arp.held[idx % n], (idx / n) as i32 * 12, 1.0, 0.0)
            }
            // Up/Down
            3 => {
                let idx = if total <= 1 {
                    0
                } else {
                    let cyc = (total - 1) * 2;
                    let p = step % cyc;
                    if p < total {
                        p
                    } else {
                        cyc - p
                    }
                };
                (self.arp.held[idx % n], (idx / n) as i32 * 12, 1.0, 0.0)
            }
            // Random
            4 => {
                let idx = (self.arp.next_rand() as usize) % total;
                (self.arp.held[idx % n], (idx / n) as i32 * 12, 1.0, 0.0)
            }
            // Sparkle: subtle stereo upper-harmonic shimmer (+12/+19/+24/+31/+36) floating above the held chord
            _ => {
                const SPARKLE_1: [i32; 4] = [12, 19, 12, 7];
                const SPARKLE_2: [i32; 6] = [12, 19, 24, 19, 12, 24];
                const SPARKLE_3: [i32; 8] = [12, 19, 24, 31, 24, 19, 36, 24];
                let seq: &[i32] = match octs {
                    1 => &SPARKLE_1,
                    2 => &SPARKLE_2,
                    _ => &SPARKLE_3,
                };
                let b = self.arp.held[(self.arp.next_rand() as usize) % n];
                let add = seq[step % seq.len()];
                let vm = [0.34, 0.24, 0.30, 0.22, 0.36, 0.26][step % 6];
                let pa = [-0.58, 0.58, -0.36, 0.36][step % 4];
                (b, add, vm, pa)
            }
        };
        let key = (base.key as i32 + semitone_add).clamp(12, 115) as u8;
        let vel = (base.vel * vel_mul).clamp(0.05, 1.0);
        let pan = (base.pan + pan_add).clamp(-1.0, 1.0);
        let aid = self.new_id();
        self.note_start(key, vel, aid, base.live, pan, base.fine, keys);
        self.arp.cur_id = aid;
        self.arp.next_off = self.now + gate_len;
        self.arp.next_on = self.now + step_len;
        self.arp.step = step.wrapping_add(1);
    }

    /// Per-chunk control: parameter smoothing, LFOs.
    fn control(&mut self, m: usize, bpm: f64) {
        let sr = self.sr;
        let k_amt = 1.0 - (-(m as f32) / (0.004 * sr)).exp();
        for s in 0..params::SLOTS {
            let t = (self.target[ix::M1_SRC + 3 * s] as u8, self.target[ix::M1_DST + 3 * s] as usize, self.target[ix::M1_AMT + 3 * s]);
            let st = &mut self.mslots[s];
            if !self.fresh || st.0 == 0 || (st.0 == t.0 && st.1 == t.1) {
                if st.0 != t.0 || st.1 != t.1 {
                    *st = (t.0, t.1, if self.fresh { 0.0 } else { t.2 });
                }
                st.2 = if self.fresh { st.2 + (t.2 - st.2) * k_amt } else { t.2 };
            } else {
                st.2 -= st.2 * k_amt;
                if st.2.abs() < 0.05 {
                    *st = (t.0, t.1, 0.0);
                }
            }
        }
        if !self.fresh {
            self.cur = self.target;
            self.fresh = true;
        } else {
            let k = 1.0 - (-(m as f32) / (0.012 * sr)).exp();
            for i in 0..COUNT {
                let t = self.target[i];
                if !params::smoothed(i) {
                    self.cur[i] = t;
                } else if i == ix::FLT_CUTOFF || i == ix::FLT_HPF || i == ix::LF_CUTOFF {
                    let (a, b) = (self.cur[i].ln(), t.ln());
                    self.cur[i] = (a + (b - a) * k).exp();
                } else {
                    self.cur[i] += (t - self.cur[i]) * k;
                }
            }
        }
        self.wheel += (self.wheel_t - self.wheel) * (1.0 - (-(m as f32) / (0.01 * sr)).exp());
        for j in 0..2 {
            let base = if j == 0 { ix::L1_WAVE } else { ix::L2_WAVE };
            let sync = self.cur[base + 2] as usize;
            let hz = if sync > 0 { (bpm as f32 / 60.0) / SYNC_BEATS[sync.min(SYNC_BEATS.len() - 1)] } else { self.cur[base + 1] };
            let wave = self.cur[base] as u8;
            self.lfo_hz[j] = hz;
            self.lfo[j].fill(wave, hz, sr, &mut self.lfo_buf[j][..m]);
        }
    }

    /// Renders `n` samples. Each finished stretch is handed to `sink(offset, l, r)` (already
    /// scaled by the output gains, which glide from the previous call's).
    pub fn process(&mut self, n: usize, bpm: f64, gl: f32, gr: f32, sink: impl FnMut(usize, &[f32], &[f32])) {
        self.process_layered(n, bpm, gl, gr, None, sink);
    }

    /// [`Self::process`] with the recordings of the sample layer (a Hybrid channel): `keys` is
    /// borrowed for the call only, so the bank is never dropped here.
    pub fn process_layered(
        &mut self,
        n: usize,
        bpm: f64,
        gl: f32,
        gr: f32,
        keys: Option<&KeysBank>,
        mut sink: impl FnMut(usize, &[f32], &[f32]),
    ) {
        let id = keys.map_or(0, |k| k as *const KeysBank as usize);
        if id != self.keys_id {
            self.keys_id = id;
            self.voices.iter_mut().for_each(Voice::clear_layers);
        }
        let mut done = 0;
        while done < n {
            self.apply_due(keys);
            self.tick_arp(bpm, keys);
            let mut m = (n - done).min(CHUNK);
            if let Some(e) = self.events.first() {
                m = m.min((e.at - self.now) as usize).max(1);
            }
            if self.arp.n > 0 && self.target[ix::ARP_MODE] as u8 > 0 {
                if self.arp.next_on > self.now {
                    m = m.min((self.arp.next_on - self.now) as usize).max(1);
                }
                if self.arp.cur_id != 0 && self.arp.next_off > self.now {
                    m = m.min((self.arp.next_off - self.now) as usize).max(1);
                }
            }
            if self.idle {
                self.gain = (gl, gr);
                self.hr = headroom(self.target[ix::V_MODE]);
                self.now += m as u64;
                done += m;
                continue;
            }
            self.control(m, bpm);
            self.bl[..m].fill(0.0);
            self.br[..m].fill(0.0);
            let (slots, nslots) = voice::slots(&self.mslots);
            let c = &self.cur;
            // a Hybrid's Envelope knob: the attacks and releases of both envelopes ×¼..×4
            let es = env_scale(c);
            let ctx = voice::Ctx {
                bank: tables::bank(),
                sr: self.sr,
                p: c,
                lfo1: &self.lfo_buf[0][..m],
                lfo2: &self.lfo_buf[1][..m],
                lfo_hz: self.lfo_hz,
                wheel: self.wheel,
                bend: self.bend,
                amp: EnvCoef::new(c[ix::AMP_A] * es, c[ix::AMP_D], c[ix::AMP_S] * 0.01, c[ix::AMP_R] * es, self.sr),
                lenv: EnvCoef::new(c[ix::LA_A] * es, c[ix::LA_D], c[ix::LA_S] * 0.01, c[ix::LA_R] * es, self.sr),
                menv: EnvCoef::new(c[ix::MOD_A], c[ix::MOD_D], c[ix::MOD_S] * 0.01, c[ix::MOD_R], self.sr),
                macros: [c[ix::MACRO1] * 0.01, c[ix::MACRO2] * 0.01, c[ix::MACRO3] * 0.01, c[ix::MACRO4] * 0.01],
                slots,
                nslots,
                keys,
            };
            let mut any = false;
            for v in self.voices.iter_mut().filter(|v| v.on) {
                v.render(&ctx, &mut self.bl[..m], &mut self.br[..m]);
                any |= v.on;
            }
            let hpf = self.cur[ix::FLT_HPF];
            if hpf > params::HPF_OFF {
                let hc = SvfCoef::new((std::f32::consts::PI * hpf / self.sr).tan(), std::f32::consts::SQRT_2);
                let [h0, h1] = &mut self.hp;
                for i in 0..m {
                    self.bl[i] = h0.tick(self.bl[i], &hc, voice::HP);
                    self.br[i] = h1.tick(self.br[i], &hc, voice::HP);
                }
                h0.flush();
                h1.flush();
            } else {
                self.hp = [Svf::default(); 2];
            }
            // a Hybrid's Tone: a tilt around 700 Hz, ±6 dB at the ends (0 leaves the sound alone)
            let tilt = self.cur[ix::HY_TONE] * 0.01;
            let ta = 1.0 - (-std::f32::consts::TAU * 700.0 / self.sr).exp();
            let (lo_g, hi_g) = (10f32.powf(-0.3 * tilt), 10f32.powf(0.3 * tilt));
            for i in 0..m {
                let (x, y) = (self.bl[i], self.br[i]);
                self.tilt[0] += (x - self.tilt[0]) * ta;
                self.tilt[1] += (y - self.tilt[1]) * ta;
                if tilt.abs() > 1e-4 {
                    self.bl[i] = self.tilt[0] * lo_g + (x - self.tilt[0]) * hi_g;
                    self.br[i] = self.tilt[1] * lo_g + (y - self.tilt[1]) * hi_g;
                }
            }
            self.tilt.iter_mut().filter(|v| v.abs() < 1e-20).for_each(|v| *v = 0.0);
            // a Hybrid's Space: the delay and reverb sends ×0..×2
            let space = self.cur[ix::HY_SPACE] * 0.01;
            if (space - 1.0).abs() > 1e-4 {
                let mut p = self.cur;
                p[ix::FX_DELAY] = (p[ix::FX_DELAY] * space).min(100.0);
                p[ix::FX_REVERB] = (p[ix::FX_REVERB] * space).min(100.0);
                self.fx.process(&mut self.bl[..m], &mut self.br[..m], &p, bpm);
            } else {
                self.fx.process(&mut self.bl[..m], &mut self.br[..m], &self.cur, bpm);
            }
            let trim = 10f32.powf(self.cur[ix::FX_OUT] / 20.0);
            let (g0l, g0r) = self.gain;
            let hr0 = self.hr;
            let hr1 = hr0 + (headroom(self.cur[ix::V_MODE]) - hr0) * (1.0 - (-(m as f32) / (0.012 * self.sr)).exp());
            let inv = 1.0 / m as f32;
            let mut pk = 0f32;
            for i in 0..m {
                let t = (i + 1) as f32 * inv;
                let h = trim * (hr0 + (hr1 - hr0) * t);
                let (a, b) = (self.bl[i] * h, self.br[i] * h);
                pk = pk.max(a.abs()).max(b.abs());
                self.bl[i] = a * (g0l + (gl - g0l) * t);
                self.br[i] = b * (g0r + (gr - g0r) * t);
            }
            self.gain = (gl, gr);
            self.hr = hr1;
            sink(done, &self.bl[..m], &self.br[..m]);
            if any || pk > 1e-6 {
                self.quiet = 0;
            } else {
                self.quiet += m;
                if self.quiet > self.fx.tail(&self.cur, bpm) + CHUNK {
                    self.idle = true;
                    self.fx.reset();
                }
            }
            self.now += m as u64;
            done += m;
        }
    }

    /// Standalone render (tests, tools): adds `l.len()` samples at unity gain, centre.
    pub fn render_into(&mut self, l: &mut [f32], r: &mut [f32], bpm: f64) {
        self.render_layered(l, r, bpm, None);
    }

    /// [`Self::render_into`] with the sample layer's recordings.
    pub fn render_layered(&mut self, l: &mut [f32], r: &mut [f32], bpm: f64, keys: Option<&KeysBank>) {
        let n = l.len();
        self.process_layered(n, bpm, 1.0, 1.0, keys, |o, a, b| {
            for i in 0..a.len() {
                l[o + i] += a[i];
                r[o + i] += b[i];
            }
        });
    }
}

/// The audio thread's synth instances, by channel id.
pub struct SynthBank {
    insts: Vec<Box<SynthInst>>,
}

impl Default for SynthBank {
    fn default() -> Self {
        Self { insts: Vec::with_capacity(MAX_SYNTHS) }
    }
}

impl SynthBank {
    /// Takes an instance; returns what has to be thrown away (a replaced one, or this one
    /// when the bank is full).
    pub fn add(&mut self, inst: Box<SynthInst>) -> Option<Box<SynthInst>> {
        if let Some(i) = self.insts.iter().position(|x| x.chan == inst.chan) {
            return Some(std::mem::replace(&mut self.insts[i], inst));
        }
        if self.insts.len() < self.insts.capacity() {
            self.insts.push(inst);
            None
        } else {
            Some(inst)
        }
    }

    pub fn remove(&mut self, chan: Id) -> Option<Box<SynthInst>> {
        let i = self.insts.iter().position(|x| x.chan == chan)?;
        Some(self.insts.swap_remove(i))
    }

    pub fn get(&mut self, chan: Id) -> Option<&mut SynthInst> {
        self.insts.iter_mut().find(|x| x.chan == chan).map(|b| &mut **b)
    }

    pub fn len(&self) -> usize {
        self.insts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.insts.is_empty()
    }

    pub fn key_up(&mut self, chan: Id, key: u8) {
        if let Some(s) = self.get(chan) {
            s.key_up(key);
        }
    }

    pub fn sustain(&mut self, down: bool) {
        self.insts.iter_mut().for_each(|s| s.sustain(down));
    }

    pub fn set_bend(&mut self, st: f32) {
        self.insts.iter_mut().for_each(|s| s.set_bend(st));
    }

    pub fn set_wheel(&mut self, v: f32) {
        self.insts.iter_mut().for_each(|s| s.set_wheel(v));
    }

    pub fn all_notes_off(&mut self) {
        self.insts.iter_mut().for_each(|s| s.all_notes_off());
    }

    pub fn stop_all(&mut self) {
        self.insts.iter_mut().for_each(|s| s.stop_all());
    }

    pub fn silence(&mut self) {
        self.insts.iter_mut().for_each(|s| s.silence());
    }

    /// Adds every instance's output into where its notes were played (a track buffer or an
    /// insert input), scaled by its channel's gain and pan. With a `pool`, the instances
    /// render in parallel into their own buffers and are summed here in order: the same
    /// result as rendering them one after another.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        n: usize,
        tracks: &mut [(Vec<f32>, Vec<f32>)],
        inserts: &mut [InsertRt],
        chans: &[ChanRt],
        bpm: f64,
        pool: Option<&crate::pool::RtPool>,
        track_dirty: &mut [bool],
        parts: &crate::part::Parts,
    ) {
        // an idle instance with nothing to play only advances its clock: not worth a dispatch
        let busy = || self.insts.iter().filter(|s| !s.idle || !s.events.is_empty()).nth(1).is_some();
        if let Some(pool) = pool.filter(|_| self.insts.len() > 1 && n <= OUT_CAP && busy()) {
            pool.for_each_mut(&mut self.insts, &|_, s| {
                s.wrote = false;
                let Some(_inside) = parts.enter(s.chan) else { return };
                let (g, pan) =
                    chans.iter().find(|c| c.id == s.chan).map(|c| (if c.on { c.gain } else { 0.0 }, c.pan)).unwrap_or((0.0, 0.0));
                let (pl, pr) = pan_gains(pan);
                let (gl, gr) = if s.dest.is_some() { (g * pl, g * pr) } else { (0.0, 0.0) };
                let keys = chans.iter().find(|c| c.id == s.chan).and_then(|c| c.keys.as_deref());
                let mut out = std::mem::take(&mut s.out);
                let mut wrote = false;
                s.process_layered(n, bpm, gl, gr, keys, |o, a, b| {
                    if !wrote {
                        out.0[..n].fill(0.0);
                        out.1[..n].fill(0.0);
                        wrote = true;
                    }
                    out.0[o..o + a.len()].copy_from_slice(a);
                    out.1[o..o + b.len()].copy_from_slice(b);
                });
                s.out = out;
                s.wrote = wrote;
            });
            for s in self.insts.iter_mut().filter(|s| s.wrote) {
                let out: Option<(&mut [f32], &mut [f32])> = match s.dest {
                    Some(Dest::Track(t)) => tracks.get_mut(t).map(|(l, r)| {
                        track_dirty[t] = true;
                        (&mut l[..], &mut r[..])
                    }),
                    Some(Dest::Insert(k)) => inserts.get_mut(k).map(|i| {
                        i.dirty = true;
                        (&mut i.l[..], &mut i.r[..])
                    }),
                    _ => None,
                };
                if let Some((l, r)) = out {
                    for i in 0..n {
                        l[i] += s.out.0[i];
                        r[i] += s.out.1[i];
                    }
                }
            }
            return;
        }
        for s in self.insts.iter_mut() {
            let Some(_inside) = parts.enter(s.chan) else { continue };
            let (g, pan) = chans.iter().find(|c| c.id == s.chan).map(|c| (if c.on { c.gain } else { 0.0 }, c.pan)).unwrap_or((0.0, 0.0));
            let (pl, pr) = pan_gains(pan);
            let keys = chans.iter().find(|c| c.id == s.chan).and_then(|c| c.keys.as_deref());
            // resolve the sink without marking: an idle instance advances its clock without
            // calling it, so mark at the first actual write (like the pool path's `wrote`)
            let out: Option<(&mut bool, &mut [f32], &mut [f32])> = match s.dest {
                Some(Dest::Track(t)) => tracks.get_mut(t).and_then(|(l, r)| track_dirty.get_mut(t).map(|d| (d, &mut l[..], &mut r[..]))),
                Some(Dest::Insert(k)) => inserts.get_mut(k).map(|i| (&mut i.dirty, &mut i.l[..], &mut i.r[..])),
                _ => None,
            };
            match out {
                Some((dirty, l, r)) => {
                    let mut marked = false;
                    s.process_layered(n, bpm, g * pl, g * pr, keys, |o, a, b| {
                        if !marked {
                            *dirty = true;
                            marked = true;
                        }
                        for i in 0..a.len() {
                            l[o + i] += a[i];
                            r[o + i] += b[i];
                        }
                    });
                }
                None => s.process_layered(n, bpm, 0.0, 0.0, keys, |_, _, _| {}),
            }
        }
    }
}

// ---------------------------------------------------------------- catalog

#[derive(Clone, Debug, Serialize)]
pub struct SynthPreset {
    pub name: &'static str,
    pub category: &'static str,
    /// The complete parameter set (every catalog id).
    pub params: std::collections::BTreeMap<&'static str, f64>,
}

/// What the UI needs to draw the synth panel and its preset menu.
#[derive(Clone, Debug, Serialize)]
pub struct SynthCatalog {
    pub sections: Vec<params::SectionDef>,
    pub categories: &'static [&'static str],
    pub presets: Vec<SynthPreset>,
    /// One cycle of every frame of every oscillator wave (`[wave][frame][point]`, 96 points,
    /// peak 1): the panel draws the real tables, not an approximation.
    pub waves: Vec<Vec<Vec<f32>>>,
}

pub fn catalog() -> SynthCatalog {
    SynthCatalog {
        sections: params::synth_sections(),
        categories: presets::CATEGORIES,
        presets: presets::all()
            .iter()
            .map(|p| SynthPreset { name: p.name, category: p.category, params: rounded_params(&p.patch, false).collect() })
            .collect(),
        waves: tables::bank().display(96),
    }
}

/// A preset patch rounded to 3 decimals, as (param id, value) pairs: the catalog and
/// `preset_state` serve the same numbers. `layer`: with the sample layer's parameters (a
/// Hybrid's; a synth channel has none).
fn rounded_params(patch: &[f32], layer: bool) -> impl Iterator<Item = (&'static str, f64)> + '_ {
    PARAMS
        .iter()
        .zip(patch.iter())
        .enumerate()
        .filter(move |(i, _)| layer || !params::is_layer(*i))
        .map(|(_, (d, v))| (d.id, (*v as f64 * 1000.0).round() / 1000.0))
}

/// A synth state holding preset `name`'s full parameter set (`None` if there is no such preset).
pub fn preset_state(name: &str) -> Option<crate::model::SynthState> {
    let p = presets::by_name(name)?;
    Some(crate::model::SynthState {
        preset: Some(p.name.to_owned()),
        vertex: None,
        pulse: None,
        grove: None,
        params: rounded_params(&p.patch, false).map(|(k, v)| (k.to_owned(), v)).collect(),
    })
}
