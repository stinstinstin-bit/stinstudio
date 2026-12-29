// Canvas rendering of the playlist: lanes, grid, clips (pattern notes / waveforms), the
// recording clip. Only the visible window is drawn; everything is in grid coordinates.
import { partName } from '../lib/partName';
import { slidePairs } from '../lib/slideBass';
import { rowBox, type LaneRows } from '../lib/timelineNotes';
import { shadeBands, shadeUnit } from '../lib/gridShade';
import type { Automation, Channel, Clip, Comp, Id, Note, Pattern, Project, Source, Take, Track } from '../api/types';
import { keyOf } from '../lib/pattern';
import { valueAt } from '../lib/automation';
import { EDGE_INSET, handleAt, HANDLE_MIN_W, type EnvHit } from '../lib/envEdit';
import type { LaneOverlaps } from '../lib/overlaps';
import { boundaries, takeEnd, toTimeline } from '../lib/comp';
import type { tempoClock } from '../lib/tempoLane';
import { warpActive } from '../lib/clipOps';
import { mix, noteInk, skin } from '../lib/color';
import { accent, displayLabel, font, rgba, T, theme } from '../ui/theme';
import { clamp, dbg, mod } from '../lib/format';
import { t } from '../lib/i18n';
import { snapRes } from '../lib/snap';
import { barLines, compiledSig, isBarStart, type SigPoint } from '../lib/signatures';
import { clipWave, getClipPeaks, getPeaks, peakRange, waveRange } from '../state/peaks';
import { prefs } from '../state/prefs';
import { drawGlyph, guessIcon, patternIcon, sampleIcon, trackIcon } from '../ui/instIcons';

export interface View {
  offX: number; offY: number; W: number; H: number;
  /** Grid point drawn at the canvas origin when it is not (`offX`, `offY`): a region of a larger
   *  canvas is then painted with the very transform of a full paint (identical antialiasing). */
  orgX?: number; orgY?: number;
  bw: number; snap: number; spb: number;
  tops: number[]; sel: Set<number>; editable: boolean; recArmedBg: boolean;
  /** The automation clip and control under the pointer. */
  env?: { clip: number; hover: EnvHit | null; deleteHover: boolean } | null;
  /** selected envelope points of one automation clip */
  autoSel?: { clip: number; idx: number[] } | null;
  /** per track: the comp whose take lanes are expanded below it (null = none) */
  rows?: ({ clip: Clip; comp: Comp } | null)[];
  laneH?: number;
  /** comp id → auditioned take */
  audition?: Record<string, number>;
  /** clip id → stretch status: being rendered (`''`) or failed (message) */
  stretching?: Record<string, string>;
  /** source id → why its audio is not loaded (its clips are drawn offline) */
  missing?: Record<string, string>;
  /** comp time selection (comp beats) */
  compSel?: { clipId: number; from: number; to: number } | null;
  /** comp boundary under the pointer: clip id + boundary index */
  bndHover?: { clipId: number; i: number } | null;
  /** device pixels per CSS pixel of the canvas: waveforms draw one column per device pixel */
  dpr?: number;
  compTempo?: ReturnType<typeof tempoClock>;
  /** per track: the rows its own sound's notes are drawn on (null: not a track that plays one sound) */
  noteRows?: (LaneRows | null)[];
}

/** Owned by one Playlist and discarded when sources, patterns or channel order change. */
export function gridLookups(p: Project) {
  return {
    chans: new Map((p.channels ?? []).map(c => [c.id, c])),
    previews: new Map<string, Float32Array>(),
    pats: new Map(p.patterns.map(x => [x.id, x])),
    srcs: new Map(p.sources.map(x => [x.id, x])),
    autos: new Map((p.automations ?? []).map(x => [x.id, x])),
    comps: new Map((p.comps ?? []).map(x => [x.id, x])),
    patIcons: new Map<Id, string | null>(),
    byTrack: null as Clip[][] | null,
    clipsRef: null as readonly Clip[] | null,
    clipsDirty: true,
  };
}

/** Per-track clip lists preserving array z-order, rebuilt only when clips change. */
export function trackClipsOf(lookups: ReturnType<typeof gridLookups>, p: Project): Clip[][] {
  if (!lookups.clipsDirty && lookups.byTrack && lookups.clipsRef === p.clips) return lookups.byTrack;
  const byTrack: Clip[][] = Array.from({ length: p.tracks.length }, () => []);
  for (let i = 0; i < p.clips.length; i++) {
    const c = p.clips[i];
    if (c.track >= 0 && c.track < byTrack.length) byTrack[c.track].push(c);
  }
  lookups.byTrack = byTrack;
  lookups.clipsRef = p.clips;
  lookups.clipsDirty = false;
  return byTrack;
}

/** Refresh a single edited pattern in lookups without discarding cached previews/icons of other patterns. */
export function refreshLookupPattern(lookups: ReturnType<typeof gridLookups>, p: Pattern | undefined, id: Id) {
  if (p) lookups.pats.set(id, p); else lookups.pats.delete(id);
  lookups.patIcons.delete(id);
  const prefix = `${id}|`;
  for (const k of lookups.previews.keys()) if (k.startsWith(prefix)) lookups.previews.delete(k);
}

const FONT = font('500 12px');
const SMALL = font('500 11px');
const OFFLINE = () => t('d.miss.offline');

export const CLIP_MENU_W = 20;
const AUTO_CLIP_DELETE_W = 48;
const AUTO_CLIP_DELETE_ICON_W = 16;
export const autoClipDeleteRight = (width: number) => width - 8;
/** Widen the button toward the name while leaving the menu and right trim grip reachable. */
export const autoClipDeleteLeft = (width: number) => width >= 48
  ? Math.max(CLIP_MENU_W, autoClipDeleteRight(width) - AUTO_CLIP_DELETE_W)
  : null;

type PreviewPattern = Pick<Pattern, 'id' | 'len' | 'notes'>;
/** Channels that play more than one key in the pattern (a bass line, chords): the others are one-note parts, i.e. drums. */
function melodic(p: PreviewPattern, chans: Map<Id, Channel>): Set<Id> {
  const first = new Map<Id, number>(), multi = new Set<Id>();
  for (const n of p.notes) {
    const k = keyOf(n, chans.get(n.ch)), f = first.get(n.ch);
    if (f == null) first.set(n.ch, k); else if (f !== k) multi.add(n.ch);
  }
  return multi;
}
/** Row key of a note in the clip preview: >= 0 for drum channel id, < 0 (-1 - key) for melodic pitch. */
const rowKeyInt = (n: Note, chans: Map<Id, Channel>, multi: Set<Id>) => (multi.has(n.ch) ? -1 - keyOf(n, chans.get(n.ch)) : n.ch);
/** Zoom-independent note rectangles [beat, y, lenBeats, h] for one visible clip. */
function patRects(p: PreviewPattern, chans: Map<Id, Channel>, offset: number, len: number, h: number, maxRow = 5, lane: LaneRows | null = null): Float32Array {
  // notes past the pattern end are kept in the project but hidden (and silent); muted notes
  // stay in the Piano roll only: the clip shows what plays
  const maxStep = p.len * 4 - 1e-4;
  const srcNotes = p.notes;
  const multi = melodic(p, chans);
  const drumSet = new Set<number>(), pitchSet = new Set<number>();
  let visibleCount = 0;
  for (let i = 0; i < srcNotes.length; i++) {
    const n = srcNotes[i];
    if (n.step >= maxStep || n.muted) continue;
    visibleCount++;
    const rk = rowKeyInt(n, chans, multi);
    if (rk >= 0) drumSet.add(rk); else pitchSet.add(-1 - rk);
  }
  if (!visibleCount) return new Float32Array(0);
  const chanOrder = new Map<Id, number>();
  let ci = 0;
  for (const id of chans.keys()) chanOrder.set(id, ci++);
  const drums = [...drumSet].sort((a, b) => (chanOrder.get(b) ?? -1) - (chanOrder.get(a) ?? -1));
  const pitches = [...pitchSet].sort((a, b) => b - a);
  const rows = new Map<number, number>();
  let rIdx = 0;
  for (let i = 0; i < drums.length; i++) rows.set(drums[i], rIdx++);
  for (let i = 0; i < pitches.length; i++) rows.set(-1 - pitches[i], rIdx++);
  const nr = Math.max(rows.size, 3), rh = Math.max(1.5, Math.min(maxRow, (h - 6) / nr));
  const top = (h - nr * rh) / 2, boxH = Math.max(1, rh - 1);
  const k0 = Math.floor(offset / p.len) - 1, k1 = Math.ceil((offset + len) / p.len);
  const passFloats = visibleCount * 4;
  const maxPasses = Math.max(1, k1 - k0 + 1);
  // Check the 6000-float cap between repeat passes (matching the original behavior) so a single
  // dense pattern (e.g. 2,000 notes) still draws all of its notes instead of dropping the tail.
  const maxCap = Math.min(maxPasses * passFloats, 6000 + passFloats);
  const out = new Float32Array(maxCap);
  let pos = 0;
  for (let k = k0; k <= k1; k++) {
    const base = k * p.len - offset;
    for (let i = 0; i < srcNotes.length; i++) {
      const n = srcNotes[i];
      if (n.step >= maxStep || n.muted) continue;
      const b = base + n.step * 0.25;
      if (b < 0 || b >= len) continue;
      const ri = rows.get(rowKeyInt(n, chans, multi))!;
      // a track of one sound: its notes on the lane's own rows, where they are placed by hand
      const box = lane && rowBox(lane, keyOf(n, chans.get(n.ch)), h);
      out[pos++] = b;
      out[pos++] = box ? box.y : top + ri * rh;
      out[pos++] = Math.min(n.len * 0.25, len - b);
      out[pos++] = box ? box.h : boxH;
    }
    if (pos > 6000) break;
  }
  return pos === out.length ? out : out.subarray(0, pos);
}

/** The slides one visible clip of a one-sound track shows, [beat, y from, y to, ms] each: the engine glides there from `beat` on. */
export function slideMarks(p: PreviewPattern, chans: Map<Id, Channel>, offset: number, len: number, h: number, lane: LaneRows): Float32Array {
  const out: number[] = [];
  if (lane.hits || !(p.len > 0)) return new Float32Array(0);
  for (const id of new Set(p.notes.map(n => n.ch))) {
    const c = chans.get(id), mid = (n: Note) => { const b = rowBox(lane, keyOf(n, c), h); return b.y + b.h / 2; };
    // the same key held on: nothing to slide to
    const pairs = slidePairs(p.notes, c, p.len).map(([a, b]) => [p.notes[a], p.notes[b]]).filter(([a, b]) => keyOf(a, c) !== keyOf(b, c));
    if (!c || !pairs.length) continue;
    for (let base = Math.floor(offset / p.len) * p.len - offset; base < len && out.length < 6000; base += p.len) {
      for (const [a, b] of pairs) if (base + a.step / 4 >= -1e-6 && base + b.step / 4 < len) out.push(base + b.step / 4, mid(a), mid(b), c.func!.glide);
    }
  }
  return Float32Array.from(out);
}

/** Browser previews already have a per-row memo tracking their notes and channel order. */
export function patternPreview(p: PreviewPattern, chans: Map<Id, Channel>, h: number): Float32Array {
  return patRects(p, chans, 0, p.len, h);
}

export function drawGrid(g: CanvasRenderingContext2D, v: View, p: Project, rec: null | { track: number; clipStart: number; seconds: number; peaks: Float32Array; nPeaks: number; pass?: number }, lookups = gridLookups(p)) {
  const { offX, offY, W, H, bw, tops } = v;
  const map: SigPoint[] = compiledSig(p.sigPoints);
  g.save();
  g.translate(-(v.orgX ?? offX), -(v.orgY ?? offY));
  const x0 = offX, x1 = offX + W, y0 = offY, y1 = offY + H;
  // lanes
  p.tracks.forEach((t: Track, i) => {
    const a = tops[i], b = tops[i + 1];
    if (b < y0 || a > y1) return;
    g.fillStyle = t.arm && v.recArmedBg ? T.laneArm : i % 2 ? T.laneAlt : T.grid;
    g.fillRect(x0, a, W, b - a - 1);
    const row = v.rows?.[i], lh = v.laneH ?? 30;
    if (row) {
      // take lanes: a recessed band under the track, one row per take
      g.fillStyle = T.laneAlt; g.fillRect(x0, a + t.h, W, b - a - t.h - 1);
      g.fillStyle = rgba(T.bg0, 0.6);
      for (let k = 0; k <= row.comp.takes.length; k++) g.fillRect(x0, a + t.h + k * lh - 1, W, 1);
    }
    g.fillStyle = T.gridRow;
    g.fillRect(x0, b - 1, W, 1);
  });
  const gridBottom = Math.min(y1, tops[tops.length - 1]);
  // every other bar (beat when zoomed far in, 4 bars when zoomed out) a shade lighter: odd and even are told apart at a glance
  const b0 = Math.floor(x0 / bw), b1 = Math.ceil(x1 / bw);
  g.fillStyle = T.gridShade;
  for (const [b, n] of shadeBands(b0, b1, shadeUnit(bw, 48))) g.fillRect(Math.round(b * bw), y0, Math.round((b + n) * bw) - Math.round(b * bw), gridBottom - y0);
  // sub-beat lines follow the active snap
  const sr = snapRes(v.snap, bw), u = sr > 0 && sr < 1 ? sr : 0.25;
  const stepCol = sr > 0 && sr < 1 && sr * bw >= 6 ? T.gridBeat : bw >= 36 ? T.gridBeat : null;
  const gridH = gridBottom - y0;
  if (stepCol) {
    g.fillStyle = stepCol;
    g.beginPath();
    for (let k = Math.floor(b0 / u); k * u <= b1; k++) g.rect(Math.round(k * u * bw), y0, 1, gridH);
    g.fill();
  }
  g.fillStyle = T.gridBeat;
  g.beginPath();
  for (let b = b0; b <= b1; b++) if (!isBarStart(map, b)) g.rect(Math.round(b * bw), y0, 1, gridH);
  g.fill();
  g.fillStyle = T.gridBar;
  g.beginPath();
  for (const { beat } of barLines(map, b0, b1)) g.rect(Math.round(beat * bw), y0, 1, gridH);
  g.fill();
  // (the loop range is shaded on the playlist's overlay canvas: moving it repaints no clip)
  // clips — iterate only visible tracks via per-track index, preserving z-order within each track
  const { pats, chans, srcs, autos, comps, patIcons } = lookups;
  const showIcons = prefs().clipIcons;
  const iconOf = (c: Clip, tr: Track, src: Pattern | Source | Automation): string | null => {
    if (c.kind === 'auto' || !showIcons) return null;
    if (c.kind === 'pat') { let i = patIcons.get(c.ref); if (i === undefined) { i = patternIcon(src as Pattern, chans, id => srcs.get(id)); patIcons.set(c.ref, i); } return i; }
    return trackIcon(tr) ?? (c.kind === 'audio' ? sampleIcon(src as Source) : guessIcon(src.name));
  };
  const anySolo = p.tracks.some(t => t.solo);
  const byTrack = trackClipsOf(lookups, p);
  for (let ti = 0; ti < p.tracks.length; ti++) {
    const tr = p.tracks[ti];
    const cy = tops[ti] + 1, ch = tr.h - 2;
    if (cy > y1 || cy + ch < y0) continue;
    const list = byTrack[ti];
    if (!list || !list.length) continue;
    const silent = tr.muted || (anySolo && !tr.solo);
    for (let ci = 0; ci < list.length; ci++) {
      const c = list[ci];
      const cx = c.start * bw, cw = Math.max(3, c.len * bw - 1);
      if (cx > x1 || cx + cw < x0) continue;
      // drawComp and drawClip reset globalAlpha to 1 internally, so set it per clip.
      g.globalAlpha = silent ? 0.35 : 1;
      // a sub-track of a folded group (lib/trackGroups FOLDED_H): where its clips are, no content
      if (ch < 14) {
        const col = c.kind === 'comp' ? tr.color : (c.kind === 'pat' ? pats.get(c.ref) : c.kind === 'auto' ? autos.get(c.ref) : srcs.get(c.ref))?.color ?? tr.color;
        drawFoldedClip(g, c, col, v.sel.has(c.id), cx, cy, cw, ch);
        continue;
      }
      if (c.kind === 'comp') { const cp = comps.get(c.ref); if (cp) drawComp(g, v, c, cp, tr.color, cx, cy, cw, ch, x0, x1); continue; }
      const src = c.kind === 'pat' ? pats.get(c.ref) : c.kind === 'auto' ? autos.get(c.ref) : srcs.get(c.ref);
      if (!src) continue;
      drawClip(g, v, c, src, lookups, cx, cy, cw, ch, x0, x1, iconOf(c, tr, src), v.noteRows?.[ti] ?? null, tr.color);
    }
  }
  g.globalAlpha = 1;
  p.tracks.forEach((t, i) => { const row = v.rows?.[i]; if (row) drawTakeLanes(g, v, row.clip, row.comp, t, tops[i] + t.h, x0, x1, y0, y1); });
  if (rec && p.tracks[rec.track]) drawRec(g, v, rec, p.tracks[rec.track].h);
  g.restore();
}

// ---------- take lanes & comps ----------

/** Waveform of `take` between timeline px `xa`..`xb`, centred on `mid`. */
function takeWave(g: CanvasRenderingContext2D, v: View, clip: Clip, t: Take, xa: number, xb: number, mid: number, half: number, gain: number) {
  const pk = getPeaks(t.ref); if (!pk) { g.fillRect(xa, mid, xb - xa, 1); return; }
  const dpr = v.dpr ?? 1, w = 1 / dpr;
  const start = toTimeline(clip, t.start), clock = v.compTempo;
  const sourceStart = t.offset * (clock?.secondsPerBeat(start) ?? v.spb);
  const takeTime = clock?.secondsAt(start) ?? start * v.spb;
  const src = (x: number) => 100 * ((clock?.secondsAt(x / v.bw) ?? x / v.bw * v.spb) - takeTime + sourceStart);
  // Use one detail level for the take so repainting a strip matches a full paint.
  const spb = clock ? (clock.secondsAt(start + t.len) - takeTime) / t.len : v.spb;
  const wave = waveRange(t.ref, false, false, pk, 100 * spb / v.bw / dpr), n = pk.length / 2;
  g.beginPath();
  let c0 = src(Math.floor(xa * dpr) / dpr);
  for (let k = Math.floor(xa * dpr), ke = Math.ceil(xb * dpr); k < ke; k++) {
    const x = k / dpr, c1 = src((k + 1) / dpr);
    if (c0 >= n) break;
    const from = c0;
    c0 = c1;
    if (c1 <= 0) continue;
    const [mn, mx] = wave(Math.max(0, from), c1);
    const ya = mid - clamp(mx * gain, 0, 1) * half, yb = mid - clamp(mn * gain, -1, 0) * half;
    g.rect(x, ya, w, Math.max(0.6, yb - ya));
  }
  g.fill();
}

/** Crossfade (s) at a boundary: the region starting there, else the one ending there. */
const xfadeOf = (cp: Comp, b: { left: number; right: number }) => {
  const r = b.right >= 0 ? cp.regions[b.right] : cp.regions[b.left];
  return r?.xfade ?? cp.xfade;
};

/** The comp clip on the track lane: each region's take waveform, boundaries as thin markers. */
function drawComp(g: CanvasRenderingContext2D, v: View, c: Clip, cp: Comp, color: string, cx: number, cy: number, cw: number, ch: number, vx0: number, vx1: number) {
  const sel = v.sel.has(c.id), bh = ch - 15, by = cy + 15, mid = by + bh / 2;
  const X = (cb: number) => (cb - c.offset + c.start) * v.bw;
  const aud = v.audition?.[cp.id], audT = aud != null ? cp.takes.find(t => t.id === aud) : undefined;
  const sunk = (c.muted || g.globalAlpha < 1) && !sel, alpha = c.muted && !sunk ? 0.38 : 1;
  g.save();
  g.globalAlpha = alpha;
  g.beginPath(); g.roundRect(cx, cy, cw, ch, 3); g.clip();
  g.fillStyle = sunk ? mix(color, 14, T.grid) : mix(color, T.clipBodyPct, T.clipBase); g.fillRect(cx, cy, cw, ch);
  g.fillStyle = sunk ? mix(color, 24, T.grid) : sel ? mix(color, T.clipHeadSelPct, T.clipHeadSelTo) : mix(color, T.clipHeadPct, T.clipBase); g.fillRect(cx, cy, cw, 15);
  const ink = sunk ? mix(color, 48, T.grid) : mix(color, T.clipInkPct, T.clipInkTo);
  const vis0 = Math.max(cx, vx0), vis1 = Math.min(cx + cw, vx1);
  const gain = dbg(c.gain), half = bh / 2 * 0.92;
  const regions = audT ? [{ take: audT.id, from: audT.start, to: takeEnd(audT) }] : cp.regions;
  g.fillStyle = ink;
  for (const r of regions) {
    const t = cp.takes.find(x => x.id === r.take); if (!t) continue;
    const xa = Math.max(vis0, X(r.from)), xb = Math.min(vis1, X(r.to));
    if (xb > xa) takeWave(g, v, c, t, xa, xb, mid, half, gain);
  }
  // which take plays where
  if (!audT && bh >= 24) {
    g.font = SMALL;
    for (const r of regions) {
      // at the region start, not pinned to the view edge: the grid is drawn in strips (playlistTile.ts)
      const xa = X(r.from), xb = X(r.to); if (xb - xa < 28 || xa + 26 < vis0 || xa > vis1) continue;
      const k = cp.takes.findIndex(t => t.id === r.take) + 1, lx = xa + 3;
      g.fillStyle = mix(color, 30, T.clipBase); g.beginPath(); g.roundRect(lx, cy + ch - 13, 20, 11, 2); g.fill();
      g.fillStyle = ink; g.fillText(displayLabel('T' + k), lx + 3, cy + ch - 4.5);
    }
  }
  // boundaries: thin markers, the crossfade width shaded, a tick in the body top
  if (!audT) boundaries(regions).forEach((b, i) => {
    const x = Math.round(X(b.at)); if (x <= cx + 1 || x >= cx + cw - 1 || x < vis0 - 4 || x > vis1 + 4) return;
    const hot = v.bndHover?.clipId === c.id && v.bndHover.i === i;
    const xw = xfadeOf(cp, b) / v.spb * v.bw;
    if (xw >= 3) { g.fillStyle = rgba(T.ink, hot ? 0.2 : 0.1); g.fillRect(x - xw / 2, by, xw, bh); }
    g.fillStyle = hot ? T.ink : rgba(T.ink, 0.5); g.fillRect(x, by, 1, bh);
    g.beginPath(); g.moveTo(x - 3, by); g.lineTo(x + 4, by); g.lineTo(x + 0.5, by + 4); g.closePath(); g.fill();
  });
  if (cw > 14) {
    g.fillStyle = sunk ? T.fg3 : sel ? T.clipTextSel : T.clipText; g.font = FONT;
    let tx = cx + 5;
    if (c.muted) { g.font = font('600 11px'); g.fillText(displayLabel('M'), tx, cy + 11); tx += 10; g.font = FONT; }
    if (c.group != null && cw > 24) tx = drawGroupMark(g, tx, cy);
    const label = displayLabel(audT ? cp.name + ' · ▶ ' + audT.name : cp.name);
    g.fillText(label, tx, cy + 11);
    const w = g.measureText(label).width;
    g.font = SMALL; g.globalAlpha = alpha * 0.65;
    g.fillText(cp.takes.length + ' tk' + (c.gain ? ' · ' + (c.gain >= 0 ? '+' : '') + c.gain.toFixed(1) + ' dB' : ''), tx + w + 6, cy + 11);
    g.globalAlpha = alpha;
  }
  const s = v.compSel; if (s && s.clipId === c.id) { g.fillStyle = rgba(T.blue, 0.16); g.fillRect(X(s.from), by, X(s.to) - X(s.from), bh); }
  g.restore();
  if (sel || audT) { g.strokeStyle = skin(accent.color); g.lineWidth = sel ? 2 : 1; g.globalAlpha = alpha; g.beginPath(); g.roundRect(cx + 1, cy + 1, cw - 2, ch - 2, 3); g.stroke(); }
  g.globalAlpha = 1;
}

/**
 * One lane per take under the track (Ableton-style): the parts the comp plays are drawn in
 * the track colour, the rest desaturated; outside the clip window everything is dimmed.
 */
function drawTakeLanes(g: CanvasRenderingContext2D, v: View, clip: Clip, cp: Comp, tr: Track, top: number, vx0: number, vx1: number, vy0: number, vy1: number) {
  const lh = v.laneH ?? 30, X = (cb: number) => (cb - clip.offset + clip.start) * v.bw;
  const winA = X(clip.offset), winB = X(clip.offset + clip.len);
  const aud = v.audition?.[cp.id], s = v.compSel && v.compSel.clipId === clip.id ? v.compSel : null;
  const used = mix(tr.color, T.clipBodyPct + 16, T.clipBase), usedInk = mix(tr.color, T.clipInkPct, T.clipInkTo);
  const idle = mix(T.fg5, 9, T.clipBase), idleInk = mix(T.fg4, 55, T.clipBase);
  cp.takes.forEach((t, k) => {
    const y = top + k * lh + 2, h = lh - 5;
    if (y > vy1 || y + h < vy0) return;
    const xa = X(t.start), w = Math.max(3, X(takeEnd(t)) - xa - 1);
    if (xa > vx1 || xa + w < vx0) return;
    const vis0 = Math.max(xa, vx0), vis1 = Math.min(xa + w, vx1), mid = y + h / 2, half = h / 2 * 0.86;
    g.save();
    g.beginPath(); g.roundRect(xa, y, w, h, 3); g.clip();
    g.fillStyle = idle; g.fillRect(xa, y, w, h);
    g.fillStyle = idleInk; takeWave(g, v, clip, t, vis0, vis1, mid, half, 1);
    for (const r of cp.regions) {
      if (r.take !== t.id) continue;
      const ra = Math.max(vis0, X(r.from)), rb = Math.min(vis1, X(r.to)); if (rb <= ra) continue;
      g.fillStyle = used; g.fillRect(ra, y, rb - ra, h);
      g.fillStyle = skin(tr.color); g.fillRect(ra, y, rb - ra, 2);
      g.fillStyle = usedInk; takeWave(g, v, clip, t, ra, rb, mid, half, 1);
    }
    // outside the clip window the take is not heard at all
    g.fillStyle = rgba(T.grid, 0.6);
    if (winA > xa) g.fillRect(xa, y, winA - xa, h);
    if (winB < xa + w) g.fillRect(winB, y, xa + w - winB, h);
    if (s) { g.fillStyle = rgba(T.blue, 0.14); g.fillRect(X(s.from), y, X(s.to) - X(s.from), h); }
    g.restore();
    g.strokeStyle = aud === t.id ? accent.color : rgba(T.ink, 0.12); g.lineWidth = 1;
    g.beginPath(); g.roundRect(xa + 0.5, y + 0.5, w - 1, h - 1, 3); g.stroke();
  });
  if (s) {
    const H = cp.takes.length * lh - 1;
    g.fillStyle = rgba(T.blue, 0.75);
    g.fillRect(Math.round(X(s.from)), top, 1, H); g.fillRect(Math.round(X(s.to)) - 1, top, 1, H);
  }
}


/**
 * Fade overlays of the visible audio clips. Drawn on top of the cached grid every time a fade
 * moves, so a fade drag never re-renders waveforms (cost independent of clip length).
 */
export function drawFades(g: CanvasRenderingContext2D, v: View, p: Project) {
  const { offX, offY, W, H, bw, tops } = v;
  g.save(); g.translate(-offX, -offY);
  const x0 = offX, x1 = offX + W, y0 = offY, y1 = offY + H;
  for (const c of p.clips) {
    if (c.kind !== 'audio' && c.kind !== 'comp') continue;
    const tr = p.tracks[c.track]; if (!tr) continue;
    const cx = c.start * bw, cw = Math.max(3, c.len * bw - 1), cy = tops[c.track] + 1, ch = tr.h - 2;
    if (ch < 14 || cx > x1 || cx + cw < x0 || cy > y1 || cy + ch < y0) continue; // a folded sub-track shows no fades
    const by = cy + 15, bh = ch - 15;
    const fi = Math.min(cw, c.fadeIn / v.spb * bw), fo = Math.min(cw, c.fadeOut / v.spb * bw);
    g.save();
    if (c.muted) g.globalAlpha = 0.38;
    g.beginPath(); g.roundRect(cx, cy, cw, ch, 3); g.clip();
    if (fi || fo) {
      g.fillStyle = T.shade; g.beginPath();
      if (fi) { g.moveTo(cx, by + bh); g.lineTo(cx + fi, by); g.lineTo(cx, by); g.closePath(); }
      if (fo) { g.moveTo(cx + cw - fo, by); g.lineTo(cx + cw, by + bh); g.lineTo(cx + cw, by); g.closePath(); }
      g.fill();
      g.strokeStyle = rgba(T.ink, 0.7); g.lineWidth = 1; g.beginPath();
      if (fi) { g.moveTo(cx, by + bh); g.lineTo(cx + fi, by); }
      if (fo) { g.moveTo(cx + cw - fo, by); g.lineTo(cx + cw, by + bh); }
      g.stroke();
    }
    if (v.editable && cw > 36) {
      // the fade grips: full on a selected clip and on a fade that is set; otherwise a quiet corner mark
      const on = v.sel.has(c.id);
      g.fillStyle = rgba(T.ink, on || fi ? 0.85 : 0.28);
      g.beginPath(); g.roundRect(cx + fi - 1, by, on || fi ? 9 : 6, on || fi ? 9 : 6, [0, 0, 3, 0]); g.fill();
      g.fillStyle = rgba(T.ink, on || fo ? 0.85 : 0.28);
      const ow = on || fo ? 9 : 6;
      g.beginPath(); g.roundRect(cx + cw - fo - ow + 1, by, ow, ow, [0, 0, 0, 3]); g.fill();
    }
    g.restore();
  }
  g.restore();
}

/**
 * Overlapping clips, on the overlay: an amber hatch along the header where clips of a track
 * play at once, and "×N" on a clip that hides N − 1 clips entirely (a stacked duplicate).
 */
export function drawOverlaps(g: CanvasRenderingContext2D, v: View, p: Project, o: LaneOverlaps) {
  if (!o.spans.length && !o.covers.size) return;
  const { offX, offY, W, H, bw, tops } = v;
  const x0 = offX, x1 = offX + W, y0 = offY, y1 = offY + H;
  g.save(); g.translate(-offX, -offY);
  g.lineWidth = 1;
  for (const s of o.spans) {
    const tr = p.tracks[s.track], top = tops[s.track]; if (!tr || top == null || tr.h < 16) continue; // not on a folded sub-track
    const sx = s.a * bw, ex = s.b * bw, cy = top + 1;
    if (ex < x0 || sx > x1 || cy + 15 < y0 || cy > y1) continue;
    const w = Math.max(2, ex - sx);
    g.save();
    g.beginPath(); g.rect(sx, cy, w, 15); g.clip();
    g.strokeStyle = rgba(T.amber, 0.55); g.beginPath();
    for (let x = sx - 15; x < sx + w; x += 5) { g.moveTo(x, cy + 15); g.lineTo(x + 15, cy); }
    g.stroke();
    g.fillStyle = rgba(T.amber, 0.9); g.fillRect(sx, cy, w, 2);
    g.restore();
  }
  g.font = SMALL; g.textBaseline = 'middle'; g.textAlign = 'center';
  for (const c of p.clips) {
    const n = o.covers.get(c.id); if (!n) continue;
    const tr = p.tracks[c.track], top = tops[c.track]; if (!tr || top == null || tr.h < 16) continue;
    const cx = c.start * bw, cw = Math.max(3, c.len * bw - 1), cy = top + 1;
    if (cx > x1 || cx + cw < x0 || cy > y1 || cy + 15 < y0) continue;
    const label = '\u00d7' + (n + 1), bwid = 6 + label.length * 6;
    if (cw < bwid + 4) continue; // too narrow: the hatch above still shows the stack
    const bx = cx + cw - bwid - 2;
    g.fillStyle = T.amber; g.beginPath(); g.roundRect(bx, cy + 2, bwid, 11, 3); g.fill();
    g.fillStyle = T.onFill; g.fillText(label, bx + bwid / 2, cy + 8);
  }
  g.restore();
}

/**
 * Clips a pattern-length change just resized (#245), on the overlay: an outline that fades out
 * (`k` 1 → 0). Amber on a clip that stopped at the next clip (it shows part of the pattern).
 */
export function drawFollowFlash(g: CanvasRenderingContext2D, v: View, p: Project, ids: ReadonlySet<Id>, stopped: ReadonlySet<Id>, k: number) {
  if (!ids.size || k <= 0) return;
  const { offX, offY, W, H, bw, tops } = v;
  const x0 = offX, x1 = offX + W, y0 = offY, y1 = offY + H;
  g.save(); g.translate(-offX, -offY);
  g.lineWidth = 2;
  for (const c of p.clips) {
    if (!ids.has(c.id)) continue;
    const tr = p.tracks[c.track], top = tops[c.track]; if (!tr || top == null) continue;
    const cx = c.start * bw, cw = Math.max(3, c.len * bw - 1), cy = top + 1, ch = tr.h - 2;
    if (cx > x1 || cx + cw < x0 || cy > y1 || cy + ch < y0) continue;
    const col = stopped.has(c.id) ? T.amber : T.blueHi;
    g.fillStyle = rgba(col, 0.18 * k); g.beginPath(); g.roundRect(cx, cy, cw, ch, 3); g.fill();
    g.strokeStyle = rgba(col, k); g.beginPath(); g.roundRect(cx + 1, cy + 1, cw - 2, ch - 2, 3); g.stroke();
  }
  g.restore();
}

/** A clip on a folded sub-track: a bar in its header colour (selected: the selected header), muted dimmer. */
function drawFoldedClip(g: CanvasRenderingContext2D, c: Clip, color: string, sel: boolean, cx: number, cy: number, cw: number, ch: number) {
  const prev = g.globalAlpha;
  if (c.muted) g.globalAlpha = prev * 0.38;
  g.fillStyle = sel ? mix(color, T.clipHeadSelPct, T.clipHeadSelTo) : mix(color, T.clipHeadPct, T.clipBase);
  g.beginPath(); g.roundRect(cx, cy + 1, cw, Math.max(2, ch - 2), 2); g.fill();
  if (sel) { g.strokeStyle = T.ink; g.lineWidth = 1; g.beginPath(); g.roundRect(cx + 0.5, cy + 1.5, cw - 1, Math.max(1, ch - 3), 2); g.stroke(); }
  g.globalAlpha = prev;
}

/** A grouped clip's mark in its header, in the text colour: two links of a chain (the clips move together).
 *  Returns where the label goes on. */
function drawGroupMark(g: CanvasRenderingContext2D, x: number, cy: number): number {
  g.save();
  g.strokeStyle = g.fillStyle; g.lineWidth = 1.3; g.globalAlpha *= 0.85;
  g.beginPath(); g.roundRect(x + 0.5, cy + 5, 6, 5, 2.5); g.roundRect(x + 4.5, cy + 5, 6, 5, 2.5); g.stroke();
  g.restore();
  return x + 14;
}

function drawClip(g: CanvasRenderingContext2D, v: View, c: Clip, src: Pattern | Source | Automation, lookups: ReturnType<typeof gridLookups>, cx: number, cy: number, cw: number, ch: number, vx0: number, vx1: number, icon: string | null = null, rows: LaneRows | null = null, own: string | null = null) {
  // a track that plays one sound draws its notes in its own colour
  const sel = v.sel.has(c.id), color = (rows && own) || src.color, bh = ch - 15;
  // what is not heard keeps its shape and its name: colors sunk into the grid instead of a fade over everything
  const quiet = (c.muted || g.globalAlpha < 1) && !sel, sunk = quiet && !(T.clipOpen && c.kind === 'pat');
  if (sunk) g.globalAlpha = 1;
  const prevAlpha = g.globalAlpha;
  g.save();
  if (c.muted && !sunk) g.globalAlpha = 0.38;
  const isAuto = c.kind === 'auto';
  const deleteLeft = isAuto && v.editable ? autoClipDeleteLeft(cw) : null;
  const open = T.clipOpen && c.kind === 'pat';
  const bodyFill = open ? rgba(color, sel ? 0.1 : 0) : sunk ? mix(color, 14, T.grid) : mix(color, isAuto ? T.clipBodyPct * 0.4 : T.clipBodyPct, T.clipBase);
  // notes lie on the grid itself: no block, no frame, only the part's name above them (a strip when selected)
  const headFill = open ? rgba(color, sel ? 0.5 : 0) : sunk ? mix(color, 24, T.grid) : sel ? mix(color, T.clipHeadSelPct, T.clipHeadSelTo) : mix(color, T.clipHeadPct, T.clipBase);
  if (cw >= 8 && ch >= 18) {
    // Rounded fills + axis-aligned rect clip avoids Skia's expensive anti-aliased rounded-rect clip mask.
    g.fillStyle = bodyFill;
    g.beginPath(); g.roundRect(cx, cy, cw, ch, 3); g.fill();
    g.fillStyle = headFill;
    g.beginPath(); g.roundRect(cx, cy, cw, 15, [3, 3, 0, 0]); g.fill();
    g.beginPath(); g.rect(cx, cy, cw, ch); g.clip();
  } else {
    g.beginPath(); g.roundRect(cx, cy, cw, ch, 3); g.clip();
    g.fillStyle = bodyFill; g.fillRect(cx, cy, cw, ch);
    g.fillStyle = headFill; g.fillRect(cx, cy, cw, 15);
  }
  const ink = open ? noteInk(color, theme.light) : sunk ? mix(color, 48, T.grid) : mix(color, T.clipInkPct, T.clipInkTo);
  const textCol = sunk ? T.fg3 : sel && !open ? T.clipTextSel : T.clipText;
  const isAudio = c.kind === 'audio';
  const vis0 = Math.max(cx, vx0), vis1 = Math.min(cx + cw, vx1);
  if (cw > 14) {
    if (deleteLeft !== null) {
      g.save(); g.beginPath(); g.rect(cx, cy, deleteLeft - 1, 15); g.clip();
    }
    g.fillStyle = open ? T.fg3 : textCol;
    let tx = cx + 5;
    if (c.muted) { g.font = font('600 11px'); g.fillText(displayLabel('M'), tx, cy + 11); tx += 10; }
    if (c.group != null && cw > 24) tx = drawGroupMark(g, tx, cy);
    if (icon && cw > 30) { drawGlyph(g, icon, tx, cy + 2.5, 10); tx += 13; }
    const name = displayLabel(partName(src.name));
    g.font = FONT; g.fillText(name, tx, cy + 11);
    const st = isAudio ? c.stretch ?? 1 : 1, pt = isAudio ? c.pitch ?? 0 : 0;
    const status0 = v.stretching?.[c.id];
    const showBadge = (st !== 1 || pt) && (sel || status0 != null);
    const showDot = isAudio && !sel && status0 == null && !!(st !== 1 || pt || c.gain);
    const showGain = isAudio && !!c.gain && sel;
    if (showBadge || showDot || showGain) {
      let ax = tx + g.measureText(name).width + 5;
      if (showBadge) {
        // the stretch factor and transposition; '…' while the render is not ready (the clip plays
        // resampled, at its own pitch, meanwhile), '!' when it failed; 'rs' = resampled on purpose
        const status = status0;
        const label = (st !== 1 ? '×' + st.toFixed(2) + (c.resample ? ' rs' : '') : '') + (pt ? (st !== 1 ? ' ' : '') + (pt > 0 ? '+' : '') + (Number.isInteger(pt) ? pt : pt.toFixed(2)) + ' st' : '')
          + (status === '' ? ' …' : status != null ? ' !' : '');
        g.font = SMALL;
        if (status) g.fillStyle = T.red;
        g.fillText(label, ax, cy + 11);
        g.fillStyle = textCol;
        if (showGain) ax += g.measureText(label).width + 5;
      }
      // not selected: one quiet dot says "this clip is stretched, transposed or gained"; selecting it shows the numbers
      if (showDot) {
        g.globalAlpha *= 0.6; g.beginPath(); g.arc(ax + 1, cy + 8, 2, 0, Math.PI * 2); g.fill();
        g.globalAlpha = c.muted && !sunk ? 0.38 : prevAlpha;
      }
      if (showGain) {
        g.font = SMALL; g.globalAlpha *= 0.85; g.fillText((c.gain >= 0 ? '+' : '') + c.gain.toFixed(1) + ' dB', ax, cy + 11);
        g.globalAlpha = c.muted && !sunk ? 0.38 : prevAlpha;
      }
    }
    if (deleteLeft !== null) g.restore();
  }
  if (deleteLeft !== null) {
    const deleteRight = autoClipDeleteRight(cw);
    const mx = cx + deleteRight - AUTO_CLIP_DELETE_ICON_W / 2, my = cy + 7.5;
    const text = textCol;
    const hot = v.env?.clip === c.id && v.env.deleteHover;
    g.save();
    g.fillStyle = rgba(text, hot ? 0.2 : 0.12);
    g.fillRect(cx + deleteLeft, cy, deleteRight - deleteLeft, 15);
    g.fillStyle = hot ? text : rgba(text, 0.75);
    g.font = font('500 12px');
    g.textAlign = 'center'; g.textBaseline = 'middle';
    g.fillText('×', mx, my);
    g.restore();
  }
  const by = cy + 15;
  if (c.kind === 'auto') {
    drawEnvelope(g, v, c, src as Automation, cx, by, cw, bh, vis0, vis1, color, ink);
  } else if (!isAudio) {
    const pat = src as Pattern;
    const offset = mod(c.offset, pat.len), bw = v.bw;
    const key = `${pat.id}|${offset}|${c.len}|${bh}|${open}|${rows ? `${rows.hits}${rows.lo}-${rows.hi}` : ''}`;
    let r = lookups.previews.get(key);
    if (!r) {
      r = patRects(pat, lookups.chans, offset, c.len, bh, open ? 8 : 5, rows);
      if (lookups.previews.size >= 600) lookups.previews.clear();
      lookups.previews.set(key, r);
    }
    g.fillStyle = ink; g.beginPath();
    for (let i = 0; i < r.length; i += 4) {
      const x = cx + r[i] * bw, w = Math.max(1.5, r[i + 2] * bw - (r[i + 2] * bw < (c.len - r[i]) * bw ? 1 : 0));
      if (x > vis1 || x + w < vis0) continue;
      g.rect(x, by + r[i + 1], w, r[i + 3]);
    }
    g.fill();
    // overlapping notes that slide: a fine line from the one to the other, as long as the glide
    if (rows && !rows.hits) {
      const sk = key + '|slide';
      let m = lookups.previews.get(sk);
      if (!m) lookups.previews.set(sk, m = slideMarks(pat, lookups.chans, offset, c.len, bh, rows));
      if (m.length) {
        g.strokeStyle = ink; g.lineWidth = 1.5; g.beginPath();
        for (let i = 0; i < m.length; i += 4) {
          const x = cx + m[i] * bw, w = Math.max(3, m[i + 3] / 1000 / v.spb * bw);
          if (x <= vis1 && x + w >= vis0) { g.moveTo(x, by + m[i + 1]); g.lineTo(x + w, by + m[i + 2]); }
        }
        g.stroke();
      }
    }
    // where a repeated part starts over: a notch in its name strip
    if (pat.len > 0 && offset + c.len > pat.len + 1e-6) {
      g.fillStyle = rgba(color, 0.75);
      for (let b = pat.len - offset; b < c.len - 1e-6; b += pat.len) { const x = cx + b * bw; if (x >= vis0 && x <= vis1) g.fillRect(x, cy + 3, 1, 9); }
    }
  } else if (v.missing && c.ref in v.missing) {
    // the file is missing: no waveform, a dashed centre line and the word, in the warning colour
    const mid = by + bh / 2;
    g.strokeStyle = T.red; g.globalAlpha *= 0.7; g.setLineDash([3, 3]);
    g.beginPath(); g.moveTo(cx, mid + 0.5); g.lineTo(cx + cw, mid + 0.5); g.stroke();
    g.setLineDash([]); g.globalAlpha = c.muted && !sunk ? 0.38 : prevAlpha;
    if (cw > 44 && bh > 12) {
      g.font = SMALL; g.fillStyle = T.red;
      const label = OFFLINE(), w = g.measureText(label).width;
      g.fillStyle = mix(color, T.clipBodyPct, T.clipBase); g.fillRect(cx + 4, mid - 6, w + 6, 12);
      g.fillStyle = T.red; g.fillText(label, cx + 7, mid + 3);
    }
  } else {
    const pk = getClipPeaks(c);
    // peaks are in source time: a stretched clip shows them stretched
    const mid = by + bh / 2, gain = dbg(c.gain), rate = 100 * v.spb / (c.stretch ?? 1);
    const warping = warpActive(c), dur = (src as Source).dur || (pk ? pk.length / 2 / 100 : 0);
    // the map walked forward only (pixel x only grows): one marker pass serves every pixel
    let fromAt: (t: number) => number = t => t;
    if (warping) {
      const ws = c.warp!, endAt = dur, endTo = dur * (c.stretch ?? 1);
      let wi = 0, pAt = 0, pTo = 0;
      fromAt = (t: number) => {
        while (wi < ws.length && t > ws[wi].to) { pAt = ws[wi].at; pTo = ws[wi].to; wi++; }
        const n = wi < ws.length ? ws[wi] : null;
        return n ? pAt + (t - pTo) * (n.at - pAt) / (n.to - pTo) : pAt + (t - pTo) * (endAt - pAt) / (endTo - pTo);
      };
    }
    // one column per device pixel, on the device grid, from the finest peaks the zoom needs
    const dpr = v.dpr ?? 1, wave = clipWave(c, rate / v.bw / dpr);
    if (pk && wave) {
      g.fillStyle = ink; g.beginPath();
      const n = pk.length / 2, half = bh / 2 * 0.92, w = 1 / dpr;
      // solid lines, one per device pixel from peak to peak, as a track's waveform is drawn: no outline, no lighter body
      const column = (x: number, ya: number, yb: number) => g.rect(x, ya, w, Math.max(0.8, yb - ya));
      const k0 = Math.floor(vis0 * dpr), ke = Math.ceil(vis1 * dpr);
      if (!warping) {
        const invBw = rate / v.bw, cStep = invBw * w;
        for (let k = k0; k < ke; k++) {
          const x = k * w;
          const x0 = x > cx ? x : cx;
          const c0 = c.offset * rate + (x0 - cx) * invBw;
          if (c0 >= n) break;
          const c1 = c.offset * rate + (x - cx) * invBw + cStep;
          const [mn, mx] = wave(c0, c1);
          const ya = mid - clamp(mx * gain, 0, 1) * half, yb = mid - clamp(mn * gain, -1, 0) * half;
          column(x, ya, yb);
        }
      } else {
        const at = (x: number) => fromAt((c.offset + (x - cx) / v.bw) * v.spb) * 100;
        for (let k = k0; k < ke; k++) {
          const x = k * w, c0 = at(x > cx ? x : cx);
          if (c0 >= n) break;
          const [mn, mx] = wave(c0, at(x + w));
          const ya = mid - clamp(mx * gain, 0, 1) * half, yb = mid - clamp(mn * gain, -1, 0) * half;
          column(x, ya, yb);
        }
      }
      g.fill();
    } else { g.fillStyle = mix(color, 30, T.clipBase); g.fillRect(cx, mid, cw, 1); }
    // warp pins: a triangle at the top of the wave and a hairline where the moment lands
    if (warping) {
      for (const w of c.warp!) {
        const x = cx + (w.to / v.spb - c.offset) * v.bw;
        if (x < vis0 - 4 || x > vis1 + 4) continue;
        g.strokeStyle = ink; g.globalAlpha *= 0.5; g.beginPath(); g.moveTo(x + 0.5, by); g.lineTo(x + 0.5, by + bh); g.stroke(); g.globalAlpha = c.muted && !sunk ? 0.38 : prevAlpha;
        g.fillStyle = sel ? T.ink : mix(color, 20, T.clipInkTo);
        g.beginPath(); g.moveTo(x - 3.5, by); g.lineTo(x + 3.5, by); g.lineTo(x, by + 4.5); g.closePath(); g.fill();
      }
    }
  }
  g.restore();
  if (open && !sel) {
    // where a part begins: a hairline in its colour beside the name, nothing around the notes
    g.fillStyle = rgba(color, c.muted ? 0.3 : 0.8);
    g.fillRect(cx, cy + 3, 2, 9);
    g.globalAlpha = 1;
    return;
  }
  // selected: a pink frame; the others keep a pixel of the grid between them and need no frame
  if (sel) { g.strokeStyle = skin(accent.color); g.lineWidth = 2; g.beginPath(); g.roundRect(cx + 1, cy + 1, cw - 2, ch - 2, 3); g.stroke(); }
  g.globalAlpha = 1;
}

/** Automation envelope inside a clip: filled area below the curve (sampled per pixel, exactly as
 *  it plays), its points, and on the clip under the pointer or with selected points, the tension
 *  handles between them. */
function drawEnvelope(g: CanvasRenderingContext2D, v: View, c: Clip, a: Automation, cx: number, by: number, cw: number, bh: number, vis0: number, vis1: number, color: string, ink: string) {
  const pts = a.points, pad = 3, Y = (val: number) => by + pad + (1 - val) * (bh - 2 * pad);
  const X = (t: number) => cx + (t - c.offset) * v.bw, Tt = (x: number) => c.offset + (x - cx) / v.bw;
  const val = (t: number) => valueAt(pts, t) ?? 0.5;
  const x0 = Math.floor(Math.max(vis0, cx)), x1 = Math.ceil(Math.min(vis1, cx + cw));
  if (x1 <= x0) return;
  // the curve: one vertex per pixel, plus both sides of every point (holds and stairs jump there)
  const line: [number, number][] = [];
  let k = 0; while (k < pts.length && X(pts[k].t) < x0) k++;
  for (let x = x0; x <= x1; x++) {
    while (k < pts.length && X(pts[k].t) <= x) { const px = X(pts[k].t); line.push([px, Y(val(pts[k].t - 1e-9))], [px, Y(pts[k].v)]); k++; }
    line.push([x, Y(val(Tt(x)))]);
  }
  g.beginPath(); g.moveTo(x0, by + bh);
  for (const [x, y] of line) g.lineTo(x, y);
  g.lineTo(x1, by + bh); g.closePath();
  // the area under the curve: strongest at the curve, fading to the floor
  const grad = g.createLinearGradient(0, by, 0, by + bh); grad.addColorStop(0, rgba(color, 0.42)); grad.addColorStop(1, rgba(color, 0.08));
  g.fillStyle = grad; g.fill();
  g.beginPath(); line.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)));
  g.strokeStyle = ink; g.lineWidth = 2; g.lineJoin = 'round'; g.stroke();
  const focus = v.env?.clip === c.id ? v.env : null;
  const sel = v.autoSel?.clip === c.id ? new Set(v.autoSel.idx) : null;
  const hov = focus?.hover;
  if (bh < 14) return; // too low to grab anything: the curve alone
  // handles of the focused clip: hollow dots halfway along each bendable segment
  if (focus || sel) {
    for (let i = 1; i < pts.length; i++) {
      if (X(pts[i].t) - X(pts[i - 1].t) < HANDLE_MIN_W) continue;
      const h = handleAt(pts, i); if (!h) continue;
      const hx = X(h.t); if (hx < vis0 - 5 || hx > vis1 + 5) continue;
      const on = hov?.kind === 'handle' && hov.i === i;
      g.beginPath(); g.arc(hx, Y(h.v), on ? 5 : 3.5, 0, Math.PI * 2);
      g.fillStyle = on ? T.ink : T.clipBase; g.fill();
      g.strokeStyle = on ? T.ink : ink; g.lineWidth = 1.25; g.stroke();
    }
  }
  // points: always where there is room for them, bigger on the focused clip
  if (!focus && !sel && cw / Math.max(1, pts.length) <= 8) return;
  pts.forEach((q, i) => {
    // a point on the clip's edge sits just inside it, whole (where the Playlist also picks it)
    const x = Math.min(Math.max(X(q.t), cx + EDGE_INSET), cx + cw - EDGE_INSET); if (x < vis0 - 6 || x > vis1 + 6) return;
    const on = hov?.kind === 'point' && hov.i === i, picked = !!sel?.has(i);
    g.beginPath(); g.arc(x, Y(q.v), on || picked ? 5.5 : focus ? 4.5 : 3, 0, Math.PI * 2);
    g.fillStyle = picked ? T.amber : on ? T.ink : ink; g.fill();
    if (focus || picked) { g.strokeStyle = T.clipBase; g.lineWidth = 1.25; g.stroke(); }
  });
}

function drawRec(g: CanvasRenderingContext2D, v: View, r: { track: number; clipStart: number; seconds: number; peaks: Float32Array; nPeaks: number; pass?: number }, trackH: number) {
  const h = trackH - 2, bh = h - 15, lenB = Math.max(0, r.seconds / v.spb);
  const x = r.clipStart * v.bw, y = v.tops[r.track] + 1, w = Math.max(2, lenB * v.bw);
  g.save();
  g.beginPath(); g.roundRect(x, y, w, h, 3); g.clip();
  g.fillStyle = rgba(T.red, 0.14); g.fillRect(x, y, w, h);
  g.fillStyle = T.red; g.fillRect(x, y, w, 15);
  g.fillStyle = T.onFill; g.font = font('600 11px');
  g.fillText(displayLabel('● REC ') + (r.pass ? 'take ' + (r.pass + 1) + ' · ' : '') + (lenB > 0 ? (lenB * v.spb).toFixed(1) + ' s' : 'count-in'), x + 5, y + 11);
  if (r.nPeaks) {
    const rate = 100 * v.spb, mid = y + 15 + bh / 2;
    g.fillStyle = rgba(T.red, 0.8); g.beginPath();
    const vx0 = Math.max(0, v.offX - x), vx1 = Math.min(w, v.offX + v.W - x);
    for (let px = Math.floor(vx0); px < vx1; px++) {
      const i0 = Math.floor(px / v.bw * rate), i1 = Math.floor((px + 1) / v.bw * rate);
      if (i0 >= r.nPeaks) break;
      const [mn, mx] = peakRange(r.peaks.subarray(0, r.nPeaks * 2), i0, i1);
      const ya = mid - clamp(mx, 0, 1) * bh / 2 * 0.92, yb = mid - clamp(mn, -1, 0) * bh / 2 * 0.92;
      g.rect(x + px, ya, 1, Math.max(0.6, yb - ya));
    }
    g.fill();
  }
  g.restore();
  g.strokeStyle = T.red; g.lineWidth = 1; g.beginPath(); g.roundRect(x + 0.5, y + 0.5, w - 1, h - 1, 3); g.stroke();
}

