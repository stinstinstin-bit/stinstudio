// Instrument tracks on the Playlist (Ableton style), the actions: an instrument put on a track, a
// note clip started on one, a clip's notes opened in the Piano roll. The ops are lib/instrumentTracks.
import type { Channel, Clip, Id, Op } from '../api/types';
import { t } from '../lib/i18n';
import { newTrack } from '../lib/clipOps';
import { asInstrumentTrack, trackInstrument } from '../lib/instrumentTracks';
import { applyAll } from '../lib/applyOps';
import { routeNewChannels } from '../lib/mixer';
import { barBeatsAt, compiledSig, snapToBar } from '../lib/signatures';
import { asTrackSound } from '../lib/slideBass';
import { LaneGesture } from '../lib/timelineNotes';
import { commit } from './edit';
import { chanOp, openRoll, selectChannel, setCurPattern } from './pattern';
import { allocId, plain, rawOf, S } from './store';
import { say } from './ui';

/**
 * Channel `made` (not in the song yet) becomes the instrument of track `ti` (a new track after the
 * last one when `ti` is past the end): the track takes its name and colour, and both play through
 * one mixer track (the track's own, or a free one when it has none). `then`: ops that must follow
 * the channel (Pulse's kit). One undo step. Returns the channel's id.
 */
export function putInstrumentOnTrack(made: Channel, ti: number, then: Op[] = []): Id {
  const p = rawOf(S.project);
  made = asTrackSound(made);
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
 * A sound dropped on track `ti` (a new track past the last one) at `beat`: `made`, a sampler that is not
 * in the song yet, becomes that track's sound and plays there once, ready for more hits. One undo step.
 */
export function putSoundOnTrack(made: Channel, ti: number, beat: number) {
  const p = rawOf(S.project), ops: Op[] = [];
  const source = made.kind === 'sample' ? made.source : null;
  made = asTrackSound(made, p.sources.find(s => s.id === source));
  let track = p.tracks[ti];
  if (!track) { track = newTrack(allocId(), p.tracks.length); ti = p.tracks.length; }
  let insert = track.insert;
  if (!insert) {
    const plan = routeNewChannels(p, [made], allocId);
    ops.push(...plan.inserts.map(m => ({ op: 'putInsert', insert: m }) as Op));
    insert = plan.ids[0];
  }
  ops.push(chanOp(made, { insert }), { op: 'putTrack', track: asInstrumentTrack(plain(track), made, insert) });
  const sig = compiledSig(p.sigPoints), len = barBeatsAt(sig, beat + 1e-6), start = snapToBar(sig, Math.max(0, beat - len / 2 + 1e-6));
  ops.push(...new LaneGesture(applyAll(p, ops), ti, () => ({ start: Math.min(start, beat), len }), allocId).ops({ add: [{ beat, len: 0.25, note: { ch: made.id } }] }));
  void commit(ops, t('a.it.putUndo', { name: made.name }));
  selectChannel(made.id);
  say(t('a.it.soundSay', { name: made.name }));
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

/** The notes of an instrument track's clip in the Piano roll, playing the track's instrument. */
export function openNoteClip(c: Clip) {
  const ch = trackInstrument(S.project, c.track);
  if (ch == null || c.kind !== 'pat') return;
  setCurPattern(c.ref, true);
  openRoll(ch);
}
