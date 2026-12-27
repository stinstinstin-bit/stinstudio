// Instrument tracks (Ableton style): a Playlist track that plays one channel (`Track.instrument`),
// whose clips hold their own notes. Behind each clip is a pattern of its own, marked in
// `stin.clipPatterns` so no pattern list shows it: the person only ever sees the clip. Pure:
// what the ops are; state/instrumentTracks.ts commits them.
import { FAMILY } from './color';
import type { Clip, Id, Op, Pattern, Project, Track } from '../api/types';
import { newClip } from './clipOps';

/** The channel track `i` plays when it is an instrument track. */
export const trackInstrument = (p: Project, i: number): Id | undefined => p.tracks[i]?.instrument;

/** Whether pattern `id` is a clip's own notes (left out of the pattern lists). */
export const isClipPattern = (p: Project, id: Id): boolean => !!p.stin?.clipPatterns?.includes(id);

/** The patterns a pattern list shows: every one but the clips' own. */
export const listedPatterns = (p: Project): Pattern[] => {
  const own = new Set(p.stin?.clipPatterns ?? []);
  return own.size ? p.patterns.filter(x => !own.has(x.id)) : p.patterns;
};

/** A whole number of bars (`bar` beats each) covering `beats`, at least one bar. */
export const wholeBars = (beats: number, bar: number) => Math.max(1, Math.ceil(beats / bar - 1e-9)) * bar;

/**
 * The ops that start an empty note clip on instrument track `ti` at `start` (`len` beats, rounded
 * up to whole bars of `bar` beats): its pattern, named and coloured after the track; the clip; the
 * mark that keeps the pattern out of the lists.
 */
export function newNoteClipOps(p: Project, ti: number, start: number, len: number, bar: number, ids: { pattern: Id; clip: Id }): { ops: Op[]; clip: Clip } {
  const t = p.tracks[ti];
  const l = wholeBars(len, bar);
  const pattern: Pattern = { id: ids.pattern, name: t?.name ?? 'Clip', color: t?.color ?? FAMILY.fx, len: l, minLen: l, bar, notes: [] };
  const clip = newClip(ids.clip, ti, start, l, 'pat', ids.pattern);
  return { clip, ops: [{ op: 'putPattern', pattern }, { op: 'putClips', clips: [clip] }, { op: 'markClipPatterns', ids: [ids.pattern] }] };
}

/**
 * A clip's own pattern grown to hold clip `c` (an instrument clip dragged longer than its notes):
 * its shortest length raised to the whole bars the clip now shows. Null when nothing has to grow
 * (or `c` plays an ordinary pattern, which stops a clip at its end as before).
 */
export function growClipPattern(p: Project, c: Clip): Op | null {
  if (c.kind !== 'pat' || !isClipPattern(p, c.ref)) return null;
  const pt = p.patterns.find(x => x.id === c.ref);
  if (!pt) return null;
  const bar = pt.bar ?? 4;
  const need = wholeBars(c.offset + c.len, bar);
  if (need <= pt.len + 1e-9) return null;
  return { op: 'putPattern', pattern: { ...pt, minLen: need, len: Math.max(pt.len, need) } };
}

/**
 * Copies of clips that play their own patterns (Ableton: a copied clip's notes are its own):
 * each such clip gets a copy of its pattern under a new id (`newId`). Returns the clips to put and
 * the ops that must come first (the new patterns and their marks).
 */
export function ownCopies(p: Project, clips: Clip[], newId: () => Id): { clips: Clip[]; before: Op[] } {
  const before: Op[] = [];
  const made: Id[] = [];
  const out = clips.map(c => {
    if (c.kind !== 'pat' || !isClipPattern(p, c.ref)) return c;
    const pt = p.patterns.find(x => x.id === c.ref);
    if (!pt) return c;
    const id = newId();
    before.push({ op: 'putPattern', pattern: { ...structuredClone(pt), id } });
    made.push(id);
    return { ...c, ref: id };
  });
  if (made.length) before.push({ op: 'markClipPatterns', ids: made });
  return { clips: out, before };
}

/** Track `t` made the track of channel `ch` (named, coloured and routed after it). */
export const asInstrumentTrack = (t: Track, ch: { id: Id; name: string; color: string }, insert: Id): Track =>
  ({ ...t, instrument: ch.id, name: ch.name, color: ch.color, insert });
