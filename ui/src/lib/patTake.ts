// A pattern recording's notes as the pattern will hold them — the engine's `pat_take_notes`
// (crates/engine/src/engine/takes.rs, midi.rs `place` / `fold_loop`), mirrored for the
// in-browser mock. Pure arithmetic: positions in beats counted on from the loop's first pass.
import { TOTAL_BEATS, type Feel, type Id, type Note } from '../api/types';
import { QUANTIZE_GRID, withQuantize } from './feel';

/** Steps per beat (midi.rs `STEPS_PER_BEAT`). */
const SPB = 4;
/** Shortest recorded note in steps (midi.rs `MIN_NOTE_STEPS`). */
export const MIN_NOTE_STEPS = 0.25;

/** One played note: key, MIDI velocity 1..127, beats counted on from the loop's first pass. */
export interface PlayedNote { ch: Id; key: number; vel: number; start: number; end: number }

/** How the take lays its notes: `grow` = the pattern extended past its end (positions as
 *  played), else folded into the loop `[la, la + span)` it cycled over. */
export interface TakeShape { grow: boolean; la: number; span: number }

const note = (n: PlayedNote, at: number, len: number): Note => ({
  ch: n.ch, step: at * SPB, len: Math.max(MIN_NOTE_STEPS, len * SPB), p: n.key, v: Math.min(1, Math.max(0, n.vel / 127)), trig: false,
});

/** The non-destructive quantize a take lands with (engine `rec_feel`): the input quantize `grid` (beats), for each
 *  channel it recorded. A channel that has its own in the pattern keeps that. */
export function takeFeel(feel: Feel | undefined, grid: number, notes: readonly Note[]): Feel | undefined {
  if (!(grid > 0) || !Number.isFinite(grid)) return feel;
  const steps = Math.min(QUANTIZE_GRID.max, Math.max(QUANTIZE_GRID.min, grid * SPB));
  return withQuantize(feel, new Set(notes.map(n => n.ch).filter(ch => !feel?.quantize?.[String(ch)])), { grid: steps, amount: 1 });
}

/** The take's notes in the pattern: laid as played (grow) or folded
 *  into the loop, and a channel with a loop cell folds its notes into the cell. */
export function patTakeNotes(played: readonly PlayedNote[], shape: TakeShape, loops: Readonly<Record<string, number>> = {}): Note[] {
  let out: Note[];
  if (shape.grow) {
    const last = TOTAL_BEATS - MIN_NOTE_STEPS / SPB;
    out = played
      .filter(n => Number.isFinite(n.start) && n.start < last)
      .map(n => { const at = Math.max(0, n.start); return note(n, at, Math.min(Math.max(0, n.end - at), TOTAL_BEATS - at)); });
  } else {
    if (!(shape.span > 0)) return [];
    const { la, span } = shape;
    const inLoop = played.map(n => { const at = la + (((n.start - la) % span) + span) % span; return { ...n, start: at, end: n.end + at - n.start }; });
    out = inLoop.map(n => note(n, la + (((n.start - la) % span) + span) % span, Math.min(Math.max(0, n.end - n.start), span)));
  }
  for (const n of out) {
    const l = loops[String(n.ch)];
    if (l && l > 0) n.step = Math.round((((n.step % l) + l) % l) * 1e4) / 1e4;
  }
  return out;
}
