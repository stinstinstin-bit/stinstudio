//! Level: the engine's Vocal Leveler (`rider.rs`) run as it is, with what Lyric adds on top:
//!
//! - **Music**: with a key on the sidechain (the beat or the mix bus), the target follows the
//!   music's short-term loudness: the key's K-weighted level over about 1.5 s (long enough that
//!   kicks don't pump it) against its own level over about 30 s (seeded
//!   in the first two seconds), so a drop rides the vocal up and a breakdown lets it down, times Music, clamped to ±6 dB. It is applied as a slow gain after the
//!   rider, only while the voice is singing (the rider's own voice confidence), and a boost never
//!   takes the total past Boost max, so silence and bleed are never ridden up.
//! - **Sensitivity**: moves the rider's word gate (50 % = the gate as set, 100 % = 20 dB lower,
//!   0 % = 20 dB higher), so quiet words do or don't count as singing.
//!
//! The patent note in `rider.rs` (a local-versus-phrase error with confidence-limited boost, not
//! the activity-detector AGC structure of US7995775B2) holds here too: Music moves the target,
//! nothing else.

use crate::dsp::db_to_gain;
use crate::processor::{ParamBlock, ProcessCtx, Processor, METERS};
use crate::rider::{self, KWeight, Rider};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelSet {
    pub amount: f32,
    pub phrase: f32,
    pub up: f32,
    pub down: f32,
    pub speed: f32,
    pub auto: bool,
    pub target: f32,
    pub floor: f32,
    /// the old Leveler's look value (0 short, 1 long, 2 live)
    pub look: f32,
    pub gate: f32,
    pub sens: f32,
    /// 0..1
    pub music: f32,
}

impl Default for LevelSet {
    fn default() -> Self {
        LevelSet {
            amount: 75.0,
            phrase: 45.0,
            up: 5.0,
            down: 6.0,
            speed: 0.0,
            auto: true,
            target: -24.0,
            floor: -70.0,
            look: 2.0,
            gate: -60.0,
            sens: 50.0,
            music: 0.0,
        }
    }
}

/// Largest Music move, dB.
pub const MUSIC_DB: f32 = 6.0;

pub struct LevelMode {
    sr: f32,
    pub rider: Box<Rider>,
    set: LevelSet,
    pushed: Option<LevelSet>,
    kw: KWeight,
    short1: f64,
    short: f64,
    long: f64,
    k_short: f64,
    k_long: f64,
    seen: f64,
    music_db: f32,
    gain: f32,
    k_gain: f32,
    pub meters: [f32; 4],
}

impl Default for LevelMode {
    fn default() -> Self {
        LevelMode {
            sr: 48_000.0,
            rider: Box::default(),
            set: LevelSet::default(),
            pushed: None,
            kw: KWeight::default(),
            short1: 0.0,
            short: 0.0,
            long: 0.0,
            k_short: 0.0,
            k_long: 0.0,
            seen: 0.0,
            music_db: 0.0,
            gain: 1.0,
            k_gain: 0.0,
            meters: [0.0; 4],
        }
    }
}

pub fn latency(set: &LevelSet, sr: f32) -> usize {
    rider::latency_samples(set.speed, set.look, sr)
}

impl LevelMode {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.rider.prepare(sr, max_block);
        self.kw = KWeight::new(sr);
        self.k_short = 1.0 - (-1.0 / (0.75 * sr as f64)).exp();
        self.k_long = 1.0 - (-1.0 / (30.0 * sr as f64)).exp();
        self.k_gain = 1.0 - (-1.0 / (0.3 * sr)).exp();
        self.pushed = None;
        self.push();
        self.reset();
    }

    pub fn set(&mut self, s: &LevelSet) {
        self.set = *s;
        self.push();
    }

    fn push(&mut self) {
        if self.pushed == Some(self.set) {
            return;
        }
        let s = self.set;
        let mut pb = ParamBlock::default();
        let v = &mut pb.values;
        v[rider::idx::AMOUNT] = s.amount;
        v[rider::idx::PHRASE] = s.phrase;
        v[rider::idx::UP] = s.up;
        v[rider::idx::DOWN] = s.down;
        v[rider::idx::SPEED] = s.speed;
        v[rider::idx::AUTO] = if s.auto { 1.0 } else { 0.0 };
        v[rider::idx::TARGET] = s.target;
        v[rider::idx::FLOOR] = s.floor;
        v[rider::idx::LOOK] = s.look;
        v[rider::idx::OUT] = 0.0;
        v[rider::idx::GATE] = (s.gate + (50.0 - s.sens) * 0.4).clamp(-100.0, -10.0);
        self.rider.set_params(&pb);
        self.pushed = Some(s);
    }

    pub fn reset(&mut self) {
        self.rider.reset();
        self.kw.reset();
        self.short1 = 0.0;
        self.short = 0.0;
        self.long = 0.0;
        self.seen = 0.0;
        self.music_db = 0.0;
        self.gain = 1.0;
        self.meters = [0.0; 4];
    }

    /// The Music offset asked for now (dB, for meters and tests).
    pub fn music_db(&self) -> f32 {
        self.music_db
    }

    /// The Music gain applied now (dB, after its smoothing).
    pub fn music_gain_db(&self) -> f32 {
        20.0 * self.gain.max(1e-6).log10()
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        self.rider.process(l, r, ctx);
        let mut m = [0.0f32; METERS];
        self.rider.meters(&mut m);
        self.meters.copy_from_slice(&m[..4]);
        let s = self.set;
        // Music: the key's short-term against long-term loudness
        let mut want_db = 0.0f32;
        if let (Some(k), true) = (key, s.music > 0.0) {
            for &x in k {
                let y = self.kw.tick(if x.is_finite() { x } else { 0.0 }) as f64;
                let p = y * y;
                // two poles: the kick's ripple is gone, a section change still shows in ~1.5 s
                self.short1 += (p - self.short1) * self.k_short;
                self.short += (self.short1 - self.short) * self.k_short;
                // the reference starts from the music's own level, then moves slowly
                if self.seen < 2.0 * self.sr as f64 {
                    self.long = self.short;
                } else {
                    self.long += (p - self.long) * self.k_long;
                }
                self.seen += 1.0;
            }
            if self.seen > 0.5 * self.sr as f64 && self.long > 1e-9 {
                let d = 10.0 * (self.short.max(1e-12) / self.long).log10() as f32;
                want_db = (d * s.music).clamp(-MUSIC_DB, MUSIC_DB);
            }
        }
        // only while the voice sings, and never past Boost max in total
        let singing = m[3] > 0.5;
        if !singing {
            want_db = 0.0;
        }
        let room = (s.up - m[0].max(0.0)).max(0.0);
        let want_db = want_db.min(room);
        self.music_db = want_db;
        let tgt = db_to_gain(want_db);
        for i in 0..l.len() {
            self.gain += (tgt - self.gain) * self.k_gain;
            l[i] *= self.gain;
            r[i] *= self.gain;
        }
    }
}
