// Piano-roll editing maths (pure): quantize, legato, selection helpers, the note properties
// popover's parsing, velocity wheel steps and view navigation (zoom to a box, follow the
// playhead page-wise). Units as in `pattern.ts`: note `step`/`len` in 16ths, `p` MIDI key,
// `v` velocity 0..1.
import { TOTAL_BEATS, type Channel, type Id, type Note } from '../api/types';
import { fmtBbs } from './format';
import { keyOf, rollSnapName, velOf } from './pattern';
import { NOTE_NAMES } from './pitch';
import { clampLen, clampPos, type ZLimits, type ZRange } from './zoomBar';

const EPS = 1e-3;
/** Notes must end within the song (the engine rejects a pattern otherwise). */
export const MAX_STEP = TOTAL_BEATS * 4;
const r6 = (x: number) => Math.round(x * 1e6) / 1e6;

/**
 * Ctrl+Q: note starts `idx` rounded to the nearest multiple of `unit` steps; lengths stay. A note
 * that would then end past the song moves back by whole units. `moved` = notes that changed.
 */
export function quantizeStarts(notes: readonly Note[], idx: readonly number[], unit: number): { notes: Note[]; moved: number } {
  const out = notes.slice();
  let moved = 0;
  if (!(unit > 0)) return { notes: out, moved };
  for (const i of idx) {
    const n = notes[i]; if (!n) continue;
    let s = Math.max(0, r6(Math.round(n.step / unit) * unit));
    if (s + n.len > MAX_STEP + 1e-9) s = Math.max(0, r6(Math.floor((MAX_STEP - n.len) / unit + 1e-9) * unit));
    // 1e-4: the engine keeps steps as f32, so a triplet start read back is off by ~1e-5
    if (Math.abs(s - n.step) > 1e-4) { out[i] = { ...n, step: s }; moved++; }
  }
  return { notes: out, moved };
}

/**
 * Ctrl+L: each note of `idx` lasts until the next later start among `idx` (notes starting
 * together, a chord, are one start and all reach the next one); the notes of the last start keep
 * their length. `changed` = notes whose length changed.
 */
export function legato(notes: readonly Note[], idx: readonly number[]): { notes: Note[]; changed: number } {
  const out = notes.slice();
  const starts = [...new Set(idx.filter(i => notes[i]).map(i => notes[i].step))].sort((a, b) => a - b);
  // starts closer than EPS are the same start (a chord drawn off the grid)
  const uniq: number[] = [];
  for (const s of starts) if (!uniq.length || s - uniq[uniq.length - 1] > EPS) uniq.push(s);
  let changed = 0;
  for (const i of idx) {
    const n = notes[i]; if (!n) continue;
    const next = uniq.find(s => s > n.step + EPS);
    if (next == null) continue;
    const len = r6(next - n.step);
    if (n.trig || Math.abs(len - n.len) > 1e-6) { out[i] = { ...n, len, trig: false }; changed++; }
  }
  return { notes: out, changed };
}

/** Shift+I: the channel's notes (`chanIdx`) that are not selected. */
export function invertSelection(chanIdx: readonly number[], sel: ReadonlySet<number>): Set<number> {
  return new Set(chanIdx.filter(i => !sel.has(i)));
}

/** Ctrl+click on the keyboard: every note of channel `ch` on `key`. */
export function notesOfKey(notes: readonly Note[], ch: Id, chan: Channel | undefined, key: number): number[] {
  const out: number[] = [];
  notes.forEach((n, i) => { if (n.ch === ch && keyOf(n, chan) === key) out.push(i); });
  return out;
}

/** Alt+wheel: velocities of `idx` changed by `d` (−1..1), rounded to 1 %, kept within 0..1. */
export function nudgeVelocity(notes: readonly Note[], idx: readonly number[], d: number): Note[] {
  const out = notes.slice();
  for (const i of idx) {
    const n = notes[i]; if (!n) continue;
    out[i] = { ...n, v: Math.min(1, Math.max(0, Math.round((velOf(n) + d) * 100) / 100)) };
  }
  return out;
}

/**
 * Wheel notches in one wheel event: a mouse wheel sends one event per notch (|delta| about 100 px,
 * or 1–3 lines), a touchpad many small ones — those add up in `acc` until they make a notch.
 * Returns the signed notch count (positive = wheel up = more) and the new remainder.
 */
export function wheelNotches(acc: number, delta: number, lines: boolean): { n: number; acc: number } {
  if (lines || Math.abs(delta) >= 50) return { n: delta === 0 ? 0 : -Math.sign(delta) * (lines ? 1 : Math.max(1, Math.round(Math.abs(delta) / 100))), acc: 0 };
  acc += delta;
  if (Math.abs(acc) < 100) return { n: 0, acc };
  return { n: -Math.sign(acc), acc: acc - Math.sign(acc) * 100 };
}

// ---------------------------------------------------------------- view navigation

/** The view showing [a, b] (content units), centred on it when the zoom limits keep it wider or narrower. */
export function fitRange(a: number, b: number, lim: ZLimits): ZRange {
  const lo = Math.min(a, b), hi = Math.max(a, b);
  const len = clampLen(Math.max(1e-6, hi - lo), lim);
  return clampPos({ pos: 0, len }, lim.total, (lo + hi) / 2 - len / 2);
}

/**
 * Follow playback page-wise (FL): when the playhead at `x` has left the visible range, the view
 * flips so the playhead sits `lead` units after its left edge; otherwise the view stays (null).
 */
export function followPage(x: number, r: ZRange, lead: number): number | null {
  if (x >= r.pos && x < r.pos + r.len) return null;
  return Math.max(0, x - Math.min(lead, r.len / 4));
}

// ---------------------------------------------------------------- note properties

/** "2:3:1" = bar 2, beat 3, first 16th (all from 1): the transport's notation, exact to the roll's grid. */
export const fmtStart = (step: number): string => fmtBbs(step / 4, 6);

/** Parses "2:3:1" (also zero-padded "2:03:01", partial "2:3" or dotted "2.3"), missing fields defaulting to 1. */
export function parseStart(text: string): number | null {
  // A fractional 16th uses colons so "2:1:1.5" has an unambiguous decimal separator.
  const p = text.trim().split(text.includes(':') ? ':' : '.').map(x => x.trim());
  if (p.length > 3 || p.some(x => !/^\d+(\.\d+)?$/.test(x))) return null;
  const [bar, beat = 1, s = 1] = p.map(Number);
  if (!Number.isInteger(bar) || bar < 1 || !Number.isInteger(beat) || beat < 1 || beat > 4 || s < 1 || s >= 5) return null;
  return r6((bar - 1) * 16 + (beat - 1) * 4 + (s - 1));
}

const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);

/**
 * A length as a note value, the snap menu's notation: its names where one fits ("1/8", "1/12"),
 * else a fraction of a whole note in 16ths, reduced ("3/16", "3/8", "5/4"). A length off the
 * 16th grid stays in 16ths ("2.5/16"). `parseLen` reads every one of them back.
 */
export function fmtLen(len: number): string {
  const named = rollSnapName(len);
  if (named) return named;
  const v = r6(len);
  if (Math.abs(v - Math.round(v)) > 1e-6) return `${v}/16`;
  const n = Math.round(v), d = gcd(n, 16);
  return `${n / d}/${16 / d}`;
}

/** Parses a length: 16ths ("2", "0.5") or a note value ("1/8" = 2 steps, "3/16"); null when invalid. */
export function parseLen(text: string): number | null {
  const s = text.trim();
  let v: number;
  const f = /^(\d+(?:\.\d+)?)\s*\/\s*(\d+)$/.exec(s);
  if (f) { const d = Number(f[2]); if (!d) return null; v = (16 * Number(f[1])) / d; }
  else if (/^\d+(\.\d+)?$/.test(s) || /^\.\d+$/.test(s)) v = Number(s);
  else return null;
  v = r6(v); // match the precision of the roll's grid, including triplets
  return v > 0 && v <= MAX_STEP ? v : null;
}

/** "C5", "c#4", "Db3", "A-1" or a MIDI number 0..127; null when invalid. */
export function parseKey(text: string): number | null {
  const s = text.trim();
  if (/^\d+$/.test(s)) { const n = Number(s); return n <= 127 ? n : null; }
  const m = /^([a-gA-G])([#♯b♭]?)(-?\d+)$/.exec(s);
  if (!m) return null;
  const pc = NOTE_NAMES.indexOf(m[1].toUpperCase()) + (m[2] === '#' || m[2] === '♯' ? 1 : m[2] ? -1 : 0);
  const k = (Number(m[3]) + 1) * 12 + pc;
  return k >= 0 && k <= 127 ? k : null;
}


/** What the properties popover shows for notes `idx`: velocity (%) and length when they all share one (else null), the earliest start, the lowest key. */
export function readProps(notes: readonly Note[], idx: readonly number[], chan: Channel | undefined): { vel: number | null; len: number | null; start: number; key: number; lyric: string | null } {
  const ns = idx.map(i => notes[i]).filter(Boolean);
  const vs = new Set(ns.map(n => Math.round(velOf(n) * 100))), ls = new Set(ns.map(n => n.trig ? null : n.len));
  return {
    vel: vs.size === 1 ? [...vs][0] : null,
    len: ls.size === 1 ? [...ls][0] : null,
    start: Math.min(...ns.map(n => n.step)),
    key: Math.min(...ns.map(n => keyOf(n, chan))),
    // the first selected note's syllable (the bake sings one lyric per note)
    lyric: ns.length ? ns[0].lyric ?? null : null,
  };
}

/**
 * The popover's values applied to notes `idx`: velocity (%) and length are set on every note;
 * start and key move the whole group (the earliest start / lowest key lands on the value, the
 * notes keep their positions relative to each other). Returns null when a note would leave the
 * song or the keys 0..127 (nothing is changed then).
 */


export function applyProps(notes: readonly Note[], idx: readonly number[], chan: Channel | undefined,
  ch: { vel?: number; len?: number; start?: number; key?: number; pan?: number; lyric?: string }): Note[] | null {
  const cur = readProps(notes, idx, chan);
  const dS = ch.start != null ? ch.start - cur.start : 0, dK = ch.key != null ? ch.key - cur.key : 0;
  const out = notes.slice();
  for (const i of idx) {
    const n = notes[i]; if (!n) continue;
    const step = r6(n.step + dS), len = ch.len ?? n.len, key = keyOf(n, chan) + dK;
    if (step < 0 || step + len > MAX_STEP + 1e-9 || key < 0 || key > 127) return null;
    const m: Note = { ...n, step, len };
    if (ch.len != null) m.trig = false;
    if (dK) m.p = key;
    if (ch.vel != null) m.v = ch.vel / 100;
    if (ch.pan != null) { if (Math.abs(ch.pan) < 0.005) delete m.pan; else m.pan = ch.pan; }
    // the lyric lands on the FIRST selected note (one syllable per note); an
    // empty string clears it
    if (ch.lyric != null && i === idx[0]) { if (ch.lyric === '') delete m.lyric; else m.lyric = ch.lyric; }
    out[i] = m;
  }
  return out;
}

/** Notes `idx` on MIDI channel `mch` (0..15, shown 1..16; engine `Note::mch`): channel 1 (0) is written as no field, as
 *  the engine skips it. The other notes are left as they are. */
export function setNoteChannel(notes: readonly Note[], idx: readonly number[], mch: number): Note[] {
  const ids = new Set(idx), m = Math.max(0, Math.min(15, Math.round(mch)));
  return notes.map((n, i) => {
    if (!ids.has(i)) return n;
    const { mch: _m, ...rest } = n;
    return m ? { ...rest, mch: m } : rest;
  });
}

/** The MIDI channels (0..15) notes `idx` play on: one entry when they agree. */
export const noteChannels = (notes: readonly Note[], idx: readonly number[]): Set<number> => new Set(idx.map(i => notes[i]?.mch ?? 0));

/**
 * Where pasted notes start (FL): at the step they were copied from, so a phrase lands on the same
 * place in the bar of another pattern or channel. When that step is left of the view or past its
 * first bar, the block moves by whole bars onto the first bar shown, keeping its place in the bar.
 */
export function pasteStart(from: number, viewPos: number, viewLen: number): number {
  if (from >= viewPos - 1e-6 && from < viewPos + viewLen) return from;
  return Math.max(0, from + Math.ceil((viewPos - from) / 16 - 1e-9) * 16);
}

/** Moves notes `idx` by `d` steps as one block (Shift+←/→), stopping at the pattern's start and end. */
export function nudgeNotes(notes: readonly Note[], idx: readonly number[], d: number): Note[] {
  if (!idx.length) return notes.slice();
  const first = Math.min(...idx.map(i => notes[i].step)), last = Math.max(...idx.map(i => notes[i].step + (notes[i].trig ? 0 : notes[i].len)));
  const by = Math.max(-first, Math.min(MAX_STEP - last, d));
  const out = notes.slice();
  for (const i of idx) out[i] = { ...notes[i], step: Math.round((notes[i].step + by) * 1e6) / 1e6 };
  return out;
}

/** A point of a lane stroke: where (steps) and how high (0 = the lane's floor, 1 = its top). */
export interface LanePt { step: number; v: number }

/**
 * A lane stroke from `a` to `b`: which notes of channel `ch` it changes, and the line's height at
 * each. Those are the notes starting between the two points, plus the ones whose stem is nearest
 * to an end of the stroke (within `tol` steps) — only the nearest, so a press between two close
 * stems (a strummed chord) takes one of them, not both. Notes starting together share a stem and
 * change together. One call per pointer sample draws freehand without skipping notes on a fast
 * drag; from the press point it is FL's right-drag ramp. With a selection only the selected
 * notes change.
 */
/** The start (steps) of the editable note whose stem is nearest to `at`, within `tol` steps; NaN when none is. */
export function laneStemAt(notes: readonly Note[], ch: Id, sel: ReadonlySet<number>, at: number, tol: number): number {
  let best = NaN, bd = tol;
  notes.forEach((n, i) => { const d = Math.abs(n.step - at); if (n.ch === ch && !n.slide && (!sel.size || sel.has(i)) && d <= bd) { bd = d; best = n.step; } });
  return best;
}

function laneStroke(notes: readonly Note[], ch: Id, sel: ReadonlySet<number>, a: LanePt, b: LanePt, tol: number, set: (n: Note, v: number) => Note): Note[] {
  const lo = Math.min(a.step, b.step), hi = Math.max(a.step, b.step), span = b.step - a.step;
  const mine = (n: Note, i: number) => n.ch === ch && !n.slide && (!sel.size || sel.has(i));
  const na = laneStemAt(notes, ch, sel, a.step, tol), nb = laneStemAt(notes, ch, sel, b.step, tol);
  return notes.map((n, i) => {
    if (!mine(n, i) || !((n.step >= lo && n.step <= hi) || n.step === na || n.step === nb)) return n;
    const f = Math.abs(span) < 1e-9 ? 1 : Math.min(1, Math.max(0, (n.step - a.step) / span));
    return set(n, Math.min(1, Math.max(0, a.v + (b.v - a.v) * f)));
  });
}

/** The velocity lane's stroke (see `laneStroke`): `v` is the velocity, 0..1. */
export function velocityLine(notes: readonly Note[], ch: Id, sel: ReadonlySet<number>, a: LanePt, b: LanePt, tol: number): Note[] {
  return laneStroke(notes, ch, sel, a, b, tol, (n, v) => ({ ...n, v: Math.round(v * 100) / 100 }));
}

/**
 * The pan lane's stroke, for the notes' own pan: `v` 0..1 is the lane's height (0 = hard left,
 * 0.5 = centre, 1 = hard right). Near the middle it snaps to the centre.
 */
export function panLine(notes: readonly Note[], ch: Id, sel: ReadonlySet<number>, a: LanePt, b: LanePt, tol: number): Note[] {
  return laneStroke(notes, ch, sel, a, b, tol, (n, v) => {
    const pan = Math.round((v * 2 - 1) * 100) / 100;
    const { pan: _old, ...rest } = n;
    return Math.abs(pan) < 0.05 ? rest : { ...rest, pan };
  });
}

/** A note's fine pitch reaches this far either way, in cents (the engine's bound). */
export const FINE_MAX = 1200;
/** A note's fine pitch in cents (absent = in tune). */
export const fineOf = (n: Note) => n.fine ?? 0;
/** "+25 ct", "−100 ct", "in tune". */
export const fineText = (cents: number) => (Math.abs(cents) < 0.5 ? '0 ct' : (cents > 0 ? '+' : '−') + Math.abs(Math.round(cents)) + ' ct');

/**
 * The fine pitch lane's stroke: `v` 0..1 is the lane's height (0 = −1200 ct, 0.5 = in tune,
 * 1 = +1200 ct), rounded to `unit` cents (10, or 1 for fine work). Near the middle it snaps in tune.
 */
export function fineLine(notes: readonly Note[], ch: Id, sel: ReadonlySet<number>, a: LanePt, b: LanePt, tol: number, unit = 10): Note[] {
  return laneStroke(notes, ch, sel, a, b, tol, (n, v) => {
    const fine = Math.abs(v - 0.5) < 0.015 ? 0 : Math.round((v * 2 - 1) * FINE_MAX / unit) * unit;
    const { fine: _old, ...rest } = n;
    return fine === 0 ? rest : { ...rest, fine };
  });
}

/** Where a set of notes starts and ends (steps): the span the stretch handle scales. */
export function notesSpan(notes: readonly Note[], idx: Iterable<number>): { from: number; to: number } | null {
  let from = Infinity, to = -Infinity;
  for (const i of idx) { const n = notes[i]; if (!n) continue; from = Math.min(from, n.step); to = Math.max(to, n.step + n.len); }
  return from < to ? { from, to } : null;
}

/** The shortest a stretched note gets (steps): 1/64 of a beat's 16th would vanish on screen and in the engine's f32 steps. */
const STRETCH_MIN_LEN = 1 / 16;

/**
 * FL's stretch handle: notes `idx` scaled in time so their span ends at step `to` instead of
 * where it ended, the start staying put — every start moves and every length changes by the same
 * factor. A step trigger keeps its cell (it has no note-off to move), so when one ends the span
 * the factor is the one that puts that cell's end at `to`: the handle stays under the pointer.
 * The span never gets shorter than `minSpan` steps and never ends past the song. Returns the
 * notes and the factor used.
 */
export function stretchNotes(notes: readonly Note[], idx: readonly number[], to: number, minSpan = STRETCH_MIN_LEN): { notes: Note[]; factor: number } {
  const span = notesSpan(notes, idx);
  if (!span) return { notes: notes.slice(), factor: 1 };
  const want = Math.min(MAX_STEP - span.from, Math.max(minSpan, to - span.from));
  // the note the span ends with; the part of the span that does not scale (a trigger's cell)
  const last = idx.map(i => notes[i]).filter(Boolean).reduce((a, n) => (n.step + n.len > a.step + a.len ? n : a));
  const fixed = last.trig ? last.len : 0, len0 = span.to - span.from - fixed;
  if (len0 < 1e-9) return { notes: notes.slice(), factor: 1 }; // triggers on one step: nothing to scale
  const f = Math.max(STRETCH_MIN_LEN / len0, (want - fixed) / len0);
  if (Math.abs(f - 1) < 1e-9) return { notes: notes.slice(), factor: 1 };
  const out = notes.slice();
  for (const i of idx) {
    const n = notes[i]; if (!n) continue;
    const step = r6(span.from + (n.step - span.from) * f);
    out[i] = { ...n, step, len: n.trig ? n.len : Math.min(MAX_STEP - step, Math.max(STRETCH_MIN_LEN, r6(n.len * f))) };
  }
  return { notes: out, factor: f };
}
