// The Piano roll's controller lanes against the MockBackend: the lane switch's CC button picks a lane (the Chop map's
// `label_ccN` names it), a stroke draws it, dragging a point moves it and a right-drag erases, each one undo step that
// writes the pattern's lane in the engine's project; the menu deletes the lane.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel, Id } from '../api/types';
import { patchCanvasRecording, recordingCtx, texts } from '../test/canvasRecorder';
import { drawCcLane } from './patternDraw';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let P: typeof import('../state/pattern');
let A: typeof import('../state/actions');
let UI: typeof import('../state/ui');
let PR: typeof import('./PianoRoll');
let chan: Id;

const $ = (sel: string) => document.querySelector<HTMLElement>(sel)!;
async function land() { for (let i = 0; i < 6; i++) { await nextTask(); settle(); } }
const lane = async (cc = 74) => {
  const p = (await mock.getState()).project, pid = store.S.project.patterns[0].id;
  return p.patterns.find(x => x.id === pid)?.cc?.find(l => l.ch === chan && l.cc === cc)?.points ?? null;
};

beforeAll(() => { patchCanvasRecording(); });

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  P = await import('../state/pattern');
  A = await import('../state/actions');
  UI = await import('../state/ui');
  PR = await import('./PianoRoll');
  await syncEngine(mock, store, edit);
  const r = await mock.importAudio({ paths: ['/samples/kick.wav'], step: false });
  await syncEngine(mock, store, edit);
  await land();
  P.addSampler(r.sourceIds[0]);
  await land();
  chan = P.channels().filter(c => c.kind === 'sample').at(-1)!.id;
  const sfz = `<control> label_cc74=Filter Cutoff\n<region> sample=src${r.sourceIds[0]} fil_type=lpf_2p cutoff=300 cutoff_oncc74=6000\n`;
  edit.commit([P.chanOp({ ...(P.chanById(chan) as Channel), chop: { params: { mode: 1 }, multi: { sfz } } } as Channel)], 'setup');
  await land();
  P.openRoll(chan);
  await land();
}, 30_000);

async function open() {
  render(() => <PR.PianoRoll z={10} />);
  await land();
  const cv = $('.lanecv canvas') as HTMLCanvasElement;
  cv.getBoundingClientRect = () => ({ left: 0, top: 0, width: 1000, height: 100, right: 1000, bottom: 100, x: 0, y: 0, toJSON: () => ({}) });
  return cv;
}

/** The lane switch's CC button, then the menu row named `label`. */
function pick(label: string) {
  fireEvent.click([...document.querySelectorAll<HTMLElement>('.laneswitch button')].find(b => b.classList.contains('cc'))!);
  const items = UI.U.menu?.items ?? [];
  const it = items.find(x => x.t === 'item' && x.label === label);
  expect(it, `menu row ${label}: ${items.map(x => ('label' in x ? x.label : x.t)).join(', ')}`).toBeTruthy();
  (it as { act: () => void }).act();
  UI.setU('menu', null);
}

const at = (x: number, y: number) => ({ clientX: x, clientY: y });

describe('Piano roll controller lanes', () => {
  it('draws the lane with its name and a handle per point; an empty lane says how to draw one', () => {
    const g = recordingCtx(), pts = [{ t: 0, v: 0 }, { t: 1, v: 1, shape: 'hold' as const }, { t: 2, v: 0.5 }];
    drawCcLane(g, 600, 100, { x0: 66, pps: 20, sx: 0, steps: 16, points: pts, muted: false, name: 'CC 74 · Filter Cutoff', hot: 1 });
    expect(texts(g)).toContain('CC 74 · Filter Cutoff');
    expect(g.calls.filter(([n]) => n === 'arc')).toHaveLength(3);
    const e = recordingCtx();
    drawCcLane(e, 600, 100, { x0: 66, pps: 20, sx: 0, steps: 16, points: [], muted: false, name: 'CC 1 · Mod wheel', hot: -1 });
    expect(texts(e)[0]).toMatch(/^CC 1 · Mod wheel: drag here/);
  });

  it('picks a lane named by the instrument, draws it, moves a point, erases, deletes — each one undo step', async () => {
    const cv = await open();
    pick('CC 74 · Filter Cutoff');
    await land();
    const btn = [...document.querySelectorAll<HTMLElement>('.laneswitch button')].find(b => b.classList.contains('cc'))!;
    expect(btn.getAttribute('aria-checked')).toBe('true');
    // a stroke left to right, low to high (Alt: off the grid)
    fireEvent.pointerDown(cv, { button: 0, altKey: true, ...at(200, 90) });
    fireEvent.pointerMove(window, { altKey: true, ...at(400, 50) });
    fireEvent.pointerMove(window, { altKey: true, ...at(600, 10) });
    fireEvent.pointerUp(window, {});
    await land();
    let pts = (await lane())!;
    expect(pts.length).toBeGreaterThanOrEqual(3);
    expect(pts[0].v).toBeLessThan(0.1);
    expect(pts.at(-1)!.v).toBeGreaterThan(0.9);
    expect(pts.map(p => p.t)).toEqual([...pts.map(p => p.t)].sort((a, b) => a - b));
    // drag the last point (drawn where the stroke ended) down
    fireEvent.pointerDown(cv, { button: 0, altKey: true, ...at(600, 10) });
    fireEvent.pointerMove(window, { altKey: true, ...at(600, 50) });
    fireEvent.pointerUp(window, {});
    await land();
    pts = (await lane())!;
    expect(pts.at(-1)!.v).toBeGreaterThan(0.4);
    expect(pts.at(-1)!.v).toBeLessThan(0.65);
    // one undo step per gesture: undo the move, then the stroke
    await A.undo();
    await land();
    expect((await lane())!.at(-1)!.v).toBeGreaterThan(0.9);
    await A.redo();
    await land();
    // a right-drag over the middle erases what it passes
    const n = (await lane())!.length;
    fireEvent.pointerDown(cv, { button: 2, ...at(300, 50) });
    fireEvent.pointerMove(window, at(500, 50));
    fireEvent.pointerUp(window, {});
    await land();
    expect((await lane())!.length).toBeLessThan(n);
    // the menu deletes the lane
    pick('Delete the CC 74 · Filter Cutoff lane');
    await land();
    expect(await lane()).toBeNull();
    await A.undo();
    await land();
    expect(await lane()).not.toBeNull();
  });

  it('offers every other CC, named by General MIDI where the instrument names none', async () => {
    await open();
    fireEvent.click([...document.querySelectorAll<HTMLElement>('.laneswitch button')].find(b => b.classList.contains('cc'))!);
    const items = UI.U.menu?.items ?? [];
    expect(items.some(x => x.t === 'item' && x.label === 'CC 1 · Mod wheel')).toBe(true);
    const other = items.find(x => x.t === 'sub') as { items: { label: string; items: { label: string }[] }[] };
    const all = other.items.flatMap(s => s.items.map(i => i.label));
    expect(all).toHaveLength(119); // 0..119 without the pedal
    expect(all).not.toContain('CC 64');
    UI.setU('menu', null);
  });
});
