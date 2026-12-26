// Auto mix and master: the mix assistant's one button (engine automix.rs, the `auto_mix`
// action) followed by the Master assistant (`masterListen`) on the master's Master effect, put
// there first when it has none. Nothing of its own: the assistant's fixes, the strip EQ, the
// faders and the Master. Before / After steps back and forth over what it did with undo and
// redo, while nothing else has changed since.
import { createSignal } from 'solid-js';
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { newFx } from '../lib/presets';
import { masterListen, redo, undo } from './actions';
import { commit, enqueue, resync } from './edit';
import { allocId, S } from './store';
import { say } from './ui';

const [busy, setBusy] = createSignal(false);
/** What Before / After can switch: the undo steps auto mix made and the revisions it left. */
const [ab, setAb] = createSignal<{ steps: number; after: number; before: number | null; showing: 'after' | 'before' } | null>(null);
export { busy as autoMixBusy };

/** Before / After is on offer while the song is just as auto mix left it (or as it was before). */
export const autoMixAB = () => {
  const a = ab();
  if (!a) return null;
  const at = a.showing === 'after' ? a.after : a.before;
  return at === S.revision ? a.showing : null;
};

export async function autoMix() {
  if (busy()) return;
  if (!S.project.clips.length) { say(t('c.am.empty')); return; }
  setBusy(true); setAb(null);
  say(t('c.am.listening'));
  try {
    const r = await enqueue(() => be().mixAssist('auto_mix', { label: t('c.am.op') }));
    await resync();
    let steps = r.revision == null ? 0 : 1;
    // the Master assistant on the master's Master (one is put there when it has none)
    const master = S.project.inserts.find(m => m.id === 0);
    let fx = master?.fx.find(f => f.type === 'master');
    if (!fx && S.catalog && master) {
      fx = newFx(S.catalog, allocId(), 'master', S.project.bpm);
      await commit([{ op: 'putFx', insertId: 0, fx }], t('c.am.addMaster'));
      steps++;
    }
    const before = S.revision;
    if (fx) await masterListen(fx.id);
    if (S.revision !== before) steps++;
    const n = (k: string) => (Array.isArray(r[k]) ? (r[k] as unknown[]).length : 0);
    say(t('c.am.done', { fixed: n('fixed'), levelled: n('levelled'), cut: n('lowCut') }));
    if (steps) setAb({ steps, after: S.revision, before: null, showing: 'after' });
  } catch (e) {
    say(t('c.am.failed', { why: String((e as Error)?.message ?? e).replace(/^Error: /, '') }));
    void resync();
  } finally {
    setBusy(false);
  }
}

/** Switches between the song before auto mix and after it. */
export async function autoMixToggle() {
  const a = ab();
  if (!a || !autoMixAB()) return;
  const back = a.showing === 'after';
  for (let i = 0; i < a.steps; i++) await (back ? undo() : redo());
  // undo and redo move the revision on: what each side is now is where it was left
  setAb({ ...a, showing: back ? 'before' : 'after', before: back ? S.revision : a.before, after: back ? a.after : S.revision });
  say(t(back ? 'c.am.before' : 'c.am.after'));
}
