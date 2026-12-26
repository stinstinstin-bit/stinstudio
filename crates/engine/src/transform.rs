//! Note transforms: the deterministic muscle behind the piano roll's Tools strip and
//! `stinstudio notes`. Every verb is a pure function over a pattern's notes — same inputs and
//! seed, byte-identical notes — so a run is reproducible and the tests can assert exact
//! results. [`SplitMix64`] is the whole randomness story: no deps, ten lines, stable.

use crate::model::Note;
use crate::pitch;

/// One deterministic RNG for all of this: `splitmix64`, the smallest PRNG whose output
/// passes a casual eye test for music purposes and is trivially reproducible anywhere
/// (the TypeScript mock mirrors it bit for bit).
pub struct SplitMix64(pub u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }

    /// Next raw 64 bits; never all-zero. (Not `Iterator::next` — hence the name.)
    pub fn raw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform −1.0..1.0.
    pub fn pm1(&mut self) -> f32 {
        (self.raw() >> 11) as f32 / ((1u64 << 53) as f32) * 2.0 - 1.0
    }

    /// Uniform 0..1.
    pub fn unit(&mut self) -> f32 {
        (self.raw() >> 11) as f32 / ((1u64 << 53) as f32)
    }

    /// Uniform integer `0..n` (n > 0).
    fn below(&mut self, n: usize) -> usize {
        (self.raw() % n as u64) as usize
    }
}

/// A generated/filled drum voice: channel `ch`, `k` onsets over `n` slots, rotated.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrumVoice {
    pub ch: Id,
    pub k: u32,
    pub n: u32,
    #[serde(default)]
    pub rotate: i32,
    /// Velocity of ordinary onsets; every fourth is `accent`ed to 1.0.
    #[serde(default = "drum_vel")]
    pub vel: f32,
}

fn drum_vel() -> f32 {
    0.7
}

use crate::model::Id;

// ---------------------------------------------------------------------------
// verbs (the wire shape of `transformNotes`)
// ---------------------------------------------------------------------------

/// The oscillator shapes of an `Lfo` (the same set the automation LFO tool draws).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LfoShape {
    #[default]
    Sine,
    Tri,
    SawUp,
    SawDown,
    Square,
    /// Random sample-and-hold: one value per cycle, drawn deterministically from the seed.
    Random,
}

/// What an `Lfo` writes on each note. `pan` and `fine` only sound on sampler and
/// StinStudio Instruments channels; synth and plugin channels ignore them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LfoLane {
    #[default]
    Velocity,
    Pan,
    Fine,
}

/// The note transformation a `transformNotes` op applies. Params clamp into range;
/// every verb is deterministic in `seed` and the pattern's notes.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TransformVerb {
    /// Random timing and velocity jitter.
    Humanize {
        #[serde(default = "half")]
        timing: f32,
        #[serde(default = "half")]
        velocity: f32,
    },
    /// Snap note starts to `grid` steps (1 = 16th, 2 = 8th, 4 = quarter) by `amount`
    /// 0..1; `scaleAware` also snaps pitches into the project key/scale.
    Quantize {
        #[serde(default = "one_f")]
        grid: f32,
        #[serde(default = "one_f")]
        amount: f32,
        #[serde(default)]
        scale_aware: bool,
    },
    /// Replace a channel's notes with `k` onsets over `n` slots, rotated.
    EuclidFill {
        ch: Id,
        k: u32,
        n: u32,
        #[serde(default)]
        rotate: i32,
        #[serde(default = "drum_vel")]
        vel: f32,
    },
    /// Spread same-start notes by pitch (chords become strums). `keepEnds` (the default, FL's
    /// "Preserve end"): a delayed note gets shorter, so the chord still ends together.
    Strum {
        #[serde(default = "eighth")]
        width: f32,
        #[serde(default)]
        ramp: f32,
        #[serde(default = "yes")]
        keep_ends: bool,
    },
    /// Generate one Euclidean drum voice per entry across `bars` bars.
    EuclidDrums {
        voices: Vec<DrumVoice>,
        #[serde(default = "two_bars")]
        bars: u32,
    },
    /// Generate a scale-constrained melody on one channel.
    Melody {
        ch: Id,
        #[serde(default = "two_bars")]
        bars: u32,
        #[serde(default = "half")]
        density: f32,
        #[serde(default = "one_u")]
        repeat: u32,
    },
    /// Harmonize the selected single notes into chords: "diatonic" spells the triad
    /// from the project key/scale, the named types spell by interval from each root.
    Chord {
        #[serde(default = "diatonic_harmony")]
        harmony: String,
    },
    /// Generate one diatonic 7th chord per bar on one channel: `template` cycles a
    /// named progression, `chance` walks seeded ±2 degrees, and a non-empty `degrees`
    /// list overrides both. `voice_lead` picks inversions that move the least.
    Progression {
        ch: Id,
        #[serde(default = "four_bars")]
        bars: u32,
        #[serde(default = "pop_template")]
        template: String,
        #[serde(default = "voice_lead_on")]
        voice_lead: bool,
        #[serde(default)]
        degrees: Vec<u8>,
    },
    /// FL's chop: held notes longer than `len` steps are cut into pieces `len` long (the
    /// last piece keeps the remainder). Step triggers and slide notes stay as they are.
    Chop {
        #[serde(default = "one_f")]
        len: f32,
    },
    /// FL's glue: held notes of the same channel and key that touch or overlap become one
    /// note (the first one's velocity and pan), the reverse of chop.
    Glue {},
    /// FL's arpeggiator: the notes that start together (a chord, per channel) become a
    /// sequence of their keys, one every `rate` steps for as long as the chord lasts, each
    /// `gate` of a step long, over `octaves` octaves. `mode`: up, down, upDown or random.
    Arpeggiate {
        #[serde(default = "arp_up")]
        mode: String,
        #[serde(default = "one_f")]
        rate: f32,
        #[serde(default = "arp_gate")]
        gate: f32,
        #[serde(default = "one_u")]
        octaves: u32,
    },
    /// FL's LFO tool: every note reads the oscillator at its own position, so the shape is
    /// baked into the note property as if drawn by hand. `rate` is beats per cycle and the
    /// shape is anchored to the pattern start (`phase` 0..1 shifts it), so re-running with
    /// the same settings reproduces the same values. `center`/`depth` are normalized 0..1
    /// like automation values; `pan` maps that range over −1..1 and `fine` over ±1200 cents.
    /// A `fade` > 0 ramps the depth in over the first beats.
    Lfo {
        #[serde(default)]
        shape: LfoShape,
        #[serde(default = "lfo_rate_def")]
        rate: f64,
        #[serde(default = "half")]
        depth: f32,
        #[serde(default = "half")]
        center: f32,
        #[serde(default)]
        phase: f64,
        #[serde(default)]
        fade: f64,
        #[serde(default)]
        lane: LfoLane,
    },
}

/// The arpeggiator's directions.
pub const ARP_MODES: [&str; 4] = ["up", "down", "upDown", "random"];
/// The shortest chop piece / arpeggio step (a 64th).
pub const MIN_PIECE: f32 = 0.25;

fn arp_up() -> String {
    "up".into()
}
fn arp_gate() -> f32 {
    0.9
}

fn lfo_rate_def() -> f64 {
    1.0
}

fn half() -> f32 {
    0.5
}
fn one_f() -> f32 {
    1.0
}
fn one_u() -> u32 {
    1
}
fn yes() -> bool {
    true
}

fn eighth() -> f32 {
    0.5
}
fn two_bars() -> u32 {
    2
}
fn four_bars() -> u32 {
    4
}
fn diatonic_harmony() -> String {
    "diatonic".into()
}
fn pop_template() -> String {
    "pop".into()
}
fn voice_lead_on() -> bool {
    true
}

// ---------------------------------------------------------------------------
// transformations
// ---------------------------------------------------------------------------

/// Random timing and velocity jitter. `timing` 0..1 scales a maximum jitter of a third
/// of a 16th (notes stay recognisable); `velocity` 0..1 scales a ±50 % multiplicative
/// nudge. Notes never start before the pattern.
pub fn humanize(notes: &mut [Note], timing: f32, velocity: f32, rng: &mut SplitMix64) {
    let max_jitter = 0.34 * timing.clamp(0.0, 1.0);
    for n in notes {
        n.step = (n.step + rng.pm1() * max_jitter).max(0.0);
        let nudge = 1.0 + rng.pm1() * 0.5 * velocity.clamp(0.0, 1.0);
        // 0..=1 is the whole valid velocity range: amount 0 must leave every note as it was
        n.v = (n.v * nudge).clamp(0.0, 1.0);
    }
}

/// Slowest `Lfo` cycle (beats): a 16th note.
pub const LFO_MIN_RATE: f64 = 0.25;

/// Shape value 0..1 at cycle position `f` 0..1. The `random` shape ignores `f` and takes
/// `rand01` (one draw per cycle, from the seed — the TS mirror runs the same stream).
/// The UI's automation LFO tool uses the same curves; keep the two in step.
pub fn lfo_at(shape: LfoShape, f: f64, rand01: f32) -> f32 {
    match shape {
        LfoShape::Sine => (0.5 - 0.5 * (std::f64::consts::TAU * f).cos()) as f32,
        LfoShape::Tri => (if f < 0.5 { 2.0 * f } else { 2.0 - 2.0 * f }) as f32,
        LfoShape::SawUp => f as f32,
        LfoShape::SawDown => (1.0 - f) as f32,
        LfoShape::Square => {
            if f < 0.5 {
                1.0
            } else {
                0.0
            }
        }
        LfoShape::Random => rand01,
    }
}

/// FL's LFO tool: every note reads the oscillator at its own position (`step` in beats, so
/// the shape is anchored to the pattern start), `rate` beats per cycle. `center`/`depth`
/// are normalized 0..1 like automation values; `pan` maps that range over −1..1 and `fine`
/// over ±1200 cents. A `fade` > 0 ramps the depth in over the first beats. The `random`
/// shape draws one value per cycle from `seed` (seed XOR cycle index), so the same op
/// replays identically — the TS mirror (`transforms.ts`) runs the same formula.
#[allow(clippy::too_many_arguments)]
pub fn lfo(notes: &mut [Note], shape: LfoShape, rate: f64, depth: f32, center: f32, phase: f64, fade: f64, lane: LfoLane, seed: u64) {
    let rate = if rate.is_finite() { rate.max(LFO_MIN_RATE) } else { 1.0 };
    let depth = depth.clamp(0.0, 1.0);
    let center = center.clamp(0.0, 1.0);
    let phase = if phase.is_finite() { phase.clamp(0.0, 1.0) } else { 0.0 };
    let fade = if fade.is_finite() { fade.max(0.0) } else { 0.0 };
    for n in notes {
        let beats = f64::from(n.step) / 4.0;
        let u = beats / rate + phase;
        let k = u.floor().max(0.0);
        let f = u - k;
        let rand01 = SplitMix64::new(seed ^ (k as u64)).unit();
        let s = f64::from(lfo_at(shape, f, rand01));
        let amp = if fade > 0.0 { (beats / fade).min(1.0) as f32 } else { 1.0 };
        let d = (s - 0.5) * f64::from(depth) * f64::from(amp);
        match lane {
            LfoLane::Velocity => n.v = (f64::from(center) + d).clamp(0.0, 1.0) as f32,
            LfoLane::Pan => n.pan = ((f64::from(center) - 0.5) * 2.0 + 2.0 * d).clamp(-1.0, 1.0) as f32,
            LfoLane::Fine => n.fine = ((f64::from(center) - 0.5) * 2400.0 + 2400.0 * d).clamp(-1200.0, 1200.0) as f32,
        }
    }
}

/// Snap note starts to `grid` steps (1 = 16th, 2 = 8th, 4 = quarter) by `amount` 0..1.
/// With a key set (`Some((key, scale_id))`), pitches are snapped into the scale —
/// `Note::p` becomes explicit so the result no longer depends on the channel's root.
pub fn quantize(notes: &mut [Note], grid: f32, amount: f32, key_scale: Option<(u8, u32)>, roots: &[(Id, u8)]) {
    let grid = if grid < 0.25 { 0.25 } else { grid };
    let amount = amount.clamp(0.0, 1.0);
    let ks = key_scale.map(|(k, s)| (k as u32, pitch::scale_mask(s)));
    for n in notes {
        let target = (n.step / grid).round() * grid;
        n.step += (target - n.step) * amount;
        if let Some((key, mask)) = ks {
            let root = roots.iter().find(|(id, _)| *id == n.ch).map(|(_, r)| *r).unwrap_or(60);
            let midi = n.p.unwrap_or(root) as f32;
            n.p = Some(snap_midi(midi, key, mask));
        }
    }
}

/// Notes chop, glue and the arpeggiator leave as they are: step triggers and slide notes.
fn untouched(n: &Note) -> bool {
    n.trig == Some(true) || n.slide
}

/// Notes the arpeggiator leaves as they are: [`untouched`] ones and muted ones (a muted
/// chord stays silent rather than turning into a sounding arpeggio).
fn arp_kept(n: &Note) -> bool {
    untouched(n) || n.muted
}

/// How many notes [`chop`] makes of `notes` (for a bound checked before anything allocates).
pub fn chop_count(notes: &[Note], len: f32) -> usize {
    let len = len.max(MIN_PIECE);
    notes.iter().map(|n| if untouched(n) || n.len <= len + 1e-4 { 1 } else { ((n.len - 1e-4) / len).ceil() as usize }).sum()
}

/// FL's chop (see [`TransformVerb::Chop`]). The pieces of a note follow each other where
/// the note was.
pub fn chop(notes: &mut Vec<Note>, len: f32) {
    let len = len.max(MIN_PIECE);
    let mut out = Vec::with_capacity(chop_count(notes, len));
    for n in notes.drain(..) {
        if untouched(&n) || n.len <= len + 1e-4 {
            out.push(n);
            continue;
        }
        let end = n.step + n.len;
        let mut k = 0u32;
        let mut s = n.step;
        while s < end - 1e-4 {
            out.push(Note { step: s, len: (end - s).min(len), ..n.clone() });
            k += 1;
            s = n.step + k as f32 * len;
        }
    }
    *notes = out;
}

/// FL's glue (see [`TransformVerb::Glue`]). A note that starts at (or within a 1/1000 step of)
/// the end of the one before it on the same channel and key, or inside it, joins it — when both
/// are muted or both sound (a muted note never silences or unmutes its neighbour); the rest
/// keep their order.
pub fn glue(notes: &mut Vec<Note>, roots: &[(Id, u8)]) {
    let key = |n: &Note| n.p.unwrap_or_else(|| roots.iter().find(|(id, _)| *id == n.ch).map(|(_, r)| *r).unwrap_or(60));
    let mut order: Vec<usize> = (0..notes.len()).filter(|&i| !untouched(&notes[i])).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&notes[a], &notes[b]);
        x.ch.cmp(&y.ch).then(key(x).cmp(&key(y))).then(x.step.total_cmp(&y.step)).then(a.cmp(&b))
    });
    let mut gone = vec![false; notes.len()];
    let mut cur: Option<usize> = None;
    for &j in &order {
        match cur {
            Some(c)
                if notes[c].ch == notes[j].ch
                    && key(&notes[c]) == key(&notes[j])
                    && notes[c].muted == notes[j].muted
                    && notes[j].step <= notes[c].step + notes[c].len + 1e-3 =>
            {
                let end = (notes[c].step + notes[c].len).max(notes[j].step + notes[j].len);
                notes[c].len = end - notes[c].step;
                gone[j] = true;
            }
            _ => cur = Some(j),
        }
    }
    let mut i = 0;
    notes.retain(|_| {
        i += 1;
        !gone[i - 1]
    });
}

/// One cycle of an arpeggio over `keys` (ascending, distinct) and `octaves` octaves, in
/// `mode`'s order (random: the pool it draws from): each entry is the key and which of
/// `keys` it comes from.
fn arp_cycle(keys: &[u8], mode: &str, octaves: u32) -> Vec<(u8, usize)> {
    let mut up: Vec<(u8, usize)> = vec![];
    for o in 0..octaves.clamp(1, 4) {
        for (j, &k) in keys.iter().enumerate() {
            let p = k as u32 + 12 * o;
            if p <= 127 {
                up.push((p as u8, j));
            }
        }
    }
    match mode {
        "down" => up.into_iter().rev().collect(),
        "upDown" if up.len() > 2 => {
            let back: Vec<(u8, usize)> = up[1..up.len() - 1].iter().rev().copied().collect();
            up.into_iter().chain(back).collect()
        }
        _ => up,
    }
}

/// How many notes [`arpeggiate`] makes of `notes` (a bound checked before anything allocates).
pub fn arpeggiate_count(notes: &[Note], rate: f32) -> usize {
    let rate = rate.max(MIN_PIECE);
    arp_groups(notes)
        .iter()
        .map(|g| {
            let dur = g.iter().map(|&i| notes[i].len).fold(0f32, f32::max);
            (dur / rate).ceil() as usize
        })
        .sum::<usize>()
        + notes.iter().filter(|n| arp_kept(n)).count()
}

/// Held notes grouped by (channel, start), the groups in that order (as [`chord`] does).
fn arp_groups(notes: &[Note]) -> Vec<Vec<usize>> {
    let mut groups: std::collections::BTreeMap<(Id, u32), Vec<usize>> = std::collections::BTreeMap::new();
    for (i, n) in notes.iter().enumerate() {
        if !arp_kept(n) {
            groups.entry((n.ch, n.step.to_bits())).or_default().push(i);
        }
    }
    // f32 bits sort like the values for the non-negative steps notes have
    groups.into_values().collect()
}

/// FL's arpeggiator (see [`TransformVerb::Arpeggiate`]). Step triggers, slide notes and muted
/// notes stay as they are; the arpeggios follow them, group by group.
#[allow(clippy::too_many_arguments)]
pub fn arpeggiate(notes: &mut Vec<Note>, roots: &[(Id, u8)], mode: &str, rate: f32, gate: f32, octaves: u32, rng: &mut SplitMix64) {
    let rate = rate.max(MIN_PIECE);
    let gate = gate.clamp(0.05, 1.0);
    let key = |n: &Note| n.p.unwrap_or_else(|| roots.iter().find(|(id, _)| *id == n.ch).map(|(_, r)| *r).unwrap_or(60));
    let mut out: Vec<Note> = notes.iter().filter(|n| arp_kept(n)).cloned().collect();
    for g in arp_groups(notes) {
        let mut keys: Vec<u8> = g.iter().map(|&i| key(&notes[i])).collect();
        keys.sort_unstable();
        keys.dedup();
        let cycle = arp_cycle(&keys, mode, octaves);
        if cycle.is_empty() {
            continue;
        }
        // a key plays at the velocity and pan of the (first) note of its key; an octave copy too
        let from: Vec<&Note> = keys.iter().map(|&k| g.iter().map(|&i| &notes[i]).find(|n| key(n) == k).unwrap_or(&notes[g[0]])).collect();
        // the group's syllable, resolved before any pitch ordering: `from` is
        // ordered by key, so the onset slice may otherwise be an unlabelled
        // note and the whole arpeggio would bake as "no lyrics"
        let syllable = g.iter().map(|&i| notes[i].lyric.clone()).find(Option::is_some).flatten();
        let first = &notes[g[0]];
        let start = first.step;
        let end = start + g.iter().map(|&i| notes[i].len).fold(0f32, f32::max);
        let len = rate * gate;
        let mut i = 0u32;
        let mut t = start;
        while t < end - 1e-4 {
            let (p, j) = if mode == "random" { cycle[rng.below(cycle.len())] } else { cycle[i as usize % cycle.len()] };
            // the phrase's FIRST slice sings the source syllable; the slices
            // that follow carry it (no lyric of their own), so a bake keeps
            // singing the word once
            out.push(Note {
                ch: first.ch,
                step: t,
                len: len.min(end - t),
                p: Some(p),
                v: from[j].v,
                trig: Some(false),
                pan: from[j].pan,
                fine: from[j].fine,
                slide: false,
                muted: false,
                lyric: if i == 0 { syllable.clone() } else { None },
                // each slice on its key's note's MIDI channel
                mch: from[j].mch,
            });
            i += 1;
            t = start + i as f32 * rate;
        }
    }
    *notes = out;
}

/// [`pitch::snap`] limited to MIDI keys: the nearest in-scale key within 0..=127 (ties
/// keep the lower). Unbounded snapping can leave the range at the edges — 127 in C#
/// major pentatonic is nearest 128 — which `check_notes` would reject for the whole op.
fn snap_midi(m: f32, key: u32, mask: u16) -> u8 {
    let base = m.round() as i32;
    let mut best: Option<i32> = None;
    let mut bd = f32::MAX;
    for d in -11..=11 {
        let n = base + d;
        if !(0..=127).contains(&n) {
            continue;
        }
        let pc = (n - key as i32).rem_euclid(12) as u16;
        if mask & (1 << pc) != 0 {
            let dist = (n as f32 - m).abs();
            if dist < bd {
                bd = dist;
                best = Some(n);
            }
        }
    }
    // an empty mask has no in-scale key: leave the note where it is
    best.unwrap_or(base).clamp(0, 127) as u8
}

/// Bjorklund's Euclidean onsets: `k` hits spread as evenly as `n` slots allows, rotated
/// by `rotate` slots. Slot `i` is an onset when `(i × k) mod n < k`.
fn euclidean_onsets(k: u32, n: u32, rotate: i32) -> Vec<bool> {
    let (k, n) = (k.max(1), n.max(1));
    (0..n)
        .map(|i| {
            let slot = (i as i32 + rotate).rem_euclid(n as i32) as u32;
            slot.wrapping_mul(k) % n < k
        })
        .collect()
}

/// Replace channel `ch`'s notes with `k` onsets over `n` slots across `len_steps`
/// (the pattern length in 16ths), rotated. Notes are 1 step long, the channel's root,
/// velocity `vel` — every fourth *emitted* onset accents to 1.0, whatever rotation does
/// to the slot positions.
pub fn euclidean_fill(notes: &mut Vec<Note>, ch: Id, k: u32, n: u32, rotate: i32, vel: f32, len_steps: u32) {
    notes.retain(|n| n.ch != ch);
    let onsets = euclidean_onsets(k, n, rotate);
    let slot = len_steps as f32 / n.max(1) as f32;
    let mut hits = 0usize;
    for (i, on) in onsets.iter().enumerate() {
        if *on {
            notes.push(Note {
                pan: 0.0,
                fine: 0.0,
                ch,
                step: i as f32 * slot,
                len: slot.clamp(0.25, 1.0),
                p: None,
                v: if hits.is_multiple_of(4) { 1.0 } else { vel },
                trig: Some(true),
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            });
            hits += 1;
        }
    }
}

/// Spread simultaneous notes (same channel, same start — wherever they sit in the
/// array) by pitch, offsetting the i-th by `width` steps and nudging velocity by `ramp`
/// per note: chords become strums. `keep_ends`: a held note that starts later ends where it
/// ended (it gets shorter, never below [`MIN_PIECE`]), so the chord is released together and
/// does not run into the next one; a step trigger has no end to keep. Without it the notes
/// keep their lengths and their ends move with their starts.
pub fn strum(notes: &mut [Note], width: f32, ramp: f32, keep_ends: bool) {
    let mut groups: std::collections::HashMap<(Id, u64), Vec<usize>> = std::collections::HashMap::new();
    for (i, n) in notes.iter().enumerate() {
        groups.entry((n.ch, n.step.to_bits() as u64)).or_default().push(i);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().filter(|g| g.len() > 1).collect();
    for g in &mut groups {
        g.sort_by_key(|&i| notes[i].p.unwrap_or(60));
        for (k, &i) in g.iter().enumerate() {
            let n = &mut notes[i];
            let end = n.step + n.len;
            n.step += k as f32 * width;
            if keep_ends && n.trig != Some(true) {
                n.len = (end - n.step).max(MIN_PIECE.min(n.len));
            }
            n.v = (n.v + k as f32 * ramp).clamp(0.0, 1.0);
        }
    }
}

/// Replace channel `ch`'s notes with a scale-constrained melody: `bars` bars of `spb`
/// 16th slots (the signature's bar — 16 in 4/4, 14 in 7/8), a note on every `density`
/// slot, the pitch a small random walk over scale degrees. Bars past `repeat` replay that
/// cycle's rhythm with the walk nudged ±1 degree, so the melody repeats instead of
/// wandering. Like [`euclidean_fill`], a second run (another seed) replaces the first
/// instead of stacking on it.
#[allow(clippy::too_many_arguments)]
pub fn melody(notes: &mut Vec<Note>, ch: Id, key_scale: (u8, u32), bars: u32, spb: u32, density: f32, repeat: u32, seed: u64) {
    notes.retain(|n| n.ch != ch);
    let rng = &mut SplitMix64::new(seed);
    let (key, scale_id) = key_scale;
    let mask = pitch::scale_mask(scale_id);
    let degrees: Vec<u8> = (0..12u16).filter(|pc| mask & (1 << pc) != 0).map(|pc| pc as u8).collect();
    let n = degrees.len() as i32;
    let mut deg: i32 = 0;
    let mut seq: Vec<(i32, f32)> = Vec::new(); // per-slot (degree index, len); -1 = rest
    let rep = repeat.max(1) as usize;
    let spb = spb.max(1) as usize;
    for bar in 0..bars.max(1) as usize {
        // the first `repeat` bars invent the motif; every later bar replays its cycle's
        // rhythm with the walk nudged ±1 degree, so the melody repeats instead of wandering
        let build = bar < rep;
        for slot in 0..spb {
            let (d, len) = if build {
                let len = if rng.unit() < 0.3 { 2.0 } else { 1.0 };
                if rng.unit() < density.clamp(0.05, 1.0) {
                    deg = (deg + [0, -1, 1, 2, -2][rng.below(5)]).clamp(0, n - 1);
                    seq.push((deg, len));
                    (deg, len)
                } else {
                    seq.push((-1, len));
                    (-1, len)
                }
            } else {
                let (sd, sl) = seq[(bar % rep) * spb + slot];
                if sd < 0 {
                    (-1, sl)
                } else {
                    deg = (deg + [0, -1, 1][rng.below(3)]).clamp(0, n - 1);
                    (deg, sl)
                }
            };
            if d < 0 {
                continue;
            }
            let midi = (48 + key as i32 + degrees[d as usize] as i32) as u8;
            notes.push(Note {
                ch,
                step: (bar * spb + slot) as f32,
                len,
                p: Some(midi),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            });
        }
    }
}

// ---------------------------------------------------------------------------
// chord tools: tables, stamping, naming, harmonizing, progressions
// ---------------------------------------------------------------------------

/// The stampable chord types in picker order: `(id, semitone intervals from the root)`.
/// Pure theory data — the TS mirror pins the same table and the golden tests assert the
/// same voicings, so engine, browser and CLI agree on every chord.
pub const CHORD_TYPES: &[(&str, &[u8])] = &[
    ("maj", &[0, 4, 7]),
    ("min", &[0, 3, 7]),
    ("dim", &[0, 3, 6]),
    ("aug", &[0, 4, 8]),
    ("sus2", &[0, 2, 7]),
    ("sus4", &[0, 5, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("min7", &[0, 3, 7, 10]),
    ("9", &[0, 4, 7, 10, 14]),
    ("add9", &[0, 4, 7, 14]),
    ("maj9", &[0, 4, 7, 11, 14]),
    ("min9", &[0, 3, 7, 10, 14]),
    ("6", &[0, 4, 7, 9]),
    ("m6", &[0, 3, 7, 9]),
    ("dim7", &[0, 3, 6, 9]),
    ("m7b5", &[0, 3, 6, 10]),
    ("5", &[0, 7]),
];

/// The suffix a chord type contributes to a detected name ([`chord_name`]).
const CHORD_SUFFIX: &[(&str, &str)] = &[
    ("maj", ""),
    ("min", "m"),
    ("dim", "°"),
    ("aug", "+"),
    ("sus2", "sus2"),
    ("sus4", "sus4"),
    ("7", "7"),
    ("maj7", "maj7"),
    ("min7", "m7"),
    ("9", "9"),
    ("add9", "add9"),
    ("maj9", "maj9"),
    ("min9", "m9"),
    ("6", "6"),
    ("m6", "m6"),
    ("dim7", "°7"),
    ("m7b5", "m7♭5"),
    ("5", "5"),
];

/// Harmony types the `chord` verb can spell; "diatonic" reads the project key/scale.
/// The stamp picker's exotic types stay stamp-only — they harmonize poorly by rule.
pub const HARMONY_TYPES: &[&str] = &["diatonic", "maj", "min", "7", "maj7", "min7"];

/// Progression templates: one diatonic 7th chord per bar, as scale-degree indices.
/// `chance` (a seeded random walk) is a verb mode, not a row here.
pub const PROGRESSION_TEMPLATES: &[(&str, &[u8])] = &[
    ("pop", &[0, 4, 5, 3]),               // I V vi IV
    ("pop2", &[5, 3, 0, 4]),              // vi IV I V
    ("minloop", &[0, 5, 2, 6]),           // i VI III VII
    ("trap", &[0, 3, 5, 4]),              // i iv VI v
    ("iivI", &[1, 4, 0]),                 // ii V I
    ("doowop", &[0, 5, 3, 4]),            // I vi IV V
    ("andalusian", &[0, 6, 5, 4]),        // i VII VI v
    ("blues", &[0, 3, 4]),                // i iv v
    ("canon", &[0, 4, 5, 2, 3, 0, 3, 4]), // 8-bar canon cycle
];

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// Intervals of a chord type, or `None` for an unknown id.
pub fn chord_intervals(type_id: &str) -> Option<&'static [u8]> {
    CHORD_TYPES.iter().find(|(id, _)| *id == type_id).map(|(_, iv)| *iv)
}

fn chord_suffix(type_id: &str) -> &'static str {
    CHORD_SUFFIX.iter().find(|(id, _)| *id == type_id).map(|(_, s)| *s).unwrap_or("")
}

/// Absolute pitches of a chord rooted at `root` (a MIDI note), rotated `inversion`
/// times: each rotation lifts the lowest voice an octave, clamped to the voicing's
/// last inversion. Returned ascending. `None` for an unknown type or a voicing that
/// leaves the MIDI range — checked *after* rotating, since lifting a voice can push
/// the top past 127 even when the root position fit.
pub fn chord_pitches(root: u8, type_id: &str, inversion: u32) -> Option<Vec<u8>> {
    let iv = chord_intervals(type_id)?;
    let mut p: Vec<u8> = iv.iter().map(|&i| root + i).collect();
    for _ in 0..inversion.min(iv.len() as u32 - 1) {
        let lo = p.iter().enumerate().min_by_key(|(_, &v)| v).map(|(i, _)| i).unwrap();
        p[lo] += 12;
    }
    if p.iter().any(|&v| v > 127) {
        return None;
    }
    p.sort_unstable();
    Some(p)
}

/// The chord a pitch set spells, bass-first: the lowest note's pitch class is tried
/// as the root before any other, so a root-position C6 is "C6", never "Am7" — while
/// the same set with A in the bass reads "Am7", which is what the ear hears. Unknown
/// sets fall back to the bass pitch class and "?".
pub fn chord_name(pitches: &[u8]) -> String {
    let Some(&bass) = pitches.iter().min() else {
        return "?".into();
    };
    let mut pcs: Vec<u8> = pitches.iter().map(|p| p % 12).collect();
    pcs.sort_unstable();
    pcs.dedup();
    let bass_pc = bass % 12;
    let candidates = std::iter::once(bass_pc).chain(pcs.iter().copied().filter(|pc| *pc != bass_pc));
    for pc in candidates {
        let mut rel: Vec<u8> = pcs.iter().map(|p| (p + 12 - pc) % 12).collect();
        rel.sort_unstable();
        for (id, iv) in CHORD_TYPES {
            let mut sig: Vec<u8> = iv.iter().map(|i| i % 12).collect();
            sig.sort_unstable();
            sig.dedup();
            if rel == sig {
                return format!("{}{}", NOTE_NAMES[pc as usize], chord_suffix(id));
            }
        }
    }
    format!("{}?", NOTE_NAMES[bass_pc as usize])
}

/// The scale's semitone offsets from the key, ascending (the set bits of the mask).
pub(crate) fn scale_offsets(scale_id: u32) -> Vec<u8> {
    let mask = pitch::scale_mask(scale_id);
    (0..12u16).filter(|k| mask & (1 << k) != 0).map(|k| k as u8).collect()
}

/// The diatonic stack on scale degree `deg` — degrees deg, deg+2, deg+4 (+deg+6 for a
/// seventh) — as semitones above the key, octave-wrapped.
fn diatonic_stack(scale_id: u32, deg: usize, seventh: bool) -> Vec<u8> {
    let offs = scale_offsets(scale_id);
    let n = offs.len();
    let idx: &[usize] = if seventh { &[0, 2, 4, 6] } else { &[0, 2, 4] };
    idx.iter()
        .map(|&i| {
            let k = deg + i;
            offs[k % n] + 12 * (k / n) as u8
        })
        .collect()
}

/// Expand a progression mode into per-bar scale degrees: a named template cycles, or
/// `chance` walks ±2 degrees from a seeded random start. `None` for an unknown id.
pub fn progression_degrees(mode: &str, bars: usize, seed: u64, scale_degrees: usize) -> Option<Vec<usize>> {
    let n = scale_degrees;
    if mode == "chance" {
        let rng = &mut SplitMix64::new(seed);
        let mut d = rng.below(n);
        let mut out = Vec::with_capacity(bars);
        for _ in 0..bars {
            out.push(d);
            d = (d + rng.below(5) + n - 2) % n.max(1);
        }
        Some(out)
    } else {
        let t = PROGRESSION_TEMPLATES.iter().find(|(id, _)| *id == mode).map(|(_, d)| *d)?;
        Some((0..bars).map(|b| t[b % t.len()] as usize).collect())
    }
}

/// Generate one diatonic 7th chord per degree on channel `ch`: chord on beat 1 of
/// each bar (`spb` steps — the signature's bar — long on the 16th grid), roots in the
/// C3..B3 window. With `voice_lead`, every chord after the first picks the rotation
/// (lift the lowest voices an octave) minimizing total movement against the previous
/// voicing — the harmony stays, the hands move less.
pub fn progression(notes: &mut Vec<Note>, ch: Id, key: u8, scale_id: u32, degrees: &[usize], spb: u32, voice_lead: bool) {
    // the generator owns its channel: like `euclidean_fill`, its previous notes make
    // way (a selection limits which old notes the verb sees at all)
    notes.retain(|n| n.ch != ch);
    let spb = spb.max(1) as f32;
    let mut chords: Vec<Vec<u8>> = degrees
        .iter()
        .map(|&d| {
            let stack = diatonic_stack(scale_id, d, true);
            let base = 48 + ((key + stack[0]) % 12);
            stack.iter().map(|&s| base + (s - stack[0])).collect()
        })
        .collect();
    if voice_lead {
        for i in 1..chords.len() {
            let mut prev = chords[i - 1].clone();
            prev.sort_unstable();
            let mut best: Option<(u32, Vec<u8>)> = None;
            for r in 0..chords[i].len() {
                let mut cand = chords[i].clone();
                for c in cand.iter_mut().take(r) {
                    *c += 12;
                }
                let mut sorted = cand.clone();
                sorted.sort_unstable();
                let cost: u32 =
                    sorted.iter().enumerate().map(|(j, &v)| (v as i32 - prev[j.min(prev.len() - 1)] as i32).unsigned_abs()).sum();
                if best.as_ref().is_none_or(|(bc, _)| cost < *bc) {
                    best = Some((cost, cand));
                }
            }
            chords[i] = best.map(|(_, c)| c).unwrap_or_else(|| chords[i].clone());
        }
    }
    for (bar, chd) in chords.iter().enumerate() {
        let mut ps = chd.clone();
        ps.sort_unstable();
        for p in ps {
            notes.push(Note {
                ch,
                step: (bar as f32 * spb),
                len: spb,
                p: Some(p),
                v: 0.75,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            });
        }
    }
}

/// Harmonize single notes: every (channel, step) group holding exactly one note gains
/// the tones of `harmony` above it (roots stay; a tone any channel already sounds at
/// that step is not doubled). `diatonic` spells the triad from the project key/scale
/// and leaves out-of-scale roots alone — chromatic passing notes stay unharmonized;
/// named types spell by interval from the root, whatever the key. A `None` pitch
/// resolves to the channel root, like [`quantize`].
/// Harmonize single notes: every (channel, step) group of `notes` holding exactly one
/// note gains the tones of `harmony` above it (roots stay; a tone already sounding is
/// not doubled). Duplication is checked against `all` — the pattern's full note set —
/// so a tone another channel (or an unselected note) already sounds at that step is
/// never doubled. `diatonic` spells the triad from the project key/scale and leaves
/// out-of-scale roots alone — chromatic passing notes stay unharmonized; named types
/// spell by interval from the root, whatever the key. A `None` pitch resolves to the
/// channel root, like [`quantize`].
pub fn chord(notes: &mut Vec<Note>, all: &[Note], key_scale: Option<(u8, u32)>, harmony: &str, roots: &[(Id, u8)]) {
    // group indices by (channel, step) — the same grouping rule as `strum`; processed
    // in key order so the appended tones land deterministically, and indices stay
    // valid because only pushes happen below
    let mut groups: std::collections::HashMap<(Id, u64), Vec<usize>> = std::collections::HashMap::new();
    for (i, n) in notes.iter().enumerate() {
        groups.entry((n.ch, n.step.to_bits() as u64)).or_default().push(i);
    }
    let mut groups: Vec<((Id, u64), Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by_cached_key(|(k, _)| *k);
    for ((cid, _), g) in groups {
        if g.len() != 1 {
            continue; // a step that already has a chord is not a root
        }
        let i = g[0];
        if notes[i].muted {
            continue; // a muted note stays a silent single note, not the root of a sounding chord
        }
        let step = notes[i].step;
        let len = notes[i].len;
        let vel = (notes[i].v * 0.9).clamp(0.05, 1.0);
        let mch = notes[i].mch;
        let Some(root) = notes[i].p.or_else(|| roots.iter().find(|(id, _)| *id == cid).map(|(_, r)| *r)) else {
            continue;
        };
        let ivs = if harmony == "diatonic" {
            let Some((key, scale_id)) = key_scale else { continue };
            let pc = root % 12;
            let deg = scale_offsets(scale_id).iter().position(|&o| (key + o) % 12 == pc);
            let Some(deg) = deg else { continue }; // out of scale: leave it alone
            let stack = diatonic_stack(scale_id, deg, false);
            stack[1..].iter().map(|&s| s - stack[0]).collect::<Vec<u8>>()
        } else {
            match chord_intervals(harmony) {
                Some(iv) => iv[1..].to_vec(),
                None => continue,
            }
        };
        for v in ivs {
            let p = root + v;
            // `notes` covers tones added earlier in this run, `all` the rest of the
            // pattern (unselected notes, other channels)
            if !notes
                .iter()
                .chain(all.iter())
                .any(|x| x.step == step && x.p.or_else(|| roots.iter().find(|(id, _)| *id == x.ch).map(|(_, r)| *r)) == Some(p))
            {
                notes.push(Note {
                    ch: cid,
                    step,
                    len,
                    p: Some(p),
                    v: vel,
                    trig: Some(false),
                    pan: 0.0,
                    fine: 0.0,
                    slide: false,
                    muted: false,
                    lyric: None,
                    // the chord's tones on the root's MIDI channel
                    mch,
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn note(ch: Id, step: f32, v: f32) -> Note {
        Note { ch, step, len: 1.0, p: Some(60), v, trig: Some(false), pan: 0.0, fine: 0.0, slide: false, muted: false, lyric: None, mch: 0 }
    }

    #[test]
    fn same_seed_same_notes() {
        let a = &mut [note(1, 4.0, 0.8), note(1, 8.0, 0.9)];
        let b = &mut [note(1, 4.0, 0.8), note(1, 8.0, 0.9)];
        humanize(a, 0.5, 0.4, &mut SplitMix64::new(41));
        humanize(b, 0.5, 0.4, &mut SplitMix64::new(41));
        assert_eq!(a, b);
    }

    #[test]
    fn different_seed_different_notes() {
        let a = &mut [note(1, 4.0, 0.8)];
        let b = &mut [note(1, 4.0, 0.8)];
        humanize(a, 0.5, 0.4, &mut SplitMix64::new(1));
        humanize(b, 0.5, 0.4, &mut SplitMix64::new(2));
        assert_ne!(a, b);
    }

    #[test]
    fn humanize_zero_is_identity() {
        let a = &mut [note(1, 4.0, 0.8)];
        let b = [note(1, 4.0, 0.8)];
        humanize(a, 0.0, 0.0, &mut SplitMix64::new(9));
        assert_eq!(a[0].step, b[0].step);
        assert_eq!(a[0].v, b[0].v);
    }

    #[test]
    fn humanize_never_starts_before_zero() {
        let a = &mut [note(1, 0.05, 0.8)];
        humanize(a, 1.0, 0.0, &mut SplitMix64::new(3));
        assert!(a[0].step >= 0.0);
    }

    #[test]
    fn quantize_snaps_to_the_grid_by_amount() {
        let a = &mut [note(1, 4.4, 0.8)];
        quantize(a, 1.0, 1.0, None, &[]);
        assert_eq!(a[0].step, 4.0);
        let b = &mut [note(1, 4.4, 0.8)];
        quantize(b, 1.0, 0.5, None, &[]);
        assert!((b[0].step - 4.2).abs() < 1e-5);
    }

    #[test]
    fn scale_aware_quantize_snaps_pitch_into_the_scale() {
        // C major: the C# is equidistant from C and D; pitch::snap keeps the lower
        let a = &mut [Note {
            ch: 1,
            step: 4.0,
            len: 1.0,
            p: Some(61),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        quantize(a, 1.0, 1.0, Some((0, 1)), &[(1, 60)]);
        assert_eq!(a[0].p, Some(60));
        // the D# is equidistant from D and E; pitch::snap keeps the lower
        let b = &mut [Note {
            ch: 1,
            step: 4.0,
            len: 1.0,
            p: Some(63),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        quantize(b, 1.0, 1.0, Some((0, 1)), &[(1, 60)]);
        assert_eq!(b[0].p, Some(62));
        // every out-of-scale chromatic note ties between its in-scale neighbours;
        // pitch::snap keeps the lower — F# (66) lands on F (65)
        let c = &mut [Note {
            ch: 1,
            step: 4.0,
            len: 1.0,
            p: Some(66),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        quantize(c, 1.0, 1.0, Some((0, 1)), &[(1, 60)]);
        assert_eq!(c[0].p, Some(65));
    }

    #[test]
    fn zero_amount_keeps_quiet_velocities() {
        // velocities below the old 0.05 floor must survive amount 0 unchanged
        let h = &mut [note(1, 4.0, 0.02)];
        humanize(h, 0.0, 0.0, &mut SplitMix64::new(9));
        assert_eq!(h[0].v, 0.02);
        let s = &mut [
            note(1, 4.0, 0.02),
            Note {
                ch: 1,
                step: 4.0,
                len: 1.0,
                p: Some(64),
                v: 0.02,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
        ];
        strum(s, 0.25, 0.0, false);
        assert!(s.iter().all(|n| n.v == 0.02));
        // and a full nudge still stays inside 0..=1
        let h = &mut [note(1, 4.0, 0.02), note(1, 5.0, 1.0)];
        humanize(h, 0.0, 1.0, &mut SplitMix64::new(9));
        assert!(h.iter().all(|n| (0.0..=1.0).contains(&n.v)));
    }

    #[test]
    fn scale_aware_quantize_stays_in_midi_range() {
        // C# major pentatonic (key 1, scale 3): 127 would snap up to 128
        let a = &mut [Note {
            ch: 1,
            step: 0.0,
            len: 1.0,
            p: Some(127),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        quantize(a, 1.0, 1.0, Some((1, 3)), &[]);
        assert_eq!(a[0].p, Some(125));
        // the bottom edge: 0 (C) in B major pentatonic (B C# D# F# G#) — nearest in-range is 1
        let b = &mut [Note {
            ch: 1,
            step: 0.0,
            len: 1.0,
            p: Some(0),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        quantize(b, 1.0, 1.0, Some((11, 3)), &[]);
        assert_eq!(b[0].p, Some(1));
        // everywhere in range, the bounded snap agrees with pitch::snap
        for key in 0..12u32 {
            for scale in 0..5u32 {
                let mask = pitch::scale_mask(scale);
                for m in 0..=127u8 {
                    let s = pitch::snap(m as f32, key, mask);
                    if (0.0..=127.0).contains(&s) {
                        assert_eq!(snap_midi(m as f32, key, mask), s as u8, "key {key} scale {scale} m {m}");
                    }
                }
            }
        }
    }

    #[test]
    fn melody_replaces_its_channel() {
        let a = &mut vec![note(3, 0.5, 0.9), note(4, 2.0, 0.9)];
        melody(a, 3, (0, 1), 1, 16, 0.5, 1, 1);
        melody(a, 3, (0, 1), 1, 16, 0.5, 1, 2);
        let b = &mut vec![note(4, 2.0, 0.9)];
        melody(b, 3, (0, 1), 1, 16, 0.5, 1, 2);
        assert_eq!(a, b, "a second run replaces the first; other channels stay");
    }

    #[test]
    fn euclidean_four_on_floor() {
        let onsets = euclidean_onsets(4, 16, 0);
        assert_eq!(onsets.iter().filter(|o| **o).count(), 4);
        assert!(onsets[0] && onsets[4] && onsets[8] && onsets[12]);
    }

    #[test]
    fn euclidean_fill_replaces_its_channel_and_keeps_the_others() {
        let notes = &mut vec![note(1, 0.0, 1.0), note(2, 2.0, 1.0)];
        euclidean_fill(notes, 1, 5, 16, 0, 0.7, 16);
        assert_eq!(notes.iter().filter(|n| n.ch == 1).count(), 5);
        assert!(notes.iter().any(|n| n.ch == 2 && n.step == 2.0)); // the other channel survives
    }

    #[test]
    fn strum_spreads_a_chord_by_pitch() {
        let notes = &mut [
            note(1, 4.0, 0.8),
            Note {
                ch: 1,
                step: 4.0,
                len: 1.0,
                p: Some(64),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
            Note {
                ch: 1,
                step: 4.0,
                len: 1.0,
                p: Some(57),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
        ];
        strum(notes, 0.25, 0.05, false);
        // array positions stay, offsets follow pitch rank: lowest starts first
        let by = |p: u8| notes.iter().find(|n| n.p == Some(p)).unwrap().step;
        assert_eq!(by(57), 4.0);
        assert_eq!(by(60), 4.25);
        assert_eq!(by(64), 4.5);
        let vof = |p: u8| notes.iter().find(|n| n.p == Some(p)).unwrap().v;
        assert_eq!(vof(57), 0.8);
        assert_eq!(vof(60), 0.85);
        assert_eq!(vof(64), 0.90000004);
    }

    #[test]
    fn melody_is_scale_constrained_and_deterministic() {
        let a = &mut vec![];
        melody(a, 3, (0, 1), 2, 16, 0.5, 1, 77);
        assert!(a.iter().all(|n| n.ch == 3));
        assert!(a.iter().all(|n| n.p.is_some()));
        // every pitch in C major
        assert!(a.iter().all(|n| [0, 2, 4, 5, 7, 9, 11].contains(&(n.p.unwrap() % 12))));
        let b = &mut vec![];
        melody(b, 3, (0, 1), 2, 16, 0.5, 1, 77);
        assert_eq!(a, b);
    }

    #[test]
    fn melody_repeat_replays_the_motif() {
        let a = &mut vec![];
        melody(a, 3, (0, 1), 2, 16, 0.5, 2, 41);
        let cycle = a.len();
        assert!(cycle > 0);
        let b = &mut vec![];
        melody(b, 3, (0, 1), 4, 16, 0.5, 2, 41);
        // bars 3–4 replay bars 1–2's rhythm: exactly twice the notes, first half identical
        assert_eq!(b.len(), cycle * 2);
        assert_eq!(&b[..cycle], &a[..]);
        // the replay nudges the walk, so it is not a byte-copy of the cycle
        let same = a.iter().zip(b[cycle..].iter()).filter(|(x, y)| x.p == y.p).count();
        assert!(same < cycle, "replayed bars must deviate from the motif");
    }

    #[test]
    fn strum_keeps_the_ends_of_held_notes() {
        let mut held = vec![note(1, 4.0, 0.8), note(1, 4.0, 0.8), note(1, 4.0, 0.8)];
        for (n, (p, len)) in held.iter_mut().zip([(60, 4.0), (64, 4.0), (67, 0.5)]) {
            n.p = Some(p);
            n.len = len;
            n.trig = Some(false);
        }
        let mut moved = held.clone();
        strum(&mut held, 0.5, 0.0, true);
        // starts spread, ends stay: the delayed notes are shorter
        assert_eq!(held.iter().map(|n| n.step).collect::<Vec<_>>(), [4.0, 4.5, 5.0]);
        assert_eq!(held[0].len, 4.0);
        assert_eq!(held[1].len, 3.5);
        // a note shorter than its delay keeps a minimal length instead of vanishing
        assert_eq!(held[2].len, MIN_PIECE);
        // without it the lengths stay and the ends move
        strum(&mut moved, 0.5, 0.0, false);
        assert_eq!(moved.iter().map(|n| n.len).collect::<Vec<_>>(), [4.0, 4.0, 0.5]);
        // a step trigger has no note-off to keep
        let mut steps = vec![note(1, 0.0, 0.8), note(1, 0.0, 0.8)];
        steps[1].p = Some(72);
        steps.iter_mut().for_each(|n| n.trig = Some(true));
        strum(&mut steps, 0.5, 0.0, true);
        assert_eq!(steps[1].len, steps[0].len);
        // the wire default is on
        let v: TransformVerb = serde_json::from_str(r#"{"kind":"strum"}"#).unwrap();
        assert!(matches!(v, TransformVerb::Strum { keep_ends: true, .. }));
    }

    #[test]
    fn strum_groups_nonadjacent_same_step_notes() {
        let notes = &mut [
            note(1, 4.0, 0.8),
            Note {
                ch: 1,
                step: 8.0,
                len: 1.0,
                p: Some(64),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
            Note {
                ch: 1,
                step: 4.0,
                len: 1.0,
                p: Some(57),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
        ];
        strum(notes, 0.25, 0.0, false);
        // the two step-4 notes form one chord (lowest first) even though they are
        // separated by the step-8 note; the lone step-8 note does not move
        assert!(notes.iter().any(|n| n.p == Some(57) && (n.step - 4.0).abs() < 1e-4));
        assert!(notes.iter().any(|n| n.p == Some(60) && (n.step - 4.25).abs() < 1e-4));
        assert!(notes.iter().any(|n| n.p == Some(64) && (n.step - 8.0).abs() < 1e-4));
    }

    // --- chord tools -------------------------------------------------------

    const AT_C4: &[(&str, &str)] = &[
        ("maj", "60,64,67"),
        ("min", "60,63,67"),
        ("dim", "60,63,66"),
        ("aug", "60,64,68"),
        ("sus2", "60,62,67"),
        ("sus4", "60,65,67"),
        ("7", "60,64,67,70"),
        ("maj7", "60,64,67,71"),
        ("min7", "60,63,67,70"),
        ("9", "60,64,67,70,74"),
        ("add9", "60,64,67,74"),
        ("maj9", "60,64,67,71,74"),
        ("min9", "60,63,67,70,74"),
        ("6", "60,64,67,69"),
        ("m6", "60,63,67,69"),
        ("dim7", "60,63,66,69"),
        ("m7b5", "60,63,66,70"),
        ("5", "60,67"),
    ];

    #[test]
    fn stamp_table_matches_the_pinned_voicings() {
        for (id, want) in AT_C4 {
            let got = chord_pitches(60, id, 0).unwrap();
            let got: Vec<String> = got.iter().map(|p| p.to_string()).collect();
            assert_eq!(&got.join(","), want, "type {id}");
        }
        assert_eq!(CHORD_TYPES.len(), 18);
    }

    #[test]
    fn inversions_lift_the_lowest_voice_and_clamp() {
        // min7 at A3, root..3rd
        let want = [[57, 60, 64, 67], [60, 64, 67, 69], [64, 67, 69, 72], [67, 69, 72, 76]];
        for (inv, want) in want.iter().enumerate() {
            assert_eq!(chord_pitches(57, "min7", inv as u32).unwrap(), want);
        }
        // a two-note voicing has one inversion; a triad has two (inv 5 clamps to the 2nd)
        assert_eq!(chord_pitches(60, "5", 3).unwrap(), [67, 72]);
        assert_eq!(chord_pitches(60, "maj", 5).unwrap(), [67, 72, 76]);
    }

    #[test]
    fn chord_pitches_rejects_unknown_types_and_roots_past_127() {
        assert!(chord_pitches(60, "nope", 0).is_none());
        assert!(chord_pitches(118, "maj", 0).is_some()); // top voice 125
        assert!(chord_pitches(121, "maj", 0).is_none()); // top voice would be 128
        assert!(chord_pitches(114, "maj9", 0).is_none()); // top voice would be 128
                                                          // the limit is checked after rotating: lifting the root an octave overflows
        assert!(chord_pitches(118, "maj", 1).is_none()); // would be [122, 125, 130]
    }

    #[test]
    fn chord_name_is_bass_first() {
        assert_eq!(chord_name(&[60, 64, 67, 69]), "C6"); // never "Am7"
        assert_eq!(chord_name(&[57, 60, 64, 67]), "Am7"); // the same set, A in the bass
        assert_eq!(chord_name(&[60, 63, 66, 69]), "C°7");
        assert_eq!(chord_name(&[60, 63, 66, 70]), "Cm7♭5");
        assert_eq!(chord_name(&[60, 64, 67, 70, 74]), "C9");
        assert_eq!(chord_name(&[60, 64, 67, 74]), "Cadd9");
        assert_eq!(chord_name(&[60, 61]), "C?"); // unknown sets say so
        assert_eq!(chord_name(&[]), "?");
    }

    fn a_minor() -> (u8, u32) {
        (9, 2)
    }

    #[test]
    fn chord_harmonizes_diatonic_triads_and_skips_out_of_scale_roots() {
        // E3 in A natural minor is degree v: E G B
        let notes = &mut vec![Note {
            ch: 1,
            step: 0.0,
            len: 2.0,
            p: Some(52),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        chord(notes, &notes.clone(), Some(a_minor()), "diatonic", &[(1, 60)]);
        let ps: Vec<u8> = notes.iter().map(|n| n.p.unwrap()).collect();
        assert_eq!(ps, [52, 55, 59]);
        // a chromatic root stays unharmonized — diatonic mode leaves passing notes alone
        let notes = &mut vec![Note {
            ch: 1,
            step: 0.0,
            len: 1.0,
            p: Some(61),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        chord(notes, &notes.clone(), Some(a_minor()), "diatonic", &[(1, 60)]);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn chord_harmonizes_named_types_by_interval_anywhere() {
        // C#3 + minor 7th = C#m7, spelled by the table whatever the project key is
        let notes = &mut vec![Note {
            ch: 1,
            step: 0.0,
            len: 1.0,
            p: Some(49),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        chord(notes, &notes.clone(), Some(a_minor()), "min7", &[(1, 60)]);
        let ps: Vec<u8> = notes.iter().map(|n| n.p.unwrap()).collect();
        assert_eq!(ps, [49, 52, 56, 59]);
    }

    #[test]
    fn chord_harmonizes_each_channel_and_never_doubles_a_sounding_tone() {
        // E3 (ch 1) and B3 (ch 2) share step 0; groups are (channel, step), so both are
        // roots — but E's chord must not double the B that is already sounding
        let notes = &mut vec![
            Note {
                ch: 1,
                step: 0.0,
                len: 2.0,
                p: Some(52),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
            Note {
                ch: 2,
                step: 0.0,
                len: 2.0,
                p: Some(59),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
        ];
        chord(notes, &notes.clone(), Some(a_minor()), "diatonic", &[(1, 60), (2, 60)]);
        // E gains G (B exists → skipped); B (degree ii°) gains D and F
        assert_eq!(notes.len(), 5);
        assert_eq!(notes.iter().filter(|n| n.p == Some(59)).count(), 1);
        let ch2: Vec<u8> = notes.iter().filter(|n| n.ch == 2).map(|n| n.p.unwrap()).collect();
        assert_eq!(ch2, [59, 62, 65]);
    }

    #[test]
    fn chord_ignores_steps_that_already_hold_a_chord() {
        let notes = &mut vec![
            Note {
                ch: 1,
                step: 0.0,
                len: 1.0,
                p: Some(52),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
            Note {
                ch: 1,
                step: 0.0,
                len: 1.0,
                p: Some(55),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
            Note {
                ch: 1,
                step: 4.0,
                len: 1.0,
                p: Some(57),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
        ];
        chord(notes, &notes.clone(), Some(a_minor()), "diatonic", &[(1, 60)]);
        // step 0 has two notes (not a single root) and stays; step 4 becomes Am (+C, +E)
        assert_eq!(notes.len(), 5);
        assert_eq!(notes.iter().filter(|n| n.step == 0.0).count(), 2);
        let ps: Vec<u8> = notes.iter().filter(|n| n.step == 4.0).map(|n| n.p.unwrap()).collect();
        assert_eq!(ps, [57, 60, 64]);
    }

    #[test]
    fn chord_resolves_a_missing_pitch_to_the_channel_root() {
        // the root note keeps `p: None` (it still follows the channel root); the added
        // tones are spelled out explicitly
        let notes = &mut vec![Note {
            ch: 1,
            step: 0.0,
            len: 1.0,
            p: None,
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }];
        chord(notes, &notes.clone(), Some(a_minor()), "maj", &[(1, 60)]);
        assert_eq!(notes[0].p, None);
        let ps: Vec<u8> = notes.iter().skip(1).map(|n| n.p.unwrap()).collect();
        assert_eq!(ps, [64, 67]);
    }

    #[test]
    fn chord_duplicate_detection_resolves_implicit_pitches() {
        // ch 2 has `p: None` with root 59 (B3) — it sounds B3 without spelling it, so
        // E3's chord must not add an explicit B3
        let notes = &mut vec![
            Note {
                ch: 1,
                step: 0.0,
                len: 2.0,
                p: Some(52),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
            Note {
                ch: 2,
                step: 0.0,
                len: 2.0,
                p: None,
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
        ];
        chord(notes, &notes.clone(), Some(a_minor()), "diatonic", &[(1, 60), (2, 59)]);
        assert_eq!(notes.len(), 5); // E gains G only; B (implicit) gains D and F
        assert_eq!(notes.iter().filter(|n| n.p == Some(59)).count(), 0);
    }

    #[test]
    fn progression_minloop_matches_the_golden_voicings() {
        // i–VI–III–VII in A natural minor, 7th stacks, roots in C3..B3
        let notes = &mut vec![];
        progression(notes, 1, 9, 2, &[0, 5, 2, 6], 16, false);
        let ps: Vec<u8> = notes.iter().map(|n| n.p.unwrap()).collect();
        assert_eq!(ps, [57, 60, 64, 67, 53, 57, 60, 64, 48, 52, 55, 59, 55, 59, 62, 65]);
        assert!(notes.iter().enumerate().all(|(i, n)| n.step == (i / 4 * 16) as f32 && n.len == 16.0 && (n.v - 0.75).abs() < 1e-6));
        // voice-lead picks inversions: F→C→G move as little as possible
        let notes = &mut vec![];
        progression(notes, 1, 9, 2, &[0, 5, 2, 6], 16, true);
        let ps: Vec<u8> = notes.iter().map(|n| n.p.unwrap()).collect();
        assert_eq!(ps, [57, 60, 64, 67, 57, 60, 64, 65, 59, 60, 64, 67, 59, 62, 65, 67]);
    }

    #[test]
    fn progression_templates_cover_trap_andalusian_and_canon() {
        let names = |notes: &Vec<Note>, bars: usize| {
            (0..bars)
                .map(|b| {
                    let ps: Vec<u8> = notes.iter().skip(b * 4).take(4).map(|n| n.p.unwrap()).collect();
                    chord_name(&ps)
                })
                .collect::<Vec<String>>()
        };
        // root position (voice-lead off): the degree names read cleanly
        let t = &mut vec![];
        progression(t, 1, 9, 2, &[0, 3, 5, 4], 16, false);
        assert_eq!(names(t, 4), ["Am7", "Dm7", "Fmaj7", "Em7"]);
        let a = &mut vec![];
        progression(a, 1, 9, 2, &[0, 6, 5, 4], 16, false);
        assert_eq!(names(a, 4), ["Am7", "G7", "Fmaj7", "Em7"]);
        let c = &mut vec![];
        progression(c, 1, 9, 2, &[0, 4, 5, 2, 3, 0, 3, 4], 16, false);
        assert_eq!(names(c, 8), ["Am7", "Em7", "Fmaj7", "Cmaj7", "Dm7", "Am7", "Dm7", "Em7"]);
        // voice-lead on: trap's last chord lands G-in-bass ([55,59,62,64]) — the same
        // pitch set as Em7, but bass-first naming reads it "G6", exactly like a chart
        let t = &mut vec![];
        progression(t, 1, 9, 2, &[0, 3, 5, 4], 16, true);
        let last: Vec<u8> = t[12..].iter().map(|n| n.p.unwrap()).collect();
        assert_eq!(last, [55, 59, 62, 64]);
        assert_eq!(chord_name(&last), "G6");
    }

    #[test]
    fn progression_chance_is_seeded_and_deterministic() {
        let run = |seed: u64| {
            let degs = progression_degrees("chance", 4, seed, 7).unwrap();
            let notes = &mut vec![];
            progression(notes, 1, 9, 2, &degs, 16, true);
            notes.iter().map(|n| n.p.unwrap()).collect::<Vec<u8>>()
        };
        assert_eq!(run(7), run(7));
        assert_ne!(run(7), run(8));
        // every degree stays inside the scale
        for d in progression_degrees("chance", 64, 3, 7).unwrap() {
            assert!(d < 7);
        }
    }

    #[test]
    fn progression_degrees_expands_templates() {
        assert_eq!(progression_degrees("pop", 6, 0, 7).unwrap(), [0, 4, 5, 3, 0, 4]);
        assert_eq!(progression_degrees("canon", 10, 0, 7).unwrap(), [0, 4, 5, 2, 3, 0, 3, 4, 0, 4]);
        assert!(progression_degrees("nope", 4, 0, 7).is_none());
    }

    /// Golden values for the chord tools at one fixed seed; the TS mirror pins the same
    /// numbers (`ui/src/lib/transforms.test.ts`), so engine and browser agree bit for bit.
    #[test]
    fn golden_chord_tool_values() {
        // chance walk, seed 2026, A minor, voice-lead on
        let degs = progression_degrees("chance", 4, 2026, 7).unwrap();
        assert_eq!(degs, [2, 4, 3, 2]);
        let notes = &mut vec![];
        progression(notes, 2, 9, 2, &degs, 16, true);
        let ps: Vec<u8> = notes.iter().map(|n| n.p.unwrap()).collect();
        assert_eq!(ps, [48, 52, 55, 59, 52, 55, 59, 62, 53, 57, 60, 62, 52, 55, 59, 60]);
        let steps: Vec<f32> = notes.iter().map(|n| n.step).collect();
        assert_eq!(steps, [0.0, 0.0, 0.0, 0.0, 16.0, 16.0, 16.0, 16.0, 32.0, 32.0, 32.0, 32.0, 48.0, 48.0, 48.0, 48.0]);
    }

    /// Golden values for one fixed seed per verb; the TS mirror pins the same numbers
    /// (`ui/src/lib/transforms.test.ts`), so engine and browser mock agree bit for bit.
    /// Refresh by running with `--nocapture` and copying the H/Q/S/E/M lines.
    #[test]
    fn golden_fixed_seed_values() {
        let h = &mut [note(1, 4.0, 0.8)];
        humanize(h, 0.5, 0.4, &mut SplitMix64::new(41));
        assert_eq!(h[0].step, 4.033452);
        assert_eq!(h[0].v, 0.67452526);
        let q = &mut [note(1, 4.3, 0.8)];
        quantize(q, 1.0, 1.0, None, &[]);
        assert_eq!(q[0].step, 4.0);
        let s = &mut [
            note(1, 4.0, 0.8),
            Note {
                ch: 1,
                step: 4.0,
                len: 1.0,
                p: Some(64),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
            Note {
                ch: 1,
                step: 4.0,
                len: 1.0,
                p: Some(57),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            },
        ];
        strum(s, 0.25, 0.05, false);
        // array positions stay; the lowest pitch starts first, each next +width
        let by = |p: u8| s.iter().find(|n| n.p == Some(p)).unwrap();
        assert_eq!(by(57).step, 4.0);
        assert_eq!(by(60).step, 4.25);
        assert_eq!(by(64).step, 4.5);
        assert_eq!(by(64).v, 0.90000004);
        let e = &mut vec![note(1, 2.0, 0.9)];
        euclidean_fill(e, 1, 5, 16, 0, 0.7, 16);
        let steps: Vec<f32> = e.iter().map(|n| n.step).collect();
        assert_eq!(steps, [0.0, 4.0, 7.0, 10.0, 13.0]);
        let vel: Vec<f32> = e.iter().map(|n| n.v).collect();
        assert_eq!(vel, [1.0, 0.7, 0.7, 0.7, 1.0]);
        let m = &mut vec![];
        melody(m, 3, (9, 2), 2, 16, 0.55, 1, 7);
        let mp: Vec<u8> = m.iter().map(|n| n.p.unwrap()).collect();
        assert_eq!(mp, [57, 57, 57, 59, 59, 59, 62, 65, 64, 62, 64, 64, 62, 62, 62, 62]);
        let ms: Vec<f32> = m.iter().map(|n| n.step).collect();
        assert_eq!(ms, [1.0, 2.0, 3.0, 5.0, 8.0, 10.0, 12.0, 15.0, 17.0, 18.0, 19.0, 21.0, 24.0, 26.0, 28.0, 31.0]);
    }
}

#[cfg(test)]
mod chop_glue_arp {
    use super::*;

    fn held(ch: Id, step: f32, len: f32, p: u8) -> Note {
        Note::new(ch, step, len, Some(p))
    }
    const ROOTS: &[(Id, u8)] = &[(1, 60), (2, 48)];

    #[test]
    fn chop_cuts_held_notes_into_pieces_and_keeps_the_remainder_and_steps() {
        let mut n = vec![held(1, 0.0, 4.0, 60), held(1, 8.0, 2.5, 62), Note::trigger(1, 12.0, None), held(1, 14.0, 1.0, 64)];
        chop(&mut n, 1.0);
        let got: Vec<(f32, f32, Option<u8>)> = n.iter().map(|x| (x.step, x.len, x.p)).collect();
        assert_eq!(
            got,
            vec![
                (0.0, 1.0, Some(60)),
                (1.0, 1.0, Some(60)),
                (2.0, 1.0, Some(60)),
                (3.0, 1.0, Some(60)),
                (8.0, 1.0, Some(62)),
                (9.0, 1.0, Some(62)),
                (10.0, 0.5, Some(62)),
                (12.0, 1.0, None),
                (14.0, 1.0, Some(64)),
            ]
        );
        assert_eq!(chop_count(&[held(1, 0.0, 4.0, 60), held(1, 8.0, 2.5, 62), Note::trigger(1, 12.0, None)], 1.0), 8);
        // a piece is never shorter than a 64th
        let mut n = vec![held(1, 0.0, 1.0, 60)];
        chop(&mut n, 0.01);
        assert_eq!(n.len(), 4);
    }

    #[test]
    fn muted_notes_stay_silent_through_arpeggiate_glue_and_chord() {
        let n = |step: f32, len: f32, p: u8, muted: bool| Note { muted, ..Note::new(1, step, len, Some(p)) };
        // arpeggiate: the muted chord is kept as it is, the sounding one becomes an arpeggio
        let mut a = vec![n(0.0, 4.0, 60, true), n(0.0, 4.0, 64, true), n(8.0, 4.0, 62, false), n(8.0, 4.0, 65, false)];
        assert_eq!(arpeggiate_count(&a, 1.0), 2 + 4);
        arpeggiate(&mut a, &[], "up", 1.0, 0.5, 1, &mut SplitMix64::new(1));
        assert_eq!(a.iter().filter(|x| x.muted).count(), 2);
        assert!(a.iter().filter(|x| x.muted).all(|x| x.step == 0.0 && x.len == 4.0));
        assert_eq!(a.iter().filter(|x| !x.muted).count(), 4);
        assert!(a.iter().filter(|x| !x.muted).all(|x| x.step >= 8.0));
        // glue: a muted note between sounding ones of its key joins neither; muted neighbours join
        let mut g =
            vec![n(0.0, 2.0, 67, false), n(2.0, 2.0, 67, true), n(4.0, 2.0, 67, false), n(8.0, 2.0, 69, true), n(10.0, 2.0, 69, true)];
        glue(&mut g, &[]);
        assert_eq!(g, vec![n(0.0, 2.0, 67, false), n(2.0, 2.0, 67, true), n(4.0, 2.0, 67, false), n(8.0, 4.0, 69, true)]);
        // chord: a muted root gets no sounding tones
        let mut c = vec![n(0.0, 1.0, 60, true), n(4.0, 1.0, 62, false)];
        chord(&mut c, &[], None, "maj", &[]);
        assert_eq!(c.iter().filter(|x| x.step == 0.0).count(), 1);
        assert_eq!(c.iter().filter(|x| x.step == 4.0).count(), 3);
    }

    #[test]
    fn glue_undoes_chop_and_joins_only_the_same_key_on_the_same_channel() {
        let orig = vec![held(1, 0.0, 4.0, 60), held(1, 4.0, 4.0, 62), held(2, 0.0, 2.0, 60)];
        let mut n = orig.clone();
        chop(&mut n, 1.0);
        assert_eq!(n.len(), 10);
        glue(&mut n, ROOTS);
        assert_eq!(n, orig);
        // overlapping notes join into the longest end; a gap keeps them apart; the root key counts
        let mut n = vec![held(1, 0.0, 3.0, 60), held(1, 2.0, 4.0, 60), held(1, 7.0, 1.0, 60), Note::new(1, 8.0, 1.0, None)];
        glue(&mut n, ROOTS);
        let got: Vec<(f32, f32)> = n.iter().map(|x| (x.step, x.len)).collect();
        assert_eq!(got, vec![(0.0, 6.0), (7.0, 2.0)]);
    }

    #[test]
    fn arpeggiate_keeps_the_syllable_on_the_onset_and_carries_the_rest() {
        // one held note with a lyric arpeggiated into slices: the first slice
        // sings the syllable, the later ones carry it (no lyric of their own)
        let mut n = vec![Note { lyric: Some("sun".into()), ..held(1, 0.0, 4.0, 64) }];
        arpeggiate(&mut n, ROOTS, "up", 1.0, 0.5, 1, &mut SplitMix64::new(1));
        assert_eq!(n.iter().map(|x| x.lyric.as_deref()).collect::<Vec<_>>(), vec![Some("sun"), None, None, None]);
        // unlabelled input stays unlabelled
        let mut n = vec![held(1, 0.0, 4.0, 64)];
        arpeggiate(&mut n, ROOTS, "up", 1.0, 0.5, 1, &mut SplitMix64::new(1));
        assert!(n.iter().all(|x| x.lyric.is_none()));
        // the syllable is resolved before pitch ordering: mode `up` puts the
        // unlabelled LOW note on the onset, and the word must survive anyway
        let mut n = vec![held(1, 0.0, 4.0, 60), Note { lyric: Some("sun".into()), ..held(1, 0.0, 4.0, 67) }];
        arpeggiate(&mut n, ROOTS, "up", 1.0, 0.5, 1, &mut SplitMix64::new(1));
        assert_eq!(n.iter().map(|x| x.lyric.as_deref()).collect::<Vec<_>>(), vec![Some("sun"), None, None, None]);
    }

    #[test]
    fn arpeggiate_plays_a_chord_up_down_and_up_down_across_its_length() {
        let chord = || vec![held(1, 0.0, 4.0, 64), held(1, 0.0, 4.0, 60), held(1, 0.0, 4.0, 67)];
        let keys = |mode: &str, octaves: u32| {
            let mut n = chord();
            arpeggiate(&mut n, ROOTS, mode, 1.0, 0.5, octaves, &mut SplitMix64::new(1));
            n.iter().map(|x| x.p.unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(keys("up", 1), vec![60, 64, 67, 60]);
        assert_eq!(keys("down", 1), vec![67, 64, 60, 67]);
        assert_eq!(keys("upDown", 2), vec![60, 64, 67, 72]);
        let mut n = chord();
        arpeggiate(&mut n, ROOTS, "upDown", 0.5, 1.0, 1, &mut SplitMix64::new(1));
        assert_eq!(n.iter().map(|x| x.p.unwrap()).collect::<Vec<_>>(), vec![60, 64, 67, 64, 60, 64, 67, 64]);
        // one note every `rate` steps, `gate` of it long, never past the chord's end
        let mut n = vec![held(1, 2.0, 2.5, 60), held(1, 2.0, 2.5, 64)];
        arpeggiate(&mut n, ROOTS, "up", 1.0, 0.75, 1, &mut SplitMix64::new(1));
        let got: Vec<(f32, f32)> = n.iter().map(|x| (x.step, x.len)).collect();
        assert_eq!(got, vec![(2.0, 0.75), (3.0, 0.75), (4.0, 0.5)]);
    }

    #[test]
    fn arpeggiate_random_is_seeded_and_keeps_velocity_steps_and_other_channels() {
        let mut a =
            vec![held(1, 0.0, 8.0, 60), Note { v: 0.5, ..held(1, 0.0, 8.0, 67) }, held(2, 0.0, 2.0, 40), Note::trigger(1, 4.0, None)];
        let mut b = a.clone();
        arpeggiate(&mut a, ROOTS, "random", 1.0, 0.9, 1, &mut SplitMix64::new(9));
        arpeggiate(&mut b, ROOTS, "random", 1.0, 0.9, 1, &mut SplitMix64::new(9));
        assert_eq!(a, b);
        // the trigger stays, channel 2's single note repeats on its own, channel 1 has 8 steps
        assert_eq!(a.iter().filter(|n| n.trig == Some(true)).count(), 1);
        assert_eq!(a.iter().filter(|n| n.ch == 2).count(), 2);
        assert_eq!(a.iter().filter(|n| n.ch == 1 && n.trig != Some(true)).count(), 8);
        assert!(a.iter().filter(|n| n.p == Some(67)).all(|n| n.v == 0.5));
    }
}

#[cfg(test)]
mod note_tools_and_slides {
    use super::*;

    #[test]
    fn chop_glue_and_arpeggiate_leave_slide_notes_alone() {
        let slide = Note { slide: true, ..Note::new(1, 2.0, 4.0, Some(72)) };
        let mut n = vec![Note::new(1, 0.0, 8.0, Some(60)), slide.clone()];
        chop(&mut n, 1.0);
        assert_eq!(n.iter().filter(|x| x.slide).count(), 1);
        assert!(n.contains(&slide));
        glue(&mut n, &[]);
        assert_eq!(n.len(), 2);
        assert!(n.contains(&slide));
        arpeggiate(&mut n, &[], "up", 1.0, 0.5, 1, &mut SplitMix64::new(1));
        assert!(n.contains(&slide));
        assert_eq!(n.iter().filter(|x| !x.slide).count(), 8);
    }
}

#[cfg(test)]
mod lfo {
    use super::*;

    /// Notes at whole/half beats (step = 4 steps per beat).
    fn beat_notes(steps: &[f32]) -> Vec<Note> {
        steps.iter().map(|&s| Note::new(1, s, 1.0, Some(60))).collect()
    }

    #[test]
    fn sine_traces_the_cosine_quarter_cycles() {
        // one 4-beat cycle over beats 0..4: quarter cycles land on 0, .5, 1, .5
        let mut n = beat_notes(&[0.0, 4.0, 8.0, 12.0]);
        lfo(&mut n, LfoShape::Sine, 4.0, 1.0, 0.5, 0.0, 0.0, LfoLane::Velocity, 7);
        assert_eq!(n.iter().map(|x| x.v).collect::<Vec<_>>(), vec![0.0, 0.5, 1.0, 0.5]);
    }

    #[test]
    fn tri_saw_and_square_land_on_their_corner_values() {
        let mut n = beat_notes(&[0.0, 4.0, 8.0]); // beats 0,1,2 of a 2-beat cycle: f 0, .5, 0
        lfo(&mut n, LfoShape::Tri, 2.0, 1.0, 0.5, 0.0, 0.0, LfoLane::Velocity, 7);
        assert_eq!(n.iter().map(|x| x.v).collect::<Vec<_>>(), vec![0.0, 1.0, 0.0]);
        let mut n = beat_notes(&[0.0, 4.0, 8.0, 12.0]); // beats 0..4 of a 4-beat cycle: a linear fall
        lfo(&mut n, LfoShape::SawDown, 4.0, 1.0, 0.5, 0.0, 0.0, LfoLane::Velocity, 7);
        assert_eq!(n.iter().map(|x| x.v).collect::<Vec<_>>(), vec![1.0, 0.75, 0.5, 0.25]);
        let mut n = beat_notes(&[0.0, 2.0]); // beats 0, .5 of a 1-beat cycle: f 0, .5
        lfo(&mut n, LfoShape::Square, 1.0, 1.0, 0.5, 0.0, 0.0, LfoLane::Velocity, 7);
        assert_eq!(n.iter().map(|x| x.v).collect::<Vec<_>>(), vec![1.0, 0.0]);
    }

    #[test]
    fn pan_and_fine_map_the_normalized_range_over_theirs() {
        let mut n = beat_notes(&[0.0, 8.0]); // beats 0,2 of a 4-beat cycle: high then low
        lfo(&mut n, LfoShape::Square, 4.0, 0.5, 0.5, 0.0, 0.0, LfoLane::Pan, 7);
        assert_eq!(n.iter().map(|x| x.pan).collect::<Vec<_>>(), vec![0.5, -0.5]); // depth .5 → ±half swing
        let mut n = beat_notes(&[0.0, 8.0]);
        lfo(&mut n, LfoShape::Square, 4.0, 0.5, 0.5, 0.0, 0.0, LfoLane::Fine, 7);
        assert_eq!(n.iter().map(|x| x.fine).collect::<Vec<_>>(), vec![600.0, -600.0]);
        // an off-center center shifts the whole swing, still clamped to the lane's range
        let mut n = beat_notes(&[0.0]);
        lfo(&mut n, LfoShape::Square, 1.0, 1.0, 1.0, 0.0, 0.0, LfoLane::Pan, 7);
        assert_eq!(n[0].pan, 1.0); // (1−.5)·2 + 1·1 → clamped
    }

    #[test]
    fn fade_ramps_the_depth_in_from_the_pattern_start() {
        let mut n = beat_notes(&[0.0, 16.0]); // beat 0 and beat 4, fade over 8 beats
        lfo(&mut n, LfoShape::Square, 1.0, 1.0, 0.5, 0.0, 8.0, LfoLane::Velocity, 7);
        assert_eq!(n[0].v, 0.5); // amp 0 → no swing yet
                                 // beat 4: amp 0.5, so the high phase sits at 0.5 + 0.5·0.5
        assert_eq!(n[1].v, 0.75);
    }

    #[test]
    fn random_draws_one_value_per_cycle_and_replays_deterministically() {
        let run = |seed: u64| {
            let mut n = beat_notes(&[0.0, 2.0, 4.0, 6.0, 8.0, 12.0]);
            lfo(&mut n, LfoShape::Random, 2.0, 1.0, 0.5, 0.0, 0.0, LfoLane::Velocity, seed);
            n.iter().map(|x| x.v).collect::<Vec<f32>>()
        };
        let a = run(41);
        assert_eq!(a, run(41)); // same seed, same values
                                // a 2-beat cycle: notes at beats 0..2 share cycle 0, beats 2..4 share cycle 1
        assert_eq!(a[0], a[1]);
        assert_eq!(a[1], a[2]);
        assert_eq!(a[2], a[3]);
        assert_eq!(a[4], a[5]);
        assert_ne!(a[0], a[4]);
        assert_ne!(a, run(42));
        // phase shifts which cycle a note lands in: beat 1 alone is cycle 0, with phase .5 it is cycle 1
        let mut n = beat_notes(&[4.0]);
        lfo(&mut n, LfoShape::Random, 2.0, 1.0, 0.5, 0.5, 0.0, LfoLane::Velocity, 41);
        assert_ne!(n[0].v, a[2]);
    }

    /// Pinned engine values; the TS mirror (`transforms.test.ts`, golden: engine parity)
    /// asserts the same numbers bit for bit.
    #[test]
    fn golden_lfo_values() {
        let mut n = beat_notes(&[0.0, 4.25, 8.0]); // 4.25 steps: dyadic, exact on both engines
        lfo(&mut n, LfoShape::Sine, 4.0, 1.0, 0.5, 0.0, 0.0, LfoLane::Velocity, 7);
        assert_eq!(n.iter().map(|x| x.v).collect::<Vec<_>>(), vec![0.0, 0.54900855, 1.0]);
        let mut r = beat_notes(&[0.0, 2.0, 4.0, 6.0, 8.0, 12.0]);
        lfo(&mut r, LfoShape::Random, 2.0, 1.0, 0.5, 0.0, 0.0, LfoLane::Velocity, 7);
        assert_eq!(
            r.iter().map(|x| x.v).collect::<Vec<_>>(),
            vec![0.016788295, 0.016788295, 0.016788295, 0.016788295, 0.4463137, 0.4463137]
        );
        // square, phase .25, depth ramped in over 6 beats, on the pan lane (beats 0 and 4)
        let mut f = beat_notes(&[0.0, 16.0]);
        lfo(&mut f, LfoShape::Square, 1.0, 0.8, 0.5, 0.25, 6.0, LfoLane::Pan, 7);
        assert_eq!(f.iter().map(|x| x.pan).collect::<Vec<_>>(), vec![0.0, 0.53333336]);
    }

    #[test]
    fn absurd_params_clamp_instead_of_poisoning() {
        let mut n = beat_notes(&[0.0, 4.0]);
        lfo(&mut n, LfoShape::Sine, 0.01, 5.0, 3.0, f64::NAN, f64::INFINITY, LfoLane::Velocity, 7);
        assert!(n.iter().all(|x| x.v.is_finite() && (0.0..=1.0).contains(&x.v)));
        assert_eq!(n[0].v, 0.5); // center clamped to 1, but f = 0 is the sine's low phase
    }
}
