// @vitest-environment jsdom
// Bloom's panel: the macros pad reads the two macros, a stage's name switches it and its bar shows
// how much of it you hear, the hold chip commits its toggle, a synced grain stage swaps its rate
// field for a pitch field, the resonate card says what key it is tuned to, a field's arrow keys
// commit, and a bloom with no params at all still renders.
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../../api/mock';
import type { Fx } from '../../api/types';
import { bloomKey } from '../../lib/bloom';
import { t } from '../../lib/i18n';
import { newFx } from '../../lib/presets';
import { nextTask, settle } from '../../test/settle';
import { resetDblCheck } from '../../ui/drag';

let mock: MockBackend;
let store: typeof import('../../state/store');
let edit: typeof import('../../state/edit');

const FXID = 501;
const ins = () => store.S.project.inserts[1]!;
const fx = () => ins().fx.find(f => f.id === FXID)!;
/** Waits until a macrotask passed and the edit queue answered everything (bounded). */
const tick = async () => {
  await vi.waitFor(async () => { await nextTask(); await edit.settled(); settle(); }, { timeout: 5000, interval: 25 });
};
const engineFx = async () =>
  ((await mock.getState()).project.inserts.find(m => m.id === 1)!.fx.find(f => f.id === FXID))!;

/** A fresh bloom with the catalog's defaults, plus overrides, on mixer insert 1. */
const putBloom = async (over: Record<string, number> = {}) => {
  const f = newFx(store.S.catalog!, FXID, 'bloom', store.S.project.bpm);
  const withOver = { ...f, params: { ...f.params, ...over } };
  await mock.applyOps([{ op: 'putFx', insertId: 1, fx: withOver }]);
  store.replaceState(await mock.getState());
  settle();
  render(() => <BloomPanel fx={fx()} />);
  settle();
};

let BloomPanel: typeof import('./BloomPanel').BloomPanel;
const open = async (over: Record<string, number> = {}) => {
  cleanup();
  await putBloom(over);
};

beforeEach(async () => {
  localStorage.clear();
  resetDblCheck();
  const backend = await import('../../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../../state/store');
  edit = await import('../../state/edit');
  await mock.projectNew();
  store.replaceState(await mock.getState());
  store.setS('catalog', await mock.fxCatalog());
  await settle();
  ({ BloomPanel } = await import('./BloomPanel'));
});

describe('BloomPanel', () => {
  it('the macros pad reads the motion and density it is set to', async () => {
    await open({ motion: 20, density: -40 });
    const pad = document.querySelector('[data-bloom-pad]')!;
    expect(pad.getAttribute('aria-valuenow')).toBe('20');
    expect(document.querySelector('.bl-padval')!.textContent).toBe('+20 · -40');
    // the puck sits where the two macros put it
    const puck = document.querySelector('.bl-puck') as HTMLElement;
    expect(puck.style.left).toBe('60%');
    expect(puck.style.top).toBe('70%');
  });

  it('a stage head shows its percentage; clicking the stage\u2019s name switches it on', async () => {
    await open({ gmix: 0 });
    const head = () => document.querySelector('[data-stage="gmix"]')!.closest('.bl-head') as HTMLElement;
    expect(head().querySelector('.bl-bar span')!.textContent).toBe('0%');
    expect(head().querySelector('.bl-name')!.classList.contains('on')).toBe(false);
    fireEvent.click(head().querySelector('.bl-name')!);
    await tick();
    expect((await engineFx()).params.gmix).toBe(100);
    expect(head().querySelector('.bl-bar span')!.textContent).toBe('100%');
    expect(head().querySelector('.bl-name')!.classList.contains('on')).toBe(true);
  });

  it('the hold chip commits its toggle', async () => {
    await open();
    const hold = document.querySelector('[data-param="ghold"]')!;
    expect(hold.classList.contains('on')).toBe(false);
    fireEvent.click(hold);
    await tick();
    expect((await engineFx()).params.ghold).toBe(1);
    expect(document.querySelector('[data-param="ghold"]')!.classList.contains('on')).toBe(true);
  });

  it('a synced grain stage swaps its rate field for a pitch field; free running shows the rate again', async () => {
    await open({ gsync: 3 });
    expect(document.querySelector('[data-param="gdens"]')).toBeNull();
    expect(document.querySelector('[data-param="gpitch"]')).toBeTruthy();
    cleanup();
    await putBloom({});
    expect(document.querySelector('[data-param="gdens"]')).toBeTruthy();
  });

  it('the resonate card says what key it is tuned to', async () => {
    await open();
    const e = (await import('../../lib/bloom')).bloomEff(fx().params);
    const k = bloomKey(e, store.S.project.key, store.S.project.scale ?? 1);
    const expected = k.none
      ? t('c.fx.bl.noKey')
      : (await import('../../lib/pitch')).NOTE_NAMES[k.key] + ' ' + t((['c.fx.bl.sc0', 'c.fx.bl.sc1', 'c.fx.bl.sc2', 'c.fx.bl.sc3', 'c.fx.bl.sc4'] as const)[k.scale]);
    expect(document.querySelector('[data-bloom-tuned]')!.textContent).toBe(t('c.fx.bl.tunedTo', { k: expected }));
  });

  it('arrow keys step a field and commit through the engine', async () => {
    await open();
    // the knob wrapper shares data-param; the scrub field is the .bl-field
    const field = document.querySelector('[data-param="gspray"]') as HTMLElement;
    const before = (await engineFx()).params.gspray;
    fireEvent.keyDown(field, { key: 'ArrowUp' });
    // the commit is sent in the background: wait for it, not for a fixed moment
    await vi.waitFor(async () => expect((await engineFx()).params.gspray).toBeGreaterThan(before));
  });

  it('a bloom with no params at all still renders, at the neutral macros', async () => {
    const bare = { ...newFx(store.S.catalog!, FXID, 'bloom', 128), params: {} } as unknown as Fx;
    await mock.applyOps([{ op: 'putFx', insertId: 1, fx: bare }]);
    store.replaceState(await mock.getState());
    settle();
    render(() => <BloomPanel fx={fx()} />);
    settle();
    expect(document.querySelector('.bl-padval')!.textContent).toBe('0 · 0');
    // the cards and the strip are all there
    expect(document.querySelectorAll('.bl-card').length).toBe(3);
    expect(document.querySelector('[data-param="gsize"]')).toBeTruthy();
  });
});
