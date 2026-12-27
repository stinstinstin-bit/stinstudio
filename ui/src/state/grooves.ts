// The groove pool: taking grooves from audio clips and patterns, the factory list, how a pattern
// uses one, and the menus that offer it (the Channel Rack's picker, the Browser's Grooves tab).
// The pool is `stin.grooves`; a pattern's use of one is its `stinFeel` (lib/feel.ts). One undo step each.
import { getBackendSync as be } from '../api/backend';
import type { ExtractGrooveArgs, Groove, GrooveBase, GrooveUse, Id, Op, Pattern, Quantize } from '../api/types';
import { FACTORY_GROOVES, grooveAmountOf, groovesOf, GROOVE_AMOUNT_MAX, GROOVE_NAME_MAX, quantizeOf, withGroove, withQuantize, type FactoryGroove } from '../lib/feel';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { rollSnapName, ROLL_SNAPS, ROLL_SNAPS_TRIPLET } from '../lib/pattern';
import { commit } from './edit';
import { chanById, patOp, selChan } from './pattern';
import { picked } from './session';
import { allocId, plain, rawOf, S } from './store';
import { openMenu, openRename, say, setU, U, type MenuItem } from './ui';

export const pool = () => groovesOf(S.project);
export const grooveById = (id: Id | undefined): Groove | undefined => pool().find(g => g.id === id);
/** The groove `pt` plays with, or undefined. */
export const patGroove = (pt: Pattern): Groove | undefined => grooveById(pt.stinFeel?.groove?.groove);
export const grooveUse = (pt: Pattern): Required<GrooveUse> | null => {
  const u = pt.stinFeel?.groove;
  return u ? { groove: u.groove, timing: u.timing ?? 1, velocity: u.velocity ?? 0, random: u.random ?? 0 } : null;
};

/** The op that puts `pt` on a groove (null: off), keeping how much of it the pattern already takes. */
export function useOp(pt: Pattern, patch: Partial<GrooveUse> | null): Op {
  const old = grooveUse(pt) ?? { groove: 0, timing: 1, velocity: 0, random: 0 };
  return patOp(pt, { stinFeel: withGroove(rawOf(pt).stinFeel, patch && { ...old, ...patch }) });
}
export function setGroove(pt: Pattern, g: Groove | null) {
  commit([useOp(pt, g && { groove: g.id })], t('b.gv.undoUse'));
  say(g ? t('b.gv.used', { pat: pt.name, name: g.name }) : t('b.gv.off', { pat: pt.name }));
}
/** Adds a groove to the pool and, with `pt`, puts that pattern on it: one undo step. */
function add(g: Omit<Groove, 'id'>, pt?: Pattern): Groove {
  const groove: Groove = { ...g, id: allocId() };
  commit([{ op: 'putGroove', groove }, ...(pt ? [useOp(pt, { groove: groove.id })] : [])], t('b.gv.undoAdd'));
  say(pt ? t('b.gv.used', { pat: pt.name, name: groove.name }) : t('b.gv.added', { name: groove.name }));
  return groove;
}
/** A factory groove: the pool's own copy when it already holds one as it ships. */
export function addFactory(f: FactoryGroove, pt?: Pattern) {
  const same = pool().find(g => g.name === f.name && g.base === f.base && JSON.stringify(g.points) === JSON.stringify(f.points));
  if (same) { if (pt) setGroove(pt, same); else say(t('b.gv.added', { name: same.name })); return; }
  add({ name: f.name, base: f.base, points: f.points.map(x => ({ ...x })) }, pt);
}
/** Takes a groove from an audio clip or a pattern; `use` = the pattern that then plays with it. */
export async function extract(args: ExtractGrooveArgs, use?: Id): Promise<Groove | null> {
  try {
    const { id: _new, ...g } = await be().extractGroove(args);
    const pt = use == null ? undefined : S.project.patterns.find(p => p.id === use);
    return add(g, pt);
  } catch (e) {
    say(t('b.gv.failed', { err: String((e as Error)?.message ?? e) }));
    return null;
  }
}
export const showPool = () => setU({ pickOpen: true, browserTab: 'grooves' });

export function removeGroove(g: Groove) {
  commit([{ op: 'removeGroove', id: g.id }], t('b.gv.undoRemove'));
  say(t('b.gv.removed', { name: g.name }));
}
export function renameGroove(g: Groove, name: string) {
  const v = [...name.trim()].slice(0, GROOVE_NAME_MAX).join('');
  if (v && v !== g.name) commit([{ op: 'putGroove', groove: { ...plain(g), name: v } }], t('b.gv.undoRename'));
}
export const amountOp = (pct: number): Op => ({ op: 'setGrooveAmount', amount: Math.round(clamp(pct, 0, GROOVE_AMOUNT_MAX * 100)) / 100 });
export const amountPct = () => Math.round(grooveAmountOf(S.project) * 100);

const BASES: [GrooveBase, string][] = [['sixteenth', '1/16'], ['eighth', '1/8'], ['sixteenthTriplet', '1/16T'], ['eighthTriplet', '1/8T']];
export const baseName = (b: GrooveBase) => BASES.find(x => x[0] === b)![1];
/** "Extract groove ▸" with the grid the hits are read against. */
export const extractMenu = (label: string, args: () => ExtractGrooveArgs, use?: Id): MenuItem => ({
  t: 'sub', label,
  items: BASES.map(([base, name]): MenuItem => ({ t: 'item', label: t('b.gv.grid', { grid: name }), title: t('b.gv.gridTip'), act: () => void extract({ ...args(), base }, use) })),
});
/** The audio clip the picker reads: the selected one on the Playlist, else the picked Session slot. */
export function selectedAudio(): Id | null {
  const c = S.project.clips.find(x => x.kind === 'audio' && U.sel.includes(x.id));
  if (c) return c.id;
  const s = S.project.stin?.session?.slots?.find(x => x.clip.id === picked() && x.clip.kind === 'audio');
  return s?.clip.id ?? null;
}
/** The ways a groove gets into the pool; with `use`, that pattern then plays with it. */
export function sourceItems(pt: Pattern | undefined, use?: Id): MenuItem[] {
  const clip = selectedAudio(), ch = selChan(), target = use == null ? undefined : pt;
  return [
    { t: 'sub', label: t('b.gv.factory'), items: FACTORY_GROOVES.map((f): MenuItem => ({ t: 'item', label: f.name, act: () => addFactory(f, target) })) },
    clip == null ? { t: 'item', label: t('b.gv.fromClip'), title: t('b.gv.fromClipNone'), disabled: true, act: () => {} }
      : extractMenu(t('b.gv.fromClip'), () => ({ clipId: clip }), use),
    ...(pt ? [
      extractMenu(t('b.gv.fromPattern', { name: pt.name }), () => ({ patternId: pt.id })),
      ...(ch && pt.notes.some(n => n.ch === ch.id) ? [extractMenu(t('b.gv.fromChannel', { name: ch.name }), () => ({ patternId: pt.id, ch: ch.id }))] : []),
    ] : []),
  ];
}
/** The Channel Rack's Groove picker. */
export function grooveMenu(pt: Pattern, x: number, y: number) {
  const cur = patGroove(pt)?.id;
  openMenu(x, y, [
    { t: 'title', label: t('b.gv.title') },
    { t: 'item', label: t('b.gv.none'), checked: cur == null, act: () => { if (cur != null) setGroove(pt, null); } },
    ...pool().map((g): MenuItem => ({ t: 'item', label: g.name, checked: g.id === cur, act: () => { if (g.id !== cur) setGroove(pt, g); } })),
    { t: 'sep' },
    ...sourceItems(pt, pt.id),
    { t: 'sep' },
    { t: 'item', label: t('b.gv.manage'), act: showPool },
  ]);
}
/** A pool row's menu. */
export function grooveRowMenu(g: Groove, pt: Pattern | undefined, x: number, y: number) {
  openMenu(x, y, [
    { t: 'title', label: g.name },
    ...(pt ? [{ t: 'item', label: t('b.gv.useIn', { pat: pt.name }), checked: patGroove(pt)?.id === g.id, act: () => setGroove(pt, g) } as MenuItem] : []),
    { t: 'item', label: t('b.gv.rename'), act: () => openRename(x, y, g.name, v => renameGroove(g, v)) },
    { t: 'sep' },
    { t: 'item', label: t('b.gv.remove'), danger: true, act: () => removeGroove(g) },
  ]);
}

// ---------------------------------------------------------------- non-destructive quantize

const near = (a: number, b: number) => Math.abs(a - b) < 1e-4;
export const gridName = (grid: number) => rollSnapName(grid) ?? String(Math.round(grid * 100) / 100);

/** Sets (null: takes off) the quantize of channel `ch` in `pt`. The notes stay as written. */
export function setQuantize(pt: Pattern, ch: Id, q: Quantize | null) {
  const name = chanById(ch)?.name ?? '', old = quantizeOf(pt, ch);
  if (q && old && near(q.grid, old.grid) && q.amount === old.amount && !!q.ends === !!old.ends) return say(t('b.pr.onGrid', { grid: gridName(q.grid) }));
  if (!q && !old) return;
  commit([patOp(pt, { stinFeel: withQuantize(rawOf(pt).stinFeel, [ch], q) })], t('b.pr.quantize'));
  say(q ? t('b.pr.quantized', { x: name, grid: gridName(q.grid) }) : t('b.pr.unquantized', { x: name }));
}
const AMOUNTS = [0.25, 0.5, 0.75, 1];
/** The Piano roll's Quantize chip: the channel's grid, how far notes move to it, note ends, off. */
export function quantizeMenu(pt: Pattern, ch: Id, snap: number, x: number, y: number) {
  const q = quantizeOf(pt, ch), from: Quantize = q ? { ...q } : { grid: snap, amount: 1 };
  const grids = (list: [string, number][]) => list.filter(([, u]) => u >= 0.25 && u <= 16)
    .map(([label, grid]): MenuItem => ({ t: 'item', label, checked: !!q && near(q.grid, grid), act: () => setQuantize(pt, ch, { ...from, grid }) }));
  openMenu(x, y, [
    { t: 'title', label: t('b.pr.quantize') },
    { t: 'item', label: t('b.pr.quantizeOff'), checked: !q, act: () => setQuantize(pt, ch, null) },
    ...grids(ROLL_SNAPS),
    { t: 'sub', label: t('b.pe.snapTriplets' as TranslationKey), items: grids(ROLL_SNAPS_TRIPLET) },
    { t: 'sep' },
    { t: 'chips', label: t('b.pr.quantizeAmount'), options: AMOUNTS.map(a => a * 100 + '%'), active: q ? AMOUNTS.findIndex(a => near(a, q.amount)) : -1, pick: i => setQuantize(pt, ch, { ...from, amount: AMOUNTS[i] }) },
    { t: 'item', label: t('b.pr.quantizeEnds'), title: t('b.pr.quantizeEndsTip'), checked: !!q?.ends, act: () => setQuantize(pt, ch, { ...from, ends: !q?.ends }) },
  ]);
}
