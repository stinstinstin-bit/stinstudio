// The MIDI import dialog refuses dismissal while its import is in flight: closing early leaves
// the import running with the dialog gone, and a channel add made then can plan against the
// pre-import state and steal the insert the import is claiming (PR #385, review round 1).
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const fake = {
  midiInspect: vi.fn(async () => ({
    path: 'C:\\Music\\Groove.mid', format: 1, ppq: 480, bpm: 120, tempoChanges: 0, tempoPoints: [], end: 16,
    warnings: [], projectBpm: 128,
    parts: [{ index: 0, track: 0, channel: 0, name: 'P', program: 0, gmName: '', drums: false, notes: 4, lowest: 60, highest: 64, end: 8, becomes: { kind: 'keys' } as never }],
  })),
  // never resolves: the import stays in flight for the whole test
  midiImport: vi.fn(() => new Promise<never>(() => {})),
  // the state read the dialog waits on after an import (resync): failing here must NOT close it
  getState: vi.fn(async () => { throw new Error('read failed'); }),
};
vi.mock('../api/backend', async orig => ({ ...(await orig<typeof import('../api/backend')>()), be: () => fake }));

const { MidiImport } = await import('./MidiImport');
const ui = await import('../state/ui');
const store = await import('../state/store');
const { emptyProject } = await import('../lib/factory');

const open = () => ui.setU('midiWin', { path: 'C:\\Music\\Groove.mid', beat: 0 });
const importBtn = () => [...document.querySelectorAll('button.primary')]!.find(b => /Import/.test(b.textContent ?? '')) as HTMLButtonElement;
const cancelBtn = () => [...document.querySelectorAll('button')].find(b => b.textContent?.trim() === 'Cancel') as HTMLButtonElement;
/** Drives the dialog to an in-flight import that resolves with `r` (or hangs when left out). */
const imported = async (r?: Record<string, unknown>) => {
  open();
  await vi.waitFor(() => expect(importBtn()).toBeTruthy());
  fake.midiImport.mockImplementation(async () => r as never);
  fireEvent.click(importBtn());
  await vi.waitFor(() => expect(fake.midiImport).toHaveBeenCalled());
};

beforeEach(async () => {
  fake.midiInspect.mockClear();
  fake.midiImport.mockReset();
  fake.midiImport.mockImplementation(() => new Promise<never>(() => {}));
  fake.getState.mockClear();
  fake.getState.mockImplementation(async () => { throw new Error('read failed'); });
  ui.setU('midiWin', null);
  render(() => <MidiImport />);
});

describe('MidiImport', () => {
  it('closes while idle, and refuses to dismiss while the import is in flight', async () => {
    open();
    await vi.waitFor(() => expect(importBtn()).toBeTruthy());
    // idle: Cancel dismisses as always
    fireEvent.click(cancelBtn());
    expect(ui.U.midiWin).toBeNull();

    // in flight: nothing dismisses the dialog (the import keeps running — closing it now is
    // exactly the window where a channel add could steal the import's insert). The buttons say
    // so, and the gate behind them holds: the overlay's pointerdown goes through `close`, which
    // no-ops while busy
    open();
    await vi.waitFor(() => expect(importBtn()).toBeTruthy());
    fireEvent.click(importBtn());
    await vi.waitFor(() => expect(fake.midiImport).toHaveBeenCalled());
    expect(importBtn().disabled).toBe(true);
    expect(cancelBtn().disabled).toBe(true);
    const overlay = document.querySelector('.overlay')!;
    fireEvent.pointerDown(overlay, { pointerId: 1 });
    expect(ui.U.midiWin).not.toBeNull();
    const x = [...document.querySelectorAll('button')].find(b => b.getAttribute('aria-label') === 'Cancel') as HTMLButtonElement;
    expect(x.disabled).toBe(true);
    fireEvent.click(x);
    expect(ui.U.midiWin).not.toBeNull();
  });

  it('dismisses once the fresh state is confirmed', async () => {
    // revision 0: the store is already as new as the import's reply, so the dialog goes at once
    await imported({ patternId: 1, channelIds: [7], notes: 4, len: 8, bar: 4, revision: 0 });
    await vi.waitFor(() => expect(ui.U.midiWin).toBeNull());
    expect(fake.getState).not.toHaveBeenCalled();
  });

  it('a failed state read keeps the dialog open, saying so; the import runs once, the retry re-reads', async () => {
    // the import succeeded engine-side but every read of the fresh state fails (bounded retries
    // in the background): dismissing now would hand the user a pre-import project to add
    // channels against — the dialog stays, with a line that says the state is pending
    await imported({ patternId: 1, channelIds: [7], notes: 4, len: 8, bar: 4, revision: 99 });
    await vi.waitFor(() => expect(fake.getState).toHaveBeenCalled(), { timeout: 3000 });
    await vi.waitFor(() => expect([...document.querySelectorAll('.note.err')].some(n => /engine state has not landed/.test(n.textContent ?? ''))).toBe(true), { timeout: 3000 });
    expect(ui.U.midiWin).not.toBeNull();
    expect(cancelBtn().disabled).toBe(false);
    expect(store.S.revision).toBeLessThan(99);
    // the import itself is over: there is no Import button any more (only the state-refresh
    // retry), and Enter cannot submit it again either
    expect(importBtn()).toBeFalsy();
    const retryBtn = () => [...document.querySelectorAll('button')].find(b => /Retry the state read/.test(b.textContent ?? '')) as HTMLButtonElement;
    expect(retryBtn()).toBeTruthy();
    const reads = fake.getState.mock.calls.length;
    fireEvent.click(retryBtn());
    await vi.waitFor(() => expect(fake.getState.mock.calls.length).toBeGreaterThan(reads + 2), { timeout: 3000 });
    expect(fake.midiImport).toHaveBeenCalledTimes(1);
    expect(ui.U.midiWin).not.toBeNull();
    const dlg = document.querySelector('.dialog')!;
    fireEvent.keyDown(dlg, { key: 'Enter' });
    expect(fake.midiImport).toHaveBeenCalledTimes(1);
  });

  it('the retry lands the fresh state and closes, without re-importing', async () => {
    await imported({ patternId: 1, channelIds: [7], notes: 4, len: 8, bar: 4, revision: 99 });
    await vi.waitFor(() => expect([...document.querySelectorAll('button')].some(b => /Retry the state read/.test(b.textContent ?? ''))).toBe(true), { timeout: 3000 });
    // the state read recovers: the retry confirms freshness and the dialog closes
    const dto = {
      project: emptyProject(), revision: 99, canUndo: false, canRedo: false, undoLabel: null, redoLabel: null,
      transport: { playing: false, rec: false, monitor: false, metro: false, countIn: false, startBeat: 0, recAudio: false, recNotes: false, recQuantize: 0, recAutomation: false, recAutoLatch: false, recSource: -1 },
      path: null, dirty: true,
    };
    fake.getState.mockImplementation(async () => dto as never);
    const retryBtn = () => [...document.querySelectorAll('button')].find(b => /Retry the state read/.test(b.textContent ?? '')) as HTMLButtonElement;
    fireEvent.click(retryBtn());
    await vi.waitFor(() => expect(ui.U.midiWin).toBeNull(), { timeout: 3000 });
    expect(fake.midiImport).toHaveBeenCalledTimes(1);
    expect(store.S.revision).toBe(99);
  });
});
