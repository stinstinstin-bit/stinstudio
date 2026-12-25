import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { MockBackend } from '../api/mock';
import type { Channel, ChopMemory } from '../api/types';
import { chopOf, chopStream, fmtBytes, mapZones, memoryLine, songKeys, withChopMulti } from './chop';

beforeAll(() => { vi.stubGlobal('window', {}); });
afterAll(() => { vi.unstubAllGlobals(); });

const MAP = '<global> amp_veltrack=0\n<group> lokey=48 hikey=59 pitch_keycenter=52\n<region> sample=src10 hivel=80\n<region> sample=src11 lovel=81\n'
  + '<group>\n<region> sample=src12 key=c4\n<region> sample=src13 lokey=61 hikey=62 trigger=release\n<region> sample=notours\n';

const chan = (multi: object): Channel =>
  ({ id: 7, kind: 'sample', name: 'S', color: '#fff', source: 10, sampler: {}, vol: 1, pan: 0, mute: false, solo: false, insert: null, root: 60,
    chop: { params: { mode: 1 }, multi } }) as never;

describe("Chop Multi's memory (Stream mode, Purge)", () => {
  it('reads zone keys as sfz.rs does: groups pass theirs on, key= sets both ends, note names count', () => {
    expect(mapZones(MAP)).toEqual([
      { src: 10, lo: 48, hi: 59 }, { src: 11, lo: 48, hi: 59 }, { src: 12, lo: 60, hi: 60 }, { src: 13, lo: 61, hi: 62 },
    ]);
  });

  it("keeps the keys the song plays: the channel's notes, an arpeggio's octaves, inside its key range", () => {
    const c = { ...chan({ sfz: MAP }), func: { keyLo: 0, keyHi: 80, mono: false, glide: 0, arp: { mode: 1, rate: 6, range: 2, gate: 0.5 }, echo: { on: false, times: 1, rate: 0, fade: 0 }, swing: 0 } } as never as Channel;
    const k = songKeys([{ notes: [{ ch: 7, p: 50 }, { ch: 7 }, { ch: 8, p: 30 }, { ch: 7, p: 70 }] }], c);
    expect(k.flatMap((on, i) => (on ? [i] : []))).toEqual([50, 60, 62, 70, 72]);
  });

  it('sets Stream and Purge on the map and saves their defaults as nothing', () => {
    const c = chan({ sfz: MAP, from: 'Pad' });
    const on = withChopMulti(withChopMulti(c, { stream: 'on' }), { purge: true });
    expect(chopOf(on)?.multi).toEqual({ sfz: MAP, from: 'Pad', stream: 'on', purge: true });
    expect(chopStream(chopOf(on))).toBe('on');
    const back = withChopMulti(withChopMulti(on, { stream: 'auto' }), { purge: false });
    expect(chopOf(back)?.multi).toEqual({ sfz: MAP, from: 'Pad' });
    expect(chopStream(chopOf(back))).toBe('auto');
  });

  it('shows bytes as a producer reads them', () => {
    expect([fmtBytes(840_000), fmtBytes(4_250_000), fmtBytes(48_210_000), fmtBytes(1_920_000_000)]).toEqual(['840 KB', '4.25 MB', '48.2 MB', '1.92 GB']);
  });

  it("the mock's figures follow the engine's: Purge drops recordings no song key reaches, Stream On streams past the head", async () => {
    const be = new MockBackend();
    try {
      const p = (be as unknown as { p: { sources: object[]; channels: Channel[]; patterns: { notes: object[] }[] } }).p;
      for (const id of [10, 11, 12, 13]) p.sources.push({ id, name: 's' + id, color: '#fff', path: '/x/' + id + '.wav', dur: 4, sr: 48000, ch: 2, peakDb: -1 });
      p.channels.push(chan({ sfz: MAP, stream: 'on', purge: true }));
      p.patterns[0]?.notes.push({ ch: 7, step: 0, len: 4, p: 50 });
      const m = (await be.chopMemory(7)) as ChopMemory;
      expect(m.samples).toBe(4);
      expect(m.purged).toBe(2);
      expect(m.streamed).toBe(2);
      expect(m.disk).toBe(2 * (192_000 - 65_536) * 4);
      expect(memoryLine(m)).toMatch(/in RAM · .* streamed from disk · 2 of 4 recordings purged · no dropouts/);
      await expect(be.chopPurge(7)).resolves.toBeUndefined();
      expect(await be.chopMemory(999)).toBeNull();
    } finally {
      be.dispose();
    }
  }, 30_000);
});
