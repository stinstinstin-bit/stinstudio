// @vitest-environment jsdom
// Effect racks as the menus make them: grouping effects and taking the rack apart again keeps
// what was silent silent, and says so when the sound changes.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTask, settle } from '../test/settle';
import { t } from '../lib/i18n';
import type { Id } from '../api/types';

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
