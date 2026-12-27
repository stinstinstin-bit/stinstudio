// A beat dropped into a blank song: the song takes its tempo and key, so the grid lines up and the
// live tuning snaps to the right notes. One undo step, and the notice says what was set.
import { be } from '../api/backend';
import type { Op } from '../api/types';
import { t } from '../lib/i18n';
import { TOTAL } from '../lib/clipOps';
import * as A from './actions';
import { commit } from './edit';
import { notify } from './notice';
import { plain, rawOf, S } from './store';
import { keyName, setKeyOp } from './songKey';

/** Shorter files are loops and hits: those fit themselves to the song, not the song to them. */
const BEAT_S = 30;
/** Nothing placed or written yet, and no tempo changes drawn. */
export function blankSong(): boolean {
  const p = rawOf(S.project);
  return !p.clips.length && !p.tempoPoints?.length && p.patterns.every(x => !x.notes.length);
}

export async function followBeat(clipId: number) {
  const find = () => rawOf(S.project).clips.find(c => c.id === clipId && c.kind === 'audio');
  const first = find(), src = first && S.project.sources.find(s => s.id === first.ref);
  if (!first || !src || src.dur < BEAT_S) return;
  const bpm0 = S.project.bpm;
  const r = await be().musicAnalyze({ clipId }).catch(() => null);
  const c = find();
  // the answer takes seconds: a song changed by hand meanwhile stays as it is
  if (!r || !c || S.project.bpm !== bpm0 || c.start !== first.start || c.len !== first.len) return;
  const ops: Op[] = [], what: string[] = [];
  if (r.tempo && r.tempo.confidence >= 0.3) {
    // released beats run at whole tempos: a hair off is the measurement
    const near = Math.round(r.tempo.bpm), bpm = Math.abs(near - r.tempo.bpm) < 0.15 ? near : Math.round(r.tempo.bpm * 100) / 100;
    const k = bpm / bpm0;
    if (Math.abs(k - 1) > 1e-6) ops.push({ op: 'setBpm', bpm }, { op: 'putClips', clips: [{ ...plain(c), offset: c.offset * k, len: Math.min(c.len * k, TOTAL - c.start) }] });
    what.push(`${bpm} BPM`);
  }
  if (r.key && r.key.confidence >= 0.3 && S.project.key == null) {
    const scale = r.key.minor ? 2 : 1;
    ops.push(setKeyOp(r.key.root, scale));
    what.push(keyName({ root: r.key.root, scale }));
  }
  if (!ops.length || !await commit(ops, t('d.beat.label'))) return;
  notify(t('d.beat.set', { what: what.join(', ') }), [{ label: t('d.beat.undo'), act: () => void A.undo() }], 12000);
}
