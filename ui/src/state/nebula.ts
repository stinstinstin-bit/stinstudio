// Nebula (issue #569): find a factory sound by how it sounds and hear it play the selected
// channel's notes before keeping it. The map (ui/src/data/nebula.json) is measured offline by
// `node scripts/nebula-data.mjs`; here it is joined with the instruments this build has, checked
// for drift, searched, and auditioned through `soundAudition` (an offline render on the preview
// voice: nothing in the project changes, no undo step, until Add channel or Replace).
import { createStore, createSignal } from '../lib/reactive';
import { be } from '../api/backend';
import type { Id, LibFile, SoundAuditionResult, SoundFallback, SoundMode } from '../api/types';
import { t, tName } from '../lib/i18n';
import { FACTORY_KIT, FACTORY_LISTED_FILES, libPath } from '../lib/factory';
import { KEYS_CATALOG, keysInstrument } from '../lib/keysCatalog';
import { fold, liveSoundsOf, parseQuery, rank, reconcile, roleOfCategory, staleness, type Hit, type LiveMeta, type NebData, type NebSound, type Role, type Source } from '../lib/nebulaSearch';
import { RES_PRESETS } from '../lib/resonator';
export { fnv, staleness, type NebData } from '../lib/nebulaSearch';
import { addPicked, addSamplerFiles, replaceWithFile, samplerChannel, automationLostOnReplace, chanById, curPat, pickedChannel, replaceChannel, type InstrumentPick } from './pattern';
import { stop } from './actions';
import { S } from './store';
import { U } from './ui';

export type NebStatus =
  | { kind: 'idle' }
  | { kind: 'rendering'; id: string }
  | { kind: 'playing'; id: string; r: SoundAuditionResult; ms: number }
  | { kind: 'samplePlaying'; id: string; secs: number; peaks: number[] }
  | { kind: 'error'; id: string; msg: string };

interface NebState {
  open: boolean;
  intent: 'add' | 'replace';
  data: NebData | null;
  /** Why the map cannot be trusted for this build (then only the list shows). */
  stale: string | null;
  /** The sounds listed: the map's, or, when it is stale, this build's catalog reconciled with it. */
  sounds: NebSound[];
  libraryLoading: boolean;
  libraryPartial: boolean;
  committing: boolean;
  keyAvailability: Record<string, boolean>;
  keyProgress: Record<string, number | undefined>;
  keyError: Record<string, string | undefined>;
  q: string;
  role: Role | null;
  src: Source | 'all';
  favsOnly: boolean;
  favs: string[];
  sel: string | null;
  mode: SoundMode;
  /** The channel whose notes play and that Replace swaps (null: none, Add only). */
  target: Id | null;
  status: NebStatus;
  /** Replace was asked and would orphan automation: the warning is showing. */
  confirm: boolean;
  /** Map zoom and pan: the centre in map units (0..1) and the zoom factor. */
  view: { cx: number; cy: number; k: number };
}

const FAVS = 'wave.nebula.favs';
const readFavs = (): string[] => { try { const v = JSON.parse(localStorage.getItem(FAVS) ?? '[]'); return Array.isArray(v) ? v.filter(x => typeof x === 'string') : []; } catch { return []; } };

const [st, setSt] = createStore<NebState>({
  open: false, intent: 'add', data: null, stale: null, sounds: [], libraryLoading: false, libraryPartial: false, committing: false, keyAvailability: {}, keyProgress: {}, keyError: {}, q: '', role: null, src: 'all', favsOnly: false, favs: [], sel: null, mode: 'pattern', target: null,
  status: { kind: 'idle' }, confirm: false, view: { cx: 0.5, cy: 0.5, k: 1 },
});
export const NEB = st;
const [searchCatalog, setSearchCatalog] = createSignal<NebSound[]>([]);
const updateExtra = (extra: NebSound[]) => setSearchCatalog(extra);

/** The sounds this build can make (the synth and Hybrid presets come with the engine's catalog). */
export const liveSounds = () => liveSoundsOf((S.catalog?.synth.presets ?? []).map(p => p.name), (S.catalog?.hybrid?.presets ?? []).map(p => p.name));

/** Non-map entries describe their catalog metadata, never invented acoustic measurements. */
function extraRole(text: string): Role {
  const x = fold(text);
  if (/kick|snare|clap|hat|drum|percussion|cymbal|shaker|tom|rim/.test(x)) return 'drum';
  if (/808|bass|sub/.test(x)) return 'bass';
  if (/violin|string|flute|orchestral|brass/.test(x)) return 'orchestral';
  return roleOfCategory(text) ?? (['pad','pluck','lead','bell','keys','fx','texture'] as const).find(v => x.includes(v)) ?? 'texture';
}
function sampleSound(f: LibFile): NebSound {
  return { id: 'sample/' + encodeURIComponent(f.path), src: 'sample', name: f.name, cat: f.group, def: '', lufs: 0, role: extraRole(f.group + ' ' + f.name), file: f, flag: 'unmeasured' };
}
const bundledSamples = () => FACTORY_LISTED_FILES.map(f => sampleSound({ name: f.name, group: f.group, path: libPath(f.file), root: f.root, pitched: f.pitched }));
function nativeSounds(): NebSound[] {
  return (['vertex', 'grove'] as const).flatMap(src => {
    const cat = S.catalog?.[src];
    return (cat?.presets ?? []).map((p, i) => {
      const tags = cat?.face.presets[i]?.tags ?? [];
      return { id: src + '/' + encodeURIComponent(p.name), src, name: p.name, cat: tags[0] ?? src, tags, presetIndex: i, def: '', lufs: 0, role: extraRole(tags.join(' ') + ' ' + p.name), flag: 'unmeasured' };
    });
  });
}
let libraryJob: Promise<void> | null = null;
let libraryLoaded = false;
function loadSearchLibrary(): Promise<void> {
  if (libraryJob) return libraryJob;
  if (libraryLoaded) return Promise.resolve();
  setSt({ libraryLoading: true, libraryPartial: false });
  libraryJob = (async () => {
    try {
      const lib = await be().libraryList();
      const instrumentKits = new Set(KEYS_CATALOG.map(k => k.kit));
      const queries = [...lib.kits.filter(k => k.installed && k.id !== FACTORY_KIT && !instrumentKits.has(k.id)).map(k => ({ kit: k.id })), ...lib.folders.map(folder => ({ folder }))];
      const files = new Map(bundledSamples().map(s => [s.file!.path, s]));
      let next = 0, partial = false;
      await Promise.all(Array.from({ length: Math.min(4, queries.length) }, async () => {
        while (next < queries.length) {
          const q = queries[next++];
          try {
            const r = await be().libraryFiles(q);
            partial ||= !!r.truncated;
            for (const f of r.files) files.set(f.path, sampleSound(f));
          } catch { partial = true; }
        }
      }));
      updateExtra([...nativeSounds(), ...files.values()]); setSt('libraryPartial', partial);
      libraryLoaded = true;
    } catch { setSt('libraryPartial', true); }
    finally { libraryLoaded = true; setSt('libraryLoading', false); libraryJob = null; }
  })();
  return libraryJob;
}
async function refreshKeys() {
  try {
    const r = await be().keysStatus();
    setSt('keyAvailability', Object.fromEntries(r.instruments.map(i => [i.id, i.installed])));
  } catch { /* unknown is not the same as not installed */ }
}
/** The explicit user-facing Download button reuses the existing instrument kit installer.
 * No browsing or preview is allowed to start downloads. */
export async function downloadSelectedInstrument() {
  const s = soundById(st.sel), i = s?.src === 'keys' ? keysInstrument(s.id.slice(5)) : undefined;
  if (!i || st.keyAvailability[i.id] !== false || st.keyProgress[i.id] != null) return;
  setSt('keyProgress', i.id, 0); setSt('keyError', i.id, undefined);
  let off: (() => void) | undefined;
  const finish = async () => { off?.(); off = undefined; await refreshKeys(); setSt('keyProgress', i.id, undefined); };
  try {
    off = await be().on('library-progress', p => {
      if (p.id !== i.kit) return;
      if (p.error) { setSt('keyError', i.id, p.error); void finish(); }
      else if (p.total) { setSt('keyProgress', i.id, p.done / p.total); if (p.done >= p.total) void finish(); }
    });
    await be().libraryInstall(i.kit);
    await refreshKeys();
    if (st.keyAvailability[i.id]) await finish();
  } catch (e) { setSt('keyError', i.id, String(e)); await finish(); }
}

export function isAvailable(s: NebSound): boolean {
  if (s.src !== 'keys') return true;
  const id = s.id.slice(5);
  return st.keyAvailability[id] ?? !!keysInstrument(id)?.bundled;
}

/** A sound the map does not describe, as the live catalog names and files it. */
function liveMeta(id: string): LiveMeta {
  const [src, rest] = id === 'musicbox' ? ['musicbox', ''] : [id.slice(0, id.indexOf('/')), id.slice(id.indexOf('/') + 1)];
  const preset = src === 'synth' ? S.catalog?.synth.presets.find(p => p.name === rest) : src === 'hybrid' ? S.catalog?.hybrid?.presets.find(p => p.name === rest) : undefined;
  if (preset) return { name: preset.name, cat: preset.category, role: roleOfCategory(preset.category) ?? 'keys' };
  if (src === 'keys') { const k = keysInstrument(rest); return { name: k?.name ?? rest, cat: k?.category ?? '', role: 'keys' }; }
  if (src === 'resonator') { const r = RES_PRESETS.find(p => p.name === rest); return { name: rest, cat: r?.genre ?? '', role: 'bell' }; }
  if (src === 'musicbox') return { name: 'Music Box', cat: 'Music Box', role: 'bell' };
  return { name: rest, cat: '', role: 'keys' };
}

/** Joins the map with this build: `stale` says why it no longer fits, `sounds` is what is listed. */
function joinLive(data: NebData) {
  const live = liveSounds();
  const stale = staleness(data, live);
  setSt({ data, stale, sounds: stale ? reconcile(data, live, liveMeta) : data.sounds });
}

/** A sound's name as its own menus show it. */
export function soundName(s: Pick<NebSound, 'id' | 'src' | 'name'>): string {
  if (s.src === 'keys') return keysInstrument(s.id.slice(5))?.name ?? s.name;
  if (s.src === 'musicbox') return t('d.neb.src.musicbox');
  if (s.src === 'resonator' || s.src === 'sample' || s.src === 'vertex' || s.src === 'grove') return s.name;
  return tName(s.name);
}

/** What Add channel / Replace make for a sound. */
export function pickOf(s: Pick<NebSound, 'id' | 'src' | 'name' | 'presetIndex'>): InstrumentPick | null {
  switch (s.src) {
    case 'synth': return { kind: 'synth', preset: s.name };
    case 'hybrid': return { kind: 'hybrid', preset: s.name };
    case 'keys': return { kind: 'keys', instrument: s.id.slice(5) };
    case 'resonator': return { kind: 'resonator', preset: s.name };
    case 'musicbox': return { kind: 'musicbox' };
    case 'vertex': case 'grove': return s.presetIndex == null ? null : { kind: s.src, preset: s.presetIndex };
    case 'sample': return null;
  }
}

export const soundById = (id: string | null) => (id ? st.sounds.find(s => s.id === id) ?? searchCatalog().find(s => s.id === id) ?? null : null);

/** The sounds the search, the role chip, the instrument filter and favourites leave, best first. */
export const resultTotal = () => st.sounds.length + searchCatalog().length;
export function results(): { hits: Hit[]; unknown: string[] } {
  const all = [...st.sounds, ...searchCatalog()];
  const names = all.map(s => fold(`${soundName(s)} ${s.name} ${s.cat} ${(s.tags ?? []).join(' ')}`));
  const aliases: Record<string, string> = { stopa: 'kick', skrzypce: 'violin', werbel: 'snare', geige: 'violin', violine: 'violin', bassdrum: 'kick', 'бочка': 'kick', 'скрипка': 'violin', 'малый': 'snare' };
  const queryWords = fold(st.q).split(/[^\p{L}\p{N}]+/u).filter(Boolean).map(w => aliases[w] ?? w);
  const query = queryWords.join(' ');
  const parsed = parseQuery(Object.keys(aliases).some(a => fold(st.q).split(/[^\p{L}\p{N}]+/u).includes(a)) ? query : st.q, w => names.some(n => n.includes(w)));
  let pool = all.filter(s => (st.src === 'all' || s.src === st.src) && (!st.role || s.role === st.role || s.roles?.includes(st.role)) && (!st.favsOnly || st.favs.includes(s.id)));
  if (!st.q.trim()) {
    // Preserve the original measured-map browsing order. Native presets and samples
    // remain available without a query, following the mapped sounds.
    const extra = new Set(searchCatalog().map(s => s.id));
    pool = [...pool].sort((a, b) => Number(extra.has(a.id)) - Number(extra.has(b.id)) || soundName(a).localeCompare(soundName(b)));
    return { hits: pool.map(s => ({ s, score: 0, matched: [] })), unknown: [] };
  }
  // Name matches are exact lexical evidence, separate from the measured semantic map.
  const literal = new Map<string, Hit>();
  const words = queryWords;
  const phrase = words.join(' ');
  if (!parsed.avoid.length && words.length) for (const s of pool) {
    const name = fold(soundName(s)).replace(/[^a-z0-9]+/g, ' ');
    const meta = fold([name, s.cat, ...(s.tags ?? []), s.src].join(' '));
    if (words.every(w => meta.includes(w))) {
      const score = (name.trim() === phrase ? 100 : name.includes(phrase) ? 80 : words.every(w => name.includes(w)) ? 60 : 30) + (isAvailable(s) ? 0.1 : 0);
      literal.set(s.id, { s, score, matched: ['name'] });
    }
  }
  // If the words directly match actual named items, don't drown them in unrelated broad-role
  // matches (e.g. a violin query should not return a brass synth). Descriptive traits still use
  // the acoustic map, with literal evidence on top.
  // An unknown non-Latin query must not turn into an empty semantic query that returns everything.
  if (queryWords.length && !parsed.want.length && !parsed.names.length && !parsed.avoid.length && !literal.size && /[^a-z0-9 ]/.test(query)) return { hits: [], unknown: queryWords };
  if (!literal.size || parsed.want.some(x => x.kind === 'trait') || parsed.avoid.length) for (const h of rank(pool.filter(s => !s.file && s.presetIndex == null), parsed, soundName)) {
    if (!literal.has(h.s.id)) literal.set(h.s.id, h);
  }
  return { hits: [...literal.values()].sort((a, b) => b.score - a.score || soundName(a.s).localeCompare(soundName(b.s))), unknown: parsed.unknown };
}

/** The control that opened Nebula from a menu: it gets the focus back when Nebula closes. */
let opener: HTMLElement | null = null;
export const nebOpener = () => (opener?.isConnected ? opener : undefined);

/** Opens Nebula. `replace`: the channel the Replace menu was opened on (else the selected one).
 *  `from`: the control the menu was opened from (the menu item itself is gone once Nebula shows). */
export async function openNebula(replace?: Id, from: HTMLElement | null = null, resume = false) {
  opener = from;
  // any channel, as the Replace menu: a sampler can become an instrument and keep its notes
  const target = replace ?? (chanById(U.selCh ?? -1) ? U.selCh! : null);
  setSt({ open: true, target, sel: null, confirm: false, favs: readFavs(), status: { kind: 'idle' }, ...(resume ? {} : { intent: replace != null ? 'replace' as const : 'add' as const, q: '', role: null, src: 'all' as const, favsOnly: false }) });
  // Merely opening or searching never stops the current take or playback.
  joinLive(st.data ?? ((await import('../data/nebula.json')).default as unknown as NebData));
  libraryLoaded = false;
  updateExtra([...nativeSounds(), ...bundledSamples()]); setSt('keyAvailability', {});
  void refreshKeys();
  void loadSearchLibrary();
}

export function closeNebula() {
  stopAudition();
  setSt({ open: false, confirm: false });
}

let seq = 0;
let sampleTail: Promise<void> = Promise.resolve();
let timer: ReturnType<typeof setTimeout> | undefined;
/** The latest audition's cancellation token, until it is stopped. */
let token: number | null = null;

/** Selects a sound and hears it. `soon`: from the arrow keys, which may pass many sounds quickly (the last one wins). */
export const stashPlaying = () => U.playing || U.patPlaying || S.transport.playing;
export const stashRecording = () => S.transport.rec && stashPlaying();

export function selectSound(id: string | null, hear = true, soon = false) {
  setSt({ sel: id, confirm: false });
  clearTimeout(timer);
  if (!id || !hear) return;
  // The native pattern audition is deliberately isolated and refuses live transport.
  // Do not interrupt the song merely by browsing. Samples can preview over playback.
  if (stashRecording() || (stashPlaying() && !soundById(id)?.file)) { stopAudition(); return; }
  if (soon) timer = setTimeout(() => void audition(id), 120);
  else void audition(id);
}

/** Plays `id` on the target channel's notes (or one note): the latest request wins, older renders are cancelled. */
export async function previewSelected() {
  const id = st.sel, s = soundById(id);
  if (!id || !s || !isAvailable(s) || stashRecording()) return;
  if (!s.file && stashPlaying()) {
    await stop();
    if (!st.open || st.sel !== id || stashRecording() || stashPlaying()) return;
  }
  await audition(id);
}

export async function audition(id: string) {
  const s = soundById(id); if (!s) return;
  if (stashRecording() || (stashPlaying() && !s.file)) { stopAudition(); return; }
  if (!isAvailable(s)) { stopAudition(); setSt('status', { kind: 'error', id, msg: t(st.keyAvailability[s.id.slice(5)] === false ? 'd.neb.unavailable' : 'd.neb.libraryUnknown') }); return; }
  const my = ++seq, began = performance.now();
  // File previews do not support cancellation tokens. Serialize them, and ensure an obsolete
  // completion cannot start sound after Stop or replace a subsequent instrument audition.
  if (s.file) {
    if (token != null) { void be().previewStop(token).catch(() => {}); token = null; }
    setSt('status', { kind: 'rendering', id });
    const file = s.file;
    const previous = sampleTail;
    const job = (async () => {
      await previous;
      if (my !== seq) return;
      try {
        await be().previewStop();
        if (my !== seq) return;
        const w = await be().previewFile(file.path);
        if (my !== seq) { await be().previewStop().catch(() => {}); return; }
        setSt('status', { kind: 'samplePlaying', id, secs: w.secs, peaks: w.peaks });
      } catch (e) { if (my === seq) setSt('status', { kind: 'error', id, msg: String(e) }); }
    })();
    sampleTail = job;
    await job;
    return;
  }
  await sampleTail;
  if (my !== seq) return;
  const pick = pickOf(s), candidate = pick && pickedChannel(pick);
  if (!candidate) return;
  const mine = token = Math.floor(Math.random() * Number.MAX_SAFE_INTEGER);
  setSt('status', { kind: 'rendering', id });
  try {
    const r = await be().soundAudition({ candidate, channel: st.target, pattern: curPat()?.id ?? null, mode: st.mode, token: mine });
    if (my !== seq) return;
    setSt('status', { kind: 'playing', id, r, ms: Math.round(performance.now() - began) });
  } catch (e) {
    if (my !== seq) return;
    const msg = String((e as Error)?.message ?? e);
    setSt('status', /cancel/i.test(msg) ? { kind: 'idle' } : { kind: 'error', id, msg });
  }
}

/** Esc / Stop: silence, and nothing pending starts later. Changes nothing in the project. */
export function stopAudition() {
  seq++;
  clearTimeout(timer);
  // the token reaches an audition the engine has not started yet; the plain stop silences one playing
  if (token != null) { void be().previewStop(token).catch(() => {}); token = null; }
  if (st.status.kind !== 'idle') void be().previewStop().catch(() => {});
  setSt('status', { kind: 'idle' });
}

export function setNebMode(mode: SoundMode) {
  setSt('mode', mode);
  if (st.sel && !stashPlaying() && !soundById(st.sel)?.file && st.status.kind !== 'idle') void audition(st.sel);
}
function clearFilterSelection() { if (st.sel) { stopAudition(); setSt({ sel: null, confirm: false }); } }
export const setNebQuery = (q: string) => { if (q !== st.q) clearFilterSelection(); setSt('q', q); if (st.open && q.trim()) void loadSearchLibrary(); };
export const setNebRole = (role: Role | null) => { if (role !== st.role) clearFilterSelection(); setSt('role', role); if (st.open && role === 'drum') void loadSearchLibrary(); };
export const setNebSource = (src: Source | 'all') => { if (src !== st.src) clearFilterSelection(); setSt('src', src); if (st.open && src === 'sample') void loadSearchLibrary(); };
export const setNebFavsOnly = (on: boolean) => { if (on !== st.favsOnly) clearFilterSelection(); setSt('favsOnly', on); };
export function resetNebFilters() { stopAudition(); setSt({ q: '', role: null, src: 'all', favsOnly: false, sel: null, confirm: false }); }
export const setNebView = (v: NebState['view']) => setSt('view', v);

export function toggleFav(id: string) {
  const favs = st.favs.includes(id) ? st.favs.filter(x => x !== id) : [...st.favs, id];
  setSt('favs', favs);
  try { localStorage.setItem(FAVS, JSON.stringify(favs)); } catch { /* private mode: favourites last this session */ }
}

/** The fallback reason, worded, for the status line. */
export function fallbackText(f: SoundFallback): string {
  if (f === 'noNotes') return t('d.neb.fb.noNotes', { channel: chanById(st.target ?? -1)?.name ?? '?', pattern: curPat()?.name ?? '?' });
  return t(f === 'noChannel' ? 'd.neb.fb.noChannel' : 'd.neb.fb.noPattern');
}

/** Add channel: the exact patch heard, as a new channel (one undo step). */
export async function addSelected() {
  const s = soundById(st.sel); if (!s || !isAvailable(s) || st.committing || stashRecording()) return;
  stopAudition();
  if (s.file) {
    setSt('committing', true);
    try { if (await addSamplerFiles([s.file])) setSt('target', U.selCh ?? null); }
    finally { setSt('committing', false); }
    return;
  }
  const pick = pickOf(s); if (!pick) return;
  const id = addPicked(pick);
  if (id != null) setSt('target', id);
}

/** Lanes that would stop working if the target became the selected sound. */
export function lostAutomation(): number {
  const s = soundById(st.sel), c = chanById(st.target ?? -1);
  if (!s || !c) return 0;
  const pick = pickOf(s);
  const made = s.file ? samplerChannel(c.id, { id: 0, name: s.file.name, color: c.color }, s.file.root) : pick ? pickedChannel(pick) : null;
  return made ? automationLostOnReplace(c, made) : 0;
}

/** Replace: the target channel plays the selected sound; notes, level, pan, routing stay (one undo step). Asks first when automation would be orphaned. */
export async function replaceSelected(force = false) {
  const s = soundById(st.sel), c = chanById(st.target ?? -1);
  if (!s || !c || !isAvailable(s) || st.committing || stashRecording()) return;
  if (!force && lostAutomation() > 0) { setSt('confirm', true); return; }
  stopAudition();
  setSt('confirm', false);
  if (s.file) {
    setSt('committing', true);
    try { await replaceWithFile(c, s.file); }
    finally { setSt('committing', false); }
    return;
  }
  const pick = pickOf(s); if (pick) replaceChannel(c, pick);
}
export const cancelReplace = () => setSt('confirm', false);
