// @vitest-environment jsdom
// Controller setups: a switched-on controller's pads launch Session clips and show them, notes mode
// plays the song's key, faders and knobs pick up before they move anything, and the row in the MIDI
// mappings switches it all on and off.
import { cleanup, fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { ControllerInfo, ControllerInput, ControllerModel, Id } from '../api/types';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('./store');
let edit: typeof import('./edit');
let ui: typeof import('./ui');
let SV: typeof import('./session');
let C: typeof import('./controllers');
let stop: () => void;

const info = (model: ControllerModel, on = true): ControllerInfo => ({ id: model, name: 'My ' + model, model, keyboard: null, on, ready: on, error: null });
const sync = async () => { settle(); await syncEngine(mock, store, edit); await nextTask(); settle(); };
const plug = async (...list: ControllerInfo[]) => { mock.mockControllers(list); await nextTask(); settle(); };
const send = async (id: ControllerModel, input: ControllerInput) => { mock.mockControllerInput(id, input); settle(); await nextTask(); settle(); };
const frame = (id: ControllerModel) => mock.controllerFrames.get(id)!;

beforeEach(async () => {
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('./store'); edit = await import('./edit'); ui = await import('./ui');
  SV = await import('./session'); C = await import('./controllers');
  await mock.projectOpen();
  await syncEngine(mock, store, edit);
  ui.setU({ midiMaps: false });
  SV.noteSession([]);
  stop = C.startControllers();
  await nextTask();
});
afterEach(async () => { stop(); cleanup(); vi.restoreAllMocks(); mock.mockControllers([]); await sync(); });

/** One scene with a clip on track 0. */
async function clip(): Promise<{ scene: Id; clip: Id }> {
  const scene = store.allocId();
  await edit.commit([{ op: 'putScene', scene: { id: scene, name: 'A', color: '#e0a3da' } }], 'scene');
  await sync();
  const c = SV.slotClip(0, 'pat', store.S.project.patterns[0].id)!;
  await edit.commit([{ op: 'putSessionSlots', slots: [{ scene, clip: c }] }], 'slot');
  await sync();
  return { scene, clip: SV.slotAt(0, scene)!.clip.id };
}

describe('the grid', () => {
  it('launches clips, shows them waiting and playing, and stops the track on an empty pad', async () => {
    const s = await clip();
    const row = SV.scenes().findIndex(x => x.id === s.scene);
    await plug(info('launchpadX'));
    const at = row * 8;
    expect(frame('launchpadX').pads[at]).toBe('clip');
    expect(frame('launchpadX').scenes[row]).toBe(true);
    const launch = vi.spyOn(mock, 'sessionLaunch').mockResolvedValue();
    const halt = vi.spyOn(mock, 'sessionStop').mockResolvedValue();
    await send('launchpadX', { kind: 'pad', row, col: 0, vel: 100 });
    expect(launch).toHaveBeenCalledWith(s.clip);
    SV.noteSession([{ track: 0, clip: -1, queued: true, follows: true }]);
    settle();
    expect(frame('launchpadX').pads[at]).toBe('queued');
    SV.noteSession([{ track: 0, clip: s.clip, queued: false, follows: false }]);
    settle();
    expect(frame('launchpadX').pads[at]).toBe('playing');
    expect(frame('launchpadX').stops[0]).toBe(true);
    await send('launchpadX', { kind: 'pad', row: row + 1, col: 0, vel: 100 });
    expect(halt).toHaveBeenCalledWith(0);
    halt.mockClear();
    await send('launchpadX', { kind: 'pad', row: row + 1, col: 1, vel: 100 });
    expect(halt, 'nothing plays on that track').not.toHaveBeenCalled();
    const scene = vi.spyOn(mock, 'sessionLaunchScene').mockResolvedValue();
    await send('launchpadX', { kind: 'scene', index: row });
    expect(scene).toHaveBeenCalledWith(s.scene);
  });

  it('does nothing once the setup is off', async () => {
    await clip();
    await plug(info('launchpadX', false));
    expect(mock.controllerFrames.size).toBe(0);
  });
});

describe('notes mode', () => {
  it('plays the selected channel in the key, a fourth per row', async () => {
    const c = { root: 0, scale: 1 };
    expect(C.noteAt(7, 0, 3, c)).toEqual({ key: 48, root: true });
    expect(C.noteAt(7, 1, 3, c)).toEqual({ key: 50, root: false });
    expect(C.noteAt(6, 0, 3, c)).toEqual({ key: 53, root: false });
    expect(C.noteAt(7, 7, 3, c)).toEqual({ key: 60, root: true });
    expect(C.noteAt(0, 7, 7, c)).toBeNull();
    const ch = store.S.project.channels!.find(x => x.kind !== 'stinRack')!.id;
    ui.setU('selCh', ch);
    await plug(info('push2'));
    await send('push2', { kind: 'notes' });
    const before = frame('push2');
    expect(before.notesMode).toBe(true);
    expect(before.notes[56]!.ch).toBe(ch);
    expect(before.pads[56]).toBe('root');
    await send('push2', { kind: 'octave', by: 1 });
    expect(frame('push2').notes[56]!.key).toBe(before.notes[56]!.key + 12);
    await send('push2', { kind: 'session' });
    expect(frame('push2').notes[56]).toBeNull();
  });
});

describe('faders and knobs', () => {
  it('a fader moves nothing until it reaches the volume, then follows', async () => {
    await plug(info('apcMini2'));
    const vol = () => store.S.project.inserts[1].vol, was = vol();
    const fader = (value: number) => send('apcMini2', { kind: 'fader', index: 0, value });
    await fader(0);
    await new Promise(r => setTimeout(r, 60));
    expect(vol()).toBe(was);
    await fader(127);
    await vi.waitFor(() => expect(vol()).toBeGreaterThan(was));
    const up = vol();
    await fader(60);
    await vi.waitFor(() => expect(vol(), 'it has hold now').toBeLessThan(up));
    // two moves inside one frame: the second still counts
    const low = vol();
    mock.mockControllerInput('apcMini2', { kind: 'fader', index: 0, value: 90 });
    await fader(120);
    await vi.waitFor(() => expect(vol()).toBeGreaterThan(low));
    edit.endWheelGestures();
    await sync();
  });

  it('the knobs are a rack\'s eight macros or the instrument\'s own controls', () => {
    const synth = store.S.project.channels!.find(x => x.kind === 'synth') ?? { ...store.S.project.channels![0], id: 5, kind: 'synth' };
    expect(C.knobTargets(synth as never)).toHaveLength(8);
    expect(C.knobTargets({ id: 9, kind: 'stinRack' } as never)[7]).toEqual({ kind: 'stinMacro', owner: 9, index: 7 });
    expect(C.knobTargets(undefined)).toEqual([]);
  });

  it('a relative knob turns at once', async () => {
    await plug(info('push1'));
    const was = store.S.project.inserts[0].vol;
    await send('push1', { kind: 'turn', index: 8, by: -20 });
    await vi.waitFor(() => expect(store.S.project.inserts[0].vol).toBeLessThan(was));
    edit.endWheelGestures();
    await sync();
  });
});

it('the row in the MIDI mappings switches a setup on and off', async () => {
  await plug({ ...info('mpkMini3', false), keyboard: { id: 'mock-keys', name: 'Mock Keystation 61' } });
  const { ControllerSetups } = await import('../views/ControllerSetups');
  const r = render(() => <ControllerSetups />);
  await nextTask(); settle();
  const sw = () => r.container.querySelector<HTMLElement>('[role="switch"]')!;
  expect(sw().getAttribute('aria-checked')).toBe('false');
  fireEvent.click(sw());
  await vi.waitFor(() => { settle(); expect(sw().getAttribute('aria-checked')).toBe('true'); });
  expect(mock.controllerFrames.has('mpkMini3')).toBe(true);
  await vi.waitFor(async () => expect((await mock.midiStatus()).selected?.id, 'its keys play too').toBe('mock-keys'));
  fireEvent.click(sw());
  await vi.waitFor(() => { settle(); expect(sw().getAttribute('aria-checked')).toBe('false'); });
  mock.mockControllers([]);
  await nextTask(); settle();
  expect(sw()).toBeNull();
});
