import { describe, expect, it } from 'vitest';
import type { AutoTarget, Channel, Op, Project } from '../api/types';
import { mockCatalog, sketchProject } from '../api/mockData';
import { applyAll } from './applyOps';
import { targetKey } from './automation';
import { foldTargets, isRack, macroDrivers, mapAt, newChain } from './stinRack';
import { explodeOps } from '../state/racks';

const cat = mockCatalog();
const setup = () => {
  const p = sketchProject(cat), [a, b] = p.channels!;
  const rack = { ...structuredClone(a), id: 9001, name: 'Rack', insert: null, vol: 0.5, pan: 0.25, kind: 'stinRack', rack: { mode: 'layers', chains: [newChain(a.id), { ...newChain(b.id), transpose: 7 }] } } as unknown as Channel;
  return { p, a, b, rack };
};
const put = (channel: Channel): Op => ({ op: 'putChannel', channel });
const withMaps = (c: Channel, value: number, ...targets: AutoTarget[]): Channel =>
  ({ ...c, rack: { ...(c as Extract<Channel, { kind: 'stinRack' }>).rack, macros: [{ value, maps: targets.map(target => ({ target, min: 0, max: 1 })) }] } } as Channel);

describe('racks', () => {
  it('writes what a macro controls, whatever edits it', () => {
    const { p, a, b, rack } = setup();
    const vol: AutoTarget = { kind: 'chanVol', id: a.id }, pan: AutoTarget = { kind: 'chanPan', id: b.id };
    let q = applyAll(p, [put(withMaps(rack, 0.25, vol, pan))], cat);
    const of = (id: number) => q.channels!.find(c => c.id === id)!;
    expect(of(a.id).vol).toBeCloseTo(0.25); expect(of(b.id).pan).toBeCloseTo(-0.5);
    q = applyAll(q, [put({ ...of(a.id), vol: 1 })], cat);
    expect(of(a.id).vol).toBeCloseTo(0.25);
    expect(macroDrivers(q).get(targetKey(vol))?.index).toBe(0);
  });
  it('drops a chain and its maps with the channel', () => {
    const { p, a, b, rack } = setup();
    const q = applyAll(p, [put(withMaps(rack, 0.5, { kind: 'chanVol', id: a.id })), { op: 'removeChannel', id: a.id }], cat);
    const r = q.channels!.find(isRack)!.rack;
    expect(r.chains.map(c => c.chan)).toEqual([b.id]); expect(r.macros![0].maps).toBeUndefined();
  });
  it('refuses a channel in two racks, a parameter twice, and automating a mapped one', () => {
    const { p, a, rack } = setup();
    const vol: AutoTarget = { kind: 'chanVol', id: a.id };
    const q = applyAll(p, [put(withMaps(rack, 0.5, vol))], cat);
    expect(() => applyAll(q, [put({ ...rack, id: 9002 })], cat)).toThrow(/already in another rack/);
    expect(() => applyAll(q, [put(withMaps(rack, 0.5, vol, vol))], cat)).toThrow(/already controls/);
    expect(() => applyAll(q, [{ op: 'putAutomation', automation: { id: 9100, name: 'x', color: '#fff', target: vol, points: [] } }], cat)).toThrow(/macro 1 controls/);
  });
  it('folds two moves of one channel into one op that keeps both', () => {
    const { p, a } = setup();
    const ops = foldTargets(p, cat, [[{ kind: 'chanVol', id: a.id }, 0.3], [{ kind: 'chanPan', id: a.id }, 1]]);
    expect(ops).toHaveLength(1);
    expect(ops[0]).toMatchObject({ op: 'putChannel', channel: { vol: 0.3, pan: 1 } });
  });
  it('gives notes and levels back to the channels when taken apart', () => {
    const { p, a, b, rack } = setup();
    const pat = { ...p.patterns[0], notes: [{ ch: 9001, step: 0, len: 4, p: 60, v: 0.8 }] };
    const q: Project = applyAll(p, [put(rack), { op: 'putPattern', pattern: pat }], cat);
    const r = applyAll(q, explodeOps(q.channels!.find(isRack)!, q.patterns, q.channels!), cat);
    expect(r.channels!.some(isRack)).toBe(false);
    expect(r.patterns.find(x => x.id === pat.id)!.notes.map(n => [n.ch, n.p])).toEqual([[a.id, 60], [b.id, 67]]);
  });
  it('follows its range and curve, inverted too', () => {
    const t: AutoTarget = { kind: 'chanVol', id: 1 };
    expect(mapAt({ target: t, min: 1, max: 0 }, 0.25)).toBeCloseTo(0.75);
    expect(mapAt({ target: t, min: 0, max: 1, curve: 'switch' }, 0.6)).toBe(1);
  });
});
