import { editionCursorStyle } from '../ui/editionCursor';
import { skin } from '../lib/color';
import { partName } from '../lib/partName';
import { STRETCH_MODES, stretchMode } from '../lib/stretchModes';
import { stripLabel } from '../lib/mixer';
import { editMark } from '../ui/editMotion';
import { motionOK, rowPreview } from '../ui/reorderMotion';
import { prefs } from '../state/prefs';
import { segmentHitsBox } from '../lib/segment';
import { consolidateClips, consolidatedTrack } from '../lib/consolidate';
import { t as tl } from '../lib/i18n';
import { createMemo, For, Show } from 'solid-js';
import { createSignal, effect, onCleanup, onMount, watch } from '../lib/reactive';
import { InstIcon, laneAutoIcons, trackIcon } from '../ui/instIcons';
import { VOL_UNITY, type Automation, type AutoPoint, type Channel, type Clip, type Comp, type CurveShape, type Id, type Marker, type Op, type Project, type Take, type Track } from '../api/types';
import { boundaries, boundaryXfade, moveBoundary, setBoundaryXfade, slipTakes, takeAt, takeEnd, toComp, toTimeline, unusedTakes, usedBeats, writeRange } from '../lib/comp';
import * as CA from '../state/comp';
import { compById, LANE_H, takeRow, type TakeRow } from '../state/comp';
import * as TS from '../state/timeSel';
import { selectTime } from '../state/timeSel';
import { inputItems, inputName, levelOf, settingsInput } from '../state/trackInput';
import { pickBest } from '../state/bestParts';
import { redoLineAt, redoPart, redoTarget } from '../state/redoLine';
import * as TT from '../state/timelineTools';
import { drawInto, Stroke } from '../lib/autoDraw';
import { clipBounds, copyClip, DEFAULT_TRACK_HEIGHT, markersAtTransients, MIN_CLIP_LEN, moveClips, moveWarp, newClip, newTrack, paintCells, pinWarp, quantizeWarp, snapWarpTime, placeClipCopy, removeWarp, resizeClip, resizeClips, sliceAcross, slipClips, slipRange, stackPatternClips, stretchClip, stretchClips, sharedSound, TOTAL, warpActive, warpDragBounds, warpedFrom } from '../lib/clipOps';
import { be } from '../api/backend';
import { clamp, fmtPos, volText } from '../lib/format';
import { anyGrouped, regroupCopies, ungroupedCopy, withGroups } from '../lib/clipGroups';
import { clipsOnLanes, foldedLanes, groupHeads, groupLanes, isSub, laneHeights, leads, planStep } from '../lib/trackGroups';
import { EDGE_MAGNET_PX, edgeIndex, magnetEdge, magnetMove, snapName, snapFloor, snapRes, snapRound } from '../lib/snap';
import * as A from '../state/actions';
import { insertChoiceMenu, insertBoxClick, insertBoxDown, wheelInsert, type InsertChoice } from '../ui/InsertPicker';
import { AudibilityLight } from '../ui/AudibilityLight';
import { commit, Gesture, wheelEdit } from '../state/edit';
import { peaksVersion, getPeaks, peakRange } from '../state/peaks';
import { allocId, anyTrackSolo, arrVersion, clipSrcLen, insName, onArrangementChange, plain, rawOf, S, srcLenBeats, srcOf } from '../state/store';
import { curBeat, recState, tele } from '../state/telemetry';
import { recTarget, recUntil } from '../lib/recTarget';
import { closeMenu, openGradient, openMenu, openRename, revealReq, say, setU, U, type MenuItem } from '../state/ui';
import { clipToSlot, dropOnSession, overridden, springAt, springStop } from '../state/session';
import { growClipPattern, ownCopies, ownPieces, trackInstrument } from '../lib/instrumentTracks';
import { openNoteClip } from '../state/instrumentTracks';
import { isSlideBass, slideOff, slideOn, slides } from '../lib/slideBass';
import { songLevels } from '../lib/songWave';
import { keyAtY, laneKey, LaneGesture, laneNotes, laneRows, rowBox, type LaneNote, type LaneRows, type NewNote } from '../lib/timelineNotes';
import { audition, chanOp, selectChannel } from '../state/pattern';
import { noteName } from '../lib/pitch';
import { toggleChannelWindow } from './ChannelWindow';
import { showInsert } from '../state/mixView';
import { tempoLaneMenuItem, tempoLaneOn as tpOn } from '../state/tempoLaneView';
import { openVariation } from '../state/variation';
import { openMap, openStems } from '../state/stems';
import { openCleanup } from '../state/cleanup';
import { openAudioMidi } from '../state/audioMidi';
import { extractMenu } from '../state/grooves';
import { autoChordsRange, HarmonizeDialog, type HarmonizeRequest } from './HarmonizeDialog';
import { dblCheck, dragCursor, edgeScroller, escCancels, fineMul, panDrag, track } from '../ui/drag';
import { fitRows, fitSpan, rowsInSpan, zoomScroll, zoomToRange } from '../lib/viewNav';
import { barsText } from '../lib/pattern';
import { addFrameTask, fitCanvas, fonts } from '../ui/frameLoop';
import { CLIP_MENU_W, autoClipDeleteLeft, autoClipDeleteRight, drawFades, drawFollowFlash, drawGrid, drawOverlaps, gridLookups, refreshLookupPattern, trackClipsOf, type View } from './playlistDraw';
import { FOLLOW_FLASH_MS, followFlash } from '../state/patternFollow';
import { drawRuler, drawSigChips, rulerCursor, rulerDown as rulerPress, sigHit, RULER_H, type RulerHost } from '../ui/timeRuler';
import { ZoomScrollbar } from '../ui/ZoomScrollbar';
import { FitViewButton } from '../ui/FitViewButton';
import { CompassPanel } from './Compass';
import { ClashLanes, ClashStrip, clashStripH } from './ClashMarkers';
import { SongGuide } from './SongGuide';
import { PlaylistTools } from './PlaylistTools';
import { playlistRightDown, type PlRightEv } from './playlistRight';
import type { ZRange } from '../lib/zoomBar';
import { OverlapCache } from '../lib/overlaps';
import { damageRects, MAX_DAMAGE_RECTS, followScroll, planTile, snapPx, type Rect, type Tile } from './playlistTile';
import { autoDisplay, autoTweak, generateLfo, isAutomated, paramMenu } from '../state/automation';
import { locateMatches } from '../state/locate';
import { autoValueText, parseAutoValue, cyclesOf, stairsOf } from '../lib/automation';
import { addPoint, deletePoints, dragTension, hitEnv, insetGeom, movePoints, pointsInBox, setShape, type EnvHit } from '../lib/envEdit';
import { autoById } from '../state/store';
import { chanById, openPattern, samplerFromClip, splitByChannel } from '../state/pattern';
import { accent, rgba, T, theme } from '../ui/theme';
import { markerAtX } from '../lib/markers';
import { isDropName } from '../lib/buildBands';
import { BuildBands } from './BuildBands';
import * as MK from '../state/markers';
import { drawMarkers, drawMarkerTicks, MARKER_H, markerBoxes, markerColor } from './markerDraw';
import { addTempoPoint, bpmAt, bpmLabel, compiledTempo, deleteTempoPoint, hitTempo, moveTempoPoint, setTempoBpm, setTempoRamp, tempoClock, tempoGeom, tempoScale, TEMPO_H } from '../lib/tempoLane';
import { addSigPoint, barBeatsAt, compiledSig, deleteSigPoint, moveSigPoint, parseSig, setSigMeter, sigAt, sigText, snapToBar, type SigPoint } from '../lib/signatures';
import { drawTempoLane } from './tempoDraw';
import { MAX_TEMPO_POINTS, type TempoPoint } from '../api/types';


/** Shared geometry, so the browser and OS drops can find a beat/track under the pointer. */
// The clip canvases are NOT `desynchronized` (Chromium's low-latency canvas): that hint is only
// valid with no DOM element above the canvas, but the fade overlay, the playhead and the marquee
// sit on top, and Chromium then kept stale pixels after scrolls (a clip or a ghost stayed on
// screen until something repainted it).

const sameNums = (a: readonly number[], b: readonly number[]) => a.length === b.length && a.every((x, i) => x === b[i]);
export const geom = { grid: null as HTMLDivElement | null, scroll: null as HTMLDivElement | null, tops: [0] as number[], top: RULER_H };

function trackAtY(y: number): number {
  const t = geom.tops; if (y < 0) return -1;
  for (let i = 0; i < t.length - 1; i++) if (y < t[i + 1]) return i;
  return -1;
}
function trackAtYClamped(y: number): number {
  const n = S.project.tracks.length; if (y < 0) return 0;
  const i = trackAtY(y); return i < 0 ? n - 1 : i;
}
export function gridPoint(clientX: number, clientY: number) {
  const r = geom.grid!.getBoundingClientRect(), x = clientX - r.left, y = clientY - r.top;
  const sr = geom.scroll!.getBoundingClientRect();
  const inside = clientX >= Math.max(r.left, sr.left + U.headW) && clientX <= Math.min(r.right, sr.right) && clientY >= Math.max(r.top, sr.top + geom.top) && clientY <= Math.min(r.bottom, sr.bottom);
  return { beat: x / U.bw, track: trackAtY(y), x, y, inside };
}
const unit = (alt: boolean) => A.snapUnit(alt);
/** The timeline's snap: "Snap: bar" follows the signature map's bar lines (a bar may be off
 *  the beat: 7/8's lines fall on halves), every other unit is its plain beat multiple. */
const snapAt = (b: number, alt: boolean): number => {
  const u = unit(alt);
  return u === 4 ? snapToBar(compiledSig(S.project.sigPoints), b) : snapRound(b, u);
};

/** Playlist zoom presets (Shift+1 / 2 / 3), px per beat: detail, the default, overview. */
const ZOOM_PRESETS = [64, 22, 8];
/** The least a "fit the song" zoom shows (beats): a few bars, so an empty song is not zoomed in to a beat. */
const FIT_MIN_BEATS = 16;
let zoomImpl: { step(f: number): void; preset(i: number): void; fit(): void } | null = null;
/** The playlist's zoom keys (App): Page Up / Down around the pointer, Shift+1–3 presets, Shift+4 fit the song. */
export const playlistZoom = {
  step: (f: number) => zoomImpl?.step(f),
  preset: (i: number) => zoomImpl?.preset(i),
  fit: () => zoomImpl?.fit(),
};

/** Place a pattern/source clip at a client point (browser drag). */
export function dropClipAt(clientX: number, clientY: number, kind: Clip['kind'], ref: Id, alt: boolean): boolean {
  if (dropOnSession(clientX, clientY, kind, [ref])) return true;
  const p = gridPoint(clientX, clientY);
  if (!p.inside || p.track < 0) return false;
  const len = srcLenBeats(kind, ref), start = clamp(snapFloor(p.beat, unit(alt)), 0, TOTAL - Math.min(len, TOTAL));
  const nc: Clip = { ...newClip(allocId(), p.track, start, Math.min(len, TOTAL - start), kind, ref), ...(kind === 'audio' ? sharedSound(S.project.clips, ref) : {}) };
  commit([{ op: 'putClips', clips: [nc] }], tl('a.pl.insertClip'));
  setU('sel', [nc.id]);
  return true;
}

/** A Session slot's clip dragged onto the Playlist: a copy of it (its region and sound) lands at the point. */
export function dropSlotClipAt(clip: Clip, clientX: number, clientY: number, alt: boolean): boolean {
  const p = gridPoint(clientX, clientY);
  if (!p.inside || p.track < 0) return false;
  const start = clamp(snapFloor(p.beat, unit(alt)), 0, TOTAL - Math.min(clip.len, TOTAL));
  const nc: Clip = { ...plain(clip), id: allocId(), track: p.track, start, len: Math.min(clip.len, TOTAL - start) };
  commit([{ op: 'putClips', clips: [nc] }], tl('a.pl.insertClip'));
  setU('sel', [nc.id]);
  return true;
}

/** Several patterns (or project sounds) dropped at a client point: one per track from the one under the pointer (tracks added as needed), one undo step. */
export function dropPatternsAt(clientX: number, clientY: number, refs: readonly Id[], alt: boolean, kind: 'pat' | 'audio' = 'pat'): boolean {
  if (dropOnSession(clientX, clientY, kind, refs)) return true;
  const p = gridPoint(clientX, clientY);
  if (!p.inside || p.track < 0 || !refs.length) return false;
  const longest = Math.max(...refs.map(r => srcLenBeats(kind, r)));
  const start = clamp(snapFloor(p.beat, unit(alt)), 0, TOTAL - Math.min(longest, TOTAL));
  const n = S.project.tracks.length;
  const r = stackPatternClips(refs, p.track, start, n, TOTAL, ref => srcLenBeats(kind, ref), allocId, kind);
  // a sound's clips share its edits (gain, pitch, stretch…), as a single dropped one does
  if (kind === 'audio') r.clips = r.clips.map(c => ({ ...c, ...sharedSound(S.project.clips, c.ref) }));
  const ops: Op[] = Array.from({ length: r.newTracks }, (_, i) => ({ op: 'putTrack', track: newTrack(allocId(), n + i) }) as Op);
  commit([...ops, { op: 'putClips', clips: r.clips }], tl('a.pl.insertClips', { n: refs.length }));
  setU('sel', r.clips.map(c => c.id));
  return true;
}

/** True when `b` changes nothing of `a` that the grid draws (a fader or routing move repaints no clip). */
function sameDrawnTrack(a: Track | undefined, b: Track): boolean {
  return !!a && a.name === b.name && a.color === b.color && a.muted === b.muted && a.solo === b.solo && a.arm === b.arm && a.h === b.h && !a.grouped === !b.grouped && !a.collapsed === !b.collapsed && a.input?.ch === b.input?.ch && !a.input?.stereo === !b.input?.stereo && a.input?.synthMs === b.input?.synthMs && (a.icon ?? null) === (b.icon ?? null);
}
/** Same for a channel: pattern clips show its notes' rows (kind, root) and an icon (name, instrument), not its knobs. */
function sameDrawnChannel(a: Channel | undefined, b: Channel): boolean {
  return !!a && a.name === b.name && a.kind === b.kind && a.root === b.root && slides(a) === slides(b) && a.func?.glide === b.func?.glide && (a.kind !== 'sample' || (b.kind === 'sample' && a.source === b.source));
}

/** `cb`: a comp region boundary (`bnd` = its index in `boundaries(comp.regions)`). */
/** `head`: on the clip's name bar (the top CLIP_HEAD px). */
/** `warp`: a warp pin under the pointer (its index in `Clip.warp`); drag re-times around it. */
interface Hit { c: Clip; edge: 'l' | 'r' | 'fi' | 'fo' | 'cb' | 'menu' | 'delete' | null; bnd?: number; head?: boolean; warp?: number }
/** Height (px) of a clip's name bar. */
const CLIP_HEAD = 15;
/** Trim zone of a clip's edge (px): this far inside the clip, and this far outside it. Together
 *  14 px, about what REAPER / Ableton give an edge; 6 px inside alone was hard to hit. */
const EDGE_IN = 8, EDGE_OUT = 6;
const CLIP_BODY_EDGE_IN = 12;
/** A take lane under a track. `cb` = comp beat under the pointer. */
interface LaneHit extends TakeRow { ti: number; k: number; take: Take; cb: number }

/** The shortest and tallest a lane gets (Alt+wheel, the vertical zoom scrollbar). */
const LANE_H_MIN = 28, LANE_H_MAX = 220;

export function Playlist() {
  let scrollEl!: HTMLDivElement, gridEl!: HTMLDivElement, gridCv!: HTMLCanvasElement, fadeCv!: HTMLCanvasElement, rulerCv!: HTMLCanvasElement;
  let phGrid!: HTMLDivElement, phRuler!: HTMLDivElement;
  let mkCv: HTMLCanvasElement | undefined, mkRow: HTMLDivElement | undefined;
  /** The tempo lane's canvas and its head cell's live BPM readout (updated from the draw loop). */
  let tpCv: HTMLCanvasElement | undefined, tpNowEl: HTMLElement | undefined;
  /** The tempo point under the pointer (brighter); the strip's value axis, frozen while a drag moves so the curve does not rescale under the pointer. */
  const [tpHover, setTpHover] = createSignal<number | null>(null);
  let tpDragScale: { lo: number; hi: number } | null = null;
  /** A marker being dragged (not sent until it is let go: Esc puts it back) and the one under the pointer. */
  const [mkDrag, setMkDrag] = createSignal<{ id: Id; at: number } | null>(null);
  const [mkHover, setMkHover] = createSignal<Id | null>(null);
  /** The markers as drawn: a dragged one at its new place. */
  const shownMarkers = (): Marker[] | undefined => {
    const ms = rawOf(S.project).markers, d = mkDrag();
    if (!ms || !d) return ms;
    return ms.map(m => (m.id === d.id ? { ...m, at: d.at } : m)).sort((a, b) => a.at - b.at || a.id - b.id);
  };
  const [vw, setVw] = createSignal(800), [vh, setVh] = createSignal(400);
  const [scroll, setScroll] = createSignal({ x: 0, y: 0 });

  /** per track: the comp whose take lanes are open below it */
  /** per lane: the height it is drawn at (a sub-track of a folded group is a thin strip, lib/trackGroups) */
  const laneHs = createMemo(() => laneHeights(S.project.tracks), { equals: sameNums });
  const folded = createMemo(() => foldedLanes(S.project.tracks), { equals: (a: boolean[], b: boolean[]) => a.length === b.length && a.every((x, i) => x === b[i]) });
  /** per lane: its place in a track group, for the header (indent, fold arrow, strip) */
  const laneGroups = createMemo((): LaneGroup[] => {
    const ts = S.project.tracks, heads = groupHeads(ts), f = folded(), subs = new Array<number>(ts.length).fill(0);
    for (let i = 0; i < ts.length; i++) if (isSub(ts, i)) subs[heads[i]]++;
    return ts.map((_, i) => ({ sub: isSub(ts, i), subs: subs[i], folded: f[i], head: heads[i], last: isSub(ts, i) && !isSub(ts, i + 1) }));
  }, { equals: (a: LaneGroup[], b: LaneGroup[]) => a.length === b.length && a.every((x, i) => x.sub === b[i].sub && x.subs === b[i].subs && x.folded === b[i].folded && x.head === b[i].head && x.last === b[i].last) });
  // a folded lane keeps its take lanes closed
  const rows = createMemo(() => { const f = folded(); return S.project.tracks.map((_, i) => (f[i] ? null : takeRow(i))); });
  const tops = createMemo(() => {
    const t: number[] = [], rs = rows(), hs = laneHs(); let y = 0;
    S.project.tracks.forEach((_, i) => { t.push(y); y += hs[i] + (rs[i]?.comp.takes.length ?? 0) * LANE_H; });
    t.push(y); return t;
  });
  /** `P` as the grid draws it: lanes at the heights they are shown at (the same project when no group is folded). */
  /** The rows each one-sound track shows its notes on; `heldRows` keeps one lane still while a note is dragged on it. */
  let noteRows: (LaneRows | null)[] = [], heldRows: { ti: number; rows: LaneRows } | null = null;
  const viewOf = (P: Project): Project => {
    const hs = laneHs(); let ts: Track[] | null = null;
    P.tracks.forEach((t, i) => { if (hs[i] !== undefined && hs[i] !== t.h) (ts ??= P.tracks.slice())[i] = { ...t, h: hs[i] }; });
    return ts ? { ...P, tracks: ts } : P;
  };
  const [bndHover, setBndHover] = createSignal<{ clipId: Id; i: number } | null>(null);
  // dragging a lane header: past a few px it lifts; the line shows the gap it lands in, the view
  // scrolls at its top and bottom edge, Esc puts it back
  let clearLanePreview: (() => void) | undefined;
  laneDragStart = (e, from) => {
    const col = (e.currentTarget as HTMLElement).closest<HTMLElement>('.lanesCol');
    if (!col) return;
    const y0 = e.clientY, initialScroll = scrollEl.scrollTop;
    let preview: ReturnType<typeof rowPreview> | undefined;
    let lastScroll = scrollEl.scrollTop, lastX = scrollEl.scrollLeft;
    const clearPreview = () => { preview?.remove(); preview = undefined; };
    clearLanePreview = clearPreview;
    const animate = motionOK();
    let lifted = false, cancelled = false, to = from;
    const run = (ev: PointerEvent) => {
      if (cancelled || !col.isConnected) return;
      if (!lifted) { if (Math.abs(ev.clientY - y0) < 5) return; lifted = true; dragCursor('grabbing'); }
      const y = ev.clientY - col.getBoundingClientRect().top, ts = tops(), n = S.project.tracks.length;
      // the gap nearest the pointer: 0 = above the first lane, n = below the last
      let gap = 0;
      for (let k = 1; k <= n; k++) if (Math.abs(ts[k] - y) < Math.abs(ts[gap] - y)) gap = k;
      to = gap > from ? gap - 1 : gap;
      if (lastScroll !== scrollEl.scrollTop || lastX !== scrollEl.scrollLeft) {
        clearPreview(); lastScroll = scrollEl.scrollTop; lastX = scrollEl.scrollLeft;
      }
      if (animate) {
        preview ??= rowPreview([...col.querySelectorAll<HTMLElement>(':scope > .trackBlock')], gridCv, scrollEl);
        preview.move(from, to, clamp(ev.clientY - y0 + scrollEl.scrollTop - initialScroll, -ts[from], ts[n] - ts[from + 1]));
      }
      setLaneDrag({ from, to, y: ts[gap] });
      say(to === from ? tl('a.pl.dragTrackSame') : tl('a.pl.dragTrackTo', { name: S.project.tracks[from].name, n: to + 1 }));
    };
    const es = edgeScroller(() => scrollEl.getBoundingClientRect(), (_dx, dy) => { const b = scrollEl.scrollTop; scrollEl.scrollTop += dy; return scrollEl.scrollTop !== b; }, run, { y: true });
    const esc = escCancels(() => lifted, () => { cancelled = true; clearPreview(); setLaneDrag(null); es.stop(); dragCursor(null); say(tl('a.pl.dragTrackCancel')); });
    track(ev => { run(ev); if (lifted) es.move(ev); }, ev => {
      clearPreview(); clearLanePreview = undefined; esc.off();
      es.stop();
      if (lifted) dragCursor(null);
      setLaneDrag(null);
      if (ev.type === 'pointerup' && lifted && !cancelled && to !== from) A.moveTrackTo(from, to);
    });
  };
  onCleanup(() => { clearLanePreview?.(); laneDragStart = null; });
  effect(() => { geom.tops = tops(); });
  // recording starts: make sure the armed track is on screen (a tall mixer can hide it)
  watch(() => S.transport.rec && U.playing, rec => {
    if (!rec || !scrollEl) return;
    const r = recTarget(S.project, U.start, recUntil(S.project)), i = r === 'new' ? S.project.tracks.length - 1 : r; if (i < 0) return;
    const y0 = tops()[i], y1 = y0 + laneHs()[i], top = scrollEl.scrollTop, vis = scrollEl.clientHeight - 30;
    if (y0 < top || y1 > top + vis) scrollEl.scrollTop = Math.max(0, y0 - 10);
  }, { defer: true });
  // something made off screen (an automation clip): scroll its track, and its start, into view
  // (next frame: a new bottom track has to be laid out before the view can scroll to it)
  watch(revealReq, r => requestAnimationFrame(() => {
    if (!r || !scrollEl || !S.project.tracks[r.track]) return;
    const y0 = tops()[r.track], y1 = y0 + laneHs()[r.track], top = scrollEl.scrollTop, vis = scrollEl.clientHeight - 30;
    if (y0 < top || y1 > top + vis) scrollEl.scrollTop = Math.max(0, y1 - vis + 10);
    const x = r.beat * U.bw, left = scrollEl.scrollLeft, w = scrollEl.clientWidth - U.headW;
    if (x < left || x > left + w - 40) scrollEl.scrollLeft = Math.max(0, x - 40);
    syncScroll();
  }), { defer: true });
  // the marker strip shows above the ruler while the song has markers; the tempo lane sits
  // between them when the user shows it, or while the song has a tempo map (lib/tempoLane)
  const mkH = () => (S.project.markers?.length ? MARKER_H : 0);
  const tpH = () => (tpOn() ? TEMPO_H : 0);
  // a strip that leaves (its last point deleted, the setting off) gets no pointerleave: drop its hover
  watch(tpOn, on => { if (!on) setTpHover(null); }, { defer: true });
  const rulerEnd = () => RULER_H + mkH() + tpH();
  const rowH = () => rulerEnd() + clashStripH();
  effect(() => { geom.top = rowH(); });
  const gridW = () => TOTAL * U.bw;
  const gridH = () => tops()[tops().length - 1];
  const cw = () => Math.max(1, Math.min(vw() - U.headW, gridW()));
  const ch = () => Math.max(1, Math.min(vh() - rowH(), gridH()));
  const editable = () => U.tool === 'draw' || U.tool === 'paint' || U.tool === 'select';
  const toolCursor = () => ({ draw: 'crosshair', paint: 'copy', erase: 'not-allowed', mute: 'pointer', slip: 'default', slice: 'col-resize', select: 'crosshair' })[U.tool];

  let dirtyGrid = true, dirtyFade = true, dirtyRuler = true, dirtyOv = true, lastRecV = -1, lastPhX = -1, fontEpoch = 0, themeEpoch = -1, lastDpr = 0;
  /** Where the grid canvases sit in grid coordinates (see playlistTile.ts); null = redraw all. */
  let tile: Tile | null = null, rulerTile: Tile | null = null;
  /**
   * Parts of the grid to repaint (grid coordinates) when not all of it is dirty: the old and new
   * place of each clip an edit moved, the clips whose selection changed. A drag on a big song
   * repaints a few clips per frame instead of the whole view with every waveform in it.
   */
  let damage: Rect[] = [];
  // Scale grid and overlay together until zoom settles or the tile no longer covers the view.
  let zoomed = false, stretched = false, tileBw = 0, zoomAt = 0;
  /**
   * A zoom waiting for the next frame: zoom and scroll are applied together right before that
   * frame paints. Applied in the input handler, the webview could show a frame between the two
   * (WebKitGTK does not align wheel events with frames): the new scroll over the canvases still
   * painted at the old zoom, so the view jumped sideways and back on every wheel step (#160).
   * Several wheel steps in one frame add up here.
   */
  let pendingView: { bw: number; x: number; y: number } | null = null;
  /** The view as it will be on the next frame (a queued zoom included). */
  const viewNow = () => pendingView ?? { bw: U.bw, x: scrollEl.scrollLeft, y: scrollEl.scrollTop };
  const queueView = (bw: number, x: number, y: number) => { pendingView = { bw, x: Math.max(0, x), y: Math.max(0, y) }; };
  const applyView = () => {
    const v = pendingView; if (!v) return;
    pendingView = null;
    if (v.bw !== U.bw) setU('bw', v.bw);
    scrollEl.scrollLeft = v.x; scrollEl.scrollTop = v.y;
    setScroll({ x: scrollEl.scrollLeft, y: scrollEl.scrollTop });
  };
  const ZOOM_SETTLE_MS = 90;
  // Local to this Playlist. Clip moves and scrolling reuse the same source and preview data.
  let lookups: ReturnType<typeof gridLookups> | undefined;
  /** The icon a lane header shows when its track has none and its name says nothing: its clips' (one pass per arrangement edit). */
  const laneIcons = createMemo((): (string | null)[] => { arrVersion(); return laneAutoIcons(rawOf(S.project)); },
    { equals: (a, b) => a.length === b.length && a.every((x, i) => x === b[i]) });
  /** The automation clip under the pointer, and the point / tension handle there. */
  const [envHover, setEnvHover] = createSignal<NonNullable<View['env']> | null>(null);
  // what the grid canvas depends on (not mixer state), split so a zoom does not re-walk every clip.
  // The view's size is not here either: `planTile` asks for a full paint only when the tile's size changes.
  // Scrolling is not here: the canvases scroll with the content and redraw only strips (`draw`)
  effect(() => { U.snap; U.tool; S.transport.rec; S.project.bpm; peaksVersion(); dirtyGrid = true; });
  const compTempo = createMemo(() => S.project.comps?.length && S.project.tempoPoints?.length
    ? tempoClock(S.project.tempoPoints, S.project.bpm) : undefined);
  watch(compTempo, () => { dirtyGrid = true; }, { defer: true });
  // back from the Mix view: paint everything again (a webview may have dropped the hidden canvases' pixels)
  effect(() => { if (!U.mixView) { dirtyGrid = dirtyFade = dirtyRuler = dirtyOv = true; tile = null; } });
  // a zoom step is handled in `draw`: a full paint, or the tile stretched until the zoom settles
  watch(() => U.bw, () => { zoomed = true; }, { defer: true });
  // the loop range is shaded on the overlay: moving it repaints no clip
  effect(() => { S.project.loop?.a; S.project.loop?.b; dirtyFade = true; });
  effect(() => { for (const t of S.project.tracks) { t.h; t.arm; t.color; } laneHs(); dirtyGrid = true; });
  /** The clip's box in grid coordinates (with its ring), or null when it is drawn beyond it (comps open take lanes). */
  const clipBox = (c: Clip, P: { tracks: Track[] }): Rect | null => {
    if (c.kind === 'comp') return null;
    const tr = P.tracks[c.track], t = tops(); if (!tr || t[c.track] == null) return null;
    // exactly the rows the clip is drawn on (top + 1 … top + h − 1): rounded out to device pixels the
    // box still ends inside its own lane, so a repaint never cuts through a clip of the lane above or
    // below (which chained, clip by clip, into a repaint of the whole view)
    return { x: c.start * U.bw - 2, y: t[c.track] + 1, w: Math.max(3, c.len * U.bw - 1) + 4, h: (laneHs()[c.track] ?? tr.h) - 2 };
  };
  const damageClip = (c: Clip | undefined, P: { tracks: Track[] }) => {
    if (!c) return;
    const r = clipBox(c, P);
    if (r) damage.push(r); else dirtyGrid = true;
  };
  // A move can change stacking badges anywhere on the same lane. Repaint the full
  // width of affected lanes, even when the moved clip itself is outside the tile.
  const overlaps = new OverlapCache();
  const fadeTracks = new Set<number>();
  const damageMove = (prev: Clip | undefined, next: Clip | undefined, p: Project) => {
    overlaps.change(prev, next);
    if (prev) fadeTracks.add(prev.track);
    if (next) fadeTracks.add(next.track);
    damageClip(prev, p);
    damageClip(next, p);
  };
  // selection: only the clips whose state changed are repainted
  let drawnSel = new Set<Id>();
  effect(() => {
    const next = new Set<Id>(U.sel);
    const changed: Id[] = [];
    for (const id of next) if (!drawnSel.has(id)) changed.push(id);
    for (const id of drawnSel) if (!next.has(id)) changed.push(id);
    drawnSel = next;
    if (!changed.length) return;
    if (changed.length > 64) { dirtyGrid = true; return; }
    const P = rawOf(S.project), ids = new Set(changed);
    for (const c of P.clips) if (ids.has(c.id)) {
      damageClip(c, P);
      if (c.kind === 'audio' || c.kind === 'comp') fadeTracks.add(c.track);
    }
  });
  /**
   * Patterns edited since the last frame → their length before the edit. A note edit repaints only
   * the clips that show the pattern (their boxes change only when its length does: checked in `draw`,
   * after the edit is applied) instead of every clip in view on each frame of a piano-roll drag.
   */
  const editedPats = new Map<Id, number | null>();
  /** Patterns whose cached previews/icons need refreshing in `lookups` on the next draw. */
  const dirtyLookupPats = new Set<Id>();
  // clip edits: the old and the new box of each clip; pattern edits: the clips of that pattern;
  // edits of fields the grid does not draw (a fader, a channel's knobs): nothing; anything else redraws the view
  onCleanup(onArrangementChange((ops, before, changedClips) => {
    if (changedClips) {
      if (lookups) lookups.clipsDirty = true;
      dirtyOv = true;
      for (const clip of changedClips) damageMove(clip.before, clip.after, before);
      return;
    }
    if (!ops) { overlaps.clear(); dirtyGrid = dirtyFade = dirtyOv = true; lookups = undefined; editedPats.clear(); dirtyLookupPats.clear(); return; }
    // A single clip drag needs one lookup, not an id table for the entire project.
    let byId: Map<Id, Clip> | undefined;
    const change = (id: Id, next?: Clip) => {
      const prev = byId ? byId.get(id) : before.clips.find(c => c.id === id);
      damageMove(prev, next, before);
    };
    for (const op of ops) {
      if (op.op === 'putClips' || op.op === 'removeClips') {
        if (lookups) lookups.clipsDirty = true;
        dirtyOv = true;
        if ((op.op === 'putClips' ? op.clips : op.ids).length > 1 || ops.length > 1)
          byId ??= new Map(before.clips.map(c => [c.id, c]));
        if (op.op === 'putClips') for (const c of op.clips) change(c.id, c);
        else for (const id of op.ids) change(id);
      }
      else if (op.op === 'putPattern') {
        dirtyLookupPats.add(op.pattern.id);
        const was = before.patterns.find(x => x.id === op.pattern.id);
        if (!was) continue; // a new pattern: no clip shows it yet
        // A 4 → 8 → 4 round trip can trim an eight-beat loop. Keep a null
        // marker once lengths diverge, or a batch hides intermediate lengths.
        const first = editedPats.get(was.id);
        if (first === undefined) editedPats.set(was.id, was.len);
        else if (first !== was.len || ops.length > 1) editedPats.set(was.id, null);
        for (const c of before.clips) if (c.kind === 'pat' && c.ref === was.id) damageClip(c, before);
      }
      else if (op.op === 'putTrack' && sameDrawnTrack(before.tracks.find(x => x.id === op.track.id), op.track)) continue;
      else if (op.op === 'putChannel' && op.index == null && sameDrawnChannel(before.channels?.find(x => x.id === op.channel.id), op.channel)) continue;
      else { overlaps.clear(); dirtyGrid = dirtyFade = dirtyOv = true; lookups = undefined; dirtyLookupPats.clear(); }
    }
  }));
  watch(() => prefs().clipIcons, () => { dirtyGrid = true; }, { defer: true });
  effect(() => {
    for (const k in S.audition) void S.audition[k];
    for (const k in S.stretching) void S.stretching[k];
    for (const k in S.missing) void S.missing[k];
    U.compSel?.from; U.compSel?.to; U.compSel?.clipId; rows(); bndHover(); dirtyGrid = true;
  });
  // envelope focus and point selection: only the automation clips involved are repainted
  let envDrawn: Id[] = [];
  effect(() => {
    const hv = envHover(), sel = U.autoSel, ids: Id[] = [];
    if (hv) ids.push(hv.clip);
    if (sel) { ids.push(sel.clip); void [...sel.idx]; }
    const P = rawOf(S.project), all = new Set([...envDrawn, ...ids]);
    for (const c of P.clips) if (all.has(c.id)) damageClip(c, P);
    envDrawn = ids;
  });
  effect(() => { U.bw; U.start; S.project.loop?.a; S.project.loop?.b; cw(); dirtyRuler = true; });
  effect(() => { for (const m of S.project.markers ?? []) { void m.at; void m.name; void m.color; } mkDrag(); mkHover(); dirtyRuler = true; });
  // the tempo lane: the map, the base tempo it hangs from, the hover focus and the frozen drag axis
  effect(() => {
    for (const p of tpShown()) { void p.beat; void p.bpm; void p.ramp; }
    S.project.bpm; tpHover();
    dirtyRuler = true;
  });

  /** The grid view of one frame; `at` places it on a region of the tile (tile-local CSS px). */
  const frameView = (): View => ({
    offX: 0, offY: 0, W: 0, H: 0, bw: U.bw, snap: U.snap, spb: 60 / S.project.bpm, tops: tops(), sel: new Set(U.sel), editable: editable(), recArmedBg: S.transport.rec, env: envHover(), autoSel: U.autoSel ? { clip: U.autoSel.clip, idx: [...U.autoSel.idx] } : null,
    rows: rows().map(r => r && { clip: rawOf(r.clip), comp: rawOf(r.comp) }), laneH: LANE_H, audition: { ...S.audition }, stretching: { ...S.stretching }, missing: { ...S.missing }, compSel: U.compSel ? { ...U.compSel } : null, bndHover: bndHover(), compTempo: compTempo(), noteRows,
  });
  const at = (v: View, t: Tile, r: Rect): View => ({ ...v, offX: t.x + r.x, offY: t.y + r.y, W: r.w, H: r.h });
  /** Draws the grid into `r` of the grid canvas only (clipped to whole device pixels: nothing is painted twice). */
  const paintGrid = (g: CanvasRenderingContext2D, v: View, t: Tile, r: Rect, dpr: number, rec: typeof recState | null) => {
    // the transform of a full paint, clipped to the region: a region repaint matches it pixel for pixel
    g.save();
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.beginPath(); g.rect(r.x, r.y, r.w, r.h); g.clip();
    g.fillStyle = T.grid; g.fillRect(r.x, r.y, r.w, r.h);
    drawGrid(g, { ...at(v, t, r), orgX: t.x, orgY: t.y, dpr }, viewOf(rawOf(S.project)), rec, lookups ??= gridLookups(rawOf(S.project)));
    g.restore();
  };
  /**
   * Grows damaged boxes over every clip they touch (until none cuts through one): a repaint edge
   * through a clip's rounded corner antialiases a few levels off a full paint, an edge on the
   * lane background never does.
   */
  const closeOverClips = (rs: Rect[], tile: Tile): Rect[] => {
    const P = viewOf(rawOf(S.project)), t = tops(), bw = U.bw;
    // Only visible damage needs expanding. Large selections already require a full paint.
    const out = rs.filter(r => r.x < tile.x + tile.w && r.x + r.w > tile.x && r.y < tile.y + tile.h && r.y + r.h > tile.y);
    if (out.length > MAX_DAMAGE_RECTS || !out.length) return out;
    const byTrack = trackClipsOf(lookups ??= gridLookups(P), P);
    for (let pass = 0; pass < 4; pass++) {
      let grew = false;
      let minY = Infinity, maxY = -Infinity;
      for (let i = 0; i < out.length; i++) {
        if (out[i].y < minY) minY = out[i].y;
        const ry1 = out[i].y + out[i].h;
        if (ry1 > maxY) maxY = ry1;
      }
      for (let ti = 0; ti < P.tracks.length; ti++) {
        const tr = P.tracks[ti]; if (!tr || t[ti] == null) continue;
        const y0 = t[ti] + 1, y1 = y0 + tr.h - 2;
        if (y1 <= minY || y0 >= maxY) continue;
        const list = byTrack[ti];
        if (!list) continue;
        for (let ci = 0; ci < list.length; ci++) {
          const c = list[ci];
          const x0 = c.start * bw - 2, x1 = x0 + Math.max(3, c.len * bw - 1) + 4;
          for (let ri = 0; ri < out.length; ri++) {
            const r = out[ri];
            if (x1 <= r.x || x0 >= r.x + r.w || y1 <= r.y || y0 >= r.y + r.h) continue;
            if (x0 >= r.x && x1 <= r.x + r.w && y0 >= r.y && y1 <= r.y + r.h) continue;
            const nx = Math.min(r.x, x0), ny = Math.min(r.y, y0);
            r.w = Math.max(r.x + r.w, x1) - nx; r.h = Math.max(r.y + r.h, y1) - ny; r.x = nx; r.y = ny;
            grew = true;
          }
        }
      }
      if (!grew) break;
    }
    return out;
  };
  /** Follow playback: scrolls before anything is drawn, so grid, ruler and playhead change in one frame. */
  const follow = (b: number) => {
    if (!U.follow || followHold || !tele.frame.playing || b < 0) return;
    const sl = scrollEl.scrollLeft, to = followScroll(b * U.bw, sl, cw());
    if (to === sl) return;
    scrollEl.scrollLeft = to;
    // the scroll event comes a frame later: the overview follows now
    setScroll({ x: scrollEl.scrollLeft, y: scrollEl.scrollTop });
  };

  let flashOn = false;
  const draw = (now: number) => {
    applyView();
    if (U.mixView) return; // under the Mix view: nothing to paint (following catches up on the way back)
    const recActive = recState.active && tele.frame.playing;
    if (recActive && recState.version !== lastRecV) { dirtyGrid = true; lastRecV = recState.version; }
    else if (!recActive && lastRecV !== -1) { dirtyGrid = true; lastRecV = -1; }
    const dpr = window.devicePixelRatio || 1;
    if (fontEpoch !== fonts.epoch || themeEpoch !== theme.epoch || dpr !== lastDpr) { fontEpoch = fonts.epoch; themeEpoch = theme.epoch; lastDpr = dpr; dirtyGrid = dirtyRuler = dirtyOv = true; }
    if (dirtyLookupPats.size) {
      if (lookups) {
        const P = rawOf(S.project);
        for (const id of dirtyLookupPats) refreshLookupPattern(lookups, P.patterns.find(x => x.id === id), id);
      }
      dirtyLookupPats.clear();
    }
    if (editedPats.size) {
      const P = rawOf(S.project);
      for (const [id, len] of editedPats) {
        const p = P.patterns.find(x => x.id === id);
        if (!p) { overlaps.clear(); dirtyGrid = dirtyFade = dirtyOv = true; continue; }
        if (p.len === len) continue;
        overlaps.clear();
        // its clips followed the new length: their new boxes, the fades and the overview too
        dirtyFade = dirtyOv = true;
        for (const c of P.clips) if (c.kind === 'pat' && c.ref === id) damageClip(c, P);
      }
      editedPats.clear();
    }
    if (dirtyGrid || damage.length) {
      // a note above or below what a lane showed moves its other notes too: repaint the lane
      const P = rawOf(S.project), tp = tops(), hs = laneHs();
      noteRows = P.tracks.map((_, ti) => {
        const now = trackInstrument(P, ti) == null ? null : heldRows?.ti === ti ? heldRows.rows : laneRows(P, ti), was = noteRows[ti];
        if ((now && `${now.hits}${now.lo}-${now.hi}`) !== (was && `${was.hits}${was.lo}-${was.hi}`) && tp[ti] != null) damage.push({ x: 0, y: tp[ti] + 1, w: gridW(), h: (hs[ti] ?? 0) - 2 });
        return now;
      });
    }
    const beat = curBeat();
    follow(beat);
    const sx = scrollEl.scrollLeft, sy = scrollEl.scrollTop, W = cw(), H = ch();
    if (zoomed) {
      zoomed = false; zoomAt = now;
      if (tile && tileBw && !dirtyGrid) stretched = true; else dirtyGrid = true;
    }
    if (stretched && tile) {
      const k = U.bw / tileBw, x0 = tile.x * k, x1 = (tile.x + tile.w) * k;
      const covers = x0 <= sx + 0.5 && (x1 >= sx + W - 0.5 || x1 >= gridW() - 1) && tile.y <= sy + 0.5 && (tile.y + tile.h >= sy + H - 0.5 || tile.y + tile.h >= gridH() - 1);
      if (dirtyGrid || damage.length || !covers || k > 2 || k < 0.5 || now - zoomAt > ZOOM_SETTLE_MS) { stretched = false; dirtyGrid = true; }
      else {
        // the same pixels at the new zoom; ruler, overview and playhead are cheap and stay exact
        gridCv.style.transform = fadeCv.style.transform = `translate(${x0}px, ${tile.y}px) scaleX(${k})`;
        const rt: Tile = { x: snapPx(Math.max(0, sx - 96), dpr), y: 0, w: Math.min(gridW(), W + 192), h: 26 };
        paintRuler(rt, dpr);
        if (dirtyOv) { dirtyOv = false; bumpOv(); }
        placePlayhead(beat);
        updateTpHead(beat);
        return;
      }
    }
    const plan = planTile(dirtyGrid ? null : tile, sx, sy, W, H, gridW(), gridH(), dpr);
    const t = plan.tile, moved = !tile || t.x !== tile.x || t.y !== tile.y || t.w !== tile.w || t.h !== tile.h;
    const rects = plan.full ? [] : damageRects(damage.length ? closeOverClips(damage, t) : damage, t, dpr);
    const full = plan.full || rects === null;
    damage = [];
    if (full || moved || rects!.length) {
      const rec = recActive ? recState : null, v = frameView();
      if (full) fitCanvas(gridCv, t.w, t.h);
      const g = gridCv.getContext('2d')!;
      if (full) { paintGrid(g, v, t, { x: 0, y: 0, w: t.w, h: t.h }, dpr, rec); tileBw = U.bw; }
      else {
        if (moved) {
          // The grid is opaque and paintGrid replaces the exposed strips. Use source-over:
          // Chromium can clear the source before a self-blit with the "copy" operator.
          g.save();
          g.resetTransform();
          g.drawImage(gridCv, Math.round(plan.dx * dpr), Math.round(plan.dy * dpr));
          g.restore();
          for (const r of plan.strips) paintGrid(g, v, t, r, dpr, rec);
        }
        for (const r of rects!) paintGrid(g, v, t, r, dpr, rec);
      }
      dirtyGrid = false;
      if (full || moved) {
        gridCv.style.width = fadeCv.style.width = t.w + 'px';
        gridCv.style.height = fadeCv.style.height = t.h + 'px';
        gridCv.style.transform = fadeCv.style.transform = `translate(${t.x}px, ${t.y}px)`;
        dirtyFade = true;
      }
      tile = t;
    }
    // clips a pattern-length change resized (#245): the overlay fades their outline out
    const fl = followFlash(), flashK = fl ? 1 - (now - fl.at) / FOLLOW_FLASH_MS : 0;
    if (flashK > 0 || flashOn) { dirtyFade = true; flashOn = flashK > 0; }
    if (dirtyFade || fadeTracks.size) {
      const P = viewOf(rawOf(S.project)), v = frameView();
      let y = 0, end = t.h;
      if (!dirtyFade) {
        y = t.h; end = 0;
        for (const i of fadeTracks) {
          const top = v.tops[i], track = P.tracks[i];
          if (!track || top == null) { y = 0; end = t.h; break; }
          y = Math.min(y, Math.max(0, top - t.y));
          end = Math.max(end, Math.min(t.h, top + track.h - t.y));
        }
      }
      dirtyFade = false;
      fadeTracks.clear();
      if (end > y) {
        fitCanvas(fadeCv, t.w, t.h);
        const g = fadeCv.getContext('2d')!;
        const a = Math.floor(y * dpr), b = Math.ceil(end * dpr);
        g.save();
        g.setTransform(1, 0, 0, 1, 0, a);
        if (a > 0 || b < fadeCv.height) { g.beginPath(); g.rect(0, 0, fadeCv.width, b - a); g.clip(); }
        g.clearRect(0, 0, fadeCv.width, b - a);
        g.scale(dpr, dpr);
        const fv = at(v, t, { x: 0, y: a / dpr, w: t.w, h: (b - a) / dpr });
        if (P.loop) { g.fillStyle = rgba(accent.color, 0.05); g.fillRect(P.loop.a * U.bw - t.x, 0, (P.loop.b - P.loop.a) * U.bw, Math.min(fv.H, gridH() - fv.offY)); }
        drawFades(g, fv, P);
        drawOverlaps(g, fv, P, overlaps.read(P.clips));
        if (fl && flashK > 0) drawFollowFlash(g, fv, P, fl.ids, fl.stopped, Math.min(1, flashK * 1.5));
        g.restore();
      }
    }
    // the ruler is cheap: redrawn whole whenever its tile moves
    if (dirtyRuler || !rulerTile || rulerTile.x !== t.x || rulerTile.w !== t.w) paintRuler(t, dpr);
    if (dirtyOv) { dirtyOv = false; bumpOv(); }
    placePlayhead(beat);
    updateTpHead(beat);
  };
  const paintRuler = (t: Tile, dpr: number) => {
    dirtyRuler = false;
    rulerTile = t;
    fitCanvas(rulerCv, t.w, RULER_H);
    const g = rulerCv.getContext('2d')!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawRuler(g, t.x, t.w, U.bw, S.project.loop, U.start, RULER_H, sigShown());
    const ms = shownMarkers();
    drawMarkerTicks(g, t.x, t.w, ms, U.bw, RULER_H);
    drawSigChips(g, t.x, t.w, U.bw, sigShown(), sigHover());
    rulerCv.style.width = t.w + 'px';
    rulerCv.style.transform = `translateX(${t.x}px)`;
    if (tpCv && tpOn()) {
      const sc = tpDragScale ?? tempoScale(tpShown(), S.project.bpm);
      fitCanvas(tpCv, t.w, TEMPO_H);
      const tg = tpCv.getContext('2d')!;
      tg.setTransform(dpr, 0, 0, dpr, 0, 0);
      drawTempoLane(tg, t.x, t.w, tpShown(), S.project.bpm, U.bw, tempoGeom(U.bw, TEMPO_H, sc.lo, sc.hi), tpHover());
      tpCv.style.width = t.w + 'px';
      tpCv.style.transform = `translateX(${t.x}px)`;
    }
    if (!mkCv) return;
    if (!ms?.length) return;
    fitCanvas(mkCv, t.w, MARKER_H);
    const mg = mkCv.getContext('2d')!;
    mg.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawMarkers(mg, t.x, t.w, markerBoxes(ms, U.bw), mkDrag()?.id ?? mkHover(), MARKER_H, new Set(ms.filter(m => isDropName(m.name)).map(m => m.id)), new Map(ms.map(m => [m.id, markerColor(m)])));
    mkCv.style.width = t.w + 'px';
    mkCv.style.transform = `translateX(${t.x}px)`;
  };
  /** The playhead lives in grid coordinates like the canvases: it scrolls with them. */
  const placePlayhead = (beat: number) => {
    const x = Math.max(0, beat) * U.bw;
    if (x !== lastPhX) {
      lastPhX = x;
      phGrid.style.transform = phRuler.style.transform = `translateX(${x}px)`;
    }
  };
  /** The head cell's live BPM: what the map plays at the playhead (the draw loop runs per frame). */
  const updateTpHead = (beat: number) => {
    if (!tpNowEl || !tpOn()) return;
    const txt = bpmAt(tpShown(), S.project.bpm, Math.max(0, beat)).toFixed(2);
    if (tpNowEl.textContent !== txt) tpNowEl.textContent = txt;
  };

  onMount(() => {
    geom.grid = gridEl; geom.scroll = scrollEl;
    const ro = new ResizeObserver(() => { setVw(scrollEl.clientWidth); setVh(scrollEl.clientHeight); });
    ro.observe(scrollEl);
    const onScroll = () => setScroll({ x: scrollEl.scrollLeft, y: scrollEl.scrollTop });
    scrollEl.addEventListener('scroll', onScroll, { passive: true });
    scrollEl.addEventListener('wheel', onWheel, { passive: false });
    gridCv.style.transformOrigin = fadeCv.style.transformOrigin = '0 0';
    const stop = addFrameTask(draw);
    onCleanup(() => { ro.disconnect(); stop(); scrollEl.removeEventListener('scroll', onScroll); scrollEl.removeEventListener('wheel', onWheel); });
  });

  // the user moved the view while playing: stop following until the next Play (no tug of war)
  let followHold = false;
  const holdFollow = () => {
    if (!U.follow || !U.playing || followHold) return;
    followHold = true; say(tl('a.pl.followPaused'));
  };
  watch(() => U.playing, p => { if (p) followHold = false; });
  watch(() => U.follow, f => { if (f) followHold = false; }, { defer: true });
  // ---------- wheel ----------
  const onWheel = (e: WheelEvent) => {
    if (!e.ctrlKey && !e.metaKey && !e.altKey && (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY))) holdFollow();
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault(); holdFollow();
      const r = scrollEl.getBoundingClientRect(), mx = e.clientX - r.left - U.headW;
      const v = viewNow(), beat = (v.x + mx) / v.bw;
      const bw = clamp(v.bw * (e.deltaY < 0 ? 1.15 : 1 / 1.15), A.BW_MIN, A.BW_MAX);
      queueView(bw, beat * bw - mx, v.y);
    } else if (e.altKey) {
      e.preventDefault();
      const d = e.deltaY < 0 ? 6 : -6;
      wheelEdit('heights', tl('a.pl.trackHeights'), S.project.tracks.map(t => ({ op: 'putTrack', track: { ...plain(t), h: clamp(t.h + d, LANE_H_MIN, LANE_H_MAX) } }) as Op));
    }
  };

  // ---------- view navigation: pan, edge auto-scroll, zoom ----------
  /** The clip area on screen (client px): the view without the track headers, the ruler and the scrollbar. */
  const viewRect = () => {
    const r = scrollEl.getBoundingClientRect();
    return { left: r.left + U.headW, top: r.top + rowH(), right: r.left + scrollEl.clientWidth, bottom: r.top + scrollEl.clientHeight };
  };
  const syncScroll = () => setScroll({ x: scrollEl.scrollLeft, y: scrollEl.scrollTop });
  /** Scrolls by (dx, dy) px; false when the view could not move (at its ends). */
  const scrollByPx = (dx: number, dy: number) => {
    const x0 = scrollEl.scrollLeft, y0 = scrollEl.scrollTop;
    scrollEl.scrollLeft = x0 + dx; scrollEl.scrollTop = y0 + dy;
    const moved = scrollEl.scrollLeft !== x0 || scrollEl.scrollTop !== y0;
    if (moved) syncScroll();
    // a drag that carries the view along (edge auto-scroll) is the user moving it: follow pauses.
    // A plain click or edit on the grid does not (FL keeps following).
    if (scrollEl.scrollLeft !== x0) holdFollow();
    return moved;
  };
  /**
   * `track` with edge auto-scroll: dragged near or past the clip area's edge, the view scrolls and
   * `move` runs again with the last pointer event. A `move` must read positions in grid
   * coordinates (the grid's live rect), so what is dragged keeps up with the view.
   */
  const trackEdge = (move: (e: PointerEvent) => void, up: ((e: PointerEvent) => void) | null, cursor: string, axes?: { x?: boolean; y?: boolean }) => {
    const es = edgeScroller(viewRect, scrollByPx, move, axes);
    track(ev => { move(ev); es.move(ev); }, ev => { es.stop(); up?.(ev); }, cursor);
  };
  const gridLeft = () => gridEl.getBoundingClientRect().left;
  /** Middle-button drag anywhere in the playlist pans it in both directions (FL). */
  const panDown = (e: PointerEvent) => {
    if (panDrag(e, () => ({ x: scrollEl.scrollLeft, y: scrollEl.scrollTop }), (x, y) => { scrollEl.scrollLeft = x; scrollEl.scrollTop = y; syncScroll(); })) { holdFollow(); closeMenu(); }
  };
  /** The last pointer position over the playlist (Page Up / Down zoom around it). */
  let lastPtr: { x: number; y: number } | null = null;
  /** Views to go back to with a plain Ctrl+right-click (saved before a range zoom, a preset or a fit). */
  const views: { bw: number; x: number; y: number; hs?: number[] }[] = [];
  const pushView = (hs?: number[]) => { views.push({ ...viewNow(), hs }); if (views.length > 32) views.shift(); };
  /** Lane heights (view state, no undo step, like Alt+wheel), one per track; then the scroll once they are laid out. */
  const setLaneHeights = (hs: readonly number[], y: number) => {
    const ts = S.project.tracks;
    if (hs.length !== ts.length) return;
    if (ts.some((t, i) => t.h !== hs[i])) wheelEdit('heights', tl('a.pl.trackHeights'), ts.map((t, i) => ({ op: 'putTrack', track: { ...plain(t), h: hs[i] } }) as Op));
    // the queued view scrolls on the next frame; the lanes may be laid out one frame later still
    requestAnimationFrame(() => requestAnimationFrame(() => { if (!pendingView && Math.abs(scrollEl.scrollTop - y) > 0.5) { scrollEl.scrollTop = y; syncScroll(); } }));
  };
  const setView = (bw: number, x: number, y = viewNow().y) => {
    holdFollow(); // every user zoom (pointer steps, presets, fit, zoom box) goes through here
    queueView(clamp(bw, A.BW_MIN, A.BW_MAX), x, y);
  };
  const viewW = () => Math.max(1, scrollEl.clientWidth - U.headW);
  /** Zoom to `bw` around the pointer when it is over the clips, else around the middle of the view. */
  const zoomTo = (bw: number) => {
    const v = viewNow(), nb = clamp(bw, A.BW_MIN, A.BW_MAX); if (nb === v.bw) return;
    const r = viewRect(), p = lastPtr;
    const anchor = p && p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom ? p.x - r.left : viewW() / 2;
    setView(nb, zoomScroll(v.x, anchor, v.bw, nb), v.y);
  };
  const barsInView = () => barsText(Math.max(1, Math.round(viewW() / viewNow().bw / barBeatsAt(sigShown(), (scroll().x + viewW() / 2) / U.bw))));
  zoomImpl = {
    step: f => zoomTo(viewNow().bw * f),
    preset: i => { const bw = ZOOM_PRESETS[i]; if (bw == null) return; if (bw !== viewNow().bw) { pushView(); zoomTo(bw); } say(tl('a.pl.zoomPreset', { n: i + 1, bars: barsInView() })); },
    fit: () => {
      const span = fitSpan(songEnd(), barBeatsAt(sigShown(), 0), FIT_MIN_BEATS);
      pushView();
      setView(zoomToRange(0, span, viewW(), A.BW_MIN, A.BW_MAX).k, 0);
      say(tl('a.pl.zoomFit', { bars: barsText(Math.round(span / barBeatsAt(sigShown(), 0))) }));
    },
  };
  onCleanup(() => { zoomImpl = null; });
  const [zbox, setZbox] = createSignal<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  /**
   * Ctrl + right-drag: a box over whole lanes (its top and bottom lock to lane boundaries, FL);
   * on release the view shows exactly the box: the marked time across, the marked lanes down
   * (as far as the zoom and lane-height limits go). A plain Ctrl+right-click goes back to the
   * previous view, lane heights included.
   */
  function zoomBoxDrag(e: PointerEvent) {
    e.preventDefault(); closeMenu();
    const p0 = pt(e);
    let moved = false;
    const lanes = (q: { y: number }) => rowsInSpan(tops(), p0.y, q.y);
    trackEdge(ev => {
      const q = pt(ev);
      if (!moved && Math.hypot(q.x - p0.x, q.y - p0.y) < 4) return;
      moved = true;
      const r = lanes(q), t = tops();
      setZbox({ x0: p0.x, y0: r ? t[r[0]] : p0.y, x1: q.x, y1: r ? t[r[1] + 1] : q.y });
    }, ev => {
      setZbox(null);
      if (!moved) {
        const v = views.pop();
        if (!v) { say(tl('a.pl.zoomNoBack')); return; }
        setView(v.bw, v.x, v.y);
        if (v.hs) setLaneHeights(v.hs, v.y);
        say(tl('a.pl.zoomBack'));
        return;
      }
      const q = pt(ev), a = clamp(Math.min(p0.beat, q.beat), 0, TOTAL), b = clamp(Math.max(p0.beat, q.beat), 0, TOTAL);
      const r = lanes(q), ts = S.project.tracks, wide = Math.abs(q.x - p0.x) >= 4;
      if (!wide && !r) return;
      const hs0 = ts.map(t => t.h);
      pushView(hs0);
      // a box drawn straight down marks lanes only: the time zoom stays
      const v = viewNow(), z = wide ? zoomToRange(a, b, viewW(), A.BW_MIN, A.BW_MAX) : { k: v.bw, scroll: v.x };
      if (!r) { setView(z.k, z.scroll); }
      else {
        const rs = rows(), fit = fitRows(hs0, ts.map((_, i) => (rs[i]?.comp.takes.length ?? 0) * LANE_H), r[0], r[1], Math.max(1, scrollEl.clientHeight - rowH()), LANE_H_MIN, LANE_H_MAX);
        setView(z.k, z.scroll, fit.scroll);
        setLaneHeights(fit.heights, fit.scroll);
      }
      say(wide ? tl('a.pl.zoomRange', { a: fmtPos(a, sigShown()), b: fmtPos(b, sigShown()) }) : tl('a.pl.zoomLanes', { n: r![1] - r![0] + 1 }));
    }, 'zoom-in');
  }

  // ---------- hit testing ----------
  const pt = (e: { clientX: number; clientY: number }) => gridPoint(e.clientX, e.clientY);
  function hit(x: number, y: number): Hit | null {
    const ti = trackAtY(y); if (ti < 0) return null;
    const P = rawOf(S.project), t = tops(), lh = laneHs()[ti], bw = U.bw, spb = 60 / P.bpm;
    const cs = P.clips;
    for (let i = cs.length - 1; i >= 0; i--) {
      const c = cs[i]; if (c.track !== ti) continue;
      const cx = c.start * bw, cwid = Math.max(3, c.len * bw - 1), cy = t[ti] + 1;
      if (x < cx || x > cx + cwid || y < cy || y > cy + lh - 2) continue;
      return clipHit(c, x, y, cx, cwid, cy, spb);
    }
    return null;
  }

  /** Every clip whose box (the one `hit` tests) the segment a–b crosses: a fast right-drag's
   * stroke. Nearest to `a` first, so the mute sweep's first clip is the one it reached first. */
  function clipsOnSegment(a: { x: number; y: number }, b: { x: number; y: number }): Id[] {
    const P = rawOf(S.project), t = tops(), hs = laneHs(), bw = U.bw, out: { id: Id; d: number }[] = [];
    for (const c of P.clips) {
      const h = hs[c.track]; if (h == null || t[c.track] == null) continue;
      const cx = c.start * bw, cy = t[c.track] + 1, x1 = cx + Math.max(3, c.len * bw - 1), y1 = cy + h - 2;
      if (segmentHitsBox(a.x, a.y, b.x, b.y, cx, cy, x1, y1))
        out.push({ id: c.id, d: Math.hypot(Math.max(cx - a.x, 0, a.x - x1), Math.max(cy - a.y, 0, a.y - y1)) });
    }
    return out.sort((p, q) => p.d - q.d).map(o => o.id);
  }

  /**
   * Empty space just outside a clip's start or end (EDGE_OUT px): that edge, so a trim needs no
   * pixel aim. Only a trim (and an automation point drawn there) uses it; a click, right-click or
   * double-click there still lands on empty space.
   */
  function nearEdge(x: number, y: number): { c: Clip; edge: 'l' | 'r' } | null {
    if (!editable()) return null;
    const ti = trackAtY(y); if (ti < 0) return null;
    const t = tops(), lh = laneHs()[ti], bw = U.bw, cy = t[ti] + 1;
    if (y < cy || y > cy + lh - 2) return null;
    let best: { c: Clip; edge: 'l' | 'r' } | null = null, bd = EDGE_OUT + 1;
    for (const c of rawOf(S.project).clips) {
      if (c.track !== ti) continue;
      const cx = c.start * bw, cwid = Math.max(3, c.len * bw - 1);
      const dl = cx - x, dr = x - (cx + cwid);
      if (dl > 0 && dl < bd) { bd = dl; best = { c, edge: 'l' }; }
      if (dr > 0 && dr < bd) { bd = dr; best = { c, edge: 'r' }; }
    }
    return best;
  }

  /** What a press inside clip `c` lands on: a fade or comp handle, a trim edge, its menu icon, or its body. */
  function clipHit(c: Clip, x: number, y: number, cx: number, cwid: number, cy: number, spb: number): Hit {
    const bw = U.bw;
    const head = y - cy < CLIP_HEAD;
    let edge: Hit['edge'] = null;
    {
      if ((c.kind === 'audio' || c.kind === 'comp') && editable() && cwid > 36 && y - cy >= 15 && y - cy <= 25) {
        const fi = cx + c.fadeIn / spb * bw, fo = cx + cwid - c.fadeOut / spb * bw;
        if (x >= fi - 1 && x <= fi + 8) edge = 'fi';
        else if (x >= fo - 8 && x <= fo + 1) edge = 'fo';
      }
      if (!edge && c.kind === 'comp' && editable() && y - cy >= 15) {
        const cp = compById(c.ref);
        if (cp && S.audition[cp.id] == null) {
          const bs = boundaries(cp.regions);
          for (let i = 0; i < bs.length; i++) {
            const bx = toTimeline(c, bs[i].at) * bw;
            if (Math.abs(x - bx) <= 4 && bx > cx + 3 && bx < cx + cwid - 3) return { c, edge: 'cb', bnd: i };
          }
        }
      }
      // a warp pin (under its triangle, in the top of the wave): it wins over the trim zones
      if (!edge && warpActive(c) && y - cy >= 15 && y - cy <= 30) {
        const ws = c.warp!;
        for (let i = 0; i < ws.length; i++) {
          const px = cx + (ws[i].to / spb - c.offset) * bw;
          if (Math.abs(x - px) <= 4) return { c, edge: null, warp: i };
        }
      }
      // narrow clips keep a body to grab: the trim zones shrink, and vanish on a sliver (the
      // zone outside the clip, EDGE_OUT, still trims it)
      const inClipBody = y - cy >= CLIP_HEAD && (c.kind === 'audio' || c.kind === 'pat');
      const ez = cwid < 14 ? 0 : Math.min(inClipBody ? CLIP_BODY_EDGE_IN : EDGE_IN, cwid / 4);
      if (!edge) edge = x - cx < ez ? 'l' : cx + cwid - x < ez ? 'r' : null;
      if (!edge && head) {
        const deleteLeft = c.kind === 'auto' && editable() ? autoClipDeleteLeft(cwid) : null;
        if (deleteLeft !== null && x - cx >= deleteLeft && x - cx < autoClipDeleteRight(cwid)) edge = 'delete';
        else if (cwid >= 36 && x - cx < CLIP_MENU_W) edge = 'menu';
      }
    }
    return { c, edge, head };
  }

  /** The take lane under a grid point, if any. */
  function laneHit(x: number, y: number): LaneHit | null {
    const ti = trackAtY(y); if (ti < 0) return null;
    const row = rows()[ti]; if (!row) return null;
    const dy = y - tops()[ti] - laneHs()[ti]; if (dy < 0) return null;
    const k = Math.floor(dy / LANE_H), take = row.comp.takes[k]; if (!take) return null;
    return { ...row, ti, k, take, cb: toComp(row.clip, x / U.bw) };
  }
  // the clip-menu hint is said once: said on every clip it would wipe what the status line was telling
  let clipHinted = false;
  const hover = (e: PointerEvent) => {
    if (e.buttons) return;
    const p = pt(e), L = laneHit(p.x, p.y), h0 = L ? null : hit(p.x, p.y);
    const near = L || h0 ? null : nearEdge(p.x, p.y), h: Hit | null = h0 ?? near;
    const deleteHover = h?.edge === 'delete', title = deleteHover ? tl('a.pl.deleteClip') : '';
    if (gridCv.title !== title) gridCv.title = title;
    if (L) { CA.compHover.clipId = L.clip.id; CA.compHover.cb = L.cb; }
    else if (h?.c.kind === 'comp') { CA.compHover.clipId = h.c.id; CA.compHover.cb = toComp(h.c, p.beat); }
    else CA.compHover.clipId = null;
    const bh = h?.edge === 'cb' ? { clipId: h.c.id, i: h.bnd! } : null, cur0 = bndHover();
    if ((bh?.clipId ?? -1) !== (cur0?.clipId ?? -1) || (bh?.i ?? -1) !== (cur0?.i ?? -1)) setBndHover(bh);
    if (L) { const c = editable() ? 'text' : toolCursor(); if (gridCv.style.cursor !== editionCursorStyle(c)) gridCv.style.cursor = editionCursorStyle(c); return; }
    // an automation clip: its points and tension handles are live under the pointer (no edit mode)
    const prevEnv = envHover();
    if (h?.c.kind === 'auto' && editable()) {
      const hv = envAt(h.c, p.x, p.y);
      if (!prevEnv || prevEnv.clip !== h.c.id || !sameHit(prevEnv.hover, hv) || prevEnv.deleteHover !== deleteHover) {
        setEnvHover({ clip: h.c.id, hover: hv, deleteHover });
      }
      if (!prevEnv || prevEnv.clip !== h.c.id) say(tl('a.pl.autoEditHint'));
      if (hv) { const c = hv.kind === 'point' ? 'move' : 'ns-resize'; if (gridCv.style.cursor !== editionCursorStyle(c)) gridCv.style.cursor = editionCursorStyle(c); return; }
    } else if (prevEnv) setEnvHover(null);
    const nh = L ? null : noteHover(p);
    if (nh) { if (gridCv.style.cursor !== editionCursorStyle(nh)) gridCv.style.cursor = editionCursorStyle(nh); return; }
    // the first time the pointer is on a clip: where its menu is and where a right-click deletes
    if (h0 && h0.c.kind !== 'auto' && !clipHinted && editable()) { clipHinted = true; say(tl('a.pl.clipRmbHint')); }
    let cur = toolCursor();
    // Slip: the arrows over a clip whose content can slide, a refusal over one that cannot
    if (h && U.tool === 'slip') cur = canSlip(h.c) ? 'ew-resize' : 'not-allowed';
    else if (h) {
      if (h.edge === 'menu' || h.edge === 'delete') cur = 'pointer';
      else if (h.edge === 'fi' || h.edge === 'fo' || h.edge === 'cb') cur = 'col-resize';
      else if (h.edge) cur = editable() ? 'ew-resize' : toolCursor();
      else cur = editable() ? 'grab' : toolCursor();
    }
    if (gridCv.style.cursor !== editionCursorStyle(cur)) gridCv.style.cursor = editionCursorStyle(cur);
  };

  // ---------- notes on a track that plays one sound ----------
  /** The least a lane shows of itself (px under the name bar) for its notes to be edited by hand. */
  const NOTE_LANE_MIN = 12;
  /** The length a new note gets (beats): what the last one was stretched to. */
  let noteLen = 0.5;
  /** The note lane under a point: its body's top and height; null off one, on a name bar, or on a lane too low. */
  function noteLane(p: { track: number; y: number }): { ti: number; y: number; h: number; rows: LaneRows } | null {
    const ti = p.track; if (ti < 0 || trackInstrument(S.project, ti) == null) return null;
    const y = p.y - tops()[ti] - 1 - CLIP_HEAD, h = laneHs()[ti] - 2 - CLIP_HEAD;
    return y >= 0 && y <= h && h >= NOTE_LANE_MIN ? { ti, y, h, rows: laneRows(rawOf(S.project), ti) } : null;
  }
  let laneMemo: { ti: number; clips: unknown; pats: unknown; v: number; notes: LaneNote[] } | null = null;
  const notesOf = (ti: number): LaneNote[] => {
    const P = rawOf(S.project), v = arrVersion();
    if (!laneMemo || laneMemo.ti !== ti || laneMemo.clips !== P.clips || laneMemo.pats !== P.patterns || laneMemo.v !== v) laneMemo = { ti, clips: P.clips, pats: P.patterns, v, notes: laneNotes(P, ti) };
    return laneMemo.notes;
  };
  /** The note under a point of lane `L`, the last drawn first; `edge`: on its end, where it stretches. */
  function noteAt(L: NonNullable<ReturnType<typeof noteLane>>, x: number): { n: LaneNote; edge: boolean } | null {
    const ns = notesOf(L.ti);
    for (let i = ns.length - 1; i >= 0; i--) {
      const n = ns[i], x0 = n.beat * U.bw, w = Math.max(6, n.len * U.bw), b = rowBox(L.rows, n.key, L.h);
      if (x < x0 - 1 || x > x0 + w || L.y < b.y - 1 || L.y > b.y + Math.max(b.h, 4) + 1) continue;
      return { n, edge: w >= 12 && x > x0 + w - Math.min(6, w / 3) };
    }
    return null;
  }
  let slideHinted = false;
  const drawing = () => U.tool === 'draw' || U.tool === 'paint';
  /** The cursor over a note lane, or null when the clips under it decide. */
  function noteHover(p: ReturnType<typeof pt>): string | null {
    if (!editable() && U.tool !== 'erase') return null;
    const L = noteLane(p); if (!L) return null;
    const on = noteAt(L, p.x);
    if (U.tool === 'erase') return null;
    // the first time the pointer is on a note that can slide: how to turn that on or off
    if (on && !L.rows.hits && !slideHinted) { slideHinted = true; say(tl('a.pl.noteSlideHint')); }
    return on ? (on.edge ? 'ew-resize' : 'move') : drawing() ? 'crosshair' : null;
  }
  const barAt = (beat: number) => {
    const sig = compiledSig(S.project.sigPoints), len = barBeatsAt(sig, beat + 1e-6);
    let start = Math.min(snapToBar(sig, beat), beat);
    if (beat - start >= len - 1e-6) start = snapToBar(sig, beat - len / 2 + 1e-6);
    if (start > beat + 1e-6 || beat - start >= len) start = Math.floor(beat / len) * len;
    return { start, len };
  };
  /** A press on a note lane: place, paint, move, stretch or delete notes. False when it is not for the notes. */
  function noteDown(e: PointerEvent, p: ReturnType<typeof pt>, h: Hit | null): boolean {
    const L = noteLane(p); if (!L || (h && h.c.kind !== 'pat')) return false;
    if (e.ctrlKey || e.metaKey) return false;
    const on = noteAt(L, p.x), chId = trackInstrument(S.project, L.ti)!, chan = chanById(chId);
    if (!chan) return false;
    if (e.button === 2 || (e.button === 0 && U.tool === 'erase')) {
      if (!on) { if (e.button !== 2 || !h) return e.button === 0; e.preventDefault(); closeMenu(); openClipMenu(e.clientX, e.clientY, h.c, p); return true; }
      e.preventDefault(); closeMenu();
      eraseNotes(L, on.n);
      return true;
    }
    if (e.button !== 0 || !(on ? editable() : drawing())) return false;
    e.preventDefault(); closeMenu(); A.songHere();
    selectChannel(chId);
    if (U.sel.length) setU('sel', []);
    if (on) { if (on.edge) stretchNote(e, L, on.n); else if (e.shiftKey) velocityNote(e, L, on.n); else moveNote(e, L, on.n); return true; }
    placeNotes(e, p, L, chan.root);
    return true;
  }
  const noteGesture = (L: { ti: number; rows: LaneRows }, label: string) => {
    const g = new Gesture(label), lane = new LaneGesture(rawOf(S.project), L.ti, barAt, allocId);
    heldRows = { ti: L.ti, rows: L.rows };
    return {
      show: (edit: Parameters<LaneGesture['ops']>[0]) => { const ops = lane.ops(edit); if (ops.length) g.update(ops); },
      end: () => { g.end(); heldRows = null; damageLane(L.ti); },
    };
  };
  const damageLane = (ti: number) => { damage.push({ x: 0, y: tops()[ti] + 1, w: gridW(), h: laneHs()[ti] - 2 }); };
  const noteSay = (key: number, beat: number, hits: boolean) => (hits ? '' : noteName(key) + ' · ') + fmtPos(beat, sigShown());

  function placeNotes(e: PointerEvent, p: ReturnType<typeof pt>, L: NonNullable<ReturnType<typeof noteLane>>, root: number) {
    const ch = trackInstrument(S.project, L.ti)!, u = unit(e.altKey), step = Math.max(0.0625, u || 0.25), hits = L.rows.hits;
    const g = noteGesture(L, tl('a.pl.noteAdd'));
    const keyAt = (y: number) => keyAtY(L.rows, y - tops()[L.ti] - 1 - CLIP_HEAD, L.h) ?? root;
    const make = (beat: number, key: number, len: number): NewNote => ({ beat, len, note: { ch, ...(hits ? {} : { p: key }) } });
    const start = Math.max(0, snapFloor(p.beat, u)), len0 = hits ? Math.min(step, 0.25) : Math.max(noteLen, u || 0.0625);
    const painting = hits || U.tool === 'paint', put = new Map<number, NewNote>();
    let key = keyAt(p.y), last = p.beat;
    const add = (beat: number, k: number) => { put.set(Math.round(beat * 1e4), make(beat, k, painting && !hits ? Math.min(len0, step) : len0)); };
    add(start, key);
    g.show({ add: [...put.values()] });
    audition(ch, hits ? undefined : key);
    say(noteSay(key, start, hits));
    trackEdge(ev => {
      const q = pt(ev), k = keyAt(q.y);
      if (painting) {
        // every grid step the pencil passed since the last sample, so a fast stroke leaves no gaps
        const a = Math.min(last, q.beat), b = Math.max(last, q.beat), was = put.size;
        for (let s = snapFloor(a, step); s <= b + 1e-9; s += step) if (s >= 0 && s < TOTAL && !put.has(Math.round(s * 1e4))) add(s, k);
        last = q.beat;
        if (put.size === was) return;
        if (!hits && k !== key) audition(ch, k);
        key = k;
        g.show({ add: [...put.values()] });
        say(tl('a.pl.notesPainted', { n: put.size }));
        return;
      }
      // drawn longer by dragging on, to another key by dragging up or down
      const end = Math.max(start + (u || 0.0625), snapAt(q.beat, ev.altKey)), l = q.beat > start + len0 || Math.abs(ev.clientX - e.clientX) > 4 ? end - start : len0;
      if (k !== key) audition(ch, k);
      key = k; noteLen = l;
      g.show({ add: [make(start, key, l)] });
      say(noteSay(key, start, false));
    }, () => g.end(), 'crosshair', { x: true });
  }

  function moveNote(e: PointerEvent, L: NonNullable<ReturnType<typeof noteLane>>, n: LaneNote) {
    const ch = trackInstrument(S.project, L.ti)!, sx = e.clientX, sy = e.clientY, gx0 = sx - gridLeft(), rh = L.h / (L.rows.hi - L.rows.lo + 1);
    let g: ReturnType<typeof noteGesture> | null = null, lastKey = n.key, at = '';
    audition(ch, L.rows.hits ? undefined : n.key);
    say(noteSay(n.key, n.beat, L.rows.hits));
    trackEdge(ev => {
      if (!g && Math.abs(ev.clientX - sx) + Math.abs(ev.clientY - sy) < 3) return;
      g ??= noteGesture(L, tl('a.pl.noteMove'));
      const raw = (ev.clientX - gridLeft() - gx0) / U.bw, beat = clamp(n.beat + (ev.altKey ? raw : snapRound(raw, unit(false))), 0, TOTAL - 0.0625);
      const key = L.rows.hits ? n.key : clamp(n.key - Math.round((ev.clientY - sy) / rh), L.rows.lo, L.rows.hi), now = beat + ':' + key;
      if (now === at) return;
      at = now;
      if (key !== lastKey) { audition(ch, key); lastKey = key; }
      const { step: _s, len: _l, ...rest } = n.note;
      g.show({ remove: [n], add: [{ beat, len: n.note.len / 4, note: key === n.key ? rest : { ...rest, p: key } }] });
      say(noteSay(key, beat, L.rows.hits));
    }, () => { if (g) g.end(); else if (e.altKey) toggleSlide(L); }, 'move', { x: true });
  }

  /** Alt+click on a note (a press that does not move it): its track's overlapping notes slide, or no longer do. */
  function toggleSlide(L: NonNullable<ReturnType<typeof noteLane>>) {
    const c = chanById(trackInstrument(S.project, L.ti)!);
    if (!c || L.rows.hits) return;
    if (c.kind === 'plugin') return say(tl('b.pr.slideNoPlugin'));
    const on = !slides(c), f = plain(c.func), src = c.kind === 'sample' ? S.project.sources.find(s => s.id === c.source) : undefined;
    commit([chanOp(c, { func: on ? slideOn(f) : slideOff(f, isSlideBass(c, src)) })], tl('a.pl.noteSlide'));
    say(tl(on ? 'a.pl.noteSlideOn' : 'a.pl.noteSlideOff'));
  }

  function stretchNote(e: PointerEvent, L: NonNullable<ReturnType<typeof noteLane>>, n: LaneNote) {
    const sx = e.clientX;
    let g: ReturnType<typeof noteGesture> | null = null;
    trackEdge(ev => {
      if (!g && Math.abs(ev.clientX - sx) < 3) return;
      g ??= noteGesture(L, tl('a.pl.noteStretch'));
      const len = Math.max(ev.altKey ? 0.03 : Math.max(0.0625, unit(false) || 0.0625), snapAt(pt(ev).beat, ev.altKey) - n.beat);
      noteLen = len;
      const { step: _s, len: _l, ...rest } = n.note;
      g.show({ remove: [n], add: [{ beat: n.beat, len, note: rest }] });
      say(tl('a.pl.noteLen', { n: len.toFixed(2) }));
    }, () => { if (g) g.end(); else if (e.altKey) toggleSlide(L); }, 'ew-resize', { x: true });
  }

  function velocityNote(e: PointerEvent, L: NonNullable<ReturnType<typeof noteLane>>, n: LaneNote) {
    const sy = e.clientY, v0 = n.note.v ?? 0.8, ch = trackInstrument(S.project, L.ti)!;
    let g: ReturnType<typeof noteGesture> | null = null, v = v0;
    trackEdge(ev => {
      if (!g && Math.abs(ev.clientY - sy) < 3) return;
      g ??= noteGesture(L, tl('a.pl.noteVel'));
      v = clamp(v0 + (sy - ev.clientY) / 120, 0.05, 1);
      const { step: _s, len: _l, ...rest } = n.note;
      g.show({ remove: [n], add: [{ beat: n.beat, len: n.note.len / 4, note: { ...rest, v } }] });
      say(tl('a.pl.noteVelSay', { n: Math.round(v * 100) }));
    }, () => { g?.end(); audition(ch, L.rows.hits ? undefined : n.key, v); }, 'ns-resize');
  }

  /** Deletes the note pressed and every note the pointer then crosses on the lane. */
  function eraseNotes(L: NonNullable<ReturnType<typeof noteLane>>, first: LaneNote) {
    const all = notesOf(L.ti), gone = new Map([[laneKey(first), first]]), g = noteGesture(L, tl('a.pl.noteDelete'));
    g.show({ remove: [first] });
    let last = first.beat;
    track(ev => {
      const q = pt(ev); if (q.track !== L.ti) return;
      const y = q.y - tops()[L.ti] - 1 - CLIP_HEAD, a = Math.min(last, q.beat), b = Math.max(last, q.beat), was = gone.size;
      last = q.beat;
      for (const n of all) {
        const box = rowBox(L.rows, n.key, L.h);
        if (n.beat <= b && n.beat + Math.max(n.len, 4 / U.bw) >= a && y >= box.y - 2 && y <= box.y + box.h + 2) gone.set(laneKey(n), n);
      }
      if (gone.size !== was) g.show({ remove: [...gone.values()] });
    }, () => { g.end(); say(tl('a.pl.notesDeleted', { n: gone.size })); }, 'not-allowed');
  }

  // ---------- pointer interactions ----------
  const gridDown = (e: PointerEvent) => {
    if (e.button === 1) return; // the scroll view pans
    const modK = e.ctrlKey || e.metaKey;
    if (e.button === 2 && modK) return zoomBoxDrag(e);
    const p = pt(e), h = hit(p.x, p.y), id = h?.c.id ?? null;
    if (e.button === 2 && h?.head && h.edge !== 'cb') {
      e.preventDefault(); closeMenu();
      return openClipMenu(e.clientX, e.clientY, h.c, p);
    }
    if (e.button === 0 && h?.edge === 'delete') {
      e.preventDefault(); closeMenu();
      const clipId = h.c.id, { clientX, clientY } = e;
      track(() => {}, ev => {
        if (ev.type !== 'pointerup' || Math.hypot(ev.clientX - clientX, ev.clientY - clientY) > 5) return;
        const q = pt(ev), release = hit(q.x, q.y);
        if (release?.edge !== 'delete' || release.c.id !== clipId) return;
        if (U.autoSel?.clip === clipId) setU('autoSel', null);
        A.delIds([clipId]);
      });
      return;
    }
    if (h?.c.kind === 'auto' && editable() && (e.button === 0 || e.button === 2)) {
      if (envDown(e, h.c, p.x, p.y)) return;
      // Short lanes still reserve the envelope for editing points.
      if (e.button === 2) { e.preventDefault(); closeMenu(); return; }
    }
    if (U.timeSel && U.tool !== 'select') selectTime(null);
    // before the trim zone beside a part: a hit placed right after one is a hit
    if (noteDown(e, p, h)) return;
    const near = h || modK || laneHit(p.x, p.y) ? null : nearEdge(p.x, p.y);
    if (near && (e.button === 0 || e.button === 2)) {
      // an automation point drawn on the clip's edge reaches past it: the point, not a trim
      if (near.c.kind === 'auto' && envAt(near.c, p.x, p.y) && envDown(e, near.c, p.x, p.y)) return;
      if (e.button === 0 && U.tool !== 'erase' && U.tool !== 'mute' && U.tool !== 'slice') {
        e.preventDefault(); closeMenu();
        return resizeDrag(e, near.c, near.edge);
      }
    }
    if (U.autoSel && (!h || h.c.id !== U.autoSel.clip || (h.head && e.button === 0))) setU('autoSel', null);
    const L = laneHit(p.x, p.y);
    if (L) {
      e.preventDefault(); closeMenu();
      if (e.button === 2) { const sx = e.clientX, sy = e.clientY; track(() => {}, () => openTakeMenu(sx, sy, L, L.take)); return; }
      if (e.button === 0 && (e.shiftKey || U.tool === 'slip')) return takeSlipDrag(e, L, e.ctrlKey || e.metaKey);
      if (e.button === 0) return swipeDrag(e, L);
      return;
    }
    if (U.compSel && e.button === 0) setU('compSel', null);
    if (e.button === 2 && h?.edge === 'menu') { e.preventDefault(); closeMenu(); return openClipMenu(e.clientX, e.clientY, h.c, p); }
    if (e.button === 2) return rightDown(e, h);
    if (e.button !== 0) return;
    e.preventDefault(); closeMenu();
    A.songHere();
    const tool = U.tool;
    if (tool === 'erase') return eraseDrag(id);
    if (tool === 'mute') return muteDrag(id);
    if (tool === 'slice') return sliceDrag(e, p, id);
    if (tool === 'select' && !modK && (id == null || U.timeSel || h?.c.kind === 'pat' && !h.head && noteLane(p))) return timeDrag(e, p);
    if (modK) return marqueeDrag(e, p, id);
    if (tool === 'slip') { if (h) slipDrag(e, h.c); else setU('sel', []); return; }
    if (h) {
      const clip = h.c;
      if (clip.kind !== 'comp') setU('cur', { kind: clip.kind, ref: clip.ref, clipId: clip.id });
      if (h.edge === 'menu') return openClipMenu(e.clientX, e.clientY, clip, p);
      if (h.warp != null) return warpDrag(e, clip, h.warp);
      if (h.edge === 'fi' || h.edge === 'fo') return fadeDrag(e, clip, h.edge);
      if (h.edge === 'cb') return boundaryDrag(e, clip, h.bnd!);
      if (h.edge === 'l' || h.edge === 'r') return resizeDrag(e, clip, h.edge);
      return moveDrag(e, clip, e.shiftKey);
    }
    if (p.track < 0) { setU('sel', []); return; }
    const cur = U.cur; if (!cur || !srcOf({ kind: cur.kind, ref: cur.ref } as Clip)) return;
    // Picking an existing clip chooses that region, not just its underlying source.
    // The ID is resolved at draw time, so trimming it after the first click is respected.
    const template = cur.clipId == null ? null : S.project.clips.find(c => c.id === cur.clipId && c.kind === cur.kind && c.ref === cur.ref);
    const len = template?.len ?? srcLenBeats(cur.kind, cur.ref);
    const start = clamp(snapFloor(p.beat, unit(e.altKey)), 0, TOTAL - Math.min(len, TOTAL));
    const nc: Clip = template
      ? ungroupedCopy(placeClipCopy(plain(template), allocId(), p.track, start))
      : { ...newClip(allocId(), p.track, start, Math.min(len, TOTAL - start), cur.kind, cur.ref), ...(cur.kind === 'audio' ? sharedSound(S.project.clips, cur.ref) : {}) };
    const g = new Gesture(tool === 'paint' ? tl('a.pl.paintClips') : tl('a.pl.insertClip'));
    g.update([{ op: 'putClips', clips: [nc] }]);
    setU('sel', [nc.id]);
    if (tool === 'paint') return paintDrag(g, nc);
    moveDrag(e, nc, false, g);
  };

  function moveDrag(e: PointerEvent, clip: Clip, clone: boolean, fresh?: Gesture) {
    const g = fresh ?? new Gesture(clone ? tl('a.pl.copyClips') : tl('a.pl.moveClips'));
    // a clip of a group brings its group (FL); a clip picked on its own (Ctrl+click) moves alone
    const ids = U.sel.includes(clip.id) ? [...U.sel] : A.clipWithGroup(clip.id);
    const idSet = new Set(ids);
    const clips = rawOf(S.project).clips;
    let orig = clips.filter(c => idSet.has(c.id)).map(copyClip);
    const lead = orig.findIndex(c => c.id === clip.id), bounds = clipBounds(orig);
    setU('sel', ids);
    // a clip with others hidden under it ("×N"): say so before the drag reveals them
    const hidden = overlaps.read(rawOf(S.project).clips).covers.get(clip.id);
    if (hidden) say(tl('a.pl.stacked', { n: hidden + 1 }));
    const sx = e.clientX, sy = e.clientY, n = S.project.tracks.length, gx0 = sx - gridLeft();
    const t0 = trackAtYClamped(sy - gridEl.getBoundingClientRect().top);
    // the edges the moved clips stick to: every clip that stays (a copy also sticks to its original)
    const edges = edgeIndex(clone ? clips : clips.filter(c => !idSet.has(c.id)));
    let moved = false, lastD = NaN, lastDt = NaN, lastButted = false;
    // an audio clip dragged (not copied) onto the Channel Rack becomes a sampler channel of it there
    const toRack = !clone && clip.kind === 'audio';
    const overRack = (ev: PointerEvent) => toRack && !!U.rackWin && !!document.elementFromPoint(ev.clientX, ev.clientY)?.closest('.rackbody');
    const putBack = () => { if (lastD !== 0 || lastDt !== 0) g.update([{ op: 'putClips', clips: orig }]); lastD = 0; lastDt = 0; lastButted = false; };
    // held on the Session switch (or Tab), the view flips: the drop then copies the clip into a slot
    const toSession = clip.kind === 'pat' || clip.kind === 'audio';
    trackEdge(ev => {
      if (!moved && Math.abs(ev.clientX - sx) + Math.abs(ev.clientY - sy) < 3) return;
      if (toSession) springAt(ev.clientX, ev.clientY);
      if (moved && toSession && U.sessionView) {
        putBack();
        setU('ghost', { x: ev.clientX + 12, y: ev.clientY + 8, name: srcOf(clip)?.name ?? '', color: S.project.tracks[clip.track]?.color ?? 'var(--fg5)' });
        say(tl('a.pl.dropSession'));
        return;
      }
      if (moved && overRack(ev)) {
        // over the rack the clip stays where it was: the drop adds a channel, it moves nothing
        putBack();
        say(tl('a.pl.dropToSampler'));
        return;
      }
      if (!moved && clone) {
        // a copied instrument-track clip gets notes of its own (Ableton), not a link to the same ones
        const own = ownCopies(rawOf(S.project), regroupCopies(orig.map(c => ({ ...c, id: allocId() })), allocId), allocId);
        const copies = own.clips;
        orig = copies;
        g.update([...own.before, { op: 'putClips', clips: copies }]);
        setU('sel', copies.map(c => c.id));
      }
      moved = true;
      const o = orig[lead];
      const raw = (ev.clientX - gridLeft() - gx0) / U.bw;
      const dt0 = trackAtYClamped(ev.clientY - gridEl.getBoundingClientRect().top) - t0;
      // an edge a few pixels from a neighbour's edge lands on it, off the grid too (Alt: free);
      // otherwise snap the distance moved, not the start: a clip placed off the grid keeps its offset (as FL Studio does)
      // the tracks the group can really move first: the magnet looks on the tracks the clips land on
      const dt = clamp(dt0, -bounds.top, n - 1 - bounds.bottom);
      const mag = ev.altKey ? null : magnetMove(orig, edges, raw, dt, EDGE_MAGNET_PX / U.bw);
      const d0 = mag ?? snapAt(raw, ev.altKey);
      const d = clamp(d0, -bounds.start, Math.max(0, TOTAL - bounds.end));
      const butted = mag != null && d === mag;
      // most pointer moves land on the same snapped place: nothing to apply, send or repaint
      // (but the magnet taking hold or letting go at the same place is news for the status line)
      if (d === lastD && dt === lastDt && butted === lastButted) return;
      const same = d === lastD && dt === lastDt;
      lastD = d; lastDt = dt; lastButted = butted;
      if (!same) g.update([{ op: 'putClips', clips: moveClips(orig, d, dt) }]);
      const src = srcOf(o);
      say((clone ? tl('a.pl.copyPrefix') : '') + (src ? src.name : '') + ' → ' + fmtPos(o.start + d, sigShown()) + ' · ' + (S.project.tracks[o.track + dt]?.name ?? '')
        + (butted ? ' · ' + tl('a.pl.butted') : ''));
    }, ev => {
      springStop();
      if (moved && toSession && U.sessionView) {
        setU('ghost', null);
        putBack();
        g.end();
        if (ev.type === 'pointerup' && !clipToSlot(clip, ev.clientX, ev.clientY)) say(tl('a.pl.sessionMiss'));
        return;
      }
      if (moved && overRack(ev)) {
        putBack();
        g.end();
        void samplerFromClip(clip.id);
        return;
      }
      g.end();
    }, 'grabbing');
  }

  /** Snapshot the rest of a group in paint order. The lead may be outside the selection. */
  function dragPeers(lead: Clip, accepts: (c: Clip) => boolean = () => true) {
    if (U.sel.length < 2 || !U.sel.includes(lead.id)) return [];
    const selected = new Set(U.sel);
    return rawOf(S.project).clips.filter(c => c.id !== lead.id && selected.has(c.id) && accepts(c)).map(copyClip);
  }

  function resizeDrag(e: PointerEvent, clip: Clip, edge: 'l' | 'r') {
    if (U.stretchMode) {
      if (clip.kind === 'audio') return stretchDrag(e, clip, edge);
      // only audio stretches: anything else trims, and says why
      say(tl(clip.kind === 'comp' ? 'a.pl.stretchComp' : 'a.pl.stretchNotAudio'));
    }
    const g = new Gesture(tl('a.pl.resizeClip'));
    const o = plain(clip), sx = e.clientX, gx0 = sx - gridLeft();
    // what a clip shows: its audio, its comp; a part of notes plays round and round as far as its edge is dragged
    const srcLenOf = (c: Clip) => (c.kind === 'audio' || c.kind === 'comp' ? clipSrcLen(c) : Infinity);
    // the shortest a trim leaves a clip: one grid unit; with Alt (off the grid) a 128th, whatever the zoom
    const minOf = (alt: boolean) => (alt ? MIN_CLIP_LEN : Math.max(MIN_CLIP_LEN, snapRes(U.snap, U.bw) || MIN_CLIP_LEN));
    // the edge of a selected clip trims the whole selection by the same amount (FL / Ableton)
    const others = dragPeers(o);
    // the edge sticks to the edges of the clips that do not change, on its track
    const moving = new Set([o.id, ...others.map(c => c.id)]);
    const edges = edgeIndex(rawOf(S.project).clips.filter(c => c.track === o.track && !moving.has(c.id)));
    let last = [o, ...others].map(c => c.start + ':' + c.len).join('|'), moved = false;
    trackEdge(ev => {
      if (!moved && Math.abs(ev.clientX - sx) < 3) return; // a click on an edge is not a trim
      moved = true;
      const raw = (ev.clientX - gridLeft() - gx0) / U.bw, edge0 = edge === 'r' ? o.start + o.len : o.start;
      const minL = minOf(ev.altKey);
      const mag = ev.altKey ? null : magnetEdge(edge0 + raw, o.track, edges, EDGE_MAGNET_PX / U.bw);
      const target = mag ?? snapAt(edge0 + raw, ev.altKey);
      const nc = resizeClip(o, edge, target, minL, srcLenOf(o));
      const delta = (edge === 'r' ? nc.start + nc.len : nc.start) - edge0;
      const all = [nc, ...resizeClips(others, edge, delta, minL, srcLenOf)];
      // a pattern clip's edge held at the pattern's end (or start), not at the song's: say why it stops
      const held = o.kind === 'pat' && (edge === 'r'
        ? target > nc.start + nc.len + 1e-9 && nc.start + nc.len < TOTAL - 1e-9
        : target < nc.start - 1e-9 && nc.start > 1e-9);
      const butted = mag != null && Math.abs((edge === 'r' ? nc.start + nc.len : nc.start) - mag) < 1e-9;
      const text = tl(held ? 'a.pl.patEnd' : 'a.pl.startLen', { pos: fmtPos(nc.start, sigShown()), len: nc.len.toFixed(2), name: srcOf(o)?.name ?? '' })
        + (butted ? ' · ' + tl('a.pl.butted') : '');
      const key = all.map(c => c.start + ':' + c.len).join('|');
      if (key === last) { if (held) say(text); return; }
      last = key;
      // a part with nothing in it yet has nothing to repeat: it gets room for notes instead
      const grow = all.map(c => (S.project.patterns.find(x => x.id === c.ref)?.notes.length ? null : growClipPattern(rawOf(S.project), c))).filter((x): x is Op => !!x);
      g.update([...grow, { op: 'putClips', clips: all }]);
      say(text);
    }, () => g.end(), 'ew-resize', { x: true });
  }

  /** What clip `c` shows, in beats: its audio as it plays (stretched), its comp, its pattern; Infinity for automation. */
  const contentLen = (c: Clip) => (c.kind === 'audio' || c.kind === 'comp' ? clipSrcLen(c) : c.kind === 'pat' ? (S.project.patterns.find(x => x.id === c.ref)?.len ?? Infinity) : Infinity);
  /** Whether the Slip tool has anything to slide in `c`: content longer than the clip shows. */
  const canSlip = (c: Clip) => { const r = slipRange(c, contentLen(c)); return !!r && r[1] - r[0] > 1e-9; };
  /**
   * Slip (FL's Slip tool, S): a horizontal drag on a clip slides what it plays inside its
   * edges. Start and length stay; the offset follows the pointer, on the Playlist's snap (the
   * distance snaps, as in a move; Alt = free), and stops where the clip's content starts or
   * ends. A selected clip slips the whole selection, each clip within its own content. One
   * undo step; Esc puts everything back.
   */
  function slipDrag(e: PointerEvent, clip: Clip) {
    if (clip.kind !== 'comp') setU('cur', { kind: clip.kind, ref: clip.ref, clipId: clip.id });
    const ids = U.sel.includes(clip.id) ? [...U.sel] : [clip.id];
    setU('sel', ids);
    const lead = plain(clip), range = slipRange(lead, contentLen(lead));
    if (!range) { say(tl('a.pl.slipNot')); return; }
    if (range[1] - range[0] <= 1e-9) { say(tl('a.pl.slipWhole', { name: srcOf(lead)?.name ?? '' })); return; }
    // the lead first: its offset is what the status line reads
    const orig = [lead, ...dragPeers(lead, canSlip)];
    const g = new Gesture(tl('a.pl.slipClips'));
    const sx = e.clientX, gx0 = sx - gridLeft();
    let moved = false, cancelled = false, last = orig.map(c => c.offset).join('|');
    const esc = escCancels(() => moved && !cancelled, () => {
      cancelled = true;
      g.update([{ op: 'putClips', clips: orig }]);
      g.end();
      dragCursor(null);
      say(tl('a.pl.slipCancel'));
    });
    track(ev => {
      if (cancelled || (!moved && Math.abs(ev.clientX - sx) < 3)) return;
      moved = true;
      const d = snapAt((ev.clientX - gridLeft() - gx0) / U.bw, ev.altKey);
      const all = slipClips(orig, d, contentLen), key = all.map(c => c.offset).join('|');
      const nc = all[0], done = lead.offset - nc.offset;
      // the pointer went past where the content starts or ends: say why it stops
      const held = Math.abs(done - d) > 1e-9;
      const text = tl('a.pl.slipBy', { name: srcOf(lead)?.name ?? '', d: (done > 0 ? '+' : done < 0 ? '−' : '') + Math.abs(done).toFixed(3), off: nc.offset.toFixed(3) })
        + (held ? ' · ' + tl(nc.offset <= range[0] + 1e-9 ? 'a.pl.slipAtStart' : 'a.pl.slipAtEnd') : '');
      if (key === last) { if (held) say(text); return; }
      last = key;
      g.update([{ op: 'putClips', clips: all }]);
      say(text);
    }, () => { esc.off(); if (!cancelled) g.end(); }, 'ew-resize');
  }

  /** Stretch mode: the edge of an audio clip makes it play longer or shorter (the selected audio
   *  clips by the same factor); the other edge stays. */
  function stretchDrag(e: PointerEvent, clip: Clip, edge: 'l' | 'r') {
    const g = new Gesture(tl('a.pl.stretchClip'));
    const o = plain(clip), sx = e.clientX, gx0 = sx - gridLeft();
    // the shortest a trim leaves a clip: one grid unit; with Alt (off the grid) a 128th, whatever the zoom
    const minOf = (alt: boolean) => (alt ? MIN_CLIP_LEN : Math.max(MIN_CLIP_LEN, snapRes(U.snap, U.bw) || MIN_CLIP_LEN));
    const others = dragPeers(o, c => c.kind === 'audio');
    const durOf = (c: Clip) => S.project.sources.find(s => s.id === c.ref)?.dur ?? 0;
    let last = '', moved = false;
    trackEdge(ev => {
      if (!moved && Math.abs(ev.clientX - sx) < 3) return; // a click on an edge is not a stretch
      moved = true;
      const raw = (ev.clientX - gridLeft() - gx0) / U.bw, edge0 = edge === 'r' ? o.start + o.len : o.start;
      const target = snapAt(edge0 + raw, ev.altKey);
      const minL = minOf(ev.altKey);
      const nc = stretchClip(o, edge, target, minL, durOf(o));
      const all = [nc, ...stretchClips(others, edge, nc.len / o.len, minL, durOf)];
      const key = all.map(c => c.start + ':' + c.len).join('|');
      if (key === last) return;
      last = key;
      g.update([{ op: 'putClips', clips: all }]);
      // the pointer went past what the stretch range (the song, or a marker segment) allows
      const want = edge === 'r' ? target - o.start : o.start + o.len - target;
      const capped = Math.abs(want - nc.len) > 1e-6;
      say(tl('a.pl.stretchLen', { k: (nc.stretch ?? 1).toFixed(2), len: nc.len.toFixed(2) }) + (capped ? ' · ' + tl('a.pl.stretchLimit') : ''));
    }, () => g.end(), 'ew-resize', { x: true });
  }

  function warpDrag(e: PointerEvent, clip: Clip, i: number) {
    const g = new Gesture(tl('a.pl.warpMove'));
    const o = plain(clip), spb = 60 / S.project.bpm, sx = e.clientX;
    const dur = S.project.sources.find(s => s.id === o.ref)?.dur ?? 0;
    const to0 = o.warp?.[i]?.to ?? 0;
    const [lo, hi] = warpDragBounds(o, i, dur);
    let last = NaN, moved = false;
    track(ev => {
      if (!moved && Math.abs(ev.clientX - sx) < 3) return;
      moved = true;
      const d = (ev.clientX - sx) / U.bw;
      const free = to0 + d * spb;
      const to = unit(ev.altKey) ? snapWarpTime(o, free, spb, beat => snapAt(beat, false)) : clamp(free, lo, hi);
      if (to < lo || to > hi) return;
      if (Math.abs(to - last) < 1e-9) return;
      last = to;
      g.update([{ op: 'putClips', clips: [moveWarp(o, i, to)] }]);
      say(tl('a.pl.warpMoved', { pos: fmtPos(o.start + to / spb - o.offset) }));
    }, () => g.end(), 'ew-resize');
  }



  function fadeDrag(e: PointerEvent, clip: Clip, which: 'fi' | 'fo') {
    const g = new Gesture(which === 'fi' ? 'Fade in' : 'Fade out');
    const o = plain(clip), sx = e.clientX, spb = 60 / S.project.bpm;
    // a fade handle of a selected clip fades every selected audio clip by the same amount
    const all = [o, ...dragPeers(o, c => c.kind === 'audio' || c.kind === 'comp')];
    let moved = false;
    track(ev => {
      if (!moved && Math.abs(ev.clientX - sx) < 3) return; // a click on the handle is not a fade
      moved = true;
      const d = (ev.clientX - sx) / U.bw * spb;
      const out = all.map(c => { const max = c.len * spb; return which === 'fi' ? { ...c, fadeIn: clamp(c.fadeIn + d, 0, max - c.fadeOut) } : { ...c, fadeOut: clamp(c.fadeOut - d, 0, max - c.fadeIn) }; });
      const nc = out[0];
      g.update([{ op: 'putClips', clips: out }]);
      say((which === 'fi' ? 'Fade in ' : 'Fade out ') + Math.round((which === 'fi' ? nc.fadeIn : nc.fadeOut) * 1000) + ' ms');
    }, () => g.end(), 'ew-resize');
  }

  /** Paint (FL): a clip under the pointer wherever it goes — left or right, and onto other lanes. */
  function paintDrag(g: Gesture, first: Clip) {
    const taken = new Set<string>([first.track + ':0']);
    let lastBeat = first.start, lastTrack = first.track;
    trackEdge(ev => {
      const q = pt(ev), tr = q.track < 0 ? lastTrack : q.track, add: Clip[] = [];
      // every cell along the line from the last pointer sample to this one (beat and lane both), so a
      // fast sweep leaves no gaps and a diagonal one paints the lanes it crosses, not only the last
      const steps = Math.max(1, Math.ceil(Math.abs(q.beat - lastBeat) / first.len), Math.abs(tr - lastTrack));
      for (let k = 1; k <= steps; k++) {
        const b = lastBeat + (q.beat - lastBeat) * k / steps, lane = Math.round(lastTrack + (tr - lastTrack) * k / steps);
        for (const cell of paintCells(first, b, lane, S.project.tracks.length, TOTAL, taken)) {
          taken.add(cell.key);
          add.push({ ...first, id: allocId(), start: cell.start, track: cell.track });
        }
      }
      lastBeat = q.beat; lastTrack = tr;
      if (add.length) { g.update([{ op: 'putClips', clips: add }]); setU('sel', [...U.sel, ...add.map(c => c.id)]); }
    }, () => g.end(), 'copy');
  }

  function markCuts(clips: Clip[], beat: number) {
    const seen = new Set<number>();
    for (const clip of clips) {
      if (seen.has(clip.track)) continue;
      seen.add(clip.track);
      const top = tops()[clip.track], height = laneHs()[clip.track];
      if (top + height >= scrollEl.scrollTop && top <= scrollEl.scrollTop + scrollEl.clientHeight)
        editMark(gridEl, beat * U.bw, top + 1, 2, Math.max(1, height - 2));
    }
  }
  function splitClip(id: Id, beat: number, withSelection = true) {
    markCuts(A.sliceAt(id, beat, withSelection), beat);
  }

  /**
   * Slice (FL): a click cuts the clip under the pointer; dragged down or up, the line cuts every
   * clip it crosses on the lanes in between, as one undo step.
   */
  function sliceDrag(e: PointerEvent, p: { beat: number; track: number; x: number; y: number }, id: Id | null) {
    const b = snapAt(p.beat, e.altKey), x = b * U.bw, t0 = p.track;
    let t1 = t0, dragged = false;
    trackEdge(ev => {
      const q = pt(ev);
      if (!dragged && Math.abs(ev.clientY - e.clientY) < 4) return;
      dragged = true;
      if (q.track >= 0) t1 = q.track;
      setU('marquee', { x0: x, y0: p.y, x1: x, y1: q.y });
      const n = sliceAcross(rawOf(S.project).clips, b, t0, t1, () => 0).length / 2;
      say(tl('a.pl.sliceLine', { pos: fmtPos(b, sigShown()), n }));
    }, ev => {
      setU('marquee', null);
      if (ev.type !== 'pointerup') return;
      if (!dragged) { if (id) splitClip(id, b, false); return; }
      if (t0 < 0) return;
      const own = ownPieces(rawOf(S.project), sliceAcross(rawOf(S.project).clips, b, t0, t1, allocId).map(copyClip), allocId), cut = own.clips;
      if (!cut.length) return;
      commit([...own.before, { op: 'putClips', clips: cut }], tl('a.pl.sliceClips'));
      markCuts(cut, b);
      say(tl('a.pl.sliceLine', { pos: fmtPos(b, sigShown()), n: cut.length / 2 }));
    }, 'col-resize', { y: true });
  }

  function eraseDrag(id: Id | null) {
    const g = new Gesture(tl('a.pl.deleteClips'));
    const del = (cid: Id | null | undefined) => {
      if (cid == null || !S.project.clips.some(c => c.id === cid)) return;
      // a clip of a group takes its group along (FL)
      const ids = A.clipWithGroup(cid), gone = new Set(ids);
      g.update([{ op: 'removeClips', ids }]);
      if (U.sel.some(x => gone.has(x))) setU('sel', U.sel.filter(x => !gone.has(x)));
    };
    del(id);
    track(ev => { const p = pt(ev); del(hit(p.x, p.y)?.c.id); }, () => g.end(), 'not-allowed');
  }

  function muteDrag(id: Id | null) {
    if (id == null) return;
    const g = new Gesture(tl('a.pl.muteClips'));
    const val = !S.project.clips.find(c => c.id === id)!.muted;
    const set = (cid: Id | undefined) => {
      const c = S.project.clips.find(x => x.id === cid);
      if (c && c.muted !== val) g.update([{ op: 'putClips', clips: [{ ...plain(c), muted: val }] }]);
    };
    set(id);
    track(ev => { const p = pt(ev); set(hit(p.x, p.y)?.c.id); }, () => g.end());
  }

  /** The Select tool on the grid: a stretch of time across the tracks passed, on the snap (Alt: free). A click lets go of it. */
  function timeDrag(e: PointerEvent, p: { beat: number; track: number }) {
    const a0 = Math.max(0, snapAt(p.beat, e.altKey)), n = S.project.tracks.length, t0 = clamp(p.track < 0 ? n - 1 : p.track, 0, n - 1);
    const had = e.shiftKey ? U.timeSel : null;
    if (!had) selectTime(null);
    if (U.sel.length) setU('sel', []);
    trackEdge(ev => {
      const q = pt(ev), b0 = clamp(snapAt(q.beat, ev.altKey), 0, TOTAL), t1 = clamp(trackAtYClamped(q.y), 0, n - 1);
      const a = had ? Math.min(had.a, b0) : Math.min(a0, b0), b = had ? Math.max(had.b, b0) : Math.max(a0, b0);
      if (b - a < 1e-6) { if (!had) selectTime(null); return; }
      const r = { a, b, t0: had ? Math.min(had.t0, t1) : Math.min(t0, t1), t1: had ? Math.max(had.t1, t1) : Math.max(t0, t1) }, was = U.timeSel;
      if (was && was.a === r.a && was.b === r.b && was.t0 === r.t0 && was.t1 === r.t1) return;
      selectTime(r);
      say(tl('a.ts.say', { a: fmtPos(r.a, sigShown()), b: fmtPos(r.b, sigShown()), n: r.t1 - r.t0 + 1 }));
    }, null, 'text');
  }

  function marqueeDrag(e: PointerEvent, p: { x: number; y: number }, clickId: Id | null) {
    const initial = [...U.sel];
    const base = e.shiftKey ? initial : [];
    const x0 = p.x, y0 = p.y;
    // Over a clip, wait for drag movement so a plain Ctrl+click can still toggle it.
    let dragging = clickId == null;
    if (dragging) setU({ marquee: { x0, y0, x1: x0, y1: y0 }, sel: base });
    const update = (ev: PointerEvent) => {
      if (!dragging && Math.abs(ev.clientX - e.clientX) + Math.abs(ev.clientY - e.clientY) < 3) return;
      dragging = true;
      const q = pt(ev), bw = U.bw, t = tops();
      const ax = Math.min(x0, q.x), bx = Math.max(x0, q.x), ay = Math.min(y0, q.y), by = Math.max(y0, q.y);
      const clips = rawOf(S.project).clips;
      // a box that touches a clip of a group selects the group (FL: selecting any clip of a group selects all)
      const hits = withGroups(clips.filter(c => c.start * bw < bx && (c.start + c.len) * bw > ax && t[c.track] < by && t[c.track + 1] > ay).map(c => c.id), clips);
      const sel = [...new Set([...base, ...hits])], cur = U.sel;
      // the box moves every frame, the selection only when it crosses a clip
      const same = sel.length === cur.length && sel.every((id, i) => id === cur[i]);
      setU(same ? { marquee: { x0, y0, x1: q.x, y1: q.y } } : { marquee: { x0, y0, x1: q.x, y1: q.y }, sel });
    };
    trackEdge(update, ev => {
      if (ev.type === 'pointerup' && clickId != null && !dragging) {
        update(ev);
        if (!dragging) setU('sel', initial.includes(clickId) ? initial.filter(id => id !== clickId) : [...initial, clickId]);
      }
      setU('marquee', null);
      say(tl('a.pl.selected', { n: U.sel.length }));
    }, 'crosshair');
  }

  function rightDown(e: PointerEvent, h: Hit | null) {
    e.preventDefault();
    const sx = e.clientX, sy = e.clientY;
    const ev = (x: PointerEvent): PlRightEv => ({ clientX: x.clientX, clientY: x.clientY, ...pt(x) });
    // FL: right-click deletes, right-drag deletes what it crosses, a double right-click on
    // empty space held and swept mutes (playlistRight.ts). A comp boundary keeps its menu.
    playlistRightDown({
      clips: () => rawOf(S.project).clips,
      onSegment: clipsOnSegment,
      gesture: label => new Gesture(label),
      sel: () => U.sel,
      setSel: ids => setU('sel', ids),
      track: (move, up) => track(x => move(ev(x)), x => up(ev(x))),
      cursor: dragCursor,
      say,
      boundaryMenu: () => openBoundaryMenu(sx, sy, h!.c, h!.bnd!),
    }, ev(e), h ? { id: h.c.id, boundary: h.edge === 'cb' } : null);
  }

  const gridDbl = (e: MouseEvent) => {
    const p = pt(e), h = hit(p.x, p.y);
    if (!h) {
      return;
    }
    if (h.c.kind === 'comp') {
      // its name bar opens it in the sample editor on the take heard there (like an audio clip's); its body shows the takes
      if (h.head) { const cp = compById(h.c.ref); A.openEditor(h.c.id, cp ? takeAt(h.c, cp, toComp(h.c, p.beat)) : undefined); return; }
      if (!U.sel.includes(h.c.id)) setU('sel', [h.c.id]); CA.toggleTakes(h.c.track); return;
    }
    // the envelope handles its own double-clicks (add / delete a point, straighten); on the header: every point
    if (h.c.kind === 'auto') {
      const a = autoById(h.c.ref);
      if (a && p.y < envGeom(h.c).by) { setU('autoSel', { clip: h.c.id, idx: a.points.map((_, i) => i) }); say(tl('a.pl.ptsSelected', { n: a.points.length })); }
      return;
    }
    setU('cur', { kind: h.c.kind, ref: h.c.ref, clipId: h.c.id });
    if (h.c.kind === 'audio') {
      // a pin's double-click un-pins it; anywhere else opens the sample editor
      if (h.warp != null) {
        const c = plain(h.c);
        commit([{ op: 'putClips', clips: [removeWarp(c, h.warp)] }], tl('a.pl.warpClear'));
        say(tl('a.pl.warpPins', { n: (c.warp?.length ?? 1) - 1 }));
        return;
      }
      A.openEditor(h.c.id);
    }
    if (h.c.kind === 'pat') {
      if (trackInstrument(S.project, h.c.track) != null) openNoteClip(h.c); else openPattern(h.c.ref, true);
    }
  };

  // ---------- inline automation envelope editing ----------
  const envGeom = (c: Clip) => {
    const t = tops(), cy = t[c.track] + 1, by = cy + 15, bh = laneHs()[c.track] - 2 - 15, pad = 3;
    return { by, bh, X: (tt: number) => (c.start + tt - c.offset) * U.bw, Y: (v: number) => by + pad + (1 - v) * (bh - 2 * pad), T: (x: number) => x / U.bw - c.start + c.offset, V: (y: number) => clamp(1 - (y - by - pad) / (bh - 2 * pad), 0, 1) };
  };
  /** `envGeom` with the points where they are drawn: one on the clip's edge just inside it. */
  const pickGeom = (c: Clip) => insetGeom(envGeom(c), c.start * U.bw, c.start * U.bw + Math.max(3, c.len * U.bw - 1));
  const sameHit = (a: EnvHit | null, b: EnvHit | null) => a === b || (!!a && !!b && a.kind === b.kind && a.i === b.i);
  /** The point or handle of automation clip `c` under (x, y): none on its header or beyond its envelope. */
  const envAt = (c: Clip, x: number, y: number): EnvHit | null => {
    const a = autoById(c.ref); if (!a) return null;
    const G = pickGeom(c); if (y < G.by || G.bh < 14) return null;
    return hitEnv(a.points, G, x, y);
  };
  const putEnv = (a: Automation, points: AutoPoint[]): Op => ({ op: 'putAutomation', automation: { ...plain(a), points } });
  const withTension = (q: AutoPoint, k: number): AutoPoint => { const { tension: _t, ...r } = q; return Math.abs(k) < 1e-3 ? r : { ...r, tension: k }; };
  const valText = (a: Automation, v: number) => autoValueText(rawOf(S.project), S.catalog, a.target, v);
  /** Straightens the segments ending at `idx` (tension back to 0). */
  const straighten = (a: Automation, idx: number[]) => {
    commit([putEnv(a, plain(a.points).map((q, i) => (idx.includes(i) ? withTension(q, 0) : q)))], tl('a.pl.straighten'));
    say(tl('a.pl.straighten'));
  };
  /** Edits points and tension handles below the clip header. Returns false for clip-level gestures. */
  const envDown = (e: PointerEvent, c: Clip, x: number, y: number): boolean => {
    const a = autoById(c.ref); if (!a) return false;
    const G = envGeom(c);
    if (y < G.by || G.bh < 14) return false;
    if (e.button === 0 && (U.tool === 'erase' || U.tool === 'mute' || U.tool === 'slice')) return false;
    const pts = plain(a.points), hit = hitEnv(pts, pickGeom(c), x, y), modK = e.ctrlKey || e.metaKey;
    const right = e.button === 2;
    e.preventDefault(); closeMenu();
    if (!U.sel.includes(c.id)) setU('sel', [c.id]);
    if (hit?.kind === 'point') {
      if (right && e.shiftKey) {
        const { clientX, clientY } = e;
        track(() => {}, () => openPointMenu(clientX, clientY, c, hit.i));
        return true;
      }
      if (right || dblCheck('ap' + c.id + ':' + hit.i)) {
        const left = deletePoints(pts, new Set([hit.i]));
        if (!left) { say(tl('a.pl.autoMinPoint')); return true; }
        commit([putEnv(a, left)], tl('a.pl.deletePoint')); setU('autoSel', null); say(tl('a.pl.pointDeleted'));
        return true;
      }
      const cur = U.autoSel?.clip === c.id ? U.autoSel.idx : [];
      if (e.shiftKey && !modK) {
        // Shift+click: add to / take from the selection
        const next = cur.includes(hit.i) ? cur.filter(i => i !== hit.i) : [...cur, hit.i].sort((p, q) => p - q);
        setU('autoSel', next.length ? { clip: c.id, idx: next } : null);
        say(tl('a.pl.ptsSelected', { n: next.length }));
        return true;
      }
      const sel = cur.includes(hit.i) ? cur : [hit.i];
      setU('autoSel', { clip: c.id, idx: sel });
      pointDrag(e, c, a, G, pts, sel, hit.i, new Gesture(tl('a.pl.movePoint')));
      return true;
    }
    if (hit?.kind === 'handle') {
      if (right || dblCheck('ah' + c.id + ':' + hit.i)) { straighten(a, [hit.i]); return true; }
      tensionDrag(e, a, pts, hit.i);
      return true;
    }
    if (modK) { pointMarquee(e, c, a, G, e.shiftKey); return true; }
    if (right || dblCheck('ab' + c.id)) { addAndDrag(e, c, a, G, x, y); return true; }
    setU('autoSel', null);
    // the pencil draws the line freehand; the clip moves by its name bar
    if (e.button === 0 && drawing()) { drawEnv(e, c, a, G, x, y); return true; }
    return false;
  };
  /** The pencil on an automation clip: the line follows the pointer; with Shift it is straight from where it began. */
  function drawEnv(e: PointerEvent, c: Clip, a: Automation, G: ReturnType<typeof envGeom>, x: number, y: number) {
    const pts0 = plain(a.points), T = (px: number) => clamp(G.T(px), c.offset, c.offset + c.len), t0 = T(x), v0 = G.V(y), s = new Stroke();
    let g: Gesture | null = null;
    s.start(t0, v0);
    trackEdge(ev => {
      if (!g && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < 3) return;
      g ??= new Gesture(tl('a.pl.autoDraw'));
      const q = pt(ev), t1 = T(ev.shiftKey ? envX(c, G, q.x, ev.altKey) : q.x), v = G.V(q.y);
      s.add(t1, v);
      const path = ev.shiftKey ? [{ t: t0, v: v0 }, { t: t1, v }].sort((p, r) => p.t - r.t) : s.path;
      g.update([putEnv(a, drawInto(pts0, path))]);
      say(a.name + ' · ' + valText(a, v));
    }, () => g?.end(), 'crosshair', { x: true });
  }
  /** Grid x moved to the snap (Alt: as it is). */
  const envX = (c: Clip, G: ReturnType<typeof envGeom>, x: number, free: boolean) => G.X(envT(c, G, x, free));
  /** Envelope time at grid x, on the playlist's snap (Alt: free). */
  const envT = (c: Clip, G: ReturnType<typeof envGeom>, x: number, free: boolean) => snapAt(G.T(x) + c.start - c.offset, free) - c.start + c.offset;
  function pointDrag(e: PointerEvent, c: Clip, a: Automation, G: ReturnType<typeof envGeom>, pts0: AutoPoint[], sel: number[], lead: number, g: Gesture) {
    const set = new Set(sel), l = pts0[lead], sx = e.clientX, sy = e.clientY;
    let moved = false;
    track(ev => {
      if (!moved && Math.hypot(ev.clientX - sx, ev.clientY - sy) < 3) return;
      moved = true;
      const q = pt(ev);
      // the point under the pointer snaps; the rest of the selection follows by as much
      const dt = ev.ctrlKey || ev.metaKey ? 0 : envT(c, G, q.x, ev.altKey) - l.t;
      const dv = ev.shiftKey ? 0 : G.V(q.y) - l.v;
      const m = movePoints(pts0, set, dt, dv);
      g.update([putEnv(a, m.points)]);
      const p = m.points[lead];
      say(a.name + ' · ' + valText(a, p.v) + ' · ' + fmtPos(c.start + p.t - c.offset, sigShown()) + (sel.length > 1 ? ' · ' + tl('a.pl.ptsSelected', { n: sel.length }).split(' · ')[0] : ''));
    }, () => g.end(), 'grabbing');
  }
  function tensionDrag(e: PointerEvent, a: Automation, pts0: AutoPoint[], i: number) {
    const A0 = pts0[i - 1], B0 = pts0[i], k0 = B0.tension ?? 0, sy = e.clientY;
    const g = new Gesture(tl('a.pl.bend'));
    track(ev => {
      const k = dragTension(k0, ev.clientY - sy, A0, B0, ev.ctrlKey || ev.metaKey);
      g.update([putEnv(a, pts0.map((q, j) => (j === i ? withTension(q, k) : q)))]);
      say(B0.shape === 'stairs' ? tl('a.pl.steps', { n: stairsOf(k) }) : B0.shape === 'pulse' || B0.shape === 'wave' ? tl('a.pl.cycles', { n: cyclesOf(k) }) : tl('a.pl.bend') + ' · ' + Math.round(k * 100) + '%');
    }, () => g.end(), 'ns-resize');
  }
  /** Adds a point at the press and keeps it under the pointer until release (FL's right-click). */
  function addAndDrag(e: PointerEvent, c: Clip, a: Automation, G: ReturnType<typeof envGeom>, x: number, y: number) {
    const { points, i } = addPoint(plain(a.points), Math.max(0, envT(c, G, x, e.altKey)), G.V(y));
    const g = new Gesture(tl('a.pl.addPoint'));
    g.update([putEnv(a, points)]);
    editMark(gridEl, G.X(points[i].t) - 6, G.Y(points[i].v) - 6, 12, 12, true);
    setU('autoSel', { clip: c.id, idx: [i] });
    say(a.name + ' · ' + valText(a, points[i].v) + ' · ' + fmtPos(c.start + points[i].t - c.offset, sigShown()));
    pointDrag(e, c, a, G, points, [i], i, g);
  }
  /** Ctrl+drag on an envelope: a box that selects its points (Shift adds to the selection). */
  function pointMarquee(e: PointerEvent, c: Clip, a: Automation, G: ReturnType<typeof envGeom>, additive: boolean) {
    const p0 = pt(e), base = additive && U.autoSel?.clip === c.id ? U.autoSel.idx : [];
    setU({ marquee: { x0: p0.x, y0: p0.y, x1: p0.x, y1: p0.y }, autoSel: base.length ? { clip: c.id, idx: base } : null });
    track(ev => {
      const q = pt(ev);
      const idx = [...new Set([...base, ...pointsInBox(a.points, G, p0.x, p0.y, q.x, q.y)])].sort((m, n) => m - n);
      setU({ marquee: { x0: p0.x, y0: p0.y, x1: q.x, y1: q.y }, autoSel: idx.length ? { clip: c.id, idx } : null });
    }, () => {
      setU('marquee', null);
      const n = U.autoSel?.clip === c.id ? U.autoSel.idx.length : 0;
      say(n ? tl('a.pl.ptsSelected', { n }) : tl('a.pl.autoEditHint'));
    }, 'crosshair');
  }
  /** A point's menu: its value, the curve of the segment(s) ending at it, delete. Acts on the
   *  whole selection when the point is in it. */
  function openPointMenu(x: number, y: number, c: Clip, i: number) {
    const a = autoById(c.ref); if (!a || !a.points[i]) return;
    const sel = U.autoSel?.clip === c.id && U.autoSel.idx.includes(i) ? [...U.autoSel.idx] : [i];
    const segs = sel.filter(j => j > 0), q = a.points[i];
    const shapes: [CurveShape, string][] = [['curve', 'a.pl.shape.curve'], ['double', 'a.pl.shape.double'], ['hold', 'a.pl.shape.hold'], ['stairs', 'a.pl.shape.stairs'],
      ['pulse', 'a.pl.shape.pulse'], ['wave', 'a.pl.shape.wave'], ['halfSine', 'a.pl.shape.halfSine']];
    const shapeOf = (j: number) => a.points[j].shape ?? 'curve';
    const items: MenuItem[] = [
      { t: 'title', label: valText(a, q.v) + ' · ' + fmtPos(c.start + q.t - c.offset, sigShown()) + (sel.length > 1 ? ' · ×' + sel.length : '') },
      { t: 'item', label: tl('a.pl.typeValue'), act: () => openRename(x, y, valText(a, q.v), txt => {
        const v = parseAutoValue(rawOf(S.project), S.catalog, a.target, txt);
        if (v == null) { say(tl('a.pl.badValue', { v: txt })); return; }
        const cur = autoById(c.ref); if (!cur) return;
        commit([putEnv(cur, plain(cur.points).map((p, j) => (sel.includes(j) ? { ...p, v } : p)))], tl('a.pl.movePoint'));
        say(cur.name + ' · ' + valText(cur, v));
      }, tl('a.pl.valueTitle')) },
      { t: 'sep' },
      { t: 'sec', label: tl('a.pl.curveType') },
      ...shapes.map(([sh, key]): MenuItem => ({
        t: 'item', label: tl(key as Parameters<typeof tl>[0]), disabled: !segs.length, checked: segs.length > 0 && segs.every(j => shapeOf(j) === sh),
        act: () => { commit([putEnv(a, setShape(plain(a.points), segs, sh))], tl('a.pl.curveType') + ' · ' + tl(key as Parameters<typeof tl>[0])); },
      })),
      { t: 'item', label: tl('a.pl.straighten'), disabled: !segs.some(j => a.points[j].tension), act: () => straighten(a, segs) },
      { t: 'sep' },
      { t: 'item', label: tl('a.pl.deletePoint') + (sel.length > 1 ? ' ×' + sel.length : ''), kbd: 'Del', danger: true, act: () => { setU('autoSel', { clip: c.id, idx: sel }); A.deleteAutoPoints(); } },
    ];
    openMenu(x, y, items, 40 + items.length * 26);
  }

  // ---------- menus ----------
  // ---------- swipe comping ----------
  /** Dragging across a take lane writes that range of the take into the comp. */
  function swipeDrag(e: PointerEvent, L: LaneHit) {
    const clip = plain(L.clip), comp = plain(L.comp), take = plain(L.take);
    const lo = Math.max(take.start, clip.offset), hi = Math.min(takeEnd(take), clip.offset + clip.len);
    if (hi <= lo) { say(tl('a.pl.takeOutside', { name: take.name })); return; }
    const at = (ev: PointerEvent) => clamp(toComp(clip, snapAt(pt(ev).beat, ev.altKey)), lo, hi);
    const a = at(e), sx = e.clientX;
    let g: Gesture | null = null;
    track(ev => {
      if (!g && Math.abs(ev.clientX - sx) < 3) return;
      const b = at(ev), from = Math.min(a, b), to = Math.max(a, b);
      if (to - from < 1e-6) return;
      if (!g) g = new Gesture('Comping');
      g.update([{ op: 'putComp', comp: { ...comp, regions: writeRange(comp, take.id, from, to) } }]);
      setU('compSel', { clipId: clip.id, from, to });
      say(take.name + ' · ' + fmtPos(toTimeline(clip, from), sigShown()) + ' – ' + fmtPos(toTimeline(clip, to), sigShown()) + tl('a.pl.takeHint'));
    }, () => {
      if (g) { g.end(); return; }
      setU('compSel', null);
      say(tl('a.pl.swipeHint'));
    }, 'text');
  }
  /**
   * Shift+drag on a take lane slides the take's audio under it — the fix for a take that
   * came out late or early (Ctrl+Shift: every take of the comp, for a recording offset
   * that was off). Not snapped: timing fixes are milliseconds.
   */
  function takeSlipDrag(e: PointerEvent, L: LaneHit, all: boolean) {
    const comp = plain(L.comp), take = plain(L.take);
    const tempo = tempoClock(S.project.tempoPoints, S.project.bpm);
    const ids = all ? comp.takes.map(t => t.id) : [take.id];
    const origin = L.clip.start - L.clip.offset;
    const windows = new Map(comp.takes.map(t => {
      const start = origin + t.start;
      return [t.id, {
        spb: tempo.secondsPerBeat(start),
        source: S.project.sources.find(s => s.id === t.ref)?.dur ?? 0,
        span: tempo.secondsAt(start + t.len) - tempo.secondsAt(start),
      }] as const;
    }));
    const sourceWindow = (t: Take) => windows.get(t.id)!;
    const time0 = tempo.secondsAt(pt(e).beat), sx = e.clientX;
    let g: Gesture | null = null;
    track(ev => {
      if (!g && Math.abs(ev.clientX - sx) < 3) return;
      const r = slipTakes(comp, ids, tempo.secondsAt(pt(ev).beat) - time0, sourceWindow);
      if (!g && r.d === 0) return;
      if (!g) g = new Gesture(tl('a.pl.takeSlip'));
      g.update([{ op: 'putComp', comp: r.comp }]);
      const ms = Math.round(r.d * 1000);
      say(tl(all ? 'a.pl.takeSlipAll' : 'a.pl.takeSlipOne', { name: take.name, ms: (ms > 0 ? '+' : '') + ms }));
    }, () => {
      if (g) g.end();
      else say(tl('a.pl.takeSlipHint'));
    }, 'ew-resize');
  }
  function boundaryDrag(e: PointerEvent, clip: Clip, i: number) {
    const cp = compById(clip.ref); if (!cp) return;
    const comp = plain(cp), c = plain(clip), b = boundaries(comp.regions)[i]; if (!b) return;
    const g = new Gesture(tl('a.pl.compBoundary')), sx = e.clientX;
    track(ev => {
      if (Math.abs(ev.clientX - sx) < 2) return;
      const cb = toComp(c, snapAt(pt(ev).beat, ev.altKey));
      const regions = moveBoundary(comp, b, cb, 1 / 32);
      g.update([{ op: 'putComp', comp: { ...comp, regions } }]);
      const r = b.left >= 0 ? regions[b.left].to : regions[b.right].from;
      say(tl('a.pl.compBoundaryAt', { pos: fmtPos(toTimeline(c, r), sigShown()) }));
    }, () => g.end(), 'col-resize');
  }
  function openBoundaryMenu(x: number, y: number, clip: Clip, i: number) {
    const comp = compById(clip.ref); if (!comp) return;
    const b = boundaries(comp.regions)[i]; if (!b) return;
    const cur = boundaryXfade(comp, b), own = (b.right >= 0 ? comp.regions[b.right] : comp.regions[b.left])?.xfade;
    const set = (v: number | null, label: string) => { CA.putComp({ ...plain(comp), regions: setBoundaryXfade(comp, b, v) }, tl('a.pl.boundaryXfade')); say(label); };
    openMenu(x, y, [
      { t: 'title', label: tl('a.pl.boundaryTitle', { pos: fmtPos(toTimeline(clip, b.at), sigShown()), ms: Math.round(cur * 1000) }) },
      { t: 'chips', label: 'Crossfade', options: XF.map(v => v * 1000 + ' ms'), active: XF.findIndex(v => Math.abs(v - cur) < 1e-6), pick: k => set(XF[k], tl('a.pl.boundaryXfadeMs', { ms: XF[k] * 1000 })) },
      { t: 'item', label: tl('a.pl.compDefault', { ms: Math.round(comp.xfade * 1000) }), disabled: own == null, act: () => set(null, tl('a.pl.boundaryXfadeDef')) },
    ], 130);
  }

  async function editWarpPins(c: Clip, subdivision?: number) {
    const { id, ref } = c;
    try {
      const detect = subdivision == null || !c.warp?.length;
      const pairs = detect ? await be().sourceOnsets(ref) : new Float32Array();
      const now = S.project.clips.find(x => x.id === id);
      if (!now || now.ref !== ref || now.kind !== 'audio' || now.resample || (detect && now.rev)) {
        say(tl('a.pl.warpGone')); return;
      }
      const o = plain(now), dur = S.project.sources.find(s => s.id === ref)?.dur ?? 0;
      if (subdivision != null) {
        const result = quantizeWarp(o, pairs, dur, S.project.bpm, subdivision);
        if (result.changed) commit([{ op: 'putClips', clips: [result.clip] }], tl('a.pl.quantizeAudio'));
        say(tl('a.pl.quantizedPins', { n: result.moved }));
      } else {
        const seconds: number[] = [];
        for (let i = 0; i + 1 < pairs.length; i += 2) seconds.push(pairs[i] * dur);
        const pinned = markersAtTransients(o, seconds, dur);
        if (!pinned) { say(tl('a.pl.warpFull')); return; }
        commit([{ op: 'putClips', clips: [pinned] }], tl('a.pl.warpTransients'));
        say(tl('a.pl.warpPins', { n: pinned.warp?.length ?? 0 }));
      }
    } catch { say(tl('a.pl.warpOnsetsFail')); }
  }

  function openClipMenu(x: number, y: number, c: Clip, p: { beat: number }) {
    if (!U.sel.includes(c.id)) setU('sel', A.clipWithGroup(c.id));
    if (c.kind === 'comp') return openCompMenu(x, y, c, p);
    const src = srcOf(c), isPat = c.kind === 'pat';
    // Rename and the swatches change what the clip plays (the pattern, sample or automation): every
    // clip of it follows. Rename's tooltip says so, with how many clips that is (FL: "Rename / color
    // pattern"); the swatches need no heading
    const copies = S.project.clips.filter(v => v.kind === c.kind && v.ref === c.ref).length;
    const what = (k: 'pat' | 'audio' | 'auto') => tl(k === 'pat' ? 'a.pl.whatPat' : k === 'audio' ? 'a.pl.whatAudio' : 'a.pl.whatAuto');
    const scopeTip = (k: 'pat' | 'audio' | 'auto') => copies > 1 ? tl('a.pl.scopeTipN', { what: what(k), n: copies }) : tl('a.pl.scopeTip', { what: what(k) });
    const clipGradientItems = (): MenuItem[] => {
      if (U.sel.length < 2) return [];
      const selClips = S.project.clips.filter(v => U.sel.includes(v.id) && v.kind !== 'comp').sort((a, b) => a.track - b.track || a.start - b.start);
      const uniq = new Set(selClips.map(v => `${v.kind}:${v.ref}`));
      if (uniq.size < 2) return [];
      const firstCol = (srcOf(selClips[0]) as { color?: string } | undefined)?.color ?? '#e0a3da';
      const lastCol = (srcOf(selClips[selClips.length - 1]) as { color?: string } | undefined)?.color ?? '#ff8fc4';
      return [{ t: 'item', label: tl('a.ui.gradient'), act: () => openGradient(x, y, firstCol, lastCol, uniq.size, cols => A.gradientClips([...U.sel], cols)) }];
    };
    if (c.kind === 'auto') {
      const a = autoById(c.ref);
      openMenu(x, y, [
        { t: 'title', label: tl('a.pl.autoPrefix') + (a?.name ?? '') },
        { t: 'item', label: tl('a.pl.renameAuto'), title: scopeTip('auto'), act: () => openRename(x, y, a?.name ?? '', v => A.setSrcProp(c, { name: v })) },
        { t: 'swatches', current: a?.color, pick: col => A.setSrcProp(c, { color: col }) },
        ...clipGradientItems(),
        { t: 'sep' },
        { t: 'item', label: c.muted ? tl('a.pl.unmute') : tl('a.pl.mute'), kbd: 'Alt+M', act: A.toggleMuteSel },
        { t: 'item', label: tl('a.pl.duplicate'), kbd: 'Ctrl+B', act: A.duplicate },
        ...groupItems(),
        { t: 'item', label: tl('a.pl.splitHere'), act: () => splitClip(c.id, snapAt(p.beat, false)) },
        { t: 'item', label: tl('a.pl.selAllAuto'), act: () => setU('sel', S.project.clips.filter(v => v.kind === 'auto' && v.ref === c.ref).map(v => v.id)) },
        { t: 'item', label: tl('a.pl.lfoGenerate'), title: tl('a.au.lfoRegionClip'), act: () => generateLfo(c.id) },
        { t: 'sep' },
        { t: 'item', label: tl('a.pl.deleteClip'), kbd: 'Del', danger: true, act: () => A.delIds(U.sel.includes(c.id) ? [...U.sel] : A.clipWithGroup(c.id)) },
        { t: 'item', label: tl('a.pl.deleteAutoAll'), danger: true, act: () => { commit([{ op: 'removeAutomation', id: c.ref }], tl('a.pl.deleteAuto')); setU('autoSel', null); } },
      ], 380);
      return;
    }
    const all = () => setU('sel', S.project.clips.filter(v => v.kind === c.kind && v.ref === c.ref).map(v => v.id));
    const rename = {
      label: tl(isPat ? 'a.pl.renamePat' : 'a.pl.renameAudio'),
      title: scopeTip(isPat ? 'pat' : 'audio'),
      act: () => openRename(x, y, src?.name ?? '', v => A.setSrcProp(c, { name: v })),
    };
    const splits = [
      { label: tl('a.pl.splitHere'), act: () => splitClip(c.id, snapAt(p.beat, false)) },
      { label: tl('a.pl.splitAtHead'), act: () => splitClip(c.id, curBeat()) },
    ];
    const selectSource: MenuItem = { t: 'item', label: tl('a.pl.selAllSource'), act: all };
    // Auto chords: chords under what plays in the loop region (or this clip's bars), audio loops included
    const autoChords: MenuItem = { t: 'item', label: tl('b.pl.autoChordsMenu'), title: tl('b.pl.autoChordsTip'), act: () => setAutoChords({ kind: 'song', ...autoChordsRange(S.project, c) }) };
    const exportsInPlace: MenuItem[] = [
      { t: 'item', label: tl('a.pl.inPlace'), kbd: 'Ctrl+Alt+E', title: tl('a.pl.inPlaceTip'), act: () => void A.exportInPlace(c) },
      ...(S.project.loop ? [{ t: 'item', label: tl('a.pl.inPlaceRange'), title: tl('a.pl.inPlaceRangeTip'), disabled: !A.rangeInPlaceClips().length, act: () => void A.exportRangeInPlace() } as MenuItem] : []),
    ];
    const items: MenuItem[] = [
      { t: 'title', label: (isPat ? 'Pattern · ' : 'Audio · ') + (src?.name ?? ''), rename: isPat ? undefined : rename },
      ...(isPat ? [{ t: 'item', ...rename } as const] : []),
      { t: 'swatches', current: (src as { color?: string } | undefined)?.color, pick: col => A.setSrcProp(c, { color: col }) },
      ...clipGradientItems(),
      isPat ? { t: 'sec', label: tl('a.pl.secEdit') } : { t: 'sep' },
      { t: 'item', label: c.muted ? tl('a.pl.unmute') : tl('a.pl.mute'), kbd: 'Alt+M', act: A.toggleMuteSel },
      ...(isPat ? [
        { t: 'item', label: tl('a.pl.duplicate'), kbd: 'Ctrl+B', act: A.duplicate } as MenuItem,
        { t: 'sub', label: tl('a.pl.clipboard'), items: [
          { t: 'item', label: tl('a.pl.copy'), kbd: 'Ctrl+C', act: A.copy },
          { t: 'item', label: tl('a.pl.cut'), kbd: 'Ctrl+X', act: A.cut },
        ] } as MenuItem,
      ] : []),
      ...groupItems(),
      isPat ? { t: 'sub', label: tl('a.pl.split'), items: splits.map(split => ({ t: 'item', ...split })) }
        : { t: 'chips', label: tl('a.pl.split'), options: [tl('a.pl.splitChipHere'), tl('a.pl.splitChipHead')],
            optionLabels: splits.map(split => split.label), active: -1, pick: i => splits[i].act() },
      ...(isPat ? [
        { t: 'sec', label: 'Pattern' } as MenuItem,
        { t: 'item', label: tl('a.pl.editPattern'), kbd: tl('a.pl.dblClick'), act: () => openPattern(c.ref, true) } as MenuItem,
        { t: 'item', label: tl('a.pl.dupLinked'), title: tl('a.pl.dupLinkedTip'), act: () => { if (!U.sel.includes(c.id)) setU('sel', [c.id]); A.duplicate(true); } } as MenuItem,
        { t: 'item', label: tl('a.pl.makeUnique'), act: () => A.makeUnique(c) } as MenuItem,
        // FL's pattern restructuring: many clips into one pattern, one pattern into one per channel
        ...((() => {
          const many = A.selPatClipCount() >= 2;
          const pt = S.project.patterns.find(x => x.id === c.ref);
          const multi = !!pt && new Set(pt.notes.map(n => n.ch)).size >= 2;
          return [
            { t: 'item', label: tl('a.pl.merge'), kbd: 'Ctrl+G', disabled: !many, title: many ? tl('a.pl.mergeTip') : tl('a.pl.mergeNeedTwo'), act: A.mergePatternClips } as MenuItem,
            { t: 'item', label: tl('b.pm.split'), disabled: !multi, title: multi ? tl('b.pm.splitTitle') : tl('b.st.splitOne'), act: () => pt && splitByChannel(pt) } as MenuItem,
          ];
        })()),
        { t: 'item', label: tl('a.var.menu'), act: () => openVariation(c, p.beat) } as MenuItem,
        autoChords,
        // the voice bake: the pattern's lyrics become a sung audio clip; the pattern stays
        ...((() => {
          const hasLyric = S.project.patterns.find(x => x.id === c.ref)?.notes.some(n => n.lyric != null);
          return [{ t: 'item', label: tl('a.pl.bakeVoice'), disabled: !hasLyric, title: hasLyric ? tl('a.pl.bakeVoiceTip') : tl('a.pl.bakeVoiceNoLyrics'), act: () => void A.bakeVoice(c.id) } as MenuItem];
        })()),
      ] : [
        // the audio clip's own menu holds what is done to the clip from here; its volume, stretch method
        // and editor (double-click) live in the Sample editor
        { t: 'sep' } as MenuItem,
        ...(c.kind === 'audio' ? [
          ...(c.ref in S.missing ? [{ t: 'item', label: tl('d.miss.menu'), title: S.missing[c.ref], act: () => setU('missingOpen', true) } as MenuItem] : []),
          { t: 'item', label: tl('d.redo.line'), title: tl('d.redo.tip'), act: () => void redoLineAt(c, p.beat) } as MenuItem,
          { t: 'item', label: tl('a.pl.makeUnique'), title: tl('a.pl.makeUniqueAudioTip'), act: () => A.makeUnique(c) } as MenuItem,
          { t: 'item', label: tl('a.pl.editPitch'), kbd: c.tune?.notes.length ? tl('a.pl.edited') : '', act: () => A.openPitchEditor(c.id) } as MenuItem,
          ...(S.stretching[c.id] ? [{ t: 'item', label: tl('a.pl.stretchFailed'), title: S.stretching[c.id], disabled: true, act: () => {} } as MenuItem] : []),
          { t: 'item', label: tl('a.pl.detectTempoKey'), act: () => A.openMusicAnalysis({ clipId: c.id }) } as MenuItem,
          autoChords,
          { t: 'sub', label: tl('a.pl.audioTools'), items: [
            { t: 'item', label: tl('d.map.menu'), title: tl('d.map.tip'), act: () => openMap(c.id) },
            { t: 'item', label: tl('a.pl.extractStems'), title: tl('a.pl.extractStemsTip'), act: () => openStems(c.id) },
            { t: 'item', label: tl('a.pl.cleanup'), title: tl('a.pl.cleanupTip'), disabled: c.ref in S.missing, act: () => openCleanup(c.id) },
            { t: 'item', label: tl('a.var.menu'), act: () => openVariation(c, p.beat) },
            ...(c.ref in S.missing ? [] : [extractMenu(tl('b.gv.extract'), () => ({ clipId: c.id }))]),
            { t: 'sep' },
            { t: 'item', label: tl('a.pl.autoVocalSing'), act: () => void A.autoVocal(c.id, 'natural'), title: tl('a.pl.autoVocalSingTip') },
            { t: 'item', label: tl('a.pl.autoVocalRap'), act: () => void A.autoVocal(c.id, 'hard'), title: tl('a.pl.autoVocalRapTip') },
          ] } as MenuItem,
          { t: 'sub', label: tl('b.sm.wt.title'), items: [
            ...STRETCH_MODES.map((m): MenuItem => ({ t: 'item', label: tl(m.label), title: tl(m.tip), checked: !c.resample && stretchMode(c.stretchMode) === m, act: () => A.setStretchMode(c, m.id) })),
            { t: 'item', label: tl('b.sm.wt.repitch'), title: tl(c.warp?.length ? 'd.smp.resampleWarped' : 'b.sm.wt.repitchTip'), checked: !!c.resample, disabled: !!c.warp?.length, act: () => A.setStretchMethod(c, true) },
          ] } as MenuItem,
          ...(!c.resample ? [{ t: 'sub', label: tl('a.pl.timingQuantize'), items: [
            { t: 'item', label: tl('a.pl.warpAdd'), title: tl('a.pl.warpAddTip'), act: () => {
              const o = plain(c), spb = 60 / S.project.bpm;
              const dur = S.project.sources.find(s => s.id === o.ref)?.dur ?? 0;
              const t = (o.offset + clamp(p.beat - o.start, 0, o.len)) * spb;
              const nc = pinWarp(o, warpedFrom(o, t, dur), dur);
              if (!nc) { say(tl('a.pl.warpFull')); return; }
              commit([{ op: 'putClips', clips: [nc] }], tl('a.pl.warpAdd'));
              say(tl('a.pl.warpPins', { n: nc.warp?.length ?? 0 }));
            } } as MenuItem,
            { t: 'item', label: tl('a.pl.warpTransients'), title: tl(c.rev ? 'a.pl.warpTransientsRev' : 'a.pl.warpTransientsTip'), disabled: !!c.rev, act: () => void editWarpPins(c) } as MenuItem,
            { t: 'sub', label: tl('a.pl.quantizeAudio'), items: [1, 0.5, 1 / 3, 0.25, 0.125, 1 / 16].map(u => ({
              t: 'item', label: snapName(u), disabled: !!c.rev && !c.warp?.length,
              act: () => void editWarpPins(c, u),
            })) } as MenuItem,
            ...(c.warp?.length ? [{ t: 'item', label: tl('a.pl.warpClear'), act: () => {
              commit([{ op: 'putClips', clips: [{ ...plain(c), warp: [] }] }], tl('a.pl.warpClear'));
              say(tl('a.pl.warpClearDone'));
            } } as MenuItem] : []),
          ] } as MenuItem] : []),
          { t: 'sub', label: tl('a.pl.sampleExport'), items: [
            { t: 'item', label: tl('a.pl.trimRegion'), title: tl('d.smp.trim.tip'), act: () => void A.trimClip(c.id) },
            { t: 'item', label: tl('a.pl.toSampler'), title: tl('a.pl.toSamplerTip'), act: () => void samplerFromClip(c.id) },
            { t: 'item', label: tl('a.pl.toMidi'), title: tl('a.pl.toMidiTip'), disabled: c.ref in S.missing, act: () => openAudioMidi(c.id) },
            selectSource,
            { t: 'sep' },
            ...exportsInPlace,
          ] } as MenuItem,
        ] : []),
      ]),
      isPat ? { t: 'sec', label: tl('a.pl.secMix') } : { t: 'sep' },
      ...(isPat ? exportsInPlace : []),
      { t: 'item', label: tl('a.pl.mixerChannel'), act: () => openRouteMenu(c.track, x, y) },
      ...(isPat ? [selectSource] : []),
      { t: 'sep' },
      { t: 'item', label: tl('a.pl.delete'), kbd: 'Del', danger: true, act: () => A.delIds(U.sel.includes(c.id) ? [...U.sel] : A.clipWithGroup(c.id)) },
    ];
    openMenu(x, y, items, 420);
  }
  /** Group selected (Shift+G) with two or more clips selected; Ungroup (Alt+G) when the selection holds a group (FL). */
  function groupItems(): MenuItem[] {
    const clips = rawOf(S.project).clips, sel = [...U.sel], out: MenuItem[] = [];
    if (sel.length >= 2) out.push({ t: 'item', label: tl('a.pl.groupClips'), kbd: 'Shift+G', act: A.groupSel });
    if (anyGrouped(clips, sel)) out.push({ t: 'item', label: tl('a.pl.ungroupClips'), kbd: 'Alt+G', act: () => A.ungroupSel(sel) });
    return out;
  }
  function openCompMenu(x: number, y: number, c: Clip, p: { beat: number }) {
    const comp = compById(c.ref); if (!comp) return;
    const tr = S.project.tracks[c.track], open = !!(tr && U.takesOpen[tr.id]);
    const aud = S.audition[comp.id], unused = unusedTakes(comp).length;
    openMenu(x, y, [
      { t: 'title', label: comp.name + ' · ' + CA.takesLabel(comp.takes.length) },
      { t: 'item', label: tl('d.redo.line'), title: tl('d.redo.tip'), act: () => void redoLineAt(c, p.beat) },
      { t: 'item', label: tl('d.best.btn'), title: tl('d.best.tip'), disabled: comp.takes.length < 2, act: () => void pickBest(comp.id) },
      { t: 'item', label: tl('a.pl.compEditor'), kbd: tl('a.pl.dblClickName'), title: tl('a.pl.compEditorTip'), act: () => A.openEditor(c.id, takeAt(c, comp, toComp(c, p.beat))) },
      { t: 'item', label: open ? tl('a.pl.hideTakes') : tl('a.pl.showTakes'), kbd: tl('a.pl.dblClick'), act: () => CA.toggleTakes(c.track) },
      { t: 'item', label: tl('a.var.menu'), act: () => openVariation(c, p.beat) },
      ...(aud != null ? [{ t: 'item', label: tl('a.pl.endSoloPrev'), act: () => CA.audition(comp.id, null) } as MenuItem] : []),
      { t: 'item', label: tl('a.pl.rename'), act: () => openRename(x, y, comp.name, v => CA.renameComp(comp, v)) },
      { t: 'chips', label: 'Crossfade', options: XF.map(v => v * 1000 + ' ms'), active: XF.findIndex(v => Math.abs(v - comp.xfade) < 1e-6), pick: k => CA.setXfade(comp, XF[k]) },
      { t: 'sep' },
      { t: 'item', label: c.muted ? tl('a.pl.unmute') : tl('a.pl.mute'), kbd: 'Alt+M', act: A.toggleMuteSel },
      { t: 'item', label: tl('a.pl.duplicate'), kbd: 'Ctrl+B', act: A.duplicate, title: tl('a.pl.dupCompTip') },
      ...groupItems(),
      { t: 'item', label: tl('a.pl.copy'), kbd: 'Ctrl+C', act: A.copy },
      { t: 'item', label: tl('a.pl.cut'), kbd: 'Ctrl+X', act: A.cut },
      { t: 'item', label: tl('a.pl.splitHere'), act: () => splitClip(c.id, snapAt(p.beat, false)) },
      { t: 'gain', clipId: c.id },
      { t: 'item', label: tl('a.pl.mixerChannel'), act: () => insertChoiceMenu({
        value: c.insert ?? null, master: true,
        nullLabel: tl('d.smp.likeTrack', { name: insName(S.project.inserts.find(m => m.id === tr?.insert) ?? S.project.inserts[0]) }),
        free: { name: comp.name, color: tr.color }, label: tl('d.smp.routing'), wheelKey: c.id + 'route',
        ops: insert => {
          const clip = S.project.clips.find(v => v.id === c.id && v.kind === 'comp');
          return clip ? [{ op: 'putClips', clips: [{ ...plain(clip), insert }] }] : [];
        },
      }, comp.name, x, y) },
      { t: 'sep' },
      { t: 'item', label: tl('a.pl.removeUnused') + (unused ? ' (' + unused + ')' : ''), disabled: !unused, act: () => CA.removeUnused(comp) },
      { t: 'item', label: tl('a.pl.flattenComp'), title: tl('a.pl.flattenTip'), act: () => CA.flatten(c.id) },
      { t: 'sub', label: tl('a.pl.autoVocal'), items: [
        { t: 'item', label: tl('a.pl.autoVocalSing'), title: tl('a.pl.autoVocalCompTip'), act: () => void A.autoVocalComp(c.id, 'natural') },
        { t: 'item', label: tl('a.pl.autoVocalRap'), act: () => void A.autoVocalComp(c.id, 'hard') },
      ] },
      { t: 'sep' },
      { t: 'item', label: tl('a.pl.delete'), kbd: 'Del', danger: true, act: () => A.delIds(U.sel.includes(c.id) ? [...U.sel] : A.clipWithGroup(c.id)) },
    ], 470);
  }

  // ---------- ruler (ui/timeRuler: the same gestures in the Piano roll and the Pitch editor) ----------
  const ruler: RulerHost = {
    // the grid's live rect: the view may scroll under the drag (edge auto-scroll)
    beatAt: x => (x - gridLeft()) / U.bw,
    bw: () => U.bw,
    unit: alt => unit(alt),
    max: () => TOTAL,
    loop: () => S.project.loop ?? null,
    edit: label => { const g = new Gesture(label); return { set: r => g.update([{ op: 'setLoop', loop: { a: r.a, b: r.b } }]), end: () => g.end() }; },
    clear: () => { A.setLoop(null, tl('a.pl.deleteLoop')); say(tl('a.pl.loopDeleted')); },
    seek: b => A.seekSong(b),
    drawn: r => A.seekSong(r.a),
    track: (m, u, c) => trackEdge(m, u, c, { x: true }),
    snapAt,
    // the nearest bar line: a loop edge within reach of it lands there, whatever the grid (rulerSnap)
    barAt: b => snapToBar(sigShown(), b),
    key: 'ruler',
    menu: e => timelineMenu(e),
  };
  const rulerHover = (e: PointerEvent) => {
    const i = e.buttons ? sigHover() : sigHit(sigShown(), ruler.beatAt(e.clientX), U.bw);
    if (i !== sigHover()) setSigHover(i);
    (e.currentTarget as HTMLElement).style.cursor = editionCursorStyle(i != null ? 'grab' : rulerCursor(ruler, e));
  };
  const rulerDown = (e: PointerEvent) => {
    if (e.button === 0) {
      closeMenu();
      // a press on a signature chip drags that change (double-click deletes it); the
      // ruler's seek/loop gestures own the rest of the strip
      const i = sigHit(sigShown(), ruler.beatAt(e.clientX), U.bw);
      if (i != null) {
        e.preventDefault();
        if (dblCheck('sig' + i)) { commit([putSig(deleteSigPoint(sigList(), i))], tl('a.sig.delete')); say(tl('a.sig.deleted')); return; }
        sigDrag(e, sigList(), i, new Gesture(tl('a.sig.move')));
        return;
      }
    }
    rulerPress(ruler, e);
  };
  // the marker strip's empty-space press forwards to the ruler (it owns the seek and the loop
  // drag) but owns the double-click itself — add a marker — so the forwarded host skips the
  // ruler's own stamp: two writers to one tap tracker were why the strip's double-click-add
  // never fired (the ruler stamped between the two presses)
  const mkRuler: RulerHost = { ...ruler, noDbl: true };
  /** Right-click (no drag) on the ruler or an empty part of the marker strip: over a
   *  signature chip its menu, else add a marker or a signature change there (FL). The ruler
   *  opens it on release (`ruler.menu`); the keyboard's menu key still reaches it here. */
  const timelineMenu = (e: MouseEvent) => {
    e.preventDefault();
    const at = clamp(snapAt(ruler.beatAt(e.clientX), e.altKey), 0, TOTAL);
    const i = sigHit(sigShown(), ruler.beatAt(e.clientX), U.bw);
    if (i != null) {
      const p = sigList()[i];
      openMenu(e.clientX, e.clientY, [
        { t: 'title', label: `${sigText(p)} · ${fmtPos(p.beat, sigShown())}` },
        { t: 'item', label: tl('a.sig.setMeter'), act: () => askSig(e.clientX, e.clientY, p.beat, i) },
        { t: 'sep' },
        { t: 'item', label: tl('a.sig.delete'), danger: true, act: () => { commit([putSig(deleteSigPoint(sigList(), i))], tl('a.sig.delete')); say(tl('a.sig.deleted')); } },
        { t: 'sep' },
        tempoLaneMenuItem(),
      ], 110);
      return;
    }
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: fmtPos(at, sigShown()) },
      { t: 'item', label: tl('a.mk.addHere'), act: () => void MK.addMarker(at) },
      { t: 'item', label: tl('a.mk.add'), kbd: 'Alt+T', title: tl('a.mk.addTip'), act: () => void MK.addMarker() },
      { t: 'item', label: tl('a.build.setDrop'), title: tl('a.build.setDropTip'), act: () => void MK.addDrop(at) },
      { t: 'item', label: tl('a.build.addHere'), title: tl('a.build.addHereTip'), act: () => { if (MK.addDrop(at) != null) A.addFx(S.project.inserts[0].id, 'build'); } },
      { t: 'item', label: tl('a.sig.add'), act: () => askSig(e.clientX, e.clientY, at, null) },
      { t: 'sep' },
      tempoLaneMenuItem(),
    ], 110);
  };

  // ---------- signature changes (the ruler's meter chips: the bar grid reflows from each) ----------
  /** The changes as the engine compiles them (clamped, sorted, two at one beat folded to the
   *  last): every read and edit below works on this list, and one `setSigPoints` op writes
   *  it back — the same shape the tempo lane uses, without a strip of its own. */
  const sigShown = createMemo(() => compiledSig(S.project.sigPoints));
  const sigList = (): SigPoint[] => plain(sigShown());
  const putSig = (points: SigPoint[]): Op => ({ op: 'setSigPoints', points });
  const [sigHover, setSigHover] = createSignal<number | null>(null);
  /** Types a meter ("7/8") for change `i`, or a new one at `beat` when `i` is null: the
   *  default is the meter that governs there, so adding a change can also revert to 4/4. */
  const askSig = (x: number, y: number, beat: number, i: number | null) => {
    const cur = i != null ? sigList()[i] : sigAt(sigShown(), beat);
    openRename(x, y, sigText(cur), txt => {
      const m = parseSig(txt);
      if (!m) { say(tl('a.sig.badMeter', { v: txt })); return; }
      if (i != null) {
        commit([putSig(setSigMeter(sigList(), i, m.num, m.den))], tl('a.sig.setMeter'));
        say(`${sigText(sigList()[i])} · ${fmtPos(sigList()[i].beat, sigShown())}`);
      } else {
        const { points, i: ni } = addSigPoint(sigList(), beat, m.num, m.den);
        commit([putSig(points)], tl('a.sig.add'));
        say(`${sigText(points[ni])} · ${fmtPos(beat, sigShown())}`);
      }
    }, tl('a.sig.meterTitle'));
  };
  /** A chip dragged along the ruler: the change moves (Ctrl: free of the snap), between its
   *  neighbours, one undo step. */
  function sigDrag(e: PointerEvent, pts0: SigPoint[], i: number, g: Gesture) {
    const p0 = pts0[i], sx = e.clientX;
    let moved = false;
    trackEdge(ev => {
      if (!moved && Math.abs(ev.clientX - sx) < 3) return;
      moved = true;
      const b = clamp(snapAt(p0.beat + (ev.clientX - sx) / U.bw, ev.altKey || ev.ctrlKey || ev.metaKey), 0, TOTAL);
      const points = moveSigPoint(pts0, i, b);
      g.update([putSig(points)]);
      say(`${sigText(points[i])} · ${fmtPos(points[i].beat, sigShown())}`);
    }, () => { dirtyRuler = true; g.end(); }, 'grabbing', { x: true });
  }
  // the ruler repaints when the map changes (the chips and every bar line move with it)
  effect(() => {
    for (const s of S.project.sigPoints ?? []) { void s.beat; void s.num; void s.den; }
    sigHover();
    dirtyRuler = true;
  });

  // ---------- markers (FL's time markers): a strip above the ruler while the song has any ----------
  /** The marker under client x, from the layout as it is drawn now. */
  const markerAt = (clientX: number): Id | null => markerAtX(markerBoxes(shownMarkers(), U.bw), clientX - gridLeft());
  MK.setMarkerAnchor(id => {
    const m = S.project.markers?.find(x => x.id === id), r = mkRow?.getBoundingClientRect(), sr = scrollEl?.getBoundingClientRect();
    if (!m || !r || !sr) return null;
    return { x: clamp(r.left + m.at * U.bw, sr.left + U.headW, sr.right - 240), y: r.top + MARKER_H + 2 };
  });
  onCleanup(() => MK.setMarkerAnchor(null));
  const markerHover = (e: PointerEvent) => {
    if (mkDrag()) return;
    const id = markerAt(e.clientX);
    if (id !== mkHover()) setMkHover(id);
    (e.currentTarget as HTMLElement).style.cursor = editionCursorStyle(id != null ? 'grab' : rulerCursor(ruler, e));
  };
  const markerDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    closeMenu();
    const id = markerAt(e.clientX), m = id != null ? S.project.markers?.find(x => x.id === id) : undefined;
    if (!m) {
      // an empty part of the strip: double-click adds a marker, otherwise it is the ruler
      if (dblCheck('mkstrip')) { e.preventDefault(); MK.addMarker(clamp(snapAt(ruler.beatAt(e.clientX), e.altKey), 0, TOTAL)); return; }
      rulerPress(mkRuler, e);
      return;
    }
    e.preventDefault();
    // FL: double-click a marker = the section up to the next one (here: looped)
    if (dblCheck('mk' + m.id)) { MK.loopSection(m.id); return; }
    const x0 = e.clientX, from = m.at;
    let lifted = false, cancelled = false, at = from;
    const esc = escCancels(() => lifted, () => { cancelled = true; setMkDrag(null); say(tl('a.mk.moveCancel')); });
    trackEdge(ev => {
      if (cancelled) return;
      if (!lifted) { if (Math.abs(ev.clientX - x0) < 4) return; lifted = true; }
      const b = clamp(snapAt(from + (ev.clientX - x0) / U.bw, ev.altKey), 0, TOTAL);
      if (b === at && mkDrag()) return;
      at = b; setMkDrag({ id: m.id, at });
      say(`${m.name || tl('a.mk.unnamed')} · ${fmtPos(at, sigShown())}`);
    }, () => {
      esc.off();
      setMkDrag(null);
      if (!lifted) { MK.jumpTo(m.id); return; }
      if (cancelled || at === from) return;
      const cur = S.project.markers?.find(x => x.id === m.id);
      if (cur) {
        commit([{ op: 'putMarker', marker: { ...plain(cur), at } }], tl('a.mk.undoMove'));
        if (mkRow) editMark(mkRow, at * U.bw, 0, 2, MARKER_H);
      }
    }, 'grabbing', { x: true });
  };
  const markerMenu = (e: MouseEvent) => {
    const id = markerAt(e.clientX), m = id != null ? S.project.markers?.find(x => x.id === id) : undefined;
    if (!m) return timelineMenu(e);
    e.preventDefault();
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: (m.name || tl('a.mk.unnamed')) + ' · ' + fmtPos(m.at, sigShown()) },
      { t: 'item', label: tl('a.mk.jumpHere'), act: () => MK.jumpTo(m.id) },
      { t: 'item', label: tl('a.mk.loop'), kbd: tl('a.mk.dblClick'), title: tl('a.mk.loopTip'), act: () => MK.loopSection(m.id) },
      { t: 'item', label: tl('a.mk.rename'), act: () => MK.renameMarker(m.id) },
      { t: 'swatches', current: markerColor(m), pick: col => MK.setMarkerColor(m.id, col) },
      ...(m.color ? [{ t: 'item', label: tl('a.mk.colorReset'), act: () => MK.setMarkerColor(m.id, null) } as MenuItem] : []),
      { t: 'sep' },
      { t: 'item', label: tl('a.mk.delete'), danger: true, act: () => MK.deleteMarker(m.id) },
    ], 200);
  };

  // ---------- the tempo lane (lib/tempoLane: the song's tempo map as an editable strip) ----------
  /** The strip's geometry; while a drag moves, the axis frozen at gesture open (no rescaling under the pointer). */
  const tpGeom = () => {
    const sc = tpDragScale ?? tempoScale(tpShown(), S.project.bpm);
    return tempoGeom(U.bw, TEMPO_H, sc.lo, sc.hi);
  };
  /** The strip-local pointer position: content x like the ruler's, y within the strip's height. */
  const tpAt = (e: { clientX: number; clientY: number }) => {
    const top = tpCv?.getBoundingClientRect().top ?? 0;
    return { x: e.clientX - gridLeft(), y: e.clientY - top };
  };
  const putTempo = (points: TempoPoint[]): Op => ({ op: 'setTempoPoints', points });
  /** The map as the engine PLAYS it: clamped, sorted, folded, capped (a project file loads raw,
   *  nothing bounds it on load) — every per-frame read below costs at most what plays. */
  const tpShown = createMemo(() => compiledTempo(S.project.tempoPoints));
  /** The points as plain copies for an edit. */
  const tpList = (): TempoPoint[] => plain(tpShown());
  const tempoHover = (e: PointerEvent) => {
    const { x, y } = tpAt(e);
    const i = hitTempo(tpShown(), tpGeom(), x, y);
    if (i !== tpHover()) setTpHover(i);
    (e.currentTarget as HTMLElement).style.cursor = editionCursorStyle(i != null ? 'grab' : 'default');
  };
  const tempoLeave = () => setTpHover(null);
  function tempoPointDrag(e: PointerEvent, pts0: TempoPoint[], i: number, g: Gesture) {
    const p0 = pts0[i], sx = e.clientX, sy = e.clientY;
    let moved = false;
    // add-and-drag arrives with the axis frozen at the press: re-freezing here would include
    // the new point and shift the value under a horizontal-only continuation of the same drag
    if (!tpDragScale) tpDragScale = tempoScale(pts0, S.project.bpm);
    trackEdge(ev => {
      if (!moved && Math.hypot(ev.clientX - sx, ev.clientY - sy) < 3) return;
      moved = true;
      const q = pt(ev);
      const b = ev.ctrlKey || ev.metaKey ? p0.beat : clamp(snapAt(q.beat, ev.altKey), 0, TOTAL);
      const bpm = ev.shiftKey ? p0.bpm : tpGeom().V(tpAt(ev).y);
      const points = moveTempoPoint(pts0, i, b, bpm);
      g.update([putTempo(points)]);
      say(`${bpmLabel(points[i].bpm)} BPM · ${fmtPos(points[i].beat, sigShown())}`);
    }, () => { tpDragScale = null; dirtyRuler = true; g.end(); }, 'grabbing', { x: true });
  }
  /** Adds a point at the press and keeps it under the pointer until release, in the same undo step. */
  function tempoAddAndDrag(e: PointerEvent, x: number, y: number) {
    if (tpList().length >= MAX_TEMPO_POINTS) { say(tl('a.tp.tooMany', { n: MAX_TEMPO_POINTS })); return; }
    const G0 = tpGeom(), beat = clamp(snapAt(x / U.bw, e.altKey), 0, TOTAL);
    tpDragScale = tempoScale(tpList(), S.project.bpm);
    const { points, i } = addTempoPoint(tpList(), beat, G0.V(y));
    const g = new Gesture(tl('a.tp.addPoint'));
    g.update([putTempo(points)]);
    if (mkRow) editMark(mkRow, G0.X(points[i].beat) - 6, mkH() + G0.Y(points[i].bpm) - 6, 12, 12, true);
    say(`${bpmLabel(points[i].bpm)} BPM · ${fmtPos(points[i].beat, sigShown())}`);
    tempoPointDrag(e, points, i, g);
  }
  /**
   * A press on the tempo strip. Points and empties work without an edit mode, as on the
   * automation clips: drag a point (Shift locks the BPM, Ctrl the position, Alt skips the snap);
   * double-click a point to delete it, empty space to add one and drag its value; right-click
   * opens the point's menu or, on empty space, adds a point here.
   */
  const tempoDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    closeMenu();
    const pts = tpList(), G0 = tpGeom(), { x, y } = tpAt(e);
    const hit = hitTempo(pts, G0, x, y);
    if (hit != null) {
      if (dblCheck('tp' + hit)) {
        commit([putTempo(deleteTempoPoint(pts, hit))], tl('a.tp.deletePoint'));
        say(tl('a.tp.pointDeleted'));
        return;
      }
      tempoPointDrag(e, pts, hit, new Gesture(tl('a.tp.movePoint')));
      return;
    }
    if (dblCheck('tpstrip')) { tempoAddAndDrag(e, x, y); return; }
    // a plain click stays inert: routing it into the ruler's press would stamp the shared
    // double-click state ('ruler') between our two presses, and double-click-to-add would
    // never fire (the marker strip's empty-space double-click-add is dead for exactly this)
  };
  const tempoMenu = (e: MouseEvent) => {
    e.preventDefault();
    const pts = tpList(), G0 = tpGeom(), { x, y } = tpAt(e);
    const hit = hitTempo(pts, G0, x, y);
    if (hit == null) {
      const beat = clamp(snapAt(x / U.bw, e.altKey), 0, TOTAL);
      openMenu(e.clientX, e.clientY, [
        { t: 'title', label: fmtPos(beat, sigShown()) },
        { t: 'item', label: tl('a.tp.addHere'), act: () => {
          if (tpList().length >= MAX_TEMPO_POINTS) { say(tl('a.tp.tooMany', { n: MAX_TEMPO_POINTS })); return; }
          commit([putTempo(addTempoPoint(tpList(), beat, S.project.bpm).points)], tl('a.tp.addPoint'));
          say(`${bpmLabel(S.project.bpm)} BPM · ${fmtPos(beat, sigShown())}`);
        } },
      ], 100);
      return;
    }
    const p = pts[hit];
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: `${bpmLabel(p.bpm)} BPM · ${fmtPos(p.beat, sigShown())}` },
      { t: 'item', label: tl('a.tp.setValue'), act: () => openRename(e.clientX, e.clientY, bpmLabel(p.bpm), txt => {
        const v = Number(txt.trim().replace(',', '.'));
        if (!Number.isFinite(v) || v <= 0) { say(tl('a.tp.badValue', { v: txt })); return; }
        const points = setTempoBpm(tpList(), hit, v);
        commit([putTempo(points)], tl('a.tp.movePoint'));
        say(`${bpmLabel(points[hit]?.bpm ?? v)} BPM`);
      }, tl('a.tp.valueTitle')) },
      { t: 'item', label: tl('a.tp.glide'), checked: !!p.ramp, disabled: hit === pts.length - 1, act: () => {
        commit([putTempo(setTempoRamp(tpList(), hit, !p.ramp))], tl('a.tp.glide'));
        say(p.ramp ? tl('a.tp.glideOff') : tl('a.tp.glideOn'));
      } },
      { t: 'sep' },
      { t: 'item', label: tl('a.tp.deletePoint'), kbd: 'Del', danger: true, act: () => {
        commit([putTempo(deleteTempoPoint(tpList(), hit))], tl('a.tp.deletePoint'));
        say(tl('a.tp.pointDeleted'));
      } },
    ], 200);
  };

  // ---------- header splitter ----------
  const headSplit = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const sx = e.clientX, w0 = U.headW;
    track(ev => setU('headW', clamp(w0 + ev.clientX - sx, 150, 360)), null, 'col-resize');
  };

  /** The one-click tools for the time selected. */
  const timeTools = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), s = U.timeSel; if (!s) return;
    const bass = TT.bassTarget() != null, line = (kind: 'vol' | 'pan' | 'filter', label: string): MenuItem => ({ t: 'item', label, act: () => TT.drawTrackLine(s.t0, kind) });
    openMenu(r.left, r.bottom + 4, [
      { t: 'title', label: S.project.tracks[s.t0]?.name ?? '' },
      { t: 'item', label: tl('a.tt.sweep'), title: tl('a.tt.sweepTip'), act: () => TT.sweepSelection() },
      { t: 'item', label: tl('a.tt.revSub'), title: tl('a.tt.revSubTip'), act: () => void TT.reverseSubSelection() },
      { t: 'item', label: tl('a.tt.build'), title: tl('a.tt.buildTip'), act: () => void TT.buildSelection() },
      { t: 'sub', label: tl('a.tt.bass'), disabled: !bass, title: tl(bass ? 'a.tt.bassTip' : 'a.tt.bassWhere'), items: TT.bassStyles().map(x => ({ t: 'item', label: x.name, act: () => void TT.basslineSelection(x.i) }) as MenuItem) } as MenuItem,
      { t: 'sep' },
      line('vol', tl('a.tt.vol')), line('pan', tl('a.tt.pan')), line('filter', tl('a.tt.filter')),
    ], 220);
  };
  /** The time selection's box, and where its bar of actions stays in view (`pin` px from the box's left). */
  const tsBox = () => {
    const r = U.timeSel, tp = tops(); if (!r || tp[r.t0] == null) return null;
    const x = r.a * U.bw, w = (r.b - r.a) * U.bw, y = tp[r.t0];
    return { x, y, w, h: (tp[Math.min(r.t1 + 1, tp.length - 1)] ?? y) - y, pin: clamp(scroll().x - x + 8, 0, Math.max(0, w - 40)) };
  };
  const mq = () => { const m = U.marquee; return m && { x: Math.min(m.x0, m.x1), y: Math.min(m.y0, m.y1), w: Math.abs(m.x1 - m.x0), h: Math.abs(m.y1 - m.y0) }; };

  // ---------- overview bar (FL-style: on top, a minimap of the song under the view's thumb) ----------
  /** Beats the overview spans: the song plus some room, at least what is visible. */
  // memos: this was a walk over every clip through the store on each scroll / zoom step
  const songEnd = createMemo(() => {
    arrVersion();
    let end = 0;
    for (const c of rawOf(S.project).clips) end = Math.max(end, c.start + c.len);
    return end;
  });
  const ovRange = createMemo(() => Math.min(TOTAL, Math.max(64, songEnd() * 1.15 + 16, (scroll().x + cw()) / U.bw)));
  // repainted when the frame loop says the arrangement changed (a drag changes it on every move)
  const [ovVer, setOvVer] = createSignal(0);
  const bumpOv = () => setOvVer(v => v + 1);
  const ovView = (): ZRange => ({ pos: scroll().x / U.bw, len: cw() / U.bw });
  const ovLimits = () => ({ total: ovRange(), minLen: cw() / A.BW_MAX, maxLen: cw() / A.BW_MIN });
  const ovChange = (r: ZRange) => {
    holdFollow();
    const bw = clamp(cw() / r.len, A.BW_MIN, A.BW_MAX);
    queueView(bw, Math.max(0, r.pos * bw), viewNow().y);
  };
  // FL: the vertical scrollbar zooms the lanes too — drag it to scroll, drag an end to make every
  // lane taller or shorter (they keep their proportions), Ctrl+wheel over it zooms. Its unit is the
  // average lane, so a position stays put while the lanes change height. Heights are view state
  // (no undo step), like Alt+wheel.
  const laneAvg = () => { const t = S.project.tracks; return t.length ? t.reduce((a, x) => a + x.h, 0) / t.length : 56; };
  const vRange = (): ZRange => { const a = laneAvg(); return { pos: scroll().y / a, len: ch() / a }; };
  const vLimits = () => { const a = laneAvg(); return { total: Math.max(gridH() + 40, ch()) / a, minLen: ch() / LANE_H_MAX, maxLen: ch() / LANE_H_MIN }; };
  const setV = (r: ZRange) => {
    const a = laneAvg(), want = clamp(ch() / r.len, LANE_H_MIN, LANE_H_MAX);
    if (S.project.tracks.length && Math.abs(want - a) > 0.25) {
      const f = want / a;
      wheelEdit('heights', tl('a.pl.trackHeights'), S.project.tracks.map(t => ({ op: 'putTrack', track: { ...plain(t), h: clamp(t.h * f, LANE_H_MIN, LANE_H_MAX) } }) as Op));
    }
    const place = () => { scrollEl.scrollTop = Math.max(0, r.pos * laneAvg()); syncScroll(); };
    place(); requestAnimationFrame(place); // the taller lanes are laid out by the next frame
  };
  function paintOverview(g: CanvasRenderingContext2D, W: number, H: number, span: number) {
    // one solid wave of the whole song, a column per half pixel (lib/songWave.ts)
    const cols = Math.max(1, Math.round(W * 2)), lv = songLevels(rawOf(S.project), span, cols, (c, from, to) => {
      const pk = getPeaks(c.ref, c.norm, c.rev); if (!pk) return null;
      const st = c.stretch ?? 1, [lo, hi] = peakRange(pk, Math.floor(from * 100 / st), Math.ceil(to * 100 / st));
      return Math.max(-lo, hi);
    });
    g.fillStyle = T.curve;
    for (let i = 0; i < cols; i++) if (lv[i] > 0) { const h = Math.max(0.5, lv[i] * (H / 2 - 2)); g.fillRect(i / 2, H / 2 - h, 0.5, h * 2); }
  }

  return (
    // the Session view (Tab) takes this place: the Playlist stays laid out (scroll and zoom kept), hidden
    <div class={['plwrap', { away: U.sessionView }]} inert={U.sessionView} aria-hidden={U.sessionView ? 'true' : undefined} onPointerDown={() => A.playlistFront()}>
      <div class="ovrow tools">
        <PlaylistTools />
        <ZoomScrollbar orient="h" class="ov" range={ovView} limits={ovLimits} onChange={ovChange} title={tl('a.pl.ovTip')}
          paint={paintOverview} paintKey={ovVer} />
        <FitViewButton title={tl('a.pl.fitViewTip')} onClick={() => playlistZoom.fit()} />
      </div>
      <SongGuide />
      <CompassPanel />
      <div class="plbody">
      <div ref={scrollEl} class="plscroll" onPointerDown={panDown} onMouseDown={e => { if (e.button === 1) e.preventDefault(); }}
        onPointerMove={e => { lastPtr = { x: e.clientX, y: e.clientY }; }} onPointerLeave={() => { lastPtr = null; }}>
        <div style={{ width: U.headW + gridW() + 'px', position: 'relative' }}>
          <div class="rulerRow" style={{ height: rowH() + 'px' }}>
            <div class="plhead" style={{ width: U.headW + 'px' }}>
              <Show when={S.project.tracks.some(x => x.solo)}>
                <button class="solooff" title={tl('a.pl.soloHeardTip')} onClick={() => A.clearSolo()} data-solo-off>{tl('a.pl.soloHeard')} ×</button>
              </Show>
              <Show when={clashStripH()}><div class="mkhead clashhead" style={{ top: rulerEnd() + 'px', height: clashStripH() + 'px' }}>{tl('c.cl.title')}</div></Show>
              <Show when={mkH()}><div class="mkhead" style={{ height: MARKER_H + 'px' }}>{tl('a.mk.menu')}</div></Show>
              <Show when={tpOn()}>
                <div class="tphead" style={{ top: mkH() + 'px', height: TEMPO_H + 'px' }}>
                  <span>{tl('a.tp.head')}</span>
                  <span class="tpnow" ref={el => (tpNowEl = el)} />
                </div>
              </Show>
            </div>
            <div ref={mkRow} style={{ position: 'relative', width: gridW() + 'px', height: rowH() + 'px', flex: 'none' }}>
              <div class="phtile"><div ref={phRuler} class="phead" style={{ height: rowH() + 'px' }} /></div>
              <BuildBands bottom={rulerEnd()} />
              <ClashStrip top={rulerEnd()} />
              <Show when={mkH()}>
                <canvas ref={el => { mkCv = el; dirtyRuler = true; }} class="ruler mkstrip" title={tl('a.mk.stripTip')} style={{ height: MARKER_H + 'px' }}
                  onPointerDown={markerDown} onPointerMove={markerHover} onPointerLeave={() => setMkHover(null)} onContextMenu={markerMenu} />
              </Show>
              <Show when={tpOn()}>
                <canvas ref={el => { tpCv = el; dirtyRuler = true; }} class="ruler tpstrip" title={tl('a.tp.stripTip')} style={{ top: mkH() + 'px', height: TEMPO_H + 'px' }}
                  onPointerDown={tempoDown} onPointerMove={tempoHover} onPointerLeave={tempoLeave} onContextMenu={tempoMenu} />
              </Show>
              <canvas ref={rulerCv} class="ruler" title={tl('a.pl.rulerTip')} style={{ top: mkH() + tpH() + 'px' }}
                onPointerDown={rulerDown} onPointerMove={rulerHover} onContextMenu={e => { e.preventDefault(); if (e.button !== 2) timelineMenu(e); }} />

            </div>
          </div>
          <div style={{ display: 'flex', position: 'relative' }}>
            <Show when={laneDrag()}>{d => <div class="laneDropLine" style={{ top: d().y - 1 + 'px', width: U.headW + gridW() + 'px' }} />}</Show>
            <div class="lanesCol" style={{ width: U.headW + 'px' }}>
              <For each={S.project.tracks}>{(t, i) => <div class="trackBlock"><LaneHeader t={t} i={i()} auto={laneIcons()[i()] ?? null} h={laneHs()[i()] ?? t.h} grp={laneGroups()[i()]} /><Show when={!folded()[i()]}><TakeHeaders i={i()} /></Show></div>}</For>
              <button title={tl('u.addTrack')} class="addTrack" onClick={A.addTrack}>{tl('a.pl.addTrack')}</button>
              <div class="hsplit" onPointerDown={headSplit} title={tl('a.pl.headSplitTip')} />
            </div>
            <div ref={gridEl} class="gridArea" style={{ width: gridW() + 'px', height: gridH() + 'px' }}>
              <div class="phtile"><div ref={phGrid} class="phead" style={{ height: gridH() + 'px' }} /></div>
              <canvas ref={gridCv} class="gridCanvas" style={{ cursor: editionCursorStyle(toolCursor()) }}
                onPointerDown={gridDown} onPointerMove={hover} onPointerLeave={() => setEnvHover(null)}
                onDblClick={gridDbl} onContextMenu={e => e.preventDefault()} />
              <canvas ref={fadeCv} class="gridCanvas gridOverlay" />
              <ClashLanes tops={tops()} heights={laneHs()} />
              {/* a lane the Session view took over (a slot started on it): silent until Back to Arrangement, drawn dimmed */}
              <For each={S.project.tracks}>{(_, i) => (
                <Show when={overridden(i())}><div class="lanedim" style={{ top: tops()[i()] + 'px', height: (laneHs()[i()] ?? 0) + 'px' }} /></Show>
              )}</For>
              <Show when={tsBox()}>{b => (
                <div class="timesel" style={{ left: b().x + 'px', top: b().y + 'px', width: b().w + 'px', height: b().h + 'px' }}>
                  <div class="tsbar" style={{ transform: `translateX(${b().pin}px)` }} onPointerDown={e => e.stopPropagation()}>
                    <Show when={redoTarget()}>{r => <button class="recagain" onClick={() => void redoPart(r())} title={tl('d.redo.tip')}>{tl('d.redo.btn')}</button>}</Show>
                    <button onClick={() => TS.repeatTimeSel()} title={tl('a.ts.repeatTip')}>{tl('a.ts.repeat')}</button>
                    <button onClick={() => TS.copyTimeSel()} title={tl('a.ts.copyTip')}>{tl('a.ts.copy')}</button>
                    <button onClick={() => TS.deleteTimeSel()} title={tl('a.ts.deleteTip')}>{tl('a.ts.delete')}</button>
                    <button onClick={() => TS.loopTimeSel()} title={tl('a.ts.loopTip')}>{tl('a.ts.loop')}</button>
                    <button onClick={timeTools} title={tl('a.tt.toolsTip')}>{tl('a.tt.tools')} ▾</button>
                  </div>
                </div>
              )}</Show>
              <Show when={mq()}>{m => <div class="marquee" style={{ left: m().x + 'px', top: m().y + 'px', width: m().w + 'px', height: m().h + 'px' }} />}</Show>
              <Show when={zbox()}>{z => <div class="zoombox" style={{ left: Math.min(z().x0, z().x1) + 'px', top: Math.min(z().y0, z().y1) + 'px', width: Math.abs(z().x1 - z().x0) + 'px', height: Math.abs(z().y1 - z().y0) + 'px' }} />}</Show>
            </div>
          </div>
        </div>
      </div>
        <ZoomScrollbar orient="v" class="plv" range={vRange} limits={vLimits} onChange={setV} title={tl('a.pl.vbarTip')} />
      </div>
      <Show when={autoChordsReq()}>{r => <HarmonizeDialog req={r()} onClose={() => setAutoChords(null)} />}</Show>
      <Show when={U.dragOver}>
        <div class="dropHint"><span>{tl(U.dragProject ? 'a.pl.dropProject' : 'a.pl.dropHint')}</span></div>
      </Show>
    </div>
  );
}

// ---------- lane headers & routing ----------
export function openRouteMenu(i: number, x: number, y: number) {
  const t = S.project.tracks[i]; if (!t) return;
  openMenu(x, y, [{ t: 'title', label: tl('a.pl.toMixer', { name: t.name }) }, ...routeItems(i)], 340);
}
/** Where track `i` plays: the master (the default) or a mixer insert the user picks. */
function routeItems(i: number): MenuItem[] {
  const t = S.project.tracks[i]; if (!t) return [];
  return S.project.inserts.map(m => {
    // the label is captured at menu build: the row's toast matches what the row showed,
    // even if the insert was renamed (or replaced in the array) while the menu was open
    const label = insName(m);
    return { t: 'item', label, kbd: t.insert === m.id ? '●' : '', act: () => {
      A.setTrack(i, { insert: m.id }, 'Routing'); A.selectInsert(m.id); say(t.name + ' → ' + label);
    } } as MenuItem;
  });
}

/** A lane's place in a track group (lib/trackGroups): a sub-track (indented), a group's first track with `subs`
 *  sub-tracks (the fold arrow), folded (a thin strip). */
interface LaneGroup { sub: boolean; subs: number; folded: boolean; head: number; last: boolean }

function openLaneMenu(x: number, y: number, i: number, suggestedIcon: string | null) {
  const t = S.project.tracks[i], ts = rawOf(S.project).tracks, sub = isSub(ts, i), lead = leads(ts, i);
  const anyGroup = ts.some((_, k) => isSub(ts, k));
  const groupItems: MenuItem[] = [
    { t: 'item', label: tl('a.pl.groupWithAbove'), title: tl('a.pl.groupWithAboveTip'), kbd: sub ? '✓' : '', disabled: i === 0, act: () => A.toggleGroupWithAbove(i) },
    ...(lead ? [
      { t: 'item', label: t.collapsed ? tl('a.pl.unfoldGroup') : tl('a.pl.foldGroup'), act: () => A.toggleFold(i) } as MenuItem,
      { t: 'item', label: tl('a.pl.selGroupClips'), act: () => setU('sel', clipsOnLanes(S.project.clips, groupLanes(ts, i)).map(c => c.id)) } as MenuItem,
    ] : []),
    ...(anyGroup ? [
      { t: 'item', label: tl('a.pl.foldAll'), act: () => A.foldAll(true) } as MenuItem,
      { t: 'item', label: tl('a.pl.unfoldAll'), act: () => A.foldAll(false) } as MenuItem,
    ] : []),
  ];
  openMenu(x, y, [
    { t: 'title', label: t.name, rename: {
      label: tl('a.pl.renameTrack'), act: () => openRename(x, y, t.name, v => A.setTrack(i, { name: v }, tl('a.pl.trackName'))),
    } },
    { t: 'swatches', current: t.color, pick: col => A.setTrack(i, { color: col }, tl('a.pl.trackColor')) },
    { t: 'icons', current: t.icon, suggested: suggestedIcon, color: t.color, pick: id => A.setTrack(i, { icon: id }, tl('a.pl.trackIcon')) },
    { t: 'item', label: tl('a.pl.smartTrack'), act: () => A.smartOrganizeTracks([i]) },
    { t: 'sep' },
    { t: 'item', label: t.muted ? tl('a.pl.unmute') : tl('a.pl.mute'), act: () => A.toggleTrackMute(i) },
    { t: 'item', label: t.solo ? tl('a.pl.soloOff') : 'Solo', act: () => A.toggleTrackSolo(i) },
    { t: 'item', label: t.arm ? tl('a.pl.disarm') : tl('a.pl.arm'), act: () => A.armTrack(i) },
    { t: 'sub', label: tl('d.in.menu'), items: inputItems(i) },
    { t: 'sub', label: tl('a.pl.routeItem'), items: routeItems(i) },
    { t: 'item', label: tl('a.pl.selTrackClips'), act: () => setU('sel', S.project.clips.filter(c => c.track === i).map(c => c.id)) },
    ...consolidateItems(i),
    ...(CA.activeComp(i) ? [
      { t: 'item', label: U.takesOpen[t.id] ? tl('a.pl.hideTakes') : tl('a.pl.showTakes'), kbd: CA.takesLabel(CA.activeComp(i)!.comp.takes.length), act: () => CA.toggleTakes(i) } as MenuItem,
      { t: 'item', label: tl('a.pl.flattenComp'), title: tl('a.pl.flattenTip'), act: () => CA.flatten(CA.activeComp(i)!.clip.id) } as MenuItem,
    ] : []),
    ...(t.h !== DEFAULT_TRACK_HEIGHT ? [{
      t: 'item', label: tl('a.pl.heightDefault'), act: () => A.setTrack(i, { h: DEFAULT_TRACK_HEIGHT }, tl('a.pl.height')),
    } as const] : []),
    { t: 'sep' },
    ...groupItems,
    { t: 'sep' },
    { t: 'item', label: tl('a.pl.moveUp'), disabled: !planStep(ts, i, -1), act: () => A.moveTrack(i, -1) },
    { t: 'item', label: tl('a.pl.moveDown'), disabled: !planStep(ts, i, 1), act: () => A.moveTrack(i, 1) },
    // inside a group a new track joins it: above a sub-track, or below any track of a group
    { t: 'item', label: tl('a.pl.insertAbove'), act: () => A.insertTrack(i, sub) },
    { t: 'item', label: tl('a.pl.insertBelow'), act: () => A.insertTrack(i + 1, sub || lead) },
    { t: 'item', label: tl('a.pl.deleteTrack'), danger: true, disabled: S.project.tracks.length < 2, act: () => A.removeTrack(t.id) },
  ], 400);
}

/** FL's *Consolidate this track* (from track start / from song start) and, for a consolidated track or the one it
 *  was made from, *Unfreeze*. Disabled with the reason when nothing plays on the track. */
function consolidateItems(i: number): MenuItem[] {
  const empty = consolidateClips(S.project, i).length === 0;
  const why = empty ? tl('a.pl.consEmpty') : undefined;
  const items: MenuItem[] = [
    { t: 'sub', label: tl('a.tt.line'), items: (['vol', 'pan', 'filter'] as const).map(k => ({ t: 'item', label: tl(`a.tt.${k}`), act: () => TT.drawTrackLine(i, k) }) as MenuItem) } as MenuItem,
    { t: 'item', label: tl('a.pl.consTrack'), title: why ?? tl('a.pl.consTrackTip'), disabled: empty, act: () => void A.consolidateTrack(i, false) },
    { t: 'item', label: tl('a.pl.consSong'), title: why ?? tl('a.pl.consSongTip'), disabled: empty, act: () => void A.consolidateTrack(i, true) },
  ];
  if (consolidatedTrack(S.project, i) !== null) items.push({ t: 'item', label: tl('a.pl.unfreeze'), title: tl('a.pl.unfreezeTip'), act: () => void A.unfreezeTrack(i) });
  return items;
}

/** Set by the Playlist: a press on a lane header that may become a drag to reorder (FL / every DAW). */
let laneDragStart: ((e: PointerEvent, from: number) => void) | null = null;
/** The open Auto chords dialog's range (the clip menu opens it). */
const [autoChordsReq, setAutoChords] = createSignal<HarmonizeRequest | null>(null);
const [laneDrag, setLaneDrag] = createSignal<{ from: number; to: number; y: number } | null>(null);

function LaneHeader(props: { t: Track; i: number; auto: string | null; h: number; grp?: LaneGroup }) {
  const t = () => props.t;
  const g = () => props.grp;
  const icon = () => trackIcon(t()) ?? props.auto;
  const audible = () => !t().muted && (!anyTrackSolo() || t().solo);
  const routeIdx = () => S.project.inserts.findIndex(m => m.id === t().insert);
  const down = (e: PointerEvent) => {
    if (e.button === 2) { e.preventDefault(); return openLaneMenu(e.clientX, e.clientY, props.i, icon()); }
    if (e.button === 0) { A.selectInsert(t().insert); if (U.deviceDock && t().instrument != null && chanById(t().instrument!)) selectChannel(t().instrument!); laneDragStart?.(e, props.i); }
  };
  const resize = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const g = new Gesture(tl('a.pl.trackHeight'));
    const sy = e.clientY, h0 = t().h;
    track(ev => {
      const h = clamp(Math.round(h0 + ev.clientY - sy), 28, 220);
      g.update([{ op: 'putTrack', track: { ...plain(t()), h } }]);
      say(tl('a.pl.nameHeight', { name: t().name, h }));
    }, () => g.end(), 'row-resize');
  };
  const volTarget = () => ({ kind: 'trackVol' as const, id: t().id });
  const shownVol = () => autoDisplay(volTarget()) ?? t().vol;
  const vol = (e: PointerEvent) => {
    if (e.button === 2) { e.preventDefault(); e.stopPropagation(); paramMenu(e.clientX, e.clientY, volTarget(), () => A.setTrack(props.i, { vol: VOL_UNITY }, tl('a.pl.volume')), t().color); return; }
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    if (e.altKey || dblCheck('lvol' + props.i)) { A.setTrack(props.i, { vol: VOL_UNITY }, tl('a.pl.volume')); say(t().name + ' · 0.0 dB'); return; }
    const w = (e.currentTarget as HTMLElement).getBoundingClientRect().width;
    const g = autoTweak(volTarget(), tl('a.pl.trackVolume'), n => [{ op: 'putTrack', track: { ...plain(t()), vol: n } }]);
    let v = shownVol(), lx = e.clientX;
    track(ev => {
      v = clamp(v + (ev.clientX - lx) / w * fineMul(ev), 0, 1); lx = ev.clientX;
      g.move(v);
      say(t().name + ' · ' + volText(v));
    }, () => g.end(), 'ew-resize');
  };
  const stop = (e: Event) => e.stopPropagation();
  // tracks play into the master unless the user sends one to a mixer channel (lane menu); only then is it shown.
  // It sits beside the volume, so the name has the whole first row; a track too low for a second row keeps it up there.
  // the mixer box (the Channel Rack's and the channel windows'): click opens the route menu, a
  // double-click shows that insert in the mixer, drag up / down or the wheel steps through the inserts
  const routeChoice = (): InsertChoice => ({
    value: t().insert ?? 0, master: true, label: tl('a.pl.routing'), wheelKey: 'trkroute' + props.i,
    ops: id => { const op = A.trackOp(props.i, { insert: id ?? 0 }); return op ? [op] : []; },
  });
  const routeClick = insertBoxClick(routeChoice, r => openRouteMenu(props.i, r.left, r.bottom + 2));
  const route = () => (
    <Show when={routeIdx() > 0}>
              <button class="cins trk" title={tl('a.pl.routeTip', { out: stripLabel(S.project.inserts[routeIdx()]?.name ?? '', routeIdx()).full })} aria-label={tl('a.pl.routing') + ' ' + routeIdx()}
                onPointerDown={insertBoxDown(routeChoice)} onClick={routeClick} onWheel={e => wheelInsert(routeChoice(), e)}>{routeIdx()}</button>
            </Show>
  );
  const headName = () => S.project.tracks[g()?.head ?? 0]?.name ?? '';
  const foldBtn = () => (
    <Show when={(g()?.subs ?? 0) > 0}>
      <button class="mini fold" aria-expanded={t().collapsed ? "false" : "true"} aria-label={t().collapsed ? tl('a.pl.unfoldGroup') : tl('a.pl.foldGroup')}
        title={tl('a.pl.foldTip', { n: g()!.subs })} onPointerDown={stop} onClick={() => A.toggleFold(props.i)}>
        <svg width="8" height="8" viewBox="0 0 8 8" style={{ transform: t().collapsed ? 'rotate(-90deg)' : 'none' }}><path d="M1 2.5h6L4 6.5z" fill="currentColor" /></svg>{g()!.subs}
      </button>
    </Show>
  );
  // a sub-track of a folded group: a strip that still names the track; a click opens the group again
  const strip = () => (
    <div class={['lane folded sub', { dimmed: !audible(), last: g()?.last }]} style={{ height: props.h + 'px', '--grp': skin(S.project.tracks[g()!.head]?.color ?? t().color) }}
      title={tl('a.pl.subTrackTip', { group: headName() })}
      onPointerDown={e => { if (e.button === 2) { e.preventDefault(); openLaneMenu(e.clientX, e.clientY, props.i, icon()); } else if (e.button === 0) { e.preventDefault(); A.toggleFold(g()!.head, false); } }}>
      <div class="stripe" style={{ background: skin(t().color) }} />
      <span class="nm" title={t().name}>{partName(t().name)}</span>
    </div>
  );
  return (<Show when={!g()?.folded} fallback={strip()}>
    <div class={['lane', { armrec: t().arm && S.transport.rec, dimmed: !audible(), lifted: laneDrag()?.from === props.i, sub: g()?.sub, last: g()?.last, lead: (g()?.subs ?? 0) > 0 }]}
      style={{ height: props.h + 'px', '--grp': g()?.sub ? S.project.tracks[g()!.head]?.color ?? t().color : t().color }} onPointerDown={down}
      title={tl('a.pl.dragTrackTip')}>
      <div class="stripe" style={{ background: skin(t().color) }} />
      <div class="body">
        <div class="row" style={{ gap: '6px', 'min-width': 0 }}>
          {/* FL: double-click on a track's icon shows the mixer insert it plays into */}
          {foldBtn()}
          <Show when={icon()} fallback={<span class="laneicon none" />}>
            {/* an instrument track's icon opens its instrument instead (Ableton) */}
            <span class="laneicon" style={{ color: skin(t().color) }} title={(t().instrument != null ? tl('a.it.iconTip') + ' · ' : '') + tl('a.pl.trackTip', { n: props.i + 1 }) + ' · ' + tl('a.pl.numTip')}
              onDblClick={() => { const ch = t().instrument; if (ch != null && chanById(ch)) toggleChannelWindow(ch); else showInsert(t().insert ?? 0); }}><InstIcon id={icon()} name={t().icon ? undefined : t().name} size={13} /></span>
          </Show>
          <span class="nm" style={{ color: audible() ? 'var(--fg-hi)' : 'var(--fg4)' }} title={t().name + '\n' + tl('a.pl.nameTip')}
            onDblClick={e => openRename(e.clientX, e.clientY, t().name, v => A.setTrack(props.i, { name: v }, tl('a.pl.trackName')))}>{partName(t().name)}</span>
          <div class="row" style={{ gap: '2px', flex: 'none' }}>
            <Show when={CA.activeComp(props.i)}>{r => (
              <button class={['mini tk', { on: !!U.takesOpen[t().id] }]} onPointerDown={stop} onClick={() => CA.toggleTakes(props.i)}
                title={tl('a.pl.takesTip', { n: CA.takesLabel(r().comp.takes.length) })}>
                <svg width="7" height="7" viewBox="0 0 8 8" style={{ transform: U.takesOpen[t().id] ? 'rotate(90deg)' : 'none' }}><path d="M2 1l4 3-4 3z" fill="currentColor" /></svg>{r().comp.takes.length}
              </button>
            )}</Show>
            <Show when={props.h < 50}>{route()}</Show>
            <AudibilityLight class="laneled" name={t().name} audible={audible()} muted={t().muted} solo={t().solo}
              onToggle={() => A.toggleTrackLed(props.i)} onSolo={() => A.soloTrackLed(props.i)} />
            {/* recordings go to the first free track (FL); only a track picked with "Record into this track" shows it */}
            <Show when={t().arm}>
              <button class="inchip ell" title={tl('d.in.chipTip')} onPointerDown={stop}
                onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openMenu(r.left, r.bottom + 4, inputItems(props.i)); }}>{inputName(t().input ?? { ch: settingsInput() })}</button>
              <button class={['mini r on', { hot: levelOf(t()).clip }]} onPointerDown={stop} onClick={() => A.armTrack(props.i)}
                title={levelOf(t()).clip ? tl('d.in.clip') : tl('a.pl.armedTip') + (t().input ? '\n' + inputName(t().input!) : '')}>
                <svg width="7" height="7" viewBox="0 0 8 8"><circle cx="4" cy="4" r="3.5" fill="currentColor" /></svg>
                <i class="armlvl" style={{ transform: `scaleX(${Math.min(1, Math.sqrt(levelOf(t()).v)).toFixed(2)})` }} />
              </button>
            </Show>
          </div>
        </div>
        <Show when={props.h >= 50}>
          <div class="row" style={{ gap: '6px', 'padding-left': '20px' }}>
            <div class={['lvol', { auto: isAutomated(volTarget()), 'loc-pulse': locateMatches(volTarget()) }]} onPointerDown={vol} onContextMenu={e => e.preventDefault()} title={tl('a.pl.volTip')}>
              <div class="track">
                <div class="fill" style={{ width: shownVol() * 100 + '%', background: audible() ? 'var(--fg5)' : 'var(--line2)' }} />
                <div class="thumb" style={{ left: shownVol() * 100 + '%' }} />
              </div>
            </div>
            <span class={['mono lvtxt', { unity: Math.abs(shownVol() - VOL_UNITY) < 1e-4 }]}>{volText(shownVol())}</span>
            {route()}
          </div>
        </Show>
      </div>
      <div class="lresize" onPointerDown={resize} title={tl('a.pl.resizeTip')} />
    </div>
  </Show>);
}

// ---------- take lanes ----------
/** Crossfade choices at a comp boundary, seconds. */
const XF = [0.005, 0.01, 0.02, 0.05];

function openTakeMenu(x: number, y: number, row: TakeRow, take: Take) {
  const comp = row.comp, used = usedBeats(comp, take.id), aud = S.audition[comp.id] === take.id, unused = unusedTakes(comp).length;
  openMenu(x, y, [
    { t: 'title', label: tl(used > 0 ? 'a.pl.takeTitleUsed' : 'a.pl.takeTitleUnused', { name: take.name }) },
    { t: 'item', label: tl('a.pl.useWholeTake'), kbd: tl('a.pl.clickName'), act: () => CA.useWholeTake(row, take) },
    { t: 'item', label: aud ? tl('a.pl.endSoloPrev') : tl('a.pl.soloPrev'), kbd: '▶', act: () => CA.audition(comp.id, aud ? null : take.id) },
    { t: 'item', label: tl('a.pl.rename'), act: () => openRename(x, y, take.name, v => CA.renameTake(comp, take.id, v)) },
    { t: 'sep' },
    { t: 'item', label: tl('a.pl.deleteTake'), danger: true, act: () => askDeleteTake(x, y, comp, take) },
    { t: 'item', label: tl('a.pl.removeUnused') + (unused ? ' (' + unused + ')' : ''), disabled: !unused, act: () => CA.removeUnused(comp) },
    { t: 'sep' },
    { t: 'item', label: tl('a.pl.flattenComp'), title: tl('a.pl.flattenTip'), act: () => CA.flatten(row.clip.id) },
  ], 290);
}

/** Deleting a take the comp plays asks first (its regions go silent). */
function askDeleteTake(x: number, y: number, comp: Comp, take: Take) {
  const used = usedBeats(comp, take.id);
  if (used <= 0) return CA.deleteTake(comp, take.id);
  openMenu(x, y, [
    { t: 'title', label: tl('a.pl.takePlays', { name: take.name, n: Math.round(used * 100) / 100 }) },
    { t: 'item', label: tl('a.pl.deleteTakeParts'), danger: true, act: () => CA.deleteTake(comp, take.id) },
    { t: 'item', label: tl('a.pl.cancel'), act: () => {} },
  ], 110);
}

/** Lane headers of the takes under track `i` (when expanded). */
function TakeHeaders(props: { i: number }) {
  const row = () => takeRow(props.i);
  const t = () => S.project.tracks[props.i];
  const stop = (e: Event) => e.stopPropagation();
  return (
    <Show when={row()}>{r => (
      <div class="takes" style={{ '--tc': skin(t()?.color ?? 'var(--fg5)') }}>
        <For each={r().comp.takes}>{take => {
          const used = () => usedBeats(r().comp, take.id);
          const pct = () => Math.round(used() / Math.max(1e-9, take.len) * 100);
          const aud = () => S.audition[r().comp.id] === take.id;
          return (
            <div class={['takeLane', { used: used() > 0, aud: aud() }]} style={{ height: LANE_H + 'px' }}
              title={tl('a.pl.takeLaneTip')}
              onPointerDown={e => { stop(e); if (e.button === 2) { e.preventDefault(); openTakeMenu(e.clientX, e.clientY, r(), take); } else if (e.button === 0) CA.useWholeTake(r(), take); }}
              onContextMenu={e => e.preventDefault()}>
              <span class="tkbar" />
              <span class="tknm">{take.name}</span>
              <span class="tkuse" title={tl('a.pl.takeUseTip')}>{used() > 0 ? pct() + '%' : '—'}</span>
              <button class={['mini tka', { on: aud() }]} title={aud() ? tl('a.pl.endSoloPrev') : tl('a.pl.takeSoloTip')}
                onPointerDown={stop} onClick={() => CA.audition(r().comp.id, aud() ? null : take.id)}>
                <svg width="7" height="7" viewBox="0 0 8 8"><path d="M1.5 0.5l6 3.5-6 3.5z" fill="currentColor" /></svg>
              </button>
              <button class="xbtn" title={tl('a.pl.deleteTake') + '\n' + tl('u.deleteTake')} onPointerDown={stop} onClick={e => askDeleteTake(e.clientX, e.clientY, r().comp, take)}>×</button>
            </div>
          );
        }}</For>
      </div>
    )}</Show>
  );
}
