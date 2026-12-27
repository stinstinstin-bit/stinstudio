// Channels, step sequencer and piano roll: pure logic shared by the pattern editor, the
// optimistic store, and the in-browser mock (which must behave like crates/engine/src/ops.rs).
//
// Units: pattern `len` in beats; note `step`/`len` in 16ths ("steps"); `p` MIDI key
// (absent = the channel's root); `v` velocity 0..1 (absent = 1).
import { pluralForm, t, type TranslationKey } from './i18n';
import { freeRound, SNAP_DIVISIONS, SNAP_TRIPLETS } from './snap';
import { migrateSatParams } from './saturator';
import { mod } from './format';
import { ccLanesError, tidyCcLanes } from './ccLanes';
import { keysRange } from './keysKnobs';
import { keysInstrument } from './keysCatalog';
import { HYBRID_MACRO_MAX, KEYS_DEFAULT_INSTRUMENT, KEYS_RELEASE, RATES, SAMPLE_ROOT, SAMPLER, samplerDefault, type ChanFunc, TOTAL_BEATS, type Channel, type Clip, type Id, type LoopMode, type Note, type Op, type Pattern, type Project, type SamplerState, type SigPoint } from '../api/types';

import { addStarterKit } from './factory';
import { SYNTH_CATALOG } from '../api/synthCatalog';
import { HYBRID_CATALOG } from '../api/hybridCatalog';
import { hybridTexture, hybridView, synthError } from './synth';
import { resonatorError } from './resonator';
import { chopOf, partOuts } from './chop';
import { rackError } from './stinRack';
import { noteFxError, stripFuncDefaults } from './noteFx';
import { feelError, feelFor, swingOffset, tidyFeel, withQuantize } from './feel';

/** Beats per bar (4/4). */
export const BAR = 4;
const EPS = 1e-3;

/** Why sampler settings cannot be used, or null (model.rs `SamplerState::check`). */
export function samplerError(s: SamplerState | undefined): string | null {
  if (!s) return null; // absent = the defaults
  const within = (v: number, lo: number, hi: number) => Number.isFinite(v) && v >= lo && v <= hi;
  if (!(within(s.start, 0, 1) && within(s.end, 0, 1) && s.end - s.start >= SAMPLER.minSpan - 1e-6)) return 'sampler start and end are fractions 0..1 of the file, start before end';
  if (!(Number.isInteger(s.semi) && within(s.semi, SAMPLER.semi.min, SAMPLER.semi.max) && within(s.fine, SAMPLER.fine.min, SAMPLER.fine.max))) return 'sampler pitch is -24..24 semitones and -100..100 cents';
  if (!(within(s.delay, SAMPLER.delay.min, SAMPLER.delay.max) && within(s.attack, SAMPLER.attack.min, SAMPLER.attack.max) && within(s.hold, SAMPLER.hold.min, SAMPLER.hold.max)
    && within(s.decay, SAMPLER.decay.min, SAMPLER.decay.max) && within(s.sustain, 0, 1) && within(s.release, SAMPLER.release.min, SAMPLER.release.max)))
    return 'sampler envelope: delay 0..5000 ms, attack 0..2000 ms, hold 0..5000 ms, decay 0..5000 ms, sustain 0..1, release 1..5000 ms';
  if (![s.attackTension, s.decayTension, s.releaseTension].every(k => within(k, -1, 1))) return 'sampler envelope tensions are -1..1';
  if (!(within(s.fadeInMs ?? 0, 0, SAMPLER.fadeMaxMs) && within(s.fadeOutMs ?? 0, 0, SAMPLER.fadeMaxMs))) return 'sampler fades must be 0..5000 ms';
  if (!(Number.isInteger(s.cut) && within(s.cut, 0, SAMPLER.cutGroups)) || (s.cutBy !== undefined && !(Number.isInteger(s.cutBy) && within(s.cutBy, 0, SAMPLER.cutGroups)))) {
    return 'sampler cut and cut by groups are 0 (none) or 1..8';
  }
  // the rest mirrors model.rs `SamplerState::check` (absent = the defaults)
  const ls = s.loopStart ?? 0, le = s.loopEnd ?? 1;
  const int = (v: number | undefined) => v == null || Number.isInteger(v);
  if (!(int(s.loopMode) && within(s.loopMode ?? 0, 0, 2) && within(ls, 0, 1) && within(le, 0, 1) && le - ls >= SAMPLER.minSpan - 1e-6 && within(s.loopXfadeMs ?? 0, 0, SAMPLER.loopXfadeMs)))
    return 'sampler loop: mode 0..2, start before end (fractions 0..1), crossfade 0..1000 ms';
  if (!(int(s.filterType) && within(s.filterType ?? 0, 0, 3) && within(s.cutoff ?? SAMPLER.cutoff.max, SAMPLER.cutoff.min, SAMPLER.cutoff.max) && within(s.res ?? 0, 0, 1)))
    return 'sampler filter: type 0..3, cutoff 20..20000 Hz, resonance 0..1';
  for (const e of [s.filterEnv, s.pitchEnv, s.panEnv]) {
    if (e && !(within(e.attack, SAMPLER.attack.min, SAMPLER.attack.max) && within(e.hold, SAMPLER.hold.min, SAMPLER.hold.max) && within(e.decay, SAMPLER.decay.min, SAMPLER.decay.max)
      && within(e.sustain, 0, 1) && within(e.release, SAMPLER.release.min, SAMPLER.release.max) && within(e.amount, -1, 1)))
      return 'sampler modulation envelope: attack 0..2000 ms, hold and decay 0..5000 ms, sustain 0..1, release 1..5000 ms, amount -1..1';
  }
  for (const l of [s.volLfo, s.filterLfo, s.pitchLfo, s.panLfo]) {
    if (l && !(Number.isInteger(l.shape) && Number.isInteger(l.rate) && within(l.shape, 0, 3) && within(l.rate, 0, RATES.length - 1) && within(l.amount, -1, 1) && within(l.delayMs, SAMPLER.delay.min, SAMPLER.delay.max)))
      return 'sampler LFO: shape 0..3, rate 0..7, amount -1..1, delay 0..5000 ms';
  }
  if (!within(s.length ?? 0, 0, SAMPLER.lengthBeats)) return 'sampler length is 0 (as recorded) .. 128 beats';
  return null;
}
/** Why a channel's functions cannot be used (model.rs `ChanFunc::check`), or null. */
export function chanFuncError(f: ChanFunc | undefined): string | null {
  if (!f) return null;
  const within = (v: number, lo: number, hi: number) => Number.isFinite(v) && v >= lo && v <= hi;
  if (!(Number.isInteger(f.keyLo) && Number.isInteger(f.keyHi) && f.keyLo >= 0 && f.keyLo <= f.keyHi && f.keyHi <= 127)) return 'channel key range: low key 0..127, at most the high key';
  if (!(within(f.glide, 0, SAMPLER.glideMs) && within(f.swing, 0, 1))) return 'channel glide is 0..2000 ms and swing 0..1';
  const a = f.arp, e = f.echo;
  if (!([a.mode, a.rate, a.range].every(Number.isInteger) && within(a.mode, 0, 4) && within(a.rate, 0, RATES.length - 1) && within(a.range, 1, 4) && within(a.gate, 0.05, 1))) return 'arpeggiator: mode 0..4, rate 0..7, range 1..4 octaves, gate 0.05..1';
  if (!(Number.isInteger(e.times) && Number.isInteger(e.rate) && within(e.times, 1, 8) && within(e.rate, 0, RATES.length - 1) && within(e.fade, 0, 1))) return 'echo: 1..8 times, rate 0..7, fade 0..1';
  return noteFxError(f);
}
export const keyOf = (n: Note, c: Channel | undefined) => n.p ?? c?.root ?? SAMPLE_ROOT;
export const velOf = (n: Note) => n.v ?? 1;
/** A note's own pan, -1 (left) .. 1 (right); 0 when it has none. */
export const panOf = (n: Note) => n.pan ?? 0;
/** Number of 16ths in the pattern. */
export const stepsOf = (p: Pattern) => Math.max(1, Math.round(p.len * 4));
/** A channel loop may not expand into more scheduled notes than this (model.rs `MAX_LOOP_NOTES`). */
export const MAX_LOOP_NOTES = 65_536;
/**
 * Lane step sizes a Channel Rack row may use, in steps per beat (model.rs `LANE_RATES`): each
 * divides the beat. 4 (1/16) is the default and never stored.
 */
export const LANE_RATES = [2, 3, 4, 6, 8] as const;
export const DEFAULT_LANE_RATE = 4;
/** A lane step size's name: 1/8, 1/8T, 1/16, 1/16T, 1/32. */
export const laneRateName = (r: number) => ({ 2: '1/8', 3: '1/8T', 6: '1/16T', 8: '1/32' } as Record<number, string>)[r] ?? '1/16';
/** The channel's lane step size in this pattern, in steps per beat (model.rs `Pattern::lane_rate`). */
export const laneRateOf = (p: Pattern, ch: Id): number => { const r = p.channelRates?.[String(ch)]; return r != null && (LANE_RATES as readonly number[]).includes(r) ? r : DEFAULT_LANE_RATE; };
/** One step of the channel's lane, in 16ths (1 for 1/16, 4/3 for 1/8T, 1/2 for 1/32). */
export const laneUnitOf = (p: Pattern, ch: Id) => 4 / laneRateOf(p, ch);
/** Steps of the channel's lane the pattern holds (a bar of 1/16T is 24). */
export const laneStepsOf = (p: Pattern, ch: Id) => Math.max(1, Math.floor(p.len * laneRateOf(p, ch) + 1e-6));
/** A 16th position, 4 decimals: a triplet step stays one float however it was reached (model.rs `set_lane_rate`). */
const r4 = (x: number) => Math.round(x * 1e4) / 1e4;
/** Lane step `k` of a lane `u` 16ths wide, as a 16th position. */
export const laneStepAt = (k: number, u: number) => r4(k * u);
/** A channel's loop length in steps in this pattern (FL 20.1's channel looping), 0 = none. Steps of its own lane. */
export const loopStepsOf = (p: Pattern, ch: Id) => p.channelLoops?.[String(ch)] ?? 0;
/** The channel's loop in 16ths (its loop counts its own lane steps), 0 = none (model.rs `loop_16ths`). */
export const loop16Of = (p: Pattern, ch: Id) => loopStepsOf(p, ch) * laneUnitOf(p, ch);
/** Every looped channel's loop in 16ths (model.rs `loops_16ths`): what playback and recording fold by. */
export function loops16Of(p: Pattern): Record<string, number> {
  const out: Record<string, number> = {};
  for (const k of Object.keys(p.channelLoops ?? {})) { const l = loop16Of(p, Number(k)); if (l > 0) out[k] = l; }
  return out;
}
/** A channel's loop, lane step size and feel as pattern fields, for a copy of its notes elsewhere (split, clone, move). */
export function laneFieldsOf(p: Pattern, from: Id, to: Id = from): Pick<Pattern, 'channelLoops' | 'channelRates' | 'channelLoopModes' | 'stinFeel'> {
  const l = loopStepsOf(p, from), r = laneRateOf(p, from), m = loopModeOf(p, from), feel = feelFor(p.stinFeel, [[from, to]]);
  return { ...(l > 0 ? { channelLoops: { [String(to)]: l } } : {}), ...(r !== DEFAULT_LANE_RATE ? { channelRates: { [String(to)]: r } } : {}), ...(m ? { channelLoopModes: { [String(to)]: m } } : {}), ...(feel ? { stinFeel: feel } : {}) };
}
/** The 16ths a channel's own grid occupies: its loop when looped, else the whole pattern. */
export const channelStepsOf = (p: Pattern, ch: Id) => { const l = loop16Of(p, ch); return l > 0 ? l : stepsOf(p); };
/** The cell step a looped channel plays at absolute 16th `s` (its content repeats to fill the pattern). */
export const cellStep = (p: Pattern, ch: Id, s: number) => { const l = loop16Of(p, ch); return l > 0 ? s % l : s; };
/**
 * Changes the channel's lane step size, keeping its steps: step k stays step k, so its notes
 * stretch by old/new step length (model.rs `Pattern::set_lane_rate`). The loop keeps its step
 * count; the pattern keeps room for the whole loop cell.
 */
export function setLaneRate(p: Pattern, ch: Id, rate: number): Pattern {
  const old = laneRateOf(p, ch);
  if (old === rate || !(LANE_RATES as readonly number[]).includes(rate)) return p;
  const ou = 4 / old, nu = 4 / rate;
  const toNew = (x: number) => { let k = x / ou; if (Math.abs(k - Math.round(k)) < 1e-3) k = Math.round(k); return r4(k * nu); };
  const notes = p.notes.map(n => n.ch === ch ? { ...n, step: toNew(n.step), len: Math.max(1e-3, toNew(n.len)) } : n);
  const rates: Record<string, number> = { ...(p.channelRates ?? {}) };
  if (rate === DEFAULT_LANE_RATE) delete rates[String(ch)]; else rates[String(ch)] = rate;
  const out: Pattern = { ...p, notes, channelRates: Object.keys(rates).length ? rates : undefined };
  const l = loop16Of(out, ch);
  if (l > 0) out.minLen = Math.max(out.minLen ?? BAR, l / 4);
  return out;
}
/** The channel's automatic loop mode in this pattern, or null when its loop (if any) was set by hand. */
export const loopModeOf = (p: Pattern, ch: Id): LoopMode | null => p.channelLoopModes?.[String(ch)] ?? null;
/**
 * The loop an automatic channel loop has now, in the channel's lane steps (model.rs
 * `Pattern::auto_loop`): the next step, beat or bar after its last note, one unit when it has
 * none, never past the pattern.
 */
export function autoLoop(p: Pattern, ch: Id, mode: LoopMode): number {
  let last: number | undefined;
  for (const n of p.notes) if (n.ch === ch) last = Math.max(last ?? 0, n.step);
  return loopEnd(p, ch, mode, last);
}
function loopEnd(p: Pattern, ch: Id, mode: LoopMode, step: number | undefined): number {
  const rate = laneRateOf(p, ch);
  const unit = mode === 'step' ? 1 : mode === 'beat' ? rate : Math.max(1, Math.round(barOf(p) * rate));
  const last = step === undefined ? -1 : Math.max(0, Math.floor(step * rate / 4 + 1e-3));
  const want = last < 0 ? unit : (Math.floor(last / unit) + 1) * unit;
  return Math.min(want, laneStepsOf(p, ch));
}
/** Sets every automatic channel loop from its channel's notes (model.rs `fit_auto_loops`); in place. */
export function fitAutoLoops(p: Pattern): Pattern {
  const modes = p.channelLoopModes; if (!modes) return p;
  const loops: Record<string, number> = { ...(p.channelLoops ?? {}) };
  const last = new Map<Id, number>();
  for (const n of p.notes) last.set(n.ch, Math.max(last.get(n.ch) ?? 0, n.step));
  for (const [k, m] of Object.entries(modes)) loops[k] = loopEnd(p, Number(k), m, last.get(Number(k)));
  p.channelLoops = loops;
  return p;
}
/** Gives the channel an automatic loop (`mode`), or none (null: its loop goes too). */
export function setLoopMode(p: Pattern, ch: Id, mode: LoopMode | null): Pattern {
  const modes: Record<string, LoopMode> = { ...(p.channelLoopModes ?? {}) };
  const loops: Record<string, number> = { ...(p.channelLoops ?? {}) };
  if (mode) modes[String(ch)] = mode; else { delete modes[String(ch)]; delete loops[String(ch)]; }
  const out: Pattern = { ...p, channelLoopModes: Object.keys(modes).length ? modes : undefined, channelLoops: Object.keys(loops).length ? loops : undefined };
  return mode ? fitAutoLoops(out) : out;
}
/** Sets the channel's loop to `loop` steps of its lane (FL 20.1's channel looping), 0 clears it. A set keeps
 * only the notes below the loop (what plays), so nothing is ever hidden; a clear keeps the cell. A loop set
 * by hand ends an automatic one. */
export function setChannelLoop(p: Pattern, ch: Id, loop: number): Pattern {
  if (loopModeOf(p, ch)) { const m = { ...p.channelLoopModes }; delete m[String(ch)]; p = { ...p, channelLoopModes: Object.keys(m).length ? m : undefined }; }
  const loops: Record<string, number> = { ...(p.channelLoops ?? {}) };
  if (loop > 0) loops[String(ch)] = loop; else delete loops[String(ch)];
  const end = loop * laneUnitOf(p, ch) - EPS;
  const notes = loop > 0 ? p.notes.filter(n => !(n.ch === ch && n.step >= end)) : p.notes;
  // the length the pattern had becomes the minimum only when the trim would otherwise
  // shorten it: if the remaining notes still reach that length, minLen stays the user's
  // (deleting the late note that holds it shrinks the pattern again)
  const holds = loop > 0 && contentLen(notes) < p.len;
  return { ...p, notes, channelLoops: Object.keys(loops).length ? loops : undefined, ...(holds ? { minLen: Math.max(p.minLen ?? BAR, p.len) } : {}) };
}
/** The channel's loop materialized: every repeat becomes a real step, the loop goes (FL's
 * "Burn to pattern"). Notes already past the old loop are cleared first (they never played). */
export function burnChannelLoop(p: Pattern, ch: Id): Pattern {
  const l = loop16Of(p, ch);
  if (!(l > 0)) return p;
  const steps = stepsOf(p);
  const cell = p.notes.filter(n => n.ch === ch && n.step < l - EPS);
  const notes = p.notes.filter(n => n.ch !== ch || n.step < l - EPS);
  for (let k = 1; k * l < steps - EPS; k++) for (const n of cell) {
    const s = r4(n.step + k * l);
    if (s < steps - EPS) notes.push({ ...n, step: s, len: Math.min(n.len, steps - s) });
  }
  const loops: Record<string, number> = { ...(p.channelLoops ?? {}) };
  delete loops[String(ch)];
  const modes = { ...(p.channelLoopModes ?? {}) };
  delete modes[String(ch)];
  return { ...p, notes, channelLoops: Object.keys(loops).length ? loops : undefined, channelLoopModes: Object.keys(modes).length ? modes : undefined };
}
/** Channel Rack step grid: extra px between groups of four steps (beats), like FL's. */
export const BEAT_GAP = 5;
/** Left edge (px) of a step in the Channel Rack grid, `cw` px per step; fractional steps interpolate inside their cell. */
export const stepX = (step: number, cw: number) => step * cw + Math.floor(step / 4 + 1e-6) * BEAT_GAP;
/** Where a row ends after `step` 16ths (px): mid-gap on a beat line, else the next cell's left edge. Loop ends and the lane handle sit here. */
export const edgeX = (step: number, cw: number) => (step > 0 && Math.abs(step / 4 - Math.round(step / 4)) < 1e-6 ? stepX(step, cw) - BEAT_GAP / 2 : stepX(step, cw));
/** Width (px) of `steps` steps including the beat gaps between them. */
export const gridW = (steps: number, cw: number) => steps * cw + Math.max(0, Math.ceil(steps / 4) - 1) * BEAT_GAP;
/** The most whole steps (with their beat gaps) that fit into `w` px: `gridW(stepsIn(w, cw), cw) <= w`. */
export function stepsIn(w: number, cw: number): number {
  if (!(w > 0) || !(cw > 0)) return 0;
  const gb = 4 * cw + BEAT_GAP, beats = Math.floor((w + BEAT_GAP) / gb);
  return beats * 4 + Math.max(0, Math.min(3, Math.floor((w - beats * gb) / cw)));
}
/** The step under grid x (px); a point in a beat gap belongs to the step on its left. */
export function stepAt(x: number, cw: number): number {
  const gw = 4 * cw + BEAT_GAP, b = Math.floor(x / gw);
  return b * 4 + Math.min(3, Math.floor((x - b * gw) / cw));
}
/** The 16th position (fractional) under grid x (px); a point in a beat gap is the end of the beat on its left. */
export function posAt(x: number, cw: number): number {
  const gw = 4 * cw + BEAT_GAP, b = Math.floor(x / gw);
  return b * 4 + Math.min(4, Math.max(0, (x - b * gw) / cw));
}
/** The lane step (a cell `u` 16ths wide) under grid x (px). */
export const laneStepAtX = (x: number, cw: number, u: number) => Math.floor(posAt(x, cw) / u + 1e-6);
/** Widest cell (px) at which `steps` steps and their beat gaps fit into `w` px. */
export const fitCw = (w: number, steps: number) => Math.floor((w - (Math.ceil(steps / 4) - 1) * BEAT_GAP) / steps);
/** Beats the notes need: the end of the last one rounded up to a bar, ≥ 1 bar, ≤ the song (model.rs `content_len`). */
export function contentLen(notes: readonly Note[]): number {
  let end = 0;
  for (const n of notes) end = Math.max(end, (n.step + n.len) / 4);
  return Math.min(TOTAL_BEATS, Math.max(1, Math.ceil(end / BAR - 1e-6)) * BAR);
}
/** [`contentLen`] on another bar length (a pattern played on the 7/8 grid rounds to its bars). */
export function contentLenIn(notes: readonly Note[], bar: number): number {
  let end = 0;
  for (const n of notes) end = Math.max(end, (n.step + n.len) / 4);
  return Math.min(TOTAL_BEATS, Math.max(1, Math.ceil(end / bar - 1e-6)) * bar);
}
/** The pattern's `minLen` in whole bars (beats), ≥ 1 bar. */
export const minLenOf = (p: Pick<Pattern, 'minLen'>) => Math.min(TOTAL_BEATS, Math.max(1, Math.ceil((p.minLen ?? BAR) / BAR - 1e-6)) * BAR);
/** [`minLenOf`] on another bar length. */
export const minLenOfIn = (p: Pick<Pattern, 'minLen'>, bar: number) => Math.min(TOTAL_BEATS, Math.max(bar, Math.ceil((p.minLen ?? bar) / bar - 1e-6) * bar));
/** Sets `len` (and normalises `minLen`) like the engine's `Pattern::fit_len`. */
export function fitLen(p: Pattern): Pattern {
  p.minLen = minLenOf(p);
  p.len = Math.max(contentLen(p.notes), p.minLen);
  return p;
}
/** [`fitLen`] on another bar length (the engine's `fit_len_in`). */
export function fitLenIn(p: Pattern, bar: number): Pattern {
  p.minLen = minLenOfIn(p, bar);
  p.len = Math.max(contentLenIn(p.notes, bar), p.minLen);
  return p;
}
/** The bar length in beats a pattern's bars use: its OWN stored grid (`Pattern.bar` — the
 *  signature where it was created, 4/4 otherwise). Kept stable afterwards: moving clips or
 *  editing the song's map never resizes a pattern (model.rs `Pattern::bar`). */
export const barOf = (pt: Pick<Pattern, 'bar'>): number => (pt.bar != null && pt.bar >= 0.25 ? pt.bar : BAR);
/** One bar of a constant `barBeats` grid, as a signature list: what a pattern-local view
 *  (the piano roll, a PAT readout) passes where the song's map would go. */
export const barLenMap = (barBeats: number): SigPoint[] => [{ beat: 0, num: Math.max(1, Math.round(barBeats * 4)), den: 16 }];

export { swingOffset };

// ---------------------------------------------------------------- engine mirror

export class PatternOpError extends Error {}

const bump = (p: Project, id: Id) => { if (id >= p.nextId) p.nextId = id + 1; };

/** Drops the fields the engine's serde omits on write: swing only when non-zero, a note's
 * `v` only when it is not exactly 1, channel loops only when the map is non-empty
 * (`skip_serializing_if`). */
export function stripPatternDefaults(pt: Pattern): void {
  if (!pt.swing) delete pt.swing;
  for (const n of pt.notes) {
    if (n.v === 1) delete n.v;
    if (n.fine === 0) delete n.fine;
  }
  if (pt.channelLoops && !Object.keys(pt.channelLoops).length) delete pt.channelLoops;
  if (pt.channelRates && !Object.keys(pt.channelRates).length) delete pt.channelRates;
  if (pt.channelLoopModes && !Object.keys(pt.channelLoopModes).length) delete pt.channelLoopModes;
  const feel = tidyFeel(pt.stinFeel);
  if (feel) pt.stinFeel = feel; else delete pt.stinFeel;
}

/** Project.migrate: derived pattern lengths, the starter kit when the Channel Rack is empty. */
/**
 * A sampler saved before the volume-envelope switch (engine `migrate_sampler_envelopes`): it had a `gate` mode
 * and always applied attack, decay and sustain, so a gated or shaped one opens with its envelope on.
 */
export function migrateSamplerEnvelope(s: SamplerState & { gate?: boolean }) {
  if (typeof s.env !== 'boolean') s.env = !!s.gate || (s.attack ?? 0) > 0 || (s.sustain ?? 1) < 1;
  delete s.gate;
  const d = samplerDefault();
  for (const k of ['delay', 'hold', 'attackTension', 'decayTension', 'releaseTension'] as const) s[k] ??= d[k];
}

export function migrateProject(p: Project) {
  // whole bars of the pattern's own stored grid (`bar` — the signature where it was
  // created, 4/4 for everything from before the map) — the mirror of the engine's migrate
  for (const pt of p.patterns) fitAutoLoops(fitLenIn(pt, barOf(pt)));
  if (!p.channels?.length) addStarterKit(p);
  // controller lanes as the engine keeps them: playable points, known channels and CCs
  const known = new Set((p.channels ?? []).map(c => c.id));
  for (const pt of p.patterns) tidyCcLanes(pt, ch => known.has(ch));
  for (const c of p.channels ?? []) if (c.kind === 'sample' && c.sampler) migrateSamplerEnvelope(c.sampler);
  // saturator parameters from before the character saturator
  for (const ins of p.inserts) for (const fx of ins.fx) if (fx.type === 'sat' && migrateSatParams(fx.params)) fx.preset = null;
}

/**
 * A pattern's length changed: its clips follow without overlapping another clip or looping the
 * pattern (the engine's `follow_pattern_length`, ops.rs). Grown: whole-pass clips (offset 0, old
 * length) take the new length but stop at the next clip on their track. Shrunk: clips whose window
 * lay within the old pattern are cut back to its new end; clips already past the old end keep theirs.
 */
export function followPatternLength(p: Project, id: Id, oldLen: number, len: number) {
  const EPS = 1e-6;
  // Only a growing pattern needs neighbours. Build a lane once even if it has hundreds
  // of instances, preserving the project's paint order and ignoring simultaneous starts.
  let starts: Map<number, number[]> | undefined;
  const nextStart = (c: Clip) => {
    if (!starts) {
      starts = new Map();
      for (const o of p.clips) {
        const lane = starts.get(o.track);
        if (lane) lane.push(o.start);
        else starts.set(o.track, [o.start]);
      }
      for (const lane of starts.values()) lane.sort((a, b) => a - b);
    }
    const lane = starts.get(c.track)!;
    let lo = 0, hi = lane.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (lane[mid] <= c.start + EPS) lo = mid + 1;
      else hi = mid;
    }
    return lane[lo] ?? Infinity;
  };
  for (const c of p.clips) {
    if (c.kind !== 'pat' || c.ref !== id) continue;
    let to: number;
    if (len > oldLen) {
      if (Math.abs(c.offset) >= 1e-9 || Math.abs(c.len - oldLen) >= EPS) continue;
      to = Math.max(c.len, Math.min(len, nextStart(c) - c.start));
    } else {
      const end = c.offset + c.len;
      if (end > oldLen + EPS || end <= len + EPS || c.offset >= len - EPS) continue;
      to = len - c.offset;
    }
    c.len = Math.max(1 / 16, Math.min(to, TOTAL_BEATS - c.start));
  }
}

/** The engine's `check_channel_loops`: each entry names a channel, sits
 * inside the pattern, and the repeats of all entries together stay bounded. */
export function checkChannelLoops(p: Project, pt: Pattern): void {
  const fail = (m: string) => { throw new PatternOpError(m); };
  if (!pt.channelRates && !pt.channelLoopModes && !pt.channelLoops && pt.notes.length <= MAX_LOOP_NOTES) return;
  const known = new Set(p.channels?.map(c => c.id));
  let extra = 0;
  for (const [k, r] of Object.entries(pt.channelRates ?? {})) {
    const ch = Number(k);
    if (!known.has(ch)) fail(`no channel with id ${ch}`);
    if (!(LANE_RATES as readonly number[]).includes(r) || r === DEFAULT_LANE_RATE)
      fail(`pattern ${pt.id}: a lane step size is one of 2, 3, 6, 8 steps per beat (1/8, 1/8 triplet, 1/16 triplet, 1/32; 1/16 is the default, left out)`);
  }
  for (const k of Object.keys(pt.channelLoopModes ?? {})) if (!known.has(Number(k))) fail(`no channel with id ${k}`);
  const counts = new Map<Id, number>();
  if (pt.channelLoops) for (const n of pt.notes) counts.set(n.ch, (counts.get(n.ch) ?? 0) + 1);
  for (const [k, l] of Object.entries(pt.channelLoops ?? {})) {
    const ch = Number(k);
    if (!known.has(ch)) fail(`no channel with id ${ch}`);
    const steps = laneStepsOf(pt, ch);
    if (!(l >= 1 && l <= steps && Number.isInteger(l))) fail(`pattern ${pt.id}: a channel loop must be 1..=${steps} steps`);
    const cell = counts.get(ch) ?? 0;
    // repeats over the whole pattern, as playback counts them (engine/graph.rs): a bar that
    // ends between lane steps (7/8 in 1/8 triplets) still plays the part step
    const reps = Math.max(0, Math.ceil(pt.len * laneRateOf(pt, ch) / l - 1e-9) - 1);
    extra += reps * cell;
  }
  if (pt.notes.length + extra > MAX_LOOP_NOTES) fail(`pattern ${pt.id}: the channel loops may not repeat into more than ${MAX_LOOP_NOTES} notes`);
}

/** What a pattern-length change did to the clips that show it (`followChanges`). */
export interface FollowReport {
  /** The pattern, its new length in beats. */
  pattern: Id; len: number;
  /** Clips that took the new length. */
  followed: Id[];
  /** Clips that grew, but stopped at the next clip on their track (they show part of the pattern). */
  stopped: Id[];
}

/**
 * Compares the pattern clips' lengths before an edit (`before`: clip id → length, of the patterns in
 * `lens`: pattern id → length before) with `p` after it. One report per pattern whose clips changed.
 */
export function followChanges(lens: ReadonlyMap<Id, number>, before: ReadonlyMap<Id, number>, p: Project): FollowReport[] {
  const out: FollowReport[] = [];
  for (const [pid, was] of lens) {
    const pt = p.patterns.find(x => x.id === pid);
    if (!pt || Math.abs(pt.len - was) < 1e-9) continue;
    const r: FollowReport = { pattern: pid, len: pt.len, followed: [], stopped: [] };
    for (const c of p.clips) {
      if (c.kind !== 'pat' || c.ref !== pid) continue;
      const b = before.get(c.id);
      if (b == null || Math.abs(b - c.len) < 1e-9) continue;
      const full = Math.min(pt.len - c.offset, TOTAL_BEATS - c.start);
      (c.len > b && c.len < full - 1e-6 ? r.stopped : r.followed).push(c.id);
    }
    if (r.followed.length || r.stopped.length) out.push(r);
  }
  return out;
}

/** Note fields are scalar. Detach lane settings too, since fitting and edits mutate them. */
export function copyPattern(pt: Pattern, notes = pt.notes.map(n => ({ ...n }))): Pattern {
  const copy = { ...pt, notes };
  if (pt.channelLoops) copy.channelLoops = { ...pt.channelLoops };
  if (pt.channelRates) copy.channelRates = { ...pt.channelRates };
  if (pt.channelLoopModes) copy.channelLoopModes = { ...pt.channelLoopModes };
  if (pt.cc) copy.cc = pt.cc.map(l => ({ ...l, points: l.points.map(q => ({ ...q })) }));
  if (pt.stinFeel) copy.stinFeel = tidyFeel(pt.stinFeel);
  return copy;
}

/** A removed channel's quantize goes with it. */
function dropQuantize(pt: Pattern, chans: Iterable<Id>): void {
  if (!pt.stinFeel?.quantize) return;
  const feel = withQuantize(pt.stinFeel, chans, null);
  if (feel) pt.stinFeel = feel; else delete pt.stinFeel;
}

/** Apply in place. The optimistic store leaves rejection to the engine. */
export function applyPatternOp(p: Project, op: Op, strict: boolean): boolean {
  const fail = (m: string) => { if (strict) throw new PatternOpError(m); };
  switch (op.op) {
    case 'putPattern': {
      const pt = copyPattern(op.pattern);
      if (strict) {
        if (!((pt.swing ?? 0) >= 0 && (pt.swing ?? 0) <= 1)) fail('swing must be 0..1');
        for (const n of pt.notes) {
          if (!(n.step >= 0 && n.len > 0 && isFinite(n.step) && isFinite(n.len))) fail(`pattern ${pt.id}: a note has an invalid step/len`);
          if ((n.step + n.len) > TOTAL_BEATS * 4) fail(`pattern ${pt.id}: notes must end within ${TOTAL_BEATS} beats`);
          if (n.v != null && !(n.v >= 0 && n.v <= 1)) fail('note velocity `v` must be 0..1');
          if (n.pan != null && !(n.pan >= -1 && n.pan <= 1)) fail('note pan `pan` must be -1..1');
          if (n.fine != null && !(n.fine >= -1200 && n.fine <= 1200)) fail('note fine pitch `fine` must be -1200..1200 cents');
          if (n.p != null && !(n.p >= 0 && n.p <= 127)) fail('note key `p` must be 0..127');
          if (n.trig != null && typeof n.trig !== 'boolean') fail('note `trig` must be a boolean');
          if (!n.ch) fail('every note needs `ch`');
        }
        const known = new Set(p.channels?.map(c => c.id));
        const bad = pt.notes.find(n => !known.has(n.ch));
        if (bad) fail(`no channel with id ${bad.ch}`);
        const e = ccLanesError(pt, ch => known.has(ch)) ?? feelError(p, pt.stinFeel);
        if (e) fail(e);
      }
      // controller lanes sorted, clamped and merged as the engine keeps them (ops.rs `tidy_cc`)
      tidyCcLanes(pt);
      stripPatternDefaults(pt);
      // the engine fits on the pattern's own bar (model.rs `fit_len`): a 7/8 pattern is 3.5 beats
      fitAutoLoops(fitLenIn(pt, barOf(pt)));
      if (strict) checkChannelLoops(p, pt);
      bump(p, pt.id);
      const i = p.patterns.findIndex(x => x.id === pt.id);
      if (i >= 0) {
        const old = p.patterns[i].len;
        p.patterns[i] = pt;
        if (Math.abs(old - pt.len) > 1e-9) followPatternLength(p, pt.id, old, pt.len);
      } else p.patterns.push(pt);
      return true;
    }
    case 'putChannel': {
      const c = structuredClone(op.channel);
      if (!(c.vol >= 0 && c.vol <= 1)) fail('channel vol is a fader position 0..1');
      if (!(c.pan >= -1 && c.pan <= 1)) fail('channel pan must be -1..1');
      if (c.root > 127) fail('channel root must be 0..127');
      if (c.group != null && (!c.group.trim() || [...c.group].length > 40)) fail('channel group: 1..40 characters (absent = unsorted)');
      if (c.midiOut != null) {
        if (!c.midiOut.device.trim() || [...c.midiOut.device].length > 60) fail('channel midi out: the device name is 1..60 characters');
        if (c.midiOut.chan > 15) fail('channel midi out: the MIDI channel number is 0..15');
      }
      if (c.harmonyOf != null && !p.patterns.some(x => x.id === c.harmonyOf)) fail(`no pattern with id ${c.harmonyOf}`);
      { const e = chanFuncError(c.func); if (e) fail(e); }
      stripFuncDefaults(c.func);
      if (c.kind === 'sample') {
        if (!p.sources.some(s => s.id === c.source)) fail(`no source with id ${c.source}`);
        const e = samplerError(c.sampler); if (e) fail(e);
      }
      if (c.kind === 'synth') { const e = synthError(SYNTH_CATALOG, c.synth ?? { preset: null, params: {} }, HYBRID_CATALOG.hybridDests); if (e) fail(e); }
      if (c.kind === 'hybrid') {
        // the synth's parameters plus the Hybrid's own; the layer plays one of StinStudio Instruments',
        // a built-in texture (`tex:` + id) or a source of the project (ops.rs PutChannel)
        const e = synthError(hybridView(SYNTH_CATALOG, HYBRID_CATALOG), c.hybrid ?? { preset: null, params: {} }); if (e) fail(e);
        const inst = c.hybrid?.instrument ?? 'grand-piano';
        if (!keysInstrument(inst) && !hybridTexture(HYBRID_CATALOG, inst)) fail(`Hybrid has no instrument or texture \`${inst}\``);
        const smp = c.hybrid?.sample;
        if (smp != null && !p.sources.some(s => s.id === smp)) fail(`no source with id ${smp}`);
        const macros = c.hybrid?.macros ?? [];
        if (!Array.isArray(macros) || macros.length > 4 || macros.some(m => typeof m !== 'string' || [...m].length > HYBRID_MACRO_MAX)) fail('Hybrid macro names: at most 4, each at most 24 characters');
      }
      if (c.kind === 'keys') {
        const r = c.keys?.release;
        if (r != null && !(r >= KEYS_RELEASE.min && r <= KEYS_RELEASE.max)) fail(`keys release must be ${KEYS_RELEASE.min}..${KEYS_RELEASE.max} ms`);
        if (!(c.keys.dynamics >= 0 && c.keys.dynamics <= 100)) fail('keys dynamics must be 0..100 %');
        for (const [name, k, unit] of [['attack', 'attack', 'ms'], ['tone', 'tone', ''], ['width', 'width', '%'], ['tune', 'tune', 'cents'], ['noise', 'noise', '%']] as const) {
          const v = c.keys[k], r = keysRange(k);
          if (v != null && !(v >= r.min && v <= r.max)) fail(`keys ${name} must be ${r.min}..${r.max} ${unit}`.trimEnd());
        }
        const inst = keysInstrument(c.keys.instrument ?? KEYS_DEFAULT_INSTRUMENT);
        if (!inst) fail(`StinStudio Instruments has no instrument \`${c.keys.instrument}\``);
        else if (c.keys.articulation != null && !inst.articulations.some(a => a.key === c.keys.articulation)) fail(`${inst.id} has no articulation on key ${c.keys.articulation}`);
      }
      if (c.kind === 'resonator') {
        const e = resonatorError(c.resonator);
        if (e) fail(e);
      }
      if (c.kind === 'plugin') {
        if (c.plugin?.format !== 'vst3' && c.plugin?.format !== 'clap') fail(`${c.plugin?.format === 'lv2' ? 'LV2' : 'these'} instruments are not supported (VST3 and CLAP only)`);
        if (!c.plugin.cid?.trim() || !c.plugin.path?.trim()) fail("a plugin instrument needs the plugin's path and class id");
      }
      if (c.kind === 'stinRack') { const e = rackError(p, c.id, c.rack); if (e) fail(e); }
      if (c.insert != null && !p.inserts.some(m => m.id === c.insert)) fail(`no insert with id ${c.insert}`);
      // Grove's Audio in listens to another mixer insert (ops.rs PutChannel); nothing else does
      if ((c.kind === 'synth' && c.synth?.vertex?.input != null) || (c.kind === 'sample' && c.chop?.input != null)) fail("only Grove's Audio in listens to an insert");
      const gin = c.kind === 'synth' ? c.synth?.grove?.input : undefined;
      if (gin != null) {
        if (!p.inserts.some(m => m.id === gin)) fail(`no insert with id ${gin}`);
        if (gin === 0 || c.insert === gin) fail("Grove's Audio in listens to another mixer insert: not the master, not its own");
      }
      // a Chop part's own output names a mixer insert (ops.rs PutChannel)
      for (const id of partOuts(chopOf(c))) if (!p.inserts.some(m => m.id === id)) fail(`no insert with id ${id}`);
      const chans = p.channels ?? (p.channels = []);
      bump(p, c.id);
      const i = chans.findIndex(x => x.id === c.id);
      if (i >= 0) {
        chans[i] = c;
        if (op.index != null) { const [x] = chans.splice(i, 1); chans.splice(Math.min(op.index, chans.length), 0, x); }
      } else chans.splice(Math.min(op.index ?? chans.length, chans.length), 0, c);
      return true;
    }
    case 'removeChannel': {
      const chans = p.channels ?? [];
      if (!chans.some(c => c.id === op.id)) { fail(`no channel with id ${op.id}`); return true; }
      p.channels = chans.filter(c => c.id !== op.id);
      for (const pt of p.patterns) {
        pt.notes = pt.notes.filter(n => n.ch !== op.id);
        if (pt.cc) { pt.cc = pt.cc.filter(l => l.ch !== op.id); if (!pt.cc.length) delete pt.cc; }
        if (pt.channelLoops) { delete pt.channelLoops[op.id]; if (!Object.keys(pt.channelLoops).length) delete pt.channelLoops; }
        if (pt.channelRates) { delete pt.channelRates[op.id]; if (!Object.keys(pt.channelRates).length) delete pt.channelRates; }
        if (pt.channelLoopModes) { delete pt.channelLoopModes[op.id]; if (!Object.keys(pt.channelLoopModes).length) delete pt.channelLoopModes; }
        dropQuantize(pt, [op.id]);
      }
      return true;
    }
    case 'removeSource': {
      // a Pulse lane playing it loses its sample layer (ops.rs)
      if ((p.channels ?? []).some(c => c.kind === 'synth' && Object.values(c.synth.pulse?.samples ?? {}).includes(op.id))) {
        p.channels = (p.channels ?? []).map(c => {
          if (c.kind !== 'synth' || !c.synth.pulse?.samples || !Object.values(c.synth.pulse.samples).includes(op.id)) return c;
          const samples = Object.fromEntries(Object.entries(c.synth.pulse.samples).filter(([, s]) => s !== op.id));
          const { samples: _was, ...rest } = c.synth.pulse;
          return { ...c, synth: { ...c.synth, pulse: Object.keys(samples).length ? { ...rest, samples } : rest } };
        });
      }
      // a Hybrid playing it goes back to its instrument or texture (ops.rs)
      if ((p.channels ?? []).some(c => c.kind === 'hybrid' && c.hybrid.sample === op.id)) {
        p.channels = (p.channels ?? []).map(c => {
          if (c.kind !== 'hybrid' || c.hybrid.sample !== op.id) return c;
          const { sample: _gone, ...hybrid } = c.hybrid;
          return { ...c, hybrid };
        });
      }
      // sampler channels playing it go, with their notes (the caller removes the source)
      const gone = new Set((p.channels ?? []).filter(c => c.kind === 'sample' && c.source === op.id).map(c => c.id));
      if (gone.size) {
        p.channels = (p.channels ?? []).filter(c => !gone.has(c.id));
        for (const pt of p.patterns) {
          pt.notes = pt.notes.filter(n => !gone.has(n.ch));
          if (pt.cc) { pt.cc = pt.cc.filter(l => !gone.has(l.ch)); if (!pt.cc.length) delete pt.cc; }
          // their loops and lane step sizes too: a later write would name a missing channel (ops.rs)
          for (const k of ['channelLoops', 'channelRates', 'channelLoopModes'] as const) {
            const m = pt[k]; if (!m) continue;
            for (const id of gone) delete m[String(id)];
            if (!Object.keys(m).length) delete pt[k];
          }
          dropQuantize(pt, gone);
        }
      }
      return false;
    }
  }
  return false;
}

// ---------------------------------------------------------------- step sequencer

/**
 * A note of channel `ch` starting in cell [s, s+u): on the step, or off the grid inside it (a
 * triplet). `s` is the cell's start in 16ths, `u` its width (a lane step, 1 for 1/16).
 */
const onStep = (n: Note, ch: Id, s: number, u = 1) => n.ch === ch && n.step >= s - EPS && n.step < s + u - EPS;
export const isStepOn = (notes: readonly Note[], ch: Id, s: number, u = 1) => notes.some(n => onStep(n, ch, s, u));

/** Notes with the step at 16th `s` (a cell `u` 16ths wide) of channel `ch` set on (a trigger at the root, the cell long) or off (every note starting in its cell). */
export function setStep(notes: readonly Note[], ch: Id, s: number, on: boolean, u = 1): Note[] {
  const has = isStepOn(notes, ch, s, u);
  if (on === has) return notes as Note[];
  return on ? [...notes, { ch, step: r4(s), len: r4(u), trig: true }] : notes.filter(n => !onStep(n, ch, s, u));
}

/** Every grid cell the pointer passes going from (r0, s0) to (r1, s1), both ends included, in order. */
export function cellsBetween(r0: number, s0: number, r1: number, s1: number): [number, number][] {
  const n = Math.max(Math.abs(r1 - r0), Math.abs(s1 - s0));
  const out: [number, number][] = [];
  for (let k = 0; k <= n; k++) {
    const t = n ? k / n : 0;
    const c: [number, number] = [Math.round(r0 + (r1 - r0) * t), Math.round(s0 + (s1 - s0) * t)];
    const last = out[out.length - 1];
    if (!last || last[0] !== c[0] || last[1] !== c[1]) out.push(c);
  }
  return out;
}

/** "Fill each N steps": the channel's steps (each `u` 16ths) become 0, N, 2N … up to `steps` 16ths (its other notes go). */
export function fillEvery(notes: readonly Note[], ch: Id, steps: number, n: number, u = 1): Note[] {
  const keep = notes.filter(x => x.ch !== ch);
  for (let k = 0; k * u < steps - EPS; k += n) keep.push({ ch, step: r4(k * u), len: r4(u), trig: true });
  return keep;
}

/** Shift the channel's notes by `d` steps of `u` 16ths, wrapping around `steps` 16ths (its cell or the pattern). */
export function rotate(notes: readonly Note[], ch: Id, steps: number, d: number, u = 1): Note[] {
  // snapped back onto the lane's grid: a triplet step stays the float it was written as
  const snap = (x: number) => { const k = x / u; return r4(Math.abs(k - Math.round(k)) < 1e-3 ? Math.round(k) * u : x); };
  return notes.map(n => n.ch === ch ? { ...n, step: snap((((n.step + d * u) % steps) + steps) % steps) } : n);
}

/** Rotate each selected note start inside its own measure, keeping its length and expression. */
export function rotateRollNotes(notes: readonly Note[], indices: readonly number[], barSteps: number, delta: number): Note[] {
  const result = notes.slice();
  for (const i of indices) {
    const n = notes[i], start = Math.floor(n.step / barSteps) * barSteps;
    result[i] = { ...n, step: start + mod(n.step - start + delta, barSteps) };
  }
  return result;
}

export const clearChannel = (notes: readonly Note[], ch: Id) => notes.filter(n => n.ch !== ch);

/** Copies of `from`'s notes for channel `to`. */
export const cloneNotes = (notes: readonly Note[], from: Id, to: Id): Note[] => [...notes, ...notes.filter(n => n.ch === from).map(n => ({ ...n, ch: to }))];

/** A channel's notes without their channel: what the Channel Rack's clipboard holds (Ctrl+C / X). */
export type ChannelClip = Omit<Note, 'ch'>[];
export const copyChannelNotes = (notes: readonly Note[], ch: Id): ChannelClip =>
  notes.filter(n => n.ch === ch).map(({ ch: _ch, ...n }) => ({ ...n })).sort((a, b) => a.step - b.step);
/**
 * Ctrl+V in the Channel Rack: the channel's notes in this pattern become the clipboard's (its
 * other notes go, every other channel keeps its own). The pattern's length follows the notes.
 * Notes that would end past the song are dropped.
 */
export function pasteChannelNotes(notes: readonly Note[], ch: Id, clip: ChannelClip): Note[] {
  return [...notes.filter(n => n.ch !== ch), ...clip.filter(n => n.step + n.len <= TOTAL_BEATS * 4 + EPS).map(n => ({ ...n, ch }))];
}

/**
 * A row with held notes or chords needs the mini piano roll. Triggers off the 16th grid (a
 * triplet written in the Piano roll) stay steps, drawn at their place inside the cell.
 * Legacy rows (no `trig` flag) keep their previous layout: off the grid, they are a roll.
 */
export function isRollRow(notes: readonly Note[], c: Channel, u = 1): boolean {
  const seen = new Set<number>();
  for (const n of notes) {
    if (n.ch !== c.id) continue;
    const isStep = n.trig ?? Math.abs(n.len - u) <= EPS;
    const k = n.step / u, onGrid = Math.abs(k - Math.round(k)) <= EPS;
    const at = Math.round(n.step * 1000);
    if (!isStep || (!onGrid && n.trig !== true) || seen.has(at)) return true;
    seen.add(at);
  }
  return false;
}

/**
 * How wide each of a step row's triggers is drawn, in steps: its whole cell, or less when the
 * row's next trigger comes sooner (a 16th triplet puts two in one cell).
 */
export function stepSpans(notes: readonly Note[], u = 1): number[] {
  // Keep the original order for painting. Advance once across simultaneous starts.
  const order = notes.map((_, i) => i).sort((a, b) => notes[a].step - notes[b].step);
  const spans = new Array<number>(notes.length);
  let next = 0;
  for (const i of order) {
    const start = notes[i].step;
    while (next < order.length && notes[order[next]].step <= start + EPS) next++;
    spans[i] = next < order.length ? Math.min(u, notes[order[next]].step - start) : u;
  }
  return spans;
}

/** Set the key of the channel's notes that start in cell [s, s+u) (`root` = no key of its own). */
export function setKeyAt(notes: readonly Note[], c: Channel, s: number, key: number, u = 1): Note[] {
  const k = Math.round(Math.min(127, Math.max(0, key)));
  return notes.map(n => {
    if (n.ch !== c.id || n.step < s - EPS || n.step >= s + u - EPS) return n;
    const { p: _p, ...rest } = n;
    return k === c.root ? rest : { ...rest, p: k };
  });
}

/** Set the velocity of the channel's notes that start in cell [s, s+u). */
export function setVelAt(notes: readonly Note[], ch: Id, s: number, v: number, u = 1): Note[] {
  const vv = Math.round(Math.min(1, Math.max(0, v)) * 100) / 100;
  return notes.map(n => n.ch === ch && n.step >= s - EPS && n.step < s + u - EPS ? { ...n, v: vv } : n);
}

/** The latest a step may be shifted inside its cell (FL's graph editor Shift), in steps. */
export const MAX_SHIFT = 0.9;
/** How far into its cell (`u` 16ths wide) a note starts (0 = on the grid), in steps of the cell. */
export const shiftOf = (n: Note, u = 1) => Math.max(0, n.step / u - Math.floor(n.step / u + EPS));

/** Set the pan (−1 left … 1 right) of the channel's notes that start in cell [s, s+u); centre clears it. */
export function setPanAt(notes: readonly Note[], ch: Id, s: number, pan: number, u = 1): Note[] {
  const p = Math.round(Math.min(1, Math.max(-1, pan)) * 100) / 100;
  return notes.map(n => {
    if (n.ch !== ch || n.step < s - EPS || n.step >= s + u - EPS) return n;
    const { pan: _p, ...rest } = n;
    return Math.abs(p) < 0.03 ? rest : { ...rest, pan: p };
  });
}

/** Shift the channel's notes in cell [s, s+u) to start `shift` cells (0 … MAX_SHIFT) after the cell's start. */
export function setShiftAt(notes: readonly Note[], ch: Id, s: number, shift: number, u = 1): Note[] {
  const d = Math.round(Math.min(MAX_SHIFT, Math.max(0, shift)) * 100) / 100 * u;
  // an old step without the trigger flag becomes an explicit trigger: off the grid, a plain note
  // would turn the row into a Piano roll row (`isRollRow`)
  // the note keeps its end (a step's end is its cell's end), so shifting the last step does not
  // make the pattern a bar longer; a note that ended earlier stays inside its cell
  return notes.map(n => {
    if (n.ch !== ch || n.step < s - EPS || n.step >= s + u - EPS) return n;
    const start = r4(s + d), end = n.step + n.len;
    // rounded down, so a shifted note never ends past where it ended (a 1/16T cell's end is not a
    // whole thousandth: rounding up would push the last one past the bar and grow the pattern)
    const len = Math.floor(Math.max(end - start, Math.min(n.len, s + u - start)) * 1000 + 1e-6) / 1000;
    return { ...n, step: start, len, ...(d > 0 && n.trig == null ? { trig: true } : {}) };
  });
}

// ---------------------------------------------------------------- piano roll

/**
 * Piano-roll snap choices, in steps (16ths), named as fractions of a whole note. The triplet
 * grids split a straight value in three where it splits in two: 1/6 = a quarter-note triplet
 * (three in the time of two quarters), 1/12 = eighth triplet, 1/24 = 16th triplet, 1/48 = 32nd.
 */
const inSteps = ([label, beats]: [string, number]): [string, number] => [label === 'bar' ? '1/1' : label, beats * 4];
export const ROLL_SNAPS = SNAP_DIVISIONS.map(inSteps);
export const ROLL_SNAPS_TRIPLET = SNAP_TRIPLETS.map(inSteps);
/** The grid's name ('1/16', '1/12'), or undefined when `steps` is not one of the snap choices. */
export const rollSnapName = (steps: number) => [...ROLL_SNAPS, ...ROLL_SNAPS_TRIPLET].find(x => Math.abs(x[1] - steps) < 1e-4)?.[0];
/** The "auto" grid, in steps: the finest of 1/64 … 1/1 whose cell is at least 24 px wide at `pps` px a step. */
export const autoRollSnap = (pps: number) => [0.25, 0.5, 1, 2, 4, 8, 16].find(u => u * pps >= 24) ?? 16;
/** Round (or floor) `x` steps to the grid; `unit` 0 = free (1/128 resolution). */
export function snapStep(x: number, unit: number, floor = false): number {
  if (!unit) return freeRound(x / 4) * 4; // steps are quarter beats
  // rounded to 1e-6: a triplet grid (2/3 step) would otherwise leave float noise in the step
  return Math.round((floor ? Math.floor(x / unit + 1e-6) : Math.round(x / unit)) * unit * 1e6) / 1e6;
}

/**
 * Moves notes `idx` by `dStep` steps and `dKey` semitones from their `orig` positions. The move
 * itself is snapped, in whole grid units (FL): a note off the grid keeps its offset, so a drag
 * straight up or down never shifts its timing. Clamped at 0; keys stay within 0..127.
 */
export function moveNotes(orig: readonly Note[], idx: readonly number[], dStep: number, dKey: number, unit: number, chan: Channel | undefined): Note[] {
  let first = Infinity, low = 127, high = 0;
  for (const i of idx) {
    const n = orig[i], key = keyOf(n, chan);
    first = Math.min(first, n.step);
    low = Math.min(low, key);
    high = Math.max(high, key);
  }
  const d = Math.max(snapStep(dStep, unit), -first);
  const dk = Math.max(-low, Math.min(127 - high, dKey));
  const out = orig.slice();
  for (const i of idx) { const n = orig[i]; out[i] = { ...n, step: n.step + d, p: keyOf(n, chan) + dk }; }
  return out;
}

/** Resizes notes `idx` by `dLen` steps (end snapped to the grid); never shorter than one grid unit (1/64 free). */
export function resizeNotes(orig: readonly Note[], idx: readonly number[], dLen: number, unit: number): Note[] {
  const out = orig.slice();
  const min = unit || 0.25;
  for (const i of idx) {
    const n = orig[i];
    const end = snapStep(n.step + (n.trig ? 0 : n.len) + dLen, unit);
    out[i] = { ...n, len: Math.max(min, end - n.step), trig: false };
  }
  return out;
}

/**
 * Ctrl+B: copies of the selection right after it. The first copy starts exactly where the last selected note ends.
 * Returns the notes and the indices of the copies (the new selection).
 */
export function duplicateRight(notes: readonly Note[], idx: readonly number[]): { notes: Note[]; idx: number[] } {
  if (!idx.length) return { notes: notes as Note[], idx: [] };
  const sel = idx.map(i => notes[i]);
  const a = Math.min(...sel.map(n => n.step)), b = Math.max(...sel.map(n => n.step + n.len));
  const span = b - a;
  const copies = sel.map(n => ({ ...n, step: n.step + span }));
  return { notes: [...notes, ...copies], idx: copies.map((_, k) => notes.length + k) };
}

/** Transpose notes `idx` by `semis` (blocked at 0..127 as a group). */
export function transpose(notes: readonly Note[], idx: readonly number[], semis: number, chan: Channel | undefined): Note[] {
  if (!idx.length) return notes as Note[];
  return moveNotes(notes, idx, 0, semis, 1, chan);
}

/** Width of a note in the Piano Roll, including a grab area for a zero-length trigger. */
export const noteWidth = (n: Note, pps: number) => n.trig ? 7 : Math.max(3, n.len * pps - 1);

export const noteContains = (n: Note, step: number, pps?: number) =>
  step >= n.step - EPS && step < n.step + (pps ? noteWidth(n, pps) / pps : n.len);

/** Index of the channel's note under (step, key), the topmost (latest) first. */
export function noteAt(notes: readonly Note[], ch: Id, chan: Channel | undefined, step: number, key: number, pps?: number): number {
  for (let i = notes.length - 1; i >= 0; i--) {
    const n = notes[i];
    if (n.ch === ch && keyOf(n, chan) === key && noteContains(n, step, pps)) return i;
  }
  return -1;
}

/** Scale masks (bit k = k semitones above the root) keyed by the engine's scale id — the
 * same id space as pitch::scale_mask, the Pitch Correct panel and setKey ops. */
export const SCALES: [TranslationKey, number, number][] = [
  ['b.sc.major', 1, 0b101010110101],
  ['b.sc.minor', 2, 0b010110101101],
  ['b.sc.harmonicMin', 5, 0b100110101101],
  ['b.sc.pentatonicMaj', 3, 0b001010010101],
  ['b.sc.pentatonicMin', 4, 0b010010101001],
  ['b.sc.blues', 6, 0b010011101001],
  ['b.sc.dorian', 7, 0b011010101101],
  ['b.sc.phrygian', 8, 0b010110101011],
  ['b.sc.phrygianDom', 9, 0b010110110011],
  ['b.sc.lydian', 10, 0b101011010101],
  ['b.sc.mixolydian', 11, 0b011010110101],
  ['b.sc.chromatic', 0, 0xfff],
];
/** engine `pitch::parent_major`: semitones from a scale's root up to the major key with the same
 *  notes (D dorian → C major); null outside the major scale's family (harmonic minor, blues…). */
export function parentMajor(scale: number): number | null {
  return ({ 1: 0, 3: 0, 2: 3, 4: 3, 7: 10, 8: 8, 10: 7, 11: 5 } as Record<number, number>)[scale] ?? null;
}
/** The scales most songs use, shown first; the rest (modes, chromatic) wait behind "More scales". */
export const COMMON_SCALES = new Set([1, 2, 5, 3, 4, 6]);
/** Mask for an engine scale id (0 = chromatic, 1 = major, 2 = natural minor, 3/4 = pentatonics, 5–11 as `SCALES`). */
export const scaleMask = (id: number): number => SCALES.find(s => s[1] === id)?.[2] ?? 0xfff;
/** "3 bars" in the current language. */
export const barsText = (n: number): string => {
  const form = pluralForm(n);
  return t(form === 'one' ? 'b.pat.bar1' : form === 'few' ? 'b.pat.bar2' : 'b.pat.bar5', { n });
};
/** "3 notes" in the current language. */
export const notesText = (n: number): string => {
  const form = pluralForm(n);
  return t(form === 'one' ? 'b.pat.note1' : form === 'few' ? 'b.pat.noteFew' : 'b.pat.noteN', { n });
};
export const inScale = (key: number, root: number, mask: number) => (mask & (1 << ((((key - root) % 12) + 12) % 12))) !== 0;
