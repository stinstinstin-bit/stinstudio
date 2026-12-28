// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

// A keyboard StinStudio has never heard of works without any setting up.
let mock: MockBackend;
let store: typeof import('./store'), edit: typeof import('./edit'), ui: typeof import('./ui');
let K: typeof import('./anyKeyboard'), M: typeof import('./midi'), N: typeof import('./notice'), C: typeof import('./controllers'), T: typeof import('./midiTransport');
let stops: (() => void)[] = [];
const dev = { id: 'x', name: 'Unknown Keys 49' };
const sync = async () => { settle(); await syncEngine(mock, store, edit); await nextTask(); settle(); };
const move = async (cc: number, value: number) => { mock.mockMidiMove(cc, value); await nextTask(); settle(); };

beforeEach(async () => {
  localStorage.clear();
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('./store'); edit = await import('./edit'); ui = await import('./ui');
  K = await import('./anyKeyboard'); M = await import('./midi'); N = await import('./notice'); C = await import('./controllers'); T = await import('./midiTransport');
  store.setS('catalog', await mock.fxCatalog());
  await mock.projectOpen(); await sync();
  ui.setU({ midiMaps: false, plugs: [] });
  const st = { ...(await mock.midiStatus()), connected: dev, selected: dev } as Awaited<ReturnType<MockBackend['midiStatus']>>;
  vi.spyOn(mock, 'midiStatus').mockResolvedValue(st);
  M.startMidi(); await M.selectMidiDevice(null).catch(() => {});
  vi.spyOn(mock, 'midiSelectDevice').mockResolvedValue(st); await M.selectMidiDevice(dev.id);
  stops = [K.startAnyKeyboard(), T.startMidiTransport()];
  await nextTask(); settle();
});
afterEach(async () => { stops.forEach(f => f()); vi.restoreAllMocks(); await sync(); });

describe('a keyboard with no setup', () => {
  it('its first knob moves the first control of the selected instrument, whatever number it sends, and keeps its place', async () => {
    const c = store.S.project.channels!.find(x => C.knobTargets(x).length)!;
    ui.setU('selCh', c.id); settle();
    const now = () => JSON.stringify(store.S.project.channels!.find(x => x.id === c.id)), before = now();
    for (const v of [1, 30, 64, 100, 126, 60]) await move(23, v); // picks up on the way
    await vi.waitFor(async () => { await sync(); expect(now()).not.toBe(before); }, { timeout: 3000 });
    expect(JSON.parse(localStorage.getItem('wave.anyKeyboard')!)[dev.name].at).toEqual([23]);
    await move(91, 50); await move(23, 61);
    expect(JSON.parse(localStorage.getItem('wave.anyKeyboard')!)[dev.name].at).toEqual([23, 91]);
  });
  it('the ninth is a fader of the mixer', async () => {
    for (let i = 0; i < 9; i++) await move(20 + i, 60);
    const m = store.S.project.inserts[1], before = m.vol;
    for (const v of [1, 126, 1, 126]) await move(28, v);
    await new Promise(r => setTimeout(r, 700)); // the move is one step in the history, closed when it rests
    await sync();
    expect(store.S.project.inserts[1].vol).not.toBe(before);
  });
  it('a button asks once what it should do, and then does it', async () => {
    const spy = vi.spyOn(mock, 'midiSetTransport').mockImplementation(async x => x);
    await move(41, 127); await move(41, 0);
    expect(N.notice()!.msg).toContain('button');
    N.notice()!.actions[1].act(); await nextTask();
    expect(spy.mock.calls[0][0].bindings.at(-1)).toMatchObject({ action: 'record', button: { kind: 'cc', number: 41 } });
    N.dismissNotice();
    await move(41, 127); await move(41, 0);
    expect(N.notice()).toBeNull();
  });
});

describe('what the knobs turn', () => {
  it('the main controls of Vertex when it plays, or of the effect whose window is in front', () => {
    const cat = store.S.catalog!, ch = { id: 5, name: 'Lead', kind: 'synth', synth: { preset: null, params: {}, vertex: { params: {}, preset: 0 } } } as never;
    const v = C.knobTargets(ch);
    expect(v).toHaveLength(8);
    expect(v.every(x => x.kind === 'face' && cat.vertex!.params.some(d => d.id === x.param))).toBe(true);
    const fx = store.S.project.inserts.flatMap(m => m.fx).find(f => (cat.types[f.type]?.params.length ?? 0) >= 4)!;
    ui.setU('plugs', [{ fxId: fx.id, x: 0, y: 0, w: 300, z: 5 }]); settle();
    expect(C.knobsNow().every(x => x.kind === 'fx' && x.fxId === fx.id)).toBe(true);
  });
});
