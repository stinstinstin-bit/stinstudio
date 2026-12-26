// Ableton Live's shortcuts (Settings › General › Shortcuts): the keys a Live user's hands know, in
// place of the FL ones they clash with. A key with an equivalent here is sent on as that shortcut,
// so every window (the Playlist, the Piano roll, a detached panel) answers it as its own.
import { typingIn } from '../lib/keys';
import { t } from '../lib/i18n';
import * as A from './actions';
import { prefs } from './prefs';
import { curBeat } from './telemetry';
import { say, U } from './ui';

type Combo = Pick<KeyboardEventInit, 'key' | 'code' | 'ctrlKey' | 'altKey'>;
/** Live's key → this app's shortcut for the same thing. */
const SAME: Record<string, Combo> = {
  'mod+KeyD': { key: 'b', code: 'KeyB', ctrlKey: true }, // duplicate
  'mod+KeyJ': { key: 'g', code: 'KeyG', ctrlKey: true }, // consolidate clips, join notes
  'mod+KeyU': { key: 'q', code: 'KeyQ', ctrlKey: true }, // quantize notes
  Digit0: { key: 'm', code: 'KeyM', altKey: true }, // deactivate clips or notes
  KeyM: { key: 't', code: 'KeyT', ctrlKey: true }, // computer MIDI keyboard
};
const ours = new WeakSet<Event>();

/** Split the selected clips at the song position (Live: Ctrl/Cmd+E). */
function split() {
  const at = curBeat();
  for (const id of U.sel) if (A.sliceAt(id, at)?.length) return;
  say(t('d.keys.splitNone'));
}

/** A keydown before any window sees it. */
export function liveKeyDown(e: KeyboardEvent) {
  if (prefs().shortcuts !== 'live' || ours.has(e) || e.altKey || typingIn(e.target as HTMLElement)) return;
  const mod = e.ctrlKey || e.metaKey, id = (mod ? 'mod+' : '') + e.code, target = e.target as HTMLElement | null;
  const doc = target?.ownerDocument ?? document;
  if (doc.querySelector('[aria-modal="true"]')) return; // a dialog has the keyboard
  const take = () => { e.preventDefault(); e.stopImmediatePropagation(); };
  if (id === 'mod+KeyT') { take(); if (!e.repeat) A.addTrack(); return; } // a new track (Shift: Live's MIDI track, the same here)
  if (e.shiftKey) return;
  if (id === 'mod+KeyE' && !doc.activeElement?.closest?.('.patwin') && !U.sessionView && !U.mixView) { take(); if (!e.repeat) split(); return; }
  const to = SAME[id]; if (!to) return;
  take();
  const ev = new KeyboardEvent('keydown', { ...to, repeat: e.repeat, bubbles: true, cancelable: true });
  ours.add(ev);
  (target ?? doc.body).dispatchEvent(ev);
}
