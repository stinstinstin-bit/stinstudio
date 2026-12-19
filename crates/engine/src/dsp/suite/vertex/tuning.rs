//! Vertex's tuning: microtuning files and the key-tuning helper.
//!
//! A [`TuningTable`] holds, for each of the 128 MIDI keys, its offset from equal temperament in
//! cents. Vertex adds it to the note's own fine pitch when a voice starts (so glides, slides
//! and the Acid voice move between tuned pitches). Equal temperament is all zeros and leaves
//! the sound bit for bit as before.
//!
//! - **Files** (off the audio thread): Scala `.scl` scales with an optional `.kbm` keyboard
//!   mapping ([`parse_scl`], [`parse_kbm`], [`TuningTable::from_scala`]) and AnaMark `.tun`
//!   files ([`parse_tun`]). The table reaches the engine as a box through
//!   [`super::Vertex::swap_data`] ("Loaded table" on the Tuning row).
//! - **Key-tuning helper** ([`key_table`]): just intonation, Pythagorean, quarter-comma
//!   meantone, Werckmeister III and a 7-limit (septimal) scale, built on the song key (the
//!   `key_root` row), so the tonic stays at its equal-tempered pitch and the scale's intervals
//!   are pure above it. Built without allocation (the audio thread rebuilds it when the key or
//!   the Tuning row changes).

/// Offsets from equal temperament, in cents, for MIDI keys 0–127.
#[derive(Clone, Debug, PartialEq)]
pub struct TuningTable {
    pub cents: [f32; 128],
}

impl Default for TuningTable {
    fn default() -> Self {
        TuningTable { cents: [0.0; 128] }
    }
}

/// A Scala scale: the steps above the root in cents, the last one being the period (usually
/// 1200, the octave).
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub steps: Vec<f64>,
}

/// A Scala keyboard mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyMap {
    /// Keys per repeat of the mapping (0 = one key per scale step, linear).
    pub size: usize,
    pub first: u8,
    pub last: u8,
    /// The key where scale degree 0 sits.
    pub middle: u8,
    /// The key tuned to `ref_hz`.
    pub ref_key: u8,
    pub ref_hz: f64,
    /// The scale degree the mapping repeats at (its "formal octave").
    pub octave_degree: usize,
    /// Scale degree per key of the repeat (`None`: the key is not mapped and stays silent in
    /// other synths; here it keeps its equal-tempered pitch).
    pub map: Vec<Option<usize>>,
}

impl Default for KeyMap {
    /// The standard mapping: every key one step, middle C (60) the root, A4 = 440 Hz.
    fn default() -> Self {
        KeyMap { size: 0, first: 0, last: 127, middle: 60, ref_key: 69, ref_hz: 440.0, octave_degree: 0, map: Vec::new() }
    }
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|l| !l.starts_with('!') && !l.is_empty())
}

/// One Scala pitch line: cents if it holds a dot, else a ratio (`3/2` or a whole number).
fn pitch(s: &str) -> Result<f64, String> {
    let tok = s.split_whitespace().next().ok_or("empty pitch")?;
    if tok.contains('.') {
        let c: f64 = tok.parse().map_err(|_| format!("bad cents value {tok}"))?;
        return if c.is_finite() { Ok(c) } else { Err(format!("bad cents value {tok}")) };
    }
    let (n, d) = match tok.split_once('/') {
        Some((n, d)) => (n, d),
        None => (tok, "1"),
    };
    let n: f64 = n.parse().map_err(|_| format!("bad ratio {tok}"))?;
    let d: f64 = d.parse().map_err(|_| format!("bad ratio {tok}"))?;
    if n <= 0.0 || d <= 0.0 {
        return Err(format!("bad ratio {tok}"));
    }
    Ok(1200.0 * (n / d).log2())
}

/// Parses a Scala `.scl` file (description line, note count, then one pitch per line).
pub fn parse_scl(text: &str) -> Result<Scale, String> {
    // the description may be empty, so take raw lines up to the count
    let mut it = text.lines().map(str::trim).filter(|l| !l.starts_with('!'));
    let _description = it.next().ok_or("empty file")?;
    let count: usize = it
        .by_ref()
        .find(|l| !l.is_empty())
        .ok_or("no note count")?
        .split_whitespace()
        .next()
        .ok_or("no note count")?
        .parse()
        .map_err(|_| "bad note count")?;
    if count == 0 || count > 1024 {
        return Err(format!("note count {count} out of range"));
    }
    let steps = it.filter(|l| !l.is_empty()).take(count).map(pitch).collect::<Result<Vec<_>, _>>()?;
    if steps.len() != count {
        return Err(format!("expected {count} notes, found {}", steps.len()));
    }
    if steps[count - 1] <= 0.0 {
        return Err("the period must be above the root".into());
    }
    Ok(Scale { steps })
}

/// Parses a Scala `.kbm` keyboard mapping.
pub fn parse_kbm(text: &str) -> Result<KeyMap, String> {
    let mut it = lines(text);
    let mut num = |what: &str| -> Result<f64, String> {
        let l = it.next().ok_or(format!("missing {what}"))?;
        l.split_whitespace().next().unwrap_or("").parse::<f64>().map_err(|_| format!("bad {what}"))
    };
    let size = num("map size")? as usize;
    let key = |v: f64| -> Result<u8, String> {
        if (0.0..=127.0).contains(&v) {
            Ok(v as u8)
        } else {
            Err(format!("key {v} out of range"))
        }
    };
    let first = key(num("first key")?)?;
    let last = key(num("last key")?)?;
    let middle = key(num("middle key")?)?;
    let ref_key = key(num("reference key")?)?;
    let ref_hz = num("reference frequency")?;
    if !(ref_hz > 0.0 && ref_hz.is_finite()) {
        return Err("bad reference frequency".into());
    }
    let octave_degree = num("octave degree")? as usize;
    if size > 1024 {
        return Err("map too large".into());
    }
    let mut map = Vec::with_capacity(size);
    for _ in 0..size {
        match it.next() {
            Some(l) if l.starts_with('x') || l.starts_with('X') => map.push(None),
            Some(l) => map.push(Some(l.split_whitespace().next().unwrap_or("").parse::<usize>().map_err(|_| format!("bad mapping {l}"))?)),
            // a short mapping leaves the rest unmapped (as Scala does)
            None => map.push(None),
        }
    }
    Ok(KeyMap { size, first, last, middle, ref_key, ref_hz, octave_degree, map })
}

impl TuningTable {
    /// A Scala scale on a keyboard mapping (Scala's own rules: the mapping picks a scale degree
    /// per key, whole periods stack above and below the middle key, and the reference key
    /// sounds at the reference frequency).
    pub fn from_scala(scale: &Scale, km: &KeyMap) -> Self {
        let n = scale.steps.len() as i64;
        let period = scale.steps[(n - 1) as usize];
        let deg_cents = |d: i64| -> f64 {
            let oct = d.div_euclid(n);
            let r = d.rem_euclid(n);
            oct as f64 * period + if r == 0 { 0.0 } else { scale.steps[(r - 1) as usize] }
        };
        // the scale degree of `key` (None when unmapped)
        let degree = |key: i64| -> Option<i64> {
            let rel = key - km.middle as i64;
            if km.size == 0 {
                return Some(rel);
            }
            let size = km.size as i64;
            let rep = rel.div_euclid(size);
            let idx = rel.rem_euclid(size) as usize;
            let oct_deg = if km.octave_degree == 0 { n } else { km.octave_degree as i64 };
            km.map[idx].map(|d| d as i64 + rep * oct_deg)
        };
        let ref_cents = degree(km.ref_key as i64).map_or(0.0, deg_cents);
        let mut t = TuningTable::default();
        for key in 0..128i64 {
            if key < km.first as i64 || key > km.last as i64 {
                continue;
            }
            let Some(d) = degree(key) else { continue };
            let hz = km.ref_hz * 2f64.powf((deg_cents(d) - ref_cents) / 1200.0);
            let et = 440.0 * 2f64.powf((key as f64 - 69.0) / 12.0);
            t.cents[key as usize] = (1200.0 * (hz / et).log2()).clamp(-4800.0, 4800.0) as f32;
        }
        t
    }
}

/// Parses an AnaMark `.tun` file: `note N = cents` lines (in `[Exact Tuning]` or the older
/// `[Tuning]` section), each the key's absolute pitch in cents above 8.1757989 Hz (MIDI key 0
/// in equal temperament). Keys a file leaves out stay equal-tempered.
pub fn parse_tun(text: &str) -> Result<TuningTable, String> {
    let mut t = TuningTable::default();
    let mut any = false;
    let mut section = String::new();
    for l in text.lines().map(str::trim) {
        if l.starts_with(';') || l.is_empty() {
            continue;
        }
        if l.starts_with('[') {
            section = l.to_ascii_lowercase();
            continue;
        }
        if section != "[exact tuning]" && section != "[tuning]" {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        let k = k.trim().to_ascii_lowercase();
        let Some(n) = k.strip_prefix("note") else { continue };
        let n: usize = n.trim().parse().map_err(|_| format!("bad key in {l}"))?;
        let c: f64 = v.trim().parse().map_err(|_| format!("bad cents in {l}"))?;
        if n > 127 || !c.is_finite() {
            return Err(format!("out of range: {l}"));
        }
        t.cents[n] = (c - 100.0 * n as f64).clamp(-4800.0, 4800.0) as f32;
        any = true;
    }
    if any {
        Ok(t)
    } else {
        Err("no tuning lines".into())
    }
}

/// The key-tuning helper's temperaments (the Tuning row's choices after "Loaded table").
pub mod temperament {
    pub const JUST: u8 = 2;
    pub const PYTHAGOREAN: u8 = 3;
    pub const MEANTONE: u8 = 4;
    pub const WERCKMEISTER: u8 = 5;
    pub const SEPTIMAL: u8 = 6;
}

/// Cents of each pitch class above the tonic.
fn class_cents(kind: u8) -> [f64; 12] {
    match kind {
        // 5-limit just intonation
        temperament::JUST => [0.0, 111.73, 203.91, 315.64, 386.31, 498.04, 590.22, 701.96, 813.69, 884.36, 1017.6, 1088.27],
        // fifths of 3/2 from the tonic (Eb..G#)
        temperament::PYTHAGOREAN => [0.0, 90.22, 203.91, 294.13, 407.82, 498.04, 611.73, 701.96, 792.18, 905.87, 996.09, 1109.78],
        // quarter-comma meantone (pure major thirds)
        temperament::MEANTONE => [0.0, 76.05, 193.16, 310.26, 386.31, 503.42, 579.47, 696.58, 772.63, 889.74, 1006.84, 1082.89],
        temperament::WERCKMEISTER => [0.0, 90.22, 192.18, 294.13, 390.22, 498.04, 588.27, 696.09, 792.18, 888.27, 996.09, 1092.18],
        // 7-limit: 1, 15/14, 8/7, 6/5, 5/4, 4/3, 7/5, 3/2, 8/5, 5/3, 7/4, 15/8
        temperament::SEPTIMAL => [0.0, 119.44, 231.17, 315.64, 386.31, 498.04, 582.51, 701.96, 813.69, 884.36, 968.83, 1088.27],
        _ => [0.0, 100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0, 800.0, 900.0, 1000.0, 1100.0],
    }
}

/// The key-tuning helper: `kind` (a [`temperament`]) built on tonic `root` (0 = C): every
/// key's offset from equal temperament, the tonic itself at 0. No allocation.
pub fn key_table(root: u8, kind: u8, out: &mut [f32; 128]) {
    let c = class_cents(kind);
    for (k, o) in out.iter_mut().enumerate() {
        let pc = (k as i64 - root as i64).rem_euclid(12) as usize;
        *o = (c[pc] - 100.0 * pc as f64) as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_twelve_tone_scala_file_is_equal_temperament() {
        let scl = "! 12tet.scl\n12-tone equal\n 12\n!\n100.0\n200.\n300.0\n400.0\n500.0\n600.0\n700.0\n800.0\n900.0\n1000.0\n1100.0\n2/1\n";
        let s = parse_scl(scl).unwrap();
        let t = TuningTable::from_scala(&s, &KeyMap::default());
        assert!(t.cents.iter().all(|c| c.abs() < 1e-3), "{:?}", &t.cents[..20]);
    }

    #[test]
    fn a_just_scale_and_mapping_tune_the_keys() {
        let scl = "just\n7\n9/8\n5/4\n4/3\n3/2\n5/3\n15/8\n2/1\n";
        let kbm = "! white keys\n12\n0\n127\n60\n69\n440.0\n7\n0\nx\n1\nx\n2\n3\nx\n4\nx\n5\nx\n6\n";
        let t = TuningTable::from_scala(&parse_scl(scl).unwrap(), &parse_kbm(kbm).unwrap());
        // A (69) is the reference: 440 Hz exactly
        assert!(t.cents[69].abs() < 1e-3);
        // E above it is a pure 5/4 over C, so C sits where A/(5/3) puts it
        let c = 1200.0 * (440.0f64 / (5.0 / 3.0) / 261.625_565).log2();
        assert!((t.cents[60] as f64 - c).abs() < 0.01, "{} vs {c}", t.cents[60]);
        assert!((t.cents[64] - t.cents[60] - (386.31 - 400.0)).abs() < 0.02);
        // black keys are unmapped: they stay equal-tempered
        assert_eq!(t.cents[61], 0.0);
        // an octave up repeats
        assert!((t.cents[72] - t.cents[60]).abs() < 1e-3);
    }

    #[test]
    fn tun_files_and_bad_files() {
        let tun = "; test\n[Exact Tuning]\nnote 60 = 6014.0\nnote 61 = 6090.0\n";
        let t = parse_tun(tun).unwrap();
        assert!((t.cents[60] - 14.0).abs() < 1e-4 && (t.cents[61] + 10.0).abs() < 1e-4 && t.cents[62] == 0.0);
        assert!(parse_tun("[Exact Tuning]\nnote 200 = 1\n").is_err());
        assert!(parse_scl("x\n0\n").is_err());
        assert!(parse_scl("x\n2\n100.0\n").is_err());
        assert!(parse_scl("x\n1\n-3/2\n").is_err());
        assert!(parse_kbm("12\n0\n127\n60\n69\n-1\n12\n").is_err());
    }

    #[test]
    fn the_key_helper_keeps_the_tonic_and_makes_pure_intervals() {
        let mut t = [0f32; 128];
        key_table(9, temperament::JUST, &mut t); // A
        assert_eq!(t[69], 0.0);
        assert!((t[69 + 7] - 1.955).abs() < 0.01, "fifth {}", t[76]);
        assert!((t[69 + 4] + 13.686).abs() < 0.01, "third {}", t[73]);
        assert!((t[57] - t[69]).abs() < 1e-6);
    }
}
