import { describe, expect, it } from 'vitest';
import { ACCENTS, accentFor, accentInk, displayLabel, DARK, LIGHT, savedTheme, setTheme, T, THEMES } from './theme';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const lum = (hex: string) => {
  const n = parseInt(hex.replace('#', ''), 16);
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map(v => { const c = v / 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
  return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2];
};
const contrast = (a: string, b: string) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };

describe('themes', () => {
  it('light and dark are one design: the same names, only the values differ', () => {
    const [light, dark] = THEMES;
    expect(THEMES.map(t => t.id)).toEqual(['light', 'dark', 'burnt', 'candy', 'press', 'afterdark', 'lime', 'cobalt', 'cherry', 'gold']);
    expect(Object.keys(dark.t).sort()).toEqual(Object.keys(light.t).sort());
    expect(Object.keys(dark.css).sort()).toEqual(Object.keys(light.css).sort());
  });
  it('writes every color CSS reads', () => {
    setTheme('dark');
    const styles = readFileSync(join(__dirname, '../styles.css'), 'utf8'), root = document.documentElement.style;
    const own = new Set(Array.from(styles.matchAll(/(--[\w-]+)\s*:/g), m => m[1]));
    const missing = [...new Set(Array.from(styles.matchAll(/var\((--(?:bg|fg|line|key|knob|sel|fader|shadow|logo|sys|on)[\w-]*)\)/g), m => m[1]))].filter(v => !own.has(v) && !root.getPropertyValue(v));
    expect(missing).toEqual([]);
    expect(root.getPropertyValue('--curve')).toBe(accentFor('pink', false));
    expect(T.curve).toBe(accentFor('pink', false));
  });
  it('opens a theme saved by an earlier version as the one of its brightness', () => {
    expect(['light', 'dark', 'system'].map(savedTheme)).toEqual(['light', 'dark', 'system']);
    for (const id of ['soft', 'slate', 'dim', 'midnight', 'violet', 'forest', 'studio', 'rose', 'oled']) expect(savedTheme(id), id).toBe('dark');
    for (const id of ['paper', 'sky', 'fog', 'sand']) expect(savedTheme(id), id).toBe('light');
    for (const v of [null, '', 'nope', 'constructor']) expect(savedTheme(v)).toBeNull();
  });
  it('lowercases canvas label presentation only for art editions', () => {
    for (const th of THEMES) { setTheme(th.id); expect(displayLabel('Wide Open Clip')).toBe(th.cut ? 'wide open clip' : 'Wide Open Clip'); }
    setTheme('dark');
  });
  it('the accent is pink unless another was picked', () => {
    expect(accentFor('unknown', false)).toBe(accentFor('pink', false));
    expect(accentFor('soft', true)).toBe(accentFor('pink', true)); // the default of earlier versions
    expect(accentFor('#ABCDEF', true)).toBe(accentFor('pink', true)); // a free color of earlier versions
  });
  it('the grid stands apart from the page: a tad darker in light, a tad lighter in dark', () => {
    expect(lum(LIGHT.grid)).toBeLessThan(lum(LIGHT.bg1));
    expect(lum(DARK.grid)).toBeGreaterThan(lum(DARK.bg1));
  });
  it('keep text on every accent preset readable', () => {
    for (const a of ACCENTS) for (const c of a.c) expect(contrast(c, accentInk(c)), a.id + c).toBeGreaterThanOrEqual(4.5);
  });
  for (const th of THEMES) {
    if (th.cut) it(`${th.id}: print inks stay readable on solid label and primary action fills`, () => {
      expect(contrast(th.cut!.ink, th.cut!.fill)).toBeGreaterThanOrEqual(4.5);
      expect(contrast(th.css['--label-ink'], th.css['--label'])).toBeGreaterThanOrEqual(4.5);
      expect(contrast(th.cut!.accent, th.t.bg6)).toBeGreaterThanOrEqual(4.5);
    });
    it(`${th.id}: body text and secondary labels stay readable on panels`, () => {
      for (const bg of [th.t.bg1, th.t.bg3, th.t.bg4, th.t.bg6, th.t.grid]) {
        expect(contrast(th.t.fg, bg)).toBeGreaterThanOrEqual(7);
        expect(contrast(th.t.fg4, bg)).toBeGreaterThanOrEqual(4.5);
        expect(contrast(th.t.fg5, bg)).toBeGreaterThanOrEqual(4.5);
      }
    });
    it(`${th.id}: is on the side it claims (light vs dark)`, () => {
      expect(lum(th.t.bg2) > 0.18).toBe(th.light);
    });
  }
});
