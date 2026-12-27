import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { libPath } from '../lib/factory';
import { syncEngine } from '../test/engine';

// Recording: a dropped beat sets tempo and key, one line is recorded again, the mic level is checked.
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
let edit: typeof import('./edit');
let A: typeof import('./actions');
let ui: typeof import('./ui');
let R: typeof import('./redoLine');
let F: typeof import('./followBeat');
let N: typeof import('./notice');
const sync = () => syncEngine(mock, store, edit);

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: noop, removeItem: noop });
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  edit = await import('./edit'); store = await import('./store'); ui = await import('./ui');
  A = await import('./actions'); R = await import('./redoLine'); F = await import('./followBeat'); N = await import('./notice');
  store.setS('catalog', await mock.fxCatalog());
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen();
  await sync();
});
afterEach(() => { vi.restoreAllMocks(); mock.dispose(); });

async function clip(): Promise<number> {
  const r = await mock.importAudio({ paths: [libPath('triangle.flac')], track: 0, beat: 0 });
  store.replaceState(await mock.getState());
  return store.S.project.clips.find(c => c.kind === 'audio' && c.ref === r.sourceIds[0])!.id;
}

describe('a dropped beat', () => {
  const heard = { tempo: { bpm: 142.06, confidence: 0.8, candidates: [], firstBeat: 0 }, key: { root: 5, minor: true, confidence: 0.7, candidates: [], chroma: [], tuningCents: 0 } };
  const long = async () => { const id = await clip(), ref = store.S.project.clips.find(c => c.id === id)!.ref; store.setS('project', 'sources', s => s.id === ref, 'dur', 150); return id; };
  it('gives the song its tempo and key in one undo step, and keeps its length in seconds', async () => {
    const id = await long(), c = () => store.S.project.clips.find(x => x.id === id)!;
    const secs = c().len * 60 / store.S.project.bpm, bpm = store.S.project.bpm;
    store.setS('project', 'key', null);
    vi.spyOn(mock, 'musicAnalyze').mockResolvedValue(heard);
    await F.followBeat(id); await sync();
    expect(store.S.project.bpm).toBe(142);
    expect([store.S.project.key, store.S.project.scale]).toEqual([5, 2]);
    expect(c().len * 60 / 142).toBeCloseTo(secs, 3);
    expect(N.notice()!.msg).toContain('142 BPM');
    await A.undo(); await sync();
    expect(store.S.project.bpm).toBe(bpm);
  });
  it('changes nothing when it is not sure, or for a short loop', async () => {
    const id = await clip(), bpm = store.S.project.bpm, spy = vi.spyOn(mock, 'musicAnalyze').mockResolvedValue({ tempo: { ...heard.tempo, confidence: 0.1 }, key: null });
    await F.followBeat(id);
    expect(spy).not.toHaveBeenCalled();
    store.setS('project', 'sources', s => s.id === store.S.project.clips.find(c => c.id === id)!.ref, 'dur', 150);
    await F.followBeat(id);
    expect(store.S.project.bpm).toBe(bpm);
  });
  it('a song with anything in it is not blank', () => { expect(F.blankSong()).toBe(false); });
});

describe('the level check', () => {
  it('says the mic is too quiet, turns it up when asked, and leaves Record off', async () => {
    const { tele } = await import('./telemetry'), L = await import('./levelCheck');
    const gain = vi.spyOn(mock, 'micGain').mockResolvedValue(21);
    const iv = setInterval(() => { tele.frame.inLevel = 0.0316; }, 5);
    await L.checkLevel(); clearInterval(iv);
    expect(N.notice()!.msg).toContain('too quiet');
    expect(store.S.transport.rec).toBe(false);
    N.notice()!.actions[0].act();
    await vi.waitFor(() => expect(N.notice()!.msg).toContain('is changed'));
    expect(gain.mock.calls[0][0]).toBeCloseTo(21, 0);
  }, 12000);
});

describe('record a line again', () => {
  it('arms the track, records only the spot and gives Record back as it was', async () => {
    const spy = vi.spyOn(mock, 'redoSpot').mockResolvedValue();
    const done = R.redoPart({ track: 2, a: 8, b: 12 });
    await vi.waitFor(() => expect(spy).toHaveBeenCalled());
    const [track, a, b, lead] = spy.mock.calls[0];
    expect([track, a, b]).toEqual([2, 8, 12]);
    expect(lead).toBeGreaterThanOrEqual(4);
    expect(store.S.project.tracks.map(t => t.arm).indexOf(true)).toBe(2);
    expect(store.S.transport.rec).toBe(true);
    ui.setU('playing', false);
    await done;
    expect(store.S.transport.rec).toBe(false);
  });
  it('Record with a part of the armed track selected records that part; a beat is never recorded over by surprise', async () => {
    const spy = vi.spyOn(mock, 'redoSpot').mockRejectedValue(new Error('stop here'));
    const arm = store.S.project.tracks.findIndex(t => t.arm);
    if (arm < 0) { A.armTrack(1); await sync(); }
    const at = store.S.project.tracks.findIndex(t => t.arm), other = at === 0 ? 1 : 0;
    ui.setU('timeSel', { a: 4, b: 6, t0: other, t1: other });
    await A.toggleRec();
    expect(spy).not.toHaveBeenCalled();
    await A.toggleRec();
    ui.setU('timeSel', { a: 4, b: 6, t0: at, t1: at });
    await A.toggleRec();
    await vi.waitFor(() => expect(spy).toHaveBeenCalled());
  });
});
