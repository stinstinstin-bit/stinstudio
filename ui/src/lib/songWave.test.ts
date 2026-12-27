import { describe, expect, it } from 'vitest';
import type { Project } from '../api/types';
import { songLevels } from './songWave';

const song = (o: object) => ({ bpm: 120, tracks: [{ id: 1 }, { id: 2, muted: true }], patterns: [{ id: 5, len: 4, notes: [{ ch: 1, step: 0, len: 1, v: 1 }] }], clips: [], ...o }) as unknown as Project;
const pat = { id: 9, track: 0, start: 4, len: 8, kind: 'pat', ref: 5, offset: 0 };

describe('the song as one waveform', () => {
  it('is loud where notes start, repeats included, and flat where nothing plays', () => {
    const l = songLevels(song({ clips: [pat] }), 16, 160, () => 1);
    expect(l[40]).toBe(1);
    expect(l[80]).toBeCloseTo(1, 1);
    expect(l[10]).toBe(0);
    expect(l[60]).toBe(0);
  });
  it('leaves muted clips and tracks out', () => {
    expect(Math.max(...songLevels(song({ clips: [{ ...pat, muted: true }, { ...pat, track: 1 }] }), 16, 160, () => 1))).toBe(0);
  });
  it('reads audio at its own time in the file', () => {
    const asked: number[] = [];
    songLevels(song({ clips: [{ ...pat, kind: 'audio', start: 2, len: 2, offset: 1 }] }), 8, 8, (_c, from) => { asked.push(from); return 0.5; });
    expect(asked).toEqual([0.5, 1]);
  });
});
