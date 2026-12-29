import { fxDisplayName, fxBrandAliases, instrumentBrandAliases, toolBrandAliases, toolDisplayName, instrumentBrandRole, toolBrandRole, fxBrandRole } from '../lib/brandNames';
// The Browser's Plugins tab: every instrument and effect in one list. An instrument clicked, or
// dragged onto the Channel Rack (between rows), becomes a channel of its own and opens its window,
// ready to play; dropped on a Playlist track it becomes that track's instrument (Ableton style:
// note clips drawn on the track play it, no patterns). An effect clicked lands on the selected channel's
// mixer insert (the channel gets a free insert first when it has none) or the selected insert;
// dragged, on the channel row or mixer strip it is dropped on. The suite's own panels (Compass,
// Dig, Styles) open from here too.
import { FAMILY, skin } from '../lib/color';
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import type { BuiltinKind, Channel, Id, Op } from '../api/types';
import { t, tName } from '../lib/i18n';
import { chopCatalog, chopOf, withChopOn } from '../lib/chop';
import { groveCatalog, withGroveOn } from '../lib/grove';
import { routeNewChannels } from '../lib/mixer';
import { shelfEffects, shelfInstruments, type ShelfFx, type ShelfInst, type ShelfTool } from '../lib/pluginShelf';
import { pulsePresetOp } from '../lib/pulse';
import { onMount } from '../lib/reactive';
import { vertexCatalog, withVertexOn } from '../lib/vertex';
import * as A from '../state/actions';
import { toggleCompass } from '../state/compass';
import { openDig } from '../state/dig';
import { openNebula } from '../state/nebula';
import { commit } from '../state/edit';
import { addChannelOps, chanById, chanOp, channels, pickedChannel, selectChannel } from '../state/pattern';
import { ensurePluginScan, pluginScan, runPluginScan } from '../state/pluginScan';
import { allocId, rawOf, S } from '../state/store';
import { openMenu, say, setU, U } from '../state/ui';
import { track } from '../ui/drag';
import { FX_ORDER, FxTile } from '../ui/icons';
import { purposeOf } from '../lib/fxPurpose';
import { FX_ALIASES, INST_ALIASES, TOOL_ALIASES, exactAlias, matchScore, prepare } from '../lib/fxSearch';
import { MAIN } from '../lib/fxSuggest';
import { pluginQuery as q, setPluginQuery as setQ } from '../state/pluginLookup';
import { InstIcon } from '../ui/instIcons';
import { toggleChannelWindow } from './ChannelWindow';
import { gridPoint } from './Playlist';
import { adoptOnTrack, putInstrumentOnTrack } from '../state/instrumentTracks';
import { chopBy, chopMenuItems, type ChopHow } from '../state/chopImport';
import { openStyles } from './Styles';
import { openTrackpad } from '../state/trackpad';

// ---------------------------------------------------------------- instruments

/** The channel an instrument makes (and any op that has to follow it in the same undo step). */
function instChannel(it: ShelfInst, id: Id): { c: Channel; then: Op[] } | null {
  if (it.kind === 'plugin') { const c = pickedChannel({ kind: 'plugin', plugin: it.plugin }, id); return c && { c, then: [] }; }
  if (it.kind === 'builtin') {
    const c = it.inst === 'synth' || it.inst === 'hybrid' ? pickedChannel({ kind: it.inst, preset: null }, id) : pickedChannel({ kind: it.inst }, id);
    return c && { c, then: [] };
  }
  // the suite's synth-channel instruments: a Synth channel, then the instrument on it
  const base = pickedChannel({ kind: 'synth', preset: null }, id);
  if (!base) return null;
  const c = { ...base, name: it.name, color: it.color } as Channel;
  if (it.inst === 'vertex') { const cat = vertexCatalog(S.catalog); return cat ? { c: withVertexOn(cat, c), then: [] } : null; }
  if (it.inst === 'grove') { const cat = groveCatalog(S.catalog); return cat ? { c: withGroveOn(cat, c), then: [] } : null; }
  if (it.inst === 'pulse') return { c, then: [pulsePresetOp(id, 0)] };
  return null;
}

/**
 * Chop plays a sampler channel: it goes on `c` when that is one. Otherwise a menu at `at` asks what
 * to play (an instrument file, a folder of samples, one sample) and makes a Chop channel of it
 * (rack place `index`). `then`: what to do with the channel (put it on a Playlist track).
 */
function putChop(c: Channel | undefined, at: { x: number; y: number }, then?: (id: Id) => void, index?: number) {
  const cat = chopCatalog(S.catalog);
  if (!cat) return;
  if (c?.kind !== 'sample') {
    const go = (how: ChopHow) => void chopBy(how, { index: () => index }, at).then(id => {
      if (id == null) return;
      toggleChannelWindow(id);
      then?.(id);
    });
    openMenu(at.x, at.y, [{ t: 'title', label: t('d.br.pl.chopHow') }, ...chopMenuItems(go)], 4 * 28);
    return;
  }
  if (!chopOf(c)) commit([chanOp(withChopOn(cat, c))], t('c.chop.on'));
  selectChannel(c.id);
  toggleChannelWindow(c.id);
  say(t('d.br.pl.chopOn', { name: c.name }));
  then?.(c.id);
}

/** Adds `it` as a channel of its own (at rack place `index`), selects it and opens its window. */
export function addShelfInstrument(it: ShelfInst, index?: number) {
  if (it.kind === 'plugin' && it.plugin.unsupported) { say(t('d.act.pluginUnsupported', { name: it.name, why: it.plugin.unsupported })); return; }
  const id = allocId();
  const made = instChannel(it, id);
  if (!made) { say(t('b.st.synthNA')); return; }
  commit([...addChannelOps([made.c], () => index), ...made.then], t('d.br.pl.addUndo', { name: it.name }));
  selectChannel(id);
  toggleChannelWindow(id);
  say(t('d.br.pl.addSay', { name: it.name }));
}

/** The Channel Rack row under a point, and whether the point is in its upper half. */
function rackRowAt(x: number, y: number): { ch: Channel; before: boolean } | null {
  const row = document.elementFromPoint(x, y)?.closest('.rackwin [data-ch]') as HTMLElement | null;
  const ch = row ? chanById(Number(row.dataset.ch)) : undefined;
  if (!row || !ch) return null;
  const r = row.getBoundingClientRect();
  return { ch, before: y < r.top + r.height / 2 };
}

const inBrowser = (x: number, y: number) => !!document.elementFromPoint(x, y)?.closest('.browser');

/** Dropped on the Playlist (Ableton style): the instrument becomes that track's (or, under the
 *  last track, a new track's), selected and opened, ready for note clips drawn on the track. */
function instrumentOnTrack(it: ShelfInst, ti: number) {
  if (it.kind === 'plugin' && it.plugin.unsupported) { say(t('d.act.pluginUnsupported', { name: it.name, why: it.plugin.unsupported })); return; }
  const made = instChannel(it, allocId());
  if (!made) { say(t('b.st.synthNA')); return; }
  const id = putInstrumentOnTrack(made.c, ti, made.then);
  toggleChannelWindow(id);
}

function dropInstrument(it: ShelfInst, x: number, y: number) {
  if (inBrowser(x, y)) return;
  const at = rackRowAt(x, y);
  if (!at && !U.sessionView) {
    const g = gridPoint(x, y);
    if (g.inside) {
      const ti = g.track >= 0 ? g.track : S.project.tracks.length;
      if (it.kind === 'suite' && it.inst === 'chop') return putChop(undefined, { x, y }, id => adoptOnTrack(id, ti));
      return instrumentOnTrack(it, ti);
    }
  }
  if (it.kind === 'suite' && it.inst === 'chop') {
    const k = at ? channels().findIndex(c => c.id === at.ch.id) : -1;
    return putChop(at?.ch, { x, y }, undefined, k < 0 ? undefined : at!.before ? k : k + 1);
  }
  const k = at ? channels().findIndex(c => c.id === at.ch.id) : -1;
  addShelfInstrument(it, k < 0 ? undefined : at!.before ? k : k + 1);
}

export function clickInstrument(it: ShelfInst, at: { x: number; y: number }) {
  if (it.kind === 'suite' && it.inst === 'chop') return putChop(chanById(U.selCh), at);
  addShelfInstrument(it);
}

// ---------------------------------------------------------------- effects

/** The mixer insert of channel `c`: its own, or (one undo step) a free one it is routed to first. */
function insertOf(c: Channel): Id {
  if (c.insert != null && c.insert !== 0) return c.insert;
  const plan = routeNewChannels(rawOf(S.project), [c], allocId);
  commit([...plan.inserts.map(m => ({ op: 'putInsert', insert: m }) as Op), chanOp(c, { insert: plan.ids[0] })], t('d.br.pl.routeUndo', { name: c.name }));
  return plan.ids[0];
}

function addEffect(fx: ShelfFx, ins: Id) {
  if (fx.kind === 'builtin') A.addFx(ins, fx.type);
  else A.addPlugin(ins, fx.plugin);
}

/** Where a dragged effect lands: the mixer strip, else the channel row (its insert), under a point. */
function fxTargetAt(x: number, y: number): { ins: Id } | { ch: Channel } | null {
  const el = document.elementFromPoint(x, y);
  const strip = el?.closest('[data-ins]') as HTMLElement | null;
  if (strip) return { ins: Number(strip.dataset.ins) };
  const row = rackRowAt(x, y);
  return row ? { ch: row.ch } : null;
}

function dropEffect(fx: ShelfFx, x: number, y: number) {
  if (inBrowser(x, y)) return;
  const at = fxTargetAt(x, y);
  if (!at) { say(t('d.br.pl.fxWhere')); return; }
  addEffect(fx, 'ins' in at ? at.ins : insertOf(at.ch));
}

function clickEffect(fx: ShelfFx) {
  const c = chanById(U.selCh);
  if (c) return addEffect(fx, insertOf(c));
  if (U.mixSel != null) return addEffect(fx, U.mixSel);
  say(t('d.br.pl.fxWhere'));
}

// ---------------------------------------------------------------- the tab

/** A press on a row: a click runs `onClick`; a drag shows a ghost and ends in `onDrop`. */
function press(e: PointerEvent, name: string, color: string, onClick: () => void, onDrop: (x: number, y: number) => void) {
  if (e.button !== 0) return;
  e.preventDefault();
  const sx = e.clientX, sy = e.clientY; let drag = false;
  track(ev => {
    if (!drag && Math.hypot(ev.clientX - sx, ev.clientY - sy) > 4) drag = true;
    if (drag) setU('ghost', { x: ev.clientX + 12, y: ev.clientY + 8, name, color });
  }, ev => {
    setU('ghost', null);
    if (ev.type !== 'pointerup') return;
    if (!drag) onClick(); else onDrop(ev.clientX, ev.clientY);
  }, 'grabbing');
}

const fxName = (type: BuiltinKind) => (type === 'comp' ? t('c.picker.compressor') : fxDisplayName(type, tName(S.catalog?.types[type]?.name ?? type)));

export function PluginsTab() {
  onMount(() => ensurePluginScan());
  const inst = createMemo(() => shelfInstruments(S.catalog, pluginScan()));
  const fx = createMemo(() => {
    const result = shelfEffects(S.catalog, pluginScan(), FX_ORDER, fxName);
    if (q().trim() && S.catalog?.types.fet && exactAlias(q(), FX_ALIASES.fet))
      result.builtin.push({key:'fx:fet', kind:'builtin',type:'fet',name:fxName('fet')});
    return result;
  });
  const tools = (): ShelfTool[] => [
    { key: 'tool:nebula', tool: 'nebula', name: toolDisplayName('nebula', 'Nebula') },
    { key: 'tool:compass', tool: 'compass', name: toolDisplayName('compass', 'Compass') },
    { key: 'tool:dig', tool: 'dig', name: toolDisplayName('dig', 'Dig') },
    { key: 'tool:styles', tool: 'styles', name: toolDisplayName('styles', 'Styles') },
    { key: 'tool:trackpad', tool: 'trackpad', name: toolDisplayName('trackpad', 'Trackpad') },
  ];
  /** One ranked search engine for actual names and familiar tools. Aliases are
   * purpose-based suggestions, never claims of identical sound. */
  const known = (x: object): readonly string[] => ('type' in x ? [...(FX_ALIASES[x.type as BuiltinKind] ?? []), ...fxBrandAliases(x.type as string)] : 'inst' in x ? [...(INST_ALIASES[x.inst as string] ?? []), ...instrumentBrandAliases(x.inst as string)] : 'tool' in x ? [...(TOOL_ALIASES[x.tool as string] ?? []), ...toolBrandAliases(x.tool as string)] : []);
  const scoreFor = createMemo(() => {
    const query=q().trim(), map=new Map<string,number>();
    if(!query)return map;
    const a=[...inst().suite,...inst().builtin,...inst().plugins,...fx().builtin,...fx().plugins,...tools()];
    for(const x of a){
      const vendor='plugin' in x?x.plugin.vendor:undefined;
      const score=matchScore(query,prepare({name:x.name,vendor,aliases:known(x)}));
      if(exactAlias(query,known(x)))map.set(x.key,score>=0?Math.min(score,1005):1005);
      else if(score>=0)map.set(x.key,score);
    }
    return map;
  });
  const keep=<T extends {key:string}>(xs:T[])=>q().trim()?xs.filter(x=>scoreFor().has(x.key)).sort((a,b)=>scoreFor().get(a.key)!-scoreFor().get(b.key)!):xs;
  const mainFx = () => MAIN.flatMap(k => fx().builtin.filter(f => f.kind === 'builtin' && f.type === k)), moreFx = () => fx().builtin.filter(f => f.kind === 'builtin' && !MAIN.includes(f.type));
  const runTool = (x: ShelfTool) => { if (x.tool === 'nebula') void openNebula(); else if (x.tool === 'compass') toggleCompass(true); else if (x.tool === 'dig') void openDig(); else if (x.tool === 'trackpad') openTrackpad(); else openStyles(); };

  const InstRow = (p: { it: ShelfInst }) => (
    <div class="sitem plrow" title={p.it.kind === 'suite' && p.it.inst === 'chop' ? t('d.br.pl.chopTip') : t('d.br.pl.instTip')}
      onPointerDown={e => press(e, p.it.name, p.it.color, () => clickInstrument(p.it, { x: e.clientX, y: e.clientY }), (x, y) => dropInstrument(p.it, x, y))}>
      <div class="row" style={{ gap: '8px' }}>
        <span class="picon" style={{ color: skin(p.it.color) }}><InstIcon id={p.it.kind === 'builtin' && p.it.inst === 'keys' ? 'piano' : 'synth'} size={12} /></span>
        <span class="plnamed" style={{ flex: 1 }}><span class="ell" style={{ font: '500 12px var(--sans)' }}>{p.it.name}</span><Show when={p.it.kind !== 'plugin' && instrumentBrandRole(p.it.inst)}>{role => <small class="plrole">{role()}</small>}</Show></span>
        <Show when={p.it.kind === 'plugin'}><span class="mut ell plvendor">{p.it.kind === 'plugin' ? p.it.plugin.vendor : ''}</span></Show>
      </div>
    </div>
  );
  const FxRow = (p: { fx: ShelfFx }) => (
    <div class="sitem plrow" title={(p.fx.kind === 'plugin' && p.fx.plugin.vendor ? p.fx.name + ' · ' + p.fx.plugin.vendor + '\n' : '') + t('d.br.pl.fxTip')}
      onPointerDown={e => press(e, p.fx.name, FAMILY.fx, () => clickEffect(p.fx), (x, y) => dropEffect(p.fx, x, y))}>
      <div class="row" style={{ gap: '8px' }}>
        <Show when={p.fx.kind === 'builtin'} fallback={<span class="picon"><InstIcon id="fx" size={12} /></span>}>
          {p.fx.kind === 'builtin' && <FxTile type={p.fx.type} size={14} />}
        </Show>
        <span class="plnamed" style={{ flex: 1 }}><span class="ell" style={{ font: '500 12px var(--sans)' }}>{p.fx.name}</span><Show when={p.fx.kind === 'builtin' && fxBrandRole(p.fx.type)}>{role => <small class="plrole">{role()}</small>}</Show></span>
        <Show when={!(p.fx.kind === 'builtin' && fxBrandRole(p.fx.type)) && purposeOf(p.fx)}>{k => <span class="mut plpurpose">{t(k())}</span>}</Show>
      </div>
    </div>
  );
  const Section = (p: { title: string; n: number; children: JSX.Element }) => (
    <Show when={p.n}>
      <div class="bhead"><span>{p.title}</span><span>{p.n}</span></div>
      {p.children}
    </Show>
  );

  return (
    <>
      <div class="bsearch">
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true"><circle cx="11" cy="11" r="7" /><path d="M20 20l-3.6-3.6" /></svg>
        <input title={t('u.search')} type="text" spellcheck={false} autocomplete="off" value={q()} placeholder={t('d.br.pl.search')} aria-label={t('d.br.pl.search')}
          onInput={e => setQ(e.currentTarget.value)}
          onKeyDown={e => { if (e.key === 'Escape') { e.stopPropagation(); if (q()) setQ(''); else e.currentTarget.blur(); } }} />
        <button type="button" class="xbtn" title={t('d.br.pl.rescan')} aria-label={t('d.br.pl.rescan')} onClick={() => void runPluginScan(true)}>↻</button>
      </div>
      <div class="scroll plshelf">
        <Section title={t('d.br.pl.suite')} n={keep(inst().suite).length}><For each={keep(inst().suite)}>{it => <InstRow it={it} />}</For></Section>
        <Section title={t('d.br.pl.builtin')} n={keep(inst().builtin).length}><For each={keep(inst().builtin)}>{it => <InstRow it={it} />}</For></Section>
        <Section title={t('d.br.pl.instPlugins')} n={keep(inst().plugins).length}><For each={keep(inst().plugins)}>{it => <InstRow it={it} />}</For></Section>
        <Show when={!pluginScan()}><div class="bnote">{t('d.br.pl.scanning')}</div></Show>
        <Section title={t('d.br.pl.fx')} n={keep(mainFx()).length}><For each={keep(mainFx())}>{f => <FxRow fx={f} />}</For></Section>
        <Section title={t('d.br.pl.fxMore')} n={keep(moreFx()).length}><For each={keep(moreFx())}>{f => <FxRow fx={f} />}</For></Section>
        <Section title={t('d.br.pl.fxPlugins')} n={keep(fx().plugins).length}><For each={keep(fx().plugins)}>{f => <FxRow fx={f} />}</For></Section>
        <Section title={t('d.br.pl.tools')} n={keep(tools()).length}>
          <For each={keep(tools())}>
            {x => (
              <div class="sitem plrow" title={t('d.br.pl.toolTip')} onClick={() => runTool(x)}>
                <div class="row" style={{ gap: '8px' }}><span class="plnamed" style={{flex:1}}><span class="ell" style={{ font: '500 12px var(--sans)' }}>{x.name}</span><small class="plrole">{toolBrandRole(x.tool)}</small></span></div>
              </div>
            )}
          </For>
        </Section>
        <div class="bnote">{t('d.br.pl.note')}</div>
      </div>
    </>
  );
}
