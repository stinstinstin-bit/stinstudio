import { describe, expect, it } from 'vitest';
import { mockCatalog } from '../api/mockData';
import type { Collision } from '../api/telemetry';
import type { Insert, Project } from '../api/types';
import { acceptable, clashFx, clashRows, clashSpans, clashTracks, groupClashes, pairHits, regionOf } from './clashes';
import { mixOps } from './autoMix';
import { applyAll } from './applyOps';
import { newFx } from './presets';
import { EQ_DEFAULT } from './stripEq';

const hit = (masker: number, protect: number, overlap = 0.9, lo = 44, hi = 56): Collision => ({ masker, protect, lo, hi, center: (lo + hi) / 2, overlap, keyDb: -12 });
const ins = (id: number, extra: Partial<Insert> = {}) => ({ id, name: `i${id}`, color: '#888888', vol: 0.8, pan: 0, width: 1, muted: false, solo: false, fx: [], ...extra }) as unknown as Insert;
const clip = (start: number, len: number, extra = {}) => ({ id: start + 1, track: 0, start, len, offset: 0, kind: 'audio', ref: 1, muted: false, ...extra });
const song = (clips: unknown[], markers: number[] = [], bpm = 120) =>
  ({ bpm, clips, markers: markers.map((at, id) => ({ id, at, name: '' })), sigPoints: [], tempoPoints: [] }) as unknown as Project;

describe('stretches to listen to', () => {
  it('cuts at markers and every 8 bars, skips silence, joins what is too short to hear a clash in', () => {
    expect(clashSpans(song([clip(0, 96)]))).toEqual([{ a: 0, b: 32 }, { a: 32, b: 64 }, { a: 64, b: 96 }]);
    // 4 bars at 120 BPM are 8 s: joined to a neighbor
    for (const s of clashSpans(song([clip(0, 64)], [16, 48]))) expect((s.b - s.a) / 2).toBeGreaterThanOrEqual(10);
    // nothing plays in bars 9 to 16
    expect(clashSpans(song([clip(0, 32), clip(64, 32)]))).toEqual([{ a: 0, b: 32 }, { a: 64, b: 96 }]);
    expect(clashSpans(song([]))).toEqual([]);
  });
});

describe('clashes', () => {
  const spans = [{ a: 0, b: 32 }, { a: 32, b: 64 }, { a: 64, b: 96 }, { a: 128, b: 160 }];
  it('joins neighbors, keeps separate places apart, in song order', () => {
    const list = groupClashes(spans, [[hit(2, 1, 0.5)], [hit(2, 1, 0.9), hit(4, 3)], [], [hit(2, 1)]]);
    expect(list.map(c => [c.c.masker, c.a, c.b, c.spans])).toEqual([[2, 0, 64, [0, 1]], [4, 32, 64, [1]], [2, 128, 160, [3]]]);
    expect(list[0].c.overlap).toBe(0.9);
    expect(clashRows(list, 3)).toEqual([0, 1, 0]);
    expect(clashRows(list, 1)).toEqual([0, null, 0]);
  });
  it('one EQ per pair: a band per separate range, the direction heard most', () => {
    const hits = pairHits([hit(2, 1), hit(1, 2, 0.3), hit(2, 1, 0.9, 50, 70), hit(2, 1, 0.9, 200, 300)]);
    expect(hits).toHaveLength(3);
    const fx = clashFx(mockCatalog(), 50, hits, -9);
    expect(fx.key).toBe(1);
    expect(fx.bands!.map(b => b.dynamic!.range)).toEqual([-9, -9]);
    expect(fx.bands![0].f).toBeCloseTo(Math.sqrt(44 * 70));
  });
  it('leaves out a fix that would close a sidechain loop with another one', () => {
    const cat = mockCatalog(), p = { inserts: [ins(0), ins(1), ins(2)] };
    const a = { pair: 'a', insert: 2, fx: clashFx(cat, 50, [hit(2, 1)], -6) }, b = { pair: 'b', insert: 1, fx: clashFx(cat, 51, [hit(1, 2)], -6) };
    expect(acceptable(p, [a, b])).toEqual([a]);
    expect(p.inserts[2].fx).toEqual([]);
  });
  it('finds the tracks each sound plays on', () => {
    const p = { clips: [clip(0, 32, { kind: 'pat', ref: 9, track: 1 }), clip(0, 32)], tracks: [{ insert: 4 }, { insert: 0 }], channels: [{ id: 7, insert: 3 }], patterns: [{ id: 9, notes: [{ ch: 7 }] }] } as unknown as Project;
    expect(clashTracks(p, 3, { a: 0, b: 8 })).toEqual([1]);
    expect(clashTracks(p, 4, { a: 0, b: 8 })).toEqual([0]);
    expect(clashTracks(p, 4, { a: 32, b: 64 })).toEqual([]);
  });
  it('names the range in words', () => { expect([50, 300, 1000, 3000, 9000].map(regionOf)).toEqual(['low', 'lowMid', 'mid', 'upper', 'high']); });
});

describe('the amount of auto mix', () => {
  const cat = mockCatalog();
  const master = { ...newFx(cat, 90, 'master', 120), params: { drive: 8, low: -2, wl: 50, ratio: 2, ceil: -1 } };
  const before = [ins(0), ins(1, { eq: { ...EQ_DEFAULT } })];
  const after = [ins(0, { fx: [master] }), ins(1, { vol: 0.4, eq: { ...EQ_DEFAULT, hp: 100 }, fx: [clashFx(cat, 50, [hit(1, 2)], -6)] })];
  it('all of it is exactly what auto mix made', () => {
    const p = applyAll({ ...song([]), nextId: 100, tracks: [], patterns: [], sources: [], inserts: [...before, ins(2)] } as unknown as Project, mixOps(before, after, 1), cat);
    expect(p.inserts[0].fx[0].params).toEqual(master.params);
    expect(p.inserts[1]).toMatchObject({ vol: 0.4, eq: { hp: 100 } });
    expect(p.inserts[1].fx[0].bands![0].dynamic!.range).toBe(-6);
  });
  it('half of it goes half the way, and none is no edit', () => {
    const ops = mixOps(before, after, 0.5);
    const fx = ops.flatMap(o => (o.op === 'putFx' ? [o.fx] : [])), m = ops.find(o => o.op === 'putInsert');
    expect(fx[0].params).toEqual({ drive: 4, low: -1, wl: 75, ratio: 1.5, ceil: -1 });
    expect(fx[1].bands![0].dynamic!.range).toBe(-3);
    // the fader law is a cube of the position: half the decibels is the geometric mean
    expect(m?.op === 'putInsert' && m.insert.vol).toBeCloseTo(Math.sqrt(0.8 * 0.4));
    expect(after[1].fx[0].bands![0].dynamic!.range).toBe(-6);
    expect(mixOps(before, after, 0)).toEqual([]);
  });
});
