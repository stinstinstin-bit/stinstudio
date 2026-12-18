import { afterEach, describe, expect, it, vi } from 'vitest';
import { en } from '../i18n/en';
import { de } from '../i18n/de';
import { ru } from '../i18n/ru';
import { pl } from '../i18n/pl';
import { names as fxNames } from '../i18n/names-fx';
import { names as synthNames, plNames } from '../i18n/names-synth';
import { names as deNames } from '../i18n/names-de';
import { names as ruNames } from '../i18n/names-ru';
import { barsText, notesText } from './pattern';
import { initPrefs, prefs } from '../state/prefs';
import { lang, loadLang, parseLang, setLang, t, tName } from './i18n';

vi.mock('../state/actions', () => ({ projectSave: vi.fn() }));

afterEach(() => { setLang('en'); vi.unstubAllGlobals(); });

describe('localization', () => {
  it.each([de, ru, pl])('has matching dictionary keys', dictionary => {
    expect(Object.keys(dictionary).sort()).toEqual(Object.keys(en).sort());
  });
  it.each([de, ru])('preserves interpolation tokens in every message', dictionary => {
    const tokens = (s: string) => (s.match(/\{[^{}]+\}/g) ?? []).sort();
    for (const key of Object.keys(en) as (keyof typeof en)[]) {
      expect(dictionary[key].trim(), key).not.toBe('');
      expect(tokens(dictionary[key]), key).toEqual(tokens(en[key]));
    }
  });
  // Machine translation tends to drift whitespace and punctuation: a leading space that
  // glues a message onto the previous one, or a bracket / quote that loses its partner.
  const edges = (s: string) => [s.match(/^\s*/)![0], s.match(/\s*$/)![0]];
  const bracketsBalanced = (s: string) => {
    // Quote pairs first ("…", „…“, «…», “…”), then () and [] must nest properly.
    let rest = s.replace(/„[^„“”«»]*[“”]/g, '').replace(/«[^«»]*»/g, '').replace(/“[^“”„]*”/g, '');
    if (/[„“”«»]/.test(rest) || (rest.match(/"/g) ?? []).length % 2) return false;
    rest = rest.replace(/"[^"]*"/g, '');
    const stack: string[] = [];
    for (const ch of rest) {
      if (ch === '(' || ch === '[') stack.push(ch);
      else if (ch === ')' || ch === ']') if (stack.pop() !== (ch === ')' ? '(' : '[')) return false;
    }
    return stack.length === 0;
  };
  it.each([['de', de], ['ru', ru], ['pl', pl]] as const)('keeps leading and trailing whitespace in %s', (_, dictionary) => {
    for (const key of Object.keys(en) as (keyof typeof en)[]) {
      expect.soft(edges(dictionary[key]), key).toEqual(edges(en[key]));
    }
  });
  it.each([['de', de], ['ru', ru], ['pl', pl]] as const)('keeps brackets and quotes balanced in %s', (_, dictionary) => {
    for (const key of Object.keys(en) as (keyof typeof en)[]) {
      if (bracketsBalanced(en[key])) expect.soft(bracketsBalanced(dictionary[key]), `${key}: ${dictionary[key]}`).toBe(true);
    }
  });
  it('defaults to English for invalid preferences', () => {
    for (const value of ['xx', 'constructor', null, 2]) expect(parseLang(value)).toBe('en');
  });
  it('defaults to English and interpolates values', () => {
    expect(lang()).toBe('en');
    expect(t('startup.failed', { error: 'test' })).toBe('StinStudio: failed to start UI\ntest');
  });
  it('uses Russian count forms across units and teens', async () => {
    await loadLang('ru');
    setLang('ru');
    expect([1, 2, 5, 11, 21, 22].map(barsText)).toEqual(['1 такт', '2 такта', '5 тактов', '11 тактов', '21 такт', '22 такта']);
    expect([1, 2, 5].map(notesText)).toEqual(['1 нота', '2 ноты', '5 нот']);
  });
  it.each([deNames, ruNames])('covers every engine-owned display name', dictionary => {
    expect(Object.keys(dictionary).sort()).toEqual(Object.keys({ ...fxNames, ...synthNames, ...plNames }).sort());
  });
  it.each(['en', 'pl', 'de', 'ru'] as const)('passes unknown names through in %s', async language => {
    await loadLang(language);
    setLang(language);
    expect(tName('User preset')).toBe('User preset');
    expect(tName('constructor')).toBe('constructor');
  });
  it('shows factory synth presets in the interface language (English in the engine)', () => {
    expect(tName('Arp Digital')).toBe('Arp Digital');
    expect(tName('Klawisze')).toBe('Keys'); // categories stay Polish in the engine
    setLang('pl');
    expect(tName('Arp Digital')).toBe('Arp Cyfrowy');
    expect(tName('Klawisze')).toBe('Klawisze');
  });
  it.each(['pl', 'de', 'ru'])('loads saved language %s and updates the document', saved => {
    vi.stubGlobal('localStorage', { getItem: () => JSON.stringify({ lang: saved }) });
    const documentElement = { lang: '' };
    vi.stubGlobal('document', { documentElement });
    initPrefs();
    expect(prefs().lang).toBe(saved);
    expect(lang()).toBe(saved);
    expect(documentElement.lang).toBe(saved);
  });
});
