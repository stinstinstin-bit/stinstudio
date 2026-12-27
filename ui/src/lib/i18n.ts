import { createSignal } from './reactive';
import { en } from '../i18n/en';
import { pl } from '../i18n/pl';
import { names as fxNames } from '../i18n/names-fx';
import { names as synthNames, plNames } from '../i18n/names-synth';

export type Lang = 'en' | 'pl' | 'de' | 'ru';
const LANGS: Record<Lang, true> = { en: true, pl: true, de: true, ru: true };
type Dict = Record<keyof typeof en, string>;

const dictionaries: Partial<Record<Lang, Dict>> = { en, pl };
// Engine-owned names are translated for display only; unknown and user-given names pass through.
const names: Partial<Record<Lang, Record<string, string>>> = {
  en: { ...fxNames, ...synthNames }, pl: plNames,
};
const pending = new Map<Lang, Promise<void>>();
const [dictEpoch, setDictEpoch] = createSignal(0);

/** Load a lazy locale dictionary (`de` / `ru`) if not already resident. Failures fall back to English and clear `pending` for retry. */
export function loadLang(value: Lang): Promise<void> {
  if (dictionaries[value]) return Promise.resolve();
  let p = pending.get(value);
  if (!p) {
    p = (value === 'de'
      ? Promise.all([import('../i18n/de'), import('../i18n/names-de')]).then(([d, n]) => { dictionaries.de = d.de; names.de = n.names; })
      : Promise.all([import('../i18n/ru'), import('../i18n/names-ru')]).then(([d, n]) => { dictionaries.ru = d.ru; names.ru = n.names; })
    ).then(
      () => { pending.delete(value); setDictEpoch(v => v + 1); },
      err => { pending.delete(value); console.warn('[wave] failed to load locale', value, err); },
    );
    pending.set(value, p);
  }
  return p;
}

export function parseLang(value: unknown): Lang {
  return typeof value === 'string' && Object.hasOwn(LANGS, value) ? value as Lang : 'en';
}

export const dateLocale = () => lang() === 'en' ? 'en-GB' : lang();
const pluralRules: Partial<Record<Lang, Intl.PluralRules>> = {};
export const pluralForm = (n: number) => {
  const l = lang();
  return (pluralRules[l] ??= new Intl.PluralRules(l)).select(n);
};

export type TranslationKey = keyof typeof en;

const [langSignal, setLangSignal] = createSignal<Lang>('en');
/** Current language; also notifies reactive canvas/graph effects when a lazy dictionary finishes loading. */
export const lang = (): Lang => { dictEpoch(); return langSignal(); };
/** Cache key combining language and dictionary readiness so offscreen layers don't pin fallback English labels. */
export const langReadyKey = (): string => { const l = lang(); return dictionaries[l] ? l : `${l}:fallback`; };

/** Resolves once the currently selected language's dictionary is loaded (or falls back to English on failure). */
export function langReady(): Promise<void> {
  return loadLang(langSignal());
}

export function setLang(value: Lang): void {
  setLangSignal(value);
  if (typeof document !== 'undefined') document.documentElement.lang = value;
  if (!dictionaries[value]) void loadLang(value);
}

export function t(key: TranslationKey, vars: Record<string, string | number> = {}): string {
  const l = lang();
  const dict = dictionaries[l] ?? en;
  const text: string = dict[key];
  return text.replace(/\{([^{}]+)\}/g, (match, name: string) =>
    Object.prototype.hasOwnProperty.call(vars, name) ? String(vars[name]) : match);
}

/** Whether `text` is one of the app's own words in the current language, not something the user or a file named. */
export const isOwnText = (text: string): boolean => Object.values<string>(dictionaries[lang()] ?? en).includes(text);

/** The dictionary's name for a text the app wrote, or null (a name from the song, a text with values in it). */
export function textKey(text: string): string | null {
  const d = dictionaries[lang()] ?? en;
  for (const k in d) if ((d as Record<string, string>)[k] === text) return k;
  return null;
}
export function tName(name: string): string {
  const l = lang();
  const dictionary = names[l] ?? names.en!;
  return Object.hasOwn(dictionary, name) ? dictionary[name] : name;
}
