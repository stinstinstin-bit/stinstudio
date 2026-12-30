// A DAW-local physical key chord, never an operating-system hotkey. Bare piano keys,
// transport keys and ordinary one-modifier shortcuts are deliberately unavailable.
type Key = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'> & { getModifierState?: (key: string) => boolean };
const special = /^(F(?:1[3-9]|2[0-4])|Pause|ScrollLock)$/;
const regular = /^(Key[A-Z]|Digit[0-9])$/;
export function pttChord(e: Key): string | null {
  if (e.getModifierState?.('AltGraph')) return null;
  const mods = [e.ctrlKey && 'Ctrl', e.metaKey && 'Cmd', e.altKey && 'Alt', e.shiftKey && 'Shift'].filter(Boolean);
  if (special.test(e.code) && !mods.length) return e.code;
  // Ctrl/Cmd+Alt+M is the existing MIDI mapping browser. Keep that, all one-modifier
  // shortcuts, and normal musical/typing keys free. Alt+Shift is also a usable chord.
  if (!regular.test(e.code) || mods.length < 2 || !e.altKey ||
      ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.code === 'KeyM')) return null;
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
