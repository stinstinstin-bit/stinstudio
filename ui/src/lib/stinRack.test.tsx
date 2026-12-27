import { describe, expect, it } from 'vitest';
import { VOL_UNITY, type AutoTarget, type Channel, type Fx, type Op, type Project } from '../api/types';
import { mockCatalog, sketchProject } from '../api/mockData';
import { applyAll } from './applyOps';
import { targetKey } from './automation';
import { chainParam, renumberFx } from './fxTree';
import { newFx } from './presets';
import { foldTargets, isRack, macroDrivers, mapAt, newChain, setsLatency } from './stinRack';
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

describe('effect racks', () => {
  const sat = (id: number): Fx => newFx(cat, id, 'sat', 120);
  const chain = (id: number, ...fx: Fx[]) => ({ id, vol: VOL_UNITY, pan: 0, fx });
  const rackFx = (...chains: ReturnType<typeof chain>[]): Fx => ({ id: 9500, type: 'stinRack', bypass: false, preset: null, params: {}, rack: { chains } });
  const withFx = (fx: Fx) => { const { p } = setup(), insertId = p.inserts[1].id; return { insertId, q: applyAll(p, [{ op: 'putFx', insertId, fx }], cat) }; };
  const rackIn = (p: Project) => p.inserts[1].fx.find(f => f.id === 9500)!.rack!;

  it('finds, edits, orders and removes an effect inside a rack', () => {
    const { q, insertId } = withFx(rackFx(chain(9501, sat(9510), sat(9511)), chain(9502)));
    expect(q.nextId).toBeGreaterThan(9511);
    let r = applyAll(q, [{ op: 'putFx', insertId, fx: { ...sat(9511), mix: 0.3 } }, { op: 'moveFx', fxId: 9511, to: 0 }], cat);
    expect(rackIn(r).chains[0].fx.map(f => [f.id, f.mix ?? 1])).toEqual([[9511, 0.3], [9510, 1]]);
    r = applyAll(r, [{ op: 'removeFx', fxId: 9510 }], cat);
    expect(rackIn(r).chains[0].fx.map(f => f.id)).toEqual([9511]);
  });
  it('moves chain levels and effects with one macro, folded into ops that agree', () => {
    const vol: AutoTarget = { kind: 'fx', fxId: 9500, param: chainParam(9501, 'v') }, mix: AutoTarget = { kind: 'mix', fxId: 9510 };
    const fx = rackFx(chain(9501, sat(9510)), chain(9502));
    fx.rack!.macros = [{ value: 0.25, maps: [{ target: vol, min: 1, max: 0 }, { target: mix, min: 0, max: 1 }] }];
    const { q, insertId } = withFx(fx);
    expect(rackIn(q).chains[0].vol).toBeCloseTo(0.75); expect(rackIn(q).chains[0].fx[0].mix).toBeCloseTo(0.25);
    const turned = structuredClone(q.inserts[1].fx.find(f => f.id === 9500)!); turned.rack!.macros![0].value = 1;
    const ops = foldTargets(q, cat, [[vol, 0], [mix, 1]], [{ op: 'putFx', insertId, fx: turned }]);
    expect(ops.map(o => o.op === 'putFx' && o.fx.id)).toEqual([9500, 9510]);
    expect(ops[0]).toMatchObject({ fx: { rack: { macros: [{ value: 1 }], chains: [{ vol: 0 }, {}] } } });
    // the effect goes: what the macro held of it goes too
    const gone = applyAll(q, [{ op: 'removeFx', fxId: 9510 }], cat);
    expect(rackIn(gone).macros![0].maps).toHaveLength(1);
  });
  it('refuses a rack in a rack, a ninth chain and an effect used twice', () => {
    expect(() => withFx(rackFx(chain(9501, { ...rackFx(), id: 9510 })))).toThrow(/cannot hold a rack/);
    expect(() => withFx(rackFx(...Array.from({ length: 9 }, (_, i) => chain(9501 + i))))).toThrow(/at most 8/);
    const { q, insertId } = withFx(sat(9510));
    expect(() => applyAll(q, [{ op: 'putFx', insertId, fx: rackFx(chain(9501, sat(9510))) }], cat)).toThrow(/already on an insert/);
  });
  it('gives a copy ids of its own that its macros follow', () => {
    const fx = rackFx(chain(9501, sat(9510)));
    fx.rack!.macros = [{ value: 0, maps: [{ target: { kind: 'mix', fxId: 9510 }, min: 0, max: 1 }, { target: { kind: 'fx', fxId: 9500, param: chainParam(9501, 'p') }, min: 0, max: 1 }] }];
    let n = 100;
    const c = renumberFx(fx, () => n++), k = c.rack!.chains[0];
    expect([c.id, k.id, k.fx[0].id]).toEqual([100, 101, 102]);
    expect(c.rack!.macros![0].maps!.map(m => m.target)).toEqual([{ kind: 'mix', fxId: 102 }, { kind: 'fx', fxId: 100, param: chainParam(101, 'p') }]);
  });

  it('keeps the suite effects\' delay-changing parameters off macros', () => {
    const { q } = withFx({ ...rackFx(chain(9501, newFx(cat, 9510, 'forge', 120))) });
    expect(setsLatency(q, { kind: 'fx', fxId: 9510, param: 'os' })).toBe(true);
    expect(setsLatency(q, { kind: 'mix', fxId: 9510 })).toBe(false);
  });
});
