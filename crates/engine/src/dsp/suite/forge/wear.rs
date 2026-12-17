//! Wear mode, at the base rate: lo-fi ageing in modules.
//!
//! `noise (pre or post) ─ [wobble ─ drive ─ digital ─ wear, in any of 24 orders] ─ tone ─ width`
//!
//! * Noise: eight procedural textures (vinyl, soft vinyl, shellac 78, cassette, reel, hum,
//!   room, radio) with a tone tilt, following or ducking the input, faded with the transport.
//! * Wobble: wow (free or tempo-synced, sine to square, warp, stereo offset) and flutter, on a
//!   delay line read around a fixed centre ([`CENTER_MS`], reported as latency, so moving the
//!   wobble never moves the latency).
//! * Drive: any Forge shape on a focus band (the rest passes clean).
//! * Digital: sample-rate reduction with optional anti-alias and image filters, jitter,
//!   continuous bit depth with dither, smoothing, and Sputter (a gated choke on quiet parts).
//! * Wear: head loss by tape type, head bump, tape compression and dropouts (mono or stereo).
//! * Tone: Tilt, Mid, Small Speaker or Old Mic, plus low and high cuts.
//!
//! Magnitude scales every module at once; Wander drifts each module's amount slowly (a random,
//! seeded walk, deterministic after `reset`). Space and Echo (Expanse's cores) and Varispeed
//! (Contour's Time core) have their slots in the design but are not built here.

use super::params::*;
use super::shapes::{drive_db, ShapeChan, ShapeSetup, SHAPES};
use super::util::{chain, db, Ctl, Line, Noise, Ramp};
use crate::dsp::shared::bands::{Bq, Ft};
use crate::dsp::shared::detector::{coef, from_db, to_db};
use crate::dsp::shared::noise::Pink;

/// Centre of the wobble delay, ms (whole base-rate samples, see [`center`]).
pub const CENTER_MS: f32 = 6.0;
/// Deepest wow, ms either side of the centre.
const WOW_MS: f32 = 4.5;

pub fn center(sr: f32) -> usize {
    (CENTER_MS * 0.001 * sr).round() as usize
}

/// Module order: which of Wobble (0), Drive (1), Digital (2), Wear (3) runs at each step, for
/// each entry of [`WEAR_ORDERS`].
pub fn order(i: usize) -> [usize; 4] {
    // permutations in lexicographic order, matching the names
    let mut n = i.min(23);
    let mut pool = vec_free_pool();
    let mut out = [0usize; 4];
    let fact = [6usize, 2, 1, 1];
    for (k, o) in out.iter_mut().enumerate() {
        let j = n / fact[k];
        n %= fact[k];
        *o = pool[j];
        pool.copy_within(j + 1.., j);
    }
    out
}

fn vec_free_pool() -> [usize; 4] {
    [0, 1, 2, 3]
}

#[derive(Clone, Copy, Default)]
struct Drift {
    v: f32,
    from: f32,
    to: f32,
    t: f32,
}

impl Drift {
    fn step(&mut self, rng: &mut Noise, dt: f32, hz: f32) -> f32 {
        self.t += dt * hz;
        if self.t >= 1.0 {
            self.t -= self.t.floor();
            self.from = self.to;
            self.to = rng.white();
        }
        let w = 0.5 - 0.5 * (std::f32::consts::PI * self.t).cos();
        self.v = self.from + (self.to - self.from) * w;
        self.v
    }
}

#[derive(Default)]
struct NoiseGen {
    rng: Noise,
    pink: [Pink; 2],
    brown: [f32; 2],
    crackle: [f32; 2],
    bp: [Bq; 2],
    lp: [Bq; 2],
    tone_lo: [Bq; 2],
    tone_hi: [Bq; 2],
    hum_ph: f64,
    static_env: f32,
}

#[derive(Default)]
pub struct Wear {
    noise: NoiseGen,
    line: [Line; 2],
    dry: [Line; 2],
    wob_ph: f64,
    flut_ph: f64,
    flut_rnd: [Drift; 2],
    wander: [Drift; 6],
    shape: [ShapeChan; 2],
    shape_setup: Option<ShapeSetup>,
    focus_hp: [Bq; 2],
    focus_lp: [Bq; 2],
    aa: [[Bq; 2]; 2],
    img: [[Bq; 2]; 2],
    hold: [f32; 2],
    smooth_lp: [f32; 2],
    dig_ph: f64,
    sput_env: f32,
    sput_g: f32,
    head: [Bq; 2],
    bump: [Bq; 2],
    drop_g: [f32; 2],
    drop_t: [f32; 2],
    tone: [[Bq; 3]; 2],
    cut: [[Bq; 2]; 2],
    env: f32,
    rng: Noise,
    // ramps
    n_amt: Ramp,
    n_pre: Ramp,
    wow: Ramp,
    flut: Ramp,
    d_amt: Ramp,
    d_g: Ramp,
    dig: Ramp,
    bits: Ramp,
    dither: Ramp,
    wear: Ramp,
    width: Ramp,
    tone_w: Ramp,
    run: Ramp,
    // control values
    ntype: usize,
    nfollow: f32,
    wob_hz: f64,
    wob_sync: f64,
    wshape: f32,
    warp: f32,
    wstereo: f32,
    rate: f64,
    jitter: f32,
    smooth_k: f32,
    filters: bool,
    sputter: f32,
    drops: f32,
    drop_stereo: bool,
    order: [usize; 4],
    cuts_on: bool,
    tone_mode: usize,
    set: ([usize; 4], [f32; 8]),
    sr: f32,
    k_env: (f32, f32),
    center: usize,
    fresh: bool,
    pub amounts: [f32; 6],
}

impl Wear {
    pub fn prepare(&mut self, sr: f32) {
        let len = ((CENTER_MS + WOW_MS + 2.0) * 0.001 * sr) as usize + 8;
        for l in self.line.iter_mut().chain(self.dry.iter_mut()) {
            l.alloc(len);
        }
        self.sr = 0.0;
        self.fresh = true;
    }

    pub fn reset(&mut self) {
        self.noise.rng = Noise::new(0x0dd_ba11);
        self.noise.pink = [Pink::default(); 2];
        self.noise.brown = [0.0; 2];
        self.noise.crackle = [0.0; 2];
        self.noise.hum_ph = 0.0;
        self.noise.static_env = 0.0;
        for f in self
            .noise
            .bp
            .iter_mut()
            .chain(self.noise.lp.iter_mut())
            .chain(self.noise.tone_lo.iter_mut())
            .chain(self.noise.tone_hi.iter_mut())
        {
            f.reset();
        }
        for l in self.line.iter_mut().chain(self.dry.iter_mut()) {
            l.clear();
        }
        self.wob_ph = 0.0;
        self.flut_ph = 0.0;
        self.flut_rnd = [Drift::default(); 2];
        self.wander = [Drift::default(); 6];
        for s in &mut self.shape {
            s.reset();
        }
        for f in self
            .focus_hp
            .iter_mut()
            .chain(self.focus_lp.iter_mut())
            .chain(self.aa.iter_mut().flatten())
            .chain(self.img.iter_mut().flatten())
            .chain(self.head.iter_mut())
            .chain(self.bump.iter_mut())
            .chain(self.tone.iter_mut().flatten())
            .chain(self.cut.iter_mut().flatten())
        {
            f.reset();
        }
        self.hold = [0.0; 2];
        self.smooth_lp = [0.0; 2];
        self.dig_ph = 0.0;
        self.sput_env = 0.0;
        self.sput_g = 1.0;
        self.drop_g = [1.0; 2];
        self.drop_t = [0.0; 2];
        self.env = 0.0;
        self.rng = Noise::new(0x5ca1_ab1e);
        self.fresh = true;
    }

    /// Whether noise is on (the tail is then endless while playing).
    pub fn noisy(&self) -> bool {
        self.n_amt.v > 0.0
    }

    pub fn control(&mut self, c: &Ctl) {
        let sr = c.sr;
        let rate_changed = sr != self.sr;
        self.sr = sr;
        self.center = center(sr);
        let steps = c.n;
        let dt = steps as f32 / sr;
        let fresh = self.fresh || rate_changed;
        let set_ramp = |r: &mut Ramp, t: f32| if fresh { r.snap(t) } else { r.set(t, steps) };
        if rate_changed {
            self.k_env = (coef(5.0, sr), coef(150.0, sr));
        }
        let mag = c.pct(W_MAG);
        let wander = c.pct(W_WANDER);
        let mut amt = [c.pct(W_NOISE), c.pct(W_WOBBLE), c.pct(W_DRIVE), c.pct(W_DIGITAL), c.pct(W_WEAR), c.pct(W_TONE)];
        for (i, a) in amt.iter_mut().enumerate() {
            let d = if wander > 0.0 { self.wander[i].step(&mut self.rng, dt, 0.15 + 0.07 * i as f32) } else { 0.0 };
            let lim = if i == 5 { -1.0 } else { 0.0 };
            *a = (*a * mag * (1.0 + 0.35 * wander * d)).clamp(lim, 1.0);
        }
        self.amounts = amt;
        // noise
        self.ntype = c.pick(W_NTYPE, NOISE_TYPES.len());
        self.nfollow = c.pct(W_NFOLLOW);
        set_ramp(&mut self.n_amt, amt[0] * amt[0]);
        set_ramp(&mut self.n_pre, if c.pick(W_NROUTE, 2) == 1 { 1.0 } else { 0.0 });
        let ntone = c.pct(W_NTONE);
        // wobble
        let sync = c.pick(W_WSYNC, WOB_SYNC.len());
        self.wob_sync = if sync > 0 && c.bpm > 0.0 { WOB_SYNC_BEATS[sync] } else { 0.0 };
        self.wob_hz = if self.wob_sync > 0.0 { c.bpm / 60.0 / self.wob_sync } else { c.get(W_WRATE) as f64 };
        if self.wob_sync > 0.0 && c.playing {
            // lock the wow's phase to the bar
            self.wob_ph = (c.beat / self.wob_sync).rem_euclid(1.0);
        }
        self.wshape = c.pct(W_WSHAPE);
        self.warp = c.pct(W_WARP);
        self.wstereo = c.pct(W_WSTEREO);
        set_ramp(&mut self.wow, amt[1] * WOW_MS * 0.001 * sr);
        set_ramp(&mut self.flut, amt[1] * c.pct(W_FLUTTER) * 0.25e-3 * sr);
        // drive
        let dshape = c.pick(W_DSHAPE, SHAPES.len());
        let dlow = c.get(W_DLOW).min(0.45 * sr);
        let dhigh = c.get(W_DHIGH).max(dlow * 1.5).min(0.45 * sr);
        // digital
        let srate = c.get(W_SRATE).min(sr);
        let smooth = c.pct(W_SMOOTH);
        self.filters = c.on(W_FILTERS);
        let tape = c.pick(W_TAPE, TAPES.len());
        let tm = c.pick(W_TMODE, TONE_MODES.len());
        let lowcut = c.get(W_LOWCUT);
        let highcut = c.get(W_HIGHCUT).min(0.45 * sr);
        let set = ([dshape, tape, tm, self.ntype], [srate, dlow, dhigh, amt[4], amt[5], ntone, lowcut, highcut]);
        if set != self.set || rate_changed {
            let s = ShapeSetup::new(dshape, sr, false, c.get(W_DRIVE), 0);
            for ch in 0..2 {
                self.shape[ch].configure(&s);
                self.focus_hp[ch].set(Ft::Highpass, dlow as f64, 0.707, 0.0, sr as f64);
                self.focus_lp[ch].set(Ft::Lowpass, dhigh as f64, 0.707, 0.0, sr as f64);
                let ny = (0.45 * srate).min(0.45 * sr);
                for k in 0..2 {
                    self.aa[ch][k].set(Ft::Lowpass, ny as f64, [0.541, 1.307][k], 0.0, sr as f64);
                    self.img[ch][k].set(Ft::Lowpass, ny as f64, [0.541, 1.307][k], 0.0, sr as f64);
                }
                // head loss by tape: worse on cassette, lower with more wear
                let base = [8_000.0, 12_000.0, 16_000.0][tape];
                let hc = (base * (1.0 - 0.75 * amt[4]) + 1500.0 * amt[4]).min(0.45 * sr);
                self.head[ch].set(Ft::Lowpass, hc as f64, 0.6, 0.0, sr as f64);
                self.bump[ch].set(Ft::Peak, [80.0, 60.0, 50.0][tape], 1.0, (3.0 * amt[4]) as f64, sr as f64);
                // tone mode filters (blended in by |tone|)
                let t = amt[5];
                match tm {
                    0 => {
                        self.tone[ch][0].set(Ft::LowShelf, 800.0, 0.6, (-9.0 * t) as f64, sr as f64);
                        self.tone[ch][1].set(Ft::HighShelf, 800.0, 0.6, (9.0 * t) as f64, sr as f64);
                        self.tone[ch][2].set(Ft::Peak, 1000.0, 1.0, 0.0, sr as f64);
                    }
                    1 => {
                        self.tone[ch][0].set(Ft::Peak, 1200.0, 0.8, (9.0 * t) as f64, sr as f64);
                        self.tone[ch][1].set(Ft::Peak, 1200.0, 1.0, 0.0, sr as f64);
                        self.tone[ch][2].set(Ft::Peak, 1000.0, 1.0, 0.0, sr as f64);
                    }
                    2 => {
                        self.tone[ch][0].set(Ft::Highpass, 350.0, 0.9, 0.0, sr as f64);
                        self.tone[ch][1].set(Ft::Lowpass, (5000.0f32).min(0.45 * sr) as f64, 0.9, 0.0, sr as f64);
                        self.tone[ch][2].set(Ft::Peak, 2000.0, 1.2, 5.0, sr as f64);
                    }
                    _ => {
                        self.tone[ch][0].set(Ft::Highpass, 150.0, 0.7, 0.0, sr as f64);
                        self.tone[ch][1].set(Ft::Lowpass, (7000.0f32).min(0.45 * sr) as f64, 0.7, 0.0, sr as f64);
                        self.tone[ch][2].set(Ft::Peak, 3000.0, 2.0, 4.0, sr as f64);
                    }
                }
                self.cut[ch][0].set(Ft::Highpass, lowcut as f64, 0.707, 0.0, sr as f64);
                self.cut[ch][1].set(Ft::Lowpass, highcut as f64, 0.707, 0.0, sr as f64);
                // noise colour
                let nt = self.ntype;
                let (bpf, bpq) =
                    [(3000.0, 0.5), (2500.0, 0.5), (1800.0, 0.8), (6000.0, 0.4), (4000.0, 0.4), (100.0, 1.0), (300.0, 0.5), (1500.0, 1.2)]
                        [nt];
                self.noise.bp[ch].set(Ft::Bandpass, (bpf as f32).min(0.45 * sr) as f64, bpq, 0.0, sr as f64);
                self.noise.lp[ch].set(Ft::Lowpass, (9000.0f32).min(0.45 * sr) as f64, 0.7, 0.0, sr as f64);
                self.noise.tone_lo[ch].set(Ft::LowShelf, 600.0, 0.6, (-9.0 * ntone) as f64, sr as f64);
                self.noise.tone_hi[ch].set(Ft::HighShelf, 600.0, 0.6, (9.0 * ntone) as f64, sr as f64);
            }
            self.shape_setup = Some(s);
            self.set = set;
        }
        self.cuts_on = lowcut > 20.5 || highcut < 19_900.0;
        self.tone_mode = tm;
        let dg = db(drive_db(c.get(W_DRIVE) * mag, SHAPES[dshape].max_db));
        set_ramp(&mut self.d_amt, if amt[2] > 0.0 { 1.0 } else { 0.0 });
        set_ramp(&mut self.d_g, dg.max(1.0));
        self.rate = srate as f64 / sr as f64;
        self.jitter = c.pct(W_JITTER);
        self.smooth_k = 1.0 - (-std::f32::consts::TAU * (srate * 0.5 * (1.0 - 0.9 * smooth)).min(0.45 * sr) / sr).exp();
        set_ramp(&mut self.dig, amt[3]);
        let bits = 24.0 - (24.0 - c.get(W_BITS)) * amt[3].sqrt();
        set_ramp(&mut self.bits, bits);
        set_ramp(&mut self.dither, c.pct(W_DITHER));
        self.sputter = c.pct(W_SPUTTER) * amt[3].min(1.0).sqrt();
        set_ramp(&mut self.wear, amt[4]);
        self.drops = c.pct(W_DROPS) * mag;
        self.drop_stereo = c.pick(W_DSTEREO, 2) == 1;
        set_ramp(&mut self.tone_w, if tm == 0 || tm == 1 { 1.0 } else { amt[5].abs() });
        set_ramp(&mut self.width, 1.0 + (c.pct(W_WIDTH) - 1.0) * mag);
        let run = if c.playing { 1.0 } else { 0.0 };
        if fresh {
            self.run.snap(run);
        } else {
            self.run.set(run, if c.playing { steps } else { steps * 10 });
        }
        self.order = order(c.pick(W_ORDER, WEAR_ORDERS.len()));
        self.fresh = false;
    }

    fn noise_sample(&mut self, ch: usize) -> f32 {
        let n = &mut self.noise;
        let w = n.rng.white();
        let p = n.pink[ch].next(w);
        let t = self.ntype;
        let mut crack = 0.0;
        if t <= 2 {
            // crackle: sparse clicks, denser and louder on shellac
            let rate = [0.0006, 0.0002, 0.002][t];
            if n.rng.white().abs() < rate {
                n.crackle[ch] = n.rng.white() * [0.9, 0.4, 1.0][t];
            }
            crack = n.crackle[ch];
            n.crackle[ch] *= 0.6;
        }
        let y = match t {
            0 | 1 => 0.25 * n.bp[ch].tick(p as f64) as f32 + crack,
            2 => 0.5 * n.bp[ch].tick(p as f64) as f32 + crack,
            3 => 0.6 * n.lp[ch].tick(w as f64) as f32,
            4 => 0.4 * n.lp[ch].tick(p as f64) as f32,
            5 => {
                if ch == 0 {
                    n.hum_ph = (n.hum_ph + 50.0 / self.sr.max(1.0) as f64).fract();
                }
                let ph = n.hum_ph * std::f64::consts::TAU;
                (0.5 * ph.sin() + 0.25 * (2.0 * ph).sin() + 0.15 * (3.0 * ph).sin()) as f32 + 0.02 * p
            }
            6 => {
                n.brown[ch] = (n.brown[ch] * 0.995 + 0.05 * w).clamp(-1.0, 1.0);
                0.8 * n.bp[ch].tick(n.brown[ch] as f64) as f32
            }
            _ => {
                // radio: band-limited hiss with bursts of static
                if ch == 0 {
                    n.static_env = if n.rng.white() > 0.9995 { 1.0 } else { n.static_env * 0.9997 };
                }
                (0.3 + 0.7 * n.static_env) * n.bp[ch].tick(w as f64) as f32
            }
        };
        let y = n.tone_hi[ch].tick(n.tone_lo[ch].tick(y as f64)) as f32;
        y * from_db(-24.0)
    }

    #[inline]
    fn wobble(&mut self, x: [f32; 2]) -> [f32; 2] {
        let wow = self.wow.next();
        let flut = self.flut.next();
        let sr = self.sr.max(1.0);
        self.wob_ph = (self.wob_ph + self.wob_hz / sr as f64).fract();
        self.flut_ph = (self.flut_ph + 7.0 / sr as f64).fract();
        let mut out = [0.0; 2];
        for ch in 0..2 {
            self.line[ch].push(x[ch]);
            let mut p = (self.wob_ph + if ch == 1 { 0.5 * self.wstereo as f64 } else { 0.0 }).fract() as f32;
            if self.warp != 0.0 {
                p = p.powf(2f32.powf(-1.5 * self.warp));
            }
            let s = (std::f32::consts::TAU * p).sin();
            let k = 1.0 + 12.0 * self.wshape;
            let s = (k * s).tanh() / k.tanh();
            let f = (std::f32::consts::TAU * self.flut_ph as f32 + ch as f32 * self.wstereo).sin();
            let d = self.center as f32 + wow * s + flut * f;
            out[ch] = self.line[ch].read(d.max(1.0));
        }
        out
    }

    #[inline]
    fn drive(&mut self, x: [f32; 2]) -> [f32; 2] {
        let a = self.d_amt.next();
        let g = self.d_g.next();
        let Some(s) = self.shape_setup else { return x };
        if a <= 0.0 {
            return x;
        }
        let mut out = x;
        for ch in 0..2 {
            let band = self.focus_lp[ch].tick(self.focus_hp[ch].tick(x[ch] as f64)) as f32;
            let rest = x[ch] - band;
            let y = self.shape[ch].tick(&s, band * g, 0.0, 0.0) / g.sqrt();
            out[ch] = x[ch] + a * (rest + y - x[ch]);
        }
        out
    }

    #[inline]
    fn digital(&mut self, x: [f32; 2]) -> [f32; 2] {
        let amt = self.dig.next();
        let bits = self.bits.next();
        let dither = self.dither.next();
        if amt <= 0.0 {
            return x;
        }
        let jit = if self.jitter > 0.0 { self.rng.white() as f64 * 0.5 * self.jitter as f64 * self.rate } else { 0.0 };
        self.dig_ph += self.rate + jit;
        let take = self.dig_ph >= 1.0;
        if take {
            self.dig_ph -= self.dig_ph.floor();
        }
        // sputter: quiet parts choke
        let a = x[0].abs().max(x[1].abs());
        self.sput_env += (a - self.sput_env) * if a > self.sput_env { self.k_env.0 } else { self.k_env.1 };
        if self.sputter > 0.0 {
            let thr = -60.0 + 40.0 * self.sputter;
            let open = to_db(self.sput_env) > thr;
            let target = if open { 1.0 } else { 0.0 };
            self.sput_g += (target - self.sput_g) * 0.01;
        } else {
            self.sput_g = 1.0;
        }
        let q = 2f32.powf(bits - 1.0);
        let mut out = x;
        for ch in 0..2 {
            let v = if self.filters { chain(&mut self.aa[ch], x[ch] as f64) as f32 } else { x[ch] };
            if take {
                let d = if dither > 0.0 { dither * (self.rng.white() + self.rng.white()) * 0.5 / q } else { 0.0 };
                self.hold[ch] = ((v + d) * q).round() / q;
            }
            self.smooth_lp[ch] += (self.hold[ch] - self.smooth_lp[ch]) * self.smooth_k;
            let mut y = self.smooth_lp[ch];
            if self.filters {
                y = chain(&mut self.img[ch], y as f64) as f32;
            }
            y *= self.sput_g;
            out[ch] = x[ch] + amt * (y - x[ch]);
        }
        out
    }

    #[inline]
    fn wear(&mut self, x: [f32; 2]) -> [f32; 2] {
        let w = self.wear.next();
        if w <= 0.0 && self.drops <= 0.0 {
            return x;
        }
        let sr = self.sr.max(1.0);
        // dropouts: random dips, 30–150 ms
        if self.drops > 0.0 {
            for ch in 0..2 {
                if ch == 1 && !self.drop_stereo {
                    self.drop_g[1] = self.drop_g[0];
                    break;
                }
                if self.drop_t[ch] <= 0.0 && self.rng.white().abs() < self.drops * 2.0 / sr {
                    self.drop_t[ch] = (0.03 + 0.12 * self.rng.white().abs()) * sr;
                }
                let target = if self.drop_t[ch] > 0.0 {
                    self.drop_t[ch] -= 1.0;
                    from_db(-14.0 * self.drops)
                } else {
                    1.0
                };
                self.drop_g[ch] += (target - self.drop_g[ch]) * 0.002;
            }
        }
        let mut out = x;
        for ch in 0..2 {
            let mut y = self.head[ch].tick(self.bump[ch].tick(x[ch] as f64)) as f32;
            let k = 1.0 + 2.0 * w;
            y = (y * k).tanh() / k;
            y *= self.drop_g[ch];
            out[ch] = x[ch] + w.min(1.0) * (y - x[ch]) + (1.0 - w.min(1.0)) * (self.drop_g[ch] - 1.0) * x[ch];
        }
        out
    }

    /// One base-rate stereo sample; returns the worn pair and its phase-matched dry.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32, f32, f32) {
        let na = self.n_amt.next() * self.run.next();
        let pre = self.n_pre.next();
        let a = l.abs().max(r.abs());
        self.env += (a - self.env) * if a > self.env { self.k_env.0 } else { self.k_env.1 };
        let mut x = [l, r];
        let mut nz = [0.0f32; 2];
        if na > 0.0 {
            let f = self.nfollow;
            let e = self.env.min(1.0).sqrt();
            let g = if f >= 0.0 { 1.0 - f + f * e } else { 1.0 + f * e };
            for (ch, z) in nz.iter_mut().enumerate() {
                *z = self.noise_sample(ch) * na * g;
            }
            x[0] += pre * nz[0];
            x[1] += pre * nz[1];
        }
        for m in self.order {
            x = match m {
                0 => self.wobble(x),
                1 => self.drive(x),
                2 => self.digital(x),
                _ => self.wear(x),
            };
        }
        let tw = self.tone_w.next();
        for ch in 0..2 {
            let mut y = x[ch];
            let t = &mut self.tone[ch];
            let f = chain(t, y as f64) as f32;
            y += tw * (f - y);
            if self.cuts_on {
                y = chain(&mut self.cut[ch], y as f64) as f32;
            }
            x[ch] = y + (1.0 - pre) * nz[ch];
        }
        let w = self.width.next();
        let m = 0.5 * (x[0] + x[1]);
        let s = 0.5 * (x[0] - x[1]) * w;
        // the dry, delayed by the wobble's centre
        self.dry[0].push(l);
        self.dry[1].push(r);
        let c = self.center;
        (m + s, m - s, self.dry[0].at(c), self.dry[1].at(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_are_the_named_permutations() {
        let names = ["Wob", "Drv", "Dig", "Wr"];
        for (i, label) in WEAR_ORDERS.iter().enumerate() {
            let o = order(i);
            let s: Vec<&str> = o.iter().map(|m| names[*m]).collect();
            assert_eq!(s.join(" "), *label);
        }
    }
}
