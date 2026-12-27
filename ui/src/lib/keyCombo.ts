// A key on the computer's keyboard with what is held beside it, as text: "Shift+KeyG", "Mod+Digit1"
// ("Mod" is Cmd on a Mac and Ctrl elsewhere, as everywhere in the app). Physical keys, so a link
// keeps its place whatever the keyboard's language.
import { t } from './i18n';
import { shortcuts } from './shortcutList';

type Pressed = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>;
const HOLDS = /^(Shift|Control|Alt|Meta|OS|Fn|CapsLock)/;

/** Null for a key that only goes with others (Shift alone). */
export function comboOf(e: Pressed): string | null {
  if (!e.code || HOLDS.test(e.code)) return null;
  return [e.ctrlKey || e.metaKey ? 'Mod' : '', e.altKey ? 'Alt' : '', e.shiftKey ? 'Shift' : '', e.code].filter(Boolean).join('+');
}
const NAMES: Record<string, string> = {
  Space: 'Space', Comma: ',', Period: '.', Slash: '/', Semicolon: ';', Quote: "'", BracketLeft: '[', BracketRight: ']', Backslash: '\\', Minus: '-', Equal: '=', Backquote: '`',
  ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓', NumpadAdd: 'Num +', NumpadSubtract: 'Num −', NumpadMultiply: 'Num *', NumpadDivide: 'Num /', NumpadDecimal: 'Num .', NumpadEnter: 'Num Enter',
};
/** As the menus write keys: "Ctrl+Shift+G". */
export const comboText = (combo: string) => combo.split('+').map(p => (p === 'Mod' ? 'Ctrl' : NAMES[p] ?? p.replace(/^Key|^Digit/, '').replace(/^Numpad/, 'Num '))).join('+');

/** Why a key cannot be linked: the system keeps it, or the app needs it to get out of things. */
export function refusal(combo: string): string | null {
  if (/^(Escape|Enter|Tab|Backspace)$/.test(combo)) return t('d.key.needed', { key: comboText(combo) });
  if (/^Mod\+(Alt\+)?(KeyQ|KeyW|KeyH|Space|Tab|Backquote)$|^Mod\+Shift\+(Digit[345]|KeyQ|Tab)$/.test(combo)) return t('d.key.system', { key: comboText(combo) });
  return null;
}
const same = (s: string) => s.toLowerCase().replace(/cmd/g, 'ctrl').split('+').map(x => x.trim()).sort().join('+');
/** What the app already does with a key, by its shortcut list; null when it is free. */
export function takenBy(combo: string): string | null {
  const want = same(comboText(combo));
  return shortcuts().find(([, keys]) => keys.split(/ · |, | \/ /).some(k => same(k) === want))?.[0] ?? null;
}
