// Pure builders for playlist edits. They return new clips / ops; nothing here touches the store.
import { FAMILY } from './color';
import { STRETCH_MAX, STRETCH_MIN, TOTAL_BEATS, VOL_UNITY, WARP_MAX, WARP_SPACING, type Clip, type Id, type Op, type Project, type Track } from '../api/types';
import { clamp } from './format';
import { threshold } from './slicer';

export const TOTAL = TOTAL_BEATS;
export const DEFAULT_TRACK_HEIGHT = 56;
/** The shortest a trim or a stretch leaves a clip, in beats (a 128th note). */
export const MIN_CLIP_LEN = 1 / 32;

/** A new playlist clip of `kind` with the house defaults; audio callers spread `sharedSound` over it. */
export function newClip(id: Id, track: number, start: number, len: number, kind: Clip['kind'], ref: Id): Clip {
  return { id, track, start, len, offset: 0, kind, ref, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false };
}

/** A plain clip is flat unless it has pitch edits or warp markers. */
export function copyClip(c: Clip): Clip {
  return c.tune || c.warp ? structuredClone(c) : { ...c };
}

/** Shared by drag, nudge, duplicate and paste. Calculate once for the whole gesture. */
export function clipBounds(orig: readonly Clip[]) {
  let minS = Infinity, maxE = -Infinity, minT = Infinity, maxT = -Infinity;
  for (const c of orig) {
    minS = Math.min(minS, c.start); maxE = Math.max(maxE, c.start + c.len);
    minT = Math.min(minT, c.track); maxT = Math.max(maxT, c.track);
  }
  return { start: minS, end: maxE, top: minT, bottom: maxT };
}

/** Keep clips on existing tracks without increasing existing timeline overflow. */
export function clampMove(orig: Clip[], d: number, dt: number, nTracks: number): [number, number] {
  if (!orig.length) return [0, 0];
  const b = clipBounds(orig);
  return [clamp(d, -b.start, Math.max(0, TOTAL - b.end)), clamp(dt, -b.top, nTracks - 1 - b.bottom)];
}

export function moveClips(orig: Clip[], d: number, dt: number): Clip[] {
  return orig.map(c => ({ ...c, start: c.start + d, track: c.track + dt }));
}

/** Place another instance of an existing clip, keeping the exact source region and its
 * clip-local settings (trim/offset, stretch, fades and pitch edits), not the full file. */
export function placeClipCopy(source: Clip, id: number, track: number, beat: number): Clip {
  const len = Math.min(source.len, TOTAL);
  return { ...source, id, track, start: clamp(beat, 0, TOTAL - len), len };
}

/** Split `c` at beat `b`; null when `b` is not strictly inside. */
export function sliceClip(c: Clip, b: number, newId: number): [Clip, Clip] | null {
  if (b <= c.start + 1e-6 || b >= c.start + c.len - 1e-6) return null;
  const a = { ...c, len: b - c.start, fadeOut: 0 };
  const z = { ...c, id: newId, start: b, len: c.start + c.len - b, offset: c.offset + (b - c.start), fadeIn: 0 };
  return [a, z];
}

// Warp markers (audio clips). The map lives on the clip in seconds on both sides — source
// `at`, stretched-audio `to` — so splits and trims never touch it, and only the stretch
// builders below rescale it (with the offset they already scale).

/** Whether a warp map (not the plain `stretch` slope) shapes this clip's audio. */
export function warpActive(c: Clip): boolean {
  return c.kind === 'audio' && !c.resample && !!c.warp?.length;
}

/** The stretched-audio second the source second `s` plays at (the mirror of `Clip::warped_to`). */
export function warpedTo(c: Clip, s: number, dur: number): number {
  let prev: [number, number] = [0, 0];
  for (const w of c.warp ?? []) {
    if (s <= w.at) return prev[1] + (s - prev[0]) * (w.to - prev[1]) / (w.at - prev[0]);
    prev = [w.at, w.to];
  }
  const end = dur * (c.stretch ?? 1);
  return prev[1] + (s - prev[0]) * (end - prev[1]) / (dur - prev[0]);
}

/** The source second played at stretched second `t` (the mirror of `Clip::warped_from`). */
export function warpedFrom(c: Clip, t: number, dur: number): number {
  let prev: [number, number] = [0, 0];
  for (const w of c.warp ?? []) {
    if (t <= w.to) return prev[0] + (t - prev[1]) * (w.at - prev[0]) / (w.to - prev[1]);
    prev = [w.at, w.to];
  }
  const end = dur * (c.stretch ?? 1);
  return prev[0] + (t - prev[1]) * (dur - prev[0]) / (end - prev[1]);
}

/** `c` with a marker pinned at source second `at`, landing where the current map puts it
 *  (so pinning never jumps the audio; dragging the pin then re-times around it). Null when
 *  the clip is full or the spot is taken (markers sit `WARP_SPACING` apart). */
export function pinWarp(c: Clip, at: number, dur: number): Clip | null {
  if ((c.warp?.length ?? 0) >= WARP_MAX) return null;
  // the engine's spacing runs from the implicit (0, 0) to the end anchor: a pin inside
  // WARP_SPACING of either end would be rejected by putClips
  if (at < WARP_SPACING || at > dur - WARP_SPACING) return null;
  if (c.warp?.some(w => Math.abs(w.at - at) < WARP_SPACING)) return null;
  const warp = [...(c.warp ?? []), { at, to: warpedTo(c, at, dur) }].sort((a, b) => a.at - b.at);
  return { ...c, warp };
}

/** `c` with marker `i` moved to land at stretched second `to` (its audio moment stays). */
export function moveWarp(c: Clip, i: number, to: number): Clip {
  const warp = (c.warp ?? []).map((w, k) => (k === i ? { ...w, to } : w));
  return { ...c, warp };
}

/** `c` without marker `i`. */
export function removeWarp(c: Clip, i: number): Clip {
  const warp = (c.warp ?? []).filter((_, k) => k !== i);
  return { ...c, warp };
}

/** Markers pinned at every onset position (`seconds` into the source), landing where the
 *  current map puts each; the clip keeps playing as it does until they are dragged. The
 *  existing markers are never touched: an onset too close to one (or to an accepted one)
 *  is skipped, so pinning can never move audio that was already pinned. */
export function markersAtTransients(c: Clip, seconds: readonly number[], dur: number): Clip | null {
  const warp = [...(c.warp ?? [])];
  for (const at of [...seconds].sort((a, b) => a - b)) {
    if (warp.length >= WARP_MAX) break;
    // endpoints too: the engine's spacing reaches from (0, 0) to the end anchor
    if (at < WARP_SPACING || at > dur - WARP_SPACING) continue;
    if (warp.some(w => Math.abs(w.at - at) < WARP_SPACING)) continue;
    warp.push({ at, to: warpedTo(c, at, dur) });
  }
  return { ...c, warp: warp.sort((a, b) => a.at - b.at) };
}

/** The stretch factors a marker map still allows: every segment slope (the markers' and the
 *  two implicit ends) scales with the whole-clip factor, and no segment may leave
 *  `STRETCH_MIN..STRETCH_MAX`. Null when there is no map (the baseline bounds apply). */
export function warpScaleBounds(c: Clip, dur: number): [number, number] | null {
  if (!c.warp?.length || !(dur > 0)) return null;
  let prev: [number, number] = [0, 0];
  const pts: [number, number][] = [...c.warp.map(w => [w.at, w.to] as [number, number]), [dur, dur * (c.stretch ?? 1)]];
  let kLo = 0, kHi = Infinity;
  for (const [at, to] of pts) {
    const slope = (to - prev[1]) / (at - prev[0]);
    kLo = Math.max(kLo, STRETCH_MIN / slope);
    kHi = Math.min(kHi, STRETCH_MAX / slope);
    prev = [at, to];
  }
  return [kLo, kHi];
}

/** The stretched-second bounds a drag may move marker `i` into: its neighbours' spacing and
 *  the ratio limits of both adjacent segments (including the implicit ends), so the map the
 *  drag submits is always one the engine accepts. */
export function warpDragBounds(c: Clip, i: number, dur: number, minSlope = STRETCH_MIN, maxSlope = STRETCH_MAX): [number, number] {
  const ws = c.warp ?? [], s = c.stretch ?? 1;
  const at = ws[i]?.at ?? 0, to0 = ws[i]?.to ?? 0;
  const left: [number, number] = i > 0 ? [ws[i - 1].at, ws[i - 1].to] : [0, 0];
  const right: [number, number] = i + 1 < ws.length ? [ws[i + 1].at, ws[i + 1].to] : [dur, dur * s];
  let lo = left[1] + minSlope * (at - left[0]);
  let hi = left[1] + maxSlope * (at - left[0]);
  lo = Math.max(lo, right[1] - maxSlope * (right[0] - at));
  hi = Math.min(hi, right[1] - minSlope * (right[0] - at));
  lo = Math.max(lo, WARP_SPACING, (i > 0 ? ws[i - 1].to : 0) + WARP_SPACING);
  hi = Math.min(hi, right[1] - WARP_SPACING);
  return [Math.min(lo, to0), Math.max(hi, to0)];
}

/** Snap in song beats. A trimmed clip's stretched-audio origin may lie off the grid. */
export function snapWarpTime(c: Clip, to: number, spb: number, snap: (beat: number) => number): number {
  const origin = c.start - c.offset;
  return (snap(origin + to / spb) - origin) * spb;
}

export function quantizeWarp(c: Clip, pairs: Float32Array, dur: number, bpm: number, unit: number) {
  const spb = 60 / bpm, start = c.offset * spb, end = (c.offset + c.len) * spb;
  const playable = (to: number) => to >= start && to < end;
  const stretch = c.stretch ?? 1;
  const existing = !!c.warp?.length;
  // Measure salience inside the trim: a loud event elsewhere in the source must
  // not hide a quiet phrase. Ignore weak fluctuations within sustained notes.
  const onsets: { at: number; strength: number }[] = [];
  let peak = 0;
  if (!existing) for (let i = 0; i + 1 < pairs.length; i += 2) {
    const at = pairs[i] * dur, strength = pairs[i + 1];
    if (!playable(at * stretch)) continue;
    onsets.push({ at, strength });
    peak = Math.max(peak, strength);
  }
  const cutoff = peak * threshold(0.5);
  const pins = existing ? c : markersAtTransients(c, onsets.filter(o => o.strength > cutoff).map(o => o.at), dur);
  const warp = [...(pins?.warp ?? [])];
  const result = { ...c, warp };
  const closest = new Map<number, { index: number; distance: number }>();
  const grid = (beat: number) => Math.round(beat / unit) * unit;
  warp.forEach(({ to }, index) => {
    if (!playable(to)) return;
    const target = snapWarpTime(c, to, spb, grid);
    if (!playable(target)) return;
    const distance = Math.abs(target - to);
    if (distance < (closest.get(target)?.distance ?? Infinity)) closest.set(target, { index, distance });
  });
  let moved = 0;
  for (const [target, { index, distance }] of [...closest].sort((a, b) => a[1].distance - b[1].distance)) {
    // Automatic detection can also find consonants and string noise. Avoid abrupt
    // changes of speed around those guesses. Hand-picked pins use the full range.
    const [lo, hi] = existing ? warpDragBounds(result, index, dur) : warpDragBounds(result, index, dur,
      Math.max(STRETCH_MIN, stretch * 0.75), Math.min(STRETCH_MAX, stretch / 0.75));
    if (distance < 1e-9 || target < lo || target > hi) continue;
    warp[index] = { ...warp[index], to: target };
    moved++;
  }
  return { clip: result, moved, changed: moved > 0 || (!existing && warp.length > 0) };
}

/** Span to shift a duplicate by: the selection length rounded up to the snap unit. */
export function duplicateSpan(cs: Clip[], unit: number): number {
  const { start: a, end: b } = clipBounds(cs);
  const u = unit || 1;
  return Math.ceil((b - a) / u - 1e-6) * u;
}

export function pasteClips(cb: Clip[], beat: number, track: number | null, nTracks: number, alloc: () => number): Clip[] {
  const { start: a, top: t0 } = clipBounds(cb);
  const dt = track == null ? 0 : track - t0;
  return cb.map(c => ({
    ...c, id: alloc(),
    start: clamp(c.start - a + beat, 0, TOTAL - c.len),
    track: clamp(c.track + dt, 0, nTracks - 1),
  }));
}

/**
 * Resize from an edge. `srcLen` is the length in beats of what the clip shows (the audio, the comp,
 * the pattern; Infinity for automation): an edge stops at its end and at its start, so a pattern
 * clip shows its pattern at most once (#245). A clip that already reaches further (a pattern loop
 * from an older project, a pattern since shortened) keeps what it has, but does not grow.
 * `minL` is the shortest a trim leaves a clip, but a clip that is already shorter keeps its length
 * as its floor: an edge never moves against the drag, so trimming a short clip cannot make it longer.
 */
export function resizeClip(o: Clip, edge: 'l' | 'r', target: number, minL: number, srcLen: number): Clip {
  const n = { ...o };
  const bounded = o.kind === 'audio' || o.kind === 'comp' || o.kind === 'pat';
  if (edge === 'r') {
    let len = Math.max(Math.min(minL, o.len), target - o.start);
    if (bounded) len = Math.min(len, Math.max(srcLen - o.offset, o.len));
    n.len = Math.min(len, TOTAL - o.start);
  } else {
    const lo = bounded ? o.start - Math.max(0, o.offset) : 0;
    const ns = clamp(target, Math.max(0, lo), o.start + o.len - Math.min(minL, o.len));
    n.start = ns; n.offset = o.offset + (ns - o.start); n.len = o.len - (ns - o.start);
  }
  return n;
}

/**
 * Stretch an audio clip from an edge to `target`: the opposite edge stays, and the audio the
 * clip shows is played longer or shorter (offset and length scale with the stretch, so the
 * clip keeps showing the same part of its source). The stretch is kept within
 * STRETCH_MIN..STRETCH_MAX and the clip on the timeline and at least `minL` long.
 */
export function stretchClip(o: Clip, edge: 'l' | 'r', target: number, minL: number, dur: number): Clip {
  const s0 = o.stretch ?? 1, end = o.start + o.len;
  // lengths the stretch limits, the marker segments' and the song allow (a factor scales
  // every marker segment's slope with the clip, so the map bounds the drag too)
  let lo = Math.max(minL, o.len * STRETCH_MIN / s0), hi = Math.min(o.len * STRETCH_MAX / s0, edge === 'r' ? TOTAL - o.start : end);
  const wb = warpScaleBounds(o, dur);
  if (wb) {
    lo = Math.max(lo, o.len * wb[0]);
    hi = Math.min(hi, o.len * wb[1]);
  }
  if (hi < lo) return o;
  const len = clamp(edge === 'r' ? target - o.start : end - target, lo, hi);
  const k = len / o.len, s = s0 * k;
  // a stretch back to (almost) 1 snaps to exactly 1, so the clip plays its file untouched —
  // but the snap divides the markers by s0, and that factor was never bounds-checked: a map
  // with a segment already at the limit would tip out of range (s0 = 1.0000005 with a head
  // segment at ×0.25 snaps the segment to ×0.2499999). Snap only when 1/s0 stays in bounds;
  // else keep the stretched result, which k's clamping already made valid.
  const snapOk = !wb || (1 / s0 >= wb[0] - 1e-9 && 1 / s0 <= wb[1] + 1e-9);
  const exact = Math.abs(s - 1) < 1e-6 && snapOk;
  // the markers' `to` lives on the same stretched axis the offset scales on
  const warp = o.warp?.map(w => ({ at: w.at, to: exact ? w.to / s0 : w.to * k }));
  const n: Clip = { ...o, followTempo: true, len: exact ? o.len / s0 : len, offset: exact ? o.offset / s0 : o.offset * k, warp };
  if (exact) delete n.stretch; else n.stretch = s;
  if (edge === 'l') n.start = end - n.len;
  return n;
}

/** Stretch several clips together by the factor the dragged clip's length changed (`k`). */
export function stretchClips(clips: Clip[], edge: 'l' | 'r', k: number, minL: number, durOf: (c: Clip) => number): Clip[] {
  return clips.map(o => stretchClip(o, edge, edge === 'r' ? o.start + o.len * k : o.start + o.len - o.len * k, minL, durOf(o)));
}

/**
 * Trim several clips together: the edge of each moves by `delta` beats (what the dragged clip's
 * edge moved), each within its own limits (minimum length, its source, the song).
 */
export function resizeClips(clips: Clip[], edge: 'l' | 'r', delta: number, minL: number, srcLenOf: (c: Clip) => number): Clip[] {
  return clips.map(o => resizeClip(o, edge, (edge === 'r' ? o.start + o.len : o.start) + delta, minL, srcLenOf(o)));
}

/**
 * The offsets the Slip tool may give clip `c` (beats into what it shows, `srcLen` beats long:
 * the audio as the clip plays it, the comp, the pattern): from the start of that content to
 * where the clip's end meets its end, so a slip never uncovers silence. Null for a clip with
 * no bounded content to slide (automation). A clip that already reaches past its content
 * keeps the offset it has as a bound (the range may then be one point: nothing to slip).
 */
export function slipRange(c: Clip, srcLen: number): [number, number] | null {
  if (c.kind !== 'audio' && c.kind !== 'comp' && c.kind !== 'pat') return null;
  if (!Number.isFinite(srcLen)) return null;
  return [Math.min(0, c.offset), Math.max(srcLen - c.len, c.offset)];
}

/**
 * Slip: the clip's content moved `d` beats along the timeline (positive = later) inside its
 * fixed bounds. Start and length stay, the offset takes the move, held within `slipRange`.
 * Warp pins and pitch edits are placed on the source, so they travel with the content; the
 * fades belong to the clip's edges and stay.
 */
export function slipClip(o: Clip, d: number, srcLen: number): Clip {
  const r = slipRange(o, srcLen);
  if (!r) return o;
  const offset = clamp(o.offset - d, r[0], r[1]);
  return offset === o.offset ? o : { ...o, offset };
}

/** Slip several clips together by the same `d`, each within its own content. */
export function slipClips(clips: Clip[], d: number, srcLenOf: (c: Clip) => number): Clip[] {
  return clips.map(o => slipClip(o, d, srcLenOf(o)));
}

export function newTrack(id: number, n: number): Track {
  return { id, name: 'Track ' + (n + 1), color: FAMILY.fx, muted: false, solo: false, arm: false, vol: VOL_UNITY, h: DEFAULT_TRACK_HEIGHT, insert: 0 };
}

/**
 * Insert a lane at index `i`. The op set has no track reorder, so the lane contents are
 * shifted down instead: every track from `i` on takes the data of the one above (ids
 * stay put), a new track is appended at the end, and clips on lanes ≥ i move down one.
 * A track-volume automation follows its lane to the slot that now holds it, like in
 * `reorderTrackOps` — otherwise it would keep driving the id of the slot above.
 */
export function insertTrackOps(p: Project, i: number, newId: number, grouped = i > 0 && !!p.tracks[i]?.grouped): Op[] {
  const ts = p.tracks, n = ts.length, ops: Op[] = [];
  // the new lane is a sub-track when it lands inside a group (or the caller asks: "Insert below" a group's track)
  const fresh = { ...newTrack(0, n), grouped: i > 0 && grouped };
  const contents = [...ts.slice(0, i), fresh, ...ts.slice(i)];
  // existing ids keep their slot; the last slot is the new id. Group flags are written out: the store merges a
  // put into the slot, so an absent one would keep the slot's old flag until the engine answers
  const flags = (t: Track) => ({ grouped: !!t.grouped, collapsed: !!t.collapsed });
  for (let j = i; j < n; j++) {
    const src = contents[j];
    ops.push({ op: 'putTrack', track: { ...src, ...flags(src), id: ts[j].id, name: j === i ? 'Track ' + (n + 1) : src.name } });
  }
  ops.push({ op: 'putTrack', track: { ...contents[n], ...flags(contents[n]), id: newId } });
  const moved = p.clips.filter(c => c.track >= i).map(c => ({ ...c, track: c.track + 1 }));
  // putClips validates the track index against the *current* track count, so tracks go first.
  if (moved.length) ops.push({ op: 'putClips', clips: moved });
  // the Session columns follow their lanes the same way
  const slots = (p.stin?.session?.slots ?? []).filter(s => s.clip.track >= i).map(s => ({ ...s, clip: { ...s.clip, track: s.clip.track + 1 } }));
  if (slots.length) ops.push({ op: 'putSessionSlots', slots });
  for (const au of p.automations ?? []) {
    const t = au.target;
    if (t.kind !== 'trackVol') continue;
    const old = p.tracks.findIndex(tr => tr.id === t.id);
    if (old < i) continue;
    // lane `old` now lives one slot down: under ts[old+1].id, the last lane under the new id
    const id = old + 1 < n ? ts[old + 1].id : newId;
    if (id !== t.id) ops.push({ op: 'putAutomation', automation: { ...au, target: { kind: 'trackVol', id } } });
  }
  return relinkConsolidated(p, ops, old => (old < i ? ts[old].id : old + 1 < n ? ts[old + 1].id : newId));
}

/** Ops that toggle mute for the given clips to `val`. */
export function muteOps(cs: Clip[], val: boolean): Op[] {
  const ch = cs.filter(c => c.muted !== val).map(c => ({ ...c, muted: val }));
  return ch.length ? [{ op: 'putClips', clips: ch }] : [];
}

/** The "Fit to" lengths of the sample window, in beats (1, 2 beats; 1, 2, 4, 8 bars). */
export const FIT_BEATS = [1, 2, 4, 8, 16, 32] as const;

/**
 * The whole length nearest to `beats` (the Quick fix "Fit to …"): a quarter or half beat, 1 or 2 beats, or a
 * whole number of bars (4 beats each). Never longer than `maxBeats` (the room left before the song's end, or the
 * longest length there is), whichever kind it is; with less room than a quarter beat, a quarter beat all the same
 * (the caller's fit then says why it cannot be done). Nearest by ratio, so the stretch it takes is the smallest;
 * a tie goes to the longer one (slower reads better than rushed).
 */
export function nearestFit(beats: number, maxBeats = 128): number {
  if (!(beats > 0)) return Math.min(4, Math.max(0.25, maxBeats));
  let best = 0.25, cost = Infinity;
  const tryIt = (c: number) => {
    if (c > maxBeats + 1e-9) return;
    const k = Math.abs(Math.log(c / beats));
    if (k < cost - 1e-9 || (Math.abs(k - cost) <= 1e-9 && c > best)) { best = c; cost = k; }
  };
  for (const c of [0.25, 0.5, 1, 2]) tryIt(c);
  const bars = beats / 4;
  for (const n of [Math.floor(bars), Math.ceil(bars), Math.floor(maxBeats / 4)]) if (n >= 1) tryIt(n * 4);
  return best;
}

/**
 * The audio clip stretched so the part of its audio it plays lasts `beats` (FL's TIME → Beat/Bar #):
 * the stretch scales by `beats / len`, the offset with it (so the same audio plays), the start stays.
 * `dur` is the source's length in seconds (its marker map is in source seconds). Null when that
 * needs a stretch outside `STRETCH_MIN..STRETCH_MAX` or the marker segments' range, or runs past
 * the song's end.
 */
export function fitClip(c: Clip, beats: number, dur: number): Clip | null {
  if (c.kind !== 'audio' || !(beats > 0) || !(c.len > 0)) return null;
  const s = c.stretch ?? 1, k = beats / c.len, ns = s * k;
  if (ns < STRETCH_MIN - 1e-9 || ns > STRETCH_MAX + 1e-9 || c.start + beats > TOTAL_BEATS + 1e-9) return null;
  // a factor outside what the marker segments allow would build a map the engine refuses
  const wb = warpScaleBounds(c, dur);
  if (wb && (k < wb[0] - 1e-9 || k > wb[1] + 1e-9)) return null;
  const r = (x: number) => Math.round(x * 1e9) / 1e9;
  return { ...c, followTempo: true, stretch: r(Math.min(STRETCH_MAX, Math.max(STRETCH_MIN, ns))), offset: r(c.offset * k), len: beats, warp: c.warp?.map(w => ({ at: w.at, to: r(w.to * k) })) };
}

/**
 * What every audio clip of one source shares, as FL's audio clips share their channel: volume,
 * pan, pitch, normalize, reverse, polarity, the stereo swap and the mixer insert. Editing one clip's sound edits them all; the region, the
 * fades, the stretch and pitch-editor notes stay the clip's own ("Make unique" splits a clip off).
 */
export const SHARED_SOUND = ['gain', 'pan', 'pitch', 'norm', 'rev', 'polarity', 'swapStereo', 'insert', 'root'] as const;
type SoundKey = typeof SHARED_SOUND[number];

/** The shared sound of `ref`'s audio clips (from the first one), for a new clip of it; empty when it has none yet. */
export function sharedSound(clips: readonly Clip[], ref: number): Partial<Pick<Clip, SoundKey>> {
  const like = clips.find(c => c.kind === 'audio' && c.ref === ref);
  if (!like) return {};
  const out: Partial<Pick<Clip, SoundKey>> = {};
  for (const k of SHARED_SOUND) if (like[k] !== undefined) (out as Record<string, unknown>)[k] = like[k];
  return out;
}

/**
 * `edited` with `patch`, and every other audio clip of the same source with the shared-sound part
 * of it (one op, one undo step). A comp or a pattern clip only changes itself.
 */
export function putSoundClips(clips: readonly Clip[], edited: Clip, patch: Partial<Clip>): Op {
  const self = { ...edited, ...patch };
  if (edited.kind !== 'audio') return { op: 'putClips', clips: [self] };
  const shared: Partial<Clip> = {};
  for (const k of SHARED_SOUND) if (k in patch) (shared as Record<string, unknown>)[k] = patch[k];
  if (!Object.keys(shared).length) return { op: 'putClips', clips: [self] };
  const others = clips.filter(c => c.id !== edited.id && c.kind === 'audio' && c.ref === edited.ref && SHARED_SOUND.some(k => k in shared && (c[k] ?? null) !== (shared[k] ?? null)));
  return { op: 'putClips', clips: [self, ...others.map(c => ({ ...c, ...shared }))] };
}

/**
 * The slice tool dragged down or up across lanes (FL): every clip on tracks `t0`..`t1` that the
 * beat `b` falls inside is cut there. Returns the clips to put (both halves of each), empty when
 * the line crosses none.
 */
export function sliceAcross(clips: readonly Clip[], b: number, t0: number, t1: number, alloc: () => number): Clip[] {
  const lo = Math.min(t0, t1), hi = Math.max(t0, t1);
  return clips.filter(c => c.track >= lo && c.track <= hi).flatMap(c => sliceClip(c, b, alloc()) ?? []);
}

/**
 * The paint tool's sweep (FL): the cells a drag from the first clip to (`beat`, `track`) passes that
 * are still free. The grid is the first clip's own: cells are `len` wide and start at `first.start`,
 * in both directions and on any lane. `taken` holds the cells already painted ("track:cell").
 */
export function paintCells(first: { start: number; len: number; track: number }, beat: number, track: number, nTracks: number, total: number, taken: ReadonlySet<string>): { track: number; start: number; key: string }[] {
  const tr = Math.max(0, Math.min(nTracks - 1, track));
  const cell = Math.floor((beat - first.start) / first.len + 1e-9), start = first.start + cell * first.len;
  const key = tr + ':' + cell;
  if (start < -1e-9 || start + first.len > total + 1e-9 || taken.has(key)) return [];
  return [{ track: tr, start: Math.max(0, start), key }];
}

/**
 * Track moves keep ids with their slots (`insertTrackOps`, trackGroups `reorderTrackOps`), so a *Consolidate track* record (`Track.consolidated.track`,
 * the id of the track it was rendered from) must follow the source's content to its new slot id, or Unfreeze
 * would point at whatever track now holds the old slot. `idAfter(old)` = the id of the slot the lane at old index
 * `old` lands in. Rewrites the records in `ops`' putTrack, and adds a put for an unmoved track whose source moved.
 */
export function relinkConsolidated(p: Project, ops: Op[], idAfter: (old: number) => Id): Op[] {
  if (!p.tracks.some(t => t.consolidated)) return ops;
  const to = new Map(p.tracks.map((t, k) => [t.id, idAfter(k)]));
  const fix = (t: Track): Track => {
    const c = t.consolidated, id = c && to.get(c.track);
    return c && id != null && id !== c.track ? { ...t, consolidated: { ...c, track: id } } : t;
  };
  const put = new Set<Id>();
  const out = ops.map(o => {
    if (o.op !== 'putTrack') return o;
    put.add(o.track.id);
    return { ...o, track: fix(o.track) };
  });
  const extra: Op[] = [];
  for (const t of p.tracks) {
    if (put.has(t.id)) continue;
    const f = fix(t);
    if (f !== t) extra.push({ op: 'putTrack', track: f });
  }
  // tracks first: putClips checks indices against the current track list, a put of an existing id changes none
  const firstOther = out.findIndex(o => o.op !== 'putTrack');
  if (firstOther < 0) return [...out, ...extra];
  return [...out.slice(0, firstOther), ...extra, ...out.slice(firstOther)];
}


/**
 * Several patterns dropped at once (Browser multi-selection): each on its own track, from the
 * drop's track down, all starting at `start` (clipped to the song). Tracks missing below the last
 * one are added. `lenOf`: a pattern's length in beats.
 */
export function stackPatternClips(refs: readonly number[], track: number, start: number, tracks: number, total: number,
  lenOf: (ref: number) => number, newId: () => number, kind: 'pat' | 'audio' = 'pat'): { clips: Clip[]; newTracks: number } {
  const clips = refs.map((ref, i): Clip => {
    const len = Math.max(1e-3, Math.min(lenOf(ref), total - start));
    return newClip(newId(), track + i, start, len, kind, ref);
  });
  return { clips, newTracks: Math.max(0, track + refs.length - tracks) };
}
