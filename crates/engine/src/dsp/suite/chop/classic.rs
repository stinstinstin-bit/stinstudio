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
use super::multi::RoundRobin;

pub struct Classic {
    pool: Option<Box<VoicePool>>,
    tracks: Vec<(Vec<f32>, Vec<f32>)>,
    click: Vec<f32>,
    dirty: [bool; 1],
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
}

/// Chop's face offsets for the hosted channel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offsets {
    pub start: f32,
    pub semis: f32,
    pub snap: f32,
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
            dirty: [false],
            live: [0; 128],
            live_on: [false; 128],
            live_chan: [0; 128],
            one_shot: false,
            rr: RoundRobin::default(),
            vel_amt: 1.0,
            morph: 0.0,
        }
    }

    /// Allocates the pool and its buffers (off the audio thread).
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.pool = Some(Box::new(VoicePool::new(sr)));
        self.tracks = vec![(vec![0.0; max_block], vec![0.0; max_block])];
        self.click = vec![0.0; max_block];
        self.live_on = [false; 128];
    }

    pub fn active(&self) -> bool {
        self.pool.as_ref().is_some_and(|p| p.voices.iter().any(|v| v.alive))
    }

    /// The resolved settings with Chop's offsets (the saved ones exactly when all are zero).
    pub fn apply(base: &SmpRt, o: &Offsets) -> SmpRt {
        let mut s = *base;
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
        let Some(ch) = h.chans.first_mut().filter(|c| c.kind == VoiceKind::Keys) else { return };
        ch.keys_knobs.tune = (k.semis as f64 / 12.0).exp2();
        ch.keys_knobs.attack = k.attack.max(0.0);
        ch.keys_release = k.release;
    }

    /// One event. `slices`: the note plays the old slice channel (index 1).
    pub fn handle(&mut self, h: &mut Hosted, msg: &InstMsg, slices: bool, o: &Offsets) {
        let Some(pool) = self.pool.as_mut() else { return };
        match *msg {
            InstMsg::NoteOn { key, vel, id, .. } => {
                let ci = if slices && h.chans.len() > 1 { 1 } else { 0 };
                let k = key as usize & 127;
                let mut vel = vel.clamp(0.0, 1.0);
                if h.chans[ci].kind == VoiceKind::Keys {
                    // Multi: Velocity scales how much the playing counts (0: every note at full),
                    // and Chop's round-robin order goes in before the note
                    let va = self.vel_amt.clamp(0.0, 1.0);
                    vel = 1.0 - va + va * vel;
                    if let Some(n) = self.rr.next(key) {
                        pool.set_round_robin(key, n);
                    }
                    pool.set_morph(self.morph);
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
                if self.live_on[k] && self.live[k] == id {
                    self.live_on[k] = false;
                    if !self.one_shot {
                        let ci = self.live_chan[k];
                        pool.note_off(&h.chans, h.chans[ci].id, key & 127);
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
                }
                // every other CC reaches the multisample voice's `*_onccN` modulations (a sampler
                // channel's voice reads none)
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
    }

    pub fn silence(&mut self) {
        if let Some(p) = self.pool.as_mut() {
            p.clear();
        }
        self.live_on = [false; 128];
    }

    /// Adds `l.len()` samples of the pool.
    pub fn render(&mut self, h: &Hosted, l: &mut [f32], r: &mut [f32], bpm: f64) {
        let Some(pool) = self.pool.as_mut() else { return };
        let n = l.len().min(self.click.len());
        let (tl, tr) = &mut self.tracks[0];
        tl[..n].fill(0.0);
        tr[..n].fill(0.0);
        self.click[..n].fill(0.0);
        pool.render(n, &mut self.tracks, &mut [], &mut self.click[..n], &h.chans, &mut self.dirty, bpm);
        let (tl, tr) = &self.tracks[0];
        for i in 0..n {
            l[i] += tl[i];
            r[i] += tr[i];
        }
    }

    /// A block as the host drives a sampler channel: events at their offsets, rendering in
    /// between. Adds into `l`/`r`.
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, h: &mut Hosted, events: &[InstEvent], l: &mut [f32], r: &mut [f32], bpm: f64, slices: bool, o: &Offsets) {
        let n = l.len();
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
            self.render(h, &mut l[at..end], &mut r[at..end], bpm);
            at = end;
        }
    }
}
