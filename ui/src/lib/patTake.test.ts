import { describe, expect, it } from 'vitest';
import { TOTAL_BEATS } from '../api/types';
import { patTakeNotes, type PlayedNote } from './patTake';

const n = (start: number, end: number, key = 60, ch = 7, vel = 127): PlayedNote => ({ ch, key, vel, start, end });

// crates/engine/src/engine/takes.rs `pat_take_notes`, pinned by tests/midi_input.rs
describe('a pattern take laid into its pattern (like the engine)', () => {
  it('extending: notes stay where they were played, past the old end', () => {
    const out = patTakeNotes([n(1, 1.5), n(5.5, 5.75, 62)], { grow: true, la: 0, span: 4 }, 0);
    expect(out.map(x => [x.step, x.len, x.p])).toEqual([[4, 2, 60], [22, 1, 62]]);
    expect(out[0]).toMatchObject({ ch: 7, v: 1, trig: false });
  });
  it('a loop range: later passes fold back into it and a note longer than the loop is cut to it', () => {
    const out = patTakeNotes([n(5.5, 5.75), n(0.5, 9)], { grow: false, la: 0, span: 4 }, 0);
    expect(out.map(x => [x.step, x.len])).toEqual([[6, 1], [2, 16]]);
  });
  it('input quantize snaps starts in pattern beats and keeps lengths', () => {
    // a 1.125-beat loop: beat 0.52 of the second pass is step 2, not the unwrapped grid
    const out = patTakeNotes([n(1.125 + 0.52, 1.125 + 0.72)], { grow: false, la: 0, span: 1.125 }, 0.25);
    expect(out[0].step).toBeCloseTo(2);
    expect(out[0].len).toBeCloseTo(0.8);
    const g = patTakeNotes([n(1.07, 1.57)], { grow: true, la: 0, span: 4 }, 0.25);
    expect(g[0].step).toBeCloseTo(4);
  });
  it('a channel loop cell takes the notes in, a tap is never shorter than a quarter step, the song end bounds them', () => {
    expect(patTakeNotes([n(1, 1)], { grow: true, la: 0, span: 4 }, 0, { 7: 3 })[0]).toMatchObject({ step: 1, len: 0.25 });
    const end = patTakeNotes([n(TOTAL_BEATS - 0.01, TOTAL_BEATS + 1), n(TOTAL_BEATS + 2, TOTAL_BEATS + 3)], { grow: true, la: 0, span: 4 }, 0);
    expect(end).toHaveLength(0);
    const cut = patTakeNotes([n(TOTAL_BEATS - 1, TOTAL_BEATS + 1)], { grow: true, la: 0, span: 4 }, 0);
    expect(cut.map(x => [x.step, x.len])).toEqual([[TOTAL_BEATS * 4 - 4, 4]]);
  });
});
