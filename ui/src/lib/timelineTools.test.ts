import { describe, expect, it } from 'vitest';
import type { Project } from '../api/types';
import { MockBackend } from '../api/mock';
import { applyAll } from './applyOps';
import { automatedValue } from './automation';
import { newClip } from './clipOps';
import { emptyProject } from './factory';
import { asInstrumentTrack } from './instrumentTracks';
import { highPassSweep, reversedSub, rollHits, snareTrack, trackLine } from './timelineTools';

let n = 60000;
const id = () => n++;
(globalThis as { window?: unknown }).window ??= {};
const cat = await new MockBackend().fxCatalog();
function song(): Project {
  const p = emptyProject();
  return applyAll(p, p.channels!.slice(0, 4).map((c, i) => ({ op: 'putTrack' as const, track: asInstrumentTrack(p.tracks[i], c, 0) })));
}

describe('one-click tools', () => {
  it('a high-pass sweep rises to the drop and is open again on it, on the track it was asked for', () => {
    const p = song(), r = highPassSweep(p, cat, 0, 8, 16, id), q = applyAll(p, r.ops);
    const ins = q.tracks[0].insert, fx = q.inserts.find(m => m.id === ins)!.fx.find(f => f.type === 'filter')!;
    expect(ins).not.toBe(q.inserts[0].id);
    const at = (b: number) => automatedValue(q, { kind: 'fx', fxId: fx.id, param: 'cutoff' }, b)!;
    expect(at(8)).toBeCloseTo(0, 5);
    expect(at(12)).toBeGreaterThan(at(9));
    expect(at(15.9)).toBeGreaterThan(0.45);
    expect(at(16)).toBeCloseTo(0, 5);
    // the sound itself moved to that mixer track with it
    expect(q.channels!.find(c => c.id === q.tracks[0].instrument)!.insert).toBe(ins);
  });

  it('asked twice, the filter is there once', () => {
    let p = song();
    p = applyAll(p, highPassSweep(p, cat, 0, 8, 16, id).ops);
    p = applyAll(p, highPassSweep(p, cat, 0, 24, 32, id).ops);
    expect(p.inserts.flatMap(m => m.fx).filter(f => f.type === 'filter')).toHaveLength(1);
  });

  it('a line for volume, pan or filter starts where the control stands', () => {
    for (const kind of ['vol', 'pan', 'filter'] as const) {
      const p = song(), r = trackLine(p, cat, 1, kind, 0, 16, id), q = applyAll(p, r.ops), c = q.clips.find(x => x.id === r.sel[0])!;
      expect([c.kind, c.start, c.len]).toEqual(['auto', 0, 16]);
      // the line there already is shown, not doubled
      const again = trackLine(q, cat, q.tracks.findIndex(t => t.name === p.tracks[1].name), kind, 0, 16, id);
      expect([again.ops.length, again.sel]).toEqual([0, r.sel]);
    }
  });

  it('a reversed sub ends exactly on the drop, backwards, at the note that follows', () => {
    let p = song();
    const bass = p.channels![0], src = p.sources.find(s => bass.kind === 'sample' && s.id === bass.source)!;
    const pat = { id: id(), name: 'B', color: '#fff', len: 4, minLen: 4, bar: 4, notes: [{ ch: bass.id, step: 0, len: 4, p: bass.root + 5 }] };
    p = applyAll(p, [{ op: 'putPattern', pattern: pat }, { op: 'putClips', clips: [newClip(id(), 0, 16, 4, 'pat', pat.id)] }]);
    const r = reversedSub(p, src, bass.root, bass.id, 0, 16, 0, id), q = applyAll(p, r.ops), c = q.clips.find(x => x.id === r.sel[0])!;
    expect(c.rev).toBe(true);
    expect(c.start + c.len).toBeCloseTo(16, 9);
    expect(c.offset + c.len).toBeCloseTo(src.dur * p.bpm / 60, 6);
    expect(c.pitch).toBe(5);
    expect(q.tracks[c.track].name).toBe('Reversed sub');
    // a note octaves away: the same note, within what a clip can be pitched
    const far = applyAll(p, [{ op: 'putPattern', pattern: { ...pat, notes: [{ ch: bass.id, step: 0, len: 4, p: bass.root - 29 }] } }]);
    const x = reversedSub(far, src, bass.root, bass.id, 0, 16, 0, id);
    expect(applyAll(far, x.ops).clips.find(k => k.id === x.sel[0])!.pitch).toBe(-5);
  });

  it('a snare roll gets faster and louder up to the end', () => {
    for (const len of [4, 8, 16]) {
      const h = rollHits(len), gaps = h.slice(1).map((x, i) => x.beat - h[i].beat);
      expect(gaps.every((g, i) => !i || g <= gaps[i - 1] + 1e-9)).toBe(true);
      expect(h[h.length - 1].v).toBeGreaterThan(h[0].v + 0.4);
      expect(h[h.length - 1].beat).toBeLessThan(len);
    }
    expect(snareTrack(song())).toBe(3);
  });
});
