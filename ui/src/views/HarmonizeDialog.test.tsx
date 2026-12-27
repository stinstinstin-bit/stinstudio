// The Harmonize dialog (issue #570): the roll's Tools → Harmonize opens it on the melody
// channel, the alternatives are listed and previewable, and "Write chords" lands the chords
// on a new piano channel of the melody's pattern in one undo step. The mock serves a canned
// plan (same shape and refusals as the engine's); the algorithm's numbers are Rust-tested.
import { cleanup, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { t } from '../lib/i18n';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let A: typeof import('../state/actions');
let patternState: typeof import('../state/pattern');
let HarmonizeDialog: typeof import('./HarmonizeDialog').HarmonizeDialog;

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  A = await import('../state/actions');
  patternState = await import('../state/pattern');
  ({ HarmonizeDialog } = await import('./HarmonizeDialog'));
  await syncEngine(mock, store, edit);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

/** A fresh pattern of quarter-note melody on a fresh keys channel: C D E C | G G A G. */
function melodyPattern() {
  const melodic = patternState.keysChannel(store.allocId());
  const notes = [60, 62, 64, 60, 67, 67, 69, 67].map(p => ({ ch: melodic.id, step: 0, len: 4, p }));
  notes.forEach((n, i) => { n.step = i * 4; });
  const pt = { id: store.allocId(), name: `Melody ${melodic.id}`, color: '#e0a3da', len: 32, notes, bar: 4 };
  edit.commit([...patternState.addChannelOps([melodic]), patternState.putNotes(pt as never, notes as never)], 'test melody');
  return { ptId: pt.id, chId: melodic.id };
}

async function waitRows() {
  await vi.waitFor(() => expect(document.querySelector('.harm-alt')).toBeTruthy());
}

describe('the Harmonize dialog', () => {
  it('lists the alternatives and writes the chosen chords to a new piano channel in one undo step', async () => {
    const { ptId, chId } = melodyPattern();
    await syncEngine(mock, store, edit);
    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    settle();
    await syncEngine(mock, store, edit);
    await waitRows();

    const rows = [...document.querySelectorAll('.harm-alt')];
    expect(rows.length).toBeGreaterThan(0);
    // the first alternative starts on the tonic of the inferred/project key
    expect(rows[0].querySelector('b')!.textContent).toMatch(/I/);

    const chansBefore = (store.S.project.channels ?? []).length;
    const notesBefore = store.S.project.patterns.find(x => x.id === ptId)!.notes.length;
    const apply = [...document.querySelectorAll('button')].find(b => b.textContent === t('b.pr.harm.apply'))!;
    apply.click();
    await syncEngine(mock, store, edit);

    const harmony = (store.S.project.channels ?? []).find(c => c.name === t('b.pr.harm.chordCh'));
    expect(harmony).toBeDefined();
    expect(harmony!.kind).toBe('keys');
    expect((store.S.project.channels ?? []).length).toBe(chansBefore + 1);
    const grown = store.S.project.patterns.find(x => x.id === ptId)!;
    expect(grown.notes.length).toBeGreaterThan(notesBefore);
    // the melody's own notes are untouched: the first eight are still the melody's
    expect(grown.notes.filter(n => n.ch === chId).length).toBe(notesBefore);
    // the chord notes sit in the same pattern, on the new channel
    expect(grown.notes.filter(n => n.ch === harmony!.id).length).toBeGreaterThan(0);

    // one undo step takes channel and chords back
    await A.undo();
    await syncEngine(mock, store, edit);
    const undone = store.S.project.patterns.find(x => x.id === ptId)!;
    expect(undone.notes.length).toBe(notesBefore);
    expect((store.S.project.channels ?? []).some(c => c.id === harmony!.id)).toBe(false);
  });

  it('previews the chosen alternative through harmonizePreview and stops it on close', async () => {
    const { ptId, chId } = melodyPattern();
    await syncEngine(mock, store, edit);
    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await syncEngine(mock, store, edit);
    await waitRows();
    const previewSpy = vi.spyOn(mock, 'harmonizePreview');
    const stopSpy = vi.spyOn(mock, 'previewStop');
    const first = document.querySelector('.harm-alt .smallbtn') as HTMLButtonElement;
    first.click();
    await syncEngine(mock, store, edit);
    expect(previewSpy).toHaveBeenCalledTimes(1);
    expect(previewSpy.mock.calls[0][0].pattern).toBe(ptId);
    expect(previewSpy.mock.calls[0][0].notes.length).toBeGreaterThan(0);
    const close = document.querySelector('.harm-dlg .hd button') as HTMLButtonElement;
    close.click();
    expect(stopSpy).toHaveBeenCalled();
  });

  it('replaces an earlier harmonization instead of stacking another channel', async () => {
    const { ptId, chId } = melodyPattern();
    await syncEngine(mock, store, edit);
    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await syncEngine(mock, store, edit);
    await waitRows();
    const apply = [...document.querySelectorAll('button')].find(b => b.textContent === t('b.pr.harm.apply'))!;
    apply.click();
    await syncEngine(mock, store, edit);
    cleanup();

    // the harmony channel is marked harmonyOf in the project: a second apply replaces its notes
    const harmony = (store.S.project.channels ?? []).find(c => c.name === t('b.pr.harm.chordCh'))!;
    const onHarmonyBefore = store.S.project.patterns.find(x => x.id === ptId)!.notes.filter(n => n.ch === harmony.id).length;
    expect(onHarmonyBefore).toBeGreaterThan(0);

    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await syncEngine(mock, store, edit);
    await waitRows();
    const chansBefore = (store.S.project.channels ?? []).length;
    const apply2 = [...document.querySelectorAll('button')].find(b => b.textContent === t('b.pr.harm.apply'))!;
    apply2.click();
    await syncEngine(mock, store, edit);
    expect((store.S.project.channels ?? []).length).toBe(chansBefore);
    const grown = store.S.project.patterns.find(x => x.id === ptId)!;
    const onHarmony = grown.notes.filter(n => n.ch === harmony.id);
    // replaced, not stacked: the same chord set lives on the same channel
    expect(onHarmony.length).toBe(onHarmonyBefore);
    // and the melody is still untouched
    expect(grown.notes.filter(n => n.ch === chId).length).toBeGreaterThan(0);
  });

  it('a reloaded project reapplies onto its harmony channel through the dialog, stacking nothing', async () => {
    const { ptId, chId } = melodyPattern();
    await syncEngine(mock, store, edit);
    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await syncEngine(mock, store, edit);
    await waitRows();
    const apply = [...document.querySelectorAll('button')].find(b => b.textContent === t('b.pr.harm.apply'))!;
    apply.click();
    await syncEngine(mock, store, edit);
    cleanup();

    // SAVE: the project as the file stores it. RELOAD: the mock holds the loaded project and
    // the store receives it the way an open arrives (the state event through replaceState) —
    // the dialog's channel selection must read the association from that loaded project.
    const saved = JSON.parse(JSON.stringify(store.S.project));
    const raw = mock as unknown as { p: unknown; undoStack: unknown[]; redoStack: unknown[] };
    raw.p = saved;
    raw.undoStack = [];
    raw.redoStack = [];
    store.replaceState(await mock.getState());
    const harmony = (store.S.project.channels ?? []).find(c => c.harmonyOf === ptId)!;
    expect(harmony).toBeTruthy();
    const chansBefore = (store.S.project.channels ?? []).length;

    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await syncEngine(mock, store, edit);
    await waitRows();
    const apply2 = [...document.querySelectorAll('button')].find(b => b.textContent === t('b.pr.harm.apply'))!;
    apply2.click();
    await syncEngine(mock, store, edit);
    // the dialog selected the reloaded channel itself: no second Harmony channel exists
    expect((store.S.project.channels ?? []).length).toBe(chansBefore);
    const again = (store.S.project.channels ?? []).filter(c => c.harmonyOf === ptId);
    expect(again).toHaveLength(1);
    expect(again[0].id).toBe(harmony.id);
    const grown = store.S.project.patterns.find(x => x.id === ptId)!;
    const onHarmony = grown.notes.filter(n => n.ch === harmony.id);
    expect(onHarmony.length).toBeGreaterThan(0);
    expect(grown.notes.filter(n => n.ch === chId).length).toBe(8);
  });

  it('issues unique preview tokens across dialog mounts and stops with them', async () => {
    const { ptId, chId } = melodyPattern();
    await syncEngine(mock, store, edit);
    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await waitRows();
    const previewSpy = vi.spyOn(mock, 'harmonizePreview');
    (document.querySelector('.harm-alt .smallbtn') as HTMLButtonElement).click();
    await syncEngine(mock, store, edit);
    const firstToken = previewSpy.mock.calls[0][0].token;
    expect(firstToken).toBeGreaterThan(0);
    cleanup();
    vi.restoreAllMocks();

    // a second mount must not reuse the first token: the engine keeps stopped tokens and
    // would reject the new preview as cancelled
    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await waitRows();
    const spy2 = vi.spyOn(mock, 'harmonizePreview');
    (document.querySelector('.harm-alt .smallbtn') as HTMLButtonElement).click();
    await syncEngine(mock, store, edit);
    const secondToken = spy2.mock.calls[0][0].token;
    expect(secondToken).toBeGreaterThan(firstToken!);
  });

  it('a stopped preview owns nothing: a delayed stale response is silent', async () => {
    const { ptId, chId } = melodyPattern();
    await syncEngine(mock, store, edit);
    render(() => <HarmonizeDialog req={{ pattern: ptId, channel: chId, sel: null }} onClose={() => {}} />);
    await waitRows();
    // hold the first response so it resolves only after the stop
    let release: () => void = () => {};
    const gate = new Promise<void>(r => { release = r; });
    vi.spyOn(mock, 'harmonizePreview').mockImplementationOnce(() => gate.then(() => ({ beats: 8 })));
    const stopSpy = vi.spyOn(mock, 'previewStop');
    const saySpy = vi.spyOn(await import('../state/ui'), 'say').mockImplementation(() => {});
    (document.querySelector('.harm-alt .smallbtn') as HTMLButtonElement).click();
    await syncEngine(mock, store, edit);
    const stopsBefore = stopSpy.mock.calls.length;
    // stopping (an option change here) cancels the pending request
    (document.querySelectorAll('.harm-dlg .seg')[0]?.querySelectorAll('button')[1] as HTMLButtonElement).click();
    await syncEngine(mock, store, edit);
    expect(stopSpy.mock.calls.length).toBeGreaterThan(stopsBefore);
    const stopsAfterChange = stopSpy.mock.calls.length;
    // the stale response resolves afterwards: it must not publish, stop anything or speak
    release();
    await syncEngine(mock, store, edit);
    expect(stopSpy.mock.calls.length).toBe(stopsAfterChange);
    expect(saySpy).not.toHaveBeenCalled();
  });

  it('says what is missing when the channel has no melody', async () => {
    const melodic = patternState.keysChannel(store.allocId());
    const empty = { id: store.allocId(), name: 'Empty', color: '#e0a3da', len: 16, notes: [], bar: 4 };
    edit.commit([...patternState.addChannelOps([melodic]), patternState.putNotes(empty as never, [])], 'test empty');
    await syncEngine(mock, store, edit);
    render(() => <HarmonizeDialog req={{ pattern: empty.id, channel: melodic.id, sel: null }} onClose={() => {}} />);
    await syncEngine(mock, store, edit);
    await vi.waitFor(() => expect(document.querySelector('[role="alert"]')).toBeTruthy());
    expect(document.querySelector('[role="alert"]')?.textContent).toContain(t('b.pr.harm.noNotes'));
    expect([...document.querySelectorAll('button')].some(b => b.textContent === t('b.pr.harm.apply'))).toBe(false);
  });
});
