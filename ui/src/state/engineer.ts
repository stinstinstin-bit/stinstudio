// "Engineer": one press mixes the vocal. It listens to every line on the lead's track, evens them out,
// compresses, softens S sounds, tunes when the sound does not already, adds a little room and a
// limiter. The recordings and the vocal sound stay as they are, so it can be pressed again any time.
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { play, stop, undo } from './actions';
import { enqueue, resync } from './edit';
import { notify } from './notice';
import { leadTrack } from './stackVocal';
import { rawOf, S } from './store';
import { setU, U } from './ui';

let busy = false;
export async function engineer() {
  if (busy) return;
  const p = rawOf(S.project), at = leadTrack(p), recorded = (track: number) => p.clips.filter(c => c.track === track && !c.muted && (c.kind === 'audio' || c.kind === 'comp'));
  const lead = at < 0 ? undefined : recorded(at)[0];
  if (!lead) return notify(t('d.stk.noLead'));
  busy = true;
  if (U.playing || U.patPlaying) await stop();
  // the beat, when it is one file: how loud the voice should stand in it
  const beat = p.clips.filter(c => c.kind === 'audio' && c.track !== at && !c.muted && (p.sources.find(s => s.id === c.ref)?.dur ?? 0) > 30).sort((a, b) => b.len - a.len)[0];
  notify(t('d.eng.go'), [], 60000);
  try {
    const r = await enqueue(() => be().engineer({ clipId: lead.id, beatClipId: beat?.id, label: t('d.eng.btn') }));
    await resync();
    setU('mixSel', r.insertId);
    notify(t('d.eng.done'), [
      { label: t('d.redo.hear'), act: () => void play(Math.max(0, lead.start)) },
      { label: t('d.beat.undo'), act: () => void undo() },
    ], 20000);
  } catch (e) { notify(t('d.act.err', { err: String(e).replace(/^Error: /, '') }), [], 15000); void resync(); }
  busy = false;
}
