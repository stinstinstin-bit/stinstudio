//! What every suite plugin shares: its parameter table and presets, value delivery to the
//! audio thread, smoothing, and the output guard.

pub use crate::catalog::ParamDef;

/// The song's key and scale for a running device that takes them by method, not by row
/// (Forge, Contour, Carve): the engine sends it through `swap_data` when either changes, and
/// the device hands the box back, so nothing is dropped on the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongData {
    /// 0 = C … 11 = B, `None` = no key set.
    pub key: Option<u8>,
    /// `pitch::scale_mask` id.
    pub scale: u32,
}
use crate::processor::FxData;

use super::super::flush;

/// A continuous parameter row.
pub const fn knob(id: &'static str, label: &'static str, min: f64, max: f64, def: f64, unit: &'static str) -> ParamDef {
    ParamDef { id, label, min, max, def, unit, log: false, options: None }
}

/// A continuous parameter row whose knob travel is logarithmic (`min` must be > 0).
pub const fn logknob(id: &'static str, label: &'static str, min: f64, max: f64, def: f64, unit: &'static str) -> ParamDef {
    ParamDef { id, label, min, max, def, unit, log: true, options: None }
}

/// A discrete choice row: the value is an index into `options` (shown as buttons, a mode
/// switch for example).
pub const fn pick(id: &'static str, label: &'static str, def: f64, options: &'static [&'static str]) -> ParamDef {
    ParamDef { id, label, min: 0.0, max: (options.len() - 1) as f64, def, unit: "", log: false, options: Some(options) }
}

/// An on/off row.
pub const fn toggle(id: &'static str, label: &'static str, on: bool) -> ParamDef {
    pick(id, label, if on { 1.0 } else { 0.0 }, &OFF_ON)
}

pub const OFF_ON: [&str; 2] = ["Off", "On"];

/// `v` as an index into a choice of `n` entries (rounded, clamped).
#[inline]
pub fn choice(v: f32, n: usize) -> usize {
    if !v.is_finite() || n == 0 {
        return 0;
    }
    (v.round().max(0.0) as usize).min(n - 1)
}

/// One value made safe for its row: non-finite → the default, clamped to the range, choices
/// rounded to a whole index.
#[inline]
pub fn sanitize_one(d: &ParamDef, v: f32) -> f32 {
    let v = if v.is_finite() { v } else { d.def as f32 };
    let v = v.clamp(d.min as f32, d.max as f32);
    if d.options.is_some() {
        v.round()
    } else {
        v
    }
}

/// [`sanitize_one`] over a whole set (`v.len()` may exceed the table; extra slots are left).
pub fn sanitize(defs: &[ParamDef], v: &mut [f32]) {
    for (d, x) in defs.iter().zip(v.iter_mut()) {
        *x = sanitize_one(d, *x);
    }
}

/// Every row's default into `out`.
pub fn defaults_into(defs: &[ParamDef], out: &mut [f32]) {
    for (d, x) in defs.iter().zip(out.iter_mut()) {
        *x = d.def as f32;
    }
}

/// A row's value as knob travel 0..1 (log rows travel logarithmically).
pub fn to_normalized(d: &ParamDef, v: f32) -> f32 {
    let v = sanitize_one(d, v) as f64;
    let n = if d.log && d.min > 0.0 { (v / d.min).ln() / (d.max / d.min).ln() } else { (v - d.min) / (d.max - d.min) };
    n.clamp(0.0, 1.0) as f32
}

/// Knob travel 0..1 as a row's value (the inverse of [`to_normalized`]); audio-thread safe.
pub fn from_normalized(d: &ParamDef, n: f32) -> f32 {
    let n = if n.is_finite() { n.clamp(0.0, 1.0) as f64 } else { return d.def as f32 };
    let v = if d.log && d.min > 0.0 { d.min * (d.max / d.min).powf(n) } else { d.min + (d.max - d.min) * n };
    sanitize_one(d, v as f32)
}

/// Row index of `id`.
pub fn index_of(defs: &[ParamDef], id: &str) -> Option<usize> {
    defs.iter().position(|d| d.id == id)
}

/// Checks a table: unique ids, a usable range, the default inside it, log rows above 0,
/// choices with whole-number defaults. For each plugin's tests.
pub fn check_table(defs: &[ParamDef]) -> Result<(), String> {
    for (i, d) in defs.iter().enumerate() {
        if defs[..i].iter().any(|e| e.id == d.id) {
            return Err(format!("duplicate id {}", d.id));
        }
        if d.id.is_empty() || d.label.is_empty() {
            return Err(format!("row {i} has no id or label"));
        }
        if d.min.partial_cmp(&d.max) != Some(std::cmp::Ordering::Less) || !d.min.is_finite() || !d.max.is_finite() {
            return Err(format!("{}: bad range {}..{}", d.id, d.min, d.max));
        }
        if d.def < d.min || d.def > d.max {
            return Err(format!("{}: default {} outside {}..{}", d.id, d.def, d.min, d.max));
        }
        if d.log && d.min <= 0.0 {
            return Err(format!("{}: log row needs min > 0", d.id));
        }
        if let Some(o) = d.options {
            if o.len() < 2 || d.max != (o.len() - 1) as f64 || d.min != 0.0 || d.def.fract() != 0.0 {
                return Err(format!("{}: choice row does not match its options", d.id));
            }
        }
    }
    Ok(())
}

/// A factory preset: overrides on top of the table's defaults.
#[derive(Clone, Copy, Debug)]
pub struct SuitePreset {
    pub name: &'static str,
    /// Style or use tags for the browser ("Start here", "house", "bass", ...).
    pub tags: &'static [&'static str],
    /// Shown in the browser's "Start here" set.
    pub start_here: bool,
    pub values: &'static [(&'static str, f32)],
}

/// The full value set of `p` (defaults, then its overrides) into `out`. Errors on an unknown id
/// or a value outside its row: a preset that would load wrong is a bug. Off the audio thread.
pub fn preset_values(defs: &[ParamDef], p: &SuitePreset, out: &mut [f32]) -> Result<(), String> {
    defaults_into(defs, out);
    for (id, v) in p.values {
        let i = index_of(defs, id).ok_or_else(|| format!("preset {}: unknown parameter {id}", p.name))?;
        let d = &defs[i];
        if !v.is_finite() || (*v as f64) < d.min - 1e-6 || (*v as f64) > d.max + 1e-6 {
            return Err(format!("preset {}: {id} = {v} outside {}..{}", p.name, d.min, d.max));
        }
        if d.options.is_some() && v.fract() != 0.0 {
            return Err(format!("preset {}: {id} = {v} is not a choice index", p.name));
        }
        out[i] = *v;
    }
    Ok(())
}

/// A whole parameter set for the audio thread, built off it (`[f32; N]` boxed, defaults
/// filled).
pub fn values_box<const N: usize>(defs: &[ParamDef]) -> Box<[f32; N]> {
    let mut b = Box::new([0.0f32; N]);
    defaults_into(defs, &mut b[..]);
    b
}

/// [`crate::processor::Processor::swap_data`] for a suite plugin: when `data` is a value set of
/// this plugin's size, it replaces `cur` and the old set goes back to be dropped off the audio
/// thread; anything else goes straight back. Move only: no allocation. Returns whether the
/// values changed, and what to hand back.
pub fn swap_values<const N: usize>(cur: &mut Box<[f32; N]>, data: FxData) -> (bool, Option<FxData>) {
    match data.downcast::<[f32; N]>() {
        Ok(mut b) => {
            std::mem::swap(&mut b, cur);
            (true, Some(b))
        }
        Err(d) => (false, Some(d)),
    }
}

/// One-pole smoother for a continuous parameter: reaches about 63 % of a step in `ms`.
#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    v: f32,
    target: f32,
    coef: f32,
}

impl Default for Smooth {
    fn default() -> Self {
        Smooth { v: 0.0, target: 0.0, coef: 1.0 }
    }
}

impl Smooth {
    pub fn new(ms: f32, sr: f32) -> Self {
        let mut s = Smooth::default();
        s.set_time(ms, sr);
        s
    }
    pub fn set_time(&mut self, ms: f32, sr: f32) {
        let n = (ms.max(0.0) * 0.001 * sr).max(1.0);
        self.coef = 1.0 - (-1.0 / n).exp();
    }
    #[inline]
    pub fn set(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }
    /// Jump straight to `v` (prepare, reset).
    pub fn snap(&mut self, v: f32) {
        if v.is_finite() {
            self.v = v;
            self.target = v;
        }
    }
    #[inline]
    #[allow(clippy::should_implement_trait)] // a smoother step, not an iterator
    pub fn next(&mut self) -> f32 {
        self.v = self.target + flush(self.v - self.target) * (1.0 - self.coef);
        self.v
    }
    #[inline]
    pub fn value(&self) -> f32 {
        self.v
    }
    #[inline]
    pub fn target(&self) -> f32 {
        self.target
    }
    #[inline]
    pub fn settled(&self) -> bool {
        (self.v - self.target).abs() < 1e-6
    }
}

/// What the [`Guard`] did to a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardResult {
    Clean,
    /// Some samples went past the ceiling and were held at it.
    Held,
    /// A non-finite sample: the block was muted; the device must reset its state.
    Fault,
}

/// The last stage of every suite plugin: a block with a non-finite sample is muted (and the
/// caller resets its state, the suite's fault fuse), and samples past `ceiling` (linear) are
/// held at it. Plugins with their own limiter set the ceiling above it, as a backstop.
#[derive(Clone, Copy, Debug)]
pub struct Guard {
    pub ceiling: f32,
    /// Faults since creation (for tests and meters).
    pub faults: u32,
}

impl Default for Guard {
    fn default() -> Self {
        // +12 dBFS: never reached by a sane setting; stops a runaway feedback loop.
        Guard { ceiling: 3.981, faults: 0 }
    }
}

impl Guard {
    pub fn with_ceiling(ceiling: f32) -> Self {
        Guard { ceiling, faults: 0 }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) -> GuardResult {
        let mut bad = false;
        let mut held = false;
        let c = self.ceiling;
        for x in l.iter_mut().chain(r.iter_mut()) {
            if !x.is_finite() {
                bad = true;
                break;
            }
            if x.abs() > c {
                *x = x.clamp(-c, c);
                held = true;
            }
        }
        if bad {
            l.fill(0.0);
            r.fill(0.0);
            self.faults = self.faults.saturating_add(1);
            GuardResult::Fault
        } else if held {
            GuardResult::Held
        } else {
            GuardResult::Clean
        }
    }
}

/// Beats to samples at `bpm` and `sr`.
#[inline]
pub fn beats_to_samples(beats: f64, bpm: f64, sr: f32) -> f64 {
    beats * 60.0 / bpm.max(1.0) * sr as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &[ParamDef] = &[
        knob("mix", "Mix", 0.0, 100.0, 50.0, "%"),
        logknob("freq", "Freq", 20.0, 20_000.0, 1000.0, "Hz"),
        pick("mode", "Mode", 1.0, &["A", "B", "C"]),
    ];

    #[test]
    fn table_and_normalized_round_trip() {
        check_table(T).unwrap();
        for d in T {
            for k in 0..=10 {
                let n = k as f32 / 10.0;
                let v = from_normalized(d, n);
                let back = from_normalized(d, to_normalized(d, v));
                assert!((back - v).abs() <= 1e-3 * v.abs().max(1.0), "{} {n}", d.id);
            }
        }
        assert_eq!(from_normalized(&T[2], 0.6), 1.0);
        assert!((from_normalized(&T[1], 0.5) - 632.4555).abs() < 0.1);
    }

    #[test]
    fn presets_load_and_reject_bad_rows() {
        let mut v = [0.0; 3];
        let ok = SuitePreset { name: "ok", tags: &[], start_here: true, values: &[("mode", 2.0)] };
        preset_values(T, &ok, &mut v).unwrap();
        assert_eq!(v, [50.0, 1000.0, 2.0]);
        let bad = SuitePreset { name: "bad", tags: &[], start_here: false, values: &[("nope", 1.0)] };
        assert!(preset_values(T, &bad, &mut v).is_err());
        let out = SuitePreset { name: "out", tags: &[], start_here: false, values: &[("mix", 101.0)] };
        assert!(preset_values(T, &out, &mut v).is_err());
    }

    #[test]
    fn sanitize_repairs_values() {
        let mut v = [f32::NAN, 5.0, 1.6];
        sanitize(T, &mut v);
        assert_eq!(v, [50.0, 20.0, 2.0]);
    }

    #[test]
    fn swap_moves_values_in_and_returns_the_old_set() {
        let mut cur = values_box::<3>(T);
        let mut next = values_box::<3>(T);
        next[0] = 75.0;
        let (changed, old) = swap_values(&mut cur, next);
        assert!(changed);
        assert_eq!(cur[0], 75.0);
        assert_eq!(old.unwrap().downcast::<[f32; 3]>().unwrap()[0], 50.0);
        let (changed, back) = swap_values(&mut cur, Box::new(1u8));
        assert!(!changed && back.is_some());
    }

    #[test]
    fn guard_mutes_faults_and_holds_the_ceiling() {
        let mut g = Guard::with_ceiling(1.0);
        let (mut l, mut r) = ([0.5, 2.0], [-3.0, 0.1]);
        assert_eq!(g.process(&mut l, &mut r), GuardResult::Held);
        assert_eq!((l, r), ([0.5, 1.0], [-1.0, 0.1]));
        let (mut l, mut r) = ([0.5, f32::NAN], [0.2, 0.1]);
        assert_eq!(g.process(&mut l, &mut r), GuardResult::Fault);
        assert_eq!((l, r), ([0.0; 2], [0.0; 2]));
        assert_eq!(g.faults, 1);
    }

    #[test]
    fn smoother_settles_without_denormals() {
        let mut s = Smooth::new(5.0, 48_000.0);
        s.snap(1.0);
        s.set(0.0);
        for _ in 0..48_000 {
            s.next();
        }
        assert_eq!(s.value(), 0.0);
        assert!(s.settled());
    }
}
