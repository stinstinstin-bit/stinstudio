// @vitest-environment jsdom
// Song sections in the Chords panel: off until asked for; asked for, the downloads are offered with their size and
// licence (the stem model only when the audio needs separating), then the analysis runs with its stage and a Cancel
// while the chords stay usable; done, the strip shows the sections (a click picks its bars), the loops are named
// after them and "Send loop" asks the engine for the same loops. Cancel, a failure and closing the dialog are
// truthful.
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTask, settle } from '../test/settle';
import type { MockBackend } from '../api/mock';
import { KEYS_DEFAULT_INSTRUMENT } from '../api/types';
import type { ChordAnalysis, ChordDetail, Id } from '../api/types';

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let chords: typeof import('../state/chords');
let view: typeof import('./ChordsPanel');
let clipId: Id;

const panel = () => document.querySelector('[data-chords]')!;
const q = (sel: string) => panel().querySelector<HTMLElement>(sel);
const qa = (sel: string) => [...panel().querySelectorAll<HTMLElement>(sel)];
const until = async (check: () => void) =>
  await vi.waitFor(async () => { await nextTask(); settle(); check(); }, { timeout: 5000, interval: 20 });
const click = async (el: HTMLElement | null) => { expect(el).toBeTruthy(); fireEvent.click(el!); await nextTask(); settle(); };
const btn = (text: string) => [...panel().querySelectorAll('button')].find(b => b.textContent === text) ?? null;

beforeEach(async () => {
  localStorage.clear();
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  chords = await import('../state/chords');
  view = await import('./ChordsPanel');
  await mock.previewStop();
  // each test starts with no sections models (the mock and the store live across tests)
  Object.assign(mock as unknown as Record<string, unknown>, { structureModel: false, stemModel: false });
  chords.setSections(false);
  await mock.projectOpen();
  const r = await mock.importAudio({ paths: ['C:/Music/song.wav'], track: 0, beat: 0 });
  clipId = r.clipIds[0];
  const c = (await mock.getState()).project.clips.find(x => x.id === clipId)!;
  // 96 bars of the mock song: verse 16 bars, chorus 8, verse 8, repeated
  await mock.applyOps([{ op: 'putClips', clips: [{ ...c, offset: 0, len: 384 }] }]);
  await mock.chordsModelInstall();
  store.replaceState(await mock.getState());
  settle();
});

afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  await nextTask();
  await edit.settled();
});

const mount = async () => {
  render(() => view.ChordsPanel({ clipId, keyRoot: 0, minor: true }));
  await until(() => expect(qa('[data-chords-loop]').length).toBe(2));
};
/** Both models installed, sections on, the analysis done. */
const withSections = async () => {
  await mock.structureModelInstall();
  await mock.stemsModelInstall();
  await mount();
  await click(q('[data-chords-sections]'));
  await until(() => expect(q('[data-chords-secs]')).toBeTruthy());
};

describe('song sections in the Chords panel', () => {
  it('are off until asked for: loops are lettered and the strip shows them by letter', async () => {
    const spy = vi.spyOn(mock, 'chordsAnalyze');
    await mount();
    expect(q('[data-chords-sections]')!.getAttribute('aria-pressed')).toBe('false');
    expect(qa('[data-chords-loop]').map(e => e.querySelector('.chords-loop-letter')!.textContent)).toEqual(['A', 'B']);
    expect(q('[data-chords-secs]')).toBeNull();
    expect(qa('[data-chords-band]').length).toBeGreaterThan(0);
    expect(spy.mock.calls.every(c => !c[2])).toBe(true);
  });

  it('asked for without the models, offer the download with its size and licence; "Not now" leaves the chords as they were', async () => {
    await mount();
    await click(q('[data-chords-sections]'));
    await until(() => expect(q('[data-chords-sec-consent]')).toBeTruthy());
    const box = q('[data-chords-sec-consent]')!.textContent!;
    expect(box).toContain('all-in-one');
    expect(box).toContain('huggingface.co/taejunkim/allinone');
    expect(q('[data-chords-sec-download]')!.textContent).toMatch(/Download model \(\d+(\.\d+)? MB\)/);
    await click(btn('Not now'));
    expect(chords.CHORDS.sections).toBe(false);
    expect(q('[data-chords-sec-consent]')).toBeNull();
    expect(qa('[data-chords-loop]').length).toBe(2);
  });

  it('download the model, then the stem model when the audio is not separated, then find the sections', async () => {
    await mount();
    await click(q('[data-chords-sections]'));
    await until(() => expect(q('[data-chords-sec-download]')).toBeTruthy());
    await click(q('[data-chords-sec-download]'));
    // the audio has no stems and the stem model is missing: that download is offered next, with its own size
    await until(() => expect(q('[data-chords-sec-consent]')?.textContent).toContain('This audio is not separated into stems yet'));
    expect(q('[data-chords-sec-download]')!.textContent).toContain('90 MB');
    await click(q('[data-chords-sec-download]'));
    await until(() => expect(q('[data-chords-secs]')).toBeTruthy());
    expect(q('[data-chords-sec-consent]')).toBeNull();
    expect(qa('[data-chords-sec]').map(e => e.textContent).slice(0, 3)).toEqual(['Verse', 'Chorus', 'Verse']);
  });

  it('name the loops after their section and lay the sections on the strip in place of the loop bands', async () => {
    await withSections();
    expect(qa('[data-chords-loop]').map(e => e.querySelector('.chords-loop-letter')!.textContent)).toEqual(['Verse', 'Chorus']);
    expect(qa('[data-chords-band]').length).toBe(0);
    expect(q('[data-chords-loop="A"]')!.getAttribute('aria-label')).toMatch(/^Loop Verse: /);
    expect(q('[data-chords-range]')!.textContent).toContain('Loop Verse');
  });

  it('a click on a section picks its bars', async () => {
    await withSections();
    await click(q('[data-chords-sec="chorus"]'));
    expect(q('[data-chords-part]')!.getAttribute('aria-checked')).toBe('true');
    expect(q('[data-chords-part]')!.textContent).toContain('Bars 17–24');
    expect(q('[data-chords-sec="chorus"]')!.classList.contains('on')).toBe(true);
  });

  it('"Send loop" asks the engine for the loops found on the downbeats', async () => {
    await withSections();
    const spy = vi.spyOn(mock, 'chordsToPattern');
    await click(q('[data-chords-loop="B"]'));
    await click(q('[data-chords-send]'));
    await until(() => expect(spy).toHaveBeenCalled());
    expect(spy.mock.calls[0][0]).toMatchObject({ clipId, loop: 1, structure: true });
  });

  it('while they are found, the stage shows with Cancel and the chords stay usable; Cancel stops it and turns sections off', async () => {
    await mock.structureModelInstall();
    await mock.stemsModelInstall();
    const orig = mock.chordsAnalyze.bind(mock);
    let reject!: (e: Error) => void;
    vi.spyOn(mock, 'chordsAnalyze').mockImplementation((id: Id, d?: ChordDetail, s?: boolean) =>
      s ? new Promise<ChordAnalysis>((_, no) => { reject = no; }) : orig(id, d));
    const cancel = vi.spyOn(mock, 'structureCancel').mockImplementation(async () => { reject(new Error('cancelled')); });
    await mount();
    await click(q('[data-chords-sections]'));
    await until(() => expect(q('[data-chords-sec-run]')).toBeTruthy());
    expect(q('[data-chords-sec-run]')!.textContent).toContain('Preparing the audio');
    // the chords can still be picked and sent meanwhile
    await click(q('[data-chords-loop="B"]'));
    expect(q('[data-chords-loop="B"]')!.getAttribute('aria-checked')).toBe('true');
    expect((q('[data-chords-send]') as HTMLButtonElement).disabled).toBe(false);
    await click(q('[data-chords-sec-cancel]'));
    expect(cancel).toHaveBeenCalledWith(clipId);
    await until(() => expect(q('[data-chords-sec-run]')).toBeNull());
    expect(chords.CHORDS.sections).toBe(false);
    expect(q('[data-chords-secs]')).toBeNull();
    expect(q('[data-chords-loop="B"]')!.getAttribute('aria-checked')).toBe('true');
  });

  it('a failed analysis says why and offers Try again', async () => {
    await mock.structureModelInstall();
    await mock.stemsModelInstall();
    const orig = mock.chordsAnalyze.bind(mock);
    let fail = true;
    vi.spyOn(mock, 'chordsAnalyze').mockImplementation((id: Id, d?: ChordDetail, s?: boolean) =>
      s && fail ? Promise.reject(new Error('onnx: out of memory')) : orig(id, d, s));
    await mount();
    await click(q('[data-chords-sections]'));
    await until(() => expect(panel().textContent).toContain('Sections were not found: onnx: out of memory'));
    fail = false;
    await click(btn('Try again'));
    await until(() => expect(q('[data-chords-secs]')).toBeTruthy());
    expect(panel().textContent).not.toContain('Sections were not found');
  });

  it('closing the dialog while they are found stops the analysis', async () => {
    await mock.structureModelInstall();
    await mock.stemsModelInstall();
    const orig = mock.chordsAnalyze.bind(mock);
    vi.spyOn(mock, 'chordsAnalyze').mockImplementation((id: Id, d?: ChordDetail, s?: boolean) =>
      s ? new Promise<ChordAnalysis>(() => {}) : orig(id, d));
    const cancel = vi.spyOn(mock, 'structureCancel').mockResolvedValue();
    await mount();
    await click(q('[data-chords-sections]'));
    await until(() => expect(q('[data-chords-sec-run]')).toBeTruthy());
    cleanup();
    expect(cancel).toHaveBeenCalledWith(clipId);
  });
});

// Hearing a loop: ▶ on a card loops the song's bars, its chords on the picked instrument, or both, until stopped; a
// chord clicked alone plays once. Nothing in the project changes.
describe('hearing a chord loop', () => {
  const ui = () => import('../state/ui');
  beforeEach(async () => { await (await import('../state/telemetry')).startTelemetry(); });
  it('▶ plays the loop (picking it) with the song and its chords; ▶ again stops it', async () => {
    const play = vi.spyOn(mock, 'chordsAudition');
    const stop = vi.spyOn(mock, 'previewStop');
    const rev = (await mock.getState()).revision;
    await mount();
    await click(q('[data-chords-play="B"]'));
    await until(() => expect(q('[data-chords-hear]')).toBeTruthy());
    expect(play.mock.calls[0][0]).toMatchObject({ clipId, loop: 1, mix: 'both', channel: null });
    expect(q('[data-chords-loop="B"]')!.getAttribute('aria-checked')).toBe('true');
    expect(q('[data-chords-play="B"]')!.getAttribute('aria-pressed')).toBe('true');
    expect(q('[data-chords-hear]')!.textContent).toContain('Bars 20–23 on repeat');
    expect((await mock.getState()).revision).toBe(rev);
    await click(q('[data-chords-play="B"]'));
    expect(stop).toHaveBeenCalled();
    expect(q('[data-chords-hear]')).toBeNull();
    expect(q('[data-chords-play="B"]')!.getAttribute('aria-pressed')).toBe('false');
  });

  it('a new mix keeps the loop going where it was; the choice is kept for the next loop', async () => {
    await mount();
    await click(q('[data-chords-play="A"]'));
    await until(() => expect(q('[data-chords-hear]')).toBeTruthy());
    const started = (mock as unknown as { preview: { t0: number } }).preview.t0;
    const play = vi.spyOn(mock, 'chordsAudition');
    await click(btn('Chords'));
    await until(() => expect(play).toHaveBeenCalled());
    expect(play.mock.calls[0][0]).toMatchObject({ loop: 0, mix: 'chords' });
    expect((mock as unknown as { preview: { t0: number } }).preview.t0).toBe(started);
    expect(chords.CHORDS.auditionMix).toBe('chords');
    await click(q('[data-chords-play="B"]'));
    await until(() => expect(play.mock.calls.at(-1)![0]).toMatchObject({ loop: 1, mix: 'chords' }));
    chords.setAuditionMix('both');
  });

  it('plays on the channel picked for sending; another channel is heard at once', async () => {
    const id = 9001;
    await mock.applyOps([{ op: 'putChannel', channel: { id, name: 'Keys', color: '#eba9cf', kind: 'keys', keys: { instrument: KEYS_DEFAULT_INSTRUMENT, dynamics: 0.5 }, vol: 0.8, pan: 0, mute: false, solo: false, insert: null, root: 60 } } as never]);
    store.replaceState(await mock.getState());
    await mount();
    await click(q('[data-chords-play="A"]'));
    await until(() => expect(q('[data-chords-hear]')).toBeTruthy());
    const preview = (mock as unknown as { preview: { t0: number } }).preview;
    preview.t0 -= 600;
    await until(() => expect(parseFloat(q('.chords-loop-head')!.style.left)).toBeGreaterThan(5));
    const started = preview.t0;
    const before = parseFloat(q('.chords-loop-head')!.style.left);
    const play = vi.spyOn(mock, 'chordsAudition');
    const sel = q('[data-chords-channel]') as unknown as HTMLSelectElement;
    sel.value = String(id);
    fireEvent.change(sel);
    await until(() => expect(play).toHaveBeenCalled());
    expect(play.mock.calls[0][0]).toMatchObject({ loop: 0, channel: id, replace: true });
    await until(() => expect(parseFloat(q('.chords-loop-head')!.style.left)).toBeGreaterThan(before));
    expect((mock as unknown as { preview: { t0: number } }).preview.t0).toBe(started);
  });

  it('Esc stops the loop and nothing else', async () => {
    const stop = vi.spyOn(mock, 'previewStop');
    await mount();
    await click(q('[data-chords-play="A"]'));
    await until(() => expect(q('[data-chords-hear]')).toBeTruthy());
    const other = vi.fn();
    window.addEventListener('keydown', other);
    fireEvent.keyDown(window, { key: 'Escape' });
    window.removeEventListener('keydown', other);
    expect(stop).toHaveBeenCalled();
    expect(other).not.toHaveBeenCalled();
    expect(q('[data-chords-hear]')).toBeNull();
    // with nothing playing, Esc goes on as before (it closes the dialog)
    fireEvent.keyDown(window, { key: 'Escape' });
  });

  it('a card chord plays its voted chord even when the first repetition differs', async () => {
    const play = vi.spyOn(mock, 'chordsAudition');
    await mount();
    const an = await mock.chordsAnalyze(clipId, 'full');
    const l = an.loops[1], voted = l.chords[2];
    // loop B starts on the key's root (Cm, bar 20 = beat 76); its third chord is beats 8..12 of it
    const at = l.start + voted.start;
    vi.spyOn(mock, 'chordsAnalyze').mockResolvedValue({
      ...an, segments: [{ ...voted, start: at, end: at + 4, root: (voted.root + 1) % 12 }],
    });
    await click(qa('[data-chords-loop="B"] [data-chords-loop-chord]')[2]);
    await until(() => expect(mock.chordAudition?.segments).toEqual([{ ...voted, start: at, end: at + 4 }]));
    expect(play.mock.calls[0][0]).toMatchObject({ clipId, loop: 1, chord: 2, mix: 'chords', once: true });
    await mock.chordsAudition({ clipId, from: at, to: at + 4, mix: 'chords', once: true });
    expect(mock.chordAudition?.segments[0].root).toBe((voted.root + 1) % 12);
    expect(q('[data-chords-hear]')).toBeNull();
  });

  it('a Browser preview replacing a loop clears its card while previewing stays true', async () => {
    const { U } = await ui();
    const stop = vi.spyOn(mock, 'previewStop');
    const play = vi.spyOn(mock, 'chordsAudition');
    await mount();
    await click(q('[data-chords-play="A"]'));
    await until(() => { expect(q('[data-chords-hear]')).toBeTruthy(); expect(U.previewing).toBe(true); });
    await mock.previewFile('C:/Music/preview.wav');
    await until(() => expect(q('[data-chords-hear]')).toBeNull());
    expect(U.previewing).toBe(true);
    cleanup();
    expect(stop).not.toHaveBeenCalled();
    expect(play).toHaveBeenCalledTimes(1);
  });

  it.each(['close', 'Esc', 'analysis change'])('cancels the first pending render on %s', async action => {
    await mount();
    const original = mock.chordsAnalyze.bind(mock);
    let finish!: () => void;
    const deferred = new Promise<void>(resolve => { finish = resolve; });
    vi.spyOn(mock, 'chordsAnalyze').mockImplementation(async (...args) => { await deferred; return original(...args); });
    const play = vi.spyOn(mock, 'chordsAudition');
    const stop = vi.spyOn(mock, 'previewStop');
    await click(q('[data-chords-play="A"]'));
    expect(q('[data-chords-play="A"]')!.getAttribute('aria-busy')).toBe('true');
    if (action === 'close') cleanup();
    else if (action === 'Esc') fireEvent.keyDown(window, { key: 'Escape' });
    else { chords.setChordDetail('simple'); settle(); }
    expect(stop).toHaveBeenCalledWith(play.mock.calls[0][0].token);
    finish();
    await expect(play.mock.results[0].value).rejects.toThrow('cancelled');
    expect(mock.chordAudition).toBeNull();
    chords.setChordDetail('full');
  });

  it('scopes the stop of a late one-shot reply to the dialog audition', async () => {
    await mount();
    const run = mock.chordsAudition.bind(mock);
    let reply!: () => void;
    const deferred = new Promise<void>(resolve => { reply = resolve; });
    const play = vi.spyOn(mock, 'chordsAudition').mockImplementation(async a => {
      const result = await run(a);
      await deferred;
      return result;
    });
    const stop = vi.spyOn(mock, 'previewStop');
    await click(qa('[data-chords-loop="A"] [data-chords-loop-chord]')[0]);
    await until(() => expect(mock.chordAudition?.once).toBe(true));
    cleanup();
    const token = play.mock.calls[0][0].token;
    expect(stop).toHaveBeenCalledWith(token);
    await mock.previewFile('C:/Music/preview.wav');
    reply();
    await until(() => expect(stop.mock.calls).toEqual([[token], [token]]));
    expect(mock.chordAudition).toBeNull();
    expect((mock as unknown as { preview: unknown }).preview).toBeTruthy();
  });

  it('lights the chord at the audio cursor through a tempo change', async () => {
    await mock.applyOps([{ op: 'setTempoPoints', points: [{ beat: 0, bpm: 60 }, { beat: 4, bpm: 240 }] }]);
    store.replaceState(await mock.getState());
    await mount();
    await click(q('[data-chords-play="A"]'));
    await until(() => expect(q('.chords-loop-head')).toBeTruthy());
    // At three seconds we are still in the first four-beat chord; linear phase would put us near beat seven.
    (mock as unknown as { preview: { t0: number } }).preview.t0 -= 3000;
    await until(() => {
      expect(parseFloat(q('.chords-loop-head')!.style.left)).toBeGreaterThan(17);
      expect(parseFloat(q('.chords-loop-head')!.style.left)).toBeLessThan(25);
      expect(q('[data-chords-loop="A"] .now')).toBe(qa('[data-chords-loop="A"] [data-chords-loop-chord]')[0]);
    });
  });

  it('a failure says why and leaves nothing playing', async () => {
    const { U } = await ui();
    vi.spyOn(mock, 'chordsAudition').mockRejectedValue(new Error('no channel 99'));
    await mount();
    await click(q('[data-chords-play="A"]'));
    await until(() => expect(U.readout).toContain('Could not play the chords: no channel 99'));
    expect(q('[data-chords-hear]')).toBeNull();
  });
});
