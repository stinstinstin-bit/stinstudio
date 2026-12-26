import { describe, expect, it } from 'vitest';
import type { Channel, Insert } from '../api/types';
import { groveListens, groveOf, groveSources, withGroveInput, withGroveParam } from './grove';

const ch = (grove: object, insert: number | null = 1) =>
  ({ id: 5, kind: 'synth', name: 'Texture', color: '#8fd16a', synth: { preset: null, params: {}, grove }, vol: 1, pan: 0, mute: false, solo: false, insert, root: 60 }) as unknown as Channel;
const ins = (id: number) => ({ id, name: id === 0 ? 'Master' : `Insert ${id}` }) as Insert;

describe("Grove's Audio in on a channel", () => {
  it('lists every insert but the master and the channel\'s own', () => {
    expect(groveSources([ins(0), ins(1), ins(2), ins(3)], ch({ params: {} })).map(m => m.id)).toEqual([2, 3]);
  });

  it('is listening only in Audio in mode', () => {
    expect(groveListens(ch({ params: { mode: 2 } }))).toBe(true);
    expect(groveListens(ch({ params: { mode: 1 } }))).toBe(false);
  });

  it('keeps the insert it listens to when a row changes, and drops it on None', () => {
    const c = withGroveInput(ch({ params: { mode: 2 } }), 3);
    expect(groveOf(c)?.input).toBe(3);
    expect(groveOf(withGroveParam(c, 'mode', 2))?.input).toBe(3);
    expect(groveOf(withGroveInput(c, null))).not.toHaveProperty('input');
  });
});
