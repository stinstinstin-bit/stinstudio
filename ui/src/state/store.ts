import { fxIn, fxListOf } from '../lib/fxTree';
import { tempoClipChanges } from '../lib/tempoFollow';
// The engine's state, mirrored. Rust owns the project and undo; this store holds the latest
// StateDto plus local optimistic edits (applied immediately so drags feel instant).
//
// Solid 2: the project lives twice. `S.project` is the reactive store the views read; `M` is a
// plain copy of the same data that only this module writes (every edit is applied to both, and an
// engine state is diffed against `M`). `M` gives what Solid 1's `unwrap` gave for free and Solid 2
// has no public equivalent of: the current project as plain objects, read without a proxy per
// field (`rawOf`, `plain`, `plainNotes`, the arrangement listeners, the canvas views). It also lets
// `replaceState` write only what changed, in place, so store items keep their identity and a held
// reference stays live (Solid 2's `reconcile` swaps in the engine's objects instead: a reference
// taken before reads stale data afterwards). `M` never shares an object with the store.
import { $PROXY, createMemo, createRoot, snapshot, untrack } from 'solid-js';
import type { Catalog, Clip, Fx, FxRack, Id, Insert, MidiMap, Op, Project, ProjectMeta, StateDto, TransportDto } from '../api/types';
import { projectEq as same } from '../lib/projectEq';
import { applyOp, applySessionOp, cleanMeta, dropSessionLane, dropSessionSlots, writeClips } from '../lib/applyOps';
import { CC_CURVES, MAX_CC_MAPS, MAX_CC_SMOOTH_MS, MAX_SIG_NUM, MAX_SIG_POINTS, MAX_TEMPO_BPM, MAX_TEMPO_POINTS, MIN_TEMPO_BPM, RESERVED_CCS, SIG_DENS, TOTAL_BEATS } from '../api/types';
import { copyClip } from '../lib/clipOps';
import { promoteAfterRemoval } from '../lib/trackGroups';
import { applyCompOp, compExtent } from '../lib/comp';
import { batch, createSignal, createStore } from '../lib/reactive';
import { audibleInserts, forgetInsert } from '../lib/routing';
import { isDefaultInsertName } from '../lib/mixer';
import { applyNotebookOp } from '../lib/notebook';
import { putMarker, removeMarker } from '../lib/markers';
import { applyGrooveOp } from '../lib/feel';
import { applyPatternOp, copyPattern, followChanges, type FollowReport } from '../lib/pattern';
import { applyTuneEdit } from '../lib/pitch';
import { dropSourcePeaks } from './peaks';
import { restoredFx, restoreTargets } from '../lib/suite';

export interface EngineState {
  ready: boolean;
  project: Project;
  revision: number;
  canUndo: boolean;
  canRedo: boolean;
  undoLabel: string | null;
  redoLabel: string | null;
  transport: TransportDto;
  path: string | null;
  dirty: boolean;
  catalog: Catalog | null;
  /** Comp id → take auditioned instead of the comp (live only). */
  audition: Record<string, Id>;
  /** Clip id → stretch status: being rendered (`''`) or failed (the message). Live only. */
  stretching: Record<string, string>;
  /** Source id → why its audio is not loaded (it plays silence until relinked). */
  missing: Record<string, string>;
  /** Fx id → why its hosted plugin did not load (the slot passes audio through; its data is kept). */
  fxErrors: Record<string, string>;
  /** Plugin effects whose loaded instance has a sidechain input (`StateDto.fxSidechain`). Live only. */
  fxSidechain: Id[];
  /** Automation ids a manual tweak overrode while playing (knobs show the override; re-enable or stop clears). */
  overriddenAutos: Id[];
  /** The app-level global MIDI links (they survive projects; `global-midi-maps.json`).
   * Not part of the project: no undo, no revision, loaded at boot and replaced on set. */
  globalMaps: MidiMap[];
}

const emptyProject = (): Project => ({ version: 2, bpm: 128, tracks: [], inserts: [], patterns: [], sources: [], clips: [], loop: null, nextId: 1 });

export const [S, setS] = createStore<EngineState>({
  ready: false, project: emptyProject(), revision: 0, canUndo: false, canRedo: false, undoLabel: null, redoLabel: null,
  transport: { playing: false, rec: false, monitor: false, metro: false, countIn: true, startBeat: 0, recAudio: true, recNotes: true, recQuantize: 0, recAutomation: true, recAutoLatch: false, recSource: -1 },
  path: null, dirty: false, catalog: null, audition: {}, stretching: {}, missing: {}, fxErrors: {}, fxSidechain: [], overriddenAutos: [], globalMaps: [],
});

/** The project as plain objects, equal to `S.project` (see the header). Read only: never mutate it. */
let M: Project = emptyProject();

function stretchStatus(dto: StateDto): Record<string, string> {
  const out: Record<string, string> = { ...(dto.stretchErrors ?? {}) };
  for (const id of dto.stretching ?? []) out[id] = '';
  return out;
}

/**
 * Bumped on every change to the project (local edit or engine state). Canvas views that draw
 * whole lists (clips, patterns, automations) depend on this one signal instead of subscribing
 * to every field of every item, which cost ~7 ms per clip move on a 1400-clip song.
 */
const [projVersion, setProjVersion] = createSignal(0);
export { projVersion };
/**
 * Like `projVersion`, but not bumped by changes (local edits or engine states) that only touch the
 * mixer, the notebook or the loop range (effects, inserts, lyrics): the arrangement canvases
 * (playlist, pattern editor) skip a full redraw when an effect is added, bypassed or tweaked.
 */
const [arrVersion, setArrVersion] = createSignal(0);
export { arrVersion };
/** For pattern editors that draw from the plain notes and channel settings. */
const [patternDataVersion, setPatternDataVersion] = createSignal(0);
export { patternDataVersion };
const bumpProject = (arrangement: boolean, patternData: boolean) => batch(() => {
  setProjVersion(v => v + 1);
  if (arrangement) setArrVersion(v => v + 1);
  if (patternData) setPatternDataVersion(v => v + 1);
});
const PATTERN_DATA_OPS = new Set<Op['op']>(['putPattern', 'removePattern', 'transformNotes', 'putChannel', 'removeChannel', 'removeSource', 'putGroove', 'removeGroove', 'setGrooveAmount']);
const MIXER_ONLY = new Set<Op['op']>(['putFx', 'removeFx', 'moveFx', 'putInsert', 'removeInsert', 'moveInsert', 'putNotebook']);
/** Not mixer edits, but nothing an arrangement canvas draws from the clip list either: the loop
 *  range is read directly by the views that show it (a loop drag must not redraw every clip). */
const NOT_ARRANGEMENT = new Set<Op['op']>([...MIXER_ONLY, 'setLoop', 'putMarker', 'removeMarker', 'setTempoPoints', 'setSigPoints', 'setCcMaps']);

type ChangedClip = { index: number; before: Clip; after: Clip };

/** A small engine update can reuse the same damage rectangles as a local clip edit. Adding,
 * removing or reordering clips (z-order), or editing comp lanes, needs the full redraw path. */
function clipChanges(before: Clip[], after: Clip[]): ChangedClip[] | undefined {
  if (before.length !== after.length) return;
  const changes: ChangedClip[] = [];
  for (let i = 0; i < before.length; i++) {
    const a = before[i], b = after[i];
    if (a.id !== b.id) return;
    if (same(a, b)) continue;
    if (a.kind === 'comp' || b.kind === 'comp' || changes.length === 16) return;
    changes.push({ index: i, before: a, after: b });
  }
  return changes;
}

/**
 * Told about every arrangement change before it is applied: the local ops (with the project as it
 * is before them, plain), or `null` when the whole project was replaced from the engine. The
 * playlist uses it to repaint only the clips an edit touched instead of the whole view.
 */
export type ArrangementListener = (ops: readonly Op[] | null, before: Project, changedClips?: readonly ChangedClip[]) => void;
const arrListeners = new Set<ArrangementListener>();
export function onArrangementChange(f: ArrangementListener): () => void {
  arrListeners.add(f);
  return () => { arrListeners.delete(f); };
}
const tellArrangement = (ops: readonly Op[] | null, changedClips?: readonly ChangedClip[]) => {
  if (!arrListeners.size) return;
  for (const f of arrListeners) f(ops, M, changedClips);
};

// ---- plain copies ----
type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => v !== null && typeof v === 'object';
const isProxy = (v: unknown): boolean => isObj(v) && !!(v as Record<symbol, unknown>)[$PROXY];

/**
 * An item of `M` and where it is in the project: `list[i]`, or `list[i][sub][j]` for an effect or a
 * take (the same place in `S.project` holds its store proxy). Flat fields, no array per item: the
 * index is rebuilt on the first lookup after every edit (a drag frame).
 */
interface Indexed { r: object; list: string; i: number; sub: string | null; j: number }
/**
 * Project items by id: rebuilt on the first lookup after a change of `M`. New ids come from one
 * counter (`nextId`), but a project can still use one id in several lists (the engine's demo song
 * numbers its patterns, clips and inserts from 1 each), so an id can hold several places.
 */
let byId: Map<Id, Indexed | Indexed[]> | null = null;
/**
 * Store proxy of a project item → its object in `M`, filled by `rawOf` once the proxy was found at
 * that object's place in `S.project` (so a hit needs no check). Valid while `M` is unchanged: it is
 * dropped with the id index by `mChanged`, which every writer of `M` calls.
 */
let rawCache = new WeakMap<object, object>();
/** `M` (and the store's project) change: the id index and the `rawOf` cache are stale. */
function mChanged(): void {
  byId = null;
  rawCache = new WeakMap();
}
function idIndex(): Map<Id, Indexed | Indexed[]> {
  if (byId) return byId;
  const m = new Map<Id, Indexed | Indexed[]>();
  const add = (xs: readonly { id: Id }[] | undefined, list: string, i = -1, sub: string | null = null) => {
    if (xs) for (let k = 0; k < xs.length; k++) {
      const e: Indexed = sub ? { r: xs[k], list, i, sub, j: k } : { r: xs[k], list, i: k, sub, j: -1 };
      const was = m.get(xs[k].id);
      m.set(xs[k].id, was === undefined ? e : Array.isArray(was) ? (was.push(e), was) : [was, e]);
    }
  };
  add(M.tracks, 'tracks'); add(M.inserts, 'inserts'); M.inserts.forEach((ins, i) => add(ins.fx, 'inserts', i, 'fx'));
  add(M.patterns, 'patterns'); add(M.sources, 'sources'); add(M.clips, 'clips');
  add(M.automations, 'automations'); add(M.channels, 'channels'); add(M.notebook?.pages, 'notebook.pages');
  if (M.comps) { add(M.comps, 'comps'); M.comps.forEach((c, i) => add(c.takes, 'comps', i, 'takes')); }
  return (byId = m);
}
/** The store proxy at an indexed item's place in `S.project` (read untracked by the caller). */
function storeAt(e: Indexed): unknown {
  const p = S.project as unknown as Obj;
  const xs = (e.list === 'notebook.pages' ? (p.notebook as Obj | undefined)?.pages : p[e.list]) as Obj[] | undefined;
  const x = xs?.[e.i];
  return e.sub ? (x?.[e.sub] as Obj[] | undefined)?.[e.j] : x;
}
const sameKeys = (a: object, b: object) => {
  const ka = Object.keys(a), kb = Object.keys(b);
  return ka.length === kb.length && ka.every(k => k in b);
};

/**
 * The plain, current data behind store data (Solid 1's `unwrap`): `S.project` and its items with
 * an id come from `M` without a copy (read only: never mutate them); anything else in a store is
 * copied (`snapshot`, a walk of it); plain data comes back as is. Does not track.
 * A project item's proxy seen before (and `S.project`) is a WeakMap hit until the next change.
 */
export function rawOf<T>(x: T): T {
  if (!isObj(x)) return x;
  const hit = rawCache.get(x);
  if (hit) return hit as T;
  if (!isProxy(x)) return x;
  return untrack(() => {
    if ((x as unknown) === S.project) { rawCache.set(x, M); return M as T; }
    const id = (x as Obj).id;
    if (typeof id === 'number') {
      const hit = idIndex().get(id);
      const es = hit === undefined ? [] : Array.isArray(hit) ? hit : [hit];
      // the store's own item at one of the id's places: certain, and cached
      for (const e of es) if (Array.isArray(e.r) === Array.isArray(x) && storeAt(e) === x) { rawCache.set(x, e.r); return e.r as T; }
      // not where the item is (another store holding a copy, or a mirror out of step): the
      // check this had before the cache, and never cached
      for (const e of es) if (Array.isArray(e.r) === Array.isArray(x) && sameKeys(e.r, x as object)) return e.r as T;
    }
    // a list of items with ids (clips, tracks): each from `M`; else one copy (notes, points)
    if (Array.isArray(x) && x.length && typeof (x[0] as Obj | undefined)?.id === 'number') return x.map(rawOf) as T;
    return snapshot(x);
  });
}

/**
 * A plain deep copy (JSON semantics) of store data or of anything built from it. Store data is
 * copied from `M` (the native fast path, instead of a proxy trap and a tracked read per field:
 * ~0.5 s per drag on a 2000-note pattern); a fresh container that holds proxies is unwrapped item
 * by item.
 */
export function plain<T>(v: T): T {
  if (v === undefined) return v;
  const r = rawOf(v);
  return JSON.parse(r !== v ? JSON.stringify(r) : JSON.stringify(v, (_k, x) => rawOf(x)));
}

/** A copy of notes (flat objects) taken from the store or built from its notes: a spread per note, ~10× faster than `plain`. */
export function plainNotes<T extends object>(notes: readonly T[]): T[] {
  return rawOf(notes).map(n => ({ ...rawOf(n) }));
}

// ---- ids ----
let localNext = 1;
/** Allocate a new id (project.nextId, increased locally). */
export function allocId(): Id {
  const id = Math.max(localNext, M.nextId);
  localNext = id + 1;
  return id;
}

// ---- replacing from the engine ----
/** A copy for the store: an object handed to it must never be one of `M`'s. */
function own<T>(v: T): T {
  if (!isObj(v)) return v;
  if (Array.isArray(v)) {
    const n = v.length, out = new Array(n);
    for (let i = 0; i < n; i++) out[i] = own(v[i]);
    return out as unknown as T;
  }
  if (ArrayBuffer.isView(v)) return structuredClone(v);
  const out: Obj = {};
  for (const k in v) out[k] = own(v[k]);
  return out as unknown as T;
}
/**
 * Write into the draft `d[key]` what changed from `prev` (what it holds, as plain data) to `next`:
 * Solid 1's `reconcile(next, { key: 'id', merge: true })`. Objects with the same id (or both
 * without one) are merged in place, so they keep their identity; arrays of items with ids are
 * reordered by id; anything else is replaced. Only changed leaves are written (and notify).
 */
function mergeInto(d: Obj, key: string | number, prev: unknown, next: unknown): void {
  if (prev === next) return;
  if (!isObj(prev) || !isObj(next) || Array.isArray(prev) !== Array.isArray(next) || (!Array.isArray(next) && prev.id !== next.id)) {
    if (next === undefined) delete d[key]; else d[key] = own(next);
    return;
  }
  let dd: Obj | undefined;
  const draft = () => (dd ??= d[key] as Obj);
  if (Array.isArray(next)) {
    const p = prev as unknown as unknown[], n = next as unknown[];
    let aligned = p.length === n.length;
    if (aligned) for (let i = 0; i < n.length; i++) { const a = p[i], b = n[i]; if (isObj(a) && isObj(b) && a.id !== b.id) { aligned = false; break; } }
    const keyed = !aligned && n.length > 0 && n.every(x => isObj(x) && x.id != null);
    if (!keyed) {
      // positional (Solid 1 too, when the items have no ids): merge the common part, then grow or cut
      const common = Math.min(p.length, n.length);
      for (let i = 0; i < common; i++) if (p[i] !== n[i] && !same(p[i], n[i])) mergeInto(draft(), i, p[i], n[i]);
      if (n.length > p.length) for (let i = p.length; i < n.length; i++) (draft() as unknown as unknown[])[i] = own(n[i]);
      else if (n.length < p.length) (draft() as unknown as unknown[]).length = n.length;
      return;
    }
    // keyed: items keep their store identity by id, in the new order
    const at = new Map<unknown, number>();
    p.forEach((x, i) => { if (isObj(x) && x.id != null && !at.has(x.id)) at.set(x.id, i); });
    const dArr = draft() as unknown as unknown[];
    const order = n.map(x => at.get((x as Obj).id));
    d[key] = n.map((x, i) => (order[i] !== undefined ? dArr[order[i]!] : own(x)));
    dd = undefined;
    n.forEach((x, i) => { const j = order[i]; if (j !== undefined && !same(p[j], x)) mergeInto(draft(), i, p[j], x); });
    return;
  }
  for (const k of Object.keys(next)) { const a = prev[k], b = next[k]; if (a !== b && !same(a, b)) mergeInto(draft(), k, a, b); }
  for (const k of Object.keys(prev)) if (next[k] === undefined && prev[k] !== undefined) delete draft()[k];
}
/** Replace the transport or a live-only map (`audition`, `missing`, ...) in place, its removed keys too. */
function setLive<K extends 'transport' | 'audition' | 'stretching' | 'missing' | 'fxErrors' | 'fxSidechain' | 'overriddenAutos'>(key: K, next: EngineState[K]) {
  const prev = untrack(() => snapshot(S[key]));
  if (!same(prev, next)) setS(d => { mergeInto(d as unknown as Obj, key, prev, next); });
}
function setMeta(dto: StateDto) {
  setS({ revision: dto.revision, canUndo: dto.canUndo, canRedo: dto.canRedo, undoLabel: dto.undoLabel ?? null, redoLabel: dto.redoLabel ?? null, path: dto.path, dirty: dto.dirty, ready: true });
  setLive('transport', dto.transport);
  setLive('audition', dto.audition ?? {});
  setLive('stretching', stretchStatus(dto));
  setLive('missing', dto.missing ?? {});
  setLive('fxErrors', dto.fxErrors ?? {});
  setLive('fxSidechain', dto.fxSidechain ?? []);
  setLive('overriddenAutos', dto.overriddenAutos ?? []);
}

/** Project fields no arrangement canvas draws from (what `NOT_ARRANGEMENT` ops change, and the id counter). */
const NOT_ARRANGEMENT_KEYS = new Set<string>(['inserts', 'notebook', 'loop', 'nextId', 'tempoPoints', 'ccMaps'] satisfies (keyof Project)[]);

export function replaceState(dto: StateDto) {
  const old = M as unknown as Obj, next = dto.project as unknown as Obj;
  // Most engine states are the reply to an edit already applied here, or carry only a mixer change:
  // only the fields that differ are merged and announced, so the arrangement canvases are not
  // redrawn in full (and nothing re-runs) for a state that does not change what they draw.
  const changed: string[] = [];
  for (const k of new Set([...Object.keys(old), ...Object.keys(next)])) if (old[k] !== next[k] && !same(old[k], next[k])) changed.push(k);
  const arrangement = changed.some(k => !NOT_ARRANGEMENT_KEYS.has(k));
  const changedClips = changed.length === 1 && changed[0] === 'clips' ? clipChanges(M.clips, dto.project.clips) : undefined;
  if (arrangement) tellArrangement(null, changedClips);
  // a relink (or its undo) gives a source other audio under the same id: its waveform is redrawn
  const was = new Map(M.sources.map(s => [s.id, s.path]));
  for (const s of dto.project.sources) { const p = was.get(s.id); if (p != null && p !== s.path) dropSourcePeaks(s.id); }
  mChanged();
  // `M` keeps its own objects where nothing changed: what was read from it (a canvas's lookup
  // tables, kept while `arrVersion` holds) stays current, and the previous project is not kept alive
  const kept: Obj = { ...next };
  for (const k of Object.keys(old)) if (!changed.includes(k)) kept[k] = old[k];
  M = kept as unknown as Project;
  batch(() => {
    if (changedClips) {
      // The scan above already proved every other clip equal and at the same index.
      setS(d => {
        const clips = d.project.clips as unknown as Obj;
        for (const c of changedClips) mergeInto(clips, c.index, c.before, c.after);
      });
    } else if (changed.length) {
      setS(d => { const p = d.project as unknown as Obj; for (const k of changed) mergeInto(p, k, old[k], next[k]); });
    }
    mChanged(); // nothing cached while the store was half merged
    if (changed.length) bumpProject(arrangement, changed.includes('patterns') || changed.includes('channels'));
    setMeta(dto);
  });
  localNext = Math.max(localNext, dto.project.nextId);
}

/** Everything but the project (whose edits are already applied locally). */
export function replaceMeta(dto: StateDto) {
  batch(() => setMeta(dto));
  localNext = Math.max(localNext, dto.project.nextId);
}

// ---- optimistic local application (mutates in place so identities and signals stay fine-grained) ----
/** Resolve each edited clip once against the plain mirror. Only write changed fields
 * through Solid, including deletions when an edit resets an optional property. */
function putClips(draft: Project, clips: Clip[]) {
  writeClips(M.clips, clips, (clip, i) => {
    if (i < 0) {
      draft.clips.push(copyClip(clip));
      M.clips.push(copyClip(clip));
    } else {
      const current = M.clips[i] as unknown as Obj, next = clip as unknown as Obj;
      const target = draft.clips[i] as unknown as Obj;
      for (const k in current) if (!(k in next)) { delete target[k]; delete current[k]; }
      for (const k in next) if (!same(current[k], next[k])) {
        target[k] = own(next[k]);
        current[k] = own(next[k]);
      }
    }
    if (clip.id >= M.nextId) draft.nextId = M.nextId = clip.id + 1;
  });
}

type NoteOp = Extract<Op, { op: 'putPattern' | 'transformNotes' }>;

/** Fit, transform and follow clips once on plain data. The draft gets its own detached
 * notes while the pattern object and unchanged metadata stay live for Browser rows. */
function editPattern(draft: Project, op: NoteOp) {
  const id = op.op === 'putPattern' ? op.pattern.id : op.pattern;
  const i = M.patterns.findIndex(p => p.id === id);
  const { notes: _oldNotes, ...before } = M.patterns[i] ?? {};
  if (op.op === 'putPattern') applyPatternOp(M, op, false);
  else {
    try { applyOp(M, op); } catch { return; } // the engine reports a refused transform
  }
  if (draft.nextId !== M.nextId) draft.nextId = M.nextId;
  if (i < 0) {
    draft.patterns.push(copyPattern(M.patterns[M.patterns.length - 1]));
    return;
  }
  const { notes, ...after } = M.patterns[i];
  draft.patterns[i].notes = notes.map(n => ({ ...n }));
  mergeInto(draft.patterns as unknown as Obj, i, before, after);
  if (before.len !== after.len) M.clips.forEach((c, j) => {
    if (c.kind === 'pat' && c.ref === id) draft.clips[j].len = c.len;
  });
}

/** The next free id is past an effect's own and those of all it holds. */
function bumpFx(p: Project, f: Fx) {
  for (const id of [f.id, ...(f.rack?.chains ?? []).flatMap(c => [c.id, ...c.fx.map(x => x.id)])]) if (id >= p.nextId) p.nextId = id + 1;
}

/** The rack of `src` into `dst`: chains and effects that stay keep their objects, so an open window's rows stay too. */
function assignRack(dst: Fx, src: Fx) {
  if (!src.rack) { if (dst.rack) delete dst.rack; return; }
  const a = dst.rack, b = src.rack;
  const shape = (r: FxRack) => r.chains.map(c => c.id + ':' + c.fx.map(f => f.id).join()).join('|');
  if (!a || shape(a) !== shape(b)) { dst.rack = clone(b); return; }
  if (JSON.stringify(a.macros) !== JSON.stringify(b.macros)) { if (b.macros) a.macros = clone(b.macros); else delete a.macros; }
  if (JSON.stringify(a.variations) !== JSON.stringify(b.variations)) { if (b.variations?.length) a.variations = clone(b.variations); else delete a.variations; }
  b.chains.forEach((c, i) => {
    const d = a.chains[i];
    if (d.name !== c.name) { if (c.name) d.name = c.name; else delete d.name; }
    if (d.vol !== c.vol) d.vol = c.vol;
    if (d.pan !== c.pan) d.pan = c.pan;
    if (!!d.muted !== !!c.muted) { if (c.muted) d.muted = true; else delete d.muted; }
    c.fx.forEach((f, k) => assignFx(d.fx[k], f));
  });
}

function assignFx(dst: Fx, src: Fx) {
  assignRack(dst, src);
  if (dst.bypass !== src.bypass) dst.bypass = src.bypass;
  if ((dst.mix ?? 1) !== (src.mix ?? 1)) dst.mix = src.mix ?? 1;
  if (dst.preset !== src.preset) dst.preset = src.preset ?? null;
  for (const k of Object.keys(src.params)) if (dst.params[k] !== src.params[k]) dst.params[k] = src.params[k];
  for (const k of Object.keys(dst.params)) if (!(k in src.params)) delete dst.params[k];
  if (src.bands) {
    if (!dst.bands || dst.bands.length !== src.bands.length) dst.bands = src.bands.map(b => ({ ...b }));
    else src.bands.forEach((b, i) => {
      const d = dst.bands![i];
      if (d.on !== b.on) d.on = b.on; if (d.type !== b.type) d.type = b.type; if (d.f !== b.f) d.f = b.f; if (d.g !== b.g) d.g = b.g; if (d.q !== b.q) d.q = b.q;
      if (d.slope !== b.slope) d.slope = b.slope; if (d.place !== b.place) d.place = b.place;
      const dd = d.dynamic ?? null, sd = b.dynamic ?? null;
      if (!sd) { if (dd) d.dynamic = null; } else if (!dd || dd.range !== sd.range || dd.thr !== sd.thr) d.dynamic = { ...sd };
    });
  }
  if (src.plugin) dst.plugin = { ...src.plugin };
  // Warp maps: a drawn stroke shows (and is the base of the next edit) before the engine answers
  if (src.maps && JSON.stringify(dst.maps ?? null) !== JSON.stringify(src.maps)) dst.maps = structuredClone(src.maps);
}
const clone = <T,>(v: T): T => structuredClone(v);

type OtherOp = Exclude<Op, NoteOp | { op: 'putClips' }>;
/** Other ops run on each project in order, first the draft and then the plain mirror. */
function applyInPlace(p: Project, op: OtherOp, raw: Project = p) {
  switch (op.op) {
    case 'removeClips': { const s = new Set(op.ids); p.clips = p.clips.filter(c => !s.has(c.id)); return; }
    case 'putTrack': {
      const t = p.tracks.find(x => x.id === op.track.id);
      if (t) Object.assign(t, op.track); else p.tracks.push(clone(op.track));
      if (op.track.id >= p.nextId) p.nextId = op.track.id + 1;
      return;
    }
    case 'removeTrack': {
      // engine semantics (applyOps ported): clips on the track go, clips below it shift up
      const idx = p.tracks.findIndex(t => t.id === op.id);
      if (idx < 0 || p.tracks.length === 1) return; // refused: the engine's reply resyncs
      const [gone] = p.tracks.splice(idx, 1);
      promoteAfterRemoval(p.tracks, idx, gone);
      p.clips = p.clips.filter(c => c.track !== idx);
      for (const c of p.clips) if (c.track > idx) c.track -= 1;
      dropSessionLane(p, idx);
      return;
    }
    case 'putInsert': {
      const m = p.inserts.find(x => x.id === op.insert.id);
      const { fx, ...rest } = op.insert;
      // the engine writes no `sends` / `master` for an unrouted insert: their absence resets them
      if (m) Object.assign(m, { sends: undefined, master: undefined }, rest); else p.inserts.push({ ...clone(rest), fx: clone(fx.filter(f => f.type !== 'plugin')) } as Insert);
      if (op.insert.id >= p.nextId) p.nextId = op.insert.id + 1;
      return;
    }
    case 'removeInsert':
      p.inserts = p.inserts.filter(m => m.id !== op.id);
      forgetInsert(p, op.id);
      for (const t of p.tracks) if (t.insert === op.id) t.insert = 0;
      for (const c of p.clips) if (c.insert === op.id) c.insert = null;
      return;
    case 'moveInsert': {
      const from = p.inserts.findIndex(m => m.id === op.id); if (from <= 0 || !Number.isInteger(op.to)) return; // refused: the engine's reply resyncs
      const to = Math.min(Math.max(op.to, 1), p.inserts.length - 1);
      if (from !== to) { const [m] = p.inserts.splice(from, 1); p.inserts.splice(to, 0, m); }
      return;
    }
    case 'putFx': {
      for (const m of p.inserts) {
        const f = fxIn(m, op.fx.id);
        if (f) { assignFx(f, op.fx); bumpFx(p, op.fx); return; }
      }
      const m = p.inserts.find(x => x.id === op.insertId); if (!m) return;
      m.fx.splice(Math.min(op.index ?? m.fx.length, m.fx.length), 0, clone(op.fx));
      bumpFx(p, op.fx);
      return;
    }
    case 'removeFx': for (const m of p.inserts) { const list = fxListOf(m, op.fxId); if (list) list.splice(list.findIndex(f => f.id === op.fxId), 1); } return;
    case 'restoreFx': for (const m of p.inserts) {
      const list = fxListOf(m, op.fxId); if (!list) continue;
      const i = list.findIndex(f => f.id === op.fxId), back = restoredFx(list[i]);
      if (back) { restoreTargets(p.automations ?? [], op.fxId, back.type); list.splice(i, 1, back); return; }
    } return;
    case 'moveFx': {
      const list = p.inserts.map(m => fxListOf(m, op.fxId)).find(l => l); if (!list) return;
      const i = list.findIndex(f => f.id === op.fxId), to = Math.min(op.to, list.length - 1);
      if (i === to) return;
      const [f] = list.splice(i, 1); list.splice(to, 0, f);
      return;
    }
    case 'putChannel': case 'removeChannel':
      applyPatternOp(p, op, false);
      if (op.op === 'removeChannel') for (const t of p.tracks) if (t.instrument === op.id) delete t.instrument;
      return;
    case 'putSource': { const s = p.sources.find(x => x.id === op.source.id); if (s) { s.name = op.source.name; s.color = op.source.color; } return; }
    case 'putComp': case 'removeComp': applyCompOp(p, op, false); return;
    case 'removeSource':
      applyCompOp(p, op, false);
      applyPatternOp(p, op, false);
      p.sources = p.sources.filter(s => s.id !== op.id);
      p.clips = p.clips.filter(c => !(c.kind === 'audio' && c.ref === op.id));
      dropSessionSlots(p, c => c.kind === 'audio' && c.ref === op.id);
      return;
    case 'putNotebook': applyNotebookOp(p, op.notebook, false); return;
    // refused (a bad position or name): left to the engine's reply, like the other ports
    case 'putMarker': try { putMarker(p, op.marker); } catch { /* the reply resyncs */ } return;
    case 'removeMarker': try { removeMarker(p, op.id); } catch { /* already gone */ } return;
    // the knob edits the constant case: the map goes now, like the engine's SetBpm
    case 'setBpm':
      try {
        for (const [i, clip] of tempoClipChanges(raw, op.bpm)) {
          // Only timing changes; don't copy the source's nested tune data into the reactive draft.
          p.clips[i].len = clip.len;
          p.clips[i].offset = clip.offset;
          if (clip.stretch == null) delete p.clips[i].stretch; else p.clips[i].stretch = clip.stretch;
        }
      } catch { return; } // the engine reports the rejected edit
      p.bpm = op.bpm; delete p.tempoPoints; return;
    case 'setLoop': p.loop = op.loop ? { ...op.loop } : null; return;
    case 'setMaskIgnore': {
      const out: [Id, Id][] = [];
      for (const q of op.pairs) { const r: [Id, Id] = [Math.min(q[0], q[1]), Math.max(q[0], q[1])]; if (r[0] !== r[1] && !out.some(x => x[0] === r[0] && x[1] === r[1])) out.push(r); }
      if (out.length) p.maskIgnore = out; else delete p.maskIgnore;
      return;
    }
    case 'setKey': p.key = op.key; p.scale = op.scale ?? 1; return;
    case 'setCcMaps': {
      // a refused binding (over the cap, a reserved CC) is left to the engine's reply; the
      // rest mirrors the op applier: non-finite endpoints read as the default full range,
      // each end clamped with an inverted pair kept (min > max is the manager's swap — a
      // local copy that un-inverts would flip the row back and poison a queued edit), one
      // map per CC (last wins), omit when empty
      if (op.maps.length > MAX_CC_MAPS) return;
      const out: MidiMap[] = [];
      for (const m of op.maps) {
        if (!Number.isInteger(m.cc) || m.cc < 0 || m.cc > 127 || RESERVED_CCS.includes(m.cc)) return;
        const a = Number.isFinite(m.min) ? m.min : 0;
        const b = Number.isFinite(m.max) ? m.max : 1;
        // what the engine refuses (the whole op), the optimistic copy does not take either
        if (m.timeMs !== undefined && (!Number.isInteger(m.timeMs) || m.timeMs < 0)) return;
        if (m.curve !== undefined && !CC_CURVES.includes(m.curve)) return;
        const timeMs = Math.min(m.timeMs ?? 0, MAX_CC_SMOOTH_MS);
        // the defaults ride along: the optimistic copy matches what the engine replies
        const norm: MidiMap = { ...clone(m), curve: m.curve ?? 'linear', min: Math.min(Math.max(a, 0), 1), max: Math.min(Math.max(b, 0), 1), timeMs };
        const at = out.findIndex(x => x.cc === m.cc);
        if (at >= 0) out[at] = norm; else out.push(norm);
      }
      if (out.length) p.ccMaps = out; else delete p.ccMaps;
      return;
    }
    case 'putAutomation': {
      const a = clone(op.automation); a.points.sort((x, y) => x.t - y.t);
      if (!p.automations) p.automations = [];
      const x = p.automations.find(q => q.id === a.id);
      if (x) { x.name = a.name; x.color = a.color; x.target = a.target; x.points = a.points; } else p.automations.push(a);
      if (a.id >= p.nextId) p.nextId = a.id + 1;
      return;
    }
    case 'markClipPatterns': {
      const ids = [...new Set([...(p.stin?.clipPatterns ?? []), ...op.ids])].sort((a, b) => a - b);
      p.stin = { ...(p.stin ?? {}), clipPatterns: ids };
      return;
    }
    case 'removePattern':
      p.patterns = p.patterns.filter(x => x.id !== op.id);
      if (p.stin?.clipPatterns?.includes(op.id)) p.stin = { ...p.stin, clipPatterns: p.stin.clipPatterns.filter(x => x !== op.id) };
      p.clips = p.clips.filter(c => !(c.kind === 'pat' && c.ref === op.id));
      dropSessionSlots(p, c => c.kind === 'pat' && c.ref === op.id);
      // a harmony channel outlives its melody as an ordinary channel (as the engine does)
      for (const c of p.channels ?? []) if (c.harmonyOf === op.id) delete c.harmonyOf;
      return;
    case 'removeAutomation':
      p.automations = (p.automations ?? []).filter(a => a.id !== op.id);
      p.clips = p.clips.filter(c => !(c.kind === 'auto' && c.ref === op.id));
      return;
    // the Session grid (applyOps' port of the engine); a refused edit is left to the engine's reply
    // Pulse's kits and grooves are built by the engine: its reply reconciles the project
    case 'pulseKit': case 'pulseGroove': return;
    // Keystone's styles and printed notes too; a row edit is mirrored here
    case 'keystoneStyle': case 'keystoneNotes': return;
    case 'putKeystone': {
      const k = { ...(p.stin?.keystone ?? {}) };
      if (op.keystone) k[String(op.chanId)] = op.keystone; else delete k[String(op.chanId)];
      p.stin = { ...(p.stin ?? {}), keystone: k };
      return;
    }
    case 'putSessionSlots': case 'removeSessionSlots': case 'putScene': case 'removeScene': case 'moveScene': case 'setLaunchQuantize':
      try { applySessionOp(p, op); } catch { /* the reply resyncs */ }
      return;
    case 'putGroove': case 'removeGroove': case 'setGrooveAmount':
      try { applyGrooveOp(p, op); } catch { /* the reply resyncs */ }
      return;
    case 'setStyleLink': {
      // the Style macros' knob values show at once while a macro moves
      const st = { ...(p.stin ?? {}) };
      if (op.link) st.style = op.link; else delete st.style;
      p.stin = st;
      return;
    }
    case 'editTune': {
      // the engine's own semantics (tune_edit.rs, ported): an edit it would refuse is left to its reply to undo
      const c = p.clips.find(x => x.id === op.clip); if (!c || c.kind !== 'audio') return;
      try { c.tune = applyTuneEdit(c.tune, op.edit); } catch { /* refused: the engine's reply resyncs */ }
      return;
    }
    case 'setTempoPoints': {
      // the same normalization as `applyOps`, so the optimistic mirror matches the accepted
      // project until the reconcile; too many points is refused there — left to the reply
      if (op.points.length > MAX_TEMPO_POINTS) return;
      const pts = op.points
        .map(x => ({ beat: Math.min(Math.max(x.beat, 0), TOTAL_BEATS), bpm: Math.min(Math.max(x.bpm, MIN_TEMPO_BPM), MAX_TEMPO_BPM), ramp: x.ramp ?? false }))
        .sort((x, y) => x.beat - y.beat);
      if (!pts.length) delete p.tempoPoints;
      else p.tempoPoints = pts;
      return;
    }
    case 'setSigPoints': {
      // the same normalization as `applyOps` (and `compiledSig`): the optimistic mirror
      // matches the accepted project until the reconcile
      if (op.points.length > MAX_SIG_POINTS) return;
      const pts = op.points
        .map(x => ({ beat: Math.min(Math.max(x.beat, 0), TOTAL_BEATS), num: Math.min(Math.max(Math.round(x.num), 1), MAX_SIG_NUM), den: SIG_DENS.includes(x.den) ? x.den : 4 }))
        .sort((x, y) => x.beat - y.beat);
      if (!pts.length) delete p.sigPoints;
      else p.sigPoints = pts;
      // a pattern keeps its own stored bar: the map changes nothing about its length
      return;
    }
    case 'setProjectMeta': {
      // the same trim as `applyOps` (and the engine): the optimistic mirror matches the
      // accepted project until the reconcile, unset fields omitted like the engine's serde
      const meta: ProjectMeta = {};
      for (const [k, v] of [['title', op.meta.title], ['creator', op.meta.creator], ['license', op.meta.license]] as const) {
        const c = cleanMeta(v);
        if (c) meta[k] = c;
      }
      if (!meta.title && !meta.creator && !meta.license) delete p.meta;
      else p.meta = meta;
      return;
    }
    default: {
      // a new Op kind must be applied optimistically too, or its edit stalls until the reconcile
      const exhaustive: never = op;
      return exhaustive;
    }
  }
}

/** Ops whose application copies everything it keeps (the others are copied for the store: `M` must not share objects with it). */
const SELF_COPYING = new Set<Op['op']>(['removeClips', 'removeTrack', 'putChannel', 'removeChannel', 'removeInsert', 'moveInsert', 'removeFx', 'moveFx', 'removeSource', 'removeComp', 'removePattern', 'removeAutomation', 'setBpm', 'setTempoPoints', 'setSigPoints', 'setCcMaps', 'setLoop', 'setKey', 'putAutomation', 'putMarker', 'removeMarker']);
const copyOp = (op: OtherOp): OtherOp => {
  if (SELF_COPYING.has(op.op)) return op;
  try { return structuredClone(op); } catch { return plain(op); } // an op holding store proxies
};

/**
 * Told when a local edit changed a pattern's length and with it the Playlist clips that show it
 * (they follow it, or stop at the next clip): the edit may come from a view that hides the Playlist.
 */
export type FollowListener = (reports: FollowReport[]) => void;
const followListeners = new Set<FollowListener>();
export function onPatternFollow(f: FollowListener): () => void {
  followListeners.add(f);
  return () => { followListeners.delete(f); };
}
/** The patterns whose notes or length `ops` may change, with their length now; null if none. */
function patternLens(ops: readonly Op[]): Map<Id, number> | null {
  let out: Map<Id, number> | null = null;
  for (const op of ops) {
    const id = op.op === 'putPattern' ? op.pattern.id : op.op === 'transformNotes' ? op.pattern : null;
    const pt = id == null ? undefined : M.patterns.find(x => x.id === id);
    if (pt && !out?.has(pt.id)) (out ??= new Map()).set(pt.id, pt.len);
  }
  return out;
}

export function applyLocal(ops: Op[]) {
  if (!ops.length) return;
  const arrangement = ops.some(op => !NOT_ARRANGEMENT.has(op.op));
  if (arrangement) tellArrangement(ops);
  // the length of the clips of edited patterns, to say which ones the edit resized
  const lens = followListeners.size ? patternLens(ops) : null;
  const clipLens = lens && new Map(M.clips.filter(c => c.kind === 'pat' && lens.has(c.ref)).map(c => [c.id, c.len]));
  // one batch: memos that follow `arrVersion` are current before any effect of the edit runs
  batch(() => {
    mChanged();
    setS(d => {
      for (const op of ops) {
        if (op.op === 'putClips') putClips(d.project, op.clips);
        else if (op.op === 'putPattern' || op.op === 'transformNotes') editPattern(d.project, op);
        else {
          applyInPlace(d.project, copyOp(op), M);
          applyInPlace(M, op);
        }
      }
    });
    mChanged(); // nothing cached while the edit was half applied
    bumpProject(arrangement, ops.some(op => PATTERN_DATA_OPS.has(op.op)));
    setS('dirty', true);
  });
  if (lens && clipLens!.size) {
    const reports = followChanges(lens, clipLens!, M);
    if (reports.length) for (const f of followListeners) f(reports);
  }
}

// ---- lookups ----
/** Shared by every lane header / mixer strip (each one walked the whole list per update). */
export const anyTrackSolo = createRoot(() => createMemo(() => S.project.tracks.some(t => t.solo)));
export const anyInsertSolo = createRoot(() => createMemo(() => S.project.inserts.some(x => x.id !== 0 && x.solo)));
/** The inserts heard (mute, and solo along the routing: lib/routing.ts). */
export const heardInserts = createRoot(() => createMemo(() => audibleInserts(S.project)));
export function findFx(fxId: Id): { m: Insert; f: Fx } | null {
  for (const m of S.project.inserts) { const f = fxIn(m, fxId); if (f) return { m, f }; }
  return null;
}
export const insertById = (id: Id) => S.project.inserts.find(m => m.id === id);
export const srcOf = (c: Clip) => c.kind === 'pat' ? S.project.patterns.find(p => p.id === c.ref) : c.kind === 'auto' ? S.project.automations?.find(a => a.id === c.ref) : c.kind === 'comp' ? S.project.comps?.find(a => a.id === c.ref) : S.project.sources.find(s => s.id === c.ref);
export const autoById = (id: Id) => S.project.automations?.find(a => a.id === id);
export const spb = () => 60 / S.project.bpm;
export function srcLenBeats(kind: Clip['kind'], ref: Id): number {
  if (kind === 'pat') return S.project.patterns.find(p => p.id === ref)?.len ?? 4;
  if (kind === 'comp') { const cp = S.project.comps?.find(x => x.id === ref); return cp ? compExtent(cp)[1] : 4; }
  if (kind === 'auto') return Infinity; // an envelope holds its last value: auto clips can be any length
  const s = S.project.sources.find(x => x.id === ref);
  return s ? s.dur / spb() : 4;
}
/** How long clip `c` can be, in beats: its source as the clip plays it (audio stretched). */
export function clipSrcLen(c: Clip): number {
  return srcLenBeats(c.kind, c.ref) * (c.kind === 'audio' ? c.stretch ?? 1 : 1);
}
export function insName(m: Insert): string {
  const i = S.project.inserts.indexOf(m);
  // a default name ("Insert 7") is the number it was given: after a move it would name another place
  return m.id === 0 ? 'Master' : 'Ins ' + i + ' · ' + (isDefaultInsertName(m.name) || !m.name.trim() ? 'Insert ' + i : m.name);
}
export function setTransport(t: Partial<TransportDto>) { setS('transport', t); }
