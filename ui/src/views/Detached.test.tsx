// Detached panels (state/detach.ts): a panel in a window of its own, rendered by the main window
// into that window's document. An iframe stands in for the OS window `window.open` returns: a
// same-origin Window with a document of its own, which is all the feature relies on.
import { fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';

vi.mock('../ui/Confirm', async importOriginal => ({
  ...await importOriginal<typeof import('../ui/Confirm')>(),
  confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later',
}));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');
let D: typeof import('../state/docking');
let detach: typeof import('../state/detach');
let surfaces: typeof import('../ui/surfaces');
let DetachedPanes: typeof import('./Detached').DetachedPanes;
let ContextMenu: typeof import('../ui/Menu').ContextMenu;

let frame: HTMLIFrameElement;
let popup: Window & typeof globalThis;
let open: ReturnType<typeof vi.spyOn>;
let closed: number;

beforeEach(async () => {
  localStorage.clear();
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  D = await import('../state/docking');
  detach = await import('../state/detach');
  surfaces = await import('../ui/surfaces');
  ({ DetachedPanes } = await import('./Detached'));
  ({ ContextMenu } = await import('../ui/Menu'));
  store.setS('catalog', await mock.fxCatalog());
  await syncEngine(mock, store, edit);
  D.resetLayout(); // the Mixer docked at the bottom, nothing detached
  frame = document.createElement('iframe');
  document.body.appendChild(frame);
  popup = frame.contentWindow as Window & typeof globalThis;
  closed = 0;
  popup.close = () => { closed++; };
  open = vi.spyOn(window, 'open').mockImplementation(() => popup);
});
afterEach(() => {
  for (const id of ['rack', 'roll', 'mix'] as const) D.attachPane(id);
  settle();
  frame.remove();
  vi.restoreAllMocks();
});

const inPopup = (sel: string) => popup.document.querySelector(sel);

describe('detaching a panel', () => {
  it('the docked Mixer leaves the dock and opens in its own window, with the main window’s styles', () => {
    const style = document.createElement('style');
    style.textContent = '.probe { color: red }';
    document.head.appendChild(style);
    render(() => <DetachedPanes />);
    expect(ui.docked('mix')).toBe(true);

    D.detachPane('mix');
    settle();
    expect(ui.U.detached).toEqual(['mix']);
    expect(ui.docked('mix'), 'never docked and detached at once').toBe(false);
    expect(open).toHaveBeenCalledTimes(1);
    expect(open.mock.calls[0][1]).toBe('synkopa-mix');
    expect(String(open.mock.calls[0][2])).toMatch(/width=\d+,height=\d+/);
    // the Mixer itself, in the other document; its strips are there
    expect(inPopup('.detached-app .mixdock')).not.toBeNull();
    expect(inPopup('.strip')).not.toBeNull();
    expect(document.querySelector('.mixdock'), 'not in the main document').toBeNull();
    expect([...popup.document.head.querySelectorAll('style')].some(s => s.textContent?.includes('.probe'))).toBe(true);
    expect(popup.document.title).toContain('Mixer');
    style.remove();
  });

  it('a click in the detached window reaches the panel: its × hides the Mixer and closes the window; showing it opens the window again', () => {
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    const close = inPopup('.mixhd .closebtn') as HTMLButtonElement;
    expect(close).not.toBeNull();
    fireEvent.click(close);
    settle();
    expect(ui.U.mixMin, 'the Mixer is hidden').toBe(true);
    expect(closed).toBe(1);
    expect(ui.U.detached, 'it stays detached for next time (FL)').toEqual(['mix']);
    expect(document.querySelector('.mixdock')).toBeNull();

    ui.setU('mixMin', false);
    settle();
    expect(open).toHaveBeenCalledTimes(2);
    expect(inPopup('.mixdock')).not.toBeNull();
  });

  it('the attach button brings it back into the main window as a floating window and closes its window', () => {
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    expect(D.paneDock('mix').tip).toBe(D.dockTip('mix'));
    const attach = inPopup('.mixhd .dockbtn') as HTMLButtonElement;
    fireEvent.click(attach);
    settle();
    expect(ui.U.detached).toEqual([]);
    expect(ui.docked('mix'), 'floating, not docked').toBe(false);
    expect(ui.U.mixMin).toBe(false);
    expect(closed).toBe(1);
    expect(inPopup('.mixdock')).toBeNull();
  });

  it('the title bar menu has the Detached switch, checked while detached; docking a detached panel attaches it first', () => {
    const item = (id: 'mix' | 'rack') => D.dockMenu(id).find(i => i.t === 'item' && 'title' in i && i.label.startsWith('Detached'));
    expect(item('mix')).toBeTruthy();
    (item('mix') as { act: () => void }).act();
    settle();
    expect(ui.U.detached).toEqual(['mix']);
    expect((item('mix') as { checked?: boolean }).checked).toBe(true);
    D.dockPaneTo('mix', 'bottom');
    settle();
    expect(ui.U.detached).toEqual([]);
    expect(ui.docked('mix')).toBe(true);
  });

  it('a right-click in the detached window opens the menu in that window', () => {
    render(() => <><DetachedPanes /><ContextMenu /></>);
    D.detachPane('mix');
    settle();
    const head = inPopup('.mixhd') as HTMLElement;
    // the press marks the window the user works in, before the handler opens the menu
    head.dispatchEvent(new popup.MouseEvent('pointerdown', { bubbles: true, button: 2 }));
    head.dispatchEvent(new popup.MouseEvent('contextmenu', { bubbles: true, button: 2, clientX: 40, clientY: 10 }));
    settle();
    expect(ui.U.menu).not.toBeNull();
    expect(inPopup('.ctxmenu'), 'in the detached window').not.toBeNull();
    expect(document.querySelector('.ctxmenu')).toBeNull();
    ui.closeMenu();
  });

  it('the keyboard shortcuts listen in the detached window too', () => {
    render(() => <DetachedPanes />);
    const keys: string[] = [];
    const off = surfaces.listenAll('keydown', e => keys.push(e.key));
    D.detachPane('mix');
    settle();
    popup.dispatchEvent(new popup.KeyboardEvent('keydown', { key: 'F9' }));
    D.attachPane('mix');
    settle();
    popup.dispatchEvent(new popup.KeyboardEvent('keydown', { key: 'F8' }));
    off();
    expect(keys, 'heard while detached, not after the window left').toEqual(['F9']);
  });

  it('releases typing notes on popup blur and on closing the focused panel with Escape', async () => {
    const { App } = await import('../App');
    const { setTypingOn, typingHeld } = await import('../state/typingKeys');
    const { openRack } = await import('../state/pattern');
    render(() => <App />);
    settle();
    openRack();
    D.detachPane('mix');
    settle();
    const rack = ui.U.rackWin;
    expect(rack).not.toBeNull();

    setTypingOn(true);
    try {
      const pressNote = () => popup.dispatchEvent(new popup.KeyboardEvent('keydown', { key: 'a', code: 'KeyA' }));
      pressNote();
      expect(typingHeld()).toHaveLength(1);
      popup.dispatchEvent(new popup.Event('blur'));
      expect(typingHeld()).toEqual([]);

      pressNote();
      expect(typingHeld()).toHaveLength(1);
      popup.dispatchEvent(new popup.KeyboardEvent('keydown', { key: 'Escape' }));
      settle();
      expect(typingHeld()).toEqual([]);
      expect(ui.U.mixMin).toBe(true);
      expect(ui.U.rackWin).toEqual(rack);
    } finally { setTypingOn(false); }
  });

  it('reschedules a frame on the main window when its popup host closes', async () => {
    const { addFrameTask } = await import('../ui/frameLoop');
    const task = vi.fn();
    const off = addFrameTask(task);
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    const popupFrame = vi.spyOn(popup, 'requestAnimationFrame').mockReturnValue(123);
    const popupCancel = vi.spyOn(popup, 'cancelAnimationFrame');
    const mainFrame = vi.spyOn(window, 'requestAnimationFrame');
    try {
      D.detachPane('mix');
      settle();
      document.dispatchEvent(new Event('visibilitychange', { bubbles: true }));
      expect(popupFrame).toHaveBeenCalledOnce();
      mainFrame.mockClear();

      D.attachPane('mix');
      settle();
      expect(popupCancel).toHaveBeenCalledWith(123);
      expect(mainFrame).toHaveBeenCalled();
      await vi.waitFor(() => expect(task).toHaveBeenCalled());
    } finally {
      off();
      hidden.mockRestore();
    }
  });

  it('while a dialog is open in the main window, a click in the detached window does nothing', async () => {
    const { modal, resetModals } = await import('../ui/modal');
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    const dlg = document.createElement('div');
    document.body.appendChild(dlg);
    modal(dlg);
    const focus = vi.spyOn(window, 'focus').mockImplementation(() => {});
    const close = inPopup('.mixhd .closebtn') as HTMLButtonElement;
    close.dispatchEvent(new popup.MouseEvent('pointerdown', { bubbles: true }));
    fireEvent.click(close);
    settle();
    expect(ui.U.mixMin, 'the click was kept from the Mixer').toBe(false);
    expect(focus, 'the main window (and its dialog) comes up').toHaveBeenCalled();
    dlg.remove(); resetModals();
    fireEvent.click(close);
    settle();
    expect(ui.U.mixMin, 'with the dialog gone it works again').toBe(true);
  });

  it('a window that cannot open (blocked) leaves the panel in the main window and says so', () => {
    open.mockImplementation(() => null);
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    expect(ui.U.detached).toEqual([]);
    expect(ui.U.readout).toMatch(/Could not open a window/);
    expect(detach.detachedWindows().size).toBe(0);
  });

  it('the window’s place is remembered for the next time and survives a restart', () => {
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    Object.defineProperties(popup, { screenX: { value: 2100, configurable: true }, screenY: { value: 140, configurable: true }, innerWidth: { value: 900, configurable: true }, innerHeight: { value: 500, configurable: true } });
    D.attachPane('mix');
    settle();
    expect(ui.U.detachRect.mix).toEqual({ x: 2100, y: 140, w: 900, h: 500 });
    D.detachPane('mix');
    settle();
    expect(String(open.mock.calls.at(-1)![2])).toContain('left=2100,top=140,width=900,height=500');
    const saved = JSON.parse(localStorage.getItem('wave.layout') ?? '{}');
    expect(saved.detached).toEqual(['mix']);
    expect(saved.detachRect.mix).toEqual({ x: 2100, y: 140, w: 900, h: 500 });
  });

  it('a minimized window’s parking place is not remembered', () => {
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    const at = (x: number, y: number) => Object.defineProperties(popup, { screenX: { value: x, configurable: true }, screenY: { value: y, configurable: true }, innerWidth: { value: 900, configurable: true }, innerHeight: { value: 500, configurable: true } });
    at(300, 200);
    D.attachPane('mix');
    settle();
    expect(ui.U.detachRect.mix).toEqual({ x: 300, y: 200, w: 900, h: 500 });
    D.detachPane('mix');
    settle();
    at(-32000, -32000);
    D.attachPane('mix');
    settle();
    expect(ui.U.detachRect.mix).toEqual({ x: 300, y: 200, w: 900, h: 500 });
    D.detachPane('mix');
    settle();
    at(500, 260);
    Object.defineProperty(popup.document, 'hidden', { value: true, configurable: true });
    D.attachPane('mix');
    settle();
    expect(ui.U.detachRect.mix).toEqual({ x: 300, y: 200, w: 900, h: 500 });
    delete (popup.document as unknown as Record<string, unknown>).hidden;
  });

  it('files dragged from the system onto a detached Channel Rack mark its row, in its own document', async () => {
    const B = await import('./Browser');
    render(() => <DetachedPanes />);
    D.detachPane('rack');
    settle();
    const row = inPopup('.rackwin [data-ch]') as HTMLElement;
    expect(row).not.toBeNull();
    // the main document has nothing there; the detached window's document has the row
    const mainAt = vi.fn(() => null);
    (document as { elementFromPoint: unknown }).elementFromPoint = mainAt;
    popup.document.elementFromPoint = () => row;
    expect(B.osDragOver(40, 12, ['C:/Samples/kick.wav'], popup.document)).toBe(true);
    expect(row.dataset.sampleDrop).toBeTruthy();
    expect(ui.U.ghost, 'no label in the main window over another window').toBeNull();
    expect(mainAt).not.toHaveBeenCalled();
    B.osDragEnd();
    expect(row.dataset.sampleDrop).toBeUndefined();
    delete (document as { elementFromPoint?: unknown }).elementFromPoint;
  });

  it('files dropped on a detached Mixer are imported into the project, not placed in the Playlist under the same point', async () => {
    const B = await import('./Browser');
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    const strip = inPopup('.strip') as HTMLElement;
    popup.document.elementFromPoint = () => strip;
    const imp = vi.spyOn(mock, 'importAudio');
    B.osDrop(['C:/Samples/pad.wav'], 300, 200, false, popup.document);
    await vi.waitFor(() => expect(imp).toHaveBeenCalled());
    expect(imp.mock.calls[0][0]).toMatchObject({ paths: ['C:/Samples/pad.wav'], track: undefined, beat: undefined });
  });

  it('maximizing the Mixer while it is detached brings its window up instead of opening a second Mixer', async () => {
    const MV = await import('../state/mixView');
    render(() => <DetachedPanes />);
    D.detachPane('mix');
    settle();
    const focus = vi.spyOn(popup, 'focus');
    MV.enterMixView();
    settle();
    expect(ui.U.mixView).toBe(false);
    expect(focus).toHaveBeenCalled();
    MV.toggleMixView();
    settle();
    expect(ui.U.mixView).toBe(false);
    expect(open).toHaveBeenCalledTimes(1);
  });

  it('a Mac that loads the blank page once more after opening gets the panel again, not an empty window', async () => {
    const again = document.createElement('iframe'); document.body.appendChild(again);
    let doc = popup.document;
    const swapping = new Proxy(popup, { get: (w, k) => { if (k === 'document') return doc; const v = Reflect.get(w, k); return typeof v === 'function' && k !== 'Node' ? v.bind(w) : v; } }) as typeof popup;
    open.mockImplementation(() => swapping);
    render(() => <DetachedPanes />);
    D.detachPane('mix'); settle();
    expect(doc.querySelector('.detached-pane')?.childElementCount).toBeGreaterThan(0);
    doc = again.contentDocument!;
    await new Promise(r => setTimeout(r, 120)); settle();
    expect(doc.querySelector('.detached-pane')?.childElementCount, 'the new page has the panel').toBeGreaterThan(0);
    expect(ui.U.detached).toEqual(['mix']);
    expect(open).toHaveBeenCalledTimes(1);
    again.remove();
  });
});
