// @vitest-environment jsdom
// Effect racks as the menus make them: grouping effects and taking the rack apart again keeps
// what was silent silent, and says so when the sound changes.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTask, settle } from '../test/settle';
import { t } from '../lib/i18n';
import type { Channel, Id } from '../api/types';
import type { RackChannel } from '../lib/stinRack';

let store: typeof import('./store');
let ui: typeof import('./ui');
let R: typeof import('./racks');
let E: typeof import('./edit');
const tick = () => vi.waitFor(async () => { await nextTask(); await E.settled(); settle(); }, { timeout: 5000, interval: 25 });
const insert = () => store.S.project.inserts.find(m => m.fx.length > 1 || m.fx.some(f => f.rack))!;

beforeEach(async () => {
  const backend = await import('../api/backend');
  const mock = await backend.getBackend();
  store = await import('./store'); ui = await import('./ui'); R = await import('./racks'); E = await import('./edit');
  await mock.projectOpen();
  store.replaceState(await mock.getState());
  settle();
});

const group = async (): Promise<{ id: Id; before: Id[] }> => {
  const m = insert(), before = m.fx.map(f => f.id);
  const id = R.groupFx(m, before)!;
  await tick();
  expect(insert().fx.map(f => f.type)).toEqual(['stinRack']);
  return { id, before };
};

describe('taking an effect rack apart', () => {
  it('gives the same effects back in order', async () => {
    const { id, before } = await group();
    R.ungroupFx(id); await tick();
    expect(insert().fx.map(f => f.id)).toEqual(before);
    expect(insert().fx.some(f => f.bypass)).toBe(false);
    expect(ui.U.readout).toBe(t('b.rack.ungrouped'));
  });

  it('says the sound changed when a dry chain played beside the effects', async () => {
    const { id } = await group();
    E.commit(R.fxChainsOp(id, l => [...l, R.newFxChain()]), 'x'); await tick();
    R.ungroupFx(id); await tick();
    expect(ui.U.readout).toBe(t('b.rack.ungroupedMany'));
  });

  it('leaves the effects of a chain that was off switched off', async () => {
    const { id, before } = await group();
    E.commit(R.patchFxChain(id, store.findFx(id)!.f.rack!.chains[0].id, { muted: true }), 'x'); await tick();
    R.ungroupFx(id); await tick();
    expect(insert().fx.map(f => [f.id, f.bypass])).toEqual(before.map(x => [x, true]));
  });
});

describe('racks of channels', () => {
  const chans = () => store.S.project.channels!;
  const undo = async () => { store.replaceState((await (await import('../api/backend')).be().undo()) as never); settle(); };
  const rackOf = (id: Id) => chans().find(c => c.id === id) as RackChannel;

  it('makes a drum rack over the channels and takes it apart again, one undo step each', async () => {
    const before = JSON.stringify(chans()), [a, b] = chans();
    const id = (await R.makeRack([a, b], 'drums'))!; settle();
    expect(chans().slice(0, 3).map(c => c.id)).toEqual([id, a.id, b.id]);
    expect(rackOf(id).rack.chains.map(x => x.pad)).toEqual([36, 37]);
    await R.explodeRack(rackOf(id)); settle();
    expect(JSON.stringify(chans())).toBe(before);
    await undo(); expect(rackOf(id).kind).toBe('stinRack');
    await undo(); expect(JSON.stringify(chans())).toBe(before);
    expect(await R.makeRack([], 'layers')).toBeNull();
  });

  it('clones a rack with its channels, notes and macros on the copies', async () => {
    const P = await import('./pattern');
    const [a, b] = chans(), n = chans().length;
    const id = (await R.makeRack([a, b], 'layers'))!; settle();
    const h = R.macroHost(id)!, ins = store.S.project.inserts[1].id;
    R.setMacro(h, 0, { value: 0.5, maps: [
      { target: { kind: 'chanVol', id: a.id }, min: 0, max: 1 }, { target: { kind: 'insertPan', id: ins }, min: 0, max: 1 },
    ] }, 'x');
    await tick();
    await P.cloneChannel(rackOf(id)); await tick();
    expect(chans()).toHaveLength(n + 1 + 3);
    const [copy, a2, b2] = chans().slice(3, 6) as [RackChannel, Channel, Channel];
    expect(copy.name).toBe(rackOf(id).name + ' 2'); expect([a2.name, b2.name]).toEqual([a.name + ' 2', b.name + ' 2']);
    expect(copy.rack.chains.map(x => x.chan)).toEqual([a2.id, b2.id]);
    expect(copy.rack.macros![0].maps!.map(m => m.target)).toEqual([{ kind: 'chanVol', id: a2.id }]);
    expect(rackOf(id).rack.macros![0].maps).toHaveLength(2);
    const pt = store.S.project.patterns.find(p => p.notes.some(x => x.ch === a.id))!;
    const of = (ch: Id) => pt.notes.filter(x => x.ch === ch).map(x => [x.step, x.len]);
    expect(of(a2.id)).toEqual(of(a.id));
    await undo(); expect(chans()).toHaveLength(n + 1);
  });

  it('adds an empty rack', async () => {
    const id = (await import('./pattern')).addRack('drums'); await tick();
    expect(rackOf(id).rack).toEqual({ mode: 'drums', chains: [] });
  });
});
