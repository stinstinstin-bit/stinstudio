// The Vocal window's chain (views/VocalWindow.tsx): one whole vocal sound from the app's own effects, on the mixer track of
// a vocal. Autotune is its own section; the others are in the order a voice goes through them. Each section is one effect
// with one main knob; its window has the rest. Nothing extra is saved: a knob reads the effect it turns.
// The presets are data (lib/vocalPresets.json); `crates/engine/tests/vocal_tuning.rs` builds and measures the same chains.
import PRESETS from '../lib/vocalPresets.json';
import { be } from '../api/backend';
import type { EqBand, Fx, FxChainPreset, Id, Insert, Op } from '../api/types';
import { ERR_EXISTS } from '../api/errors';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { defaultBands, defaultParams } from '../lib/presets';
import { createSignal } from '../lib/reactive';
import * as A from './actions';
import { commit, enqueue, resync } from './edit';
import { allocId, plain, rawOf, S } from './store';
import { say, setU } from './ui';
import { pickVocal, vocalTarget } from './vocalRec';
import { voiceForSetup as voice } from './voices';

export interface VocalPreset {
  id: string; group: string; name: string; desc: string; aliases?: string[]; trim: number; limit: number;
  clean: { range: number; freq: number }; eq: (number | null)[]; punch: { drive: number; ratio: number; attack: number; release: number; mix?: number };
  tune?: Record<string, number>; dirt?: Record<string, number>; double?: Record<string, number>; echo?: Record<string, number>; space?: Record<string, number>;
}
export const VOCAL_PRESETS = PRESETS as unknown as VocalPreset[];

export type Section = 'clean' | 'tune' | 'punch' | 'dirt' | 'clarity' | 'limit' | 'double' | 'echo' | 'space';
type Kind = 'deess' | 'lyric' | 'fet' | 'eq' | 'sat' | 'limit' | 'chorus' | 'delay' | 'reverb';
/** In the order the voice passes them: loudness is settled before the echoes, so those keep their own life. */
export const SECTIONS: { id: Section; kind: Kind; label: TranslationKey; tip: TranslationKey }[] = (
  [['clean', 'deess'], ['tune', 'lyric'], ['punch', 'fet'], ['dirt', 'sat'], ['clarity', 'eq'], ['limit', 'limit'], ['double', 'chorus'], ['echo', 'delay'], ['space', 'reverb']] as [Section, Kind][]
).map(([id, kind]) => ({ id, kind, label: `d.voc.${id}` as TranslationKey, tip: `d.voc.${id}Tip` as TranslationKey }));
const kindOf = (s: Section) => SECTIONS.find(x => x.id === s)!.kind;
/** Lyric is a multi-mode processor; Clean/Voice/Level/Talk are not pitch correctors. */
export const isVocalTuner = (f: Fx) => f.type === 'tune' || (f.type === 'lyric' && (f.params.mode ?? 0) === 0);
const sectionMatches = (f: Fx, s: Section) => s === 'tune' ? isVocalTuner(f) : f.type === kindOf(s);
export const sectionMatchesForCommand=sectionMatches;

/** What the compressor starts from: fitted to the voice in use, else a middle setting. */
const compBase = () => { const v = voice(); return v ? { input: v.compIn, output: v.compOut } : { input: 14, output: -4 }; };
const bare = (kind: Kind, id: Id, params: Record<string, number>, bands?: EqBand[]): Fx => ({ id, type: kind, bypass: false, preset: null, params: { ...defaultParams(S.catalog!, kind), ...params }, ...(kind === 'eq' ? { bands: bands ?? defaultBands() } : {}) });

/** One section of a preset as an effect; null where the preset leaves it out. */
export function sectionFx(p: VocalPreset, s: Section, id: Id): Fx | null {
  const kind = kindOf(s);
  switch (s) {
    case 'clean': { const v = voice(); return bare(kind, id, { ...(v?.deessThr != null ? { thr: v.deessThr, detect: 1 } : { thr: -10, detect: 1 }), look: 0, range: p.clean.range, freq: p.clean.freq }); }
    case 'tune': return p.tune ? bare(kind, id, { ...p.tune, 'tune.detect': 1 }) : null;
    case 'punch': { const b = compBase(), d = p.punch.drive; return bare(kind, id, { input: clamp(b.input + d, 0, 36), output: clamp(b.output - 0.6 * d, -24, 12), ratio: p.punch.ratio, attack: p.punch.attack, release: p.punch.release, ...(p.punch.mix != null ? { mix: p.punch.mix } : {}) }); }
    case 'clarity': {
      const e = p.eq, bands = defaultBands();
      Object.assign(bands[0], { on: true, f: e[0] });
      for (let i = 1; i < 6; i++) bands[i].g = e[i]!;
      if (e[6] != null) Object.assign(bands[6], { on: true, f: e[6] });
      return bare(kind, id, { out: p.trim }, bands); // its gain sets the loudness: no delay, so it is heard while singing too
    }
    case 'limit': return bare(kind, id, { gain: p.limit, look: 1 });
    default: { const v = p[s as 'dirt']; return v ? bare(kind, id, v) : null; }
  }
}

// ---- the one knob of each section, 0..1, read from and written to its effect
const inv = (v: number, lo: number, hi: number) => clamp((v - lo) / (hi - lo), 0, 1);
const span = (a: number, lo: number, hi: number) => Math.round((lo + a * (hi - lo)) * 100) / 100;
/** The tuner's slowest speed (ms) on the knob: slower is hardly heard as tuning. */
export function amountOf(s: Section, f: Fx): number {
  const p = f.params;
  switch (s) {
    case 'tune': return clamp((p['tune.amount'] ?? 100) / 100, 0, 1);
    case 'clean': return inv(p.range, 0, 16);
    case 'punch': return inv(p.input - compBase().input, -10, 12);
    case 'clarity': return inv(f.bands?.[5]?.g ?? 0, -6, 8);
    case 'dirt': return inv(p.drive, 0, 100);
    case 'limit': return inv(p.gain, 0, 12);
    default: return inv(p.mix, 0, 60);
  }
}
export function withAmount(s: Section, f: Fx, a: number): Fx {
  const set = (params: Record<string, number>): Fx => ({ ...f, params: { ...f.params, ...params } });
  switch (s) {
    case 'tune': { const tune = asLyricTune(f); return { ...tune, params: { ...tune.params, 'tune.amount': Math.round(a * 100) } }; }
    case 'clean': return set({ range: span(a, 0, 16) });
    case 'punch': { const b = compBase(), d = span(a, -10, 12); return set({ input: clamp(b.input + d, 0, 36), output: clamp(b.output - 0.6 * d, -24, 12) }); }
    case 'clarity': {
      // air and presence rise together; what sits under them stays as the preset or the hand left it
      const g = span(a, -6, 8), was = f.bands?.[5]?.g ?? 0;
      return { ...f, bands: f.bands?.map((b, i) => (i === 5 ? { ...b, g } : i === 4 ? { ...b, g: clamp(Math.round((b.g + (g - was) * 0.5) * 100) / 100, -12, 12) } : b)) };
    }
    case 'dirt': return set({ drive: span(a, 0, 100) });
    case 'limit': return set({ gain: span(a, 0, 12) });
    default: return set({ mix: span(a, 0, 60) });
  }
}

// ---- the chain on a mixer track
/** Convert an existing engine Tune only when the singer explicitly edits its Lyric controls.
 * Preserve key/scale (Lyric's Song slot is at index 0), creative shift and correction settings. */
export function asLyricTune(f: Fx): Fx {
  if (f.type !== 'tune') return f;
  const p = f.params;
  return { ...bare('lyric', f.id, { mode: 0, 'tune.key': (p.key ?? 0) + 1, 'tune.scale': (p.scale ?? 0) + 1,
    'tune.speed': p.retune ?? 20, 'tune.humanize': p.humanize ?? 0, 'tune.flex': p.flex ?? 0,
    'tune.vibrato': (p.vibrato ?? 0) - 100, 'tune.transpose': p.transpose ?? 0, 'tune.formant': p.formant ?? 0,
    'tune.input': p.voice ?? 0, 'tune.detect': 1, 'tune.amount': 100 }), bypass: f.bypass, mix: f.mix };
}
export const fxOf = (m: Insert | undefined, s: Section): Fx | undefined => m?.fx.find(f => sectionMatches(f, s));
/** Where a section's effect goes when it is added: after the last of those before it. */
function placeFor(fx: readonly Fx[], s: Section): number {
  const before = SECTIONS.slice(0, SECTIONS.findIndex(x => x.id === s));
  let at = 0; fx.forEach((f, i) => { if (before.some(x => sectionMatches(f, x.id)) || (f.type === 'lyric' && f.params.mode === 4) || f.type === 'gate') at = i + 1; });
  return at;
}
/** The edits that put a preset on a mixer track: its sections replace those there, every other effect stays; `keepTune` leaves autotune alone. */
export function presetOps(m: Insert, p: VocalPreset, keepTune: boolean): Op[] {
  const ops: Op[] = [], fx = m.fx.map(f => plain(f));
  for (const { id: s } of SECTIONS) {
    if (s === 'tune' && keepTune && fx.some(isVocalTuner)) continue;
    const old = fx.filter(f => sectionMatches(f, s)), next = sectionFx(p, s, old[0]?.id ?? allocId());
    for (const f of next ? old.slice(1) : old) { ops.push({ op: 'removeFx', fxId: f.id }); fx.splice(fx.indexOf(f), 1); }
    if (!next) continue;
    if (old.length) { ops.push({ op: 'putFx', insertId: m.id, fx: next }); fx[fx.findIndex(f => f.id === next.id)] = next; }
    else { const index = placeFor(fx, s); ops.push({ op: 'putFx', insertId: m.id, fx: next, index }); fx.splice(index, 0, next); }
  }
  return ops;
}
/** The preset a mixer track is on, untouched; null when a knob was turned since. */
export function presetOn(m: Insert | undefined, keepTune = false): VocalPreset | null {
  if (!m || !S.catalog) return null;
  const same = (a: Fx | null, b: Fx | undefined) => (!a ? !b : !!b && !b.bypass && Object.entries(a.params).every(([k, v]) => Math.abs((b.params[k] ?? v) - v) < 1e-6)
    && (a.bands ?? []).every((x, i) => { const y = b.bands?.[i]; return !!y && x.on === y.on && Math.abs(x.f - y.f) < 1e-6 && Math.abs(x.g - y.g) < 1e-6; }));
  return VOCAL_PRESETS.find(p => SECTIONS.every(s => (s.id === 'tune' && keepTune) || same(sectionFx(p, s.id, 0), fxOf(m, s.id)))) ?? null;
}

/** A new sound leaves the autotune as it is set (kept while the app is open). */
export const [keepTune, setKeepTune] = createSignal(false);

export async function applyPreset(p: VocalPreset) {
  const v = vocalTarget(); if (!v || !S.catalog) return;
  const ops = presetOps(rawOf(v.insert), p, keepTune());
  if (ops.length && await commit(ops, t('d.voc.undo', { name: p.name }))) say(v.track.name + ': ' + p.name);
}
/** On: brings the section back as it was, or adds it. Off: bypassed, its settings stay. */
export function toggleSection(s: Section) {
  const m = vocalTarget()?.insert, f = fxOf(m, s); if (!m || !S.catalog) return;
  if (f) return void commit([A.fxOp({ ...plain(f), bypass: !f.bypass })], t(SECTIONS.find(x => x.id === s)!.label));
  const start = VOCAL_PRESETS.find(p => p.id === 'radio')!, made = sectionFx(start, s, allocId()) ?? sectionFx(VOCAL_PRESETS.find(p => p.id === 'desert')!, s, allocId());
  if (made) void commit([{ op: 'putFx', insertId: m.id, fx: made, index: placeFor(m.fx, s) }], t(SECTIONS.find(x => x.id === s)!.label));
}

// ---- autotune on its own
export const TUNES: { id: string; label: TranslationKey; set: Record<string, number> }[] = [
  { id: 'natural', label: 'd.voc.tNatural', set: { 'tune.speed': 60, 'tune.flex': 45, 'tune.humanize': 40, 'tune.flavour': 0, 'tune.character': 0, 'tune.vibrato': 0, 'tune.transpose': 0, 'tune.keep': 1, 'tune.fhold': 1 } },
  { id: 'classic', label: 'd.voc.tClassic', set: { 'tune.speed': 18, 'tune.flex': 10, 'tune.humanize': 0, 'tune.flavour': 1, 'tune.character': 0, 'tune.vibrato': 0, 'tune.transpose': 0, 'tune.keep': 1, 'tune.fhold': 1 } },
  { id: 'smooth', label: 'd.voc.tSmooth', set: { 'tune.speed': 30, 'tune.flex': 25, 'tune.humanize': 20, 'tune.flavour': 0, 'tune.character': 0, 'tune.vibrato': 0, 'tune.transpose': 0, 'tune.keep': 1, 'tune.fhold': 1 } },
  { id: 'melodic', label: 'd.voc.tMelodic', set: { 'tune.speed': 8, 'tune.flex': 10, 'tune.humanize': 0, 'tune.flavour': 0, 'tune.character': 0, 'tune.vibrato': 15, 'tune.transpose': 0, 'tune.keep': 1, 'tune.fhold': 1 } },
  { id: 'hard', label: 'd.voc.tHard', set: { 'tune.speed': 0, 'tune.flex': 0, 'tune.humanize': 0, 'tune.flavour': 1, 'tune.character': 0, 'tune.vibrato': -100, 'tune.transpose': 0, 'tune.keep': 1, 'tune.fhold': 1 } },
  { id: 'robot', label: 'd.voc.tRobot', set: { 'tune.speed': 0, 'tune.flex': 0, 'tune.humanize': 0, 'tune.flavour': 1, 'tune.character': 1, 'tune.vibrato': 0, 'tune.transpose': 0, 'tune.keep': 1, 'tune.fhold': 1 } },
  { id: 'high-pitch', label: 'd.voc.tHighPitch', set: { 'tune.speed': 8, 'tune.flex': 10, 'tune.humanize': 0, 'tune.flavour': 0, 'tune.character': 2, 'tune.vibrato': 0, 'tune.transpose': 0, 'tune.keep': 0, 'tune.fhold': 1 } },
  { id: 'deep-pitch', label: 'd.voc.tDeepPitch', set: { 'tune.speed': 22, 'tune.flex': 15, 'tune.humanize': 10, 'tune.flavour': 0, 'tune.character': 3, 'tune.vibrato': 0, 'tune.transpose': 0, 'tune.keep': 0, 'tune.fhold': 1 } },
];
export const tuneOn = (f: Fx | undefined) => (f && !f.bypass ? TUNES.find(x => Object.entries(x.set).every(([k, v]) => Math.abs((f.params[k] ?? 0) - v) < 0.05))?.id ?? null : null);
export function setTune(params: Record<string, number>) {
  const m = vocalTarget()?.insert, f = fxOf(m, 'tune'); if (!m || !S.catalog) return;
  if (params["tune.character"] !== undefined) setKeepTune(true);
  const base = f ? asLyricTune(plain(f)) : null;
  const next = base ? { ...base, bypass: false, params: { ...base.params, ...params } } : bare('lyric', allocId(), { ...params, 'tune.detect': 1, mode: 0 });
  void commit([f ? A.fxOp(next) : { op: 'putFx', insertId: m.id, fx: next, index: placeFor(m.fx, 'tune') }], t('d.voc.tune'));
}

// ---- your own: whole chains in the library, the same ones the Mixer's Presets button lists
export const [mine, setMine] = createSignal<FxChainPreset[]>([]);
export async function refreshMine() {
  try { setMine((await be().fxChains()).presets.filter(p => !p.error)); } catch { setMine([]); }
}
export async function saveMine(name: string, overwrite = false): Promise<'ok' | 'exists' | string> {
  const m = vocalTarget()?.insert; if (!m || !name.trim()) return 'ok';
  try { await enqueue(() => Promise.resolve()); await be().fxChainSave(m.id, name.trim(), overwrite); await refreshMine(); say(t('d.voc.saved', { name: name.trim() })); return 'ok'; }
  catch (e) { const x = String(e).replace(/^Error: /, ''); return x.startsWith(ERR_EXISTS) ? 'exists' : x; }
}
export async function loadMine(name: string) {
  const v = vocalTarget(); if (!v) return;
  try { await enqueue(() => Promise.resolve()); await be().fxChainLoad(v.insert.id, name, 'replace'); await resync(); say(v.track.name + ': ' + name); } catch (e) { say(String(e)); }
}

export const openVocal = () => { pickVocal(null); const v = vocalTarget(); if (v) setU('mixSel', v.insert.id); setVocalOpen(true); void refreshMine(); };
export const [vocalOpen, setVocalOpen] = createSignal(false);
