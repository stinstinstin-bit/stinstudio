//! What Lens adds to the engine's loudness meter (`dsp::loudness::Loudness`, which it runs
//! unchanged): loudest momentary and short-term, PSR and PLR, the relative-gate indicator,
//! targets and per-platform turn-downs, loudness per song section, and the squash count.
//! Everything here reads the meter's own numbers at the end of each 100 ms step, so nothing is
//! measured twice and Lens reads exactly what the Analyzer reads.
//!
//! - **PSR** (peak to short-term loudness ratio, Youlean's term): the true peak of the last 3 s
//!   minus the short-term loudness. Under about 6 dB the music is squashed.
//! - **PLR** (peak to loudness ratio): the song's true-peak maximum minus its integrated
//!   loudness.
//! - **Sections**: the engine passes the current section (1–16) and whether it is a drop; each
//!   section keeps its 400 ms blocks in 0.1 LU bins (power sums, so the mean is exact) and gates
//!   them like integrated loudness (−70 LUFS, then 10 LU under the section's own level).

use super::params::SECTIONS;

pub const PLATFORMS: usize = 7;
pub const PLATFORM_NAMES: [&str; PLATFORMS] = ["Spotify", "Apple Music", "YouTube", "Tidal", "Amazon", "Deezer", "SoundCloud"];
/// Reference level of each platform (LUFS); `None` = does not normalise.
const PLATFORM_LUFS: [Option<f32>; PLATFORMS] = [Some(-14.0), Some(-16.0), Some(-14.0), Some(-14.0), Some(-14.0), Some(-15.0), None];
/// Whether the platform turns quiet songs up (only as far as their true peak allows, −1 dBTP).
const PLATFORM_UP: [bool; PLATFORMS] = [true, true, false, false, false, false, false];
const UP_TP_LIMIT: f32 = -1.0;

const ABS_GATE: f64 = -70.0;
const SEC_BINS: usize = 800;
const SEC_BIN_LU: f64 = 0.1;
const OFFSET: f64 = -0.691;

/// The meter's readings at a step's end, as the engine's Analyzer reports them.
#[derive(Clone, Copy, Debug, Default)]
pub struct StepIn {
    pub m: f32,
    pub s: f32,
    pub i: f32,
    pub lra: f32,
    pub tp_max_db: f32,
    pub tp_step_db: f32,
    pub measured: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudReadings {
    pub m: f32,
    pub s: f32,
    pub i: f32,
    pub lra: f32,
    pub m_max: f32,
    pub s_max: f32,
    pub tp_max: f32,
    pub tp_now: f32,
    /// true peak of the last 3 s
    pub tp_3s: f32,
    pub psr: f32,
    pub plr: f32,
    /// the chosen target band (LUFS); equal ends for a single value; NaN-free: `has_target`
    pub has_target: bool,
    pub target_lo: f32,
    pub target_hi: f32,
    /// integrated minus the nearest end of the target band (0 inside it)
    pub to_target: f32,
    /// momentary is under the relative gate (10 LU below integrated)
    pub below_gate: bool,
    pub measured: f32,
    /// gain each platform applies (dB, negative = turned down)
    pub platforms: [f32; PLATFORMS],
    /// integrated loudness per section (index 0 = no section), −200 = nothing measured
    pub sections: [f32; SECTIONS + 1],
    pub section_drop: [bool; SECTIONS + 1],
    /// loudest minus quietest drop section (LU), 0 with fewer than two drops
    pub drop_spread: f32,
    /// share of the counted steps with PSR under the squash threshold, and seconds counted
    pub squash_share: f32,
    pub squash_secs: f32,
}

impl Default for LoudReadings {
    fn default() -> Self {
        LoudReadings {
            m: -200.0,
            s: -200.0,
            i: -200.0,
            lra: -1.0,
            m_max: -200.0,
            s_max: -200.0,
            tp_max: -200.0,
            tp_now: -200.0,
            tp_3s: -200.0,
            psr: 0.0,
            plr: 0.0,
            has_target: false,
            target_lo: 0.0,
            target_hi: 0.0,
            to_target: 0.0,
            below_gate: false,
            measured: 0.0,
            platforms: [0.0; PLATFORMS],
            sections: [-200.0; SECTIONS + 1],
            section_drop: [false; SECTIONS + 1],
            drop_spread: 0.0,
            squash_share: 0.0,
            squash_secs: 0.0,
        }
    }
}

/// Settings the readings depend on.
#[derive(Clone, Copy, Debug)]
pub struct LoudSet {
    /// target band (LUFS), None = no target
    pub target: Option<(f32, f32)>,
    pub squash_psr: f32,
    pub section: usize,
    pub in_drop: bool,
}

struct Section {
    pw: [f64; SEC_BINS],
    n: [u32; SEC_BINS],
}

impl Section {
    fn clear(&mut self) {
        self.pw.fill(0.0);
        self.n.fill(0);
    }
    fn add(&mut self, l: f64) {
        if !(l > ABS_GATE) {
            return;
        }
        let b = (((l - ABS_GATE) / SEC_BIN_LU) as usize).min(SEC_BINS - 1);
        self.pw[b] += 10f64.powf((l - OFFSET) / 10.0);
        self.n[b] += 1;
    }
    fn mean_from(&self, from: usize) -> Option<f64> {
        let (mut s, mut c) = (0.0, 0u64);
        for b in from..SEC_BINS {
            s += self.pw[b];
            c += u64::from(self.n[b]);
        }
        (c > 0).then(|| OFFSET + 10.0 * (s / c as f64).log10())
    }
    fn integrated(&self) -> Option<f64> {
        let ungated = self.mean_from(0)?;
        let rel = ungated - 10.0;
        let from = if rel > ABS_GATE { (((rel - ABS_GATE) / SEC_BIN_LU) as usize).min(SEC_BINS - 1) } else { 0 };
        self.mean_from(from)
    }
}

pub struct LoudExtras {
    tp_ring: [f32; 30],
    tp_head: usize,
    sections: Box<[Section]>,
    squash_hits: u32,
    squash_steps: u32,
    pub out: LoudReadings,
}

fn db_amp(a: f32) -> f32 {
    if a > 1e-10 {
        20.0 * a.log10()
    } else {
        -200.0
    }
}

impl Default for LoudExtras {
    fn default() -> Self {
        Self::new()
    }
}

impl LoudExtras {
    pub fn new() -> Self {
        let sections = (0..=SECTIONS).map(|_| Section { pw: [0.0; SEC_BINS], n: [0; SEC_BINS] }).collect::<Vec<_>>().into_boxed_slice();
        LoudExtras { tp_ring: [0.0; 30], tp_head: 0, sections, squash_hits: 0, squash_steps: 0, out: LoudReadings::default() }
    }

    /// A new measurement (playback started, or a manual reset).
    pub fn restart(&mut self) {
        for s in self.sections.iter_mut() {
            s.clear();
        }
        self.squash_hits = 0;
        self.squash_steps = 0;
        let o = &mut self.out;
        o.m_max = -200.0;
        o.s_max = -200.0;
        o.sections = [-200.0; SECTIONS + 1];
        o.section_drop = [false; SECTIONS + 1];
        o.drop_spread = 0.0;
        o.squash_share = 0.0;
        o.squash_secs = 0.0;
    }

    /// Forgets the 3 s true-peak window (transport jump); keeps the song's readings.
    pub fn reset(&mut self) {
        self.tp_ring = [0.0; 30];
        self.tp_head = 0;
    }

    pub fn end_step(&mut self, x: &StepIn, set: &LoudSet, counting: bool) {
        let lin = |d: f32| if d > -199.0 { 10f32.powf(d / 20.0) } else { 0.0 };
        self.tp_ring[self.tp_head] = lin(x.tp_step_db);
        self.tp_head = (self.tp_head + 1) % self.tp_ring.len();
        let tp3 = self.tp_ring.iter().fold(0.0f32, |m, &v| m.max(v));
        let o = &mut self.out;
        o.m = x.m;
        o.s = x.s;
        o.i = x.i;
        o.lra = x.lra;
        o.tp_max = x.tp_max_db;
        o.tp_now = x.tp_step_db;
        o.tp_3s = db_amp(tp3);
        o.measured = x.measured;
        let live = |v: f32| v > -199.0;
        o.psr = if live(x.s) && live(o.tp_3s) { o.tp_3s - x.s } else { 0.0 };
        o.plr = if live(x.i) && live(x.tp_max_db) { x.tp_max_db - x.i } else { 0.0 };
        o.below_gate = live(x.i) && (!live(x.m) || x.m < x.i - 10.0);
        if counting {
            if live(x.m) {
                o.m_max = o.m_max.max(x.m);
            }
            if live(x.s) {
                o.s_max = o.s_max.max(x.s);
            }
            // sections
            let sec = set.section.min(SECTIONS);
            if sec > 0 && live(x.m) {
                self.sections[sec].add(x.m as f64);
                if let Some(v) = self.sections[sec].integrated() {
                    o.sections[sec] = v as f32;
                }
                if set.in_drop {
                    o.section_drop[sec] = true;
                }
            }
            // squash: the drop's steps when the song says where the drops are, else the loud part
            let counted = if set.in_drop { live(x.s) } else { sec == 0 && live(x.s) && live(x.i) && x.s >= x.i - 2.0 };
            if counted {
                self.squash_steps += 1;
                if o.psr < set.squash_psr {
                    self.squash_hits += 1;
                }
            }
            o.squash_secs = self.squash_steps as f32 * 0.1;
            o.squash_share = if self.squash_steps > 0 { self.squash_hits as f32 / self.squash_steps as f32 } else { 0.0 };
        }
        let drops = (1..=SECTIONS).filter(|&k| o.section_drop[k] && live(o.sections[k]));
        let (mut lo, mut hi, mut n) = (f32::MAX, f32::MIN, 0);
        for k in drops {
            lo = lo.min(o.sections[k]);
            hi = hi.max(o.sections[k]);
            n += 1;
        }
        o.drop_spread = if n >= 2 { hi - lo } else { 0.0 };
        // targets
        match set.target {
            Some((a, b)) => {
                o.has_target = true;
                o.target_lo = a.min(b);
                o.target_hi = a.max(b);
                o.to_target = if !live(x.i) {
                    0.0
                } else if x.i < o.target_lo {
                    x.i - o.target_lo
                } else if x.i > o.target_hi {
                    x.i - o.target_hi
                } else {
                    0.0
                };
            }
            None => {
                o.has_target = false;
                o.to_target = 0.0;
            }
        }
        for p in 0..PLATFORMS {
            o.platforms[p] = match (PLATFORM_LUFS[p], live(x.i)) {
                (Some(t), true) => {
                    let g = t - x.i;
                    if g <= 0.0 || !PLATFORM_UP[p] {
                        g.min(0.0)
                    } else {
                        g.min((UP_TP_LIMIT - x.tp_max_db).max(0.0))
                    }
                }
                _ => 0.0,
            };
        }
    }
}
