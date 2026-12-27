import { afterAll, describe, expect, it } from 'vitest';
import { rollPalette } from './patternDraw';
import { setTheme, THEMES } from '../ui/theme';

// "rgb(r,g,b)", "rgba(r,g,b,a)" or "#rrggbb" → [r, g, b, a]
function parse(c: string): [number, number, number, number] {
  if (c.startsWith('#')) { const n = parseInt(c.slice(1, 7), 16); return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 1]; }
  const v = c.slice(c.indexOf('(') + 1, -1).split(',').map(Number);
  return [v[0], v[1], v[2], v[3] ?? 1];
}
const lin = (u: number) => { const s = u / 255; return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4; };
const lum = (c: string) => { const [r, g, b] = parse(c); return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b); };
/** CIE L*: perceived lightness, 0..100 (a tonal step reads the same near black as near white). */
const lstar = (c: string) => { const y = lum(c); return y > 0.008856 ? 116 * Math.cbrt(y) - 16 : 903.3 * y; };
const alpha = (c: string) => parse(c)[3];

describe('Piano roll grid palette', () => {
  afterAll(() => setTheme('dark'));

  for (const th of THEMES) {
    it(`${th.id}: black-key rows are a clear step darker than white-key rows`, () => {
      setTheme(th.id);
      const P = rollPalette();
      expect(lum(P.black)).toBeLessThan(lum(P.white));
      // the old rows were nearly one tone (#250); the step is the picture's (docs/stinstudio/look, mixer-notes)
      expect(lstar(P.white) - lstar(P.black)).toBeGreaterThanOrEqual(th.light ? 2.4 : 1.9); // dark: the two blacks Austin chose
    });

    it(`${th.id}: the song's key reads: rows out of it under a clear veil, its own lifted less`, () => {
      setTheme(th.id);
      const P = rollPalette();
      expect(alpha(P.outKey)).toBeGreaterThanOrEqual(th.light ? 0.04 : 0.2);
      expect(alpha(P.inKey)).toBeGreaterThan(0);
      expect(alpha(P.inKey)).toBeLessThan(alpha(P.outKey));
    });

    it(`${th.id}: lines rank bar > beat > subdivision, octave seam > row seam, against the row they lie on`, () => {
      setTheme(th.id);
      const P = rollPalette(), row = lstar(P.white);
      // a translucent line, as seen on the row
      const seen = (c: string) => { const l = parse(c), w = parse(P.white); return lstar(`rgb(${[0, 1, 2].map(i => l[i] * l[3] + w[i] * (1 - l[3])).join(',')})`); };
      const step = (c: string) => Math.abs(seen(c) - row);
      expect(step(P.bar)).toBeGreaterThan(step(P.beat) * 1.8);
      expect(step(P.beat)).toBeGreaterThan(step(P.sub) * 1.2);
      expect(step(P.octave)).toBeGreaterThan(step(P.seam) * 3);
      // dark: bars can be counted at a glance (Austin, 2026-12-27)
      if (!th.light) { expect(step(P.bar)).toBeGreaterThan(24); expect(step(P.beat)).toBeGreaterThan(9); }
    });
  }
});
