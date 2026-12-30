// The computer keyboard as a piano (Ctrl+T, or the piano button by the transport). Physical keys
// (event.code), so the language of the keyboard does not matter. While it is on, those keys play
// instead of their shortcuts; PageDown / PageUp move the octave.
//
// *straight* (the default): like a real keyboard laid over the letters. A S D F G H J K L ; ' are the
// white keys from the base C (C4), W E T Y U O P the black ones above them, Z and X go an octave down
// and up. Tab is the sustain pedal: hold it and notes ring until it is let go, tap it twice and it
// stays down until the next tap. Every other letter keeps its shortcut, and Shift gives them all back.
//
// *rows* (FL Studio's): two octaves, Z S X D C V G B H N J M , L . ; / from the base C and
// Q 2 W 3 E R 5 T 6 Y 7 U I 9 O 0 P [ = ] an octave up.
//
// The *song scale* layout ("no wrong notes"): every key plays a note of the song key's scale,
// so nothing outside it can sound. Each letter row is a run of the scale from its root: Z X C V…
// from the root in the base octave, A S D F… an octave up, Q W E R… two octaves up. With no song
// key it plays C major and says so. Its number row is the chord keys: 1 to 7 play the chords of
// the scale's degrees (a triad stacked in the scale's thirds: in A minor 1 = Am, 3 = C, 5 = Em),
// below the base octave, so a hand on the digits plays chords while the other plays the letters.
import { createSignal } from '../lib/reactive';
import { be } from '../api/backend';
import type { Id } from '../api/types';
import { t } from '../lib/i18n';
import { noteName } from '../lib/pitch';
import { say } from './ui';
import { songKey, keyName } from './songKey';
import { scaleMask } from '../lib/pitch';

/** The straight layout, in semitones from the base C. */
const STRAIGHT = new Map<string, number>([['KeyA', 0], ['KeyW', 1], ['KeyS', 2], ['KeyE', 3], ['KeyD', 4], ['KeyF', 5], ['KeyT', 6], ['KeyG', 7], ['KeyY', 8], ['KeyH', 9],
  ['KeyU', 10], ['KeyJ', 11], ['KeyK', 12], ['KeyO', 13], ['KeyL', 14], ['KeyP', 15], ['Semicolon', 16], ['Quote', 17]]);
const LOW = ['KeyZ', 'KeyS', 'KeyX', 'KeyD', 'KeyC', 'KeyV', 'KeyG', 'KeyB', 'KeyH', 'KeyN', 'KeyJ', 'KeyM', 'Comma', 'KeyL', 'Period', 'Semicolon', 'Slash'];
const HIGH = ['KeyQ', 'Digit2', 'KeyW', 'Digit3', 'KeyE', 'KeyR', 'Digit5', 'KeyT', 'Digit6', 'KeyY', 'Digit7', 'KeyU', 'KeyI', 'Digit9', 'KeyO', 'Digit0', 'KeyP', 'BracketLeft', 'Equal', 'BracketRight'];
const OFFSET = new Map<string, number>([...LOW.map((c, i) => [c, i] as const), ...HIGH.map((c, i) => [c, 12 + i] as const)]);
/** The song scale layout's rows, bottom to top: each a run of the scale, an octave above the one below. */
const SCALE_ROWS = [
  ['KeyZ', 'KeyX', 'KeyC', 'KeyV', 'KeyB', 'KeyN', 'KeyM', 'Comma', 'Period', 'Slash'],
  ['KeyA', 'KeyS', 'KeyD', 'KeyF', 'KeyG', 'KeyH', 'KeyJ', 'KeyK', 'KeyL', 'Semicolon', 'Quote'],
  ['KeyQ', 'KeyW', 'KeyE', 'KeyR', 'KeyT', 'KeyY', 'KeyU', 'KeyI', 'KeyO', 'KeyP', 'BracketLeft', 'BracketRight'],
];
const SCALE_POS = new Map<string, [number, number]>(SCALE_ROWS.flatMap((row, r) => row.map((c, i) => [c, [r, i]] as const)));
/** The song scale layout's chord keys: 1 to 7 play the chords of the scale's degrees. */
const CHORD_KEYS = ['Digit1', 'Digit2', 'Digit3', 'Digit4', 'Digit5', 'Digit6', 'Digit7'];
const CHORD_DEG = new Map(CHORD_KEYS.map((c, i) => [c, i] as const));
const KEY = 'wave.typingKeys';

export type TypingLayout = 'straight' | 'rows' | 'scale';
function load(): { on: boolean; base: number; layout: TypingLayout } {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    // as left (FL): the lit toolbar switch shows the letters play notes
    return { on: v.on === true, base: typeof v.base === 'number' ? v.base : 60, layout: v.layout === 'scale' || v.layout === 'rows' ? v.layout : 'straight' };
  } catch { return { on: false, base: 60, layout: 'straight' }; }
}
const init = load();
const [typingOn, setOn] = createSignal(init.on);
const [typingBase, setBase] = createSignal(init.base);
const [typingLayout, setLayoutSig] = createSignal<TypingLayout>(init.layout);
export { typingLayout };
/** Keys sounding right now (MIDI numbers), for the piano roll's keyboard. */
const [typingHeld, setHeld] = createSignal<number[]>([]);
export { typingBase, typingHeld, typingOn };

const save = () => { try { localStorage.setItem(KEY, JSON.stringify({ on: typingOn(), base: typingBase(), layout: typingLayout() })); } catch { /* private window */ } };

/** The scale the song scale layout plays: the song key (its root and scale), else C major. */
export function typingScale(): { root: number; scale: number; known: boolean } {
  const k = songKey();
  return k.from === 'none' ? { root: 0, scale: 1, known: false } : { root: k.root, scale: k.scale, known: true };
}
/** The semitones of a scale above its root, lowest first (C major: 0 2 4 5 7 9 11). */
function steps(scale: number): number[] {
  const m = scaleMask(scale);
  return Array.from({ length: 12 }, (_, i) => i).filter(i => (m >> i) & 1);
}
/** The MIDI key a physical key plays in the current layout, or null when it is not a note there. */
export function keyFor(code: string): number | null {
  if (typingLayout() !== 'scale') {
    const o = (typingLayout() === 'rows' ? OFFSET : STRAIGHT).get(code);
    return o == null ? null : Math.min(127, typingBase() + o);
  }
  const pos = SCALE_POS.get(code); if (!pos) return null;
  const sc = typingScale(), st = steps(sc.scale), n = st.length;
  // row r starts at the root r octaves up; along the row the scale climbs degree by degree
  const d = pos[0] * n + pos[1];
  let k = typingBase() + sc.root + 12 * Math.floor(d / n) + st[d % n];
  // past the top of MIDI an octave down, never a clamp to 127 (B, likely outside the scale)
  while (k > 127) k -= 12;
  return k;
}
/** The MIDI keys a chord key plays in the song scale layout (degree 1 to 7, a triad of the scale's
 *  thirds rooted an octave under the base), or null when it is not a chord key there. */
export function chordFor(code: string): number[] | null {
  if (typingLayout() !== 'scale') return null;
  const deg = CHORD_DEG.get(code); if (deg == null) return null;
  const sc = typingScale(), st = steps(sc.scale), n = st.length;
  const at = (d: number) => typingBase() - 12 + sc.root + 12 * Math.floor(d / n) + st[d % n];
  return [deg, deg + 2, deg + 4].map(at).map(k => Math.max(0, Math.min(127, k)));
}
/** The notes the bottom and top rows start on, for the toolbar's tooltip and label. */
export const typingZ = () => (typingLayout() === 'straight' ? typingBase() : keyFor('KeyZ') ?? typingBase());
export const typingQ = () => keyFor('KeyQ') ?? typingBase() + 12;
/** "the song scale (A minor)" / "C major (no song key yet)" for the status line. */
export const scaleText = () => { const sc = typingScale(); return sc.known ? keyName(sc) : t('b.tk.noKey'); };
const held = new Map<string, { ch: Id; keys: number[] }>();
const syncHeld = () => setHeld([...held.values()].flatMap(h => h.keys));

export const baseText = () => noteName(typingBase()) + '–' + noteName(typingBase() + 31);

/** Plugin windows follow the typing keyboard: its keys play from a focused plugin window too (`plugin-key`). */
export function syncTypingToPlugins() { be().pluginTypingKeys(typingOn(), typingLayout() === 'scale', typingLayout() === 'straight').catch(() => {}); }

/** A key StinStudio took from a focused plugin window, as the main window's key handlers read it
 *  (not dispatched: no target, so no text field claims it). */
export function pluginKeyEvent(k: { code: string; key: string; down: boolean; shift: boolean; ctrl: boolean; alt: boolean }): KeyboardEvent {
  return {
    type: k.down ? 'keydown' : 'keyup', code: k.code, key: k.key, shiftKey: k.shift, ctrlKey: k.ctrl, altKey: k.alt, metaKey: false,
    repeat: false, target: null, defaultPrevented: false, preventDefault() {}, stopPropagation() {},
  } as unknown as KeyboardEvent;
}

export function setTypingOn(on: boolean) {
  if (!on) releaseAll();
  setOn(on); save(); syncTypingToPlugins();
  say(!on ? t('b.tk.off') : typingLayout() === 'scale' ? t('b.tk.onScale', { scale: scaleText() })
    : typingLayout() === 'straight' ? t('b.tk.onStraight', { a: noteName(typingBase()) }) : t('b.tk.on', { z: noteName(typingBase()), q: noteName(typingBase() + 12) }));
}
/** Piano (straight, or FL's two rows) or the song's scale (only its notes). */
export function setTypingLayout(layout: TypingLayout) {
  if (layout === typingLayout()) return;
  releaseAll(); setLayoutSig(layout); save(); syncTypingToPlugins();
  say(layout === 'scale' ? t('b.tk.layoutScale', { scale: scaleText() }) : layout === 'rows' ? t('b.tk.layoutPiano') : t('b.tk.onStraight', { a: noteName(typingBase()) }));
}
export function shiftOctave(d: number) {
  const b = Math.min(96, Math.max(12, typingBase() + 12 * d));
  if (b === typingBase()) return;
  releaseNotes(); setBase(b); save();
  say(typingLayout() === 'straight' ? t('b.tk.shiftStraight', { a: noteName(b) }) : t('b.tk.shift', { z: noteName(b), q: noteName(b + 12) }));
}

/** True when the key is a piano key in typing mode (then shortcuts must leave it alone). */
export function isTypingKey(e: KeyboardEvent): boolean {
  const l = typingLayout();
  // straight: Shift gives the letters their shortcuts back (Shift + Tab leaves the pedal alone too)
  if (l === 'straight' && e.shiftKey && !e.code.startsWith('Page')) return false;
  const note = e.code === 'Tab' || (l === 'scale' ? SCALE_POS.has(e.code) || CHORD_DEG.has(e.code) : l === 'rows' ? OFFSET.has(e.code) : STRAIGHT.has(e.code) || e.code === 'KeyZ' || e.code === 'KeyX');
  return typingOn() && !e.ctrlKey && !e.metaKey && !e.altKey && (note || e.code === 'PageUp' || e.code === 'PageDown');
}

/** Key down: plays on `ch` (from `target`). Returns true when the key was taken. */
export function typingDown(e: KeyboardEvent, target: () => Id | null): boolean {
  if (!isTypingKey(e)) return false;
  e.preventDefault();
  if (e.code === 'PageUp' || e.code === 'PageDown') { if (!e.repeat) shiftOctave(e.code === 'PageUp' ? 1 : -1); return true; }
  if (e.code === 'Tab') { if (!e.repeat) pedalDown(); return true; }
  if (typingLayout() === 'straight' && (e.code === 'KeyZ' || e.code === 'KeyX')) { if (!e.repeat) shiftOctave(e.code === 'KeyX' ? 1 : -1); return true; }
  if (e.repeat || held.has(e.code)) return true;
  const ch = target();
  if (ch == null) { say(t('b.tk.noCh')); return true; }
  const keys = chordFor(e.code) ?? [keyFor(e.code)!];
  held.set(e.code, { ch, keys }); syncHeld();
  for (const key of keys) be().typingNote({ ch, key, vel: e.shiftKey ? 1 : 0.8, on: true, capture: true }).catch(err => console.warn(err));
  return true;
}
/** Notes off: a key held by another typing key (a chord sharing a note) keeps sounding. */
function release(h: { ch: Id; keys: number[] }) {
  const still = new Set([...held.values()].filter(o => o.ch === h.ch).flatMap(o => o.keys));
  for (const key of h.keys) if (!still.has(key)) be().typingNote({ ch: h.ch, key, on: false, capture: true }).catch(err => console.warn(err));
}
// ---- the pedal
/** Up, down while held, or kept down by a double tap. */
const [typingPedal, setPedal] = createSignal<'up' | 'down' | 'kept'>('up');
export { typingPedal };
/** Two taps within this keep it down. */
const DOUBLE_MS = 320;
let lastTap = -1e9, tapHeld = false;
export function pedalDown() {
  if (tapHeld) return;
  tapHeld = true;
  const now = performance.now(), twice = now - lastTap < DOUBLE_MS;
  lastTap = twice ? -1e9 : now;
  const was = typingPedal();
  // a tap on a kept pedal lets it go when the key comes up
  setPedal(was === 'kept' ? 'down' : twice ? 'kept' : 'down');
  if (was === 'kept') lastTap = -1e9;
  if (was === 'up') be().typingSustain(true).catch(err => console.warn(err));
  if (typingPedal() === 'kept') say(t('b.tk.pedalKept'));
}
export function pedalUp() {
  tapHeld = false;
  if (typingPedal() !== 'down') return;
  setPedal('up');
  be().typingSustain(false).catch(err => console.warn(err));
}
/** The pedal button: keeps it down, or lets it go. */
export function togglePedal() {
  if (typingPedal() !== 'up') return pedalOff();
  setPedal('kept');
  be().typingSustain(true).catch(err => console.warn(err));
}
function pedalOff() {
  tapHeld = false; lastTap = -1e9;
  if (typingPedal() === 'up') return;
  setPedal('up');
  be().typingSustain(false).catch(() => {});
}

export function typingUp(e: KeyboardEvent) {
  if (e.code === 'Tab') return pedalUp();
  const h = held.get(e.code); if (!h) return;
  held.delete(e.code); syncHeld();
  release(h);
}
/** Window lost focus / mode off: no key stays stuck. */
export function releaseAll() { releaseNotes(); pedalOff(); }
function releaseNotes() {
  for (const h of held.values()) for (const key of h.keys) be().typingNote({ ch: h.ch, key, on: false, capture: true }).catch(() => {});
  held.clear(); syncHeld();
}

/** The MIDI key of scale degree `d` (0 = the root, 7 = the root an octave up in a 7-note scale)
 *  of the song scale, counted from the base octave: what the trackpad instrument plays. */
export function scaleKeyAt(d: number): number {
  const sc = typingScale(), st = steps(sc.scale), n = st.length;
  let k = typingBase() + sc.root + 12 * Math.floor(d / n) + st[((d % n) + n) % n];
  while (k > 127) k -= 12;
  return Math.max(0, k);
}
/** How many notes the song scale has in an octave (7 for major and minor, 5 for a pentatonic). */
export const scaleSize = () => steps(typingScale().scale).length;
