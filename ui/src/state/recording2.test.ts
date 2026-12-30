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

describe('punching in', () => {
  it('records from the playhead until it is stopped, then moves on to the end of the line', async () => {
    const { setU, U } = await import('./ui'), { recState } = await import('./telemetry'), R = await import('./redoLine'), i = await lead('Rage Lead');
    setU('start', 8);
    const spy = vi.spyOn(mock, 'redoSpot').mockImplementation(async () => {
      // two seconds of voice, then one of silence
      recState.nPeaks = 300; recState.peaks = new Float32Array(600).map((_, k) => (k < 400 ? 0.4 : 0.001));
    });
    const done = R.punchIn();
    await vi.waitFor(() => expect(spy).toHaveBeenCalled());
    const [track, a, b, before] = spy.mock.calls[0];
    expect([track, a]).toEqual([i, 8]);
    expect(b).toBeGreaterThan(1000);
    expect(before).toBeGreaterThanOrEqual(4);
    store.setS('project', 'sources', s => [...s, { ...s[0], id: 987654 }]);
    setU('playing', false);
    await done;
    const end = 8 + 2 * P().bpm / 60;
    expect(U.start).toBeGreaterThanOrEqual(end - 0.1);
    expect(U.start).toBeLessThan(end + 0.5);
    expect(N.notice()!.actions.map(x => x.label)).toEqual(['Next line', 'Redo it', 'Hear it', 'Undo']);
  });
  it('pressed again while a line is recorded, it ends that one and goes on with the next', async () => {
    const { setU, U } = await import('./ui'), { recState } = await import('./telemetry'), R = await import('./redoLine');
    await lead('Rage Lead'); setU('start', 8);
    const spy = vi.spyOn(mock, 'redoSpot').mockImplementation(async () => { recState.nPeaks = 200; recState.peaks = new Float32Array(400).fill(0.4); });
    vi.spyOn(mock, 'transportStop').mockImplementation(async () => { if (spy.mock.calls.length === 1) store.setS('project', 'sources', s => [...s, { ...s[0], id: 987655 }]); });
    void R.punchIn();
    await vi.waitFor(() => expect(U.playing).toBe(true));
    await R.punchIn();
    await vi.waitFor(() => expect(spy).toHaveBeenCalledTimes(2), 4000);
    expect(spy.mock.calls[1][1]).toBeGreaterThan(11); // where the first line ended
    await A.stop();
  });
});

describe('fit to my voice', () => {
  it('sets the armed vocal track, and every one made after it; without it they are as they come', async () => {
    const F = await import('./voiceFit'), W = await import('./voices'), fx = (i: number) => P().inserts.find(m => m.id === P().tracks[i].insert)!;
    for (const x of P().tracks.flatMap((t, i) => (t.arm ? [i] : []))) A.armTrack(x);
    await sync();
    const i = await lead('Rage Lead'), plainIn = fx(i).fx.find(f => f.type === 'fet')!.params.input;
    const fit = vi.spyOn(mock, 'fitVoice').mockResolvedValue({ peakDb: -9, voiceDb: -21, roomDb: -40, lowNote: 45, highNote: 58, lowCutHz: 82, compIn: 21.5, compOut: -7, deessThr: -14 });
    // The lead helper arms recording/monitoring; fitting must not interrupt that capture.
    await F.fitVoice(); expect(fit).not.toHaveBeenCalled();
    await mock.transportSet({rec:false,monitor:false}); await sync();
    await F.fitVoice(); await sync();
    const comp = () => fx(i).fx.find(f => f.type === 'fet')!.params, order = fx(i).fx.map(f => f.type);
    expect([comp().input, comp().output, fx(i).eq!.hp]).toEqual([21.5, -7, 82]);
    expect(order.slice(0, 2)).toEqual(['fet', 'deess']);
    expect(fx(i).fx.find(f => f.type === 'deess')!.params).toMatchObject({ thr: -14, look: 0 });
    expect(N.notice()!.msg).toContain('room is loud');
    await F.fitVoice(W.voice()!.name); await sync();
    expect([W.voices().length, fx(i).fx.filter(f => f.type === 'deess').length]).toEqual([1, 1]); // done again, not twice
    await K.stackVocal('double'); await sync();
    expect(fx(i + 1).fx.find(f => f.type === 'fet')!.params.input).toBe(21.5);
    W.useVoice(null);
    expect(V.chainOf('Rage Lead').find(f => f.type === 'fet')!.params.input).toBe(plainIn);
  });
});

describe('the engineer', () => {
  it('mixes the lead in one undo step and keeps its sound and its takes', async () => {
    const E = await import('./engineer'), i = await lead('Rage Lead'), ins = () => P().inserts.find(m => m.id === P().tracks[i].insert)!;
    const clips = JSON.stringify(P().clips), before = ins().fx.map(f => f.type);
    await E.engineer(); await sync();
    const t = ins().fx.map(f => f.type);
    expect(t).toContain('lyric'); expect(t).toContain('rider'); expect(t).not.toContain('tune');
    expect(JSON.stringify(P().clips)).toBe(clips);
    expect(N.notice()!.actions.map(a => a.label)).toEqual(['Hear it', 'Undo']);
    await A.undo(); await sync();
    expect(ins().fx.map(f => f.type)).toEqual(before);
  });
  it('without a vocal it says what to record first', async () => {
    const E = await import('./engineer'); store.setS('project', 'clips', []);
    await E.engineer();
    expect(N.notice()!.msg).toContain('lead');
  });
});
