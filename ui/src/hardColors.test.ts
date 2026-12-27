import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

// Light has no dark leftovers and Dark has no light ones: every surface, line, text and curve reads the theme
// (ui/theme.ts), so a color written into a component, a style or a canvas is a bug. What may name colors:
const SOURCES = new Set([
  'ui/theme.ts', // the two themes
  'lib/color.ts', // the music's families and the color menu's swatches (saved in songs)
]);
/** Colors that are data or pictures, the same in both themes on purpose. */
const DATA: Record<string, string> = {
  'styles.css': 'mask images and the rainbow of the custom accent swatch',
  'views/Settings.css': 'country flags',
  'views/ExportVideo.tsx': 'colors of the exported video',
  'views/Notebook.tsx': 'rhyme groups, saved with the lyrics',
  'views/fx/stereo.ts': 'an alpha mask that fades old dots, no color seen',
  'lib/applyOps.ts': 'colors written into new songs (the mock engine)',
};
/** Plugin windows and drawings still to be moved onto the theme, one by one (final build plan, stage 5), with how many
 *  colors each has left. A number may only go down; a file that reaches 0 leaves the list. */
const PENDING: Record<string, number> = {
  'views/Playlist.tsx': 2, // the timeline's own pass
};

const src = __dirname;
const files = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(e =>
  e.isDirectory() ? files(join(dir, e.name)) : /\.(tsx?|css)$/.test(e.name) && !/\.test\./.test(e.name) ? [join(dir, e.name)] : []);

/** `#rrggbb`, `#rrggbbaa`, a quoted or CSS `#rgb`, and `rgb()/hsl()` with numbers; issue references (`#437`) are not colors. */
export function hardColors(text: string): string[] {
  return text.match(/#[0-9a-fA-F]{8}\b|#[0-9a-fA-F]{6}\b|(?<=['"`:,(\s])#(?=[0-9a-f]*[a-f])[0-9a-fA-F]{3}(?=['"`;,)\s])|(?<=['"`])#\d{3}(?=['"`])|\b(?:rgb|hsl)a?\(\s*\d[^)]*\)/g) ?? [];
}

describe('hard-coded colors', () => {
  it('sees colors and not issue numbers', () => {
    expect(hardColors("a { color: #1f2124; } b = '#fff'; c = 'rgba(0,0,0,.4)'; d = '#101114cc'; e: #abc;")).toHaveLength(5);
    expect(hardColors('// see #437, #1036 (issue #570); rgba(${r},1)')).toEqual([]);
  });

  const count = new Map<string, number>();
  for (const f of files(src)) {
    const name = f.slice(src.length + 1).replaceAll('\\', '/');
    if (SOURCES.has(name) || DATA[name] || /^(i18n|api|test)\//.test(name)) continue;
    const n = hardColors(readFileSync(f, 'utf8')).length;
    if (n) count.set(name, n);
  }
  it('nothing outside the theme names a color, beyond what is still pending', () => {
    const over = [...count].filter(([f, n]) => n > (PENDING[f] ?? 0)).map(([f, n]) => `${f}: ${n} (allowed ${PENDING[f] ?? 0})`);
    expect(over.join('\n')).toBe('');
  });
  it('the pending list is up to date (a fixed window leaves it)', () => {
    const stale = Object.entries(PENDING).filter(([f, n]) => (count.get(f) ?? 0) < n).map(([f, n]) => `${f}: ${count.get(f) ?? 0} left, listed ${n}`);
    expect(stale.join('\n')).toBe('');
  });
});
