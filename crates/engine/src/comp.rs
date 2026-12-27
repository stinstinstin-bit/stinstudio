//! Playing a comp: the regions of a [`Comp`] resolved off-thread into segments the
//! audio thread (and the offline renderer, and "flatten") can mix without allocating.
//!
//! Every region boundary is an equal-power crossfade centred on the boundary: the
//! outgoing segment fades with `cos`, the incoming one with `sin`, so the summed
//! power stays constant and nothing clicks. A boundary next to silence is a short
//! fade of the same length. Takes are never cut, so both sides of a crossfade read
//! real audio past the boundary.

use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use crate::engine::tempo::TempoMap;
use crate::model::{Clip, ClipKind, Comp, Id, Project, Take, DEFAULT_XFADE};
use crate::sources::Audio;

/// One region of a comp, with its fades, in comp beats.
pub struct CompSeg {
    pub audio: Arc<Audio>,
    /// Gain starts rising here (`from − xin/2`).
    pub a: f64,
    /// Gain is zero again from here on (`to + xout/2`).
    pub b: f64,
    /// Fade-in / fade-out lengths in beats (0 = hard edge at `from` / `to`).
    pub xin: f64,
    pub xout: f64,
    take_start: f64,
    /// Source offset in beats at the take's start tempo.
    offset: f64,
}

impl CompSeg {
    /// A single unshifted, unfaded source can use the same timeline declicking as a plain audio clip.
    pub(crate) fn plays_original(&self, from: f64, to: f64) -> bool {
        self.take_start == 0.0 && self.offset == 0.0 && self.xin == 0.0 && self.xout == 0.0 && self.a <= from && self.b + 1e-6 >= to
    }
}

/// A comp ready to play. Segments are sorted by `a`.
pub struct CompRt {
    pub segs: Vec<CompSeg>,
}

impl CompRt {
    /// Adds audio starting at song time `from` (seconds). `origin` is the timeline
    /// beat corresponding to comp beat zero. Tempo lookups stay outside the sample loop.
    pub(crate) fn render_add(&self, from: f64, origin: f64, sr: f64, l: &mut [f32], r: &mut [f32], tempo: &TempoMap) {
        let n = l.len().min(r.len());
        if n == 0 || sr <= 0.0 {
            return;
        }
        let frame = |beat| (tempo.seconds_at(origin + beat) - from) * sr;
        // Skip segments outside the block before doing the remaining tempo conversions.
        let beat0 = tempo.beat_at(from) - origin;
        let beat1 = tempo.beat_at(from + n as f64 / sr) - origin;
        for s in &self.segs {
            if s.b <= beat0 || s.a >= beat1 {
                continue;
            }
            let a = frame(s.a);
            let b = frame(s.b);
            let i0 = ((a - 1e-8).ceil().max(0.0) as usize).min(n);
            let i1 = ((b - 1e-8).ceil().max(0.0) as usize).min(n);
            let xin = if s.xin > 0.0 { frame(s.a + s.xin) - a } else { 0.0 };
            let xout = if s.xout > 0.0 { b - frame(s.b - s.xout) } else { 0.0 };
            let offset_sec = s.offset * (60.0 / tempo.bpm_at(origin + s.take_start));
            let src0 = offset_sec * sr - frame(s.take_start);
            let ratio = f64::from(s.audio.sr) / sr;
            // A slipped take can begin with silence. Fade in as it reaches the file
            // so a nonzero first sample does not click inside the comp region.
            let lead_fade = if s.offset < 0.0 { 0.004 * sr } else { 0.0 };
            for i in i0..i1 {
                let f = i as f64;
                let mut gain = 1.0;
                if xin > 0.0 && f < a + xin {
                    gain *= (((f - a) / xin).max(0.0) * FRAC_PI_2).sin();
                }
                if xout > 0.0 && f > b - xout {
                    gain *= (((b - f) / xout).max(0.0) * FRAC_PI_2).sin();
                }
                let source_frame = f + src0;
                if lead_fade > 0.0 && source_frame < lead_fade {
                    gain *= (source_frame / lead_fade).max(0.0);
                }
                let pos = source_frame * ratio;
                let (x, y) = s.audio.sample(if pos.abs() < 1e-8 { 0.0 } else { pos });
                l[i] += x * gain as f32;
                r[i] += y * gain as f32;
            }
        }
    }
}

/// Resolves a comp. `audition` plays one whole take instead of the comp.
/// Regions whose take has no loaded audio are silent.
pub(crate) fn build(comp: &Comp, tempo: &TempoMap, audition: Option<Id>, audio: &HashMap<Id, Arc<Audio>>) -> CompRt {
    let mut segs = vec![];
    if let Some(t) = audition.and_then(|id| comp.take(id)) {
        if let Some(a) = audio.get(&t.source) {
            segs.push(CompSeg { audio: a.clone(), a: t.start, b: t.end(), xin: 0.0, xout: 0.0, take_start: t.start, offset: t.offset });
        }
        return CompRt { segs };
    }
    let rs = &comp.regions;
    // xfade seconds at a region's own position: seconds → beats through the map
    let to_beats = |at: f64, s: f32| (tempo.beat_at(tempo.seconds_at(at) + s as f64) - at).max(0.0);
    let def = comp.xfade;
    let adjacent = |i: usize| i + 1 < rs.len() && (rs[i + 1].from - rs[i].to).abs() < 1e-9;
    let len = |i: usize| rs[i].to - rs[i].from;
    // fade length at each region's start: shared with the previous region when they
    // touch, and never longer than either side (so both halves of every fade fit)
    let fade_in: Vec<f64> = (0..rs.len())
        .map(|i| {
            let x = to_beats(rs[i].from, rs[i].xfade.unwrap_or(def)).min(len(i));
            if i > 0 && adjacent(i - 1) {
                x.min(len(i - 1))
            } else {
                x
            }
        })
        .collect();
    for (i, r) in rs.iter().enumerate() {
        let Some(t) = comp.take(r.take) else { continue };
        let Some(a) = audio.get(&t.source) else { continue };
        let xin = fade_in[i];
        let xout = if adjacent(i) { fade_in[i + 1] } else { to_beats(r.from, r.xfade.unwrap_or(def)).min(len(i)) };
        segs.push(CompSeg {
            audio: a.clone(),
            a: r.from - xin / 2.0,
            b: r.to + xout / 2.0,
            xin,
            xout,
            take_start: t.start,
            offset: t.offset,
        });
    }
    segs.sort_by(|x, y| x.a.total_cmp(&y.a));
    CompRt { segs }
}

/// Puts freshly recorded passes — `(source, timeline start, length, source offset)` in
/// beats, oldest first — on `track`. The offset skips a loop pass's lead-in handle: its
/// file also holds the audio recorded around the loop range (see `finalize_take`), so
/// crossfades and slipped takes read what was really sung there:
///
/// * over a comp clip: they become new takes of its comp (the clip grows to show them);
/// * over plain audio clips (an earlier single take): those become the first takes of a
///   new comp, the passes the next ones — recording never overwrites;
/// * elsewhere: one pass is an ordinary audio clip, several passes make a new comp.
///
/// The newest take becomes active: the comp plays it over its whole range (a last pass
/// cut short by Stop leaves the rest of the range to the pass before it).
pub fn land_takes(p: &mut Project, track: u32, passes: &[(Id, f64, f64, f64)]) {
    if passes.is_empty() {
        return;
    }
    let r0 = passes.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
    let r1 = passes.iter().map(|x| x.1 + x.2).fold(f64::NEG_INFINITY, f64::max);
    let overlaps = |c: &Clip| c.track == track && c.start < r1 - 1e-9 && c.start + c.len > r0 + 1e-9;

    // 1. recording over a comp: more takes for it
    let hit = p.clips.iter().position(|c| c.kind == ClipKind::Comp && overlaps(c) && p.comps.iter().any(|x| x.id == c.source));
    if let Some(ci) = hit {
        let comp_id = p.clips[ci].source;
        let origin = p.clips[ci].start - p.clips[ci].offset;
        let mut comp = p.comps.iter().find(|x| x.id == comp_id).unwrap().clone();
        let mut fresh = vec![];
        for &(src, start, len, offset) in passes {
            let id = p.alloc_id();
            fresh.push(id);
            comp.takes.push(Take {
                id,
                name: format!("Take {}", comp.takes.len() + 1),
                source: src,
                start: start - origin,
                len,
                offset,
                color: None,
            });
        }
        // comp time stays ≥ 0: shift it (and every clip playing it) when a take starts earlier
        let lo = comp.extent().0;
        if lo < 0.0 {
            shift(&mut comp, -lo);
            for c in p.clips.iter_mut().filter(|c| c.kind == ClipKind::Comp && c.source == comp_id) {
                c.offset -= lo;
            }
        }
        // oldest first, so the newest pass plays wherever it has audio (a pass cut
        // short by Stop leaves the rest of the range to the pass before it)
        for id in fresh {
            let t = comp.take(id).unwrap().clone();
            comp.write(id, t.start, t.end());
        }
        let c = &mut p.clips[ci];
        let (ns, ne) = (c.start.min(r0), (c.start + c.len).max(r1));
        c.offset -= c.start - ns;
        c.start = ns;
        c.len = ne - ns;
        *p.comps.iter_mut().find(|x| x.id == comp_id).unwrap() = comp;
        return;
    }

    // 2. recording over plain audio clips: they become the first takes
    let mut old: Vec<Clip> = p
        .clips
        .iter()
        .filter(|c| {
            c.kind == ClipKind::Audio
                && overlaps(c)
                && !c.rev
                && !c.norm
                && !c.polarity
                && !c.swap_stereo
                && c.warp.is_empty()
                && c.tune.as_ref().is_none_or(|t| t.notes.is_empty() && t.pencil.is_empty())
        })
        .cloned()
        .collect();
    old.sort_by(|a, b| a.start.total_cmp(&b.start));
    if old.is_empty() && passes.len() == 1 {
        let (src, start, len, offset) = passes[0];
        let id = p.alloc_id();
        p.clips.push(Clip {
            id,
            track,
            start,
            len,
            offset,
            kind: ClipKind::Audio,
            source: src,
            muted: false,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            pan: 0.0,
            norm: false,
            rev: false,
            tune: None,
            stretch: 1.0,
            resample: false,
            stretch_mode: Default::default(),
            stretch_amount: crate::model::STRETCH_AMOUNT,
            follow_tempo: true,
            pitch: 0.0,
            insert: None,
            root: crate::model::CLIP_ROOT,
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            group: None,
        });
        return;
    }
    // (source, timeline start, len, source offset)
    let mut all: Vec<(Id, f64, f64, f64)> = old.iter().map(|c| (c.source, c.start, c.len, c.offset)).collect();
    all.extend(passes.iter().copied());
    let origin = all.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
    let end = all.iter().map(|x| x.1 + x.2).fold(f64::NEG_INFINITY, f64::max);
    let id = p.alloc_id();
    let mut comp = Comp { id, name: format!("Comp {}", p.comps.len() + 1), takes: vec![], regions: vec![], xfade: DEFAULT_XFADE };
    for (k, &(src, start, len, offset)) in all.iter().enumerate() {
        let tid = p.alloc_id();
        comp.takes.push(Take { id: tid, name: format!("Take {}", k + 1), source: src, start: start - origin, len, offset, color: None });
    }
    // what played before, then each pass on top, oldest first: the newest plays
    // wherever it has audio
    for t in comp.takes.clone() {
        comp.write(t.id, t.start, t.end());
    }
    let (gain, pan) = old.first().map(|c| (c.gain, c.pan)).unwrap_or((0.0, 0.0));
    let gone: Vec<Id> = old.iter().map(|c| c.id).collect();
    p.clips.retain(|c| !gone.contains(&c.id));
    let cid = p.alloc_id();
    p.clips.push(Clip {
        id: cid,
        track,
        start: origin,
        len: end - origin,
        offset: 0.0,
        kind: ClipKind::Comp,
        source: id,
        muted: false,
        gain,
        fade_in: 0.0,
        fade_out: 0.0,
        pan,
        norm: false,
        rev: false,
        tune: None,
        stretch: 1.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: crate::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: crate::model::CLIP_ROOT,
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        group: None,
    });
    p.comps.push(comp);
}

/// Moves everything in a comp `d` beats later in comp time.
fn shift(comp: &mut Comp, d: f64) {
    for t in comp.takes.iter_mut() {
        t.start += d;
    }
    for r in comp.regions.iter_mut() {
        r.from += d;
        r.to += d;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CompRegion, TempoPoint};

    #[test]
    fn handled_takes_read_contiguous_audio_through_a_tempo_step_and_crossfade() {
        let sr = 1_000;
        let tempo = TempoMap::compile(&[TempoPoint { beat: 10.0, bpm: 60.0, ramp: false }], 120.0);
        let data = (0..5_000).flat_map(|i| [i as f32 / 5_000.0; 2]).collect();
        let audio = HashMap::from([(1, Arc::new(Audio::from_stereo(data, sr, 1)))]);
        let take = Take { id: 2, name: String::new(), source: 1, start: 0.0, len: 4.0, offset: 2.0, color: None };
        let comp = Comp {
            id: 4,
            name: String::new(),
            takes: vec![take.clone(), Take { id: 3, ..take }],
            regions: vec![CompRegion { take: 2, from: 0.0, to: 2.0, xfade: None }, CompRegion { take: 3, from: 2.0, to: 4.0, xfade: None }],
            xfade: 0.04,
        };
        let start = tempo.seconds_at(10.0) - 0.1;
        let mut l = [0.0; 200];
        let mut r = l;
        build(&comp, &tempo, Some(2), &audio).render_add(start, 8.0, f64::from(sr), &mut l, &mut r, &tempo);
        for (i, &v) in l.iter().enumerate() {
            assert!((v - (1900 + i) as f32 / 5000.0).abs() < 1e-6, "source frame discontinuity at {i}: {v}");
        }
        l.fill(0.0);
        r.fill(0.0);
        build(&comp, &tempo, None, &audio).render_add(start, 8.0, f64::from(sr), &mut l, &mut r, &tempo);
        assert!((l[100] - 0.4 * 2f32.sqrt()).abs() < 0.02, "crossfade uses both source handles: {}", l[100]);
        assert!(l.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 0.03), "crossfade discontinuity");
    }
}
