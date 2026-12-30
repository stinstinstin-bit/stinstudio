// @vitest-environment jsdom
// Effect racks as the menus make them: grouping effects and taking the rack apart again keeps
// what was silent silent, and says so when the sound changes.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@solidjs/testing-library';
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

describe('named rack variations', () => {
  it('saves distinct positions, recalls together, renames and removes with undo', async () => {
    const [a, b] = store.S.project.channels!;
    const id = (await R.makeRack([a, b], 'layers'))!; await tick();
    R.setMacro(R.macroHost(id)!, 0, { value: .2, maps: [{ target: { kind: 'chanVol', id: a.id }, min: 0, max: 1 }] }, 'map'); await tick();
    R.setMacro(R.macroHost(id)!, 1, { value: .3, maps: [{ target: { kind: 'chanVol', id: b.id }, min: 0, max: 1 }] }, 'map'); await tick();
    const { MacroSection } = await import('../views/MacroSection');
    const view = render(() => <MacroSection host={R.macroHost(id)!} />);
    const input = view.getByLabelText(t('b.rack.variationName'));
    fireEvent.input(input, { target: { value: 'Verse' } });
    fireEvent.click(view.getByText(t('b.rack.variationSave'))); await tick();
    E.commit(R.macroOps(id, 0, .8), 'turn'); await tick();
    E.commit(R.macroOps(id, 1, .9), 'turn'); await tick();
    fireEvent.input(input, { target: { value: 'Drop' } });
    fireEvent.click(view.getByText(t('b.rack.variationSave'))); await tick();
    expect(R.macroHost(id)!.variations.map(v => [v.name, ...v.values.slice(0, 2)])).toEqual([['Verse', .2, .3], ['Drop', .8, .9]]);
    const select = view.getByLabelText(t('b.rack.variations'));
    fireEvent.change(select, { target: { value: 'Verse' } });
    fireEvent.click(view.getByText(t('b.rack.variationRecall'))); await tick();
    expect(R.macroHost(id)!.macros.slice(0, 2).map(m => m.value)).toEqual([.2, .3]);
    expect(store.S.project.channels!.find(c => c.id === a.id)!.vol).toBeCloseTo(.2);
    expect(store.S.project.channels!.find(c => c.id === b.id)!.vol).toBeCloseTo(.3);
    const backend = await import('../api/backend');
    store.replaceState((await backend.be().undo()) as never); settle();
    expect(R.macroHost(id)!.macros.slice(0, 2).map(m => m.value)).toEqual([.8, .9]);
    fireEvent.input(input, { target: { value: 'Intro' } });
    fireEvent.click(view.getByText(t('b.rack.variationRename'))); await tick();
    expect(R.macroHost(id)!.variations.map(v => v.name)).toEqual(['Intro', 'Drop']);
    fireEvent.click(view.getByText(t('b.rack.variationRemove'))); await tick();
    expect(R.macroHost(id)!.variations.map(v => v.name)).toEqual(['Drop']);
    expect(R.saveVariation(id, 'Drop')).toBe(false);
    store.replaceState((await backend.be().undo()) as never); settle();
    expect(R.macroHost(id)!.variations.map(v => v.name)).toEqual(['Intro', 'Drop']);
  });
  it('effect rack can independently store and recall positions', async () => {
    const { id } = await group();
    E.commit(R.macroOps(id, 0, .66), 'turn'); await tick();
    expect(R.saveVariation(id, 'Wide')).toBe(true); await tick();
    E.commit(R.macroOps(id, 0, .12), 'turn'); await tick();
    R.recallVariation(id, 'Wide'); await tick();
    expect(R.macroHost(id)!.macros[0].value).toBeCloseTo(.66);
    expect(R.macroHost(id)!.variations[0].values).toEqual([.66, 0, 0, 0, 0, 0, 0, 0]);
  });
});
