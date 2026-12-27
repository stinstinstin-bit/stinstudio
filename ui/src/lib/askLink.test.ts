import { describe, expect, it } from 'vitest';
import tauriConf from '../../../app/tauri.conf.json?raw';
import { askPrompt, ASK_SITES, DOCS_URL, featureLines, REPO_URL } from './askLink';
import { setLang, loadLang, type Lang } from './i18n';
import { shortcuts } from './shortcutList';

const VERSION = (JSON.parse(tauriConf) as { version: string }).version;
const ctx = () => ({ version: VERSION, view: 'Playlist, Piano roll', menus: [{ menu: 'File', items: ['Save', 'Export › Audio…'] }], keys: shortcuts() });

describe('featureLines', () => {
  it('reads the app\'s own feature list, one plain line per area', () => {
    const l = featureLines();
    expect(l.length).toBeGreaterThanOrEqual(8);
    expect(l.find(x => x.startsWith('Arranging: '))).toContain('warp markers');
    expect(l.join('\n')).not.toMatch(/\]\(|\*\*|`/);
  });
  it('keeps whole items when an area is long', () => {
    const long = featureLines(`| **Area** | ${'one thing; '.repeat(100)}last |`)[0];
    expect(long.length).toBeLessThan(350);
    expect(long.endsWith('one thing')).toBe(true);
  });
});

describe('askPrompt', () => {
  it('names this version, what is open, the lists and the question last', () => {
    const p = askPrompt('  jak dodać kanał?  ', ctx());
    expect(p).toContain(`StinStudio ${VERSION}`);
    expect(p).toContain('Open on my screen now: Playlist, Piano roll.');
    expect(p).toContain('- File: Save, Export › Audio…');
    expect(p).toContain(': F9');
    expect(p.endsWith('MY QUESTION: jak dodać kanał?')).toBe(true);
  });

  it.each(['en', 'pl', 'de', 'ru'] as Lang[])('%s: never names Synkopa, its links or an old version, and fits in Claude\'s link', async lang => {
    await loadLang(lang); setLang(lang);
    try {
      const p = askPrompt('how?', ctx());
      expect(p).not.toMatch(/synkopa|miskibin|discord|deepwiki/i);
      // the version is the one being shipped, and no other version is mentioned
      expect(p.match(/StinStudio \d[\d.]*\d/g)).toEqual([`StinStudio ${VERSION}`]);
      expect([...new Set(p.match(/\b\d+\.\d+\.\d+\b/g))]).toEqual([VERSION]);
      // the real one also lists the menus (about 3,000 characters)
      expect(p.length).toBeLessThan(10_000);
    } finally { setLang('en'); }
  });

  it('leaves out what it does not know', () => {
    const p = askPrompt('x', { version: null, view: null, menus: [], keys: [] });
    expect(p).toContain('I use StinStudio, ');
    expect(p).not.toMatch(/on my screen|MENUS|KEYS/);
  });
});

it('links go to StinStudio\'s own page and the two AI sites only', () => {
  expect(REPO_URL).toBe('https://github.com/stinstinstin-bit/stinstudio');
  expect(DOCS_URL.startsWith(REPO_URL)).toBe(true);
  expect(ASK_SITES).toEqual({ claude: 'https://claude.ai/new', chatgpt: 'https://chatgpt.com/' });
});
