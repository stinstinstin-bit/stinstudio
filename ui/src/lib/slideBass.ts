// Slide bass: a channel plays one note at a time and glides between notes that overlap (engine
// `chanfunc::mono`). Which sounds start that way, whether a channel does it now, and which notes slide.
import { chanFuncDefault, type Channel, type ChanFunc, type Note, type Source } from '../api/types';
import { factoryFile } from './factory';
import { keysPickSounds } from './noteFx';
import { keyOf } from './pattern';

/**
 * How long a slide takes at first (ms). A 16th note at 140 BPM lasts 107 ms, so the 808 reaches its
 * new pitch within the shortest note usually written for one; under about 80 ms it is heard as a
 * jump, and much longer it is still out of tune when the next note comes.
 */
export const SLIDE_MS = 100;

const BASS = /\b808\b|\bsubs?\b|\bsub ?bass\b|\b(slid|glid)\w*\b.*\bbass\b|\bbass\b.*\b(slid|glid)\w*\b/i;
/** Drums, keys, pads and effects, also when "808" or "sub" is in their name (808 Snare, Sub Drop). */
const OTHER = /\b(kicks?|bd|snares?|sd|claps?|(open|closed?|hi)?hats?|hh|ohh?|chh?|percs?|percussion|rims?|rimshots?|toms?|cymbals?|crash(es)?|rides?|shakers?|snaps?|cowbells?|congas?|bongos?|maracas|claves?|drums?|kits?|loops?|fx|drops?|risers?|impacts?|piano|keys|organ|pads?|plucks?|bells?|leads?|chords?|strings?|vox|vocals?|guitar|flute|brass)\b/i;
/** "TR808_SubBass-C1" → "TR 808 Sub Bass C 1". */
const words = (s: string) => s.replace(/[_\-.]+/g, ' ').replace(/([a-z])([A-Z])/g, '$1 $2').replace(/([a-z])(\d)/gi, '$1 $2').replace(/(\d)([a-z])/gi, '$1 $2');

/** Whether channel `c` (playing `src`, when it is a sampler) sounds like an 808, a sub or a sliding bass. */
export function isSlideBass(c: Channel, src?: Pick<Source, 'path'>): boolean {
  if ((c.kind !== 'sample' && c.kind !== 'synth') || keysPickSounds(c)) return false;
  // the standard library says what each of its files is
  const f = c.kind === 'sample' && src ? factoryFile(src.path) : undefined;
  if (f) return f.pitched && f.group === '808';
  const name = words(c.name);
  return BASS.test(name) && !OTHER.test(name);
}

/** Whether overlapping notes of `c` slide now. A plugin cannot be told to. */
export const slides = (c: Channel | undefined): boolean => !!c && c.kind !== 'plugin' && !!c.func?.mono && c.func.glide > 0;

/** Functions `f` with slide bass on; a glide time already set is kept. */
export const slideOn = (f?: ChanFunc): ChanFunc => ({ ...chanFuncDefault(), ...f, mono: true, glide: f?.glide || SLIDE_MS });
/** Functions `f` without the slide. `mono`: still one note at a time (an 808's next note cuts the one before). */
export const slideOff = (f: ChanFunc | undefined, mono: boolean): ChanFunc => ({ ...chanFuncDefault(), ...f, mono, glide: 0 });

/** Channel `c`, not in the song yet, as it starts out as a track's sound. */
export const asTrackSound = (c: Channel, src?: Pick<Source, 'path'>): Channel =>
  (!c.func && isSlideBass(c, src) ? { ...c, func: slideOn() } : c);

/**
 * The functions of a track's sampler when its sample changes from `was` to `now`: an 808 in place of
 * another sound slides, another sound in place of an 808 no longer does. Undefined = they stay: the
 * person set them, or both sounds are of one kind.
 */
export function swapFunc(was: Channel, wasSrc: Pick<Source, 'path'> | undefined, now: Channel, nowSrc: Pick<Source, 'path'>): ChanFunc | undefined {
  const a = isSlideBass(was, wasSrc), b = isSlideBass(now, nowSrc), f = was.func;
  if (!a && b && !f?.mono && !f?.glide) return slideOn(f);
  if (a && !b && f?.mono && f.glide === SLIDE_MS) return slideOff(f, false);
  return undefined;
}

/** The slides among a pattern's notes of channel `c`, as pairs of note indexes [from, to] (engine `chanfunc::mono`). */
export function slidePairs(notes: readonly Note[], c: Channel | undefined, len = Infinity): [number, number][] {
  if (!c || !slides(c) || c.func!.arp.mode > 0) return [];
  const mine = notes.map((n, i) => ({ n, i, key: keyOf(n, c) })).filter(x => x.n.ch === c.id && !x.n.muted && !x.n.slide && x.n.step < len * 4 - 1e-4)
    .sort((a, b) => a.n.step - b.n.step || b.key - a.key);
  const out: [number, number][] = [];
  let last: (typeof mine)[number] | null = null, end = 0;
  for (const x of mine) {
    // notes that start together: the highest plays
    if (last && Math.abs(x.n.step - last.n.step) < 4e-6) continue;
    const stop = x.n.step + x.n.len;
    if (last && x.n.step < end - 4e-6) { out.push([last.i, x.i]); end = Math.max(end, stop); } else end = stop;
    last = x;
  }
  return out;
}
