// The Piano roll's scale lock: notes drawn, moved and stamped land on the song's key.
import type { Channel, Note } from '../api/types';
import { keyOf, moveNotes } from './pattern';
import { inScale, snapNote } from './pitch';

/** The key notes are held to: its root and scale mask (`pitch.scaleMask`). */
export interface ScaleLock { root: number; mask: number }

/** The channel's keys are pads or slices, not pitches: a scale means nothing there. */
export const keysArePads = (c: Channel): boolean => 
  (c.kind === 'stinRack' && c.rack.mode === 'drums') || (c.kind === 'synth' && !!c.synth.pulse) || (c.kind === 'sample' && !!c.chop);

/** Every key of the scale, 0..127. */
const scaleKeys = (l: ScaleLock): number[] => Array.from({ length: 128 }, (_, k) => k).filter(k => inScale(k, l.root, l.mask));

/** The nearest key of the scale (the lower of two as near), inside the keyboard. */
export function lockKey(key: number, l: ScaleLock | null): number {
  if (!l) return key;
  const k = snapNote(key, l.root, l.mask);
  if (k >= 0 && k <= 127) return k;
  const all = scaleKeys(l);
  return k < 0 ? all[0] : all[all.length - 1];
}

/** A chord held to the scale: each note goes to its nearest key, and two on one key become one. */
export const lockChord = (pitches: readonly number[], l: ScaleLock | null): number[] =>
  l ? [...new Set(pitches.map(p => lockKey(p, l)))].sort((a, b) => a - b) : [...pitches];

/**
 * Notes `idx` moved by `steps` of the scale, so a chord keeps its shape in the key. A note outside
 * the scale goes to its nearest key first. The whole group stops at the ends of the keyboard.
 */
export function stepNotes(orig: readonly Note[], idx: readonly number[], steps: number, chan: Channel | undefined, l: ScaleLock): Note[] {
  if (!idx.length || !steps) return orig as Note[];
  const all = scaleKeys(l), at = new Map(all.map((k, i) => [k, i]));
  // a note between two keys: one step up is the key above it, one step down the key below
  const from = (i: number): number => {
    const key = keyOf(orig[i], chan), on = at.get(key);
    if (on != null) return on;
    const above = all.findIndex(k => k > key), up = above < 0 ? all.length : above;
    return steps > 0 ? up - 1 : up;
  };
  const pos = idx.map(from), d = Math.max(-Math.min(...pos), Math.min(all.length - 1 - Math.max(...pos), steps));
  const out = orig.slice();
  idx.forEach((i, j) => { out[i] = { ...orig[i], p: all[Math.max(0, Math.min(all.length - 1, pos[j] + d))] }; });
  return out;
}

/**
 * A drag of notes `idx` (the last one leads) by `dStep` steps and `dKey` semitones under the lock:
 * the lead goes to the scale key nearest the pointer and the others move as many scale steps.
 * A drag that stays on its row changes no pitch, in the scale or not.
 */
export function moveLocked(orig: readonly Note[], idx: readonly number[], dStep: number, dKey: number, unit: number, chan: Channel | undefined, l: ScaleLock | null): Note[] {
  if (!l || !dKey || !idx.length) return moveNotes(orig, idx, dStep, dKey, unit, chan);
  const inTime = moveNotes(orig, idx, dStep, 0, unit, chan);
  const all = scaleKeys(l), lead = keyOf(orig[idx[idx.length - 1]], chan);
  const to = all.indexOf(lockKey(Math.max(0, Math.min(127, lead + dKey)), l));
  const above = all.findIndex(k => k >= lead), up = above < 0 ? all.length : above, on = all[up] === lead;
  return stepNotes(inTime, idx, on ? to - up : dKey > 0 ? to - up + 1 : to - up, chan, l);
}

/** Notes `idx` put on their nearest key of the scale; the same list when all are on it. */
export function notesIntoKey(notes: readonly Note[], idx: readonly number[], chan: Channel | undefined, l: ScaleLock): Note[] {
  const off = new Set(idx.filter(i => !inScale(keyOf(notes[i], chan), l.root, l.mask)));
  return off.size ? notes.map((n, i) => (off.has(i) ? { ...n, p: lockKey(keyOf(n, chan), l) } : n)) : notes as Note[];
}
