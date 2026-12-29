import { editionCursorStyle } from '../ui/editionCursor';
import { FAMILY, skin } from '../lib/color';
import { PanelIcon } from '../ui/PanelIcon';
import { editMark } from '../ui/editMotion';
import { motionOK, rowPreview } from '../ui/reorderMotion';
// The Channel Rack (F6), as in FL Studio: one row per channel of the project — mute LED, pan,
// volume, mixer insert, name — and the current pattern's steps for it. A channel whose notes are
// more than steps (lengths, chords, off-grid) shows a mini piano roll; a click opens the Piano
// roll. The graph editor (G) edits the selected channel's per-step velocity and key.
// It floats in the effect-window layer, or is docked left of the Playlist (`U.rackDock`); every
// edit is an op and one undo step.
import { createMemo, For, Show, untrack } from 'solid-js';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { t } from '../lib/i18n';
import { loadErrorClause, TOTAL_BEATS, VOL_UNITY, type Channel, type Op } from '../api/types';
import { clamp, panText, volText } from '../lib/format';
import { barsText, channelStepsOf, clearChannel, copyChannelNotes, gridW, pasteChannelNotes, panOf, posAt, stepAt, stepX, stepsIn, keyOf, laneStepsOf, loopModeOf, loopStepsOf, notesText, barOf, rotate, setKeyAt, setPanAt, setShiftAt, setStep, setVelAt, shiftOf, MAX_SHIFT, stepsOf } from '../lib/pattern';
import { moveIndex, rackRows, rackMoveIndex, rackSnapWidth } from '../lib/rack';
import { noteName } from '../lib/pitch';
import { typingIn } from '../lib/keys';
import { isRack } from '../lib/stinRack';
import { rackFolded, rackOf, toggleRackFold } from '../state/racks';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { locateMatches } from '../state/locate';
import { commit, Gesture } from '../state/edit';
import {
  addBar, RACK_MIN_W, stepPad, stepW, audition, chanById, chanKindLabel, chanOp, channels, closeRack, curPat, openRoll, patOp, playPos, putNotes, rackLeft, RACK_FRAME_X, RACK_ROW, RACK_SEL_W,
  rackFront, rackPlaceFor, removeBar, selChan, selectChannel, selectChannelRange, toggleChannelSelected, isChannelSelected, scrollPattern, chanAudible,
  rackChannels, rackFilter, setRackFilter, cloneChannel, selectedChannels,
} from '../state/pattern';
import { patternDataVersion, rawOf, S } from '../state/store';
import { grooveMenu, patGroove } from '../state/grooves';
import { ensurePluginScan } from '../state/pluginScan';
import { openMenu, openRename, say, setU, U, type MenuItem } from '../state/ui';
import { edgeScroller, track } from '../ui/drag';
import { isMobile } from '../state/mobile';
import { WindowBoundary } from '../ui/PanelBoundary';
import { modalOwnsKey } from '../ui/modal';
import { addFrameTask, fitCanvas, fonts, Layer } from '../ui/frameLoop';
import { dprOf } from '../ui/surfaces';
import { Icon } from '../ui/icons';
import { cleanGroup, fullIndexFor, rackGroups } from '../lib/rackGroups';
import { LANE_ICONS, LaneSwitch } from '../ui/LaneSwitch';
import { T, themeVersion } from '../ui/theme';
import { ChannelIcon } from '../ui/ChannelIcon';
import { MiniKnob, NumField, parseNum } from '../ui/Knob';
import { PanelFrame, WinControls } from './PanelFrame';
import { paneDock } from '../state/docking';
import { findPane, PANE_MIN } from '../lib/dock';
import { prefs, RACK_LABELS, setPref } from '../state/prefs';
import { insertBoxClick, insertBoxDown, wheelInsert } from '../ui/InsertPicker';
import { ChannelLed, toggleChannelWindow } from './ChannelWindow';
import { rackHints } from '../state/guide';
import { drawKeyGraph, drawLane, drawRack, drawRackHead, handleShown, handleX, laneCellAt, type LaneHandle, type LaneRow, type RackGeo, laneColor } from './patternDraw';
import { rackClip, setRackClip } from '../state/noteClipboard';
import { whenLooked } from '../state/songClipboard';
import { addChannelMenu, chanMenu, chanInsertChoice, insertMenu, insLabel, insTitle, loopAllMenu, patGeom, PatternChip, setLaneLength, toggleLoopAll, useSize } from './patternShared';

const GRAPH_H = 92;
const GRAPH_ICON = 'M3 20V9 M9 20V4 M15 20v-7 M21 20V7';
/** FL's loop button: two arrows chasing each other. */
const LOOP_ICON = 'M17 2l4 4-4 4 M3 11V9a3 3 0 0 1 3-3h15 M7 22l-4-4 4-4 M21 13v2a3 3 0 0 1-3 3H3';
/** Key graph range around the channel's root (FL's note pitch graph: ± one octave). */
const KEY_SPAN = 12;

/** The Channel Rack window (shown while `U.rackWin` is set and the project has a pattern). `docked`: laid out left of the Playlist. */
/**
 * The open rack's Alt+↑ / ↓ (move the selected channel a row), for the app's key handler: the
 * shortcut works while the rack is on screen, not only while the keyboard focus sits inside it.
 */
export const rackKeys: { move: ((d: number) => void) | null } = { move: null };

/** A swipe on the channel list moved the rows: the tap that ends it is not a tap on a name. */
let panMoved = false;

export function ChannelRack(props: { z: number; docked?: boolean }) {
  // a failure of the window itself (its title bar, its body) keeps a frame that moves and closes
  return (
    <Show when={U.rackWin && curPat()}>
      <WindowBoundary name={t('a.mn.rack')} class="patwin rackwin" docked={props.docked} z={props.z} front={rackFront} close={closeRack}
        closeTip={t(props.docked ? 'b.dk.closeRack' : 'b.pe.close')} geom={() => U.rackWin} move={(x, y) => patGeom('rackWin').setGeom({ x, y })}>
        <Rack z={props.z} docked={props.docked} />
      </WindowBoundary>
    </Show>
  );
}

function Rack(props: { z: number; docked?: boolean }) {
  let labels!: HTMLDivElement, gridWrap!: HTMLDivElement, cv!: HTMLCanvasElement, head!: HTMLCanvasElement, graphCv!: HTMLCanvasElement, graphWrap!: HTMLDivElement;
  const ptM = createMemo(() => curPat()!);
  const pt = () => ptM();
  /** The rows the rack shows: every channel, or the group the filter picks. */
  const chans = () => rackChannels();
  const selCh = () => selChan();
  const size = useSize(() => gridWrap);
  // Preserve a few steps in narrow shared docks without overwriting the preferred width.
  const bodySize = useSize(() => gridWrap.parentElement ?? undefined);
  const labelMax = () => clamp((bodySize().w || RACK_MIN_W) - RACK_FRAME_X - 80, RACK_LABELS.min, RACK_LABELS.max);
  const labelWidth = () => Math.min(rackLeft(), labelMax());
  const resizeLabels = (e: PointerEvent) => {
    if (e.button !== 0) return;
    const handle = e.currentTarget as HTMLElement;
    const start = labelWidth(), max = labelMax();
    const widthAt = (ev: PointerEvent) => clamp(start + Math.round(ev.clientX - e.clientX), RACK_LABELS.min, max);
    // Only move the guide during the gesture. Resize the canvases and persist once on release.
    handle.classList.add('drag');
    track(ev => {
      handle.style.transform = 'translateX(' + (widthAt(ev) - start) + 'px)';
    }, ev => {
      handle.style.transform = '';
      handle.classList.remove('drag');
      if (ev.type === 'pointerup' && handle.isConnected && widthAt(ev) !== start) setPref('rackLabelWidth', widthAt(ev));
    }, 'col-resize');
  };
  const labelKey = (e: KeyboardEvent) => {
    if (e.altKey || e.ctrlKey || e.metaKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
    e.preventDefault();
    e.stopPropagation();
    const next = clamp(labelWidth() + (e.key === 'ArrowLeft' ? -8 : 8), RACK_LABELS.min, labelMax());
    if (next !== labelWidth()) setPref('rackLabelWidth', next);
  };
  const graphSize = useSize(() => graphWrap);
  const [scroll, setScroll] = createSignal({ x: 0, y: 0 });
  const [moveSlot, setMoveSlot] = createSignal<number | null>(null);
  const layer = new Layer();
  // the pattern, and greyed steps past its end only where the window is wider than the pattern
  // (FL): a step clicked there makes the pattern longer. The greyed steps never widen the grid
  // beyond the window, so a window that fits the pattern has nothing to scroll.
  // While steps are being painted the grid keeps its step width and count: the first step in the
  // greyed bar makes the pattern a bar longer, and a grid that refitted at once would slide under
  // the pointer (the rest of the run landed in the wrong columns). It refits on release.
  const [hold, setHold] = createSignal<{ cw: number; pad: number; steps: number } | null>(null);
  const geo = (): RackGeo => {
    const end = stepsOf(pt()), h = hold();
    const cw = h ? h.cw : stepW(), pad = h ? h.pad : stepPad();
    const steps = h ? h.steps : Math.min(TOTAL_BEATS * 4, Math.max(end, stepsIn(size().w, cw)));
    return { cw, pad, sx: scroll().x, sy: scroll().y, rh: RACK_ROW, steps, end, rows: chans().length };
  };
  // the grid's own height: the add-channel row below the channels scrolls with them
  const contentH = () => (chans().length + 1) * RACK_ROW;
  const maxScroll = () => { const G = geo(); return { x: Math.max(0, gridW(G.steps, G.cw) - size().w), y: Math.max(0, contentH() - size().h) }; };
  effect(() => { const m = maxScroll(), s = scroll(); if (s.x > m.x || s.y > m.y) setScroll({ x: Math.min(s.x, m.x), y: Math.min(s.y, m.y) }); });
  // A numbered target may be beyond the visible bars on a laptop. Reveal it only
  // after painting ends, leaving manual horizontal scrolling alone in between.
  const hints = createMemo(() => rackHints(pt().id));
  effect(() => {
    const target = hints()?.values().next().value?.[0];
    if (target == null || hold() || !size().w) return;
    const w = size().w, cw = stepW(), x = stepX(target, cw);
    untrack(() => {
      const left = scroll().x;
      if (x < left || x + cw > left + w) {
        setScroll(s => ({ ...s, x: clamp(x - cw, 0, maxScroll().x) }));
      }
    });
  });
  const rows = createMemo(() => {
    patternDataVersion();
    return rackRows(rawOf(pt()), rawOf(channels()), rawOf(S.project).stin);
  });
  const unitOf = (id: number) => rows().get(id)?.unit ?? 1;
  const isRoll = (id: number) => rows().get(id)?.roll ?? false;
  const laneRows = createMemo(() => {
    const lanes: LaneRow[] = [], byId = rows();
    chans().forEach((c, row) => {
      const lane = byId.get(c.id);
      if (lane && (lane.loop > 0 || Math.abs(lane.unit - 1) > 1e-6)) lanes.push({ row, loop: lane.loop, u: lane.unit });
    });
    return lanes;
  });
  /** The lane-length handle under the pointer or being dragged (drawn over its row's end). */
  const [handle, setHandle] = createSignal<LaneHandle | null>(null);
  const graph = () => U.rackGraph;

  effect(() => {
    themeVersion(); const G = geo(), { w, h } = size(); void fonts.epoch;
    if (!w || !h || U.mixView) return; // repainted on the way back from the Mix view
    fitCanvas(cv, w, h); fitCanvas(head, w, h);
    const g = cv.getContext('2d')!, dpr = dprOf(cv);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawRack(g, w, h, G, layer, rows(), rawOf(chans()), selCh()?.id ?? null, chans().some(c => c.solo), handle(), hints());
    lastHead = '';
  });
  effect(() => {
    const mode = graph(); if (!mode || U.mixView) return;
    themeVersion(); const G = geo(), { w, h } = graphSize(), c = selCh();
    if (!w || !h) return;
    fitCanvas(graphCv, w, h);
    const g = graphCv.getContext('2d')!, dpr = dprOf(graphCv);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    const lane = c && rows().get(c.id);
    const base = { cw: G.cw, sx: G.sx, steps: G.steps, notes: lane?.notes ?? [], unit: lane?.unit ?? 1 };
    const roll = !!lane?.roll, muted = !!c?.mute;
    const spans = roll && mode !== 'shift' ? undefined : lane?.spans();
    if (mode === 'key') {
      drawKeyGraph(g, w, h, { ...base, spans, color: c?.color ?? FAMILY.melodic, root: c?.root ?? 60, span: KEY_SPAN });
      return;
    }
    const bars = { ...base, spans, muted };
    if (mode === 'vel') drawLane(g, w, h, { ...bars, color: laneColor('vel') });
    else if (mode === 'pan') drawLane(g, w, h, { ...bars, color: laneColor('pan'), muted: muted || !panPlays(), value: n => (panOf(n) + 1) / 2, bipolar: true });
    else drawLane(g, w, h, { ...bars, color: T.amber, muted: muted || roll, value: n => shiftOf(n, base.unit) / MAX_SHIFT });
  });
  // Use the existing transport clock. Changes touch only the name buttons, never
  // invalidate the note canvas or make the whole channel list reactive to playback.
  let lit = new Set<Element>(), nextLit = new Set<Element>();
  const visible = createMemo(() => {
    const first = Math.floor(scroll().y / RACK_ROW);
    const end = Math.ceil((scroll().y + size().h) / RACK_ROW);
    return chans().slice(first, end).map((c, i) => ({ index: first + i, lane: rows().get(c.id) }));
  });
  const updateLights = (pos: number) => {
    if (pos < 0 && !lit.size) return;
    if (pos >= 0) for (const { index, lane } of visible()) {
      if (!lane?.activeAt(pos)) continue;
      const row = labels.children[index];
      if (!row) continue;
      if (!lit.has(row)) row.setAttribute('data-playing', '');
      nextLit.add(row);
    }
    for (const row of lit) if (!nextLit.has(row)) row.removeAttribute('data-playing');
    lit.clear();
    const previous = lit;
    lit = nextLit;
    nextLit = previous;
  };
  // playhead column: only when the step changes
  let lastHead = '';
  // the cached plugin list (opens no plugin), so "+" lists the VST3 instruments at once
  onMount(ensurePluginScan);
  onMount(() => onCleanup(addFrameTask(() => {
    const p = curPat(); if (!p || !head || U.mixView) return;
    const pos = playPos(p), lanes = laneRows();
    updateLights(pos);
    let key = pos < 0 ? '-' : String(Math.floor(pos + 1e-6));
    if (pos >= 0) for (const lane of lanes) key += ':' + laneCellAt(pos, lane);
    if (key === lastHead) return;
    lastHead = key;
    const { w, h } = size(); if (!w) return;
    const g = head.getContext('2d')!, dpr = dprOf(head);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawRackHead(g, w, h, geo(), pos, lanes);
  })));

  const cellAt = (e: PointerEvent | MouseEvent) => {
    const r = cv.getBoundingClientRect(), G = geo();
    return { row: Math.floor((e.clientY - r.top + G.sy) / RACK_ROW), step: stepAt(e.clientX - r.left + G.sx, G.cw) };
  };
  /** The grid x (px, scrolled in) under the pointer. */
  const gridX = (e: PointerEvent | MouseEvent) => e.clientX - cv.getBoundingClientRect().left + geo().sx;
  /** The lane cell of row `row` under grid x: its start in 16ths and its width. */
  const laneCell = (row: number, x: number) => {
    const c = chans()[row], u = c ? unitOf(c.id) : 1;
    const k = Math.max(0, Math.floor(posAt(x, geo().cw) / u + 1e-6));
    const s = Math.round(k * u * 1e4) / 1e4;
    // the partial last cell of a triplet lane in an odd meter (7/8) ends on the pattern's end:
    // a whole-cell note there would make the pattern a bar longer
    const room = stepsOf(rawOf(pt())) - s;
    return { k, s, u: room > 1e-4 && room < u ? Math.round(room * 1e4) / 1e4 : u };
  };
  /** The row's end the handle sits on, in lane steps: its loop, else the pattern's last step. */
  const handleAt = (ch: number) => { const p = rawOf(pt()), l = loopStepsOf(p, ch); return l > 0 ? l : laneStepsOf(p, ch); };
  /** The lane-length handle the pointer is on (within a few px of a row's end), or null. */
  const handleHit = (e: PointerEvent | MouseEvent): LaneHandle | null => {
    const { row } = cellAt(e), c = chans()[row];
    if (!c || isRoll(c.id)) return null;
    const at = handleAt(c.id);
    // a row end scrolled past the right edge has no handle: grabbing a pinned one would jump the loop to the view
    if (!handleShown(at * unitOf(c.id), geo(), size().w)) return null;
    const x = handleX(at * unitOf(c.id), geo(), size().w), gx = e.clientX - cv.getBoundingClientRect().left;
    return gx >= x - 4 && gx <= x + 5 ? { row, at, drag: false } : null;
  };
  /**
   * Drags a row's lane-length handle (Studio One's lane length, FL's per-channel loop): the row
   * loops its first N steps; back at the pattern's end, the loop goes. One undo step; each move
   * is computed from the pattern as it was, so notes a shorter loop trims come back.
   */
  const dragHandle = (e: PointerEvent, h: LaneHandle) => {
    const c = chans()[h.row]; if (!c) return;
    const orig = rawOf(pt()), u = unitOf(c.id), max = laneStepsOf(orig, c.id);
    const g = new Gesture(t('b.rk.loopSet'));
    let moved = false, cur = h.at;
    setHandle({ ...h, drag: true });
    track(ev => {
      if (!moved && Math.abs(ev.clientX - e.clientX) < 3) return;
      moved = true;
      const at = clamp(Math.round(posAt(gridX(ev), geo().cw) / u), 1, max);
      if (at === cur) return;
      cur = at;
      setHandle({ row: h.row, at, drag: true });
      g.update([setLaneLength(pt(), c, at, orig)]);
      say(at >= max ? t('b.rk.laneFull', { name: c.name, n: max }) : t('b.rk.loopSaid', { n: at, name: c.name }));
    }, () => {
      setHandle(null);
      if (!moved) { g.end(); say(t('b.rk.laneHandleTip', { name: c.name })); return; }
      g.end();
    }, 'ew-resize');
  };
  const gridMove = (e: PointerEvent) => {
    if (e.buttons) return;
    const h = handleHit(e), cur = handle();
    cv.style.cursor = editionCursorStyle(h ? 'ew-resize' : 'pointer');
    if (h?.row !== cur?.row || h?.at !== cur?.at) setHandle(h);
  };
  const gridDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.button !== 2) return;
    e.preventDefault();
    const G = geo(), { row, step } = cellAt(e), c = chans()[row];
    if (!c || step < 0 || step >= G.steps) return;
    selectChannel(c.id);
    if (e.button === 0) { const h = handleHit(e); if (h) { dragHandle(e, h); return; } }
    if (isRoll(c.id) && step < G.end) {
      // a melodic line (lengths / chords): the steps cannot show it — the piano roll does (FL: click the mini roll)
      // stop here: the rack's own pointerdown would bring the rack back over the roll. Either
      // button opens it: a right press has nothing to clear on a row the steps cannot show
      e.stopPropagation();
      if (isMobile()) say(t('d.web.mobile.noRoll')); // the phone view has no Piano roll
      else openRoll(c.id);
      return;
    }
    // a looped row plays only its cell (FL's looping channel): a step lit past the loop's end
    // stretches the loop to take it in, as FL does; clearing past it has nothing to clear
    const cell = laneCell(row, gridX(e));
    // a fingertip has no right button: a tap on a lit step puts it out, and a drag from it clears a run
    const lit = e.pointerType === 'touch' && e.button === 0 && setStep(rawOf(pt()).notes, c.id, cell.s, true, cell.u) === rawOf(pt()).notes;
    const on = e.button === 0 && !lit;
    const loops: Record<string, number> = { ...(rawOf(pt()).channelLoops ?? {}) };
    const grow = (ch: number, k: number) => {
      const l = loops[String(ch)] ?? 0;
      // an automatic loop (Bar / Beat / Step) follows the notes: the engine moves its end
      if (loopModeOf(rawOf(pt()), ch)) return on || !(l > 0) || k < l;
      if (!(l > 0) || k < l) return true;
      if (!on) return false;
      const max = laneStepsOf(rawOf(pt()), ch);
      if (k + 1 >= max) delete loops[String(ch)]; else loops[String(ch)] = k + 1;
      return true;
    };
    if (!grow(c.id, cell.k)) return;
    // FL: the left button lights steps, the right one clears them. A left press on a lit step keeps it
    // (and a drag from it paints, never erases a run you only meant to extend)
    const g = new Gesture(on ? t('b.pe.gestSteps') : t('b.pe.gestDelSteps'));
    // freeze the grid (and the window's width) before the first step can make the pattern longer
    setHold({ cw: G.cw, pad: G.pad, steps: G.steps });
    const before = rawOf(pt()).notes;
    let notes = setStep(before, c.id, cell.s, on, cell.u);
    if (notes !== before) editMark(gridWrap, stepX(cell.s, G.cw) - G.sx + 2, row * RACK_ROW - G.sy + RACK_ROW - 5, Math.max(2, cell.u * G.cw - 4), 2);
    // the notes and the loops (a step past a loop stretched it) in one op, one undo step
    const put = () => {
      const op = putNotes(pt(), notes) as Extract<Op, { op: 'putPattern' }>;
      op.pattern.channelLoops = Object.keys(loops).length ? { ...loops } : undefined;
      g.update([op]);
    };
    put();
    // FL: lighting a step is silent (Ctrl+click on the channel's name plays it); hearing a pitch is the Piano roll's job
    const endX = gridW(G.steps, G.cw) - 1;
    let last = { row, x: gridX(e) };
    track(ev => {
      const r = clamp(cellAt(ev).row, 0, chans().length - 1), x = clamp(gridX(ev), 0, endX);
      if (r === last.row && x === last.x) return;
      // the path in small slices: rows of different step sizes each take the cells it crosses
      const n = Math.max(Math.abs(r - last.row), Math.ceil(Math.abs(x - last.x) / Math.max(2, G.cw / 3)), 1);
      for (let i = 1; i <= n; i++) {
        const rr = Math.round(last.row + (r - last.row) * i / n), xx = last.x + (x - last.x) * i / n;
        const cc = chans()[rr]; if (!cc) continue;
        const q = laneCell(rr, xx);
        if (q.s >= G.steps - 1e-4 || !grow(cc.id, q.k)) continue;
        if (!isRoll(cc.id) || q.s >= G.end) notes = setStep(notes, cc.id, q.s, on, q.u);
      }
      last = { row: r, x };
      put();
    }, () => { g.end(); setHold(null); }, on ? 'copy' : 'not-allowed');
  };
  const wheel = (e: WheelEvent) => {
    const m = maxScroll(); if (!m.x && !m.y) return;
    e.preventDefault();
    const horiz = e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY) || !m.y;
    const d = (e.deltaY || e.deltaX);
    setScroll(s => horiz ? { ...s, x: clamp(s.x + d, 0, m.x) } : { ...s, y: clamp(s.y + d * 0.6, 0, m.y) });
  };
  /** Phone view: swiping the channel list scrolls the rows (a touch has no wheel). A swipe that
   *  starts on a knob or a button other than the name leaves that control its drag. */
  const labelsPan = (e: PointerEvent) => {
    if (!isMobile() || e.pointerType !== 'touch' || (e.target as HTMLElement).closest('.miniknob, .cins, .cled, .cstrip, .addrow, .rackresize')) return;
    const y0 = e.clientY, s0 = scroll().y;
    panMoved = false;
    track(ev => {
      if (!panMoved && Math.abs(ev.clientY - y0) < 6) return;
      panMoved = true;
      setScroll(s => ({ ...s, y: clamp(s0 - (ev.clientY - y0), 0, maxScroll().y) }));
    }, null, 'grabbing');
  };
  /** The selected channel plays a note's own pan (plugin instruments do not). */
  const panPlays = () => selCh()?.kind !== 'plugin';
  // graph editor: drag across the steps to draw values; Alt+click resets a step (FL)
  const graphDown = (e: PointerEvent) => {
    const c = selCh(), mode = graph(); if (!c || !mode || e.button !== 0) return;
    e.preventDefault();
    const roll = isRoll(c.id);
    if (mode === 'key' && roll) { say(t('b.rk.keyRoll', { name: c.name })); return; }
    if (mode === 'shift' && roll) { say(t('b.rk.shiftRoll', { name: c.name })); return; }
    if (mode === 'pan' && !panPlays()) { say(t('b.rk.panPlugin', { name: c.name })); return; }
    // the cells are the channel's lane steps (1/8T, 1/32 …), like its row
    const u = unitOf(c.id), cellK = (x: number) => Math.max(0, Math.floor(posAt(x, geo().cw) / u + 1e-6));
    if (e.altKey && mode !== 'key') {
      const G0 = geo(), r0 = graphCv.getBoundingClientRect(), k = cellK(e.clientX - r0.left + G0.sx), s = Math.round(k * u * 1e4) / 1e4, ns = rawOf(pt()).notes;
      const out = mode === 'vel' ? setVelAt(ns, c.id, s, 1, u) : mode === 'pan' ? setPanAt(ns, c.id, s, 0, u) : setShiftAt(ns, c.id, s, 0, u);
      commit([putNotes(pt(), out)], t('b.rk.resetStep'));
      say(t('b.rk.resetStepDone', { name: c.name, n: k + 1 }));
      return;
    }
    const G = geo(), r = graphCv.getBoundingClientRect();
    // `s`: the cell's lane step (its start is s·u 16ths)
    const at = (ev: PointerEvent) => ({ s: cellK(ev.clientX - r.left + G.sx), f: clamp(1 - (ev.clientY - r.top - 6) / (r.height - 9), 0, 1) });
    const at16 = (k: number) => Math.round(k * u * 1e4) / 1e4;
    const g = new Gesture(mode === 'vel' ? 'Velocity' : mode === 'pan' ? t('b.rk.panGest') : mode === 'shift' ? t('b.rk.shiftGest') : t('b.rk.keyGest'));
    let notes = rawOf(pt()).notes, last = at(e);
    const keyFor = (f: number) => clamp(Math.round(c.root - KEY_SPAN + f * 2 * KEY_SPAN), 0, 127);
    const apply = (k: number, f: number) => {
      const s = at16(k);
      if (mode === 'key') { notes = setKeyAt(notes, c, s, keyFor(f), u); return; }
      if (mode === 'pan') { notes = setPanAt(notes, c.id, s, f * 2 - 1, u); return; }
      if (mode === 'shift') { notes = setShiftAt(notes, c.id, s, f * MAX_SHIFT, u); return; }
      notes = roll ? notes.map(n => n.ch === c.id && Math.floor(n.step / u + 1e-3) === k ? { ...n, v: Math.round(f * 100) / 100 } : n) : setVelAt(notes, c.id, s, f, u);
    };
    const tell = (f: number) => say(c.name + ' · ' + (mode === 'vel' ? 'velocity ' + Math.round(f * 100) + '%'
      : mode === 'pan' ? 'pan ' + panText(Math.abs(f * 2 - 1) < 0.03 ? 0 : f * 2 - 1)
      : mode === 'shift' ? t('b.rk.shiftSay', { pct: Math.round(f * MAX_SHIFT * 100) }) : noteName(keyFor(f))));
    apply(last.s, last.f);
    g.update([putNotes(pt(), notes)]);
    tell(last.f);
    if (mode === 'key') { const n = notes.find(x => x.ch === c.id && Math.floor(x.step / u + 1e-3) === last.s); if (n) audition(c.id, keyOf(n, c), 0.8); }
    let lastKey = keyFor(last.f);
    track(ev => {
      const q = at(ev);
      const n = Math.abs(q.s - last.s);
      for (let k = 0; k <= n; k++) { const tt = n ? k / n : 1; apply(Math.round(last.s + (q.s - last.s) * tt), last.f + (q.f - last.f) * tt); }
      last = q;
      g.update([putNotes(pt(), notes)]);
      tell(q.f);
      if (mode === 'key' && keyFor(q.f) !== lastKey) { lastKey = keyFor(q.f); if (notes.some(x => x.ch === c.id && Math.floor(x.step / u + 1e-3) === q.s)) audition(c.id, lastKey, 0.8); }
    }, () => g.end(), 'ns-resize');
  };
  const hbar = () => { const m = maxScroll(), w = size().w, G = geo(); if (!m.x) return null; const total = gridW(G.steps, G.cw); return { left: scroll().x / total * w, width: Math.max(24, w / total * w) }; };
  const hbarDown = (e: PointerEvent) => {
    e.preventDefault(); e.stopPropagation();
    const sx = e.clientX, x0 = scroll().x, G = geo(), k = gridW(G.steps, G.cw) / size().w;
    track(ev => setScroll(s => ({ ...s, x: clamp(x0 + (ev.clientX - sx) * k, 0, maxScroll().x) })), null, 'grabbing');
  };
  /** Phone view: a wide bar beside the rows (a finger on the grid paints steps, and the names
   *  are a small target to swipe). */
  const vbar = () => { const m = maxScroll(), h = size().h; if (!m.y || !h) return null; const total = h + m.y, height = Math.max(40, h / total * h); return { top: scroll().y / m.y * (h - height), height }; };  // the same travel the drag maps back from: the thumb stays in its track
  const vbarDown = (e: PointerEvent) => {
    e.preventDefault(); e.stopPropagation();
    const b = vbar(); if (!b) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), h = size().h, m = maxScroll().y;
    // the track beside the thumb: the thumb's middle jumps there, then follows the finger
    const toY = (top: number) => clamp(top / Math.max(1, h - b.height) * m, 0, m);
    const onThumb = e.clientY - r.top >= b.top && e.clientY - r.top <= b.top + b.height;
    const grab = onThumb ? e.clientY - r.top - b.top : b.height / 2;
    const move = (ev: PointerEvent) => setScroll(s => ({ ...s, y: toY(ev.clientY - r.top - grab) }));
    if (!onThumb) move(e);
    track(move, null, 'grabbing');
  };
  const swingG: { g: Gesture | null } = { g: null };
  const applySwing = (v: number, mode: 'begin' | 'move' | 'end' | 'set' | 'wheel') => {
    const op = patOp(pt(), { swing: Math.round(clamp(v, 0, 100)) / 100 });
    if (mode === 'begin') { swingG.g = new Gesture('Swing'); swingG.g.update([op]); }
    else if (mode === 'move') swingG.g?.update([op]);
    else if (mode === 'end') { swingG.g?.end(); swingG.g = null; }
    else commit([op], 'Swing');
    say(pt().name + ' · swing ' + Math.round(clamp(v, 0, 100)) + '%');
  };
  /** The graph editor adds its own height to the floating window instead of squeezing the channel rows; docked, it shares the panel's height (the rows scroll). */
  const toggleGraph = () => {
    const on = !graph(), w = U.rackWin;
    setU('rackGraph', on ? 'vel' : null);
    if (w && !props.docked) setU('rackWin', 'h', clamp(w.h + (on ? GRAPH_H : -GRAPH_H), 200, window.innerHeight - w.y - 10));
  };
  // FL's Auto resize → Minimum height: the rack is as tall as its rows (and the add-channel row)
  // need, up to the room there is, refitted both ways when the rows shown change (a channel added,
  // removed, a group filter) or the graph editor opens. Floating: the window's height; docked: the
  // height of a bottom strip it has to itself (on a side edge, or sharing a strip, the strip
  // decides). The chrome (title bar, graph lane, status line) is measured, not assumed. A height
  // set by hand stays until the rows change, as in FL; the title bar's menu turns it off.
  let fitRaf = 0;
  onCleanup(() => cancelAnimationFrame(fitRaf));
  const fitHeight = () => {
    fitRaf = 0;
    const frame = gridWrap?.closest<HTMLElement>('.patwin');
    if (!frame || !gridWrap.isConnected || !prefs().rackAutoH || hold() || U.mixView) return;
    const want = frame.offsetHeight - gridWrap.clientHeight + contentH();
    if (!props.docked) {
      const w = U.rackWin; if (!w) return;
      const h = Math.round(clamp(want, 200, Math.max(200, window.innerHeight - w.y - 20)));
      if (Math.abs(h - w.h) > 1) setU('rackWin', 'h', h);
      return;
    }
    const at = findPane(U.dock, 'rack');
    if (!at || at.edge !== 'bottom' || U.dock.bottom[at.strip].length !== 1) return;
    // the strip's splitter clamps it against the Playlist (fitStrips): the wish is stored as is
    const h = Math.round(Math.max(PANE_MIN.rack.h, want));
    if (Math.abs(h - U.paneSize.rack.h) > 1) setU('paneSize', 'rack', 'h', h);
  };
  effect(() => {
    void chans().length; void graph(); void prefs().rackAutoH; void prefs().hints; void props.docked; void U.mixView; // hints: the status line comes or goes; Mix view: fit on return
    if (!fitRaf) fitRaf = requestAnimationFrame(fitHeight);
  });
  // The window's width follows the pattern's length: the pattern and its greyed bar at the
  // comfortable step width, up to the screen's edge (beyond that the grid scrolls). Switching to
  // another pattern only ever widens it (FL keeps the rack's size as you browse patterns: a
  // shorter one shows empty room instead of the window jumping); + / − bar and undo on the same
  // pattern refit both ways. Only a change refits, so a width set by hand stays until then; never
  // while steps are painted (`hold`): on release. Docked, the panel keeps the width the user gave
  // it and the grid scrolls.
  let fitted = stepsOf(pt()), fittedId = pt().id;
  effect(() => {
    const steps = stepsOf(pt()), id = pt().id;
    if (hold() || (steps === fitted && id === fittedId)) return;
    const other = id !== fittedId;
    fitted = steps; fittedId = id;
    untrack(() => {
      const w = U.rackWin; if (!w || props.docked) return;
      const pl = rackPlaceFor(steps, w.x);
      if (other && pl.w <= w.w) return;
      setU('rackWin', v => v && { ...v, x: pl.x, w: pl.w });
    });
  });
  /** Ctrl+C / X / V: copy, cut, paste the selected channel's notes in the current pattern (FL). */
  const editClipboard = (c: Channel, k: 'c' | 'x' | 'v') => {
    const p = pt();
    const notes = rawOf(p).notes;
    if (k === 'v') {
      whenLooked(() => {
        const clip = rackClip.notes;
        if (!clip) { say(t('b.rk.clipEmpty')); return; }
        commit([putNotes(p, pasteChannelNotes(rawOf(p).notes, c.id, clip))], t('b.rk.gestPaste'));
        say(t('b.rk.pasted', { notes: notesText(clip.length), name: c.name, pat: p.name }));
      });
      return;
    }
    const clip = copyChannelNotes(notes, c.id);
    if (!clip.length) { say(t('b.rk.noNotes', { name: c.name, pat: p.name })); return; }
    setRackClip(clip);
    if (k === 'x') commit([putNotes(p, clearChannel(notes, c.id))], t('b.rk.gestCut'));
    say(t(k === 'x' ? 'b.rk.cut' : 'b.rk.copied', { notes: notesText(clip.length), name: c.name, pat: p.name }));
  };
  const openChannelMenu = (c: Channel, e: MouseEvent) => {
    e.preventDefault();
    if (!isChannelSelected(c.id)) selectChannel(c.id);
    chanMenu(c, e.clientX, e.clientY, [
      { t: 'item', label: t('b.rk.copyNotes'), kbd: 'Ctrl+C', disabled: !rows().get(c.id)?.notes.length, act: () => editClipboard(c, 'c') },
      { t: 'item', label: t('b.rk.gestPaste'), kbd: 'Ctrl+V', disabled: rackClip.notes == null, act: () => editClipboard(c, 'v') },
    ]);
  };
  let shiftPreview: ReturnType<typeof rowPreview> | undefined;
  let shiftTimer: ReturnType<typeof setTimeout>;
  const clearShift = () => { clearTimeout(shiftTimer); shiftPreview?.remove(); shiftPreview = undefined; };
  onCleanup(clearShift);
  const moveChannelTo = (c: Channel, to: number) => {
    // `to` is a row of the shown rack; filtered, it lands next to the shown channel it now sits by
    const full = fullIndexFor(channels().map(x => x.id), chans().map(x => x.id), c.id, to);
    clearShift();
    const from = chans().findIndex(row => row.id === c.id);
    const body = gridWrap.parentElement;
    if (body && from >= 0 && Math.abs(from - to) === 1 && motionOK() &&
        Math.min(from, to) * RACK_ROW >= scroll().y && (Math.max(from, to) + 1) * RACK_ROW <= scroll().y + size().h) {
      shiftPreview = rowPreview([...body.querySelectorAll<HTMLElement>('.crow[data-ch]')], cv, body);
      shiftPreview.move(from, from, 0, false);
      shiftPreview.move(from, to, (to - from) * RACK_ROW, false);
      shiftTimer = setTimeout(clearShift, 110);
    }
    commit([chanOp(c, {}, full)], t('b.rk.gestMove'));
    say(t('b.rk.moved', { name: c.name, n: to + 1, of: chans().length }));
    const top = to * RACK_ROW, h = size().h;
    if (top < scroll().y) setScroll(s => ({ ...s, y: top }));
    else if (top + RACK_ROW > scroll().y + h) setScroll(s => ({ ...s, y: Math.min(maxScroll().y, top + RACK_ROW - h) }));
  };
  /** Alt+↑ / ↓: move the selected channel one row (FL); the row stays in view. */
  const moveChannel = (d: number) => {
    const c = selCh(); if (!c) return;
    const list = chans(), to = moveIndex(list.findIndex(x => x.id === c.id), list.length, d);
    if (to == null) { say(t(d < 0 ? 'b.rk.moveTop' : 'b.rk.moveBottom', { name: c.name })); return; }
    moveChannelTo(c, to);
  };
  rackKeys.move = moveChannel;
  onCleanup(() => { if (rackKeys.move === moveChannel) rackKeys.move = null; });
  const startChannelMove = (c: Channel, e: PointerEvent) => {
    if (e.button !== 0 || !e.isPrimary) return;
    e.preventDefault();
    const body = gridWrap.parentElement;
    const slotAt = (ev: PointerEvent) => {
      if (!gridWrap.isConnected || gridWrap.ownerDocument.elementFromPoint(ev.clientX, ev.clientY)?.closest('.rackbody') !== body) return null;
      const y = ev.clientY - gridWrap.getBoundingClientRect().top + scroll().y;
      return clamp(Math.round(y / RACK_ROW), 0, chans().length);
    };
    // Row indices can change while dragging. Resolve the channel again at drop time.
    const destination = (slot: number) => rackMoveIndex(chans().findIndex(row => row.id === c.id), slot);
    const showSlot = (ev: PointerEvent) => {
      const slot = slotAt(ev);
      setMoveSlot(slot != null && destination(slot) != null ? slot : null);
      return slot;
    };
    const scroller = edgeScroller(() => gridWrap.getBoundingClientRect(), (_dx, dy) => {
      const y = clamp(scroll().y + dy, 0, maxScroll().y);
      if (y === scroll().y) return false;
      setScroll(s => ({ ...s, y }));
      return true;
    }, showSlot, { y: true });
    let dragging = false;
    track(ev => {
      if (ev.pointerId !== e.pointerId) return;
      dragging ||= Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) > 4;
      if (!dragging) return;
      if (showSlot(ev) == null) scroller.stop();
      else scroller.move(ev);
    }, ev => {
      scroller.stop();
      setMoveSlot(null);
      if (!dragging || ev.type !== 'pointerup' || ev.pointerId !== e.pointerId) return;
      const slot = slotAt(ev), channel = chanById(c.id);
      const to = slot == null ? null : destination(slot);
      if (channel && to != null) moveChannelTo(channel, to);
    }, 'grabbing');
  };
  let cloningChannel = false;
  const onKey = (e: KeyboardEvent) => {
    const target = e.target as HTMLElement;
    const tg = target.tagName;
    if (tg === 'INPUT' || tg === 'SELECT' || typingIn(target)) return;
    // FL's Alt/Option+C: clone the one selected channel (and its notes/loop fields).
    // A physical code also catches Mac Option+C, whose text key can be "ç".
    if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && e.code === 'KeyC') {
      if (modalOwnsKey(e) || U.menu || e.getModifierState?.('AltGraph')) return;
      e.preventDefault(); e.stopPropagation();
      const cs = selectedChannels();
      if (!e.repeat && !cloningChannel && cs.length === 1) {
        cloningChannel = true;
        void cloneChannel(cs[0]).catch(err => say(String(err))).finally(() => { cloningChannel = false; });
      }
      return;
    }
    const k = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && (k === 'c' || k === 'x' || k === 'v')) {
      e.preventDefault(); e.stopPropagation();
      const c = selCh();
      if (c) editClipboard(c, k);
      return;
    }
    const shiftSteps = (d: number) => {
      const c = selCh(); if (!c) return;
      commit([putNotes(pt(), rotate(rawOf(pt()).notes, c.id, channelStepsOf(rawOf(pt()), c.id), d, unitOf(c.id)))], t('b.pe.shiftSteps'));
      say(c.name + ' · ' + t(d < 0 ? 'b.pe.shiftL' : 'b.pe.shiftR'));
    };
    // FL: Shift+Ctrl+← / → shifts the selected channel's steps by one, wrapping around its cell or pattern
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault(); e.stopPropagation();
      shiftSteps(e.key === 'ArrowLeft' ? -1 : 1);
      return;
    }
    if (e.ctrlKey || e.metaKey) return;
    // FL: ↑ / ↓ select the channel above / below
    if (!e.altKey && !e.shiftKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault(); e.stopPropagation();
      const cs = chans(); if (!cs.length) return;
      const cur = cs.findIndex(c => c.id === selCh()?.id);
      const to = clamp(cur < 0 ? 0 : cur + (e.key === 'ArrowUp' ? -1 : 1), 0, cs.length - 1);
      selectChannel(cs[to].id);
      const top = to * RACK_ROW, h = size().h;
      if (top < scroll().y) setScroll(s => ({ ...s, y: top }));
      else if (top + RACK_ROW > scroll().y + h) setScroll(s => ({ ...s, y: Math.min(maxScroll().y, top + RACK_ROW - h) }));
      return;
    }
    if (e.altKey && !e.shiftKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault(); e.stopPropagation();
      moveChannel(e.key === 'ArrowUp' ? -1 : 1);
      return;
    }
    // the earlier binding of the same thing, kept for those used to it
    if (e.altKey && e.shiftKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault(); e.stopPropagation();
      shiftSteps(e.key === 'ArrowLeft' ? -1 : 1);
      return;
    }
    if (e.altKey) return;
    if (e.key.toLowerCase() === 'g') { e.preventDefault(); e.stopPropagation(); toggleGraph(); }
  };
  /** FL's filter-group menu: All, each group, the unsorted channels; rename or ungroup the shown group. */
  const groupFilterMenu = (x: number, y: number) => {
    const all = channels(), groups = rackGroups(all), f = rackFilter(), unsorted = all.filter(c => !c.group).length;
    const items: MenuItem[] = [
      { t: 'item', label: t('b.rk.groupAllN', { n: all.length }), checked: f == null, act: () => setRackFilter(null) },
      ...groups.map((g): MenuItem => ({ t: 'item', label: `${g.name} (${g.n})`, checked: f === g.name, act: () => setRackFilter(g.name) })),
    ];
    if (groups.length) items.push({ t: 'item', label: t('b.rk.groupNoneN', { n: unsorted }), checked: f === '', disabled: !unsorted, act: () => setRackFilter('') });
    else items.push({ t: 'sec', label: t('b.rk.groupHint') });
    if (f) {
      const members = all.filter(c => c.group === f);
      items.push({ t: 'sep' },
        { t: 'item', label: t('b.rk.groupRename', { name: f }), act: () => openRename(x, y, f, v => {
          const g = cleanGroup(v); if (!g || g === f) return;
          commit(members.map(c => chanOp(c, { group: g })), t('b.rk.groupRenameGest'));
          setRackFilter(g); say(t('b.rk.groupRenamed', { from: f, to: g }));
        }) },
        { t: 'item', label: t('b.rk.groupUngroup', { name: f }), title: t('b.rk.groupUngroupTip'), act: () => {
          commit(members.map(c => chanOp(c, { group: undefined })), t('b.rk.groupUngroupGest'));
          setRackFilter(null); say(t('b.rk.groupUngrouped', { name: f, n: members.length }));
        } });
    }
    openMenu(x, y, items);
  };
  /** The loop button is lit while any channel of the pattern loops. */
  const loopingAll = createMemo(() => { patternDataVersion(); return Object.keys(rawOf(pt()).channelLoops ?? {}).length > 0; });
  const notesCount = createMemo(() => { patternDataVersion(); return rawOf(pt()).notes.length; });
  // Shift+wheel over the title bar: previous / next pattern (FL). A plain wheel does nothing here, so
  // scrolling the channel list and drifting onto the title bar no longer switches the pattern
  let headAcc = 0;
  const headWheel = (e: WheelEvent) => {
    if (e.defaultPrevented) return; // the swing field turns its own value
    if (!e.shiftKey) return;
    e.preventDefault();
    headAcc += e.deltaY || e.deltaX;
    if (Math.abs(headAcc) < 40) return;
    scrollPattern(headAcc > 0 ? 1 : -1); headAcc = 0;
  };
  return (
    <PanelFrame name={t('a.mn.rack')} {...patGeom('rackWin')} z={props.z} class="rackwin" minW={RACK_MIN_W} minH={200} compactH={230}
      snapW={w => rackSnapWidth(w, { left: rackLeft(), cw: stepW(), pad: RACK_FRAME_X, min: RACK_MIN_W, max: window.innerWidth - (U.rackWin?.x ?? 0) - 10 })} fixedH={() => prefs().rackAutoH} docked={props.docked} dockId="rack" front={rackFront} onKey={onKey} onHeadWheel={headWheel}
      controls={<WinControls dock={paneDock('rack')} close={{ tip: t(props.docked ? 'b.dk.closeRack' : 'b.pe.close'), act: closeRack }} />}
      head={<>
        <span class="tile" style={{ width: '20px', height: '20px', background: skin(pt().color + '2e'), color: skin(pt().color) }}><PanelIcon name="rack" size={16} /></span>
        <span class="wintitle">Channel rack</span>
        <PatternChip pat={pt()} />
        <button class={['chip groupchip', { on: rackFilter() != null }]} title={t('b.rk.groupTip')} aria-haspopup="menu"
          onClick={e => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); groupFilterMenu(r.left, r.bottom + 4); }}>
          <Icon d="M3 4h18l-7 9v6l-4 2v-8Z" size={13} />
          <span>{rackFilter() == null ? t('b.rk.groupAll') : rackFilter() === '' ? t('b.rk.groupNone') : rackFilter()}</span>
          <svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>
        </button>
        <div class="bars" title={t('b.rk.barsTitle')}>
          <button disabled={pt().len <= 4} onClick={() => removeBar(pt())} title={t('b.pm.removeBarTitle')}>−</button>
          <span class="mono">{barsText(pt().len / barOf(pt()))}</span>
          <button onClick={() => addBar(pt())} title={t('b.pm.addBarTitle')}>+</button>
        </div>
        <div>
          <NumField label="SWING" width={58} value={() => Math.round((pt().swing ?? 0) * 100)} text={v => Math.round(v) + '%'} parse={parseNum}
            drag={(v, d) => clamp(Math.round(v + d * 0.5), 0, 100)} apply={applySwing} title={t(pt().stinFeel?.groove ? 'b.gv.swingOff' : 'b.pe.swingTitle')} disabled={() => !!pt().stinFeel?.groove} />
        </div>
        <button class={['chip groupchip', { on: !!patGroove(pt()) }]} data-groove title={t('b.gv.pickTip')} aria-haspopup="menu"
          onClick={e => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); grooveMenu(pt(), r.left, r.bottom + 4); }}>
          <span>{patGroove(pt())?.name ?? t('b.gv.title')}</span>
          <svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>
        </button>
        <button class={['iconbtn', { on: loopingAll() }]} title={t('b.rk.loopAllTip')} aria-pressed={loopingAll() ? 'true' : 'false'}
          onClick={() => toggleLoopAll(pt())} onContextMenu={e => { e.preventDefault(); loopAllMenu(pt(), e.clientX, e.clientY); }}><Icon d={LOOP_ICON} size={15} /></button>
        <button class={['iconbtn', { on: !!graph() }]} title={t('b.rk.graphTitle')} onClick={toggleGraph}><Icon d={GRAPH_ICON} size={15} sw={2.6} /></button>
      </>}>
      <div class="rack">
        <div class="rackbody" onWheel={wheel}>
          <div class="rackleft" style={{ width: labelWidth() + 'px' }} onPointerDown={labelsPan}>
            <div ref={labels} style={{ transform: `translateY(${-scroll().y}px)` }}>
              {/* keyed by id: every engine state brings new channel objects, and a row rebuilt under a
                  knob drag drops the knob's pointer lock mid-drag (the knob jumped) */}
              <For each={chans()} keyed={c => c.id}>{c => <ChanRow c={c()} onMenu={openChannelMenu} onMove={startChannelMove} />}</For>
              <div class="crow addrow" style={{ height: RACK_ROW + 'px' }}>
                <button class="smallbtn addch" title={t('b.pe.addChTitle')}
                  onClick={e => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); addChannelMenu(r.left, r.bottom + 4); }}>
                  <Icon d="M12 5v14 M5 12h14" size={11} />{t('b.pe.addCh')}
                </button>
              </div>
            </div>
          </div>
          <div class="rackdivider" role="separator" aria-orientation="vertical" tabindex={0}
            aria-label={t('b.rk.resizeLabels')} title={t('b.rk.resizeLabels')} style={{ left: labelWidth() + 'px' }}
            aria-valuemin={RACK_LABELS.min} aria-valuemax={labelMax()} aria-valuenow={labelWidth()}
            onPointerDown={resizeLabels} onKeyDown={labelKey} onDblClick={() => setPref('rackLabelWidth', RACK_LABELS.initial)} />
          <div ref={gridWrap} class="rackgrid">
            <canvas ref={cv} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', 'touch-action': 'none', cursor: editionCursorStyle('pointer') }}
              onPointerDown={gridDown} onPointerMove={gridMove} onPointerLeave={() => { if (!handle()?.drag) setHandle(null); }} onContextMenu={e => e.preventDefault()} />
            <canvas ref={head} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', 'pointer-events': 'none' }} />
            <Show when={!chans().length}><div class="pstate">{t('b.pe.noChannels')}</div></Show>
            <Show when={hbar()}>{b => <div class="hbar"><div style={{ left: b().left + 'px', width: b().width + 'px' }} onPointerDown={hbarDown} /></div>}</Show>
          </div>
          {/* FL's select lights: one per channel, a wide target that selects it for playing
              (typing keyboard, MIDI, the piano roll) without opening its window */}
          <div class="racksel" style={{ width: RACK_SEL_W + 'px' }}>
            <div style={{ transform: `translateY(${-scroll().y}px)` }}>
              <For each={chans()} keyed={c => c.id}>{c => <SelLight c={c()} />}</For>
            </div>
          </div>
          <Show when={isMobile() && vbar()}>{b => (
            <div class="rackvbar" role="scrollbar" aria-orientation="vertical" aria-label={t('b.rk.scrollRows')} onPointerDown={vbarDown}>
              <div style={{ top: b().top + 'px', height: b().height + 'px' }} />
            </div>
          )}</Show>
          <Show when={moveSlot() != null}>
            <div class="rack-move-line" style={{ transform: `translateY(${moveSlot()! * RACK_ROW - scroll().y}px)` }} />
          </Show>
        </div>
        {/* always mounted (hidden when off) so its size is observed from the start */}
        <div class="lanerow" style={{ height: GRAPH_H + 'px', display: graph() ? 'flex' : 'none' }}>
            <div class="lanelab" style={{ width: labelWidth() + 'px' }}>
              <LaneSwitch row label={t('b.rk.graphTitle')} value={graph() ?? 'vel'} onPick={id => setU('rackGraph', id)} items={[
                { id: 'vel', cls: 'vel', label: t('b.pr.laneVel'), icon: LANE_ICONS.vel, tip: t('b.rk.velTip') },
                { id: 'key', cls: 'key', label: t('b.rk.key'), icon: LANE_ICONS.key, tip: t('b.rk.keyTip') },
                { id: 'pan', cls: 'pan', label: t('b.rk.pan'), icon: LANE_ICONS.pan, tip: panPlays() ? t('b.rk.panTip') : t('b.rk.panPlugin', { name: selCh()?.name ?? '' }), disabled: !panPlays() },
                { id: 'shift', cls: 'shift', label: t('b.rk.shift'), icon: LANE_ICONS.shift, tip: t('b.rk.shiftTip') },
              ]} />
              <div class="lanetitle"><span class="ell" style={{ color: skin(selCh()?.color ?? 'var(--fg3)') }}>{selCh()?.name ?? '—'}</span></div>
            </div>
            <div ref={graphWrap} class="lanecv">
              <canvas ref={graphCv} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', 'touch-action': 'none', cursor: 'ns-resize' }}
                onPointerDown={graphDown} onContextMenu={e => e.preventDefault()} />
            </div>
          </div>
        <div class="pstatus mono">
          <span>{t('b.rk.status', { ch: chans().length, notes: notesText(notesCount()), bars: barsText(pt().len / barOf(pt())) })}</span>
          <span class="hintshort">{t('b.rk.hintShort')}</span>
          <button title={t('u.shortcuts')} class="hintlink" onClick={() => setU('help', true)}>{t('a.mn.shortcuts')}</button>
        </div>
      </div>
    </PanelFrame>
  );
}

/** One select light (FL): click = this channel, Shift = a range, Ctrl+Shift = one more or one less. */
function SelLight(props: { c: Channel }) {
  const on = () => isChannelSelected(props.c.id);
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    // the rack takes the keyboard (arrows, clipboard) like a click anywhere else in it: the
    // window's own focus handler does not see this press
    (e.currentTarget as HTMLElement).closest<HTMLElement>('.patwin')?.focus({ preventScroll: true });
    e.preventDefault(); e.stopPropagation();
    if (e.shiftKey) return (e.ctrlKey || e.metaKey) ? toggleChannelSelected(props.c.id) : selectChannelRange(props.c.id);
    if (e.ctrlKey || e.metaKey) return toggleChannelSelected(props.c.id);
    selectChannel(props.c.id);
  };
  return (
    <button class={['rksel', { on: on() }]} style={{ height: RACK_ROW + 'px' }} aria-pressed={on() ? 'true' : 'false'}
      aria-label={t('b.rk.selLabel', { name: props.c.name })} title={t('b.rk.selTitle')}
      onPointerDown={down} onClick={e => { if (e.detail === 0) selectChannel(props.c.id); }}
      onContextMenu={e => e.preventDefault()}><span /></button>
  );
}

function ChanRow(props: { c: Channel; onMenu: (c: Channel, e: MouseEvent) => void; onMove: (c: Channel, e: PointerEvent) => void }) {
  const c = () => props.c;
  const sel = () => isChannelSelected(c().id);
  const audible = () => chanAudible(c(), channels());
  let vg: Tweak | null = null, pg: Tweak | null = null;
  const live = () => chanById(c().id) ?? c();
  // one click opens the insert menu; a double-click gives a channel without its own insert a free
  // one (FL, named and coloured after it), else goes to that insert in the mixer
  const insClick = insertBoxClick(() => chanInsertChoice(live()), r => insertMenu(c(), r.left, r.bottom + 2));
  const volOp = (v: number) => chanOp(live(), { vol: Math.round(clamp(v, 0, 1) * 10000) / 10000 });
  const volT = () => ({ kind: 'chanVol' as const, id: c().id }), panT = () => ({ kind: 'chanPan' as const, id: c().id });
  const panOp = (v: number) => chanOp(live(), { pan: Math.round(clamp(v * 2 - 1, -1, 1) * 100) / 100 });
  // the phone view has no channel window: a tap picks the channel and plays its sound
  // phone view: a tap opens the channel's window over the whole screen (FL: a click on the name opens it)
  const nameTap = () => { if (!isMobile() || panMoved) return; selectChannel(c().id); toggleChannelWindow(c().id); };
  const nameDown = (e: PointerEvent) => {
    if (e.button === 2) { e.stopPropagation(); props.onMenu(c(), e); return; }
    if (e.button !== 0 || isMobile()) return; // the phone view acts on the tap (nameTap): a swipe on a name scrolls the list
    // Shift+click: a range of channels, Shift+Ctrl+click: one more or one less (to route them to the mixer, Ctrl+L)
    if (e.shiftKey) { e.stopPropagation(); return (e.ctrlKey || e.metaKey) ? toggleChannelSelected(c().id) : selectChannelRange(c().id); }
    selectChannel(c().id);
    if (e.ctrlKey || e.metaKey) { audition(c().id, undefined, 0.8, true); return; }
    // FL: every click opens / closes the channel's window; the Piano roll is F7, the mini roll or the menu
    toggleChannelWindow(c().id);
  };
  return (
    <div class={['crow', { sel: sel(), muted: !audible(), frozen: !!c().frozen, chain: !!rackOf(c().id) }]} data-ch={c().id} style={{ height: RACK_ROW + 'px' }}
      onPointerDown={e => { if (e.button === 0 && !e.shiftKey) selectChannel(c().id); }}
      onContextMenu={e => props.onMenu(c(), e)}>
      <span class="cstrip" style={{ color: skin(c().color) }} title={t('b.rk.dragChannel')} onPointerDown={e => props.onMove(c(), e)} />
      <ChannelLed channel={c} />
      <MiniKnob key={'cp' + c().id} color="var(--pan)" t={() => ((autoDisplay(panT()) ?? c().pan) + 1) / 2} title={t('b.pe.panTitle', { v: panText(autoDisplay(panT()) ?? c().pan) })}
        automated={() => isAutomated(panT())} overridden={() => isOverridden(panT())} locate={() => locateMatches(panT())} onMenu={(x, y) => paramMenu(x, y, panT(), () => commit([panOp(0.5)], t('b.cw.panCh')), c().color)}
        onStart={() => { pg = autoTweak(panT(), t('b.cw.panCh'), v => [panOp(v)]); }} onChange={v => { pg?.move(v); say(c().name + ' · pan ' + panText(v * 2 - 1)); }}
        onEnd={() => { pg?.end(); pg = null; }} onReset={() => commit([panOp(0.5)], t('b.cw.panCh'))}
        onWheel={v => autoWheel(panT(), 'cp' + c().id, t('b.cw.panCh'), v, vv => [panOp(vv)])} />
      <MiniKnob key={'cv' + c().id} t={() => autoDisplay(volT()) ?? c().vol} title={t('b.pe.volTitle', { v: volText(autoDisplay(volT()) ?? c().vol) })}
        automated={() => isAutomated(volT())} overridden={() => isOverridden(volT())} locate={() => locateMatches(volT())} onMenu={(x, y) => paramMenu(x, y, volT(), () => commit([volOp(VOL_UNITY)], t('b.cw.volCh')), c().color)}
        onStart={() => { vg = autoTweak(volT(), t('b.cw.volCh'), v => [volOp(v)]); }} onChange={v => { vg?.move(v); say(c().name + ' · ' + volText(v)); }}
        onEnd={() => { vg?.end(); vg = null; }} onReset={() => commit([volOp(VOL_UNITY)], t('b.cw.volCh'))}
        onWheel={v => autoWheel(volT(), 'cv' + c().id, t('b.cw.volCh'), v, vv => [volOp(vv)])} />
      <button class={['cins', { auto: c().insert == null }]} title={insTitle(c())}
        onPointerDown={insertBoxDown(() => chanInsertChoice(live()))} onClick={insClick}
        onWheel={e => wheelInsert(chanInsertChoice(c()), e)}>{insLabel(c())}</button>
      <button class={['cname', { sel: sel(), noicon: !prefs().rackIcons }]}
        title={t(c().kind === 'plugin' ? 'b.pe.cnameTitlePlugin' : 'b.pe.cnameTitle', { name: c().name, kind: chanKindLabel(c()) }) + (S.fxErrors[c().id] ? '\n' + t('c.fx.instNotLoaded', { e: loadErrorClause(S.fxErrors[c().id]) }) : '')
          + (c().frozen ? '\n' + t('b.pe.frozenTip') : '')}
        onPointerDown={nameDown} onClick={nameTap}>
        <Show when={isRack(c())}><span class="rkfold" role="button" aria-label={t(rackFolded(c().id) ? 'b.rack.unfold' : 'b.rack.fold')} title={t(rackFolded(c().id) ? 'b.rack.unfold' : 'b.rack.fold')}
          onPointerDown={e => { e.stopPropagation(); if (e.button === 0) toggleRackFold(c().id); }}>{rackFolded(c().id) ? '\u25B8' : '\u25BE'}</span></Show>
        <Show when={prefs().rackIcons}><span class="cicon" style={{ color: skin(c().color) }}><ChannelIcon c={c()} size={11} deviceSize={15} /></span></Show>
        <span class="ell">{c().name}</span>
        {/* the icon and the tooltip already say what kind of channel this is: the name gets the room,
            and only a plugin that failed to load is flagged */}
        <Show when={S.fxErrors[c().id]}><span class="ckind err" aria-label={t('c.fx.instNotLoaded', { e: loadErrorClause(S.fxErrors[c().id]) })}>!</span></Show>
        {/* frozen by Consolidate track: it plays nothing until it is unfrozen (right-click) */}
        <Show when={c().frozen}><span class="ckind frz" aria-label={t('b.pe.frozen')}>{'\u2744'}</span></Show>
      </button>
    </div>
  );
}
