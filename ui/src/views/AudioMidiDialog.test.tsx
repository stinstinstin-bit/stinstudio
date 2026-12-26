// @vitest-environment jsdom
// "Convert to MIDI…" dialog: the loading state is truthful, a landed preview enables Convert, an
// inverted key range shows the engine's refusal, Convert writes one undo step through the backend,
// and Cancel closes without touching the project.
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTask, settle } from '../test/settle';
import { resetDblCheck } from '../ui/drag';
import { t } from '../lib/i18n';
import type { MockBackend } from '../api/mock';

// jsdom has no canvas: the preview's drawing is not under test, only what the dialog says
const ctx: unknown = new Proxy({}, {
  get(_t, k) {
    if (k === 'measureText') return () => ({ width: 0 });
    return () => ({ addColorStop() {}, data: new Uint8ClampedArray(4) });
  },
});
beforeEach(() => { HTMLCanvasElement.prototype.getContext = (() => ctx) as never; });

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let am: typeof import('../state/audioMidi');
let dialog: typeof import('./AudioMidiDialog');

/** Waits until a macrotask passed and the edit queue answered everything (bounded). */
const tick = async () => {
  await vi.waitFor(async () => { await nextTask(); await edit.settled(); settle(); }, { timeout: 5000, interval: 25 });
};
/** The preview is a two-job chain (pitch analysis, then the preview): bounded wait for the dialog to settle. */
const waitFor = async (probe: () => void) =>
  await vi.waitFor(async () => { settle(); probe(); }, { timeout: 5000, interval: 25 });

const audioClipId = () => store.S.project.clips.find(c => c.kind === 'audio')!.id;
const open = async (clipId = audioClipId()) => {
  am.openAudioMidi(clipId);
  const r = render(() => dialog.AudioMidiDialog());
  await settle();
  return r;
};
const go = () => document.querySelector('[data-a2m-go]') as HTMLButtonElement;

beforeEach(async () => {
  localStorage.clear();
  resetDblCheck();
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  am = await import('../state/audioMidi');
  dialog = await import('./AudioMidiDialog');
  await mock.projectOpen();
  await mock.importAudio({ paths: ['C:/Music/Vocal take.wav'], track: 0, beat: 0 });
  store.replaceState(await mock.getState());
  await settle();
});

afterEach(async () => {
  am.closeAudioMidi();
  cleanup();
  vi.restoreAllMocks();
  await tick();
});

describe('Convert to MIDI dialog', () => {
  it('while the preview loads, Convert is disabled and the dialog says it is finding notes', async () => {
    await open();
    expect(document.querySelector('[data-a2m-count]')!.textContent).toContain(t('d.a2m.finding'));
    expect(go().disabled).toBe(true);
    await tick(); // the preview lands behind this test's read
  });

  it('the landed preview shows a note count and enables Convert', async () => {
    await open();
    await waitFor(() => { expect(go().disabled).toBe(false); });
    expect(document.querySelector('[data-a2m-count]')!.textContent).toMatch(/\d/);
  });

  it('an inverted key range surfaces the engine\u2019s refusal and Convert stays disabled', async () => {
    await open();
    await waitFor(() => { expect(go().disabled).toBe(false); });
    am.setAudioMidiOpts({ low: 90, high: 40 }, true); // the mock refuses `low` above `high`
    await waitFor(() => { expect(document.querySelector('[data-a2m-error]')).toBeTruthy(); });
    expect(document.querySelector('[data-a2m-error]')!.textContent).toContain('low');
    expect(go().disabled).toBe(true);
    expect(document.querySelector('[data-a2m-error]')!.getAttribute('role')).toBe('alert');
  });

  it('lets Enter follow the desktop download instead of triggering Convert', async () => {
    vi.spyOn(mock, 'audioToMidi').mockRejectedValue(
      new Error('audio_to_midi is not available in the browser demo: download StinStudio for it'),
    );
    await open();
    const link = () => document.querySelector<HTMLAnchorElement>('[data-a2m-error] a');
    await waitFor(() => { expect(link()).not.toBeNull(); });
    const target = link()!;
    target.focus();
    expect(document.activeElement).toBe(target);
    const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    expect(target.dispatchEvent(enter)).toBe(true);
    expect(enter.defaultPrevented).toBe(false);
  });

  it('a preview with no notes in range says so and keeps Convert disabled', async () => {
    const spy = vi.spyOn(mock, 'audioToMidi').mockImplementation(async a => ({
      clipId: a.clipId, count: 0, notes: [], start: 0, takeRange: null, low: null, high: null,
      backend: 'yin', noteBackend: 'tracker', edited: false,
    }));
    await open();
    await waitFor(() => { expect(document.querySelector('[data-a2m-count]')!.textContent).toContain(t('d.a2m.none')); });
    expect(go().disabled).toBe(true);
    expect(spy).toHaveBeenCalled();
  });

  it('Convert commits the notes through the backend and closes the dialog', async () => {
    await open();
    await waitFor(() => { expect(go().disabled).toBe(false); });
    const rev = (await mock.getState()).revision;
    const spy = vi.spyOn(mock, 'audioToMidi');
    fireEvent.click(go());
    await tick();
    const commit = spy.mock.calls.find(([a]) => !a.preview);
    expect(commit).toBeTruthy();
    expect(am.AMIDI.win).toBeNull(); // the dialog closed on success
    expect(document.querySelector('[data-a2m-dialog]')).toBeNull();
    expect((await mock.getState()).revision).toBeGreaterThan(rev); // the pattern is an undo step
  });

  it('Cancel closes without asking the backend to write anything', async () => {
    await open();
    await waitFor(() => { expect(go().disabled).toBe(false); });
    const rev = (await mock.getState()).revision;
    const spy = vi.spyOn(mock, 'audioToMidi');
    fireEvent.click(document.querySelector('.a2m-foot .smallbtn')!);
    await tick();
    expect(am.AMIDI.win).toBeNull();
    expect(spy.mock.calls.some(([a]) => !a.preview)).toBe(false);
    expect((await mock.getState()).revision).toBe(rev);
  });
});
