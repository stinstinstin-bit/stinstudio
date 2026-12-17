// Tab (Ableton) switches the workspace between the Playlist and the Session view; the Playlist stays
// mounted (hidden), so its scroll and zoom survive. A pattern window keeps Tab for itself.
import { render } from '@solidjs/testing-library';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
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

let ui: typeof import('../state/ui');

beforeEach(async () => {
  const backend = await import('../api/backend');
  const mock = (await backend.getBackend()) as MockBackend;
  const store = await import('../state/store');
  const edit = await import('../state/edit');
  ui = await import('../state/ui');
  if (!store.S.catalog) store.setS('catalog', await mock.fxCatalog());
  await syncEngine(mock, store, edit);
  ui.setU({ mixView: false, sessionView: false, editor: null, menu: null, rackWin: null, rollWin: null, plugs: [] });
  const { App } = await import('../App');
  document.body.innerHTML = '';
  render(() => <App />);
  settle();
}, 60_000);

const tab = (target: EventTarget = window) => {
  const e = new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true, cancelable: true });
  target.dispatchEvent(e);
  settle();
  return e;
};

describe('Tab', () => {
  it('shows the Session view in the Playlist\'s place and back', () => {
    const e = tab();
    expect(e.defaultPrevented).toBe(true);
    expect(ui.U.sessionView).toBe(true);
    expect(document.querySelector('.workrow > .sesview')).not.toBeNull();
    const pl = document.querySelector('.plwrap')!;
    expect(pl.classList.contains('away')).toBe(true);
    tab();
    expect(ui.U.sessionView).toBe(false);
    expect(document.querySelector('.sesview')).toBeNull();
    expect(document.querySelector('.plwrap')).toBe(pl); // the same Playlist, never rebuilt
    expect(pl.classList.contains('away')).toBe(false);
  });
});
