// Clash markers on the Playlist (state/clashes.ts): a strip under the ruler with one line per clash, and
// a mark on the lanes the two sounds play on. Only there after the user looked for clashes.
import { For, Show, createMemo } from 'solid-js';
import { clashRows, clashTracks } from '../lib/clashes';
import { t } from '../lib/i18n';
import { clashBars, clashes, clashesOld, clashText, openClashMenu } from '../state/clashes';
import { rawOf, S } from '../state/store';
import { U } from '../state/ui';

const ROW = 22;
/** Rows of the strip; clashes past them are in the guide line's list. */
const ROWS = 3;

const placed = () => { const list = clashes(), rows = clashRows(list, ROWS); return list.flatMap((c, i) => (rows[i] == null ? [] : [{ c, row: rows[i]! }])); };
/** The strip's height, px (0: no clashes). */
export const clashStripH = () => placed().reduce((n, x) => Math.max(n, x.row + 1), 0) * ROW;

export function ClashStrip(props: { top: number }) {
  return (
    <For each={placed()} keyed={x => x.c.key}>{x => (
      <button class={['clash', { old: clashesOld() }]} style={{ left: x().c.a * U.bw + 'px', width: Math.max(18, (x().c.b - x().c.a) * U.bw - 2) + 'px', top: props.top + x().row * ROW + 1 + 'px', height: ROW - 2 + 'px' }}
        title={`${clashText(x().c.c)} · ${clashBars(x().c)}\n${t('c.cl.click')}`}
        onPointerDown={e => e.stopPropagation()} onClick={e => openClashMenu(e.clientX, e.clientY, [x().c])}
        onContextMenu={e => { e.preventDefault(); openClashMenu(e.clientX, e.clientY, [x().c]); }}>
        <span style={{ left: U.headW + 8 + 'px' }}>{clashText(x().c.c)}</span>
      </button>
    )}</For>
  );
}

export function ClashLanes(props: { tops: readonly number[]; heights: readonly number[] }) {
  const marks = createMemo(() => {
    void S.revision;
    const p = rawOf(S.project);
    return clashes().flatMap(c => [...new Set([c.c.masker, c.c.protect].flatMap(id => clashTracks(p, id, c)))].map(track => ({ a: c.a, b: c.b, track })));
  });
  return (
    <For each={marks()}>{m => (
      <Show when={props.heights[m.track]}><div class="clashlane" style={{ left: m.a * U.bw + 'px', width: (m.b - m.a) * U.bw + 'px', top: props.tops[m.track] + 'px', height: props.heights[m.track] + 'px' }} /></Show>
    )}</For>
  );
}
