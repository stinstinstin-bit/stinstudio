// Ready-made controller setups: what the pads, knobs and buttons of a known controller do, and what
// its lights show. The app (app/src/controllers.rs) opens the ports, knows each model's protocol and
// plays pads that hold a note; every other press comes here and runs the command the screen has.
import { be } from '../api/backend';
import type {
  AutoTarget, Channel, ControllerFrame, ControllerInfo, ControllerInput, ControllerLight, ControllerModel, ParamDef, SuiteFace,
} from '../api/types';
import { denormalize, normalize, readTarget, targetKey, targetLabel, writeTargetOps } from '../lib/automation';
import { t, tName } from '../lib/i18n';
import { scaleMask } from '../lib/pitch';
import { createDetachedRoot, createSignal, effect } from '../lib/reactive';
import { isRack, MACROS, PAD_FIRST, type RackChannel } from '../lib/stinRack';
import { catalogFor, synthParam } from '../lib/synth';
import { macroNames } from '../lib/vertex';
import { modalOpen } from '../ui/modal';
import * as A from './actions';
import { autoDisplay, autoWheel, heldByMacro } from './automation';
import { midiStatus, selectMidiDevice } from './midi';
import { selectChannel } from './pattern';
import { macroOps } from './racks';
import { isQueued, launch, launchScene, scenes, slotAt, stopAll, stopTrack, trackState } from './session';
import { findFx, plain, S } from './store';
import { typingScale } from './typingKeys';
import { say, U } from './ui';

const GRID: Partial<Record<ControllerModel, readonly [rows: number, cols: number]>> = { apc40: [5, 8], apc40Mk2: [5, 8], mpkMini3: [0, 0] };
/** Keyboards: their two rows of pads play drums. */
const KEYS: readonly ControllerModel[] = ['launchkey3', 'launchkey4', 'launchkeyMini4'];
/** The keys of the pads in the drum layout Novation prints for these keyboards, top row first. */
const DRUM_ROWS = [40, 41, 42, 43, 48, 49, 50, 51, 36, 37, 38, 39, 44, 45, 46, 47];
const NOTE_MODELS: readonly ControllerModel[] = ['launchpadMini3', 'launchpadX', 'launchpadPro3', 'push1', 'push2'];
/** These show or take over where their knobs stand. */
const KNOB_RINGS: readonly ControllerModel[] = ['apc40', 'apc40Mk2', 'launchkey4', 'launchkeyMini4'];
/** The legend each model shows (`d.ctl.use.*`). */
export const legendOf = (m: ControllerModel) => (m === 'launchpadPro3' ? 'launchpadPro' : m.startsWith('launchpad') ? 'launchpad' : m.startsWith('push') ? 'push'
  : m.startsWith('apcMini') ? 'apcMini' : m.startsWith('apc40') ? 'apc40' : m.startsWith('launchkey') ? 'launchkey' : 'mpk') as
  'launchpad' | 'launchpadPro' | 'push' | 'apcMini' | 'apc40' | 'launchkey' | 'mpk';

/** What a controller looks at: its corner of the Session grid, or notes from an octave up. */
interface View { notes: boolean; row: number; col: number; octave: number }
const VIEW: View = { notes: false, row: 0, col: 0, octave: 3 };

const [list, setList] = createSignal<readonly ControllerInfo[]>([]);
const [views, setViews] = createSignal<ReadonlyMap<string, View>>(new Map());
export { list as controllers };
const viewOf = (id: string) => views().get(id) ?? VIEW;
const setView = (id: string, patch: Partial<View>) => setViews(m => new Map(m).set(id, { ...(m.get(id) ?? VIEW), ...patch }));

const chans = (): readonly Channel[] => S.project.channels ?? [];
const chan = () => chans().find(c => c.id === U.selCh);
const drums = (c: Channel | undefined): c is RackChannel => isRack(c) && c.rack.mode === 'drums';
/** The drum rack the pads of a keyboard play: the selected one, else the first of the song. */
export const drumRack = (): RackChannel | undefined => { const c = chan(); return drums(c) ? c : chans().filter(isRack).find(drums); };

/** The key of pad (`row`, `col`) in notes mode: the song key's scale only, each row a fourth above the one below it. */
export function noteAt(row: number, col: number, octave: number, sc: { root: number; scale: number }): { key: number; root: boolean } | null {
  const mask = scaleMask(sc.scale), steps = Array.from({ length: 12 }, (_, i) => i).filter(i => (mask >> i) & 1);
  const n = steps.length, d = (7 - row) * Math.max(1, Math.round(n * 3 / 7)) + col;
  const key = 12 * (octave + 1) + sc.root + 12 * Math.floor(d / n) + steps[d % n];
  return key > 127 ? null : { key, root: d % n === 0 };
}

// ---- what the knobs turn

/** A main control of Vertex, Pulse, Grove or Chop: rows of their own tables, not automation targets. */
export interface FaceTarget { kind: 'face'; inst: 'vertex' | 'pulse' | 'grove' | 'chop'; chanId: number; param: string }
export type KnobTarget = AutoTarget | FaceTarget;
const isFace = (x: KnobTarget): x is FaceTarget => x.kind === 'face';
const keyOf = (x: KnobTarget) => (isFace(x) ? `face:${x.inst}:${x.chanId}:${x.param}` : targetKey(x));
/** The state of the suite instrument that plays on `c`. */
function suiteOn(c: Channel | undefined): { inst: FaceTarget['inst']; params: Record<string, number>; put: (params: Record<string, number>) => Channel } | null {
  if (c?.kind === 'synth') for (const inst of ['pulse', 'grove', 'vertex'] as const) {
    const v = c.synth?.[inst];
    if (v) return { inst, params: v.params, put: params => ({ ...c, synth: { ...c.synth, [inst]: { ...v, params } } }) };
  }
  if (c?.kind === 'sample' && c.chop) { const v = c.chop; return { inst: 'chop', params: v.params, put: params => ({ ...c, chop: { ...v, params } }) }; }
  return null;
}
/** The eight big controls of a panel with modes: those of the mode it shows. */
function faceRows(face: SuiteFace | undefined, params: Record<string, number>, defs: readonly ParamDef[]): string[] {
  if (!face) return [];
  const mode = face.mode ? params[face.mode] ?? defs.find(d => d.id === face.mode)?.def ?? 0 : 0;
  return face.faces[Math.round(mode)] ?? [];
}
const faceDef = (x: FaceTarget) => S.catalog?.[x.inst]?.params.find(d => d.id === x.param);
const toNorm = (d: ParamDef, v: number) => Math.min(1, Math.max(0, d.log && d.min > 0 ? Math.log(v / d.min) / Math.log(d.max / d.min) : (v - d.min) / (d.max - d.min)));
const fromNorm = (d: ParamDef, n: number) => { const v = d.log && d.min > 0 ? d.min * (d.max / d.min) ** n : d.min + n * (d.max - d.min); return d.options ? Math.round(v) : v; };
/** What the eight knobs turn now: the effect whose window is in front, else the selected channel's instrument. */
export function knobsNow(): KnobTarget[] {
  const win = U.plugsHidden ? undefined : [...U.plugs].sort((a, b) => b.z - a.z)[0], fx = win && findFx(win.fxId)?.f;
  const defs = fx && S.catalog?.types[fx.type]?.params;
  if (fx && defs?.length) {
    const rows = faceRows(S.catalog?.suite?.[fx.type], fx.params, defs);
    return (rows.length ? rows : defs.filter(d => !d.options).map(d => d.id)).slice(0, 8).map(param => ({ kind: 'fx', fxId: fx.id, param }));
  }
  return knobTargets(chan());
}

const SYNTH_KNOBS = ['flt_cutoff', 'flt_res', 'flt_env', 'amp_a', 'amp_d', 'amp_s', 'amp_r', 'fx_reverb'];
const HYBRID_KNOBS = ['macro1', 'macro2', 'macro3', 'macro4', 'flt_cutoff', 'flt_res', 'amp_a', 'amp_r'];
/** What the eight knobs turn on channel `c`: a rack's macros, else the instrument's main controls, else its level and pan. */
export function knobTargets(c: Channel | undefined): KnobTarget[] {
  if (!c) return [];
  const suite = suiteOn(c), cat = suite && S.catalog?.[suite.inst];
  if (suite && cat) {
    const rows = faceRows(cat.face, suite.params, cat.params);
    if (rows.length) return rows.slice(0, 8).map(param => ({ kind: 'face', inst: suite.inst, chanId: c.id, param }));
  }
  const id = c.id, level: AutoTarget[] = [{ kind: 'chanVol', id }, { kind: 'chanPan', id }];
  switch (c.kind) {
    case 'stinRack': return Array.from({ length: MACROS }, (_, index) => ({ kind: 'stinMacro', owner: id, index }));
    case 'synth': return SYNTH_KNOBS.map(param => ({ kind: 'synth', chanId: id, param }));
    case 'hybrid': return HYBRID_KNOBS.map(param => ({ kind: 'synth', chanId: id, param }));
    case 'keys': return [...(['attack', 'release', 'tone', 'dynamics', 'width', 'noise'] as const).map(param => ({ kind: 'keys' as const, chanId: id, param })), ...level];
    case 'musicbox': return [...(['ring', 'brightness', 'body', 'mechanical', 'spread', 'release'] as const).map(param => ({ kind: 'musicBox' as const, chanId: id, param })), ...level];
    case 'resonator': return (['hardness', 'material', 'structure', 'position', 'brightness', 'decay', 'dynamics', 'space'] as const).map(param => ({ kind: 'resonator', chanId: id, param }));
    default: return level;
  }
}
/** Where `target` stands, 0..1; null when it is gone. */
export { position as positionOf };
function position(target: KnobTarget): number | null {
  if (isFace(target)) {
    const on = suiteOn(chans().find(x => x.id === target.chanId)), d = faceDef(target);
    return on?.inst === target.inst && d ? toNorm(d, on.params[d.id] ?? d.def) : null;
  }
  let v = autoDisplay(target) ?? readTarget(S.project, target);
  if (v == null && target.kind === 'synth' && S.catalog) {
    // a patch leaves out what plays its default
    const c = chans().find(x => x.id === target.chanId);
    v = c ? synthParam(catalogFor(S.catalog, c), target.param)?.def ?? null : null;
  }
  return v == null ? null : normalize(S.project, S.catalog, target, v);
}
/** Where `v` really puts the parameter (one with steps lands on a step). */
function putAt(target: KnobTarget, v: number): number | null {
  if (!isFace(target)) return normalize(S.project, S.catalog, target, denormalize(S.project, S.catalog, target, v));
  const d = faceDef(target); return d ? toNorm(d, fromNorm(d, v)) : null;
}
const nameOf = (target: KnobTarget) => {
  if (!isFace(target)) return targetLabel(S.project, S.catalog, target);
  const c = chans().find(x => x.id === target.chanId), cat = S.catalog?.vertex, i = knobTargets(c).findIndex(x => keyOf(x) === keyOf(target));
  const own = target.inst === 'vertex' && cat && c?.kind === 'synth' && c.synth.vertex ? macroNames(cat, c.synth.vertex)[i] : undefined;
  return (c?.name ?? '') + ' · ' + tName(own ?? faceDef(target)?.label ?? target.param);
};
export function turnTo(target: KnobTarget, v: number) {
  if (isFace(target)) {
    const label = nameOf(target);
    autoWheel(null, 'ctl' + keyOf(target), label, v, n => {
      const on = suiteOn(plain(chans().find(x => x.id === target.chanId))), d = faceDef(target);
      return on?.inst === target.inst && d ? [{ op: 'putChannel', channel: on.put({ ...on.params, [d.id]: fromNorm(d, n) }) }] : null;
    });
    say(label + ' · ' + Math.round(v * 100) + '%');
    return;
  }
  const label = targetLabel(S.project, S.catalog, target);
  const ops = (n: number) => (target.kind === 'stinMacro' ? macroOps(target.owner, target.index, n)
    : writeTargetOps(S.project, target, denormalize(S.project, S.catalog, target, n)));
  autoWheel(target, 'ctl' + targetKey(target), label, v, ops);
  say(label + ' · ' + Math.round(v * 100) + '%');
}

// A fader or knob that is not where its parameter stands does nothing until it gets there
// (as learned links do), so touching one never makes the mix jump.
interface Hold {
  target: string;
  /** Where the control stands, and where that puts its parameter (null: it has no hold yet). */
  last: number; put: number | null;
  /** The song takes a move on the next frame: until then the parameter still reads this. */
  before: number; at: number;
}
const holds = new Map<string, Hold>();
const NEAR = 0.03, FRESH_MS = 100;
const close = (a: number | null, b: number) => a != null && Math.abs(a - b) < 0.002;
const waiting = (h: Hold | undefined, now: number) => !!h && h.put != null && close(h.before, now) && performance.now() - h.at < FRESH_MS;
function hold(control: string, target: KnobTarget, v: number, before: number) {
  const put = putAt(target, v);
  holds.set(control, { target: keyOf(target), last: v, put, before, at: performance.now() });
  turnTo(target, v);
}
const holdOn = (control: string, target: KnobTarget) => { const h = holds.get(control); return h?.target === keyOf(target) ? h : undefined; };
export function moveTo(control: string, target: KnobTarget | undefined, v: number) {
  if (!target || (!isFace(target) && heldByMacro(target))) return;
  const now = position(target); if (now == null) return;
  const h = holdOn(control, target);
  const has = !!h && (close(h.put, now) || waiting(h, now));
  if (has || Math.abs(v - now) <= NEAR || (h && (h.last - now) * (v - now) <= 0)) return hold(control, target, v, now);
  holds.set(control, { target: keyOf(target), last: v, put: null, before: now, at: 0 });
  say(t('d.ctl.pickup', { name: nameOf(target) }));
}
function nudge(control: string, target: KnobTarget | undefined, by: number) {
  if (!target || (!isFace(target) && heldByMacro(target))) return;
  const now = position(target); if (now == null) return;
  // a parameter with steps keeps the turns that did not reach the next one
  const h = holdOn(control, target), from = h && (close(h.put, now) || waiting(h, now)) ? h.last : now;
  hold(control, target, Math.min(1, Math.max(0, from + by / 200)), now);
}

/** The mixer strip a fader moves: 0..7 from the controller's first column on, 8 the master. */
export const strip = (index: number, col: number): AutoTarget | undefined => {
  const m = S.project.inserts[index === 8 ? 0 : 1 + col + index];
  return m && { kind: 'insertVol', id: m.id };
};

// ---- lights

/** What controller `c` shows and plays now. */
export function frameOf(c: Pick<ControllerInfo, 'id' | 'model'>): ControllerFrame {
  const v = viewOf(c.id), [rows, cols] = GRID[c.model] ?? [8, 8];
  const f: ControllerFrame = {
    pads: [], notes: [], drum: null, scenes: [], stops: [], play: U.playing || U.patPlaying, record: S.transport.rec, notesMode: v.notes,
    knobs: KNOB_RINGS.includes(c.model) ? knobsNow().map(x => Math.round((position(x) ?? 0) * 127)) : [],
  };
  const rack = drumRack();
  if (c.model === 'mpkMini3') { f.drum = rack?.id ?? null; return f; }
  if (KEYS.includes(c.model)) {
    // without a drum rack the pads play the selected channel: a sliced sample answers them too
    const ch = rack?.id ?? chan()?.id;
    for (const key of DRUM_ROWS) {
      f.pads.push(ch == null ? 'off' : !rack ? 'note' : rack.rack.chains.some(x => x.pad === key) ? 'drum' : 'off');
      f.notes.push(ch == null ? null : { ch, key });
    }
    return f;
  }
  const sel = chan(), sc = typingScale(), list = scenes();
  for (let row = 0; row < rows; row++) {
    const scene = list[v.row + row];
    f.scenes.push(!!scene);
    for (let col = 0; col < cols; col++) {
      let light: ControllerLight = 'off', note: ControllerFrame['notes'][number] = null;
      if (!v.notes) {
        const track = v.col + col, slot = scene && slotAt(track, scene.id);
        if (slot) light = trackState(track).clip === slot.clip.id ? 'playing' : isQueued(track, slot.clip.id) ? 'queued' : 'clip';
      } else if (drums(sel)) {
        // a kit has no scale: its 16 pads in the lower left corner
        const key = PAD_FIRST + (7 - row) * 4 + col;
        if (row > 3 && col < 4) { note = { ch: sel.id, key }; if (sel.rack.chains.some(x => x.pad === key)) light = 'drum'; }
      } else if (sel) {
        const n = noteAt(row, col, v.octave, sc);
        if (n) { note = { ch: sel.id, key: n.key }; light = n.root ? 'root' : 'note'; }
      }
      f.pads.push(light); f.notes.push(note);
    }
  }
  for (let col = 0; col < cols; col++) f.stops.push(trackState(v.col + col).clip >= 0);
  return f;
}

// ---- presses

function press(c: ControllerInfo, input: ControllerInput) {
  const v = viewOf(c.id), [rows, cols] = GRID[c.model] ?? [8, 8];
  switch (input.kind) {
    case 'pad': {
      if (v.notes || KEYS.includes(c.model)) return;
      const track = v.col + input.col, scene = scenes()[v.row + input.row], slot = scene && slotAt(track, scene.id);
      if (slot) return launch(slot.clip.id);
      // an empty slot stops its track, as in Ableton Live
      const st = trackState(track);
      if (S.project.tracks[track] && (st.clip >= 0 || st.queued)) stopTrack(track);
      return;
    }
    case 'scene': { const sc = scenes()[v.row + input.index]; if (sc) launchScene(sc.id); return; }
    case 'stopTrack': { const tr = v.col + input.index; if (S.project.tracks[tr]) stopTrack(tr); return; }
    case 'stopAll': return stopAll();
    case 'play': return void A.togglePlay();
    case 'stop': return void A.stop(!(U.playing || U.patPlaying));
    case 'record': return void A.toggleRec();
    case 'session': return setView(c.id, { notes: false });
    case 'notes': if (NOTE_MODELS.includes(c.model)) setView(c.id, { notes: true }); return;
    case 'octave': if (v.notes) octave(c.id, v, input.by); return;
    case 'nav': {
      if (v.notes) return octave(c.id, v, -input.dy);
      const row = Math.max(0, Math.min(v.row + input.dy, scenes().length - rows)), col = Math.max(0, Math.min(v.col + input.dx, S.project.tracks.length - cols));
      setView(c.id, { row, col });
      say(t('d.ctl.at', { scene: row + 1, track: col + 1 }));
      return;
    }
    case 'channel': {
      const all = chans(), at = all.findIndex(x => x.id === U.selCh), next = all[at < 0 ? 0 : at + input.by];
      if (next) { selectChannel(next.id); say(next.name); }
      return;
    }
    case 'fader': return moveTo(c.id + ' f' + input.index, strip(input.index, v.col), input.value / 127);
    case 'knob': return moveTo(c.id + ' k' + input.index, knobsNow()[input.index], input.value / 127);
    case 'turn': return nudge(c.id + ' t' + input.index, input.index === 8 ? strip(8, 0) : knobsNow()[input.index], input.by);
  }
}
function octave(id: string, v: View, by: number) {
  const next = Math.max(0, Math.min(7, v.octave + by));
  setView(id, { octave: next });
  say(t('d.ctl.octave', { n: next }));
}

// ---- the setups

/** Switches a controller's setup on or off. On, a controller with keys also becomes the MIDI keyboard when none is chosen. */
export async function setController(c: ControllerInfo, on: boolean) {
  try {
    setList(await be().controllersSet(c.model, on));
    if (on && c.keyboard && !midiStatus()?.selected) await selectMidiDevice(c.keyboard.id);
  } catch (e) { say(String(e instanceof Error ? e.message : e)); }
}
export const refreshControllers = () => void be().controllersList().then(l => { setList(l); }, () => {});

/** Call once at app start: follows the controllers, runs their presses and keeps their lights. */
export function startControllers(): () => void {
  const b = be();
  const shown = new Map<string, string>();
  const offs = [
    b.on('controllers', l => setList(l)),
    b.on('controller-input', ({ id, input }) => {
      const c = list().find(x => x.id === id);
      // an open window has the app, except the one this is set up in: there it can be tried
      if (c?.on && (!modalOpen() || U.midiMaps)) press(c, input);
    }),
  ];
  refreshControllers();
  const stop = createDetachedRoot(dispose => {
    effect(() => {
      const live = list().filter(c => c.ready);
      for (const id of [...shown.keys()]) if (!live.some(c => c.id === id)) shown.delete(id);
      for (const c of live) {
        const f = frameOf(c), s = JSON.stringify(f);
        if (shown.get(c.id) === s) continue;
        shown.set(c.id, s);
        void b.controllersShow(c.id, f).catch(() => shown.delete(c.id));
      }
    });
    return dispose;
  });
  return () => { stop(); for (const off of offs) void off.then(f => f()); };
}
