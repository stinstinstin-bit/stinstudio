// Clash markers: where in the song two sounds cover each other, and their fixes. The mix assistant's own
// listen (`masking` over a stretch) and its own fix (a ducking EQ) do the work; a clash leaves the list
// only when a new listen over the same stretches no longer hears it.
import { createSignal } from '../lib/reactive';
import { be } from '../api/backend';
import type { Collision, Spot } from '../api/telemetry';
import type { Id, Insert } from '../api/types';
import { acceptable, clashFx, clashSpans, FIX_DEPTHS, groupClashes, muddy, pairHits, pairKey, regionOf, worstSpots, type Clash, type Planned, type Span } from '../lib/clashes';
import { fmtBbs } from '../lib/format';
import { t, tName } from '../lib/i18n';
import { keyedEffects } from '../lib/mixAssist';
import { hzRange } from './mixAssist';
import { showMixer } from './mixView';
import { barAt, compiledSig } from '../lib/signatures';
import * as A from './actions';
import { offerCompare } from './compare';
import { acceptReply, commit, enqueue, onProjectLanded, projectRevision, resync } from './edit';
import { allocId, insName, plain, S } from './store';
import { openMenu, say, type MenuItem } from './ui';

interface Heard { rev: number; spans: Span[]; hits: Collision[][]; spots: Spot[] }
const [heard, setHeard] = createSignal<Heard | null>(null);
const [busy, setBusy] = createSignal<{ what: 'find' | 'fix'; at: number; of: number } | null>(null);
export { busy as clashBusy };
let token = 0;
onProjectLanded(() => { token++; setHeard(null); setBusy(null); });

/** The clashes heard last, in song order. */
export const clashes = (): Clash[] => { const h = heard(); return h ? groupClashes(h.spans, h.hits) : []; };
/** Single sounds heard as muddy or harsh by themselves, worst first; gone from the mixer = left out. */
export const spots = (): Spot[] => (heard()?.spots ?? []).filter(s => !!insertOf(s.insert));
/** The song was listened to, and whether it changed since. */
export const clashesHeard = () => heard() != null;
export const clashesOld = () => { const h = heard(); return h != null && h.rev !== S.revision; };
export function hideClashes() { token++; setHeard(null); setBusy(null); }

const insertOf = (id: Id): Insert | undefined => S.project.inserts.find(m => m.id === id);
export const nameOf = (id: Id) => { const m = insertOf(id); return m ? tName(m.name || insName(m)) : String(id); };

/** "808 and Kick fight in the low end". */
export const clashText = (c: Pick<Collision, 'masker' | 'protect' | 'center' | 'lo' | 'hi'>) =>
  t('c.cl.line', { a: nameOf(c.masker), b: nameOf(c.protect), where: t(`c.cl.${regionOf(c.center || Math.sqrt(c.lo * c.hi))}`) });
/** "Vox sounds harsh around 2.2–4.5 kHz". */
export const spotText = (s: Spot) => t(muddy(s) ? 'c.cl.muddy' : 'c.cl.harsh', { a: nameOf(s.insert), hz: hzRange(s.lo, s.hi) });
/** "bars 9–16". */
export function clashBars(s: Span): string {
  const sig = compiledSig(S.project.sigPoints);
  return t('c.cl.bars', { a: barAt(sig, s.a) + 1, b: Math.max(barAt(sig, s.a) + 1, barAt(sig, s.b - 1e-6) + 1) });
}

/** The effects that already duck one of the pair for the other: adjusted by hand, never doubled. */
export function duckers(c: Pick<Collision, 'masker' | 'protect'>) {
  const [m, k] = [insertOf(c.masker), insertOf(c.protect)];
  return [...(m ? keyedEffects(m, c.protect) : []), ...(k ? keyedEffects(k, c.masker) : [])];
}
export const fixable = (c: Clash) => !!insertOf(c.c.masker) && !!insertOf(c.c.protect) && !duckers(c.c).length;

const hear = async (s: Span) => {
  const r = await be().mixAssist('masking', { scan: true, from: s.a, to: s.b });
  return { hits: (r.collisions as Collision[] | undefined) ?? [], spots: (r.spots as Spot[] | undefined) ?? [] };
};
const why = (e: unknown) => String((e as Error)?.message ?? e).replace(/^Error: /, '');

/** Listens to the whole song, one stretch at a time; editing and playing go on meanwhile. */
export async function findClashes() {
  if (busy()) return;
  await enqueue(async () => {}); // every edit made so far has reached the engine
  if (busy()) return;
  const spans = clashSpans(plain(S.project));
  if (!spans.length) { say(t('c.cl.empty')); return; }
  const mine = ++token, rev = projectRevision(), hits: Collision[][] = [], single: Spot[][] = [];
  setHeard(null);
  try {
    for (const [i, s] of spans.entries()) {
      setBusy({ what: 'find', at: i + 1, of: spans.length });
      const h = await hear(s);
      hits.push(h.hits); single.push(h.spots);
      if (mine !== token) return;
      if (projectRevision() !== rev) { say(t('c.cl.changed')); return; }
    }
    setHeard({ rev, spans, hits, spots: worstSpots(single) });
    const n = clashes().length, first = spots()[0];
    say(n ? t('c.cl.found', { n }) : first ? spotText(first) : t('c.cl.none'));
  } catch (e) {
    if (mine === token) say(t('c.mask.failed', { why: why(e) }));
  } finally { if (mine === token) setBusy(null); }
}
export function stopClashes() { if (busy()?.what === 'find') { token++; setBusy(null); } }

/**
 * Fixes `list` (each pair everywhere it clashes, by one EQ) and listens again. What is still heard gets a
 * deeper duck, up to twice; a fix that does not help is taken out again. However many tries, one undo step.
 */
export async function fixClashes(list: Clash[]) {
  const h = heard(), cat = S.catalog;
  if (busy() || !h || !cat) return;
  const mine = ++token;
  setBusy({ what: 'fix', at: 0, of: 0 });
  await enqueue(async () => {});
  const pairs = new Map<string, { hits: Collision[]; spans: number[]; depth: number; id: Id }>();
  for (const c of list) {
    const key = pairKey(c.c);
    if (pairs.has(key) || !fixable(c)) continue;
    const spans = h.hits.flatMap((x, i) => (x.some(y => pairKey(y) === key) ? [i] : []));
    pairs.set(key, { spans, depth: 0, id: allocId(), hits: pairHits(spans.flatMap(i => h.hits[i].filter(y => pairKey(y) === key))) });
  }
  const label = t('c.cl.op');
  /** The revision our fix left, while it is the last edit. */
  let left: number | null = null;
  const takeBack = async () => {
    const rev = left;
    const dto = await enqueue(async () => (projectRevision() === rev ? be().undo() : null));
    if (dto) { acceptReply(dto); left = null; }
    return dto != null;
  };
  const plan = (): Planned[] => acceptable(S.project, [...pairs].map(([pair, x]) => ({ pair, insert: x.hits[0].masker, fx: clashFx(cat, x.id, x.hits, FIX_DEPTHS[x.depth]) })));
  const put = async (what: Planned[]) => {
    if (!await commit(what.map(x => ({ op: 'putFx' as const, insertId: x.insert, fx: x.fx })), label)) return false;
    left = projectRevision();
    return true;
  };
  const amount = (hits: readonly (readonly Collision[])[], pair: string, spans: number[]) =>
    spans.reduce((sum, i) => sum + (hits[i].find(c => pairKey(c) === pair)?.overlap ?? 0), 0);
  let hits = h.hits;
  /** Listens again where the fixed pairs clashed. False: the song changed or another one came. */
  const again = async () => {
    const at = [...new Set([...pairs.values()].flatMap(x => x.spans))].sort((x, y) => x - y), next = [...h.hits];
    for (const [k, i] of at.entries()) {
      setBusy({ what: 'fix', at: k + 1, of: at.length });
      next[i] = (await hear(h.spans[i])).hits;
      if (mine !== token || projectRevision() !== left) return false;
    }
    hits = next;
    return true;
  };
  try {
    const first = plan();
    for (const key of [...pairs.keys()]) if (!first.some(x => x.pair === key)) pairs.delete(key);
    if (!first.length) { say(t('c.cl.cannot')); return; }
    const wanted = pairs.size;
    if (!await put(first)) return;
    for (;;) {
      if (!await again()) { if (mine === token) say(t('c.cl.unmeasured')); return; }
      const still = [...pairs].filter(([key, x]) => amount(hits, key, x.spans) > 0);
      const deeper = still.filter(([, x]) => x.depth < FIX_DEPTHS.length - 1);
      // at the deepest and no better than before: that fix only thins the sound out
      const useless = still.filter(([key, x]) => x.depth === FIX_DEPTHS.length - 1 && amount(hits, key, x.spans) >= amount(h.hits, key, x.spans) - 0.05);
      if (!deeper.length && !useless.length) break;
      if (!await takeBack()) { say(t('c.cl.unmeasured')); return; }
      for (const [, x] of deeper) x.depth++;
      for (const [key] of useless) pairs.delete(key);
      if (!pairs.size) { hits = h.hits; break; }
      if (!await put(plan())) return;
    }
    const open = [...pairs].filter(([key, x]) => amount(hits, key, x.spans) > 0).length;
    await resync(); // the screen is at the revision these results are for
    if (mine !== token) return;
    if (left != null && S.revision !== left) { say(t('c.cl.unmeasured')); return; }
    setHeard({ rev: S.revision, spans: h.spans, hits, spots: h.spots });
    if (left != null) offerCompare('clash');
    const gone = pairs.size - open;
    say(gone === wanted ? t('c.cl.fixed', { n: gone }) : t('c.cl.partly', { n: gone, left: wanted - gone }));
  } catch (e) {
    say(t('c.mask.failed', { why: why(e) }));
    void resync();
  } finally { if (mine === token) setBusy(null); }
}

export async function ignoreClash(c: Clash) {
  const h = heard(), fresh = !clashesOld();
  try {
    await enqueue(() => be().mixAssist('mask_ignore', { a: c.c.masker, b: c.c.protect, label: t('c.mask.ignore') }));
    await resync();
    if (h && heard() === h) setHeard({ ...h, rev: fresh ? S.revision : h.rev, hits: h.hits.map(x => x.filter(y => pairKey(y) !== pairKey(c.c))) });
    say(t('c.mask.ignored', { a: nameOf(c.c.masker), b: nameOf(c.c.protect) }));
  } catch (e) { say(t('c.mask.failed', { why: why(e) })); }
}

function itemsFor(c: Clash): MenuItem[] {
  const own = duckers(c.c);
  return [
    { t: 'sec', label: `${clashText(c.c)} · ${clashBars(c)}` },
    ...(fixable(c)
      ? [{ t: 'item' as const, label: t('c.cl.fix'), title: t('c.cl.fixTip', { a: nameOf(c.c.masker), b: nameOf(c.c.protect) }), disabled: !!busy(), act: () => void fixClashes([c]) }]
      : own.map(f => ({ t: 'item' as const, label: t('c.mask.review', { fx: A.fxName(f) }), title: t('c.mask.reviewTip'), act: () => A.openPlug(f.id) }))),
    { t: 'item', label: t('c.cl.go'), title: fmtBbs(c.a, 2, S.project.sigPoints), act: () => A.seekSong(c.a) },
    { t: 'item', label: t('c.mask.ignore'), title: t('c.mask.ignoreTip'), act: () => void ignoreClash(c) },
  ];
}
const spotItems = (s: Spot): MenuItem[] => [
  { t: 'sec', label: spotText(s) },
  { t: 'item', label: t('c.cl.strip', { a: nameOf(s.insert) }), title: t('c.cl.stripTip', { hz: hzRange(s.lo, s.hi), db: Math.round(s.excessDb) }), act: () => { A.selectInsert(s.insert); showMixer(); } },
];
/** One clash's menu, or every clash's (`list`) and the single sounds that stick out. */
export function openClashMenu(x: number, y: number, only?: Clash[]) {
  const list = only ?? clashes(), single = only ? [] : spots();
  const many = list.length > 1;
  openMenu(x, y, [
    { t: 'title', label: t('c.cl.title') },
    ...(many ? [{ t: 'item' as const, label: t('c.cl.fixAll'), title: t('c.cl.fixAllTip'), disabled: !!busy() || !list.some(fixable), act: () => void fixClashes(list) }] : []),
    ...list.flatMap(itemsFor),
    ...single.flatMap(spotItems),
  ], Math.min(420, 120 + list.length * 90 + single.length * 50));
}
