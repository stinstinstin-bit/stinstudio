import { describe, expect, it } from 'vitest';
import type { Channel, Note } from '../api/types';
import { scaleMask } from './pitch';
import { keysArePads, lockChord, lockKey, moveLocked, notesIntoKey, stepNotes } from './scaleLock';

const C = { root: 0, mask: scaleMask(1) }; // C major
const chan = { id: 1, root: 60 } as Channel;
const at = (...ps: number[]): Note[] => ps.map((p, i) => ({ ch: 1, step: i * 4, len: 2, p }));
const ps = (n: readonly Note[]) => n.map(x => x.p);

describe('scale lock', () => {
  it('puts a key on the scale, and leaves every key alone without a lock', () => {
    expect([60, 61, 63, 66, 70].map(k => lockKey(k, C))).toEqual([60, 60, 62, 65, 69]);
    expect(lockKey(61, null)).toBe(61);
    for (let k = 0; k < 128; k++) for (let root = 0; root < 12; root++) {
      const x = lockKey(k, { root, mask: scaleMask(1) });
      expect(x >= 0 && x <= 127).toBe(true);
    }
  });
  it('makes a stamped chord diatonic', () => {
    expect(lockChord([62, 66, 69], C)).toEqual([62, 65, 69]); // D major becomes D minor
    expect(lockChord([60, 61], C)).toEqual([60]);
  });
  it('moves a chord by scale steps, keeping its shape in the key', () => {
    expect(ps(stepNotes(at(60, 64, 67), [0, 1, 2], 1, chan, C))).toEqual([62, 65, 69]);
    expect(ps(stepNotes(at(60, 64, 67), [0, 1, 2], -1, chan, C))).toEqual([59, 62, 65]);
  });
  it('takes a note outside the scale to the next key in the direction it moves', () => {
    expect(ps(stepNotes(at(61), [0], 1, chan, C))).toEqual([62]);
    expect(ps(stepNotes(at(61), [0], -1, chan, C))).toEqual([60]);
  });
  it('stops the whole group at the ends of the keyboard', () => {
    expect(ps(stepNotes(at(120, 127), [0, 1], 3, chan, C))).toEqual([120, 127]);
    expect(ps(stepNotes(at(0, 7), [0, 1], -2, chan, C))).toEqual([0, 7]);
  });
  it('drags the lead to the key under the pointer and the rest along', () => {
    // lead 67, dragged up 3 semitones: 70 is not in C major, 69 is nearest
    expect(ps(moveLocked(at(60, 64, 67), [0, 1, 2], 0, 3, 1, chan, C))).toEqual([62, 65, 69]);
    expect(ps(moveLocked(at(61), [0], 0, 1, 1, chan, C))).toEqual([62]);
    expect(ps(moveLocked(at(61), [0], 0, -1, 1, chan, C))).toEqual([60]);
  });
  it('a drag along the row changes no pitch, even of a note outside the key', () => {
    const r = moveLocked(at(61), [0], 4, 0, 1, chan, C);
    expect([r[0].step, r[0].p]).toEqual([4, 61]);
  });
  it('puts the notes that are off the key on it and returns the same list when none are', () => {
    expect(ps(notesIntoKey(at(60, 61, 66), [0, 1], chan, C))).toEqual([60, 60, 66]);
    const ok = at(60, 62);
    expect(notesIntoKey(ok, [0, 1], chan, C)).toBe(ok);
  });
  it('knows the channels whose keys are pads', () => {
    expect(keysArePads({ ...chan, kind: 'stinRack', rack: { mode: 'drums', chains: [] } } as unknown as Channel)).toBe(true);
    expect(keysArePads(chan)).toBe(false);
  });
});
