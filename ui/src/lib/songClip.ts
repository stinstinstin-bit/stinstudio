// Copied notes and clips as they travel between two running copies of the app (the system
// clipboard, app/src/song_clipboard.rs). What arrives is untrusted: `parseSongClip` takes only
// what it knows, field by field, and `planClips` turns foreign clips into ops for this song.
import { FAMILY } from './color';
import { TOTAL_BEATS, type CcLane, type Channel, type Clip, type Comp, type Id, type Note, type Op, type Pattern, type Project, type Source, type Take } from '../api/types';
import { tempoClipChanges } from './tempoFollow';

const APP = 'stinstudio-clip', VERSION = 1;
const MAX_NOTES = 60_000, MAX_CLIPS = 10_000, MAX_REFS = 4096, NAME_MAX = 200, LYRIC_MAX = 64, STEPS = TOTAL_BEATS * 4;

export type ChanRef = Pick<Channel, 'id' | 'name' | 'color'>;
export type SrcRef = Pick<Source, 'id' | 'name' | 'path' | 'dur'>;
/** Copied playlist clips with what they play: patterns, the names of the channels in them, comps, audio files. */
export interface ClipsClip { kind: 'clips'; bpm: number; clips: Clip[]; patterns: Pattern[]; channels: ChanRef[]; comps: Comp[]; sources: SrcRef[] }
/** Notes of the Piano roll (`roll`) or of a Channel Rack channel (`rack`). `from`, `at`: see `noteClip`. */
export interface NotesClip<K extends 'roll' | 'rack' = 'roll' | 'rack'> { kind: K; notes: Note[]; from: number | null; at: number | null }
export type SongClip = ClipsClip | NotesClip<'roll'> | NotesClip<'rack'>;

export const packSongClip = (id: string, clip: SongClip): string => JSON.stringify({ app: APP, v: VERSION, id, ...clip });

// ---------- reading ----------
type Obj = Record<string, unknown>;
const isObj = (x: unknown): x is Obj => typeof x === 'object' && x !== null && !Array.isArray(x);
const num = (x: unknown, lo: number, hi: number): number | null => (typeof x === 'number' && x >= lo && x <= hi ? x : null);
const int = (x: unknown, lo: number, hi: number): number | null => (Number.isInteger(x) ? num(x, lo, hi) : null);
const idOf = (x: unknown) => int(x, 0, Number.MAX_SAFE_INTEGER);
// eslint-disable-next-line no-control-regex
const str = (x: unknown, max = NAME_MAX) => (typeof x === 'string' ? [...x.replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ')].slice(0, max).join('') : '');
const color = (x: unknown) => (typeof x === 'string' && /^#[0-9a-f]{3}([0-9a-f]{3})?$/i.test(x) ? x : FAMILY.melodic);
/** The entries `read` accepts; the rest are left out. More than `max`: none. */
const list = <T,>(x: unknown, max: number, read: (o: Obj) => T | null): T[] =>
  Array.isArray(x) && x.length <= max ? x.flatMap(o => { const v = isObj(o) ? read(o) : null; return v ? [v] : []; }) : [];

function readNote(o: Obj): Note | null {
  const step = num(o.step, 0, STEPS), len = num(o.len, 1e-6, STEPS), ch = idOf(o.ch ?? 0);
  if (step == null || len == null || ch == null || step + len > STEPS) return null;
  const n: Note = { ch, step, len };
  const p = int(o.p, 0, 127), v = num(o.v, 0, 1), pan = num(o.pan, -1, 1), fine = num(o.fine, -1200, 1200), mch = int(o.mch, 0, 15);
  if (p != null) n.p = p;
  if (v != null) n.v = v;
  if (pan != null) n.pan = pan;
  if (fine != null) n.fine = fine;
  if (mch != null) n.mch = mch;
  if (o.trig === true) n.trig = true;
  if (o.slide === true) n.slide = true;
  if (o.muted === true) n.muted = true;
  const lyric = str(o.lyric, LYRIC_MAX);
  if (lyric && new TextEncoder().encode(lyric).length <= LYRIC_MAX) n.lyric = lyric;
  return n;
}

/** `{ "<channel id>": value }` with the values `ok` accepts. */
function perChannel<V>(x: unknown, ok: (v: unknown) => v is V): Record<string, V> | undefined {
  if (!isObj(x)) return undefined;
  const e = Object.entries(x).filter((kv): kv is [string, V] => /^\d{1,15}$/.test(kv[0]) && ok(kv[1])).slice(0, MAX_REFS);
  return e.length ? Object.fromEntries(e) : undefined;
}

function readPattern(o: Obj): Pattern | null {
  const id = idOf(o.id), len = num(o.len, 0, TOTAL_BEATS);
  if (id == null || len == null) return null;
  const pt: Pattern = { id, name: str(o.name), color: color(o.color), len, notes: list(o.notes, MAX_NOTES, readNote) };
  const minLen = num(o.minLen, 0, TOTAL_BEATS), swing = num(o.swing, 0, 1), bar = num(o.bar, 0.25, TOTAL_BEATS);
  if (minLen != null) pt.minLen = minLen;
  if (swing != null) pt.swing = swing;
  if (bar != null && Number.isInteger(bar * 4)) pt.bar = bar;
  const loops = perChannel(o.channelLoops, (v): v is number => int(v, 1, STEPS) != null);
  const rates = perChannel(o.channelRates, (v): v is number => int(v, 1, 64) != null);
  const modes = perChannel(o.channelLoopModes, (v): v is 'step' | 'beat' | 'bar' => v === 'step' || v === 'beat' || v === 'bar');
  if (loops) pt.channelLoops = loops;
  if (rates) pt.channelRates = rates;
  if (modes) pt.channelLoopModes = modes;
  const cc = list(o.cc, 256, (l): CcLane | null => {
    const ch = idOf(l.ch), n = int(l.cc, 0, 119);
    const points = list(l.points, 16384, q => {
      const t = num(q.t, 0, TOTAL_BEATS), v = num(q.v, 0, 1);
      return t == null || v == null ? null : ({ ...q, t, v } as unknown as CcLane['points'][number]);
    });
    return ch == null || n == null || n === 64 || !points.length ? null : { ch, cc: n, points };
  });
  if (cc.length) pt.cc = cc;
  return pt;
}

/** A clip: its place and what it plays are checked here; the rest is typed and bounded by the engine, which
 *  refuses the whole paste when a value is out of range. The other song's mixer insert stays behind. */
function readClip(o: Obj): Clip | null {
  const start = num(o.start, 0, TOTAL_BEATS), len = num(o.len, 1e-6, TOTAL_BEATS), offset = num(o.offset, -1e6, 1e6);
  const track = int(o.track, 0, 1e5), ref = idOf(o.ref), kind = o.kind;
  if (start == null || len == null || offset == null || track == null || ref == null) return null;
  if (kind !== 'pat' && kind !== 'audio' && kind !== 'comp') return null; // automation moves the other song's knobs
  const { insert: _i, group: _g, ...rest } = o, group = idOf(o.group);
  return {
    ...rest, id: 0, start, len, offset, track, ref, kind, muted: o.muted === true, gain: num(o.gain, -96, 48) ?? 0,
    fadeIn: num(o.fadeIn, 0, 1e5) ?? 0, fadeOut: num(o.fadeOut, 0, 1e5) ?? 0, pan: num(o.pan, -1, 1) ?? 0, norm: o.norm === true, rev: o.rev === true,
    ...(group != null ? { group } : {}),
  };
}

function readComp(o: Obj): Comp | null {
  const id = idOf(o.id); if (id == null) return null;
  const takes = list(o.takes, MAX_REFS, (k): Take | null => {
    const tid = idOf(k.id), ref = idOf(k.ref), start = num(k.start, -1e6, 1e6), len = num(k.len, 1e-6, 1e6), offset = num(k.offset ?? 0, -1e6, 1e6);
    return tid == null || ref == null || start == null || len == null || offset == null ? null : { id: tid, name: str(k.name), ref, start, len, offset };
  });
  const regions = list(o.regions, MAX_REFS, k => {
    const take = idOf(k.take), from = num(k.from, -1e6, 1e6), to = num(k.to, -1e6, 1e6), xfade = num(k.xfade, 0, 0.5);
    return take == null || from == null || to == null ? null : { take, from, to, ...(xfade != null ? { xfade } : {}) };
  });
  return takes.length ? { id, name: str(o.name), takes, regions, xfade: num(o.xfade, 0, 0.5) ?? 0.01 } : null;
}

const AUDIO = /\.(wav|mp3|flac|ogg|oga|aif|aiff|m4a|mp4)$/i;
/** A file this song may import: an absolute path on this computer with an audio extension (never a network share). */
export const localAudio = (path: string) => (/^\/(?!\/)/.test(path) || /^[a-z]:[\\/](?![\\/])/i.test(path)) && !path.includes('\0') && AUDIO.test(path);

/** What another copy put on the clipboard and its id, or null when it is not ours, broken or of a newer version. */
export function parseSongClip(text: string | null | undefined): { id: string; clip: SongClip } | null {
  if (!text) return null;
  let o: unknown;
  try { o = JSON.parse(text); } catch { return null; }
  if (!isObj(o) || o.app !== APP || o.v !== VERSION || typeof o.id !== 'string' || !o.id || o.id.length > 64) return null;
  if (o.kind === 'roll' || o.kind === 'rack') {
    const notes = list(o.notes, MAX_NOTES, readNote);
    return notes.length ? { id: o.id, clip: { kind: o.kind, notes, from: num(o.from, 0, STEPS), at: num(o.at, 0, STEPS) } as SongClip } : null;
  }
  if (o.kind !== 'clips') return null;
  const clips = list(o.clips, MAX_CLIPS, readClip), bpm = num(o.bpm, 20, 999);
  if (!clips.length || bpm == null) return null;
  const named = (c: Obj) => { const id = idOf(c.id); return id == null ? null : { id, name: str(c.name), color: color(c.color) }; };
  return { id: o.id, clip: {
    kind: 'clips', bpm, clips,
    patterns: list(o.patterns, MAX_REFS, readPattern), channels: list(o.channels, MAX_REFS, named), comps: list(o.comps, MAX_REFS, readComp),
    sources: list(o.sources, MAX_REFS, s => {
      const id = idOf(s.id), dur = num(s.dur, 0, 1e7);
      return id == null || dur == null || typeof s.path !== 'string' || s.path.length > 4096 ? null : { id, name: str(s.name), path: s.path, dur };
    }),
  } };
}

// ---------- copying ----------
const channelsIn = (pt: Pattern): Set<Id> => new Set([
  ...pt.notes.map(n => n.ch), ...(pt.cc ?? []).map(l => l.ch),
  ...[pt.channelLoops, pt.channelRates, pt.channelLoopModes].flatMap(m => Object.keys(m ?? {}).map(Number)),
]);

/** `clips` of `p` with everything another song needs to play them; null when nothing in them can travel (automation). */
export function clipsClip(p: Project, clips: readonly Clip[]): ClipsClip | null {
  const take = clips.filter(c => c.kind !== 'auto');
  if (!take.length) return null;
  const refs = (kind: Clip['kind']) => new Set(take.filter(c => c.kind === kind).map(c => c.ref));
  const pats = refs('pat'), comped = refs('comp'), audio = refs('audio');
  const patterns = p.patterns.filter(x => pats.has(x.id)), comps = (p.comps ?? []).filter(x => comped.has(x.id));
  for (const c of comps) for (const k of c.takes) audio.add(k.ref);
  const chans = new Set(patterns.flatMap(x => [...channelsIn(x)]));
  return {
    kind: 'clips', bpm: p.bpm, clips: take, patterns, comps,
    channels: (p.channels ?? []).filter(c => chans.has(c.id)).map(({ id, name, color: col }) => ({ id, name, color: col })),
    sources: p.sources.filter(s => audio.has(s.id)).map(({ id, name, path, dur }) => ({ id, name, path, dur })),
  };
}

// ---------- pasting ----------
/** This song's source for the other one's: the same file, else one of the same name and length (a moved or collected copy). */
export function sameSource(p: Pick<Project, 'sources'>, s: SrcRef): Id | null {
  return (p.sources.find(x => x.path === s.path) ?? p.sources.find(x => x.name === s.name && Math.abs(x.dur - s.dur) < 1e-3))?.id ?? null;
}
/** The audio files `c` plays that this song does not have. */
export const missingSources = (p: Pick<Project, 'sources'>, c: ClipsClip): SrcRef[] => {
  const used = new Set([...c.clips.filter(x => x.kind === 'audio').map(x => x.ref), ...c.comps.flatMap(x => x.takes.map(k => k.ref))]);
  return c.sources.filter(s => used.has(s.id) && sameSource(p, s) == null);
};

export interface ClipsPlan { ops: Op[]; /** The clips as this song plays them, not placed yet. */ clips: Clip[]; /** Clips left out: what they play is not here. */ lost: number; /** Names of the channels made. */ made: string[] }

const byKey = (m: Record<string, unknown> | undefined) => Object.entries(m ?? {}).sort(([a], [b]) => (a < b ? -1 : 1));
const canon = (pt: Pattern) => JSON.stringify([
  pt.name, pt.swing ?? 0, pt.bar ?? 4, pt.minLen ?? 0, byKey(pt.channelLoops), byKey(pt.channelRates), byKey(pt.channelLoopModes), pt.cc ?? [],
  pt.notes.map(n => [n.step, n.ch, n.p ?? -1, n.len, n.v ?? -1, n.pan ?? 0, n.fine ?? 0, !!n.trig, !!n.slide, !!n.muted, n.lyric ?? '', n.mch ?? 0].join()).sort(),
]);

/**
 * What putting `c` into `p` takes. A pattern plays the channels of the same name (the same id first); a name this
 * song lacks gets a channel from `newChannel`. A pattern already here note for note is used, any other comes along
 * as a new one. `srcs`: this song's source for each of the other's (after the imports). Audio keeps its speed when
 * the songs' tempos differ, or follows the tempo when the clip does.
 */
export function planClips(p: Project, c: ClipsClip, srcs: ReadonlyMap<Id, Id>, alloc: () => Id, newChannel: (c: ChanRef) => Channel, addChannels: (made: Channel[]) => Op[]): ClipsPlan {
  const ops: Op[] = [], made: Channel[] = [], here = p.channels ?? [];
  const chanMap = new Map<Id, Id>();
  const chan = (id: Id): Id => {
    let to = chanMap.get(id);
    if (to != null) return to;
    const from = c.channels.find(x => x.id === id) ?? { id, name: '', color: FAMILY.melodic };
    const same = [...here, ...made].filter(x => x.name.trim().toLowerCase() === from.name.trim().toLowerCase());
    const hit = same.find(x => x.id === id) ?? same[0];
    if (hit) to = hit.id;
    else { const n = newChannel(from); made.push(n); to = n.id; }
    chanMap.set(id, to);
    return to;
  };
  const keyed = <V,>(m: Record<string, V> | undefined) => m && Object.fromEntries(Object.entries(m).map(([k, v]) => [String(chan(+k)), v]));
  const known = new Map(p.patterns.map(x => [canon(x), x.id]));
  const patMap = new Map<Id, Id>(), compMap = new Map<Id, Id>(), used = new Set(c.clips.map(x => x.kind + x.ref));
  const puts: Op[] = [];
  for (const x of c.patterns) {
    if (!used.has('pat' + x.id)) continue;
    const pt: Pattern = { ...x, notes: x.notes.map(n => ({ ...n, ch: chan(n.ch) })) };
    const loops = keyed(x.channelLoops), rates = keyed(x.channelRates), modes = keyed(x.channelLoopModes);
    if (loops) pt.channelLoops = loops;
    if (rates) pt.channelRates = rates;
    if (modes) pt.channelLoopModes = modes;
    if (x.cc) pt.cc = x.cc.map(l => ({ ...l, ch: chan(l.ch) }));
    const key = canon(pt);
    let id = known.get(key);
    if (id == null) { id = alloc(); known.set(key, id); puts.push({ op: 'putPattern', pattern: { ...pt, id } }); }
    patMap.set(x.id, id);
  }
  for (const x of c.comps) {
    if (!used.has('comp' + x.id)) continue;
    const takes = x.takes.filter(k => srcs.has(k.ref)); if (!takes.length) continue;
    const ids = new Map(takes.map(k => [k.id, alloc()])), id = alloc();
    puts.push({ op: 'putComp', comp: {
      ...x, id, takes: takes.map(k => ({ ...k, id: ids.get(k.id)!, ref: srcs.get(k.ref)! })),
      regions: x.regions.filter(r => ids.has(r.take)).map(r => ({ ...r, take: ids.get(r.take)! })),
    } });
    compMap.set(x.id, id);
  }
  if (made.length) ops.push(...addChannels(made));
  ops.push(...puts);
  const maps = { pat: patMap, audio: srcs, comp: compMap };
  const clips = c.clips.flatMap(x => {
    const ref = x.kind === 'auto' ? undefined : maps[x.kind].get(x.ref);
    if (ref == null) return [];
    let n: Clip = { ...x, ref };
    if (x.kind === 'audio' && p.bpm !== c.bpm) {
      // a clip that cannot follow this far keeps its length in beats
      try { n = tempoClipChanges({ bpm: c.bpm, clips: [n], sources: p.sources } as unknown as Project, p.bpm)[0]?.[1] ?? n; } catch { /* as copied */ }
      n = { ...n, len: Math.min(n.len, TOTAL_BEATS) };
    }
    return [n];
  });
  return { ops, clips, lost: c.clips.length - clips.length, made: made.map(m => m.name) };
}
