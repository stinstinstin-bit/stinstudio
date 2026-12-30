import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Collision } from '../api/telemetry';
import type { Op } from '../api/types';

// Clash fixes, auto mix's one step and the equal-loudness compare, through the mock. What each listen
// hears is scripted here: the mock has no audio.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: vi.fn(async () => 'discard'), confirmRecover: async () => 'later' }));
const noop = () => {};
beforeAll(() => {
  const doc = { addEventListener: noop, removeEventListener: noop };
  vi.stubGlobal('window', { addEventListener: noop, removeEventListener: noop, innerWidth: 1600, innerHeight: 900, setTimeout, document: doc });
  vi.stubGlobal('document', doc);
  vi.stubGlobal('requestAnimationFrame', (f: () => void) => setTimeout(f, 0));
  vi.stubGlobal('cancelAnimationFrame', noop);
});

let mock: MockBackend;
let store: typeof import('./store');
let edit: typeof import('./edit');
let CL: typeof import('./clashes');
let CMP: typeof import('./compare');
let AM: typeof import('./autoMix');
let GN: typeof import('./guideNext');
let ui: typeof import('./ui');
let a = 0, b = 0;

/** What a listen hears for the pair, given how deep the fix on the masker ducks (0 = no fix). */
let overlap: (depth: number) => number;
const depth = () => store.S.project.inserts.find(m => m.id === a)!.fx.find(f => f.key === b)?.bands?.[0].dynamic?.range ?? 0;

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {}, removeItem: () => {} });
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  edit = await import('./edit'); store = await import('./store'); ui = await import('./ui');
  CL = await import('./clashes'); CMP = await import('./compare'); AM = await import('./autoMix'); GN = await import('./guideNext');
  store.setS('catalog', await mock.fxCatalog());
  await mock.on('state', edit.onStateEvent);
  await mock.projectNew(true);
  edit.acceptReply(await mock.getState());
  // two inserts that do not feed each other
  const { comparedPairs, keyedFrom } = await import('../lib/mixAssist');
  const p = store.S.project, of = (id: number) => p.inserts.find(m => m.id === id)!;
  [a, b] = comparedPairs(p).find(([x, y]) => !keyedFrom(of(x), y) && !keyedFrom(of(y), x))!;
  overlap = d => (d ? 0 : 0.9);
  const real = mock.mixAssist.bind(mock);
  vi.spyOn(mock, 'mixAssist').mockImplementation(async (cmd, args) => {
    if (cmd !== 'masking') return real(cmd, args);
    const o = overlap(depth());
    const c: Collision = { masker: a, protect: b, lo: 44, hi: 56, center: 50, overlap: o, keyDb: -12 };
    return { collisions: o ? [c] : [] };
  });
});
afterEach(() => { mock.dispose(); vi.restoreAllMocks(); });

const fxCount = () => store.S.project.inserts.find(m => m.id === a)!.fx.length;
/** The engine's state event has landed, as it has by the time a person clicks. */
const landed = async () => (await import('../test/engine')).syncEngine(mock, store, edit);
const undo = async () => { await landed(); await (await import('./actions')).undo(); };

it('finds, fixes all in one undo step, and the marker goes because the new listen no longer hears it', async () => {
  await CL.findClashes();
  const list = CL.clashes(), n = fxCount();
  expect(list.length).toBeGreaterThan(0);
  expect(GN.guideStep()?.id).toBe('fixAll');
  const listens = vi.mocked(mock.mixAssist).mock.calls.length;
  await CL.fixClashes(list);
  expect(vi.mocked(mock.mixAssist).mock.calls.length).toBeGreaterThan(listens);
  expect(fxCount()).toBe(n + 1);
  expect(CL.clashes()).toEqual([]);
  await landed();
  expect(CMP.compareSide('clash')).toBe('after');
  await undo();
  expect(fxCount()).toBe(n);
});

it('shows a single harsh sound in the list, its loudest reading once, and in the guide line when nothing clashes', async () => {
  overlap = () => 0;
  let db = 6;
  const scripted = vi.mocked(mock.mixAssist).getMockImplementation()!;
  vi.mocked(mock.mixAssist).mockImplementation(async (cmd, args) =>
    cmd === 'masking' ? { ...(await scripted(cmd, args)), spots: [{ insert: a, lo: 2200, hi: 4500, excessDb: ++db }, { insert: 999, lo: 200, hi: 400, excessDb: 12 }] } : scripted(cmd, args));
  await CL.findClashes();
  expect(CL.clashes()).toEqual([]);
  expect(CL.spots()).toEqual([{ insert: a, lo: 2200, hi: 4500, excessDb: db }]);
  expect(CL.spotText(CL.spots()[0])).toBe(`${CL.nameOf(a)} sounds harsh around 2.2–4.5 kHz`);
  const step = GN.guideStep()!;
  expect(step.id).toBe('spots');
  step.more!.run({ clientX: 0, clientY: 0 } as MouseEvent);
  const go = ui.U.menu!.items.find(i => i.t === 'item')!;
  expect(go.t === 'item' && go.label).toContain(CL.nameOf(a));
  if (go.t === 'item') go.act!();
  expect(ui.U.mixSel).toBe(a);
});

it('ducks deeper only while the clash is still there, and it is still one undo step', async () => {
  overlap = d => (d <= -9 ? 0 : 0.9);
  await CL.findClashes();
  const n = fxCount();
  await CL.fixClashes(CL.clashes());
  expect(depth()).toBe(-9);
  expect(fxCount()).toBe(n + 1);
  expect(CL.clashes()).toEqual([]);
  await undo();
  expect(fxCount()).toBe(n);
});

it('takes a fix that does not help out again and keeps the marker', async () => {
  overlap = () => 0.9;
  await CL.findClashes();
  const n = fxCount(), before = CL.clashes().length;
  await CL.fixClashes(CL.clashes());
  expect(fxCount()).toBe(n);
  expect(CL.clashes()).toHaveLength(before);
  expect(CMP.compareSide('clash')).toBeNull();
});

it('keeps a fix that helps but is not enough, with its marker', async () => {
  overlap = d => (d === -12 ? 0.3 : 0.9);
  await CL.findClashes();
  await CL.fixClashes(CL.clashes());
  expect(depth()).toBe(-12);
  expect(CL.clashes().length).toBeGreaterThan(0);
  expect(CL.clashes().some(CL.fixable)).toBe(false); // no second EQ on top: the list opens this one
});

it('an edit during the check is never undone, and no marker is dropped unchecked', async () => {
  await CL.findClashes();
  const marks = CL.clashes().length, scripted = vi.mocked(mock.mixAssist).getMockImplementation()!;
  let edited = false;
  vi.mocked(mock.mixAssist).mockImplementation(async (cmd, args) => {
    if (cmd === 'masking' && !edited) { edited = true; await edit.commit([{ op: 'setBpm', bpm: 77 }], 'Tempo'); }
    return scripted(cmd, args);
  });
  await CL.fixClashes(CL.clashes());
  expect(store.S.project.bpm).toBe(77);
  expect(CL.clashes()).toHaveLength(marks);
  await landed();
  expect(CL.clashesOld()).toBe(true);
});

it('Before / After turns the louder side down, never the setting, and an edit ends it', async () => {
  const lufs = [-9, -14]; // after, then before
  vi.spyOn(mock, 'compass').mockImplementation(async () => ({ loudness: { integrated: lufs.shift()! } }));
  const vol = vi.spyOn(mock, 'setProgramVolume');
  const { programVolume } = await import('./programVolume');
  await CL.findClashes();
  await CL.fixClashes(CL.clashes());
  const v = programVolume();
  await CMP.toggleCompare();
  expect(CMP.compareSide()).toBe('before');
  expect(vol).not.toHaveBeenCalled(); // the quieter side plays as it is
  await CMP.toggleCompare();
  expect(CMP.compareSide()).toBe('after');
  const [heard, save] = vol.mock.calls.at(-1)!;
  expect(60 * Math.log10(heard / v)).toBeCloseTo(-5);
  expect(save).toBe(false);
  expect(programVolume()).toBe(v);
  await edit.commit([{ op: 'setBpm', bpm: 78 }], 'Tempo');
  await landed();
  expect(CMP.compareSide()).toBeNull();
  expect(vol.mock.calls.at(-1)).toEqual([v, true]);
});

it('auto mix is one undo step, says what it did, and the amount scales it', async () => {
  const scripted = vi.mocked(mock.mixAssist).getMockImplementation()!;
  const vol0 = store.S.project.inserts.find(m => m.id === a)!.vol, masterFx = store.S.project.inserts[0].fx.length;
  vi.mocked(mock.mixAssist).mockImplementation(async (cmd, args) => {
    if (cmd !== 'auto_mix') return scripted(cmd, args);
    const insert = { ...store.plain(store.S.project.inserts.find(m => m.id === a)!), vol: vol0 / 2 };
    const r = await mock.applyOps([{ op: 'putInsert', insert } as Op], { label: 'Auto mix' });
    return { fixed: [], levelled: [{ name: insert.name, db: -18.1 }], lowCut: [], revision: r.revision };
  });
  await AM.autoMix();
  await landed();
  const m = AM.autoMixResult()!;
  expect(m).not.toBeNull();
  expect(AM.autoMixLines(m)).toHaveLength(2);
  const at = () => store.S.project.inserts.find(x => x.id === a)!.vol;
  expect(at()).toBeCloseTo(vol0 / 2);
  await AM.setAutoMixAmount(0.5);
  expect(at()).toBeCloseTo(vol0 / Math.SQRT2);
  expect(AM.autoMixResult()?.amount).toBe(0.5);
  await undo();
  expect(at()).toBe(vol0);
  expect(store.S.project.inserts[0].fx).toHaveLength(masterFx);
});

it('preserve mix makes a reviewable plan, never changes master or faders, and rejects stale plans', async()=>{
  const original=await mock.getState();
  const {newFx}=await import('../lib/presets');
  const eq=newFx(store.S.catalog!,original.project.nextId,'eq',original.project.bpm);
  eq.key=b; eq.bands=[{on:true,type:'peak',f:50,g:0,q:1,slope:12,place:'stereo',dynamic:{range:-2.6,thr:-20}}];
  const op:Op={op:'putFx',insertId:a,fx:eq};
  vi.mocked(mock.mixAssist).mockImplementation(async (cmd,args)=>{
    expect(cmd).toBe('auto_mix');expect(args).toEqual({mode:'preserve',preview:true});
    const now=await mock.getState();return {baseRevision:now.revision,projectAt:now.replacedAt,ops:[op],fixed:[{masker:'Pad',protect:'Lead',maxDb:2.6}],levelled:[],lowCut:[]};
  });
  const p=await AM.planPreserveMix();expect(p).not.toBeNull();expect((await mock.getState()).project).toEqual(original.project);
  expect(await AM.applyPreserveMix(p!)).toBe(true);
  const after=await mock.getState();expect(after.project.inserts[0]).toEqual(original.project.inserts[0]);
  expect(after.project.inserts.map(m=>m.vol)).toEqual(original.project.inserts.map(m=>m.vol));
  expect(after.project.clips).toEqual(original.project.clips);
  expect(AM.autoMixResult()).not.toBeNull();await undo();
  expect((await mock.getState()).project.inserts).toEqual(original.project.inserts);
  const stale=await AM.planPreserveMix();expect(stale).not.toBeNull();
  await edit.commit([{op:'setBpm',bpm:111}],'Producer edit');await landed();
  const edited=await mock.getState();expect(await AM.applyPreserveMix(stale!)).toBe(false);expect((await mock.getState()).project).toEqual(edited.project);
});

it('the guide goes from an empty song to placing the beat, and can be skipped and hidden', async () => {
  edit.acceptReply(await mock.projectNew(false));
  expect(GN.guideStep()?.id).toBe('beat');
  const ch = store.S.project.channels![0].id, pt = store.S.project.patterns[0];
  await edit.commit([{ op: 'putPattern', pattern: { ...store.plain(pt), notes: [{ ch, step: 0, len: 1, v: 0.8, trig: true, pan: 0, fine: 0, slide: false, muted: false }] } }], 'test');
  await landed();
  const step = GN.guideStep()!;
  expect(step.id).toBe('place');
  step.act!.run({} as MouseEvent);
  await landed();
  expect(store.S.project.clips).toHaveLength(1);
  const next = GN.guideStep()!;
  expect(next.id).not.toBe('place');
  GN.skipStep(next.id);
  expect(GN.guideStep()?.id).not.toBe(next.id);
  GN.hideGuide();
  expect(GN.guideStep()).toBeNull();
  expect(ui.U.readout).toMatch(/Settings/);
});
