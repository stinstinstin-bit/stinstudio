import { describe, expect, it, vi } from 'vitest';
type Note = { ch: number; key: number; vel?: number; on: boolean };
const notes = vi.hoisted(() => [] as Note[]);
const picked = vi.hoisted(() => ({ ch: null as { id: number; kind: string } | null }));
vi.mock('../api/backend', () => ({ be: () => ({ typingNote: async (n: Note) => { notes.push(n); } }) }));
vi.mock('./pattern', () => ({ selChan: () => picked.ch }));
vi.mock('./store', () => ({ S: { project: { channels: [], inserts: [] } }, plain: (v: unknown) => v }));
vi.mock('./edit', () => ({ Gesture: class {} }));
vi.mock('./typingKeys', () => ({ scaleKeyAt: (i: number) => 60 + i, scaleSize: () => 7 }));
vi.mock('./ui', () => ({ say: () => {} }));
vi.mock('../lib/i18n', () => ({ t: (k: string) => k }));
import { closeTrackpad, padAt, padCell, padUp } from './trackpad';
describe('Touchdeck channel routing', () => {
  it('uses the selected channel for samples, keys, synths and hosted plug-ins', () => {
    notes.length = 0;
    for (const [i, kind] of ['sample','keys','synth','plugin'].entries()) {
      picked.ch = { id: i + 1, kind }; padAt(0, .5, .7); padUp();
    }
    expect(notes).toEqual([1,2,3,4].flatMap(ch => [{ ch, key: 60, vel: .7, on: true }, { ch, key: 60, on: false }]));
  });
  it('releases the prior voice even when a channel changes in the same pad cell', () => {
    notes.length = 0; picked.ch = { id: 1, kind: 'synth' }; padAt(1, .6, .8);
    picked.ch = { id: 7, kind: 'plugin' }; padAt(1, .4, .5); closeTrackpad();
    expect(notes).toEqual([{ ch: 1, key: 61, vel: .8, on: true }, { ch: 1, key: 61, on: false }, { ch: 7, key: 61, vel: .5, on: true }, { ch: 7, key: 61, on: false }]); expect(padCell()).toBeNull();
  });
  it('releases a voice when its channel disappears', () => {
    notes.length = 0; picked.ch = { id: 9, kind: 'keys' }; padAt(2, .5, .5); picked.ch = null; padAt(2, .5, .5);
    expect(notes).toEqual([{ ch: 9, key: 62, vel: .5, on: true }, { ch: 9, key: 62, on: false }]);
  });
});
