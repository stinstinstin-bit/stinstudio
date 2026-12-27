// "Pick the best parts" of several takes: a suggestion from the engine (which take has all the words,
// in tune, clean and strong, line by line), put in as one undo step. Every line can be switched by
// hand in the take lanes afterwards.
import { be } from '../api/backend';
import type { Comp, Id } from '../api/types';
import { writeRange } from '../lib/comp';
import { t } from '../lib/i18n';
import { compById, putComp, toggleTakes } from './comp';
import { enqueue } from './edit';
import { notify } from './notice';
import { undo } from './actions';
import { S } from './store';
import { say } from './ui';

export async function pickBest(compId: Id) {
  const before = compById(compId); if (!before || before.takes.length < 2) return say(t('d.best.two'));
  say(t('d.best.listening'));
  const ids = before.takes.map(x => x.id).join();
  try {
    const lines = await enqueue(() => be().rateTakes(compId)), comp = compById(compId);
    if (!comp || comp.takes.map(x => x.id).join() !== ids) return; // changed meanwhile
    if (!lines.length) return say(t('d.best.none'));
    let c: Comp = JSON.parse(JSON.stringify(comp));
    for (const l of lines) c = { ...c, regions: writeRange(c, l.best, l.from, l.to) };
    putComp(c, t('d.best.label'));
    const track = S.project.clips.find(x => x.kind === 'comp' && x.ref === compId)?.track;
    if (track != null) toggleTakes(track, true);
    const names = [...new Set(lines.map(l => comp.takes.find(x => x.id === l.best)!.name))].join(', ');
    notify(t('d.best.done', { n: lines.length, names }), [{ label: t('d.beat.undo'), act: () => void undo() }], 15000);
  } catch (e) { say(t('d.act.err', { err: String(e) })); }
}
