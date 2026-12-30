// A DAW-local physical key chord, never an operating-system hotkey. Bare piano keys,
// Essential transport and operating-system shortcuts stay reserved.
type Key = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'> & { getModifierState?: (key: string) => boolean };
const bindable = /^(Key[A-Z]|Digit[0-9]|F(?:[1-9]|1[0-9]|2[0-4])|Pause|ScrollLock|Backquote|BracketLeft|BracketRight|Backslash|Minus|Equal|Comma|Period|Slash|Semicolon|Quote|Space|IntlBackslash)$/;
// An explicitly assigned binding may override a DAW shortcut, but essential
// text editing, OS shortcuts, and unmodified Space (transport) remain reserved.
export function pttChord(e: Key): string | null {
  if (e.getModifierState?.('AltGraph') || !bindable.test(e.code)) return null;
  const mods = [e.ctrlKey && 'Ctrl', e.metaKey && 'Cmd', e.altKey && 'Alt', e.shiftKey && 'Shift'].filter(Boolean);
  if (!mods.length && e.code === 'Space') return null;
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && /^(Key[QWAZXCVHSNMOP]|Space)$/.test(e.code)) return null;
  if ((e.ctrlKey || e.metaKey) && e.altKey && !e.shiftKey && e.code === 'KeyM') return null;
  return [...mods,e.code].join('+');
}
export function validPttBinding(v: unknown): string {
  if (typeof v !== 'string') return '';
  const parts = v.split('+'), code = parts.pop() ?? '';
  const chord = pttChord({ code, ctrlKey:parts.includes('Ctrl'), metaKey:parts.includes('Cmd'), altKey:parts.includes('Alt'), shiftKey:parts.includes('Shift') });
  return chord === v ? v : '';
}
export const pttBindingLabel = (v:string) => v.replace(/\bKey([A-Z])\b/g,'$1').replace(/\bDigit([0-9])\b/g,'$1');
export function pttChordReleased(binding: string, e: Key): boolean {
  const bits=binding.split('+'), code=bits.pop();
  return e.code===code||(bits.includes('Ctrl')&&!e.ctrlKey)||(bits.includes('Cmd')&&!e.metaKey)||(bits.includes('Alt')&&!e.altKey)||(bits.includes('Shift')&&!e.shiftKey);
}
