// Instrument tracks on the Playlist (Ableton style), the actions: an instrument put on a track, a
// note clip started on one, a clip's notes opened in the Piano roll. The ops are lib/instrumentTracks.
import type { Channel, Clip, Id, Op } from '../api/types';
import { t } from '../lib/i18n';
import { newTrack } from '../lib/clipOps';
import { asInstrumentTrack, newNoteClipOps, trackInstrument } from '../lib/instrumentTracks';
import { routeNewChannels } from '../lib/mixer';
import { barBeatsAt, compiledSig } from '../lib/signatures';
import { commit } from './edit';
import { chanOp, openRoll, selectChannel, setCurPattern } from './pattern';
import { allocId, plain, rawOf, S } from './store';
import { say, setU } from './ui';

/**
 * Channel `made` (not in the song yet) becomes the instrument of track `ti` (a new track after the
 * last one when `ti` is past the end): the track takes its name and colour, and both play through
 * one mixer track (the track's own, or a free one when it has none). `then`: ops that must follow
 * the channel (Pulse's kit). One undo step. Returns the channel's id.
 */
export function putInstrumentOnTrack(made: Channel, ti: number, then: Op[] = []): Id {
  const p = rawOf(S.project);
  const ops: Op[] = [];
  let track = p.tracks[ti];
  if (!track) {
    track = newTrack(allocId(), p.tracks.length);
    ti = p.tracks.length;
  }
  let insert = track.insert;
  if (!insert) {
    const plan = routeNewChannels(p, [made], allocId);
    ops.push(...plan.inserts.map(m => ({ op: 'putInsert', insert: m }) as Op));
    insert = plan.ids[0];
  }
  ops.push(chanOp(made, { insert }), ...then, { op: 'putTrack', track: asInstrumentTrack(plain(track), made, insert) });
  void commit(ops, t('a.it.putUndo', { name: made.name }));
  selectChannel(made.id);
  say(t('a.it.putSay', { name: made.name }));
  return made.id;
}

/**
 * Channel `chId` (already in the song: Chop's, made from a file) becomes the instrument of track
 * `ti` (a new track past the last one): as `putInstrumentOnTrack`, one mixer track for both.
 */
export function adoptOnTrack(chId: Id, ti: number) {
  const p = rawOf(S.project);
  const ch = p.channels?.find(c => c.id === chId);
  if (!ch) return;
  const ops: Op[] = [];
  let track = p.tracks[ti];
  if (!track) {
    track = newTrack(allocId(), p.tracks.length);
    ti = p.tracks.length;
  }
  let insert = ch.insert || track.insert;
  if (!insert) {
    const plan = routeNewChannels(p, [ch], allocId);
    ops.push(...plan.inserts.map(m => ({ op: 'putInsert', insert: m }) as Op));
    insert = plan.ids[0];
  }
  if (ch.insert !== insert) ops.push(chanOp(plain(ch), { insert }));
  ops.push({ op: 'putTrack', track: asInstrumentTrack(plain(track), ch, insert) });
  void commit(ops, t('a.it.putUndo', { name: ch.name }));
  say(t('a.it.putSay', { name: ch.name }));
}

/** An empty note clip on instrument track `ti` at `start` (one bar); with `open`, its notes open in the Piano roll. */
export function newNoteClip(ti: number, start: number, open = true) {
  const ch = trackInstrument(S.project, ti);
  if (ch == null) return;
  const bar = barBeatsAt(compiledSig(S.project.sigPoints), start);
  const { ops, clip } = newNoteClipOps(rawOf(S.project), ti, start, bar, bar, { pattern: allocId(), clip: allocId() });
  void commit(ops, t('a.it.clipUndo'));
  setU('sel', [clip.id]);
  if (open) openNoteClip(clip);
  else say(t('a.it.clipSay'));
}

/** The notes of an instrument track's clip in the Piano roll, playing the track's instrument. */
export function openNoteClip(c: Clip) {
  const ch = trackInstrument(S.project, c.track);
  if (ch == null || c.kind !== 'pat') return;
  setCurPattern(c.ref, true);
  openRoll(ch);
}
