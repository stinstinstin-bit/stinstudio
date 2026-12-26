// Chop's face (SuiteInstruments.tsx `ChopFace`) against the MockBackend: the "Start here" chips include the factory instrument
// presets, and pressing Felt Keys loads the instrument onto the channel (Multi, its zone map, the preset lit), showing the chip
// busy while it loads.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel, Id } from '../api/types';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let P: typeof import('../state/pattern');
let chop: typeof import('../lib/chop');
let SI: typeof import('./SuiteInstruments');
let chan: Id;

type Smp = Extract<Channel, { kind: 'sample' }>;
const live = () => P.chanById(chan) as Smp;
const chips = () => [...document.querySelectorAll<HTMLButtonElement>('.suite-chips .chip')];
async function land() { for (let i = 0; i < 8; i++) { await nextTask(); settle(); } }

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  P = await import('../state/pattern');
  chop = await import('../lib/chop');
  SI = await import('./SuiteInstruments');
  if (!store.S.catalog?.chop) store.setS('catalog', await mock.fxCatalog());
  await syncEngine(mock, store, edit);
  const r = await mock.importAudio({ paths: ['/samples/vox.wav'], step: false });
  await syncEngine(mock, store, edit);
  await land();
  P.addSampler(r.sourceIds[0]);
  await land();
  chan = P.channels().filter(c => c.kind === 'sample').at(-1)!.id;
  edit.commit([P.chanOp(chop.withChopOn(store.S.catalog!.chop!, live()))], 'Chop on');
  await land();
}, 30_000);

describe('Chop face: factory instrument presets', () => {
  it('lists Felt Keys, Choir Ahh and Dusty Keys in Start here, and a press loads the instrument', async () => {
    render(() => <SI.ChopFace c={live()} />);
    await land();
    const names = chips().map(b => b.textContent);
    for (const n of ['Felt Keys', 'Choir Ahh', 'Dusty Keys']) expect(names).toContain(n);
    const felt = chips().find(b => b.textContent === 'Felt Keys')!;
    fireEvent.click(felt);
    await nextTask(); settle();
    expect(chips().find(b => b.textContent?.startsWith('Felt Keys'))!.getAttribute('aria-busy')).toBe('true');
    for (let i = 0; i < 40 && !live().chop?.multi; i++) { await new Promise(r => setTimeout(r, 10)); await syncEngine(mock, store, edit); settle(); }
    await land();
    const v = live().chop!;
    expect(v.params.mode).toBe(chop.MODE_MULTI);
    expect(v.multi?.from).toBe('Felt Keys');
    const lit = chips().find(b => b.classList.contains('on'));
    expect(lit?.textContent).toBe('Felt Keys');
    expect(lit?.getAttribute('aria-busy')).toBe('false');
    expect(document.querySelector('.suite-up')?.textContent).toContain('made in StinStudio');
  });
});
