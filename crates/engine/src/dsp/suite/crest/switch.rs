//! Click-free changes of anything that cannot glide: a limiter style, a look-ahead, a clip
//! shape, an oversampling factor, a band count.
//!
//! [`Xfade`] keeps two copies of an engine. A change configures the idle copy, resets it and
//! feeds it the input for its latency (it starts from silence, so its first output would be a
//! jump), then crossfades over 20 ms with an equal-gain raised cosine. Both copies have the same
//! latency for a given setting, so the fade is between time-aligned signals and you can switch
//! styles while the drop plays and compare. A change that arrives during a fade waits for it to
//! end. Only one copy runs between changes.

use super::CHUNK;

/// An engine [`Xfade`] can switch.
pub trait Slot {
    /// The settings that need a switch (compared to decide whether one is due).
    type Cfg: Copy + PartialEq;
    fn cfg(&self) -> Self::Cfg;
    fn configure(&mut self, c: Self::Cfg);
    /// Process up to `CHUNK` frames in place.
    fn run(&mut self, l: &mut [f32], r: &mut [f32]);
    fn reset(&mut self);
    /// Samples of delay at the current settings.
    fn latency(&self) -> usize;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Steady,
    Warm,
    Fade,
}

pub struct Xfade<E: Slot> {
    pub e: [E; 2],
    cur: usize,
    phase: Phase,
    n: usize,
    warm: usize,
    fade: usize,
    sl: [f32; CHUNK],
    sr: [f32; CHUNK],
}

impl<E: Slot> Xfade<E> {
    pub fn new(a: E, b: E) -> Self {
        Xfade { e: [a, b], cur: 0, phase: Phase::Steady, n: 0, warm: 0, fade: 960, sl: [0.0; CHUNK], sr: [0.0; CHUNK] }
    }

    pub fn set_rate(&mut self, sr: f32) {
        self.fade = ((0.02 * sr) as usize).max(16);
    }

    pub fn active(&self) -> &E {
        &self.e[self.cur]
    }

    pub fn active_mut(&mut self) -> &mut E {
        &mut self.e[self.cur]
    }

    pub fn switching(&self) -> bool {
        self.phase != Phase::Steady
    }

    /// Both copies, for settings that glide (set on both so a switch lands on them).
    pub fn both(&mut self) -> &mut [E; 2] {
        &mut self.e
    }

    /// Jump straight to `c` (prepare, reset, before the first block): no fade.
    pub fn snap(&mut self, c: E::Cfg) {
        for e in self.e.iter_mut() {
            e.configure(c);
            e.reset();
        }
        self.phase = Phase::Steady;
        self.n = 0;
    }

    /// Asks for `c`; starts (or restarts) a switch when it differs from what plays.
    pub fn want(&mut self, c: E::Cfg) {
        let idle = 1 - self.cur;
        match self.phase {
            Phase::Steady => {
                if self.e[self.cur].cfg() != c {
                    self.start(idle, c);
                }
            }
            Phase::Warm => {
                if self.e[idle].cfg() != c {
                    if self.e[self.cur].cfg() == c {
                        // changed back before the fade began: drop the switch
                        self.phase = Phase::Steady;
                    } else {
                        self.start(idle, c);
                    }
                }
            }
            Phase::Fade => {}
        }
    }

    fn start(&mut self, idle: usize, c: E::Cfg) {
        self.e[idle].configure(c);
        self.e[idle].reset();
        self.warm = self.e[idle].latency();
        self.phase = Phase::Warm;
        self.n = 0;
    }

    pub fn reset(&mut self) {
        let c = self.e[self.cur].cfg();
        self.snap(c);
    }

    pub fn latency(&self) -> usize {
        self.e[self.cur].latency()
    }

    pub fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.phase == Phase::Steady {
            self.e[self.cur].run(l, r);
            return;
        }
        let n = l.len();
        let idle = 1 - self.cur;
        self.sl[..n].copy_from_slice(l);
        self.sr[..n].copy_from_slice(r);
        self.e[self.cur].run(l, r);
        self.e[idle].run(&mut self.sl[..n], &mut self.sr[..n]);
        let mut done = false;
        for i in 0..n {
            let w = match self.phase {
                Phase::Warm => {
                    self.n += 1;
                    if self.n >= self.warm {
                        self.phase = Phase::Fade;
                        self.n = 0;
                    }
                    0.0
                }
                Phase::Fade => {
                    self.n += 1;
                    let t = (self.n as f32 / self.fade as f32).min(1.0);
                    if self.n >= self.fade {
                        self.phase = Phase::Steady;
                        done = true;
                    }
                    0.5 - 0.5 * (std::f32::consts::PI * t).cos()
                }
                Phase::Steady => 1.0,
            };
            l[i] += (self.sl[i] - l[i]) * w;
            r[i] += (self.sr[i] - r[i]) * w;
        }
        if done {
            self.cur = idle;
        }
    }
}
