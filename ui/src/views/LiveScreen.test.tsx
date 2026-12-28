// The live screen: scenes and clips launch on the press, its keys are its own, a linked pad launches,
// and only a button held for a second leaves it.
import { fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Id } from '../api/types';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let SV: typeof import('../state/session');
let L: typeof import('../state/live');
let LiveScreen: typeof import('./LiveScreen').LiveScreen;
let ids: { scenes: Id[]; clip: Id };

const sync = async () => { settle(); await syncEngine(mock, store, edit); await nextTask(); settle(); };
const key = (code: string, k = code) => { const e = new KeyboardEvent('keydown', { code, key: k, cancelable: true, bubbles: true }); window.dispatchEvent(e); settle(); return e; };

beforeEach(async () => {
  localStorage.clear();
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('../state/store'); edit = await import('../state/edit');
  SV = await import('../state/session'); L = await import('../state/live');
  ({ LiveScreen } = await import('./LiveScreen'));
  await syncEngine(mock, store, edit);
  vi.restoreAllMocks();
  const scenes = [store.allocId(), store.allocId()];
  await edit.commit(scenes.map((id, i) => ({ op: 'putScene' as const, scene: { id, name: ['Verse', 'Hook'][i], color: '#e0a3da' } })), 'scenes');
  await sync();
  const clip = SV.slotClip(0, 'pat', store.S.project.patterns[0]!.id);
  await edit.commit([{ op: 'putSessionSlots', slots: [{ scene: scenes[0], clip }] }], 'slot');
  await sync();
  ids = { scenes, clip: clip.id };
  render(() => <LiveScreen />);
  L.openLive(); settle();
});
afterEach(() => { L.closeLive(); settle(); });

describe('the live screen', () => {
  it('launches a scene and a clip on the press', () => {
    const s = vi.spyOn(mock, 'sessionLaunchScene'), c = vi.spyOn(mock, 'sessionLaunch');
    fireEvent.pointerDown(document.querySelector(`[data-live-scene="${ids.scenes[1]}"]`)!);
    fireEvent.pointerDown(document.querySelector(`[data-live-clip="${ids.clip}"]`)!);
    expect(s).toHaveBeenCalledWith(ids.scenes[1]);
    expect(c).toHaveBeenCalledWith(ids.clip);
  });
  it('takes every key: numbers launch scenes, 0 stops on the beat, Delete and Undo do nothing', () => {
    const s = vi.spyOn(mock, 'sessionLaunchScene'), stop = vi.spyOn(mock, 'sessionStopAll'), undo = vi.spyOn(mock, 'undo'), ops = vi.spyOn(mock, 'applyOps');
    expect(key('Digit2', '2').defaultPrevented).toBe(true);
    expect(s).toHaveBeenCalledWith(SV.scenes()[1].id);
    key('Digit0', '0'); expect(stop).toHaveBeenCalledTimes(1);
    for (const [c, k] of [['Delete', 'Delete'], ['Tab', 'Tab'], ['KeyR', 'r']]) expect(key(c, k).defaultPrevented).toBe(true);
    window.dispatchEvent(new KeyboardEvent('keydown', { code: 'KeyZ', key: 'z', metaKey: true, cancelable: true }));
    expect(undo).not.toHaveBeenCalled(); expect(ops).not.toHaveBeenCalled();
    expect(key('F11', 'F11').defaultPrevented).toBe(false);
  });
  it('Space starts and never stops', () => {
    const play = vi.spyOn(mock, 'transportPlay').mockResolvedValue(undefined as never), stop = vi.spyOn(mock, 'transportStop');
    store.setTransport({ playing: false }); settle();
    key('Space', ' '); expect(play).toHaveBeenCalledTimes(1);
    store.setTransport({ playing: true }); settle();
    key('Space', ' '); expect(play).toHaveBeenCalledTimes(1); expect(stop).not.toHaveBeenCalled();
    store.setTransport({ playing: false });
  });
  it('Esc is silence at once: clips, clock and tails', async () => {
    const clips = vi.spyOn(mock, 'sessionStopAll'), stop = vi.spyOn(mock, 'transportStop'), cut = vi.spyOn(mock, 'transportSilence');
    key('Escape', 'Escape');
    await vi.waitFor(() => { expect(clips).toHaveBeenCalled(); expect(stop).toHaveBeenCalled(); expect(cut).toHaveBeenCalled(); });
  });
  it('links a pad to a scene, launches with it, and remembers it for the song', () => {
    const tell = vi.spyOn(mock, 'livePads'), s = vi.spyOn(mock, 'sessionLaunchScene');
    fireEvent.click(document.querySelector('[data-live-pads]')!); settle();
    fireEvent.pointerDown(document.querySelector(`[data-live-scene="${ids.scenes[0]}"]`)!); settle();
    expect(s).not.toHaveBeenCalled(); // choosing what to link launches nothing
    expect(tell).toHaveBeenLastCalledWith([], true);
    L.pad(9, 36); settle();
    expect(tell).toHaveBeenLastCalledWith([[9, 36]], false);
    fireEvent.click(document.querySelector('[data-live-pads]')!); settle();
    L.pad(9, 36); expect(s).toHaveBeenCalledWith(ids.scenes[0]);
    L.pad(9, 37); expect(s).toHaveBeenCalledTimes(1);
    L.closeLive(); L.openLive(); settle();
    expect(L.padLinks()).toEqual([{ channel: 9, key: 36, act: `s:${ids.scenes[0]}` }]);
    // the song gets its file: the links go with it
    L.closeLive(); store.setS('path', '/songs/show.stin'); L.openLive(); settle();
    expect(L.padLinks().length).toBe(1);
    expect(JSON.parse(localStorage.getItem('wave.livePads')!)['/songs/show.stin'].length).toBe(1);
    store.setS('path', null);
  });
  it('a tap on Leave does nothing, a held one leaves and gives the pads and the sleep back', () => {
    vi.useFakeTimers();
    try {
      const pads = vi.spyOn(mock, 'livePads'), awake = vi.spyOn(mock, 'liveAwake'), b = () => document.querySelector('[data-live-leave]')!;
      fireEvent.pointerDown(b()); vi.advanceTimersByTime(400); fireEvent.pointerUp(b()); vi.advanceTimersByTime(2000); settle();
      expect(L.live()).toBe(true);
      fireEvent.pointerDown(b()); vi.advanceTimersByTime(1000); settle();
      expect(L.live()).toBe(false);
      expect(pads).toHaveBeenLastCalledWith(null, false); expect(awake).toHaveBeenLastCalledWith(false);
    } finally { vi.useRealTimers(); }
  });
});
