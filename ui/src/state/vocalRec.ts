// "Record vocals": one click from an open song to a microphone that is armed, tuned and heard. A
// playlist track through its own mixer track with Lyric on a rap preset (its Live detector, which
// monitoring keeps running), armed, Record on, monitoring on. An armed empty track is used as it
// is; else a new one is set up, with a low cut and a compressor too. The take itself is recorded clean, so the sound can be changed afterwards.
import { FAMILY } from '../lib/color';
import { be } from '../api/backend';
import { createSignal } from '../lib/reactive';
import type { Fx, Id, Insert, Op, Project, Track } from '../api/types';
import { newTrack } from '../lib/clipOps';
import { t, tName } from '../lib/i18n';
import { freeInserts, routeNewChannels } from '../lib/mixer';
import { loadPreset, newFx, presetInfo, presetList } from '../lib/presets';
import { eqOf } from '../lib/stripEq';
import { recordStartsTake, stop, switchMode } from './actions';
import { bluetoothAdvice, openAudioSettings, refreshAudioStatus, warnIfNoAudio } from './audioWatch';
import { commit } from './edit';
import { checkLevel } from './levelCheck';
import { leadTrack } from './stackVocal';
import { fitMenu } from './voiceFit';
import { isVocalTuner, openVocal, presetOps, VOCAL_PRESETS, type VocalPreset } from './vocalChain';
import { voiceForSetup as voice } from './voices';
import { notify } from './notice';
import { allocId, plain, rawOf, S, setTransport } from './store';
import { setU, U, type MenuItem } from './ui';

interface Sound {
  name: string;
  /** Lyric preset (catalog name); without one the voice is not tuned. */
  lyric?: string;
  /** Saturator preset after it (catalog name), for the gritty ones. */
  grit?: string;
  /** Sung over or under a lead, not the lead itself. */
  extra?: boolean;
}
/** The sounds offered, all heard live. The ones that tune use Lyric in its Tune mode (its Voice mode adds too much delay to
 *  rap along to: "Choir Stack", "Rage Stack" and the like go on a finished take). `vocal_tuning.rs` reads this list and
 *  holds each to under 10 ms; one sound per line. */
export const VOCAL_SOUNDS = [
  { name: 'Rage Lead', lyric: 'Rage Lead' },
  { name: 'Blown-out Lead', lyric: 'Blown-out Lead', grit: 'Rap — ziarno' },
  { name: 'Melodic Rap Lead', lyric: 'Melodic Rap Lead' },
  { name: 'Spacious Lead', lyric: 'Spacious Lead' },
  { name: 'Dark Flow', lyric: 'Dark Flow' },
  { name: 'Cold Autotune', lyric: 'Cold Autotune' },
  { name: 'Choir Lead', lyric: 'Choir Lead' },
  { name: 'Natural Rap', lyric: 'Natural Rap' },
  { name: 'Raw Shout', grit: 'Rap — ziarno' },
  { name: 'Rage Ad-lib', lyric: 'Rage Ad-lib', extra: true },
  { name: 'Blown-out Ad-lib', lyric: 'Blown-out Ad-lib', grit: 'Rap — ziarno', extra: true },
  { name: 'Melodic Ad-lib', lyric: 'Melodic Ad-lib', extra: true },
  { name: 'Spacious Ad-lib', lyric: 'Spacious Ad-lib', extra: true },
  { name: 'Tight Double', lyric: 'Tight Double', extra: true },
] as const satisfies readonly Sound[];
export type VocalSound = (typeof VOCAL_SOUNDS)[number]['name'] | null;
const soundOf = (name: VocalSound): Sound | undefined => VOCAL_SOUNDS.find(s => s.name === name);
const COLOR = FAMILY.vocals;
/** The FET compressor's "vocal, up front" preset (catalog name). */
const COMP_PRESET = 'Wokal — z przodu';

/** An effect on one of its presets, by catalog name; null when the engine does not have it. */
function presetFx(type: 'lyric' | 'sat' | 'fet', preset: string, id: Id): Fx | null {
  const cat = S.catalog; if (!cat) return null;
  const i = presetList(cat, type).findIndex(p => p.name === preset);
  return i < 0 ? null : loadPreset(cat, newFx(cat, id, type, S.project.bpm), i, S.project.bpm);
}
/** The Lyric effect of a sound, on the detector that is heard live. */
function lyricFx(sound: VocalSound, id: Id): Fx | null {
  const preset = soundOf(sound)?.lyric, f = preset ? presetFx('lyric', preset, id) : null;
  return f && { ...f, params: { ...f.params, 'tune.detect': 1 } };
}
function gritFx(sound: VocalSound, id: Id): Fx | null {
  const preset = soundOf(sound)?.grit;
  return preset ? presetFx('sat', preset, id) : null;
}

/** The whole chain: compressor, tuner, grit. */
export const chainOf = (sound: VocalSound): Fx[] =>
  [...fitted(presetFx('fet', COMP_PRESET, allocId())), lyricFx(sound, allocId()), gritFx(sound, allocId())].filter(f => f != null);

/** The compressor set for the voice in use, and the de-esser it needs. */
function fitted(comp: Fx | null): Fx[] {
  const v = voice(); if (!comp || !v) return comp ? [comp] : [];
  const out: Fx[] = [{ ...comp, params: { ...comp.params, input: v.compIn, output: v.compOut } }];
  if (v.deessThr != null && S.catalog) {
    const d = newFx(S.catalog, allocId(), 'deess', S.project.bpm);
    out.push({ ...d, params: { ...d.params, ...LIVE_DEESS, thr: v.deessThr } });
  }
  return out;
}
/** As the engine fits it (`voice_fit::live_deess`): no look-ahead, so it is heard without delay. */
const LIVE_DEESS = { range: 10, freq: 5000, mode: 0, look: 0, listen: 0, detect: 1 };
/** What the compressor in the sounds is set to before it is fitted. */
export const compParams = (): Record<string, number> => ({ ...presetFx('fet', COMP_PRESET, 0)?.params });
/** Sets a vocal track that is there already for the voice in use. */
export function refitOps(insert: Insert): Op[] {
  const old = insert.fx.find(f => f.type === 'fet'), v = voice(); if (!old || !v) return [];
  const [comp, deess] = fitted(plain(old)), had = insert.fx.find(f => f.type === 'deess'), at = insert.fx.indexOf(old);
  return [
    { op: 'putFx', insertId: insert.id, fx: comp },
    ...(deess ? [had ? { op: 'putFx', insertId: insert.id, fx: { ...deess, id: had.id } } as Op : { op: 'putFx', insertId: insert.id, fx: deess, index: at + 1 } as Op]
      : had ? [{ op: 'removeFx', fxId: had.id } as Op] : []),
    { op: 'putInsert', insert: { ...plain(insert), eq: { ...eqOf(insert), on: true, hp: v.lowCutHz } } },
  ];
}

/** The grit an earlier sound put there, untouched since. */
const isGrit = (f: Fx) => {
  const cat = S.catalog;
  return f.type === 'sat' && !!cat && VOCAL_SOUNDS.some((s: Sound) => s.grit === presetList(cat, 'sat')[f.preset ?? -1]?.name)
    && !presetInfo(cat, f, S.project.bpm).mod;
};
const hasClips = (p: Project, i: number) => p.clips.some(c => c.track === i);
/** A track nobody has touched: no clips, its default name, no instrument, no group. */
const untouched = (p: Project, i: number) => {
  const tr = p.tracks[i];
  return !hasClips(p, i) && /^(Track|Ścieżka|Spur|Дорожка) \d+$/.test(tr.name) && tr.instrument == null && !tr.grouped && !p.tracks[i + 1]?.grouped && !tr.muted && !tr.solo;
};
/** The armed track, when a take could start on it now: nothing on it yet, and a mixer track of its own. */
function readyTrack(p: Project): { track: Track; insert: Insert } | null {
  const i = p.tracks.findIndex(x => x.arm), track = p.tracks[i];
  if (!track || hasClips(p, i) || track.instrument != null || track.muted) return null;
  const insert = p.inserts.find(m => m.id === track.insert);
  const alone = p.tracks.every(x => x.id === track.id || x.insert !== track.insert) && !p.channels?.some(c => c.insert === track.insert);
  return insert && insert.id !== 0 && !insert.muted && alone ? { track, insert } : null;
}
function freshName(p: Project): string {
  const base = t('d.vrec.track'), used = new Set(p.tracks.map(x => x.name));
  if (!used.has(base)) return base;
  let n = 2; while (used.has(`${base} ${n}`)) n++;
  return `${base} ${n}`;
}

/** Another sound on a mixer track that has one: each part takes the place of the one before it, every other effect stays. */
function swapOps(insert: Insert, sound: VocalSound): Op[] {
  // each part of the sound replaces the one of the sound before it
  const old = insert.fx.find(isVocalTuner), oldGrit = insert.fx.find(isGrit);
  const lyric = lyricFx(sound, old?.id ?? allocId()), grit = gritFx(sound, oldGrit?.id ?? allocId());
  const ops: Op[] = [];
  let fx = insert.fx.map(f => f.id);
  const put = (next: Fx | null, was: Fx | undefined, at: number) => {
    if (next) ops.push({ op: 'putFx', insertId: insert.id, fx: next, index: was ? fx.indexOf(was.id) : at });
    else if (was) ops.push({ op: 'removeFx', fxId: was.id });
    if (next && !was) fx.splice(at, 0, next.id);
    else if (!next && was) fx = fx.filter(id => id !== was.id);
  };
  put(lyric, old, 0);
  put(grit, oldGrit, lyric ? fx.indexOf(lyric.id) + 1 : 0);
  return ops;
}

/** The edits of the set-up (one undo step), and the track it records on. */
export function vocalOps(sound: VocalSound): { ops: Op[]; name: string } {
  const p = rawOf(S.project), ready = readyTrack(p);
  // armed and empty (a new song's Vocal track, or another sound picked before recording): it takes
  // the sound, in front of the effects already there
  if (ready) {
    const { insert, track } = ready;
    if (!insert.fx.length) return { ops: chainOf(sound).map((fx, index) => ({ op: 'putFx', insertId: insert.id, fx, index })), name: track.name };
    return { ops: swapOps(insert, sound), name: track.name };
  }
  const name = freshName(p), at = p.tracks.findIndex((_, i) => untouched(p, i));
  const track = at < 0 ? newTrack(allocId(), p.tracks.length) : plain(p.tracks[at]);
  // the track's own mixer track when only it plays there, else a free one
  const alone = { ...p, tracks: p.tracks.filter(x => x.id !== track.id) };
  const own = freeInserts(alone).find(m => m.id === track.insert);
  const made = own ? { ...plain(own), name, color: COLOR } : routeNewChannels(p, [{ name, color: COLOR }], allocId).inserts[0];
  const insert: Insert = { ...plain(made), fx: [], eq: { ...eqOf(made), on: true, hp: voice()?.lowCutHz ?? 90 } };
  return {
    name,
    ops: [
      { op: 'putInsert', insert },
      ...chainOf(sound).map(fx => ({ op: 'putFx', insertId: insert.id, fx }) as Op),
      ...p.tracks.filter(x => x.arm && x.id !== track.id).map(x => ({ op: 'putTrack', track: { ...plain(x), arm: false } }) as Op),
      { op: 'putTrack', track: { ...track, name, color: COLOR, insert: insert.id, arm: true } },
    ],
  };
}

/** Sets up a vocal track with `sound` (null = no tuning) and gets it ready: Record or Space starts the take. */
export async function recordVocals(sound: VocalSound) {
  if (!S.catalog) return;
  // Record on a running song would punch in at once, before the singer is ready
  if (U.playing || U.patPlaying) await stop();
  switchMode(false);
  const { ops, name } = vocalOps(sound);
  if (!await commit(ops, t('d.vrec.undo'))) return;
  const tr = rawOf(S.project).tracks.find(x => x.arm);
  if (tr) setU('mixSel', tr.insert);
  await prepareVocalTransport(name, sound);
}

/** Explicit, user-reviewed microphone setup for a lane already armed by the caller.
 * A failed device open rolls the transport back; the prepared lane remains undoable. */
export async function prepareVocalTransport(name: string, sound: VocalSound = null): Promise<boolean> {
  // The native engine only opens a mic on this transport request. Its returned transport
  // can be armed even if opening the device failed, and the cached audio status is stale.
  // Keep the prepared track, but restore exactly the transport fields this request changed.
  const { rec, recAudio, recSource, monitor } = S.transport;
  const before = { rec, recAudio, recSource, monitor };
  const settings = { label: t('d.vrec.mic'), act: openAudioSettings };
  const restore = async () => {
    try { setTransport(await be().transportSet(before)); }
    catch (e) {
      // A failed RPC may already have changed the engine. Read its actual state rather
      // than pretending the restore succeeded; the settings button remains available.
      try { setTransport((await be().getState()).transport); } catch { /* transport status unknown */ }
      notify(t('d.act.err', { err: String(e) }), [settings], 12000);
    }
  };
  if (warnIfNoAudio()) return false;
  try {
    const ready = await be().transportSet({ rec: true, recAudio: true, recSource: -1, monitor: true });
    setTransport(ready);
    if (!ready.rec || !ready.monitor || !ready.recAudio || ready.recSource !== -1) {
      await restore();
      notify(t('d.lvl.none'), [settings], 12000);
      return false;
    }
    const status = await refreshAudioStatus();
    if (warnIfNoAudio()) { await restore(); return false; }
    const lost = status?.inputError;
    if (!status || lost || status.inputChannels < 1) {
      await restore();
      notify(lost ? t('d.audio.inputLost', { err: lost }) : t('d.lvl.none'), [settings], 12000);
      return false;
    }
  } catch (e) {
    await restore();
    notify(t('d.act.err', { err: String(e) }), [settings], 12000);
    return false;
  }
  recordStartsTake();
  // one tip at a time: headphones that lag spoil the take, a missing key only the tuning
  const tip = bluetoothAdvice() ?? (soundOf(sound)?.lyric && S.project.key == null ? t('d.vrec.noKey') : null);
  notify(t('d.vrec.ready', { name }) + (tip ? ' ' + tip : ''), [{ label: t('d.lvl.btn'), act: () => void checkLevel() }, settings], 15000);
  return true;
}

/** The vocal picked by hand in the Vocal window (track id); null: the one the app finds. */
const [picked, setPicked] = createSignal<Id | null>(null);
export { setPicked as pickVocal };
type Vocal = { track: Track; insert: Insert; sung: boolean };
/** Every vocal of the song: a track with a mixer track of its own that was set up for a voice, is armed for one, or is named so. */
export function vocalTracks(p: Project = rawOf(S.project)): Vocal[] {
  return p.tracks.flatMap((track, i) => {
    const insert = p.inserts.find(m => m.id === track.insert); if (!insert || insert.id === 0 || track.instrument != null) return [];
    const sung = p.clips.some(c => c.track === i && (c.kind === 'audio' || c.kind === 'comp'));
    const voiceFx = insert.fx.some(f => f.type === 'lyric' || isGrit(f)), named = [t('d.vrec.track'), 'Vocal', t('d.stk.double'), t('d.stk.adlib')].some(n => track.name.startsWith(n));
    return track.arm || voiceFx || (named && (sung || insert.fx.length > 0)) ? [{ track, insert, sung }] : [];
  });
}
/** The recorded vocal a new sound goes to: the one picked, the selected track's, else the lead's. */
export function recordedVocal(p: Project = rawOf(S.project)): Vocal | null {
  const all = vocalTracks(p).filter(v => v.sung), lead = p.tracks[leadTrack(p)];
  return all.find(v => v.track.id === picked()) ?? all.find(v => v.insert.id === U.mixSel) ?? all.find(v => v.track.id === lead?.id) ?? all[0] ?? null;
}
/** The vocal the Vocal window works on: a picked one, else a recorded one, else the one armed to record. */
export function vocalTarget(p: Project = rawOf(S.project)): Vocal | null {
  const all = vocalTracks(p);
  return all.find(v => v.track.id === picked()) ?? recordedVocal(p) ?? all.find(v => v.track.arm) ?? all[0] ?? null;
}
/** Sets up a vocal track with a whole chain on it and gets it ready to record. */
export async function recordWith(p: VocalPreset) {
  await recordVocals(null);
  const tr = rawOf(S.project).tracks.find(x => x.arm), m = tr && rawOf(S.project).inserts.find(x => x.id === tr.insert);
  if (m && m.id !== 0) await commit(presetOps(m, p, false), t('d.vrec.undo'));
}

/** The menu of the microphone button: one item per sound, leads first. */
export function vocalMenu(): MenuItem[] {
  const has = (type: 'lyric' | 'sat', preset?: string) => !preset || presetList(S.catalog, type).some(p => p.name === preset);
  const items = (extra: boolean) => VOCAL_SOUNDS.filter((s: Sound) => !!s.extra === extra && has('lyric', s.lyric) && has('sat', s.grit))
    .map((s: Sound): MenuItem => ({ t: 'item', label: tName(s.name), title: t(s.lyric ? 'd.vrec.soundTip' : 'd.vrec.rawTip'), act: () => void recordVocals(s.name as VocalSound) }));
  const whole = (group: string) => VOCAL_PRESETS.filter(p => p.group === group).map((p): MenuItem => ({ t: 'item', label: p.name, title: p.desc, act: () => void recordWith(p) }));
  return [
    // a take is there: its sound comes first, so nobody has to sing again
    ...(vocalTarget() ? [{ t: 'item', label: t('d.voc.open'), title: t('d.vrec.changeTip'), act: openVocal } as MenuItem, { t: 'sep' } as MenuItem] : []),
    { t: 'title', label: t('d.vrec.title') },
    { t: 'sub', label: t('d.voc.gUnder'), items: whole('underground') },
    { t: 'sub', label: t('d.voc.gInd'), items: whole('industry') },
    { t: 'item', label: t('d.vrec.clean'), title: t('d.vrec.cleanTip'), act: () => void recordVocals(null) },
    { t: 'sub', label: t('d.voc.gLight'), items: items(false) },
    { t: 'sub', label: t('d.vrec.extras'), items: items(true) },
    { t: 'sep' },
    ...fitMenu(),
    { t: 'item', label: t('d.lvl.btn'), title: t('d.lvl.tip'), act: () => void checkLevel() },
    { t: 'item', label: t('d.vrec.mic'), act: openAudioSettings },
  ];
}
