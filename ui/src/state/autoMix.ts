// Auto mix and master: the one button that finishes a song. The mix assistant's `auto_mix` (engine
// automix.rs) followed by the Master assistant (`masterListen`) on the master's Master effect, put there
// first when it has none. The steps are then folded into one, so one Ctrl+Z takes all of it back and the
// Amount knob can play any share of it; Before / After is state/compare.ts.
import { createSignal } from '../lib/reactive';
import { be } from '../api/backend';
import type { Insert, MasterListen, Op } from '../api/types';
import { cutsByHz, mixOps, mixReport, type MixReport } from '../lib/autoMix';
import { t, tName } from '../lib/i18n';
import { newFx } from '../lib/presets';
import { masterListen } from './actions';
import { beforeLufs, compareSide, endCompare, offerCompare } from './compare';
import { acceptReply, commit, enqueue, projectRevision, resync } from './edit';
import { allocId, plain, S } from './store';
import { openMenu, say } from './ui';

interface Mix { before: Insert[]; after: Insert[]; report: MixReport; listen: MasterListen | null; amount: number }
const [busy, setBusy] = createSignal(false);
const [mix, setMix] = createSignal<Mix | null>(null);
export { busy as autoMixBusy };

/** What auto mix did, while the song is just as it left it (or as it was before, when comparing). */
export const autoMixResult = () => (compareSide('mix') ? mix() : null);

/** Undoes `steps` steps, unless something else was edited after revision `rev`. */
async function takeBack(steps: number, rev: number): Promise<boolean> {
  const dto = await enqueue(async () => {
    if (projectRevision() !== rev) return null;
    let d = null;
    for (let i = 0; i < steps; i++) d = await be().undo();
    return d;
  });
  if (dto) acceptReply(dto);
  return dto != null;
}

export async function autoMix() {
  if (busy()) return;
  if (!S.project.clips.length) { say(t('c.am.empty')); return; }
  setBusy(true); endCompare(); setMix(null);
  say(t('c.am.listening'));
  try {
    await enqueue(async () => {}); // every edit made so far has reached the engine
    const before = plain(S.project.inserts), rev0 = projectRevision();
    let rev = rev0, steps = 0;
    const r = await enqueue(() => be().mixAssist('auto_mix', { mode: 'house', label: t('c.am.op') }));
    if (typeof r.revision === 'number') { rev = r.revision; steps++; }
    await resync();
    // the Master assistant on the master's Master (one is put there when it has none)
    const master = S.project.inserts.find(m => m.id === 0);
    let fx = master?.fx.find(f => f.type === 'master');
    if (!fx && S.catalog && master && S.revision === rev) {
      fx = newFx(S.catalog, allocId(), 'master', S.project.bpm);
      if (await commit([{ op: 'putFx', insertId: 0, fx }], t('c.am.addMaster'))) { steps++; rev = projectRevision(); }
    }
    const done = fx ? await masterListen(fx.id) : null;
    if (done) { steps++; rev = done.revision; }
    const m: Mix = { before, after: plain(S.project.inserts), report: mixReport(r), listen: done?.listen ?? null, amount: 1 };
    const ops = mixOps(m.before, m.after, 1);
    if (!ops.length) { say(t('c.am.nothing')); return; }
    // an edit made while it listened, or a master that could not finish: the steps stay as they are
    const clean = rev - rev0 === steps && S.revision === rev && await takeBack(steps, rev);
    if (clean && await commit(ops, t('c.am.op'))) { await resync(); setMix(m); offerCompare('mix'); }
    say(t(done ? 'c.am.done' : 'c.am.doneNoMaster', { fixed: m.report.fixed.length, levelled: m.report.levelled.length, cut: m.report.lowCut.length }));
  } catch (e) {
    say(t('c.am.failed', { why: String((e as Error)?.message ?? e).replace(/^Error: /, '') }));
    void resync();
  } finally {
    setBusy(false);
  }
}

interface PreservePlan { revision: number; projectAt: number | undefined; ops: Op[]; report: MixReport }
export async function planPreserveMix(): Promise<PreservePlan | null> {
  if (busy() || !S.project.clips.length) { if (!busy()) say(t('c.am.empty')); return null; }
  setBusy(true); say(t('c.am.listening'));
  try {
    const plan = await enqueue(async () => {
      const start = await be().getState();
      const r = await be().mixAssist('auto_mix', { mode: 'preserve', preview: true });
      const live = await be().getState();
      if (r.baseRevision !== start.revision || r.projectAt !== start.replacedAt || live.revision !== start.revision || live.replacedAt !== start.replacedAt) throw new Error(t('c.am.stale'));
      // This mode is intentionally restricted to ordinary keyed EQ additions, never faders/master.
      if (!Array.isArray(r.ops) || r.ops.some(o => o?.op !== 'putFx' || o.insertId === 0 || o.fx?.type !== 'eq' || !o.fx.key || !o.fx.bands?.every((b: {dynamic?:{range:number}}) => b.dynamic && b.dynamic.range >= -3 && b.dynamic.range <= -2))) throw new Error(t('c.am.stale'));
      return { revision: start.revision, projectAt: start.replacedAt, ops: r.ops as Op[], report: mixReport(r) };
    });
    if (!plan.ops.length) { say(t('c.am.keep')); return null; }
    return plan;
  } catch(e) { say(t('c.am.failed', { why: String((e as Error)?.message ?? e) })); return null; }
  finally { setBusy(false); }
}
export async function applyPreserveMix(plan: PreservePlan): Promise<boolean> {
  if (busy() || !plan.ops.length) return false;
  setBusy(true);
  try {
    const result = await enqueue(async () => {
      const live = await be().getState();
      if (live.revision !== plan.revision || live.replacedAt !== plan.projectAt) return null;
      // End comparison only after the exact snapshot is confirmed; no optimistic edits.
      endCompare();
      const before = plain(live.project.inserts);
      await be().applyOps(plan.ops, { label: t('c.am.preserve'), ifRevision: plan.revision });
      const after = await be().getState();
      return { before, after };
    });
    if (!result) { say(t('c.am.stale')); return false; }
    acceptReply(result.after);
    const m: Mix = { before:result.before, after:plain(result.after.project.inserts), report:plan.report, listen:null, amount:1 };
    setMix(m); offerCompare('mix'); say(t('c.am.preserved',{n:plan.ops.length})); return true;
  } catch(e) { await resync(); say(t('c.am.failed',{why:String((e as Error)?.message ?? e)})); return false; }
  finally { setBusy(false); }
}
export function openAutoMixMenu(x:number,y:number) {
  if (busy()) return;
  openMenu(x,y,[{t:'title',label:t('c.am.btn')},
    {t:'item',label:t('c.am.preserve'),title:t('c.am.preserveTip'),act:()=>{void planPreserveMix().then(p=>{
      if (!p) return;
      const additions=p.report.fixed.map(f=>({t:'sec' as const,label:t('c.am.l.fixed',{a:tName(f.masker),b:tName(f.protect)}) + (f.maxDb != null && f.lo != null && f.hi != null ? ` · ≤${f.maxDb.toFixed(1)} dB · ${Math.round(f.lo)}–${Math.round(f.hi)} Hz`:'')}));
      openMenu(x,y,[{t:'title',label:t('c.am.review')},{t:'sec',label:t('c.am.preserveTip')},...additions,
        {t:'item',label:t('c.am.apply'),act:()=>void applyPreserveMix(p)},
        {t:'item',label:t('c.am.cancel'),act:()=>{}}],Math.min(480,144+28*additions.length));
    });}},
    {t:'item',label:t('c.am.house'),title:t('c.am.houseTip'),act:()=>void autoMix()}
  ],160);
}

/** How much of the mix is applied, 0.1..1: its one step is taken back and put again at that share. */
export async function setAutoMixAmount(v: number) {
  const m = autoMixResult(), amount = Math.min(1, Math.max(0.1, Math.round(v * 100) / 100));
  if (!m || busy() || compareSide('mix') !== 'after' || amount === m.amount) return;
  setBusy(true);
  try {
    const lufs = beforeLufs();
    if (!await takeBack(1, S.revision)) return;
    if (await commit(mixOps(m.before, m.after, amount), t('c.am.op'))) {
      await resync();
      setMix({ ...m, amount }); offerCompare('mix', lufs);
    }
  } finally { setBusy(false); }
}

/** What changed and why, a line each. */
export function autoMixLines(m: Pick<Mix, 'report' | 'listen' | 'amount'>): string[] {
  const { report: r, amount, listen: l } = m, n1 = (x: number) => x.toFixed(1);
  return [
    ...r.fixed.map(x => t('c.am.l.fixed', { a: tName(x.masker), b: tName(x.protect) })),
    ...r.levelled.map(x => t(x.db < 0 ? 'c.am.l.down' : 'c.am.l.up', { a: tName(x.name), db: n1(Math.abs(x.db) * amount) })),
    ...cutsByHz(r).map(x => t('c.am.l.cut', { names: x.names.map(tName).join(', '), hz: Math.round(x.hz) })),
    ...(l ? [t(amount >= 1 ? 'c.am.l.master' : 'c.am.l.masterPart', { from: n1(l.inLufs), to: n1(l.outLufs), pct: Math.round(amount * 100) })] : []),
  ];
}
export function openAutoMixLines(x: number, y: number) {
  const m = autoMixResult(); if (!m) return;
  const lines = autoMixLines(m);
  openMenu(x, y, [{ t: 'title', label: t('c.am.what') }, ...lines.map(label => ({ t: 'sec' as const, label }))], 60 + lines.length * 28);
}
