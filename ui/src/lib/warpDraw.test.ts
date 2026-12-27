// Warp's Draw / Erase tools: what a drag over grid cells writes into a map.
import { describe, expect, it } from 'vitest';
import type { AutoPoint } from '../api/types';
import { valueAt } from './automation';
import { BAR, DEPTH, mapScale, speedAt } from './warp';
import { cellAt, cellPoints, drawCells, eraseCells, FREE_CELL, isNeutral, MAX_POINTS, paintLevels, stamp } from './warpDraw';

const flat: AutoPoint[] = [{ t: 0, v: 1 }, { t: BAR, v: 1 }];
const at = (p: AutoPoint[] | null, t: number) => valueAt(p!, t)!;

describe('cells', () => {
  it('maps a time to its cell, clamped to the bar', () => {
    expect(cellAt(0, 0.25)).toBe(0);
    expect(cellAt(0.26, 0.25)).toBe(1);
    expect(cellAt(BAR, 0.25)).toBe(15);
    expect(cellAt(-1, 0.25)).toBe(0);
    expect(cellAt(1, 1 / 3)).toBe(3); // triplet cells meet beats exactly
  });
});

describe('Draw shapes', () => {
  it('repeat replays the first cell: every cell reads back by its distance to it, at normal speed', () => {
    const p = drawCells(flat, 'repeat', 0, 3, 0.25, new Map());
    for (const t of [0.1, 0.35, 0.6, 0.85]) expect(speedAt(p!, t)).toBeCloseTo(1);
    expect(at(p, 0.6)).toBeCloseTo(1 - 0.5 / DEPTH);
    expect(at(p, 1.5)).toBe(1); // the rest of the bar untouched
  });
  it('reverse and half speed per cell', () => {
    expect(speedAt(drawCells(flat, 'reverse', 4, 4, 0.5, new Map())!, 2.25)).toBeCloseTo(-1);
    expect(speedAt(drawCells(flat, 'half', 4, 4, 0.5, new Map())!, 2.25)).toBeCloseTo(0.5);
  });
  it('gate is on for the first half of each cell; fades ramp across the cell', () => {
    const g = drawCells(flat, 'gate', 0, 1, 0.5, new Map());
    expect([at(g, 0.1), at(g, 0.3), at(g, 0.6), at(g, 0.8)]).toEqual([1, 0, 1, 0]);
    expect(at(drawCells(flat, 'fadeIn', 0, 0, 1, new Map()), 0.5)).toBeCloseTo(0.5);
    expect(at(drawCells(flat, 'fadeOut', 0, 0, 1, new Map()), 0.25)).toBeCloseTo(0.75);
  });
  it('steps paint each cell at its own level, in either drag direction', () => {
    const lv = new Map([[2, 0.25], [3, 0.75]]);
    const p = drawCells(flat, 'steps', 3, 2, 0.5, lv);
    expect([at(p, 1.2), at(p, 1.7), at(p, 2.2)]).toEqual([0.25, 0.75, 1]);
  });
  it('keeps what was around the drawn range, jumping in and out of it', () => {
    const ramp: AutoPoint[] = [{ t: 0, v: 1 }, { t: BAR, v: 0.5 }];
    const p = drawCells(ramp, 'steps', 4, 4, 0.5, new Map([[4, 0.2]]));
    expect(at(p, 1)).toBeCloseTo(at(ramp, 1));
    expect(at(p, 3.5)).toBeCloseTo(at(ramp, 3.5));
    expect(at(p, 2.2)).toBeCloseTo(0.2);
    expect(p!.every((q, i) => i === 0 || q.t >= p![i - 1].t)).toBe(true);
  });
  it('a whole-bar stamp has no stray points before 0 or after the bar', () => {
    const p = drawCells(flat, 'gate', 0, 7, 0.5, new Map())!;
    expect(p[0].t).toBe(0);
    expect(p[p.length - 1].t).toBe(BAR);
    expect(at(p, 0)).toBe(1);
  });
});

describe('Erase and limits', () => {
  it('erase brings cells back to no change', () => {
    const g = drawCells(flat, 'gate', 0, 7, 0.5, new Map())!;
    const e = eraseCells(g, 2, 3, 0.5)!;
    expect(at(e, 1.3)).toBe(1);
    expect(at(e, 1.8)).toBe(1);
    expect(at(e, 0.3)).toBe(0); // outside: still gated
    expect(isNeutral(eraseCells(g, 0, 7, 0.5)!)).toBe(true);
  });
  it('refuses a map the engine could not hold', () => {
    const many: AutoPoint[] = Array.from({ length: MAX_POINTS }, (_, i) => ({ t: i / MAX_POINTS * 2, v: 1 }));
    expect(stamp(many, 3, 3.5, cellPoints('gate', 3, 3.5, 3, 1))).toBeNull();
  });
});

describe('Length (map units vs real beats)', () => {
  it('one map unit is a real beat at 1 bar, two at 2 bars, a sixteenth at 1/4', () => {
    expect(mapScale(2)).toBe(1);
    expect(mapScale(3)).toBe(2);
    expect(mapScale(0)).toBe(0.25);
    expect(mapScale(undefined)).toBe(1);
  });
});

describe('cutting a shaped segment', () => {
  it('erasing the middle of a pulse leaves its edges outside the erased cells where they were', () => {
    const pulse: AutoPoint[] = [{ t: 0, v: 0 }, { t: BAR, v: 1, shape: 'pulse', tension: 0.2 }];
    const e = eraseCells(pulse, 7, 8, 0.25)!; // beats 1.75..2.25
    // (sampled mid-way between its edges, which fall every 0.2 beats)
    for (const t of [0.1, 0.5, 0.9, 1.3, 2.5, 2.9, 3.3, 3.7]) expect(at(e, t)).toBeCloseTo(at(pulse, t), 5);
    expect(at(e, 2)).toBe(1);
  });
  it('a bent curve keeps its shape on both sides within a small tolerance', () => {
    const bent: AutoPoint[] = [{ t: 0, v: 1 }, { t: BAR, v: 0.2, tension: 0.8 }];
    const e = drawCells(bent, 'gate', 4, 4, 0.5, new Map())!; // beats 2..2.5
    for (const t of [0.3, 1, 1.7, 2.8, 3.3, 3.9]) expect(Math.abs(at(e, t) - at(bent, t))).toBeLessThan(0.02);
  });
});

describe('Steps painting', () => {
  it('the cell just left keeps its level; skipped cells take one in between; both directions', () => {
    for (const dir of [1, -1]) {
      const lv = new Map<number, number>();
      const c0 = dir > 0 ? 2 : 10;
      paintLevels(lv, c0, -1, c0, 0.2); // press low
      paintLevels(lv, c0, 0.2, c0 + dir, 0.8); // into the next cell, high
      expect(lv.get(c0)).toBe(0.2);
      expect(lv.get(c0 + dir)).toBe(0.8);
      paintLevels(lv, c0 + dir, 0.8, c0 + 5 * dir, 0.4); // a fast jump over three cells
      expect([1, 2, 3].map(j => lv.get(c0 + dir + j * dir))).toEqual([0.7, 0.6, 0.5].map(x => expect.closeTo(x, 9)));
      expect(lv.get(c0 + 5 * dir)).toBe(0.4);
    }
  });
});

describe('freehand', () => {
  const flat = [{ t: 0, v: 1 }, { t: BAR, v: 1 }];
  it('follows the hand and keeps the map outside the stroke', () => {
    const lv = new Map(Array.from({ length: 49 }, (_, i) => [24 + i, 1 - i / 48 * 0.5] as [number, number]));
    const out = drawCells(flat, 'free', 24, 72, FREE_CELL, lv)!;
    expect(valueAt(out, 48 * FREE_CELL)!).toBeCloseTo(0.75, 1);
    expect(valueAt(out, 10 * FREE_CELL)).toBe(1);
    expect(valueAt(out, 90 * FREE_CELL)).toBe(1);
    expect(out.length).toBeLessThan(10); // a straight stroke needs no more points than a line
  });
  it('a wild scribble over the whole bar still fits the engine', () => {
    const lv = new Map(Array.from({ length: 96 }, (_, i) => [i, i % 2] as [number, number]));
    expect(drawCells(flat, 'free', 0, 95, FREE_CELL, lv)!.length).toBeLessThanOrEqual(MAX_POINTS);
  });
});
