//! The Health checker: eight checks in plain words, each a rule over Lens's own readings, with
//! time hysteresis so a warning neither flickers nor lingers (it rises once its condition has
//! held for the check's time and clears after the condition has been gone for [`CLEAR_S`]).
//! Each names the plugin that fixes it; nothing changes until the user presses Fix (that, and
//! the Fix itself, is the studio's job: see "Plugging in" in the module docs).
//!
//! The checks split the stereo problems so one cause raises one check: **Phase** owns sustained
//! negative correlation in any band (and kick against bass cancelling at onsets); **Low end**
//! owns side energy below the mono frequency while the low band is not out of phase; **Mono**
//! owns brief cancellation (mono loss over its threshold) in the bands above the mono frequency
//! while Phase is quiet.

use super::compare::CompareReadings;
use super::loud::LoudReadings;
use super::spectrum::{SpecReadings, TONE};
use super::stats::ChanReadings;
use super::stereo::{StereoMeter, StereoReadings};
use crate::dsp::shared::meters::{BAND_EDGES, STEREO_BANDS};

pub const CHECKS: usize = 8;
pub const PHASE: usize = 0;
pub const MONO: usize = 1;
pub const LOW_END: usize = 2;
pub const CLASH: usize = 3;
pub const LOUDNESS: usize = 4;
pub const SQUASH: usize = 5;
pub const CLIPPING: usize = 6;
pub const TONE_CHECK: usize = 7;

pub const NAMES: [&str; CHECKS] = ["Phase", "Mono", "Low end", "Clash", "Loudness", "Squash", "Clipping", "Tone"];
/// Who fixes each check (the Fix button opens it).
pub const FIX: [&str; CHECKS] = [
    "Gyre Width (or Carve all-pass on the bass)",
    "Gyre Width",
    "Gyre Width bass mono",
    "Carve make room",
    "Crest",
    "Grip or Crest",
    "Crest Clip or Limit",
    "Carve",
];

/// Quiet items (bits of [`HealthReadings::quiet`]).
pub const QUIET_DC: u32 = 1;
pub const QUIET_RUMBLE: u32 = 2;
pub const QUIET_TILT: u32 = 4;
pub const QUIET_BAD: u32 = 8;
pub const QUIET_HEADROOM: u32 = 16;
pub const QUIET_NAMES: [&str; 5] = ["DC offset", "Rumble below 25 Hz", "Left-right tilt", "Bad samples", "Headroom before mastering"];

/// A warning clears once its condition has been gone this long (s).
pub const CLEAR_S: f32 = 3.0;
/// Integrated loudness needs this much music before it is judged (s).
const LOUD_WAIT_S: f32 = 10.0;
const TONE_WAIT_S: f32 = 5.0;
const SQUASH_WAIT_S: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Ok,
    Problem,
    /// not enough to go on yet (no key, too little music)
    Waiting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Item {
    pub state: State,
    /// the number the check reads (its unit depends on the check)
    pub value: f32,
    /// which band or part (tone band, stereo band, section), when it applies
    pub at: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HealthReadings {
    pub items: [Item; CHECKS],
    /// bit per check with a problem
    pub problems: u32,
    /// quiet items (bits)
    pub quiet: u32,
}

/// Thresholds, after the Health sensitivity is applied.
#[derive(Clone, Copy, Debug)]
pub struct HealthSet {
    pub phase_s: f32,
    pub mono_db: f32,
    pub side_low_db: f32,
    pub low_hz: f32,
    pub squash_psr: f32,
    pub squash_share: f32,
    pub loud_tol: f32,
    pub drop_lu: f32,
    pub tone_db: f32,
    pub clash: f32,
    pub ceiling_db: f32,
    pub kick_bass: bool,
    pub reference: bool,
    pub limited: bool,
    pub style: [f32; TONE],
}

#[derive(Clone, Copy, Debug, Default)]
struct Flag {
    on: bool,
    t_true: f32,
    t_false: f32,
}

impl Flag {
    fn update(&mut self, cond: bool, dt: f32, on_after: f32) -> bool {
        self.update_held(cond, cond, dt, on_after)
    }

    /// `raise` must hold for `on_after` to raise the flag; `hold` (a looser condition) keeps it
    /// up: it clears once `hold` has been false for [`CLEAR_S`].
    fn update_held(&mut self, raise: bool, hold: bool, dt: f32, on_after: f32) -> bool {
        if hold {
            self.t_false = 0.0;
        } else {
            self.t_false += dt;
            if self.t_false + 1e-4 >= CLEAR_S {
                self.on = false;
            }
        }
        if raise {
            self.t_true += dt;
            if self.t_true + 1e-4 >= on_after {
                self.on = true;
            }
        } else {
            self.t_true = 0.0;
        }
        self.on
    }
}

pub struct Inputs<'a> {
    pub loud: &'a LoudReadings,
    pub stereo: &'a StereoReadings,
    pub spec: &'a SpecReadings,
    pub chans: &'a [ChanReadings; 2],
    pub cmp: &'a CompareReadings,
}

#[derive(Default)]
pub struct Health {
    flags: [Flag; CHECKS],
    pub out: HealthReadings,
}

impl Health {
    pub fn restart(&mut self) {
        *self = Health::default();
    }

    pub fn update(&mut self, x: &Inputs, s: &HealthSet, dt: f32) {
        let mut items = [Item::default(); CHECKS];
        let st = x.stereo;
        let live = |v: f32| v > -199.0;

        // 1 Phase: a band out of phase for longer than the phase time, or kick against bass
        // cancelling at onsets
        let mut worst = (1.0f32, -1i32);
        let (mut phase, mut negative) = (false, false);
        for (j, b) in st.bands.iter().enumerate() {
            if !StereoMeter::quiet(b.level) && b.corr < worst.0 {
                worst = (b.corr, j as i32);
            }
            if b.neg_secs + 1e-4 >= s.phase_s {
                phase = true;
            }
            negative |= b.neg_secs > 0.0;
        }
        let onset_cancel = s.kick_bass && x.cmp.key_present && x.cmp.onsets >= 4 && x.cmp.onset_phase < -0.3;
        if onset_cancel {
            worst = (x.cmp.onset_phase, -1);
        }
        let phase_on = self.flags[PHASE].update_held(phase || onset_cancel, negative || onset_cancel, dt, 0.0);
        items[PHASE] = Item { state: if phase_on { State::Problem } else { State::Ok }, value: worst.0, at: worst.1 };

        // 2 Mono: bands above the mono frequency losing more than the threshold in mono
        let mut mono = (0.0f32, -1i32);
        for (j, b) in st.bands.iter().enumerate() {
            let lower_edge = if j == 0 { 0.0 } else { BAND_EDGES[j - 1] };
            if lower_edge + 1.0 < s.low_hz || StereoMeter::quiet(b.level) {
                continue;
            }
            if b.mono_loss > mono.0 {
                mono = (b.mono_loss, j as i32);
            }
        }
        let mono_cond = mono.0 > s.mono_db && !phase_on;
        let mono_on = self.flags[MONO].update(mono_cond, dt, 1.0) && !phase_on;
        items[MONO] = Item { state: if mono_on { State::Problem } else { State::Ok }, value: mono.0, at: mono.1 };

        // 3 Low end: side energy below the mono frequency (not out of phase: that is Phase's)
        let low = &st.low;
        let low_cond = !StereoMeter::quiet(low.level) && low.side_mid > s.side_low_db && low.corr >= 0.0;
        let low_on = self.flags[LOW_END].update(low_cond, dt, 1.0) && !phase_on;
        items[LOW_END] = Item { state: if low_on { State::Problem } else { State::Ok }, value: low.side_mid, at: -1 };

        // 4 Clash: kick against bass sharing their low band
        items[CLASH] = if s.kick_bass && x.cmp.key_present {
            let on = self.flags[CLASH].update(x.spec.clash_max >= s.clash, dt, 1.0);
            Item { state: if on { State::Problem } else { State::Ok }, value: x.spec.clash_max, at: x.spec.clash_hz as i32 }
        } else {
            self.flags[CLASH] = Flag::default();
            Item { state: State::Waiting, value: 0.0, at: -1 }
        };

        // 5 Loudness: away from the target, or one drop much quieter than another
        let l = x.loud;
        items[LOUDNESS] = if !live(l.i) || l.measured < LOUD_WAIT_S {
            Item { state: State::Waiting, value: 0.0, at: -1 }
        } else {
            let off = l.has_target && l.to_target.abs() > s.loud_tol;
            let spread = l.drop_spread > s.drop_lu;
            let on = self.flags[LOUDNESS].update(off || spread, dt, 0.0);
            let value = if spread && !off { l.drop_spread } else { l.to_target };
            Item { state: if on { State::Problem } else { State::Ok }, value, at: i32::from(spread && !off) }
        };

        // 6 Squash: PSR under the threshold for most of the drop (or the loud part)
        items[SQUASH] = if l.squash_secs < SQUASH_WAIT_S {
            Item { state: State::Waiting, value: l.squash_share, at: -1 }
        } else {
            let on = self.flags[SQUASH].update(l.squash_share > s.squash_share, dt, 0.0);
            Item { state: if on { State::Problem } else { State::Ok }, value: l.squash_share, at: -1 }
        };

        // 7 Clipping: overs at the output, or a true peak over the ceiling (both latch for the
        // song: the record says it happened)
        let clips = x.chans[0].clips + x.chans[1].clips;
        let tp = l.tp_max.max(x.chans[0].true_peak).max(x.chans[1].true_peak);
        let clip = clips > 0 || (live(tp) && tp > s.ceiling_db + 0.05);
        items[CLIPPING] = Item { state: if clip { State::Problem } else { State::Ok }, value: tp, at: clips as i32 };
        self.flags[CLIPPING].on = clip;

        // 8 Tone: long-term balance against the style curve (or the reference)
        let use_ref = s.reference && x.cmp.key_present && x.spec.tone_key_secs >= TONE_WAIT_S;
        items[TONE_CHECK] = if x.spec.tone_secs < TONE_WAIT_S {
            Item { state: State::Waiting, value: 0.0, at: -1 }
        } else {
            let curve = if use_ref { x.spec.tone_key } else { s.style };
            let dev = |b: usize| x.spec.tone[b] - curve[b];
            // mud, harshness, missing sub: the worst one counts
            let cands = [(2usize, dev(2) - s.tone_db), (4, dev(4) - s.tone_db), (0, -dev(0) - 1.5 * s.tone_db)];
            let (b, over) = cands.iter().copied().fold((usize::MAX, f32::MIN), |m, c| if c.1 > m.1 { c } else { m });
            let on = self.flags[TONE_CHECK].update(over > 0.0, dt, 2.0);
            Item { state: if on { State::Problem } else { State::Ok }, value: dev(b), at: b as i32 }
        };

        let mut problems = 0u32;
        for (k, it) in items.iter().enumerate() {
            if it.state == State::Problem {
                problems |= 1 << k;
            }
        }

        // quiet items
        let mut quiet = 0u32;
        if x.chans.iter().any(|c| c.dc.abs() > 0.005) {
            quiet |= QUIET_DC;
        }
        if x.spec.rumble > -20.0 {
            quiet |= QUIET_RUMBLE;
        }
        if live(x.chans[0].rms_total) && live(x.chans[1].rms_total) && (x.chans[0].rms_total - x.chans[1].rms_total).abs() > 1.5 {
            quiet |= QUIET_TILT;
        }
        if x.chans.iter().any(|c| c.bad > 0) {
            quiet |= QUIET_BAD;
        }
        if !s.limited && x.chans.iter().any(|c| c.peak > -3.0) {
            quiet |= QUIET_HEADROOM;
        }
        let _ = STEREO_BANDS;
        self.out = HealthReadings { items, problems, quiet };
    }
}
