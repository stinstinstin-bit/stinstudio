//! What Chop Multi's zones play beyond a Keys channel's (`sfz::parse_chop` maps): the loop list
//! (up to four loops per zone, forward, ping-pong or backward, each always on, while the key is
//! held or after the release, with a repeat count and a click-free equal-power crossfade), the
//! drawn (flex) envelopes (level, pan, pitch, cutoff), and the interpolation choice (Eco linear,
//! Quality cubic, Best 8-point sinc). Zones are prepared in [`crate::keys::KeysBank::build`] off
//! the audio thread; the per-voice state ([`LoopRun`], [`FlexRun`]) is plain data inside
//! [`crate::keys::VoiceX`], so nothing here allocates on the audio thread.

use crate::dsp::suite::chop::read::Sinc;
use crate::keys::Pcm;
use crate::sfz::{self, LoopMode, LoopType};

/// Interpolation choices (Chop's Interpolation row).
pub const Q_ECO: u8 = 0;
pub const Q_QUALITY: u8 = 1;
pub const Q_BEST: u8 = 2;

/// One loop of a zone, ready to play: frames `start..end` (`end` exclusive), when it loops
/// (`Continuous` always, `Sustain` while the key is held, `Release` once the note is released),
/// its direction, repeats (0 = endless) and crossfade in frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZLoop {
    pub start: f64,
    pub end: f64,
    pub play: LoopMode,
    pub kind: LoopType,
    pub count: u32,
    pub xf: f64,
}

impl ZLoop {
    #[inline]
    fn len(&self) -> f64 {
        self.end - self.start
    }

    #[inline]
    fn active(&self, released: bool) -> bool {
        match self.play {
            LoopMode::Sustain => !released,
            LoopMode::Release => released,
            _ => true,
        }
    }
}

/// The loop list of a region (`None`: the region loops as a Keys channel's do, through the
/// zone's single `loop_start`/`loop_len`, exactly as before). `frames` is the recording's
/// length, `end` one past the last frame the zone plays.
pub fn loops_of(r: &sfz::Region, sr: u32, end: f64) -> Option<Box<[ZLoop]>> {
    let first_looping = matches!(r.loop_mode, LoopMode::Continuous | LoopMode::Sustain | LoopMode::Release);
    let advanced = r.loop_type != LoopType::Forward
        || r.loop_count != 0
        || r.loop_crossfade > 0.0
        || r.loop_mode == LoopMode::Release
        || !r.loops.is_empty();
    if !advanced {
        return None;
    }
    let mut out: Vec<ZLoop> = vec![];
    let mut push = |play: LoopMode, start: u64, end_incl: u64, kind: LoopType, count: u32, xf_s: f32| {
        let e = (end_incl as f64 + 1.0).min(end);
        let s = (start as f64).min(e);
        if e - s < 2.0 {
            return;
        }
        // a forward loop's end blends into the frames before its start; a backward loop's start
        // (read backwards) into the frames past its end; a ping-pong loop turns without a jump
        let xf = match kind {
            LoopType::Forward => (xf_s as f64 * sr as f64).min(s).min((e - s) * 0.5).max(0.0).floor(),
            LoopType::Backward => (xf_s as f64 * sr as f64).min(end - e).min((e - s) * 0.5).max(0.0).floor(),
            _ => 0.0,
        };
        out.push(ZLoop { start: s, end: e, play, kind, count, xf });
    };
    if first_looping {
        if let Some(le) = r.loop_end {
            push(r.loop_mode, r.loop_start, le, r.loop_type, r.loop_count, r.loop_crossfade);
        }
    }
    for l in r.loops.iter().take(sfz::MAX_LOOPS - 1) {
        push(l.mode, l.start, l.end, l.kind, l.count, l.crossfade);
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out.truncate(sfz::MAX_LOOPS);
    Some(out.into_boxed_slice())
}

/// A voice's place in its zone's loop list: the loop it plays or heads for, the passes it has
/// made of it, and whether the crossfade into its next pass has been decided (0 not yet, 1 it
/// wraps, 2 it plays on).
#[derive(Clone, Copy, Debug, Default)]
pub struct LoopRun {
    li: u8,
    n: u32,
    xf: u8,
}

impl LoopRun {
    /// A note starting at frame `pos`: the first loop still ahead of it.
    pub fn start(loops: &[ZLoop], pos: f64) -> LoopRun {
        let mut r = LoopRun::default();
        r.skip(loops, pos);
        r
    }

    fn skip(&mut self, loops: &[ZLoop], pos: f64) {
        while (self.li as usize) < loops.len() && loops[self.li as usize].end <= pos {
            self.li += 1;
        }
        self.n = 0;
        self.xf = 0;
    }

    /// Moves the read point through the loops before a sample is read: wraps a forward loop,
    /// bounces a ping-pong one, leaves a loop whose repeats are done or whose time is over
    /// (`released`: the note has ended). `back`: the voice reads backwards. RT-safe.
    #[inline]
    pub fn step(&mut self, loops: &[ZLoop], pos: &mut f64, back: &mut bool, released: bool) {
        let Some(l) = loops.get(self.li as usize).copied() else { return };
        let more = l.count == 0 || self.n < l.count;
        let hi = l.end - 1.0;
        if !*back {
            match l.kind {
                LoopType::Forward => {
                    if l.xf > 0.0 && self.xf == 0 && *pos >= l.end - l.xf {
                        // decided as the crossfade starts, so a release inside it cannot step
                        self.xf = if l.active(released) && more { 1 } else { 2 };
                    }
                    if *pos >= l.end {
                        let wrap = if l.xf > 0.0 { self.xf == 1 } else { l.active(released) && more };
                        if wrap {
                            *pos -= l.len() * ((*pos - l.start) / l.len()).floor();
                            self.n = self.n.saturating_add(1);
                            self.xf = 0;
                        } else {
                            self.li += 1;
                            self.skip(loops, *pos);
                        }
                    }
                }
                _ => {
                    if *pos > hi {
                        if l.active(released) && more {
                            *pos = (2.0 * hi - *pos).max(l.start);
                            *back = true;
                        } else {
                            self.li += 1;
                            self.skip(loops, *pos);
                        }
                    }
                }
            }
        } else if l.kind == LoopType::Backward && l.xf > 0.0 && self.xf == 0 && *pos < l.start + l.xf && *pos >= l.start {
            // decided as the crossfade starts (as a forward loop's), so a release inside it cannot step
            self.xf = if l.active(released) && (l.count == 0 || self.n.saturating_add(1) < l.count) { 1 } else { 2 };
        } else if *pos < l.start {
            match l.kind {
                LoopType::Backward => {
                    self.n = self.n.saturating_add(1);
                    let wrap = if l.xf > 0.0 { self.xf == 1 } else { l.active(released) && (l.count == 0 || self.n < l.count) };
                    self.xf = 0;
                    if wrap {
                        *pos += hi - l.start;
                    } else {
                        // done: on past the loop's end
                        *pos = l.end + (l.start - *pos);
                        *back = false;
                        self.li += 1;
                        self.skip(loops, *pos);
                    }
                }
                _ => {
                    *pos = (2.0 * l.start - *pos).min(hi);
                    *back = false;
                    self.n = self.n.saturating_add(1);
                }
            }
        }
    }

    /// The crossfade at `pos` (`back`: the voice reads backwards): the frame to blend in (a
    /// loop's length away, where the read point lands after the wrap) and the weights of the two
    /// (equal power), or `None` outside a crossfade.
    #[inline]
    pub fn xfade(&self, loops: &[ZLoop], pos: f64, back: bool) -> Option<(f64, f32, f32)> {
        let l = loops.get(self.li as usize)?;
        if self.xf != 1 || l.xf <= 0.0 {
            return None;
        }
        let t = match (l.kind, back) {
            (LoopType::Forward, false) if pos >= l.end - l.xf && pos < l.end => ((pos - (l.end - l.xf)) / l.xf) as f32,
            (LoopType::Backward, true) if pos >= l.start && pos < l.start + l.xf => ((l.start + l.xf - pos) / l.xf) as f32,
            _ => return None,
        };
        let a = t * std::f32::consts::FRAC_PI_2;
        let other = if back { pos + (l.end - 1.0 - l.start) } else { pos - l.len() };
        Some((other, a.cos(), a.sin()))
    }
}

/// A drawn envelope ready to play: points as (seconds from the point before, level, bend for
/// [`crate::synth::curve`]), the sustain point, and what it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct ZFlex {
    pub pts: Box<[(f32, f32, f32)]>,
    pub sustain: u8,
    pub amp: bool,
    pub pan: f32,
    pub pitch: f32,
    pub cutoff: f32,
}

impl ZFlex {
    /// The envelope plays on after the release (points past the sustain point).
    pub fn releases(&self) -> bool {
        (self.sustain as usize) + 1 < self.pts.len()
    }
}

/// The drawn envelopes of a region, at most [`sfz::MAX_FLEX`], the amplitude one first.
pub fn flex_of(r: &sfz::Region) -> Box<[ZFlex]> {
    let mut v: Vec<ZFlex> = r
        .flex
        .iter()
        .filter(|e| e.on())
        .map(|e| ZFlex {
            pts: e.points.iter().map(|p| (p.time.max(0.0), p.level, crate::synth::bend(p.shape))).collect(),
            sustain: e.sustain.min(e.points.len().saturating_sub(1) as u8),
            amp: e.amp,
            pan: e.pan,
            pitch: e.pitch,
            cutoff: e.cutoff,
        })
        .collect();
    // one amplitude envelope (the first)
    let mut seen = false;
    for e in &mut v {
        if e.amp {
            if seen {
                e.amp = false;
            }
            seen = true;
        }
    }
    v.sort_by_key(|e| !e.amp);
    v.truncate(sfz::MAX_FLEX);
    v.into_boxed_slice()
}

/// A drawn envelope as a voice runs it: the point it heads for, samples into that segment, the
/// level it started the segment from, its level now, and whether the release has begun.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlexRun {
    seg: u8,
    t: u32,
    from: f32,
    pub lvl: f32,
    rel: bool,
    pub done: bool,
}

impl FlexRun {
    pub fn start(e: &ZFlex) -> FlexRun {
        let l0 = e.pts.first().map_or(0.0, |p| p.1);
        FlexRun { from: l0, lvl: l0, ..Default::default() }
    }

    /// One sample; `released`: the note has ended. RT-safe.
    #[inline]
    pub fn tick(&mut self, e: &ZFlex, sr: f32, released: bool) -> f32 {
        let n = e.pts.len();
        if released && !self.rel {
            self.rel = true;
            // before or holding at the sustain point: the release segments start from here
            if (self.seg as usize) <= e.sustain as usize + 1 {
                self.seg = e.sustain + 1;
                self.t = 0;
                self.from = self.lvl;
            }
        }
        loop {
            let s = self.seg as usize;
            if s >= n {
                self.lvl = e.pts.get(n.wrapping_sub(1)).map_or(0.0, |p| p.1);
                self.done = true;
                break;
            }
            if !self.rel && s > e.sustain as usize {
                self.lvl = e.pts[e.sustain as usize].1;
                break;
            }
            let (time, to, g) = e.pts[s];
            let len = (time * sr) as u32;
            if self.t < len {
                let x = self.t as f32 / len as f32;
                self.lvl = self.from + (to - self.from) * crate::synth::curve(x, g);
                break;
            }
            self.lvl = to;
            self.from = to;
            self.seg += 1;
            self.t = 0;
        }
        self.t = self.t.saturating_add(1);
        self.lvl
    }
}

/// The sinc table Best reads with, shared by every bank (made off the audio thread when the
/// first bank is built).
pub fn sinc() -> &'static Sinc {
    static T: std::sync::OnceLock<Sinc> = std::sync::OnceLock::new();
    T.get_or_init(Sinc::new)
}

impl Pcm {
    /// Frame `f` (−1 ..= resident + 1 held), channel `c`; 0 outside.
    #[inline]
    fn tap(&self, f: i64, c: usize) -> f32 {
        let ch = self.channels as usize;
        if f < -1 || f > self.resident as i64 + 1 {
            return 0.0;
        }
        let k = (f + 1) as usize * ch + c;
        self.data.get(k).map_or(0.0, |x| *x as f32 * (1.0 / 32768.0))
    }

    /// Frame `pos` (fractional) read with interpolation `q` ([`Q_ECO`] linear, [`Q_QUALITY`]
    /// cubic exactly as [`Pcm::sample`], [`Q_BEST`] 8-point sinc). RT-safe.
    #[inline]
    pub fn sample_q(&self, pos: f64, q: u8) -> (f32, f32) {
        if q == Q_QUALITY {
            return self.sample(pos);
        }
        if pos < 0.0 || pos >= self.resident as f64 {
            return (0.0, 0.0);
        }
        let i = pos as i64;
        let x = (pos - i as f64) as f32;
        let two = self.channels == 2;
        if q == Q_ECO {
            let side = |c: usize| {
                let (a, b) = (self.tap(i, c), self.tap(i + 1, c));
                a + (b - a) * x
            };
            let l = side(0);
            return (l, if two { side(1) } else { l });
        }
        let s = sinc();
        let w = s.row(x);
        let side = |c: usize| {
            let mut o = 0f32;
            for (k, wk) in w.iter().enumerate() {
                o += wk * self.tap(i - 3 + k as i64, c);
            }
            o
        };
        let l = side(0);
        (l, if two { side(1) } else { l })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lp(start: f64, end: f64, play: LoopMode, kind: LoopType, count: u32, xf: f64) -> ZLoop {
        ZLoop { start, end, play, kind, count, xf }
    }

    #[test]
    fn ping_pong_bounces_without_a_jump() {
        let loops = [lp(100.0, 200.0, LoopMode::Continuous, LoopType::Alternate, 0, 0.0)];
        let (mut pos, mut back) = (90.0, false);
        let mut run = LoopRun::start(&loops, pos);
        let mut last = pos;
        for _ in 0..1000 {
            run.step(&loops, &mut pos, &mut back, false);
            assert!((pos - last).abs() <= 1.0 + 1e-9, "the read point steps at most one frame: {last} -> {pos}");
            assert!(pos <= 199.0 + 1e-9);
            last = pos;
            pos += if back { -0.75 } else { 0.75 };
        }
    }

    #[test]
    fn a_sustain_loop_lets_go_on_release_and_a_release_loop_takes_over() {
        let loops = [
            lp(100.0, 200.0, LoopMode::Sustain, LoopType::Forward, 0, 0.0),
            lp(400.0, 500.0, LoopMode::Release, LoopType::Forward, 0, 0.0),
        ];
        let (mut pos, mut back) = (0.0, false);
        let mut run = LoopRun::start(&loops, pos);
        for _ in 0..2000 {
            run.step(&loops, &mut pos, &mut back, false);
            pos += 1.0;
        }
        assert!(pos < 201.0, "held: in the sustain loop");
        for _ in 0..5000 {
            run.step(&loops, &mut pos, &mut back, true);
            pos += 1.0;
        }
        assert!((400.0..=500.0).contains(&pos), "released: rings in the release loop ({pos})");
    }

    #[test]
    fn a_backward_loop_crossfades_into_its_wrap() {
        // frames 100..200 read backwards; 20 frames of crossfade before the start, blending in
        // the frames past the end the read point lands on after the wrap
        let loops = [lp(100.0, 200.0, LoopMode::Continuous, LoopType::Backward, 0, 20.0)];
        let (mut pos, mut back) = (150.0, true);
        let mut run = LoopRun::start(&loops, pos);
        let mut seen = 0;
        for _ in 0..400 {
            run.step(&loops, &mut pos, &mut back, false);
            if let Some((other, wo, wi)) = run.xfade(&loops, pos, back) {
                seen += 1;
                assert!((wo * wo + wi * wi - 1.0).abs() < 1e-5, "equal power");
                assert!((other - (pos + 99.0)).abs() < 1e-9 && other < 220.0);
                if pos < 100.5 {
                    assert!(wi > 0.99, "at the start it is the other side's frame: {wi}");
                }
            }
            assert!(back && (99.0..=199.0).contains(&pos), "{pos}");
            pos -= 1.0;
        }
        assert!(seen >= 3 * 20, "every pass crossfades: {seen}");
        // a counted backward loop: its last pass plays no crossfade and goes on forwards
        let loops = [lp(100.0, 200.0, LoopMode::Continuous, LoopType::Backward, 2, 20.0)];
        let (mut pos, mut back) = (199.0, true);
        let mut run = LoopRun::start(&loops, pos);
        let mut fades = 0;
        for _ in 0..300 {
            run.step(&loops, &mut pos, &mut back, false);
            fades += usize::from(run.xfade(&loops, pos, back).is_some());
            pos += if back { -1.0 } else { 1.0 };
        }
        assert!(!back && pos > 200.0, "done: on past the loop");
        assert_eq!(fades, 20, "one wrap, one crossfade");
    }

    #[test]
    fn a_counted_loop_plays_its_repeats_then_goes_on() {
        let loops = [lp(10.0, 20.0, LoopMode::Continuous, LoopType::Forward, 3, 0.0)];
        let (mut pos, mut back) = (0.0, false);
        let mut run = LoopRun::start(&loops, pos);
        let mut n = 0;
        while pos < 100.0 && n < 1000 {
            run.step(&loops, &mut pos, &mut back, false);
            pos += 1.0;
            n += 1;
        }
        // 10 frames in, 4 passes of 10, then 80 frames to the end
        assert_eq!(n, 10 + 30 + 90);
    }

    #[test]
    fn the_flex_envelope_holds_at_its_sustain_point_and_releases() {
        let e = ZFlex {
            pts: vec![(0.0, 0.0, 1.0), (0.01, 1.0, 1.0), (0.01, 0.5, 1.0), (0.02, 0.0, 1.0)].into(),
            sustain: 2,
            amp: true,
            pan: 0.0,
            pitch: 0.0,
            cutoff: 0.0,
        };
        let sr = 1000.0;
        let mut r = FlexRun::start(&e);
        let v: Vec<f32> = (0..40).map(|_| r.tick(&e, sr, false)).collect();
        assert!((v[10] - 1.0).abs() < 1e-6, "peak after 10 ms: {}", v[10]);
        assert!((v[39] - 0.5).abs() < 1e-6, "holds at the sustain point");
        let w: Vec<f32> = (0..30).map(|_| r.tick(&e, sr, true)).collect();
        assert!((w[10] - 0.25).abs() < 0.03, "halfway down the release: {}", w[10]);
        assert!(r.done && w[29] == 0.0);
    }

    #[test]
    fn eco_and_best_read_a_ramp_where_it_is() {
        let a = crate::sources::Audio::from_stereo((0..400).flat_map(|i| [i as f32 / 1000.0, 0.0]).collect(), 48_000, 1);
        let p = Pcm::from_audio(&a);
        for q in [Q_ECO, Q_QUALITY, Q_BEST] {
            let (l, _) = p.sample_q(100.25, q);
            assert!((l - 0.10025).abs() < 2e-4, "q {q}: {l}");
        }
        assert_eq!(p.sample_q(10.5, Q_QUALITY), p.sample(10.5));
    }
}
