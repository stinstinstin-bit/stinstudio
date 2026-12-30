// The song's key: one for the whole project (the toolbar shows it, every Piano roll highlights it,
// scale-aware transforms use it). Derived from the project every time, so undo and loading another
// project follow.
import { allFx } from '../lib/fxTree';
import { isPitchCorrect, pitchCorrectParams } from '../lib/suite';
import { createMemo, createRoot } from 'solid-js';
import { projVersion, rawOf, S } from './store';
import { NOTE_NAMES } from '../lib/pitch';
import { SCALES } from '../lib/pattern';
import { t } from '../lib/i18n';

/** Where the key comes from: chosen (`set`), detected by a Pitch Correct in the project (`tune`), or not known (`none`). */
export type KeySource = 'set' | 'tune' | 'none';
export interface SongKey { root: number; scale: number; from: KeySource }

const memoSongKey = createRoot(() => createMemo<SongKey>(() => {
  projVersion();
  const p = rawOf(S.project);
  if (p.key != null) return { root: p.key, scale: p.scale ?? 1, from: 'set' };
  for (const m of p.inserts) for (const f of allFx(m)) {
    if (isPitchCorrect(f)) { const params = pitchCorrectParams(f); if ((params.scale ?? 0) > 0) return { root: Math.round(params.key ?? 0), scale: params.scale, from: 'tune' }; }
  }
  return { root: 0, scale: p.scale ?? 1, from: 'none' };
}, { equals: (a, b) => a.root === b.root && a.scale === b.scale && a.from === b.from }));

/**
 * The key to highlight: the project key, else the project's Pitch Correct (a detected key), else
 * C in the project scale (what the engine's melody generator falls back to) — marked `none`, so a
 * view can say no key is known instead of pretending C major was chosen.
 * `scale` is the engine's scale id (pitch::scale_mask), not the list position.
 */
export function songKey(): SongKey {
  return memoSongKey();
}

/**
 * The key a clip's pitch editor starts in. The project key wins when it is set; then the clip's own
 * Pitch Correct (its scale > 0, so it was given a key); then a detected key; else Chromatic at C
 * (`none`): nothing is guessed to snap to, and the view offers to detect one.
 */
export function clipKey(tune?: { key?: number; scale?: number }): SongKey {
  const k = songKey();
  if (k.from === 'set') return k;
  if ((tune?.scale ?? 0) > 0) return { root: Math.round(tune!.key ?? 0), scale: Math.round(tune!.scale!), from: 'tune' };
  if (k.from === 'tune') return k;
  return { root: 0, scale: 0, from: 'none' };
}

/** "A minor" (the scale's name lower-cased after the note, as the Piano roll writes it). */
export function keyName(k: Pick<SongKey, 'root' | 'scale'>): string {
  const sc = SCALES.find(x => x[1] === k.scale);
  return NOTE_NAMES[((k.root % 12) + 12) % 12] + (sc ? ' ' + t(sc[0]).toLowerCase() : '');
}

export const setKeyOp = (key: number | null, scale: number) => ({ op: 'setKey' as const, key, scale });
