// Chop's Multi pages (design §6 "Zones" and "Parts and outputs"): the parts list (up to eight parts, each its own zone
// map, picked by MIDI channel and key range, with level, pan, transpose, mute and solo) above the zone editor of the
// selected part, a key × velocity map (keys across, velocity up). Click selects a zone (Shift adds), its edges drag to
// change its keys and velocities, its body drags to move it; the fields set root, tune, volume, pan, loop, round robin,
// release trigger and crossfades; zones are added from the project's samples, or by dropping a sample from the Browser
// onto the map. Every gesture is one undo step rewriting the part's SFZ text through the channel (chanOp); the engine
// side is dsp/suite/chop/parts.rs and multi.rs.
import { For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { be } from '../api/backend';
import { VOL_UNITY, type Channel, type ChopState, type Id } from '../api/types';
import {
  addZone, chopOf, defaultLoop, deleteZones, duplicateZones, editZone, MAX_PARTS, moveZones, parseSfz, partsOf, resizeZones, withChop, withPartAdded,
  withPartMap, withLoops, withPartRemoved, withPartSet, zonesOf, zoneView, type PartSet, type SfzDoc, type ZoneEdit, type ZoneView,
} from '../lib/chop';
import { t } from '../lib/i18n';
import { noteName } from '../lib/pitch';
import { createSignal } from '../lib/reactive';
import { commit } from '../state/edit';
import { setShownPart, shownPart } from '../state/chopImport';
import { chanById, chanOp } from '../state/pattern';
import { setPreviewWave } from '../state/previewWave';
import { allocId, insName, S } from '../state/store';
import { say, setU } from '../state/ui';
import { track } from '../ui/drag';
import { ChopEnvelopes, ChopGroupWhen, ChopLayerBar, ChopLoops, ChopZoneLayer, inLayer, type MoreProps } from './ChopZoneMore';

const KEYS = Array.from({ length: 128 }, (_, k) => k);
const CHANS = Array.from({ length: 17 }, (_, k) => k);


/** One gesture's edit of a part's map: the new state, or nothing when the map did not change. */
function mapEdit(c: Channel, part: number, f: (d: SfzDoc) => SfzDoc): ChopState | null {
  const v = chopOf(c);
  if (!v) return null;
  const p = partsOf(v)[part];
  if (!p) return null;
  const d = parseSfz(p.sfz), n = f(d);
  return n === d ? null : withPartMap(v, part, n);
}

/** Commits a Chop state as one undo step. */
const put = (c: Channel, v: ChopState | null, label: string) => {
  if (!v) return false;
  commit([chanOp(withChop(c, v))], label);
  return true;
};

/** Zones for project sources `ids`, made where they were dropped: the first on key `key`, the next on the keys above it
 *  (a folder of hits lands chromatically), each on its own key with that key as its root. One undo step. */
export function chopDropZones(chanId: Id, part: number, key: number, ids: Id[]) {
  const c = chanById(chanId);
  if (!c || !ids.length) return;
  const v = mapEdit(c, part, d => ids.reduce((x, id, i) => { const k = Math.min(127, key + i); return addZone(x, id, k, k, k); }, d));
  if (put(c, v, t('c.chop.z.addUndo'))) say(t('c.chop.z.dropped', { n: ids.length, key: noteName(key) }));
}

/** Where a drop at `x` over a Chop zone map lands: its channel, part and key (Browser.tsx asks while a sample is dragged). */
export function chopZoneTarget(el: Element | null, x: number): { chanId: Id; part: number; key: number } | null {
  const m = el?.closest<HTMLElement>('[data-chop-zones]');
  if (!m) return null;
  const r = m.getBoundingClientRect();
  const key = Math.max(0, Math.min(127, Math.floor(((x - r.left) / Math.max(1, r.width)) * 128)));
  return { chanId: Number(m.dataset.chopZones), part: Number(m.dataset.chopPart ?? 0), key };
}

export function ChopParts(props: { c: Channel }) {
  const ch = () => chanById(props.c.id) ?? props.c;
  const v = () => chopOf(ch());
  const parts = () => partsOf(v());
  const sel = () => Math.min(parts().length - 1, shownPart()[props.c.id] ?? 0);
  const pick = (i: number) => setShownPart({ ...shownPart(), [props.c.id]: i });
  const setPart = (i: number, patch: Partial<PartSet>, what: string) => {
    const s = v(); if (!s) return;
    put(ch(), withPartSet(s, i, patch), t('c.chop.p.setUndo', { n: i + 1, what }));
  };
  const add = () => {
    const s = v(); if (!s || parts().length >= MAX_PARTS) return;
    put(ch(), withPartAdded(s), t('c.chop.p.addUndo'));
    pick(parts().length - 1);
    say(t('c.chop.p.added', { n: parts().length }));
  };
  // a part's own output: Main (the channel's route), an insert, or a new insert made for it (one undo step)
  const setOut = (i: number, val: string) => {
    const s = v(); if (!s) return;
    const what = t('c.chop.p.out');
    if (val !== 'new') {
      const out = val === '' ? null : Number(val);
      if (put(ch(), withPartSet(s, i, { out }), t('c.chop.p.setUndo', { n: i + 1, what }))) {
        say(out == null ? t('c.chop.p.outMain', { n: i + 1 }) : t('c.chop.p.outTo', { n: i + 1, name: insName(S.project.inserts.find(m => m.id === out)!) }));
      }
      return;
    }
    const id = allocId(), name = t('c.chop.p.outName', { chan: ch().name, n: i + 1 });
    commit([
      { op: 'putInsert', insert: { id, name, color: ch().color, vol: VOL_UNITY, pan: 0, muted: false, solo: false, fx: [] } },
      chanOp(withChop(ch(), withPartSet(s, i, { out: id }))),
    ], t('c.chop.p.outNewUndo', { n: i + 1 }));
    say(t('c.chop.p.outNew', { n: i + 1, name }));
  };
  const remove = (i: number) => {
    const s = v(); if (!s || parts().length < 2) return;
    put(ch(), withPartRemoved(s, i), t('c.chop.p.removeUndo', { n: i + 1 }));
    pick(Math.max(0, Math.min(i, parts().length - 1)));
  };
  const num = (i: number, k: 'level' | 'pan' | 'transpose', lo: number, hi: number, step: number, what: string) => (
    <input class="textin chopnum" type="number" min={lo} max={hi} step={step} aria-label={t('c.chop.p.of', { n: i + 1, what })} title={what}
      value={k === 'pan' ? Math.round(parts()[i].set.pan * 100) : parts()[i].set[k]}
      onChange={e => { const x = +e.currentTarget.value; if (Number.isFinite(x)) setPart(i, { [k]: k === 'pan' ? x / 100 : x }, what); }} />
  );
  const key = (i: number, k: 'lokey' | 'hikey', what: string) => (
    <select class="sel chopsel" aria-label={t('c.chop.p.of', { n: i + 1, what })} title={what} value={String(parts()[i].set[k])}
      onChange={e => setPart(i, { [k]: +e.currentTarget.value }, what)}>
      <For each={KEYS}>{x => <option value={String(x)}>{noteName(x)}</option>}</For>
    </select>
  );
  return (
    <div class="chopparts" role="group" aria-label={t('c.chop.p.title')}>
      <div class="chophead">
        <span class="lab" title={t('c.chop.p.tip')}>{t('c.chop.p.title')}</span>
        <span class="mut">{t('c.chop.p.mix')}</span>
        <button class="smallbtn" disabled={parts().length >= MAX_PARTS} title={t('c.chop.p.addTip')} onClick={add}>{t('c.chop.p.add')}</button>
      </div>
      <div class="chopplist" role="radiogroup" aria-label={t('c.chop.p.pick')}>
        <For each={parts()}>
          {(p, i) => (
            <div class={['chopprow', { on: i() === sel() }]}>
              <button role="radio" aria-checked={i() === sel() ? 'true' : 'false'} class="chopppick" title={t('c.chop.p.pickTip')} onClick={() => pick(i())}>
                {t('c.chop.p.name', { n: i() + 1 })} <span class="mut">{t('c.chop.p.zones', { n: zonesOf(parseSfz(p.sfz)).length })}</span>
              </button>
              <select class="sel chopsel" aria-label={t('c.chop.p.of', { n: i() + 1, what: t('c.chop.p.chan') })} title={t('c.chop.p.chanTip')} value={String(p.set.chan)}
                onChange={e => setPart(i(), { chan: +e.currentTarget.value }, t('c.chop.p.chan'))}>
                <For each={CHANS}>{x => <option value={String(x)}>{x ? t('c.chop.p.ch', { n: x }) : t('c.chop.p.any')}</option>}</For>
              </select>
              {key(i(), 'lokey', t('c.chop.p.lokey'))}{key(i(), 'hikey', t('c.chop.p.hikey'))}
              {num(i(), 'level', -60, 12, 0.5, t('c.chop.p.level'))}
              {num(i(), 'pan', -100, 100, 1, t('c.chop.p.pan'))}
              {num(i(), 'transpose', -48, 48, 1, t('c.chop.p.transpose'))}
              <select class="sel chopsel" aria-label={t('c.chop.p.of', { n: i() + 1, what: t('c.chop.p.out') })} title={t('c.chop.p.outTip')}
                value={p.set.out == null ? '' : String(p.set.out)} onChange={e => setOut(i(), e.currentTarget.value)}>
                <option value="">{t('c.chop.p.main')}</option>
                <For each={S.project.inserts}>{m => <option value={String(m.id)}>{insName(m)}</option>}</For>
                <option value="new">{t('c.chop.p.outNewOpt')}</option>
              </select>
              <button class={['smallbtn', { on: p.set.mute }]} aria-pressed={p.set.mute ? 'true' : 'false'} title={t('c.chop.p.muteTip')}
                onClick={() => setPart(i(), { mute: !p.set.mute }, t('c.chop.p.mute'))}>M</button>
              <button class={['smallbtn', { on: p.set.solo }]} aria-pressed={p.set.solo ? 'true' : 'false'} title={t('c.chop.p.soloTip')}
                onClick={() => setPart(i(), { solo: !p.set.solo }, t('c.chop.p.solo'))}>S</button>
              <button class="smallbtn" disabled={parts().length < 2} aria-label={t('c.chop.p.remove', { n: i() + 1 })} title={t('c.chop.p.remove', { n: i() + 1 })}
                onClick={() => remove(i())}>×</button>
            </div>
          )}
        </For>
      </div>
      <ChopZones c={props.c} part={sel()} />
    </div>
  );
}

type Gesture = { kind: 'move' } | { kind: 'edge'; edge: 'lokey' | 'hikey' | 'lovel' | 'hivel' };

export function ChopZones(props: { c: Channel; part: number }): JSX.Element {
  const ch = () => chanById(props.c.id) ?? props.c;
  const doc = () => parseSfz(partsOf(chopOf(ch()))[props.part]?.sfz ?? '');
  const [preview, setPreview] = createSignal<SfzDoc | null>(null);
  const shown = () => preview() ?? doc();
  const zones = () => zonesOf(shown()).map(zoneView);
  // the selection belongs to the part it was made in
  const [selected, setSelected] = createSignal<{ part: number; zones: number[] }>({ part: -1, zones: [] });
  const setSel = (zones: number[]) => setSelected({ part: props.part, zones });
  const live = () => (selected().part === props.part ? selected().zones : []).filter(i => i < zones().length);
  const first = () => zones()[live()[0]];
  const sources = () => S.project.sources ?? [];
  const srcName = (id: number | null) => sources().find(s => s.id === id)?.name ?? (id == null ? '?' : `src${id}`);
  let map!: HTMLDivElement;

  const save = (f: (d: SfzDoc) => SfzDoc, label: string) => put(ch(), mapEdit(ch(), props.part, f), label);
  // the layer the map is shown at (zones outside it dimmed), and what the layer, group, loop and envelope sections edit
  const [view, setView] = createSignal(0);
  const frames = (zi: number) => {
    const s = sources().find(x => x.id === zones()[zi]?.source);
    return s ? Math.max(16, Math.round(s.dur * s.sr)) : 48_000;
  };
  const more: MoreProps = { doc, sel: live, save, frames, onSelect: zs => setSel(zs) };
  const audition = (z: ZoneView) => {
    if (z.source == null) return;
    const key = 'src:' + z.source, name = srcName(z.source);
    setU('previewPath', key);
    be().previewSource(z.source).then(w => setPreviewWave(key, name, w)).catch(() => setU('previewPath', null));
  };
  const down = (e: PointerEvent, zi: number, g: Gesture) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    map.focus({ preventScroll: true }); // Delete, Ctrl+D and Ctrl+A act on the selection
    const already = live().includes(zi);
    const picked = e.shiftKey ? (already ? live().filter(i => i !== zi) : [...live(), zi]) : already ? live() : [zi];
    setSel(picked);
    if (!picked.includes(zi)) return;
    const r = map.getBoundingClientRect(), x0 = e.clientX, y0 = e.clientY, d0 = doc();
    let moved = false;
    track(ev => {
      const dk = Math.round(((ev.clientX - x0) / Math.max(1, r.width)) * 128), dv = Math.round(((y0 - ev.clientY) / Math.max(1, r.height)) * 128);
      if (!moved && Math.abs(ev.clientX - x0) + Math.abs(ev.clientY - y0) < 3) return;
      moved = true;
      setPreview(g.kind === 'move' ? moveZones(d0, picked, dk, dv) : resizeZones(d0, picked, g.edge, g.edge.endsWith('key') ? dk : dv));
    }, () => {
      const p = preview();
      setPreview(null);
      if (!moved) { if (!e.shiftKey) audition(zones()[zi]); return; }
      if (p) put(ch(), mapEdit(ch(), props.part, () => p), t(g.kind === 'move' ? 'c.chop.z.moveUndo' : 'c.chop.z.sizeUndo'));
    }, g.kind === 'move' ? 'grabbing' : g.edge.endsWith('key') ? 'ew-resize' : 'ns-resize', e.pointerId);
  };
  const set = (e: ZoneEdit, what: string) => {
    const zs = live(); if (!zs.length) return;
    save(d => zs.reduce((x, zi) => editZone(x, zi, e), d), t('c.chop.z.setUndo', { what }));
  };
  const addFrom = (id: number) => {
    const zs = zones(), top = zs.length ? Math.max(...zs.map(z => z.hikey)) : -1;
    const k = zs.length ? Math.min(127, top + 1) : 60;
    if (save(d => (zs.length ? addZone(d, id, k, k, k) : addZone(d, id, 0, 127, 60)), t('c.chop.z.addUndo'))) {
      setSel([zs.length]);
      say(t('c.chop.z.added', { name: srcName(id) }));
    }
  };
  const dup = () => {
    const zs = live(); if (!zs.length) return;
    if (save(d => duplicateZones(d, zs), t('c.chop.z.dupUndo'))) setSel(zs.map((zi, i) => zi + i + 1));
  };
  const del = () => {
    const zs = live(); if (!zs.length) return;
    if (save(d => deleteZones(d, zs), t('c.chop.z.delUndo', { n: zs.length }))) setSel([]);
  };
  const key = (e: KeyboardEvent) => {
    if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); del(); }
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'd') { e.preventDefault(); dup(); }
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') { e.preventDefault(); setSel(zones().map((_, i) => i)); }
    else if (e.key === 'Escape') setSel([]);
  };
  const box = (z: ZoneView): JSX.CSSProperties => {
    const lv = Math.max(0, z.lovel);
    return {
      left: `${(z.lokey / 128) * 100}%`, width: `${((z.hikey - z.lokey + 1) / 128) * 100}%`,
      bottom: `${(lv / 128) * 100}%`, height: `${((z.hivel - lv + 1) / 128) * 100}%`,
    };
  };
  const field = (label: string, k: keyof ZoneView, lo: number, hi: number, step = 1) => (
    <label class="chopfield"><span>{label}</span>
      <input title={t('u.zoneNum')} class="textin chopnum" type="number" min={lo} max={hi} step={step} aria-label={label}
        value={first() ? (first()![k] as number) : ''} disabled={!first()}
        onChange={e => { const x = +e.currentTarget.value; if (Number.isFinite(x)) set({ [k]: Math.max(lo, Math.min(hi, x)) }, label); }} />
    </label>
  );
  const keyField = (label: string, k: 'root' | 'lokey' | 'hikey' | 'xfinLokey' | 'xfinHikey' | 'xfoutLokey' | 'xfoutHikey') => (
    <label class="chopfield"><span>{label}</span>
      <select title={t('u.zoneNum')} class="sel chopsel" aria-label={label} disabled={!first()} value={String(first()?.[k] ?? 60)} onChange={e => set({ [k]: +e.currentTarget.value }, label)}>
        <For each={KEYS}>{x => <option value={String(x)}>{noteName(x)}</option>}</For>
      </select>
    </label>
  );
  const toggle = (label: string, k: 'loop' | 'release', tip: string) => (
    <button class={['smallbtn', { on: !!first()?.[k] }]} aria-pressed={first()?.[k] ? 'true' : 'false'} disabled={!first()} title={tip}
      onClick={() => {
        // a loop switched on where the zone has no loop points: one over most of the recording (the loop list edits it)
        const zs = zonesOf(doc());
        if (k === 'loop' && !first()?.loop && live().some(zi => zs[zi] && zs[zi].eff.loop_end == null && zs[zi].eff.loopend == null)) {
          save(d => live().reduce((x, zi) => withLoops(x, zi, [defaultLoop(frames(zi))]), d), t('c.chop.z.setUndo', { what: label }));
          return;
        }
        set({ [k]: !first()?.[k] }, label);
      }}>{label}</button>
  );
  return (
    <div class="chopzones">
      <div class="chophead">
        <span class="lab" title={t('c.chop.z.tip')}>{t('c.chop.z.title', { n: props.part + 1 })}</span>
        <select class="sel chopsel" aria-label={t('c.chop.z.add')} title={t('c.chop.z.addTip')} value=""
          onChange={e => { const id = +e.currentTarget.value; e.currentTarget.value = ''; if (id) addFrom(id); }}>
          <option value="">{t('c.chop.z.add')}</option>
          <For each={sources()}>{s => <option value={String(s.id)}>{s.name}</option>}</For>
        </select>
        <button class="smallbtn" disabled={!live().length} title={t('c.chop.z.dupTip')} onClick={dup}>{t('c.chop.z.dup')}</button>
        <button class="smallbtn" disabled={!live().length} title={t('c.chop.z.delTip')} onClick={del}>{t('c.chop.z.del')}</button>
      </div>
      <ChopLayerBar {...more} view={view} setView={setView} />
      <div class="chopmap" ref={map} tabindex={0} role="listbox" aria-multiselectable="true" aria-label={t('c.chop.z.map')}
        data-chop-zones={String(props.c.id)} data-chop-part={String(props.part)} onKeyDown={key}
        onPointerDown={e => { if (e.target === map && !e.shiftKey) setSel([]); }}>
        <Show when={!zones().length}><div class="chopempty">{t('c.chop.z.empty')}</div></Show>
        <For each={zones()}>
          {(z, i) => (
            <div class={['chopzone', { on: live().includes(i()), rel: z.release, dim: !inLayer(shown(), i(), view()) }]} style={box(z)} role="option"
              aria-selected={live().includes(i()) ? 'true' : 'false'}
              title={t('c.chop.z.zoneTip', { name: srcName(z.source), lo: noteName(z.lokey), hi: noteName(z.hikey), lv: z.lovel, hv: z.hivel, root: noteName(z.root) })}
              onPointerDown={e => down(e, i(), { kind: 'move' })}>
              <span class="chopzl">{noteName(z.root)}<Show when={z.seqLength > 1}><sup>{z.seqPosition}</sup></Show></span>
              <div class="chopedge l" onPointerDown={e => down(e, i(), { kind: 'edge', edge: 'lokey' })} />
              <div class="chopedge r" onPointerDown={e => down(e, i(), { kind: 'edge', edge: 'hikey' })} />
              <div class="chopedge t" onPointerDown={e => down(e, i(), { kind: 'edge', edge: 'hivel' })} />
              <div class="chopedge b" onPointerDown={e => down(e, i(), { kind: 'edge', edge: 'lovel' })} />
            </div>
          )}
        </For>
      </div>
      <div class="chopkeys" aria-hidden="true">
        <For each={[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]}>{o => <span style={{ left: `${((o * 12) / 128) * 100}%` }}>{noteName(o * 12)}</span>}</For>
      </div>
      <Show when={first()}>
        {z => (
          <div class="chopfields">
            <label class="chopfield wide"><span>{t('c.chop.z.sample')}</span>
              <select title={t('u.zoneSample')} class="sel chopsel" aria-label={t('c.chop.z.sample')} value={String(z().source ?? '')} onChange={e => set({ source: +e.currentTarget.value }, t('c.chop.z.sample'))}>
                <Show when={z().source == null}><option value="">?</option></Show>
                <For each={sources()}>{s => <option value={String(s.id)}>{s.name}</option>}</For>
              </select>
            </label>
            <Show when={live().length > 1}><span class="mut">{t('c.chop.z.many', { n: live().length })}</span></Show>
            {keyField(t('c.chop.z.root'), 'root')}
            {keyField(t('c.chop.z.lokey'), 'lokey')}
            {keyField(t('c.chop.z.hikey'), 'hikey')}
            {field(t('c.chop.z.lovel'), 'lovel', 0, 127)}
            {field(t('c.chop.z.hivel'), 'hivel', 0, 127)}
            {field(t('c.chop.z.tune'), 'tune', -2400, 2400)}
            {field(t('c.chop.z.volume'), 'volume', -60, 12, 0.5)}
            {field(t('c.chop.z.pan'), 'pan', -100, 100)}
            {field(t('c.chop.z.rrPos'), 'seqPosition', 1, 16)}
            {field(t('c.chop.z.rrLen'), 'seqLength', 1, 16)}
            {toggle(t('c.chop.z.loop'), 'loop', t('c.chop.z.loopTip'))}
            {toggle(t('c.chop.z.release'), 'release', t('c.chop.z.releaseTip'))}
            <span class="chopsub">{t('c.chop.z.xfade')}</span>
            {field(t('c.chop.z.xfinLovel'), 'xfinLovel', 0, 127)}
            {field(t('c.chop.z.xfinHivel'), 'xfinHivel', 0, 127)}
            {field(t('c.chop.z.xfoutLovel'), 'xfoutLovel', 0, 127)}
            {field(t('c.chop.z.xfoutHivel'), 'xfoutHivel', 0, 127)}
            {keyField(t('c.chop.z.xfinLokey'), 'xfinLokey')}
            {keyField(t('c.chop.z.xfinHikey'), 'xfinHikey')}
            {keyField(t('c.chop.z.xfoutLokey'), 'xfoutLokey')}
            {keyField(t('c.chop.z.xfoutHikey'), 'xfoutHikey')}
            <ChopZoneLayer {...more} view={view} />
            <ChopGroupWhen {...more} />
            <ChopLoops {...more} />
            <ChopEnvelopes {...more} />
          </div>
        )}
      </Show>
    </div>
  );
}
