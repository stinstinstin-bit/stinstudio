import { editionCursorStyle } from '../ui/editionCursor';
import { skin } from '../lib/color';
import { PanelIcon } from '../ui/PanelIcon';
import { DemoMessage } from '../ui/DownloadSynkopa';
import { editMark } from '../ui/editMotion';
// The Piano roll (F7), as in FL Studio: a floating window, or a panel docked under the Playlist, that edits the selected channel's
// notes in the current pattern — every channel, drums included (built-in drums and samplers
// follow the key). The pattern's other channels show as ghost notes; double right-click one to
// switch to its channel. Drawing past the end makes the pattern longer (its length follows the
// notes). Every edit is an op and one undo step.
import { guideKey, guiding, rollCentreHint } from '../state/guide';
import { createMemo, For, Show, untrack } from 'solid-js';
import { batch, createSignal, effect, onCleanup, onMount, watch } from '../lib/reactive';
import { be } from '../api/backend';
import type { Id, Note } from '../api/types';
import { prefs, setPref } from '../state/prefs';
import { t, type TranslationKey } from '../lib/i18n';
import { zoomAround, type ZRange } from '../lib/zoomBar';
import { ZoomScrollbar } from '../ui/ZoomScrollbar';
import { FitViewButton } from '../ui/FitViewButton';
import { drawRuler, rulerCursor, rulerDown, RULER_H, type RulerHost } from '../ui/timeRuler';
import { clipOfPattern, patBeatAt, songBeatIn } from '../lib/patLoop';
import { rgba, T, themeVersion } from '../ui/theme';
import { curBeat, patRecState, patRecSteps } from '../state/telemetry';
import { clamp, panText } from '../lib/format';
import { autoRollSnap, barOf, duplicateRight, loop16Of, rotateRollNotes, barLenMap, keyOf, noteContains, noteWidth, notesText, ROLL_SNAPS, ROLL_SNAPS_TRIPLET, rollSnapName, scaleMask, stepsOf, transpose, velOf } from '../lib/pattern';
import { compiledSig } from '../lib/signatures';
import { noteName } from '../lib/pitch';
import { scoreKeyAllowed } from './scoreKeys';
import { HarmonizeDialog, type HarmonizeRequest } from './HarmonizeDialog';

/** The project key/scale as a setKey op (the roll header's key selectors commit it). */
import {
  applyProps, fineLine, fineOf, fineText, fitRange, fmtLen, fmtStart, followPage, invertSelection, laneStemAt, legato, MAX_STEP, noteChannels, notesSpan, nudgeNotes, nudgeVelocity, panLine, pasteStart, setNoteChannel, stretchNotes, velocityLine,
  parseKey, parseLen, parseStart, quantizeStarts, readProps, wheelNotches,
} from '../lib/rollEdit';
import { commit, Gesture, wheelEdit } from '../state/edit';
import { audition, chanKindLabel, channels, closeRoll, curPat, moveNotesToNewPattern, patFrom, patLoopOf, patMode, patPlayhead, putLane, putNotes, rollFront, selChan,
  selectChannel, setPatLoop, setPatStart, toggleRollMax,
} from '../state/pattern';
import { projectEq } from '../lib/projectEq';
import { arrVersion, patternDataVersion, rawOf, S } from '../state/store';
import { openMenu, say, setU, U } from '../state/ui';
import { SnapChip, ToolSeg } from '../ui/EditorBar';
import { Knob } from '../ui/Knob';
import { LANE_ICONS, LaneSwitch } from '../ui/LaneSwitch';
import { selectionSpan, vocalsUnder } from '../lib/melody';
import { typingIn } from '../lib/keys';
import { fmtPos } from '../lib/format';
import { midiExport, midiImport, musicxmlExport, musicxmlImport, openPitchEditor, seekSong, switchMode } from '../state/actions';
import { APP_GLYPH as G } from '../ui/menuIcons';
import { dblCheck, dragCursor, edgeScroller, panDrag, track, trackFrame } from '../ui/drag';
import { WindowBoundary } from '../ui/PanelBoundary';
import { midiHeld } from '../state/midi';
import { typingHeld } from '../state/typingKeys';
import { noteClip, setNoteClip } from '../state/noteClipboard';
import { whenLooked } from '../state/songClipboard';
import { addFrameTask, fitCanvas, fonts, Layer } from '../ui/frameLoop';
import { dprOf, winOf } from '../ui/surfaces';
import { Icon } from '../ui/icons';
import { drawCcLane, drawRecNotes, drawRollLane, drawRoll, rollX, rollY, type RollGeo, type RollLaneMode } from './patternDraw';
import { ccChoices, ccLabels, ccLaneOk, ccName, ccText, erasePoints, laneOf, lanesOf, laneValue as laneValueAt, movePoint, pointNear, strokeLane } from '../lib/ccLanes';
import { rollNotes } from './roll/notes';
import { noteEndNear, onNoteEdge } from './roll/edge';
import { patGeom, PatternChip, useSize } from './patternShared';
import { drawScore, scoreHead, scoreHeadW, scoreHit, scoreNoteAt, scorePlane, soundingEvents } from './scoreView';
import { KeyBadge } from './KeyBadge';
import { keyName, songKey } from '../state/songKey';
import { keysArePads, notesIntoKey, stepNotes, type ScaleLock } from '../lib/scaleLock';
import { PanelFrame, WinControls } from './PanelFrame';
import { paneDock } from '../state/docking';
import { KW, type RollCtx, type RollPtr, type Tool } from './roll/types';
import { rollDown, rollMove } from './roll/grid';
import { pointerAudition } from './roll/pointerAudition';
import { muteNotes } from './roll/mute';
import { quantizeOf } from '../lib/feel';
import { gridName, quantizeMenu, setQuantize } from '../state/grooves';
import { buildTransformOp, TOOL_META, type ToolId } from './roll/noteTools';
import type { NotationScore, TransformVerb } from '../api/types';
import { STAMP_INVS, STAMP_TYPES } from './roll/stamp';

/** The lane's height (px): the one it opens with (right-click its top edge to get back to it) and the smallest it gets. */
const LANE_H = 110, LANE_MIN = 108;
/** Dragging the lane taller leaves the note grid at least this much height. */
const GRID_MIN = 140;
/** A lane press takes the nearest stem within LANE_REACH px and holds it until the pointer has moved LANE_HOLD px sideways; then it draws freehand, taking the stems it passes (within LANE_GRAB px at its ends). */
const LANE_REACH = 24, LANE_GRAB = 6, LANE_HOLD = 10;
/** The stretch handle: FL's double arrow, this many px right of the selection's end. */
const STRETCH_GAP = 30;
const STRETCH_ICON = 'M8 7l-5 5 5 5 M16 7l5 5-5 5 M3 12h18';
/** Below this much room for the grid and the velocity lane together, the lane hides so the notes keep the space (Alt+wheel still sets velocity). */
const LANE_SHOW_AT = 300;
/** Steps past the pattern's end the roll lets you scroll to and draw in (the pattern grows). */
const ROOM = 64;
/** Key height (px): default (about FL's density) and the vertical zoom's limits. */
const ROW_H = 18, ROW_MIN = 6, ROW_MAX = 40;
/** Time zoom limits, relative to the fit-the-pattern width. */
const Z_MIN = 0.5, Z_MAX = 8;
const TOOLS: { id: Tool; key: string; label: Parameters<typeof t>[0]; icon: string; tip: Parameters<typeof t>[0] }[] = [
  { id: 'draw', key: 'p', label: 'b.pe.tool.draw', icon: 'M4 20l4.5-1L19 8.5 15.5 5 5 15.5z M13.5 7l3.5 3.5', tip: 'b.pe.tool.draw.tip' },
  { id: 'paint', key: 'b', label: 'b.pe.tool.paint', icon: 'M18 3l3 3-9 9-3-3z M9 12c-3 0-4 2-4 4s-1 3-2 4c4 0 8-1 8-5', tip: 'b.pe.tool.paint.tip' },
  { id: 'erase', key: 'd', label: 'b.pe.tool.erase', icon: 'M8 20h12 M4.5 15.5L14 6l5 5-7.5 7.5H8z', tip: 'b.pe.tool.erase.tip' },
  { id: 'select', key: 'e', label: 'b.pe.tool.select', icon: 'M4 4h4 M12 4h4 M20 4v4 M20 12v4 M20 20h-4 M12 20H8 M4 20v-4 M4 12V8', tip: 'b.pe.tool.select.tip' },
  { id: 'stamp', key: 'c', label: 'b.pe.tool.stamp', icon: 'M5 14h3v6H5z M10.5 11h3v9h-3z M16 8h3v12h-3z', tip: 'b.pe.tool.stamp.tip' },
];

/** MIDI channels 0..15 (shown 1..16), for a note's channel. */
const MIDI_CHANS = Array.from({ length: 16 }, (_, k) => k);

/** The Piano roll window (shown while `U.rollWin` is set and there is a pattern and a channel). `docked`: laid out under the Playlist. */

export function PianoRoll(props: { z: number; docked?: boolean }) {
  // a failure of the window itself (its title bar, its body) keeps a frame that moves and closes
  return (
    <Show when={U.rollWin && curPat() && selChan()}>
      <WindowBoundary name={t('a.mn.roll')} class="patwin rollwin" docked={props.docked} z={props.z} front={rollFront} close={closeRoll}
        closeTip={t(props.docked ? 'b.dk.closeRoll' : 'b.pe.close')} geom={() => U.rollWin} move={(x, y) => patGeom('rollWin').setGeom({ x, y })}>
        <Roll z={props.z} docked={props.docked} />
      </WindowBoundary>
    </Show>
  );
}

const [lastLen, setLastLenRaw] = createSignal(2);
/** The last touched note was a Channel Rack step: new notes are steps (triggers) too (FL). */
const [lastTrig, setLastTrig] = createSignal(false);
const setLastLen = (len: number, trig = false) => { setLastLenRaw(len); setLastTrig(trig); };
/** Velocity of the last note touched: new notes take it, like the length (FL). 1 = full, stored as none. */
const [lastVel, setLastVel] = createSignal(1);
const [rollTool, setRollTool] = createSignal<Tool>('draw');
/** FL's slide toggle (S): notes drawn while it is on are slide notes. */
const [slideMode, setSlideMode] = createSignal(false);
/** FL's slide icon: a ramp triangle. */
const SLIDE_ICON = 'M4 19h16V6z';
const LOCK_ICON = 'M6 11h12v9H6z M8.5 11V7.5a3.5 3.5 0 0 1 7 0V11';
/** The view toggle's glyphs: the roll grid (the window's own tile icon) and a beamed pair
 *  of notes for the score. The words live in the tooltips, not on the chips. */
const SCORE_ICON = 'M5.5 17a2 2 0 1 0 4 0 2 2 0 0 0-4 0z M15.5 14a2 2 0 1 0 4 0 2 2 0 0 0-4 0z M9.5 17V6.5L19.5 4v10';
/** The Score view (issue #540): the channel's notes as notation instead of the roll grid —
 *  read-only for now, a click selects the note under a notehead. A window state like the
 *  tools, not a project setting: both roll windows share it. */
const [scoreMode, setScoreMode] = createSignal(false);
/** Which staves the notation spreads over: the grand staff split at C4, or all of it on one. */
const [scoreLayout, setScoreLayout] = createSignal<'grand' | 'treble' | 'bass'>('grand');
/** The stamp picker: chord type and inversion for the stamp tool (a click writes the
 * chord rooted at the clicked key). */
const [stampType, setStampType] = createSignal('min');
const [stampInv, setStampInv] = createSignal(0);
const [rollSnap, setRollSnap] = createSignal(1);

/** The song's key (state/songKey.ts; C in the project scale when none is known): the stamp tool's
 *  key. The grid highlights it only when it is known (`shownKey`). */
function projectKey(): { root: number; scale: number } {
  const k = songKey();
  return { root: k.root, scale: k.scale };
}

function Roll(props: { z: number; docked?: boolean }) {
  let wrap!: HTMLDivElement, cv!: HTMLCanvasElement, phead!: HTMLDivElement, laneCv!: HTMLCanvasElement, laneWrap!: HTMLDivElement;
  let rulerCv!: HTMLCanvasElement, phRuler!: HTMLDivElement;
  // memos: every read was a find() through the store (thousands per redraw of a big pattern)
  const ptM = createMemo(() => curPat()!), chM = createMemo(() => selChan()!);
  const pt = () => ptM(), ch = () => chM();
  // The pattern stays mounted across edits. Subscribe to its plain note array so
  // property controls update without tracking every note through the store.
  const notesRaw = createMemo(() => { patternDataVersion(); return rawOf(pt()).notes; });
  const size = useSize(() => wrap);
  const laneSize = useSize(() => laneWrap);
  // grid + lane together stay the same height whether the lane shows or not, so this does not flip back and forth
  const [laneOn, setLaneOn] = createSignal(true);
  /** What the lane under the grid edits (FL's event editor target): the notes' velocity, their own pan or their fine pitch,
   *  or one of the channel's controller lanes (`laneCc`: its CC number). */
  const [laneMode, setLaneMode] = createSignal<RollLaneMode | 'cc'>('vel');
  const [laneCc, setLaneCc] = createSignal(74);
  /** The controller lane's point a press would take (hover), -1 for none. */
  const [ccHot, setCcHot] = createSignal(-1);
  /** Height the grid and the lane share. */
  const laneRoom = () => size().h + (laneOn() ? laneSize().h : 0);
  effect(() => { const h = size().h; if (h > 0) setLaneOn(!scoreMode() && h + (untrack(laneOn) ? untrack(laneSize).h : 0) >= LANE_SHOW_AT); });
  /** The lane's height: what the user dragged it to, as far as the window leaves room for the notes. */
  const laneH = createMemo(() => { const room = laneRoom(); return clamp(U.rollLaneH, LANE_MIN, Math.max(LANE_MIN, (room > 0 ? room : Infinity) - GRID_MIN)); });
  /** Drag the lane's top edge: taller or shorter (FL's splitter); right-click = the default height. */
  const laneResize = (e: PointerEvent) => {
    e.preventDefault();
    if (e.button === 2) { setU('rollLaneH', LANE_H); return; }
    if (e.button !== 0) return;
    const y0 = e.clientY, h0 = laneH(), max = Math.max(LANE_MIN, laneRoom() - GRID_MIN);
    track(ev => setU('rollLaneH', clamp(Math.round(h0 - (ev.clientY - y0)), LANE_MIN, max)), null, 'row-resize');
  };
  const layer = new Layer();
  const [sel, setSelRaw] = createSignal<Set<number>>(new Set(), { equals: (before, after) => {
    if (before.size !== after.size) return false;
    const next = after.values();
    for (const i of before) if (i !== next.next().value) return false;
    return true;
  } });
  // the draw tool's own selection (the note just drawn or grabbed with the pencil) is not a selection the user
  // made, so FL's stretch handle stays hidden for it
  const [drawnSel, setDrawnSel] = createSignal(false);
  const setSel = (s: Set<number>, drawn = false) => batch(() => { setDrawnSel(drawn && s.size > 0); setSelRaw(s); });
  const [hoverKey, setHoverKey] = createSignal<number | null>(null);
  const [marq, setMarq] = createSignal<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  /** The chord name under the pointer (status bar): every note of the channel at the hovered note's step. */
  const [hoverChord, setHoverChord] = createSignal('');
  /** The stamp tool's ghost: what a click at the hovered cell would write, drawn in the grid. */
  const [stampGhost, setStampGhost] = createSignal<{ s: number; len: number; pitches: number[] } | null>(null);
  const [zbox, setZbox] = createSignal<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  /** The note properties popover (double-click a note): the notes it edits, the clicked one last. */
  const [propsFor, setPropsFor] = createSignal<number[] | null>(null);
  const [view, setViewS] = createSignal({ sx: 0, sy: 0, zoom: 1, rowH: ROW_H });
  const pk = createMemo(projectKey, { equals: (a, b) => a.root === b.root && a.scale === b.scale });
  // the note tools strip: verb + its declared fields (meaning per verb) + an optional seed
  const [toolId, setToolId] = createSignal<ToolId>('humanize');
  const [vals, setVals] = createSignal<unknown[]>(TOOL_META.humanize.fields.map(f => f.def));
  const setField = (i: number, v: unknown) => setVals(xs => { const c = xs.slice(); c[i] = v; return c; });
  const [toolSeed, setToolSeed] = createSignal('');
  // the note tools (humanize, strum, ...) live in a popover: used now and then, they do not hold toolbar space
  const [pop, setPop] = createSignal<'tools' | null>(null);
  // the Harmonize dialog works on a snapshot of the selection at the moment it opened
  const [harmReq, setHarmReq] = createSignal<HarmonizeRequest | null>(null);
  const openHarmonize = () => {
    if (scoreMode()) return;
    // the chords Harmonize wrote are not a melody: harmonizing them would replace them with chords of chords
    if (ch().harmonyOf === pt().id) { say(t('b.pr.harm.onChords', { name: ch().name })); return; }
    const ids = [...sel()].filter(i => notesRaw()[i]?.ch === ch().id).sort((a, b) => a - b);
    setHarmReq({ pattern: pt().id, channel: ch().id, sel: ids.length ? ids : null });
  };
  const toolsOpen = () => pop() === 'tools', setToolsOpen = (f: boolean | ((v: boolean) => boolean)) => setPop((typeof f === 'function' ? f(toolsOpen()) : f) ? 'tools' : null);
  let toolMenu!: HTMLDivElement;
  effect(() => {
    const open = pop(); if (!open) return;
    const away = (e: PointerEvent) => { if (!toolMenu.contains(e.target as Node)) setPop(null); };
    const doc = toolMenu?.ownerDocument ?? document;
    doc.addEventListener('pointerdown', away, true);
    onCleanup(() => doc.removeEventListener('pointerdown', away, true));
  });
  const applyTool = () => {
    if (scoreMode()) return; // the Score view reads: no tool may edit notes through it
    // the LFO tool writes what the lane under the grid edits (velocity, note pan or fine pitch)
    const lfoLane = lane() === 'pan' ? 'pan' : lane() === 'fine' ? 'fine' : 'velocity';
    const op = buildTransformOp(toolId(), vals(), toolSeed(), pt().id, pt().len, barOf(pt()), ch().id, sel(), lfoLane);
    commit([op], t(TOOL_META[toolId()].label));
    setSel(new Set<number>());
    say(t('b.pr.toolApplied', { verb: t(TOOL_META[toolId()].label) }));
  };
  const root = () => pk().root;
  const scaleIdx = () => pk().scale;
  const chansMap = createMemo(() => { patternDataVersion(); return new Map(rawOf(channels()).map(c => [c.id, c])); });
  const mask = () => scaleMask(scaleIdx());
  /** The key the grid shows (root -1: none): only one that is known — set, or detected by a Pitch
   *  Correct — and only while Settings → Look → Highlight the key is on. */
  // the guided start always shows it: its melody snaps to the key, so the allowed rows must read
  const shownKey = () => (prefs().rollKeyHl || guiding() || scaleLock()) && songKey().from !== 'none' ? { root: root(), mask: mask() } : { root: -1, mask: 0xfff };
  /** Why Scale lock can do nothing here, or null: no key to hold notes to, or keys that are pads. */
  const lockBlocked = (): TranslationKey | null =>
    songKey().from === 'none' || mask() === 0xfff ? 'b.pr.lockNoKey' : keysArePads(ch()) ? 'b.pr.lockPads' : null;
  const scaleLock = (): ScaleLock | null => (prefs().scaleLock && !lockBlocked() ? { root: root(), mask: mask() } : null);
  const toggleScaleLock = () => {
    const on = !prefs().scaleLock;
    setPref('scaleLock', on);
    say(on ? t('b.pr.lockOn', { key: keyName(songKey()) }) : t('b.pr.lockOff'));
  };
  /** The selected notes, or all of the channel's, onto the key. */
  const intoKey = () => {
    const w = sel().size ? [...sel()] : chanNotes().map(x => x.i), raw = notesRaw(), next = notesIntoKey(raw, w, ch(), { root: root(), mask: mask() });
    const n = next.reduce((k, x, i) => k + (x !== raw[i] ? 1 : 0), 0);
    if (n) commitNotes(next, t('b.pr.intoKey'));
    say(n ? t('b.pr.intoKeyDone', { x: notesText(n), key: keyName(songKey()) }) : t('b.pr.intoKeyNone', { key: keyName(songKey()) }));
  };
  /** A tool field's name without its "(0..1)" range note: the slider shows the range. */
  const shortLabel = (l: string) => l.replace(/\s*\(.*\)\s*$/, '');
  const numText = (v: number, step: number) => v.toFixed(step >= 1 ? 0 : step >= 0.1 ? 1 : 2);
  /** The grid in steps: the chosen one, or (auto) the finest that is still comfortably wide at this zoom. */
  const snapNow = () => (rollSnap() < 0 ? autoRollSnap(geo().pps) : rollSnap());
  /** After a pick in a toolbar list the keyboard goes back to the roll (arrows transpose, Delete deletes) instead of staying in the list. */
  const backToRoll = (el: HTMLElement) => el.closest<HTMLElement>('.win')?.focus({ preventScroll: true });
  /** The Score view's header (brace, clef, key and time signature) widens the keyboard column:
   *  measure 1 stays where the bar ruler's "1" is, the playhead keeps its line. */
  const scoreKw = () => (scoreMode() && scoreData() ? KW + scoreHeadW(scoreData()!.score.fifths) : KW);
  /** Width of the note grid (px) — the music area after the keyboard column AND the score header,
   *  so scrolling, fitting and follow measure what is actually visible. */
  const gridW = () => Math.max(1, size().w - scoreKw());
  // The length the view was fitted to: taken when a pattern is shown, NOT while it grows. A
  // note dragged past the end makes the pattern longer; a scale that followed the length
  // would shrink under the pointer and the note would jump back and forth.
  const [fitSteps, setFitSteps] = createSignal(stepsOf(pt()));
  // (a memo of the id: every note edit replaces the pattern object, only another pattern changes the id)
  const patId = createMemo(() => pt().id);
  const patLen = createMemo(() => pt().len);
  const patBar = createMemo(() => barOf(pt()));
  watch(patId, () => setFitSteps(stepsOf(untrack(pt))));
  /** Px per step at zoom 1: the pattern as it was opened fits the window (within sensible limits). */
  const basePps = () => clamp(gridW() / fitSteps(), 6, 48);
  /** Smallest key height: never so small that the 128 keys leave the grid half empty. */
  const rowMin = () => Math.max(ROW_MIN, size().h / 128);
  const geo = (): RollGeo => {
    const steps = stepsOf(pt());
    return { pps: basePps() * view().zoom, sx: view().sx, sy: view().sy, rowH: Math.max(view().rowH, rowMin()), kw: scoreKw(), steps };
  };
  /** Steps the view scrolls over: the pattern plus room to draw on (the pattern grows to fit). */
  // a recording that extends this pattern reaches past its end before the take lands: the view
  // scrolls (and follows the playhead) that far
  // (the signal read first, always: the extent must follow a take that starts after this runs)
  const hTotal = () => {
    const rec = patRecSteps();
    return Math.min(MAX_STEP, Math.max(stepsOf(pt()), patRecState.pattern === pt().id ? rec : 0) + ROOM);
  };
  const maxSxAt = (pps: number) => Math.max(0, hTotal() * pps - gridW());
  const maxSx = () => maxSxAt(geo().pps);
  /** Zoom-out limit: half the fitted width, or further when that is needed to see all the steps the view scrolls over (pattern + room). */
  const zMin = () => Math.min(Z_MIN, gridW() / hTotal() / basePps());
  const maxSyAt = (rowH: number) => Math.max(0, 128 * rowH - size().h);
  // the zoom scrollbars, in steps (time) and keys from the top (key height)
  const hRange = (): ZRange => { const G = geo(); return { pos: G.sx / G.pps, len: gridW() / G.pps }; };
  const hLimits = () => ({ total: hTotal(), minLen: gridW() / (basePps() * Z_MAX), maxLen: gridW() / (basePps() * zMin()) });
  const applyH = (r: ZRange) => {
    userScrolled(); // every user zoom of the time axis goes through here (scrollbar, PageUp/Down, presets, fit, zoom box)
    const zoom = clamp(gridW() / r.len / basePps(), zMin(), Z_MAX), pps = basePps() * zoom;
    setViewS(v => ({ ...v, zoom, sx: clamp(r.pos * pps, 0, maxSxAt(pps)) }));
  };
  // Follow the playhead (the app-wide Follow toggle): the frame task flips the view a page when
  // the playhead leaves it. Manual navigation holds the view across loop boundaries until playback restarts
  // or the musician enables Follow again.
  let followHold = false, dragging = false;
  watch(() => U.follow, () => { followHold = false; }, { defer: true });
  watch([() => U.playing, () => U.patPlaying], () => { followHold = false; }, { defer: true });
  const userScrolled = () => {
    if ((!U.playing && !U.patPlaying) || !U.follow || followHold) return;
    followHold = true; say(t('b.pr.followPaused'));
  };
  /** The time scrollbar (scrolls or zooms by hand). */
  const setH = (r: ZRange) => applyH(r);
  const vRange = (): ZRange => { const G = geo(), h = Math.max(1, size().h); return { pos: G.sy / G.rowH, len: h / G.rowH }; };
  const vLimits = () => { const h = Math.max(1, size().h); return { total: 128, minLen: h / ROW_MAX, maxLen: h / rowMin() }; };
  const setV = (r: ZRange) => {
    const rowH = clamp(Math.max(1, size().h) / r.len, rowMin(), ROW_MAX);
    setViewS(v => ({ ...v, rowH, sy: clamp(r.pos * rowH, 0, maxSyAt(rowH)) }));
  };
  const roll = createMemo(() => {
    patternDataVersion();
    return rollNotes(notesRaw(), rawOf(ch()));
  });
  const chanNotes = () => roll().own;
  // ---- the Score view's notation: one read per change of the notes, the channel, the key or
  // the layout — the engine lays the notes out (`staff_view`), the view never re-derives them
  // per frame. The read also rides the engine's revision: an edit committed while the view is
  // open queues behind earlier engine work, so the version bump alone can read pre-edit notes;
  // when the edit settles, the revision bumps and the notation is asked again. A stale answer
  // (an edit landed while it flew) is dropped by its generation, and each answer keeps its own
  // layout, so a layout change never draws an old score on the new staves.
  const [scoreResult, setScoreResult] = createSignal<{ pattern: Id; ch: Id; score: NotationScore; layout: 'grand' | 'treble' | 'bass' } | null>(null);
  const [scorePending, setScorePending] = createSignal(false);
  // Never draw or hit-test notation belonging to a different pattern, channel or layout.
  const scoreData = () => {
    const result = scoreResult();
    return result && result.pattern === pt().id && result.ch === ch().id && result.layout === scoreLayout() ? result : null;
  };
  const [scoreNote, setScoreNote] = createSignal('');
  let scoreGen = 0;
  effect(() => {
    const pat = pt(), c = ch(), lay = scoreLayout();
    if (!scoreMode()) { ++scoreGen; setScoreResult(null); setScorePending(false); setScoreNote(''); return; }
    patternDataVersion();
    pk();
    void S.revision;
    const gen = ++scoreGen;
    const pattern = pat.id, channel = c.id;
    setScorePending(true);
    setScoreNote('');
    be().staffView({ pattern, ch: channel, layout: lay }).then(r => {
      if (gen !== scoreGen || !scoreMode() || pt().id !== pattern || ch().id !== channel || scoreLayout() !== lay) return;
      setScoreResult({ pattern, ch: channel, score: r.score, layout: r.layout });
      setScorePending(false);
      setScoreNote([r.dropped ? t('b.pr.scoreDropped', { n: r.dropped }) : '', r.quantized ? t('b.pr.scoreQuantized', { n: r.quantized }) : ''].filter(Boolean).join(' '));
    }).catch(err => {
      if (gen !== scoreGen || !scoreMode() || pt().id !== pattern || ch().id !== channel || scoreLayout() !== lay) return;
      setScoreResult(null);
      setScorePending(false);
      setScoreNote(String(err));
    });
  });
  onCleanup(() => { ++scoreGen; });
  // Undo or external edits may remove notes or change their channel.
  effect(() => {
    patternDataVersion();
    const ns = notesRaw(), id = ch().id, s = sel(), props = propsFor();
    const valid = (i: number) => ns[i]?.ch === id;
    for (const i of s) if (!valid(i)) { setSel(new Set([...s].filter(valid))); break; }
    if (props && !props.every(valid)) setPropsFor(null);
  });
  // another pattern: the selection is note indices of the old one, they would point at random notes
  watch(patId, () => { setSel(new Set<number>()); setPropsFor(null); }, { defer: true });
  // initial vertical position: centred on the channel's notes (or its root)
  let centred = -1;
  effect(() => {
    const h = size().h, id = ch()?.id; if (!h || centred === id) return;
    centred = id;
    const { own, lo, hi } = roll();
    // an empty channel: the guided start's melody register, else the channel's root
    const mid = own.length ? (lo + hi) / 2 : (rollCentreHint(id) ?? ch().root);
    setViewS(v => { const rh = Math.max(v.rowH, rowMin()); return { ...v, sy: clamp((127 - mid) * rh - h / 2, 0, maxSyAt(rh)) }; });
    setSel(new Set<number>());
  });
  // Drawing runs at most once per frame: a touchpad sends several wheel / pointer events per
  // frame and each one redrew the whole roll synchronously.
  const drawMain = () => {
    const { w, h } = size(); if (!w || !h) return;
    fitCanvas(cv, w, h);
    const g = cv.getContext('2d')!, dpr = dprOf(cv);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    const sp = scoreMode() ? scoreData() : null;
    cv.dataset.scoreState = scoreMode() ? (sp && !scorePending() ? 'ready' : scorePending() ? 'loading' : 'error') : 'roll';
    if (scoreMode()) {
      // A pending or failed read must not silently display the editable piano-roll grid.
      if (sp) drawScore(g, w, h, sp.score, geo(), { layout: sp.layout, ch: rawOf(ch()), notes: chanNotes(), sel: sel(), barSteps: barOf(pt()) * 4, loop: loop16Of(pt(), ch().id) });
      else g.clearRect(0, 0, w, h);
      cv.dataset.recNotes = '0';
      return;
    }
    const lit = [...new Set([...typingHeld(), ...midiHeld()])];
    drawRoll(g, w, h, geo(), layer, { pt: rawOf(pt()), own: chanNotes(), ch: rawOf(ch()), chans: chansMap(), sel: sel(), ...shownKey(), grid: snapNow(), hoverKey: hoverKey(), lit, marquee: marq(), zoomBox: zbox(), stampGhost: stampGhost(), spb: Math.round(barOf(pt()) * 4) });
    // a pattern recording of this pattern: its notes as they are played, over the roll
    const st = patRecState, rec = st.active && st.pattern === pt().id;
    // how many it shows (the journeys read it: canvas pixels are not asserted)
    cv.dataset.recNotes = rec ? String(st.notes.filter(Boolean).length + st.held.length) : '0';
    if (rec) drawRecNotes(g, w, h, geo(), ch().id, chansMap(), st.notes, st.held);
  };
  const [recV, setRecV] = createSignal(0);
  const drawVel = () => {
    const { w, h } = laneSize(); if (!w || !h) return;
    fitCanvas(laneCv, w, h);
    const g = laneCv.getContext('2d')!, dpr = dprOf(laneCv);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    const G = geo();
    const m = lane();
    if (m === 'cc') {
      drawCcLane(g, w, h, { x0: KW, pps: G.pps, sx: G.sx, steps: G.steps, points: ccPoints(), muted: ch().mute, name: ccName(laneCc(), ccNames()), hot: ccHot() });
      return;
    }
    drawRollLane(g, w, h, { x0: KW, pps: G.pps, sx: G.sx, steps: G.steps, notes: roll().lane, sel: sel(), muted: ch().mute, mode: m }); // a slide note has no level or pan of its own
  };
  let rafMain = 0, rafVel = 0;
  effect(() => {
    roll(); sel(); hoverKey(); marq(); zbox(); shownKey(); rollSnap(); themeVersion(); void fonts.epoch; size(); view(); typingHeld(); midiHeld(); ch(); pt().len; barOf(pt()); stampGhost(); recV();
    scoreMode(); scoreData(); scoreLayout(); scorePending();
    if (U.mixView) return; // repainted on the way back from the Mix view
    if (!rafMain) rafMain = requestAnimationFrame(() => { rafMain = 0; untrack(drawMain); });
  });
  // the ghost belongs to the stamp tool: gone the moment another tool is picked
  effect(() => { if (rollTool() !== 'stamp') setStampGhost(null); });
  effect(() => {
    roll(); sel(); lane(); laneSize(); view(); size(); ch(); pt().len; themeVersion(); laneCc(); ccHot(); patternDataVersion();
    if (U.mixView || scoreMode()) return; // the velocity lane is a Piano Roll surface
    if (!rafVel) rafVel = requestAnimationFrame(() => { rafVel = 0; untrack(drawVel); });
  });
  onCleanup(() => { cancelAnimationFrame(rafMain); cancelAnimationFrame(rafVel); });
  // a pattern recording's notes are drawn over the roll as they are played: the frame task asks
  // for a repaint only when the take changed (while a key is held, it does every frame)
  let recSeen = -1;
  onMount(() => onCleanup(addFrameTask(() => {
    if (!U.rollWin || U.mixView) return;
    const st = patRecState, v = st.active && st.pattern === pt().id ? st.version : -1;
    if (v !== recSeen) { recSeen = v; setRecV(x => x + 1); }
  })));
  // the Score view lights the sounding noteheads in the channel colour: pooled divs over the
  // canvas, positioned per frame (bounded, no reactive writes at 60 Hz). They live in their own
  // layer clipped at the music area's left edge, so a sustained note scrolled under the clef
  // header cannot paint over it — the layer clips where the canvas does.
  const hlPool: HTMLDivElement[] = [];
  let hlBox: HTMLDivElement | null = null;
  onMount(() => onCleanup(addFrameTask(() => {
    const p = curPat(); if (!p || !phead || !U.rollWin || U.mixView) return;
    const b = patPlayhead(p);
    if (b < 0) {
      phead.style.opacity = phRuler.style.opacity = '0';
      for (const d of hlPool) d.style.display = 'none';
      return;
    }
    // follow: a store write only when the view flips a page
    if (U.follow && !followHold && !dragging) {
      const to = followPage(b * 4, hRange(), 2);
      if (to != null) { const sx = clamp(to * geo().pps, 0, maxSx()); if (Math.abs(sx - view().sx) > 0.5) setViewS(v => ({ ...v, sx })); }
    }
    const x = rollX(geo(), b * 4);
    phead.style.opacity = phRuler.style.opacity = x >= KW ? '0.85' : '0';
    phead.style.transform = `translateX(${Math.round(x)}px)`;
    phRuler.style.transform = `translateX(${Math.round(x) - KW}px)`;
    const sp = scoreMode() ? scoreData() : null;
    const sc = sp?.score ?? null;
    if (sc && !hlBox) {
      hlBox = document.createElement('div');
      hlBox.className = 'scorehlbox';
      wrap.appendChild(hlBox);
      for (let i = 0; i < 16; i++) {
        const d = document.createElement('div');
        d.className = 'scorehl';
        hlBox.appendChild(d);
        hlPool.push(d);
      }
    }
    if (hlBox) hlBox.style.left = scoreKw() + 'px';
    const lit = sc ? soundingEvents(sc, b * 4).slice(0, hlPool.length) : [];
    const plane = sc && lit.length ? scorePlane(size().h, sp!.layout, sc) : null, G = geo();
    for (let i = 0; i < hlPool.length; i++) {
      const d = hlPool[i];
      const e = plane ? lit[i] : null;
      if (!plane || !e) { d.style.display = 'none'; continue; }
      const h = scoreHead(G, plane, e);
      d.style.display = 'block';
      d.style.left = h.x - G.kw - 9 + 'px';
      d.style.top = h.y - 7 + 'px';
      d.style.background = ch().color;
    }
  })));
  /** Where the pointer last was over the grid (canvas px), for zooming around it; null = outside. */
  let ptr: { x: number; y: number } | null = null;
  /** The grid's box on screen (the keyboard excluded): auto-scroll zones of the drags. */
  const gridRect = () => { const r = cv.getBoundingClientRect(); return { left: r.left + KW, top: r.top, right: r.right, bottom: r.bottom }; };
  /** Scroll by (dx, dy) px; false when the view cannot move any further that way. */
  const scrollBy = (dx: number, dy: number) => {
    const v = view(), rh = geo().rowH;
    const sx = clamp(v.sx + dx, 0, maxSx()), sy = clamp(v.sy + dy, 0, maxSyAt(rh));
    if (Math.abs(sx - v.sx) < 0.01 && Math.abs(sy - v.sy) < 0.01) return false;
    if (sx !== v.sx) userScrolled();
    setViewS({ ...v, sx, sy });
    return true;
  };
  /** Middle-button pan (both axes on the grid). */
  const pan = (e: PointerEvent, yToo = true) => panDrag(e, () => ({ x: view().sx, y: view().sy }), (x, y) => {
    const sx = clamp(x, 0, maxSx()), sy = yToo ? clamp(y, 0, maxSyAt(geo().rowH)) : view().sy;
    if (sx !== view().sx) userScrolled();
    setViewS(v => ({ ...v, sx, sy }));
  });

  // ---- the time ruler (ui/timeRuler, as in the Playlist), in beats of the pattern. Click = where
  // playback starts: in SONG mode with the pattern in the playlist the song jumps to that beat of
  // it, else the pattern loop starts there (PAT mode). Drag = the part of the pattern its loop
  // plays (PAT mode); double-click = all of it again. Not edits: nothing to undo.
  /** The playlist clip of this pattern a click goes to in SONG mode (null: the pattern loop instead). */
  const songClip = () => {
    if (patMode() || U.patPlaying) return null;
    arrVersion();
    return clipOfPattern(rawOf(S.project).clips, pt().id, U.playing ? curBeat() : U.start);
  };
  const rollSeek = (b: number) => {
    const p = pt(), c = songClip(), at = U.playing ? curBeat() : U.start;
    const s = c ? songBeatIn(c, p.len, b, at) : null;
    if (s != null) { seekSong(s); return; }
    setPatStart(p.id, b);
    if (!patMode()) switchMode(true); // not in the song (or not that beat of it): the pattern loop plays it
    say(t('b.pr.startAt', { pos: fmtPos(b, barLenMap(barOf(pt()))) }));
  };
  const ruler: RulerHost = {
    beatAt: x => (x - rulerCv.getBoundingClientRect().left + geo().sx - (scoreKw() - KW)) / geo().pps / 4,
    bw: () => geo().pps * 4,
    unit: alt => (alt ? 0 : snapNow() / 4),
    max: () => pt().len,
    loop: () => patLoopOf(pt().id),
    edit: () => ({ set: r => setPatLoop(pt().id, r), end: () => {} }),
    clear: () => { setPatLoop(pt().id, null); say(t('b.pr.loopAll')); },
    seek: rollSeek,
    drawn: r => {
      setPatStart(pt().id, r.a);
      if (!patMode()) switchMode(true);
      say(t('b.pr.loopSet', { a: fmtPos(r.a, barLenMap(barOf(pt()))), b: fmtPos(r.b, barLenMap(barOf(pt()))) }));
    },
    track: (m, u, c) => { dragging = true; track(m, ev => { dragging = false; u(ev); }, c); },
    key: 'rollRuler' + props.z,
  };
  /** The start marker: the song's in SONG mode (where this pattern plays at it), else the loop's. */
  const rulerStart = () => {
    const p = pt(), c = songClip();
    return c ? patBeatAt(c, p.len, U.start) : patFrom(p);
  };
  const rulerMarker = createMemo(rulerStart);
  const drawRulerNow = () => {
    // the ruler's own backing: the strip right of the keyboard column, as it displays —
    // narrower than the canvas in the Score view (the header pushes the measures right),
    // so gridW() would stretch the drawing and drift the barlines off the clicks
    const W = size().w - KW; if (!rulerCv || W <= 1) return;
    fitCanvas(rulerCv, W, RULER_H);
    const g = rulerCv.getContext('2d')!, dpr = dprOf(rulerCv), G = geo();
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    // the Score view's header pushes the measures right: the bar numbers follow (beat 0 sits
    // at the staff's measure 1, not at the keyboard column's edge)
    const head = scoreKw() - KW;
    drawRuler(g, G.sx - head, W, G.pps * 4, patLoopOf(pt().id), rulerStart(), RULER_H, barLenMap(barOf(pt())));
    // past the pattern's end: room to draw in, not part of the pattern yet
    const xe = pt().len * 4 * G.pps - G.sx + head;
    if (xe < W) { g.fillStyle = rgba(T.viz, 0.55); g.fillRect(Math.max(0, xe), 0, W - Math.max(0, xe), RULER_H - 1); }
  };
  let rafRuler = 0;
  effect(() => {
    view(); size(); patLen(); patBar(); patLoopOf(patId()); rulerMarker(); themeVersion(); void fonts.epoch;
    scoreMode(); scoreData();
    if (!rafRuler) rafRuler = requestAnimationFrame(() => { rafRuler = 0; untrack(drawRulerNow); });
  });
  onCleanup(() => cancelAnimationFrame(rafRuler));
  // ---- the overview bar on top (as in the Playlist): the pattern's notes under the view's thumb
  const paintOverview = (g: CanvasRenderingContext2D, W: number, H: number, span: number) => {
    const ns = notesRaw(), id = ch().id, m = chansMap();
    if (!ns.length) return;
    let lo = 127, hi = 0;
    for (const n of ns) { const k = keyOf(n, m.get(n.ch)); lo = Math.min(lo, k); hi = Math.max(hi, k); }
    lo -= 2; hi += 2;
    const rh = Math.max(1, (H - 4) / (hi - lo + 1)), xs = W / span;
    // the pattern's end
    const xe = stepsOf(pt()) * xs;
    if (xe < W) { g.fillStyle = rgba(T.viz, 0.45); g.fillRect(xe, 0, W - xe, H); }
    for (const own of [false, true]) {
      g.fillStyle = own ? ch().color : rgba(T.fg4, 0.5);
      g.globalAlpha = own ? 0.9 : 1;
      for (const n of ns) {
        if ((n.ch === id) !== own) continue;
        const k = keyOf(n, m.get(n.ch));
        g.fillRect(n.step * xs, 2 + (hi - k) * rh, Math.max(1, n.len * xs - 0.5), Math.max(1, rh));
      }
    }
    g.globalAlpha = 1;
  };

  const pos = (e: PointerEvent | MouseEvent | WheelEvent) => {
    const r = cv.getBoundingClientRect(), G = geo();
    const x = e.clientX - r.left, y = e.clientY - r.top;
    return { x, y, step: (x - G.kw + G.sx) / G.pps, key: clamp(127 - Math.floor((y + G.sy) / G.rowH), 0, 127) };
  };
  const hitNote = (step: number, key: number) => roll().hit(step, key, geo().pps);
  /** Index of another channel's note (a ghost) under (step, key), or −1. */
  const ghostAt = (step: number, key: number) => {
    const ns = notesRaw(), m = chansMap();
    for (let i = ns.length - 1; i >= 0; i--) {
      const n = ns[i]; if (n.ch === ch().id) continue;
      if (keyOf(n, m.get(n.ch)) === key && noteContains(n, step, geo().pps)) return i;
    }
    return -1;
  };
  const edgeHit = (i: number, x: number) => { const n = notesRaw()[i], G = geo(); return onNoteEdge(x, rollX(G, n.step), noteWidth(n, G.pps)); };
  const edgeAfter = (key: number, x: number) => { const G = geo(); return noteEndNear(roll().row(key), x, s => rollX(G, s), G.pps); };
  const commitNotes = (notes: Note[], label: string) => commit([putNotes(pt(), notes)], label);

  /** Views to go back to (Ctrl+right-click), newest last. */
  const viewBack: ReturnType<typeof view>[] = [];
  const pushView = () => { viewBack.push({ ...view() }); if (viewBack.length > 32) viewBack.shift(); };
  /** Fit the whole pattern in time and the current channel's notes in pitch. */
  const fitView = () => {
    pushView();
    applyH(fitRange(0, stepsOf(pt()), hLimits()));
    const { lo, hi } = roll();
    const mid = (lo + hi) / 2;
    const span = Math.max(12, hi - lo + 7);
    setV(fitRange(Math.max(0, 127 - mid - span / 2), Math.min(128, 128 - mid + span / 2), vLimits()));
    say(t('b.pr.zoomFit'));
  };
  /** Time zoom to `len` visible steps around the pointer (or the view's centre when the pointer is not over the grid). */
  const zoomTimeTo = (len: number) => {
    const r = hRange(), G = geo();
    const at = ptr && ptr.x >= G.kw ? (ptr.x - G.kw + G.sx) / G.pps : r.pos + r.len / 2;
    applyH(zoomAround(r, hLimits(), at, len / r.len));
    const bars = hRange().len / 16;
    say(t('b.pr.zoomBars', { n: bars >= 10 ? Math.round(bars) : +bars.toFixed(bars < 1 ? 2 : 1) }));
  };
  // ---- the pointer tools (roll/): everything below feeds the tool layer's view of this roll,
  // then the canvas handlers become two thin calls. The tools and gestures themselves never
  // touch a DOM event — roll/types.ts has the contract, roll/grid.ts the dispatch order.
  const modsOf = (ev: PointerEvent | KeyboardEvent) => ({ alt: ev.altKey, shift: ev.shiftKey, ctrl: ev.ctrlKey || ev.metaKey });
  // The note under the mouse, held (FL): a pad or a slow attack is heard for as long as the button is down.
  // While recording, a held key would be written into the take, so it falls back to the short audition.
  let notePointer: number | null = null;
  const setPointerNote = pointerAudition(event => be().typingNote(event), err => say(t('b.pk.fail', { err: String(err) })));
  const holdNote = (key: number | null, vel = 1) => {
    if (key == null) return setPointerNote(null);
    if (notePointer == null || !prefs().noteAudition) return;
    if (S.transport.rec) { setPointerNote(null); audition(ch().id, key, vel); return; }
    setPointerNote({ ch: ch().id, key, vel });
  };
  onMount(() => {
    const w = winOf(cv);
    const end = () => {
      dragging = false;
      notePointer = null;
      setPointerNote(null);
      setHoverKey(null);
    };
    const up = (e: PointerEvent) => {
      if (notePointer == null || e.pointerId === notePointer) end();
    };
    const move = (e: PointerEvent) => {
      // If the left button is let go while another button is still down, the browser
      // reports a move rather than pointerup. Check before any drag callback can play again.
      if (e.pointerId === notePointer && !(e.buttons & 1)) end();
    };
    w.addEventListener('pointerup', up, true);
    w.addEventListener('pointercancel', up, true);
    w.addEventListener('pointermove', move, true);
    w.addEventListener('blur', end);
    cv.addEventListener('lostpointercapture', up);
    onCleanup(() => {
      w.removeEventListener('pointerup', up, true);
      w.removeEventListener('pointercancel', up, true);
      w.removeEventListener('pointermove', move, true);
      w.removeEventListener('blur', end);
      cv.removeEventListener('lostpointercapture', up);
      end();
    });
  });
  const ctx: RollCtx = {
    pt: () => pt(), ch: () => rawOf(ch()), notes: notesRaw, chanNotes: () => chanNotes(), chans: chansMap,
    geo, snap: () => snapNow(),
    hit: hitNote, edgeHit, edgeAfter, ghostAt,
    tool: () => rollTool(),
    sel: () => sel(), setSel,
    lastLen: () => lastLen(), lastTrig: () => lastTrig(), setLastLen,
    lastVel: () => lastVel(), setLastVel,
    slideMode: () => slideMode() && slidePlays(),
    commitNotes,
    notesOp: notes => putNotes(pt(), [...notes]),
    gest: label => new Gesture(label),
    // the guided start snaps its melody to the key: the pitch heard is the one written
    audition: (key, vel) => audition(ch().id, guideKey(pt().id, key), vel),
    hold: (key, vel) => holdNote(key == null ? null : guideKey(pt().id, key), vel),
    typingNote: (on, key, vel) => {
      if (!on) setPointerNote(null);
      else if (notePointer != null) setPointerNote({ ch: ch().id, key, vel });
    },
    say,
    stampAccent(step, pitches) {
      const g = geo(), x = KW + step * g.pps - g.sx;
      if (x < KW) return;
      for (const key of pitches) editMark(wrap, x, (127 - key) * g.rowH - g.sy + 1, 2, Math.max(1, g.rowH - 2));
    },
    setMarq, setZoomBox: setZbox, setStampGhost, stampGhost: () => stampGhost(), setHoverChord, setHoverKey,
    propsOpen: () => !!propsFor(), closeProps: () => setPropsFor(null), openProps: idx => setPropsFor(idx),
    stamp: () => ({ type: stampType(), inv: stampInv() }),
    keyScale: () => pk(),
    scaleLock: () => scaleLock(),
    switchChannel: id => { selectChannel(id); say(t('b.pr.switched', { name: channels().find(c => c.id === id)?.name ?? '' })); },
    zoomTo: (s0, s1, r0, r1) => {
      applyH(fitRange(Math.max(0, s0), Math.max(0, s1), hLimits()));
      setV(fitRange(clamp(r0, 0, 128), clamp(r1, 0, 128), vLimits()));
    },
    pushView, popView: () => viewBack.pop(), applyView: v => { if (v.sx !== view().sx || v.zoom !== view().zoom) userScrolled(); setViewS(v); },
    dbl: key => dblCheck(key),
    pan: e => (e ? pan(e) : false),
    setDragging: on => { dragging = on; },
    setDragCursor: dragCursor,
    beginDrag: (o, move, up) => (o.frame ? trackFrame : track)(ev => move({ ...modsOf(ev), p: pos(ev), raw: ev }), ev => up({ ...modsOf(ev), p: pos(ev), raw: ev }), o.cursor, notePointer ?? undefined),
    bindMods: cb => {
      const h = (ke: KeyboardEvent) => cb(modsOf(ke));
      window.addEventListener('keydown', h, true); window.addEventListener('keyup', h, true);
      return () => { window.removeEventListener('keydown', h, true); window.removeEventListener('keyup', h, true); };
    },
    autoScroll: (replay, axes) => {
      const es = edgeScroller(gridRect, scrollBy, ev => replay({ ...modsOf(ev), p: pos(ev), raw: ev }), axes);
      return { move: m => { if (m.raw) es.move(m.raw); }, stop: () => es.stop() };
    },
  };
  const ptrOf = (e: PointerEvent): RollPtr => ({ button: e.button as 0 | 1 | 2, ...modsOf(e), p: pos(e), raw: e });
  /** Hover: the tool's cursor and its previews (roll/grid.ts), nothing while a drag is open.
   * The cursor is only written when it changes: WebKitGTK can swallow the next click when the
   * cursor style churns on every mousemove (the "dead first stamp click" report). */
  const onMove = (e: PointerEvent) => {
    const p = pos(e);
    ptr = { x: p.x, y: p.y };
    if (scoreMode()) { if (cv.style.cursor !== editionCursorStyle('default')) cv.style.cursor = editionCursorStyle('default'); return; } // no tool previews on the score
    if (e.buttons) return;
    const cur = rollMove(ctx, { ...modsOf(e), p });
    if (cv.style.cursor !== editionCursorStyle(cur)) cv.style.cursor = editionCursorStyle(cur);
  };
  let velAcc = 0;
  /** Alt+wheel on note `i`: its velocity (the selection's when it is selected), 5 % a notch, 1 % with Ctrl; one undo step per wheel burst. */
  const velWheel = (e: WheelEvent, i: number) => {
    const r = wheelNotches(velAcc, e.deltaY || e.deltaX, e.deltaMode === 1); velAcc = r.acc;
    if (!r.n) return;
    const idx = sel().has(i) ? [...sel()].filter(k => notesRaw()[k]?.ch === ch().id) : [i];
    const notes = nudgeVelocity(notesRaw(), idx, r.n * (e.ctrlKey || e.metaKey ? 0.01 : 0.05));
    wheelEdit('rollVel', t('b.pr.gestVel'), [putNotes(pt(), notes)]);
    const vs = idx.map(k => Math.round(velOf(notes[k]) * 100)), lo = Math.min(...vs), hi = Math.max(...vs);
    say(t('b.pr.velX', { x: notesText(idx.length), v: (lo === hi ? lo : lo + '–' + hi) + ' %' }));
  };
  const wheel = (e: WheelEvent) => {
    e.preventDefault();
    const d = e.deltaY || e.deltaX, h = size().h;
    if (e.altKey && !scoreMode()) {
      // over a note: velocity (Ctrl+Alt = fine); elsewhere Alt+wheel stays the key height
      const p = pos(e), i = p.x >= KW ? hitNote(p.step, p.key) : -1;
      if (i >= 0) return velWheel(e, i);
    }
    if (e.ctrlKey || e.metaKey) {
      userScrolled(); // a zoom moves the view as much as a scroll would
      const p = pos(e), z = clamp(view().zoom * Math.pow(1.0015, -d), zMin(), Z_MAX);
      const pps = basePps() * z;
      setViewS(v => ({ ...v, zoom: z, sx: clamp(p.step * pps - (p.x - geo().kw), 0, maxSxAt(pps)) }));
    } else if (e.altKey && !scoreMode()) {
      const r0 = geo().rowH, rowH = clamp(r0 * Math.pow(1.0015, -d), rowMin(), ROW_MAX);
      setViewS(v => { const k = 127 - (v.sy + h / 2) / r0; return { ...v, rowH, sy: clamp((127 - k) * rowH - h / 2, 0, maxSyAt(rowH)) }; });
    } else if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY) || scoreMode()) {
      // the score has no vertical axis: every plain wheel scrolls time
      userScrolled();
      setViewS(v => ({ ...v, sx: clamp(v.sx + d, 0, maxSx()) }));
    } else { const rh = geo().rowH; setViewS(v => ({ ...v, sy: clamp(v.sy + d * 0.7, 0, maxSyAt(rh)) })); }
  };
  // ---- the Score surface: a click selects the note under the notehead (the roll's own
  // selection, so the tools and the velocity lane pick it up on the way back). The notation is
  // a read: draw, drag and marquee stay on the Piano Roll until the score grows editing too.
  const scoreDown = (e: PointerEvent) => {
    if (e.button === 1) return void pan(e);
    if (e.button !== 0) return;
    e.preventDefault();
    const sp = scoreData();
    if (!sp || scorePending()) return;
    const r = cv.getBoundingClientRect();
    const hit = scoreHit(geo(), scorePlane(size().h, sp.layout, sp.score), sp.score, e.clientX - r.left, e.clientY - r.top);
    const add = e.shiftKey || e.ctrlKey || e.metaKey;
    // the drawn onset is the notation's quantized one: match it against the stored notes with
    // the quantization slack, not the roll's exact-hit epsilon
    if (!hit) {
      if (!add) setSel(new Set<number>());
      return;
    }
    // the drawn onset is the notation's quantized one: match it against the stored notes with
    // the quantization slack, not the roll's exact-hit epsilon
    // the head carries the step its note started at (strum grouping moves drawn onsets):
    // selection matches through it, falling back to the drawn onset where it is absent
    const i = scoreNoteAt(notesRaw(), ch().id, rawOf(ch()), hit.midi, hit.onset, loop16Of(pt(), ch().id), hit.src);
    if (i < 0) {
      // an unquantized straggler whose head is gone: a plain click clears, a modified one keeps
      if (!add) setSel(new Set<number>());
      return;
    }
    const next = new Set(add ? sel() : [] as number[]);
    if (add && next.has(i)) next.delete(i); else next.add(i);
    setSel(next);
    audition(ch().id, hit.midi, 1);
  };
  // a note's own pan is played by sampler and StinStudio Instruments channels; a synth or plugin channel has the lane on velocity only
  const panPlays = () => ch().kind !== 'plugin';
  /** Slide notes bend the built-in instruments; a plugin is never told (as in FL). */
  const slidePlays = () => ch().kind !== 'plugin';
  const toggleSlide = () => {
    if (!slidePlays()) return say(t('b.pr.slideNoPlugin'));
    const on = !slideMode(); setSlideMode(on);
    say(t(on ? 'b.pr.slideOn' : 'b.pr.slideOff'));
  };
  // fine pitch plays on every built-in instrument; a VST3 plugin is sent it as the note's tuning and may or may not follow
  const lane = (): RollLaneMode | 'cc' => { const m = laneMode(); return m === 'pan' && !panPlays() ? 'vel' : m; };
  // ---- controller lanes (FL's event editor CC lanes): the pattern's recorded or drawn moves of one CC of this channel
  /** The names the channel's instrument gives its CCs (a Chop map's `label_ccN`). */
  const ccNames = createMemo(() => ccLabels(rawOf(ch())));
  const ccPoints = () => { patternDataVersion(); return laneOf(rawOf(pt()), ch().id, laneCc())?.points ?? []; };
  const ccLaneName = () => ccName(laneCc(), ccNames());
  const pickCc = (cc: number) => batch(() => { setLaneCc(cc); setLaneMode('cc'); setCcHot(-1); });
  /** The lane picker: the channel's lanes, the instrument's named CCs and the common ones, every other CC, deleting the shown lane. */
  const ccMenu = (el: HTMLElement) => {
    const r = el.getBoundingClientRect(), id = ch().id, names = ccNames(), have = lanesOf(rawOf(pt()), id);
    const item = (cc: number) => ({ t: 'item' as const, label: ccName(cc, names), checked: lane() === 'cc' && laneCc() === cc, title: have.includes(cc) ? t('c.cc.has') : undefined, act: () => pickCc(cc) });
    const others = [];
    for (let a = 0; a < 120; a += 16) {
      const ccs = Array.from({ length: 16 }, (_, k) => a + k).filter(ccLaneOk);
      others.push({ t: 'sub' as const, label: t('c.cc.range', { a, b: Math.min(119, a + 15) }), items: ccs.map(item) });
    }
    const shown = lane() === 'cc' && have.includes(laneCc());
    openMenu(r.right + 4, r.top, [
      { t: 'title', label: t('c.cc.menu'), detail: ch().name },
      ...ccChoices(have, names).map(item),
      { t: 'sub', label: t('c.cc.other'), items: others },
      ...(shown ? [{ t: 'sep' as const }, { t: 'item' as const, label: t('c.cc.delete', { name: ccLaneName() }), danger: true,
        act: () => commit([putLane(pt(), id, laneCc(), [])], t('c.cc.deleteGest')) }] : []),
    ], 360);
  };
  const ccGeo = (r: DOMRect) => ({ top: 7, bh: r.height - 12 });
  const ccAt = (ev: PointerEvent, r: DOMRect) => {
    const G = geo(), { top, bh } = ccGeo(r);
    return { t: Math.max(0, (ev.clientX - r.left - KW + G.sx) / G.pps / 4), v: clamp(1 - (ev.clientY - r.top - top) / bh, 0, 1) };
  };
  /** The point under the pointer: within LANE_REACH px in time and 12 px in height. */
  const ccHit = (points: { t: number; v: number }[], q: { t: number; v: number }, r: DOMRect) => {
    const i = pointNear(points, q.t, LANE_REACH / geo().pps / 4);
    return i >= 0 && Math.abs(points[i].v - q.v) * ccGeo(r).bh <= 12 ? i : -1;
  };
  /** A press in the controller lane: on a point, drag it (time and value); elsewhere, draw freehand (snapped to the grid,
   *  Alt for none); the right button erases the points it passes. One undo step per stroke. */
  const ccLaneDown = (e: PointerEvent) => {
    e.preventDefault();
    const r = laneCv.getBoundingClientRect(), id = ch().id, cc = laneCc(), name = ccLaneName();
    const orig = ccPoints(), p0 = ccAt(e, r), hit = ccHit(orig, p0, r);
    const snapOf = (ev: PointerEvent) => (ev.altKey ? 0 : snapNow() / 4);
    const g = new Gesture(t('c.cc.gest', { name }));
    let pts = orig, prev = p0;
    const apply = (ev: PointerEvent) => {
      const q = ccAt(ev, r), snap = snapOf(ev);
      if (e.button === 2) {
        const reach = LANE_GRAB / geo().pps / 4;
        pts = erasePoints(pts, Math.min(prev.t, q.t) - reach, Math.max(prev.t, q.t) + reach);
        say(ch().name + ' · ' + name + ' · ' + t('c.cc.erase'));
      } else if (hit >= 0) {
        pts = movePoint(orig, hit, snap > 0 ? Math.round(q.t / snap) * snap : q.t, q.v);
        say(ch().name + ' · ' + name + ' ' + ccText(q.v));
      } else {
        pts = strokeLane(pts, prev, q, snap);
        say(ch().name + ' · ' + name + ' ' + ccText(q.v));
      }
      prev = q;
      g.update([putLane(pt(), id, cc, pts)]);
    };
    apply(e);
    track(apply, () => g.end(), e.button === 2 ? 'crosshair' : hit >= 0 ? 'grabbing' : 'crosshair');
  };
  const ccLaneHover = (e: PointerEvent) => {
    const r = laneCv.getBoundingClientRect(), q = ccAt(e, r), pts = ccPoints(), i = ccHit(pts, q, r);
    setCcHot(i);
    const v = i >= 0 ? pts[i].v : laneValueAt(pts, q.t);
    say(ch().name + ' · ' + ccLaneName() + (v == null ? ' — ' + t('c.cc.draw') : ' ' + ccText(v)));
  };
  const laneValue = (mode: RollLaneMode, v: number, fineUnit = 10) => (mode === 'pan' ? panText(Math.abs(v * 2 - 1) < 0.05 ? 0 : v * 2 - 1)
    : mode === 'fine' ? fineText(Math.abs(v - 0.5) < 0.015 ? 0 : Math.round((v * 2 - 1) * 1200 / fineUnit) * fineUnit) : Math.round(v * 100) + '%');
  const laneDown = (e: PointerEvent) => {
    if (pan(e, false)) { dragging = true; return; } // middle-drag: scroll time, as on the grid
    if (e.button !== 0 && e.button !== 2) return;
    if (lane() === 'cc') return ccLaneDown(e);
    e.preventDefault();
    const r = laneCv.getBoundingClientRect();
    const at = (ev: PointerEvent) => { const G = geo(); return { step: (ev.clientX - r.left - KW + G.sx) / G.pps, v: clamp(1 - (ev.clientY - r.top - 6) / (r.height - 9), 0, 1) }; };
    const mode = lane() as RollLaneMode, name = mode === 'pan' ? 'pan' : mode === 'fine' ? t('b.pr.laneFineName') : 'velocity';
    const g = new Gesture(mode === 'pan' ? 'Pan' : mode === 'fine' ? t('b.pr.laneFineGest') : 'Velocity');
    // FL: the left button draws freehand (every note the stroke passes, also on a fast drag), the right
    // one a straight ramp from where it went down. With a selection, only the selected notes.
    const ramp = e.button === 2, orig = notesRaw(), p0 = at(e), x0 = e.clientX;
    // A press on a stem holds that one note: dragging up and down changes it alone, however close
    // its neighbours are (a strummed chord's stems sit a few px apart). Moving sideways lets go and draws.
    let held = ramp ? NaN : laneStemAt(orig, ch().id, sel(), p0.step, LANE_REACH / geo().pps);
    let notes = orig, prev = p0;
    const apply = (ev: PointerEvent) => {
      const q = at(ev), tol = LANE_GRAB / geo().pps, unit = ev.ctrlKey || ev.metaKey ? 1 : 10;
      if (!Number.isNaN(held) && Math.abs(ev.clientX - x0) > LANE_HOLD) { prev = { step: held, v: prev.v }; held = NaN; }
      const [a, b, tl] = Number.isNaN(held) ? [ramp ? p0 : prev, q, tol] : [{ step: held, v: q.v }, { step: held, v: q.v }, 0];
      const from = ramp ? orig : notes, id = ch().id;
      notes = mode === 'pan' ? panLine(from, id, sel(), a, b, tl) : mode === 'fine' ? fineLine(from, id, sel(), a, b, tl, unit) : velocityLine(from, id, sel(), a, b, tl);
      prev = q;
      g.update([putNotes(pt(), notes)]);
      say(ch().name + ' · ' + name + ' ' + (ramp ? laneValue(mode, p0.v, unit) + ' → ' : '') + laneValue(mode, q.v, unit));
    };
    apply(e);
    track(apply, () => g.end(), ramp ? 'crosshair' : 'ns-resize');
  };
  const laneHover = (e: PointerEvent) => {
    if (e.buttons) return;
    if (lane() === 'cc') return ccLaneHover(e);
    const r = laneCv.getBoundingClientRect(), G = geo(), step = (e.clientX - r.left - KW + G.sx) / G.pps;
    // what a press here would take: the nearest stem, and every note that starts with it
    const stem = laneStemAt(notesRaw(), ch().id, sel(), step, LANE_REACH / G.pps);
    if (Number.isNaN(stem)) return;
    const at = chanNotes().filter(x => !x.n.slide && x.n.step === stem && (!sel().size || sel().has(x.i))).sort((a, b) => keyOf(b.n, ch()) - keyOf(a.n, ch()));
    const mode = lane() as RollLaneMode, val = (n: Note) => (mode === 'pan' ? panText(n.pan ?? 0) : mode === 'fine' ? fineText(fineOf(n)) : Math.round(velOf(n) * 100) + '%');
    say(at.slice(0, 6).map(x => noteName(keyOf(x.n, ch())) + ' ' + val(x.n)).join(' · ') + (at.length > 6 ? ' …' : '')
      + (at.length > 1 ? ' — ' + t(sel().size ? 'b.pr.laneSelOnly' : 'b.pr.laneAll') : ''));
  };
  // ---- FL's stretch handle: with notes selected, a double arrow floats in the grid just right of the
  // selection, level with its middle; dragging it scales the selected notes in time (starts and
  // lengths) around the selection's start.
  const stretchSpan = createMemo(() => {
    roll(); const sl = sel(), ns = notesRaw(), sp = sl.size ? notesSpan(ns, sl) : null;
    if (!sp) return null;
    let lo = 127, hi = 0;
    for (const i of sl) { const n = ns[i]; if (n) { const k = keyOf(n, ch()); lo = Math.min(lo, k); hi = Math.max(hi, k); } }
    return { ...sp, lo, hi };
  }, { equals: (a, b) => a?.from === b?.from && a?.to === b?.to && a?.lo === b?.lo && a?.hi === b?.hi });
  /** Where the handle's centre sits in the grid area (px), or null when the selection's end is out of view. Vertically it stays inside the view. */
  const stretchAt = () => {
    const sp = stretchSpan(); if (!sp || drawnSel()) return null;
    const G = geo(), x = rollX(G, sp.to) + STRETCH_GAP;
    if (x < KW + 8 || x > size().w - 8) return null;
    const y = (rollY(G, sp.hi) + rollY(G, sp.lo) + G.rowH) / 2;
    return { x, y: clamp(y, 12, Math.max(12, size().h - 12)) };
  };
  const stretchDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const idx = [...sel()], orig = notesRaw(), span = notesSpan(orig, idx); if (!span) return;
    if (propsFor()) setPropsFor(null);
    const stepAt = (ev: PointerEvent) => { const G = geo(); return (ev.clientX - rulerCv.getBoundingClientRect().left + G.sx) / G.pps; };
    const off = stepAt(e) - span.to, g = new Gesture(t('b.pr.stretchGest'));
    dragging = true;
    track(ev => {
      // the new end lands on the grid; Alt = anywhere (FL)
      const unit = ev.altKey ? 0 : snapNow();
      let to = stepAt(ev) - off;
      if (unit) to = Math.max(Math.floor(span.from / unit + 1e-6) * unit + unit, Math.round(to / unit) * unit);
      const res = stretchNotes(orig, idx, to);
      g.update([putNotes(pt(), res.notes)]);
      say(t('b.pr.stretchSay', { pct: Math.round(res.factor * 100), len: fmtLen((span.to - span.from) * res.factor) }));
    }, () => { dragging = false; g.end(); }, 'ew-resize');
  };
  // ---- "Vocal reference": the melody (the selection, else the channel's notes) becomes the target of a vocal sung over it
  const vocals = createMemo(() => { arrVersion(); return vocalsUnder(rawOf(S.project), patId()); }, { equals: (a, b) => a.length === b.length && a.every((v, i) => v === b[i]) });
  const vocalName = (id: number) => { const c = S.project.clips.find(x => x.id === id)!; return (S.project.sources.find(x => x.id === c.ref)?.name ?? '?') + ' · ' + (S.project.tracks[c.track]?.name ?? '') + ' · ' + fmtPos(c.start, compiledSig(S.project.sigPoints)); };
  const toVocal = (clipId: number) => {
    const c = S.project.clips.find(x => x.id === clipId); if (!c) return;
    const idx = [...sel()].filter(i => notesRaw()[i]?.ch === ch().id);
    const span = idx.length ? selectionSpan(S.project, c, ch().id, pt().id, idx) : null;
    if (idx.length && !span) { say(t('b.pr.vocalNoSel')); return; }
    openPitchEditor(clipId, { channel: ch().id, span });
    say(t('b.pr.vocalOpened', { x: idx.length ? notesText(idx.length) : ch().name, name: vocalName(clipId) }));
  };
  const vocalRef = (e: MouseEvent) => {
    const vs = vocals();
    if (vs.length === 1) return toVocal(vs[0].id);
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openMenu(r.left, r.bottom + 4, vs.map(v => ({ t: 'item' as const, label: vocalName(v.id), act: () => toVocal(v.id) })));
  };
  const moveSelToPattern = () => { const idx = [...sel()]; setSel(new Set<number>()); moveNotesToNewPattern(pt(), idx); };
  /** Ctrl+V: the note clipboard into the channel. */
  const pasteNotes = () => {
    const clip = noteClip.notes; if (!clip.length) return;
    const a = noteClip.from ?? Math.min(...clip.map(n => n.step)), b = Math.max(...clip.map(n => n.step + n.len));
    // FL: copied notes keep their time, so a bar copied to another pattern or channel lands on the same
    // bar (out of view: on the first bar shown) and arrives selected, to drag. Notes handed over by the
    // pitch editor (`at` set) still start where it says and chain on.
    let at = noteClip.at ?? pasteStart(a, hRange().pos, hRange().len);
    // a paste exactly onto the notes it copied (Ctrl+C, Ctrl+V in place) would stack invisible doubles:
    // it goes a whole bar on past the block instead, like FL's paste after its source
    // the channel's notes by place, so each candidate bar costs O(copied), not O(copied × notes)
    const key = (step: number, n: Note) => `${Math.round(step * 1e6)}|${Math.round(n.len * 1e6)}|${n.p ?? null}`;
    const cid = ch().id, here = new Set(notesRaw().filter(o => o.ch === cid).map(o => key(o.step, o)));
    const lands = (from: number) => clip.every(n => here.has(key(n.step - a + from, n)));
    for (let guard = 0; guard < 64 && lands(at); guard++) at += Math.max(1, Math.ceil((b - a) / 16 - 1e-9)) * 16;
    const copies = clip.map(n => ({ ...n, ch: ch().id, step: n.step - a + at }));
    const base = notesRaw().length;
    commitNotes([...notesRaw(), ...copies], t('b.pe.pasteNotes')); setSel(new Set(copies.map((_, j) => base + j)));
    // the next paste chains on: right after the block, or a whole bar on when the block keeps its place in the bar
    if (noteClip.at != null) noteClip.at = at + (noteClip.from != null ? Math.max(1, Math.ceil((b - a) / 16 - 1e-9)) * 16 : b - a);
    say(t('b.pe.pastedX', { x: notesText(copies.length) }));
  };
  const onKey = (e: KeyboardEvent) => {
    // an open dialog owns the keyboard (the harmonize dialog lives in this window): its keys
    // must never edit the notes behind it — Escape/Tab stay with the modal helper
    if ((e.target as Element | null)?.closest?.('.harm-dlg') != null) return;
    const tg = (e.target as HTMLElement).tagName;
    if (tg === 'INPUT' || tg === 'SELECT' || typingIn(e.target as HTMLElement)) return;
    const k = e.key.toLowerCase(), m = e.ctrlKey || e.metaKey;
    const tl = TOOLS.find(x => x.key === k);
    const stop = () => { e.preventDefault(); e.stopPropagation(); };
    const primaryOnly = m && !e.shiftKey && !e.altKey;
    // Unassigned modified edit keys must not fall through to Playlist paste/delete.
    if ((m && e.altKey && ['v', 'x', 'c', 'a', 'b', 'd'].includes(k)) ||
        ((m || e.altKey || e.shiftKey) && (e.key === 'Delete' || e.key === 'Backspace'))) { stop(); return; }
    // The Score view reads: its keys navigate and select, and every other roll key edits
    // notes, so it is swallowed here — inert, and unable to fall through to the Playlist.
    // Transport, save, undo, redo and a focused control's activation (Enter) stay global.
    if (scoreMode() && !scoreKeyAllowed(e)) { stop(); return; }
    if (tl && !m && !e.altKey && !e.shiftKey) { stop(); setRollTool(tl.id); say(t('b.pe.rollTool', { tool: t(tl.label) })); return; }
    if (k === 's' && !m && !e.altKey && !e.shiftKey) { stop(); toggleSlide(); return; }
    if (primaryOnly && k === 'a') { stop(); setSel(new Set(chanNotes().map(x => x.i))); say(t('b.pe.selected', { x: notesText(chanNotes().length) })); return; }
    // Shift+I: invert the selection within the channel
    if (e.shiftKey && !m && !e.altKey && e.code === 'KeyI') {
      stop();
      const s = invertSelection(chanNotes().map(x => x.i), sel());
      setSel(s); say(s.size ? t('b.pr.inverted', { x: notesText(s.size) }) : t('b.pe.noSel'));
      return;
    }
    if (e.shiftKey && !m && !e.altKey && e.code === 'Digit0') {
      stop();
      const beat = patPlayhead(pt());
      const sx = clamp((beat >= 0 ? beat : rulerStart() ?? 0) * 4 * geo().pps - gridW() / 2, 0, maxSx());
      setViewS(v => ({ ...v, sx }));
      return;
    }
    // zoom: Page Up / Down in / out around the pointer; Shift+1/2/3 = 1/4/16 bars, Shift+4 = the whole pattern
    if (!m && !e.altKey && !e.shiftKey && (e.key === 'PageUp' || e.key === 'PageDown')) { stop(); zoomTimeTo(hRange().len * (e.key === 'PageUp' ? 0.8 : 1.25)); return; }
    if (e.shiftKey && !m && !e.altKey && /^Digit[1-4]$/.test(e.code)) {
      stop();
      const n = +e.code.slice(5);
      if (n < 4) return zoomTimeTo([16, 64, 256][n - 1]);
      fitView();
      return;
    }
    const s = [...sel()].filter(i => notesRaw()[i]?.ch === ch().id);
    /** FL: with nothing selected an edit key takes every note of the channel. */
    const orAll = () => (s.length ? s : chanNotes().map(x => x.i));
    if (m && e.shiftKey && !e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      stop();
      const indices = orAll();
      if (!indices.length) return;
      const delta = (e.key === 'ArrowLeft' ? -1 : 1) * (snapNow() || 1 / 32);
      commitNotes(rotateRollNotes(notesRaw(), indices, patBar() * 4, delta), t('b.pr.rotateNotes'));
      return;
    }
    // Ctrl+Q quantize / Ctrl+L legato: the selection, or every note of the channel
    if (m && !e.shiftKey && !e.altKey && (k === 'q' || k === 'l')) {
      stop();
      const idx = s.length ? s : chanNotes().map(x => x.i);
      if (!idx.length) return;
      if (k === 'q') {
        const unit = snapNow() || 1; // Explicit quantize still uses sixteenths with Snap off.
        if (s.length) {
          // selected notes alone: they move, as in FL Studio and Ableton
          const grid = gridName(unit), r = quantizeStarts(notesRaw(), idx, unit);
          if (!r.moved) return say(t('b.pr.onGrid', { grid }));
          commitNotes(r.notes, t('b.pr.quantize'));
          return say(t('b.pr.snapped', { x: notesText(r.moved), grid }));
        }
        // nothing selected: a setting of the channel in this pattern, the notes stay as written
        const q = quantizeOf(pt(), ch().id);
        setQuantize(pt(), ch().id, { grid: Math.min(16, Math.max(0.25, unit)), amount: q?.amount ?? 1, ends: q?.ends });
      } else {
        const r = legato(notesRaw(), idx);
        if (!r.changed) return say(t('b.pr.legatoNone'));
        commitNotes(r.notes, t('b.pr.legato'));
        say(t('b.pr.legatoDone', { x: notesText(r.changed) }));
      }
      return;
    }
    // FL: Ctrl+U quick chop (pieces one snap step long), Ctrl+G glue; Alt+U / Alt+A open the chop / arpeggiator tool
    if (m && !e.shiftKey && !e.altKey && (k === 'u' || k === 'g')) {
      stop();
      if (!chanNotes().length) return;
      const grid = rollSnapName(snapNow()) ?? '1/16';
      const verb: TransformVerb = k === 'u' ? { kind: 'chop', len: Math.max(0.25, snapNow() || 1) } : { kind: 'glue' };
      const before = chanNotes().length;
      commit([{ op: 'transformNotes', pattern: pt().id, verb, select: s.length ? { kind: 'indices', indices: [...s].sort((a, b) => a - b) } : { kind: 'range', from: 0, to: 1e9, ch: ch().id } }],
        t(k === 'u' ? 'b.pr.tool.chop' : 'b.pr.tool.glue'));
      // the edit applies locally at once (the engine confirms it), so the count is already the new one
      const after = chanNotes().length;
      say(k === 'u' ? (after > before ? t('b.pr.chopped', { grid, x: notesText(after) }) : t('b.pr.chopNone', { grid }))
        : (after < before ? t('b.pr.glued', { x: notesText(before - after) }) : t('b.pr.glueNone')));
      setSel(new Set<number>());
      return;
    }
    if (e.altKey && !m && !e.shiftKey && (k === 'u' || k === 'a' || k === 'o')) {
      stop();
      const id: ToolId = k === 'u' ? 'chop' : k === 'o' ? 'lfo' : 'arp';
      setToolId(id); setVals(TOOL_META[id].fields.map(f => (id === 'chop' && f.kind === 'num' ? Math.max(0.25, snapNow() || 1) : f.def)));
      setToolsOpen(true);
      return;
    }
    // Alt+H: harmonize the melody (Tools → Harmonize…)
    if (e.altKey && !m && !e.shiftKey && k === 'h') {
      stop();
      openHarmonize();
      return;
    }
    // FL: Alt+M mutes the selection (every note of the channel when none is selected; all of
    // them muted already: unmutes them, as Alt+M does to clips), Alt+Shift+M unmutes it
    if (e.altKey && !m && e.code === 'KeyM') {
      stop();
      const idx = orAll(); if (!idx.length) return;
      const r = muteNotes(notesRaw(), idx, e.shiftKey ? false : undefined);
      if (r.changed) commitNotes(r.notes, t('b.pe.gestMuteNotes'));
      say(t(r.on ? 'b.pe.mutedX' : 'b.pe.unmutedX', { x: notesText(r.changed) }));
      return;
    }
    // Ctrl+Shift+X: cut the selection out to a new pattern, in place (the playlist keeps it)
    if (m && e.shiftKey && !e.altKey && k === 'x') { stop(); if (s.length) moveSelToPattern(); else say(t('b.pe.noSel')); return; }
    if (primaryOnly && (k === 'c' || k === 'x')) {
      // copy takes every note when nothing is selected (FL); cut only ever removes a selection
      stop(); const w = k === 'x' ? s : orAll(); if (!w.length) { if (k === 'x') say(t('b.pe.noSel')); return; }
      setNoteClip(w.map(i => notesRaw()[i]));
      if (k === 'x') { const del = new Set(w); commitNotes(notesRaw().filter((_, i) => !del.has(i)), t('b.pe.cutNotes')); setSel(new Set<number>()); }
      say(t(k === 'x' ? 'b.pe.cutX' : 'b.pe.copiedX', { x: notesText(w.length) }));
      return;
    }
    if (primaryOnly && k === 'v') {
      stop(); whenLooked(pasteNotes);
      return;
    }
    // FL: Ctrl+D deselects (Ctrl+B duplicates)
    if (primaryOnly && k === 'd') { stop(); setSel(new Set<number>()); return; }
    if (primaryOnly && k === 'b') {
      stop(); const w = orAll(); if (!w.length) return;
      const r = duplicateRight(notesRaw(), w);
      commitNotes(r.notes, t('b.pe.dupNotes')); setSel(new Set(r.idx));
      say(t('b.pe.dupX', { x: notesText(w.length) }));
      return;
    }
    // FL: Shift+↑↓ a semitone, Ctrl+↑↓ an octave, Shift+←→ one grid step; the selection, else every note.
    // A bare arrow moves nothing: every drawn note is left selected, so a stray ↑ used to transpose it.
    if ((e.key === 'ArrowUp' || e.key === 'ArrowDown') && e.shiftKey !== m && !e.altKey) {
      stop(); const w = orAll(); if (!w.length) return;
      const d = (e.key === 'ArrowUp' ? 1 : -1) * (m ? 12 : 1);
      // an octave keeps every note's place in the scale; a single step is one of the scale's under Scale lock
      const lock = m ? null : scaleLock();
      const notes = lock ? stepNotes(notesRaw(), w, d, ch(), lock) : transpose(notesRaw(), w, d, ch());
      commitNotes(notes, t(m ? 'b.pe.octave' : lock ? 'b.pr.scaleStep' : 'b.pe.transpose'));
      const lead = notes[w[w.length - 1]]; audition(ch().id, keyOf(lead, ch()), lead.v ?? 1);
      return;
    }
    if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && e.shiftKey && !m && !e.altKey) {
      stop(); const w = orAll(); if (!w.length) return;
      commitNotes(nudgeNotes(notesRaw(), w, (e.key === 'ArrowLeft' ? -1 : 1) * (snapNow() || 1 / 32)), t('b.pe.gestMove'));
      return;
    }
    // Delete only ever removes a selection: F7 then Delete, meant for a clip in the Playlist, must not empty the channel
    if (e.key === 'Delete' || e.key === 'Backspace') {
      stop(); const w = s; if (!w.length) { say(t('b.pe.noSel')); return; }
      const del = new Set(w);
      commitNotes(notesRaw().filter((_, i) => !del.has(i)), t('b.pe.gestDelNotes')); setSel(new Set<number>());
      say(t('b.pe.deleted', { x: notesText(w.length) }));
      return;
    }
    if (e.key === 'Escape' && sel().size) { stop(); setSel(new Set<number>()); }
  };
  /** The note properties popover, under the clicked note (above it near the bottom). */
  function PropsPop(pp: { idx: number[] }) {
    let box!: HTMLDivElement, first!: HTMLInputElement;
    // FL's note properties: knobs act at once (one undo step per turn), Reset puts back what the notes
    // were when the box opened, Accept (Enter) applies the typed fields and closes, Esc closes as it was
    const orig = notesRaw().slice();
    const init = readProps(notesRaw(), pp.idx, rawOf(ch()));
    const shown = { start: fmtStart(init.start), len: init.len == null ? '' : fmtLen(init.len), key: noteName(init.key), lyric: init.lyric ?? '' };
    const [err, setErr] = createSignal('');
    const picked = () => pp.idx.map(i => notesRaw()[i]).filter(Boolean);
    /** The double-clicked note: the knobs show its values and set every picked note to them (FL). */
    const lead = () => notesRaw()[pp.idx[pp.idx.length - 1]] ?? orig[pp.idx[pp.idx.length - 1]];
    const slides = () => picked().filter(n => n.slide).length;
    const allSlide = () => slides() === picked().length;
    // a slide note makes no sound of its own: it has no level or pan
    const levels = () => !allSlide(), pans = () => panPlays() && !allSlide();
    const differ = (f: (n: Note) => number) => new Set(picked().filter(n => !n.slide).map(f)).size > 1;
    let g: Gesture | null = null;
    const setAll = (f: (n: Note) => Note, label: string) => {
      const ids = new Set(pp.idx);
      const notes = notesRaw().map((n, i) => (ids.has(i) && !n.slide ? f(n) : n));
      if (g) g.update([putNotes(pt(), notes)]); else commitNotes(notes, label);
    };
    const withVel = (n: Note, v: number): Note => { const { v: _v, ...rest } = n; return v < 0.995 ? { ...rest, v: Math.round(v * 1000) / 1000 } : rest; };
    const withPan = (n: Note, p: number): Note => { const { pan: _p, ...rest } = n; return Math.abs(p) > 0.005 ? { ...rest, pan: Math.round(p * 100) / 100 } : rest; };
    const knob = (k: 'vel' | 'pan') => {
      const isVel = k === 'vel', label = t(isVel ? 'b.pr.pVel' : 'b.pr.pPan');
      const val = () => (isVel ? velOf(lead()) : (lead().pan ?? 0));
      const set = (x: number) => setAll(n => (isVel ? withVel(n, x) : withPan(n, x * 2 - 1)), label);
      return (
        <Knob key={'np' + k} size="md" label={isVel ? 'VEL' : 'PAN'} title={label + (pp.idx.length > 1 ? ' — ' + t('b.pr.propsAll') : '')}
          t={() => (isVel ? val() : (val() + 1) / 2)} zero={isVel ? undefined : () => 0.5}
          text={() => (differ(n => Math.round((isVel ? velOf(n) : (n.pan ?? 0)) * 100)) ? t('b.pr.pMixed') : isVel ? Math.round(val() * 100) + '%' : panText(val()))}
          color={isVel ? undefined : 'var(--pan)'}
          onStart={() => { g = new Gesture(label); }} onChange={set} onEnd={() => { g?.end(); g = null; }}
          onReset={() => set(isVel ? 1 : 0.5)} onWheel={set} />
      );
    };
    const setSlide = (on: boolean) => {
      const ids = new Set(pp.idx);
      // a slide note is held for its length (it sets the glide time): a step trigger becomes a held note
      commitNotes(notesRaw().map((n, i) => {
        if (!ids.has(i)) return n;
        const { slide: _s, ...rest } = n;
        return on ? { ...rest, slide: true, ...(n.trig ? { trig: false } : {}) } : rest;
      }), t(on ? 'b.pr.toSlide' : 'b.pr.toNormal'));
      say(t(on ? 'b.pr.slideSet' : 'b.pr.slideCleared', { x: notesText(pp.idx.length) }));
    };
    // the notes' MIDI channel (engine `Note::mch`, 0..15 shown 1..16): set on every note at once, one undo step
    const chans = () => noteChannels(notesRaw(), pp.idx);
    const setChan = (m: number) => {
      commitNotes(setNoteChannel(notesRaw(), pp.idx, m), t('b.pr.pChanUndo'));
      say(t('b.pr.pChanSet', { x: notesText(pp.idx.length), n: m + 1 }));
    };
    // five field rows: start, length, key, the lyric line and the MIDI channel
    const W = 252, H = 26 + (pp.idx.length > 1 ? 18 : 0) + 72 + 5 * 27 + (pp.idx.some(i => notesRaw()[i]?.trig) ? 27 : 0) + 36 + 18;
    const place = () => {
      const n = lead(), G = geo(), { w, h } = size();
      if (!n) return { left: 0, top: 0 };
      const x = rollX(G, n.step), y = rollY(G, keyOf(n, ch()));
      const below = y + G.rowH + 4;
      return { left: clamp(x, KW + 2, Math.max(KW + 2, w - W - 4)), top: below + H <= h ? below : clamp(y - H - 4, 2, Math.max(2, h - H - 2)) };
    };
    // the window takes the keyboard back (found before the popover leaves the DOM)
    const close = () => { const w = box.closest<HTMLElement>('.win'); setPropsFor(null); w?.focus({ preventScroll: true }); };
    const changed = () => pp.idx.some(i => !projectEq(notesRaw()[i], orig[i]));
    const reset = () => { if (changed()) { commitNotes(orig.slice(), t('b.pr.pReset')); say(t('b.pr.pResetDone')); } setErr(''); };
    const cancel = () => { reset(); close(); };
    const accept = () => {
      const val = (name: string) => (box.querySelector(`[name=${name}]`) as HTMLInputElement | null)?.value.trim() ?? '';
      const ch0: { len?: number; start?: number; key?: number; lyric?: string } = {};
      const bad = (msg: string, name: string) => { setErr(msg); say(msg); (box.querySelector(`[name=${name}]`) as HTMLInputElement).select(); };
      // a field left as shown (or empty when the notes differ) changes nothing
      const s = val('start'), l = val('len'), k = val('key'), lyr = val('lyric');
      if (s && s !== shown.start) { const x = parseStart(s); if (x == null) return bad(t('b.pr.pBadStart'), 'start'); ch0.start = x; }
      if (l && l !== shown.len) { const x = parseLen(l); if (x == null) return bad(t('b.pr.pBadLen'), 'len'); ch0.len = x; }
      if (k && k !== shown.key) { const x = parseKey(k); if (x == null) return bad(t('b.pr.pBadKey'), 'key'); ch0.key = x; }
      if (lyr !== shown.lyric) {
        // the engine refuses a lyric over 64 UTF-8 bytes or with control
        // characters — the whole PutPattern would bounce and take the other
        // property edits with it, so validate here where it can be corrected
        if (new TextEncoder().encode(lyr).length > 64) return bad(t('b.pr.pLyricLong'), 'lyric');
        if (/[\u0000-\u001f\u007f-\u009f]/u.test(lyr)) return bad(t('b.pr.pLyricChars'), 'lyric');
        ch0.lyric = lyr;
      }
      if (Object.keys(ch0).length) {
        const notes = applyProps(notesRaw(), pp.idx, rawOf(ch()), ch0);
        if (!notes) { setErr(t('b.pr.pRange')); say(t('b.pr.pRange')); return; }
        commitNotes(notes, t('b.pr.props'));
        if (ch0.len != null) setLastLen(ch0.len);
      }
      if (Object.keys(ch0).length || changed()) say(t('b.pr.pDone', { x: notesText(pp.idx.length) }));
      close();
    };
    onMount(() => setTimeout(() => { first.focus(); first.select(); }, 0));
    // the texts are looked up inside the JSX: a `t()` in the call's arguments would make the language
    // a dependency of the call, and a language switch would build new inputs, dropping what is typed
    const field = (name: 'start' | 'len' | 'key' | 'lyric', label: TranslationKey, tip: TranslationKey, ref?: (el: HTMLInputElement) => void) => {
      // a plain local: the value is written once, so a placeholder update (an edit, a knob turn, the language) keeps what is typed
      const value = shown[name];
      return (
        <label class="rpf" title={t(tip)}>
          <span>{t(label)}
            <Show when={name !== 'key' && name !== 'lyric'}><small>{t(name === 'start' ? 'b.pr.pStartUnit' : 'b.pr.pLenUnit')}</small></Show>
            <Show when={name === 'lyric' && pp.idx.length > 1}><small>{t('b.pr.pLyricFirst')}</small></Show>
          </span>
          <input ref={ref} name={name} value={value} placeholder={value ? '' : t(name === 'len' && pp.idx.every(i => notesRaw()[i]?.trig) ? 'b.pr.trigger' : 'b.pr.pMixed')} spellcheck="false" autocomplete="off" onInput={() => setErr('')} />
        </label>
      );
    };
    return (
      <div ref={box} class="menu rollprops" style={{ position: 'absolute', left: place().left + 'px', top: place().top + 'px', width: W + 'px' }}
        onPointerDown={e => e.stopPropagation()} onWheel={e => e.stopPropagation()}
        onKeyDown={e => {
          e.stopPropagation(); // typed text never reaches the roll's shortcuts or the playlist
          if (e.key === 'Enter') { e.preventDefault(); accept(); }
          if (e.key === 'Escape') { e.preventDefault(); cancel(); }
        }}>
        <div class="mt rphead">
          <span>{t('b.pr.props')}</span>
          <span class="rpwhat">{pp.idx.length > 1 ? notesText(pp.idx.length) : noteName(keyOf(lead(), ch()))}</span>
          <button class="rpx" type="button" title={t('b.pr.pCancelTip')} onClick={cancel}>×</button>
        </div>
        <Show when={pp.idx.length > 1}><div class="rpnote">{t('b.pr.propsN', { x: notesText(pp.idx.length) })}</div></Show>
        <div class="rpknobs">
          <Show when={pans()}>{knob('pan')}</Show>
          <Show when={levels()}>{knob('vel')}</Show>
          <Show when={!levels()}><span class="rpsilent">{t('b.pr.pSlideSilent')}</span></Show>
          <div style={{ flex: 1 }} />
          <Show when={slidePlays()}>
            <button type="button" class={['rpled', { on: allSlide(), part: slides() > 0 && !allSlide() }]} aria-pressed={allSlide() ? 'true' : 'false'} title={t('b.pr.pSlideTip')}
              onClick={() => setSlide(!allSlide())}><i />{t('b.pr.pSlide')}</button>
          </Show>
        </div>
        {field('start', 'b.pr.pStart', 'b.pr.pStartTip', el => (first = el))}
        {field('len', 'b.pr.pLen', 'b.pr.pLenTip')}
        <Show when={pp.idx.some(i => notesRaw()[i]?.trig)}>
          <button class="smallbtn" type="button" title={t('b.pr.triggerTip')} onClick={() => {
            const ids = new Set(pp.idx);
            commitNotes(notesRaw().map((n, i) => ids.has(i) && n.trig ? { ...n, trig: false } : n), t('b.pr.toHeld'));
            close();
          }}>{t('b.pr.toHeld')}</button>
        </Show>
        {field('key', 'b.pr.pKey', 'b.pr.pKeyTip')}
        {field('lyric', 'b.pr.pLyric', 'b.pr.pLyricTip')}
        <label class="rpf" title={t('b.pr.pChanTip')}>
          <span>{t('b.pr.pChan')}</span>
          <select class="sel" name="mch" value={chans().size === 1 ? String([...chans()][0]) : ''}
            onChange={e => { const v = e.currentTarget.value; if (v !== '') setChan(+v); }}>
            <Show when={chans().size > 1}><option value="">{t('b.pr.pMixed')}</option></Show>
            <For each={MIDI_CHANS}>{m => <option value={String(m)}>{t('b.pr.chShort', { n: m + 1 })}</option>}</For>
          </select>
        </label>
        <div class="rpbtns">
          <button class="smallbtn" type="button" title={t('b.pr.pResetTip')} disabled={!changed()} onClick={reset}>{t('b.pr.pReset')}</button>
          <button class="smallbtn primary" type="button" title={t('b.pr.pAcceptTip')} onClick={accept}>{t('b.pr.pAccept')}</button>
        </div>
        <div class={['rpfoot', { err: !!err() }]}><DemoMessage text={err() || t('b.pr.pFoot')} /></div>
      </div>
    );
  }
  return (
    <PanelFrame name={t('a.mn.roll')} {...patGeom('rollWin')} z={props.z} class="rollwin" minW={560} minH={300} compactH={380} docked={props.docked} dockId="roll" front={rollFront} onKey={onKey} onHeadDbl={toggleRollMax}
      controls={<WinControls dock={paneDock('roll')} max={props.docked ? undefined : { on: U.rollMax, toggle: toggleRollMax }}
        close={{ tip: t(props.docked ? 'b.dk.closeRoll' : 'b.pe.close'), act: closeRoll }} />}
      head={<>
        <span class="tile" style={{ width: '20px', height: '20px', background: skin(ch().color + '2e'), color: skin(ch().color) }}><PanelIcon name="roll" size={16} /></span>
        <span class="wintitle">Piano roll</span>
        <select class="sel chsel" title={t('b.pr.chTitle')} value={String(ch().id)} onChange={e => { selectChannel(+e.currentTarget.value); backToRoll(e.currentTarget); }}>
          <For each={channels()}>{c => <option value={String(c.id)}>{c.name}</option>}</For>
        </select>
        <PatternChip pat={pt()} />
        <button class="patname" title={t('b.pr.midiTip')} aria-haspopup="menu" onClick={e => {
          const r = e.currentTarget.getBoundingClientRect(), p = pt(), c = ch();
          openMenu(r.left, r.bottom + 4, [
            { t: 'item', label: t('b.pr.midiImport', { name: c.name }), title: t('b.pr.midiImportTip'), glyph: G.midiImport, act: () => void midiImport({ into: { pattern: p.id, ch: c.id } }) },
            { t: 'item', label: t('b.pr.midiExport', { name: c.name }), title: t('b.pr.midiExportTip'), glyph: G.midiExport, disabled: !chanNotes().some(x => !x.n.slide && !x.n.muted), act: () => void midiExport(p.id, c.id) },
            { t: 'item', label: t('d.midi.mnExportPat'), glyph: G.midiExport, disabled: !rawOf(p).notes.length, act: () => void midiExport(p.id) },
            { t: 'item', label: t('d.xml.mnImportCh', { name: c.name }), title: t('d.xml.mnImportChTip'), glyph: G.midiImport, act: () => void musicxmlImport({ into: { pattern: p.id, ch: c.id } }) },
            { t: 'item', label: t('d.xml.mnExportPat'), glyph: G.midiExport, disabled: !rawOf(p).notes.length, act: () => void musicxmlExport(p.id) },
          ]);
        }}>
          {t('b.pr.midi')}<svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>
        </button>
      </>}>
      <div class="ptools">
        {/* the draw tools and the slide toggle are roll surfaces: the score hides them rather
            than show dead buttons, and the room they free keeps the toolbar off the overflow
            squeeze at narrow window widths (where a click on the view toggle could land on a
            neighbour) */}
        <Show when={!scoreMode()}>
          <ToolSeg label={t('a.pl.toolsLabel')} value={rollTool()}
            onPick={(id, el) => { setRollTool(id); backToRoll(el); }}
            tools={TOOLS.map(tl => ({ id: tl.id, icon: tl.icon, title: t(tl.label) + ' (' + tl.key.toUpperCase() + ') — ' + t(tl.tip) }))} />
          <div class="seg tools">
            <button class={['slidetog', { on: slideMode() && slidePlays() }]} aria-pressed={slideMode() && slidePlays() ? 'true' : 'false'} disabled={!slidePlays()}
              title={slidePlays() ? t('b.pr.slideTip') : t('b.pr.slideNoPlugin')} onClick={e => { toggleSlide(); backToRoll(e.currentTarget); }}>
              <Icon d={SLIDE_ICON} size={14} />
            </button>
          </div>
          <div class="vsep" />
        </Show>
        <SnapChip value={rollSnap()} auto={autoRollSnap(geo().pps)} unitName={rollSnapName} disabled={scoreMode()}
          options={ROLL_SNAPS} triplets={ROLL_SNAPS_TRIPLET}
          onChange={(v, el) => { setRollSnap(v); backToRoll(el); }} />
        <Show when={!scoreMode()}>
          <button class={['chip', { on: !!quantizeOf(pt(), ch().id) }]} data-quantize aria-haspopup="menu" title={t('b.pr.quantizeTip')}
            onClick={e => { const r = e.currentTarget.getBoundingClientRect(); quantizeMenu(pt(), ch().id, Math.min(16, Math.max(0.25, snapNow() || 1)), r.left, r.bottom + 4); }}>
            {t('b.pr.quantize')}<Show when={quantizeOf(pt(), ch().id)}>{q => <b class="gcval">{gridName(q().grid)}{q().amount < 1 ? ' · ' + Math.round(q().amount * 100) + '%' : ''}</b>}</Show>
          </button>
        </Show>
        <Show when={scoreMode()}>
          {/* which staves the notation spreads over (the engine's split point) */}
          <select class="sel" title={t('b.pr.staffLayoutTip')} value={scoreLayout()}
            onChange={e => { setScoreLayout(e.currentTarget.value as 'grand' | 'treble' | 'bass'); backToRoll(e.currentTarget); }}>
            <option value="grand">{t('b.pr.staffGrand')}</option>
            <option value="treble">{t('b.pr.staffTreble')}</option>
            <option value="bass">{t('b.pr.staffBass')}</option>
          </select>
        </Show>
        {/* Keep local selectors available when the main toolbar is absent or condensed. */}
        <KeyBadge class="toolmenu" onPicked={el => backToRoll(el)} />
        <Show when={!scoreMode()}>
          <div class="seg tools">
            <button class={['slidetog', { on: !!scaleLock() }]} aria-label={t('b.pr.lock')} aria-pressed={scaleLock() ? 'true' : 'false'} disabled={!!lockBlocked()}
              title={lockBlocked() ? t(lockBlocked()!) : t('b.pr.lockTip', { key: keyName(songKey()) })}
              onClick={e => { toggleScaleLock(); backToRoll(e.currentTarget); }}
              onContextMenu={e => {
                e.preventDefault(); e.stopPropagation();
                openMenu(e.clientX, e.clientY, [{ t: 'item', label: t(sel().size ? 'b.pr.intoKeySel' : 'b.pr.intoKeyAll'), disabled: !chanNotes().length, act: intoKey }]);
              }}>
              <Icon d={LOCK_ICON} size={14} />
            </button>
          </div>
        </Show>
        <div style={{ flex: 1 }} />
        <Show when={!scoreMode() && vocals().length > 0 && chanNotes().length > 0}>
          <button class="smallbtn" style={{ 'align-self': 'center' }} title={t('b.pr.vocalTip')} onClick={vocalRef}>♪ {t('b.pr.vocal')}{vocals().length > 1 ? ' …' : ''}</button>
        </Show>
        <Show when={!scoreMode() && sel().size > 0}>
          <button class="smallbtn" style={{ 'align-self': 'center' }} title={t('b.pe.toNewPatTip')} onClick={e => { moveSelToPattern(); backToRoll(e.currentTarget); }}>{t('b.pe.toNewPat')}</button>
        </Show>
        {/* the two lenses of the pattern editor: the roll grid and the engine's notation */}
        <div class="seg tools" role="radiogroup" aria-label={t('b.pr.modeLabel')}>
          <button class={['chip', { on: !scoreMode() }]} aria-pressed={!scoreMode() ? 'true' : 'false'} title={t('b.pr.toRollTip')} aria-label={t('b.pr.toRoll')}
            onClick={e => { setScoreMode(false); backToRoll(e.currentTarget); }}><PanelIcon name="roll" size={16} /></button>
          <button class={['chip', { on: scoreMode() }]} aria-pressed={scoreMode() ? 'true' : 'false'} title={t('b.pr.toScoreTip')} aria-label={t('b.pr.toScore')}
            onClick={e => { setScoreMode(true); backToRoll(e.currentTarget); }}><Icon d={SCORE_ICON} size={14} /></button>
        </div>
        <Show when={!scoreMode()}>
          {/* the Tools menu edits notes — out of the read-only Score view entirely */}
          <div class="toolmenu" ref={toolMenu}>
          <button class={['chip', { on: toolsOpen() }]} aria-expanded={toolsOpen() ? 'true' : 'false'} title={t('b.pr.toolsTip')} onClick={() => setToolsOpen(v => !v)}>
            {t('b.pr.tools')}<svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>
          </button>
          <Show when={toolsOpen()}>
            <div class="toolpop" onKeyDown={e => { if (e.key === 'Escape') { e.stopPropagation(); setToolsOpen(false); } }}>
              <div class="toolgrid" role="radiogroup">
                <For each={Object.keys(TOOL_META) as ToolId[]}>{v => (
                  <button title={t('u.toolPick')} role="radio" aria-checked={toolId() === v ? 'true' : 'false'} class={{ on: toolId() === v }} onClick={() => { setToolId(v); setVals(TOOL_META[v].fields.map(f => f.def)); }}>
                    <Icon d={TOOL_META[v].icon} size={15} sw={1.8} /><span>{t(TOOL_META[v].label)}</span>
                  </button>
                )}</For>
              </div>
              <button class="smallbtn" style={{ width: '100%', 'margin-top': '2px' }} title={t('b.pr.tool.harmonizeTip')}
                onClick={e => { setToolsOpen(false); openHarmonize(); backToRoll(e.currentTarget); }}>
                {t('b.pr.tool.harmonize')}
              </button>
              <For each={TOOL_META[toolId()].fields}>{(f, i) => f.kind === 'num' ? (
                // a number is a slider over its useful range, the value beside its name
                <label class="tpslide" title={t(f.label)}>
                  <span>{shortLabel(t(f.label))}</span><b>{numText(typeof vals()[i()] === 'number' ? (vals()[i()] as number) : f.def, f.step)}</b>
                  <input type="range" min={f.min} max={f.max} step={f.step} value={typeof vals()[i()] === 'number' ? (vals()[i()] as number) : f.def}
                    style={{ '--p': (((typeof vals()[i()] === 'number' ? (vals()[i()] as number) : f.def) - f.min) / (f.max - f.min)) * 100 + '%' }}
                    onInput={e => setField(i(), +e.currentTarget.value)} onDblClick={() => setField(i(), f.def)} />
                </label>
              ) : (
                <label class="tprow"><span>{t(f.label)}</span>{f.kind === 'select' ? (
                  <select title={t('u.toolSetting')} class="sel" value={String(vals()[i()] ?? f.def)} onChange={e => setField(i(), e.currentTarget.value)}>
                    <For each={f.options}>{o => <option value={o.v}>{t(o.l)}</option>}</For>
                  </select>
                ) : (
                  <input title={t('u.toolSetting')} type="checkbox" checked={vals()[i()] !== false} onInput={e => setField(i(), e.currentTarget.checked)} />
                )}</label>
              )}</For>
              <label class="tprow" title={t('b.pr.seedTip')}><span>{t('b.pr.seed')}</span>
                <input class="textin" type="number" step="1" value={toolSeed()} onInput={e => setToolSeed(e.currentTarget.value)} onKeyDown={e => { if (e.key !== 'Escape') e.stopPropagation(); }} />
              </label>
              <button class="smallbtn primary" title={t('b.pr.applyTip')} onClick={e => { applyTool(); backToRoll(e.currentTarget); }}>{t('b.pr.apply')}</button>
            </div>
          </Show>
        </div>
        </Show>
        <Show when={rollTool() === 'stamp'}>
          <label class="plab">{t('b.pr.stamp.type')}
            <span class="row" style={{ gap: '4px' }}>
              <select class="sel" title={t('b.pr.stamp.typeTitle')} value={stampType()} onChange={e => { setStampType(e.currentTarget.value); backToRoll(e.currentTarget); }}>
                <For each={STAMP_TYPES}>{o => <option value={o.v}>{t(o.l)}</option>}</For>
              </select>
              <select class="sel" title={t('b.pr.stamp.invTitle')} value={String(stampInv())} onChange={e => { setStampInv(+e.currentTarget.value); backToRoll(e.currentTarget); }}>
                <For each={STAMP_INVS}>{o => <option value={String(o.v)}>{t(o.l)}</option>}</For>
              </select>
            </span>
          </label>
        </Show>
        <span class="note mono" style={{ 'align-self': 'center', 'font-size': '12px', color: 'var(--fg5)' }}>{sel().size ? t('b.pe.nSel', { n: sel().size }) : notesText(chanNotes().length)}{t('b.pe.newNote', { len: lastLenText() })}</span>
      </div>
      <div class="roll">
      <div class="rollgrid">
        <div class="ovrow" style={{ 'padding-left': KW + 'px' }}>
          <ZoomScrollbar orient="h" class="ov" range={hRange} limits={hLimits} onChange={setH} title={t('b.pr.hbarTip')}
            paint={paintOverview} paintKey={() => [roll(), themeVersion(), pt().len, chansMap()]} />
          <FitViewButton title={t('b.pr.fitViewTip')} onClick={el => { fitView(); backToRoll(el); }} />
        </div>
        <div class="rollruler">
          <div class="corner" style={{ width: KW + 'px' }} />
          <div class="rcv">
            <canvas ref={rulerCv} title={t('b.pr.rulerTip')} onPointerDown={e => { if (propsFor()) setPropsFor(null); rulerDown(ruler, e); }} onContextMenu={e => e.preventDefault()}
              onPointerMove={e => { if (!e.buttons) rulerCv.style.cursor = editionCursorStyle(rulerCursor(ruler, e)); }} />
            <div ref={phRuler} class="pphead" />
          </div>
        </div>
        <div ref={wrap} class="parea">
          <canvas ref={cv} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', 'touch-action': 'none' }}
            onPointerDown={e => {
              if (scoreMode()) { scoreDown(e); return; }
              if (e.button === 0 && e.isPrimary) {
                notePointer = e.pointerId;
                // Keep the release coming to this canvas even when the mouse leaves it.
                cv.setPointerCapture?.(e.pointerId);
              }
              rollDown(ctx, ptrOf(e));
            }} onPointerMove={onMove} onPointerLeave={() => { ptr = null; setStampGhost(null); setHoverChord(''); }} onWheel={wheel} onContextMenu={e => e.preventDefault()} />
          <div ref={phead} class="pphead" />
          <Show when={!scoreMode() && stretchAt()}>{at => (
            <div class="stretchh" style={{ left: at().x + 'px', top: at().y + 'px' }} title={t('b.pr.stretchTip')} onPointerDown={stretchDown} onContextMenu={e => e.preventDefault()}><Icon d={STRETCH_ICON} size={16} sw={2.6} /></div>
          )}</Show>
          <Show when={!scoreMode() && propsFor()} keyed>{idx => <PropsPop idx={idx} />}</Show>
        </div>
        <Show when={!scoreMode()}>
          <ZoomScrollbar orient="v" range={vRange} limits={vLimits} onChange={setV} title={t('b.pr.vbarTip')} />
        </Show>
      </div>
      <div class="lanesplit" title={t('b.pr.laneSplitTip')} style={{ display: laneOn() ? undefined : 'none' }} onPointerDown={laneResize} onContextMenu={e => e.preventDefault()} />
      <div class="lanerow" style={{ height: laneH() + 'px', display: laneOn() ? undefined : 'none' }}>
        <div ref={laneWrap} class="lanecv">
          <canvas ref={laneCv} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', 'touch-action': 'none', cursor: 'ns-resize' }}
            onPointerDown={laneDown} onPointerMove={laneHover} onPointerLeave={() => setCcHot(-1)} onContextMenu={e => e.preventDefault()} />
<LaneSwitch label={t('b.pr.laneTarget')} value={lane()} onPick={(id, el) => { if (id === 'cc') ccMenu(el); else { setLaneMode(id); backToRoll(el); } }} items={[
            { id: 'vel', cls: 'vel', label: t('b.pr.laneVel'), icon: LANE_ICONS.vel, tip: t('b.pr.laneVelTip') },
            { id: 'pan', cls: 'pan', label: t('b.pr.lanePan'), icon: LANE_ICONS.pan, tip: t(panPlays() ? 'b.pr.lanePanTip' : 'b.pr.lanePanOff'), disabled: !panPlays() },
            { id: 'fine', cls: 'fine', label: t('b.pr.laneFine'), icon: LANE_ICONS.fine, tip: t(ch().kind === 'plugin' ? 'b.pr.laneFinePlug' : 'b.pr.laneFineTip') },
            { id: 'cc', cls: 'cc', label: lane() === 'cc' ? String(laneCc()) : t('c.cc.short'), icon: LANE_ICONS.cc,
              tip: lane() === 'cc' ? t('c.cc.onTip', { name: ccLaneName() }) : t('c.cc.tip') },
          ]} />
        </div>
      </div>
      <div class="pstatus mono">
        <span>{ch().name} · {chanKindLabel(ch())}</span>
        <Show when={!scoreMode()} fallback={<span title={t('b.pr.scoreReadonly')} style={scoreNote() ? { color: 'var(--acc2)' } : undefined}>{scorePending() ? t('d.set.loading') : scoreNote() || t('b.pr.scoreReadonly')}</span>}>
          <span>{t(TOOLS.find(x => x.id === rollTool())!.tip)}</span>
        </Show>
        <Show when={!scoreMode() && hoverChord()}>
          <span title={t('b.pr.chordTitle')} style={{ color: 'var(--acc2)' }}>{hoverChord()}</span>
        </Show>
        <button class="hintlink" title={t('b.pr.keysTip')} onClick={() => setU('help', true)}>{t('a.mn.shortcuts')}</button>
      </div>
    </div>
    <Show when={harmReq()}>
      <HarmonizeDialog req={harmReq()!} onClose={() => setHarmReq(null)} />
    </Show>
    </PanelFrame>
  );
}

function lastLenText() {
  if (lastTrig()) return t('b.pe.newStep');
  // the Length field's notation, so the readout and the note properties agree
  return fmtLen(lastLen());
}
