// The Scale and Chord note effects of a channel (engine `chanfunc::voice`, `model::ScaleFx` / `ChordFx`).
import type { Channel, ChanFunc, ChordFx, ChordNote, ScaleFx } from '../api/types';
import { inScale, scaleMask } from './pitch';
import { hasMap, MODE_CLASSIC, MODE_MULTI } from './chop';
import type { TranslationKey } from './i18n';

export const CHORD_NOTES_MAX = 6;
export const CHORD_SEMI_MAX = 36;

export const scaleFxDefault = (): ScaleFx => ({ on: false, follow: true, key: 0, scale: 1, mode: 'nearest' });
/** Off, holding a minor seventh (model.rs `ChordFx::default`). */
export const chordFxDefault = (): ChordFx => chordFx(false, [3, 7, 10].map(semi => ({ semi, vel: 0.8 })));

/** A chord of these added notes, in the engine's shape: six places, the first `n` in use. */
export function chordFx(on: boolean, used: ChordNote[]): ChordFx {
  const notes = used.slice(0, CHORD_NOTES_MAX).map(x => ({ ...x }));
  const n = notes.length;
  while (notes.length < CHORD_NOTES_MAX) notes.push({ semi: 0, vel: 0 });
  return { on, notes, n };
}
/** Copies of the notes in use (never store proxies: an op must be plain data). */
export const usedNotes = (c: ChordFx): ChordNote[] => c.notes.slice(0, c.n).map(x => ({ semi: x.semi, vel: x.vel }));

/** Factory chords; stored in the channel by value. */
export const CHORD_PRESETS: { id: string; label: TranslationKey; semis: number[]; vel: number }[] = [
  { id: 'min7', label: 'b.fn.chMin7', semis: [3, 7, 10], vel: 0.8 },
  { id: 'maj7', label: 'b.fn.chMaj7', semis: [4, 7, 11], vel: 0.8 },
  { id: 'min9', label: 'b.fn.chMin9', semis: [3, 7, 10, 14], vel: 0.8 },
  { id: 'sus4', label: 'b.fn.chSus4', semis: [5, 7], vel: 0.8 },
  // every note as loud as the played one: the chord lands as one hit
  { id: 'stab', label: 'b.fn.chStab', semis: [3, 7, 10, 14], vel: 1 },
  { id: 'octave', label: 'b.fn.chOctave', semis: [12], vel: 0.8 },
];
export const presetChord = (id: string): ChordFx => {
  const p = CHORD_PRESETS.find(x => x.id === id)!;
  return chordFx(true, p.semis.map(semi => ({ semi, vel: p.vel })));
};
/** The preset a chord is, if it is one. */
export function chordPresetOf(c: ChordFx): string | null {
  const u = usedNotes(c);
  return CHORD_PRESETS.find(p => p.semis.length === u.length && p.semis.every((s, i) => u[i].semi === s && Math.abs(u[i].vel - p.vel) < 1e-6))?.id ?? null;
}

/** The interval nearest `want` that note `i` can take: not the played key, and no other note's. */
export function freeSemi(c: ChordFx, i: number, want: number): number {
  const taken = new Set([0, ...usedNotes(c).filter((_, k) => k !== i).map(x => x.semi)]);
  const now = c.notes[i]?.semi ?? 0, dir = want >= now ? 1 : -1;
  const ok = (s: number) => Math.abs(s) <= CHORD_SEMI_MAX && !taken.has(s);
  for (let d = 0; d <= 2 * CHORD_SEMI_MAX; d++) {
    if (ok(want + dir * d)) return want + dir * d;
    if (ok(want - dir * d)) return want - dir * d;
  }
  return now;
}

/** The key a scale moves `key` to (chanfunc.rs `snap_key`). */
export function snapKey(root: number, scale: number, mode: ScaleFx['mode'], key: number): number {
  const mask = scaleMask(scale), has = (k: number) => k >= 0 && k <= 127 && inScale(k, root, mask);
  const find = (dir: number) => { for (let d = 0; d < 12; d++) if (has(key + dir * d)) return key + dir * d; return null; };
  const down = find(-1), up = find(1);
  if (mode === 'up') return up ?? down ?? key;
  if (mode === 'nearest' && down != null && up != null) return key - down <= up - key ? down : up;
  return down ?? up ?? key;
}

/** Whether the channel's keys pick sounds, not pitches: Scale and Chord leave it alone (chanfunc.rs `keys_are_pads`). */
export function keysPickSounds(c: Channel): boolean {
  if (c.kind === 'stinRack') return c.rack.mode === 'drums';
  if (c.kind === 'synth') return !!c.synth?.pulse;
  if (c.kind !== 'sample') return false;
  const cut = !!c.slices?.length, v = c.chop;
  if (!v) return cut;
  const mode = Math.round(v.params?.mode ?? 0);
  return mode === 0 || (mode === MODE_CLASSIC && cut) || (mode === MODE_MULTI && cut && !hasMap(v));
}

/** Drops a Scale or Chord back at its defaults: the engine does not write one. */
export function stripFuncDefaults(f: ChanFunc | undefined): void {
  if (!f) return;
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  const s = f.stinScale, c = f.stinChord, ds = scaleFxDefault(), dc = chordFxDefault();
  if (!s || (Object.keys(ds) as (keyof ScaleFx)[]).every(k => s[k] === ds[k])) delete f.stinScale;
  if (!c || (c.on === dc.on && c.n === dc.n && same(c.notes.map(x => [x.semi, x.vel]), dc.notes.map(x => [x.semi, x.vel])))) delete f.stinChord;
}

/** Why a Scale or Chord cannot be used (model.rs `ChanFunc::check`), or null. */
export function noteFxError(f: ChanFunc): string | null {
  const int = (v: number, lo: number, hi: number) => Number.isInteger(v) && v >= lo && v <= hi;
  const s = f.stinScale, c = f.stinChord;
  if (s && !(int(s.key, 0, 11) && int(s.scale, 0, 11))) return 'scale: key 0..11 (0 = C), scale 0..11';
  if (c) {
    const u = usedNotes(c);
    if (!(int(c.n, 0, CHORD_NOTES_MAX) && c.notes.length === CHORD_NOTES_MAX && c.notes.every(x => int(x.semi, -CHORD_SEMI_MAX, CHORD_SEMI_MAX) && x.vel >= 0 && x.vel <= 1)
      && u.every(x => x.semi !== 0) && new Set(u.map(x => x.semi)).size === u.length))
      return 'chord: up to 6 different notes, -36..36 semitones (not 0), velocity 0..1';
  }
  return null;
}
