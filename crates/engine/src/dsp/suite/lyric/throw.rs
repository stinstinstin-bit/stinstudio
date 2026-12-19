//! Vocal throws: the vocal into an embedded **Expanse** (the suite's reverbs and echoes are
//! Expanse's; Lyric owns none). Throw is the send level; the styles are Expanse settings (a
//! synced echo at 1/4 or dotted 1/8, a slap, a plate, a hall); Throw duck turns the return
//! down while the voice sings (Expanse's own ducker on its dry input), so the echo or tail
//! blooms in the gaps between phrases: the throw effect without automation. Expanse runs only
//! while Throw is up or its tail is still sounding.

use crate::dsp::suite::expanse::params::{idx as ex, PARAMS as EX_PARAMS, SLOTS as EX_SLOTS};
use crate::dsp::suite::expanse::Expanse;
use crate::dsp::suite::kit::defaults_into;
use crate::processor::{ProcessCtx, Processor};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrowSet {
    /// 0..1
    pub send: f32,
    pub style: usize,
    pub duck: f32,
    pub fb: f32,
}

impl Default for ThrowSet {
    fn default() -> Self {
        ThrowSet { send: 0.0, style: 0, duck: 12.0, fb: 35.0 }
    }
}

pub struct Throw {
    ex: Box<Expanse>,
    vals: Box<[f32; EX_SLOTS]>,
    pushed: Option<ThrowSet>,
    set: ThrowSet,
    bl: Vec<f32>,
    br: Vec<f32>,
    /// samples of tail still to run after Throw went to 0
    left: usize,
    tail: usize,
    gain: f32,
    k: f32,
}

impl Default for Throw {
    fn default() -> Self {
        let mut vals = Box::new([0.0f32; EX_SLOTS]);
        defaults_into(EX_PARAMS, &mut vals[..]);
        Throw {
            ex: Box::new(Expanse::new()),
            vals,
            pushed: None,
            set: ThrowSet::default(),
            bl: Vec::new(),
            br: Vec::new(),
            left: 0,
            tail: 0,
            gain: 0.0,
            k: 0.0,
        }
    }
}

/// The Expanse settings of a throw style.
fn style_values(v: &mut [f32; EX_SLOTS], s: &ThrowSet) {
    defaults_into(EX_PARAMS, &mut v[..]);
    v[ex::MIX] = 100.0;
    v[ex::DUCK] = s.duck;
    match s.style {
        0 | 1 | 2 => {
            v[ex::MODE] = 2.0; // Echo
            v[ex::ECHO_VOICE] = 10.0; // Clean
            v[ex::ECHO_FB] = if s.style == 2 { s.fb * 0.3 } else { s.fb };
            match s.style {
                0 => v[ex::ECHO_SYNC] = 10.0, // 1/4
                1 => v[ex::ECHO_SYNC] = 8.0,  // 1/8 dotted
                _ => {
                    v[ex::ECHO_SYNC] = 0.0; // ms
                    v[ex::ECHO_TIME] = 95.0;
                }
            }
            v[ex::ECHO_TONE] = -25.0;
        }
        _ => {
            v[ex::MODE] = 1.0; // Room
            v[ex::ROOM_ALGO] = if s.style == 3 { 2.0 } else { 1.0 }; // Plate / Hall
            v[ex::ROOM_DECAY] = (0.8 + s.fb / 100.0 * 3.2).clamp(0.1, 30.0);
            v[ex::ROOM_TONE] = -20.0;
        }
    }
}

impl Throw {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.bl = vec![0.0; max_block.max(16)];
        self.br = vec![0.0; max_block.max(16)];
        style_values(&mut self.vals, &self.set);
        self.ex.set_values(&self.vals[..]);
        self.ex.prepare(sr, max_block);
        self.pushed = Some(self.set);
        self.tail = (sr * 8.0) as usize;
        self.k = 1.0 - (-1.0 / (0.02 * sr)).exp();
        self.reset();
    }

    pub fn set(&mut self, s: &ThrowSet) {
        self.set = *s;
        let key = ThrowSet { send: 0.0, ..*s };
        if self.pushed.map(|p| ThrowSet { send: 0.0, ..p }) != Some(key) {
            style_values(&mut self.vals, s);
            self.ex.set_values(&self.vals[..]);
            self.pushed = Some(*s);
        }
    }

    pub fn reset(&mut self) {
        self.ex.reset();
        self.left = 0;
        self.gain = 0.0;
    }

    /// Whether the throw still sounds (for the tail report).
    pub fn active(&self) -> bool {
        self.set.send > 0.0 || self.left > 0
    }

    /// Adds the throw return of `l`/`r` to them.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        if self.set.send <= 0.0 && self.left == 0 && self.gain == 0.0 {
            return;
        }
        if self.set.send > 0.0 {
            self.left = self.tail;
        } else {
            self.left = self.left.saturating_sub(l.len());
        }
        let cap = self.bl.len().max(1);
        let mut at = 0;
        while at < l.len() {
            let end = (at + cap).min(l.len());
            let n = end - at;
            let tgt = self.set.send;
            for i in 0..n {
                self.gain += (tgt - self.gain) * self.k;
                self.bl[i] = l[at + i] * self.gain;
                self.br[i] = r[at + i] * self.gain;
            }
            if self.gain < 1e-6 && tgt == 0.0 {
                self.gain = 0.0;
            }
            self.ex.process(&mut self.bl[..n], &mut self.br[..n], ctx);
            for i in 0..n {
                l[at + i] += self.bl[i];
                r[at + i] += self.br[i];
            }
            at = end;
        }
    }
}
