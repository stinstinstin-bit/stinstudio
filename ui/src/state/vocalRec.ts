// "Record vocals": one click from an open song to a microphone that is armed, tuned and heard. A
// playlist track through its own mixer track with Lyric on a rap preset (its Live detector, which
// monitoring keeps running), armed, Record on, monitoring on. An armed empty track is used as it
// is; else a new one is set up, with a low cut and a compressor too. The take itself is recorded clean, so the sound can be changed afterwards.
import { FAMILY } from '../lib/color';
import { be } from '../api/backend';
import type { Fx, Id, Insert, Op, Project, Track } from '../api/types';
import { newTrack } from '../lib/clipOps';
import { t, tName } from '../lib/i18n';
import { freeInserts, routeNewChannels } from '../lib/mixer';
import { loadPreset, newFx, presetList } from '../lib/presets';
import { eqOf } from '../lib/stripEq';
import { recordStartsTake, stop, switchMode } from './actions';
import { audioStatus, bluetoothAdvice, openAudioSettings, warnIfNoAudio } from './audioWatch';
import { commit } from './edit';
import { notify } from './notice';
import { allocId, plain, rawOf, S, setTransport } from './store';
import { say, setU, U, type MenuItem } from './ui';

/** Lyric presets offered, by catalog name: the ones that tune (Voice presets add too much delay to hear live). */
export const VOCAL_SOUNDS = ['Rage Lead', 'Melodic Rap Lead', 'Dark Flow', 'Rage Ad-lib'] as const;
export type VocalSound = (typeof VOCAL_SOUNDS)[number] | null;
const COLOR = FAMILY.vocals;
/** The FET compressor's "vocal, up front" preset (catalog name). */
const COMP_PRESET = 'Wokal — z przodu';

/** The Lyric effect of a sound, on the detector that is heard live. */
function lyricFx(sound: Exclude<VocalSound, null>, id: Id): Fx | null {
  const cat = S.catalog; if (!cat) return null;
  const i = presetList(cat, 'lyric').findIndex(p => p.name === sound);
  if (i < 0) return null;
  const f = loadPreset(cat, newFx(cat, id, 'lyric', S.project.bpm), i, S.project.bpm);
  return { ...f, params: { ...f.params, 'tune.detect': 1 } };
}

/** The whole chain: compressor, then the tuner. */
function chain(sound: VocalSound): Fx[] {
  const cat = S.catalog; if (!cat) return [];
  const i = presetList(cat, 'fet').findIndex(p => p.name === COMP_PRESET);
  const comp = newFx(cat, allocId(), 'fet', S.project.bpm);
  const tune = sound && lyricFx(sound, allocId());
  return [i > 0 ? loadPreset(cat, comp, i, S.project.bpm) : comp, ...(tune ? [tune] : [])];
}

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

/** The edits of the set-up (one undo step), and the track it records on. */
export function vocalOps(sound: VocalSound): { ops: Op[]; name: string } {
  const p = rawOf(S.project), ready = readyTrack(p);
  // armed and empty (a new song's Vocal track, or another sound picked before recording): it takes
  // the sound, in front of the effects already there
  if (ready) {
    const { insert, track } = ready, old = insert.fx.find(f => f.type === 'lyric');
    const put = (fx: Fx, index: number): Op => ({ op: 'putFx', insertId: insert.id, fx, index });
    if (!insert.fx.length) return { ops: chain(sound).map(put), name: track.name };
    const next = sound && lyricFx(sound, old?.id ?? allocId());
    const op: Op | null = next ? put(next, old ? insert.fx.indexOf(old) : 0) : old ? { op: 'removeFx', fxId: old.id } : null;
    return { ops: op ? [op] : [], name: track.name };
  }
  const name = freshName(p), at = p.tracks.findIndex((_, i) => untouched(p, i));
  const track = at < 0 ? newTrack(allocId(), p.tracks.length) : plain(p.tracks[at]);
  // the track's own mixer track when only it plays there, else a free one
  const alone = { ...p, tracks: p.tracks.filter(x => x.id !== track.id) };
  const own = freeInserts(alone).find(m => m.id === track.insert);
  const made = own ? { ...plain(own), name, color: COLOR } : routeNewChannels(p, [{ name, color: COLOR }], allocId).inserts[0];
  const insert: Insert = { ...plain(made), fx: [], eq: { ...eqOf(made), on: true, hp: 90 } };
  return {
    name,
    ops: [
      { op: 'putInsert', insert },
      ...chain(sound).map(fx => ({ op: 'putFx', insertId: insert.id, fx }) as Op),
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
  try {
    setTransport(await be().transportSet({ rec: true, recAudio: true, recSource: -1, monitor: true }));
  } catch (e) { say(t('d.act.err', { err: String(e) })); return; }
  if (warnIfNoAudio()) return;
  const settings = { label: t('d.vrec.mic'), act: openAudioSettings };
  const lost = audioStatus()?.inputError;
  if (lost) { notify(t('d.audio.inputLost', { err: lost }), [settings], 12000); return; }
  recordStartsTake();
  // one tip at a time: headphones that lag spoil the take, a missing key only the tuning
  const tip = bluetoothAdvice() ?? (sound && S.project.key == null ? t('d.vrec.noKey') : null);
  notify(t('d.vrec.ready', { name }) + (tip ? ' ' + tip : ''), [settings], 15000);
}

/** The menu of the microphone button: one item per sound. */
export function vocalMenu(): MenuItem[] {
  const have = new Set(presetList(S.catalog, 'lyric').map(p => p.name));
  return [
    { t: 'title', label: t('d.vrec.title') },
    ...VOCAL_SOUNDS.filter(n => have.has(n)).map((n): MenuItem => ({ t: 'item', label: tName(n), title: t('d.vrec.soundTip'), act: () => void recordVocals(n) })),
    { t: 'item', label: t('d.vrec.clean'), title: t('d.vrec.cleanTip'), act: () => void recordVocals(null) },
    { t: 'sep' },
    { t: 'item', label: t('d.vrec.mic'), act: openAudioSettings },
  ];
}
