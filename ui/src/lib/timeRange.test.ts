import { describe, expect, it } from 'vitest';
import type { Project } from '../api/types';
import { applyAll } from './applyOps';
import { newClip } from './clipOps';
import { emptyProject } from './factory';
import { clearTime, copyTime, putTime } from './timeRange';

let n = 70000;
const id = () => n++;
/** Track 0: a pattern clip 0..8; track 1: audio 4..12; track 2: audio 20..24. */
function song(): Project {
  const p = emptyProject(), pat = p.patterns[0].id, src = p.sources[0].id;
  return applyAll(p, [{ op: 'putClips', clips: [newClip(1, 0, 0, 8, 'pat', pat), newClip(2, 1, 4, 8, 'audio', src), newClip(3, 2, 20, 4, 'audio', src)] }]);
}
const shape = (p: Project) => p.clips.map(c => `${c.track}:${c.start}+${c.len}@${c.offset}`).sort();

describe('a stretch of time across tracks', () => {
  it('copies the parts inside, cut at the edges', () => {
    const t = copyTime(song(), { a: 2, b: 6, t0: 0, t1: 2 });
    expect(t.clips.map(c => [c.track, c.start, c.len, c.offset])).toEqual([[0, 0, 4, 2], [1, 2, 2, 0]]);
    expect(t.len).toBe(4);
  });

  it('deletes only what is inside: a clip across it is left on both sides', () => {
    const p = song(), q = applyAll(p, clearTime(p, { a: 2, b: 6, t0: 0, t1: 1 }, id));
    expect(shape(q)).toEqual(['0:0+2@0', '0:6+2@6', '1:6+6@2', '2:20+4@0']);
  });

  it('repeats eight bars across every track, and the first ones are untouched', () => {
    const p = song(), r = { a: 0, b: 32, t0: 0, t1: p.tracks.length - 1 };
    const q = applyAll(p, putTime(p, copyTime(p, r), 32, 0, id).ops);
    expect(shape(q)).toEqual([...shape(p), '0:32+8@0', '1:36+8@0', '2:52+4@0'].sort());
    // a change to the repeat's notes leaves the first alone
    const copy = q.clips.find(c => c.start === 32)!, first = q.clips.find(c => c.id === 1)!;
    expect(copy.ref).not.toBe(first.ref);
  });

  it('puts copies in place of what lies there, silence included', () => {
    const p = song(), t = copyTime(p, { a: 12, b: 16, t0: 0, t1: 1 });
    expect(t.clips).toEqual([]);
    expect(shape(applyAll(p, putTime(p, t, 0, 0, id).ops))).toEqual(['0:4+4@4', '1:4+8@0', '2:20+4@0']);
  });

  it('several times in a row, and tracks past the last are left out', () => {
    const p = song(), t = copyTime(p, { a: 4, b: 6, t0: 1, t1: 1 });
    expect(putTime(p, t, 40, 1, id, 4).ids).toHaveLength(4);
    expect(putTime(p, copyTime(p, { a: 0, b: 8, t0: 0, t1: 1 }), 40, p.tracks.length - 1, id).ids).toHaveLength(1);
  });
});
