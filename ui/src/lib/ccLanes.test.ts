import { describe, expect, it } from 'vitest';
import type { Channel, Pattern } from '../api/types';
import { ccChoices, ccLabels, ccLaneOk, ccLanesError, ccName, ccText, erasePoints, laneOf, lanesOf, laneValue, movePoint, pointNear, strokeLane, tidyCcLanes, withLane } from './ccLanes';

const pat = (cc: Pattern['cc']): Pattern => ({ id: 1, name: 'P', color: '#fff', len: 4, notes: [], cc });

describe('controller lanes', () => {
  it('keeps one sorted lane per channel and CC, as the engine stores them', () => {
    const p = pat([
      { ch: 3, cc: 74, points: [{ t: 2, v: 1, tension: 0, shape: 'curve' }, { t: 0, v: 0 }] },
      { ch: 3, cc: 74, points: [{ t: 1, v: 0.5 }] },
      { ch: 3, cc: 1, points: [] },
      { ch: 9, cc: 7, points: [{ t: 0, v: 0.2 }] },
      { ch: 3, cc: 64, points: [{ t: 0, v: 1 }] },
    ]);
    tidyCcLanes(p, ch => ch === 3);
    expect(p.cc).toEqual([{ ch: 3, cc: 74, points: [{ t: 0, v: 0 }, { t: 1, v: 0.5 }, { t: 2, v: 1 }] }]);
    const empty = pat([{ ch: 3, cc: 1, points: [] }]);
    tidyCcLanes(empty);
    expect('cc' in empty).toBe(false);
  });

  it('refuses what the engine refuses', () => {
    expect(ccLaneOk(64)).toBe(false);
    expect(ccLaneOk(120)).toBe(false);
    expect(ccLaneOk(74)).toBe(true);
    expect(ccLanesError(pat([{ ch: 3, cc: 74, points: [{ t: 0, v: 1.5 }] }]), () => true)).toMatch(/v 0..1/);
    expect(ccLanesError(pat([{ ch: 4, cc: 74, points: [] }]), ch => ch === 3)).toBe('no channel with id 4');
    expect(ccLanesError(pat([{ ch: 3, cc: 74, points: [{ t: 1, v: 0.5 }] }]), () => true)).toBeNull();
  });

  it('draws freehand, moves and erases points, and reads values between them', () => {
    let pts = strokeLane([], { t: 0, v: 0 }, { t: 1, v: 1 });
    pts = strokeLane(pts, { t: 1, v: 1 }, { t: 2, v: 0.5 });
    expect(pts).toEqual([{ t: 0, v: 0 }, { t: 1, v: 1 }, { t: 2, v: 0.5 }]);
    expect(laneValue(pts, 0.5)).toBeCloseTo(0.5);
    expect(laneValue(pts, 9)).toBe(0.5);
    // a stroke over existing points replaces them; snapped ends land on the grid
    expect(strokeLane(pts, { t: 0.9, v: 0.2 }, { t: 2.1, v: 0.2 }, 0.25).map(p => p.t)).toEqual([0, 1, 2]);
    // a point moves between its neighbours only
    expect(movePoint(pts, 1, 5, 2)[1]).toEqual({ t: 2, v: 1 });
    expect(erasePoints(pts, 0.5, 1.5)).toEqual([{ t: 0, v: 0 }, { t: 2, v: 0.5 }]);
    expect(pointNear(pts, 1.05, 0.1)).toBe(1);
    expect(pointNear(pts, 1.5, 0.1)).toBe(-1);
    expect(ccText(1)).toBe('127');
  });

  it('writes one lane of a pattern without touching the others', () => {
    const p = pat([{ ch: 3, cc: 1, points: [{ t: 0, v: 1 }] }]);
    const q = withLane(p, 3, 74, [{ t: 0, v: 0.5, shape: 'curve', tension: 0 }]);
    expect(laneOf(q, 3, 74)?.points).toEqual([{ t: 0, v: 0.5 }]);
    expect(lanesOf(q, 3)).toEqual([1, 74]);
    expect(p.cc?.length).toBe(1);
    expect('cc' in withLane(withLane(q, 3, 1, []), 3, 74, [])).toBe(false);
  });

  it('names lanes by the instrument’s labels, else General MIDI’s', () => {
    const chop = {
      kind: 'sample', source: 1, sampler: {}, chop: { params: {}, multi: {
        sfz: '<control> label_cc74=Filter Cutoff label_cc1=Vibrato // a comment\n<region> sample=src1\n',
        parts: [{ sfz: '<control> label_cc20=Air\n' }],
      } },
    } as unknown as Channel;
    const names = ccLabels(chop);
    expect([...names]).toEqual([[74, 'Filter Cutoff'], [1, 'Vibrato'], [20, 'Air']]);
    expect(ccName(74, names)).toBe('CC 74 · Filter Cutoff');
    expect(ccName(11)).toBe('CC 11 · Expression');
    expect(ccName(21)).toBe('CC 21');
    expect(ccChoices([30], names).slice(0, 5)).toEqual([30, 1, 20, 74, 11]);
    expect(ccLabels({ kind: 'synth' } as unknown as Channel).size).toBe(0);
  });
});
