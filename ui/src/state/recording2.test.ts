import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';

// Recording 2: doubles and ad-libs under the lead, the best parts of several takes, the singer's own mix.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));
const noop = () => {};
beforeAll(() => {
  const doc = { addEventListener: noop, removeEventListener: noop };
  vi.stubGlobal('window', { addEventListener: noop, removeEventListener: noop, innerWidth: 1600, innerHeight: 900, setTimeout, document: doc });
  vi.stubGlobal('document', doc);
  vi.stubGlobal('requestAnimationFrame', (cb: () => void) => setTimeout(cb, 0));
});
let mock: MockBackend;
let store: typeof import('./store'), edit: typeof import('./edit'), A: typeof import('./actions'), V: typeof import('./vocalRec');
let K: typeof import('./stackVocal'), B: typeof import('./bestParts'), N: typeof import('./notice');
const sync = () => syncEngine(mock, store, edit);
const saved = new Map<string, string>();
beforeEach(async () => {
  vi.resetModules(); saved.clear();
  vi.stubGlobal('localStorage', { getItem: (k: string) => saved.get(k) ?? null, setItem: (k: string, v: string) => void saved.set(k, v), removeItem: (k: string) => void saved.delete(k) });
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  edit = await import('./edit'); store = await import('./store'); A = await import('./actions'); V = await import('./vocalRec');
  K = await import('./stackVocal'); B = await import('./bestParts'); N = await import('./notice');
  store.setS('catalog', await mock.fxCatalog());
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen(); await sync();
});
afterEach(() => { vi.restoreAllMocks(); mock.dispose(); });
const P = () => store.S.project;
const armed = () => P().tracks.findIndex(t => t.arm);

/** A lead with `sound`, recorded. */
async function lead(sound: Parameters<typeof V.recordVocals>[0]) {
  await V.recordVocals(sound); await sync();
  const i = armed();
  await mock.importAudio({ paths: ['Vocal take 1.wav'], track: i, beat: 0 });
  store.replaceState(await mock.getState());
  return i;
}

describe('Double and Ad-lib', () => {
  it('a double goes right under the lead, tight, quieter and to the side; the next one to the other side', async () => {
    const i = await lead('Rage Lead'), name = P().tracks[i].name, below = P().tracks[i + 1]?.name, n = P().tracks.length;
    const clips = P().clips.map(c => [c.id, P().tracks[c.track].name]);
    await K.stackVocal('double'); await sync();
    expect(P().tracks).toHaveLength(n + 1);
    expect(P().tracks[i].name).toBe(name);
    const d = P().tracks[i + 1], ins = P().inserts.find(m => m.id === d.insert)!, own = P().inserts.find(m => m.id === P().tracks[i].insert)!;
    expect([d.name, d.arm, P().tracks.filter(t => t.arm).length]).toEqual(['Double', true, 1]);
    expect(P().tracks[i + 2]?.name).toBe(below);
    expect(P().clips.map(c => [c.id, P().tracks[c.track].name])).toEqual(clips); // every clip stays on its track
    expect(ins.vol).toBeLessThan(own.vol);
    expect(ins.pan).toBeLessThan(0);
    expect(ins.fx.some(f => f.type === 'lyric')).toBe(true);
    expect(store.S.transport.rec).toBe(true);
    await K.stackVocal('double'); await sync();
    const d2 = P().tracks[i + 2];
    expect([d2.name, P().inserts.find(m => m.id === d2.insert)!.pan > 0]).toEqual(['Double 2', true]);
  });
  it('one undo takes a double away', async () => {
    await lead('Rage Lead'); const before = P().tracks.map(t => t.name);
    await K.stackVocal('double'); await sync(); await A.undo(); await sync();
    expect(P().tracks.map(t => t.name)).toEqual(before);
  });
  it('without a lead it says what to do first, and changes nothing', async () => {
    const n = P().tracks.length;
    store.setS('project', 'clips', []);
    await K.stackVocal('adlib');
    expect(P().tracks).toHaveLength(n);
    expect(N.notice()!.msg).toContain('lead');
  });
});

describe('the best parts', () => {
  it('puts the suggested take in line by line, in one undo step', async () => {
    const i = await lead(null);
    await mock.transportSet({ rec: true }); await mock.redoSpot(i, 0, 4, 0); await mock.transportStop(); await sync();
    const clip = P().clips.find(c => c.track === i)!;
    if (clip.kind !== 'comp') { // the stand-in recorded nothing in this short time: make the takes by hand
      const src = clip.ref;
      await mock.applyOps([{ op: 'putComp', comp: { id: 9001, name: 'C', takes: [{ id: 9002, name: 'Take 1', ref: src, start: 0, len: 16, offset: 0 }, { id: 9003, name: 'Take 2', ref: src, start: 0, len: 16, offset: 0 }], regions: [{ take: 9003, from: 0, to: 16 }], xfade: 0.01 } },
        { op: 'putClips', clips: [{ ...store.plain(clip), kind: 'comp', ref: 9001, offset: 0, len: 16 }] }]);
      store.replaceState(await mock.getState());
    }
    const comp = () => P().comps!.find(c => c.id === P().clips.find(x => x.track === i)!.ref)!, [a, b] = comp().takes.map(t => t.id), was = JSON.stringify(comp().regions);
    vi.spyOn(mock, 'rateTakes').mockResolvedValue([{ from: 0, to: 6, best: a, scores: [] }, { from: 6, to: 16, best: b, scores: [] }]);
    await B.pickBest(comp().id); await sync();
    expect(comp().regions.map(r => [r.take, r.from, r.to])).toEqual([[a, 0, 6], [b, 6, 16]]);
    await A.undo(); await sync();
    expect(JSON.stringify(comp().regions)).toBe(was);
  });
});

describe('the singer\u2019s mix', () => {
  it('goes to the engine and comes back at the next start', async () => {
    const spy = vi.spyOn(mock, 'transportSet');
    await A.setBalance(0.4);
    expect(spy).toHaveBeenCalledWith({ balance: 0.4 });
    spy.mockClear(); await A.restoreRecFilter();
    expect(spy).toHaveBeenCalledWith({ balance: 0.4 });
  });
});

it('the words: the line of this bar and the next two, headers and empty lines left out', async () => {
  const { wordsAt } = await import('../views/RecordStrip');
  const page = { id: 1, startBar: 5, text: '[Verse]\nfirst line\n\nthird line\n[Hook]\nhook line\nlast' };
  expect(wordsAt([page], 5)).toEqual(['first line', 'third line', 'hook line']);
  expect(wordsAt([page], 6)).toEqual(['', 'third line', 'hook line']);
  expect(wordsAt([page], 4)).toBeNull();
  expect(wordsAt([page], 40)).toBeNull();
});
