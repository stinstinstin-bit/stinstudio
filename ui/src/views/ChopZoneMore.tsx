// Chop Multi's zone editor, the rest of the map (design §4 "Key, velocity and Layer-select axes", "Group start options",
// "Loop modes", "Several loops per zone", "Wave editor with per-zone envelopes"): the map's Layer-select axis (by Chop's
// Layer knob, the mod wheel or a CC) with a layer to view the map at and each zone's layer range; the selected zone's
// group and when it plays (always, a keyswitch, a key held, a CC range, its round-robin turn, a random share, MIDI
// channels); the zone's loops (up to four: forward, ping-pong or backward, always / while held / after the release, with
// repeats and a crossfade); and its drawn envelopes (volume in place of the ADSR, pan, pitch, filter), a point editor.
// Every edit is one undo step rewriting the part's SFZ text (lib/chop.ts), which the engine plays (sfz.rs parse_chop,
// keys_chop.rs).
import { For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import {
  defaultEnv, defaultLoop, editZoneOps, ENV_TARGETS, envOf, groupOf, groupWhen, groupZones, layerAxisOf, loopsOf, MAX_ENV_POINTS, MAX_LOOPS, WHEN_DEFAULT,
  WHEN_KINDS, withEnv, withGroupWhen, withLayerAxis, withLoops, withNewGroup, withZoneLayer, zoneLayer, zonesOf,
  type EnvTarget, type EnvView, type GroupWhen, type LayerAxis, type LoopView, type SfzDoc, type WhenKind,
} from '../lib/chop';
import { t } from '../lib/i18n';
import { noteName } from '../lib/pitch';
import { createSignal } from '../lib/reactive';
import { track } from '../ui/drag';

const KEYS = Array.from({ length: 128 }, (_, k) => k);
const clampN = (x: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, x));

/** What the sections edit with: the part's map (`doc`), the selected zones, a save of one edit as an undo step, and the
 *  frames of each zone's recording. */
export interface MoreProps {
  doc: () => SfzDoc;
  sel: () => number[];
  save: (f: (d: SfzDoc) => SfzDoc, label: string) => boolean;
  frames: (zi: number) => number;
  onSelect?: (zis: number[]) => void;
}

const numIn = (label: string, value: () => number | string, lo: number, hi: number, step: number, set: (x: number) => void, disabled?: () => boolean) => (
  <label class="chopfield"><span>{label}</span>
    <input title={t('u.zoneNum')} class="textin chopnum" type="number" min={lo} max={hi} step={step} aria-label={label} value={value()} disabled={disabled?.() ?? false}
      onChange={e => { const x = +e.currentTarget.value; if (Number.isFinite(x)) set(clampN(x, lo, hi)); }} />
  </label>
);

// ------------------------------------------------------------------ the Layer-select axis

type LayerSrc = 'off' | 'knob' | 'wheel' | 'cc';
const srcOf = (a: LayerAxis | null): LayerSrc => (!a ? 'off' : a.knob ? 'knob' : a.cc === 1 ? 'wheel' : 'cc');

/** The map's Layer-select axis: what drives it, its CC, and the layer the map is shown at (zones outside it dimmed). */
export function ChopLayerBar(props: MoreProps & { view: () => number; setView: (v: number) => void }): JSX.Element {
  const axis = () => layerAxisOf(props.doc());
  const setAxis = (a: LayerAxis | null) => props.save(d => withLayerAxis(d, a), t('c.chop.g.layerUndo'));
  const pick = (s: LayerSrc) => {
    const a = axis();
    if (s === 'off') setAxis(null);
    else if (s === 'knob') setAxis({ cc: a?.cc ?? 1, knob: true });
    else if (s === 'wheel') setAxis({ cc: 1, knob: false });
    else setAxis({ cc: a && a.cc !== 1 ? a.cc : 11, knob: false });
  };
  return (
    <div class="chophead choplayer">
      <label class="chopinline" title={t('c.chop.g.layerByTip')}><span class="lab">{t('c.chop.g.layerBy')}</span>
        <select class="sel chopsel" aria-label={t('c.chop.g.layerBy')} value={srcOf(axis())} onChange={e => pick(e.currentTarget.value as LayerSrc)}>
          <option value="off">{t('c.chop.g.layerOff')}</option>
          <option value="knob">{t('c.chop.g.layerKnob')}</option>
          <option value="wheel">{t('c.chop.g.layerWheel')}</option>
          <option value="cc">{t('c.chop.g.layerCc')}</option>
        </select>
      </label>
      <Show when={srcOf(axis()) === 'cc' || srcOf(axis()) === 'knob'}>
        <input class="textin chopnum chopcc" type="number" min={0} max={127} step={1} aria-label={t('c.chop.g.layerCcN')} title={t('c.chop.g.layerCcN')}
          value={axis()?.cc ?? 1} onChange={e => { const x = Math.round(+e.currentTarget.value); const a = axis(); if (a && Number.isFinite(x)) setAxis({ ...a, cc: clampN(x, 0, 127) }); }} />
      </Show>
      <Show when={axis()}>
        <label class="chopinline grow" title={t('c.chop.g.viewTip')}><span class="mut">{t('c.chop.g.view', { n: props.view() })}</span>
          <input type="range" min={0} max={127} step={1} aria-label={t('c.chop.g.view', { n: props.view() })} value={props.view()}
            onInput={e => props.setView(+e.currentTarget.value)} />
        </label>
      </Show>
    </div>
  );
}

/** Whether zone `zi` plays at layer `v` (no axis: every zone). */
export function inLayer(doc: SfzDoc, zi: number, v: number): boolean {
  const a = layerAxisOf(doc), z = zonesOf(doc)[zi];
  if (!a || !z) return true;
  const r = zoneLayer(z, a.cc);
  return v >= r.lo && v <= r.hi;
}

/** The selected zones' layer range: two numbers and a strip of the axis to drag it on (`view`: the layer the map is shown at). */
export function ChopZoneLayer(props: MoreProps & { view?: () => number }): JSX.Element {
  const axis = () => layerAxisOf(props.doc());
  const z = () => zonesOf(props.doc())[props.sel()[0]];
  const range = () => (axis() && z() ? zoneLayer(z()!, axis()!.cc) : { lo: 0, hi: 127 });
  const set = (lo: number, hi: number) => {
    const a = axis(); if (!a) return;
    props.save(d => props.sel().reduce((x, zi) => withZoneLayer(x, zi, a.cc, lo, hi), d), t('c.chop.z.setUndo', { what: t('c.chop.g.layer') }));
  };
  // the layer axis as a strip: drag an end of the zone's range, or the range itself (one undo step per drag)
  const [live, setLive] = createSignal<{ lo: number; hi: number } | null>(null);
  const shownRange = () => live() ?? range();
  let strip!: HTMLDivElement;
  const valAt = (clientX: number) => {
    const r = strip.getBoundingClientRect();
    return clampN(Math.round(((clientX - r.left) / Math.max(1, r.width)) * 127), 0, 127);
  };
  const drag = (e: PointerEvent, part: 'lo' | 'hi' | 'move') => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const base = range(), from = valAt(e.clientX);
    let moved = false;
    track(ev => {
      moved = true;
      const v = valAt(ev.clientX);
      if (part === 'lo') setLive({ lo: Math.min(v, base.hi), hi: base.hi });
      else if (part === 'hi') setLive({ lo: base.lo, hi: Math.max(v, base.lo) });
      else {
        const d = clampN(v - from, -base.lo, 127 - base.hi);
        setLive({ lo: base.lo + d, hi: base.hi + d });
      }
    }, () => {
      const r = live();
      setLive(null);
      if (moved && r && (r.lo !== base.lo || r.hi !== base.hi)) set(r.lo, r.hi);
    }, part === 'move' ? 'grabbing' : 'ew-resize', e.pointerId);
  };
  const pct = (v: number) => `${(v / 127) * 100}%`;
  return (
    <Show when={axis() && z()}>
      <span class="chopsub">{t('c.chop.g.layer')}</span>
      {numIn(t('c.chop.g.layerLo'), () => shownRange().lo, 0, 127, 1, x => set(x, range().hi))}
      {numIn(t('c.chop.g.layerHi'), () => shownRange().hi, 0, 127, 1, x => set(range().lo, x))}
      <div ref={strip} class="choplayerstrip" role="group" aria-label={t('c.chop.g.layerStrip')} title={t('c.chop.g.layerStripTip')}>
        <Show when={props.view != null}>
          <div class="choplayerview" style={{ left: pct(props.view!()) }} />
        </Show>
        <div class="choplayerrange" style={{ left: pct(shownRange().lo), width: pct(Math.max(0.5, shownRange().hi - shownRange().lo)) }}
          onPointerDown={e => drag(e, 'move')}>
          <div class="choplayerend lo" role="slider" aria-label={t('c.chop.g.layerLo')} aria-valuemin="0" aria-valuemax="127"
            aria-valuenow={String(shownRange().lo)} onPointerDown={e => drag(e, 'lo')} />
          <div class="choplayerend hi" role="slider" aria-label={t('c.chop.g.layerHi')} aria-valuemin="0" aria-valuemax="127"
            aria-valuenow={String(shownRange().hi)} onPointerDown={e => drag(e, 'hi')} />
        </div>
      </div>
    </Show>
  );
}

// ------------------------------------------------------------------ the group and when it plays

export function ChopGroupWhen(props: MoreProps): JSX.Element {
  const zi = () => props.sel()[0];
  const gi = () => (zi() == null ? null : groupOf(props.doc(), zi()));
  const layerCc = () => layerAxisOf(props.doc())?.cc ?? null;
  const w = (): GroupWhen => (gi() == null ? WHEN_DEFAULT.always : groupWhen(props.doc(), gi()!, layerCc()));
  const count = () => (gi() == null ? 0 : groupZones(props.doc(), gi()!).length);
  const set = (x: GroupWhen) => { const g = gi(); if (g != null) props.save(d => withGroupWhen(d, g, x, layerCc()), t('c.chop.g.whenUndo')); };
  const regroup = () => {
    const zs = props.sel(); if (!zs.length) return;
    const total = zonesOf(props.doc()).length;
    if (props.save(d => withNewGroup(d, zs), t('c.chop.g.newGroupUndo'))) props.onSelect?.(zs.map((_, i) => total - zs.length + i));
  };
  const kind = (k: WhenKind) => set({ ...WHEN_DEFAULT[k], key: w().key, cc: w().kind === 'cc' ? w().cc : WHEN_DEFAULT[k].cc });
  const keySel = (label: string) => (
    <label class="chopfield"><span>{label}</span>
      <select title={t('u.zoneNum')} class="sel chopsel" aria-label={label} value={String(w().key)} onChange={e => set({ ...w(), key: +e.currentTarget.value })}>
        <For each={KEYS}>{x => <option value={String(x)}>{noteName(x)}</option>}</For>
      </select>
    </label>
  );
  return (
    <>
      <span class="chopsub" title={t('c.chop.g.whenTip')}>{t('c.chop.g.group')}
        <span class="mut"> · {gi() == null ? t('c.chop.g.noGroup') : t('c.chop.g.inGroup', { n: count() })}</span>
      </span>
      <label class="chopfield wide" title={t('c.chop.g.whenTip')}><span>{t('c.chop.g.when')}</span>
        <select class="sel chopsel" aria-label={t('c.chop.g.when')} value={w().kind} disabled={gi() == null} onChange={e => kind(e.currentTarget.value as WhenKind)}>
          <For each={WHEN_KINDS}>{k => <option value={k}>{t(`c.chop.g.w.${k}`)}</option>}</For>
        </select>
      </label>
      <Show when={w().kind === 'keyswitch' || w().kind === 'held'}>{keySel(t('c.chop.g.key'))}</Show>
      <Show when={w().kind === 'cc'}>
        {numIn(t('c.chop.g.cc'), () => w().cc, 0, 127, 1, x => set({ ...w(), cc: x }))}
        {numIn(t('c.chop.g.lo'), () => w().lo, 0, 127, 1, x => set({ ...w(), lo: x }))}
        {numIn(t('c.chop.g.hi'), () => w().hi, 0, 127, 1, x => set({ ...w(), hi: x }))}
      </Show>
      <Show when={w().kind === 'cycle'}>
        {numIn(t('c.chop.g.pos'), () => w().pos, 1, 16, 1, x => set({ ...w(), pos: x }))}
        {numIn(t('c.chop.g.len'), () => w().len, 2, 16, 1, x => set({ ...w(), len: x }))}
      </Show>
      <Show when={w().kind === 'random'}>
        {numIn(t('c.chop.g.loPct'), () => w().lo, 0, 100, 1, x => set({ ...w(), lo: x }))}
        {numIn(t('c.chop.g.hiPct'), () => w().hi, 0, 100, 1, x => set({ ...w(), hi: x }))}
      </Show>
      <Show when={w().kind === 'channel'}>
        {numIn(t('c.chop.g.loChan'), () => w().lo, 1, 16, 1, x => set({ ...w(), lo: x }))}
        {numIn(t('c.chop.g.hiChan'), () => w().hi, 1, 16, 1, x => set({ ...w(), hi: x }))}
      </Show>
      <button class="smallbtn" title={t('c.chop.g.newGroupTip')} disabled={!props.sel().length} onClick={regroup}>{t('c.chop.g.newGroup')}</button>
    </>
  );
}

// ------------------------------------------------------------------ loops

const PLAYS: LoopView['play'][] = ['always', 'held', 'release'];
const KINDS: LoopView['kind'][] = ['forward', 'alternate', 'backward'];

export function ChopLoops(props: MoreProps): JSX.Element {
  const zi = () => props.sel()[0];
  const z = () => zonesOf(props.doc())[zi()];
  const loops = () => (z() ? loopsOf(z()!) : []);
  const frames = () => props.frames(zi());
  const put = (ls: LoopView[]) => props.save(d => props.sel().reduce((x, i) => withLoops(x, i, ls), d), t('c.chop.l.undo'));
  const setOne = (i: number, patch: Partial<LoopView>) => put(loops().map((l, j) => (j === i ? { ...l, ...patch } : l)));
  const add = () => { const ls = loops(); if (ls.length < MAX_LOOPS) put([...ls, defaultLoop(frames(), ls.at(-1))]); };
  const top = () => Math.max(1, frames() - 1);
  return (
    <Show when={z()}>
      <span class="chopsub">{t('c.chop.l.title')}
        <button class="smallbtn chopsubbtn" disabled={loops().length >= MAX_LOOPS} title={t('c.chop.l.addTip')} onClick={add}>{t('c.chop.l.add')}</button>
      </span>
      <For each={loops()}>
        {(l, i) => (
          <div class="choploop" role="group" aria-label={t('c.chop.l.n', { n: i() + 1 })}>
            <span class="mut">{t('c.chop.l.n', { n: i() + 1 })}</span>
            <label class="chopfield"><span>{t('c.chop.l.play')}</span>
              <select title={t('u.rowLoop')} class="sel chopsel" aria-label={t('c.chop.l.play')} value={l.play} onChange={e => setOne(i(), { play: e.currentTarget.value as LoopView['play'] })}>
                <For each={PLAYS}>{p => <option value={p}>{t(`c.chop.l.p.${p}`)}</option>}</For>
              </select>
            </label>
            <label class="chopfield"><span>{t('c.chop.l.kind')}</span>
              <select title={t('u.zoneNum')} class="sel chopsel" aria-label={t('c.chop.l.kind')} value={l.kind} onChange={e => setOne(i(), { kind: e.currentTarget.value as LoopView['kind'] })}>
                <For each={KINDS}>{k => <option value={k}>{t(`c.chop.l.k.${k}`)}</option>}</For>
              </select>
            </label>
            {numIn(t('c.chop.l.start'), () => l.start, 0, top(), 1, x => setOne(i(), { start: x }))}
            {numIn(t('c.chop.l.end'), () => l.end, 1, top(), 1, x => setOne(i(), { end: x }))}
            {numIn(t('c.chop.l.count'), () => l.count, 0, 999, 1, x => setOne(i(), { count: x }))}
            {numIn(t('c.chop.l.xfade'), () => l.xfadeMs, 0, 1000, 0.5, x => setOne(i(), { xfadeMs: x }), () => l.kind === 'alternate')}
            <button class="smallbtn" aria-label={t('c.chop.l.remove', { n: i() + 1 })} title={t('c.chop.l.remove', { n: i() + 1 })}
              onClick={() => put(loops().filter((_, j) => j !== i()))}>×</button>
          </div>
        )}
      </For>
    </Show>
  );
}

// ------------------------------------------------------------------ drawn envelopes

const W = 320, H = 90;
/** Steps a bent segment is drawn in. */
const SEG_STEPS = 16;
/** A segment's progress 0..1 at `u` 0..1 of its time, bent by its end point's `shape` −1..1 (`synth::curve`, `synth::bend`). */
export const bendAt = (u: number, shape: number) => {
  const g = 8 ** Math.max(-1, Math.min(1, shape)), x = Math.max(0, Math.min(1, u));
  return x / (x + g * (1 - x));
};
/** The shape that puts a segment from level `a` to `b` through level `mid` half way along its time (−1..1). */
export function shapeFor(a: number, b: number, mid: number): number {
  if (Math.abs(b - a) < 1e-6) return 0;
  const c = Math.max(1 / 9, Math.min(8 / 9, (mid - a) / (b - a)));
  // bendAt(½) = 1 / (1 + g): g = 1/c − 1
  return Math.round(Math.max(-1, Math.min(1, Math.log(1 / c - 1) / Math.log(8))) * 1000) / 1000;
}

/** A point editor for one envelope: time across (seconds), level up. Drag a point; double-click to add one; select a point
 *  and press Delete to remove it, or "Hold here" to make it the sustain point. Each gesture is one undo step. */
export function ChopEnvEditor(props: { env: EnvView; target: EnvTarget; onChange: (e: EnvView, label: string) => void }): JSX.Element {
  const [live, setLive] = createSignal<EnvView | null>(null);
  const [pick, setPick] = createSignal(0);
  const env = () => live() ?? props.env;
  const bipolar = () => props.target !== 'volume';
  const span = () => Math.max(0.5, (env().points.at(-1)?.t ?? 0) * 1.25);
  const x = (tm: number) => (tm / span()) * W;
  const y = (lv: number) => (bipolar() ? (1 - (lv + 1) / 2) : 1 - lv) * H;
  const at = (px: number, py: number) => ({ t: Math.max(0, (px / W) * span()), level: clampN(bipolar() ? 1 - (py / H) * 2 : 1 - py / H, bipolar() ? -1 : 0, 1) });
  let svg!: SVGSVGElement;
  const local = (e: { clientX: number; clientY: number }) => {
    const r = svg.getBoundingClientRect();
    return { px: ((e.clientX - r.left) / Math.max(1, r.width)) * W, py: ((e.clientY - r.top) / Math.max(1, r.height)) * H };
  };
  // each segment drawn as the engine plays it: bent by its end point's shape (`synth::curve`, g = 8^shape)
  const seg = (i: number) => {
    const ps = env().points, a = ps[i - 1], b = ps[i];
    let d = '';
    for (let k = 1; k <= SEG_STEPS; k++) {
      const u = k / SEG_STEPS, lv = a.level + (b.level - a.level) * bendAt(u, b.shape);
      d += `L${x(a.t + (b.t - a.t) * u).toFixed(1)},${y(lv).toFixed(1)}`;
    }
    return d;
  };
  const path = () => env().points.map((p, i) => (i ? seg(i) : `M${x(p.t).toFixed(1)},${y(p.level).toFixed(1)}`)).join(' ');
  // drag a segment up or down: its middle follows the pointer (the end point's shape, −1..1)
  const bendDrag = (e: PointerEvent, i: number) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    setPick(i);
    const base = props.env;
    const a = base.points[i - 1], b = base.points[i];
    if (!a || !b || Math.abs(b.level - a.level) < 1e-6) return;
    let moved = false;
    track(ev => {
      moved = true;
      const { py } = local(ev);
      const mid = bipolar() ? 1 - (py / H) * 2 : 1 - py / H;
      const pts = base.points.slice();
      pts[i] = { ...pts[i], shape: shapeFor(a.level, b.level, mid) };
      setLive({ ...base, points: pts });
    }, () => {
      const v = live();
      setLive(null);
      if (moved && v) props.onChange(v, t('c.chop.e.bendUndo'));
    }, 'ns-resize', e.pointerId);
  };
  const drag = (e: PointerEvent, i: number) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    setPick(i);
    const base = props.env, s0 = span();
    let moved = false;
    track(ev => {
      moved = true;
      const r = svg.getBoundingClientRect(), px = ((ev.clientX - r.left) / Math.max(1, r.width)) * W, py = ((ev.clientY - r.top) / Math.max(1, r.height)) * H;
      const p = { t: Math.max(0, (px / W) * s0), level: clampN(bipolar() ? 1 - (py / H) * 2 : 1 - py / H, bipolar() ? -1 : 0, 1) };
      const pts = base.points.slice();
      // a point stays between its neighbours in time (the first at 0 or later)
      const lo = i > 0 ? pts[i - 1].t : 0, hi = i < pts.length - 1 ? pts[i + 1].t : Infinity;
      pts[i] = { ...pts[i], t: clampN(p.t, lo, hi), level: p.level };
      setLive({ ...base, points: pts });
    }, () => {
      const v = live();
      setLive(null);
      if (moved && v) props.onChange(v, t('c.chop.e.moveUndo'));
    }, 'grabbing', e.pointerId);
  };
  const add = (e: MouseEvent) => {
    const { px, py } = local(e), p = at(px, py), pts = env().points;
    if (pts.length >= MAX_ENV_POINTS) return;
    const i = pts.findIndex(q => q.t > p.t), k = i < 0 ? pts.length : i;
    const next = [...pts.slice(0, k), { ...p, shape: 0 }, ...pts.slice(k)];
    setPick(k);
    props.onChange({ ...env(), points: next, sustain: env().sustain >= k ? env().sustain + 1 : env().sustain }, t('c.chop.e.addUndo'));
  };
  const remove = () => {
    const pts = env().points, i = pick();
    if (pts.length < 2 || i >= pts.length) return;
    const s = env().sustain;
    props.onChange({ ...env(), points: pts.filter((_, j) => j !== i), sustain: Math.max(0, s > i ? s - 1 : Math.min(s, pts.length - 2)) }, t('c.chop.e.delUndo'));
    setPick(Math.max(0, i - 1));
  };
  const key = (e: KeyboardEvent) => {
    if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); remove(); }
    else if (e.key === 'ArrowLeft') setPick(Math.max(0, pick() - 1));
    else if (e.key === 'ArrowRight') setPick(Math.min(env().points.length - 1, pick() + 1));
  };
  const sel = () => env().points[Math.min(pick(), env().points.length - 1)];
  return (
    <div class="chopenv">
      <svg ref={svg} class="chopenvsvg" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" tabindex={0} role="img"
        aria-label={t('c.chop.e.tip')} onDblClick={add} onKeyDown={key}>
        <Show when={bipolar()}><line class="chopenvmid" x1={0} x2={W} y1={H / 2} y2={H / 2} /></Show>
        <path class="chopenvline" d={path()} />
        <For each={env().points.slice(1)}>
          {(p, k) => (
            <path class="chopenvseg" d={`M${x(env().points[k()].t).toFixed(1)},${y(env().points[k()].level).toFixed(1)}${seg(k() + 1)}`}
              onPointerDown={e => bendDrag(e, k() + 1)} onDblClick={e => e.stopPropagation()}>
              <title>{t('c.chop.e.bendTip', { n: k() + 2, shape: p.shape.toFixed(2) })}</title>
            </path>
          )}
        </For>
        <For each={env().points}>
          {(p, i) => (
            <circle class={['chopenvpt', { on: i() === pick(), sus: i() === env().sustain }]} cx={x(p.t)} cy={y(p.level)} r={i() === env().sustain ? 5 : 4}
              onPointerDown={e => drag(e, i())} onDblClick={e => e.stopPropagation()}>
              <title>{t('c.chop.e.point', { n: i() + 1, t: p.t.toFixed(3), level: p.level.toFixed(2) })}</title>
            </circle>
          )}
        </For>
      </svg>
      <div class="chopenvbar">
        <span class="mut">{t('c.chop.e.point', { n: Math.min(pick(), env().points.length - 1) + 1, t: (sel()?.t ?? 0).toFixed(3), level: (sel()?.level ?? 0).toFixed(2) })}</span>
        <button class={['smallbtn', { on: pick() === env().sustain }]} title={t('c.chop.e.sustainTip')}
          onClick={() => props.onChange({ ...env(), sustain: Math.min(pick(), env().points.length - 1) }, t('c.chop.e.sustainUndo'))}>{t('c.chop.e.sustain')}</button>
        <button class="smallbtn" disabled={env().points.length < 2} title={t('c.chop.e.delTip')} onClick={remove}>{t('c.chop.e.del')}</button>
      </div>
    </div>
  );
}

const DEPTH: Record<EnvTarget, [number, number, number]> = { volume: [0, 0, 0], pan: [-100, 100, 1], pitch: [-4800, 4800, 10], cutoff: [-9600, 9600, 50] };

/** The selected zone's drawn envelopes: pick what it moves, draw it, set its depth; Off takes it away. */
export function ChopEnvelopes(props: MoreProps): JSX.Element {
  const [target, setTarget] = createSignal<EnvTarget>('volume');
  const zi = () => props.sel()[0];
  const z = () => zonesOf(props.doc())[zi()];
  const env = () => (z() ? envOf(z()!, target()) : null);
  const what = () => t(`c.chop.e.t.${target()}`);
  const put = (e: EnvView | null, label: string) => props.save(d => props.sel().reduce((x, i) => {
    let y = withEnv(x, i, target(), e);
    // a filter envelope on a zone with no filter: one opens it (a low-pass from 500 Hz)
    const zz = zonesOf(y)[i];
    if (e && target() === 'cutoff' && zz && zz.eff.cutoff == null) y = withEnvCutoff(y, i, 500);
    return y;
  }, d), label);
  return (
    <Show when={z()}>
      <span class="chopsub">{t('c.chop.e.title')}
        <span class="chopenvtabs" role="radiogroup" aria-label={t('c.chop.e.title')}>
          <For each={ENV_TARGETS}>
            {k => (
              <button title={t('u.envTarget')} role="radio" class={['smallbtn', { on: target() === k, has: !!(z() && envOf(z()!, k)) }]} aria-checked={target() === k ? 'true' : 'false'}
                onClick={() => setTarget(k)}>{t(`c.chop.e.t.${k}`)}</button>
            )}
          </For>
        </span>
      </span>
      <Show when={env()} fallback={
        <button class="smallbtn" title={t('c.chop.e.onTip', { what: what() })} onClick={() => put(defaultEnv(target()), t('c.chop.e.undo', { what: what() }))}>{t('c.chop.e.on')}</button>
      }>
        {e => (
          <>
            <div class="chopenvwrap">
              <ChopEnvEditor env={e()} target={target()} onChange={(v, label) => put(v, t('c.chop.e.undo', { what: `${what()}: ${label}` }))} />
            </div>
            <Show when={target() !== 'volume'}>
              {numIn(t(`c.chop.e.depth.${target()}`), () => e().depth, DEPTH[target()][0], DEPTH[target()][1], DEPTH[target()][2], x => put({ ...e(), depth: x }, t('c.chop.e.undo', { what: what() })))}
            </Show>
            <Show when={target() === 'cutoff'}>
              {numIn(t('c.chop.e.cutoff'), () => Math.round(+(z()?.eff.cutoff ?? 500)), 20, 20000, 10, x => props.save(d => props.sel().reduce((y, i) => withEnvCutoff(y, i, x), d), t('c.chop.e.undo', { what: what() })))}
            </Show>
            <button class="smallbtn" title={t('c.chop.e.offTip')} onClick={() => put(null, t('c.chop.e.undo', { what: what() }))}>{t('c.chop.e.off')}</button>
          </>
        )}
      </Show>
    </Show>
  );
}

/** The zone's filter cutoff (Hz) for its drawn filter envelope to move. */
function withEnvCutoff(doc: SfzDoc, zi: number, hz: number): SfzDoc {
  return editZoneOps(doc, zi, { cutoff: String(Math.round(clampN(hz, 20, 20000))) });
}
