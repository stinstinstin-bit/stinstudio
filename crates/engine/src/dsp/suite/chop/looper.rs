//! Loop mode: the recording as a loop that follows the song's tempo map and key. Where the
//! loop is comes from the song's beat every sample (bar-locked, or counted from the note), so
//! it follows tempo ramps and lands bar 1 of every repeat on the beat; six stretch algorithms
//! turn that position into sound:
//! - **Tape**: the read rate follows the tempo (pitch with it); key shifts go through the
//!   shared splice pitch shifter.
//! - **Beats**: each hit starts at its tempo-mapped beat at its own speed; a slowed hit's gap
//!   is filled by a ping-pong of its last 30 ms, so drums stay punchy.
//! - **Tonal / Studio**: a pitch-keeping stretch rendered off the thread with the engine's
//!   stretcher ([`super::analysis::render_variant`]); until it matches the tempo and key the loop
//!   plays as Tape, then crossfades over 10 ms.
//! - **Texture**: overlapping jittered grains (a private copy of the grain idea; Grove owns
//!   the shared grain engine).
//! - **Formant**: buffer PSOLA, formant independent by ±24 st.
//!
//! Perform keys (top octave, from C7 = key 96): stutter, reverse, half speed, tape stop, filter
//! dip, +12, mute; note-level, they move where the loop reads, never the song.

use crate::dsp::flush;
use crate::dsp::shared::modbank::{Env, EnvParams};
use crate::dsp::shared::pitch::PitchShifter;
use crate::dsp::shared::svf::{Svf, SvfCoefs};
use crate::sources::Audio;

use super::data::ChopData;
use super::params as pr;
use super::read::{read, Grains, Sinc, Texture};

/// First perform key (C7).
pub const PERFORM_KEY: u8 = 96;
pub const PERF_STUTTER: usize = 0;
pub const PERF_REVERSE: usize = 1;
pub const PERF_HALF: usize = 2;
pub const PERF_STOP: usize = 3;
pub const PERF_DIP: usize = 4;
pub const PERF_UP: usize = 5;
pub const PERF_MUTE: usize = 6;
pub const N_PERF: usize = 7;
/// Retrigger crossfade and variant hand-off time.
pub const XFADE_S: f32 = 0.01;
/// Beats: crossfade into each hit.
pub const HIT_XF_S: f32 = 0.001;
/// Beats: the tail a slowed hit loops.
pub const FILL_S: f64 = 0.03;

/// The values Loop mode reads each sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct LoopLive {
    pub beat: f64,
    pub bpm: f64,
    /// Semitones from the knobs and the key (not the note).
    pub shift: f32,
    pub formant: f32,
    pub cutoff: f32,
    pub reso: f32,
    pub filter: u8,
    pub algo: u8,
    pub from_note: bool,
    pub beats: f64,
    pub stutter: f64,
    pub interp: u8,
}

struct Player {
    alive: bool,
    held: bool,
    key: u8,
    id: i32,
    anchor: f64,
    semis: f32,
    vel: f32,
    env: Env,
    xf: f32,
    xf_step: f32,
    grains: Grains,
    texture: Texture,
}

impl Player {
    fn new(sr: f32) -> Self {
        Player {
            alive: false,
            held: false,
            key: 0,
            id: 0,
            anchor: 0.0,
            semis: 0.0,
            vel: 1.0,
            env: Env::default(),
            xf: 0.0,
            xf_step: 0.0,
            grains: Grains::new(sr),
            texture: Texture::new(sr),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Perf {
    on: bool,
    beat: f64,
    phase: f64,
}

pub struct Looper {
    sr: f32,
    players: [Player; 2],
    cur: usize,
    perf: [Perf; N_PERF],
    /// Which time perform drives the read now, and the dip at a change.
    time_perf: Option<usize>,
    pending: Option<Option<usize>>,
    dip: f32,
    shifter: PitchShifter,
    ps_mix: f32,
    var_mix: f32,
    svf: [Svf; 2],
    dip_amt: f32,
    up_amt: f32,
    mute_amt: f32,
    pub envp: EnvParams,
}

impl Looper {
    pub fn new(sr: f32) -> Self {
        let mut shifter = PitchShifter::default();
        shifter.prepare(sr);
        Looper {
            sr,
            players: [Player::new(sr), Player::new(sr)],
            cur: 0,
            perf: [Perf::default(); N_PERF],
            time_perf: None,
            pending: None,
            dip: 1.0,
            shifter,
            ps_mix: 0.0,
            var_mix: 0.0,
            svf: [Svf::default(); 2],
            dip_amt: 0.0,
            up_amt: 0.0,
            mute_amt: 0.0,
            envp: super::voice::env_params(0.1, 0.0, 1000.0, 1.0, 20.0, sr),
        }
    }

    pub fn active(&self) -> bool {
        self.players.iter().any(|p| p.alive)
    }

    pub fn kill_all(&mut self) {
        for p in &mut self.players {
            p.alive = false;
        }
        self.perf = [Perf::default(); N_PERF];
        self.time_perf = None;
        self.pending = None;
        self.dip = 1.0;
        self.shifter.reset();
        self.ps_mix = 0.0;
        self.var_mix = 0.0;
        self.svf = [Svf::default(); 2];
        self.dip_amt = 0.0;
        self.up_amt = 0.0;
        self.mute_amt = 0.0;
    }

    pub fn release_all(&mut self) {
        for p in self.players.iter_mut().filter(|p| p.alive) {
            p.held = false;
            p.env.release();
        }
        for (i, f) in self.perf.iter_mut().enumerate() {
            if f.on {
                f.on = false;
                if Some(i) == self.time_perf {
                    self.pending = Some(None);
                }
            }
        }
    }

    /// A note at `beat`: the loop starts (crossfading from one already playing).
    pub fn note_on(&mut self, key: u8, vel: f32, id: i32, beat: f64) {
        let sr = self.sr;
        let step = 1.0 / (XFADE_S * sr);
        let old = self.cur;
        let xf0 = if self.players[old].alive { 0.0 } else { 1.0 };
        if self.players[old].alive {
            self.players[old].xf_step = -step;
            self.cur = 1 - old;
        }
        let p = &mut self.players[self.cur];
        p.alive = true;
        p.held = true;
        p.key = key;
        p.id = id;
        p.anchor = beat;
        p.semis = key as f32 - 60.0;
        p.vel = vel;
        p.env.start();
        p.xf = xf0;
        p.xf_step = if p.xf < 1.0 { step } else { 0.0 };
        p.grains.reset();
        p.texture.reset();
    }

    pub fn note_off(&mut self, key: u8, id: i32) {
        for p in self.players.iter_mut().filter(|p| p.alive && p.held && p.key == key && p.id == id) {
            p.held = false;
            p.env.release();
        }
    }

    /// A perform key went down or up at `beat`, the loop then at phase `phase`.
    pub fn perform(&mut self, k: usize, down: bool, beat: f64, live: &LoopLive) {
        if k >= N_PERF {
            return;
        }
        let phase = self.phase(live, beat);
        self.perf[k] = Perf { on: down, beat, phase };
        if matches!(k, PERF_STUTTER | PERF_REVERSE | PERF_HALF | PERF_STOP) {
            let next = if down {
                Some(k)
            } else if self.time_perf == Some(k) {
                None
            } else {
                return;
            };
            self.pending = Some(next);
        }
    }

    /// The loop position (beats) the current player plays at song beat `beat`, before performs.
    fn raw_phase(live: &LoopLive, anchor: f64, beat: f64) -> f64 {
        let l = live.beats.max(1e-3);
        if live.from_note {
            (beat - anchor).rem_euclid(l)
        } else {
            beat.rem_euclid(l)
        }
    }

    fn phase(&self, live: &LoopLive, beat: f64) -> f64 {
        let p = &self.players[self.cur];
        let raw = Self::raw_phase(live, p.anchor, beat);
        let Some(k) = self.time_perf else { return raw };
        let f = self.perf[k];
        let d = (beat - f.beat).max(0.0);
        let l = live.beats.max(1e-3);
        let ph = match k {
            PERF_STUTTER => f.phase + d.rem_euclid(live.stutter.max(1.0 / 64.0)),
            PERF_REVERSE => f.phase - d,
            PERF_HALF => f.phase + d * 0.5,
            _ => f.phase + if d < 1.0 { d - d * d * 0.5 } else { 0.5 },
        };
        ph.rem_euclid(l)
    }

    /// One sample of the loop, added to `out`.
    #[inline]
    pub fn tick(&mut self, d: &ChopData, live: &LoopLive, sinc: &Sinc, out: &mut [f32; 2]) {
        let Some(a) = d.audio.as_ref() else {
            self.kill_all();
            return;
        };
        if !self.active() {
            return;
        }
        let sr = self.sr;
        // a time perform starts or ends: dip, switch the mapping at the bottom, come back
        if self.pending.is_some() {
            self.dip -= 1.0 / (0.0015 * sr);
            if self.dip <= 0.0 {
                self.dip = 0.0;
                self.time_perf = self.pending.take().unwrap_or(None);
            }
        } else if self.dip < 1.0 {
            self.dip = (self.dip + 1.0 / (0.0015 * sr)).min(1.0);
        }
        let smooth = 1.0 - (-1.0 / (0.01 * sr)).exp();
        let tgt = |on: bool| if on { 1.0 } else { 0.0 };
        self.dip_amt += (tgt(self.perf[PERF_DIP].on) - self.dip_amt) * smooth;
        self.up_amt += (tgt(self.perf[PERF_UP].on) - self.up_amt) * smooth;
        self.mute_amt += (tgt(self.perf[PERF_MUTE].on) - self.mute_amt) * smooth;
        let l = live.beats.max(1e-3);
        let frames = a.frames as f64;
        let ssr = a.sr as f64;
        let spb = 60.0 / live.bpm.max(1.0) * sr as f64;
        let algo = live.algo as usize;
        let mut sum = [0f32; 2];
        let up = if self.up_amt > 0.5 { 12.0 } else { 0.0 };
        let mut stop_gain = 1.0f32;
        if self.time_perf == Some(PERF_STOP) {
            let dd = (live.beat - self.perf[PERF_STOP].beat).max(0.0) as f32;
            stop_gain = (1.0 - dd).max(0.0);
        }
        let reverse = self.time_perf == Some(PERF_REVERSE);
        let adv_beats = live.bpm / 60.0 / sr as f64;
        let rate_mul = match self.time_perf {
            Some(PERF_REVERSE) => -1.0,
            Some(PERF_HALF) => 0.5,
            Some(PERF_STOP) => (1.0 - (live.beat - self.perf[PERF_STOP].beat).max(0.0)).max(0.0),
            _ => 1.0,
        };
        // variant usable now?
        let shift_now = live.shift + up;
        let var_ok = (algo == pr::ST_TONAL || algo == pr::ST_STUDIO)
            && d.variant
                .as_ref()
                .is_some_and(|v| (v.bpm - live.bpm).abs() < 0.01 && (v.semis - shift_now - self.players[self.cur].semis).abs() < 0.01);
        let vstep = 1.0 / (XFADE_S * sr);
        self.var_mix = if var_ok { (self.var_mix + vstep).min(1.0) } else { (self.var_mix - vstep).max(0.0) };
        let mut tape_shift = 0.0f32;
        for pi in 0..2 {
            if !self.players[pi].alive {
                continue;
            }
            let ph = if pi == self.cur { self.phase(live, live.beat) } else { Self::raw_phase(live, self.players[pi].anchor, live.beat) };
            let p = &mut self.players[pi];
            let semis = shift_now + p.semis;
            let rho = (semis / 12.0).exp2();
            let sp = ph / l * frames;
            let adv = frames / l * adv_beats * rate_mul;
            let x = match algo {
                pr::ST_BEATS => beats_read(a, &d.onsets, l, ph, spb, rho, live.interp, sinc, sr),
                pr::ST_TEXTURE => p.texture.tick(a, sp, rho, live.interp, sinc, sr, 0.0, frames),
                pr::ST_FORMANT => {
                    p.grains.tick(a, &d.marks, sp, adv, rho, (live.formant / 12.0).exp2(), live.interp, sinc, sr, 0.0, frames)
                }
                _ => {
                    let t = read(a, sp, live.interp, sinc);
                    if pi == self.cur {
                        tape_shift = semis;
                    }
                    if self.var_mix > 0.0 && pi == self.cur {
                        if let Some(v) = d.variant.as_ref() {
                            let vf = v.audio.frames as f64;
                            let y = read(&v.audio, ph / l * vf, live.interp, sinc);
                            let m = self.var_mix;
                            [t[0] * (1.0 - m) + y[0] * m, t[1] * (1.0 - m) + y[1] * m]
                        } else {
                            t
                        }
                    } else {
                        t
                    }
                }
            };
            let _ = (reverse, ssr);
            let g = p.env.advance(1.0, &self.envp) * p.xf * p.vel;
            if p.xf_step != 0.0 {
                p.xf = (p.xf + p.xf_step).clamp(0.0, 1.0);
                if p.xf <= 0.0 {
                    p.alive = false;
                }
                if p.xf >= 1.0 {
                    p.xf_step = 0.0;
                }
            }
            if p.env.idle() {
                p.alive = false;
            }
            sum[0] += x[0] * g;
            sum[1] += x[1] * g;
        }
        // Tape (and a variant not ready yet) shifts key through the splice shifter
        let want_ps = matches!(algo, pr::ST_TAPE | pr::ST_TONAL | pr::ST_STUDIO) && tape_shift.abs() > 0.01 && self.var_mix < 1.0;
        self.ps_mix = if want_ps { (self.ps_mix + vstep).min(1.0) } else { (self.ps_mix - vstep).max(0.0) };
        if self.ps_mix > 0.0 {
            let y = self.shifter.tick(sum, (tape_shift / 12.0).exp2());
            let m = self.ps_mix * (1.0 - self.var_mix);
            sum = [sum[0] * (1.0 - m) + y[0] * m, sum[1] * (1.0 - m) + y[1] * m];
        }
        // filter (with the dip perform)
        let dipf = 1.0 - 0.9 * self.dip_amt;
        if live.filter != 0 || self.dip_amt > 1e-4 {
            let fc = (live.cutoff * dipf * dipf).clamp(20.0, 0.45 * sr);
            let c = SvfCoefs::new(fc, 0.5 + live.reso * 11.5, sr);
            let f = if live.filter == 0 { 1 } else { live.filter };
            for (x, s) in sum.iter_mut().zip(self.svf.iter_mut()) {
                let (lp, bp, hp) = s.tick(&c, *x);
                *x = match f {
                    1 => lp,
                    2 => bp,
                    3 => hp,
                    4 => lp + hp,
                    _ => *x + 2.0 * bp,
                };
            }
        }
        let g = self.dip * stop_gain * (1.0 - self.mute_amt);
        out[0] += flush(sum[0] * g);
        out[1] += flush(sum[1] * g);
    }
}

/// Beats stretch: the hit `ph` falls in starts at its beat and plays at its own speed `rho`;
/// past its end it ping-pongs its last 30 ms; the previous hit crossfades out over 1 ms.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn beats_read(a: &Audio, onsets: &[usize], l: f64, ph: f64, spb: f64, rho: f32, q: u8, sinc: &Sinc, sr: f32) -> [f32; 2] {
    let frames = a.frames as f64;
    let n = onsets.len();
    let on = |k: usize| if n == 0 { 0.0 } else { onsets[k % n] as f64 };
    let nseg = n.max(1);
    let beat_of = |k: usize| on(k) / frames * l;
    let k = if n == 0 { 0 } else { onsets.partition_point(|&o| (o as f64) / frames * l <= ph).max(1) - 1 };
    let ssr = a.sr as f64;
    let seg = |k: usize, el: f64| -> [f32; 2] {
        let s0 = on(k);
        let s1 = if k + 1 < nseg { on(k + 1) } else { frames };
        let len = (s1 - s0).max(1.0);
        let e = el * ssr / sr as f64 * rho as f64;
        let lt = (FILL_S * ssr).min(len * 0.5).max(1.0);
        let pos = if e < len - lt {
            s0 + e
        } else {
            let u = (e - (len - lt)).rem_euclid(2.0 * lt);
            s1 - lt + if u < lt { u } else { 2.0 * lt - u }
        };
        read(a, pos, q, sinc)
    };
    let el = (ph - beat_of(k)).max(0.0) * spb;
    let cur = seg(k, el);
    let xf = (HIT_XF_S * sr) as f64;
    if el >= xf {
        return cur;
    }
    let pk = (k + nseg - 1) % nseg;
    let mut pb = beat_of(pk);
    if pk >= k {
        pb -= l;
    }
    let prev = seg(pk, (ph - pb).max(0.0) * spb);
    let w = (el / xf) as f32;
    [cur[0] * w + prev[0] * (1.0 - w), cur[1] * w + prev[1] * (1.0 - w)]
}
