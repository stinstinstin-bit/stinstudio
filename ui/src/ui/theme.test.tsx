import { describe, expect, it } from 'vitest';
import { ACCENTS, accentFor, accentInk, DARK, THEMES } from './theme';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const lum = (hex: string) => {
  const n = parseInt(hex.replace('#', ''), 16);
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map(v => { const c = v / 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
  return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2];
};
const contrast = (a: string, b: string) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };

describe('themes', () => {
  it('uses the same default surfaces and labels in canvas and CSS', () => {
    const styles = readFileSync(join(__dirname, '../styles.css'), 'utf8');
    const root = styles.match(/:root\s*\{([^}]*)\}/)?.[1] ?? '';
    const vars = new Map(Array.from(root.matchAll(/--([\w-]+):\s*([^;]+);/g), m => [m[1], m[2].trim()]));
    for (const [key, value] of Object.entries(DARK)) {
      if (/^(bg\d|line\d?|fg(Hi|\d)?)$/.test(key)) {
        expect(vars.get(key === 'fgHi' ? 'fg-hi' : key), key).toBe(value);
      }
    }
  });
  it('have unique ids', () => {
    expect(new Set(THEMES.map(t => t.id)).size).toBe(THEMES.length);
  });
  it('start with the soft theme and keep Graphite', () => {
    expect(THEMES[0].id).toBe('soft');
    expect(THEMES.some(t => t.id === 'dark')).toBe(true);
  });
  it('offer mid-grey variants on both sides', () => {
    for (const id of ['slate', 'dim', 'fog', 'sand']) expect(THEMES.some(t => t.id === id)).toBe(true);
  });
  it('default to a soft accent, with pink and green kept as options', () => {
    expect(accentFor('pink', false)).toBe('#ff5c9e');
    expect(accentFor('unknown', false)).toBe('#cf8ea2');
    expect(accentFor('green', false)).toBe('#4ec08a');
    expect(accentFor('green', true)).toBe('#1f9461');
    expect(accentFor('#ABCDEF')).toBe('#abcdef');
  });
  it('keep text on every accent preset readable', () => {
    for (const a of ACCENTS) for (const c of a.c) expect(contrast(c, accentInk(c)), a.id + c).toBeGreaterThanOrEqual(4.5);
  });
  for (const th of THEMES) {
    it(`${th.id}: body text and secondary labels stay readable on panels`, () => {
      for (const bg of [th.t.bg2, th.t.bg4, th.t.bg6]) {
        expect(contrast(th.t.fg, bg)).toBeGreaterThanOrEqual(7);
        expect(contrast(th.t.fg4, bg)).toBeGreaterThanOrEqual(3);
      }
    });
    it(`${th.id}: is on the side it claims (light vs dark)`, () => {
      expect(lum(th.t.bg2) > 0.18).toBe(th.light);
    });
  }
});
