import { fxDisplayName } from './brandNames';
// Automation (playlist envelopes): normalisation of every automatable control to 0..1 exactly
// as the engine does, the value of an envelope at a beat, which clip drives a target at the
// playhead, and the ops that create a new automation clip ("Automatyzuj na playliście").
import { fxIn, parseChainParam } from './fxTree';
import { t as tl, tName, type TranslationKey } from './i18n';
import { keysDenorm, keysNorm, keysText, keysValue } from './keysKnobs';
import { CLIP_GAIN_DB, MB_RELEASE, MB_RING, RES_DECAY_S, RES_EXCITER, RES_MOTION_TARGET, type AutoPoint, type AutoTarget, type CurveShape, type Automation, type Catalog, type Channel, type Clip, type Fx, type Id, type Macro, type Op, type Project, type ResonatorParam, type Track } from '../api/types';
import { insertTrackOps } from './clipOps';
import { catalogFor, synthOf, synthParam } from './synth';

/**
 * A synth target's parameter, read against its channel's catalog: a Hybrid has the sample layer's
 * parameters and its own starting values (oscillator 1 at 0, not the synth's 80).
 */
function synthDef(p: Project, cat: Catalog, t: { chanId: Id; param: string }) {
  const c = chanOf(p, t.chanId);
  return synthParam(c ? catalogFor(cat, c) : cat.synth, t.param);
}
import { dbText, hzText, panText, volText, widthText } from './format';
import { pFmt } from './presets';
import { eqDenorm, eqNorm, eqOf, eqValueText } from './stripEq';

const lg = (x: number, a: number, b: number) => Math.log(Math.max(a, Math.min(b, x)) / a) / Math.log(b / a);
const ex = (v: number, a: number, b: number) => a * Math.pow(b / a, v);
const lin = (x: number, a: number, b: number) => (Math.max(a, Math.min(b, x)) - a) / (b - a);
const unlin = (v: number, a: number, b: number) => a + v * (b - a);
const c01 = (v: number) => Math.min(1, Math.max(0, v));

/** EQ band sub-parameters: `band:<i>:f|g|q`. */
export function parseBandParam(param: string): { i: number; k: 'f' | 'g' | 'q' } | null {
  const m = /^band:(\d+):([fgq])$/.exec(param);
  return m ? { i: +m[1], k: m[2] as 'f' | 'g' | 'q' } : null;
}
export const BAND_RANGE = { f: [20, 20000, true], g: [-30, 30, false], q: [0.1, 18, true] } as const;

/** A hosted plugin's parameter (an effect's, or a plugin instrument's): its value lives in the plugin, not the project. */
export const isPluginTarget = (t: AutoTarget): t is Extract<AutoTarget, { kind: 'plugin' | 'pluginInst' }> => t.kind === 'plugin' || t.kind === 'pluginInst';
/** The id `pluginParams` / `pluginSetParam` take for a plugin target: the effect's, or the instrument channel's. */
export const pluginHostId = (t: Extract<AutoTarget, { kind: 'plugin' | 'pluginInst' }>): Id => (t.kind === 'plugin' ? t.fxId : t.chanId);

/** The concrete target a global link's selected-channel target addresses right now (`null`:
 * no selection, or the channel is gone — the binding is dormant). The arm anchors and the
 * read paths resolve through this, exactly like the engine's `resolve_scope_target`; every
 * other target is itself. */
export function resolveSelTarget(p: Project, t: AutoTarget, sel: Id | null): AutoTarget | null {
  if (t.kind === 'selChanVol' || t.kind === 'selChanPan') {
    if (sel == null || !(p.channels ?? []).some(c => c.id === sel)) return null;
    return t.kind === 'selChanVol' ? { kind: 'chanVol', id: sel } : { kind: 'chanPan', id: sel };
  }
  return t;
}

export function targetKey(t: AutoTarget): string {
  switch (t.kind) {
    case 'selChanVol': return 'selVol';
    case 'selChanPan': return 'selPan';
    case 'fx': return 'fx:' + t.fxId + ':' + t.param;
    case 'mix': return 'mix:' + t.fxId;
    case 'stinMacro': return 'mc:' + t.owner + ':' + t.index;
    case 'insertVol': return 'iv:' + t.id;
    case 'insertPan': return 'ip:' + t.id;
    case 'insertEq': return 'ie:' + t.id + ':' + t.param;
    case 'insertWidth': return 'iw:' + t.id;
    case 'trackVol': return 'tv:' + t.id;
    case 'chanVol': return 'cv:' + t.id;
    case 'chanPan': return 'cp:' + t.id;
    case 'synth': return 'sy:' + t.chanId + ':' + t.param;
    case 'keys': return 'ky:' + t.chanId + ':' + t.param;
    case 'musicBox': return 'mb:' + t.chanId + ':' + t.param;
    case 'resonator': return 'res:' + t.chanId + ':' + t.param;
    case 'plugin': return 'pl:' + t.fxId + ':' + t.paramId;
    case 'pluginInst': return 'pi:' + t.chanId + ':' + t.paramId;
    case 'clipGain': return 'cg:' + t.id;
    case 'clipPan': return 'cpn:' + t.id;
  }
}

const chanOf = (p: Project, id: Id): Channel | undefined => p.channels?.find(c => c.id === id);
const clipOf = (p: Project, id: Id) => p.clips.find(c => c.id === id && c.kind === 'audio');

/**
 * Music Box knobs: release is logarithmic ms; ring spans 25..250 % (the engine normalizes it
 * range-relative before the voice reads it); the rest are linear 0..100 %.
 */
function musicBoxNorm(t: Extract<AutoTarget, { kind: 'musicBox' }>, x: number): number {
  if (t.param === 'release') return lg(x, MB_RELEASE.min, MB_RELEASE.max);
  return t.param === 'ring' ? lin(x, MB_RING.min, MB_RING.max) : lin(x, 0, 100);
}
function musicBoxDenorm(t: Extract<AutoTarget, { kind: 'musicBox' }>, v: number): number {
  if (t.param === 'release') return ex(v, MB_RELEASE.min, MB_RELEASE.max);
  return t.param === 'ring' ? unlin(v, MB_RING.min, MB_RING.max) : unlin(v, 0, 100);
}

/** Resonator controls: decay is logarithmic seconds; exciter/motionTarget are discrete; rest 0..100 %. */
function resonatorNorm(param: ResonatorParam, x: number): number {
  if (param === 'decay') return lg(x, RES_DECAY_S.min, RES_DECAY_S.max);
  if (param === 'exciter') return lin(x, RES_EXCITER.min, RES_EXCITER.max);
  if (param === 'motionTarget') return lin(x, RES_MOTION_TARGET.min, RES_MOTION_TARGET.max);
  return lin(x, 0, 100);
}
function resonatorDenorm(param: ResonatorParam, v: number): number {
  if (param === 'decay') return ex(v, RES_DECAY_S.min, RES_DECAY_S.max);
  if (param === 'exciter') return Math.round(unlin(v, RES_EXCITER.min, RES_EXCITER.max));
  if (param === 'motionTarget') return Math.round(unlin(v, RES_MOTION_TARGET.min, RES_MOTION_TARGET.max));
  return unlin(v, 0, 100);
}
const RES_LABEL_KEY: Record<ResonatorParam, TranslationKey> = {
  exciter: 'b.res.exciter', hardness: 'b.res.hardness', grit: 'b.res.grit', sustain: 'b.res.sustain',
  material: 'b.res.material', structure: 'b.res.structure', position: 'b.res.position',
  brightness: 'b.res.brightness', decay: 'b.res.decay', dynamics: 'b.res.dynamics',
  motion: 'b.res.motion', motionTarget: 'b.res.motionTarget', life: 'b.res.life',
  ensemble: 'b.res.ensemble', space: 'b.res.space',
};
const RES_EXC_KEYS: TranslationKey[] = ['b.res.excStrike', 'b.res.excPluck', 'b.res.excBow', 'b.res.excDust'];
const RES_MT_KEYS: TranslationKey[] = ['b.res.mtPosition', 'b.res.mtBrightness', 'b.res.mtShimmer'];

/** A chain of an effect rack as people read it: its name, else "Chain 2". */
export function chainLabel(f: Fx, id: Id): string {
  const i = f.rack?.chains.findIndex(c => c.id === id) ?? -1;
  return f.rack?.chains[i]?.name || tl('b.rack.chainN', { n: i + 1 });
}
function fxOf(p: Project, id: Id) {
  for (const m of p.inserts) { const f = fxIn(m, id); if (f) return { m, f }; }
  return null;
}

/** Plain value → normalised 0..1. */
export function normalize(p: Project, cat: Catalog | null, t: AutoTarget, x: number): number {
  switch (t.kind) {
    case 'mix': case 'insertVol': case 'trackVol': case 'chanVol': return c01(x);
    case 'selChanVol': return c01(x);
    case 'plugin': case 'pluginInst': case 'stinMacro': return c01(x);
    case 'insertPan': case 'chanPan': case 'clipPan': return c01((x + 1) / 2);
    case 'selChanPan': return c01((x + 1) / 2);
    case 'insertWidth': return c01(x / 2);
    case 'clipGain': return lin(x, CLIP_GAIN_DB.min, CLIP_GAIN_DB.max);
    case 'insertEq': return eqNorm(t.param, x);
    case 'keys': return keysNorm(t.param, x);
    case 'musicBox': return musicBoxNorm(t, x);
    case 'resonator': return resonatorNorm(t.param, x);
    case 'synth': {
      const d = cat && synthDef(p, cat, t);
      if (!d) return c01(x);
      return d.log ? lg(x, d.min, d.max) : lin(x, d.min, d.max);
    }
    case 'fx': {
      const b = parseBandParam(t.param);
      if (b) { const [a, z, log] = BAND_RANGE[b.k]; return log ? lg(x, a, z) : lin(x, a, z); }
      const ch = parseChainParam(t.param); if (ch) return c01(ch.k === 'p' ? (x + 1) / 2 : x);
      const ff = fxOf(p, t.fxId); const d = ff && cat?.types[ff.f.type]?.params.find(q => q.id === t.param);
      if (!d) return c01(x);
      return d.log ? lg(x, d.min, d.max) : lin(x, d.min, d.max);
    }
  }
}

/** Normalised 0..1 → plain value (choice params snap to an option). */
export function denormalize(p: Project, cat: Catalog | null, t: AutoTarget, v: number): number {
  v = c01(v);
  switch (t.kind) {
    case 'mix': case 'insertVol': case 'trackVol': case 'chanVol': return v;
    case 'selChanVol': return v;
    case 'plugin': case 'pluginInst': case 'stinMacro': return v;
    case 'insertPan': case 'chanPan': case 'clipPan': return v * 2 - 1;
    case 'selChanPan': return v * 2 - 1;
    case 'insertWidth': return v * 2;
    case 'clipGain': return unlin(v, CLIP_GAIN_DB.min, CLIP_GAIN_DB.max);
    case 'insertEq': return eqDenorm(t.param, v);
    case 'keys': return keysDenorm(t.param, v);
    case 'musicBox': return musicBoxDenorm(t, v);
    case 'resonator': return resonatorDenorm(t.param, v);
    case 'synth': {
      const d = cat && synthDef(p, cat, t);
      if (!d) return v;
      const x = d.log ? ex(v, d.min, d.max) : unlin(v, d.min, d.max);
      return d.options ? Math.round(x) : x;
    }
    case 'fx': {
      const b = parseBandParam(t.param);
      if (b) { const [a, z, log] = BAND_RANGE[b.k]; return log ? ex(v, a, z) : unlin(v, a, z); }
      const ch = parseChainParam(t.param); if (ch) return ch.k === 'p' ? v * 2 - 1 : v;
      const ff = fxOf(p, t.fxId); const d = ff && cat?.types[ff.f.type]?.params.find(q => q.id === t.param);
      if (!d) return v;
      const x = d.log ? ex(v, d.min, d.max) : unlin(v, d.min, d.max);
      return d.options ? Math.round(x) : x;
    }
  }
}

/** The control's current (static) value in its own unit, or null if the target is gone. */
export function readTarget(p: Project, t: AutoTarget): number | null {
  switch (t.kind) {
    case 'selChanVol': case 'selChanPan': return null; // global links only: callers resolve them to the selected channel first
    case 'plugin': case 'pluginInst': return null; // lives in the plugin, not the project; the fx window passes it
    case 'stinMacro': { const c = chanOf(p, t.owner), r = c?.kind === 'stinRack' ? c.rack : fxOf(p, t.owner)?.f.rack; return r ? r.macros?.[t.index]?.value ?? 0 : null; }
    case 'mix': return fxOf(p, t.fxId)?.f.mix ?? (fxOf(p, t.fxId) ? 1 : null);
    case 'insertVol': return p.inserts.find(m => m.id === t.id)?.vol ?? null;
    case 'insertPan': return p.inserts.find(m => m.id === t.id)?.pan ?? null;
    case 'insertEq': { const m = p.inserts.find(q => q.id === t.id); return m ? eqOf(m)[t.param] : null; }
    case 'insertWidth': { const m = p.inserts.find(q => q.id === t.id); return m ? m.width ?? 1 : null; }
    case 'trackVol': return p.tracks.find(x => x.id === t.id)?.vol ?? null;
    case 'chanVol': return chanOf(p, t.id)?.vol ?? null;
    case 'chanPan': return chanOf(p, t.id)?.pan ?? null;
    case 'clipGain': return clipOf(p, t.id)?.gain ?? null;
    case 'clipPan': return clipOf(p, t.id)?.pan ?? null;
    // a release the instrument decides reads as the knob's neutral position
    case 'keys': { const c = chanOf(p, t.chanId); return c?.kind === 'keys' ? keysValue(c.keys, t.param) : null; }
    case 'musicBox': { const c = chanOf(p, t.chanId); return c?.kind === 'musicbox' ? c.musicBox[t.param] : null; }
    case 'resonator': { const c = chanOf(p, t.chanId); return c?.kind === 'resonator' ? c.resonator[t.param] : null; }
    case 'synth': {
      const s = chanOf(p, t.chanId); const c = s && synthOf(s); if (!c) return null;
      // null for a parameter the patch leaves out: it plays its default (`createAutomationOps` reads it)
      return c.params[t.param] ?? null;
    }
    case 'fx': {
      const ff = fxOf(p, t.fxId); if (!ff) return null;
      const b = parseBandParam(t.param);
      if (b) { const band = ff.f.bands?.[b.i]; return band ? band[b.k] : null; }
      const ch = parseChainParam(t.param);
      if (ch) { const c = ff.f.rack?.chains.find(q => q.id === ch.id); return c ? (ch.k === 'v' ? c.vol : c.pan) : null; }
      return ff.f.params[t.param] ?? null;
    }
  }
}

/**
 * The ops that set the control to plain value `x` (the inverse of `readTarget`), or null when the
 * project does not hold the value (a hosted plugin's parameter) or the target is gone.
 */
export function writeTargetOps(p: Project, t: AutoTarget, x: number): Op[] | null {
  if (!isFinite(x)) return null;
  // a plain copy of one small project node: `p` may be the store's proxy, which structuredClone
  // refuses on the way to the engine. Cloning the one object an op carries (and deriving from
  // the copy) keeps every payload plain whatever the caller passes — `createAutomationOps`
  // clones whole `p` for the same reason.
  const node = <V,>(v: V): V => JSON.parse(JSON.stringify(v)) as V;
  const chan = (id: Id, f: (c: Channel) => Channel | null): Op[] | null => {
    const c = chanOf(p, id), n = c && f(node(c));
    return n ? [{ op: 'putChannel', channel: n }] : null;
  };
  const insert = (id: Id, patch: Partial<Project['inserts'][number]>): Op[] | null => {
    const m = p.inserts.find(q => q.id === id);
    return m ? [{ op: 'putInsert', insert: { ...node(m), ...patch } }] : null;
  };
  const fx = (id: Id, f: (fx: Project['inserts'][number]['fx'][number]) => Project['inserts'][number]['fx'][number] | null): Op[] | null => {
    const ff = fxOf(p, id), n = ff && f(node(ff.f));
    return ff && n ? [{ op: 'putFx', insertId: ff.m.id, fx: n }] : null;
  };
  switch (t.kind) {
    case 'selChanVol': case 'selChanPan': return null; // global links only: the engine resolves them to the selected channel
    case 'plugin': case 'pluginInst': return null;
    case 'stinMacro': {
      const turn = <R extends { macros?: Macro[] }>(r: R): R => ({ ...r, macros: Array.from({ length: 8 }, (_, i) => ({ ...(r.macros?.[i] ?? { value: 0 }), ...(i === t.index ? { value: c01(x) } : {}) })) });
      return chanOf(p, t.owner) ? chan(t.owner, c => (c.kind === 'stinRack' ? { ...c, rack: turn(c.rack) } : null))
        : fx(t.owner, f => (f.rack ? { ...f, rack: turn(f.rack) } : null));
    }
    case 'mix': return fx(t.fxId, f => ({ ...f, mix: x }));
    case 'insertVol': return insert(t.id, { vol: x });
    case 'insertPan': return insert(t.id, { pan: x });
    case 'insertEq': { const m = p.inserts.find(q => q.id === t.id); return m ? insert(t.id, { eq: { ...node(eqOf(m)), [t.param]: x } }) : null; }
    case 'insertWidth': return insert(t.id, { width: Math.min(2, Math.max(0, x)) });
    case 'trackVol': { const tr = p.tracks.find(q => q.id === t.id); return tr ? [{ op: 'putTrack', track: { ...node(tr), vol: x } }] : null; }
    case 'chanVol': return chan(t.id, c => ({ ...c, vol: x }));
    case 'chanPan': return chan(t.id, c => ({ ...c, pan: x }));
    case 'clipGain': case 'clipPan': {
      const c = clipOf(p, t.id);
      return c ? [{ op: 'putClips', clips: [{ ...node(c), [t.kind === 'clipGain' ? 'gain' : 'pan']: x }] }] : null;
    }
    case 'keys': return chan(t.chanId, c => (c.kind === 'keys' ? { ...c, keys: { ...c.keys, [t.param]: x } } : null));
    case 'musicBox': return chan(t.chanId, c => (c.kind === 'musicbox' ? { ...c, musicBox: { ...c.musicBox, [t.param]: x } } : null));
    case 'resonator': return chan(t.chanId, c => (c.kind === 'resonator' ? { ...c, resonator: { ...c.resonator, preset: null, [t.param]: x } } : null));
    case 'synth': return chan(t.chanId, c => (c.kind === 'synth' ? { ...c, synth: { ...c.synth, params: { ...c.synth.params, [t.param]: x } } }
      : c.kind === 'hybrid' ? { ...c, hybrid: { ...c.hybrid, params: { ...c.hybrid.params, [t.param]: x } } } : null));
    case 'fx': {
      const b = parseBandParam(t.param);
      const ch = parseChainParam(t.param);
      return fx(t.fxId, f => {
        if (ch) return f.rack?.chains.some(c => c.id === ch.id)
          ? { ...f, rack: { ...f.rack, chains: f.rack.chains.map(c => (c.id === ch.id ? { ...c, [ch.k === 'v' ? 'vol' : 'pan']: x } : c)) } } : null;
        if (!b) return { ...f, params: { ...f.params, [t.param]: x } };
        if (!f.bands?.[b.i]) return null;
        return { ...f, bands: f.bands.map((band, i) => (i === b.i ? { ...band, [b.k]: x } : band)) };
      });
    }
  }
}

/** `(e^(s·x) − 1) / (e^s − 1)`: 0 at 0, 1 at 1, slow start for s > 0, straight at s = 0. */
const bend = (x: number, s: number) => (Math.abs(s) < 1e-6 ? x : Math.expm1(s * x) / Math.expm1(s));
/** Steps of a `stairs` segment for `tension` −1..1: 2..16 (model.rs `stairs_of`). */
export const stairsOf = (tension = 0) => 2 + Math.round((Math.min(1, Math.max(-1, tension)) + 1) / 2 * 14);
/** Cycles of a `pulse` / `wave` segment for `tension` −1..1: 1..16 (model.rs `cycles_of`). */
export const cyclesOf = (tension = 0) => 1 + Math.round((Math.min(1, Math.max(-1, tension)) + 1) / 2 * 15);
/**
 * Progress 0..1 along a segment of `shape` and `tension` at `f` (0..1 of its time): exactly the
 * engine's `curve_at` (model.rs), both checked against crates/engine/tests/fixtures/curves.json.
 */
export function curveAt(shape: CurveShape | undefined, tension: number | undefined, f: number): number {
  const k = Math.min(1, Math.max(-1, tension ?? 0));
  f = Math.min(1, Math.max(0, f));
  switch (shape ?? 'curve') {
    case 'curve': return bend(f, 8 * k);
    case 'double': { const s = 4 + 6 * k; return f < 0.5 ? 0.5 * bend(2 * f, s) : 1 - 0.5 * bend(2 - 2 * f, s); }
    case 'hold': return 0;
    case 'stairs': { const n = stairsOf(k); return Math.min(1, Math.floor(f * n) / (n - 1)); }
    case 'pulse': { if (f >= 1) return 1; const x = f * cyclesOf(k); return x - Math.floor(x) < 0.5 ? 1 : 0; }
    case 'wave': return 0.5 - 0.5 * Math.cos(Math.PI * (2 * cyclesOf(k) - 1) * f);
    case 'halfSine': { const e = (k + 1) / 2, a = f * Math.PI / 2; return e * Math.sin(a) + (1 - e) * (1 - Math.cos(a)); }
  }
}

/** Envelope value at `t` beats: each segment shaped by its end point, held at the ends (model.rs `value_at`). */
export function valueAt(points: AutoPoint[], t: number): number | null {
  if (!points.length) return null;
  if (t <= points[0].t) return points[0].v;
  let lo = 0, hi = points.length;
  while (lo < hi) { const m = (lo + hi) >> 1; if (points[m].t <= t) lo = m + 1; else hi = m; }
  if (lo >= points.length) return points[points.length - 1].v;
  const a = points[lo - 1], b = points[lo];
  return a.v + (b.v - a.v) * curveAt(b.shape, b.tension, (t - a.t) / Math.max(1e-9, b.t - a.t));
}

/** Automations per target key (for "is this knob automated?"). */
export function automatedKeys(p: Project): Set<string> {
  const used = new Set<Id>();
  for (const c of p.clips) if (c.kind === 'auto' && !c.muted) used.add(c.ref);
  const s = new Set<string>();
  for (const a of p.automations ?? []) {
    if (!used.has(a.id)) continue;
    // the engine does not play these (catalog::sets_latency), so the control is not driven
    const t = a.target;
    if (t.kind === 'fx') { const f = fxOf(p, t.fxId)?.f; if (f && setsLatency(f.type, t.param)) continue; }
    s.add(targetKey(t));
  }
  return s;
}

/**
 * Parameters that change an effect's latency (engine `catalog::sets_latency`): look-ahead and
 * quality switches. Delay compensation is planned when the mixer is built, not while it plays,
 * so these are set by hand, not automated.
 */
export function setsLatency(type: string, param: string): boolean {
  if (type === 'gate' || type === 'limit' || type === 'deess') return param === 'look';
  if (type === 'rider') return param === 'look' || param === 'speed';
  if (type === 'sat') return param === 'hq';
  if (type === 'vocoder') return param === 'engine';
  // the suite effects (engine dsp/suite/studio.rs, sets_latency)
  if (type === 'forge') return ['mode', 'os', 'drive.voice', 'sq.voice', 'wear.voice', 'sq.look', 'sat.hq'].includes(param);
  // and Expanse's Convolve kernel rows: a new impulse response is built when they change
  if (type === 'expanse') return ['mode', 'rev.style', 'rev.length', 'conv.ir', 'conv.size', 'conv.decay', 'conv.start', 'conv.end', 'conv.reverse', 'conv.true', 'conv.file'].includes(param);
  if (type === 'contour') return ['mode', 'pump.voice', 'time.voice', 'filter.voice'].includes(param);
  if (type === 'carve') return ['mode', 'phase', 'lin_res', 'quality', 'character'].includes(param) || /^b\d+_(move|on)$/.test(param);
  if (type === 'crest') return ['mode', 'look', 'lqual', 'c.qual', 'm.clip_q', 'legacy', 'c.lim.look'].includes(param);
  if (type === 'grove') return ['ai_engine', 'haze'].includes(param);
  if (type === 'gyre') return ['mode', 'voice', 'flange.style'].includes(param);
  if (type === 'lyric') return ['mode', 'tune.detect', 'tune.input', 'level.look', 'level.speed', 'talk.engine', 'legacy', 'lrider.look', 'lrider.speed', 'lvocoder.engine'].includes(param);
  if (type === 'grip') return ['mode', 'model', 'char', 'os', 'eco', 'look', 'ds.look', 'ds.band', 'legacy', 'gate.look', 'deess.look'].includes(param);
  return false;
}

/** An automation clip of one target: beats [start, end) play `points` from `offset` on. */
export type AutoSpan = { start: number; end: number; offset: number; points: AutoPoint[] };

/**
 * The value a target's automation clips give it at `beat` (engine `drive_value`, rt.rs): the clip
 * under the playhead (the latest-starting one where clips overlap); between clips, where the last
 * one before ended; before the first clip, where that clip begins. `spans` sorted by start.
 */
export function spansValue(spans: AutoSpan[], beat: number): number | null {
  let covering: AutoSpan | null = null, ended: AutoSpan | null = null;
  for (const s of spans) {
    if (s.start > beat) break;
    if (beat < s.end) covering = s;
    else if (!ended || s.end >= ended.end) ended = s;
  }
  if (covering) return valueAt(covering.points, beat - covering.start + covering.offset);
  if (ended) return valueAt(ended.points, ended.end - ended.start + ended.offset);
  const f = spans[0];
  return f ? valueAt(f.points, f.offset) : null;
}

/** The unmuted automation clips of each target key, sorted by start (stable, like the engine). */
export function automationSpans(p: Project): Map<string, AutoSpan[]> {
  const autos = new Map((p.automations ?? []).map(a => [a.id, a]));
  const m = new Map<string, AutoSpan[]>();
  for (const c of p.clips) {
    if (c.kind !== 'auto' || c.muted) continue;
    const a = autos.get(c.ref); if (!a) continue;
    const k = targetKey(a.target);
    let l = m.get(k); if (!l) m.set(k, l = []);
    l.push({ start: c.start, end: c.start + c.len, offset: c.offset, points: a.points });
  }
  for (const l of m.values()) l.sort((a, b) => a.start - b.start);
  return m;
}

/**
 * Normalised value driving `target` at `beat` (see `spansValue`: also before, between and after
 * its clips), or null when no unmuted automation clip drives it.
 */
export function automatedValue(p: Project, target: AutoTarget, beat: number): number | null {
  return spansValue(automationSpans(p).get(targetKey(target)) ?? [], beat);
}

/**
 * The track an automation clip over beats [start, start + len) goes on: the first one with nothing
 * in that span (FL's playlist tracks hold any kind of clip; the rest of the track may be in use),
 * never an armed one; `p.tracks.length` (a new track at the bottom) when every track is busy there.
 */
export function trackForAutomation(p: Project, start: number, len: number): number {
  const end = start + len, busy = new Set<number>();
  for (const c of p.clips) if (c.start < end - 1e-9 && c.start + c.len > start + 1e-9) busy.add(c.track);
  for (let i = 0; i < p.tracks.length; i++) if (!busy.has(i) && !p.tracks[i].arm) return i;
  return p.tracks.length;
}

/**
 * The Playlist track a target belongs to, where its automation should sit: the track whose clips
 * feed the insert an effect or fader is on (routed there, an audio clip sent there, or a pattern
 * playing a channel routed there), the track of an automated clip or track fader, the first track
 * playing a channel. Null when nothing on the Playlist feeds it (a master effect, an unused channel).
 */
export function homeTrack(p: Project, target: AutoTarget): number | null {
  const MASTER = 0;
  const playing = (ch: Id): number | null => {
    const pats = new Set(p.patterns.filter(pt => pt.notes.some(n => n.ch === ch)).map(pt => pt.id));
    const c = p.clips.find(x => x.kind === 'pat' && pats.has(x.ref));
    return c ? c.track : null;
  };
  const chanIns = new Map((p.channels ?? []).map(ch => [ch.id, ch.insert]));
  // the insert a clip really plays into: an audio clip's own, a pattern's channels' own, else its track's
  const feeds = (c: Project['clips'][number], ins: Id): boolean => {
    const via = p.tracks[c.track]?.insert;
    if (c.kind === 'audio' || c.kind === 'comp') return (c.insert ?? via) === ins;
    if (c.kind !== 'pat') return false;
    const pt = p.patterns.find(x => x.id === c.ref);
    return !!pt?.notes.some(n => (chanIns.get(n.ch) ?? via) === ins);
  };
  const feeding = (ins: Id): number | null => {
    if (ins === MASTER) return null;
    // the first track with a clip that plays into the insert, on any track routed there or not
    const c = [...p.clips].sort((a, b) => a.track - b.track || a.start - b.start).find(x => feeds(x, ins));
    if (c) return c.track;
    // nothing plays into it yet: the first track routed to it, if any
    const routed = p.tracks.findIndex(t => t.insert === ins);
    return routed >= 0 ? routed : null;
  };
  switch (target.kind) {
    case 'selChanVol': case 'selChanPan': return null; // global links only: never an automation target
    case 'fx': case 'mix': case 'plugin': { const ff = fxOf(p, target.fxId); return ff ? feeding(ff.m.id) : null; }
    case 'insertVol': case 'insertPan': case 'insertWidth': case 'insertEq': return feeding(target.id);
    case 'trackVol': { const i = p.tracks.findIndex(t => t.id === target.id); return i >= 0 ? i : null; }
    case 'clipGain': case 'clipPan': return clipOf(p, target.id)?.track ?? null;
    case 'chanVol': case 'chanPan': return playing(target.id);
    case 'stinMacro': { const ff = fxOf(p, target.owner); return ff ? feeding(ff.m.id) : playing(target.owner); }
    case 'synth': case 'keys': case 'musicBox': case 'resonator': case 'pluginInst': return playing(target.chanId);
  }
}

/**
 * The track an automation clip over [start, start + len) goes on, next to the track the target
 * belongs to (`home`): the first track right below it that holds only automation and is free over
 * that span, else a new track inserted there (`insert: true`). Without a home: the first free track
 * anywhere, or a new one at the bottom ([`trackForAutomation`]).
 *
 * `recording`: a take is being recorded. The engine holds the index of the track it lands on
 * (the armed one, a free one or one it appended), so no lane may be inserted in between — that
 * would land the take on the wrong track. An existing free lane under the home track is still
 * used; otherwise the clip goes where it would without a home.
 */
export function placeAutomation(p: Project, home: number | null, start: number, len: number, recording = false): { track: number; insert: boolean } {
  const anywhere = () => {
    const t = trackForAutomation(p, start, len);
    return { track: t, insert: t >= p.tracks.length };
  };
  if (home == null || home < 0 || home >= p.tracks.length) return anywhere();
  const end = start + len;
  const on = (i: number) => p.clips.filter(c => c.track === i);
  let i = home + 1;
  // the automation lanes already under the home track: clips of automation only, at least one
  for (; i < p.tracks.length; i++) {
    const cs = on(i);
    if (!cs.length || cs.some(c => c.kind !== 'auto') || p.tracks[i].arm) break;
    if (!cs.some(c => c.start < end - 1e-9 && c.start + c.len > start + 1e-9)) return { track: i, insert: false };
  }
  // a lane inserted at the bottom shifts no track; anywhere else it would move a recording's target
  return recording && i < p.tracks.length ? anywhere() : { track: i, insert: true };
}

/**
 * Ops that create an automation for `target` holding `value` (plain units): the envelope with two
 * points (`points` overrides them — the LFO tool hands its generated shape in), a clip of `len`
 * beats at `start`, on a track free over that span or a new one.
 * `recording`: a take is being recorded, so no lane is inserted above another ([`placeAutomation`]).
 */
export function createAutomationOps(p: Project, cat: Catalog | null, target: AutoTarget, name: string, color: string, start: number, len: number, alloc: () => Id, current?: number, recording = false, points?: AutoPoint[]): { ops: Op[]; clipId: Id; autoId: Id; track: number; inserted?: Id } {
  const cur = isPluginTarget(target)
    ? current ?? 0
    : readTarget(p, target) ?? (target.kind === 'synth' && cat ? synthDef(p, cat, target)?.def : undefined) ?? 0;
  const v = normalize(p, cat, target, cur);
  const autoId = alloc();
  const auto: Automation = { id: autoId, name, color, target, points: points ?? [{ t: 0, v }, { t: len, v }] };
  const ops: Op[] = [{ op: 'putAutomation', automation: auto }];
  const place = placeAutomation(p, homeTrack(p, target), start, len, recording);
  const track = place.track;
  let inserted: Id | undefined;
  if (place.insert) {
    const tid = alloc(), at = track;
    inserted = tid;
    // a plain copy: `p` may be the store's proxy, which structuredClone refuses; the ops must be plain to send
    const tops = insertTrackOps(JSON.parse(JSON.stringify(p)) as Project, at, tid);
    ops.push(...tops);
    // the lane at `at` now holds the new (empty) track's data, whichever id it keeps
    const lane = at < p.tracks.length ? p.tracks[at].id : tid;
    const put = tops.find(o => o.op === 'putTrack' && o.track.id === lane) as { op: 'putTrack'; track: Track } | undefined;
    if (put) { put.track.name = name; put.track.color = color; put.track.h = 48; }
  }
  const clipId = alloc();
  const clip: Clip = { id: clipId, track, start, len, offset: 0, kind: 'auto', ref: autoId, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false };
  ops.push({ op: 'putClips', clips: [clip] });
  return { ops, clipId, autoId, track, inserted };
}

/** Human label of a target ("Vocal · EQ · Band 3 Gain"). `paramLabel` names a
 * hosted plugin's parameter (the project does not know plugin parameter names). */
export function targetLabel(p: Project, cat: Catalog | null, t: AutoTarget, paramLabel?: string): string {
  const insName = (id: Id) => tName(p.inserts.find(m => m.id === id)?.name ?? '?');
  switch (t.kind) {
    case 'plugin': {
      const ff = fxOf(p, t.fxId);
      const pn = paramLabel ?? tl('a.au.pluginParam', { id: String(t.paramId) });
      return ff ? tName(ff.m.name) + ' · ' + pn : pn;
    }
    case 'pluginInst': {
      const pn = paramLabel ?? tl('a.au.pluginParam', { id: String(t.paramId) });
      return (chanOf(p, t.chanId)?.name ?? '?') + ' · ' + pn;
    }
    case 'stinMacro': {
      const c = chanOf(p, t.owner), ff = c ? null : fxOf(p, t.owner);
      const name = (c?.kind === 'stinRack' ? c.rack : ff?.f.rack)?.macros?.[t.index]?.name;
      return (c?.name ?? (ff ? tName(ff.m.name) + ' · ' + tl('b.rack.name') : '?')) + ' · ' + (name || tl('b.rack.macroN', { n: t.index + 1 }));
    }
    case 'selChanVol': return tl('a.au.selVol');
    case 'selChanPan': return tl('a.au.selPan');
    case 'insertVol': return insName(t.id) + ' · ' + tl('a.au.vol');
    case 'insertPan': return insName(t.id) + ' · ' + tl('a.au.pan');
    case 'insertEq': return insName(t.id) + ' · EQ ' + tl(('c.seq.p.' + t.param) as TranslationKey);
    case 'insertWidth': return insName(t.id) + ' · ' + tl('a.au.width');
    case 'trackVol': return (p.tracks.find(x => x.id === t.id)?.name ?? '?') + ' · ' + tl('a.au.trackVol');
    case 'chanVol': return (chanOf(p, t.id)?.name ?? '?') + ' · ' + tl('a.au.vol');
    case 'chanPan': return (chanOf(p, t.id)?.name ?? '?') + ' · ' + tl('a.au.pan');
    case 'keys': return (chanOf(p, t.chanId)?.name ?? '?') + ' · ' + tl(('b.kp.' + t.param) as TranslationKey);
    case 'musicBox': return (chanOf(p, t.chanId)?.name ?? '?') + ' · ' + tl(t.param === 'release' ? 'b.mb.release' : t.param === 'ring' ? 'b.mb.ring' : t.param === 'brightness' ? 'b.mb.brightness' : t.param === 'body' ? 'b.mb.body' : t.param === 'mechanical' ? 'b.mb.mechanical' : 'b.mb.spread');
    case 'resonator': return (chanOf(p, t.chanId)?.name ?? '?') + ' · ' + tl(RES_LABEL_KEY[t.param]);
    case 'synth': return (chanOf(p, t.chanId)?.name ?? '?') + ' · ' + tName((cat && synthDef(p, cat, t)?.label) ?? t.param);
    case 'clipGain': case 'clipPan': {
      const c = clipOf(p, t.id), src = c && p.sources.find(s => s.id === c.ref);
      return (src?.name ?? '?') + ' · ' + tl(t.kind === 'clipGain' ? 'a.au.clipGain' : 'a.au.clipPan');
    }
    case 'mix': { const ff = fxOf(p, t.fxId); return ff ? tName(ff.m.name) + ' · ' + fxDisplayName(ff.f.type, tName(cat?.types[ff.f.type]?.name ?? ff.f.type)) + ' · Mix' : 'Mix'; }
    case 'fx': {
      const ff = fxOf(p, t.fxId); if (!ff) return t.param;
      const fxn = fxDisplayName(ff.f.type, tName(cat?.types[ff.f.type]?.name ?? ff.f.type));
      const b = parseBandParam(t.param), ch = parseChainParam(t.param);
      const pn = ch ? chainLabel(ff.f, ch.id) + ' ' + tl(ch.k === 'v' ? 'b.rack.chainVol' : 'b.rack.chainPan') : b ? 'Band ' + (b.i + 1) + ' ' + ({ f: 'Freq', g: 'Gain', q: 'Q' })[b.k] : tName(cat?.types[ff.f.type]?.params.find(q => q.id === t.param)?.label ?? t.param);
      return tName(ff.m.name) + ' · ' + fxn + ' · ' + pn;
    }
  }
}

/** Clamp/sort helper for edited envelopes (keeps each point's segment shape). */
export function sortPoints(pts: AutoPoint[]): AutoPoint[] {
  return pts.map(q => ({ ...q, t: Math.max(0, q.t), v: c01(q.v) })).sort((a, b) => a.t - b.t);
}

/** The control's value for normalised `v`, as its knob shows it ("−6.0 dB", "1.20 kHz", "25L"). */
export function autoValueText(p: Project, cat: Catalog | null, t: AutoTarget, v: number): string {
  const x = denormalize(p, cat, t, v);
  switch (t.kind) {
    case 'selChanVol': return volText(x);
    case 'selChanPan': return panText(x);
    case 'insertVol': case 'trackVol': case 'chanVol': return volText(x);
    case 'insertPan': case 'chanPan': case 'clipPan': return panText(x);
    case 'insertWidth': return widthText(x);
    case 'clipGain': return dbText(x);
    case 'insertEq': return eqValueText(t.param, x);
    case 'mix': return Math.round(x * 100) + '%';
    case 'synth': { const d = cat && synthDef(p, cat, t); return d ? pFmt(d, x) : Math.round(v * 100) + '%'; }
    case 'keys': return keysText(t.param, x);
    case 'musicBox': return t.param === 'release' ? Math.round(x) + ' ms' : Math.round(x) + '%'; // release ms, the rest percent (MB_RELEASE, MB_*)
    case 'resonator': {
      if (t.param === 'decay') return x >= 1 ? x.toFixed(2) + ' s' : Math.round(x * 1000) + ' ms';
      if (t.param === 'exciter') return tl(RES_EXC_KEYS[Math.round(x)] ?? RES_EXC_KEYS[0]);
      if (t.param === 'motionTarget') return tl(RES_MT_KEYS[Math.round(x)] ?? RES_MT_KEYS[0]);
      return Math.round(x) + '%';
    }
    case 'plugin': case 'pluginInst': case 'stinMacro': return Math.round(x * 100) + '%';
    case 'fx': {
      const b = parseBandParam(t.param);
      if (b) return b.k === 'f' ? hzText(x) : b.k === 'g' ? dbText(x) : 'Q ' + x.toFixed(2);
      const ch = parseChainParam(t.param); if (ch) return ch.k === 'v' ? volText(x) : panText(x);
      const ff = fxOf(p, t.fxId); const d = ff && cat?.types[ff.f.type]?.params.find(q => q.id === t.param);
      return d ? pFmt(d, x) : Math.round(v * 100) + '%';
    }
  }
}

/**
 * A value typed for a point → normalised 0..1, or null if it is not a number. Read in the
 * control's own unit where it has one people type ("-6" dB, "1.2k" Hz, "250" ms, "30" %);
 * volume faders take dB, pans −100 (L) … 100 (R).
 */
export function parseAutoValue(p: Project, cat: Catalog | null, t: AutoTarget, text: string): number | null {
  const inRack = t.kind === 'fx' ? parseChainParam(t.param)?.k : undefined;
  const vol = inRack === 'v' || t.kind === 'insertVol' || t.kind === 'trackVol' || t.kind === 'chanVol';
  if (vol && /-?inf|∞/i.test(text)) return 0;
  const pan = inRack === 'p' || t.kind === 'insertPan' || t.kind === 'chanPan' || t.kind === 'clipPan';
  // a centred pan reads "C" (panText): typing C, centre or center means the middle
  if (pan && /^\s*(c|cent(er|re))\s*$/i.test(text)) return normalize(p, cat, t, 0);
  // a mono width reads "mono" (widthText)
  if (t.kind === 'insertWidth' && /^\s*mono\s*$/i.test(text)) return 0;
  // a Resonator choice reads as its label ("Pluck", "Shimmer", autoValueText): the label typed
  // back picks that choice; its index still works too
  if (t.kind === 'resonator' && (t.param === 'exciter' || t.param === 'motionTarget')) {
    const keys = t.param === 'exciter' ? RES_EXC_KEYS : RES_MT_KEYS;
    const typed = text.trim().toLowerCase();
    const i = keys.findIndex(k => tl(k).toLowerCase() === typed);
    if (i >= 0) return resonatorNorm(t.param, i);
  }
  // a label in front of the number (an EQ band's "Q 0.71") is read past
  const m = /^\s*(?:[a-z]+\s+)?([-+]?\d*[.,]?\d+)\s*(k)?/i.exec(text);
  if (!m) return null;
  let x = parseFloat(m[1].replace(',', '.')) * (m[2] ? 1000 : 1);
  if (!isFinite(x)) return null;
  switch (t.kind) {
    case 'insertVol': case 'trackVol': case 'chanVol': {
      // dB → fader travel (gain = 2·t³)
      return c01(Math.cbrt(Math.pow(10, x / 20) / 2));
    }
    case 'insertPan': case 'chanPan': case 'clipPan': {
      if (/l\s*$/i.test(text)) x = -Math.abs(x);
      return normalize(p, cat, t, Math.max(-1, Math.min(1, x / 100)));
    }
    case 'mix': case 'stinMacro': return c01(x / 100);
    case 'insertWidth': return c01(x / 200); // percent, 100 % = as is
    case 'musicBox': if (t.param === 'ring') return c01((x - MB_RING.min) / (MB_RING.max - MB_RING.min)); if (t.param !== 'release') return c01(x / 100); break;
    case 'resonator':
      if (t.param === 'decay') {
        const sec = /ms\s*$/i.test(text) ? x / 1000 : x;
        return resonatorNorm('decay', sec);
      }
      if (t.param === 'exciter' || t.param === 'motionTarget') return resonatorNorm(t.param, x);
      return c01(x / 100);
  }
  return normalize(p, cat, t, x);
}
