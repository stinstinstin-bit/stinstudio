// The Mix view (F9): the mixer fills the workspace under the toolbar; the Playlist, the docked
// panels, the docked mixer and the floating Channel Rack / Piano roll are hidden (kept mounted,
// so their scroll and zoom survive), effect windows still float above. Leaving it gives back the
// arrange layout as it was on the way in (`takeArrange` / `restoreArrange`).
import { createSignal } from '../lib/reactive';
import type { Id } from '../api/types';
import { t } from '../lib/i18n';
import { restoreArrange, takeArrange, type Arrange } from '../lib/mixer';
import { insName, S } from './store';
import { detached, docked, say, setU, tucked, U } from './ui';
import { focusDetached } from './detach';
import { clearOf } from '../lib/winPlace';
import { setWin, topFloating, win } from './winOrder';

let saved: Arrange | null = null, savedPlugs = new Set<number>();

/** The keyboard was in something the Mix view hides (the Playlist, a docked or floating pattern panel): let it go. */
function releaseHiddenFocus() {
  const ae = document.activeElement as HTMLElement | null;
  if (ae && ae !== document.body && (ae.closest('.workcol') || ae.closest('.patwin') || ae.closest('.mixdock'))) ae.blur();
}

export function enterMixView() {
  if (U.mixView) return;
  // a detached Mixer already has a window of its own to fill: bring it up rather than open a second Mixer
  if (detached('mix')) { showMixer(); return; }
  saved = takeArrange(U);
  savedPlugs = new Set(U.plugs.map(p => p.fxId));
  releaseHiddenFocus();
  setU('mixView', true);
}

/** Back to the arrange layout. True when the Mix view was on (callers about to show a pattern window then do it in the arrange layout). */
export function leaveMixView(): boolean {
  if (!U.mixView) return false;
  const a = saved; saved = null;
  const patch = a ? restoreArrange(a) : {};
  // an effect window opened in the Mix view stays shown: the arrange layout's "windows hidden" does not swallow it
  if (U.plugs.some(p => !savedPlugs.has(p.fxId))) delete patch.plugsHidden;
  setU({ ...patch, mixView: false });
  return true;
}

export function toggleMixView() { if (!leaveMixView()) enterMixView(); }

/** The insert the mixer was last asked to show (`n` changes on every request, so the same insert scrolls into view again). */
const [revealed, setRevealed] = createSignal<{ id: Id; n: number } | null>(null);
export { revealed };
/**
 * The mixer follows an insert picked elsewhere (a mixer box's wheel, drag or list): its strip is
 * scrolled into view where the mixer shows. Unlike `showInsert` the mixer is not opened.
 */
export function followInsert(id: Id) {
  if (S.project.inserts.some(m => m.id === id)) setRevealed({ id, n: (revealed()?.n ?? 0) + 1 });
}
/**
 * Double-click on something that plays through a mixer insert (a sample or channel window's
 * header, a track's number): the mixer shows that insert — expanded when it was collapsed, the
 * strip selected and scrolled into view, its effects in the chain panel (FL).
 */
export function showInsert(id: Id | null | undefined) {
  const m = id == null ? undefined : S.project.inserts.find(x => x.id === id);
  if (!m) return;
  setU({ mixSel: m.id, fxSel: m.fx[0]?.id ?? null, ...(U.deviceDock ? { deviceScope: 'insert' as const, deviceEdit: 'effect' as const } : {}) });
  if (!U.mixView) showMixer();
  setRevealed({ id: m.id, n: (revealed()?.n ?? 0) + 1 });
  say(t('c.mix.shown', { name: insName(m) }));
  if (!U.mixView && docked('mix') && typeof requestAnimationFrame === 'function') requestAnimationFrame(uncoverMixer);
}

/**
 * The docked Mixer just shown stays in sight: the sample and channel windows (where the double-click
 * on the header or the MIXER box came from) move off it, above, below or beside it, whichever hides
 * least of it. A floating Mixer comes to the front instead (`mixFront`).
 */
function uncoverMixer() {
  const dock = document.querySelector('.mixdock')?.getBoundingClientRect(), area = document.querySelector('.workcol')?.getBoundingClientRect();
  if (!dock || !area || !dock.width || !dock.height) return;
  const bounds = { x: 0, y: area.top, w: window.innerWidth, h: window.innerHeight - area.top };
  const place = (sel: string, set: (x: number, y: number) => void) => {
    const r = document.querySelector(sel)?.getBoundingClientRect();
    const p = r && clearOf({ x: r.left, y: r.top, w: r.width, h: r.height }, { x: dock.left, y: dock.top, w: dock.width, h: dock.height }, bounds);
    if (p) set(p.x, p.y);
  };
  if (U.editor) place('.win[data-editor]', (x, y) => setU('editor', e => e && { ...e, x, y }));
  if (win()) place('.win.chanwin:not([data-editor])', (x, y) => setWin(v => v && { ...v, x, y }));
}

// ---- the Mixer as a window (FL: F9 shows / hides it; docked or detached like the other windows)

/** Bring the floating Mixer in front of the other floating windows (showing them if F5 tucked them away). */
export function mixFront() {
  if (U.mixMin) return;
  if (detached('mix')) { focusDetached('mix'); return; }
  if (docked('mix')) return;
  if (U.mixWin.z === U.zTop && !tucked(U.mixWin.z)) return;
  const z = U.zTop + 1;
  setU({ zTop: z, mixWin: { ...U.mixWin, z } });
}
/** Show the Mixer (docked: open its panel; floating: open the window in front). */
export function showMixer() {
  if (U.deviceDock) setU('deviceRestoreMixer', false);
  if (U.mixMin) setU('mixMin', false);
  if (!docked('mix') && !detached('mix')) return mixFloated(); // whole on the screen, wherever it was left
  mixFront();
}
/** Hide the Mixer (×, Esc, F9): docked or floating it goes away entirely, like the Channel Rack and the Piano roll. */
export function hideMixer() {
  leaveMixView();
  setU({ mixMin: true, deviceRestoreMixer: false });
  say(t('c.mv.hidden'));
}
/** The Mixer floats again: its window kept on screen and in front. */
export function mixFloated() {
  const W = window.innerWidth, H = window.innerHeight, o = U.mixWin;
  const w = Math.min(o.w, W - 20), h = Math.min(o.h, H - 60);
  setU('mixWin', { ...o, w, h, x: Math.max(0, Math.min(o.x, W - w)), y: Math.max(44, Math.min(o.y, H - h)) });
  mixFront();
}
/** F9 / the toolbar's mixer button: maximized → back; hidden → shown; floating behind → in front; else hidden. */
export function toggleMixer() {
  if (leaveMixView()) return;
  if (U.mixMin) return showMixer();
  if (!docked('mix') && !detached('mix') && topFloating()?.kind !== 'mix') return mixFront();
  hideMixer();
}
