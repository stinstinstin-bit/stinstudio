// The browser list's keyboard: the selected row's menu (star, add as sampler) opens without a
// mouse — ContextMenu or Shift+F10 — and the favourite toggle in it works both ways.
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from 'vitest';
import type { MockBackend } from '../api/mock';
import { settle } from '../test/settle';

let mock: MockBackend;
let libFiles: MockInstance;
let ui: typeof import('../state/ui');
let favs: typeof import('../state/browserFavs');

beforeEach(async () => {
  // the library lists are virtualized: jsdom has no layout, so give the viewport a height
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 600 });
  localStorage.clear();
  // the standard kit's list draws only when its section is open: seed the saved tree state
  // 'fav' persisted open (the user expanded the section last time): the mount must not
  // send the bogus library request for it
  localStorage.setItem(
    'wave.browser.open',
    JSON.stringify({ open: { 'k:Standard': true, fav: true }, gopen: { 'k:Standard|Kicks': true } }),
  );
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  ui = await import('../state/ui');
  favs = await import('../state/browserFavs');
  // the exclusion under test: a mounted tab must not ask the backend for the section flag
  libFiles = vi.spyOn(mock, 'libraryFiles');
  ui.setU({ pickOpen: true, browserTab: 'library', menu: null });
  const { Browser } = await import('./Browser');
  const { ContextMenu } = await import('../ui/Menu');
  render(() => <><Browser /><ContextMenu /></>);
  await settle();
});

afterEach(() => {
  cleanup();
  ui.setU('menu', null);
  vi.restoreAllMocks();
});

const menuItems = () => [...document.querySelectorAll('.mi')].map(b => b.textContent!.trim());
/** Picks the row like a press does (the selection follows it), then walks the keyboard route. */
const openRowMenu = async (key: KeyboardEvent) => {
  const row = document.querySelector('.bfav .fitem') as HTMLElement | null;
  expect(row, 'the favourites row is drawn').not.toBeNull();
  fireEvent.pointerDown(row!, { button: 0, pointerId: 1 });
  await settle();
  fireEvent.pointerUp(window);
  const scroller = document.querySelector('.browser .scroll') as HTMLElement;
  expect(scroller, 'the list has its key surface').not.toBeNull();
  scroller.dispatchEvent(key);
  await settle();
};

describe('browser keyboard', () => {
  it('opens the selected row menu on the ContextMenu key and unstares through it', async () => {
    favs.toggleFav({ path: 'kit:std/kick.wav', name: 'Kick 01', group: 'Drums' });
    await settle();
    expect(document.querySelector('.bfav .fitem')).not.toBeNull();
    expect(document.querySelector('.fnote.err')).toBeNull();
    expect(libFiles.mock.calls.some(([q]) => (q as { folder?: string }).folder === 'fav'),
      'no library request for the favourites section flag').toBe(false);
    await openRowMenu(new KeyboardEvent('keydown', { key: 'ContextMenu', bubbles: true, cancelable: true }));
    const unstar = menuItems().find(x => x.includes('Remove from favorites'));
    expect(unstar, 'the starred row offers the toggle: ' + menuItems().join(' | ')).toBeTruthy();
    fireEvent.click([...document.querySelectorAll('.mi')].find(b => b.textContent!.includes('Remove from favorites'))!);
    await settle();
    expect(favs.favs()).toHaveLength(0);
    expect(document.querySelector('.bfav')).toBeNull();
  });

  it('Shift+F10 opens the same menu for a recent row and stars it', async () => {
    // an unstarred drawn row: the recents render from state alone (the recents' key is 'recent')
    const { rememberSample } = await import('../state/recentSamples');
    rememberSample({ path: 'kit:std/snare.wav', name: 'Snare 05', group: 'Drums' });
    await settle();
    const row = document.querySelector('.brecent .fitem') as HTMLElement | null;
    expect(row, 'the recent row is drawn').not.toBeNull();
    fireEvent.pointerDown(row!, { button: 0, pointerId: 1 });
    fireEvent.pointerUp(window);
    await settle();
    const scroller = document.querySelector('.browser .scroll') as HTMLElement;
    scroller.dispatchEvent(new KeyboardEvent('keydown', { key: 'F10', shiftKey: true, bubbles: true, cancelable: true }));
    await settle();
    expect(menuItems().some(x => x.includes('Add to favorites')), 'the recent row offers the toggle: ' + menuItems().join(' | ')).toBe(true);
    fireEvent.click([...document.querySelectorAll('.mi')].find(b => b.textContent!.includes('Add to favorites'))!);
    await settle();
    expect(favs.favs().map(f => f.path)).toEqual(['kit:std/snare.wav']);
    expect(document.querySelector('.bfav .fstar')).not.toBeNull();
  });
});
