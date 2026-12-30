//! Vertex's oscillators: one [`OscUnit`] per oscillator slot of a voice, in one of the modes
//! built so far (**Wavetable**, **Analog**, **FM**; later modes join the [`mode`] list), with
//! unison up to 16, two warps and the cross-oscillator modulation sources.
//!
//! - **Wavetable** reads the factory tables (`shared::wavetable`), alias-free by construction,
//!   with the position crossfading neighbouring frames (or stepping) and a position spread
//!   across the unison voices.
//! - **Analog** plays band-limited classic waves from single-frame mip tables (saw, and the
//!   square and pulse as the difference of two saws, so PWM is alias-free too; triangle and
//!   sine), with hard sync to the voice's pitch (the reset is corrected with a polyBLEP, the
//!   output runs one sample late for it) and per-voice drift.
//! - **FM** runs four sine operators in one of 12 layouts, with ratios, levels, a decay per
//!   operator and feedback on operator 4 (phase modulation, so it is through-zero).
//!
//! The 18 live warps bend the read phase (Sync, Window, Bend ±, Pulse, Asym ±, Mirror,
//! Squeeze, PD, FM, PM) or the output (Flip, Quantize, Remap, Fold, AM, RM; Window also
//! shapes the output). Each warp has an amount and a dry/wet mix. A phase warp that compresses
//! the cycle raises the harmonics read, so the table's mip level is picked for the compressed
//! rate; the jump and corner a phase warp makes where the cycle wraps get a polyBLEP and a
//! polyBLAMP (so the Wavetable path, like Analog, runs one sample late). Warps, FM and sync run oversampled 2× (Quality) or 4× (High) through half-band
//! decimators; Eco runs them at 1×.
//!
//! A unit keeps two complete states: a change of mode, table, unison count, warp type, wave,
//! layout or oversampling starts in the spare state (phases carried over) and the output
//! crossfades into it over 20 ms.

use crate::dsp::flush;
use crate::dsp::shared::osc::{fast_sin, Decim2, Drift, Halfband, SINE_N};
use crate::dsp::shared::wavetable::{tables as tb, Mip, Table};

use super::params::{MAX_UNISON, N_OPS};

pub mod mode {
    pub const WAVETABLE: u8 = 0;
    pub const ANALOG: u8 = 1;
    pub const FM: u8 = 2;
    // 3–9 are the M2 modes (`super::modes`); Input (10) is M3
}

pub mod warp {
    pub const OFF: u8 = 0;
    pub const SYNC: u8 = 1;
    pub const WINDOW: u8 = 2;
    pub const BEND_UP: u8 = 3;
    pub const BEND_DOWN: u8 = 4;
    pub const PULSE: u8 = 5;
    pub const ASYM_UP: u8 = 6;
    pub const ASYM_DOWN: u8 = 7;
    pub const FLIP: u8 = 8;
    pub const MIRROR: u8 = 9;
    pub const QUANTIZE: u8 = 10;
    pub const REMAP: u8 = 11;
    pub const FOLD: u8 = 12;
    pub const SQUEEZE: u8 = 13;
    pub const PD: u8 = 14;
    pub const FM: u8 = 15;
    pub const PM: u8 = 16;
    pub const AM: u8 = 17;
    pub const RM: u8 = 18;

    /// Whether warp `w` acts on the read phase.
    pub fn is_phase(w: u8) -> bool {
        matches!(w, SYNC | WINDOW | BEND_UP | BEND_DOWN | PULSE | ASYM_UP | ASYM_DOWN | MIRROR | SQUEEZE | PD | PM)
    }
}

pub mod wave {
    pub const SAW: u8 = 0;
    pub const SQUARE: u8 = 1;
    pub const PULSE: u8 = 2;
    pub const TRIANGLE: u8 = 3;
    pub const SINE: u8 = 4;
    /// A saw shaped into a slightly sloped square (the acid line's square).
    pub const ACID_SQUARE: u8 = 5;
}

pub mod umode {
    pub const LINEAR: u8 = 0;
    pub const SUPER: u8 = 1;
    pub const STACK: u8 = 2;
    pub const FIFTHS: u8 = 3;
    pub const CHORD: u8 = 4;
}

/// The FM layouts: for each, the bit mask of operators modulating operators 1..4, and the
/// carriers (bit k = operator k+1).
pub const ALGS: [([u8; 4], u8); 12] = [
    ([0b0010, 0b0100, 0b1000, 0], 0b0001),
    ([0b0010, 0b1100, 0, 0], 0b0001),
    ([0b0110, 0, 0b1000, 0], 0b0001),
    ([0b1110, 0, 0, 0], 0b0001),
    ([0b0010, 0, 0b1000, 0], 0b0101),
    ([0b1000, 0b1000, 0b1000, 0], 0b0111),
    ([0b0010, 0b0100, 0, 0], 0b1001),
    ([0b0010, 0, 0, 0], 0b1101),
    ([0b0010, 0b1000, 0b1000, 0], 0b0101),
    ([0b0110, 0b1000, 0b1000, 0], 0b0001),
    ([0b1000, 0b1000, 0, 0], 0b0111),
    ([0, 0, 0, 0], 0b1111),
];

/// The discrete settings of an oscillator: a change crossfades.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct OscCfg {
    pub on: bool,
    pub mode: u8,
    pub uni: u8,
    pub umode: u8,
    pub table: u8,
    pub stepped: bool,
    pub w1: u8,
    pub w2: u8,
    pub msrc: u8,
    pub wave: u8,
    pub alg: u8,
    /// Oversampling: 1, 2 or 4.
    pub os: u8,
}

impl OscCfg {
    /// Whether this setting wants oversampling (when the quality allows it).
    pub fn wants_os(&self, sync: bool) -> bool {
        self.on && (self.mode == mode::FM || self.w1 != warp::OFF || self.w2 != warp::OFF || (self.mode == mode::ANALOG && sync))
    }
}

/// A value that glides linearly to the next control step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ramp {
    pub v: f32,
    pub d: f32,
}

impl Ramp {
    #[inline]
    pub fn to(&mut self, target: f32, len: u32, snap: bool) {
        if snap || len == 0 {
            self.v = target;
            self.d = 0.0;
        } else {
            self.d = (target - self.v) / len as f32;
        }
    }
    #[inline]
    pub fn step(&mut self) -> f32 {
        let v = self.v;
        self.v += self.d;
        v
    }
}

/// The continuous inputs of an oscillator, set at each control step and glided per sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct OscCtl {
    /// Per unison voice: phase increment (cycles per output sample) and left/right gains.
    pub inc: [Ramp; MAX_UNISON],
    pub gl: [Ramp; MAX_UNISON],
    pub gr: [Ramp; MAX_UNISON],
    /// Per unison voice: offset of the table position (frames).
    pub pos_off: [f32; MAX_UNISON],
    /// Table position in frames.
    pub pos: Ramp,
    pub w1: Ramp,
    pub w2: Ramp,
    pub m1: f32,
    pub m2: f32,
    pub pw: Ramp,
    /// Sync ratio (≥ 1).
    pub sync: Ramp,
    /// FM: operator ratios (static per step), levels × decay envelopes (glided), feedback.
    pub ratio: [f32; N_OPS],
    pub op: [Ramp; N_OPS],
    pub fb: Ramp,
    /// Mip pairs for this step: the plain read and the read after the phase warps.
    pub mip: Mip,
    pub mip_w: Mip,
}

impl OscCtl {
    /// Steps every ramp once (an M2 mode playing while the M1 unit is silent).
    #[inline]
    pub fn step_all(&mut self) {
        for u in 0..MAX_UNISON {
            self.inc[u].step();
            self.gl[u].step();
            self.gr[u].step();
        }
        self.pos.step();
        self.w1.step();
        self.w2.step();
        self.pw.step();
        self.sync.step();
        self.fb.step();
        for o in self.op.iter_mut() {
            o.step();
        }
    }
}

/// One unison voice's running state.
#[derive(Clone, Copy, Debug, Default)]
struct Uni {
    /// Master phase (the voice's pitch) and the slave phase (sync, PWM partner).
    p: f32,
    s: f32,
    /// Analog and Wavetable: the output held back one sample (for the polyBLEP at a reset).
    held: f32,
    /// FM operator phases and operator 4's last two outputs (feedback).
    op: [f32; N_OPS],
    fb: [f32; 2],
    drift: Option<DriftCell>,
}

#[derive(Clone, Copy, Debug)]
struct DriftCell(Drift);

/// One complete oscillator state (one side of a unit).
#[derive(Clone, Copy, Debug, Default)]
struct Side {
    cfg: OscCfg,
    uni: [Uni; MAX_UNISON],
    /// Decimators: stage 1 (4× → 2×) and stage 2 (2× → 1×), left and right.
    dec: [Decim2; 4],
}

/// Crossfade time between two oscillator settings.
const XFADE_S: f32 = 0.02;

/// Everything a unit reads per sample that it does not own.
pub struct OscEnv<'a> {
    pub tables: &'a [Table],
    /// The user tables (choices after the factory tables).
    pub user: &'a [Table],
    pub hb: &'a Halfband,
    pub sine: &'a [f32; SINE_N + 1],
    /// Last output sample of each source (Osc A–F, Sub, Noise), −1..1.
    pub mods: &'a [f32; 8],
    pub sr: f32,
}

/// One oscillator slot of a voice.
#[derive(Clone, Copy, Debug, Default)]
pub struct OscUnit {
    sides: [Side; 2],
    cur: usize,
    xf: f32,
}

#[inline]
fn wrap(p: f32) -> f32 {
    p - p.floor()
}

/// Harmonic multiplier of a phase warp at amount `a` (its steepest slope), for the mip pick.
pub fn warp_mult(w: u8, a: f32) -> f32 {
    match w {
        warp::SYNC | warp::WINDOW => 1.0 + 15.0 * a,
        warp::BEND_UP | warp::BEND_DOWN => 1.0 + 4.0 * a,
        warp::PULSE => 1.0 / (1.0 - 0.95 * a),
        warp::ASYM_UP | warp::ASYM_DOWN => 1.0 / (1.0 - 0.9 * a),
        warp::MIRROR => 2.0,
        warp::SQUEEZE => 1.0 + 3.0 * a,
        warp::PD => 1.0 + 0.95 * a,
        warp::PM | warp::FM => 1.0 + 2.0 * a,
        _ => 1.0,
    }
}

/// A phase warp of `p` at amount `a` (`m` is the modulation source for PM).
#[inline]
fn phase_warp(w: u8, p: f32, a: f32, m: f32) -> f32 {
    match w {
        warp::SYNC | warp::WINDOW => wrap(p * (1.0 + 15.0 * a)),
        warp::BEND_UP => p.powf(1.0 + 4.0 * a),
        warp::BEND_DOWN => 1.0 - (1.0 - p).powf(1.0 + 4.0 * a),
        warp::PULSE => {
            let w = 1.0 - 0.95 * a;
            if p < w {
                p / w
            } else {
                0.0
            }
        }
        warp::ASYM_UP | warp::ASYM_DOWN => {
            let m = if w == warp::ASYM_UP { 0.5 + 0.45 * a } else { 0.5 - 0.45 * a };
            if p < m {
                0.5 * p / m
            } else {
                0.5 + 0.5 * (p - m) / (1.0 - m)
            }
        }
        warp::MIRROR => {
            let q = if p < 0.5 { 2.0 * p } else { 2.0 - 2.0 * p };
            p + (q - p) * a
        }
        warp::SQUEEZE => {
            let d = p - 0.5;
            0.5 + 0.5 * d.signum() * (2.0 * d.abs()).powf(1.0 + 3.0 * a)
        }
        warp::PD => p - a * 0.95 * (std::f32::consts::TAU * p).sin() / std::f32::consts::TAU,
        warp::PM => wrap(p + a * m),
        _ => p,
    }
}

/// An output warp of `y` at amount `a` (`p0` the unwarped phase, `m` the modulation source).
#[inline]
fn amp_warp(w: u8, y: f32, a: f32, p0: f32, m: f32) -> f32 {
    match w {
        warp::WINDOW => y * (std::f32::consts::PI * p0).sin(),
        warp::FLIP => {
            if p0 > 1.0 - a {
                -y
            } else {
                y
            }
        }
        warp::QUANTIZE => {
            let lv = 2f32.powf(8.0 * (1.0 - a)) + 1.0;
            (y * lv).round() / lv
        }
        warp::REMAP => {
            // an S-curve that grows towards a square-ish shape
            let k = 1.0 + 6.0 * a;
            let t = (y * k).tanh();
            t / k.tanh()
        }
        warp::FOLD => {
            let x = y * (1.0 + 7.0 * a);
            // triangle fold into −1..1
            let t = wrap((x + 1.0) * 0.25);
            1.0 - 4.0 * (t - 0.5).abs()
        }
        warp::AM => y * (1.0 - a + a * (0.5 + 0.5 * m)),
        warp::RM => y + (y * m - y) * a,
        _ => y,
    }
}

// Test-only old read expression, so the full oscillator can be compared without
// copying or replacing its phase advance, oversampling, transitions, or decimators.
#[cfg(test)]
thread_local! { static REFERENCE_PHASE_READS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

#[inline]
fn mix_phase_read(y: f32, mix: f32, p: f32, mip: Mip, read: impl Fn(f32, Mip) -> f32) -> f32 {
    #[cfg(test)]
    if REFERENCE_PHASE_READS.with(|v| v.get()) {
        return read(p, mip) + (y - read(p, mip)) * mix;
    }
    // The table is immutable: the two original reads had identical arguments and bits.
    let dry = read(p, mip);
    dry + (y - dry) * mix
}

impl Side {
    /// The output warps of a mode whose phase warps do not apply (Analog, FM).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn out_warps(cfg: &OscCfg, k: &OscCtl, mut y: f32, w1a: f32, w2a: f32, p0: f32, m: f32) -> f32 {
        if cfg.w1 != warp::OFF && !warp::is_phase(cfg.w1) {
            y += (amp_warp(cfg.w1, y, w1a, p0, m) - y) * k.m1;
        }
        if cfg.w2 != warp::OFF && !warp::is_phase(cfg.w2) {
            y += (amp_warp(cfg.w2, y, w2a, p0, m) - y) * k.m2;
        }
        y
    }

    /// Analog wave at phase `p` (with `ps` the slave phase for sync), through `m`.
    #[inline]
    fn analog_wave(cfg: &OscCfg, t: &[Table], m: Mip, p: f32, pw: f32) -> f32 {
        match cfg.wave {
            wave::SAW => t[tb::SAW].read(0, m, p),
            wave::SQUARE => t[tb::SAW].read(0, m, p) - t[tb::SAW].read(0, m, p + 0.5),
            wave::PULSE => {
                let w = pw.clamp(0.01, 0.99);
                t[tb::SAW].read(0, m, p) - t[tb::SAW].read(0, m, p + w)
            }
            wave::TRIANGLE => t[tb::TRI].read(0, m, p),
            wave::ACID_SQUARE => {
                // a square plus a little of the saw it is made from: tops that slope, like a
                // transistor-shaped saw; a linear mix of band-limited waves, so still alias-free
                let s = t[tb::SAW].read(0, m, p);
                (0.8 * (s - t[tb::SAW].read(0, m, p + 0.5)) + 0.3 * s) * (1.0 / 1.1)
            }
            _ => t[tb::SINE].read(0, m, p),
        }
    }

    /// One sub-sample of unison voice `u` (increment `inc` per sub-sample). Returns the raw
    /// sample (−1..1-ish).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn uni_tick(
        &mut self,
        u: usize,
        inc: f32,
        k: &OscCtl,
        w1a: f32,
        w2a: f32,
        pw: f32,
        sync: f32,
        ops: &[f32; N_OPS],
        fb: f32,
        env: &OscEnv,
    ) -> f32 {
        let cfg = self.cfg;
        let m = env.mods[cfg.msrc as usize & 7];
        let st = &mut self.uni[u];
        // phase advance (the FM warp modulates the increment: through zero)
        let mut di = inc;
        if cfg.w1 == warp::FM {
            di *= 1.0 + 4.0 * w1a * m;
        }
        if cfg.w2 == warp::FM {
            di *= 1.0 + 4.0 * w2a * m;
        }
        match cfg.mode {
            mode::FM => {
                let (mods, car) = ALGS[cfg.alg as usize % ALGS.len()];
                let mut out = [0f32; N_OPS];
                let mut sum = 0.0;
                let mut ncar = 0.0f32;
                for opi in (0..N_OPS).rev() {
                    st.op[opi] = wrap(st.op[opi] + di * k.ratio[opi]);
                    let mut pm = 0.0;
                    let mask = mods[opi];
                    for (j, o) in out.iter().enumerate().take(N_OPS) {
                        if mask & (1 << j) != 0 {
                            pm += *o;
                        }
                    }
                    if opi == 3 {
                        pm += fb * 0.5 * (st.fb[0] + st.fb[1]);
                    }
                    let carrier = car & (1 << opi) != 0;
                    let s = fast_sin(env.sine, st.op[opi] + pm);
                    if carrier {
                        sum += s * ops[opi];
                        ncar += 1.0;
                    }
                    // as a modulator its level is a depth of up to two cycles of phase
                    out[opi] = s * ops[opi] * 2.0;
                    if opi == 3 {
                        st.fb[1] = st.fb[0];
                        st.fb[0] = s;
                    }
                }
                let y = if ncar > 0.0 { sum / ncar.sqrt() } else { 0.0 };
                Self::out_warps(&cfg, k, y, w1a, w2a, st.op[0], m)
            }
            mode::ANALOG => {
                let t = env.tables;
                st.p += di;
                let mut wrapped_at = -1.0;
                if st.p >= 1.0 || st.p < 0.0 {
                    let f = st.p.floor();
                    st.p -= f;
                    if di > 0.0 {
                        wrapped_at = st.p / di;
                    }
                }
                let si = di * sync;
                let before = st.s + si;
                if wrapped_at >= 0.0 && sync > 1.0001 {
                    // hard sync: the slave restarts where the master wrapped; the jump is
                    // band-limited by a polyBLEP spread over this and the held sample
                    let t_since = wrapped_at.clamp(0.0, 1.0);
                    let at_reset = wrap(before - si * t_since);
                    let after = wrap(si * t_since);
                    let ya = Self::analog_wave(&cfg, t, k.mip_w, at_reset, pw);
                    let yb = Self::analog_wave(&cfg, t, k.mip_w, 0.0, pw);
                    let h = yb - ya;
                    st.s = after;
                    let y = Self::analog_wave(&cfg, t, k.mip_w, st.s, pw);
                    let out = st.held + h * 0.5 * t_since * t_since;
                    st.held = y - h * 0.5 * (1.0 - t_since) * (1.0 - t_since);
                    return Self::out_warps(&cfg, k, out, w1a, w2a, st.p, m);
                }
                st.s = wrap(before);
                let y =
                    if sync > 1.0001 { Self::analog_wave(&cfg, t, k.mip_w, st.s, pw) } else { Self::analog_wave(&cfg, t, k.mip, st.p, pw) };
                let out = st.held;
                st.held = y;
                // phase warps do not apply to Analog (its sync is its phase shaping); output warps do
                Self::out_warps(&cfg, k, out, w1a, w2a, st.p, m)
            }
            _ => {
                let tab = pick_table(env.tables, env.user, cfg.table);
                let before = st.p;
                st.p = wrap(st.p + di);
                let p0 = st.p;
                let pos = k.pos.v + k.pos_off[u];
                let ph1 = warp::is_phase(cfg.w1);
                let ph2 = warp::is_phase(cfg.w2);
                let eval = |p0: f32| -> f32 {
                    let read = |p: f32, mp: Mip| tab.read_pos(pos, cfg.stepped, mp, p);
                    let mut y;
                    if ph1 || ph2 {
                        let p1 = if ph1 { phase_warp(cfg.w1, p0, w1a, m) } else { p0 };
                        let p2 = if ph2 { phase_warp(cfg.w2, p1, w2a, m) } else { p1 };
                        y = read(p2, k.mip_w);
                        if ph2 && k.m2 < 0.999 {
                            let m1p = if ph1 { k.mip_w } else { k.mip };
                            y = mix_phase_read(y, k.m2, p1, m1p, &read);
                        }
                        if ph1 && k.m1 < 0.999 {
                            y = mix_phase_read(y, k.m1, p0, k.mip, &read);
                        }
                    } else {
                        y = read(p0, k.mip);
                    }
                    if cfg.w1 == warp::WINDOW || !ph1 {
                        y += (amp_warp(cfg.w1, y, w1a, p0, m) - y) * k.m1;
                    }
                    if cfg.w2 == warp::WINDOW || !ph2 {
                        y += (amp_warp(cfg.w2, y, w2a, p0, m) - y) * k.m2;
                    }
                    y
                };
                let y = eval(p0);
                // A phase warp that resets or bends its own phase (Sync, Pulse, Bend …) has a
                // jump and a corner where the voice's cycle wraps; both are band-limited, by a
                // polyBLEP and a polyBLAMP spread over this and the held-back sample (the path
                // runs one sample late, like Analog).
                if (ph1 || ph2) && di > 0.0 && p0 < before {
                    let d = (p0 / di).clamp(0.0, 1.0);
                    let end = 1.0 - 1e-6;
                    let eps = 0.25 * di;
                    let (y0, y1) = (eval(0.0), eval(end));
                    let h = y0 - y1;
                    // slope change per sample, from one-sided differences either side
                    let s_after = (eval(eps) - y0) * 4.0;
                    let s_before = (y1 - eval(end - eps)) * 4.0;
                    let ds = s_after - s_before;
                    let e = 1.0 - d;
                    let out = st.held + h * 0.5 * d * d + ds * d * d * d / 6.0;
                    st.held = y - h * 0.5 * e * e + ds * e * e * e / 6.0;
                    return out;
                }
                let out = st.held;
                st.held = y;
                out
            }
        }
    }

    /// One output sample: every unison voice at the oversampled rate, decimated. Returns
    /// (left, right, raw mono for modulation).
    #[inline]
    fn tick(&mut self, k: &OscCtl, w: [f32; 6], ops: &[f32; N_OPS], env: &OscEnv) -> (f32, f32, f32) {
        let [w1a, w2a, pw, sync, fb, _] = w;
        let n = (self.cfg.uni as usize).clamp(1, MAX_UNISON);
        let os = self.cfg.os.max(1) as usize;
        let mut sub = [[0f32; 3]; 4];
        let inv = 1.0 / os as f32;
        for (j, acc) in sub.iter_mut().enumerate().take(os) {
            let _ = j;
            for u in 0..n {
                let y = self.uni_tick(u, k.inc[u].v * inv, k, w1a, w2a, pw, sync, ops, fb, env);
                acc[0] += y * k.gl[u].v;
                acc[1] += y * k.gr[u].v;
                acc[2] += y;
            }
        }
        let raw_scale = 1.0 / n as f32;
        match os {
            1 => (sub[0][0], sub[0][1], sub[0][2] * raw_scale),
            2 => {
                let l = self.dec[2].push(sub[0][0], sub[1][0], env.hb);
                let r = self.dec[3].push(sub[0][1], sub[1][1], env.hb);
                (l, r, sub[1][2] * raw_scale)
            }
            _ => {
                let l0 = self.dec[0].push(sub[0][0], sub[1][0], env.hb);
                let r0 = self.dec[1].push(sub[0][1], sub[1][1], env.hb);
                let l1 = self.dec[0].push(sub[2][0], sub[3][0], env.hb);
                let r1 = self.dec[1].push(sub[2][1], sub[3][1], env.hb);
                let l = self.dec[2].push(l0, l1, env.hb);
                let r = self.dec[3].push(r0, r1, env.hb);
                (l, r, sub[3][2] * raw_scale)
            }
        }
    }
}

/// Table choice `i`: a factory table, or (from the 17th choice on) a user table; a missing user
/// table plays the last factory table.
#[inline]
pub fn pick_table<'a>(factory: &'a [Table], user: &'a [Table], i: u8) -> &'a Table {
    // the bank holds the internal analog shapes after the named tables: user choices count
    // from the named tables' end (M3 fix: choices 16–18 played the internal shapes)
    let nf = crate::dsp::shared::wavetable::FACTORY_NAMES.len().min(factory.len());
    let i = i as usize;
    if i < nf {
        &factory[i]
    } else if let Some(t) = user.get(i - nf) {
        t
    } else {
        &factory[nf - 1]
    }
}

/// A seeded random number in 0..1 (note-on phase scatter).
#[inline]
pub fn hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

impl OscUnit {
    /// A new note: `cfg`, every unison voice at `phase` (0..1) scattered by `rand` (0..1).
    pub fn start(&mut self, cfg: OscCfg, phase: f32, rand: f32, seed: u32) {
        let s = &mut self.sides[0];
        s.cfg = cfg;
        s.dec = [Decim2::default(); 4];
        for (u, st) in s.uni.iter_mut().enumerate() {
            let r = hash01(seed.wrapping_add(u as u32 * 7919));
            let p = wrap(phase + rand * r);
            *st = Uni {
                p,
                s: p,
                held: 0.0,
                op: [p; N_OPS],
                fb: [0.0; 2],
                drift: Some(DriftCell(Drift::new(seed ^ (u as u32 + 1).wrapping_mul(0x6A09_E667)))),
            };
        }
        self.cur = 0;
        self.xf = 1.0;
    }

    pub fn cfg(&self) -> OscCfg {
        self.sides[self.cur].cfg
    }

    /// New discrete settings: the spare side takes the running phases and the output
    /// crossfades into it.
    pub fn set_cfg(&mut self, cfg: OscCfg) {
        let now = self.sides[self.cur].cfg;
        if cfg == now {
            return;
        }
        let next = 1 - self.cur;
        self.sides[next] = self.sides[self.cur];
        if cfg.os != now.os {
            self.sides[next].dec = [Decim2::default(); 4];
        }
        self.sides[next].cfg = cfg;
        self.cur = next;
        self.xf = 0.0;
    }

    /// Advances the unison voices' drift by `n` samples; returns each one's drift (−1..1).
    pub fn drift(&mut self, n: u32, sr: f32, out: &mut [f32; MAX_UNISON]) {
        let s = &mut self.sides[self.cur];
        for (u, st) in s.uni.iter_mut().enumerate() {
            out[u] = st.drift.as_mut().map_or(0.0, |d| d.0.advance(n, sr));
        }
    }

    pub fn active(&self) -> bool {
        self.sides[self.cur].cfg.on || self.xf < 1.0
    }

    /// One output sample (left, right, raw mono). The control ramps step once per call.
    #[inline]
    pub fn tick(&mut self, k: &mut OscCtl, env: &OscEnv) -> (f32, f32, f32) {
        let w = [k.w1.step(), k.w2.step(), k.pw.step(), k.sync.step().max(1.0), k.fb.step(), 0.0];
        let ops = [k.op[0].step(), k.op[1].step(), k.op[2].step(), k.op[3].step()];
        let pos = k.pos.step();
        let _ = pos;
        let cur = self.cur;
        let (mut l, mut r, mut raw) = if self.sides[cur].cfg.on { self.sides[cur].tick(k, w, &ops, env) } else { (0.0, 0.0, 0.0) };
        if self.xf < 1.0 {
            let o = 1 - cur;
            let (a, b, c) = if self.sides[o].cfg.on { self.sides[o].tick(k, w, &ops, env) } else { (0.0, 0.0, 0.0) };
            self.xf = (self.xf + 1.0 / (XFADE_S * env.sr)).min(1.0);
            let x = self.xf;
            l = a + (l - a) * x;
            r = b + (r - b) * x;
            raw = c + (raw - c) * x;
        }
        for u in 0..MAX_UNISON {
            k.inc[u].step();
            k.gl[u].step();
            k.gr[u].step();
        }
        (flush(l), flush(r), raw)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::dsp::shared::osc::sine_table;
    use crate::dsp::shared::wavetable::factory;

    fn render(cfg: OscCfg, hz: f32, sr: f32, n: usize, setup: impl Fn(&mut OscCtl)) -> Vec<f32> {
        let tables = factory();
        let hb = Halfband::new();
        let sine = sine_table();
        let mods = [0f32; 8];
        let env = OscEnv { tables, user: &[], hb: &hb, sine, mods: &mods, sr };
        let mut u = OscUnit::default();
        u.start(cfg, 0.0, 0.0, 1);
        let mut k = OscCtl::default();
        let inc = hz / sr;
        k.inc[0].v = inc;
        k.gl[0].v = 1.0;
        k.gr[0].v = 1.0;
        k.sync.v = 1.0;
        k.mip = Table::levels_for(inc);
        k.mip_w = k.mip;
        k.m1 = 1.0;
        k.m2 = 1.0;
        k.op = [Ramp { v: 1.0, d: 0.0 }; N_OPS];
        k.ratio = [1.0; N_OPS];
        setup(&mut k);
        (0..n).map(|_| u.tick(&mut k, &env).0).collect()
    }

    /// Energy outside the harmonics of `hz` relative to the energy on them, in dB (an FFT of
    /// a Blackman-Harris-windowed render; ±6 bins around each harmonic count as on it), up to
    /// 0.4·rate.
    pub fn alias_snr(x: &[f32], hz: f32, sr: f32) -> f32 {
        use realfft::RealFftPlanner;
        let n = x.len();
        let mut planner = RealFftPlanner::<f64>::new();
        let fwd = planner.plan_fft_forward(n);
        // 4-term Blackman-Harris: sidelobes below −92 dB, so a loud harmonic's leakage is not
        // counted as aliasing
        let w = |i: usize| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos()
        };
        let mut inp: Vec<f64> = x.iter().enumerate().map(|(i, v)| *v as f64 * w(i)).collect();
        let mut spec = fwd.make_output_vec();
        fwd.process(&mut inp, &mut spec).unwrap();
        let bin = sr as f64 / n as f64;
        let (mut on, mut off) = (0f64, 0f64);
        for (i, c) in spec.iter().enumerate().skip(2) {
            let f = i as f64 * bin;
            // the audible band: the half-band decimators pass to 0.4·rate (19.2 kHz at 48 kHz)
            // and fold their transition band above it, as every 2× resampler does
            if f > 0.4 * sr as f64 {
                break;
            }
            let h = f / hz as f64;
            let e = c.norm_sqr();
            if (h - h.round()).abs() * hz as f64 <= 6.0 * bin {
                on += e;
            } else {
                off += e;
            }
        }
        10.0 * (on / off.max(1e-30)).log10() as f32
    }

    #[test]
    fn bitwise_wavetable_phase_mix_matches_original_oscillator() {
        let tables = factory();
        let hb = Halfband::new();
        let sine = sine_table();
        let sr = 48_000.0;
        let mods = [0.0, 0.37, -0.5, 0.8, 0.0, 0.0, 0.0, 0.0];
        let env = OscEnv { tables, user: &[], hb: &hb, sine, mods: &mods, sr };
        for os in [1, 2, 4] {
            for uni in [1, 5, MAX_UNISON as u8] {
                for (w1, w2) in [(warp::SYNC, warp::BEND_DOWN), (warp::PD, warp::PM), (warp::MIRROR, warp::WINDOW)] {
                    let cfg =
                        OscCfg { on: true, mode: mode::WAVETABLE, uni, table: tb::BASIC as u8, w1, w2, msrc: 2, os, ..Default::default() };
                    let (mut got, mut want) = (OscUnit::default(), OscUnit::default());
                    got.start(cfg, 0.97, 0.19, 287);
                    want.start(cfg, 0.97, 0.19, 287);
                    let mut k = OscCtl::default();
                    for u in 0..uni as usize {
                        k.inc[u].v = 0.0041 * (1.0 + 0.002 * u as f32);
                        k.inc[u].d = 1e-7;
                        k.gl[u].v = (0.8 + u as f32 * 0.01) / uni as f32;
                        k.gr[u].v = (0.7 - u as f32 * 0.01) / uni as f32;
                        k.pos_off[u] = 0.13 * u as f32;
                    }
                    let mut kr = k;
                    for i in 0..1536 {
                        // Both mixed/full warp amounts, changes of mip pair, interpolation and
                        // wrap/BLAMP corrections throughout a pitch glide.
                        let update = |k: &mut OscCtl| {
                            if i % 32 == 0 {
                                k.m1 = [0.0, 0.13, 0.5, 0.997, 1.0][i / 32 % 5];
                                k.m2 = [0.2, 1.0, 0.999, 0.4][i / 32 % 4];
                                k.w1.to(0.15 + (i % 213) as f32 / 240.0, 32, false);
                                k.w2.to(0.12 + (i % 157) as f32 / 200.0, 32, false);
                                k.pos.to((i % 971) as f32 / 43.0, 32, false);
                                k.mip = Table::levels_for(k.inc[0].v);
                                k.mip_w = Table::levels_for(k.inc[0].v * (2.0 + (i % 96) as f32 / 32.0));
                            }
                        };
                        update(&mut k);
                        update(&mut kr);
                        let a = got.tick(&mut k, &env);
                        REFERENCE_PHASE_READS.with(|v| v.set(true));
                        let b = want.tick(&mut kr, &env);
                        REFERENCE_PHASE_READS.with(|v| v.set(false));
                        assert_eq!(
                            [a.0.to_bits(), a.1.to_bits(), a.2.to_bits()],
                            [b.0.to_bits(), b.1.to_bits(), b.2.to_bits()],
                            "{cfg:?}, sample {i}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn wavetable_and_analog_are_alias_free_to_c7() {
        let sr = 48_000.0;
        let c7 = 2093.0;
        let saw_wt = OscCfg { on: true, mode: mode::WAVETABLE, uni: 1, table: tb::BASIC as u8, os: 1, ..Default::default() };
        let x = render(saw_wt, c7, sr, 1 << 15, |k| k.pos.v = 15.5);
        let snr = alias_snr(&x[4096..4096 + 16384], c7, sr);
        assert!(snr >= 60.0, "wavetable alias SNR {snr} dB");
        for w in [wave::SAW, wave::SQUARE, wave::PULSE, wave::TRIANGLE] {
            let cfg = OscCfg { on: true, mode: mode::ANALOG, uni: 1, wave: w, os: 1, ..Default::default() };
            let x = render(cfg, c7, sr, 1 << 15, |k| k.pw.v = 0.3);
            let snr = alias_snr(&x[4096..4096 + 16384], c7, sr);
            assert!(snr >= 60.0, "analog wave {w}: alias SNR {snr} dB");
        }
    }

    #[test]
    fn warps_are_clean_to_c6_when_oversampled() {
        // the doc's bar: warps ≥ 55 dB at 2× and ≥ 65 dB at 4× to C6
        let sr = 48_000.0;
        let c6 = 1046.5;
        for (w, amt) in [(warp::BEND_UP, 0.5), (warp::SYNC, 0.3), (warp::PD, 0.8), (warp::MIRROR, 1.0)] {
            for (os, bar) in [(2u8, 55.0), (4u8, 65.0)] {
                let cfg = OscCfg { on: true, mode: mode::WAVETABLE, uni: 1, table: tb::BASIC as u8, w1: w, os, ..Default::default() };
                let x = render(cfg, c6, sr, 1 << 15, |k| {
                    k.pos.v = 10.0;
                    k.w1.v = amt;
                    k.mip_w = Table::levels_for(c6 / sr * warp_mult(w, amt));
                });
                let snr = alias_snr(&x[4096..4096 + 16384], c6, sr);
                println!("warp {w} at {os}x: {snr:.1} dB");
                assert!(snr >= bar, "warp {w} at {os}x: alias SNR {snr} dB");
            }
        }
    }

    #[test]
    fn fm_layouts_and_warps_stay_bounded() {
        let sr = 48_000.0;
        for alg in 0..12u8 {
            let cfg = OscCfg { on: true, mode: mode::FM, uni: 1, alg, os: 2, ..Default::default() };
            let x = render(cfg, 220.0, sr, 4800, |k| {
                k.ratio = [1.0, 2.0, 3.0, 0.5];
                k.fb.v = 1.0;
            });
            assert!(x.iter().all(|v| v.is_finite() && v.abs() < 4.0), "alg {alg}");
        }
        for w in 0..19u8 {
            let cfg = OscCfg { on: true, mode: mode::WAVETABLE, uni: 1, w1: w, w2: (w + 5) % 19, os: 2, ..Default::default() };
            let x = render(cfg, 440.0, sr, 4800, |k| {
                k.w1.v = 1.0;
                k.w2.v = 0.7;
                k.pos.v = 10.0;
            });
            assert!(x.iter().all(|v| v.is_finite() && v.abs() < 4.0), "warp {w}");
        }
    }

    #[test]
    fn hard_sync_keeps_the_pitch_of_the_master() {
        let sr = 48_000.0;
        let cfg = OscCfg { on: true, mode: mode::ANALOG, uni: 1, wave: wave::SAW, os: 1, ..Default::default() };
        let x = render(cfg, 200.0, sr, 48_000, |k| k.sync.v = 3.7);
        // the waveform repeats every master period (240 samples)
        let d: f32 = (10_000..10_240).map(|i| (x[i] - x[i + 240]).abs()).fold(0.0, f32::max);
        assert!(d < 0.05, "{d}");
    }
}
