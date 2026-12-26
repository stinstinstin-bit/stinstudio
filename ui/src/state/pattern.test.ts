import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';

// Pattern windows that follow a pattern switch, sampler channels made from project audio, and the
// second Stop, against the mock backend (which behaves like the engine).
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));
beforeAll(() => {
  const noop = () => {};
  vi.stubGlobal('window', { addEventListener: noop, removeEventListener: noop, innerWidth: 1600, innerHeight: 900, setTimeout });
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: noop, removeItem: noop });
  vi.stubGlobal('document', { querySelector: () => null, activeElement: null });
  vi.stubGlobal('requestAnimationFrame', (f: () => void) => setTimeout(f, 0));
});

let mock: MockBackend;
let P: typeof import('./pattern');
let A: typeof import('./actions');
let store: typeof import('./store');
let ui: typeof import('./ui');
let edit: typeof import('./edit');
let prefs: typeof import('./prefs');
const sync = () => syncEngine(mock, store, edit);

beforeEach(async () => {
  vi.resetModules();
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  edit = await import('./edit');
  P = await import('./pattern');
  A = await import('./actions');
  store = await import('./store');
  ui = await import('./ui');
  prefs = await import('./prefs');
  await sync();
  ui.setU({ rackWin: null, rollWin: null, mixView: false });
});

describe('switching patterns shows them', () => {
  it('opens the closed Channel Rack on the pattern switched to', () => {
    expect(store.S.project.patterns.length).toBeGreaterThan(1);
    P.stepPattern(1);
    expect(ui.U.rackWin).not.toBeNull();
    expect(ui.U.pat).toBe(store.S.project.patterns[1].id);
  });
  it('numpad pick and F4 open it too', () => {
    P.pickPatternNum(2);
    expect(ui.U.rackWin).not.toBeNull();
    P.closeRack();
    P.nextEmptyPattern();
    expect(ui.U.rackWin).not.toBeNull();
  });
  it('leaves an open Piano roll alone: it already shows the current pattern', () => {
    ui.setU('rollWin', { x: 0, y: 0, w: 800, h: 400, z: 2 });
    P.stepPattern(1);
    expect(ui.U.rackWin).toBeNull();
  });
  it('does not pull the Mix view back to the arrange layout', () => {
    ui.setU('mixView', true);
    P.stepPattern(1);
    expect(ui.U.rackWin).toBeNull();
    expect(ui.U.mixView).toBe(true);
  });
  it('a pick that does not exist opens nothing', () => {
    P.pickPatternNum(9);
    expect(ui.U.rackWin).toBeNull();
  });
});

describe('double-click on a pattern clip (the Piano roll setting)', () => {
  const last = () => store.S.project.patterns[store.S.project.patterns.length - 1];
  /** A pattern at the end of the list with a note on each of `chs` (a fresh one when the last has notes). */
  const patWithNotes = async (chs: number[]) => {
    P.setCurPattern(last().id, true);
    if (last().notes.length) { P.newPattern(); await sync(); }
    edit.commit([P.putNotes(last(), chs.map(ch => ({ ch, step: 0, len: 1 })))], 'test');
    await sync();
    return last().id;
  };
  /** A fresh pattern with no notes (a fresh one when the last has notes). */
  const blankPat = async () => {
    P.setCurPattern(last().id, true);
    if (last().notes.length) { P.newPattern(); await sync(); }
    return last().id;
  };
  it('default off: even a one-channel pattern opens the Channel Rack', async () => {
    expect(prefs.prefs().dblPatternRoll).toBe(false);
    const id = await patWithNotes([P.channels()[0].id]);
    P.openPattern(id);
    expect(ui.U.rackWin).not.toBeNull();
    expect(ui.U.rollWin).toBeNull();
  });
  it('on: a one-channel pattern opens the Piano roll on that channel', async () => {
    prefs.setPref('dblPatternRoll', true);
    const ch = P.channels()[0].id;
    const id = await patWithNotes([ch]);
    P.openPattern(id, true);
    expect(ui.U.rollWin).not.toBeNull();
    expect(ui.U.rackWin).toBeNull();
    expect(ui.U.pat).toBe(id);
    expect(ui.U.selCh).toBe(ch);
  });
  it('on: a plain openPattern (a Browser click, the pattern panel) still opens the Channel Rack', async () => {
    prefs.setPref('dblPatternRoll', true);
    const id = await patWithNotes([P.channels()[0].id]);
    P.openPattern(id); // no `dbl`: the Browser click / pattern-panel Open path
    expect(ui.U.rackWin).not.toBeNull();
    expect(ui.U.rollWin).toBeNull();
  });
  it('on: a pattern on several channels still opens the Channel Rack', async () => {
    prefs.setPref('dblPatternRoll', true);
    const [a, b] = P.channels();
    const id = await patWithNotes([a.id, b.id]);
    P.openPattern(id);
    expect(ui.U.rackWin).not.toBeNull();
    expect(ui.U.rollWin).toBeNull();
  });
  it('on: an empty pattern still opens the Channel Rack', async () => {
    prefs.setPref('dblPatternRoll', true);
    const id = await blankPat();
    P.openPattern(id);
    expect(ui.U.rackWin).not.toBeNull();
    expect(ui.U.rollWin).toBeNull();
  });
});

describe('the wheel over the pattern selector (FL)', () => {
  const ids = () => store.S.project.patterns.map(p => p.id);
  const last = () => store.S.project.patterns[store.S.project.patterns.length - 1];
  it('steps without wrapping, and past the last pattern opens a new blank one', async () => {
    const before = ids();
    P.setCurPattern(before[0], true);
    P.scrollPattern(-1);
    expect(ui.U.pat).toBe(before[0]); // no wrap to the last one
    P.setCurPattern(before[before.length - 1], true);
    if (!last().notes.length) edit.commit([P.putNotes(last(), [{ ch: P.channels()[0].id, step: 0, len: 1 }])], 'test');
    await sync();
    P.scrollPattern(1);
    await sync();
    expect(store.S.project.patterns.length).toBe(before.length + 1);
    expect(ui.U.pat).toBe(last().id);
    // already on the blank one: the wheel adds no second blank pattern
    P.scrollPattern(1);
    await sync();
    expect(store.S.project.patterns.length).toBe(before.length + 1);
  });
  it('drops the untouched blank pattern when wheeling back off it, keeps one with notes', async () => {
    const n0 = ids().length;
    P.setCurPattern(ids()[n0 - 1], true);
    if (!last().notes.length) edit.commit([P.putNotes(last(), [{ ch: P.channels()[0].id, step: 0, len: 1 }])], 'test');
    await sync();
    P.scrollPattern(1); await sync();
    P.scrollPattern(-1); await sync();
    expect(store.S.project.patterns.length).toBe(n0);
    P.scrollPattern(1); await sync();
    const blank = last();
    edit.commit([P.putNotes(blank, [{ ch: P.channels()[0].id, step: 4, len: 1 }])], 'test'); await sync();
    P.scrollPattern(-1); await sync();
    expect(store.S.project.patterns.some(p => p.id === blank.id)).toBe(true);
  });
});

describe('sampler channels from project audio', () => {
  it('adds a sampler of a source at a rack position', async () => {
    const src = store.S.project.sources[0];
    const before = P.channels().length;
    P.addSampler(src.id, undefined, 0);
    await sync();
    expect(P.channels().length).toBe(before + 1);
    const c = P.channels()[0];
    expect(c.kind).toBe('sample');
    expect(c.kind === 'sample' && c.source).toBe(src.id);
  });
  it('replaces the sample of a sampler channel, keeping its settings', async () => {
    const [a, b] = store.S.project.sources;
    P.addSampler(a.id);
    await sync();
    const ch = P.channels()[P.channels().length - 1];
    const was = store.plain(ch); // `ch` is the live store item: it changes with the replace
    if (was.kind !== 'sample') throw new Error('kind');
    P.replaceWithSource(ch, b.id);
    await sync();
    const now = P.chanById(ch.id)!;
    expect(now.kind === 'sample' && now.source).toBe(b.id);
    expect(now.name).toBe(b.name);
    if (now.kind !== 'sample') throw new Error('kind');
    expect(now.sampler).toEqual(was.sampler);
  });
  it('makes another instrument a sampler of the source', async () => {
    const src = store.S.project.sources[0];
    P.addKeys(); // an instrument that is not a sampler
    await sync();
    const other = store.plain(P.channels().find(c => c.kind === 'keys')!);
    P.replaceWithSource(other, src.id);
    await sync();
    const now = P.chanById(other.id)!;
    expect(now.kind).toBe('sample');
    expect(now.insert).toBe(other.insert);
  });
});

describe('Browser middle-click loads into the open sampler (FL)', () => {
  const sampler = async (root = 48) => {
    const src = store.S.project.sources[0];
    P.addSampler(src.id, root);
    await sync();
    return P.channels()[P.channels().length - 1];
  };
  const openOn = (id: number) => ui.setU('editor', { kind: 'channel', id, x: 0, y: 0, w: 620, z: 1 });

  it('replaces the open sampler\'s sample, keeping its root key and settings, as one undo step', async () => {
    const ch = await sampler(48);
    const b = store.S.project.sources[1];
    const was = store.plain(ch);
    if (was.kind !== 'sample') throw new Error('kind');
    openOn(ch.id);
    expect(await P.loadIntoSampler({ source: b.id })).toBe(true);
    await sync();
    const now = P.chanById(ch.id)!;
    if (now.kind !== 'sample') throw new Error('kind');
    expect(now.source).toBe(b.id);
    expect(now.root).toBe(48);
    expect(now.sampler).toEqual(was.sampler);
    expect({ vol: now.vol, pan: now.pan, insert: now.insert, color: now.color }).toEqual({ vol: was.vol, pan: was.pan, insert: was.insert, color: was.color });
    await A.undo(); await sync();
    const back = P.chanById(ch.id)!;
    expect(back.kind === 'sample' && back.source).toBe(was.source);
  });
  it('a library file keeps the sampler\'s root key, not the file\'s own', async () => {
    const ch = await sampler(48);
    openOn(ch.id);
    const n = P.channels().length;
    const loading = P.loadIntoSampler({ file: { path: 'C:/samples/Kick 2.wav', name: 'Kick 2.wav', root: 62 } });
    await new Promise(r => setTimeout(r, 60)); // the import answers, then its state reaches the store
    await sync();
    expect(await loading).toBe(true);
    await sync();
    const now = P.chanById(ch.id)!;
    expect(now.kind === 'sample' && now.root).toBe(48);
    expect(now.name).toBe('Kick 2');
    expect(P.channels().length).toBe(n);
  });
  it('without a sampler window, loads into the selected sampler channel (FL: send to selected channel)', async () => {
    const ch = await sampler(48);
    ui.setU('editor', null);
    P.selectChannel(ch.id);
    const n = P.channels().length;
    expect(P.samplerTarget()).toMatchObject({ via: 'selected', ch: { id: ch.id } });
    const b = store.S.project.sources[1];
    expect(await P.loadIntoSampler({ source: b.id })).toBe(true);
    await sync();
    const now = P.chanById(ch.id)!;
    expect(now.kind === 'sample' && [now.source, now.root]).toEqual([b.id, 48]);
    expect(P.channels().length).toBe(n);
  });
  it('an open sampler window wins over the selected sampler channel', async () => {
    const a = await sampler();
    const b = await sampler(); // selected (the newest channel)
    expect(P.selChan()?.id).toBe(b.id);
    openOn(a.id);
    expect(P.samplerTarget()).toMatchObject({ via: 'window', ch: { id: a.id } });
    const src = store.S.project.sources[1].id;
    expect(await P.loadIntoSampler({ source: src })).toBe(true);
    await sync();
    expect(P.chanById(a.id)!.kind === 'sample' && (P.chanById(a.id) as { source: number }).source).toBe(src);
    expect(store.plain(P.chanById(b.id))).toEqual(store.plain(b));
  });
  it('a selected channel that is not a sampler, or several selected: nothing changes and the status line says why', async () => {
    const ch = await sampler();
    ui.setU('editor', null);
    P.addKeys(); await sync(); // selects the Keys channel
    const keys = P.channels().find(c => c.kind === 'keys')!;
    const before = store.plain(store.S.project.channels);
    ui.setU('readout', 'idle');
    expect(await P.loadIntoSampler({ source: store.S.project.sources[1].id })).toBe(false);
    expect(await P.loadIntoSampler({ file: { path: 'C:/x/Snare.wav' } })).toBe(false);
    await sync();
    expect(store.plain(store.S.project.channels)).toEqual(before);
    expect(ui.U.readout).toContain(keys.name);
    // two channels selected: no guess which one
    P.selectChannel(ch.id); P.selectChannelRange(keys.id);
    expect(P.samplerTarget().ch).toBeNull();
    ui.setU('readout', 'idle');
    expect(await P.loadIntoSampler({ source: store.S.project.sources[1].id })).toBe(false);
    expect(ui.U.readout).not.toBe('idle');
    await sync();
    expect(store.plain(store.S.project.channels)).toEqual(before);
  });
  it('only a showing sampler window counts as the open sampler', async () => {
    const ch = await sampler();
    // the sample editor of an audio clip is not a sampler
    ui.setU('editor', { kind: 'clip', id: store.S.project.clips[0]?.id ?? 1, x: 0, y: 0, w: 620, z: 1 });
    expect(P.openSampler()).toBeNull();
    // nor is a channel window of another instrument, or one tucked behind the workspace
    P.addKeys(); await sync();
    openOn(P.channels().find(c => c.kind === 'keys')!.id);
    expect(P.openSampler()).toBeNull();
    openOn(ch.id);
    expect(P.openSampler()?.id).toBe(ch.id);
    ui.setU({ plugsHidden: true, tuckZ: 5 });
    expect(P.openSampler()).toBeNull();
  });
  it('auditioning leaves no trail: a sample it imported goes when the next one replaces it (same undo step)', async () => {
    const ch = await sampler();
    openOn(ch.id);
    const load = async (path: string) => {
      const p = P.loadIntoSampler({ file: { path } });
      await new Promise(r => setTimeout(r, 60)); await sync();
      expect(await p).toBe(true); await sync();
      const c = P.chanById(ch.id)!;
      return c.kind === 'sample' ? c.source : -1;
    };
    const n0 = store.S.project.sources.length;
    const a = await load('C:/x/Kick A.wav');
    expect(store.S.project.sources.length).toBe(n0 + 1);
    const b = await load('C:/x/Kick B.wav');
    // A went with the swap; the starter sample the channel had before (not auditioned) stays
    expect(store.S.project.sources.map(s => s.id)).not.toContain(a);
    expect(store.S.project.sources.map(s => s.id)).toContain(b);
    expect(store.S.project.sources.length).toBe(n0 + 1);
    await A.undo(); await sync();
    // one Ctrl+Z: the channel plays A again, and A is back
    const back = P.chanById(ch.id)!;
    expect(back.kind === 'sample' && back.source).toBe(a);
    expect(store.S.project.sources.map(s => s.id)).toContain(a);
  });
  it('forgets the auditions of the previous project (ids are per project)', async () => {
    const ch = await sampler();
    openOn(ch.id);
    const p = P.loadIntoSampler({ file: { path: 'C:/x/Kick A.wav' } });
    await new Promise(r => setTimeout(r, 60)); await sync(); await p; await sync();
    const c = P.chanById(ch.id)!;
    const a = c.kind === 'sample' ? c.source : -1;
    // what a project switch does: the id `a` may name an unrelated sample there
    P.forgetAuditioned();
    const q = P.loadIntoSampler({ file: { path: 'C:/x/Kick B.wav' } });
    await new Promise(r => setTimeout(r, 60)); await sync(); expect(await q).toBe(true); await sync();
    expect(store.S.project.sources.map(s => s.id)).toContain(a);
  });
  it('keeps an auditioned sample that something else now plays', async () => {
    const ch = await sampler();
    openOn(ch.id);
    const p = P.loadIntoSampler({ file: { path: 'C:/x/Kick A.wav' } });
    await new Promise(r => setTimeout(r, 60)); await sync(); await p; await sync();
    const c = P.chanById(ch.id)!;
    const a = c.kind === 'sample' ? c.source : -1;
    P.addSampler(a); await sync(); // a second channel plays it too
    expect(P.sourceInUse(store.S.project, a)).toBe(true);
    expect(await P.loadIntoSampler({ source: store.S.project.sources[1].id })).toBe(true);
    await sync();
    expect(store.S.project.sources.map(s => s.id)).toContain(a);
  });
  it('ignores MIDI files', async () => {
    const ch = await sampler();
    openOn(ch.id);
    expect(await P.loadIntoSampler({ file: { path: 'C:/x/Groove.mid' } })).toBe(false);
  });
  it('quick clicks in a row: the last one wins', async () => {
    const ch = await sampler();
    openOn(ch.id);
    const a = P.loadIntoSampler({ file: { path: 'C:/x/Kick A.wav' } });
    const b = P.loadIntoSampler({ source: store.S.project.sources[1].id });
    expect(await b).toBe(true);
    expect(await a).toBe(false);
    await sync();
    const now = P.chanById(ch.id)!;
    expect(now.kind === 'sample' && now.source).toBe(store.S.project.sources[1].id);
  });
});

describe('StinStudio Instruments instruments', () => {
  const keysChan = () => P.channels().find(c => c.kind === 'keys') as Extract<ReturnType<typeof P.channels>[number], { kind: 'keys' }>;
  it('switches the instrument, renames a channel still named after it and drops the old articulation', async () => {
    P.addKeys();
    await sync();
    const id = keysChan().id;
    P.setKeysInstrument(id, 'strings');
    await sync();
    expect(keysChan().name).toBe('String Section');
    P.setKeysArticulation(id, 26);
    await sync();
    expect(keysChan().keys).toMatchObject({ instrument: 'strings', articulation: 26 });
    P.setKeysInstrument(id, 'harp');
    await sync();
    expect(keysChan().name).toBe('Concert Harp');
    expect(keysChan().keys.articulation).toBeUndefined();
    expect(keysChan().keys.release).toBeUndefined();
  });
  it('keeps a name the user gave and ignores an unknown instrument', async () => {
    P.addKeys();
    await sync();
    const c = keysChan();
    edit.commit([P.chanOp(store.plain(c), { name: 'Lead keys' })], 'rename');
    await sync();
    P.setKeysInstrument(c.id, 'wurlitzer');
    await sync();
    expect(keysChan().name).toBe('Lead keys');
    P.setKeysInstrument(c.id, 'kazoo');
    await sync();
    expect(keysChan().keys.instrument).toBe('wurlitzer');
  });
  it('lists the catalog with what is installed', async () => {
    const st = await mock.keysStatus();
    expect(st.instruments.map(i => i.id)).toContain('grand-piano');
    expect(st.instruments.find(i => i.id === 'grand-piano')).toMatchObject({ bundled: true, installed: true });
    expect(st.instruments.find(i => i.id === 'strings')?.articulations.map(a => a.name)).toEqual(['Sustain', 'Tremolo', 'Pizzicato', 'Spiccato']);
  });
});

describe('the second Stop', () => {
  it('cuts the tails only when nothing was playing', async () => {
    const silence = vi.spyOn(mock, 'transportSilence');
    await A.stop();
    expect(silence).toHaveBeenCalledTimes(1);
    await mock.transportPlay(0);
    ui.setU('playing', true);
    await A.stop();
    expect(silence).toHaveBeenCalledTimes(1);
  });
  it('ends a running preview', async () => {
    const src = store.S.project.sources[0];
    ui.setU('previewPath', 'src:' + src.id);
    await mock.previewSource(src.id);
    await A.silence();
    expect(ui.U.previewPath).toBeNull();
  });
});

describe('double-click shows the insert in the mixer', () => {
  it('selects the insert and expands a collapsed mixer', async () => {
    const mv = await import('./mixView');
    const m = store.S.project.inserts[store.S.project.inserts.length - 1];
    ui.setU({ mixMin: true, mixSel: 0 });
    mv.showInsert(m.id);
    expect(ui.U.mixSel).toBe(m.id);
    expect(ui.U.fxSel).toBe(m.fx[0]?.id ?? null);
    expect(ui.U.mixMin).toBe(false);
    const n = mv.revealed()!.n;
    mv.showInsert(m.id);
    expect(mv.revealed()!.n).toBe(n + 1);
  });
  it('ignores an insert that is gone', async () => {
    const mv = await import('./mixView');
    ui.setU({ mixMin: true, mixSel: 0 });
    mv.showInsert(987654);
    mv.showInsert(null);
    expect(ui.U.mixSel).toBe(0);
    expect(ui.U.mixMin).toBe(true);
  });
});

describe('Channel Rack step spacing', () => {
  it('widens the gaps between step buttons, not the buttons, and sizes the rack to match', async () => {
    const prefs = await import('./prefs');
    const at = (s: 'normal' | 'roomy' | 'wide') => { prefs.setPref('rackSpacing', s); return { cw: P.stepW(), pad: P.stepPad(), w: P.rackWidthFor(16, 0) }; };
    const n = at('normal'), r = at('roomy'), w = at('wide');
    for (const g of [n, r, w]) expect(g.cw - 2 * g.pad).toBe(16);
    expect([n.pad, r.pad, w.pad]).toEqual([2, 4, 6]);
    expect(n.w).toBeLessThan(r.w);
    expect(r.w).toBeLessThan(w.w);
    prefs.setPref('rackSpacing', 'normal');
    expect(P.stepW()).toBe(n.cw);
  });
});

describe('bar removal against channel loops', () => {
  it('refuses while a loop would stick out of the shorter pattern, drops the bar once it fits', async () => {
    const ch = P.channels()[0].id;
    const looped = () => store.S.project.patterns[0];
    P.addBar(looped()); // two bars: there is a bar to remove
    await sync();
    const steps = Math.round(looped().len * 4);
    // a loop reaching into the last bar: "− bar" would cut it, so the pattern is untouched
    edit.commit([P.putChannelLoop(looped(), ch, steps - 3)], 'loop');
    await sync();
    expect(looped().channelLoops?.[String(ch)]).toBe(steps - 3);
    P.removeBar(looped());
    await sync();
    expect(looped().len * 4).toBe(steps);
    expect(looped().channelLoops?.[String(ch)]).toBe(steps - 3);
    // shrunk into what stays, the bar drops and the loop survives it
    edit.commit([P.putChannelLoop(looped(), ch, 3)], 'loop');
    await sync();
    P.removeBar(looped());
    await sync();
    expect(looped().len * 4).toBe(steps - 16);
    expect(looped().channelLoops?.[String(ch)]).toBe(3);
  });
});

describe('inserting a lane', () => {
  it('moves the open takes with the lanes that shift down', () => {
    const s1 = store.S.project.tracks[1].id;
    const n = store.S.project.tracks.length;
    ui.setU('takesOpen', { [s1]: true });
    A.insertTrack(1);
    const ids = store.S.project.tracks.map(t => t.id);
    expect(store.S.project.tracks.length).toBe(n + 1);
    expect(ui.U.takesOpen[ids[2]]).toBe(true); // lane 1's takes followed it to slot 2
    expect(ui.U.takesOpen[ids[1]]).toBeUndefined(); // the fresh lane has none
  });
  it('appending one keeps every lane key where it is', () => {
    const lanes = store.S.project.tracks, last = lanes[lanes.length - 1].id, n = lanes.length;
    ui.setU('takesOpen', { [last]: true });
    A.addTrack();
    const ids = store.S.project.tracks.map(t => t.id);
    expect(store.S.project.tracks.length).toBe(n + 1);
    expect(ui.U.takesOpen[last]).toBe(true);
    expect(ui.U.takesOpen[ids[ids.length - 1]]).toBeUndefined(); // the appended lane has none
  });
});

describe('channel lights (FL): click = on / off, solo = only this one plays', () => {
  const lit = () => store.S.project.channels!.map(c => P.chanAudible(c, store.S.project.channels!));
  const ch = (i: number) => store.S.project.channels![i];
  const engineMutes = async () => (await mock.getState()).project.channels!.map(c => !!c.mute);

  it('solo turns every other light off; solo again turns them all back on, in one undo step each', async () => {
    const n = store.S.project.channels!.length;
    expect(n).toBeGreaterThan(2);
    expect(lit().every(Boolean)).toBe(true);
    P.toggleChanSolo(ch(1));
    expect(lit()).toEqual(Array.from({ length: n }, (_, i) => i === 1));
    await sync();
    expect(await engineMutes()).toEqual(Array(n).fill(false));
    expect((await mock.getState()).project.channels!.map(c => c.solo)).toEqual(Array.from({ length: n }, (_, i) => i === 1));
    P.toggleChanSolo(ch(1));
    expect(lit().every(Boolean)).toBe(true);
    await sync();
    expect(await engineMutes()).toEqual(Array(n).fill(false));
    // undo takes back the un-solo as a whole: one light again
    await A.undo(); await sync();
    expect(lit()).toEqual(Array.from({ length: n }, (_, i) => i === 1));
  });

  it('keeps a manually muted hi-hat muted after soloing and unsoloing the kick', async () => {
    P.toggleChanMute(ch(2));
    P.toggleChanSolo(ch(0));
    P.toggleChanSolo(ch(0));
    await sync();
    expect((await engineMutes()).filter(Boolean)).toHaveLength(1);
    expect(ch(2).mute).toBe(true);
    expect(ch(0).solo).toBe(false);
  });

  it('two channels: solo one, click the other on; soloing a channel that is not alone solos it', async () => {
    P.toggleChanSolo(ch(0));
    P.toggleChanMute(ch(2));
    expect(lit().filter(Boolean).length).toBe(2);
    expect(lit()[0] && lit()[2]).toBe(true);
    // not alone any more: a solo makes it the only one again (not "all back on")
    P.toggleChanSolo(ch(0));
    expect(lit().filter(Boolean).length).toBe(1);
    expect(lit()[0]).toBe(true);
    await sync();
  });

  it('a channel can join a solo loaded from a saved project', async () => {
    const all = store.S.project.channels!;
    await mock.applyOps(all.map((c, i) => ({ op: 'putChannel' as const, channel: { ...JSON.parse(JSON.stringify(c)), solo: i === 0, mute: false } })));
    await sync();
    expect(lit()).toEqual(all.map((_, i) => i === 0));
    P.toggleChanMute(ch(1));
    await sync();
    const after = (await mock.getState()).project.channels!;
    expect(after.every(c => !c.mute)).toBe(true);
    expect(after.map(c => c.solo)).toEqual(all.map((_, i) => i === 0 || i === 1));
  });
});

describe('the "route new channels to a free mixer insert" setting', () => {
  const insOf = (id: number) => store.S.project.inserts.find(m => m.id === id)!;
  /** A spare pristine insert (the demo routes a track into every one it ships with). */
  const spare = (name = 'Insert 9') => {
    edit.commit([{ op: 'putInsert', insert: { id: 950, name, color: '#8b93a1', vol: 0.7937, pan: 0, width: 1, muted: false, solo: false, fx: [] } }], 'test');
    return 950;
  };
  it('off (the default): a sampler stays unrouted, as before', async () => {
    expect(prefs.prefs().routeFreeInsert).toBe(false);
    P.addSampler(store.S.project.sources[0].id);
    await sync();
    expect(P.channels()[P.channels().length - 1].insert ?? null).toBeNull();
    expect(store.S.project.inserts.length).toBe(9);
  });
  it('on: a sampler takes a free insert, renamed and coloured after it', async () => {
    prefs.setPref('routeFreeInsert', true);
    const free = spare();
    P.addSampler(store.S.project.sources[0].id);
    await sync();
    const c = P.channels()[P.channels().length - 1];
    expect(c.insert).toBe(free);
    expect(insOf(free).name).toBe(c.name);
    expect(insOf(free).color).toBe(c.color);
  });
  it('on: a Keys channel skips the user\'s renamed insert and makes a new one', async () => {
    prefs.setPref('routeFreeInsert', true);
    spare('Vox bus');
    P.addKeys();
    await sync();
    const c = P.channels()[P.channels().length - 1];
    expect(c.insert).toBeGreaterThan(950);
    expect(insOf(c.insert!).name).toBe(c.name);
  });
  it('on: several dropped files land on their own inserts and one undo takes it all back', async () => {
    prefs.setPref('routeFreeInsert', true);
    const files = store.S.project.sources.slice(0, 3).map(s => ({ path: s.path }));
    const nChan = store.S.project.channels!.length, nIns = store.S.project.inserts.length;
    const made = await P.addSamplerFiles(files);
    await sync();
    expect(made).toBe(3);
    const chans = store.S.project.channels!.slice(-3);
    const ids = chans.map(c => c.insert!);
    expect(new Set(ids).size).toBe(3);
    chans.forEach((c, k) => expect(insOf(ids[k]).name).toBe(c.name));
    await A.undo();
    await sync();
    expect(store.S.project.channels!.length).toBe(nChan);
    expect(store.S.project.inserts.length).toBe(nIns);
  });
});
