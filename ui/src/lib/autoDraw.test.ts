import { describe, expect, it } from 'vitest';
import { drawInto, Stroke, thin } from './autoDraw';

describe('drawing a line', () => {
  it('a straight stroke is two points, a bent one keeps its bend', () => {
    const line = Array.from({ length: 50 }, (_, i) => ({ t: i / 10, v: i / 50 }));
    expect(thin(line, 0.01)).toHaveLength(2);
    const bent = Array.from({ length: 41 }, (_, i) => ({ t: i, v: i < 20 ? 0 : (i - 20) / 20 }));
    const t = thin(bent, 0.01);
    expect(t.map(p => p.t)).toEqual([0, 20, 40]);
  });
  it('replaces only the points under the stroke', () => {
    const was = [{ t: 0, v: 0.5 }, { t: 2, v: 0.5 }, { t: 4, v: 0.5 }, { t: 8, v: 0.5 }];
    expect(drawInto(was, [{ t: 1, v: 0.2 }, { t: 5, v: 0.9 }]).map(p => p.t)).toEqual([0, 1, 5, 8]);
  });
  it('going back over a stretch redraws it', () => {
    const s = new Stroke();
    s.start(0, 0.1); for (const t of [1, 2, 3, 4]) s.add(t, 0.1);
    for (const t of [3, 2]) s.add(t, 0.8);
    expect(s.path.map(p => [p.t, p.v])).toEqual([[0, 0.1], [1, 0.1], [2, 0.8], [3, 0.8], [4, 0.1]]);
  });
});
