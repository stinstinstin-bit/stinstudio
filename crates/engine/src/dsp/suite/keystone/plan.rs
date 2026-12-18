//! Generator plans: what Progression, Bass and Melody will play, as rhythm plus *roles* (root,
//! fifth, approach, chord, scale step above the chord root...), never as fixed pitches. A role
//! becomes a pitch only at note-on time, from the chord sounding then, so a held chord, a linked
//! leader or a changed key is followed at once without re-planning.
//!
//! A plan is a fixed-size value (no allocation): [`Plan::build`] fills it from the parameter
//! set in bounded loops, so it can be rebuilt off the audio thread and swapped in, or rebuilt
//! in place when a planning row moves (at most once per 16th of transport).

use super::params::idx;
use super::styles::{bass, play, BassStyle, PlayStyle, BASS, PALETTES, PLAY};
use super::theory::{Build, PalChord};
use crate::transform::SplitMix64;

/// Most events a plan holds.
pub const MAX_EV: usize = 768;
/// Most chord changes a plan holds.
pub const MAX_CH: usize = 64;
/// Longest plan, in beats (16 bars).
pub const MAX_BEATS: f64 = 64.0;

/// What a planned note plays, resolved against the chord sounding at its note-on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Root,
    Third,
    Fifth,
    Seventh,
    Ninth,
    Oct,
    Low,
    /// The scale step below the next chord's root.
    Approach,
    /// The scale step above the root.
    Passing,
    /// The next chord's root (anticipation).
    Next,
    /// The whole voiced chord.
    Chord,
    /// The whole voiced next chord (a pushed hit).
    ChordNext,
    /// The chord root an octave under the voicing (left hand).
    BassLo,
    BassHi,
    /// The voicing's top note.
    Top,
    /// Scale steps above the chord root (melody).
    Deg(i8),
}

/// Register a planned note sounds in.
pub const REG_BASS: u8 = 0;
pub const REG_CHORD: u8 = 1;
pub const REG_MELODY: u8 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlanEv {
    /// Start, beats from the plan's start (style lay-back included; swing and groove are not).
    pub beat: f64,
    pub len: f64,
    pub role: Role,
    pub reg: u8,
    /// Base velocity 0..1 before ENERGY.
    pub vel: f32,
    pub accent: bool,
    pub slide: bool,
    /// 16th of the bar the note belongs to (swing, templates, kick).
    pub grid: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanChord {
    pub beat: f64,
    pub len: f64,
    pub pc: PalChord,
    /// Colour level (0 triad .. 4 thirteenth).
    pub colour: i8,
}

impl Default for PlanChord {
    fn default() -> Self {
        Self { beat: 0.0, len: 4.0, pc: PalChord { deg: 0, build: Build::Thirds, ext: 0, beats: 4 }, colour: 0 }
    }
}

/// A generator's plan.
#[derive(Clone, Debug)]
pub struct Plan {
    pub ev: [PlanEv; MAX_EV],
    pub n: usize,
    pub ch: [PlanChord; MAX_CH],
    pub nch: usize,
    /// Loop length in beats.
    pub len: f64,
    /// Which generator (params::GENERATORS index) it was built for.
    pub gen: u8,
    /// Kick mode actually used (1 free, 2 gap, 3 lock), for the tests and the Pocket meter.
    pub kick_mode: u8,
}

impl Default for Plan {
    fn default() -> Self {
        Self { ev: [PlanEv::default(); MAX_EV], n: 0, ch: [PlanChord::default(); MAX_CH], nch: 1, len: 4.0, gen: 0, kick_mode: 1 }
    }
}

/// Song input the plan depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanInput {
    /// Kick 16ths of a bar (bit i = step i); four on the floor by default.
    pub kick: u16,
    /// Section tag when the section row says "From song" (params::SECTIONS index, 0 = none).
    pub section: u8,
    /// Onsets for "Rhythm from channel" (two bars of 16ths).
    pub rhythm: u32,
}

impl Default for PlanInput {
    fn default() -> Self {
        Self { kick: 0x1111, section: 0, rhythm: 0x0101_0101 }
    }
}

/// A stable hash of a few integers (`splitmix64`'s finalizer), for seeded choices that do not
/// depend on processing order.
#[inline]
pub fn hash(a: u64, b: u64, c: u64) -> u64 {
    let mut z = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.rotate_left(21) ^ c.rotate_left(42).wrapping_add(0xD1B5_4A32_D192_ED03);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[inline]
pub fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

fn role_of(c: u8) -> Option<(Role, f32)> {
    // (role, complexity level needed to keep it; below it the note plays the root)
    Some(match c {
        b'R' | b'1' => (Role::Root, 0.0),
        b'r' => (Role::Root, 0.0),
        b'L' => (Role::Low, 0.0),
        b'O' | b'8' => (Role::Oct, 0.2),
        b'5' => (Role::Fifth, 0.3),
        b'N' => (Role::Next, 0.35),
        b'A' => (Role::Approach, 0.45),
        b'P' => (Role::Passing, 0.5),
        b'3' => (Role::Third, 0.55),
        b'7' => (Role::Seventh, 0.65),
        b'9' => (Role::Ninth, 0.8),
        b'X' | b'x' => (Role::Chord, 0.0),
        b'n' => (Role::ChordNext, 0.0),
        b'b' => (Role::BassLo, 0.0),
        b'B' => (Role::BassHi, 0.0),
        b't' => (Role::Top, 0.0),
        _ => return None,
    })
}

/// Effective section: 0 none/drop-like, 1 intro, 2 build, 3 drop, 4 break, 5 outro.
fn section(v: &[f32], input: &PlanInput) -> u8 {
    let s = v[idx::SECTION].round() as u8;
    if s == 0 {
        input.section
    } else {
        s
    }
}

impl Plan {
    /// Rebuilds the plan in place from parameter set `v` (sanitized) and song input. Bounded
    /// work, no allocation.
    pub fn build(&mut self, v: &[f32], input: &PlanInput) {
        self.n = 0;
        self.gen = v[idx::GEN].round() as u8;
        self.build_chords(v);
        match self.gen {
            1 => self.build_play(v, input),
            2 => self.build_bass(v, input),
            3 => self.build_melody(v),
            _ => {}
        }
        // stable order by start
        let evs = &mut self.ev[..self.n];
        evs.sort_unstable_by(|a, b| a.beat.partial_cmp(&b.beat).unwrap_or(std::cmp::Ordering::Equal).then(a.reg.cmp(&b.reg)));
    }

    fn push(&mut self, e: PlanEv) {
        if self.n < MAX_EV && e.len > 0.0 && e.beat.is_finite() {
            self.ev[self.n] = e;
            self.n += 1;
        }
    }

    /// The chord list: the active slot's palette, stretched by the chord rate, with passing
    /// chords, filling whole bars.
    fn build_chords(&mut self, v: &[f32]) {
        let slot = v[idx::SLOT].round().clamp(0.0, 7.0) as usize;
        let pal = &PALETTES[(v[idx::SLOT_A + slot].round() as usize).min(PALETTES.len() - 1)];
        let rate = v[idx::CHORD_RATE].round() as u8;
        let style_colour = if self.gen == 1 { PLAY[(v[idx::PLAY_STYLE].round() as usize).min(PLAY.len() - 1)].min_colour } else { 0 };
        let cx = ((v[idx::COMPLEXITY] - 0.35) * 3.0).round() as i8;
        let mood = v[idx::MOOD];
        let mood_c = if mood > 0.66 {
            2
        } else if mood > 0.33 {
            1
        } else {
            0
        };
        let mut t = 0.0;
        self.nch = 0;
        for pc in pal.chords {
            let len = match rate {
                1 => pc.beats as f64 * 2.0,
                2 => (pc.beats as f64 * 0.5).max(1.0),
                3 => 4.0,
                _ => pc.beats as f64,
            };
            if self.nch >= MAX_CH || t + len > MAX_BEATS {
                break;
            }
            let colour = (pc.ext + cx + mood_c).max(style_colour).clamp(0, 4);
            self.ch[self.nch] = PlanChord { beat: t, len, pc: *pc, colour };
            self.nch += 1;
            t += len;
        }
        // whole bars: repeat the progression until it fills one
        let total = t;
        let mut i = 0;
        while (t % 4.0).abs() > 1e-9 && self.nch < MAX_CH && t < MAX_BEATS {
            let mut c = self.ch[i % self.nch.max(1)];
            c.beat = t;
            t += c.len;
            self.ch[self.nch] = c;
            self.nch += 1;
            i += 1;
        }
        let _ = total;
        self.len = t.clamp(4.0, MAX_BEATS);
        // passing chord: the last beat of every span of two beats or more becomes the in-key
        // chord a fifth above the next one (its dominant function), so the change is led into
        if v[idx::PASSING] > 0.5 {
            let n = self.nch;
            let mut out = [PlanChord::default(); MAX_CH];
            let mut m = 0;
            for k in 0..n {
                let c = self.ch[k];
                let next = self.ch[(k + 1) % n];
                if c.len >= 2.0 && m + 2 <= MAX_CH && next.pc.deg != c.pc.deg {
                    out[m] = PlanChord { len: c.len - 1.0, ..c };
                    let dom = PalChord { deg: (next.pc.deg + 4) % 7, build: Build::Thirds, ext: 1, beats: 1 };
                    out[m + 1] = PlanChord { beat: c.beat + c.len - 1.0, len: 1.0, pc: dom, colour: c.colour.max(1) };
                    m += 2;
                } else if m < MAX_CH {
                    out[m] = c;
                    m += 1;
                }
            }
            self.ch[..m].copy_from_slice(&out[..m]);
            self.nch = m;
        }
    }

    /// Index of the chord sounding at plan beat `b` (wrapped).
    pub fn chord_at(&self, b: f64) -> usize {
        let b = b.rem_euclid(self.len);
        let mut k = 0;
        for i in 0..self.nch {
            if self.ch[i].beat <= b + 1e-9 {
                k = i;
            }
        }
        k
    }

    /// Lays one step string out over the whole plan.
    #[allow(clippy::too_many_arguments)]
    fn lay(&mut self, steps: &[u8], flags: &[u8], reg: u8, gate: f32, late: f64, cx: f32, v: &[f32], salt: u64, density: f32) {
        let n = steps.len();
        if n == 0 {
            return;
        }
        let seed = v[idx::SEED] as u64;
        let total = (self.len * 4.0).round() as usize; // 16ths
        let var = v[idx::VARIATION];
        let mut s = 0;
        while s < total {
            let c = steps[s % n];
            let Some((mut role, level)) = role_of(c) else {
                s += 1;
                continue;
            };
            // length: up to the next onset (ties extend)
            let mut span = 1;
            while s + span < total && span < n && steps[(s + span) % n] == b'-' {
                span += 1;
            }
            let mut gap = span;
            while s + gap < total && gap < n && steps[(s + gap) % n] == b'.' {
                gap += 1;
            }
            let f = flags.get(s % n).copied().unwrap_or(b'.');
            let accent = f == b'>' || f == b'*' || c == b'X';
            let slide = (f == b'~' || f == b'*') && v[idx::SLIDES] > 0.5;
            let ghost = c == b'r' || c == b'x';
            // density: weaker steps drop first; above 0.6 nothing drops
            let strength = match s % 4 {
                0 => 1.0,
                2 => 0.75,
                _ => 0.5,
            };
            let keep = density >= 0.6 || unit(hash(seed, salt ^ 0xD5, s as u64)) < (density / 0.6) * (0.4 + 0.6 * strength);
            if !keep && s % 16 != 0 {
                s += 1;
                continue;
            }
            if level > cx * 1.25 + 0.05 {
                role = match role {
                    Role::Third | Role::Seventh | Role::Ninth if reg != REG_BASS => role,
                    _ => Role::Root,
                };
            }
            let step_beats = 0.25;
            let len = if slide {
                // a slide holds over the next note's start so the instrument glides into it
                gap as f64 * step_beats + 0.06
            } else if span > 1 {
                span as f64 * step_beats * (gate as f64).max(0.9)
            } else {
                (gap as f64 * step_beats * gate as f64).max(0.06)
            };
            let len = if v[idx::STACCATO] > 0.5 && reg == REG_BASS && !slide { len.min(0.15) } else { len };
            // phrase-end fills (VARIATION): the last half bar of each 4-bar phrase walks
            let bar = s / 16;
            let in_bar = s % 16;
            let phrase_end = (bar % 4 == 3 || (bar + 1) * 16 >= total) && in_bar >= 8;
            if phrase_end && reg == REG_BASS && unit(hash(seed, salt ^ 0xF1, bar as u64)) < var * 0.8 {
                role = match in_bar {
                    8..=9 => Role::Fifth,
                    10..=11 => Role::Oct,
                    12..=13 => Role::Passing,
                    _ => Role::Approach,
                };
            }
            let vel = if ghost {
                0.45
            } else if accent {
                1.0
            } else {
                match s % 4 {
                    0 => 0.85,
                    2 => 0.8,
                    _ => 0.7,
                }
            };
            self.push(PlanEv { beat: s as f64 * step_beats + late, len, role, reg, vel, accent, slide, grid: in_bar as u8 });
            s += 1;
        }
    }

    fn build_bass(&mut self, v: &[f32], input: &PlanInput) {
        let st: &BassStyle = &BASS[(v[idx::BASS_STYLE].round() as usize).min(BASS.len() - 1)];
        let sec = section(v, input);
        let (mut cx, mut dens) = (v[idx::COMPLEXITY], v[idx::DENSITY]);
        match sec {
            1 | 5 => {
                cx = 0.0;
                dens = dens.min(0.35);
            }
            4 => dens = dens.min(0.3),
            2 => dens = (dens + 0.1).min(1.0),
            _ => {}
        }
        self.lay(st.steps.as_bytes(), st.flags.as_bytes(), REG_BASS, st.gate, 0.0, cx, v, 0xBA55, dens);
        let seed = v[idx::SEED] as u64;
        // DENSITY above 0.6 adds ghost roots in the gaps (off the kick)
        if dens > 0.6 {
            let total = (self.len * 4.0).round() as usize;
            let end = self.n;
            for s in 0..total {
                let b = s as f64 * 0.25;
                let busy = self.ev[..end].iter().any(|e| b + 1e-9 >= e.beat && b < e.beat + e.len - 1e-9);
                let kick = input.kick & (1 << (s % 16)) != 0;
                if !busy && !kick && unit(hash(seed, 0x6057, s as u64)) < (dens - 0.6) * 1.2 {
                    self.push(PlanEv {
                        beat: b,
                        len: 0.12,
                        role: Role::Root,
                        reg: REG_BASS,
                        vel: 0.42,
                        accent: false,
                        slide: false,
                        grid: (s % 16) as u8,
                    });
                }
            }
        }
        // MOVEMENT: some roots jump an octave, seeded
        let mv = v[idx::MOVEMENT];
        if mv > 0.45 {
            for i in 0..self.n {
                if self.ev[i].role == Role::Root && self.ev[i].grid % 4 != 0 && unit(hash(seed, 0x0C7, i as u64)) < (mv - 0.45) * 1.2 {
                    self.ev[i].role = Role::Oct;
                }
            }
        }
        // kick awareness
        let km = match v[idx::KICK_MODE].round() as u8 {
            0 => st.kick + 1,
            k => k,
        };
        self.kick_mode = km;
        if km >= 2 {
            let kick = input.kick;
            let mut m = 0;
            for i in 0..self.n {
                let e = self.ev[i];
                let on_kick = kick & (1 << (e.grid % 16)) != 0 && (e.beat * 4.0 - (e.beat * 4.0).round()).abs() < 1e-6;
                let keep = if km == 2 { !on_kick } else { on_kick };
                if keep {
                    self.ev[m] = e;
                    m += 1;
                }
            }
            self.n = m;
        }
        let _ = bass::OFFBEAT;
    }

    fn build_play(&mut self, v: &[f32], input: &PlanInput) {
        let pi = (v[idx::PLAY_STYLE].round() as usize).min(PLAY.len() - 1);
        let st: &PlayStyle = &PLAY[pi];
        let sec = section(v, input);
        let mut dens = v[idx::DENSITY];
        if matches!(sec, 1 | 4 | 5) {
            dens = dens.min(0.35);
        }
        let mut rhythm = [b'.'; 32];
        let a: &[u8] = if pi == play::FROM_CHANNEL {
            for (i, r) in rhythm.iter_mut().enumerate() {
                if input.rhythm & (1 << i) != 0 {
                    *r = b'x';
                }
            }
            &rhythm
        } else {
            st.a.as_bytes()
        };
        let late = st.late as f64 * 0.25;
        let n0 = self.n;
        self.lay(a, b"", REG_CHORD, st.gate, late, 1.0, v, 0xC0D, dens);
        if !st.b.is_empty() {
            self.lay(st.b.as_bytes(), b"", REG_CHORD, st.gate, late, 1.0, v, 0xC0E, dens.max(0.6));
        }
        // dub stabs: two echoes at 3/16
        if st.echo {
            let end = self.n;
            for i in n0..end {
                let e = self.ev[i];
                for k in 1..=2 {
                    let mut x = e;
                    x.beat += 0.75 * k as f64;
                    x.vel *= 0.55f32.powi(k);
                    x.accent = false;
                    if x.beat < self.len {
                        self.push(x);
                    }
                }
            }
        }
        // push: a hit on a chord change moves earlier and plays the coming chord
        let push = [0.0, 0.25, 0.5, 1.0][v[idx::PUSH].round().clamp(0.0, 3.0) as usize];
        if push > 0.0 {
            for i in 0..self.n {
                let e = self.ev[i];
                if e.role != Role::Chord {
                    continue;
                }
                for k in 0..self.nch {
                    if (self.ch[k].beat - e.beat).abs() < 1e-9 && self.ch[k].beat > 0.0 {
                        self.ev[i].beat = e.beat - push;
                        self.ev[i].role = Role::ChordNext;
                        self.ev[i].len = e.len.min(push + e.len);
                    }
                }
            }
        }
    }

    fn build_melody(&mut self, v: &[f32]) {
        let seed = v[idx::SEED] as u64;
        let motif_steps = if v[idx::MOTIF] > 0.5 { 32 } else { 16 };
        let total = ((self.len * 4.0).round() as usize).min(MAX_BEATS as usize * 4);
        let form = v[idx::FORM].round() as usize;
        let phrases = total.div_ceil(motif_steps);
        // up to three motifs
        let mut motifs = [[Note0::default(); 32]; 3];
        let mut mlen = [0usize; 3];
        for (m, ml) in mlen.iter_mut().enumerate() {
            *ml = motif(&mut motifs[m], motif_steps, v, seed.wrapping_add(m as u64 * 7919));
        }
        // counter: the lead's rests, filled
        let mut counter = [Note0::default(); 32];
        let mut ncounter = 0;
        if form == 7 {
            let lead = &motifs[0][..mlen[0]];
            let mut rng = SplitMix64::new(seed ^ 0xC0);
            let mut s = 0;
            while s < motif_steps && ncounter < 32 {
                let busy = lead.iter().any(|n| s + 1 > n.step as usize && s < (n.step as f32 + n.len) as usize);
                if !busy && s % 2 == 0 && rng.unit() < 0.5 + 0.4 * v[idx::DENSITY] {
                    let d = [2i8, 4, 0, 5][(rng.raw() % 4) as usize];
                    counter[ncounter] = Note0 { step: s as u8, len: 1.5, deg: d - 7, vel: 0.7 };
                    ncounter += 1;
                    s += 2;
                } else {
                    s += 1;
                }
            }
        }
        let var = v[idx::VARIATION];
        for p in 0..phrases {
            let (which, shift, answer): (usize, i8, bool) = match form {
                1 => (0, 0, false),
                2 => ([0, 1][p % 2], 0, false),
                3 => ([0, 0, 1, 0][p % 4], 0, false),
                4 => ([0, 1, 0, 2][p % 4], 0, false),
                5 => (0, if p % 2 == 1 { -2 } else { 0 }, p % 2 == 1),
                6 => (0, [0, 1, 2, 0][p % 4], false),
                7 => (3, 0, false),
                _ => (usize::MAX, 0, false),
            };
            let base = (p * motif_steps) as f64 * 0.25;
            let mut fresh = [Note0::default(); 32];
            let (notes, n): (&[Note0; 32], usize) = if which == usize::MAX {
                let n = motif(&mut fresh, motif_steps, v, seed.wrapping_add(1000 + p as u64 * 31));
                (&fresh, n)
            } else if which == 3 {
                (&counter, ncounter)
            } else {
                (&motifs[which], mlen[which])
            };
            for (i, nt) in notes[..n].iter().enumerate() {
                let mut deg = nt.deg + shift;
                // repeat with change: a later pass alters a note near the end
                if p > 0 && i + 2 >= n && unit(hash(seed, 0xAB, (p * 64 + i) as u64)) < var * 0.7 {
                    deg += [1, -1, 2][(hash(seed, 0xAC, p as u64) % 3) as usize];
                }
                if answer && i + 1 == n {
                    deg = 0; // the answer comes home
                }
                let beat = base + nt.step as f64 * 0.25;
                if beat >= self.len {
                    break;
                }
                let grid = ((nt.step as usize + p * motif_steps) % 16) as u8;
                self.push(PlanEv {
                    beat,
                    len: nt.len as f64 * 0.25,
                    role: Role::Deg(deg),
                    reg: REG_MELODY,
                    vel: nt.vel,
                    accent: nt.step % 4 == 0,
                    slide: false,
                    grid,
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Note0 {
    step: u8,
    len: f32,
    deg: i8,
    vel: f32,
}

/// One seeded motif: rhythm weighted to strong beats by DENSITY, a contour (arch, rise, fall
/// or wave) walked mostly by step with MOVEMENT leaps, chord tones on strong beats and TENSION
/// allowing colour on weak ones. Returns the note count.
fn motif(out: &mut [Note0; 32], steps: usize, v: &[f32], seed: u64) -> usize {
    let mut rng = SplitMix64::new(seed);
    let dens = v[idx::DENSITY];
    let mv = v[idx::MOVEMENT];
    let tension = v[idx::TENSION];
    let shape = rng.raw() % 4;
    let mut n = 0;
    let mut onsets = [false; 32];
    for (s, o) in onsets.iter_mut().enumerate().take(steps) {
        let w = match s % 4 {
            0 => 0.9,
            2 => 0.6,
            _ => 0.28,
        };
        *o = rng.unit() < w * (0.2 + 0.8 * dens);
    }
    onsets[0] |= !onsets[2];
    let mut deg: i32 = [0, 2, 4][(rng.raw() % 3) as usize];
    let (lo, hi) = (-3 - (mv * 3.0) as i32, 7 + (mv * 4.0) as i32);
    let count = onsets[..steps].iter().filter(|x| **x).count().max(1);
    let mut k = 0;
    for s in 0..steps {
        if !onsets[s] || n >= 32 {
            continue;
        }
        let pos = k as f32 / count as f32;
        let bias = match shape {
            0 => {
                if pos < 0.5 {
                    1
                } else {
                    -1
                }
            }
            1 => 1,
            2 => -1,
            _ => {
                if (pos * 4.0) as i32 % 2 == 0 {
                    1
                } else {
                    -1
                }
            }
        };
        if k > 0 {
            let leap = rng.unit() < mv * 0.45;
            let size = if leap { 2 + (rng.raw() % 3) as i32 } else { 1 };
            let dir = if rng.unit() < 0.7 { bias } else { -bias };
            deg += dir * size;
            if rng.unit() < 0.15 {
                deg -= dir * size; // a repeated note
            }
            deg = deg.clamp(lo, hi);
        }
        let strong = s % 4 == 0;
        let chord_tone = |d: i32| {
            let r = d.rem_euclid(7);
            r == 0 || r == 2 || r == 4
        };
        if (strong && rng.unit() >= tension * 0.3) || (!strong && rng.unit() >= tension) {
            // land on the nearest chord tone
            let mut best = deg;
            for dd in [0, -1, 1, -2, 2] {
                if chord_tone(deg + dd) {
                    best = deg + dd;
                    break;
                }
            }
            deg = best;
        }
        let mut next = s + 1;
        while next < steps && !onsets[next] {
            next += 1;
        }
        let len = ((next - s) as f32 * 0.85).clamp(0.5, 4.0);
        out[n] = Note0 { step: s as u8, len, deg: deg as i8, vel: if strong { 0.9 } else { 0.72 } };
        n += 1;
        k += 1;
    }
    n
}

/// Hook score of a melody plan, its five parts 0..1 each: repetition with change, singable
/// range, contour clarity, chord tones on strong beats, a repeated rhythmic cell. Off the
/// audio thread.
pub fn hook_score(p: &Plan) -> ([f32; 5], f32) {
    let ev: Vec<&PlanEv> = p.ev[..p.n].iter().filter(|e| e.reg == REG_MELODY).collect();
    if ev.len() < 3 {
        return ([0.0; 5], 0.0);
    }
    let degs: Vec<i32> = ev.iter().map(|e| if let Role::Deg(d) = e.role { d as i32 } else { 0 }).collect();
    // 1. repetition with change: rhythm of bar 1 vs bar 2 (sweet spot 60..90 % alike)
    let bar_of = |b: u32| -> [bool; 16] {
        let mut r = [false; 16];
        for e in &ev {
            if (e.beat / 4.0) as u32 == b {
                r[((e.beat * 4.0) as usize) % 16] = true;
            }
        }
        r
    };
    let (a, b) = (bar_of(0), bar_of(1));
    let same = a.iter().zip(&b).filter(|(x, y)| x == y).count() as f32 / 16.0;
    let rep = 1.0 - ((same - 0.78).abs() / 0.4).min(1.0);
    // 2. range: within a ninth is singable
    let span = degs.iter().max().unwrap() - degs.iter().min().unwrap();
    let range = if span <= 8 { 1.0 } else { (1.0 - (span - 8) as f32 / 6.0).max(0.0) };
    // 3. contour clarity: moves that keep their direction
    let mut keep = 0;
    let mut moves = 0;
    for w in degs.windows(3) {
        let (d1, d2) = (w[1] - w[0], w[2] - w[1]);
        if d1 != 0 && d2 != 0 {
            moves += 1;
            if d1.signum() == d2.signum() {
                keep += 1;
            }
        }
    }
    let contour = if moves == 0 { 0.5 } else { (keep as f32 / moves as f32 * 1.4).min(1.0) };
    // 4. chord tones on strong beats
    let strong: Vec<i32> = ev.iter().zip(&degs).filter(|(e, _)| e.grid % 4 == 0).map(|(_, d)| d.rem_euclid(7)).collect();
    let landing =
        if strong.is_empty() { 0.0 } else { strong.iter().filter(|d| [0, 2, 4].contains(*d)).count() as f32 / strong.len() as f32 };
    // 5. a repeated 4-step cell inside the first bar
    let cells: Vec<[bool; 4]> = (0..4).map(|q| [a[q * 4], a[q * 4 + 1], a[q * 4 + 2], a[q * 4 + 3]]).collect();
    let mut cell = 0.0f32;
    for i in 0..4 {
        for j in i + 1..4 {
            if cells[i] == cells[j] && cells[i].iter().filter(|x| **x).count() >= 2 {
                cell = 1.0;
            }
        }
    }
    let parts = [rep, range, contour, landing, cell];
    let total = rep * 0.25 + range * 0.15 + contour * 0.2 + landing * 0.25 + cell * 0.15;
    (parts, total)
}

/// Melody's Seed press: plans `n` candidates (seeds `seed`, `seed + 1`, ...) and returns the
/// seed with the best hook score and its parts, so the face can show what makes it a hook.
/// Off the audio thread.
pub fn best_hook(v: &[f32], input: &PlanInput, n: u32) -> (u32, [f32; 5], f32) {
    let mut vv = v.to_vec();
    let base = v[super::params::idx::SEED] as u32;
    let mut best = (base, [0.0; 5], -1.0);
    let mut p = Box::<Plan>::default();
    for i in 0..n.max(1) {
        let seed = (base + i) % 10_000;
        vv[super::params::idx::SEED] = seed as f32;
        vv[super::params::idx::GEN] = 3.0;
        p.build(&vv, input);
        let (parts, total) = hook_score(&p);
        if total > best.2 {
            best = (seed, parts, total);
        }
    }
    best
}

/// The Pocket meter: the share of bass notes that start on a kick 16th (0 = never collide).
pub fn pocket(p: &Plan, kick: u16) -> f32 {
    let bass: Vec<&PlanEv> = p.ev[..p.n].iter().filter(|e| e.reg == REG_BASS).collect();
    if bass.is_empty() {
        return 0.0;
    }
    let hit = bass.iter().filter(|e| kick & (1 << (e.grid % 16)) != 0 && (e.beat * 4.0 - (e.beat * 4.0).round()).abs() < 1e-6).count();
    hit as f32 / bass.len() as f32
}
