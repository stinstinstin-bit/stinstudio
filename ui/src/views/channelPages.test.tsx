// The channel settings pages: Functions (every channel), the sampler's loop and its Envelope page
// per target. Each control writes the channel through a project op the engine validates the same
// way (lib/pattern.ts mirrors model.rs).
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { Channel } from '../api/types';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';

const ctx: unknown = new Proxy({}, {
  get(_t, k) {
    if (k === 'measureText') return function measure() { return { width: 0 }; };
    return function any() { return { addColorStop() {}, data: new Uint8ClampedArray(4) }; };
  },
  set: () => true,
});
beforeAll(() => {
  HTMLCanvasElement.prototype.getContext = (() => ctx) as never;
  (globalThis as Record<string, unknown>).Path2D = class { moveTo() {} lineTo() {} rect() {} arc() {} closePath() {} bezierCurveTo() {} quadraticCurveTo() {} addPath() {} };
  (globalThis as Record<string, unknown>).ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} };
});

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');
let pat: typeof import('../state/pattern');
let A: typeof import('../state/actions');

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  pat = await import('../state/pattern');
  A = await import('../state/actions');
  if (!store.S.catalog) {
    store.setS('catalog', await mock.fxCatalog());
    await syncEngine(mock, store, edit);
    pat.addSynth(null);
  }
  await syncEngine(mock, store, edit);
  ui.setU({ mixView: false, editor: null, menu: null, rackWin: null, plugs: [] });
  const { App } = await import('../App');
  document.body.innerHTML = '';
  render(() => <App />);
  settle();
}, 60_000);

const sampler = () => store.S.project.channels!.find(c => c.kind === 'sample') as Extract<Channel, { kind: 'sample' }>;
const synth = () => store.S.project.channels!.find(c => c.kind === 'synth')!;
const byText = (root: ParentNode, sel: string, text: string) => [...root.querySelectorAll<HTMLElement>(sel)].find(e => e.textContent?.trim().startsWith(text))!;
const sync = async () => { settle(); await syncEngine(mock, store, edit); settle(); };

describe('Functions', () => {
  it('a synth channel: quick setups and the arpeggio reach the engine', async () => {
    const cw = await import('./ChannelWindow');
    cw.toggleChannelWindow(synth().id, true); settle();
    const win = document.querySelector('.chanwin')!;
    // no tabs: the instrument fills the window, the header's gear opens Functions
    expect(win.querySelector('.smptabs')).toBeNull();
    const gear = () => win.querySelector<HTMLElement>('.winhd [data-func-gear]')!;
    expect(gear().querySelector('.fndot')).toBeNull();
    fireEvent.click(gear()); settle();
    expect(gear().getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(byText(win, '.fnpage .shq', 'Slide bass')); await sync();
    expect(synth().func?.mono).toBe(true);
    expect(synth().func?.glide).toBeGreaterThan(0);
    fireEvent.click(win.querySelector<HTMLElement>('.fnpick [aria-label="Up-down"]')!); await sync();
    expect(synth().func?.arp.mode).toBe(3);
    fireEvent.click(byText(win, '.fnpage .shq', 'Echo 1/8')); await sync();
    expect(synth().func?.echo.on).toBe(true);
    // the gear's dot says something changes how the notes play
    expect(gear().querySelector('.fndot')).not.toBeNull();
    // the quick setup again undoes it
    fireEvent.click(byText(win, '.fnpage .shq', 'Slide bass')); await sync();
    expect(synth().func?.mono).toBe(false);
    // an invalid range is refused like the engine refuses it
    await expect(mock.applyOps([{ op: 'putChannel', channel: { ...JSON.parse(JSON.stringify(synth())), func: { ...JSON.parse(JSON.stringify(synth().func)), keyLo: 90, keyHi: 10 } } }])).rejects.toThrow(/key range/);
    // the gear again: the instrument is back
    fireEvent.click(gear()); settle();
    expect(gear().getAttribute('aria-pressed')).toBe('false');
    expect(win.querySelector('.fnpage')).toBeNull();
    cw.closeChannelWindow(); settle();
  });
  it('Scale and Chord: the song key or its own, presets and single notes', async () => {
    const cw = await import('./ChannelWindow');
    cw.toggleChannelWindow(synth().id, true); settle();
    const win = document.querySelector('.chanwin')!;
    fireEvent.click(win.querySelector<HTMLElement>('.winhd [data-func-gear]')!); settle();
    const scale = () => win.querySelector<HTMLElement>('[data-fn="scale"]')!, chord = () => win.querySelector<HTMLElement>('[data-fn="chord"]')!;
    // before the arpeggiator, as in the sound
    const cards = [...win.querySelectorAll<HTMLElement>('.fncards .fnct')].map(e => e.textContent!.trim());
    expect(cards.slice(0, 2)).toEqual(['Scale', 'Chord']);
    fireEvent.click(scale().querySelector<HTMLElement>('.fnpw')!); await sync();
    expect(synth().func?.stinScale).toMatchObject({ on: true, follow: true });
    fireEvent.click(byText(scale(), '.fnpick button', 'Own key')); await sync();
    const pick = scale().querySelector<HTMLSelectElement>('select[aria-label="Scale"]')!;
    fireEvent.change(pick, { target: { value: '2' } }); await sync();
    fireEvent.click(byText(scale(), '.fnpick button', 'Up')); await sync();
    expect(synth().func?.stinScale).toMatchObject({ follow: false, scale: 2, mode: 'up' });
    fireEvent.click(byText(chord(), '.fnpick button', 'Sus 4')); await sync();
    expect(synth().func?.stinChord).toMatchObject({ on: true, n: 2 });
    expect(chord().querySelectorAll('[data-chord-note]')).toHaveLength(2);
    fireEvent.click(chord().querySelector<HTMLElement>('[data-chord-add]')!); await sync();
    expect(synth().func?.stinChord?.notes.slice(0, 3).map(x => x.semi)).toEqual([5, 7, 10]);
    fireEvent.click(chord().querySelector<HTMLElement>('[data-chord-note="0"] button')!); await sync();
    expect(synth().func?.stinChord).toMatchObject({ n: 2 });
    fireEvent.click(win.querySelector<HTMLElement>('.winhd [data-func-gear]')!); settle();
    cw.closeChannelWindow(); settle();
  });
});

describe('the keyboard of an instrument window', () => {
  it('a synth has one, hidden at first; the piano button in the title bar shows and hides it', async () => {
    const cw = await import('./ChannelWindow');
    const { prefs, resetPrefs } = await import('../state/prefs');
    resetPrefs();
    cw.toggleChannelWindow(synth().id, true); settle();
    const win = document.querySelector('.chanwin')!;
    const btn = () => win.querySelector<HTMLElement>('.winhd [data-chan-keys]')!;
    // hidden until asked for
    expect(win.querySelector('.pkeys')).toBeNull();
    expect(btn().getAttribute('aria-pressed')).toBe('false');
    fireEvent.click(btn()); settle();
    expect(prefs().chanKeys).toBe(true);
    expect(win.querySelector('.pkeys')).not.toBeNull();
    expect(btn().getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(btn()); settle();
    expect(prefs().chanKeys).toBe(false);
    expect(win.querySelector('.pkeys')).toBeNull();
    fireEvent.click(btn()); settle();
    expect(win.querySelector('.pkeys')).not.toBeNull();
    // the key range in Functions is drawn as a piano: black keys over the white ones
    fireEvent.click(win.querySelector<HTMLElement>('.winhd [data-func-gear]')!); settle();
    expect(win.querySelectorAll('.fnkeys b').length).toBeGreaterThan(30);
    fireEvent.click(win.querySelector<HTMLElement>('.winhd [data-func-gear]')!); settle();
    cw.closeChannelWindow(); settle();
  });
});

describe('Functions wheel', () => {
  it('a burst of wheel steps on a knob is one undo step', async () => {
    const cw = await import('./ChannelWindow');
    cw.toggleChannelWindow(synth().id, true); settle();
    const win = document.querySelector('.chanwin')!;
    fireEvent.click(win.querySelector<HTMLElement>('.winhd [data-func-gear]')!); settle();
    const before = JSON.stringify(synth().func ?? null);
    const dial = win.querySelector<HTMLElement>('.fnpage .dial')!;
    for (let i = 0; i < 5; i++) { fireEvent.wheel(dial, { deltaY: -100 }); settle(); }
    await new Promise(r => setTimeout(r, 600)); // the wheel went quiet: the step closes
    await sync();
    expect(JSON.stringify(synth().func ?? null)).not.toBe(before);
    await A.undo(); await sync();
    expect(JSON.stringify(synth().func ?? null)).toBe(before);
    cw.closeChannelWindow(); settle();
  });
});

describe('the sampler', () => {
  it('Back and forth loops the whole selected part; Once plays it once again', async () => {
    A.openSampleEditor({ kind: 'channel', id: sampler().id }); settle();
    const win = document.querySelector('.smpwin')!;
    fireEvent.click(win.querySelectorAll<HTMLElement>('.smptile')[2]); await sync();
    expect(sampler().sampler.loopMode).toBe(2);
    expect(sampler().sampler.loopStart).toBe(sampler().sampler.start);
    expect(sampler().sampler.loopEnd).toBe(sampler().sampler.end);
    expect(win.querySelector('[data-loop-handle="loopMove"]')).not.toBeNull();
    fireEvent.click(win.querySelectorAll<HTMLElement>('.smptile')[0]); await sync();
    expect(sampler().sampler.loopMode).toBe(0);
    expect(win.querySelector('[data-loop-handle]')).toBeNull();
    A.closeEditor(); settle();
  });

  it('the Shape page: quick sounds set the lanes, a second click undoes them; the filter kinds', async () => {
    A.openSampleEditor({ kind: 'channel', id: sampler().id }); settle();
    const win = document.querySelector('.smpwin')!;
    // the Sampler has pages of its own: Functions is one of its tabs, and its header has no gear
    expect(win.querySelector('.winhd [data-func-gear]')).toBeNull();
    fireEvent.click(byText(win, '.smptabs [role=tab]', 'Functions')); settle();
    expect(win.querySelector('.fnpage')).not.toBeNull();
    fireEvent.click(byText(win, '.smptabs [role=tab]', 'Shape')); settle();
    fireEvent.click(byText(win, '.shq', 'Pluck')); await sync();
    expect(sampler().sampler.filterType).toBe(1);
    expect(sampler().sampler.filterEnv?.on).toBe(true);
    expect(byText(win, '.shq', 'Pluck').getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(byText(win, '.shkinds [role=radio]', 'Thin')); await sync();
    expect(sampler().sampler.filterType).toBe(3);
    fireEvent.click(byText(win, '.shq', 'Vibrato')); await sync();
    expect(sampler().sampler.pitchLfo?.on).toBe(true);
    fireEvent.click(byText(win, '.shq', 'Vibrato')); await sync();
    expect(sampler().sampler.pitchLfo?.on).toBe(false);
    A.closeEditor(); settle();
  });
});
