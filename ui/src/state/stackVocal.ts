// "Double" and "Ad-lib": a new lane right under the lead, with the sound that goes with the lead's,
// panned and quieter, armed and ready. Record or Space takes it from the start of the line.
import { FAMILY } from '../lib/color';
import type { Insert, Op, Project } from '../api/types';
import { newTrack } from '../lib/clipOps';
import { t } from '../lib/i18n';
import { routeNewChannels } from '../lib/mixer';
import { eqOf } from '../lib/stripEq';
import { groupSpan, isSub, leads, reorderTrackOps } from '../lib/trackGroups';
import { presetList } from '../lib/presets';
import { recordStartsTake, setTransportFlag, stop, switchMode } from './actions';
import { warnIfNoAudio } from './audioWatch';
import { commit } from './edit';
import { notify } from './notice';
import { allocId, plain, rawOf, S } from './store';
import { setU, U } from './ui';
import { chainOf, type VocalSound } from './vocalRec';

export type Stack = 'double' | 'adlib';
/** The ad-lib sound that goes with a lead's tuner preset. */
const ADLIB: Record<string, VocalSound> = {
  'Rage Lead': 'Rage Ad-lib', 'Blown-out Lead': 'Blown-out Ad-lib', 'Melodic Rap Lead': 'Melodic Ad-lib', 'Choir Lead': 'Melodic Ad-lib', 'Spacious Lead': 'Spacious Ad-lib', 'Dark Flow': 'Spacious Ad-lib',
};
/** dB under the lead, and how far to the side. */
const PLACE: Record<Stack, { db: number; pan: number }> = { double: { db: -7, pan: 0.55 }, adlib: { db: -4, pan: 0.3 } };
/** A fader position `db` lower (the fader's law is a cube). */
const lower = (vol: number, db: number) => vol * 10 ** (db / 60);
const hasAudio = (p: Project, i: number) => p.clips.some(c => c.track === i && (c.kind === 'audio' || c.kind === 'comp'));

/** The lead: the armed track with something recorded on it, else the last vocal lane that has. A lane made here leads to its own lead. */
export function leadTrack(p: Project = rawOf(S.project)): number {
  const arm = p.tracks.findIndex((x, i) => x.arm && hasAudio(p, i));
  let i = arm >= 0 ? arm : p.tracks.reduce((last, x, k) => (hasAudio(p, k) && p.inserts.find(m => m.id === x.insert)?.fx.some(f => f.type === 'lyric') ? k : last), -1);
  const stacked = (k: number) => [t('d.stk.double'), t('d.stk.adlib')].some(n => p.tracks[k]?.name.startsWith(n));
  while (i > 0 && stacked(i)) i--;
  return i;
}

export function stackOps(kind: Stack): { ops: Op[]; name: string } | null {
  const p = rawOf(S.project), at = leadTrack(p), lead = p.tracks[at]; if (!lead) return null;
  const from = p.inserts.find(m => m.id === lead.insert)!, base = t(kind === 'double' ? 'd.stk.double' : 'd.stk.adlib');
  const mine = p.tracks.filter(x => x.name.startsWith(base)).length, name = mine ? `${base} ${mine + 1}` : base;
  const tuner = from.fx.find(f => f.type === 'lyric'), sound = tuner && S.catalog ? presetList(S.catalog, 'lyric')[tuner.preset ?? -1]?.name : undefined;
  const made = routeNewChannels(p, [{ name, color: FAMILY.vocals }], allocId).inserts[0], place = PLACE[kind];
  // one to the left, the next to the right
  const insert: Insert = { ...plain(made), vol: lower(from.id === 0 ? made.vol : from.vol, place.db), pan: mine % 2 ? place.pan : -place.pan, fx: [], eq: { ...eqOf(made), on: true, hp: 140 } };
  // a double is tuned as tight as it goes so it sticks to the lead; without a tuned lead neither is tuned
  const fx = chainOf(!tuner ? null : kind === 'double' ? 'Tight Double' : ADLIB[sound ?? ''] ?? 'Melodic Ad-lib');
  const track = { ...newTrack(allocId(), p.tracks.length), name, color: FAMILY.vocals, insert: insert.id, arm: true, h: lead.h };
  const quiet = p.tracks.map(x => (x.arm ? { ...plain(x), arm: false } : x)), all = { ...p, tracks: [...quiet, track], inserts: [...p.inserts, insert] };
  // right under the lead and what was stacked on it before
  let below = at + 1;
  while (below < p.tracks.length && [t('d.stk.double'), t('d.stk.adlib')].some(n => p.tracks[below].name.startsWith(n))) below++;
  if (leads(p.tracks, at)) below = Math.max(below, groupSpan(p.tracks, at)[1] + 1);
  const n = p.tracks.length, order = [...Array(below).keys(), n, ...Array.from({ length: n - below }, (_, k) => below + k)];
  const sub = below < n && isSub(p.tracks, below), grouped = order.map(k => (k === n ? sub : isSub(p.tracks, k)));
  return { name, ops: [
    { op: 'putInsert', insert }, ...fx.map(f => ({ op: 'putFx', insertId: insert.id, fx: f }) as Op),
    ...p.tracks.filter(x => x.arm).map(x => ({ op: 'putTrack', track: { ...plain(x), arm: false } }) as Op),
    { op: 'putTrack', track }, ...reorderTrackOps(all, order, grouped),
  ] };
}

export async function stackVocal(kind: Stack) {
  if (U.playing || U.patPlaying) await stop();
  switchMode(false);
  const s = stackOps(kind);
  if (!s) return notify(t('d.stk.noLead'));
  if (!await commit(s.ops, s.name)) return;
  const tr = rawOf(S.project).tracks.find(x => x.arm); if (tr) setU('mixSel', tr.insert);
  if (warnIfNoAudio()) return;
  if (!S.transport.rec) await setTransportFlag('rec', true);
  recordStartsTake();
  notify(t('d.stk.ready', { name: s.name }), [], 10000);
}
