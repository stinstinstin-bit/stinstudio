//! Keystone's music theory: scales, scale degrees, in-key chords, voicings and voice leading,
//! key-change helpers and the plain-words "why" lines. Everything here is pure and allocation
//! free (fixed arrays), so the audio thread can call it at note-on time.

/// Scale names, in the order of the `scale` row.
pub const SCALE_NAMES: [&str; 16] = [
    "Major",
    "Minor",
    "Dorian",
    "Phrygian",
    "Lydian",
    "Mixolydian",
    "Locrian",
    "Harmonic minor",
    "Melodic minor",
    "Major pentatonic",
    "Minor pentatonic",
    "Blues",
    "Phrygian dominant",
    "Whole tone",
    "Diminished",
    "Chromatic",
];

pub const MAJ: usize = 0;
pub const MIN: usize = 1;
pub const DOR: usize = 2;
pub const PHR: usize = 3;
pub const LYD: usize = 4;
pub const MIX: usize = 5;
pub const LOC: usize = 6;
pub const HMIN: usize = 7;
pub const MMIN: usize = 8;
pub const MPENT: usize = 9;
pub const NPENT: usize = 10;
pub const BLUES: usize = 11;
pub const PDOM: usize = 12;
pub const WHOLE: usize = 13;
pub const DIM: usize = 14;
pub const CHROM: usize = 15;

/// Semitone offsets of each scale (unused slots 0), and how many it has.
const OFFS: [([u8; 12], u8); 16] = [
    ([0, 2, 4, 5, 7, 9, 11, 0, 0, 0, 0, 0], 7),
    ([0, 2, 3, 5, 7, 8, 10, 0, 0, 0, 0, 0], 7),
    ([0, 2, 3, 5, 7, 9, 10, 0, 0, 0, 0, 0], 7),
    ([0, 1, 3, 5, 7, 8, 10, 0, 0, 0, 0, 0], 7),
    ([0, 2, 4, 6, 7, 9, 11, 0, 0, 0, 0, 0], 7),
    ([0, 2, 4, 5, 7, 9, 10, 0, 0, 0, 0, 0], 7),
    ([0, 1, 3, 5, 6, 8, 10, 0, 0, 0, 0, 0], 7),
    ([0, 2, 3, 5, 7, 8, 11, 0, 0, 0, 0, 0], 7),
    ([0, 2, 3, 5, 7, 9, 11, 0, 0, 0, 0, 0], 7),
    ([0, 2, 4, 7, 9, 0, 0, 0, 0, 0, 0, 0], 5),
    ([0, 3, 5, 7, 10, 0, 0, 0, 0, 0, 0, 0], 5),
    ([0, 3, 5, 6, 7, 10, 0, 0, 0, 0, 0, 0], 6),
    ([0, 1, 4, 5, 7, 8, 10, 0, 0, 0, 0, 0], 7),
    ([0, 2, 4, 6, 8, 10, 0, 0, 0, 0, 0, 0], 6),
    ([0, 1, 3, 4, 6, 7, 9, 10, 0, 0, 0, 0], 8),
    ([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], 12),
];

/// A key: root pitch class (0 = C) and a scale index ([`SCALE_NAMES`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub root: u8,
    pub scale: usize,
}

impl Default for Key {
    fn default() -> Self {
        Self { root: 9, scale: MIN } // A minor: the house default
    }
}

#[allow(clippy::len_without_is_empty)] // a scale is never empty
impl Key {
    pub const fn new(root: u8, scale: usize) -> Self {
        Self { root: root % 12, scale: if scale < 16 { scale } else { CHROM } }
    }

    /// Notes per octave.
    #[inline]
    pub fn len(&self) -> usize {
        OFFS[self.scale].1 as usize
    }

    /// Semitone offset of scale step `i` (0..len) above the root.
    #[inline]
    pub fn off(&self, i: usize) -> u8 {
        OFFS[self.scale].0[i]
    }

    /// Bit k set = pitch class k above the root is in the scale.
    pub fn mask(&self) -> u16 {
        let (o, n) = OFFS[self.scale];
        let mut m = 0u16;
        for &x in &o[..n as usize] {
            m |= 1 << x;
        }
        m
    }

    /// Whether MIDI pitch `p` is in this key.
    #[inline]
    pub fn contains(&self, p: i32) -> bool {
        let pc = (p - self.root as i32).rem_euclid(12);
        self.mask() & (1 << pc) != 0
    }

    /// Semitones above the root of scale degree `d` (any integer: negative goes down, past
    /// the length wraps into the next octave).
    #[inline]
    pub fn deg_semis(&self, d: i32) -> i32 {
        let n = self.len() as i32;
        let o = d.div_euclid(n);
        let i = d.rem_euclid(n) as usize;
        o * 12 + self.off(i) as i32
    }

    /// The scale degree (absolute, root of octave 0 at MIDI `root`) of MIDI pitch `p`, or the
    /// nearest one below when `p` is outside the key, as (degree, exact).
    pub fn degree_of(&self, p: i32) -> (i32, bool) {
        let rel = p - self.root as i32;
        let o = rel.div_euclid(12);
        let pc = rel.rem_euclid(12) as u8;
        let n = self.len();
        let mut best = 0usize;
        for i in 0..n {
            if self.off(i) <= pc {
                best = i;
            }
        }
        (o * n as i32 + best as i32, self.off(best) == pc)
    }

    /// MIDI pitch of absolute degree `d` (root of degree 0 = MIDI `root`, octave -1).
    #[inline]
    pub fn pitch_of_degree(&self, d: i32) -> i32 {
        self.root as i32 + self.deg_semis(d)
    }

    /// Nearest in-key pitch to `p`; a tie goes down (the darker neighbour, as a player would
    /// lean on a passing tone).
    pub fn snap(&self, p: i32) -> i32 {
        if self.contains(p) {
            return p;
        }
        for d in 1..12 {
            if self.contains(p - d) {
                return p - d;
            }
            if self.contains(p + d) {
                return p + d;
            }
        }
        p
    }

    /// `p` moved by `steps` scale steps (snapped into the key first).
    pub fn transpose(&self, p: i32, steps: i32) -> i32 {
        let s = self.snap(p);
        let (d, _) = self.degree_of(s);
        self.pitch_of_degree(d + steps)
    }
}

/// Converts the project's scale id (`pitch::scale_mask`: 1 major, 2 minor, 3 major pentatonic,
/// 4 minor pentatonic, 5 harmonic minor, 6 blues, 7 dorian, 8 phrygian, 9 phrygian dominant,
/// 10 lydian, 11 mixolydian; else chromatic) into a Keystone scale index.
pub fn from_project_scale(id: u32) -> usize {
    match id {
        1 => MAJ,
        2 => MIN,
        3 => MPENT,
        4 => NPENT,
        5 => HMIN,
        6 => BLUES,
        7 => DOR,
        8 => PHR,
        9 => PDOM,
        10 => LYD,
        11 => MIX,
        _ => CHROM,
    }
}

/// White-key remap: the white key `p` plays the scale's degree with the same white-key index
/// (C plays degree 1, D degree 2, ...), so the white keys play the scale whatever the key.
/// Black keys return `None` (blocked).
pub fn remap_white(k: &Key, p: i32) -> Option<i32> {
    const W: [i8; 12] = [0, -1, 1, -1, 2, 3, -1, 4, -1, 5, -1, 6];
    let o = p.div_euclid(12);
    let w = W[p.rem_euclid(12) as usize];
    if w < 0 {
        return None;
    }
    // consecutive white keys play consecutive scale degrees; middle C plays the root
    // nearest C4
    let rel = o * 7 + w as i32 - 5 * 7;
    let root_c4 = 60 + ((k.root as i32 + 6).rem_euclid(12) - 6);
    Some(root_c4 + k.deg_semis(rel))
}

// ---------------------------------------------------------------------------------------------
// chords
// ---------------------------------------------------------------------------------------------

/// Most tones a chord holds.
pub const MAX_TONES: usize = 7;

/// A chord: root pitch class and its tones as semitones above the root (`tones[0] == 0`,
/// ascending, at most [`MAX_TONES`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub root: u8,
    pub tones: [u8; MAX_TONES],
    pub n: u8,
}

impl Default for Chord {
    fn default() -> Self {
        Self { root: 0, tones: [0, 4, 7, 0, 0, 0, 0], n: 3 }
    }
}

impl Chord {
    pub fn from_tones(root: u8, t: &[u8]) -> Self {
        let mut c = Self { root: root % 12, tones: [0; MAX_TONES], n: 0 };
        for &x in t {
            c.push(x);
        }
        if c.n == 0 {
            c.push(0);
        }
        c
    }

    fn push(&mut self, x: u8) {
        if (self.n as usize) < MAX_TONES && !self.tones[..self.n as usize].contains(&x) {
            let mut i = self.n as usize;
            while i > 0 && self.tones[i - 1] > x {
                self.tones[i] = self.tones[i - 1];
                i -= 1;
            }
            self.tones[i] = x;
            self.n += 1;
        }
    }

    #[inline]
    pub fn tones(&self) -> &[u8] {
        &self.tones[..self.n as usize]
    }

    /// The tone `semis` above the root (mod 12) if the chord has one: e.g. `has(7)` for the
    /// fifth.
    pub fn has_pc(&self, semis: u8) -> bool {
        self.tones().iter().any(|&t| t % 12 == semis % 12)
    }

    /// Packs root and pitch-class set into 16 bits plus a valid flag (for the link bus).
    pub fn pack(&self) -> u32 {
        let mut m = 0u32;
        for &t in self.tones() {
            m |= 1 << (t % 12);
        }
        (1 << 31) | ((self.root as u32) << 12) | m
    }

    pub fn unpack(v: u32) -> Option<Chord> {
        if v & (1 << 31) == 0 {
            return None;
        }
        let root = ((v >> 12) & 0xf) as u8;
        let mut c = Chord { root, tones: [0; MAX_TONES], n: 0 };
        for k in 0..12u8 {
            if v & (1 << k) != 0 {
                c.push(k);
            }
        }
        if c.n == 0 {
            c.push(0);
        }
        Some(c)
    }
}

/// How a palette chord is built on its degree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    /// Stacked scale thirds (triad, 7th, 9th... by the colour count).
    Thirds,
    /// Scale second in place of the third.
    Sus2,
    /// Scale fourth in place of the third.
    Sus4,
    /// Root and fifth only (power chord, drone).
    Power,
}

/// One chord of a palette progression: a scale degree (0 = tonic), how it is built, extra
/// colour tones on top of the style's (−2..3), and its length in beats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PalChord {
    pub deg: u8,
    pub build: Build,
    pub ext: i8,
    pub beats: u8,
}

/// Number of tones for colour level `c` (0 triad, 1 seventh, 2 ninth, 3 eleventh, 4 thirteenth).
#[inline]
pub fn tones_for_colour(c: i32) -> usize {
    (3 + c.clamp(0, 4)) as usize
}

/// The in-key chord on degree `deg` of `key`: `n` stacked thirds (3..7), or a sus/power
/// shape. Tones stay inside the scale, so the chord is always in key.
pub fn diatonic(key: &Key, deg: i32, build: Build, n: usize) -> Chord {
    let base = key.deg_semis(deg);
    let root = ((key.root as i32 + base).rem_euclid(12)) as u8;
    let mut c = Chord { root, tones: [0; MAX_TONES], n: 0 };
    let n = n.clamp(1, MAX_TONES);
    let steps: [i32; MAX_TONES] = match build {
        Build::Thirds => [0, 2, 4, 6, 8, 10, 12],
        Build::Sus2 => [0, 1, 4, 6, 8, 10, 12],
        Build::Sus4 => [0, 3, 4, 6, 8, 10, 12],
        Build::Power => [0, 4, 7, 7, 7, 7, 7],
    };
    let count = if build == Build::Power { 2 } else { n };
    for &s in &steps[..count] {
        let semis = key.deg_semis(deg + s) - base;
        // 9ths, 11ths and 13ths keep their compound interval so a voicing can spread them
        c.push(semis.clamp(0, 30) as u8);
    }
    if build == Build::Power {
        c.push(12);
    }
    c
}

/// Spells pitches as a chord: the lowest is the root, the rest are its intervals. For a
/// held chord (what the player is pressing).
pub fn chord_of_pitches(ps: &[i32]) -> Option<Chord> {
    let lo = *ps.iter().min()?;
    let mut c = Chord { root: (lo.rem_euclid(12)) as u8, tones: [0; MAX_TONES], n: 0 };
    for &p in ps {
        c.push(((p - lo).rem_euclid(12)) as u8);
    }
    Some(c)
}

// ---------------------------------------------------------------------------------------------
// voicing
// ---------------------------------------------------------------------------------------------

pub const VOICINGS: [&str; 7] = ["Close", "Open", "Drop-2", "Drop-3", "Spread", "Shell", "Quartal"];
pub const LEADS: [&str; 5] = ["Auto", "Off", "Smooth", "Hold top", "Hold bass"];

/// Most notes a voicing holds.
pub const MAX_VOICE: usize = 8;

/// A voiced chord: MIDI pitches, ascending.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Voiced {
    pub p: [u8; MAX_VOICE],
    pub n: u8,
}

impl Voiced {
    #[inline]
    pub fn notes(&self) -> &[u8] {
        &self.p[..self.n as usize]
    }

    fn from_i32(v: &mut [i32; MAX_VOICE], n: usize) -> Self {
        let s = &mut v[..n];
        s.sort_unstable();
        let mut out = Voiced::default();
        for &x in s.iter() {
            let x = x.clamp(0, 127) as u8;
            if !out.notes().contains(&x) && (out.n as usize) < MAX_VOICE {
                out.p[out.n as usize] = x;
                out.n += 1;
            }
        }
        out
    }

    pub fn top(&self) -> u8 {
        if self.n == 0 {
            0
        } else {
            self.p[self.n as usize - 1]
        }
    }

    pub fn bottom(&self) -> u8 {
        if self.n == 0 {
            0
        } else {
            self.p[0]
        }
    }
}

/// Voices `c` near `center` (MIDI): `kind` indexes [`VOICINGS`], `inv` rotates the lowest tone
/// up an octave that many times. Pure arithmetic, no allocation.
pub fn voice(c: &Chord, key: &Key, kind: usize, inv: usize, center: i32) -> Voiced {
    let t = c.tones();
    let n = t.len().min(MAX_VOICE);
    let mut v = [0i32; MAX_VOICE];
    // close position: chord tones inside one octave, colours (9, 11, 13) the octave above
    for i in 0..n {
        v[i] = if t[i] >= 12 { (t[i] % 12) as i32 + 12 } else { t[i] as i32 };
    }
    let mut m = n;
    // shell: root, third (or what stands in for it), seventh, then the colours on top
    if kind == 5 && n >= 4 {
        let keep = [t[0], t[1], t[3]];
        m = 0;
        for &x in &keep {
            v[m] = (x % 12) as i32;
            m += 1;
        }
        for &x in &t[4..n] {
            v[m] = (x % 12) as i32 + 12;
            m += 1;
        }
    }
    if kind == 6 {
        // quartal: scale fourths stacked from the chord root
        let (d, _) = key.degree_of(c.root as i32 + 60);
        let base = key.pitch_of_degree(d);
        m = n.clamp(3, 5);
        for i in 0..m {
            v[i] = key.pitch_of_degree(d + 3 * i as i32) - base;
        }
    }
    // sort the octave-folded set, then invert
    v[..m].sort_unstable();
    let inv = if m > 0 { inv % m } else { 0 };
    for _ in 0..inv {
        let lo = v[0] + 12;
        for i in 0..m - 1 {
            v[i] = v[i + 1];
        }
        v[m - 1] = lo;
        // keep ascending
        let mut i = m - 1;
        while i > 0 && v[i - 1] > v[i] {
            v.swap(i - 1, i);
            i -= 1;
        }
    }
    match kind {
        1 if m >= 3 => v[1] += 12, // open: second voice up an octave
        2 if m >= 4 => v[m - 2] -= 12,
        3 if m >= 4 => v[m - 3] -= 12,
        4 if m >= 3 => {
            // spread: bass an octave down, every other upper voice up an octave
            v[0] -= 12;
            let mut i = 2;
            while i < m {
                v[i] += 12;
                i += 2;
            }
        }
        _ => {}
    }
    // place around the centre
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    for &x in &v[..m] {
        lo = lo.min(x);
        hi = hi.max(x);
    }
    let mid = (lo + hi) / 2;
    let root = c.root as i32;
    let shift = {
        let want = center - mid - root;
        (want as f32 / 12.0).round() as i32 * 12
    };
    for x in v[..m].iter_mut() {
        *x += root + shift;
    }
    Voiced::from_i32(&mut v, m)
}

/// Picks the inversion and octave of `c` (in voicing `kind`) that moves least from `prev`
/// under `lead` (2 smooth, 3 hold top, 4 hold bass; anything else: plain `voice`).
pub fn voice_lead(c: &Chord, key: &Key, kind: usize, center: i32, prev: Option<&Voiced>, lead: usize) -> Voiced {
    let base = voice(c, key, kind, 0, center);
    let Some(prev) = prev.filter(|p| p.n > 0) else {
        return base;
    };
    if !(2..=4).contains(&lead) {
        return base;
    }
    let m = base.n.max(1) as usize;
    let mut best = base;
    let mut best_cost = i32::MAX;
    for inv in 0..m {
        for oct in [-12, 0, 12] {
            let cand = voice(c, key, kind, inv, center + oct);
            // stay within an octave and a half of the register
            let mid = (cand.bottom() as i32 + cand.top() as i32) / 2;
            if (mid - center).abs() > 9 {
                continue;
            }
            let cost = match lead {
                3 => (cand.top() as i32 - prev.top() as i32).abs() * 4 + motion(&cand, prev),
                4 => (cand.bottom() as i32 - prev.bottom() as i32).abs() * 4 + motion(&cand, prev),
                _ => motion(&cand, prev),
            };
            if cost < best_cost {
                best_cost = cost;
                best = cand;
            }
        }
    }
    best
}

/// Total voice movement between two voicings (each note to the nearest of the other).
fn motion(a: &Voiced, b: &Voiced) -> i32 {
    let mut s = 0;
    for &x in a.notes() {
        let mut d = i32::MAX;
        for &y in b.notes() {
            d = d.min((x as i32 - y as i32).abs());
        }
        s += d;
    }
    s
}

// ---------------------------------------------------------------------------------------------
// finding the key, key changes and why lines (off the audio thread)
// ---------------------------------------------------------------------------------------------

/// Ranks every (root, scale) for the notes `ps` (Scale's "Find from notes"): best first, with
/// a score (in-key notes minus twice the outside ones; ties prefer the 7-note scales, then the
/// root the notes lean on, start and end with).
pub fn find_scales(ps: &[i32]) -> Vec<(Key, i32)> {
    let mut count = [0i32; 12];
    for &p in ps {
        count[p.rem_euclid(12) as usize] += 1;
    }
    let lowest = ps.iter().min().map(|p| p.rem_euclid(12) as u8);
    let first = ps.first().map(|p| p.rem_euclid(12) as u8);
    let last = ps.last().map(|p| p.rem_euclid(12) as u8);
    let mut out = Vec::with_capacity(12 * 15);
    for scale in 0..CHROM {
        for root in 0..12u8 {
            let k = Key::new(root, scale);
            let mut s = 0;
            for pc in 0..12 {
                if k.contains(pc as i32) {
                    s += count[pc];
                } else {
                    s -= 2 * count[pc];
                }
            }
            // ties (same notes, another mode): the tonic is the note a melody leans on, starts
            // and ends with
            let mut tie = if k.len() == 7 { 40 } else { 0 };
            tie += 3 * count[root as usize];
            if first == Some(root) {
                tie += 8;
            }
            if last == Some(root) {
                tie += 8;
            }
            if lowest == Some(root) {
                tie += 3;
            }
            if scale == MAJ || scale == MIN {
                tie += 4;
            }
            out.push((k, s * 100 + tie));
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.scale.cmp(&b.0.scale)).then(a.0.root.cmp(&b.0.root)));
    out
}

/// The kinds of key change Progression offers.
pub const KEY_CHANGES: [&str; 5] = ["Pivot chord", "Dominant of the new key", "Direct lift", "Relative major/minor", "Energy lift"];

/// The minor/major partner sharing the notes (A minor ↔ C major); other scales keep theirs.
pub fn relative(k: &Key) -> Key {
    match k.scale {
        MIN => Key::new((k.root + 3) % 12, MAJ),
        MAJ => Key::new((k.root + 9) % 12, MIN),
        _ => *k,
    }
}

/// Camelot-style energy lift: up a fifth on the wheel (one number), same mode.
pub fn energy_lift(k: &Key) -> Key {
    Key::new((k.root + 7) % 12, k.scale)
}

/// Bridging chords from `from` into `to` for key change `kind` ([`KEY_CHANGES`]), with the
/// why line. At most 2 chords; the last resolves to the new tonic (not included).
pub fn key_change(from: &Key, to: &Key, kind: usize) -> (Vec<Chord>, &'static str) {
    match kind {
        0 => {
            // a triad that both keys share, closest to the new tonic's dominant function
            for d in [3, 1, 5, 0, 2, 4, 6] {
                let c = diatonic(to, d, Build::Thirds, 3);
                let in_from = c.tones().iter().all(|&t| from.contains(c.root as i32 + t as i32));
                if in_from {
                    return (vec![c], "a chord both keys share hands the music over without a bump");
                }
            }
            (vec![diatonic(to, 4, Build::Thirds, 4)], "no shared chord: the new key's dominant leads in")
        }
        1 => {
            let v = Chord::from_tones((to.root + 7) % 12, &[0, 4, 7, 10]);
            (vec![v], "the new key's dominant seventh pulls straight into its tonic")
        }
        2 => (vec![], "a straight lift: the whole track steps up and the energy jumps"),
        3 => (vec![diatonic(from, 3, Build::Thirds, 3)], "same notes, new home: the mood flips between light and shade"),
        _ => (vec![diatonic(to, 4, Build::Thirds, 3)], "one step round the DJ key wheel: brighter, and it still mixes"),
    }
}

/// One plain sentence on moving from degree `a` to degree `b` (0-based) in a minor-ish or
/// major-ish key.
pub fn why_line(a: usize, b: usize, minor: bool) -> &'static str {
    match (minor, a % 7, b % 7) {
        (false, 5, 3) => "vi to IV: the sad chord lifts to the warm one; a classic house turn",
        (false, 4, 0) => "V to I: the strongest pull there is, tension resolving home",
        (false, 3, 4) => "IV to V: climbing out of the warm chord into the tense one",
        (false, 0, 4) => "I to V: home to the chord that wants to come back",
        (false, 1, 4) => "ii to V: the jazz and garage setup for coming home",
        (true, 0, 3) => "i to iv: the deep house sway, minor and moody",
        (true, 0, 5) => "i to VI: the floor drops into a bigger, brighter chord",
        (true, 5, 6) => "VI to VII: stepping up, the lift before the drop",
        (true, 6, 0) => "VII to i: rising back home, the minor key's own resolution",
        (true, 3, 4) => "iv to v: a soft climb that keeps the dark colour",
        (_, x, y) if x == y => "same chord again: the groove carries it",
        (_, _, 0) => "back to the home chord: rest",
        (_, _, 4) => "to the fifth: tension that wants to resolve",
        (_, _, 3) => "to the fourth: a warm step away from home",
        _ => "a neighbour chord: colour without leaving the key",
    }
}

// ---------------------------------------------------------------------------------------------
// Teach overlay and the chord name strip (UI data, pure)
// ---------------------------------------------------------------------------------------------

/// What a played note is, for the Teach overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteRole {
    /// One of the sounding chord's tones.
    ChordTone,
    /// In the key but not in the chord (a colour or passing note).
    Tension,
    /// Outside the key.
    Outside,
}

/// The scale degree (1-based, of the key) and role of MIDI note `p` against `chord`.
pub fn teach(k: &Key, chord: Option<&Chord>, p: i32) -> (Option<u8>, NoteRole) {
    let (d, exact) = k.degree_of(p);
    let deg = if exact { Some((d.rem_euclid(k.len() as i32) + 1) as u8) } else { None };
    let in_chord = chord.is_some_and(|c| c.has_pc(((p - c.root as i32).rem_euclid(12)) as u8));
    let role = if in_chord {
        NoteRole::ChordTone
    } else if exact {
        NoteRole::Tension
    } else {
        NoteRole::Outside
    };
    (deg, role)
}

/// The roman numeral of a chord in a key (upper case major, lower case minor, ° diminished),
/// or `None` when its root is outside the key.
pub fn roman(k: &Key, c: &Chord) -> Option<String> {
    const R: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];
    let (d, exact) = k.degree_of(c.root as i32 + 60);
    if !exact || k.len() != 7 {
        return None;
    }
    let s = R[d.rem_euclid(7) as usize];
    let minor = c.has_pc(3) && !c.has_pc(4);
    let dim = minor && c.has_pc(6) && !c.has_pc(7);
    Some(if dim {
        format!("{}°", s.to_lowercase())
    } else if minor {
        s.to_lowercase()
    } else {
        s.to_string()
    })
}

/// The chord name strip for held notes ("Take from notes"): the same naming as the Chords
/// insert (`chord_coach::name_chord`), so both views always agree.
pub fn name_notes(ps: &[u8]) -> Option<(u8, crate::chords::Quality)> {
    let mut w = [0.0f32; 12];
    for &p in ps {
        w[(p % 12) as usize] += 1.0;
    }
    crate::chord_coach::name_chord(&w, ps.iter().min().map(|p| p % 12))
}
