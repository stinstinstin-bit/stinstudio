// The trackpad instrument: a pad window played with the MacBook trackpad (or a mouse). Left to
// right is pitch in the song's scale (two octaves from the typing keyboard's base), up and down
// is brightness (the low-pass of the channel's own mixer track, the strip EQ, while the finger is
// down: it springs back when it lifts, so nothing is left changed), and pressing harder plays
// louder (Force Touch pressure, read when each note starts). Notes go out through the typing
// keyboard's note path, so they play the selected channel and record like typed notes.
import { createSignal } from 'solid-js';
import { be } from '../api/backend';
import type { Id, Insert } from '../api/types';
import { eqOf } from '../lib/stripEq';
import { t } from '../lib/i18n';
import { Gesture } from './edit';
import { selChan } from './pattern';
import { plain, S } from './store';
import { scaleKeyAt, scaleSize } from './typingKeys';
import { say } from './ui';
import { brightHz } from '../lib/trackpad';
export { brightHz, padVelocity } from '../lib/trackpad';

const [open, setOpen] = createSignal(false);
export { open as trackpadOpen };
export function openTrackpad() { setOpen(true); say(t('c.tp.open')); }
export function closeTrackpad() { padUp(); setOpen(false); }

/** Two octaves of the scale across the pad. */
export const padCells = () => scaleSize() * 2;
/** The key cell `i` of the pad plays. */
export const padKey = (i: number) => scaleKeyAt(i);
let held: { ch: Id; key: number } | null = null;
let bright: { g: Gesture; orig: Insert } | null = null;
const [cell, setCell] = createSignal<number | null>(null);
export { cell as padCell };

function off() {
  if (held) be().typingNote({ ch: held.ch, key: held.key, on: false }).catch(err => console.warn(err));
  held = null;
}

/** The finger at cell `i`, brightness `b` (0..1), with loudness `vel`: a new cell strikes a new note. */
export function padAt(i: number, b: number, vel: number) {
  const ch = selChan()?.id;
  if (ch == null) { padUp(); say(t('b.tk.noCh')); return; }
  if (held && held.ch !== ch) padUp();
  if (cell() !== i || !held) {
    off();
    const key = padKey(i);
    held = { ch, key };
    setCell(i);
    be().typingNote({ ch, key, vel, on: true }).catch(err => console.warn(err));
  }
  setBright(ch, b);
}

function setBright(ch: Id, b: number) {
  const ins = S.project.channels?.find(c => c.id === ch)?.insert;
  // the master would darken the whole song: brightness needs the channel on a track of its own
  if (!ins) return;
  const m = S.project.inserts.find(x => x.id === ins);
  if (!m) return;
  if (!bright) bright = { g: new Gesture(t('c.tp.bright')), orig: plain(m) };
  const eq = eqOf(bright.orig);
  bright.g.update([{ op: 'putInsert', insert: { ...bright.orig, eq: { ...eq, on: true, lp: Math.min(eq.lp, brightHz(b)) } } }]);
}

/** The finger lifts: the note stops, the brightness springs back (no undo step is left). */
export function padUp() {
  off();
  setCell(null);
  if (bright) {
    bright.g.update([{ op: 'putInsert', insert: bright.orig }]);
    bright.g.end();
    bright = null;
  }
}
