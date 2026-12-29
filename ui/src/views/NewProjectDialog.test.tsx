// @vitest-environment jsdom
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, expect, it, vi } from 'vitest';
import { getBackend } from '../api/backend';
import type { ProjectTemplate } from '../api/types';
import { t } from '../lib/i18n';
import { S } from '../state/store';
import { setU, U } from '../state/ui';
import { settle } from '../test/settle';
import * as A from '../state/actions';
import { NewProjectDialog, openNewProject, variationSeed } from './NewProjectDialog';
import { STARTER_CANON_SEED } from '../state/starter';

// The dialog is thin (the op batch has its own tests in state/starter.test.ts): here it
// lists every way to start (empty / factory genres / saved templates), routes Create to
// the right action with the canonical seed, a variation re-rolls it, and the starter
// action's races (open during refreshRecent / during the import) have their own tests.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: vi.fn(async () => 'discard'), confirmRecover: async () => 'later' }));

afterEach(() => { cleanup(); vi.restoreAllMocks(); setU('newProjWin', false); });
const wait = (fn: () => void) => vi.waitFor(() => { settle(); fn(); });
const buttons = () => [...document.querySelectorAll('button')];
/** The dialog is up when all five genre tiles answer: template rows add aria-pressed
 *  buttons, so an exact count would be wrong. */
const genresUp = async () => {
  const labels = [t('d.starter.trap'), t('d.starter.lofi')];
  await wait(() => {
    const tiles = [...document.querySelectorAll('[aria-pressed]')];
    expect(labels.every(l => tiles.some(b => b.textContent!.includes(l)))).toBe(true);
  });
};
/** A fresh dialog instance: the previous one unmounts when a create succeeds (the <Show>
 *  hides it), so every phase of a test renders its own. */
const renderDialog = async () => {
  cleanup();
  openNewProject(); // sets the flag and refreshes the template list, like the menu does
  render(() => <NewProjectDialog />);
  await genresUp();
};

it('lists every genre and creates the picked one through the starter action', async () => {
  const b = await getBackend();
  const apply = vi.spyOn(b, 'applyOps').mockResolvedValue({ revision: 2 });
  vi.spyOn(b, 'projectNew').mockResolvedValue({ ...(await b.getState()), revision: 1 });
  setU('newProjWin', true);
  render(() => <NewProjectDialog />);
  await genresUp();
  expect(document.body.textContent).toContain(t('d.starter.lofi'));

  fireEvent.click(buttons().find(el => el.textContent!.includes(t('d.starter.trap')))!);
  settle();
  expect(buttons().find(el => el.textContent!.includes(t('d.starter.trap')))!.getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(buttons().find(el => el.textContent === t('d.newproj.create'))!);

  await wait(() => expect(apply).toHaveBeenCalledOnce());
  const ops = apply.mock.calls[0][0];
  const setKey = ops.findIndex(o => o.op === 'setKey');
  const drums = ops.findIndex(o => o.op === 'putPattern' && o.pattern.name === 'Drums' && o.pattern.notes.length > 0);
  expect(setKey).toBeGreaterThan(-1);
  expect(drums).toBeGreaterThan(-1); // the drum lane is written into the batch
  expect(ops.find(o => o.op === 'setBpm')).toMatchObject({ bpm: 103 }); // trap's tempo
  const chords = ops.find(o => o.op === 'putChannel' && o.channel.kind === 'synth' && o.channel.synth.preset === 'Pad Dark');
  expect(chords).toBeTruthy(); // trap's pad preset
  expect(U.newProjWin).toBe(false); // the dialog closed on success
});

it('variation excludes the canonical seed without retrying randomness', () => {
  expect(variationSeed(() => 0)).toBe(0);
  expect(variationSeed(() => (STARTER_CANON_SEED - 0.5) / 99999)).toBe(STARTER_CANON_SEED - 1);
  expect(variationSeed(() => (STARTER_CANON_SEED + 0.5) / 99999)).toBe(STARTER_CANON_SEED + 1);
  expect(variationSeed(() => 0.999999999)).toBe(99999);
});

it('Generate variation re-rolls the seed; empty and saved templates route to their actions', async () => {
  const b = await getBackend();
  const starterCreate = vi.spyOn(A, 'starterCreate').mockResolvedValue(true);
  const templateNew = vi.spyOn(A, 'templateNew').mockResolvedValue(true);
  vi.spyOn(b, 'templateList').mockResolvedValue([{ name: 'My Song', savedMs: 1, bpm: 90, tracks: 3 }]);
  await renderDialog();
  fireEvent.click(buttons().find(el => el.textContent!.includes(t('d.starter.trap')))!);
  settle();
  fireEvent.click(buttons().find(el => el.textContent === t('d.newproj.create'))!);
  await wait(() => expect(starterCreate).toHaveBeenCalledOnce());
  expect(starterCreate).toHaveBeenCalledWith('trap', STARTER_CANON_SEED); // canonical sketch
  expect(U.newProjWin).toBe(false); // closed on success

  vi.mocked(A.starterCreate).mockClear();
  await renderDialog(); // phase 1 closed the dialog on success
  fireEvent.click(buttons().find(el => el.textContent!.includes(t('d.starter.trap')))!);
  settle();
  fireEvent.click(document.querySelector('input[type=checkbox]')!); // variation on
  settle();
  fireEvent.click(buttons().find(el => el.textContent === t('d.newproj.create'))!);
  await wait(() => expect(starterCreate).toHaveBeenCalledOnce());
  const [sid, seed] = starterCreate.mock.calls[0];
  expect(sid).toBe('trap');
  expect(seed).not.toBe(STARTER_CANON_SEED); // a fresh take

  // a saved template shows up in the third column and routes to templateNew
  vi.mocked(A.starterCreate).mockClear();
  await renderDialog();
  fireEvent.click(buttons().find(el => el.textContent!.includes('My Song'))!);
  settle();
  fireEvent.click(buttons().find(el => el.textContent === t('d.newproj.create'))!);
  await wait(() => expect(templateNew).toHaveBeenCalledWith('My Song'));
  expect(U.newProjWin).toBe(false);

  // the empty tile routes to projectNew
  vi.mocked(A.templateNew).mockClear();
  const projectNewSpy = vi.spyOn(b, 'projectNew').mockResolvedValue({ ...(await b.getState()), revision: 1 });
  await renderDialog();
  fireEvent.click(buttons().find(el => el.textContent!.includes(t('d.newproj.empty')))!);
  settle();
  fireEvent.click(buttons().find(el => el.textContent === t('d.newproj.create'))!);
  await wait(() => expect(projectNewSpy).toHaveBeenCalled());
  expect(U.newProjWin).toBe(false);
});

it('a second Create while one is in flight is refused, not stacked', async () => {
  const b = await getBackend();
  const apply = vi.spyOn(b, 'applyOps').mockResolvedValue({ revision: 2 });
  let release!: (v: { sourceIds: number[]; clipIds: number[]; errors: never[] }) => void;
  const gated = new Promise<{ sourceIds: number[]; clipIds: number[]; errors: never[] }>(res => { release = res; });
  vi.spyOn(b, 'importAudio').mockReturnValue(gated);
  vi.spyOn(b, 'projectNew').mockResolvedValue({ ...(await b.getState()), revision: 1 });
  setU('newProjWin', true);
  render(() => <NewProjectDialog />);
  await genresUp();

  fireEvent.click(buttons().find(el => el.textContent!.includes(t('d.starter.trap')))!); // trap imports one sample
  settle();
  fireEvent.click(buttons().find(el => el.textContent === t('d.newproj.create'))!);
  settle(); // the first create is parked on the import
  fireEvent.click(buttons().find(el => el.textContent === t('d.newproj.create'))!); // in flight: refused
  settle();
  expect(U.readout).toContain('Finish the current action'); // the refusal, before any success toast
  release({ sourceIds: [3010], clipIds: [], errors: [] });
  await wait(() => expect(apply).toHaveBeenCalledOnce()); // exactly one sketch landed
  expect(U.newProjWin).toBe(false); // the first create still completed
});

const raceSetup = async () => {
  const b = await getBackend();
  const apply = vi.spyOn(b, 'applyOps').mockResolvedValue({ revision: 2 });
  vi.spyOn(b, 'projectNew').mockResolvedValue({ ...(await b.getState()), revision: 1 });
  const A = await import('../state/actions');
  return { b, apply, A };
};

it('a project opened during refreshRecent never receives the sketch', async () => {
  const { b, apply, A } = await raceSetup();
  const importAudio = vi.spyOn(b, 'importAudio');
  let releaseRecent!: () => void;
  const recentGate = new Promise<ProjectTemplate[]>(res => { releaseRecent = () => res([]); });
  const templateList = vi.spyOn(b, 'templateList').mockReturnValue(recentGate);
  vi.spyOn(b, 'projectOpen').mockResolvedValue({
    state: { ...(await b.getState()), revision: 9 }, cancelled: false, warnings: [],
  });
  const creating = A.starterCreate('trap', 0);
  await wait(() => expect(templateList).toHaveBeenCalled()); // parked inside refreshRecent
  void A.projectOpen('other.synk'); // races the parked sketch
  await wait(() => { expect(U.openingProject).toBe(false); expect(S.revision).toBe(9); }); // the open won
  releaseRecent();
  await expect(creating).resolves.toBe(false); // the sketch is dropped, not laid over the opened project
  expect(apply).not.toHaveBeenCalled();
  expect(importAudio).not.toHaveBeenCalled(); // the opened project does not even get the samples
});

it('the open queues behind the import: the opened project receives neither samples nor sketch', async () => {
  const { b, A } = await raceSetup();
  let releaseImport!: (v: { sourceIds: number[]; clipIds: number[]; errors: never[] }) => void;
  const gatedImport = new Promise<{ sourceIds: number[]; clipIds: number[]; errors: never[] }>(res => { releaseImport = res; });
  const importAudio = vi.spyOn(b, 'importAudio').mockReturnValue(gatedImport);
  const openDto = await b.getState();
  const openBackend = vi.spyOn(b, 'projectOpen').mockResolvedValue({
    state: {
      ...openDto, revision: 9, canUndo: false, canRedo: false,
      project: { ...openDto.project, sources: [{ id: 4242, name: 'Replacement', color: '#112233', path: 'other/take.flac', dur: 1, sr: 44100, ch: 1, peakDb: -1 }] },
    },
    cancelled: false, warnings: [],
  });
  const creating = A.starterCreate('trap', 0);
  await wait(() => expect(importAudio).toHaveBeenCalled()); // parked on the gated import
  void A.projectOpen('other.synk');
  await new Promise(r => setTimeout(r, 25)); // the open's whole confirm path can run while the import parks
  expect(openBackend).not.toHaveBeenCalled(); // the open waits behind the import (mutating queue):
  // the engine's import commits onto whatever project is live when the decode finishes,
  // so it must have resolved before the open can reach it
  releaseImport({ sourceIds: [3010], clipIds: [], errors: [] });
  await wait(() => expect(S.revision).toBe(9)); // the open landed
  await creating; // dropped by the identity check/guard, or landed on its own (now replaced) project
  expect(S.project.sources.map(s => s.name)).toEqual(['Replacement']); // no starter samples on the opened project
  expect(S.canUndo).toBe(false); // and no sketch undo step there either
  expect(S.canRedo).toBe(false);
  expect(S.project.patterns).toEqual(openDto.project.patterns); // and no sketch patterns
});
