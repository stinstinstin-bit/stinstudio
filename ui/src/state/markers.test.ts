import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';

// Playlist time markers: where a new one lands (the playhead on the grid, else the start), the
// name and cap handling, the jumps, and looping a marker's section.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));
const noop = () => {};
beforeAll(() => {
  const doc = { addEventListener: noop, removeEventListener: noop };
  vi.stubGlobal('window', { addEventListener: noop, removeEventListener: noop, innerWidth: 1600, innerHeight: 900, setTimeout, document: doc });
  vi.stubGlobal('document', doc);
  vi.stubGlobal('requestAnimationFrame', (cb: () => void) => setTimeout(cb, 0));
});

let mock: MockBackend;
let store: typeof import('./store');
let ui: typeof import('./ui');
let edit: typeof import('./edit');
let M: typeof import('./markers');
let tele: typeof import('./telemetry');
const sync = () => syncEngine(mock, store, edit);
const markers = () => store.S.project.markers ?? [];

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {}, removeItem: () => {} });
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  edit = await import('./edit');
  store = await import('./store');
  ui = await import('./ui');
  tele = await import('./telemetry');
  M = await import('./markers');
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen();
  await sync();
});
afterEach(() => {
  mock.dispose(); // the backend's interval outlives resetModules otherwise
  tele.tele.frame.playing = false;
});

describe('songPosition', () => {
  it('while stopped it is the start position', () => {
    ui.setU('start', 7);
    expect(M.songPosition()).toBe(7);
  });

  it('while playing it is the playhead, snapped to the grid', () => {
    tele.tele.frame.playing = true;
    tele.tele.frame.beat = 5.4;
    ui.setU('snap', 0.25);
    expect(M.songPosition()).toBe(5.5);
  });
});

describe('addMarker', () => {
  it('clamps the beat into the song and names it after the ones already there', async () => {
    const TOTAL = (await import('../lib/clipOps')).TOTAL;
    const low = M.addMarker(-5, false)!;
    const high = M.addMarker(TOTAL + 10, false)!;
    await sync();
    expect(markers().find(m => m.id === low)!.at).toBe(0);
    expect(markers().find(m => m.id === high)!.at).toBe(TOTAL);
    expect(markers().find(m => m.id === low)!.name).toBe('Marker 1');
    expect(markers().find(m => m.id === high)!.name).toBe('Marker 2');
  });

  it('takes a colour, keeps it through a rename, and gives it back', async () => {
    const id = M.addMarker(4, false)!, of = () => markers().find(m => m.id === id)!;
    M.setMarkerColor(id, '#4f8ef7'); M.setMarkerName(id, 'Verse');
    await sync();
    expect(of()).toEqual({ id, at: 4, name: 'Verse', color: '#4f8ef7' });
    M.setMarkerColor(id, null);
    await sync();
    expect(of()).toEqual({ id, at: 4, name: 'Verse' });
    await expect(mock.applyOps([{ op: 'putMarker', marker: { id, at: 4, name: 'x', color: 'blue' } }])).rejects.toThrow(/colour/);
  });

  it('refuses the 257th marker and says so', async () => {
    const TOTAL = (await import('../lib/clipOps')).TOTAL;
    const ops = Array.from({ length: 256 }, (_, i) => ({ op: 'putMarker', marker: { id: i + 1, at: (i * 4) % TOTAL, name: 'M' + i } }) as const);
    await mock.applyOps(ops);
    await sync();
    expect(markers().length).toBe(256);

    expect(M.addMarker(4, false)).toBeNull();
    expect(ui.U.readout).toContain('256');
    expect(markers().length).toBe(256);
  });
});

describe('setMarkerName', () => {
  async function marker(): Promise<number> {
    const id = M.addMarker(8, false)!;
    await sync();
    return id;
  }

  it('trims the name', async () => {
    const id = await marker();
    M.setMarkerName(id, '  Chorus  ');
    await sync();
    expect(markers().find(m => m.id === id)!.name).toBe('Chorus');
  });

  it('cuts a too long name to the cap instead of failing the edit', async () => {
    const id = await marker();
    M.setMarkerName(id, 'x'.repeat(120));
    await sync();
    const name = markers().find(m => m.id === id)!.name;
    expect([...name].length).toBeLessThanOrEqual(80);
  });

  it('an unchanged name is not an edit', async () => {
    const id = await marker();
    const before = store.plain(markers().find(m => m.id === id)!);
    M.setMarkerName(id, 'Marker 1');
    await sync();
    expect(store.plain(markers().find(m => m.id === id)!)).toEqual(before);
  });
});

describe('deleteMarker and the jumps', () => {
  it('deleting says which marker went', async () => {
    const id = M.addMarker(8, false)!;
    await sync();
    M.deleteMarker(id);
    await sync();
    expect(markers().some(m => m.id === id)).toBe(false);
    expect(ui.U.readout).toContain('Marker 1');
  });

  it('jumping with no markers says there are none', async () => {
    await mock.projectNew(); // the empty project has no markers
    await sync();
    M.jump(1);
    expect(ui.U.readout).toContain('No markers');
    expect(ui.U.start).toBe(0);
  });

  it('jumpTo moves the playhead to the marker and says where it went', async () => {
    const id = M.addMarker(16, false)!;
    await sync();
    M.jumpTo(id);
    expect(ui.U.start).toBe(16);
    expect(ui.U.readout).toContain('Marker 1');
  });

  it('a jump with no marker in that direction says so and stays put', async () => {
    M.addMarker(16, false);
    await sync();
    ui.setU('start', 20);
    M.jump(1); // nothing after 20
    expect(ui.U.readout).toContain('No marker after');
    expect(ui.U.start).toBe(20);
  });
});

describe('loopSection', () => {
  it('loops from the marker to the next one and puts the playhead there', async () => {
    const a = M.addMarker(8, false)!;
    M.addMarker(24, false);
    await sync();

    M.loopSection(a);
    await sync();

    expect(store.S.project.loop).toEqual({ a: 8, b: 24 });
    expect(ui.U.start).toBe(8);
    expect(ui.U.readout).toContain('Looping Marker 1');
  });
});
