import { expect, it } from 'vitest';
import { ceilingAt, limitDb, limitH, onCeiling } from './limit';

it('a line drawn at a level reads back as that level', () => {
  for (const d of [-30, -12, -6, -1, 0, 3]) expect(limitDb(limitH(d))).toBeCloseTo(d, 5);
});

it('the ceiling is grabbed on either half and stays in its range', () => {
  const H = 260, y = (d: number, s: number) => 119 + s * limitH(d) * 113;
  for (const s of [-1, 1]) {
    expect(onCeiling(y(-3, s), H, -3)).toBe(true);
    expect(onCeiling(y(-20, s), H, -3)).toBe(false);
    expect(ceilingAt(y(-3, s), H)).toBeCloseTo(-3, 1);
  }
  expect(ceilingAt(0, H)).toBe(0);
  expect(ceilingAt(119, H)).toBe(-12);
});
