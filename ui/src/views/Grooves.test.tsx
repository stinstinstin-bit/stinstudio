// The groove picker in the Channel Rack, the Browser's Grooves tab and the Piano roll's quantize:
// what they write, in one undo step, with the notes left as they are.
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { t } from '../lib/i18n';
import type { MenuItem } from '../state/ui';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');
let grooves: typeof import('../state/grooves');
let pattern: typeof import('../state/pattern');

beforeEach(async () => {
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  grooves = await import('../state/grooves');
  pattern = await import('../state/pattern');
  await syncEngine(mock, store, edit);
  for (const g of [...grooves.pool()]) grooves.removeGroove(g); // the mock's project lives across tests
  await syncEngine(mock, store, edit);
  ui.setU({ menu: null, mixView: false });
}, 30000);
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const engine = async () => { await syncEngine(mock, store, edit); return (await mock.getState()).project; };
const pick = (items: MenuItem[], ...path: string[]): Extract<MenuItem, { t: 'item' }> => {
  const it = items.find(i => 'label' in i && i.label === path[0]) as Extract<MenuItem, { t: 'item' | 'sub' }>;
  if (!it) throw new Error(`no ${path[0]}`);
  return it.t === 'sub' ? pick(it.items, ...path.slice(1)) : it;
};

describe('grooves', () => {
  it('the rack picks a factory groove: pool and pattern in one undo step, and Swing says why it is off', async () => {
    const { ChannelRack } = await import('./ChannelRack');
    ui.setU('rackWin', { x: 10, y: 60, w: 900, h: 400, z: 3 });
    render(() => <ChannelRack z={3} />);
    settle();
    const id = pattern.curPat()!.id, notes = JSON.stringify((await engine()).patterns.find(p => p.id === id)!.notes);
    fireEvent.click(document.querySelector('[data-groove]')!);
    settle();
    pick(ui.U.menu!.items, t('b.gv.factory'), 'Shuffle 8').act();
    const p = await engine(), pt = p.patterns.find(x => x.id === id)!;
    expect(p.stin!.grooves!.map(g => g.name)).toEqual(['Shuffle 8']);
    expect(pt.stinFeel!.groove!.groove).toBe(p.stin!.grooves![0].id);
    expect(JSON.stringify(pt.notes)).toBe(notes);
    settle();
    expect(document.querySelector('[data-groove]')!.textContent).toBe('Shuffle 8');
    expect(document.querySelector(`[title="${t('b.gv.swingOff')}"]`)).not.toBeNull();
    await mock.undo();
    const back = (await mock.getState()).project;
    expect(back.stin?.grooves).toBeUndefined();
    expect(back.patterns.find(x => x.id === id)!.stinFeel).toBeUndefined();
  });

  it('the Browser tab lists the pool, puts the pattern on a groove and takes it off', async () => {
    const { GroovesTab } = await import('./GroovesTab');
    const { FACTORY_GROOVES } = await import('../lib/feel');
    grooves.addFactory(FACTORY_GROOVES[0]);
    await engine();
    render(() => <GroovesTab />);
    settle();
    const row = document.querySelector<HTMLElement>('.gvitem')!;
    expect(row.textContent).toContain(FACTORY_GROOVES[0].name);
    expect(row.querySelectorAll('.hit')).toHaveLength(16);
    fireEvent.click(row);
    const id = pattern.curPat()!.id;
    expect((await engine()).patterns.find(p => p.id === id)!.stinFeel?.groove).toMatchObject({ timing: 1, velocity: 0 });
    grooves.removeGroove(grooves.pool()[0]);
    expect((await engine()).patterns.find(p => p.id === id)!.stinFeel).toBeUndefined();
  });

  it('takes a groove from an audio clip into the pool', async () => {
    vi.spyOn(mock, 'extractGroove').mockResolvedValue({ id: 0, name: 'break groove', base: 'sixteenth', points: [{}, { shift: 0.16 }] });
    const g = await grooves.extract({ clipId: 1, base: 'sixteenth' });
    expect(g!.id).toBeGreaterThan(0);
    expect((await engine()).stin!.grooves).toEqual([{ id: g!.id, name: 'break groove', base: 'sixteenth', points: [{}, { shift: 0.16 }] }]);
  });

  it('quantize sets the channel, changes it and takes it off', async () => {
    const pt = () => pattern.curPat()!, ch = store.S.project.channels![0].id, id = pt().id;
    const q = async () => (await engine()).patterns.find(p => p.id === id)!.stinFeel?.quantize;
    grooves.setQuantize(pt(), ch, { grid: 1, amount: 1 });
    expect(await q()).toEqual({ [ch]: { grid: 1, amount: 1 } });
    grooves.quantizeMenu(pt(), ch, 1, 0, 0);
    settle();
    pick(ui.U.menu!.items, t('b.pr.quantizeEnds')).act();
    expect(await q()).toEqual({ [ch]: { grid: 1, amount: 1, ends: true } });
    grooves.setQuantize(pt(), ch, null);
    expect(await q()).toBeUndefined();
  });
});
