import { describe, expect, it } from 'vitest';
import type { Id, Project } from '../api/types';
import { applyAll } from './applyOps';
import { newClip } from './clipOps';
import { emptyProject } from './factory';
import { asInstrumentTrack, isClipPattern, listedPatterns } from './instrumentTracks';
import { slideOn, slidePairs } from './slideBass';
import { isHitChannel, keyAtY, LaneGesture, laneNotes, laneRows, rowBox, type NewNote } from './timelineNotes';

let ids = 90000;
const id = () => ids++;
const bar = (b: number) => ({ start: Math.floor(b / 4 + 1e-9) * 4, len: 4 });
/** The empty song, track 0 playing its first channel (a kick). */
function song(): { p: Project; ch: Id } {
  const p = emptyProject(), ch = p.channels![0];
  return { p: applyAll(p, [{ op: 'putTrack', track: asInstrumentTrack(p.tracks[0], ch, p.tracks[0].insert || 1) }]), ch: ch.id };
}
const hit = (ch: Id, beat: number, len = 0.25, more = {}): NewNote => ({ beat, len, note: { ch, ...more } });
const edit = (p: Project, e: Parameters<LaneGesture['ops']>[0]) => applyAll(p, new LaneGesture(p, 0, bar, id).ops(e));
const beats = (p: Project) => laneNotes(p, 0).map(n => n.beat).sort((a, b) => a - b);

describe('notes straight on the timeline', () => {
  it('a hit on an empty track needs no pattern: the part is made around it, and stays out of the pattern list', () => {
    const { p, ch } = song(), listed = listedPatterns(p).length;
    const q = edit(p, { add: [hit(ch, 5)] });
    expect(beats(q)).toEqual([5]);
    const c = q.clips.find(c => c.track === 0)!;
    expect([c.start, c.len]).toEqual([4, 4]);
    expect(isClipPattern(q, c.ref)).toBe(true);
    expect(listedPatterns(q)).toHaveLength(listed);
  });

  it('hits bar after bar make one growing part; a hit further on starts another, with a gap between', () => {
    const { p, ch } = song();
    let q = edit(p, { add: [hit(ch, 0)] });
    q = edit(q, { add: [hit(ch, 4), hit(ch, 9)] });
    expect(q.clips.filter(c => c.track === 0).map(c => [c.start, c.len])).toEqual([[0, 12]]);
    q = edit(q, { add: [hit(ch, 33)] });
    expect(q.clips.filter(c => c.track === 0).map(c => [c.start, c.len])).toEqual([[0, 12], [32, 4]]);
    expect(beats(q)).toEqual([0, 4, 9, 33]);
  });

  it('a note dragged away and back leaves the song as it was', () => {
    const { p, ch } = song();
    const q = edit(p, { add: [hit(ch, 1), hit(ch, 2)] }), n = laneNotes(q, 0).find(x => x.beat === 1)!;
    const g = new LaneGesture(q, 0, bar, id);
    let r = q;
    for (const to of [3, 7, 21, 40.5, 6]) r = applyAll(r, g.ops({ remove: [n], add: [hit(ch, to)] }));
    expect(beats(r)).toEqual([2, 6]);
    expect(r.clips.filter(c => c.track === 0)).toHaveLength(1);
    r = applyAll(r, g.ops({}));
    expect(beats(r)).toEqual([1, 2]);
    expect(r.clips).toEqual(q.clips);
  });

  it('deleting the last note takes its part along, so a gap is really empty', () => {
    const { p, ch } = song();
    const q = edit(p, { add: [hit(ch, 1)] });
    const r = edit(q, { remove: laneNotes(q, 0) });
    expect(r.clips.filter(c => c.track === 0)).toHaveLength(0);
  });

  it('one hit of a repeated part changes there only', () => {
    const { p, ch } = song();
    let q = edit(p, { add: [hit(ch, 0), hit(ch, 2)] });
    // the part repeats for four bars
    q = applyAll(q, [{ op: 'putClips', clips: [{ ...q.clips.find(c => c.track === 0)!, len: 16 }] }]);
    expect(beats(q)).toEqual([0, 2, 4, 6, 8, 10, 12, 14]);
    const third = laneNotes(q, 0).find(n => n.beat === 8)!;
    expect(beats(edit(q, { remove: [third] }))).toEqual([0, 2, 4, 6, 10, 12, 14]);
    expect(beats(edit(q, { add: [hit(ch, 9)] }))).toEqual([0, 2, 4, 6, 8, 9, 10, 12, 14]);
  });

  it('a pattern other clips play too is not changed by an edit on the lane', () => {
    const { p, ch } = song();
    const pat = { id: id(), name: 'P', color: '#fff', len: 4, minLen: 4, bar: 4, notes: [{ ch, step: 0, len: 1 }] };
    const q = applyAll(p, [{ op: 'putPattern', pattern: pat }, { op: 'putClips', clips: [newClip(id(), 0, 0, 4, 'pat', pat.id), newClip(id(), 0, 8, 4, 'pat', pat.id)] }]);
    const r = edit(q, { add: [hit(ch, 1)] });
    expect(beats(r)).toEqual([0, 1, 8]);
  });

  it('a long note grows its part, up to the next one', () => {
    const { p, ch } = song();
    const q = edit(edit(p, { add: [hit(ch, 12)] }), { add: [hit(ch, 3, 20)] });
    const long = laneNotes(q, 0).find(n => n.beat === 3)!;
    expect(long.len).toBe(9);
  });

  describe('on a track that slides', () => {
    const sliding = () => {
      const { p, ch } = song(), c = p.channels!.find(c => c.id === ch)!;
      return { p: applyAll(p, [{ op: 'putChannel', channel: { ...c, func: slideOn() } }]), ch };
    };
    const shape = (p: Project) => laneNotes(p, 0).sort((a, b) => a.beat - b.beat).map(n => [n.beat, n.len, n.key]);

    it('a note stretched or moved over the next keeps both whole, and slides', () => {
      const { p, ch } = sliding();
      const q = edit(p, { add: [hit(ch, 0, 1, { p: 36 }), hit(ch, 1, 1, { p: 40 })] }), a = laneNotes(q, 0).find(n => n.beat === 0)!;
      const long = edit(q, { remove: [a], add: [hit(ch, 0, 1.5, { p: 36 })] });
      expect(shape(long)).toEqual([[0, 1.5, 36], [1, 1, 40]]);
      const moved = edit(q, { remove: [a], add: [hit(ch, 0.5, 1, { p: 36 })] });
      expect(shape(moved)).toEqual([[0.5, 1, 36], [1, 1, 40]]);
      for (const r of [long, moved]) {
        const pt = r.patterns.find(x => x.id === r.clips.find(c => c.track === 0)!.ref)!;
        expect(slidePairs(pt.notes, r.channels!.find(c => c.id === ch))).toHaveLength(1);
      }
    });

    it('a note reaching into the next part joins the two; dragged back, both are as they were', () => {
      const { p, ch } = sliding();
      let q = edit(p, { add: [hit(ch, 0, 1, { p: 36 })] });
      q = edit(q, { add: [hit(ch, 8, 1, { p: 40 })] });
      q = edit(q, { add: [hit(ch, 7, 1, { p: 43 })] });
      const parts = (x: Project) => x.clips.filter(c => c.track === 0).map(c => [c.start, c.len]).sort((a, b) => a[0] - b[0]);
      expect(parts(q)).toEqual([[0, 8], [8, 4]]);
      const n = laneNotes(q, 0).find(x => x.beat === 7)!, g = new LaneGesture(q, 0, bar, id), was = shape(q);
      // first inside the next part, then over its edge, then back
      let r = applyAll(q, g.ops({ remove: [n], add: [hit(ch, 9, 1, { p: 43 })] }));
      expect(shape(r)).toEqual([[0, 1, 36], [8, 1, 40], [9, 1, 43]]);
      r = applyAll(r, g.ops({ remove: [n], add: [hit(ch, 7, 2, { p: 43 })] }));
      expect(parts(r)).toEqual([[0, 12]]);
      expect(shape(r)).toEqual([[0, 1, 36], [7, 2, 43], [8, 1, 40]]);
      r = applyAll(r, g.ops({}));
      expect(parts(r)).toEqual([[0, 8], [8, 4]]);
      expect(shape(r)).toEqual(was);
    });

    it('its lane shows keys, though the sound is called Kick', () => {
      expect(laneRows(sliding().p, 0).hits).toBe(false);
    });
  });

  it('no notes on top of recorded audio', () => {
    const { p, ch } = song();
    const q = applyAll(p, [{ op: 'putClips', clips: [newClip(id(), 0, 0, 8, 'audio', p.sources[0].id)] }]);
    expect(new LaneGesture(q, 0, bar, id).ops({ add: [hit(ch, 3)] })).toEqual([]);
  });

  it('a drum has one row; an 808 and a synth have keys', () => {
    const { p, ch } = song();
    const kick = p.channels!.find(c => c.id === ch)!;
    expect(isHitChannel(p, kick)).toBe(true);
    expect(isHitChannel(p, { ...kick, name: '808 Glide' })).toBe(DRUMMY(p, kick));
    expect(laneRows(p, 0).hits).toBe(true);
    // a hit moved to another pitch turns the lane into keys
    const q = edit(p, { add: [hit(ch, 0), hit(ch, 1, 0.25, { p: 67 })] }), r = laneRows(q, 0);
    expect(r.hits).toBe(false);
    expect(r.hi - r.lo).toBeGreaterThanOrEqual(12);
    for (const k of [r.lo, 60, 67, r.hi]) { const b = rowBox(r, k, 80); expect(keyAtY(r, b.y + b.h / 2, 80)).toBe(k); }
  });
});
/** The starter kick's file says what it is, whatever the channel is called. */
const DRUMMY = (p: Project, c: { kind: string }) => /kick/i.test(p.sources.find(s => s.id === (c as unknown as { source: Id }).source)?.name ?? '');
