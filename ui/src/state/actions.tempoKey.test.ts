import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { libPath } from '../lib/factory';
import { syncEngine } from '../test/engine';

// The tempo / key dialog's apply buttons: a detected BPM scales the audio clip it came from so it
// still covers the same seconds, and the detected key lands on the Pitch Correct instance (or all
// of them) it is meant for.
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
let A: typeof import('./actions');
const sync = () => syncEngine(mock, store, edit);

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {}, removeItem: () => {} });
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  edit = await import('./edit');
  store = await import('./store');
  ui = await import('./ui');
  A = await import('./actions');
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen();
  await sync();
});
afterEach(() => {
  mock.dispose(); // the backend's interval outlives resetModules otherwise
});

/** An imported audio clip placed at `start` (the sketch's tempo is 128). */
async function audioClip(start = 0): Promise<number> {
  const take = await mock.importAudio({ paths: [libPath('triangle.flac')], track: 0, beat: start });
  const p = (await mock.getState()).project;
  const clipId = p.clips.find(c => c.kind === 'audio' && c.ref === take.sourceIds[0])!.id;
  if (start !== 0) await mock.applyOps([{ op: 'putClips', clips: [{ ...p.clips.find(c => c.id === clipId)!, start, offset: 0 }] }]);
  store.replaceState(await mock.getState());
  return clipId;
}

describe('applyDetectedTempo', () => {
  it('sets the BPM and scales the audio clip\u2019s offset and length by the ratio', async () => {
    const clipId = await audioClip();
    const c = () => store.S.project.clips.find(x => x.id === clipId)!;
    expect(store.S.project.bpm).toBe(128);
    const before = { len: c().len, offset: c().offset };
    expect(before.len).toBeGreaterThan(0);

    A.applyDetectedTempo(64, clipId); // half the tempo: the same audio covers half the beats
    await sync();

    expect(store.S.project.bpm).toBe(64);
    expect(c().len).toBeCloseTo(before.len / 2, 6);
    expect(c().offset).toBeCloseTo(before.offset / 2, 6);
    expect(ui.U.readout).toContain('64');
  });

  it('applies a faster detected tempo and trims the clip at the song end', async () => {
    const TOTAL = (await import('../lib/clipOps')).TOTAL;
    const clipId = await audioClip(TOTAL - 8);
    const before = store.plain(store.S.project.clips.find(x => x.id === clipId)!);

    A.applyDetectedTempo(256, clipId);
    await sync();

    expect(store.S.project.bpm).toBe(256);
    expect(store.S.project.clips.find(x => x.id === clipId)).toMatchObject({ start: before.start, len: TOTAL - before.start });
  });

  it('a pattern clip only takes the BPM: it has no audio to rescale', async () => {
    const pat = store.S.project.clips.find(c => c.kind === 'pat')!;
    const before = store.plain(pat);

    A.applyDetectedTempo(96, pat.id);
    await sync();

    expect(store.S.project.bpm).toBe(96);
    expect(store.plain(store.S.project.clips.find(c => c.id === pat.id)!)).toEqual(before);
  });
});

describe('applyKeyToTune', () => {
  /** A Pitch Correct instance on insert `insIndex` (the sketch's tempo-independent default params). */
  async function tuneOn(insIndex: number): Promise<number> {
    const { newFx } = await import('../lib/presets');
    const cat = store.S.catalog!;
    const f = newFx(cat, 5000 + insIndex, 'tune', store.S.project.bpm);
    await mock.applyOps([{ op: 'putFx', insertId: store.S.project.inserts[insIndex].id, fx: f }]);
    await sync();
    return f.id;
  }
  const tuneParams = (fxId: number) => {
    for (const m of store.S.project.inserts) { const f = m.fx.find(x => x.id === fxId); if (f) return f.params; }
    return null;
  };

  it('applies the key to the one Pitch Correct it is meant for', async () => {
    const id = await tuneOn(1);
    A.applyKeyToTune(3, true, id);
    await sync();
    expect(tuneParams(id)).toMatchObject({ key: 3, scale: 2 });
    expect(ui.U.readout).toContain('D');
  });

  it('with "all", every Pitch Correct in the project gets the key', async () => {
    const a = await tuneOn(1), b = await tuneOn(2);
    A.applyKeyToTune(0, false, 'all');
    await sync();
    expect(tuneParams(a)).toMatchObject({ key: 0, scale: 1 });
    expect(tuneParams(b)).toMatchObject({ key: 0, scale: 1 });
    expect(ui.U.readout).toContain('2'); // "on 2 instances"
  });

  it('applies detected key to modern Lyric and migrated legacy without changing other modes', async () => {
    const { newFx } = await import('../lib/presets');
    const cat = store.S.catalog!, ins = store.S.project.inserts[1].id;
    const modern = newFx(cat, 6010, 'lyric', store.S.project.bpm);
    modern.params = { ...modern.params, mode: 0, 'tune.speed': 17, 'tune.amount': 72 };
    const migrated = newFx(cat, 6011, 'lyric', store.S.project.bpm);
    migrated.params = { ...migrated.params, mode: 6, legacy: 0 };
    const harmony = newFx(cat, 6012, 'lyric', store.S.project.bpm);
    harmony.params = { ...harmony.params, mode: 2 };
    await mock.applyOps([modern, migrated, harmony].map(f => ({ op: 'putFx' as const, insertId: ins, fx: f })));
    await sync();
    const beforeVoice = store.plain(tuneParams(harmony.id));
    A.applyKeyToTune(9, true, 'all');
    await sync();
    expect(tuneParams(modern.id)).toMatchObject({ 'tune.key': 10, 'tune.scale': 3, 'tune.speed': 17, 'tune.amount': 72 });
    expect(tuneParams(migrated.id)).toMatchObject({ 'ltune.key': 9, 'ltune.scale': 2 });
    expect(tuneParams(harmony.id)).toEqual(beforeVoice);
  });

  it('opens a modern native Lyric Tune from the graph correction action in the selected key', async () => {
    store.setS('catalog', await mock.fxCatalog());
    const ins = store.S.project.inserts[1].id;
    A.addPitchCorrect(ins, { key: 4, scale: 6 });
    await sync();
    const fx = store.S.project.inserts.find(m => m.id === ins)!.fx.find(f => f.type === 'lyric')!;
    expect(fx.params).toMatchObject({ mode: 0, 'tune.key': 5, 'tune.scale': 7 });
  });

  it('with no Pitch Correct in the project, nothing is committed and nothing is said', async () => {
    const said = ui.U.readout;
    A.applyKeyToTune(3, true);
    await sync();
    expect(ui.U.readout).toBe(said);
  });
});
