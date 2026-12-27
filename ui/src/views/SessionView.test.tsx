// The Session view (Tab): its grid comes from the project's Session data, a slot's triangle and a
// scene's button launch through the backend (not edits), and every grid edit is an op that undoes.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Id, Op } from '../api/types';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');
let SV: typeof import('../state/session');
let A: typeof import('../state/actions');
let SessionView: typeof import('./SessionView').SessionView;

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  SV = await import('../state/session');
  A = await import('../state/actions');
  ({ SessionView } = await import('./SessionView'));
  await syncEngine(mock, store, edit);
  ui.setU({ sessionView: false, mixView: false });
  SV.noteSession([]);
  vi.restoreAllMocks();
});

const sync = async () => { settle(); await syncEngine(mock, store, edit); await nextTask(); settle(); };

/** A scene with a pattern slot on track 0; returns their ids. */
async function sceneWithSlot(): Promise<{ scene: Id; clip: Id; pattern: Id }> {
  const pattern = store.S.project.patterns[0]?.id;
  expect(pattern, 'the mock project has a pattern').toBeDefined();
  expect(store.S.project.tracks.length).toBeGreaterThan(1);
  const scene = store.allocId();
  await edit.commit([{ op: 'putScene', scene: { id: scene, name: 'Verse', color: '#e0a3da' } }], 'scene');
  await sync();
  const clip = SV.slotClip(0, 'pat', pattern!);
  await edit.commit([{ op: 'putSessionSlots', slots: [{ scene, clip }] }], 'slot');
  await sync();
  return { scene, clip: clip.id, pattern: pattern! };
}

const opsSent = () => vi.spyOn(mock, 'applyOps');
const lastOps = (spy: ReturnType<typeof opsSent>): Op[] => spy.mock.calls.at(-1)![0];

describe('Session view', () => {
  it('draws one column per track and the project\'s scenes and slots', async () => {
    const { scene, clip, pattern } = await sceneWithSlot();
    render(() => <SessionView />);
    settle();
    const heads = document.querySelectorAll('.seshead:not(.scenes)');
    expect(heads.length).toBe(store.S.project.tracks.length);
    expect(heads[1].textContent).toBe(store.S.project.tracks[1].name);
    const row = document.querySelector(`[data-scene-row="${scene}"]`)!;
    expect(row.textContent).toContain('Verse');
    const filled = document.querySelector<HTMLElement>(`.sesslot.filled[data-clip="${clip}"]`)!;
    expect(filled.textContent).toBe(store.S.project.patterns.find(p => p.id === pattern)!.name);
    // the other tracks' cells in that scene are empty slots that take a drop
    expect(document.querySelectorAll(`.sesslot[data-scene="${scene}"]`).length).toBe(store.S.project.tracks.length - 1);
    expect(document.querySelectorAll('.sesstopbtn').length).toBe(store.S.project.tracks.length);
  });

  it('the triangle launches its slot and the scene button its scene, without an edit', async () => {
    const { scene, clip } = await sceneWithSlot();
    const launch = vi.spyOn(mock, 'sessionLaunch').mockResolvedValue(), launchScene = vi.spyOn(mock, 'sessionLaunchScene').mockResolvedValue(), ops = opsSent();
    render(() => <SessionView />);
    settle();
    fireEvent.click(document.querySelector(`.sesslot.filled[data-clip="${clip}"] .seslaunch`)!);
    fireEvent.click(document.querySelector(`[data-scene-row="${scene}"] .seslaunch`)!);
    await nextTask();
    expect(launch).toHaveBeenCalledWith(clip);
    expect(launchScene).toHaveBeenCalledWith(scene);
    expect(ops).not.toHaveBeenCalled();
  });

  it('draws the playing slot from telemetry and lights Back to Arrangement while a track is overridden', async () => {
    const { clip } = await sceneWithSlot();
    render(() => <SessionView />);
    settle();
    const slot = () => document.querySelector(`.sesslot.filled[data-clip="${clip}"]`)!;
    const back = () => document.querySelector('[data-ses-back]')!;
    expect(slot().classList.contains('playing')).toBe(false);
    expect(back().getAttribute('aria-pressed')).toBe('false');
    SV.noteSession([{ track: 0, clip, queued: false, follows: false }]);
    settle();
    expect(slot().classList.contains('playing')).toBe(true);
    expect(back().getAttribute('aria-pressed')).toBe('true');
    expect(SV.overridden(0)).toBe(true);
    expect(SV.overridden(1)).toBe(false);
  });

  it('adding and removing a scene are putScene / removeScene ops that undo', async () => {
    const before = SV.scenes().length;
    render(() => <SessionView />);
    settle();
    const ops = opsSent();
    fireEvent.click(document.querySelector('[data-ses-addscene]')!);
    await sync();
    const put = lastOps(ops);
    expect(put).toHaveLength(1);
    expect(put[0]).toMatchObject({ op: 'putScene', scene: { name: `Scene ${before + 1}` } });
    expect(SV.scenes().length).toBe(before + 1);
    const added = SV.scenes().at(-1)!.id;
    SV.removeScene(added);
    await sync();
    expect(lastOps(ops)).toEqual([{ op: 'removeScene', id: added }]);
    expect(SV.scenes().some(s => s.id === added)).toBe(false);
    await A.undo();
    await sync();
    expect(SV.scenes().some(s => s.id === added)).toBe(true);
  });

  it('a slot dragged to an empty slot moves there, with Ctrl it is copied', async () => {
    const { scene, clip } = await sceneWithSlot();
    expect(SV.moveSlot(clip, 1, scene, false)).toBe(true);
    await sync();
    expect(SV.slotAt(1, scene)?.clip.id).toBe(clip);
    expect(SV.slotAt(0, scene)).toBeUndefined();
    expect(SV.moveSlot(clip, 0, scene, true)).toBe(true);
    await sync();
    expect(SV.slotAt(1, scene)?.clip.id).toBe(clip);
    expect(SV.slotAt(0, scene)?.clip.id).not.toBe(clip);
    // a filled slot takes no drop
    expect(SV.moveSlot(clip, 0, scene, false)).toBe(false);
  });

  it('Delete removes the picked slot (one op, undoable), and only in the Session view', async () => {
    const { scene, clip } = await sceneWithSlot();
    SV.setPicked(clip);
    const del = () => new KeyboardEvent('keydown', { key: 'Delete', cancelable: true });
    expect(SV.sessionKey(del())).toBe(false);
    ui.setU('sessionView', true);
    const ops = opsSent();
    expect(SV.sessionKey(del())).toBe(true);
    await sync();
    expect(lastOps(ops)).toEqual([{ op: 'removeSessionSlots', ids: [clip] }]);
    expect(SV.slotAt(0, scene)).toBeUndefined();
    await A.undo();
    await sync();
    expect(SV.slotAt(0, scene)?.clip.id).toBe(clip);
  });

  it('a slot\'s menu bounces it into the first empty slot below, else into a new scene, and undoes in one step', async () => {
    const { scene, clip } = await sceneWithSlot();
    const before = SV.scenes().length;
    render(() => <SessionView />);
    settle();
    fireEvent.contextMenu(document.querySelector(`.sesslot.filled[data-clip="${clip}"]`)!);
    settle();
    const item = ui.U.menu!.items.find(m => m.t === 'item' && m.label === 'Bounce to audio');
    expect(item).toBeDefined();
    // the only scene below nothing: a new one holds the audio
    await SV.bounceSlot(clip);
    await sync();
    expect(SV.scenes().length).toBe(before + 1);
    const made = SV.slotAt(0, SV.scenes().at(-1)!.id)!;
    expect(made.clip).toMatchObject({ kind: 'audio', insert: 0, start: 0, len: SV.slotAt(0, scene)!.clip.len });
    expect(SV.slotAt(0, scene)!.clip.id).toBe(clip);
    expect(SV.picked()).toBe(made.clip.id);
    await A.undo();
    await sync();
    expect(SV.scenes().length).toBe(before);
    // an empty slot below is used first
    SV.addScene();
    await sync();
    await SV.bounceSlot(clip);
    await sync();
    expect(SV.scenes().length).toBe(before + 1);
    expect(SV.slotAt(0, SV.scenes().at(-1)!.id)?.clip.kind).toBe('audio');
  });

  it('the quantize selector sends setLaunchQuantize', async () => {
    render(() => <SessionView />);
    settle();
    const ops = opsSent();
    const sel = document.querySelector<HTMLSelectElement>('[data-ses-quantize]')!;
    expect(sel.value).toBe(SV.quantize());
    sel.value = 'twoBars';
    fireEvent.change(sel);
    await sync();
    expect(lastOps(ops)).toEqual([{ op: 'setLaunchQuantize', quantize: 'twoBars' }]);
    expect(SV.quantize()).toBe('twoBars');
  });

  it('Tab switches between the Playlist and the Session view (from the Mix view: to the Session view)', async () => {
    const { toggleSessionView } = SV;
    toggleSessionView();
    expect(ui.U.sessionView).toBe(true);
    toggleSessionView();
    expect(ui.U.sessionView).toBe(false);
    const { enterMixView } = await import('../state/mixView');
    enterMixView();
    toggleSessionView();
    expect(ui.U.mixView).toBe(false);
    expect(ui.U.sessionView).toBe(true);
  });
});
