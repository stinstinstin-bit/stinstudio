// One-click tools for a stretch of the timeline: a filter sweep, a reversed sub into the drop, a
// build-up, and a line for a track's volume, pan or filter. Each leaves ordinary parts and lines
// that can be edited or deleted like any other. Pure: the ops; state/timelineTools.ts commits them.
import { FAMILY } from './color';
import type { AutoPoint, AutoTarget, Catalog, Clip, Id, Insert, Note, Op, Project, Source } from '../api/types';
import { applyAll } from './applyOps';
import { createAutomationOps, normalize, targetKey, targetLabel } from './automation';
import { insertTrackOps, newClip, newTrack } from './clipOps';
import { trackInstrument } from './instrumentTracks';
import { routeNewChannels } from './mixer';
import { newFx } from './presets';
import { isHitChannel, laneRows } from './timelineNotes';

const HP = 2, LP = 0, SLOPE_24 = 1;
type Alloc = () => Id;

/** The mixer insert track `ti` plays into; on the master, a free one it is moved to first (`ops`). */
function ownInsert(p: Project, ti: number, alloc: Alloc): { insert: Id; ops: Op[] } {
  const tr = p.tracks[ti];
  if (tr.insert && tr.insert !== p.inserts[0]?.id) return { insert: tr.insert, ops: [] };
  const plan = routeNewChannels(p, [tr], alloc), insert = plan.ids[0];
  const ops: Op[] = plan.inserts.map((m: Insert) => ({ op: 'putInsert', insert: m }) as Op);
  ops.push({ op: 'putTrack', track: { ...tr, insert } });
  const ch = p.channels?.find(c => c.id === trackInstrument(p, ti));
  if (ch) ops.push({ op: 'putChannel', channel: { ...ch, insert } });
  return { insert, ops };
}

/** A Filter of the kind `type` on `insert` whose cutoff `line` may drive: the one there, or a new one. */
function filterOn(p: Project, cat: Catalog, insert: Id, type: number, alloc: Alloc): { fxId: Id; ops: Op[] } {
  const there = p.inserts.find(m => m.id === insert)?.fx.find(f => f.type === 'filter' && !f.bypass && (f.params.type ?? 1) === type);
  if (there) return { fxId: there.id, ops: [] };
  const f = newFx(cat, alloc(), 'filter', p.bpm);
  f.params = { ...f.params, type, slope: SLOPE_24, res: type === HP ? 20 : 15, cutoff: type === HP ? 20 : 20000 };
  return { fxId: f.id, ops: [{ op: 'putFx', insertId: insert, fx: f }] };
}

export interface ToolResult { ops: Op[]; sel: Id[]; track: number }

/** A line for `target` over `a`..`b`: on the line it has there already, else a new one with `points`. */
function lineFor(p: Project, cat: Catalog, target: AutoTarget, a: number, b: number, alloc: Alloc, points?: AutoPoint[]): ToolResult {
  const key = targetKey(target), autos = new Set((p.automations ?? []).filter(x => targetKey(x.target) === key).map(x => x.id));
  const there = p.clips.find(c => c.kind === 'auto' && autos.has(c.ref) && c.start < b && c.start + c.len > a);
  if (there && !points) return { ops: [], sel: [there.id], track: there.track };
  const r = createAutomationOps(p, cat, target, targetLabel(p, cat, target), FAMILY.fx, a, b - a, alloc, undefined, false, points);
  return { ops: r.ops, sel: [r.clipId], track: r.track };
}

export type LineKind = 'vol' | 'pan' | 'filter';
/** "Draw a line": what track `ti`'s volume, pan or filter does over `a`..`b`, ready to be drawn on. */
export function trackLine(p: Project, cat: Catalog, ti: number, kind: LineKind, a: number, b: number, alloc: Alloc): ToolResult {
  if (kind === 'vol') return lineFor(p, cat, { kind: 'trackVol', id: p.tracks[ti].id }, a, b, alloc);
  const own = ownInsert(p, ti, alloc), q = own.ops.length ? applyAll(p, own.ops) : p;
  if (kind === 'pan') { const r = lineFor(q, cat, { kind: 'insertPan', id: own.insert }, a, b, alloc); return { ...r, ops: [...own.ops, ...r.ops] }; }
  const f = filterOn(q, cat, own.insert, LP, alloc), q2 = f.ops.length ? applyAll(q, f.ops) : q;
  const r = lineFor(q2, cat, { kind: 'fx', fxId: f.fxId, param: 'cutoff' }, a, b, alloc);
  return { ...r, ops: [...own.ops, ...f.ops, ...r.ops] };
}

/** High-pass sweep on track `ti`: the low end thins out up to `b`, where all of it is back at once. */
export function highPassSweep(p: Project, cat: Catalog, ti: number, a: number, b: number, alloc: Alloc, top = 700): ToolResult {
  const own = ownInsert(p, ti, alloc), q = own.ops.length ? applyAll(p, own.ops) : p;
  const f = filterOn(q, cat, own.insert, HP, alloc), q2 = f.ops.length ? applyAll(q, f.ops) : q;
  const target: AutoTarget = { kind: 'fx', fxId: f.fxId, param: 'cutoff' }, v = (hz: number) => normalize(q2, cat, target, hz), len = b - a;
  const r = lineFor(q2, cat, target, a, b, alloc, [{ t: 0, v: v(20) }, { t: Math.max(len - 0.01, len * 0.99), v: v(top) }, { t: len, v: v(20) }]);
  return { ...r, ops: [...own.ops, ...f.ops, ...r.ops] };
}

/** A track with nothing between `a` and `b` that plays no sound of its own, or a new one after the last. */
function freeTrack(p: Project, a: number, b: number, near: number, name: string, color: string, alloc: Alloc): { track: number; ops: Op[] } {
  const free = (i: number) => p.tracks[i].name === name && !p.clips.some(c => c.track === i && c.start < b && c.start + c.len > a);
  const have = p.tracks.findIndex((_, i) => free(i));
  if (have >= 0) return { track: have, ops: [] };
  const at = Math.min(p.tracks.length, near + 1), id = alloc(), ops = insertTrackOps(p, at, id);
  const slot = at < p.tracks.length ? p.tracks[at].id : id;
  const put = ops.find((o): o is Extract<Op, { op: 'putTrack' }> => o.op === 'putTrack' && o.track.id === slot);
  if (put) put.track = { ...put.track, name, color };
  else ops.push({ op: 'putTrack', track: { ...newTrack(id, p.tracks.length), name, color } });
  return { track: at, ops };
}

/** The 808 or bass sample the song plays, for a reversed one that matches it. */
export function subSource(p: Project): { source: Source; root: number; key: number | null; ch: Id } | null {
  for (const c of p.channels ?? []) {
    if (c.kind !== 'sample' || isHitChannel(p, c) || !/808|bass|sub/i.test(c.name)) continue;
    const source = p.sources.find(s => s.id === c.source);
    if (source) return { source, root: c.root, key: null, ch: c.id };
  }
  return null;
}

/** Semitones `d` brought within an octave of the sample's own pitch: the same note, as a clip may be pitched. */
const nearPitch = (d: number) => (Math.abs(d) <= 12 ? d : d % 12);

/** The first note channel `ch` plays at or after `b` on the timeline. */
function keyFrom(p: Project, ch: Id, b: number, root: number): number | null {
  let best: { at: number; key: number } | null = null;
  for (const c of p.clips) {
    if (c.kind !== 'pat' || c.start + c.len <= b) continue;
    const pt = p.patterns.find(x => x.id === c.ref); if (!pt) continue;
    for (const n of pt.notes) {
      const at = c.start - c.offset + n.step / 4;
      if (n.ch === ch && !n.muted && at >= b - 1e-6 && at < c.start + c.len && (!best || at < best.at)) best = { at, key: n.p ?? root };
    }
  }
  return best && best.key;
}

/**
 * A reversed 808 that swells into beat `b`: `src` backwards, ending exactly there, at the pitch of
 * the bass note that follows (`ch`: whose), on a track of its own. At most from `a` on.
 */
export function reversedSub(p: Project, src: Source, root: number, ch: Id | null, a: number, b: number, near: number, alloc: Alloc): ToolResult {
  const key = ch != null ? keyFrom(p, ch, b, root) : null, pitch = key == null ? 0 : nearPitch(key - root);
  const dur = src.dur * p.bpm / 60, len = Math.min(b - a, dur, b), t = freeTrack(p, b - len, b, near, 'Reversed sub', FAMILY.melodic, alloc);
  const clip: Clip = { ...newClip(alloc(), t.track, b - len, len, 'audio', src.id), rev: true, offset: Math.max(0, dur - len), fadeIn: Math.min(len, 1) * 30 / p.bpm, ...(pitch ? { pitch, resample: false } : {}) };
  return { ops: [...t.ops, { op: 'putClips', clips: [clip] }], sel: [clip.id], track: t.track };
}

/** Audio `src` placed so that it ends on beat `b` (a riser), on a track called `name`. */
export function endingAt(p: Project, src: Source, name: string, a: number, b: number, near: number, alloc: Alloc): ToolResult {
  const dur = src.dur * p.bpm / 60, len = Math.min(b - a, dur, b), t = freeTrack(p, b - len, b, near, name, FAMILY.fx, alloc);
  const clip: Clip = { ...newClip(alloc(), t.track, b - len, len, 'audio', src.id), offset: Math.max(0, dur - len), fadeIn: Math.min(len, 1) * 30 / p.bpm };
  return { ops: [...t.ops, { op: 'putClips', clips: [clip] }], sel: [clip.id], track: t.track };
}

/** The hits of a snare roll over `len` beats: quarters, then twice as fast each half, louder and louder. */
export function rollHits(len: number): { beat: number; v: number }[] {
  const out: { beat: number; v: number }[] = [];
  let at = 0, step = 1;
  while (at < len - 1e-6) {
    out.push({ beat: at, v: Math.round((0.35 + 0.6 * (at / len) ** 1.4) * 100) / 100 });
    const left = len - at;
    step = left > len / 2 + 1e-6 ? 1 : left > len / 4 + 1e-6 ? 0.5 : left > len / 8 + 1e-6 || len < 8 ? 0.25 : 0.125;
    at += step;
  }
  return out;
}

/** The track whose own sound is a snare or clap, if the song has one. */
export const snareTrack = (p: Project): number => {
  const is = (re: RegExp) => p.tracks.findIndex((_, i) => { const c = p.channels?.find(x => x.id === trackInstrument(p, i)); return !!c && laneRows(p, i).hits && re.test(c.name); });
  const s = is(/snare/i);
  return s >= 0 ? s : is(/clap|rim/i);
};
export type RollNote = Omit<Note, 'step' | 'len'>;
