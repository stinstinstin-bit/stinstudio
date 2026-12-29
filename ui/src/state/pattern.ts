import { withGrovePreset } from '../lib/grove';
import { withVertexPreset } from '../lib/vertex';
import { cloneRack, isRack, newRack, ownerOf } from '../lib/stinRack';
import { chainHidden } from './racks';
import { rememberSample } from './recentSamples';
// Pattern commands: the current pattern (FL's pattern selector), the Channel Rack and Piano roll
// windows, pattern and channel edits, auditions and the pattern loop preview.
// Every edit is an op (putPattern / putChannel / removeChannel) and one undo step.
import { createRoot } from 'solid-js';
import { createSignal, watch } from '../lib/reactive';
import { inFilter, liveFilter, type RackFilter } from '../lib/rackGroups';
import { topFloating } from './winOrder';
import { t, tName } from '../lib/i18n';
import { HYBRID_DEFAULT_INSTRUMENT, hybridLayerName, hybridView, newHybridChannel, newSynthChannel } from '../lib/synth';
import { RES_PRESETS, resonatorDefault } from '../lib/resonator';
import { nextRoleColor, CHANNEL_PALETTE, FAMILY } from '../lib/color';
import { guessIcon, sampleIcon } from '../ui/instIcons';
import { planSplitByChannel } from '../lib/splitPattern';
import { prefs } from './prefs';
import { be } from '../api/backend';
import { keysInstrument } from '../lib/keysCatalog';
import { KEYS_DEFAULT_INSTRUMENT, KEYS_DYNAMICS, MB_BODY, MB_BRIGHTNESS, MB_MECHANICAL, MB_RELEASE, MB_RING, MB_SPREAD, SAMPLE_ROOT, samplerDefault, TOTAL_BEATS, tuneActive, VOL_UNITY, type Channel, type Id, type LibFile, type Note, type Op, type Pattern, type PluginInfo, type Project, type LoopMode, type AutoTarget, type AutoSampleSpec, type AutoPoint, type RackMode } from '../api/types';
import { baseName, clamp, mod } from '../lib/format';
import { barBeatsAt, compiledSig } from '../lib/signatures';
import { listedPatterns } from '../lib/instrumentTracks';
import { asTrackSound, swapFunc } from '../lib/slideBass';
import { withQuantize } from '../lib/feel';
import { barOf, barsText, burnChannelLoop, loopModeOf, cloneNotes, copyPattern, fitAutoLoops, laneFieldsOf, loops16Of, loopStepsOf, notesText, setChannelLoop, setLaneRate, setLoopMode, stepsOf } from '../lib/pattern';
import { exclusiveSoloOps, toggleLight } from '../lib/audibility';
import { withLane } from '../lib/ccLanes';
import { fitOnScreen, rackFitWidth } from '../lib/rack';
import { dockKeyAction } from '../lib/layout';
import { commit, enqueue, resync } from './edit';
import { planMoveNotes } from '../lib/moveNotes';
import { allocId, anyTrackSolo, findFx, plain, plainNotes, rawOf, S } from './store';
import { curBeat, tele } from './telemetry';
import { loopSpan, type BeatRange } from '../lib/patLoop';
import { detached, docked, say, setU, shiftTakesOpen, tucked, U } from './ui';
import { isMobile } from './mobile';
import { focusDetached } from './detach';
import { query } from '../ui/surfaces';
import { warnIfNoAudio } from './audioWatch';
import { markPlayCmd } from './telemetry';
import { leaveMixView } from './mixView';
import { planRoute, rangeSelect, routeNewChannels, toggleSelect } from '../lib/mixer';

/** Channel Rack geometry shared with the view (sizes the window to its content). */
export const rackLeft = () => prefs().rackLabelWidth;
export const RACK_HEAD = 34, RACK_ROW = 32;
/** Frame around the step grid (px): left of the first step and right of the last; above and below the rows. */
export const RACK_PAD_X = 10, RACK_PAD_Y = 8;
/** The column of select lights right of the step grid (FL), px. */
export const RACK_SEL_W = 18;
/** Horizontal room around the step grid in the rack: its left margin, the select lights, the border. */
export const RACK_FRAME_X = RACK_PAD_X + RACK_SEL_W + 2;
/**
 * Channel Rack step cell width and the inset of its button (px), per the "Step spacing" setting.
 * Every spacing keeps a 16 px button; only the gap between neighbours grows (4 / 8 / 12 px).
 * Fixed per setting: resizing the window shows more or fewer steps (the grid scrolls) instead of
 * stretching or squeezing them.
 */
export const RACK_SPACINGS = { normal: { cw: 20, pad: 2 }, roomy: { cw: 24, pad: 4 }, wide: { cw: 28, pad: 6 } } as const;
export type RackSpacing = keyof typeof RACK_SPACINGS;
// the phone view takes the widest cells: a fingertip, not a pointer (state/mobile.ts)
const spacing = () => (isMobile() ? RACK_SPACINGS.wide : RACK_SPACINGS[prefs().rackSpacing] ?? RACK_SPACINGS.normal);
/** Step cell width in the Channel Rack (px). */
export const stepW = () => spacing().cw;
/** Inset of a step button inside its cell (px): half the gap between two buttons. */
export const stepPad = () => spacing().pad;
/** The Channel Rack window's narrowest width (px). */
export const RACK_MIN_W = 480;

/** The pattern the engine loops on its own (PAT mode / preview). */
let previewId: Id | null = null;

const PCOLORS = CHANNEL_PALETTE;

export const patById = (id: Id | undefined | null) => (id == null ? undefined : S.project.patterns.find(p => p.id === id));
export const chanById = (id: Id | undefined | null) => (id == null ? undefined : S.project.channels?.find(c => c.id === id));
export const channels = () => S.project.channels ?? [];
/** The current pattern (the toolbar's pattern selector); the first one when it is gone. */
export const curPat = () => patById(U.pat) ?? S.project.patterns[0];
/** The selected channel (Piano roll, graph editor, typing keyboard); the first one when it is gone. */
export const selChan = () => chanById(U.selCh) ?? channels()[0];

// ---------------------------------------------------------------- current pattern

/** Make `id` the current pattern (FL's pattern selector): the rack, the roll and PAT mode follow, and the playlist paints it. */
export function setCurPattern(id: Id, quiet = false) {
  const pt = patById(id); if (!pt) return;
  // keep the selected channel; with none yet, the first one this pattern plays
  const selCh = chanById(U.selCh) ? U.selCh : channels().find(c => pt.notes.some(n => n.ch === c.id))?.id ?? channels()[0]?.id ?? null;
  setU({ pat: id, selCh, cur: { kind: 'pat', ref: id, clipId: null } });
  if (!quiet) say(t('b.st.curPat', { n: S.project.patterns.indexOf(pt) + 1, name: pt.name }));
}
createRoot(() => {
  // a pattern picked in the playlist or the browser (the paint brush) becomes the current one
  // (its fields, not its identity: a store write merges into the same object)
  watch(() => (U.cur?.kind === 'pat' ? U.cur.ref : null), ref => { if (ref != null && ref !== U.pat && patById(ref)) setU('pat', ref); });
  // PAT mode keeps looping the current pattern when it changes (FL)
  watch(() => curPat()?.id, id => { if (id != null && U.patPlaying && previewId !== id) void togglePreview(id); }, { defer: true });
});
/**
 * After the user switched patterns: a pattern that changed with no pattern window open would be
 * invisible (and a closed rack is hard to find), so the Channel Rack shows it. An open Piano roll
 * or rack already follows the current pattern; the Mix view is left alone.
 */
export function showPatternWindow() {
  if (!U.rackWin && !U.rollWin && !U.mixView) openRack();
}
/** Numpad + / −: the next / previous pattern (wraps). */
export function stepPattern(d: number) {
  const ps = listedPatterns(S.project); if (!ps.length) return;
  const i = Math.max(0, ps.findIndex(p => p.id === curPat()?.id));
  setCurPattern(ps[mod(i + d, ps.length)].id);
  showPatternWindow();
}
/** The blank pattern the wheel opened past the last one; dropped again if left untouched (FL). */
let scratchPat: Id | null = null;
const isBlank = (p: Pattern) => !p.notes.length && !S.project.clips.some(c => c.kind === 'pat' && c.ref === p.id);
/**
 * The wheel over a pattern selector (FL): previous / next without wrapping; past the last pattern a
 * new blank one. That blank pattern only stays once something is put in it: wheeling back off it
 * removes it again, so browsing does not leave a trail of empty patterns.
 */
export function scrollPattern(d: number) {
  const ps = listedPatterns(S.project); if (!ps.length) return;
  const i = Math.max(0, ps.findIndex(p => p.id === curPat()?.id));
  if (d > 0 && i === ps.length - 1) {
    if (isBlank(ps[i])) { showPatternWindow(); return; } // already on a blank one: nothing to add
    newPattern(); scratchPat = curPat()?.id ?? null;
    showPatternWindow();
    return;
  }
  const j = clamp(i + d, 0, ps.length - 1); if (j === i) return;
  const left = ps[i];
  setCurPattern(ps[j].id);
  if (left.id === scratchPat) {
    scratchPat = null;
    if (isBlank(left)) commit([{ op: 'removePattern', id: left.id }], t('b.st.delPat'));
  }
  showPatternWindow();
}
/** Numpad 1–9: the n-th pattern (1-based). */
export function pickPatternNum(n: number) {
  const pt = S.project.patterns[n - 1];
  if (!pt) { say(t('b.st.noPatN', { n })); return; }
  setCurPattern(pt.id);
  showPatternWindow();
}
/** F4: the first empty pattern after the current one, or a new one (FL "next empty pattern"). */
export function nextEmptyPattern() {
  const ps = S.project.patterns, i = ps.findIndex(p => p.id === curPat()?.id);
  const empty = [...ps.slice(i + 1), ...ps.slice(0, Math.max(0, i))].find(p => !p.notes.length);
  if (empty) setCurPattern(empty.id); else newPattern();
  showPatternWindow();
}

// ---------------------------------------------------------------- windows

type WinKey = 'rackWin' | 'rollWin';
const paneOf = (k: WinKey) => (k === 'rackWin' ? 'rack' : 'roll');
/** Docked or detached: not one of the main window's floating windows (no stacking order, no bring-to-front). */
const dockOf = (k: WinKey) => placed(paneOf(k));
/** The guided start holds the pane in its own frame (state/guide.ts registers this). */
let guideHolds: (id: 'rack' | 'roll') => boolean = () => false;
export function setGuidePanes(f: (id: 'rack' | 'roll') => boolean) { guideHolds = f; }
/** Laid out somewhere (docked in the main window, detached into a window of its own, or held
 *  by the guided start): not a floating window, so Esc, F6 / F7 and the stacking order leave it. */
const placed = (id: 'rack' | 'roll') => docked(id) || detached(id) || guideHolds(id);
/** The Channel Rack / Piano roll is open as a floating window (not docked): it counts among the window layer's windows. */
export const rackFloating = () => !!U.rackWin && !placed('rack');
export const rollFloating = () => !!U.rollWin && !placed('roll');
/** Bring a pattern window to the front of the window layer (showing the layer if it was tucked away). A docked panel has no front. */
function front(k: WinKey) {
  const w = U[k]; if (!w || dockOf(k)) return;
  if (w.z === U.zTop && !tucked(w.z)) return;
  const z = U.zTop + 1;
  setU('zTop', z); setU(k, 'z', z);
}
export const rackFront = () => front('rackWin');
export const rollFront = () => front('rollWin');
/** The window is open and visible on top of every other floating window. */
/** The floating pattern window is the one in front of every floating window (F6 / F7 then hide it). */
function onTop(k: WinKey) {
  return !!U[k] && !dockOf(k) && topFloating()?.kind === (k === 'rackWin' ? 'rack' : 'roll');
}
const SEL: Record<WinKey, string> = { rackWin: '.rackwin', rollWin: '.rollwin' };
/** The pattern window (floating or docked) has the keyboard. */
const hasFocus = (k: WinKey) => { const el = query(SEL[k]), d = el?.ownerDocument; return !!el && !!d && d.hasFocus() && el.contains(d.activeElement); };
/** Give a pattern window the keyboard once it is on screen. */
const focusSoon = (k: WinKey) => requestAnimationFrame(() => { if (detached(paneOf(k))) focusDetached(paneOf(k)); (query(SEL[k]) as HTMLElement | null)?.focus({ preventScroll: true }); });

/**
 * The Channel Rack's width for a pattern of `steps` steps at window position `x`: the pattern and
 * its greyed extra bar at the comfortable step width, up to ~4 bars and the screen's right edge.
 */
export const rackWidthFor = (steps: number, x: number) => rackFitWidth(steps, { left: rackLeft(), cw: stepW(), pad: RACK_FRAME_X, min: RACK_MIN_W, room: window.innerWidth - x - 10 });
/** The rack's place and width for `steps` steps: as wide as the pattern needs, sliding left before it would scroll (the screen is the only limit). */
export const rackPlaceFor = (steps: number, x: number) => fitOnScreen(x, rackWidthFor(steps, 10), window.innerWidth);
/** F6: open the Channel Rack (or bring it to the front). */
export function openRack() {
  leaveMixView(); // the pattern windows live in the arrange layout
  if (!S.project.patterns.length) { say(t('b.st.noPatterns')); return; }
  if (placed('rack')) focusSoon('rackWin');
  if (U.rackWin) { rackFront(); return; }
  const pt = curPat()!, rows = Math.max(4, channels().length + 1);
  const w = rackWidthFor(stepsOf(pt), 30);
  const need = RACK_HEAD + rows * RACK_ROW + 12 + 2 * RACK_PAD_Y;
  const z = U.zTop + 1;
  // where it was when it was last closed (kept on screen), else centred under the toolbar
  const g = U.rackFloat;
  const x = g ? clamp(g.x, 0, Math.max(0, window.innerWidth - 120)) : Math.max(20, Math.round((window.innerWidth - w) / 2));
  const y = g ? clamp(g.y, 0, Math.max(0, window.innerHeight - 80)) : 64;
  const h = clamp(Math.max(need, g?.h ?? 0), 220, Math.max(220, window.innerHeight - y - 20));
  // as wide as when it was closed if that is wider (patterns browsed before), like FL
  const fit = rackPlaceFor(stepsOf(pt), x), pl = g && g.w > fit.w ? fitOnScreen(x, g.w, window.innerWidth) : fit;
  // a docked rack keeps the floating place for when it floats again; opening it docked does not show the window layer
  setU({ zTop: z, rackWin: { x: pl.x, y, w: pl.w, h, z } });
}
/** Close the Channel Rack; it reopens where it was (`rackFloat`: kept across restarts). */
export function closeRack() { const w = U.rackWin; if (w) setU('rackFloat', { x: w.x, y: w.y, w: w.w, h: w.h }); setU('rackWin', null); }
/** A docked panel's F6 / F7: show it, give it the keyboard, or hide it when it already has the keyboard. */
function dockKey(k: WinKey, open: () => void, close: () => void) {
  const a = dockKeyAction(!!U[k], hasFocus(k));
  if (a === 'hide') close(); else if (a === 'show') open(); else focusSoon(k);
}
export function toggleRack() {
  if (leaveMixView()) return openRack(); // F6 in the Mix view: back to arrange, rack shown
  if (placed('rack')) return dockKey('rackWin', openRack, closeRack);
  if (onTop('rackWin')) closeRack(); else openRack();
}
/** View menu: show / hide the Channel Rack (the check mark is whether it is open). */
export function toggleRackShown() { if (leaveMixView()) return openRack(); if (placed('rack')) { if (U.rackWin) closeRack(); else openRack(); } else toggleRack(); }
/** A pattern panel that was docked floats again: kept on screen, in front, with the keyboard. */
export function patWinFloated(which: 'rack' | 'roll') {
  const k: WinKey = which === 'rack' ? 'rackWin' : 'rollWin';
  if (!U[k]) return;
  keepOnScreen(); front(k); focusSoon(k);
}

/** F7: open the Piano roll on `ch` (default: the selected channel), or bring it to the front. */
export function openRoll(ch?: Id) {
  leaveMixView();
  if (!S.project.patterns.length) { say(t('b.st.noPatterns')); return; }
  if (ch != null) selectChannel(ch);
  if (!selChan()) { say(t('b.st.noChannels')); return; }
  // the roll takes the keyboard (tools, arrows, Ctrl+C/V) as soon as it is shown
  focusSoon('rollWin');
  if (U.rollWin) { rollFront(); return; }
  const z = U.zTop + 1, g = U.rollFloat, W = window.innerWidth, H = window.innerHeight;
  // full screen by default, like FL's piano roll (a melody needs the room; the Channel Rack stays
  // one F6 away). A window the user made smaller reopens where they left it.
  if (g && !U.rollMax) {
    const w = clamp(g.w, 640, Math.max(640, W - 20)), h = clamp(g.h, 360, Math.max(360, H - 20));
    setU({ zTop: z, rollWin: { x: clamp(g.x, 0, Math.max(0, W - 120)), y: clamp(g.y, 0, Math.max(0, H - 80)), w, h, z } });
    return;
  }
  setU({ zTop: z, rollMax: true, rollWin: { ...fullArea(), z } });
}
/** Everything between the top bar and the transport (views/Toolbar.tsx `TRANSPORT_H`), which then sits at the bottom:
 *  where the full-size Piano roll goes (it covers the browser and the mixer too). */
function fullArea() {
  const W = window.innerWidth, H = window.innerHeight;
  const y = Math.round(document.querySelector('.toolbar')?.getBoundingClientRect().bottom ?? 54);
  return { x: 0, y, w: Math.max(640, W), h: Math.max(360, H - y - 64) };
}
let rollRestore: { x: number; y: number; w: number; h: number } | null = null;
/** Double-click on the floating Piano roll's title bar: go back to the size before, or fill the screen again. Docked, it has no such size. */
export function toggleRollMax() {
  const w = U.rollWin; if (!w || placed('roll')) return;
  if (!U.rollMax) { rollRestore = { x: w.x, y: w.y, w: w.w, h: w.h }; setU('rollMax', true); setU('rollWin', v => v && { ...v, ...fullArea() }); return; }
  const W = window.innerWidth, H = window.innerHeight;
  const b = rollRestore ?? { w: clamp(Math.round(W * 0.62), 640, W - 40), h: clamp(Math.round(H * 0.58), 360, H - 100), x: Math.round(W * 0.19), y: 96 };
  setU('rollMax', false);
  setU('rollWin', v => v && { ...v, ...b });
}
/** A drag or resize of the Piano roll's frame: it is no longer full screen. */
export function rollMoved() { if (U.rollMax) setU('rollMax', false); }
/** Close the Piano roll; it reopens where it was (`rollFloat`: kept across restarts). */
export function closeRoll() { const w = U.rollWin; if (w) setU('rollFloat', { x: w.x, y: w.y, w: w.w, h: w.h }); setU('rollWin', null); }
export function toggleRoll() {
  if (leaveMixView()) return openRoll();
  if (placed('roll')) return dockKey('rollWin', () => openRoll(), closeRoll);
  if (onTop('rollWin')) closeRoll(); else openRoll();
}
/** View menu: show / hide the Piano roll (the check mark is whether it is open). */
export function toggleRollShown() { if (leaveMixView()) return openRoll(); if (placed('roll')) { if (U.rollWin) closeRoll(); else openRoll(); } else toggleRoll(); }
/** Escape: close the top floating pattern window when it is above every effect window (never a docked panel). True when one closed. */
/**
 * Open a pattern (make it current, show the Channel Rack). `dbl`: the Playlist's double-click (the
 * grid, or its "Edit pattern" menu item): with the setting on (FL's "Edit patterns in > Piano
 * roll"), a pattern that plays through exactly one channel opens the Piano roll on that channel
 * instead; several channels (or none) always open the rack, which shows every row. Every other
 * caller (a Browser click, the pattern panel's Open) keeps the rack — a click on a browser row
 * must not throw a full-screen roll, and its tooltip says so.
 */
export function openPattern(id: Id, dbl = false) {
  setCurPattern(id, true);
  const pt = patById(id); if (!pt) return;
  const used = [...new Set(pt.notes.map(n => n.ch))];
  if (used.length !== 1 || !chanById(used[0])) return openRack();
  selectChannel(used[0]);
  if (dbl && prefs().dblPatternRoll) openRoll(used[0]); else openRack();
}
/** Select a channel; the mixer follows to the insert it plays through (FL), so mixing it needs no hunt for the strip. */
export function selectChannel(id: Id) {
  if (U.deviceDock) setU({ deviceScope: 'channel', deviceEdit: 'instrument' });
  if (U.chSel.length) setU('chSel', []);
  if (U.selCh === id) return;
  setU('selCh', id);
  // the global MIDI links' selected-channel targets follow the selection: the boot-time
  // watcher on U.selCh (App onMount) tells the engine — other writers of selCh (project
  // restore, channel removal, multi-select bookkeeping) reach it the same way
  const ins = chanById(id)?.insert, m = ins ? S.project.inserts.find(x => x.id === ins) : undefined;
  if (m && U.mixSel !== m.id) setU({ mixSel: m.id, fxSel: m.fx[0]?.id ?? null });
}

/** Shift+click on a channel name: select the channels from the selected one to this one (the selected one stays the anchor). */
export function selectChannelRange(id: Id) {
  const anchor = selChan()?.id ?? null;
  if (anchor == null) return selectChannel(id);
  setU('chSel', rangeSelect(channels().map(c => c.id), anchor, id));
}
/** Shift+Ctrl+click: add the channel to the selection or take it out. */
export function toggleChannelSelected(id: Id) {
  const anchor = selChan()?.id ?? null;
  const next = toggleSelect(U.chSel.filter(x => chanById(x)), anchor, id);
  if (!next.length) return setU('chSel', []);
  // the anchor (the Piano roll's channel) stays a selected one
  if (anchor == null || !next.includes(anchor)) setU('selCh', next[next.length - 1]);
  setU('chSel', next.length > 1 ? next : []);
}
/** The selected Channel Rack channels, in rack order: the multi-selection, else the selected channel (as the rack highlights it; none without channels). */
export function selectedChannels(): Channel[] {
  if (!U.chSel.length) { const c = selChan(); return c ? [c] : []; }
  const ids = new Set(U.chSel);
  return channels().filter(c => ids.has(c.id));
}
export const isChannelSelected = (id: Id) => (U.chSel.length ? U.chSel.includes(id) : selChan()?.id === id);

/**
 * FL's Ctrl+L / Shift+Ctrl+L: route the selected channels to the insert `insId`, or one per insert
 * from it on (creating the missing inserts, named after their channel). One undo step.
 */
export function routeSelectedChannels(insId: Id, spread: boolean) {
  const cs = selectedChannels();
  if (!cs.length) { say(t('c.mv.noSel')); return; }
  const at = S.project.inserts.findIndex(m => m.id === insId);
  if (spread && at === 0) { say(t('c.mv.spreadMaster')); return; }
  const plan = planRoute(cs, S.project.inserts, insId, spread, allocId);
  if (!plan) return;
  const ops: Op[] = plan.create.map(n => ({ op: 'putInsert' as const, insert: { id: n.id, name: n.name, color: FAMILY.fx, vol: VOL_UNITY, pan: 0, muted: false, solo: false, fx: [] } }));
  for (const [ch, ins] of plan.assign) { const c = chanById(ch); if (c && c.insert !== ins) ops.push(chanOp(c, { insert: ins })); }
  if (!ops.length) { say(t('c.mv.already')); return; }
  commit(ops, t(spread ? 'c.mv.undoSpread' : 'c.mv.undoRoute'));
  const label = (id: Id) => { const i = S.project.inserts.findIndex(m => m.id === id); return i === 0 ? 'Master' : t('b.pe.insWord', { n: i }); };
  const last = plan.assign[plan.assign.length - 1][1];
  say(spread
    ? t('c.mv.saySpread', { n: cs.length, from: label(insId), to: label(last) }) + (plan.create.length ? t('c.mv.sayNew', { n: plan.create.length }) : '')
    : t('c.mv.sayRoute', { names: cs.length > 3 ? t('c.mv.nChannels', { n: cs.length }) : cs.map(c => c.name).join(', '), to: label(insId) }));
}

// ---------------------------------------------------------------- patterns

/** The pattern with other notes. Copies only the new notes (once per frame of a drag: the old ones are dropped anyway). */
export const putNotes = (pt: Pattern, notes: Note[]): Op => {
  return { op: 'putPattern', pattern: guidePattern(copyPattern(rawOf(pt), plainNotes(notes))) };
};
/** Channel `ch`'s CC `cc` lane of `pt` set to `points` (none: the lane goes), as one pattern write. */
export const putLane = (pt: Pattern, ch: Id, cc: number, points: AutoPoint[]): Op =>
  ({ op: 'putPattern', pattern: guidePattern(withLane(copyPattern(rawOf(pt)), ch, cc, points)) });
/** The guided start's limits on a pattern written from here (state/guide.ts registers them):
 *  its melody keeps to the key and inside the loop, whatever wrote it (notes, bars, lane step
 *  sizes, loops). Notes are adjusted, never dropped, so the editors' note indices stay valid. */
let guidePattern: (pt: Pattern) => Pattern = pt => pt;
export function setGuidePattern(f: (pt: Pattern) => Pattern) { guidePattern = f; }
export const patOp = (pt: Pattern, patch: Partial<Pattern>): Op => ({ op: 'putPattern', pattern: guidePattern(copyPattern({ ...rawOf(pt), ...patch })) });
/** The channel's loop set/clear (`loop` steps, 0 clears — FL 20.1's channel looping). */
export const putChannelLoop = (pt: Pattern, ch: Id, loop: number): Op => ({ op: 'putPattern', pattern: guidePattern(copyPattern(setChannelLoop(rawOf(pt), ch, loop))) });
/** The channel's loop burned into steps: every repeat a real step, loop gone (FL's "Burn to pattern"). */
export const putBurnLoop = (pt: Pattern, ch: Id): Op => ({ op: 'putPattern', pattern: guidePattern(copyPattern(burnChannelLoop(rawOf(pt), ch))) });

const freshName = (base: string) => {
  const names = new Set(S.project.patterns.map(p => p.name));
  if (!names.has(base)) return base;
  for (let k = 2; ; k++) if (!names.has(base + ' ' + k)) return base + ' ' + k;
};
export function newPattern() {
  const n = listedPatterns(S.project).length;
  // INHERIT the signature where the user is working (the playhead): a pattern created in a
  // 3/4 section gets 3-beat bars — and keeps them, wherever it is placed later
  const id = allocId(), bar = barBeatsAt(compiledSig(S.project.sigPoints), U.start);
  const pt: Pattern = { id, name: freshName('Pattern ' + (n + 1)), color: PCOLORS[n % PCOLORS.length], len: bar, minLen: bar, bar, notes: [] };
  commit([{ op: 'putPattern', pattern: pt }], t('b.pat.new'));
  setCurPattern(pt.id, true);
  say(t('b.st.newSay', { name: pt.name }));
}
/** Shift+Ctrl+C (FL "Clone"): a copy of the pattern right after it, made current. */
export function clonePattern(pt = curPat()) {
  if (!pt) return;
  const np: Pattern = { ...copyPattern(rawOf(pt)), id: allocId(), name: freshName(pt.name) };
  commit([{ op: 'putPattern', pattern: np }], t('b.st.clonePat'));
  setCurPattern(np.id, true);
  say(t('b.st.clonedPat', { name: pt.name, to: np.name }));
}
/** Delete a pattern and every playlist clip that plays it (one undo step). */
export function deletePattern(pt = curPat()) {
  if (!pt) return;
  const clips = S.project.clips.filter(c => c.kind === 'pat' && c.ref === pt.id).map(c => c.id);
  const i = S.project.patterns.findIndex(p => p.id === pt.id);
  commit([...(clips.length ? [{ op: 'removeClips', ids: clips } as Op] : []), { op: 'removePattern', id: pt.id }], t('b.st.delPat'));
  const next = S.project.patterns[Math.min(i, S.project.patterns.length - 1)];
  if (next) setCurPattern(next.id, true);
  say(t('b.st.deletedPat', { name: pt.name, clips: clips.length }));
}
export function renamePattern(pt: Pattern, name: string) {
  const v = name.trim(); if (!v || v === pt.name) return;
  commit([patOp(pt, { name: v })], t('b.st.renamePat'));
}
export function recolorPattern(pt: Pattern, color: string) { commit([patOp(pt, { color })], t('b.st.colorPat')); }
/** Apply a colour gradient across `ids` (in project pattern order), one undo step. */
export function gradientPatterns(ids: readonly Id[], colors: readonly string[]) {
  const ordered = S.project.patterns.filter(p => ids.includes(p.id));
  const ops = ordered.map((p, i) => patOp(p, { color: colors[i] })).filter((_, i) => !!colors[i]);
  if (ops.length) commit(ops, t('a.ui.gradientUndo'));
}
/** Apply a colour gradient across `ids` (in Channel Rack order), one undo step. */
export function gradientChannels(ids: readonly Id[], colors: readonly string[]) {
  const ordered = channels().filter(c => ids.includes(c.id));
  const ops = ordered.map((c, i) => chanOp(c, { color: colors[i] })).filter((_, i) => !!colors[i]);
  if (ops.length) commit(ops, t('a.ui.gradientUndo'));
}
/**
 * FL "Split by channel": one new pattern per channel the pattern plays (named after the
 * channel), reusing empty lanes or inserting fresh tracks below so existing clips never overlap.
 */
export function splitByChannel(pt = curPat()) {
  if (!pt) return;
  const beforeIds = S.project.tracks.map(tr => tr.id);
  const plan = planSplitByChannel(rawOf(S.project), rawOf(pt), allocId);
  if (!plan) { say(t('b.st.splitOne')); return; }
  commit(plan.ops, t('b.st.splitPat'));
  let ids = [...beforeIds];
  for (const ins of plan.inserted) {
    shiftTakesOpen(ids, ins.at, ins.newId);
    ids = [...ids, ins.newId];
  }
  setCurPattern(plan.made[0].id, true);
  say(t('b.st.splitSay', { name: pt.name, n: plan.made.length }));
}
/**
 * Moves notes `idx` of `pt` to a new pattern at the same steps (one undo step), made current.
 * The playlist keeps sounding the same: every clip of `pt` gets a clip of the new one beside it.
 */
export function moveNotesToNewPattern(pt: Pattern, idx: readonly number[]) {
  const P = rawOf(S.project), src = rawOf(pt);
  const chs = new Set(idx.map(i => src.notes[i]?.ch));
  const ch = chs.size === 1 ? channels().find(c => chs.has(c.id)) : undefined;
  const name = freshName(src.name + ' – ' + (ch?.name ?? t('b.st.movePart')));
  const color = ch?.color ?? PCOLORS[P.patterns.length % PCOLORS.length];
  const plan = planMoveNotes(P, src, idx, name, color, allocId);
  if (!plan) { say(t('b.pe.noSel')); return; }
  commit(plan.ops, t('b.st.moveNotes'));
  setCurPattern(plan.pattern.id, true);
  say(t(plan.placed ? 'b.st.movedNotesClips' : 'b.st.movedNotes', { x: notesText(plan.pattern.notes.length), name: plan.pattern.name, n: plan.placed }));
}
/** "+ bar": keep one more (empty) bar at the end of the pattern. */
/** One bar of the grid the pattern's bars use: the signature at its earliest clip (4/4 standalone). */
const patBar = (pt: Pattern) => barOf(pt);
/** "+ bar": keep one more (empty) bar at the end of the pattern. */
export function addBar(pt = curPat()) {
  if (!pt) return;
  const bar = patBar(pt);
  if (pt.len + bar > TOTAL_BEATS) return;
  // the guided start holds its melody to the backing's bars: say so instead of a silent no-op
  const op = patOp(pt, { minLen: pt.len + bar }) as Extract<Op, { op: 'putPattern' }>;
  if ((op.pattern.minLen ?? 0) < pt.len + bar) { say(t('g.limitBars')); return; }
  commit([op], t('b.st.patLen'));
  say(t('b.st.barsSay', { name: pt.name, bars: barsText((pt.len + bar) / bar) }));
}
/** "− bar": drop the last bar, with the notes that start in it (notes running into it end at the new end).
 * Refused while a channel loop would stick out of the shorter pattern (raise or burn it first). */
export function removeBar(pt = curPat()) {
  if (!pt) return;
  const bar = patBar(pt);
  if (pt.len <= bar) return;
  const newSteps = Math.round((pt.len - bar) * 4);
  // an automatic loop (the rack's Loop button) refits to the shorter pattern by itself
  const raw = rawOf(pt);
  const sticking = Object.entries(loops16Of(raw)).find(([ch, l]) => l > newSteps + 1e-4 && !loopModeOf(raw, Number(ch)));
  if (sticking) {
    say(t('b.rk.loopBarTip', { n: loopStepsOf(pt, Number(sticking[0])) }));
    return;
  }
  const end = (pt.len - bar) * 4;
  const gone = pt.notes.filter(n => n.step >= end - 1e-4).length;
  const notes = pt.notes.filter(n => n.step < end - 1e-4).map(n => (n.step + n.len > end ? { ...n, len: end - n.step } : n));
  commit([patOp(pt, { minLen: pt.len - bar, notes })], t('b.st.patLen'));
  say(t('b.st.barsSay', { name: pt.name, bars: barsText((pt.len - bar) / bar) }) + (gone ? t('b.st.barGone', { x: notesText(gone) }) : ''));
}

// ---------------------------------------------------------------- channels

/** The Channel Rack's group filter (FL's filter groups): every channel, the unsorted ones (''), or one group. */
const [rackFilterRaw, setRackFilter] = createSignal<RackFilter>(null);
/** The filter in force: one whose last channel left falls back to every channel. */
export const rackFilter = () => liveFilter(channels(), rackFilterRaw());
export { setRackFilter };
/** The channels the rack shows. */
export const rackChannels = () => { const f = rackFilter(), cs = channels().some(isRack) ? channels().filter(c => !chainHidden(c.id)) : channels(); return f == null ? cs : cs.filter(c => inFilter(c, f)); };

export function chanOp(c: Channel, patch: Partial<Channel> = {}, index?: number): Op {
  const ch = { ...plain(c), ...patch } as Channel;
  // a channel added while the rack shows one group joins it (FL)
  const f = rackFilter();
  if (f && ch.group === undefined && !channels().some(x => x.id === ch.id)) ch.group = f;
  if (!ch.group) delete ch.group;
  return { op: 'putChannel', channel: ch, ...(index != null ? { index } : {}) };
}
export function setChannel(c: Channel, patch: Partial<Channel>, label: string) { commit([chanOp(c, patch)], label); }
/** Channel audition uses the same mute and solo flags as the audio engine. */
export const chanAudible = (c: Channel, all: readonly Channel[] = channels()) => {
  // a rack's mute and solo hold for its chains
  const o = ownerOf({ channels: all as Channel[] }, c.id);
  return !c.mute && !o?.mute && (!all.some(x => x.solo) || !!c.solo || !!o?.solo || (isRack(c) && all.some(x => x.solo && c.rack.chains.some(y => y.chan === x.id))));
};

export function toggleChanMute(c: Channel) {
  const anySolo = channels().some(x => x.solo);
  const audible = !c.mute && (!anySolo || c.solo);
  const { muted, solo } = toggleLight(audible, anySolo);
  setChannel(c, { mute: muted, solo }, t('b.st.muteCh'));
  say(c.name + t(muted ? 'b.st.muted' : 'b.st.unmuted'));
}

export function toggleChanSolo(c: Channel) {
  const ops = exclusiveSoloOps(channels(), c, (item, solo) =>
    chanOp(item, { solo, mute: solo ? false : item.mute }));
  commit(ops, t('b.st.soloCh'));
  say(channels().some(x => x.solo) ? c.name + t('b.st.soloOn') : t('b.st.soloOff'));
}

/**
 * The ops that add `made` (`index`: the rack place of each, default the end): with "route new
 * channels to a free mixer insert" off, just the channels; on, each also lands on a mixer insert
 * of its own (FL): the first free one, else a new one after the last, named and coloured after
 * the channel. The inserts go first, so the whole thing stays one undo step with the channels.
 */
/** (also for the Harmonize dialog: it adds a piano channel inside its own op batch) */
export function addChannelOps(made: Channel[], index?: (k: number) => number | undefined): Op[] {
  if (!prefs().routeFreeInsert || !made.length) return made.map((c, k) => chanOp(c, {}, index?.(k)));
  const plan = routeNewChannels(rawOf(S.project), made, allocId);
  return [...plan.inserts.map(m => ({ op: 'putInsert', insert: m }) as Op), ...made.map((c, k) => chanOp(c, { insert: plan.ids[k] }, index?.(k)))];
}

/** A new channel of the built-in synth playing factory preset `name` (or the blank patch). */
export function addSynth(name: string | null) {
  const cat = S.catalog?.synth; if (!cat) { say(t('b.st.synthNA')); return; }
  const c = newSynthChannel(cat, allocId(), name, freshColor(guessIcon(name) ?? 'synth'));
  commit(addChannelOps([c]), t('b.st.addSynth'));
  selectChannel(c.id);
  say(t('b.st.synthSay', { name: name ? tName(name) : t('b.st.emptySound') }));
}
/** A new Hybrid channel playing factory preset `name` (or the grand piano's recordings alone). */
export function addHybrid(name: string | null) {
  const cat = S.catalog; if (!cat?.hybrid) { say(t('b.st.synthNA')); return; }
  const c = newHybridChannel(hybridView(cat.synth, cat.hybrid), allocId(), name, freshColor(guessIcon(name) ?? 'synth'));
  commit(addChannelOps([c]), t('b.st.addHybrid'));
  selectChannel(c.id);
  say(t('b.st.hybridSay', { name: name ? tName(name) : keysInstrument(HYBRID_DEFAULT_INSTRUMENT)?.name ?? 'Grand Piano' }));
}
/** A new channel's colour: harmonious shade within its semantic role family, cycling so neighbours differ. */
const freshColor = (role?: string | null) => nextRoleColor(role, channels().map(c => c.color));
export const keysChannel = (id: Id): Channel => ({ id, name: keysInstrument(KEYS_DEFAULT_INSTRUMENT)?.name ?? 'Grand Piano', color: FAMILY.melodic, kind: 'keys', keys: { instrument: KEYS_DEFAULT_INSTRUMENT, dynamics: KEYS_DYNAMICS.def }, vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root: 60 });
/** A Keys channel playing `instrument` (named after it); unknown ids fall back to the default piano. */
const keysChannelOf = (id: Id, instrument: string): Channel => {
  const inst = keysInstrument(instrument);
  if (!inst) return keysChannel(id);
  const c = keysChannel(id);
  return { ...c, name: inst.name, keys: { ...(c.kind === 'keys' ? c.keys : {}), instrument } } as Channel;
};
/** A Resonator channel loaded with factory preset `name` (as its preset menu loads it). */
const resonatorPresetChannel = (id: Id, name: string): Channel => {
  const p = RES_PRESETS.find(x => x.name === name);
  return p ? ({ ...resonatorChannel(id), name: p.name, resonator: { preset: p.name, ...p.state } } as Channel) : resonatorChannel(id);
};

/** A new Music Box channel: the modeled tine instrument. */
const musicBoxChannel = (id: Id): Channel => ({
  id, name: 'Music Box', color: FAMILY.melodic, kind: 'musicbox',
  musicBox: { ring: MB_RING.def, brightness: MB_BRIGHTNESS.def, body: MB_BODY.def, mechanical: MB_MECHANICAL.def, spread: MB_SPREAD.def, release: MB_RELEASE.def },
  vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root: 60,
});
/** A new Resonator channel: the physical-modeling instrument. */
const resonatorChannel = (id: Id): Channel => ({
  id, name: 'Resonator', color: FAMILY.melodic, kind: 'resonator',
  resonator: resonatorDefault(),
  vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root: 60,
});
/** `root`: the key at which the file plays at its own pitch (a library file may know it). */
/** A sampler channel playing source `s` (`root`: the file's own pitch, if known), not added. */
export const samplerChannel = (id: Id, s: { id: Id; name: string; color: string }, root: number = SAMPLE_ROOT): Channel => ({ id, name: s.name, color: s.color, kind: 'sample', source: s.id, sampler: samplerDefault(), vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root });

/** A channel hosting a scanned VST3 or CLAP instrument, from its default sound (no saved state yet). */
const pluginChannel = (id: Id, p: PluginInfo): Channel => ({
  id, name: p.name, color: FAMILY.melodic, kind: 'plugin',
  plugin: { format: p.format, path: p.path, cid: p.cid, name: p.name, vendor: p.vendor },
  vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root: 60,
});

/**
 * What a channel can play, for "add" and "replace": a synth preset, StinStudio Instruments, a sampler of a source (`root`: the
 * file's own pitch, if known), or a scanned VST3 instrument.
 */
export type InstrumentPick =
  | { kind: 'vertex' | 'grove'; preset: number }
  | { kind: 'synth'; preset: string | null } | { kind: 'hybrid'; preset: string | null } | { kind: 'keys'; instrument?: string } | { kind: 'musicbox' }
  | { kind: 'resonator'; preset?: string } | { kind: 'sample'; source: Id; root?: number }
  | { kind: 'plugin'; plugin: PluginInfo };
function makeChannel(id: Id, pick: InstrumentPick): Channel | null {
  switch (pick.kind) {
    case 'vertex': case 'grove': {
      const cat = S.catalog; if (!cat) return null;
      const native = pick.kind === 'vertex' ? cat.vertex : cat.grove;
      const p = native?.presets[pick.preset]; if (!p) return null;
      const base = newSynthChannel(cat.synth, id, null, freshColor());
      const made = pick.kind === 'vertex' ? withVertexPreset(cat.vertex!, base, pick.preset) : withGrovePreset(cat.grove!, base, pick.preset);
      return { ...made, name: p.name };
    }
    case 'synth': { const cat = S.catalog?.synth; if (!cat) { say(t('b.st.synthNA')); return null; } return newSynthChannel(cat, id, pick.preset, freshColor()); }
    case 'hybrid': { const cat = S.catalog; if (!cat?.hybrid) { say(t('b.st.synthNA')); return null; } return newHybridChannel(hybridView(cat.synth, cat.hybrid), id, pick.preset, freshColor()); }
    case 'keys': return pick.instrument ? keysChannelOf(id, pick.instrument) : keysChannel(id);
    case 'musicbox': return musicBoxChannel(id);
    case 'resonator': return pick.preset ? resonatorPresetChannel(id, pick.preset) : resonatorChannel(id);
    case 'sample': { const src = S.project.sources.find(x => x.id === pick.source); return src ? samplerChannel(id, src, pick.root) : null; }
    case 'plugin': return pluginChannel(id, pick.plugin);
  }
}
/** The channel `pick` makes, not added (Nebula auditions exactly what Add channel would add). */
export function pickedChannel(pick: InstrumentPick, id: Id = 0): Channel | null {
  return makeChannel(id, pick);
}
/** A new channel playing `pick`, routed and selected like the + menu's: one undo step. Returns its id. */
export function addPicked(pick: InstrumentPick): Id | null {
  const id = allocId();
  const made = makeChannel(id, pick); if (!made) return null;
  const c = { ...made, color: freshColor(pick.kind === 'keys' ? 'piano' : guessIcon(made.name) ?? (pick.kind === 'synth' || pick.kind === 'hybrid' ? 'synth' : null)) };
  commit(addChannelOps([c]), t('d.neb.addUndo', { name: c.name }));
  selectChannel(c.id);
  say(t('d.neb.addSay', { name: c.name }));
  return c.id;
}
const AUTO_FAMILY: Partial<Record<AutoTarget['kind'], Channel['kind'][]>> = {
  synth: ['synth', 'hybrid'], keys: ['keys'], musicBox: ['musicbox'], resonator: ['resonator'], pluginInst: [],
};
/** Automation lanes and MIDI-controller links on `c`'s instrument knobs that `made` (the channel Replace
 *  would build) cannot follow: another instrument has other knobs, so they would point at nothing. Synth and
 *  Hybrid share their synth knobs: only a knob the replacement lacks (a Hybrid-only one) is lost. */
export function automationLostOnReplace(c: Channel, made: Channel): number {
  const to = made.kind;
  const params = made.kind === 'synth' ? made.synth.params : made.kind === 'hybrid' ? made.hybrid.params : null;
  const lost = (x: AutoTarget) => {
    const fam = AUTO_FAMILY[x.kind];
    if (!fam || !('chanId' in x) || x.chanId !== c.id) return false;
    if (x.kind === 'pluginInst' || !fam.includes(to)) return true;
    if (x.kind === 'synth') return !params || !(x.param in params);
    return c.kind !== to;
  };
  return (S.project.automations ?? []).filter(a => lost(a.target)).length + (S.project.ccMaps ?? []).filter(m => lost(m.target)).length;
}
/** Whether a Playlist track plays channel `id`. */
const isTrackSound = (id: Id) => S.project.tracks.some(x => x.instrument === id);
const sourceOf = (c: Channel) => (c.kind === 'sample' ? S.project.sources.find(s => s.id === c.source) : undefined);
/**
 * FL "Replace": the channel plays another instrument. Its notes, level, pan, mute/solo, mixer
 * routing and colour stay; the name and the root key come from the new instrument. One undo step.
 */
export function replaceChannel(c: Channel, pick: InstrumentPick) {
  const fresh = makeChannel(c.id, pick); if (!fresh) return;
  const keep = { id: c.id, color: c.color, vol: c.vol, pan: c.pan, mute: c.mute, solo: c.solo, insert: c.insert, ...(c.group ? { group: c.group } : {}) };
  const next = { ...fresh, ...keep } as Channel;
  commit([{ op: 'putChannel', channel: isTrackSound(c.id) ? asTrackSound(next, sourceOf(next)) : next }], t('b.st.replaceCh'));
  say(t('b.st.replacedCh', { from: c.name, to: fresh.name }));
}
/** An audio file to make a sampler of: a library file (which may know its root key) or a path dropped from disk. */
export type SampleFile = Pick<LibFile, 'path'> & Partial<LibFile>;
/** Imports files and waits until their sources are in the store (the import's state event may still be in flight). */
export async function importSources(files: SampleFile[]): Promise<Id[]> {
  const r = await be().importAudio({ paths: files.map(f => f.path), step: false }); // the channel made from them is the undo step
  for (let k = 0; k < 50 && !r.sourceIds.every(id => S.project.sources.some(s => s.id === id)); k++) await new Promise(res => setTimeout(res, 20));
  if (r.sourceIds.length) for (const f of files) if (!r.errors.some(e => e.path === f.path)) rememberSample(f);
  return r.sourceIds;
}
/**
 * Make `c` a sampler of a file: a library file, or the first one picked in the file dialog.
 * A sampler keeps its own settings (envelope, cut group …): only the sample changes.
 */
export async function replaceWithFile(c: Channel, file?: SampleFile) {
  try {
    const path = file?.path ?? (await be().pickAudioFiles())?.[0];
    if (!path) return;
    const [id] = await importSources([file ?? { path }]);
    if (id == null) return;
    replaceWithSource(c, id, file?.root);
  } catch (e) { say(t('b.st.samplerErr', { err: String(e) })); }
}
/** Make `c` a sampler of project source `id` (`root`: the file's own pitch, if known). A sampler keeps its settings. */
export function replaceWithSource(c: Channel, id: Id, root?: number) {
  const live = chanById(c.id) ?? c, src = S.project.sources.find(s => s.id === id);
  if (!src) return;
  if (live.kind === 'sample') {
    if (live.source === id) return;
    const patch = { source: id, name: src.name, root: root ?? live.root } as Partial<Channel>;
    const func = isTrackSound(live.id) ? swapFunc(plain(live), sourceOf(live), { ...plain(live), ...patch } as Channel, src) : undefined;
    commit([chanOp(live, func ? { ...patch, func } : patch)], t('b.cw.changeSample'));
    say(t('b.st.replacedCh', { from: live.name, to: src.name }));
  } else replaceChannel(live, { kind: 'sample', source: id, root });
}

/**
 * A Hybrid's sample layer plays project source `id` (the user's own recording, root key C4)
 * instead of its instrument or texture. One undo step (with the import before it, if any).
 */
export function hybridSampleSource(c: Channel, id: Id) {
  const live = chanById(c.id) ?? c, src = S.project.sources.find(s => s.id === id);
  if (live.kind !== 'hybrid' || !src || live.hybrid.sample === id) return;
  commit([chanOp(live, { hybrid: plain({ ...live.hybrid, sample: id, preset: null }) } as Partial<Channel>)], t('b.hx.src.ownUndo'));
  say(t('b.hx.src.ownSay', { name: src.name }));
}
/** A Hybrid's sample layer plays an audio file: a library file, a dropped one, or the first one
 *  picked in the file dialog. The import and the edit are one undo step. */
export async function hybridSampleFile(c: Channel, file?: SampleFile) {
  try {
    const path = file?.path ?? (await be().pickAudioFiles())?.[0];
    if (!path) return;
    const [id] = await importSources([file ?? { path }]);
    if (id == null) { say(t('b.hx.src.importErr', { err: baseName(path) })); return; }
    hybridSampleSource(c, id);
  } catch (e) { say(t('b.hx.src.importErr', { err: String(e) })); }
}
/** Expanse's Convolve plays the user's own impulse response: a file picked here, imported as a
 *  project source (so it is saved, zipped and relinked with the song), the IR switch set to
 *  "Your file" (the last entry). The import and the edit are one undo step. */
export async function expanseIrFile(fxId: Id) {
  try {
    const path = (await be().pickAudioFiles())?.[0];
    if (!path) return;
    const [id] = await importSources([{ path }]);
    if (id == null) { say(t('c.expanse.irErr', { err: baseName(path) })); return; }
    const got = findFx(fxId); if (!got) return;
    const irs = (S.catalog?.types.expanse?.params ?? []).find(d => d.id === 'conv.ir')?.options?.length ?? 17;
    const fx = { ...got.f, params: { ...got.f.params, 'conv.file': id, 'conv.ir': irs - 1 } };
    commit([{ op: 'putFx', insertId: got.m.id, fx: plain(fx) }], t('c.expanse.irFile'));
    const src = S.project.sources.find(s => s.id === id);
    if (src) say(t('c.expanse.irFile') + ' ' + src.name);
  } catch (e) { say(t('c.expanse.irErr', { err: String(e) })); }
}
/** A Hybrid's sample layer plays a StinStudio Instruments instrument or a texture (`tex:` + id)
 *  again: the user's own recording, if any, gives way. */
export function hybridInstrument(c: Channel, instrument: string) {
  const live = chanById(c.id) ?? c;
  if (live.kind !== 'hybrid' || (live.hybrid.instrument === instrument && live.hybrid.sample == null)) return;
  const { sample: _own, ...rest } = live.hybrid;
  commit([chanOp(live, { hybrid: plain({ ...rest, instrument, preset: null }) } as Partial<Channel>)], t('b.hx.src.instUndo'));
}

/**
 * The sampler channel whose window is showing (the sample editor opened on a channel), else null.
 * A window tucked behind the workspace does not count: the user cannot see what it would load.
 */
export function openSampler(): Extract<Channel, { kind: 'sample' }> | null {
  const ed = U.editor;
  if (ed?.kind !== 'channel' || tucked(ed.z)) return null;
  const c = chanById(ed.id);
  return c?.kind === 'sample' ? c : null;
}
/**
 * Where a Browser sample goes on a middle-click or "Send to selected sampler" (FL: "Send to selected
 * channel or focused plugin"): the sampler whose window is showing, else the selected Channel Rack
 * channel when it is a sampler. Otherwise `why` says what to do (nothing is created or replaced).
 */
export type SamplerTarget = { ch: Extract<Channel, { kind: 'sample' }>; via: 'window' | 'selected' } | { ch: null; why: string };
export function samplerTarget(): SamplerTarget {
  const open = openSampler();
  if (open) return { ch: open, via: 'window' };
  if (U.chSel.length > 1) return { ch: null, why: t('b.st.sendSeveral') };
  const c = selChan();
  if (!c) return { ch: null, why: t('b.st.sendNone') };
  if (c.kind !== 'sample') return { ch: null, why: t('b.st.sendNotSampler', { name: c.name }) };
  return { ch: c, via: 'selected' };
}
/** What a Browser row offers to a sampler: a library / disk file, or a project source (Audio tab). */
export type SamplerLoad = { file: SampleFile } | { source: Id };
let loadSeq = 0;
/**
 * Sources this session's middle-clicks brought into the project. Auditioning leaves no trail (FL's
 * Current project lists only the samples in use): one that nothing plays any more leaves with the
 * next load, in that load's undo step. A source the user imported, recorded or placed is never here.
 */
const auditioned = new Set<Id>();
/** A project was opened or created: ids are per project, so last project's auditions mean nothing here. */
export function forgetAuditioned() { auditioned.clear(); }
/** Whether anything in the project plays source `id`: an audio clip, a sampler, a comp's take, a tune reference. */
export function sourceInUse(p: Pick<Project, 'clips' | 'channels' | 'comps'>, id: Id): boolean {
  return p.clips.some(c => (c.kind === 'audio' && c.ref === id) || (!!c.tune?.reference && !c.tune.reference.melody && c.tune.reference.source === id))
    || (p.channels ?? []).some(c => c.kind === 'sample' && c.source === id)
    || (p.comps ?? []).some(c => c.takes.some(x => x.ref === id));
}
/**
 * FL: a middle-click on a sample in the Browser loads it into the sampler `samplerTarget` names (the
 * open sampler window, else the selected sampler channel). The sampler keeps its root key and every
 * other setting; only the sample (and the channel's name) change, as one undo step. Without a target
 * nothing changes and the status line says why. Clicks in quick succession: the last one wins (an
 * earlier file that finishes importing later does not overwrite it).
 * Resolves whether the sample was loaded.
 */
export async function loadIntoSampler(item: SamplerLoad): Promise<boolean> {
  if ('file' in item && /\.midi?$/i.test(item.file.path)) return false; // a MIDI file is never a sample
  const to = samplerTarget();
  if (!to.ch) { say(to.why); return false; }
  const target = to.ch;
  const seq = ++loadSeq, chId = target.id;
  try {
    let id: Id | undefined;
    if ('source' in item) id = item.source;
    else {
      const had = new Set(S.project.sources.map(s => s.id));
      id = (await importSources([item.file]))[0];
      if (id != null && !had.has(id)) auditioned.add(id);
    }
    if (id == null || seq !== loadSeq) return false;
    const live = chanById(chId); // deleted (or replaced by another instrument) while the file loaded
    const src = S.project.sources.find(s => s.id === id);
    if (live?.kind !== 'sample' || !src) return false;
    if (live.source === id) return true; // the same sample again: nothing to do
    // the project after the swap: the auditioned samples nothing plays any more leave with it
    const after = { ...S.project, channels: (S.project.channels ?? []).map(c => (c.id === chId ? { ...c, source: id } as Channel : c)) };
    const drop = [...auditioned].filter(x => x !== id && S.project.sources.some(s => s.id === x) && !sourceInUse(after, x));
    commit([chanOp(live, { source: id, name: src.name } as Partial<Channel>), ...drop.map(x => ({ op: 'removeSource', id: x }) as Op)], t('b.cw.changeSample'));
    for (const x of drop) auditioned.delete(x);
    say(t('b.st.replacedCh', { from: live.name, to: src.name }));
    return true;
  } catch (e) { say(t('b.st.samplerErr', { err: String(e) })); return false; }
}

/** A new channel playing a scanned VST3 instrument (the engine loads it; a failure shows on the channel). */
export function addPlugin(p: PluginInfo) {
  const c = { ...pluginChannel(allocId(), p), color: freshColor(guessIcon(p.name) ?? 'synth') };
  commit(addChannelOps([c]), t('b.st.addPlugin'));
  selectChannel(c.id);
  say(t('b.st.pluginSay', { name: p.name }));
}
/** A new StinStudio Instruments channel: the sampled grand piano. */
export function addKeys() {
  const c = { ...keysChannel(allocId()), color: freshColor('piano') };
  commit(addChannelOps([c]), t('b.st.addKeys'));
  selectChannel(c.id);
  say(t('b.st.keysSay'));
}
/**
 * Make a Keys channel play another instrument of the catalog (one undo step). Its articulation
 * and a release override belong to the old instrument and are dropped; a channel still named
 * after its instrument (or the default name) takes the new one's name.
 */
export function setKeysInstrument(id: Id, instrument: string) {
  const c = chanById(id);
  const inst = keysInstrument(instrument);
  if (c?.kind !== 'keys' || !inst) return;
  const was = c.keys.instrument ?? KEYS_DEFAULT_INSTRUMENT;
  if (was === instrument) return;
  const named = c.name === 'StinStudio Keys' || c.name === keysInstrument(was)?.name;
  // the sound-shaping knobs stay (browsing instruments keeps the channel's tone); the release and
  // the articulation were the old instrument's
  const keys = { ...c.keys, instrument };
  delete keys.release;
  delete keys.articulation;
  commit([chanOp(c, { name: named ? inst.name : c.name, keys } as Partial<Channel>)], t('b.kp.instCh'));
  say(t('b.kp.instSay', { name: named ? inst.name : c.name, inst: inst.name }));
}
/** Pick the articulation a Keys channel plays (the keyswitch key; `undefined` = the instrument's default). */
export function setKeysArticulation(id: Id, key: number | undefined) {
  const c = chanById(id);
  if (c?.kind !== 'keys' || c.keys.articulation === key) return;
  const keys = { ...c.keys, articulation: key };
  if (key == null) delete keys.articulation;
  commit([chanOp(c, { keys } as Partial<Channel>)], t('b.kp.artCh'));
}
/** A new Music Box channel: the modeled tine instrument. */
export function addMusicBox() {
  const c = { ...musicBoxChannel(allocId()), color: freshColor() };
  commit(addChannelOps([c]), t('b.st.addMusicBox'));
  selectChannel(c.id);
  say(t('b.st.musicBoxSay'));
}
/** A new Resonator channel: the physical-modeling instrument. */
export function addResonator() {
  const c = { ...resonatorChannel(allocId()), color: freshColor() };
  commit(addChannelOps([c]), t('b.st.addResonator'));
  selectChannel(c.id);
  say(t('b.st.resonatorSay'));
}
/** An empty rack (its channels are added in its window). Returns its id. */
export function addRack(mode: RackMode): Id {
  const name = t(mode === 'drums' ? 'b.rack.drums' : 'b.rack.name'), c = newRack(allocId(), name, freshColor(), mode);
  commit(addChannelOps([c]), t('b.rack.make'));
  selectChannel(c.id);
  say(t('b.rack.added', { name }));
  return c.id;
}
/** A new sampler channel of a project source, at `index` in the rack (default: the end). Without a `root` it starts at
 *  the root its audio clips were given in the sample editor (FL: the audio clip channel's root note). */
export function addSampler(sourceId: Id, root?: number, index?: number) {
  const s = S.project.sources.find(x => x.id === sourceId); if (!s) return;
  const clipRoot = S.project.clips.find(x => x.kind === 'audio' && x.ref === sourceId && x.root != null)?.root;
  const c = { ...samplerChannel(allocId(), s, root ?? clipRoot), color: freshColor(sampleIcon(s) ?? 'sample') };
  commit(addChannelOps([c], () => index), t('b.st.addSampler'));
  selectChannel(c.id);
  say(t('b.st.samplerSay', { name: s.name }));
}
/** A sampler channel playing exactly what audio clip `clipId` plays — its part of the file, pitch and stretch
 *  (`Backend.clipSample`) — at `index` of the rack (default: the end), in the rack's shown group and on a free mixer
 *  insert when that preference is on, like every new channel. One undo step, a rendered source included.
 *  Resolves to the new channel's id, null when it could not be made. */
export async function samplerFromClip(clipId: Id, index?: number): Promise<Id | null> {
  const c = S.project.clips.find(x => x.id === clipId);
  if (!c || c.kind !== 'audio') return null;
  const name = S.project.sources.find(s => s.id === c.ref)?.name ?? '';
  // a stretched or pitched clip is rendered first: that can take a moment on a long clip
  const renders = ((c.stretch ?? 1) !== 1 && !c.resample) || (c.pitch ?? 0) !== 0 || (!!c.warp?.length && !c.resample) || tuneActive(c.tune);
  if (renders) say(t('b.st.clipSamplerBusy', { name }));
  try {
    const r = await enqueue(() => be().clipSample(clipId));
    // a rendered source arrived with the engine's state; the channel below is the undo step that takes it
    await resync();
    const src = S.project.sources.find(s => s.id === r.sourceId);
    if (!src) throw new Error("the clip's sample is missing");
    // the clip's gain and pan: the channel plays as loud and as placed as the clip did
    const ch = { ...samplerChannel(allocId(), { id: r.sourceId, name: r.name, color: r.color }, r.root), sampler: r.sampler, vol: r.vol, pan: r.pan } as Channel;
    // a refused channel is taken back by the commit's recovery: there is no channel to return then
    if (!await commit(addChannelOps([ch], () => index), t('b.st.addSampler'))) return null;
    selectChannel(ch.id);
    say(t(r.rendered ? 'b.st.clipSamplerRendered' : 'b.st.clipSamplerSay', { name }));
    return ch.id;
  } catch (e) {
    say(t('b.st.clipSamplerFail', { err: String(e) }));
    void resync();
  }
  return null;
}
/** Chop's auto-sampling: instrument channel `chanId` played note by note offline (`Backend.autoSample`) into a new sampler
 *  channel with Chop in Multi mode playing the takes, right after it in the rack, in the rack's shown group and on a free
 *  mixer insert when that preference is on, like every new channel. One undo step, the takes included. Resolves to the new
 *  channel's id, null when it could not be made. */
export async function autoSampleChannel(chanId: Id, spec: AutoSampleSpec): Promise<Id | null> {
  const from = channels().find(c => c.id === chanId);
  if (!from) return null;
  say(t('c.as.busy', { name: from.name }));
  try {
    const r = await enqueue(() => be().autoSample(chanId, spec));
    // the takes arrived with the engine's state; the channel below is the undo step that takes them
    await resync();
    const src = S.project.sources.find(s => s.id === r.sourceId);
    if (!src) throw new Error('the takes are missing');
    const ch = { ...samplerChannel(allocId(), { id: r.sourceId, name: r.name, color: r.color }, r.root), chop: r.chop, vol: r.vol, pan: r.pan } as Channel;
    const at = channels().findIndex(c => c.id === chanId);
    if (!await commit(addChannelOps([ch], () => (at >= 0 ? at + 1 : undefined)), t('c.as.undo'))) return null;
    selectChannel(ch.id);
    say(t('c.as.done', { name: from.name, keys: r.keys, takes: r.takes, looped: r.looped }));
    return ch.id;
  } catch (e) {
    say(t('c.as.fail', { err: String(e) }));
    void resync();
  }
  return null;
}
/**
 * Import audio files and add one sampler channel per file: library files (which may know their
 * root key), or with nothing given the files picked in the dialog. Resolve the insertion index
 * after import so it follows its anchor if the rack order changes while loading the files.
 */
/** How many sampler channels were added (0 when cancelled or failed). */
export async function addSamplerFiles(files?: SampleFile[] | null, index?: () => number | undefined): Promise<number> {
  try {
    const list: SampleFile[] | undefined = files ?? (await be().pickAudioFiles())?.map(path => ({ path }));
    if (!list?.length) return 0;
    const ids = await importSources(list);
    const at = index?.();
    if (ids.length === 1) { const n = channels().length; addSampler(ids[0], list[0]?.root, at); return channels().length - n; }
    // several files dropped at once are one edit: one Ctrl+Z takes them all back
    const colors = channels().map(c => c.color); // each new channel its own colour, not all the next free one
    const made = ids.flatMap((id, k) => {
      const s = S.project.sources.find(x => x.id === id); if (!s) return [];
      const clipRoot = S.project.clips.find(x => x.kind === 'audio' && x.ref === id && x.root != null)?.root;
      const color = nextRoleColor(sampleIcon(s) ?? 'sample', colors); colors.push(color);
      return [{ ...samplerChannel(allocId(), s, list[k]?.root ?? clipRoot), color }];
    });
    if (!made.length) return 0;
    commit(addChannelOps(made, k => (at != null ? at + k : undefined)), t('b.st.addSampler'));
    selectChannel(made[made.length - 1].id);
    say(t('b.st.samplersSay', { n: made.length }));
    return made.length;
  } catch (e) { say(t('b.st.samplerErr', { err: String(e) })); return 0; }
}
/** Clones a channel with its notes; a rack with the channels it plays, its macros on the copies. */
export async function cloneChannel(c: Channel) {
  const own = isRack(c) ? channels().filter(x => c.rack.chains.some(k => k.chan === x.id)) : [];
  // a plugin's sound lives in its running instance until the project is saved: the copy starts from that
  const live = async (x: Channel): Promise<Channel> => {
    if (x.kind !== 'plugin' || S.fxErrors[x.id]) return x;
    try { return { ...x, plugin: { ...x.plugin, state: await be().pluginState(x.id) } }; } catch (e) { console.warn(e); return x; }
  };
  const src = await Promise.all([c, ...own].map(live));
  const ids = new Map<Id, Id>(src.map(x => [x.id, allocId()]));
  const id = ids.get(c.id)!, last = Math.max(...src.map(x => channels().findIndex(y => y.id === x.id)));
  const made = isRack(c) ? cloneRack(c, src, ids) : [{ ...src[0], id, mute: false, solo: false }];
  // a copy is a channel of its own, not the chords Harmonize replaces on its next run
  const puts = made.map((x): Op => { const { harmonyOf: _harmonyOf, ...rest } = x; return chanOp({ ...rest, name: x.name + ' 2' } as Channel, {}, last + 1); });
  // the rack goes in last, in front of its channels: they must exist before it can play them
  const ops: Op[] = puts.reverse();
  // FL clones the channel's steps too: in every pattern — and the clone keeps the loop, so
  // it plays exactly like the original
  for (const pt of S.project.patterns) {
    let notes = pt.notes, lane: Partial<Pattern> = {};
    for (const [from, to] of ids) {
      // the clone keeps the loop and the lane step size too
      const f = laneFieldsOf(rawOf(pt), from, to);
      for (const k of ['channelLoops', 'channelRates', 'channelLoopModes'] as const) if (f[k]) lane = { ...lane, [k]: { ...rawOf(pt)[k], ...lane[k], ...f[k] } };
      if (f.stinFeel?.quantize) lane = { ...lane, stinFeel: withQuantize(lane.stinFeel ?? rawOf(pt).stinFeel, [to], f.stinFeel.quantize[String(to)]) };
      if (pt.notes.some(n => n.ch === from)) notes = cloneNotes(notes, from, to);
    }
    if (notes !== pt.notes) {
      const op = putNotes(pt, notes) as Extract<Op, { op: 'putPattern' }>;
      Object.assign(op.pattern, lane);
      ops.push(op);
    } else if (Object.keys(lane).length) ops.push(patOp(pt, lane));
  }
  commit(ops, t('b.st.cloneCh'));
  selectChannel(id);
  say(t('b.st.cloned', { name: c.name }));
}
export function deleteChannel(c: Channel) {
  const used = S.project.patterns.filter(pt => pt.notes.some(n => n.ch === c.id)).length;
  commit([{ op: 'removeChannel', id: c.id }], t('b.st.delCh'));
  if (U.selCh === c.id) setU('selCh', channels()[0]?.id ?? null);
  say(t('b.st.deletedCh', { name: c.name, used: used ? t(used === 1 ? 'b.st.usedIn1' : 'b.st.usedInN', { n: used }) : '' }));
}
export const chanSource = (c: Channel) => (c.kind === 'sample' ? S.project.sources.find(s => s.id === c.source) : undefined);
export const chanKindLabel = (c: Channel) => {
  switch (c.kind) {
    case 'synth': return t('b.st.kindSynth', { name: c.synth.preset ? tName(c.synth.preset) : t('b.st.kindCustom') });
    case 'hybrid': return t('b.st.kindHybrid', { name: c.hybrid.preset ? tName(c.hybrid.preset) : hybridLayerName(c.hybrid, S.project.sources) });
    case 'keys': return t('b.st.kindKeys');
    case 'musicbox': return t('b.st.kindMusicBox');
    case 'resonator': return t('b.st.kindResonator', { name: c.resonator.preset ?? t('b.st.kindCustom') });
    case 'stinRack': return t(c.rack.mode === 'drums' ? 'b.rack.drums' : 'b.rack.name');
    case 'plugin': return t('b.st.kindPlugin', { name: [c.plugin.name, c.plugin.vendor].filter(Boolean).join(' · ') });
    case 'sample': return t('b.st.kindSample', { name: chanSource(c) ? baseName(chanSource(c)!.path) : t('b.cw.noFile') });
  }
};

// ---------------------------------------------------------------- sound

export function audition(ch: Id, key?: number, vel = 0.8, force = false) {
  if (!force && !prefs().noteAudition) return;
  // a frozen channel's instrument is off (Consolidate track): say so rather than stay silent
  const c = chanById(ch);
  if (c?.frozen) { if (force) say(t('b.pe.frozenSay', { name: c.name })); return; }
  be().noteAudition({ ch, key, vel, pattern: curPat()?.id }).catch(e => console.warn(e));
}


// FL's PAT / SONG switch (L): in PAT mode Space loops the current pattern, in SONG the playlist.
const MODE_KEY = 'wave.patMode';
const [patMode, setPatModeS] = createSignal((() => { try { const v = localStorage.getItem(MODE_KEY); return v == null ? true : v === '1'; } catch { return true; } })());
export { patMode };
export function setPatMode(on: boolean) {
  setPatModeS(on);
  try { localStorage.setItem(MODE_KEY, on ? '1' : '0'); } catch { /* private window */ }
  say(on ? t('b.st.modePat', { name: modePattern()?.name ?? '—' }) : t('b.st.modeSong'));
}
/** The pattern PAT mode plays: the current one. */
export const modePattern = () => curPat();
export const previewPattern = () => (U.patPlaying ? previewId : null);
export async function togglePreview(id: Id) {
  try {
    if (U.patPlaying && previewId === id) { await stopPreview(); say(t('b.st.prevStopped')); return; }
    previewId = id;
    warnIfNoAudio();
    markPlayCmd();
    if (U.playing) setU('playing', false);
    // queued behind pending edits: a pattern made a moment ago must reach the engine first
    const pt = patById(id);
    await enqueue(() => be().patternPlay(id, { from: pt ? patFrom(pt) : 0, range: patLoopOf(id) }));
    markPlayCmd();
    setU('patPlaying', true);
    if (S.transport.rec && S.transport.recNotes && patMode()) return say(t('d.act.recPatNow', { name: patById(id)?.name ?? '' }));
    say(t('b.st.prevSay', { mode: t(patMode() ? 'b.st.modePatWord' : 'b.st.modePrevWord'), name: patById(id)?.name ?? t('b.st.patternWord'), hint: patMode() ? '' : t('b.st.prevHint') }));
  } catch (e) { say(t('b.st.prevErr', { err: String(e) })); }
}
// ---- the pattern loop's start position and range (the Piano roll's ruler, FL's pattern-mode
// position and time selection): per pattern, for this session — not saved, not an edit.
const [patLoops, setPatLoops] = createSignal<ReadonlyMap<Id, BeatRange>>(new Map());
const [patStarts, setPatStarts] = createSignal<ReadonlyMap<Id, number>>(new Map());
/** The part of pattern `id` its loop plays (null = all of it). */
export const patLoopOf = (id: Id): BeatRange | null => patLoops().get(id) ?? null;
/** Where pattern `id`'s loop starts playing (beats), as last clicked on its ruler. */
export const patStartOf = (id: Id): number => patStarts().get(id) ?? 0;
/** Where the loop of `pt` starts: its start position when inside the loop range, else the range's start. */
export function patFrom(pt: Pattern): number {
  const r = loopSpan(patLoopOf(pt.id), pt.len), s = patStartOf(pt.id);
  return s >= r.a && s < r.b ? s : r.a;
}
/** Sets (null clears) the loop range of pattern `id`; a loop of it that plays follows at once. */
export function setPatLoop(id: Id, r: BeatRange | null) {
  setPatLoops(m => { const n = new Map(m); if (r) n.set(id, { a: r.a, b: r.b }); else n.delete(id); return n; });
  if (U.patPlaying && previewId === id) void enqueue(() => be().patternLoop(r)).catch(e => say(t('b.st.prevErr', { err: String(e) })));
}
/** The loop of pattern `id` starts at `beat` from now on; a loop of it that plays jumps there. */
export function setPatStart(id: Id, beat: number) {
  setPatStarts(m => new Map(m).set(id, Math.max(0, beat)));
  if (U.patPlaying && previewId === id) {
    const pt = patById(id); if (!pt) return;
    void enqueue(() => be().patternPlay(id, { from: patFrom(pt), range: patLoopOf(id) })).catch(e => say(t('b.st.prevErr', { err: String(e) })));
  }
}
export async function stopPreview() {
  markPlayCmd();
  try { await enqueue(() => be().patternPlay(null)); markPlayCmd(); setU('patPlaying', false); } catch (e) { console.warn(e); }
}

/**
 * Where the playhead is inside pattern `pt` (beats), or −1: the loop preview of this pattern,
 * else the song playhead over a clip that plays it.
 */
export function patPlayhead(pt: Pattern): number {
  if (U.patPlaying && previewId === pt.id && tele.frame.patBeat >= 0) return tele.frame.patBeat;
  if (!U.playing) return -1;
  const b = curBeat();
  for (const c of S.project.clips) {
    if (c.kind !== 'pat' || c.ref !== pt.id || c.muted || b < c.start || b >= c.start + c.len) continue;
    const track = S.project.tracks[c.track];
    if (!track || track.muted || (anyTrackSolo() && !track.solo)) continue;
    return mod(b - c.start + c.offset, pt.len);
  }
  return -1;
}
export const playStep = (pt: Pattern) => { const b = patPlayhead(pt); return b < 0 ? -1 : Math.floor(b * 4 + 1e-6) % stepsOf(pt); };
/** Where the pattern plays, in 16ths (fractional), -1 when it does not: lanes of other step sizes need more than the 16th. */
export const playPos = (pt: Pattern) => { const b = patPlayhead(pt); return b < 0 ? -1 : (b * 4) % stepsOf(pt); };
/** Gives the channel an automatic loop (FL's Bar / Beat / Step loop point), or none. */
export const putLoopMode = (pt: Pattern, ch: Id, mode: LoopMode | null): Op => ({ op: 'putPattern', pattern: copyPattern(setLoopMode(rawOf(pt), ch, mode)) });
/**
 * FL's Channel Rack loop button: every channel with notes in the pattern loops at the next
 * `mode` unit after its last note — or, with null, no channel loops any more.
 */
export function putLoopAll(pt: Pattern, mode: LoopMode | null): Op {
  const pattern = copyPattern(rawOf(pt));
  if (mode) {
    const modes = pattern.channelLoopModes ?? {};
    for (const n of pattern.notes) modes[n.ch] = mode;
    if (pattern.notes.length) pattern.channelLoopModes = modes;
    fitAutoLoops(pattern);
  } else {
    delete pattern.channelLoops;
    delete pattern.channelLoopModes;
  }
  return { op: 'putPattern', pattern };
}
/** Sets the channel's lane step size in this pattern (its steps keep their numbers, the notes stretch), one undo step. */
export const putLaneRate = (pt: Pattern, ch: Id, rate: number): Op => ({ op: 'putPattern', pattern: guidePattern(copyPattern(setLaneRate(rawOf(pt), ch, rate))) });

// The Channel Rack grows with its channels (a new channel and the "+ Channel" row used to land
// below the window's edge), and both pattern windows stay reachable when the app window shrinks.
createRoot(() => {
  watch(() => channels().length, (n, prev) => {
    // with auto height the rack fits itself, both ways (views/ChannelRack.tsx)
    const w = U.rackWin; if (!w || placed('rack') || prev == null || n <= prev || prefs().rackAutoH) return;
    const need = RACK_HEAD + (n + 1) * RACK_ROW + 12 + 2 * RACK_PAD_Y;
    if (need > w.h) setU('rackWin', 'h', Math.min(need, Math.max(220, window.innerHeight - w.y - 20)));
  });
  window.addEventListener('resize', keepOnScreen);
});
/** Keep the floating pattern windows reachable (the app window shrank, or a docked panel floats again at an old place). */
function keepOnScreen() {
  if (U.rollWin && U.rollMax) { const a = fullArea(); setU('rollWin', v => v && { ...v, ...a }); }
  for (const k of ['rackWin', 'rollWin'] as const) {
    const w = U[k]; if (!w) continue;
    if (dockOf(k)) continue;
    const { x, w: width } = fitOnScreen(w.x, w.w, window.innerWidth, 0);
    const y = clamp(w.y, 0, Math.max(0, window.innerHeight - 80));
    if (x !== w.x || y !== w.y || width !== w.w) setU(k, v => v && { ...v, x, y, w: width });
  }
}
