// Vertex's knob and choice controls, shared by its main screen (VertexDeck) and "All controls".
import { skin } from '../lib/color';
import { T } from '../ui/theme';
import { createMemo, For, Show } from 'solid-js';
import type { AutoTarget, Channel, ParamDef, VertexCatalog, VertexState } from '../api/types';
import { createSignal } from '../lib/reactive';
import { t, tName } from '../lib/i18n';
import { paramTip } from '../lib/paramHelp';
import { pFmt, pNorm, pVal } from '../lib/presets';
import { layerState, routeRows, vertexDst, vertexIndex, vertexOf, vertexRoutes, vertexValue, withVertexLayerParam, withVertexLayerParams, type VertexLayer, type VertexRoute } from '../lib/vertex';
import { autoTweak, autoWheel, paramMenu, type Tweak } from '../state/automation';
import { commit } from '../state/edit';
import { chanById, chanOp } from '../state/pattern';
import { say } from '../state/ui';
import { Knob, Segmented } from '../ui/Knob';


/** A Vertex row's automation target: the channel's instrument parameter, by row index. */
const target = (chanId: number, cat: VertexCatalog, id: string): AutoTarget | null => {
  const i = vertexIndex(cat).at.get(id);
  return i == null ? null : { kind: 'pluginInst', chanId, paramId: i };
};

export type Ctl = { ch: () => Channel; cat: VertexCatalog; d: ParamDef; set: (id: string, x: number, label: string) => void; layer?: () => VertexLayer; color?: string;
  /** the layer's state and its routes in use, read once by the screen for all its controls */
  state?: () => VertexState; routes?: () => VertexRoute[];
};

/** The modulation source being dragged (its choice number in the matrix), if any. */
export const [dragMod, setDragMod] = createSignal<number | null>(null);

/** The Vertex state of the layer a control edits. */
export const layerOf = (p: Pick<Ctl, 'ch' | 'layer'>) => layerState(vertexOf(p.ch()) ?? { params: {} }, p.layer?.() ?? 'a');
/** A row's value on the layer the control edits. */
export const rowValue = (p: Ctl) => vertexValue(p.state?.() ?? layerOf(p), p.d);

/** A row in "All controls": a choice as buttons or a dropdown, anything else as a knob. */
export function VRow(props: Ctl) {
  const v = () => rowValue(props);
  return (
    <Show when={props.d.options} fallback={<VKnob {...props} label={tName(props.d.label)} size="sm" />}>
      {opts => (
        <Show when={opts().length <= 4} fallback={<label class="ctlrow vertex-dd"><span class="lab">{tName(props.d.label)}</span><VSelect {...props} /></label>}>
          <Segmented small title={paramTip('vertex', props.d.id, tName(props.d.label))} label={tName(props.d.label)} options={opts().map(o => tName(o))} value={v} color={T.curve}
            pick={i => props.set(props.d.id, i, tName(props.d.label))} />
        </Show>
      )}
    </Show>
  );
}

/** A choice row as a dropdown on its own. */
export function VSelect(props: Ctl & { class?: string }) {
  const v = createMemo(() => rowValue(props));
  return (
    <select class={['sel', props.class]} aria-label={tName(props.d.label)} title={paramTip('vertex', props.d.id, tName(props.d.label))} value={String(v())}
      onChange={e => props.set(props.d.id, +e.currentTarget.value, tName(props.d.label))}>
      <For each={props.d.options ?? []}>{(o, i) => <option value={String(i())}>{tName(o)}</option>}</For>
    </select>
  );
}

/** A Vertex knob: drag, wheel and reset edit the channel's value (one undo step per gesture); the
 *  menu automates it as the channel's instrument parameter. A modulation source dropped on a knob the
 *  matrix can move is routed to it. */
export function VKnob(props: Ctl & { label: string; size: 'sm' | 'lg' }) {
  // a memo: an edit of one row redraws its own control only, not all the screen's
  const v = createMemo(() => rowValue(props));
  const color = () => props.color ?? T.curve;
  const lay = () => props.layer?.() ?? 'a';
  // Layer B's rows are no instrument parameter of their own: they edit, they don't automate
  const tg = () => (lay() === 'b' ? null : target(props.ch().id, props.cat, props.d.id));
  const ops = (n: number) => [chanOp(withVertexLayerParam(props.ch(), lay(), props.d.id, pVal(props.d, n)))];
  const dst = () => vertexDst(props.cat, props.d.id);
  const [over, setOver] = createSignal(false);
  const mods = createMemo(() => { const d = dst(); return d == null ? [] : (props.routes?.() ?? vertexRoutes(props.cat, layerOf(props))).filter(r => r.dst === d && r.amt !== 0); }, { equals: (a, b) => a.length === b.length && a.every((x, i) => x.src === b[i].src && x.amt === b[i].amt) });
  const names = () => vertexIndex(props.cat).rows.get('m1_src')?.options ?? [];
  const title = () => {
    const m = mods();
    return paramTip('vertex', props.d.id, tName(props.d.label), t('d.ui.knob.tip')) + (m.length ? '\n' + m.map(r => `${tName(names()[r.src] ?? '')} ${r.amt > 0 ? '+' : ''}${Math.round(r.amt)}%`).join(', ') : '');
  };
  const drop = (src: number) => {
    const d = dst(); if (d == null || !(src > 0)) return;
    const ch = chanById(props.ch().id) ?? props.ch(), rows = routeRows(props.cat, layerOf(props), src, d);
    if (!rows) return say(t('b.sp.modFull'));
    commit([chanOp(withVertexLayerParams(ch, lay(), rows))], t('b.sp.modAmt'));
    say(t('b.sp.modRouted', { src: tName(names()[src] ?? ''), dst: tName(props.d.label) }));
  };
  let g: Tweak | null = null;
  return (
    <div class={['syn-kwrap vd-k', { modulatable: dst() != null, modulated: mods().length > 0, dropover: over() }]} data-param={props.d.id}
      onDragOver={e => { if (dst() == null || dragMod() == null) return; e.preventDefault(); setOver(true); }}
      onDragLeave={() => setOver(false)}
      onDrop={e => { const s = dragMod(); setOver(false); if (s == null) return; e.preventDefault(); drop(s); setDragMod(null); }}>
      <Knob key={'vtx' + props.ch().id + props.d.id} label={props.label} size={props.size} color={skin(color())} title={title()}
        t={() => pNorm(props.d, v())} text={() => pFmt(props.d, v())}
        zero={() => (props.d.min < 0 && props.d.max > 0 && !props.d.log ? pNorm(props.d, 0) : 0)}
        onStart={() => { g = autoTweak(tg(), props.label, ops, { color: color(), paramLabel: props.label }); }}
        onChange={n => { g?.move(n); say(props.label + ' ' + pFmt(props.d, pVal(props.d, n))); }}
        onEnd={() => { g?.end(); g = null; }}
        onReset={() => props.set(props.d.id, props.d.def, props.label)}
        onMenu={(x, y) => { const a = tg(); if (a) paramMenu(x, y, a, () => props.set(props.d.id, props.d.def, props.label), color(), { paramLabel: props.label }); }}
        onWheel={n => autoWheel(tg(), 'vtx' + props.ch().id + props.d.id, props.label, n, ops, { color: color(), paramLabel: props.label })} />
      <Show when={mods().length > 0}><span class="syn-moddot" aria-hidden="true" /></Show>
    </div>
  );
}
