// Ableton Live's shortcuts: off by default, and with them on a Live key does Live's thing.
import { beforeEach, describe, expect, it } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';

let L: typeof import('./liveKeys');
let P: typeof import('./prefs');
let ui: typeof import('./ui');
let store: typeof import('./store');
const seen: string[] = [];
const press = (code: string, o: KeyboardEventInit = {}, on: HTMLElement = document.body) => {
  seen.length = 0;
  on.dispatchEvent(new KeyboardEvent('keydown', { code, key: code.replace(/Key|Digit/, '').toLowerCase(), bubbles: true, cancelable: true, ...o }));
};

beforeEach(async () => {
  const mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('./store'); ui = await import('./ui'); P = await import('./prefs'); L = await import('./liveKeys');
  await syncEngine(mock, store, await import('./edit'));
  window.addEventListener('keydown', L.liveKeyDown, true);
  window.addEventListener('keydown', note);
  P.setPref('shortcuts', 'live');
  return () => { window.removeEventListener('keydown', L.liveKeyDown, true); window.removeEventListener('keydown', note); P.setPref('shortcuts', 'fl'); };
});
const note = (e: KeyboardEvent) => { seen.push(`${e.ctrlKey || e.metaKey ? 'mod+' : ''}${e.altKey ? 'alt+' : ''}${e.code}`); };

describe('Ableton Live shortcuts', () => {
  it('stand aside until chosen', () => {
    P.setPref('shortcuts', 'fl');
    press('KeyD', { metaKey: true });
    expect(seen).toEqual(['mod+KeyD']);
  });
  it('send a Live key on as the shortcut that does the same', () => {
    press('KeyD', { metaKey: true }); expect(seen).toEqual(['mod+KeyB']);
    press('KeyJ', { ctrlKey: true }); expect(seen).toEqual(['mod+KeyG']);
    press('KeyU', { metaKey: true }); expect(seen).toEqual(['mod+KeyQ']);
    press('Digit0'); expect(seen).toEqual(['alt+KeyM']);
    press('KeyM'); expect(seen).toEqual(['mod+KeyT']);
  });
  it('leave typing in a field alone', () => {
    const i = document.body.appendChild(document.createElement('input'));
    press('KeyM', {}, i); expect(seen).toEqual(['KeyM']);
    i.remove();
  });
  it('Cmd+T adds a track', () => {
    const n = store.S.project.tracks.length;
    press('KeyT', { metaKey: true });
    expect(store.S.project.tracks.length).toBe(n + 1);
    expect(seen).toEqual([]);
  });
  it('Cmd+E splits the selected clip at the song position', () => {
    const c = store.S.project.clips.find(x => x.len >= 4)!, n = store.S.project.clips.length;
    ui.setU({ sel: [c.id], start: c.start + 2 });
    press('KeyE', { metaKey: true });
    expect(store.S.project.clips.length).toBe(n + 1);
    ui.setU('sel', []);
    press('KeyE', { metaKey: true });
    expect(store.S.project.clips.length).toBe(n + 1);
  });
});
