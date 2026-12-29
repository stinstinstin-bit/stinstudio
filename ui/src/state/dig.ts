// Dig: the sound browser built around "what fits this track?" (dig.md). Every answer comes from
// the engine (`crates/engine/src/dig`, one `dig` command); this keeps what the panel shows and
// sends the song's key and tempo with every request, so results are ranked for this song and
// auditions play in its key and in time with it.
import { createStore } from '../lib/reactive';
import { be } from '../api/backend';
import type { DigKitSlot, DigLayer, DigPoint, DigRole, DigSound, DigZone } from '../api/types';
import { songMode } from '../lib/loopFit';
import { songKey } from './songKey';
import { S } from './store';
import { say } from './ui';
import { t } from '../lib/i18n';

export const DIG_MODES = ['library', 'map', 'match', 'kit', 'stack', 'layer', 'hum', 'make'] as const;
export type DigMode = (typeof DIG_MODES)[number];
/** The ROLE control's choices, in the face's order. */
export const DIG_ROLES: DigRole[] = ['kick', 'clap', 'snare', 'hat', 'openHat', 'perc', 'ride', 'crash', 'bass', 'chord', 'lead', 'pad', 'vocal', 'fx', 'drums'];
export type KeyFit = 'off' | 'same' | 'friendly' | 'any';

interface DigState {
  open: boolean;
  fromStash: boolean;
  mode: DigMode;
  text: string;
  role: DigRole | null;
  kind: 'loop' | 'oneShot' | null;
  keyFit: KeyFit;
  tempo: boolean;
  tone: number;
  punch: number;
  hits: DigSound[];
  total: number;
  sel: string | null;
  playing: string | null;
  busy: boolean;
  error: string | null;
  points: DigPoint[];
  zones: DigZone[];
  drumsOnly: boolean;
  kitStyle: string;
  kitSize: number;
  kitSeed: number;
  kit: DigKitSlot[];
  stackGenre: string;
  stackSize: number;
  stackSeed: number;
  stack: DigLayer[];
  stackLocks: number[];
  partners: DigSound[];
  hum: { melody: DigSound[]; rhythm: DigSound[]; kit: { role: DigRole; sound?: DigSound | null }[]; taps: number; notes: number } | null;
  styles: string[];
  genres: string[];
}

const [st, set] = createStore<DigState>({
  open: false, fromStash: false, mode: 'library', text: '', role: null, kind: null, keyFit: 'friendly', tempo: true, tone: 0, punch: 0,
  hits: [], total: 0, sel: null, playing: null, busy: false, error: null, points: [], zones: [], drumsOnly: false,
  kitStyle: 'Rolling tech house', kitSize: 8, kitSeed: 1, kit: [], stackGenre: 'Rolling tech house', stackSize: 4, stackSeed: 1, stack: [], stackLocks: [],
  partners: [], hum: null, styles: [], genres: [],
});
export const DIG = st;

/** The song as Dig ranks for it: the project's key (when one is known) and tempo. */
export function digSong(): { key: [number, boolean] | null; bpm: number } {
  const k = songKey();
  const m = songMode(k.root, k.scale, k.from !== 'none');
  return { key: m ? [m.root, m.minor] : null, bpm: S.project.bpm };
}

async function ask<T>(op: string, args: Record<string, unknown> = {}): Promise<T | null> {
  try {
    set({ error: null });
    return await be().dig<T>({ op, song: digSong(), ...args });
  } catch (e) {
    set({ error: String(e) });
    return null;
  }
}

/** The search the face describes (words, ROLE, kind, FITS KEY, TEMPO MATCH, TONE, PUNCH). */
export function digQuery() {
  return {
    text: st.text, roles: st.role ? [st.role] : [], kind: st.kind, keyMode: st.keyFit, tempoMatch: st.tempo, tone: st.tone, punch: st.punch, limit: 300,
  };
}

let seq = 0;
/** Runs the current mode's search (Library and Match); the latest request wins. */
export async function digSearch() {
  const me = ++seq;
  set({ busy: true });
  const r = await ask<{ total: number; hits: DigSound[] }>(st.mode === 'match' ? 'match' : 'search', { query: digQuery() });
  if (me !== seq) return;
  set({ busy: false, hits: r?.hits ?? [], total: r?.total ?? 0 });
}

export async function openDig(mode: DigMode = st.mode, fromStash?: { text: string; role: DigRole | null }) {
  set({ open: true, mode, fromStash: !!fromStash, ...(fromStash ? { text: fromStash.text, role: fromStash.role, kind: null, keyFit: 'friendly' as const, tempo: true, tone: 0, punch: 0, sel: null, hits: [], total: 0 } : {}) });
  if (!st.styles.length) {
    const o = await ask<{ kitStyles: string[]; stackGenres: string[] }>('options');
    if (o) set({ styles: o.kitStyles, genres: o.stackGenres });
  }
  const scan = await ask<{ files: number; queued: number }>('scan');
  if (scan && scan.queued) say(t('d.dig.indexing', { n: scan.queued }));
  await refresh();
}

export function closeDig() {
  void digStop();
  seq++; set({ open: false, fromStash: false, busy: false });
}

/** Whatever the current mode shows, asked again. */
export async function refresh() {
  if (st.mode === 'library' || st.mode === 'match') return digSearch();
  if (st.mode === 'map') return digMap();
  if (st.mode === 'kit' && !st.kit.length) return digKit();
  if (st.mode === 'stack' && !st.stack.length) return digStack();
  if (st.mode === 'layer' && st.sel) return digLayer(st.sel);
}

export function setDigMode(mode: DigMode) { set({ mode }); void refresh(); }
export function setDig(p: Partial<Pick<DigState, 'text' | 'role' | 'kind' | 'keyFit' | 'tempo' | 'tone' | 'punch' | 'drumsOnly' | 'kitStyle' | 'kitSize' | 'stackGenre' | 'stackSize'>>) {
  set(p);
  void refresh();
}

/** Hears a sound as it would play in this song (in key and in time, level matched). */
export async function digAudition(path: string) {
  set({ sel: path, playing: path });
  const r = await ask('audition', { path, fitKey: st.keyFit !== 'off', tempo: st.tempo });
  if (r == null) set({ playing: null });
}

export async function digStop() {
  if (!st.playing) return;
  set({ playing: null });
  await ask('stop');
}

export async function digMap() {
  const r = await ask<{ points: DigPoint[]; zones: DigZone[] }>('map', { drums: st.drumsOnly });
  set({ points: r?.points ?? [], zones: r?.zones ?? [] });
}

/** Rolls a kit: locked slots stay, the rest are picked again. */
export async function digKit(reroll = false) {
  const seed = reroll ? st.kitSeed + 1 : st.kitSeed;
  const locks = st.kit.filter(s => s.locked && s.sound).map(s => ({ lane: s.lane, path: s.sound!.path }));
  const r = await ask<{ slots: DigKitSlot[] }>('kit', { style: st.kitStyle, size: st.kitSize, seed, locks });
  if (r) set({ kit: r.slots, kitSeed: seed });
}

export function toggleKitLock(lane: number) {
  set(d => { const s = d.kit.find(x => x.lane === lane); if (s) s.locked = !s.locked; });
}

/** Swap: steps a kit slot through the sounds nearest to it and hears the new one. */
export async function digSwap(lane: number, step: number) {
  const slot = st.kit.find(s => s.lane === lane);
  if (!slot?.sound) return;
  const next = await ask<DigSound>('swap', { path: slot.sound.path, step });
  if (!next) return;
  set(d => { const s = d.kit.find(x => x.lane === lane); if (s) s.sound = next; });
  void digAudition(next.path);
}

export async function digStack(reroll = false) {
  const seed = reroll ? st.stackSeed + 1 : st.stackSeed;
  const locks = st.stackLocks.map(i => ({ layer: i, path: st.stack[i]?.sound?.path })).filter(l => l.path);
  const r = await ask<{ layers: DigLayer[] }>('stack', { genre: st.stackGenre, layers: st.stackSize, seed, locks });
  if (r) set({ stack: r.layers, stackSeed: seed });
}

export function toggleStackLock(i: number) {
  set({ stackLocks: st.stackLocks.includes(i) ? st.stackLocks.filter(x => x !== i) : [...st.stackLocks, i] });
}

export async function digLayer(path: string) {
  set({ sel: path });
  set({ partners: (await ask<DigSound[]>('layer', { path })) ?? [] });
}

/** Hum: a recorded clip (a beatbox, taps or a hummed line) matched against the library. */
export async function digHum(path: string) {
  const r = await ask<{ heard: { taps: unknown[]; notes: unknown[] }; melody: DigSound[]; rhythm: DigSound[]; kit: { role: DigRole; sound?: DigSound | null }[] }>('hum', { path });
  if (r) set({ hum: { melody: r.melody, rhythm: r.rhythm, kit: r.kit, taps: r.heard.taps.length, notes: r.heard.notes.length } });
}

/** Make: renders a one-shot for `role` with the suite's synths into the library. */
export async function digMake(role: DigRole, seed = 0) {
  const r = await ask<{ path: string; name: string }>('make', { role, style: st.kitStyle, seed });
  if (r?.path) {
    say(t('d.dig.made', { name: r.name }));
    set({ text: '', role });
    await digSearch();
    void digAudition(r.path);
  }
}

/** The prompt Generate audio should open with for the current search. */
export async function digMakeRequest(): Promise<{ prompt: string; bars: number } | null> {
  return ask('makeRequest', { text: st.text, role: st.role });
}

/** For tests: back to the defaults. */
export function resetDig() {
  set({ open: false, fromStash: false, mode: 'library', text: '', role: null, kind: null, keyFit: 'friendly', tempo: true, tone: 0, punch: 0, hits: [], sel: null, playing: null, kit: [], kitSeed: 1, stack: [], stackLocks: [], partners: [], hum: null, error: null });
}
