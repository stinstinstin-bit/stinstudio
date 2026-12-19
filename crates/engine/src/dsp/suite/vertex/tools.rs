//! Vertex's patch tools, all off the audio thread: **Explain** (a plain-words line for every
//! modulation route), **Breed** (a child of two patches) and **Mutate** (a patch nudged by an
//! amount), each with section locks and an undo history.
//!
//! Breed and Mutate work on the patch's sections (the face, each envelope, LFO, oscillator,
//! filter, the buses, …): a locked section never changes. They are deterministic for a seed,
//! keep every row inside its range, and never touch the rows that would break a patch's use
//! rather than its sound (engine, quality, polyphony, trim, key and scale, tuning, layers, the
//! sequencer lanes and patterns). The result goes to the engine like any value set.

use std::ops::Range;
use std::sync::OnceLock;

use super::super::kit;
use super::params::{self as pr, dst, src, COUNT};

// ------------------------------------------------------------------ sections

/// One lockable part of the patch.
#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub rows: Vec<Range<usize>>,
    /// Breed and Mutate may change it (false: always kept as it is).
    pub sound: bool,
}

/// The patch's sections, in table order (a section is a list of row ranges, often just one).
#[allow(clippy::single_range_in_vec_init)]
pub fn sections() -> &'static [Section] {
    static S: OnceLock<Vec<Section>> = OnceLock::new();
    S.get_or_init(|| {
        let mut v = vec![];
        let mut add = |name: String, rows: Vec<Range<usize>>, sound: bool| v.push(Section { name, rows, sound });
        add("Face".into(), vec![pr::FACE..pr::FACE + 8], true);
        add(
            "Voicing and glide".into(),
            vec![
                pr::GLOBAL + pr::g::VOICING..pr::GLOBAL + pr::g::VOICING + 1,
                pr::GLOBAL + pr::g::GLIDE..pr::GLOBAL + pr::g::BEND_DOWN + 1,
            ],
            true,
        );
        add(
            "Velocity, drift and filter routing".into(),
            vec![
                pr::GLOBAL + pr::g::VEL_AMT..pr::GLOBAL + pr::g::VEL_CURVE + 1,
                pr::GLOBAL + pr::g::DRIFT..pr::GLOBAL + pr::g::DRIFT + 1,
                pr::GLOBAL + pr::g::FROUTE..pr::GLOBAL + pr::g::PAN + 1,
            ],
            true,
        );
        add("Macros 9–16".into(), vec![pr::GLOBAL + pr::g::MACRO9..pr::GLOBAL + pr::g::LEN], true);
        add("Amp envelope".into(), vec![pr::env(0)..pr::env(1)], true);
        for i in 1..=pr::N_ENV {
            add(format!("Envelope {i}"), vec![pr::env(i)..pr::env(i + 1)], true);
        }
        for i in 0..pr::N_LFO {
            add(format!("LFO {}", i + 1), vec![pr::lfo(i)..pr::lfo(i + 1)], true);
        }
        for i in 0..pr::N_OSC {
            add(format!("Oscillator {}", (b'A' + i as u8) as char), vec![pr::osc(i)..pr::osc(i + 1), pr::osc2(i)..pr::osc2(i + 1)], true);
        }
        add("Sub".into(), vec![pr::SUB..pr::SUB + pr::s::LEN], true);
        add("Noise".into(), vec![pr::NOISE..pr::NOISE + pr::n::LEN], true);
        for i in 0..pr::N_FILT {
            add(format!("Filter {}", i + 1), vec![pr::filt(i)..pr::filt(i + 1), pr::filt2(i)..pr::filt2(i + 1)], true);
        }
        add("Main bus".into(), vec![pr::BUS..pr::BUS + pr::b::LEN], true);
        add("Arp".into(), vec![pr::ARP..pr::ARP + pr::a::LEN], true);
        add("Matrix".into(), vec![pr::MATRIX..pr::MATRIX + pr::N_SLOTS * pr::m::LEN], true);
        add("Acid voice and voice split".into(), vec![pr::VOICE2..pr::VOICE2 + pr::v2::NOTE_MODE], true);
        add("Buses A and B".into(), vec![pr::BUSES..pr::BUSES + pr::N_BUSES * pr::bx::LEN], true);
        // kept as they are: the patch's use rather than its sound
        add(
            "Engine, quality, polyphony and trim".into(),
            vec![
                pr::GLOBAL + pr::g::ENGINE..pr::GLOBAL + pr::g::ENGINE + 1,
                pr::GLOBAL + pr::g::POLY..pr::GLOBAL + pr::g::POLY + 1,
                pr::GLOBAL + pr::g::QUALITY..pr::GLOBAL + pr::g::TRIM + 1,
                pr::GLOBAL + pr::g::STEAL..pr::GLOBAL + pr::g::STEAL + 1,
                pr::GLOBAL + pr::g::TRANSPOSE..pr::GLOBAL + pr::g::TUNE + 1,
            ],
            false,
        );
        add(
            "Note module, key and sequences".into(),
            vec![
                pr::VOICE2 + pr::v2::NOTE_MODE..pr::VOICE2 + pr::v2::LEN,
                pr::ACIDSEQ..pr::GESTURE + pr::gs::LEN,
                pr::CLIPS..pr::CLIPS + pr::cl::LEN,
            ],
            false,
        );
        add("MPE, tuning, layers and input".into(), vec![pr::M3..COUNT], false);
        v
    })
}

/// Which section row `i` is in.
pub fn section_of(i: usize) -> Option<usize> {
    sections().iter().position(|s| s.rows.iter().any(|r| r.contains(&i)))
}

// ------------------------------------------------------------------ randomness

#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// 0..1
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// About normal, −3..3.
    fn g(&mut self) -> f32 {
        (0..6).map(|_| self.f()).sum::<f32>() - 3.0
    }
}

fn locked(locks: &[bool], sec: usize) -> bool {
    locks.get(sec).copied().unwrap_or(false) || !sections()[sec].sound
}

/// Breed: a child of patches `a` and `b`. Each unlocked section comes whole from one parent
/// (`b` with chance `toward_b`), or, one time in four, as a blend of both (continuous rows
/// between the two, picks from either). Locked sections and the kept ones are `a`'s.
pub fn breed(a: &[f32], b: &[f32], toward_b: f32, seed: u64, locks: &[bool]) -> Vec<f32> {
    let defs = pr::params();
    let mut out = a[..COUNT].to_vec();
    let mut rng = Rng::new(seed);
    for (si, s) in sections().iter().enumerate() {
        let roll = rng.f();
        let blend = rng.f() < 0.25;
        let t = rng.f();
        if locked(locks, si) {
            continue;
        }
        for i in s.rows.iter().cloned().flatten() {
            let d = &defs[i];
            out[i] = if a[i] == b[i] {
                a[i]
            } else if blend {
                if d.options.is_some() {
                    if rng.f() < toward_b {
                        b[i]
                    } else {
                        a[i]
                    }
                } else if d.log && a[i] > 0.0 && b[i] > 0.0 {
                    (a[i].ln() + (b[i].ln() - a[i].ln()) * t).exp()
                } else {
                    a[i] + (b[i] - a[i]) * t
                }
            } else if roll < toward_b {
                b[i]
            } else {
                a[i]
            };
        }
    }
    // the child plays at the parents' level
    let trim = pr::GLOBAL + pr::g::TRIM;
    out[trim] = 0.5 * (a[trim] + b[trim]);
    kit::sanitize(defs, &mut out);
    out
}

/// Mutate: `v` nudged by `amount` (0..1). Continuous rows move by up to about a quarter of
/// their range at full amount (log rows in the log domain); picks change one time in
/// `amount × 8` among the sound-shaping picks; matrix rows only change the amounts of routes
/// already wired. Locked and kept sections stay.
pub fn mutate(v: &[f32], amount: f32, seed: u64, locks: &[bool]) -> Vec<f32> {
    let defs = pr::params();
    let amount = amount.clamp(0.0, 1.0);
    let mut out = v[..COUNT].to_vec();
    let mut rng = Rng::new(seed ^ 0xD1CE);
    for (si, s) in sections().iter().enumerate() {
        if locked(locks, si) {
            continue;
        }
        for i in s.rows.iter().cloned().flatten() {
            let d = &defs[i];
            let (g, f) = (rng.g(), rng.f());
            if (pr::MATRIX..pr::MATRIX + pr::N_SLOTS * pr::m::LEN).contains(&i) {
                let slot = pr::MATRIX + (i - pr::MATRIX) / pr::m::LEN * pr::m::LEN;
                let live = v[slot + pr::m::SRC] != 0.0 && v[slot + pr::m::DST] != 0.0;
                if live && i == slot + pr::m::AMT {
                    out[i] = v[i] + g * amount * 20.0;
                }
                continue;
            }
            if let Some(o) = d.options {
                if f < amount / 8.0 {
                    out[i] = (rng.next() % o.len() as u64) as f32;
                }
            } else if d.log && v[i] > 0.0 && d.min > 0.0 {
                let span = (d.max / d.min).ln() as f32;
                out[i] = (v[i].ln() + g * amount * 0.08 * span).exp();
            } else {
                out[i] = v[i] + g * amount * 0.08 * (d.max - d.min) as f32;
            }
        }
    }
    kit::sanitize(defs, &mut out);
    out
}

/// Undo for Breed, Mutate and the Acid module's Roll: every roll pushes the patch it replaced.
#[derive(Clone, Debug, Default)]
pub struct Undo {
    stack: Vec<Vec<f32>>,
}

impl Undo {
    /// At most this many steps are kept.
    pub const DEPTH: usize = 64;

    pub fn push(&mut self, before: &[f32]) {
        if self.stack.len() == Self::DEPTH {
            self.stack.remove(0);
        }
        self.stack.push(before.to_vec());
    }

    pub fn undo(&mut self) -> Option<Vec<f32>> {
        self.stack.pop()
    }

    pub fn len(&self) -> usize {
        self.stack.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }
}

// ------------------------------------------------------------------ Explain

fn macro_name(v: &[f32], names: Option<&[&str; 8]>, k: usize) -> String {
    let _ = v;
    match names {
        Some(n) if k < 8 => format!("Macro {} ({})", k + 1, n[k]),
        _ => format!("Macro {}", k + 1),
    }
}

/// A source in words, with what shapes it (an LFO's shape and rate, an envelope's times).
fn source_words(v: &[f32], s: usize, names: Option<&[&str; 8]>) -> String {
    let sn = pr::src_names();
    if (src::LFO1..src::LFO1 + pr::N_LFO).contains(&s) {
        let b = pr::lfo(s - src::LFO1);
        let shape = pr::params()[b + pr::l::SHAPE].options.map_or("?", |o| o[(v[b + pr::l::SHAPE] as usize).min(o.len() - 1)]);
        let sync = v[b + pr::l::SYNC] as usize;
        let rate = if sync == 0 {
            let s = format!("{:.2}", v[b + pr::l::RATE]);
            format!("{} Hz", s.trim_end_matches('0').trim_end_matches('.'))
        } else {
            pr::LFO_SYNCS[sync.min(pr::LFO_SYNCS.len() - 1)].to_string()
        };
        let mode = ["for all notes", "per voice", "from each note", "once per note"][(v[b + pr::l::MODE] as usize).min(3)];
        return format!("{} ({}, {}, {})", sn[s], shape.to_lowercase(), rate, mode);
    }
    if s == src::AMP_ENV || (src::ENV1..src::ENV1 + pr::N_ENV).contains(&s) {
        let b = if s == src::AMP_ENV { pr::env(0) } else { pr::env(s - src::ENV1 + 1) };
        let ms = |x: f32| if x >= 1000.0 { format!("{:.1} s", x / 1000.0) } else { format!("{x:.0} ms") };
        return format!(
            "{} (attack {}, decay {}, sustain {:.0} %)",
            sn[s],
            ms(v[b + pr::e::ATTACK]),
            ms(v[b + pr::e::DECAY]),
            v[b + pr::e::SUSTAIN]
        );
    }
    if (src::MACRO1..src::MACRO1 + pr::N_MACRO).contains(&s) {
        return macro_name(v, names, s - src::MACRO1);
    }
    sn[s].to_string()
}

/// How far a full route moves destination `d`, in words.
fn reach(d: usize, amt: f32) -> String {
    let x = (amt * pr::dst_scale(d)).abs();
    let pitchy = d == dst::PITCH || ((dst::OSC..dst::BUSA_SEND).contains(&d) && (d - dst::OSC) % dst::O_LEN == dst::O_PITCH);
    let finey = d == dst::FINE || ((dst::OSC..dst::BUSA_SEND).contains(&d) && (d - dst::OSC) % dst::O_LEN == dst::O_FINE);
    let octy = (dst::F1..dst::F1 + 2 * dst::F_LEN).contains(&d) && (d - dst::F1) % dst::F_LEN == dst::FCUT
        || (dst::LFO_RATE..dst::LFO_RATE + pr::N_LFO).contains(&d);
    let detune = (dst::OSC..dst::BUSA_SEND).contains(&d) && (d - dst::OSC) % dst::O_LEN == dst::O_DETUNE;
    let sync = (dst::OSC..dst::BUSA_SEND).contains(&d) && (d - dst::OSC) % dst::O_LEN == dst::O_SYNC;
    if pitchy {
        format!("{} semitone{}", trim_num(x), if (x - 1.0).abs() < 1e-3 { "" } else { "s" })
    } else if finey {
        format!("{} cents", trim_num(x * 100.0))
    } else if octy {
        format!("{} octave{}", trim_num(x), if (x - 1.0).abs() < 1e-3 { "" } else { "s" })
    } else if detune {
        format!("{} cents", trim_num(x))
    } else if sync {
        format!("{} times the pitch", trim_num(x))
    } else {
        format!("{} %", trim_num(x * 100.0))
    }
}

fn trim_num(x: f32) -> String {
    let s = format!("{x:.1}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Explain: one plain-words line for matrix slot `slot` of patch `v`, or `None` when the slot
/// does nothing. `names`: the preset's names for the face controls (Macros 1–8).
pub fn explain_slot(v: &[f32], slot: usize, names: Option<&[&str; 8]>) -> Option<String> {
    let b = pr::slot(slot);
    let (s, aux, d, amt, pol) = (
        v[b + pr::m::SRC] as usize,
        v[b + pr::m::AUX] as usize,
        v[b + pr::m::DST] as usize,
        v[b + pr::m::AMT] * 0.01,
        v[b + pr::m::POL] as usize,
    );
    if s == 0 || d == 0 || amt == 0.0 || s >= src::COUNT || d >= dst::COUNT {
        return None;
    }
    let bipolar = match pol {
        1 => true,
        2 => false,
        _ => pr::src_bipolar(s),
    };
    let what = pr::dst_names()[d];
    let how = if bipolar {
        format!("moves {what} up and down by up to {}", reach(d, amt))
    } else if amt > 0.0 {
        format!("raises {what} by up to {}", reach(d, amt))
    } else {
        format!("lowers {what} by up to {}", reach(d, amt))
    };
    let when = match s {
        x if x == src::VELOCITY => " the harder a note is played",
        x if x == src::NOTE => " the higher the note",
        x if x == src::PRESSURE => " the harder a held key is pressed",
        x if x == src::AFTERTOUCH => " the harder the keys are pressed",
        x if x == src::RANDOM => ", a different amount for each note",
        x if x == src::ALTERNATE => " on every other note",
        x if (src::MACRO1..src::MACRO1 + pr::N_MACRO).contains(&x) => " as the control turns up",
        _ => "",
    };
    let scaled = if aux != 0 && aux < src::COUNT { format!(", scaled by {}", source_words(v, aux, names)) } else { String::new() };
    Some(format!("{} {how}{when}{scaled}.", source_words(v, s, names)))
}

/// Explain every route that does something, in slot order (slot number, line).
pub fn explain(v: &[f32], names: Option<&[&str; 8]>) -> Vec<(usize, String)> {
    (0..pr::N_SLOTS).filter_map(|i| explain_slot(v, i, names).map(|t| (i, t))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Vec<f32> {
        let mut v = vec![0f32; COUNT];
        kit::defaults_into(pr::params(), &mut v);
        v
    }

    #[test]
    fn sections_cover_the_table_once() {
        let mut seen = vec![0u8; COUNT];
        for s in sections() {
            for i in s.rows.iter().cloned().flatten() {
                seen[i] += 1;
            }
        }
        // the rows no section names are the matrix-free leftovers that Breed never touches
        let twice: Vec<_> = (0..COUNT).filter(|&i| seen[i] > 1).map(|i| pr::params()[i].id).collect();
        assert!(twice.is_empty(), "{twice:?}");
        let none: Vec<_> = (0..COUNT).filter(|&i| seen[i] == 0).map(|i| pr::params()[i].id).collect();
        assert!(none.len() < 8, "{none:?}");
    }

    #[test]
    fn explain_reads_the_init_routes_in_plain_words() {
        let mut v = defaults();
        let names = ["Position", "Warp", "Cutoff", "Resonance", "Motion", "Spread", "Dirt", "Space"];
        let lines = explain(&v, Some(&names));
        assert_eq!(lines.len(), 10, "{lines:#?}");
        assert!(
            lines[4].1.starts_with("LFO 1 (sine, 2 Hz, from each note) moves Filter 1 cutoff up and down by up to 3 octaves"),
            "{}",
            lines[4].1
        );
        assert!(lines[4].1.ends_with("scaled by Macro 5 (Motion)."), "{}", lines[4].1);
        v[pr::slot(20) + pr::m::SRC] = src::VELOCITY as f32;
        v[pr::slot(20) + pr::m::DST] = dst::PITCH as f32;
        v[pr::slot(20) + pr::m::AMT] = -25.0;
        assert_eq!(explain_slot(&v, 20, None).unwrap(), "Velocity lowers Pitch by up to 12 semitones the harder a note is played.");
        v[pr::slot(21) + pr::m::SRC] = src::ENV1 as f32;
        v[pr::slot(21) + pr::m::DST] = dst::osc(0, dst::O_DETUNE) as f32;
        v[pr::slot(21) + pr::m::AMT] = 30.0;
        assert_eq!(
            explain_slot(&v, 21, None).unwrap(),
            "Env 1 (attack 2 ms, decay 400 ms, sustain 0 %) raises Osc A detune by up to 30 cents."
        );
        assert!(explain_slot(&v, 60, None).is_none());
    }

    #[test]
    fn breed_and_mutate_are_deterministic_bounded_and_respect_locks() {
        let defs = pr::params();
        let a = defaults();
        let mut b = defaults();
        let p = super::super::presets::find("Reese Rattle").unwrap();
        kit::preset_values(defs, &p.preset, &mut b).unwrap();
        let osc_a = sections().iter().position(|s| s.name == "Oscillator A").unwrap();
        let mut locks = vec![false; sections().len()];
        locks[osc_a] = true;
        for seed in 0..50 {
            let c = breed(&a, &b, 0.5, seed, &locks);
            assert_eq!(c, breed(&a, &b, 0.5, seed, &locks));
            for (i, d) in defs.iter().enumerate() {
                assert!(c[i] as f64 >= d.min - 1e-4 && c[i] as f64 <= d.max + 1e-4, "{}", d.id);
                let lo = a[i].min(b[i]);
                let hi = a[i].max(b[i]);
                if i != pr::GLOBAL + pr::g::TRIM {
                    assert!(
                        c[i] >= lo - 1e-4 * (1.0 + lo.abs()) && c[i] <= hi + 1e-4 * (1.0 + hi.abs()),
                        "{} {} not between {} and {}",
                        d.id,
                        c[i],
                        a[i],
                        b[i]
                    );
                }
            }
            for r in &sections()[osc_a].rows {
                assert_eq!(&c[r.clone()], &a[r.clone()]);
            }
            let m = mutate(&b, 0.6, seed, &locks);
            assert_eq!(m, mutate(&b, 0.6, seed, &locks));
            for (i, d) in defs.iter().enumerate() {
                assert!(m[i] as f64 >= d.min - 1e-4 && m[i] as f64 <= d.max + 1e-4, "{}", d.id);
            }
            for r in &sections()[osc_a].rows {
                assert_eq!(&m[r.clone()], &b[r.clone()]);
            }
            // kept rows never move
            for k in [pr::GLOBAL + pr::g::ENGINE, pr::GLOBAL + pr::g::TRIM, pr::VOICE2 + pr::v2::KEY_ROOT, pr::M3 + pr::m3::LAYER_MODE] {
                assert_eq!(m[k], b[k]);
            }
        }
        assert_ne!(mutate(&b, 0.6, 1, &locks), mutate(&b, 0.6, 2, &locks));
        let mut u = Undo::default();
        u.push(&a);
        u.push(&b);
        assert_eq!(u.undo().unwrap(), b);
        assert_eq!(u.undo().unwrap(), a);
        assert!(u.undo().is_none());
    }
}
