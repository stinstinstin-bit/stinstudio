// Recording one line again: the song plays in from before it, only the line is recorded, and it stops
// by itself. The old take stays under the new one (take lanes), so nothing is ever lost.
import { be } from '../api/backend';
import type { Clip } from '../api/types';
import { takeAt, takeSeconds } from '../lib/comp';
import { fmtPos } from '../lib/format';
import { t } from '../lib/i18n';
import { lineAt } from '../lib/phrase';
import { barBeatsAt, compiledSig } from '../lib/signatures';
import { tempoClock } from '../lib/tempoLane';
import type { TimeRange } from '../lib/timeRange';
import { play, recordStartsTake, setRedoSelected, switchMode, undo } from './actions';
import { warnIfNoAudio } from './audioWatch';
import { compById } from './comp';
import { commit } from './edit';
import { notify } from './notice';
import { getPeaks } from './peaks';
import { plain, rawOf, S, setTransport } from './store';
import { markPlayCmd } from './telemetry';
import { say, setU, U } from './ui';

export interface Spot { track: number; a: number; b: number }
/** The song is heard for at least this long before the line. */
const LEAD_S = 2;

const recorded = (track: number, r: Pick<TimeRange, 'a' | 'b'>, kinds: Clip['kind'][]) =>
  S.project.clips.some(c => c.track === track && kinds.includes(c.kind) && c.start < r.b && c.start + c.len > r.a);
/** The track the selected time is recorded on: the armed one, one with takes, else one with audio (`sure`: not that, it may be the beat). */
function targetOf(r: TimeRange, sure: boolean): Spot | null {
  const tracks = Array.from({ length: r.t1 - r.t0 + 1 }, (_, i) => r.t0 + i).filter(i => S.project.tracks[i]);
  const track = tracks.find(i => S.project.tracks[i].arm) ?? tracks.find(i => recorded(i, r, ['comp'])) ?? (sure ? undefined : tracks.find(i => recorded(i, r, ['audio'])));
  return track == null || r.b - r.a < 1 / 16 ? null : { track, a: r.a, b: r.b };
}
/** What "Record again" on the selected time records; null hides the button. */
export const redoTarget = (): Spot | null => (U.timeSel ? targetOf(U.timeSel, false) : null);

setRedoSelected(() => {
  const s = U.timeSel && S.transport.recAudio && S.transport.recSource < 0 ? targetOf(U.timeSel, true) : null;
  if (s) void redoPart(s);
  return !!s;
});

export async function redoPart(s: Spot) {
  const tr = rawOf(S.project).tracks[s.track]; if (!tr || warnIfNoAudio()) return;
  switchMode(false);
  const was = { rec: S.transport.rec };
  if (!tr.arm && !await commit(rawOf(S.project).tracks.flatMap((x, i) => (i === s.track || x.arm ? [{ op: 'putTrack' as const, track: { ...plain(x), arm: i === s.track } }] : [])), t('d.redo.undo'))) return;
  const sig = compiledSig(S.project.sigPoints), clock = tempoClock(S.project.tempoPoints, S.project.bpm);
  const lead = Math.max(barBeatsAt(sig, s.a), s.a - clock.beatAt(Math.max(0, clock.secondsAt(s.a) - LEAD_S)));
  const sources = S.project.sources.length;
  try {
    setTransport(await be().transportSet({ rec: true, recAudio: true, recSource: -1 })); // hearing yourself stays as you set it
    markPlayCmd();
    await be().redoSpot(s.track, s.a, s.b, lead);
    markPlayCmd(); setU('playing', true); setTransport({ playing: true });
  } catch (e) { setU('playing', false); setTransport(await be().transportSet(was)); say(t('d.act.err', { err: String(e) })); return; }
  notify(t('d.redo.go', { name: tr.name, a: fmtPos(s.a, sig), b: fmtPos(s.b, sig) }), [], 6000);
  await stopped(() => S.project.sources.length !== sources);
  // as it was before; Record left on starts a take with the next press again
  setTransport(await be().transportSet(was));
  if (was.rec) recordStartsTake();
  setU('start', s.a);
  if (S.project.sources.length === sources) return; // stopped before the line
  notify(t('d.redo.done'), [
    { label: t('d.redo.hear'), act: () => void play(Math.max(0, s.a - lead)) },
    { label: t('d.redo.again'), act: () => void redoPart(s) },
    { label: t('d.redo.old'), act: () => void undo() },
  ], 20000);
}
/** Resolves when the song has stopped and the take has `arrived` (or a second passed without one). */
const stopped = (arrived: () => boolean) => new Promise<void>(done => {
  let left = 13;
  const iv = setInterval(() => { if (!U.playing && (arrived() || !--left)) { clearInterval(iv); done(); } }, 80);
});

/** Records the line around `beat` of an audio or take clip again: from pause to pause. */
export function redoLineAt(c: Clip, beat: number) {
  const s = lineOf(c, beat);
  setU({ timeSel: { a: s.a, b: s.b, t0: c.track, t1: c.track }, sel: [] });
  return redoPart(s);
}
function lineOf(c: Clip, beat: number): Spot {
  const p = rawOf(S.project), clock = tempoClock(p.tempoPoints, p.bpm), bar = barBeatsAt(compiledSig(p.sigPoints), beat);
  const end = c.start + c.len, sec = (b: number) => clock.secondsAt(b) - clock.secondsAt(c.start);
  // without a waveform to read, or with nothing sung there: the bar
  const a0 = Math.max(c.start, Math.floor(beat / bar) * bar), whole: Spot = { track: c.track, a: a0, b: Math.min(end, a0 + bar) };
  if (c.kind === 'audio' && (c.rev || c.warp?.length)) return whole;
  let ref = c.ref, zero = c.offset * clock.secondsPerBeat(c.start), k = c.stretch ?? 1, from = c.start, to = end;
  if (c.kind === 'comp') {
    const comp = compById(c.ref), id = comp && takeAt(c, comp, c.offset + beat - c.start), take = comp?.takes.find(x => x.id === id);
    if (!take) return whole;
    const at = c.start - c.offset + take.start;
    ref = take.ref; k = 1; from = Math.max(c.start, at); to = Math.min(end, at + take.len);
    zero = takeSeconds(c, take, p.bpm, p.tempoPoints)[0] - sec(at);
  }
  const src = p.sources.find(s => s.id === ref), pk = src && getPeaks(ref);
  if (!pk) return whole;
  const r = lineAt(pk, src.dur, (zero + sec(beat)) / k, Math.max(0, (zero + sec(from)) / k), Math.min(src.dur, (zero + sec(to)) / k));
  if (!r) return whole;
  const beatOf = (s: number) => clock.beatAt(clock.secondsAt(c.start) + s * k - zero);
  return { track: c.track, a: Math.max(from, beatOf(r[0])), b: Math.min(to, beatOf(r[1])) };
}
