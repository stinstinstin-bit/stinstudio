//! One band's dynamics, in stereo: the gain computers of Compress (every model), Upward, Gate
//! (seven characters) and Transient, each turning the detector's two channels into two gains in
//! dB. A band's audio is multiplied by them (in L/R or M/S, per the band's placement), so a
//! band can run any of these modes and a mode is only a different gain computer.
//!
//! The settings arrive once per control block as [`Shared`] (derived from the smoothed rows);
//! coefficients are refreshed only when a time actually changed.

use super::models::{fet_gain, fet_ratio, model, Law, ModelSet, TRI_DEPTH, TRI_UP_DB};
use crate::dsp::shared::bands::{Bq, Ft};
use crate::dsp::shared::detector::{bus_ratio, coef, crest01, from_db, hinge, to_db, vari_mu_gain, Detect, DynSmoother, Follower, Release};

/// Most gain reduction any computer applies, dB (the design's cap).
pub const MAX_GR: f32 = 60.0;
/// Most lift (upward compression, upward expansion), dB.
pub const MAX_LIFT: f32 = 24.0;

/// The per-band computer kinds.
pub const K_COMP: usize = 0;
pub const K_UP: usize = 1;
pub const K_GATE: usize = 2;
pub const K_TRANS: usize = 3;
pub const K_OFF: usize = 4;

/// Settings every band reads, derived once per control block.
#[derive(Clone, Copy, Debug)]
pub struct Shared {
    pub sr: f32,
    pub model: ModelSet,
    pub thr: f32,
    pub ratio: f32,
    pub knee: f32,
    pub range: f32,
    pub feedback: bool,
    pub detect: Detect,
    pub att_ms: f32,
    pub rel_ms: f32,
    pub release: Release,
    pub hold: u32,
    pub all_buttons: bool,
    pub auto_thr: bool,
    pub link: f32,
    pub u_thr: f32,
    pub u_lift: f32,
    pub u_floor: f32,
    pub u_ratio: f32,
    pub u_att: f32,
    pub u_rel: f32,
    pub u_ghost: bool,
    pub g_thr: f32,
    pub g_range: f32,
    pub g_hyst: f32,
    pub g_ratio: f32,
    pub g_att: f32,
    pub g_rel: f32,
    pub g_hold: u32,
    pub g_char: usize,
    pub t_att: f32,
    pub t_sus: f32,
    pub t_speed: f32,
    pub t_focus: usize,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            sr: 48_000.0,
            model: model(1),
            thr: -18.0,
            ratio: 4.0,
            knee: 6.0,
            range: MAX_GR,
            feedback: false,
            detect: Detect::Peak,
            att_ms: 10.0,
            rel_ms: 120.0,
            release: Release::Plain,
            hold: 0,
            all_buttons: false,
            auto_thr: false,
            link: 1.0,
            u_thr: -40.0,
            u_lift: 6.0,
            u_floor: -60.0,
            u_ratio: 2.0,
            u_att: 5.0,
            u_rel: 200.0,
            u_ghost: false,
            g_thr: -40.0,
            g_range: 40.0,
            g_hyst: 4.0,
            g_ratio: 2.0,
            g_att: 0.5,
            g_rel: 120.0,
            g_hold: 0,
            g_char: 1,
            t_att: 0.0,
            t_sus: 0.0,
            t_speed: 0.5,
            t_focus: 0,
        }
    }
}

/// What a band does with the shared settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandSet {
    pub kind: usize,
    /// Threshold offset, dB.
    pub thr_off: f32,
    /// Amount (scales the gain in dB), 0..2.
    pub amt: f32,
}

impl Default for BandSet {
    fn default() -> Self {
        BandSet { kind: K_COMP, thr_off: 0.0, amt: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Chan {
    // Compress
    fol: Follower,
    pk: Follower,
    rm: Follower,
    sm: DynSmoother,
    hold_left: u32,
    avg: f32,
    last: f32,
    tilt: Bq,
    // Upward
    up: DynSmoother,
    // Gate
    open: bool,
    g_hold_left: u32,
    gg: f32,
    gg2: f32,
    // Transient
    fast: Follower,
    slow: Follower,
    focus: Bq,
    tg: f32,
}

/// Coefficient cache key: refresh only on change.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Times {
    att: f32,
    rel: f32,
    release: Release,
    pass: u32,
    window: f32,
    detect: Detect,
    u_att: f32,
    u_rel: f32,
    g_att: f32,
    g_rel: f32,
    t_speed: f32,
    tilt: f32,
    focus: usize,
    sr: f32,
}

/// One band's gain computers, two channels.
#[derive(Clone, Copy, Debug, Default)]
pub struct BandCore {
    ch: [Chan; 2],
    times: Times,
    avg_k: f32,
    g_k: (f32, f32),
    t_k: f32,
    /// The gains applied last sample, dB (meters).
    pub gain: [f32; 2],
}

impl BandCore {
    pub fn reset(&mut self) {
        for c in &mut self.ch {
            c.fol.reset();
            c.pk.reset();
            c.rm.reset();
            c.sm.reset();
            c.up.reset();
            c.fast.reset();
            c.slow.reset();
            c.tilt.reset();
            c.focus.reset();
            c.hold_left = 0;
            c.g_hold_left = 0;
            c.avg = -18.0;
            c.last = 0.0;
            c.open = false;
            c.gg = 0.0;
            c.gg2 = 0.0;
            c.tg = 0.0;
        }
        self.gain = [0.0; 2];
    }

    /// Refresh coefficients for this control block (only what changed).
    pub fn control(&mut self, s: &Shared) {
        let m = &s.model;
        let pass = if m.snap { ((s.att_ms.max(3.0)) * 0.001 * s.sr) as u32 } else { 0 };
        let t = Times {
            att: s.att_ms,
            rel: s.rel_ms,
            release: s.release,
            pass,
            window: m.window_ms,
            detect: s.detect,
            u_att: s.u_att,
            u_rel: s.u_rel,
            g_att: s.g_att,
            g_rel: s.g_rel,
            t_speed: s.t_speed,
            tilt: m.tilt_db,
            focus: s.t_focus,
            sr: s.sr,
        };
        if t == self.times {
            return;
        }
        let old = self.times;
        self.times = t;
        let sr = s.sr;
        for c in &mut self.ch {
            if old.att != t.att || old.rel != t.rel || old.release != t.release || old.sr != sr {
                c.sm.set(t.att, t.rel, t.release, sr);
            }
            c.sm.pass = pass;
            if old.window != t.window || old.detect != t.detect || old.sr != sr {
                c.fol.mode = t.detect;
                let a = if t.detect == Detect::Rms { t.window } else { 0.0 };
                c.fol.set(a, t.window, sr);
                c.pk.mode = Detect::Peak;
                c.pk.set(0.0, 30.0, sr);
                c.rm.mode = Detect::Rms;
                c.rm.set(30.0, 30.0, sr);
            }
            if old.u_att != t.u_att || old.u_rel != t.u_rel || old.sr != sr {
                c.up.set(t.u_att, t.u_rel, Release::Plain, sr);
            }
            if old.t_speed != t.t_speed || old.sr != sr {
                let sp = t.t_speed.clamp(0.0, 1.0);
                c.fast.mode = Detect::Peak;
                c.fast.set(0.1, 40.0 + (4.0 - 40.0) * sp, sr);
                c.slow.mode = Detect::Peak;
                c.slow.set(40.0 + (5.0 - 40.0) * sp, 400.0 + (60.0 - 400.0) * sp, sr);
            }
            if old.tilt != t.tilt || old.sr != sr {
                c.tilt.set(Ft::HighShelf, 4000.0, 0.707, t.tilt as f64, sr as f64);
            }
            if old.focus != t.focus || old.sr != sr {
                match t.focus {
                    1 => c.focus.set(Ft::Lowpass, 200.0, 0.707, 0.0, sr as f64),
                    2 => c.focus.set(Ft::Bandpass, 1000.0, 0.7, 0.0, sr as f64),
                    3 => c.focus.set(Ft::Highpass, 4000.0, 0.707, 0.0, sr as f64),
                    _ => {}
                }
            }
        }
        self.avg_k = coef(2000.0, sr);
        self.g_k = (coef(t.g_att, sr), coef(t.g_rel, sr));
        self.t_k = coef(0.5, sr);
    }

    /// One sample: `det` the detector signal of each channel (own band, key band or a made-up
    /// key), `hit` 0..1 how much a key hit is sounding (ghost-note lift), `key_lvl` the key's
    /// level (Duck). Returns the two gains, dB.
    #[inline]
    pub fn tick(&mut self, s: &Shared, b: &BandSet, det: [f32; 2], hit: f32, tri: bool) -> [f32; 2] {
        let g = match b.kind {
            K_COMP => self.compress(s, b, det, tri),
            K_UP => self.upward(s, b, det, hit),
            K_GATE => self.gate(s, b, det),
            K_TRANS => self.transient(s, b, det),
            _ => [0.0; 2],
        };
        self.gain = g;
        g
    }

    #[inline]
    fn link(&self, s: &Shared, x: [f32; 2], link: f32) -> [f32; 2] {
        let _ = s;
        let m = x[0].max(x[1]);
        [x[0] + (m - x[0]) * link, x[1] + (m - x[1]) * link]
    }

    fn compress(&mut self, s: &Shared, b: &BandSet, det: [f32; 2], tri: bool) -> [f32; 2] {
        let m = &s.model;
        let mut lv = [0.0f32; 2];
        let mut crest = [0.0f32; 2];
        for c in 0..2 {
            let ch = &mut self.ch[c];
            let mut d = det[c];
            if m.tilt_db != 0.0 {
                d = ch.tilt.tick(d as f64) as f32;
            }
            if s.feedback {
                d *= from_db(ch.last);
            }
            let a = d.abs();
            let e = ch.fol.tick(a);
            if m.release == Release::Crest {
                let p = ch.pk.tick(a);
                let r = ch.rm.tick(a);
                crest[c] = crest01(p, r);
            }
            lv[c] = to_db(e).max(-120.0);
            if s.auto_thr && lv[c] > -70.0 {
                ch.avg += (lv[c] - ch.avg) * self.avg_k;
            }
        }
        let link = if m.link_all { 1.0 } else { s.link };
        let lv = self.link(s, lv, link);
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            let ch = &mut self.ch[c];
            let mut thr = s.thr + b.thr_off;
            if s.auto_thr {
                thr += (ch.avg + 18.0).clamp(-24.0, 24.0);
            }
            let x = lv[c];
            let knee = s.knee + m.knee_add;
            let mut t = match m.law {
                Law::Soft => hinge(x - thr, 1.0 / s.ratio.max(1.0) - 1.0, knee),
                Law::VariMu => vari_mu_gain(x, thr, s.ratio, knee),
                Law::Fet => fet_gain(x, thr, fet_ratio(s.ratio), s.all_buttons),
                Law::Bus => hinge(x - thr, 1.0 / bus_ratio(s.ratio) - 1.0, knee),
                Law::Blend => 0.5 * (hinge(x - thr, 1.0 / s.ratio.max(1.0) - 1.0, knee) + vari_mu_gain(x, thr, s.ratio, knee)),
            };
            t = t.max(-s.range.min(MAX_GR));
            if tri {
                // glue only: half the reduction, and a gentle lift of what sits well below
                t *= TRI_DEPTH;
                let up = hinge((thr - 12.0) - x, 1.0 - 1.0 / 1.5, 6.0).min(TRI_UP_DB);
                let fade = ((x + 60.0) / 10.0).clamp(0.0, 1.0);
                t += up * fade;
            }
            t *= b.amt;
            // hold: keep the reduction for `hold` samples before letting go
            if t < ch.sm.value() {
                ch.hold_left = s.hold;
            } else if ch.hold_left > 0 {
                ch.hold_left -= 1;
                t = ch.sm.value();
            }
            let g = ch.sm.tick(t, crest[c]);
            ch.last = g.clamp(-MAX_GR, MAX_LIFT);
            out[c] = ch.last;
        }
        out
    }

    fn upward(&mut self, s: &Shared, b: &BandSet, det: [f32; 2], hit: f32) -> [f32; 2] {
        let mut lv = [0.0f32; 2];
        for c in 0..2 {
            let ch = &mut self.ch[c];
            let e = ch.fol.tick(det[c].abs());
            lv[c] = to_db(e).max(-200.0);
        }
        let lv = self.link(s, lv, s.link);
        let mut out = [0.0f32; 2];
        let lift = s.u_lift.min(MAX_LIFT);
        for c in 0..2 {
            let x = lv[c];
            let thr = s.u_thr + b.thr_off;
            let mut t = hinge(thr - x, 1.0 - 1.0 / s.u_ratio.max(1.0), s.knee).min(lift);
            // nothing lifted from under the floor: fade to none over 10 dB
            t *= ((x - s.u_floor) / 10.0).clamp(0.0, 1.0);
            if s.u_ghost {
                t *= 1.0 - hit.clamp(0.0, 1.0);
            }
            t *= b.amt;
            out[c] = self.ch[c].up.tick(t, 0.0).clamp(-MAX_GR, MAX_LIFT);
        }
        out
    }

    fn gate(&mut self, s: &Shared, b: &BandSet, det: [f32; 2]) -> [f32; 2] {
        let mut lv = [0.0f32; 2];
        for c in 0..2 {
            let e = self.ch[c].fol.tick(det[c].abs());
            lv[c] = to_db(e).max(-200.0);
        }
        let lv = self.link(s, lv, s.link);
        let thr = s.g_thr + b.thr_off;
        let range = s.g_range.min(80.0);
        let (ka, kr) = self.g_k;
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            let x = lv[c];
            let ch = &mut self.ch[c];
            // the characters: 0 Engine, 1 Hard, 2 Soft, 3 Drum, 4 Breath, 5 Lift, 6 Duck
            let (target, up_fast) = match s.g_char {
                2 => (crate::dsp::shared::detector::hinge(thr - x, -(s.g_ratio - 1.0), 12.0).max(-range), true),
                4 => (hinge(thr - x, -(s.g_ratio.min(1.5) - 1.0), 12.0).max(-range.min(12.0)), true),
                5 => (hinge(x - thr, s.g_ratio - 1.0, 6.0).min(range.min(MAX_LIFT)), false),
                _ => {
                    let hyst = if s.g_char == 3 { s.g_hyst.max(6.0) } else { s.g_hyst };
                    if x > thr {
                        ch.open = true;
                        ch.g_hold_left = s.g_hold;
                    } else if x < thr - hyst {
                        if ch.g_hold_left > 0 {
                            ch.g_hold_left -= 1;
                        } else {
                            ch.open = false;
                        }
                    }
                    if s.g_char == 6 {
                        (if ch.open { -range } else { 0.0 }, false)
                    } else {
                        (if ch.open { 0.0 } else { -range }, true)
                    }
                }
            };
            // `up_fast`: opening (gain rising) at the attack time, closing at the release;
            // otherwise the other way round (a duck goes down at the attack time)
            let rising = target > ch.gg;
            let k = if rising == up_fast { ka } else { kr };
            ch.gg += (target - ch.gg) * k;
            let g = if s.g_char == 0 {
                // Engine: two-pole smoothing, as the engine gate
                ch.gg2 += (ch.gg - ch.gg2) * k;
                ch.gg2
            } else {
                ch.gg
            };
            if ch.gg.abs() < 1e-9 {
                ch.gg = 0.0;
            }
            if ch.gg2.abs() < 1e-9 {
                ch.gg2 = 0.0;
            }
            out[c] = (g * b.amt).clamp(-80.0, MAX_LIFT);
        }
        out
    }

    fn transient(&mut self, s: &Shared, b: &BandSet, det: [f32; 2]) -> [f32; 2] {
        let mut raw = [0.0f32; 2];
        for c in 0..2 {
            let ch = &mut self.ch[c];
            let mut d = det[c];
            if s.t_focus != 0 {
                d = ch.focus.tick(d as f64) as f32;
            }
            let a = d.abs();
            let f = to_db(ch.fast.tick(a));
            let sl = to_db(ch.slow.tick(a));
            let diff = (f - sl).clamp(-36.0, 36.0);
            let mut g = s.t_att * diff.max(0.0).min(18.0) + s.t_sus * (-diff).max(0.0).min(18.0);
            // quiet: leave alone (no noise pumped up between hits)
            g *= ((sl + 80.0) / 10.0).clamp(0.0, 1.0);
            raw[c] = g;
        }
        let mean = 0.5 * (raw[0] + raw[1]);
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            let g = raw[c] + (mean - raw[c]) * s.link;
            let ch = &mut self.ch[c];
            ch.tg += (g * b.amt - ch.tg) * self.t_k;
            if ch.tg.abs() < 1e-9 {
                ch.tg = 0.0;
            }
            out[c] = ch.tg.clamp(-MAX_LIFT, MAX_LIFT);
        }
        out
    }
}
