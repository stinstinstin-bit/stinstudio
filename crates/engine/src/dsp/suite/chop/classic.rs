//! Classic mode: the engine's existing sampler ([`crate::synth::VoicePool`] playing a sampler
//! channel), hosted unchanged. Chop calls it with the very calls a sampler channel gets for
//! live playing (`note_on`, `note_off`, the pedal, the bend) and renders it in the pieces the
//! events cut the block into, so a sampler channel opened in Chop sounds bit-for-bit the same
//! (the tests compare it with the pool driven directly). Old slice channels play through it
//! too (Slice mode with their slices), until a slice is edited.
//!
//! Chop's face moves the hosted channel only away from its neutral settings: Start, Pitch and
//! Tune and Snap ↔ Swell rewrite the resolved settings (`SmpRt`) before each note; at zero they
//! are left exactly as saved.

use crate::processor::{InstEvent, InstMsg};
use crate::rt::SmpRt;
use crate::synth::{Dest, VoiceKind, VoicePool};

use super::data::Hosted;
use super::multi::{RoundRobin, RR_FORWARD};
use super::parts::{Parts, MAX_PARTS};

/// Part level and pan glide to a new setting with this time constant (no click on a mute).
const PART_GLIDE_S: f32 = 0.02;
/// Note ids whose MIDI channel the host told before their note-on arrives (a block of a dense
/// pattern on other channels than 1 tells this many at most before the notes start).
const NOTE_CHANS: usize = 128;

pub struct Classic {
    pool: Option<Box<VoicePool>>,
    /// The pool's outputs: Main (track 0) and each part's own output (track `1 + i`).
    tracks: Vec<(Vec<f32>, Vec<f32>)>,
    click: Vec<f32>,
    dirty: [bool; 1 + MAX_PARTS],
    /// Each part's own output for the block being rendered (Multi's parts with their own
    /// outputs), and whether anything played into it this block.
    pub aux: Vec<(Vec<f32>, Vec<f32>)>,
    pub aux_on: [bool; MAX_PARTS],
    block_n: usize,
    live: [i32; 128],
    live_on: [bool; 128],
    live_chan: [usize; 128],
    pub one_shot: bool,
    /// Multi only (a hosted multisample channel): the round-robin order and how much the
    /// velocity counts (1: as played). A sampler channel never reads them.
    pub rr: RoundRobin,
    pub vel_amt: f32,
    /// Multi only: Velocity Morph's amount (0..1) for the notes that start.
    pub morph: f32,
    /// Multi's parts: their settings (live), each later part's round-robin order (part 1 uses
    /// `rr`), the forward counts when several parts share the pool's, the level and pan each
    /// part sounds at now, and which parts and keys each live key started.
    pub parts: Parts,
    pub part_rr: [RoundRobin; MAX_PARTS],
    fwd: [[u32; 128]; MAX_PARTS],
    part_gain: [f32; MAX_PARTS],
    part_pan: [f32; MAX_PARTS],
    live_parts: [u8; 128],
    live_key: [[u8; MAX_PARTS]; 128],
    note_chans: [(i32, u8); NOTE_CHANS],
    note_chans_at: usize,
    sr: f32,
    /// CCs the Layer knob drives (MIDI on them is ignored).
    layer_ccs: u128,
}

/// Chop's face on a hosted multisample channel (Multi), set before each block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MultiKnobs {
    /// Semitones (Pitch and Tune).
    pub semis: f32,
    /// Seconds of fade-in at least (Swell).
    pub attack: f32,
    /// Release override in seconds, or below 0 for each zone's own.
    pub release: f32,
    /// Interpolation (`keys_chop::Q_*`).
    pub interp: u8,
}

/// Chop's face offsets for the hosted channel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offsets {
    pub start: f32,
    pub semis: f32,
    pub snap: f32,
    /// Interpolation (`keys_chop::Q_*`; `None`: as saved, Quality).
    pub interp: Option<u8>,
}

impl Default for Classic {
    fn default() -> Self {
        Self::new()
    }
}

impl Classic {
    pub fn new() -> Self {
        Classic {
            pool: None,
            tracks: Vec::new(),
            click: Vec::new(),
            dirty: [false; 1 + MAX_PARTS],
            aux: Vec::new(),
            aux_on: [false; MAX_PARTS],
            block_n: 0,
            live: [0; 128],
            live_on: [false; 128],
            live_chan: [0; 128],
            one_shot: false,
            rr: RoundRobin::default(),
            vel_amt: 1.0,
            morph: 0.0,
            parts: Parts::default(),
            part_rr: [RoundRobin::default(); MAX_PARTS],
            fwd: [[0; 128]; MAX_PARTS],
            part_gain: [1.0; MAX_PARTS],
            part_pan: [0.0; MAX_PARTS],
            live_parts: [0; 128],
            live_key: [[0; MAX_PARTS]; 128],
            note_chans: [(0, 0); NOTE_CHANS],
            note_chans_at: 0,
            sr: 48_000.0,
            layer_ccs: 0,
        }
    }

    /// The MIDI channel (0..15) of note `id`, told before its note-on arrives (live keys from a
    /// MIDI device). Notes it was not told about count as channel 1.
    pub fn note_channel(&mut self, id: i32, ch: u8) {
        self.note_chans[self.note_chans_at] = (id, ch & 15);
        self.note_chans_at = (self.note_chans_at + 1) % NOTE_CHANS;
    }

    fn take_channel(&mut self, id: i32) -> u8 {
        match self.note_chans.iter_mut().find(|e| e.0 == id && id != 0) {
            Some(e) => {
                e.0 = 0;
                e.1
            }
            None => 0,
        }
    }

    /// New parts (a new map or new settings): `snap` sets each part's level and pan at once (a
    /// new map), else they glide there. Fresh round-robin orders on a new map.
    pub fn set_parts(&mut self, parts: Parts, info: &[super::multi::MultiInfo], snap: bool) {
        self.parts = parts;
        if snap {
            for i in 0..MAX_PARTS {
                self.part_gain[i] = parts.target_gain(i);
                self.part_pan[i] = parts.p[i].pan;
                self.part_rr[i].len = info.get(i).map_or([1; 128], |m| m.rr_len);
                self.part_rr[i].reset();
            }
            self.fwd = [[0; 128]; MAX_PARTS];
        }
    }

    /// Allocates the pool and its buffers (off the audio thread).
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.pool = Some(Box::new(VoicePool::new(sr)));
        self.tracks = (0..1 + MAX_PARTS).map(|_| (vec![0.0; max_block], vec![0.0; max_block])).collect();
        self.aux = (0..MAX_PARTS).map(|_| (vec![0.0; max_block], vec![0.0; max_block])).collect();
        self.aux_on = [false; MAX_PARTS];
        self.click = vec![0.0; max_block];
        self.live_on = [false; 128];
        self.sr = sr;
    }

    pub fn active(&self) -> bool {
        self.pool.as_ref().is_some_and(|p| p.voices.iter().any(|v| v.alive))
    }

    /// The resolved settings with Chop's offsets (the saved ones exactly when all are zero).
    pub fn apply(base: &SmpRt, o: &Offsets) -> SmpRt {
        let mut s = *base;
        if let Some(q) = o.interp {
            s.interp = q;
        }
        if o.start != 0.0 {
            s.start = base.start + o.start.clamp(0.0, 0.99) * (base.end - base.start);
        }
        if o.semis != 0.0 {
            s.rate = base.rate * ((o.semis as f64) / 12.0).exp2();
        }
        if o.snap != 0.0 {
            let k = o.snap.clamp(-1.0, 1.0);
            s.env = true;
            if k < 0.0 {
                s.attack = base.attack * (1.0 + k);
                s.release = (base.release * (1.0 + 0.8 * k)).max(0.001);
                s.decay = base.decay * (1.0 + 0.5 * k);
            } else {
                s.attack = base.attack + 0.4 * k;
                s.release = base.release + 1.5 * k;
                s.decay = base.decay + 2.0 * k;
            }
        }
        s
    }

    /// Sets Chop's face on a hosted multisample channel (no effect on a sampler channel).
    pub fn multi_knobs(h: &mut Hosted, k: &MultiKnobs) {
        Self::multi_knobs_at(h, 0, k);
    }

    /// The same for part `i`'s channel (Multi with parts).
    pub fn multi_knobs_at(h: &mut Hosted, i: usize, k: &MultiKnobs) {
        let Some(ch) = h.chans.get_mut(i).filter(|c| c.kind == VoiceKind::Keys) else { return };
        ch.keys_knobs.tune = (k.semis as f64 / 12.0).exp2();
        ch.keys_knobs.attack = k.attack.max(0.0);
        ch.keys_release = k.release;
        ch.keys_knobs.interp = k.interp;
    }

    /// The Layer knob (0..1) on the CCs `mask` names (the maps whose Layer-select axis follows
    /// the knob): it reaches the voice as those CCs, and MIDI on them is ignored. Once a block.
    pub fn set_layer(&mut self, mask: u128, x: f32) {
        self.layer_ccs = mask;
        let Some(pool) = self.pool.as_mut() else { return };
        let mut m = mask;
        while m != 0 {
            let cc = m.trailing_zeros() as u8;
            m &= m - 1;
            pool.set_cc(cc, x);
        }
    }

    /// One event. `slices`: the note plays the old slice channel (index 1).
    pub fn handle(&mut self, h: &mut Hosted, msg: &InstMsg, slices: bool, o: &Offsets) {
        let ch = match *msg {
            InstMsg::NoteOn { id, .. } => self.take_channel(id),
            _ => 0,
        };
        let Some(pool) = self.pool.as_mut() else { return };
        match *msg {
            InstMsg::NoteOn { key, vel, id, .. } => {
                let ci = if slices && h.chans.len() > 1 { 1 } else { 0 };
                let k = key as usize & 127;
                let mut vel = vel.clamp(0.0, 1.0);
                if h.chans[ci].kind == VoiceKind::Keys {
                    // Multi: Velocity scales how much the playing counts (0: every note at full),
                    // and Chop's round-robin order goes in before the note; each part the note is
                    // for (MIDI channel, key range, transposed) plays it on its own channel
                    let va = self.vel_amt.clamp(0.0, 1.0);
                    vel = 1.0 - va + va * vel;
                    pool.set_morph(self.morph);
                    pool.set_note_chan(ch);
                    let n_parts = h.chans.len().min(MAX_PARTS).min(self.parts.n.max(1));
                    let shared = h.chans[..n_parts].iter().filter(|c| c.keys.is_some()).count() > 1;
                    let mut started = 0u8;
                    for p in 0..n_parts {
                        if h.chans[p].keys.is_none() {
                            continue;
                        }
                        let Some(tk) = self.parts.key_for(p, key & 127, ch) else { continue };
                        if shared {
                            // the pool counts round robins per key, not per part: each part keeps
                            // its own count so parts on one key do not step each other's
                            let n = if self.rr.mode == RR_FORWARD {
                                let c = &mut self.fwd[p][tk as usize];
                                let n = *c;
                                *c = c.wrapping_add(1);
                                Some(n)
                            } else if p == 0 {
                                self.rr.next(tk)
                            } else {
                                self.part_rr[p].next(tk)
                            };
                            pool.set_round_robin(tk, n.unwrap_or(0));
                        } else if let Some(n) = if p == 0 { self.rr.next(tk) } else { self.part_rr[p].next(tk) } {
                            pool.set_round_robin(tk, n);
                        }
                        // a part with its own output plays into it (the pool's track `1 + p`)
                        let out = if self.parts.p[p].own { 1 + p } else { 0 };
                        if pool.note_on(&h.chans[p], p, Dest::Track(out), tk, vel) {
                            started |= 1 << p;
                            self.live_key[k][p] = tk;
                        }
                    }
                    if started != 0 {
                        self.live[k] = id;
                        self.live_on[k] = true;
                        self.live_chan[k] = 0;
                        self.live_parts[k] = started;
                    }
                    return;
                } else {
                    let smp = Self::apply(&h.base, o);
                    h.chans[ci].smp = smp;
                }
                if pool.note_on(&h.chans[ci], ci, Dest::Track(0), key & 127, vel) {
                    self.live[k] = id;
                    self.live_on[k] = true;
                    self.live_chan[k] = ci;
                }
            }
            InstMsg::NoteOff { key, id } => {
                let k = key as usize & 127;
                // a held keyswitch (`sw_down`) lets go whatever the note was
                pool.key_up(key & 127);
                if self.live_on[k] && self.live[k] == id {
                    self.live_on[k] = false;
                    let bits = std::mem::take(&mut self.live_parts[k]);
                    if !self.one_shot {
                        if h.chans.first().is_some_and(|c| c.kind == VoiceKind::Keys) {
                            for p in 0..h.chans.len().min(MAX_PARTS) {
                                if bits & (1 << p) != 0 {
                                    pool.note_off(&h.chans, h.chans[p].id, self.live_key[k][p]);
                                }
                            }
                        } else {
                            let ci = self.live_chan[k];
                            pool.note_off(&h.chans, h.chans[ci].id, key & 127);
                        }
                    }
                }
            }
            InstMsg::Control { cc, value } => match cc {
                64 => {
                    pool.set_cc(cc, value);
                    pool.sustain(&h.chans, value >= 0.5);
                }
                120 | 123 => {
                    pool.all_notes_off();
                    self.live_on = [false; 128];
                    self.live_parts = [0; 128];
                }
                // the Layer knob holds the CCs it drives
                c if c < 128 && self.layer_ccs & (1u128 << c) != 0 => {}
                // every other CC reaches the multisample voice's `*_onccN` modulations and live
                // conditions (a sampler channel's voice reads none)
                _ => pool.set_cc(cc, value),
            },
            InstMsg::Bend(v) => {
                let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
                pool.set_bend((v - 0.5) * 2.0 * crate::midi::BEND_RANGE);
            }
        }
    }

    pub fn release_all(&mut self) {
        if let Some(p) = self.pool.as_mut() {
            p.all_notes_off();
        }
        self.live_on = [false; 128];
        self.live_parts = [0; 128];
    }

    pub fn silence(&mut self) {
        if let Some(p) = self.pool.as_mut() {
            p.clear();
        }
        self.live_on = [false; 128];
        self.live_parts = [0; 128];
    }

    /// Adds `l.len()` samples of the pool, from frame `at` of the block: Main into `l`/`r`, the
    /// parts with their own outputs into [`Self::aux`].
    pub fn render(&mut self, h: &mut Hosted, l: &mut [f32], r: &mut [f32], bpm: f64, at: usize) {
        let Some(pool) = self.pool.as_mut() else { return };
        let n = l.len().min(self.click.len());
        // Multi's parts: each part's level and pan glide toward their settings across the piece
        // (exactly still at a neutral part, so a single map plays as before)
        if h.chans.first().is_some_and(|c| c.kind == VoiceKind::Keys) {
            let a = (-(n as f32) / (PART_GLIDE_S * self.sr)).exp();
            for (i, ch) in h.chans.iter_mut().enumerate().take(MAX_PARTS) {
                let (tg, tp) = (self.parts.target_gain(i), self.parts.p[i].pan);
                let (g0, p0) = (self.part_gain[i], self.part_pan[i]);
                let g = if (g0 - tg).abs() < 1e-6 { tg } else { tg + (g0 - tg) * a };
                let pn = if (p0 - tp).abs() < 1e-6 { tp } else { tp + (p0 - tp) * a };
                ch.gain0 = g0;
                ch.gain = g;
                ch.pan0 = p0;
                ch.pan = pn;
                self.part_gain[i] = g;
                self.part_pan[i] = pn;
            }
        }
        // Main is always read (exactly as before parts had outputs); an own output only when
        // a voice played into it
        let (tl, tr) = &mut self.tracks[0];
        tl[..n].fill(0.0);
        tr[..n].fill(0.0);
        for t in 1..self.tracks.len() {
            if self.dirty[t] {
                let (tl, tr) = &mut self.tracks[t];
                tl[..n].fill(0.0);
                tr[..n].fill(0.0);
            }
        }
        self.dirty = [false; 1 + MAX_PARTS];
        self.click[..n].fill(0.0);
        pool.render(n, &mut self.tracks, &mut [], &mut self.click[..n], &h.chans, &mut self.dirty, bpm);
        let (tl, tr) = &self.tracks[0];
        for i in 0..n {
            l[i] += tl[i];
            r[i] += tr[i];
        }
        let full = self.block_n;
        for p in 0..MAX_PARTS.min(self.aux.len()) {
            if !self.dirty[1 + p] || at + n > full {
                continue;
            }
            let (al, ar) = &mut self.aux[p];
            if !self.aux_on[p] {
                al[..full].fill(0.0);
                ar[..full].fill(0.0);
                self.aux_on[p] = true;
            }
            let (tl, tr) = &self.tracks[1 + p];
            for i in 0..n {
                al[at + i] += tl[i];
                ar[at + i] += tr[i];
            }
        }
    }

    /// A block as the host drives a sampler channel: events at their offsets, rendering in
    /// between. Adds into `l`/`r`.
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, h: &mut Hosted, events: &[InstEvent], l: &mut [f32], r: &mut [f32], bpm: f64, slices: bool, o: &Offsets) {
        let n = l.len();
        self.block_n = n.min(self.click.len());
        self.aux_on = [false; MAX_PARTS];
        let mut at = 0;
        let mut k = 0;
        while at < n || k < events.len() {
            while k < events.len() && (events[k].offset as usize).min(n) <= at {
                self.handle(h, &events[k].msg, slices, o);
                k += 1;
            }
            if at >= n {
                break;
            }
            let end = events.get(k).map_or(n, |e| (e.offset as usize).min(n));
            self.render(h, &mut l[at..end], &mut r[at..end], bpm, at);
            at = end;
        }
    }
}
