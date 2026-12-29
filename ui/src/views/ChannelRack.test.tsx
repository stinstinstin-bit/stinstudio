// The Channel Rack's Icons toggle (right-click the rack's title bar): every row shows its icon by
// default; off, the icon leaves the row, the name takes its room and is centred, and the choice
// stays for the next start.
import { cleanup, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { t } from '../lib/i18n';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');
let prefsMod: typeof import('../state/prefs');

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  prefsMod = await import('../state/prefs');
  await syncEngine(mock, store, edit);
  ui.setU({ menu: null, mixView: false });
  prefsMod.resetPrefs();
}, 30000);
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

describe('channel rack icons', () => {
  it('icons show by default; off: the icon leaves every row and the name is centred', async () => {
    const { ChannelRack } = await import('./ChannelRack');
    ui.setU('rackWin', { x: 10, y: 60, w: 700, h: 400, z: 3 });
    render(() => <ChannelRack z={3} />);
    settle();
    const rows = () => document.querySelectorAll('.crow[data-ch]');
    expect(rows().length).toBeGreaterThan(0);
    // icons on by default
    expect(document.querySelector('.crow .cicon')).not.toBeNull();
    expect(document.querySelector('.cname.noicon')).toBeNull();
    // off: icons leave the rows, the name button is marked for centring
    prefsMod.setPref('rackIcons', false);
    settle();
    expect(document.querySelector('.crow .cicon')).toBeNull();
    expect(document.querySelector('.cname.noicon')).not.toBeNull();
    // the rows still read the channel names
    expect(document.querySelector('.cname.noicon .ell')?.textContent).toBe(store.S.project.channels![0].name);
    prefsMod.resetPrefs();
    settle();
    expect(document.querySelector('.crow .cicon')).not.toBeNull();
  });

  it('the rack title bar\'s right-click menu carries the toggle, and acting on it updates the rows and the saved prefs', async () => {
    const { ChannelRack } = await import('./ChannelRack');
    ui.setU('rackWin', { x: 10, y: 60, w: 700, h: 400, z: 3 });
    render(() => <ChannelRack z={3} />);
    settle();
    // a right-click as the browser sends it: the press, then contextmenu
    const hd = document.querySelector('.rackwin .winhd')!;
    const at = { bubbles: true, cancelable: true, button: 2, clientX: 40, clientY: 40 };
    hd.dispatchEvent(new PointerEvent('pointerdown', at));
    hd.dispatchEvent(new MouseEvent('contextmenu', at));
    settle();
    const items = () => (ui.U.menu?.items ?? []) as { label?: string; checked?: boolean; act?: () => void }[];
    const icons = () => items().find(i => i.label === t('b.dk.icons'));
    expect(icons()?.checked).toBe(true);
    // acting on the menu item is the user journey: rows lose their icons, the choice is saved
    icons()!.act!();
    settle();
    expect(prefsMod.prefs().rackIcons).toBe(false);
    expect(JSON.parse(localStorage.getItem('wave.prefs')!).rackIcons).toBe(false);
    expect(document.querySelector('.crow .cicon')).toBeNull();
    expect(document.querySelector('.cname.noicon')).not.toBeNull();
    // back on through the same path
    hd.dispatchEvent(new PointerEvent('pointerdown', at));
    hd.dispatchEvent(new MouseEvent('contextmenu', at));
    settle();
    expect(icons()?.checked).toBe(false);
    icons()!.act!();
    settle();
    expect(document.querySelector('.crow .cicon')).not.toBeNull();
    prefsMod.resetPrefs();
  });
});

describe('channel rack knobs', () => {
  it('a knob drag keeps the same row and knob while the engine echoes every change (a rebuilt knob lost its pointer lock and jumped)', async () => {
    const { ChannelRack } = await import('./ChannelRack');
    ui.setU('rackWin', { x: 10, y: 60, w: 700, h: 400, z: 3 });
    render(() => <ChannelRack z={3} />);
    settle();
    const row = document.querySelector('.crow[data-ch]')!;
    const id = Number(row.getAttribute('data-ch'));
    const knob = row.querySelectorAll('.miniknob')[1];
    const vol0 = store.S.project.channels!.find(c => c.id === id)!.vol;
    knob.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, buttons: 1, clientX: 50, clientY: 100 }));
    for (let i = 1; i <= 3; i++) {
      window.dispatchEvent(new PointerEvent('pointermove', { buttons: 1, clientX: 50, clientY: 100 + 10 * i }));
      await new Promise(r => setTimeout(r, 20));
      settle();
    }
    window.dispatchEvent(new PointerEvent('pointerup', { clientX: 50, clientY: 130 }));
    await new Promise(r => setTimeout(r, 20));
    settle();
    const vol = store.S.project.channels!.find(c => c.id === id)!.vol;
    expect(vol).toBeCloseTo(vol0 - 30 / 150, 3);
    expect(row.isConnected).toBe(true);
    expect(knob.isConnected).toBe(true);
  });
});

describe('channel rack clone shortcut', () => {
  it('Option+C clones exactly one selected channel with notes and loop, preserving one-step undo; held key and text input do not clone', async () => {
    const { ChannelRack } = await import('./ChannelRack');
    const pattern = await import('../state/pattern');
    const actions = await import('../state/actions');
    const hat = pattern.channels().find(c => c.name === 'Hat')!;
    const pt = store.S.project.patterns[0];
    await mock.applyOps([{ op: 'putPattern', pattern: {
      ...pt,
      notes: [...pt.notes.filter(n => n.ch !== hat.id), { ch: hat.id, step: 0, len: 1, trig: true }, { ch: hat.id, step: 2, len: 1, trig: true }],
      channelLoops: { ...pt.channelLoops, [String(hat.id)]: 3 },
    } }]);
    await syncEngine(mock, store, edit);

    ui.setU('rackWin', { x: 10, y: 60, w: 700, h: 400, z: 3 });
    pattern.selectChannel(hat.id);
    render(() => <ChannelRack z={3} />);
    settle();
    const rack = document.querySelector<HTMLElement>('.rackwin')!;
    rack.focus();
    const key = (target: HTMLElement, repeat = false, altKey = true) => target.dispatchEvent(new KeyboardEvent('keydown', {
      bubbles: true, cancelable: true, code: 'KeyC', key: altKey ? 'ç' : 'c', altKey, repeat,
    }));
    const n = pattern.channels().length;
    // Plain "C" and repeated keydown events are not clone gestures.
    key(rack, false, false);
    key(rack, true);
    await syncEngine(mock, store, edit);
    expect(pattern.channels()).toHaveLength(n);
    // The physical shortcut must not edit the rack through a typed input.
    const input = rack.appendChild(document.createElement('input'));
    input.focus(); key(input);
    await syncEngine(mock, store, edit);
    expect(pattern.channels()).toHaveLength(n);
    input.remove();
    rack.focus();

    // Do not partially clone a multi-selection: the existing clone is a single-channel operation.
    const other = pattern.channels().find(c => c.id !== hat.id)!;
    ui.setU('chSel', [hat.id, other.id]);
    key(rack);
    await syncEngine(mock, store, edit);
    expect(pattern.channels()).toHaveLength(n);
    pattern.selectChannel(hat.id);

    key(rack);
    key(rack, true);
    await syncEngine(mock, store, edit);
    expect(pattern.channels()).toHaveLength(n + 1);
    const clone = pattern.channels().find(c => c.name === 'Hat 2')!;
    expect(clone).toBeDefined();
    expect(ui.U.selCh).toBe(clone.id);
    expect(pattern.channels()[pattern.channels().findIndex(c => c.id === hat.id) + 1].id).toBe(clone.id);
    const changed = store.S.project.patterns[0];
    expect(changed.notes.filter(x => x.ch === clone.id).map(x => x.step).sort((a, b) => a - b)).toEqual([0, 2]);
    expect(changed.channelLoops?.[String(clone.id)]).toBe(3);
    expect(changed.channelLoops?.[String(hat.id)]).toBe(3);

    await actions.undo();
    await syncEngine(mock, store, edit);
    expect(pattern.channels()).toHaveLength(n);
    expect(store.S.project.patterns[0].notes.some(x => x.ch === clone.id)).toBe(false);
    expect(store.S.project.patterns[0].notes.filter(x => x.ch === hat.id).map(x => x.step).sort((a, b) => a - b)).toEqual([0, 2]);
  });
});
