//! Vertex's Buses A and B: two effect buses fed by sends from the voices' sum, each with a
//! band split and 10 module slots, returning into the Main bus (in parallel, or A into B).
//!
//! ```text
//! voices ─┬──────────────────────────────────────────────┬─→ Main bus → out
//!         ├─ send A → [split] → slots 1–10 → level A ────┤ (Parallel)
//!         └─ send B → [split] → slots 1–10 → level B ────┘
//! ```
//!
//! The split picks which part of the bus input the slots process (the full signal, the band
//! below or above the split frequency, the mid or the side); only that part returns (the dry
//! signal already reaches Main), so a "High band" drive bus adds grit on top without muddying
//! the low end. Module types: Drive (2× oversampled), Crush, Low/High/Band pass, Tilt EQ, Comb,
//! Chorus, Phaser, Delay (tempo-synced ping-pong), Reverb (the suite's shared FDN tank),
//! Width, Squash and Gain. The frequency shifter, ring modulator, flanger, rotary, spring and
//! convolver modules are Gyre's and Expanse's engines (other suite plugins): not built here.
//!
//! Buses run in Mono mode (after the voice sum); Poly mode (per-voice buses) is M3. A slot
//! whose module changes fades out, switches and fades back in over 20 ms. Every feedback
//! path goes through a soft limiter. A bus with no send and no tail costs nothing, and its
//! output is then exactly the input, so M1 patches keep their sound bit for bit.

use crate::dsp::shared::delayline::DelayLine;
use crate::dsp::shared::fdn::{soft_limit, Decay, Fdn, LINES};
use crate::dsp::shared::osc::{Halfband, Os2};
use crate::dsp::shared::svf::{Svf, SvfCoefs};
use crate::dsp::{flush, saturate_tanh};

use super::oscs::Ramp;
use super::suite_slot::{place, SuiteSlots};
use crate::processor::ProcessCtx;
use super::params::{bus_slot, busx, bx, BUS_SLOTS, N_BUSES};

pub mod module {
    pub const OFF: u8 = 0;
    pub const DRIVE: u8 = 1;
    pub const CRUSH: u8 = 2;
    pub const LOWPASS: u8 = 3;
    pub const HIGHPASS: u8 = 4;
    pub const BANDPASS: u8 = 5;
    pub const TILT: u8 = 6;
    pub const COMB: u8 = 7;
    pub const CHORUS: u8 = 8;
    pub const PHASER: u8 = 9;
    pub const DELAY: u8 = 10;
    pub const REVERB: u8 = 11;
    pub const WIDTH: u8 = 12;
    pub const SQUASH: u8 = 13;
    pub const GAIN: u8 = 14;
}

/// The Delay module's note values (beats), picked by its amount.
const DELAY_BEATS: [f64; 7] = [0.25, 1.0 / 3.0, 0.5, 0.75, 1.0, 1.5, 2.0];
const FADE_S: f32 = 0.02;
/// Short delays (comb, chorus) reach this far.
const SHORT_S: f32 = 0.05;
/// The bus delay reaches this far (2 beats at 40 BPM).
const LONG_S: f32 = 3.0;

/// One slot's running state.
struct Slot {
    typ: u8,
    /// The type the controls ask for (the slot fades to it).
    want: u8,
    g: f32,
    a: Ramp,
    b: Ramp,
    mix: Ramp,
    svf: [Svf; 2],
    coef: SvfCoefs,
    os: [Os2; 2],
    short: [DelayLine; 2],
    lfo: f32,
    ap: [[f32; 6]; 2],
    fb: [f32; 2],
    hold: [f32; 2],
    hold_t: f32,
    tone: [f32; 2],
    env: f32,
}

impl Slot {
    fn new(sr: f32) -> Self {
        let n = (SHORT_S * sr) as usize + 8;
        Slot {
            typ: 0,
            want: 0,
            g: 0.0,
            a: Ramp::default(),
            b: Ramp::default(),
            mix: Ramp::default(),
            svf: [Svf::default(); 2],
            coef: SvfCoefs::default(),
            os: [Os2::default(); 2],
            short: [DelayLine::new(n), DelayLine::new(n)],
            lfo: 0.0,
            ap: [[0.0; 6]; 2],
            fb: [0.0; 2],
            hold: [0.0; 2],
            hold_t: 0.0,
            tone: [0.0; 2],
            env: 0.0,
        }
    }

    fn reset(&mut self) {
        self.svf = [Svf::default(); 2];
        self.os = [Os2::default(); 2];
        self.short.iter_mut().for_each(DelayLine::clear);
        self.ap = [[0.0; 6]; 2];
        self.fb = [0.0; 2];
        self.hold = [0.0; 2];
        self.tone = [0.0; 2];
        self.env = 0.0;
    }
}

/// One bus.
struct BusX {
    slots: Vec<Slot>,
    delay: [DelayLine; 2],
    /// Which slot owns the bus delay and the reverb (the first of each type).
    delay_slot: Option<usize>,
    verb_slot: Option<usize>,
    verb: Box<Fdn>,
    verb_decay: f32,
    verb_tone: f32,
    split: u8,
    /// The band split: an LR4 low pass and high pass per channel (two Butterworth sections each).
    xo: [[Svf; 4]; 2],
    xo_c: SvfCoefs,
    send: Ramp,
    level: Ramp,
    /// Samples since the bus last had input (for the tail).
    quiet: usize,
}

/// Instrument-wide modulation of the buses (from the matrix): sends and levels, −1..1 added.
#[derive(Clone, Copy, Debug, Default)]
pub struct RackMods {
    pub send: [f32; N_BUSES],
    pub level: [f32; N_BUSES],
}

pub struct Rack {
    buses: Vec<BusX>,
    sr: f32,
    hb: Box<Halfband>,
    a_into_b: bool,
    /// Samples a bus stays awake after its input stops (its longest tail).
    tail: usize,
}

impl Default for Rack {
    fn default() -> Self {
        Rack { buses: Vec::new(), sr: 48_000.0, hb: Box::new(Halfband::new()), a_into_b: false, tail: 0 }
    }
}

#[inline]
fn one_pole(s: &mut f32, x: f32, a: f32) -> f32 {
    *s = flush(*s + (x - *s) * a);
    *s
}

impl Rack {
    /// Allocates both buses for `sr` (off the audio thread).
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        let n = (LONG_S * sr) as usize + 8;
        self.buses = (0..N_BUSES)
            .map(|_| {
                let mut verb = Box::new(Fdn::new(sr, 0.12));
                verb.set_lengths(&VERB_MS);
                verb.snap();
                BusX {
                    slots: (0..BUS_SLOTS).map(|_| Slot::new(sr)).collect(),
                    delay: [DelayLine::new(n), DelayLine::new(n)],
                    delay_slot: None,
                    verb_slot: None,
                    verb,
                    verb_decay: 0.0,
                    verb_tone: -1.0,
                    split: 0,
                    xo: [[Svf::default(); 4]; 2],
                    xo_c: SvfCoefs::default(),
                    send: Ramp::default(),
                    level: Ramp::default(),
                    quiet: usize::MAX / 2,
                }
            })
            .collect();
        self.tail = (12.0 * sr) as usize;
    }

    pub fn reset(&mut self) {
        for b in self.buses.iter_mut() {
            b.slots.iter_mut().for_each(Slot::reset);
            b.delay.iter_mut().for_each(DelayLine::clear);
            b.verb.clear();
            b.xo = [[Svf::default(); 4]; 2];
            b.quiet = usize::MAX / 2;
        }
    }

    /// Whether any bus sends or still rings.
    pub fn active(&self, p: &[f32], m: &RackMods) -> bool {
        (0..self.buses.len()).any(|i| self.buses[i].quiet < self.tail || self.buses[i].send.v > 0.0 || send_of(p, m, i) > 0.0)
    }

    /// New settings for the next `len` samples (`p`: the smoothed values).
    pub fn set(&mut self, p: &[f32], m: &RackMods, len: u32, bpm: f64, a_into_b: bool) {
        let sr = self.sr;
        self.a_into_b = a_into_b;
        for (i, bus) in self.buses.iter_mut().enumerate() {
            let send = send_of(p, m, i);
            bus.send.to(send, len, false);
            let lvl = crate::dsp::db_to_gain(p[busx(i) + bx::LEVEL]) * (1.0 + m.level[i]).clamp(0.0, 2.0);
            bus.level.to(lvl, len, false);
            bus.split = p[busx(i) + bx::SPLIT].round() as u8;
            let fc = p[busx(i) + bx::SPLIT_HZ].clamp(20.0, 0.45 * sr);
            bus.xo_c = SvfCoefs::new(fc, std::f32::consts::FRAC_1_SQRT_2, sr);
            bus.delay_slot = None;
            bus.verb_slot = None;
            for s in 0..BUS_SLOTS {
                let want = p[bus_slot(i, s, bx::S_TYPE)].round().clamp(0.0, module::GAIN as f32) as u8;
                let sl = &mut bus.slots[s];
                sl.want = want;
                if sl.typ == module::DELAY && bus.delay_slot.is_none() {
                    bus.delay_slot = Some(s);
                }
                if sl.typ == module::REVERB && bus.verb_slot.is_none() {
                    bus.verb_slot = Some(s);
                }
                let a = p[bus_slot(i, s, bx::S_A)] * 0.01;
                let b = p[bus_slot(i, s, bx::S_B)] * 0.01;
                sl.a.to(a, len, false);
                sl.b.to(b, len, false);
                sl.mix.to(p[bus_slot(i, s, bx::S_MIX)] * 0.01, len, false);
                match sl.typ {
                    module::LOWPASS | module::HIGHPASS | module::BANDPASS => {
                        let fc = 20.0 * 1000f32.powf(a);
                        sl.coef = SvfCoefs::new(fc, 0.5 + 11.5 * b * b, sr);
                    }
                    module::DELAY => {
                        // the delay time in samples rides in `hold_t`
                        let k = ((a * (DELAY_BEATS.len() - 1) as f32).round() as usize).min(DELAY_BEATS.len() - 1);
                        sl.hold_t = ((DELAY_BEATS[k] * 60.0 / bpm.clamp(40.0, 999.0)) as f32 * sr).min(LONG_S * sr - 4.0);
                    }
                    _ => {}
                }
            }
            if let Some(s) = bus.verb_slot {
                let a = p[bus_slot(i, s, bx::S_A)] * 0.01;
                let b = p[bus_slot(i, s, bx::S_B)] * 0.01;
                let t = 0.3 * 30f32.powf(a);
                if (t - bus.verb_decay).abs() > 0.01 || (b - bus.verb_tone).abs() > 0.01 {
                    bus.verb_decay = t;
                    bus.verb_tone = b;
                    let hi = t * (0.25 + 0.75 * b);
                    bus.verb.set_decay(&Decay { t_low: t * 1.1, t_mid: t, t_high: hi, ..Decay::default() });
                }
            }
        }
    }

    /// Takes the voices' sum `l`/`r` (one chunk) and adds the buses' returns into it; the
    /// Suite slots placed on a bus run on its return.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], suite: &mut SuiteSlots, ctx: &ProcessCtx) {
        let n = l.len();
        debug_assert!(n <= 256);
        let sr = self.sr;
        // each bus's return (A's moves into B's input when A feeds B)
        let mut rets = [[[0f32; 256]; 2]; N_BUSES];
        let a_into_b = self.a_into_b;
        for bi in 0..self.buses.len() {
            if bi == 1 && a_into_b && suite.busy(place::BUS_A) {
                let [ra, _] = &mut rets;
                let [al, ar] = ra;
                suite.process_at(place::BUS_A, &mut al[..n], &mut ar[..n], ctx);
            }
            let (lo, hi) = rets.split_at_mut(1);
            let (ret, mut prev) = if bi == 0 { (&mut lo[0], None) } else { (&mut hi[0], Some(&mut lo[0])) };
            let bus = &mut self.buses[bi];
            let hb = &self.hb;
            let mut any = false;
            for i in 0..n {
                let s = bus.send.step();
                let mut x = [l[i] * s, r[i] * s];
                if a_into_b {
                    if let Some(prev) = prev.as_deref_mut() {
                        x[0] += prev[0][i];
                        x[1] += prev[1][i];
                        prev[0][i] = 0.0;
                        prev[1][i] = 0.0;
                    }
                }
                if x[0] != 0.0 || x[1] != 0.0 {
                    any = true;
                }
                let lvl = bus.level.step();
                if bus.quiet >= self.tail && x[0] == 0.0 && x[1] == 0.0 {
                    // asleep: skip the slots (their ramps still move)
                    for sl in bus.slots.iter_mut() {
                        sl.a.step();
                        sl.b.step();
                        sl.mix.step();
                    }
                    continue;
                }
                // the split: `w` is what the slots process, `dry` passes
                let (mut w, dry) = split(bus, x);
                for si in 0..BUS_SLOTS {
                    let owns_delay = bus.delay_slot == Some(si);
                    let owns_verb = bus.verb_slot == Some(si);
                    let sl = &mut bus.slots[si];
                    let a = sl.a.step();
                    let b = sl.b.step();
                    let mix = sl.mix.step();
                    // fade towards the wanted module; switch at silence
                    let step = 1.0 / (FADE_S * sr);
                    if sl.want != sl.typ {
                        sl.g = (sl.g - step).max(0.0);
                        if sl.g == 0.0 {
                            sl.typ = sl.want;
                            sl.reset();
                        }
                    } else if sl.typ != module::OFF && sl.g < 1.0 {
                        sl.g = (sl.g + step).min(1.0);
                    }
                    if sl.typ == module::OFF || sl.g == 0.0 {
                        continue;
                    }
                    let y = run(
                        sl,
                        w,
                        a,
                        b,
                        sr,
                        hb,
                        if owns_delay { Some(&mut bus.delay) } else { None },
                        if owns_verb { Some(&mut bus.verb) } else { None },
                    );
                    let k = mix * sl.g;
                    w = [w[0] + (y[0] - w[0]) * k, w[1] + (y[1] - w[1]) * k];
                }
                let _ = dry;
                let out = join(bus.split, w);
                ret[0][i] += out[0] * lvl;
                ret[1][i] += out[1] * lvl;
            }
            bus.quiet = if any { 0 } else { bus.quiet.saturating_add(n) };
        }
        if !a_into_b && suite.busy(place::BUS_A) {
            let [al, ar] = &mut rets[0];
            suite.process_at(place::BUS_A, &mut al[..n], &mut ar[..n], ctx);
        }
        if suite.busy(place::BUS_B) {
            let [bl, br] = &mut rets[1];
            suite.process_at(place::BUS_B, &mut bl[..n], &mut br[..n], ctx);
        }
        for i in 0..n {
            l[i] += rets[0][0][i] + rets[1][0][i];
            r[i] += rets[0][1][i] + rets[1][1][i];
        }
    }
}

fn send_of(p: &[f32], m: &RackMods, i: usize) -> f32 {
    (p[busx(i) + bx::SEND] * 0.01 + m.send[i]).clamp(0.0, 1.0)
}

/// The 16 tank lines for the bus reverb (ms; a small-to-medium room).
const VERB_MS: [f32; LINES] = [29.7, 33.1, 37.1, 41.1, 43.7, 47.9, 53.3, 57.1, 61.3, 64.7, 67.9, 71.3, 73.9, 77.1, 81.7, 89.3];

/// (processed part, dry part) of a bus input for its split mode.
#[inline]
fn split(bus: &mut BusX, x: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    match bus.split {
        1 | 2 => {
            // Linkwitz–Riley 24 dB/oct: the low and high bands sum flat (to an all-pass)
            let c = &bus.xo_c;
            let mut lo = [0f32; 2];
            let mut hi = [0f32; 2];
            for ch in 0..2 {
                let s = &mut bus.xo[ch];
                let a = s[0].tick(c, x[ch]).0;
                lo[ch] = s[1].tick(c, a).0;
                let b = s[2].tick(c, x[ch]).2;
                hi[ch] = s[3].tick(c, b).2;
            }
            if bus.split == 1 {
                (lo, hi)
            } else {
                (hi, lo)
            }
        }
        3 => {
            let m = 0.5 * (x[0] + x[1]);
            let s = 0.5 * (x[0] - x[1]);
            ([m, m], [s, -s])
        }
        4 => {
            let m = 0.5 * (x[0] + x[1]);
            let s = 0.5 * (x[0] - x[1]);
            ([s, -s], [m, m])
        }
        _ => (x, [0.0; 2]),
    }
}

/// The bus return: the processed part (a processed mid returns as mid, a side as side).
#[inline]
fn join(split: u8, w: [f32; 2]) -> [f32; 2] {
    match split {
        3 => {
            let m = 0.5 * (w[0] + w[1]);
            [m, m]
        }
        4 => {
            let s = 0.5 * (w[0] - w[1]);
            [s, -s]
        }
        _ => w,
    }
}

/// One stereo sample through one slot's module.
#[inline]
#[allow(clippy::too_many_arguments)]
fn run(
    sl: &mut Slot,
    x: [f32; 2],
    a: f32,
    b: f32,
    sr: f32,
    hb: &Halfband,
    delay: Option<&mut [DelayLine; 2]>,
    verb: Option<&mut Box<Fdn>>,
) -> [f32; 2] {
    let mut y = x;
    match sl.typ {
        module::DRIVE => {
            let g = (a * 30.0f32.ln()).exp();
            let tone = 0.05 + 0.9 * b;
            let ta = 1.0 - (-std::f32::consts::TAU * (800.0 * 20f32.powf(tone)).min(0.45 * sr) / sr).exp();
            for c in 0..2 {
                let d = sl.os[c].process(x[c], hb, |s| saturate_tanh(s * g));
                let comp = 1.0 / g.sqrt();
                y[c] = one_pole(&mut sl.tone[c], d * comp, ta);
            }
        }
        module::CRUSH => {
            let bits = 16.0 - 13.0 * a;
            let q = 2f32.powf(bits - 1.0);
            let hold = 1.0 + 31.0 * b * b;
            sl.hold_t += 1.0;
            let take = sl.hold_t >= hold;
            if take {
                sl.hold_t -= hold;
            }
            for c in 0..2 {
                if take {
                    sl.hold[c] = (x[c] * q).round() / q;
                }
                y[c] = sl.hold[c];
            }
        }
        module::LOWPASS | module::HIGHPASS | module::BANDPASS => {
            for c in 0..2 {
                let (lo, bp, hi) = sl.svf[c].tick(&sl.coef, x[c]);
                y[c] = match sl.typ {
                    module::LOWPASS => lo,
                    module::HIGHPASS => hi,
                    _ => bp,
                };
            }
        }
        module::TILT => {
            let t = (a - 0.5) * 2.0; // −1..1: dark..bright, ±12 dB
            let fa = 1.0 - (-std::f32::consts::TAU * (200.0 * 20f32.powf(b)) / sr).exp();
            let gl = crate::dsp::db_to_gain(-12.0 * t);
            let gh = crate::dsp::db_to_gain(12.0 * t);
            for c in 0..2 {
                let lo = one_pole(&mut sl.tone[c], x[c], fa);
                y[c] = lo * gl + (x[c] - lo) * gh;
            }
        }
        module::COMB => {
            let d = (1.0 + 19.0 * a * a) * 0.001 * sr;
            let fb = (b - 0.5) * 1.9;
            for c in 0..2 {
                let dc = d * if c == 1 { 1.07 } else { 1.0 };
                let z = sl.short[c].read_lin(dc.max(1.0));
                let v = x[c] + fb * soft_limit(z);
                sl.short[c].push(flush(v));
                y[c] = 0.5 * (x[c] + z);
            }
        }
        module::CHORUS => {
            let rate = 0.1 + 3.0 * b;
            sl.lfo += rate / sr;
            sl.lfo -= sl.lfo.floor();
            let depth = (0.5 + 6.0 * a) * 0.001 * sr;
            let base = 0.007 * sr;
            for c in 0..2 {
                let mut acc = 0.0;
                for v in 0..3 {
                    let ph = sl.lfo + v as f32 / 3.0 + c as f32 * 0.25;
                    let d = base + depth * (0.5 + 0.5 * (std::f32::consts::TAU * ph).sin());
                    acc += sl.short[c].read_lin(d);
                }
                sl.short[c].push(x[c]);
                y[c] = acc * (1.0 / 3.0);
            }
        }
        module::PHASER => {
            let rate = 0.05 + 2.0 * b * b;
            sl.lfo += rate / sr;
            sl.lfo -= sl.lfo.floor();
            for c in 0..2 {
                let ph = sl.lfo + c as f32 * 0.25;
                let f = 200.0 * 20f32.powf(0.5 + 0.5 * (std::f32::consts::TAU * ph).sin());
                let t = (std::f32::consts::PI * f.min(0.45 * sr) / sr).tan();
                let k = (t - 1.0) / (t + 1.0);
                let mut v = x[c] + 0.7 * a * soft_limit(sl.fb[c]);
                for s in sl.ap[c].iter_mut() {
                    let o = k * v + *s;
                    *s = flush(v - k * o);
                    v = o;
                }
                sl.fb[c] = flush(v);
                y[c] = 0.5 * (x[c] + v);
            }
        }
        module::DELAY => {
            if let Some(dl) = delay {
                let d = sl.hold_t.max(2.0);
                let fb = 0.9 * b;
                // ping-pong: each channel's echo feeds the other
                let zl = dl[0].read_cubic(d);
                let zr = dl[1].read_cubic(d);
                dl[0].push(flush(0.5 * (x[0] + x[1]) + fb * soft_limit(zr)));
                dl[1].push(flush(fb * soft_limit(zl)));
                y = [x[0] + zl, x[1] + zr];
            }
        }
        module::REVERB => {
            if let Some(v) = verb {
                let (a1, b1) = v.tick(x[0], x[1]);
                y = [x[0] + a1, x[1] + b1];
            }
        }
        module::WIDTH => {
            let w = 2.0 * a;
            let m = 0.5 * (x[0] + x[1]);
            let s = 0.5 * (x[0] - x[1]) * w;
            y = [m + s, m - s];
        }
        module::SQUASH => {
            // a feed-forward compressor: amount sets threshold and ratio, tone the speed
            let lvl = x[0].abs().max(x[1].abs());
            let att = 1.0 - (-1.0 / ((0.001 + 0.02 * b) * sr)).exp();
            let rel = 1.0 - (-1.0 / ((0.05 + 0.4 * b) * sr)).exp();
            sl.env = flush(sl.env + (lvl - sl.env) * if lvl > sl.env { att } else { rel });
            let thr = crate::dsp::db_to_gain(-30.0 * a);
            let ratio = 1.0 + 9.0 * a;
            let g = if sl.env > thr { (sl.env / thr).powf(1.0 / ratio - 1.0) } else { 1.0 };
            let makeup = crate::dsp::db_to_gain(12.0 * a * (1.0 - 1.0 / ratio));
            y = [x[0] * g * makeup, x[1] * g * makeup];
        }
        module::GAIN => {
            let g = crate::dsp::db_to_gain(-24.0 + 36.0 * a);
            let pan = (b - 0.5) * 2.0;
            y = [x[0] * g * (1.0 - pan).min(1.0), x[1] * g * (1.0 + pan).min(1.0)];
        }
        _ => {}
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_sum_flat() {
        // the LR4 bands sum to an all-pass: a sine at any frequency keeps its level
        let sr = 48_000.0;
        let c = SvfCoefs::new(250.0, std::f32::consts::FRAC_1_SQRT_2, sr);
        for f in [40.0f32, 250.0, 2000.0] {
            let mut s = [Svf::default(); 4];
            let mut pk = 0f32;
            for i in 0..48_000 {
                let x = (std::f32::consts::TAU * f * i as f32 / sr).sin();
                let a = s[0].tick(&c, x).0;
                let lo = s[1].tick(&c, a).0;
                let b = s[2].tick(&c, x).2;
                let hi = s[3].tick(&c, b).2;
                if i > 24_000 {
                    pk = pk.max((lo + hi).abs());
                }
            }
            assert!((pk - 1.0).abs() < 0.01, "{f} Hz: {pk}");
        }
    }
}
