// Dragging a mixer strip by its name row reorders the mixer like a Playlist lane or a Channel Rack
// row: a few px of travel lift it, the drop is one `moveInsert` (one undo step), Esc puts it back,
// a click stays a click, and the Master never moves.
import { render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');
let W = 0;
let unmount: () => void;

beforeEach(async () => {
  localStorage.clear();
  Element.prototype.scrollTo ??= function () { /* jsdom has no scrolling */ };
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  const Mixer = await import('./Mixer');
  W = Mixer.stripPx();
  store.setS('catalog', await mock.fxCatalog());
  await mock.projectNew(true);
  await syncEngine(mock, store, edit);
  ui.setU({ mixView: false });
  ({ unmount } = render(() => <Mixer.MixDockPane />));
  settle();
});

const order = () => store.S.project.inserts.map(m => m.id);
const head = (id: number) => document.querySelector<HTMLElement>(`.strip[data-ins="${id}"] .nmrow`)!;
const down = (id: number, x = 100, extra: PointerEventInit = {}) =>
  head(id).dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, buttons: 1, clientX: x, clientY: 20, ...extra }));
const move = (x: number) => window.dispatchEvent(new PointerEvent('pointermove', { buttons: 1, clientX: x, clientY: 20 }));
const up = (x: number) => window.dispatchEvent(new PointerEvent('pointerup', { clientX: x, clientY: 20 }));

describe('Mixer strip drag', () => {
  it('drops a strip two places to the right as one undo step', async () => {
    const before = order(), id = before[1];
    expect(before.length).toBeGreaterThan(4);
    down(id);
    for (let x = 110; x <= 100 + 2 * W; x += 20) move(x);
    move(100 + 2 * W);
    expect(document.querySelector('.striprow.reordering .strip.lifted')).not.toBeNull();
    expect(ui.U.readout).toMatch(/→ insert 3/);
    up(100 + 2 * W);
    settle();
    expect(order()).toEqual([before[0], before[2], before[3], id, ...before.slice(4)]);
    expect(ui.U.mixSel).toBe(id);
    expect(document.querySelector('.striprow.reordering')).toBeNull();
    expect([...document.querySelectorAll<HTMLElement>('.striprow > .strip')].every(s => !s.style.translate)).toBe(true);
    // the engine got the same order, as one undo step
    await syncEngine(mock, store, edit);
    expect(order()).toEqual([before[0], before[2], before[3], id, ...before.slice(4)]);
    await mock.undo();
    await syncEngine(mock, store, edit);
    expect(order()).toEqual(before);
  });

  it('drags left, but never in front of the Master', () => {
    const before = order(), id = before[3];
    down(id, 500);
    move(480); move(500 - 10 * W);
    up(500 - 10 * W);
    settle();
    expect(order()).toEqual([before[0], id, before[1], before[2], ...before.slice(4)]);
  });

  it('Escape puts the strip back', () => {
    const before = order(), id = before[1];
    down(id);
    move(130); move(100 + 3 * W);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(ui.U.readout).toMatch(/canceled/);
    up(100 + 3 * W);
    settle();
    expect(order()).toEqual(before);
    expect(document.querySelector('.striprow.reordering')).toBeNull();
  });

  it('a press that barely moves is a click: it selects and moves nothing', () => {
    const before = order(), id = before[2];
    down(id); move(103); up(103);
    settle();
    expect(order()).toEqual(before);
    expect(ui.U.mixSel).toBe(id);
  });

  it('the Master cannot be dragged, and a modified press does not start a drag', () => {
    const before = order();
    down(0); move(100 + 3 * W); up(100 + 3 * W);
    settle();
    expect(order()).toEqual(before);
    down(before[1], 100, { altKey: true }); move(100 + 2 * W); up(100 + 2 * W);
    settle();
    expect(order()).toEqual(before);
  });

  it('a Mixer closed mid-drag drops nothing', () => {
    const before = order(), id = before[1];
    down(id); move(130); move(100 + 2 * W);
    unmount();
    move(100 + 3 * W); up(100 + 3 * W);
    settle();
    expect(order()).toEqual(before);
  });

  it('after Esc, further moves neither lift nor move the strip again', () => {
    const before = order(), id = before[1];
    down(id); move(130); move(100 + 2 * W);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    move(100 + 4 * W);
    expect(document.querySelector('.striprow.reordering')).toBeNull();
    expect(ui.U.readout).toMatch(/canceled/);
    up(100 + 4 * W);
    settle();
    expect(order()).toEqual(before);
  });
});
