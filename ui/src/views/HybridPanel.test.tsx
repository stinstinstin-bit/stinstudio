// The Hybrid window: its Play and Edit views, macro names, the XY pad, the source picker, and the
// sections a mode leaves out of use — all against the MockBackend, read back from the engine.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel } from '../api/types';
import { HYBRID_CATALOG } from '../api/hybridCatalog';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let P: typeof import('../state/pattern');
let A: typeof import('../state/actions');
let HP: typeof import('./HybridPanel');

type Hyb = Extract<Channel, { kind: 'hybrid' }>;
const hyb = () => P.channels().find(c => c.kind === 'hybrid') as Hyb;
const engineHyb = async () => (await mock.getState()).project.channels?.find(c => c.kind === 'hybrid') as Hyb;
const $ = <T extends Element = HTMLElement>(sel: string) => document.querySelector<T & HTMLElement>(sel)!;

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  const edit = await import('../state/edit');
  P = await import('../state/pattern');
  A = await import('../state/actions');
  HP = await import('./HybridPanel');
  HP.setHybridPanelView('play');
  await syncEngine(mock, store, edit);
  if (!store.S.catalog) store.setS('catalog', await mock.fxCatalog());
  if (!P.channels().some(c => c.kind === 'hybrid')) P.addHybrid(HYBRID_CATALOG.presets[0].name);
  await nextTask();
  settle();
}, 30_000); // the first case imports the whole Hybrid window

async function open() {
  render(() => <HP.HybridPanel c={hyb()} />);
  for (let i = 0; i < 4; i++) { await nextTask(); settle(); }
}
async function land() { for (let i = 0; i < 4; i++) { await nextTask(); settle(); } }

describe('Hybrid window', () => {
  it('opens on Play; one click shows Edit and back, and a locate of a deep parameter shows Edit', async () => {
    await open();
    const root = $('[data-hybrid-view]');
    expect(root.dataset.hybridView).toBe('play');
    expect($('.hyb-play')).toBeTruthy();
    expect(document.querySelector('.hyb-edit')).toBeNull();
    const [play, edit] = [...document.querySelectorAll<HTMLElement>('.hyb-views [role=tab]')];
    fireEvent.click(edit);
    settle();
    expect(root.dataset.hybridView).toBe('edit');
    expect(edit.getAttribute('aria-selected')).toBe('true');
    expect($('.hyb-edit')).toBeTruthy();
    fireEvent.click(play);
    settle();
    expect(root.dataset.hybridView).toBe('play');
    // the Play view has the macros and the sculpt knobs: those stay on Play, the rest go to Edit
    HP.showHybridParam('hy_tone'); settle();
    expect(root.dataset.hybridView).toBe('play');
    HP.showHybridParam('gr_size'); settle();
    expect(root.dataset.hybridView).toBe('edit');
    // the top bar is in both views: Edit stays; a macro (Play only) brings Play back
    HP.showHybridParam('fx_out'); settle();
    expect(root.dataset.hybridView).toBe('edit');
    HP.showHybridParam('macro2'); settle();
    expect(root.dataset.hybridView).toBe('play');
  }, 30_000); // the first render builds both views' modules under a loaded worker

  it('mounts a single toolbar in the channel header and keeps view switching live', async () => {
    const host = document.createElement('div');
    const panel = render(() => <HP.HybridPanel c={hyb()} toolbar={host} />);
    await land();
    expect(document.querySelector('.hyb .hyb-top')).toBeNull();
    expect(host.querySelectorAll('.hyb-top')).toHaveLength(1);
    fireEvent.click(host.querySelector('.hyb-views button:last-child')!);
    settle();
    expect($('.hyb-edit .hyb-voice')).toBeTruthy();
    panel.unmount();
    expect(host.querySelector('.hyb-top')).toBeNull();
  });

  it('a double-click on a macro name renames it: stored in `macros`, one undo step', async () => {
    await open();
    const lab = $('[data-macro="3"] .lab');
    fireEvent.dblClick(lab);
    settle();
    const input = $<HTMLInputElement>('.hyb-mname');
    expect(input).toBeTruthy();
    input.value = 'Shimmer';
    fireEvent.keyDown(input, { key: 'Enter' });
    await land();
    const names = (await engineHyb()).hybrid.macros!;
    expect(names[2]).toBe('Shimmer');
    expect($('[data-macro="3"] .lab').textContent).toContain('Shimmer');
    await A.undo();
    await land();
    expect((await engineHyb()).hybrid.macros?.[2]).not.toBe('Shimmer');
  });

  it('Esc leaves a macro name as it was', async () => {
    await open();
    const before = (await engineHyb()).hybrid.macros;
    fireEvent.dblClick($('[data-macro="1"] .lab'));
    settle();
    const input = $<HTMLInputElement>('.hyb-mname');
    input.value = 'Nope';
    fireEvent.keyDown(input, { key: 'Escape' });
    await land();
    expect(document.querySelector('.hyb-mname')).toBeNull();
    expect((await engineHyb()).hybrid.macros).toEqual(before);
  });

  it('the XY pad moves Macro 1 (X) and Macro 2 (Y) in one undo step', async () => {
    await open();
    const pad = $('.hyb-xy'), inner = $('.hyb-xy-in');
    inner.getBoundingClientRect = () => ({ left: 0, top: 0, right: 200, bottom: 200, width: 200, height: 200, x: 0, y: 0, toJSON() {} });
    const before = await engineHyb();
    pad.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, buttons: 1, clientX: 20, clientY: 180, detail: 1 }));
    window.dispatchEvent(new PointerEvent('pointermove', { buttons: 1, clientX: 100, clientY: 100 }));
    window.dispatchEvent(new PointerEvent('pointermove', { buttons: 1, clientX: 150, clientY: 50 }));
    window.dispatchEvent(new PointerEvent('pointerup', { clientX: 150, clientY: 50 }));
    await land();
    const p = (await engineHyb()).hybrid.params;
    expect(p.macro1).toBeCloseTo(75, 0);
    expect(p.macro2).toBeCloseTo(75, 0);
    // the knobs show the same values
    expect($('[data-macro="1"]').textContent).toContain('75');
    await A.undo();
    await land();
    const back = (await engineHyb()).hybrid.params;
    expect(back.macro1 ?? 0).toBe(before.hybrid.params.macro1 ?? 0);
    expect(back.macro2 ?? 0).toBe(before.hybrid.params.macro2 ?? 0);
  });

  it('links to the desktop download when the demo cannot list sampled instruments', async () => {
    const keysStatus = vi.spyOn(mock, 'keysStatus').mockRejectedValue(
      new Error('keys_status is not available in the browser demo: download StinStudio for it'),
    );
    try {
      await open();
      fireEvent.click($('.hyb-toggle'));
      fireEvent.click($('[data-src-tab="inst"]'));
      settle();
      const link = $<HTMLAnchorElement>('.hyb-hint a');
      expect(link.textContent).toBe('download StinStudio');
      expect(link.href).toBe('https://github.com/stinstinstin-bit/stinstudio/releases/latest');
    } finally { keysStatus.mockRestore(); }
  });

  it('the source picker plays an instrument, a texture, or a sample of the project', async () => {
    await open();
    expect($('.hyb-toggle').getAttribute('aria-expanded')).toBe('false');
    fireEvent.click($('.hyb-toggle'));
    settle();
    expect($('.hyb-toggle').getAttribute('aria-expanded')).toBe('true');
    fireEvent.click($('[data-inst="upright-piano"]'));
    await land();
    expect((await engineHyb()).hybrid.instrument).toBe('upright-piano');
    fireEvent.click($('[data-src-tab="tex"]'));
    settle();
    const tex = HYBRID_CATALOG.textures[1];
    fireEvent.click($(`[data-tex="${tex.id}"]`));
    await land();
    expect((await engineHyb()).hybrid.instrument).toBe('tex:' + tex.id);
    expect($('.hyb-src-now').textContent).toContain(tex.name);
    fireEvent.click($('[data-src-tab="own"]'));
    settle();
    const src = store.S.project.sources[0];
    fireEvent.click($(`[data-source="${src.id}"]`));
    await land();
    const h = (await engineHyb()).hybrid;
    expect(h.sample).toBe(src.id);
    expect($('.hyb-src-now').textContent).toContain(src.name);
    expect($('[data-choose-file]')).toBeTruthy();
    // an instrument again: the sample gives way
    fireEvent.click($('[data-src-tab="inst"]'));
    settle();
    fireEvent.click($('[data-inst="grand-piano"]'));
    await land();
    expect((await engineHyb()).hybrid).toMatchObject({ instrument: 'grand-piano' });
    fireEvent.keyDown($('[data-inst="grand-piano"]'), { key: 'Escape' });
    settle();
    expect($('.hyb-toggle').getAttribute('aria-expanded')).toBe('false');
    expect($('.hyb-disp canvas')).toBeTruthy();
    expect((await engineHyb()).hybrid.sample).toBeUndefined();
  });

  it('the layer filter and envelope need the own path, the granular section needs Granular: disabled, with the reason', async () => {
    HP.setHybridPanelView('edit');
    await open();
    const gates = () => [...document.querySelectorAll<HTMLElement>('.hyb-gate')];
    const route = hyb().hybrid.params.smp_route ?? 0, play = hyb().hybrid.params.smp_play ?? 0;
    expect(route).toBe(0);
    expect(play).toBe(0);
    expect(gates()).toHaveLength(3);
    for (const g of gates()) {
      expect(g.getAttribute('aria-disabled')).toBe('true');
      expect((g as HTMLElement & { inert: boolean }).inert).toBe(true);
    }
    expect(gates()[0].textContent).toContain('Route: Own path to use');
    expect(gates()[2].textContent).toContain('Play: Granular to use');
    const btn = (name: string) => [...document.querySelectorAll<HTMLButtonElement>('.hyb-edit button')].find(b => b.textContent === name)!;
    fireEvent.click(btn('Own path'));
    await land();
    expect((await engineHyb()).hybrid.params.smp_route).toBe(1);
    expect(gates()[0].getAttribute('aria-disabled')).toBeNull();
    expect(gates()[1].getAttribute('aria-disabled')).toBeNull();
    expect(gates()[2].getAttribute('aria-disabled')).toBe('true');
    fireEvent.click(btn('Granular'));
    await land();
    expect((await engineHyb()).hybrid.params.smp_play).toBe(1);
    expect(gates()[2].getAttribute('aria-disabled')).toBeNull();
  });
});

describe('Hybrid window: mock parity', () => {
  it('the engine mock rejects a sample that is not in the project, and clears one whose source goes', async () => {
    const c = store.plain(hyb());
    await expect(mock.applyOps([{ op: 'putChannel', channel: { ...c, hybrid: { ...c.hybrid, sample: 999999 } } }])).rejects.toThrow(/source/);
    const src = store.S.project.sources[0];
    await mock.applyOps([{ op: 'putChannel', channel: { ...c, hybrid: { ...c.hybrid, sample: src.id } } }]);
    expect((await engineHyb()).hybrid.sample).toBe(src.id);
    await mock.applyOps([{ op: 'removeSource', id: src.id }]);
    expect((await engineHyb()).hybrid.sample).toBeUndefined();
  });

  it('a synth channel rejects Hybrid-only parameters; a preset load brings its macro names', async () => {
    P.addSynth(null);
    await land();
    const s = store.plain(P.channels().find(c => c.kind === 'synth')!);
    assert(s.kind === 'synth');
    await expect(mock.applyOps([{ op: 'putChannel', channel: { ...s, synth: { ...s.synth, params: { ...s.synth.params, gr_size: 50 } } } }])).rejects.toThrow();
    const preset = HYBRID_CATALOG.presets.find(p => p.macros.length) ?? HYBRID_CATALOG.presets[0];
    P.addHybrid(preset.name);
    await land();
    const all = (await mock.getState()).project.channels!.filter(c => c.kind === 'hybrid') as Hyb[];
    expect(all.at(-1)!.hybrid.macros).toEqual(preset.macros);
  });
});

function assert(v: unknown): asserts v { if (!v) throw new Error('assertion'); }
