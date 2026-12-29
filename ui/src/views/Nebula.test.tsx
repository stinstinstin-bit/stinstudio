// Nebula: browsing auditions the exact patch on the selected channel's notes and changes nothing
// (no edit, no undo step); the keyboard drives the list; a channel with no notes falls back to one
// note with its reason; Esc stops before it closes; Add channel and Replace are one undo step each,
// Replace keeps the channel's identity, mix and routing, and asks before orphaning automation.
import { fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel } from '../api/types';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');
let neb: typeof import('../state/nebula');
let actions: typeof import('../state/actions');

beforeEach(async () => {
  localStorage.clear();
  Element.prototype.scrollIntoView ??= function () { /* jsdom has no scrolling */ };
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  neb = await import('../state/nebula');
  actions = await import('../state/actions');
  store.setS('catalog', await mock.fxCatalog());
  await mock.projectNew(true);
  await syncEngine(mock, store, edit);
  const { Nebula } = await import('./Nebula');
  render(() => <Nebula />);
});
afterEach(async () => { neb.closeNebula(); neb.setNebQuery(''); neb.setNebRole(null); neb.setNebSource('all'); neb.setNebMode('pattern'); settle(); await breathe(); });

const breathe = async (n = 4) => { for (let i = 0; i < n; i++) { await nextTask(); settle(); } };
const until = async (f: () => boolean) => { for (let i = 0; i < 300 && !f(); i++) { await new Promise(r => setTimeout(r, 5)); settle(); } expect(f()).toBe(true); };
const q = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector<T>(s);
const sel = (id: string) => `[data-neb-row="${id.replace(/["\\]/g, '\\$&')}"]`;
const rows = () => [...document.querySelectorAll<HTMLElement>('[data-neb-row]')].map(e => e.dataset.nebRow!);
/** A melodic channel of the demo with notes in a pattern, selected and that pattern open. */
function melodic(): { c: Channel; pat: number } {
  for (const p of store.S.project.patterns) {
    for (const c of store.S.project.channels ?? []) {
      if (c.kind !== 'sample' && p.notes.some(n => n.ch === c.id && !n.muted)) return { c, pat: p.id };
    }
  }
  throw new Error('the demo has no melodic channel with notes');
}
const open = async (replace?: number) => { await neb.openNebula(replace); await until(() => !!neb.NEB.data); await breathe(); };
const played = () => mock.soundAuditionPlaying;

describe('Nebula', () => {
  it('auditions the exact patch on the selected channel\'s notes, read-only', async () => {
    const { c, pat } = melodic();
    ui.setU({ selCh: c.id, pat });
    const rev = store.S.revision, canUndo = store.S.canUndo;
    await open();
    expect(neb.NEB.target).toBe(c.id);
    fireEvent.click(q('[data-neb-row="keys/grand-piano"]') ?? q(`[data-neb-row="${rows()[0]}"]`)!);
    await until(() => neb.NEB.status.kind === 'playing');
    const a = played()!.args;
    expect(a.channel).toBe(c.id);
    expect(a.pattern).toBe(pat);
    expect(a.mode).toBe('pattern');
    expect(a.candidate.kind).toBe('keys');
    expect(played()!.result.fallback).toBeNull();
    expect(q('[data-neb-status]')!.textContent).toContain(c.name);
    // browsing never edits: same revision, nothing new to undo
    await syncEngine(mock, store, edit);
    expect(store.S.revision).toBe(rev);
    expect(store.S.canUndo).toBe(canUndo);
  });

  it('finds a real individual kick, auditions without editing, and adds a sampler', async () => {
    await open();
    const rev = store.S.revision, n = store.S.project.channels!.length;
    neb.setNebQuery('kick'); await breathe();
    const h = neb.results().hits.find(h => h.s.file && /kick/i.test(h.s.name))!;
    expect(h.s.file!.path).toMatch(/^lib:/);
    neb.selectSound(h.s.id);
    await until(() => neb.NEB.status.kind === 'samplePlaying');
    expect(store.S.revision).toBe(rev);
    expect(q('[data-neb-mode="pattern"]')).toBeNull();
    const real = mock.importAudio.bind(mock);
    mock.importAudio = async a => {
      const result = await real(a);
      // This isolated view test mirrors the source event which the native app receives.
      store.replaceState(await mock.getState());
      return result;
    };
    try { await neb.addSelected(); await syncEngine(mock, store, edit); }
    finally { mock.importAudio = real; }
    expect(store.S.project.channels!.length).toBe(n + 1);
    const c = store.S.project.channels!.find(c => c.id === ui.U.selCh)!;
    expect(c.kind).toBe('sample');
    expect(c.kind === 'sample' && store.S.project.sources.find(s => s.id === c.source)?.path).toBe(h.s.file!.path);
    expect(c.root).toBe(h.s.file!.root);
  });

  it('indexes an approved folder sample once, and replacement retains notes and mix', async () => {
    const { c, pat } = melodic();
    ui.setU({ selCh: c.id, pat });
    await open(c.id);
    neb.setNebQuery('kick hard'); await until(() => !neb.NEB.libraryLoading);
    const h = neb.results().hits.find(h => h.s.file && /Kick Hard/i.test(h.s.name))!;
    expect(h.s.file).toBeTruthy();
    expect(neb.results().hits.filter(x => x.s.file?.path === h.s.file!.path)).toHaveLength(1);
    const before = store.rawOf(store.S.project.channels!.find(x => x.id === c.id)!);
    const notes = store.rawOf(store.S.project.patterns.find(p => p.id === pat)!.notes.filter(n => n.ch === c.id));
    neb.selectSound(h.s.id);
    await until(() => neb.NEB.status.kind === 'samplePlaying');
    const real = mock.importAudio.bind(mock);
    mock.importAudio = async a => { const v = await real(a); store.replaceState(await mock.getState()); return v; };
    try { await neb.replaceSelected(true); await syncEngine(mock, store, edit); }
    finally { mock.importAudio = real; }
    const after = store.S.project.channels!.find(x => x.id === c.id)!;
    expect(after.kind).toBe('sample');
    expect({ id: after.id, vol: after.vol, pan: after.pan, insert: after.insert, color: after.color }).toEqual({ id: before.id, vol: before.vol, pan: before.pan, insert: before.insert, color: before.color });
    expect(store.rawOf(store.S.project.patterns.find(p => p.id === pat)!.notes.filter(n => n.ch === c.id))).toEqual(notes);
  });

  it('stops an in-flight sample before a later instrument audition', async () => {
    await open();
    neb.setNebQuery('kick'); await breathe();
    const h = neb.results().hits.find(h => h.s.file)!;
    const real = mock.previewFile.bind(mock);
    mock.previewFile = async p => { await new Promise(r => setTimeout(r, 35)); return real(p); };
    try {
      neb.selectSound(h.s.id);
      await nextTask();
      neb.selectSound('keys/grand-piano');
      await until(() => neb.NEB.status.kind === 'playing');
      expect(played()?.args.candidate.kind).toBe('keys');
      neb.stopAudition(); await breathe();
      expect(played()).toBeNull();
    } finally { mock.previewFile = real; }
  });

  it('finds the specifically named Solo Violin and reports unavailable recordings', async () => {
    await open();
    neb.setNebQuery('violin'); await breathe();
    const h = neb.results().hits.find(h => h.s.id === 'keys/solo-violin');
    expect(h).toBeTruthy();
    expect(neb.results().hits[0].s.name.toLowerCase()).toContain('violin');
    for (const alias of ['skrzypce', 'Violine', 'скрипка']) { neb.setNebQuery(alias); expect(neb.results().hits[0].s.id).toBe('keys/solo-violin'); }
    neb.setNebQuery('violin');
    const real = mock.keysStatus.bind(mock);
    mock.keysStatus = async () => {
      const r = await real();
      return { instruments: r.instruments.map(i => i.id === 'solo-violin' ? { ...i, installed: false } : i) };
    };
    try {
      neb.closeNebula(); await open(); await breathe();
      neb.selectSound('keys/solo-violin'); await breathe();
      expect(neb.NEB.status.kind).toBe('error');
      expect((q('[data-neb-add]') as HTMLButtonElement).disabled).toBe(true);
      expect(q('[data-neb-download]')).not.toBeNull();
      const install = mock.libraryInstall.bind(mock);
      let calls = 0;
      mock.libraryInstall = async () => { calls++; mock.keysStatus = async () => ({ instruments: (await real()).instruments.map(i => i.id === 'solo-violin' ? { ...i, installed: true } : i) }); };
      try {
        expect(calls).toBe(0);
        await neb.downloadSelectedInstrument();
        await breathe();
        expect(calls).toBe(1);
        expect((q('[data-neb-add]') as HTMLButtonElement).disabled).toBe(false);
      } finally { mock.libraryInstall = install; }
    } finally { mock.keysStatus = real; }
  });

  it('selects a Vertex preset with its actual parameters and adds the same patch', async () => {
    await open();
    const cat = store.S.catalog!.vertex!;
    expect(cat.presets.length).toBeGreaterThan(1);
    neb.setNebSource('vertex');
    const p = cat.presets[1], id = 'vertex/' + encodeURIComponent(p.name);
    neb.setNebQuery(p.name); await breathe();
    expect(rows()).toContain(id);
    neb.selectSound(id);
    await until(() => neb.NEB.status.kind === 'playing');
    const heard = played()!.args.candidate;
    expect(heard.kind === 'synth' && heard.synth.vertex?.preset).toBe(1);
    await neb.addSelected(); await syncEngine(mock, store, edit);
    const added = store.S.project.channels!.find(c => c.id === ui.U.selCh)!;
    expect(added.kind === 'synth' && added.synth.vertex).toEqual(heard.kind === 'synth' && heard.synth.vertex);
  });

  it('arrow keys move through the list and the last one heard wins', async () => {
    const { c, pat } = melodic();
    ui.setU({ selCh: c.id, pat });
    await open();
    const input = q<HTMLInputElement>('[data-neb-q]')!;
    for (let i = 0; i < 4; i++) fireEvent.keyDown(input, { key: 'ArrowDown' });
    await breathe();
    expect(neb.NEB.sel).toBe(rows()[3]);
    await until(() => neb.NEB.status.kind === 'playing');
    expect(neb.NEB.status.kind === 'playing' && neb.NEB.status.id).toBe(rows()[3]);
    expect(q(sel(rows()[3]))!.getAttribute('aria-selected')).toBe('true');
    fireEvent.keyDown(input, { key: 'ArrowUp' });
    await until(() => neb.NEB.status.kind === 'playing' && neb.NEB.status.id === rows()[2]);
  });

  it('a channel without notes plays one note and says why; Note mode is one note', async () => {
    ui.setU({ selCh: null });
    await open();
    expect(neb.NEB.target).toBeNull();
    fireEvent.click(q(sel(rows()[0]))!);
    await until(() => neb.NEB.status.kind === 'playing');
    expect(played()!.result).toMatchObject({ mode: 'note', fallback: 'noChannel' });
    expect(q('[data-neb-status]')!.textContent).toMatch(/one note/i);
    expect((q('[data-neb-replace]') as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(q('[data-neb-mode="note"]')!);
    await until(() => played()?.args.mode === 'note' && played()!.result.fallback === null);
  });

  it('Esc stops the audition first, then closes; nothing pending starts after a stop', async () => {
    await open();
    fireEvent.click(q(sel(rows()[1]))!);
    await until(() => neb.NEB.status.kind === 'playing');
    const dlg = q('[data-nebula]')!;
    fireEvent.keyDown(dlg, { key: 'Escape' });
    await breathe();
    expect(neb.NEB.status.kind).toBe('idle');
    expect(played()).toBeNull();
    expect(neb.NEB.open).toBe(true);
    // a keyboard step still waiting is dropped by the stop
    neb.selectSound(rows()[2], true, true);
    neb.stopAudition();
    await new Promise(r => setTimeout(r, 200)); settle();
    expect(played()).toBeNull();
    // a request sent but not yet started by the engine (its worker still queued) never plays after Stop
    const real = mock.soundAudition.bind(mock);
    mock.soundAudition = async a => { await new Promise(r => setTimeout(r, 30)); return real(a); };
    try {
      void neb.audition(rows()[3]);
      await nextTask();
      neb.stopAudition();
      await new Promise(r => setTimeout(r, 120)); settle();
      expect(played()).toBeNull();
      expect(neb.NEB.status.kind).toBe('idle');
    } finally { mock.soundAudition = real; }
    fireEvent.keyDown(dlg, { key: 'Escape' });
    await breathe();
    expect(neb.NEB.open).toBe(false);
  });

  it('gives the focus back to the control the menu was opened from', async () => {
    const plus = document.createElement('button');
    document.body.append(plus);
    try {
      await neb.openNebula(undefined, plus);
      await until(() => !!neb.NEB.data); await breathe();
      expect(document.activeElement).not.toBe(plus);
      fireEvent.keyDown(q('[data-nebula]')!, { key: 'Escape' });
      await breathe();
      expect(neb.NEB.open).toBe(false);
      expect(document.activeElement).toBe(plus);
    } finally { plus.remove(); }
  });

  it('browses without stopping playback; instrument preview requires an explicit choice', async () => {
    await actions.play();
    await breathe();
    expect(ui.U.playing).toBe(true);
    const before = store.rawOf(store.S.project);
    await open();
    expect(ui.U.playing).toBe(true);
    neb.setNebQuery('grand piano'); await breathe();
    neb.selectSound('keys/grand-piano'); await breathe();
    expect(ui.U.playing).toBe(true);
    expect(neb.NEB.status.kind).toBe('idle');
    expect(played()).toBeNull();
    await neb.previewSelected(); await until(() => neb.NEB.status.kind === 'playing');
    expect(ui.U.playing).toBe(false);
    expect(store.rawOf(store.S.project)).toEqual(before);
  });

  it('never starts a preview, stops, or replaces a sound during an active take', async () => {
    await open();
    store.setTransport({ rec:true, playing:true }); ui.setU({playing:true});
    const before=store.rawOf(store.S.project);
    neb.setNebQuery('kick'); await breathe();
    const h=neb.results().hits.find(h=>h.s.file)!;
    neb.selectSound(h.s.id); await breathe();
    expect(neb.NEB.status.kind).toBe('idle');
    await neb.previewSelected(); await neb.addSelected(); await neb.replaceSelected(); await breathe();
    expect(ui.U.playing).toBe(true); expect(store.rawOf(store.S.project)).toEqual(before);
    store.setTransport({rec:false,playing:false}); ui.setU({playing:false});
  });

  it('Add channel adds the exact patch heard, routed, as one undo step', async () => {
    await open();
    const n = store.S.project.channels?.length ?? 0;
    neb.setNebQuery('grand piano'); await breathe();
    const id = rows().find(r => r === 'keys/grand-piano')!;
    fireEvent.click(q(`[data-neb-row="${id}"]`)!);
    await until(() => neb.NEB.status.kind === 'playing');
    const heard = played()!.args.candidate;
    fireEvent.click(q('[data-neb-add]')!);
    await breathe();
    await syncEngine(mock, store, edit);
    const chans = store.S.project.channels!;
    expect(chans.length).toBe(n + 1);
    const added = chans.find(c => c.id === ui.U.selCh)!;
    expect(added.kind).toBe('keys');
    expect(added.kind === 'keys' && added.keys.instrument).toBe('grand-piano');
    expect(heard.kind === 'keys' && heard.keys).toEqual(added.kind === 'keys' && added.keys);
    expect(neb.NEB.target).toBe(added.id);
    await actions.undo(); await syncEngine(mock, store, edit);
    expect(store.S.project.channels!.length).toBe(n);
  });

  it('Replace keeps notes, identity, mix and routing in one undo step', async () => {
    const { c, pat } = melodic();
    ui.setU({ selCh: c.id, pat });
    const before = store.S.project.channels!.find(x => x.id === c.id)!;
    const notes = store.S.project.patterns.find(p => p.id === pat)!.notes.filter(n => n.ch === c.id).length;
    await open(c.id);
    neb.setNebQuery('temple bell'); await breathe();
    fireEvent.click(q('[data-neb-row="resonator/Temple Bell"]')!);
    await breathe();
    fireEvent.click(q('[data-neb-replace]')!);
    await breathe(); await syncEngine(mock, store, edit);
    const after = store.S.project.channels!.find(x => x.id === c.id)!;
    expect(after.kind).toBe('resonator');
    expect(after.kind === 'resonator' && after.resonator.preset).toBe('Temple Bell');
    expect({ id: after.id, vol: after.vol, pan: after.pan, insert: after.insert, color: after.color }).toEqual({ id: before.id, vol: before.vol, pan: before.pan, insert: before.insert, color: before.color });
    expect(store.S.project.patterns.find(p => p.id === pat)!.notes.filter(n => n.ch === c.id).length).toBe(notes);
    // the saved project carries the new instrument
    expect(JSON.stringify(store.rawOf(store.S.project))).toContain('"preset":"Temple Bell"');
    await actions.undo(); await syncEngine(mock, store, edit);
    expect(store.S.project.channels!.find(x => x.id === c.id)).toEqual(before);
  });

  it('Synth and Hybrid share their synth knobs: only a knob the replacement lacks is lost', async () => {
    const pattern = await import('../state/pattern');
    const synth = pattern.pickedChannel({ kind: 'synth', preset: store.S.catalog!.synth.presets[0].name }, 99801)!;
    const hybrid = pattern.pickedChannel({ kind: 'hybrid', preset: store.S.catalog!.hybrid.presets[0].name }, 99802)!;
    if (synth.kind !== 'synth' || hybrid.kind !== 'hybrid') throw new Error('factory presets');
    const shared = Object.keys(synth.synth.params).find(k => k in hybrid.hybrid.params)!;
    const hybridOnly = Object.keys(hybrid.hybrid.params).find(k => !(k in synth.synth.params))!;
    expect(shared && hybridOnly).toBeTruthy();
    const lane = (id: number, chanId: number, param: string) => ({ id, target: { kind: 'synth', chanId, param }, points: [] }) as never;
    store.setS('project', 'automations', [lane(99901, synth.id, shared)]);
    expect(pattern.automationLostOnReplace(synth, hybrid)).toBe(0);
    store.setS('project', 'automations', [lane(99902, hybrid.id, hybridOnly)]);
    expect(pattern.automationLostOnReplace(hybrid, synth)).toBe(1);
    store.setS('project', 'automations', [lane(99903, hybrid.id, shared)]);
    expect(pattern.automationLostOnReplace(hybrid, synth)).toBe(0);
    expect(pattern.automationLostOnReplace(hybrid, pattern.pickedChannel({ kind: 'musicbox' })!)).toBe(1);
  });

  it('asks before Replace orphans automation of the old instrument\'s knobs', async () => {
    const { c, pat } = melodic();
    ui.setU({ selCh: c.id, pat });
    store.setS('project', 'automations', [...(store.S.project.automations ?? []), { id: 99901, target: { kind: c.kind === 'synth' || c.kind === 'hybrid' ? 'synth' : c.kind === 'keys' ? 'keys' : 'resonator', chanId: c.id, param: 'cutoff' }, points: [] } as never]);
    await open(c.id);
    neb.setNebQuery('music box'); await breathe();
    fireEvent.click(q('[data-neb-row="musicbox"]')!);
    await breathe();
    fireEvent.click(q('[data-neb-replace]')!);
    await breathe();
    expect(q('[data-neb-confirm]')).not.toBeNull();
    expect(store.S.project.channels!.find(x => x.id === c.id)!.kind).toBe(c.kind);
    fireEvent.click(q('[data-neb-replace-anyway]')!);
    await breathe();
    expect(store.S.project.channels!.find(x => x.id === c.id)!.kind).toBe('musicbox');
  });

  it('keeps favourites, filters by role, and falls back to the list when the map is stale', async () => {
    await open();
    const id = rows()[0];
    neb.selectSound(id, false); await breathe();
    fireEvent.click(q('[data-neb-fav]')!);
    expect(JSON.parse(localStorage.getItem('wave.nebula.favs')!)).toEqual([id]);
    fireEvent.click(q('[data-neb-favs]')!); await breathe();
    expect(rows()).toEqual([id]);
    fireEvent.click(q('[data-neb-favs]')!);
    fireEvent.click(q('[data-neb-role="bass"]')!); await breathe();
    expect(rows().every(r => { const s = neb.soundById(r)!; return s.role === 'bass' || s.roles?.includes('bass'); })).toBe(true);
    expect(q('[data-neb-map]')).not.toBeNull();
    // a preset this build has that the map does not know: list only, with the reason
    store.setS('catalog', 'synth', 'presets', [...store.S.catalog!.synth.presets, { name: 'Brand New', category: 'Pad', params: {} }]);
    neb.closeNebula(); await open();
    expect(neb.NEB.stale).toMatch(/Brand New/);
    expect(q('[data-neb-map]')).toBeNull();
    expect(q('[data-neb-stale]')).not.toBeNull();
    expect(rows().length).toBeGreaterThan(0);
    // the list is this build's catalog: the new preset is there, a removed one is not
    const removed = store.S.catalog!.synth.presets[0].name;
    store.setS('catalog', 'synth', 'presets', store.S.catalog!.synth.presets.slice(1));
    neb.closeNebula(); await open();
    fireEvent.click(q('[data-neb-role="all"]')!); await breathe();
    expect(rows()).toContain('synth/Brand New');
    expect(neb.soundById('synth/Brand New')).toMatchObject({ role: 'pad', cat: 'Pad', flag: 'unmeasured' });
    expect(rows()).not.toContain(`synth/${removed}`);
    expect(neb.soundById(`synth/${removed}`)).toBeNull();
  });
});
