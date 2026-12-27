//! Offline melody harmonization: chord progressions under a recorded or drawn melody.
//!
//! The melody is cut into slots (one chord per bar, or per half bar), every slot gets a
//! candidate vocabulary (diatonic chords of the key's scale, plus borrowed chords and color
//! tones depending on the style), and a Viterbi pass over melody fit and functional-harmony
//! transition costs picks the best progressions. The best few become alternatives the user
//! can audition; each is realized as editable MIDI below the melody (`chords::voice_tones`
//! voicing, inversions smooth the bass). Purely rule-based: no model weights, no dataset —
//! the transition table is hand-written functional harmony, so results are deterministic.

use serde::{Deserialize, Serialize};

use crate::chords::{key_uses_flats, note_name, voice_tones};

/// How many slots a plan may cover (the melody is cut at that point).
pub const MAX_SLOTS: usize = 512;
/// Progressions offered per plan (may be fewer for a very short melody).
pub const ALTERNATIVES: usize = 3;

/// A chord's job in the progression. X marks a borrowed chord whose own resolution
/// (`target`) decides its cost.
#[derive(Clone, Copy, PartialEq)]
enum Func {
    T,
    S,
    D,
    X,
}

impl Func {
    fn idx(self) -> usize {
        match self {
            Func::T => 0,
            Func::S => 1,
            Func::D => 2,
            Func::X => 3,
        }
    }
}

/// Cost of moving from one function to the next, rows = from. Hand-tuned functional
/// harmony: a dominant resolves to the tonic, a subdominant wants a dominant, the
/// deceptive D→S turn is expensive, and everything tolerates staying in the family.
const TRANSITION: [[f64; 4]; 4] = [
    //    T     S     D     X
    [0.15, 0.10, 0.10, 0.25], // T
    [0.15, 0.20, 0.05, 0.25], // S
    [0.00, 0.90, 0.30, 0.60], // D
    [0.20, 0.15, 0.20, 0.40], // X
];

/// Holding a chord into the next slot costs a little: where the melody does not decide (a
/// static loop, a long note), the progression moves instead of repeating one chord.
const SAME_CHORD: f64 = 0.08;
const RETROGRADE: f64 = 0.90;
/// A secondary dominant that lands on its target costs nothing; anywhere else is a detour.
const DOMINANT_HIT: f64 = 0.0;
const DOMINANT_MISS: f64 = 1.40;

/// The ending is a cadence: the dominant (or the subdominant, a plagal one) resolves to the
/// tonic on the final slot. The authentic one is worth more — MySong's model ends songs there.
const CADENCE_V: f64 = 0.80;
const CADENCE_IV: f64 = 0.35;
/// A dim triad is a passing colour, not an ordinary chord: in Basic it only wins when nothing
/// else carries the melody.
const VIIO_BASIC: f64 = 0.55;
/// The alternatives are real choices: each differs from every kept one in at least two slots.
const MIN_ALTERNATIVE_DIFF: usize = 2;
/// What a chord an earlier alternative already chose costs extra in the same slot.
const DIVERSITY: f64 = 0.3;

/// Melody fit dominates the transition table: a chord that carries the tune is worth a
/// slightly awkward approach.
const FIT_WEIGHT: f64 = 1.4;
/// An empty slot neither helps nor hurts a chord (progression context decides there).
const EMPTY_FIT: f64 = 0.35;
const CHROMATIC_PENALTY: f64 = 0.25;
const ROOT_BONUS: f64 = 0.15;
const THIRD_BONUS: f64 = 0.06;

/// One melody note, pattern-local beats.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MelodyNote {
    pub start: f64,
    pub len: f64,
    pub key: u8,
    #[serde(default = "one")]
    pub vel: f64,
}

fn one() -> f64 {
    1.0
}

/// The scale's seven semitone offsets from the tonic: the scale's own chords stay diatonic,
/// so a modal scale keeps them.
pub const MAJOR_OFFSETS: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
pub const MINOR_OFFSETS: [u8; 7] = [0, 2, 3, 5, 7, 8, 10];

/// Where the harmonization's key comes from.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum KeyChoice {
    /// The project's key and scale; inferred from the melody when the project has none.
    Project,
    /// Always inferred from the melody (major or minor).
    Infer,
    /// A key the user picked.
    Pick { root: u8, minor: bool },
}

/// Styles, from plainest to most colorful.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HarmonyStyle {
    /// Diatonic triads, functional harmony.
    Basic,
    /// Diatonic triads plus borrowed chords (bVII, iv, bVI in major; V and IV in minor)
    /// and add9 / sus colour tones.
    Emotional,
    /// Sevenths everywhere, secondary dominants (V/V, V/ii), the backdoor bVII7 and the
    /// tritone sub bII7.
    Jazz,
}

/// A chord candidate in the slots' vocabulary.
struct Cand {
    /// Absolute pitch class.
    root: u8,
    /// Absolute pitch classes of the chord tones, the root first.
    tones: Vec<u8>,
    /// Chord symbol suffix after the note name.
    suffix: &'static str,
    func: Func,
    /// The root this chord resolves to, for secondary dominants.
    target: Option<u8>,
    roman: String,
}

/// One chord of a plan, in beats for display.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanChord {
    pub start: f64,
    pub len: f64,
    /// "F#m7" (spelled by the key).
    pub name: String,
    /// "V/V", "iv", "bII7".
    pub roman: String,
}

/// One realized chord note, in 16th steps like [`crate::model::Note`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanNote {
    pub key: u8,
    pub step: f64,
    pub len: f64,
    pub v: f64,
}

/// One progression the user can audition and apply.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Alternative {
    /// The whole progression as roman numerals, capped.
    pub roman: String,
    pub chords: Vec<PlanChord>,
    /// The editable MIDI the apply writes (bass first per chord, melody untouched).
    pub notes: Vec<PlanNote>,
}

/// A harmonization plan: the key that was used and the alternatives.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    /// Tonic pitch class.
    pub root: u8,
    pub minor: bool,
    /// Set by the caller when the key was inferred rather than given.
    #[serde(default)]
    pub inferred: bool,
    pub alternatives: Vec<Alternative>,
}

/// The key of a melody, from its duration- and velocity-weighted pitch profile (the same
/// Krumhansl profile correlation the project key suggestion uses).
pub fn infer_key(melody: &[MelodyNote]) -> Option<(u8, bool)> {
    let mut chroma = [0f32; 12];
    for n in melody {
        chroma[(n.key % 12) as usize] += (n.vel * n.len) as f32;
    }
    let est = crate::music::estimate_key(&chroma, 0.0)?;
    Some((est.root, est.minor))
}

const ROMAN: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];

/// The triad a diatonic stack on degree `deg` spells: (suffix, is-minor-third).
fn triad_quality(offs: &[u8], deg: usize) -> (&'static str, bool) {
    let n = offs.len();
    let pick = |i: usize| offs[i % n] + 12 * (i / n) as u8;
    let third = pick(deg + 2) - pick(deg);
    let fifth = pick(deg + 4) - pick(deg);
    match (third, fifth) {
        (4, 7) => ("", false),
        (3, 7) => ("m", true),
        (3, 6) => ("dim", true),
        // a raised fifth (harmonic minor's III+): keep the augmented stack diatonic
        (4, 8) => ("aug", false),
        _ => ("", false),
    }
}

/// The seventh chord a diatonic stack on degree `deg` spells, `None` when it is none of
/// the four shapes (e.g. a minor-major seventh on a harmonic-minor tonic).
fn seventh_quality(offs: &[u8], deg: usize) -> Option<(&'static str, &'static [u8])> {
    let n = offs.len();
    let pick = |i: usize| offs[i % n] + 12 * (i / n) as u8;
    let root = pick(deg);
    let iv = [pick(deg + 2) - root, pick(deg + 4) - root, pick(deg + 6) - root];
    match iv.as_slice() {
        [4, 7, 11] => Some(("maj7", SEVENTH_MAJ)),
        [4, 7, 10] => Some(("7", SEVENTH_DOM)),
        [3, 7, 10] => Some(("m7", SEVENTH_MIN)),
        [3, 6, 10] => Some(("m7♭5", SEVENTH_M7B5)),
        _ => None,
    }
}

fn tones_above(root: u8, rel: &[u8]) -> Vec<u8> {
    rel.iter().map(|&i| (root + i) % 12).collect()
}

/// Roman numeral of a diatonic chord on degree `deg`: case and ° from the triad's quality,
/// seventh suffixes appended (`Imaj7`, `ii7`, `V7`, `iiø7`).
fn roman_deg(offs: &[u8], deg: usize, seventh: Option<&str>) -> String {
    let (q, lower) = triad_quality(offs, deg);
    let word = ROMAN[deg];
    let mut base = if lower || q == "m" || q == "dim" { word.to_ascii_lowercase() } else { word.to_owned() };
    if q == "dim" && seventh.is_none() {
        base.push('°');
    } else if q == "aug" && seventh.is_none() {
        base.push('+');
    }
    let tail = match seventh {
        None => String::new(),
        Some("maj7") => "maj7".to_owned(),
        Some("m7♭5") => "ø7".to_owned(),
        Some(_) => "7".to_owned(),
    };
    format!("{base}{tail}")
}

/// One borrowed-chord candidate, its resolution normalized to a pitch class.
fn push_cand(out: &mut Vec<Cand>, root: u8, rel: &[u8], suffix: &'static str, func: Func, target: Option<u8>, roman: String) {
    push_tones(out, root, tones_above(root, rel), suffix, func, target, roman);
}

/// [`push_cand`] for an explicit tone set (the add9 colour builds its own).
#[allow(clippy::too_many_arguments)]
fn push_tones(out: &mut Vec<Cand>, root: u8, tones: Vec<u8>, suffix: &'static str, func: Func, target: Option<u8>, roman: String) {
    out.push(Cand { tones, root: root % 12, suffix, func, target: target.map(|t| t % 12), roman });
}

fn vocabulary(key: u8, minor: bool, offs: &[u8], style: HarmonyStyle) -> Vec<Cand> {
    let stack_root = |deg: usize| -> u8 { (key + offs[deg % 7]) % 12 };
    let funcs = [Func::T, Func::S, Func::T, Func::S, Func::D, Func::T, Func::D];
    let mut out: Vec<Cand> = Vec::new();
    // diatonic triads
    for (deg, &func) in funcs.iter().enumerate() {
        let (suffix, _) = triad_quality(offs, deg);
        let rel: &[u8] = match suffix {
            "m" => TRIAD_MIN,
            "dim" => TRIAD_DIM,
            "aug" => TRIAD_AUG,
            _ => TRIAD_MAJ,
        };
        let root = stack_root(deg);
        out.push(Cand { tones: tones_above(root, rel), root, suffix, func, target: None, roman: roman_deg(offs, deg, None) });
    }

    match style {
        HarmonyStyle::Basic => {}
        HarmonyStyle::Emotional => {
            if minor {
                push_cand(&mut out, key + 7, TRIAD_MAJ, "", Func::D, None, "V".into());
                push_cand(&mut out, key + 5, TRIAD_MAJ, "", Func::S, None, "IV".into());
            } else {
                push_cand(&mut out, key + 10, TRIAD_MAJ, "", Func::X, None, "bVII".into());
                push_cand(&mut out, key + 5, TRIAD_MIN, "m", Func::S, None, "iv".into());
                push_cand(&mut out, key + 8, TRIAD_MAJ, "", Func::X, None, "bVI".into());
            }
            for deg in [0usize, 3, 5] {
                // the ninth over the scale's own triad, so minor degrees stay minor — and the
                // numeral reads the same scale, not the key's major/minor (a dorian IV is major)
                let (suffix, lower) = triad_quality(offs, deg);
                if suffix == "dim" || suffix == "aug" {
                    continue;
                }
                let rel = match suffix {
                    "m" => TRIAD_MIN,
                    _ => TRIAD_MAJ,
                };
                let mut tones = tones_above(stack_root(deg), rel);
                tones.push((stack_root(deg) + 2) % 12);
                push_tones(
                    &mut out,
                    stack_root(deg),
                    tones,
                    if lower { "madd9" } else { "add9" },
                    funcs[deg],
                    None,
                    format!("{}add9", roman_deg(offs, deg, None)),
                );
            }
            push_cand(&mut out, stack_root(4), TONES_SUS4, "sus4", Func::D, None, if minor { "vsus4" } else { "Vsus4" }.into());
        }
        HarmonyStyle::Jazz => {
            for (deg, &func) in funcs.iter().enumerate() {
                if let Some((suffix, rel)) = seventh_quality(offs, deg) {
                    push_cand(&mut out, stack_root(deg), rel, suffix, func, None, roman_deg(offs, deg, Some(suffix)));
                }
            }
            if minor {
                push_cand(&mut out, key + 7, SEVENTH_DOM, "7", Func::D, Some(key), "V7".into());
                push_cand(&mut out, key + 5, SEVENTH_MAJ, "maj7", Func::S, None, "IVmaj7".into());
                push_cand(&mut out, key + 10, SEVENTH_DOM, "7", Func::X, Some(key + 5), "bVII7".into());
            } else {
                push_cand(&mut out, key + 2, SEVENTH_DOM, "7", Func::X, Some(key + 7), "V/V".into());
                push_cand(&mut out, key + 9, SEVENTH_DOM, "7", Func::X, Some(key + 2), "V/ii".into());
                push_cand(&mut out, key + 10, SEVENTH_DOM, "7", Func::X, Some(key + 5), "bVII7".into());
                push_cand(&mut out, key + 1, SEVENTH_DOM, "7", Func::X, Some(key), "bII7".into());
            }
        }
    }
    out
}

const TRIAD_MAJ: &[u8] = &[0, 4, 7];
const TRIAD_MIN: &[u8] = &[0, 3, 7];
const TRIAD_DIM: &[u8] = &[0, 3, 6];
const TRIAD_AUG: &[u8] = &[0, 4, 8];
const TONES_SUS4: &[u8] = &[0, 5, 7];
const SEVENTH_MAJ: &[u8] = &[0, 4, 7, 11];
const SEVENTH_DOM: &[u8] = &[0, 4, 7, 10];
const SEVENTH_MIN: &[u8] = &[0, 3, 7, 10];
const SEVENTH_M7B5: &[u8] = &[0, 3, 6, 10];

/// Metric weight of a note by where it starts in the bar: the downbeat carries a chord
/// choice, off-beat passing material hardly does.
fn metric_weight(start: f64, bar_beats: f64) -> f64 {
    let pos = start.rem_euclid(bar_beats.max(1.0));
    if pos < 1e-6 {
        1.0
    } else if pos.rem_euclid(1.0) < 1e-6 {
        0.7
    } else {
        0.45
    }
}

/// How well one chord carries the melody in one slot: the weighted share of chord tones,
/// minus chromatic clash, plus a root-note bonus. An empty slot is neutral.
fn fit(notes: &[(f64, u8)], tones: &[u8], scale_pcs: &[u8], root: u8) -> f64 {
    let total: f64 = notes.iter().map(|(w, _)| *w).sum();
    if total <= 0.0 {
        return EMPTY_FIT;
    }
    let mut hit = 0.0;
    let mut chromatic = 0.0;
    for (w, k) in notes {
        if tones.contains(&(k % 12)) {
            hit += w;
        } else if !scale_pcs.contains(&(k % 12)) {
            chromatic += w;
        }
    }
    let mut score = hit / total - CHROMATIC_PENALTY * chromatic / total;
    if let Some((_, k)) = notes.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)) {
        let pc = k % 12;
        // the melody's strongest note defining the chord's root or third leans the choice
        if pc == root {
            score += ROOT_BONUS;
        } else if tones.len() > 1 && pc == tones[1] {
            score += THIRD_BONUS;
        }
    }
    score.clamp(-0.2, 1.1)
}

fn transition(prev: &Cand, cur: &Cand) -> f64 {
    if prev.root == cur.root && prev.suffix == cur.suffix {
        return SAME_CHORD;
    }
    let mut cost = match prev.target {
        Some(t) if cur.root == t => DOMINANT_HIT,
        Some(_) => DOMINANT_MISS,
        None => TRANSITION[prev.func.idx()][cur.func.idx()],
    };
    if cur.target == Some(prev.root) {
        cost += RETROGRADE;
    } else if prev.root == cur.root {
        cost += 0.1;
    }
    cost
}

fn position_cost(first: bool, last: bool, func: Func) -> f64 {
    let mut cost = 0.0;
    if first {
        cost += match func {
            Func::T => -0.35,
            Func::S => 0.0,
            Func::D => 0.50,
            Func::X => 0.30,
        };
    }
    if last {
        cost += match func {
            Func::T => -0.50,
            Func::S => 0.10,
            Func::D => 0.90,
            Func::X => 0.60,
        };
    }
    cost
}

/// Chords under the melody. `key` is the resolved tonic (infer with [`infer_key`]);
/// `offsets` says which chords are diatonic. Slots are `bar_beats / density` long.
pub fn plan(melody: &[MelodyNote], key: (u8, bool), offsets: &[u8; 7], style: HarmonyStyle, density: u32, bar_beats: f64) -> Option<Plan> {
    let first = melody.iter().map(|n| n.start).fold(f64::MAX, f64::min);
    let last = melody.iter().map(|n| n.start + n.len).fold(f64::MIN, f64::max).min(crate::model::TOTAL_BEATS);
    if last <= first + 1e-9 {
        return None;
    }
    let density = density.clamp(1, 2);
    let slot_len = bar_beats / density as f64;
    let t0 = (first / slot_len).floor() * slot_len;
    let slot_count = (((last - t0) / slot_len).ceil() as usize).clamp(1, MAX_SLOTS);
    let span_end = t0 + slot_count as f64 * slot_len;

    // per slot: (weight, key) of every melody piece sounding in it
    let mut slot_notes: Vec<Vec<(f64, u8)>> = vec![Vec::new(); slot_count];
    for n in melody {
        let a = n.start.max(t0);
        let b = (n.start + n.len).min(span_end);
        if b <= a {
            continue;
        }
        let w0 = metric_weight(n.start, bar_beats) * n.vel;
        let s0 = (((a - t0) / slot_len).floor() as usize).min(slot_count - 1);
        let s1 = (((b - t0) / slot_len).ceil() as usize).max(s0 + 1).min(slot_count);
        for (s, slot) in slot_notes[s0..s1].iter_mut().enumerate() {
            let sa = t0 + (s + s0) as f64 * slot_len;
            let overlap = (b.min(sa + slot_len) - a.max(sa)).max(0.0);
            if overlap > 1e-9 {
                slot.push((w0 * overlap, n.key));
            }
        }
    }

    let cands = vocabulary(key.0, key.1, offsets, style);
    let scale_pcs: Vec<u8> = (0..7u8).map(|d| (key.0 + offsets[d as usize]) % 12).collect();

    // the step cost of every (previous, current) pair is the same on every slot but the last
    let n = cands.len();
    let step_cost = |last: bool| -> Vec<f64> {
        let mut t = vec![0.0; n * n];
        for (pi, p) in cands.iter().enumerate() {
            for (ci, c) in cands.iter().enumerate() {
                // the ending is a cadence: the dominant or subdominant resolves to the tonic
                let cadence = match (last && c.func == Func::T && c.root == key.0, p.func) {
                    (true, Func::D) => -CADENCE_V,
                    (true, Func::S) => -CADENCE_IV,
                    _ => 0.0,
                };
                t[pi * n + ci] = transition(p, c) + cadence + position_cost(false, last, c.func);
            }
        }
        t
    };
    let (inner, last) = (step_cost(false), step_cost(true));
    // what a slot costs a chord on its own: the melody fit and Basic's dim-triad penalty
    let own: Vec<Vec<f64>> = (0..slot_count)
        .map(|s| {
            cands
                .iter()
                .map(|c| {
                    let dim = if style == HarmonyStyle::Basic && c.suffix == "dim" { VIIO_BASIC } else { 0.0 };
                    FIT_WEIGHT * (1.0 - fit(&slot_notes[s], &c.tones, &scale_pcs, c.root)) + dim
                })
                .collect()
        })
        .collect();

    // each alternative is the best progression once the earlier ones' chords cost extra in
    // their slots (MySong-style re-weighting: the next pick moves where a change costs least),
    // so the alternatives differ by construction
    let flats = key_uses_flats(key.0, key.1);
    let mut used = vec![vec![0.0; n]; slot_count];
    let mut kept: Vec<Vec<usize>> = Vec::new();
    let mut alternatives: Vec<Alternative> = Vec::new();
    let mut penalty = DIVERSITY;
    // every alternative keeps the opening and the cadence the model prefers: they vary inside
    // (a progression of three slots or fewer has no inside to vary)
    let varies = |s: usize| slot_count <= 3 || (s != 0 && s != slot_count - 1);
    for _ in 0..ALTERNATIVES * 4 {
        if alternatives.len() >= ALTERNATIVES {
            break;
        }
        let path = viterbi(
            slot_count,
            n,
            |s, ci| own[s][ci] + used[s][ci],
            |s, pi, ci| if s == slot_count - 1 { last[pi * n + ci] } else { inner[pi * n + ci] },
            |ci| position_cost(true, slot_count == 1, cands[ci].func),
        );
        let distinct = kept.iter().all(|k| k.iter().zip(&path).filter(|(a, b)| a != b).count() >= MIN_ALTERNATIVE_DIFF.min(slot_count));
        if distinct {
            for (s, &ci) in path.iter().enumerate().filter(|(s, _)| varies(*s)) {
                used[s][ci] += penalty;
            }
            alternatives.push(realize(&path, &cands, t0, slot_len, melody, flats));
            kept.push(path);
        } else {
            // too close to one already offered: push harder away from every kept choice
            penalty *= 2.0;
            for k in &kept {
                for (s, &ci) in k.iter().enumerate().filter(|(s, _)| varies(*s)) {
                    used[s][ci] += penalty;
                }
            }
        }
    }
    if alternatives.is_empty() {
        return None;
    }
    Some(Plan { root: key.0, minor: key.1, inferred: false, alternatives })
}

/// The cheapest path through `slots` × `n` states: `own(s, c)` per state, `step(s, p, c)` to
/// enter `c` on slot `s` from `p`, `start(c)` on the first slot. O(slots · n²) time.
fn viterbi(
    slots: usize,
    n: usize,
    own: impl Fn(usize, usize) -> f64,
    step: impl Fn(usize, usize, usize) -> f64,
    start: impl Fn(usize) -> f64,
) -> Vec<usize> {
    let mut cost: Vec<f64> = (0..n).map(|c| own(0, c) + start(c)).collect();
    let mut back = vec![0u16; slots * n];
    let mut next = vec![0.0; n];
    for s in 1..slots {
        for (c, slot) in next.iter_mut().enumerate() {
            let (bp, bc) = (0..n).map(|p| (p, cost[p] + step(s, p, c))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
            back[s * n + c] = bp as u16;
            *slot = bc + own(s, c);
        }
        std::mem::swap(&mut cost, &mut next);
    }
    let mut c = (0..n).min_by(|&a, &b| cost[a].total_cmp(&cost[b])).unwrap_or(0);
    let mut path = vec![0; slots];
    for s in (0..slots).rev() {
        path[s] = c;
        c = back[s * n + c] as usize;
    }
    path
}

/// The chord's upper voices never sit higher than this (E5 and up is melody territory).
const UPPER_CEILING: u8 = 76;
/// Notes below this (G3) are a bass line, not the tune: they do not push the chord's upper
/// voices down (a song's bass would otherwise bury the chords in the sub register).
const TUNE_FLOOR: u8 = 55;
/// The lowest key a chord note goes to (C1).
const LOWEST_BASS: u8 = 24;

/// `k` moved down whole octaves until it is at most `ceiling`.
fn lower_to(k: u8, ceiling: u8) -> u8 {
    if k <= ceiling {
        k
    } else {
        (i32::from(k) - i32::from((k - ceiling).div_ceil(12)) * 12).max(0) as u8
    }
}

/// Turns a path into displayable chords and playable MIDI.
fn realize(path: &[usize], cands: &[Cand], t0: f64, slot_len: f64, melody: &[MelodyNote], flats: bool) -> Alternative {
    let mut chords = Vec::with_capacity(path.len());
    let mut notes: Vec<PlanNote> = Vec::with_capacity(path.len() * 4);
    let mut prev_uppers: Option<Vec<u8>> = None;
    for (s, &ci) in path.iter().enumerate() {
        let c = &cands[ci];
        let start = t0 + s as f64 * slot_len;
        // the planner rounds the span up to whole slots: the last one clips at the arrangement
        let len = (start + slot_len).min(crate::model::TOTAL_BEATS) - start;
        chords.push(PlanChord { start, len, name: format!("{}{}", note_name(c.root, flats), c.suffix), roman: c.roman.clone() });
        // the chord sits under the tune: its upper voices stay below the lowest melody note
        // (from TUNE_FLOOR up) anywhere in the slot, and the bass below them
        let sounding: Vec<u8> =
            melody.iter().filter(|n| n.start < start + len - 1e-9 && start < n.start + n.len - 1e-9).map(|n| n.key).collect();
        let ceiling =
            sounding.iter().filter(|&&k| k >= TUNE_FLOOR).min().map_or(UPPER_CEILING, |&k| k.saturating_sub(1).min(UPPER_CEILING));
        let voiced = voice_tones(&c.tones, prev_uppers.as_deref());
        let mut uppers: Vec<u8> = voiced[1..].iter().map(|&k| lower_to(k, ceiling)).collect();
        uppers.sort_unstable();
        let mut bass = voiced[0];
        while uppers.first().is_some_and(|&u| bass >= u) && bass >= LOWEST_BASS + 12 {
            bass -= 12;
        }
        // an upper tone the bass could not get under is left out rather than muddying it
        uppers.retain(|&u| u > bass && u >= LOWEST_BASS);
        for key in std::iter::once(bass).chain(uppers.iter().copied()) {
            if !sounding.contains(&key) {
                notes.push(PlanNote { key, step: start * 4.0, len: len * 4.0, v: 0.8 });
            }
        }
        prev_uppers = Some(uppers);
    }
    let joined = chords.iter().map(|c| c.roman.as_str()).collect::<Vec<_>>().join("–");
    let roman = if chords.len() > 8 {
        let keep: Vec<&str> = chords.iter().take(8).map(|c| c.roman.as_str()).collect();
        format!("{}–…", keep.join("–"))
    } else {
        joined
    };
    Alternative { roman, chords, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(start: f64, len: f64, key: u8) -> MelodyNote {
        MelodyNote { start, len, key, vel: 1.0 }
    }

    /// "Twinkle": C C G G | A A G– | F F E E | D D C–  (four bars)
    fn twinkle() -> Vec<MelodyNote> {
        let mut v = vec![];
        let mut t = 0.0;
        for (keys, len) in [
            (vec![60, 60, 67, 67], 1.0),
            (vec![69, 69], 1.0),
            (vec![67], 2.0),
            (vec![65, 65, 64, 64], 1.0),
            (vec![62, 62], 1.0),
            (vec![60], 2.0),
        ] {
            for k in keys {
                v.push(n(t, len, k));
                t += len;
            }
        }
        v
    }

    fn basic(melody: &[MelodyNote]) -> Plan {
        plan(melody, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).unwrap()
    }

    /// The ending is a cadence: at half-bar density Twinkle resolves V–I; one chord a bar
    /// still lands the authentic or the plagal one.
    #[test]
    fn twinkle_ends_on_a_cadence() {
        let t = twinkle();
        let half = plan(&t, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 2, 4.0).unwrap();
        let romans: Vec<&str> = half.alternatives[0].chords.iter().map(|c| c.roman.as_str()).collect();
        let n = romans.len();
        assert!(matches!((romans[n - 2], romans[n - 1]), ("V", "I")), "half-bar Twinkle ends V–I, got {romans:?}");
        let bar = plan(&t, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).unwrap();
        let romans: Vec<&str> = bar.alternatives[0].chords.iter().map(|c| c.roman.as_str()).collect();
        let n = romans.len();
        assert!(matches!((romans[n - 2], romans[n - 1]), ("V", "I") | ("IV", "I")), "bar Twinkle ends on a cadence, got {romans:?}");
    }

    /// The alternatives are real choices: every one differs from the others in at least two slots.
    #[test]
    fn alternatives_differ_in_two_slots() {
        let t = twinkle();
        let p = plan(&t, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 2, 4.0).unwrap();
        assert!(p.alternatives.len() >= 2, "the alternatives exist");
        for (i, a) in p.alternatives.iter().enumerate() {
            for b in &p.alternatives[..i] {
                let diff = a.chords.iter().zip(&b.chords).filter(|(x, y)| x.roman != y.roman || x.name != y.name).count();
                assert!(diff >= MIN_ALTERNATIVE_DIFF, "alternative {i} differs in {diff} slot(s) only");
            }
        }
    }

    /// Basic treats the dim triad as a passing colour, not an ordinary chord.
    #[test]
    fn basic_keeps_the_dim_triad_for_passing() {
        let m = vec![n(0.0, 4.0, 60), n(4.0, 4.0, 67), n(8.0, 4.0, 64), n(12.0, 4.0, 60)];
        let p = plan(&m, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).unwrap();
        for c in &p.alternatives[0].chords {
            assert!(c.roman != "vii°", "Basic picked the dim triad as an ordinary chord: {:?}", p.alternatives[0].chords);
        }
    }

    /// The chords sit under the tune: no chord tone rides at or above the slot's lowest melody note.
    #[test]
    fn chords_sit_under_the_melody() {
        let t = twinkle();
        let p = plan(&t, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).unwrap();
        let alt = &p.alternatives[0];
        for c in &alt.chords {
            let lowest = t.iter().filter(|n| n.start <= c.start + 1e-9 && c.start < n.start + n.len - 1e-9).map(|n| n.key).min().unwrap();
            let top = alt.notes.iter().filter(|n| (n.step / 4.0 - c.start).abs() < 1e-9).map(|n| n.key).max().unwrap();
            assert!(top < lowest, "a chord tone ({top}) rides at or above the melody's lowest ({lowest}) at {}", c.start);
        }
    }

    #[test]
    fn twinkle_starts_and_ends_on_the_tonic() {
        let p = basic(&twinkle());
        let first = &p.alternatives[0];
        assert_eq!(first.chords.first().unwrap().roman, "I");
        assert_eq!(first.chords.last().unwrap().roman, "I");
        assert_eq!(first.chords.len(), 4);
        assert!((first.chords[0].start - 0.0).abs() < 1e-9);
        assert!((first.chords[1].start - 4.0).abs() < 1e-9);
    }

    #[test]
    fn chords_fill_every_slot_including_rests() {
        // bar 1 sings, bar 2 rests, bar 3 sings again
        let melody = vec![n(0.0, 4.0, 60), n(8.0, 4.0, 64)];
        let alt = &basic(&melody).alternatives[0];
        assert_eq!(alt.chords.len(), 3);
        // the silent middle bar still gets a chord, and its slot carries notes
        assert!((alt.chords[1].start - 4.0).abs() < 1e-9);
        assert!(alt.notes.iter().any(|x| (x.step - 16.0).abs() < 1e-6));
    }

    #[test]
    fn a_passing_note_does_not_derail_the_harmony() {
        // Twinkle with a quick chromatic F# slip, off the beat, inside bar 2
        let mut melody = twinkle();
        melody.push(n(6.5, 0.25, 66));
        let alt = &basic(&melody).alternatives[0];
        assert_eq!(alt.chords.len(), 4);
        assert_eq!(alt.chords[0].roman, "I", "the slip must not move the opening chord");
    }

    #[test]
    fn jazz_style_picks_sevenths_where_they_fit() {
        let p = plan(&twinkle(), (0, false), &MAJOR_OFFSETS, HarmonyStyle::Jazz, 1, 4.0).unwrap();
        let alt = &p.alternatives[0];
        // bar 3 is F F E E: Fmaj7 carries both tones where an F triad misses the E
        assert!(alt.chords.iter().any(|c| c.name.contains('7')), "no seventh in the jazz plan: {:?}", alt.chords);
    }

    #[test]
    fn alternatives_are_distinct() {
        let p = basic(&twinkle());
        let alts = &p.alternatives;
        assert_eq!(alts.len(), ALTERNATIVES);
        for i in 0..alts.len() {
            for j in (i + 1)..alts.len() {
                let a: Vec<String> = alts[i].chords.iter().map(|c| c.name.clone()).collect();
                let b: Vec<String> = alts[j].chords.iter().map(|c| c.name.clone()).collect();
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn plans_are_deterministic() {
        let a = basic(&twinkle());
        let b = basic(&twinkle());
        assert_eq!(serde_json::to_string(&a).unwrap(), serde_json::to_string(&b).unwrap());
    }

    #[test]
    fn chord_notes_avoid_the_melody_and_doubling() {
        let melody = twinkle();
        let p = basic(&melody);
        for alt in &p.alternatives {
            for note in &alt.notes {
                assert!((36..=76).contains(&note.key), "voicing out of the piano register: {note:?}");
            }
            for c in &alt.chords {
                let slot: Vec<PlanNote> = alt.notes.iter().filter(|x| (x.step - c.start * 4.0).abs() < 1e-6).cloned().collect();
                assert!(!slot.is_empty(), "slot {} has no notes", c.start);
                for m in melody.iter().filter(|m| m.start <= c.start && c.start < m.start + m.len) {
                    assert!(!slot.iter().any(|x| x.key == m.key), "chord doubles the melody key {} in slot {}", m.key, c.start);
                }
                // the upper voices spell the chord without doubling a tone
                let mut pcs: Vec<u8> = slot.iter().skip(1).map(|x| x.key % 12).collect();
                pcs.sort();
                pcs.dedup();
                assert_eq!(pcs.len(), slot.len() - 1, "doubled upper tones in slot {}", c.start);
            }
        }
    }

    #[test]
    fn plan_notes_use_sixteenth_steps() {
        let p = basic(&twinkle());
        for x in &p.alternatives[0].notes {
            assert!((x.step % 1.0).abs() < 1e-6);
            assert!((x.len - 16.0).abs() < 1e-6, "slot notes carry the slot length, got {}", x.len);
        }
    }

    #[test]
    fn half_bar_density_doubles_the_slots() {
        let p = plan(&twinkle(), (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 2, 4.0).unwrap();
        assert_eq!(p.alternatives[0].chords.len(), 8);
        assert!((p.alternatives[0].chords[1].start - 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_minor_melody_infers_minor_and_harmonizes_on_i() {
        // Am arpeggio, then a stepwise close around the tonic
        let melody =
            vec![n(0.0, 1.0, 69), n(1.0, 1.0, 72), n(2.0, 1.0, 76), n(3.0, 2.0, 69), n(4.0, 1.0, 76), n(5.0, 1.0, 72), n(6.0, 2.0, 69)];
        let key = infer_key(&melody).unwrap();
        assert_eq!(key, (9, true), "an A-minor outline infers A minor, got {:?}", key);
        let p = plan(&melody, key, &MINOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).unwrap();
        assert_eq!(p.alternatives[0].chords.first().unwrap().roman, "i");
        assert!(p.alternatives[0].chords[0].name.starts_with("Am"), "got {}", p.alternatives[0].chords[0].name);
    }

    #[test]
    fn infer_key_reads_a_major_outline() {
        let melody =
            vec![n(0.0, 1.0, 60), n(1.0, 1.0, 64), n(2.0, 1.0, 67), n(3.0, 2.0, 72), n(5.0, 2.0, 67), n(7.0, 2.0, 64), n(9.0, 2.0, 60)];
        assert_eq!(infer_key(&melody).unwrap(), (0, false), "a C-major outline infers C major");
        assert!(infer_key(&[]).is_none());
    }

    #[test]
    fn a_long_melody_stays_bounded() {
        let melody: Vec<MelodyNote> = (0..2000).map(|b| n(b as f64 * 4.0, 4.0, 60 + (b % 5) as u8)).collect();
        let p = basic(&melody);
        assert_eq!(p.alternatives[0].chords.len(), MAX_SLOTS);
    }

    #[test]
    fn harmonic_minor_keeps_its_augmented_third_chord() {
        // C harmonic minor's III is Eb–G–B: an augmented stack that stays diatonic
        let offs: [u8; 7] = [0, 2, 3, 5, 7, 8, 11];
        let p = plan(&[n(0.0, 4.0, 63)], (0, false), &offs, HarmonyStyle::Basic, 1, 4.0).unwrap();
        let first = &p.alternatives[0].chords[0];
        assert!(first.name.ends_with("aug"), "got {}", first.name);
        assert_eq!(first.roman, "III+");
        // the generated MIDI carries B (11 above Eb... pc 11), never Bb (10)
        assert!(p.alternatives[0].notes.iter().any(|x| x.key % 12 == 11), "no B natural: {:?}", p.alternatives[0].notes);
        assert!(!p.alternatives[0].notes.iter().any(|x| x.key % 12 == 10));
    }

    #[test]
    fn add9_keeps_the_minor_triads_quality() {
        // a sustained B is the ninth of Am: the Emotional pick must be Amadd9 (C natural), not A add9
        let p = plan(&[n(0.0, 4.0, 71)], (9, true), &MINOR_OFFSETS, HarmonyStyle::Emotional, 1, 4.0).unwrap();
        let first = &p.alternatives[0].chords[0];
        assert!(first.name.starts_with("Amadd9"), "got {}", first.name);
        assert_eq!(first.roman, "iadd9", "the numeral reads the minor triad");
        assert!(p.alternatives[0].notes.iter().any(|x| x.key % 12 == 0), "no C natural: {:?}", p.alternatives[0].notes);
        assert!(!p.alternatives[0].notes.iter().any(|x| x.key % 12 == 1), "major third in iadd9");
    }

    #[test]
    fn a_short_bar_keeps_its_density() {
        // a legal 0.5-beat bar at density 2 = 0.25-beat slots, not a floored half beat
        let p = plan(
            &[n(0.0, 0.5, 60), n(0.5, 0.5, 62), n(1.0, 0.5, 64), n(1.5, 0.5, 65)],
            (0, false),
            &MAJOR_OFFSETS,
            HarmonyStyle::Basic,
            2,
            0.5,
        )
        .unwrap();
        // 2 beats of melody at 0.25-beat slots
        assert_eq!(p.alternatives[0].chords.len(), 8);
    }

    #[test]
    fn notes_stay_inside_the_arrangement() {
        // a melody ending near the arrangement limit cannot push chords past TOTAL_BEATS
        let melody = vec![n(2046.0, 2.0, 60), n(2047.0, 1.0, 64)];
        let p = plan(&melody, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).unwrap();
        for alt in &p.alternatives {
            for x in &alt.notes {
                assert!(x.step + x.len <= crate::model::TOTAL_BEATS * 4.0, "note past the arrangement: {x:?}");
            }
        }
    }

    #[test]
    fn the_last_slot_clips_at_the_arrangement_on_odd_bars() {
        // a 3.5-beat bar rounds the final slot past the end: the chord itself must clip
        let melody = vec![n(crate::model::TOTAL_BEATS - 0.5, 0.5, 60)];
        let p = plan(&melody, (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 3.5).unwrap();
        for alt in &p.alternatives {
            for x in &alt.notes {
                assert!(x.step + x.len <= crate::model::TOTAL_BEATS * 4.0, "note past the arrangement: {x:?}");
            }
        }
        assert!((p.alternatives[0].chords[0].len - 0.5).abs() < 1e-9, "final chord clipped to the limit");
    }

    #[test]
    fn empty_and_single_note_melodies() {
        assert!(plan(&[], (0, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).is_none());
        let alt = &basic(&[n(0.0, 4.0, 64)]).alternatives[0];
        assert_eq!(alt.chords.len(), 1);
        assert!(!alt.notes.is_empty());
    }

    #[test]
    fn flat_keys_spell_flats() {
        // F major: the Bb melody note stays in scale, chords spell with flats, never sharps
        let melody = vec![n(0.0, 2.0, 65), n(2.0, 2.0, 70), n(4.0, 2.0, 65), n(6.0, 2.0, 67)];
        let p = plan(&melody, (5, false), &MAJOR_OFFSETS, HarmonyStyle::Basic, 1, 4.0).unwrap();
        for c in &p.alternatives[0].chords {
            assert!(!c.name.contains('#'), "F major spells with flats: {}", c.name);
        }
    }

    /// A melody note that starts inside a slot keeps the chord under it too, not only the
    /// notes sounding when the chord starts.
    #[test]
    fn chords_stay_under_notes_that_start_mid_slot() {
        // bar 1: a high G, then a low E entering on beat 3
        let m = vec![n(0.0, 2.0, 79), n(2.0, 2.0, 64), n(4.0, 4.0, 72)];
        let p = basic(&m);
        let first: Vec<u8> = p.alternatives[0].notes.iter().filter(|x| x.step < 1e-6).map(|x| x.key).collect();
        assert!(first.iter().all(|&k| k < 64), "a chord tone at or above the mid-bar E4: {first:?}");
    }

    /// A bass-register line (below the tune floor) does not drag the chord down with it: the
    /// chord keeps its own register above the line, its bass the lowest of its notes.
    #[test]
    fn a_bass_line_leaves_the_chord_in_its_register() {
        let m: Vec<MelodyNote> = [43u8, 45, 47, 48].iter().enumerate().map(|(i, &k)| n(i as f64 * 4.0, 4.0, k)).collect();
        for alt in &basic(&m).alternatives {
            for c in &alt.chords {
                let slot: Vec<u8> = alt.notes.iter().filter(|x| (x.step - c.start * 4.0).abs() < 1e-6).map(|x| x.key).collect();
                assert!(slot.len() >= 3, "slot {} lost its chord: {slot:?}", c.start);
                assert_eq!(slot[0], *slot.iter().min().unwrap(), "the bass is not the lowest note at {}: {slot:?}", c.start);
                assert!(
                    slot.iter().skip(1).all(|&k| k > 48 && k <= UPPER_CEILING),
                    "an upper voice out of register at {}: {slot:?}",
                    c.start
                );
            }
        }
    }

    /// A song's bass line and lead together: the chord sits between them, under the lead.
    #[test]
    fn under_a_lead_over_a_bass_line_the_chord_sits_between() {
        let mut m: Vec<MelodyNote> = (0..4).map(|b| n(b as f64 * 4.0, 4.0, [36u8, 41, 43, 36][b])).collect();
        m.extend((0..4).map(|b| n(b as f64 * 4.0, 4.0, [72u8, 72, 74, 72][b])));
        m.sort_by(|a, b| a.start.total_cmp(&b.start));
        for alt in &basic(&m).alternatives {
            for c in &alt.chords {
                let slot: Vec<u8> = alt.notes.iter().filter(|x| (x.step - c.start * 4.0).abs() < 1e-6).map(|x| x.key).collect();
                assert!(slot.len() >= 3, "slot {} lost its chord: {slot:?}", c.start);
                let lead = m
                    .iter()
                    .filter(|x| x.key >= TUNE_FLOOR && x.start < c.start + c.len && c.start < x.start + x.len)
                    .map(|x| x.key)
                    .min()
                    .unwrap();
                assert!(slot.iter().skip(1).all(|&k| k > 43 && k < lead), "uppers not between bass line and lead at {}: {slot:?}", c.start);
            }
        }
    }

    /// A long melody still gets the full set of alternatives, each a real choice.
    #[test]
    fn a_long_melody_gets_three_distinct_alternatives() {
        let tune = [60u8, 64, 67, 65, 64, 62, 60, 59, 60, 62, 64, 65, 67, 69, 67, 64];
        let m: Vec<MelodyNote> = (0..64).map(|b| n(b as f64 * 4.0, 4.0, tune[b % tune.len()])).collect();
        for style in [HarmonyStyle::Basic, HarmonyStyle::Emotional, HarmonyStyle::Jazz] {
            let p = plan(&m, (0, false), &MAJOR_OFFSETS, style, 2, 4.0).unwrap();
            assert_eq!(p.alternatives.len(), ALTERNATIVES, "{style:?}");
            for (i, a) in p.alternatives.iter().enumerate() {
                for b in &p.alternatives[..i] {
                    let diff = a.chords.iter().zip(&b.chords).filter(|(x, y)| x.name != y.name).count();
                    assert!(diff >= MIN_ALTERNATIVE_DIFF, "{style:?}: alternative {i} differs in {diff} slot(s)");
                }
            }
        }
    }
}
