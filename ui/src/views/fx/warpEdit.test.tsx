// Warp edits against the mock engine: naming a slot, and picking the insert whose notes play them.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../../api/mock';
import { newFx } from '../../lib/presets';
import { syncEngine } from '../../test/engine';
import { renameSlot, WarpViz } from './warp';

vi.mock('../../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../../state/store');
let edit: typeof import('../../state/edit');
let ui: typeof import('../../state/ui');
const FX = 987654;
const sync = () => syncEngine(mock, store, edit);
const warp = () => store.findFx(FX)!.f;

beforeEach(async () => {
  mock = (await (await import('../../api/backend')).getBackend()) as MockBackend;
  store = await import('../../state/store');
  edit = await import('../../state/edit');
  ui = await import('../../state/ui');
  await sync();
  store.setS('catalog', await mock.fxCatalog());
  const A = await import('../../state/actions');
  const host = store.S.project.inserts.filter(m => m.id !== 0)[1];
  edit.commit([A.fxOp(newFx(store.S.catalog!, FX, 'warp', 120), host.id)], 'add');
  await sync();
}, 30_000);

/** Types `name` into the open rename field. */
async function type(name: string) {
  const it = ui.U.menu!.items.find(i => i.t === 'rename') as { value: string; done: (v: string) => void };
  it.done(name);
  await sync();
  return it.value;
}

describe('Warp slots', () => {
  it('a slot takes a typed name in one undo step, and an empty one restores the factory name', async () => {
    const viz = new WarpViz(), before = JSON.stringify(warp().maps!.time[3].points), factory = warp().maps!.time[3].name;
    renameSlot(0, 0, FX, viz, 3);
    await type('  Drop fill ' + 'x'.repeat(60));
    expect(warp().maps!.time[3].name).toBe(('Drop fill ' + 'x'.repeat(60)).slice(0, 32));
    expect(JSON.stringify(warp().maps!.time[3].points)).toBe(before);
    expect(viz.edit.time).toBe(3);
    renameSlot(0, 0, FX, viz, 3);
    expect((await type('')).startsWith('Drop fill')).toBe(true);
    expect(warp().maps!.time[3].name).toBe(factory);
  });
  it('listens to another insert, and the menu of sources says so', async () => {
    const SC = await import('../../state/sidechain');
    const src = store.S.project.inserts.filter(m => m.id !== 0)[0];
    await SC.setKey(FX, src.id);
    await sync();
    expect(warp().key).toBe(src.id);
    expect(SC.keyMenu(FX).some(i => i.t === 'item' && i.checked)).toBe(true);
  });
});
