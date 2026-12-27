import { describe, expect, it } from 'vitest';
import { judgeLevel, TARGET_DB } from './micLevel';
import { lineAt } from './phrase';

const lin = (db: number) => 10 ** (db / 20);

describe('judgeLevel', () => {
  it('says what to do about a level, and where it would land', () => {
    expect(judgeLevel(0).kind).toBe('none');
    expect(judgeLevel(lin(-9))).toEqual({ kind: 'good' });
    const low = judgeLevel(lin(-30)), high = judgeLevel(lin(-2));
    expect(low).toMatchObject({ kind: 'low', change: 30 + TARGET_DB });
    expect(high).toMatchObject({ kind: 'high', change: TARGET_DB + 2 });
    expect(judgeLevel(1)).toEqual({ kind: 'high', change: -10 });
  });
});

describe('lineAt', () => {
  // 10 s at 100 pairs/s: words at 1–2 and 2.15–3 (a breath between), a line at 5–6; room noise
  const pk = new Float32Array(2000);
  for (let i = 0; i < 1000; i++) {
    const s = i / 100, v = (s >= 1 && s < 2) || (s >= 2.15 && s < 3) || (s >= 5 && s < 6) ? 0.5 : 0.01;
    pk[i * 2] = -v; pk[i * 2 + 1] = v;
  }
  const near = (r: [number, number] | null, a: number, b: number) => { expect(r![0]).toBeCloseTo(a, 1); expect(r![1]).toBeCloseTo(b, 1); };
  it('runs from pause to pause, over a breath', () => near(lineAt(pk, 10, 1.5), 0.88, 3.12));
  it('takes the next line when pointed at a pause', () => near(lineAt(pk, 10, 4), 4.88, 6.12));
  it('stays inside the clip', () => near(lineAt(pk, 10, 5.5, 5.2, 5.8), 5.2, 5.8));
  it('finds nothing in silence', () => expect(lineAt(new Float32Array(200), 10, 5)).toBeNull());
});
