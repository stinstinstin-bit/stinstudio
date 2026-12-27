// Styles (styles.md): your sound as one named thing. The Style browser (Start here, then your
// Styles), Save Style (pick roles and layers), Restyle (an editable role mapping, a Strength from
// "suggest" to "full", then an A/B of the result before keeping it), Blend two Styles (A/B toggles
// per choice, Roll) and the Style macros as chips in the Mixer's title bar. Every edit is one undo
// step in the engine (`styles::api`); the A/B is that step undone and redone.
import { createMemo, For, Show } from 'solid-js';
import { Portal } from '@solidjs/web';
import { createSignal, onCleanup, watch } from '../lib/reactive';
import { be } from '../api/backend';
import { ERR_EXISTS } from '../api/errors';
import type { Id, LinkedMacro } from '../api/types';
import { t, type TranslationKey } from '../lib/i18n';
import { enqueue, resync } from '../state/edit';
import { S } from '../state/store';
import { chanById } from '../state/pattern';
import { say, setU, U } from '../state/ui';
import * as A from '../state/actions';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';
import { DemoMessage } from '../ui/DownloadSynkopa';

type Row = { name: string; summary: string; tags: string[]; factory: boolean; draft?: boolean; roles: string[]; macros: string[]; error?: string };
type RoleRow = { chan?: Id; insert?: Id; role: string; name: string; include: boolean };
type MapRow = { part: string; chan?: Id; insert?: Id };
type Slot = { id: string; label: string; a: string; b: string; side: 'A' | 'B' };
export type StyleTab = 'browse' | 'save' | 'restyle' | 'blend';

const ROLES = ['kick', 'drums', 'bass', 'chords', 'lead', 'vocal', 'fx', 'bus', 'master'] as const;
const LAYERS = ['parts', 'groove', 'theory', 'song', 'mix', 'macros'] as const;
const errText = (e: unknown) => String(e).replace(/^Error: /, '');
const roleName = (r: string) => t(('st.role.' + r) as TranslationKey);

/** File → Styles… / New song in Style… / Save Style… / Restyle…: the Style window on a tab. */
export function openStyles(tab: StyleTab = 'browse', name?: string) {
  setU('styleWin', { tab, name });
}

/** File → Style from reference…: picks a track, drafts a Style from Compass's analysis of it. */
export async function styleFromReference() {
  try {
    const path = await be().pickAudioFile();
    if (!path) return;
    say(t('st.ref.busy'));
    const r = await be().style('style_from_reference', { path });
    setU('styleWin', { tab: 'browse', draft: r.style as Record<string, unknown> });
  } catch (e) { say(t('st.fail', { err: errText(e) })); }
}

export function StylesHost() {
  return <Show when={U.styleWin}>{w => <DialogBoundary name={t('st.title')} close={() => setU('styleWin', null)}><StyleWindow tab={w().tab} name={w().name} draft={w().draft} /></DialogBoundary>}</Show>;
}

const W = 560, H = 520;

function StyleWindow(props: { tab: StyleTab; name?: string; draft?: Record<string, unknown> }) {
  const [tab, setTab] = createSignal<StyleTab>(props.tab);
  const [sel, setSel] = createSignal<string | null>(props.name ?? null);
  const [draft, setDraft] = createSignal<Record<string, unknown> | null>(props.draft ?? null);
  const [err, setErr] = createSignal<string | null>(null);
  // a Style part being dragged onto the Channel Rack: the window fades and lets the pointer through
  const [dragging, setDragging] = createSignal(false);
  const close = () => setU('styleWin', null);
  /** The Style a verb names: the draft (by its whole object) or one by name. */
  const named = (): Record<string, unknown> => {
    const d = draft();
    return d && sel() === String(d.name) ? { style: d } : { name: sel() };
  };
  const pos = () => {
    const vw = window.innerWidth, vh = window.innerHeight, m = 12;
    const w = Math.min(W, vw - 2 * m), h = Math.min(H, vh - 2 * m);
    return { left: (vw - w) / 2, top: Math.max(m, (vh - h) / 2), w, h };
  };
  const tabs: [StyleTab, TranslationKey][] = [['browse', 'st.tab.browse'], ['save', 'st.tab.save'], ['restyle', 'st.tab.restyle'], ['blend', 'st.tab.blend']];
  return (
    <div class={['fxpick-veil', { 'styw-dragging': dragging() }]} onPointerDown={close}>
      <div class="fxpick fxcl styw" ref={el => modal(el, { close })} aria-label={t('st.title')}
        style={{ left: pos().left + 'px', top: pos().top + 'px', width: pos().w + 'px', height: pos().h + 'px' }}
        onPointerDown={e => e.stopPropagation()} onKeyDown={e => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); close(); } }}>
        <div class="fxcl-hd">
          <span>{t('st.title')}</span>
          <span class="styw-tabs" role="tablist">
            <For each={tabs}>{([id, key]) => (
              <button title={t('u.modePick')} class={['chip', { on: tab() === id }]} role="tab" aria-selected={tab() === id ? 'true' : 'false'} onClick={() => { setErr(null); setTab(id); }}>{t(key)}</button>
            )}</For>
          </span>
          <button title={t('u.close')} onClick={close} aria-label={t('st.close')}>×</button>
        </div>
        <Show when={tab() === 'browse'}><Browse sel={sel()} setSel={setSel} draft={draft()} setDraft={setDraft} named={named} setTab={setTab} setErr={setErr} close={close} setDragging={setDragging} /></Show>
        <Show when={tab() === 'save'}><SaveStyle setErr={setErr} done={n => { setSel(n); setTab('browse'); }} /></Show>
        <Show when={tab() === 'restyle'}><Restyle sel={sel()} named={named} setErr={setErr} close={close} /></Show>
        <Show when={tab() === 'blend'}><Blend sel={sel()} named={named} setErr={setErr} done={d => { setDraft(d); setSel(String(d.name)); setTab('browse'); }} /></Show>
        <Show when={err()}><div class="note err fxcl-err"><DemoMessage text={err()} /></div></Show>
      </div>
    </div>
  );
}

type Shared = { setErr: (e: string | null) => void };

function Browse(props: Shared & { sel: string | null; setSel: (n: string | null) => void; draft: Record<string, unknown> | null; setDraft: (d: Record<string, unknown> | null) => void; named: () => Record<string, unknown>; setTab: (t: StyleTab) => void; close: () => void; setDragging: (on: boolean) => void }) {
  const [start, setStart] = createSignal<Row[] | null>(null);
  const [mine, setMine] = createSignal<Row[]>([]);
  const [q, setQ] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  const refresh = async () => {
    try {
      const r = await be().style('styles', {});
      setStart(r.startHere as Row[]); setMine(r.styles as Row[]);
      if (!props.sel) props.setSel((r.startHere as Row[])[0]?.name ?? null);
    } catch (e) { setStart([]); props.setErr(errText(e)); }
  };
  void refresh();
  const match = (r: Row) => q().toLowerCase().split(/\s+/).filter(Boolean).every(w => (r.name + ' ' + r.tags.join(' ') + ' ' + r.summary).toLowerCase().includes(w));
  const draftRow = createMemo<Row | null>(() => {
    const d = props.draft;
    if (!d) return null;
    return { name: String(d.name), summary: t('st.draftNote'), tags: (d.tags as string[]) ?? [], factory: false, draft: true, roles: [], macros: [] };
  });
  const cur = () => [draftRow(), ...(start() ?? []), ...mine()].find(r => r && r.name === props.sel) ?? null;
  const run = async (f: () => Promise<void>) => {
    if (busy()) return;
    setBusy(true); props.setErr(null);
    try { await f(); } catch (e) { props.setErr(errText(e)); } finally { setBusy(false); }
  };
  const newSong = () => run(async () => {
    if (!(await A.projectNew())) return;
    await enqueue(() => be().style('style_new_song', props.named()));
    await resync();
    A.afterProjectLoad();
    say(t('st.newDone', { name: props.sel ?? '' }));
    props.close();
  });
  const exportIt = () => run(async () => {
    const out = await be().pickStyleSave((props.sel ?? 'Style') + '.stinstyle');
    if (!out) return;
    const r = await be().style('style_export', { ...props.named(), path: out });
    const left = (r.leftOut as string[]) ?? [];
    say(left.length ? t('st.exportedLeft', { n: left.length, names: left.join(', ') }) : t('st.exported'));
  });
  const importIt = () => run(async () => {
    const path = await be().pickStyleFile();
    if (!path) return;
    const r = await be().style('style_import', { path });
    await refresh();
    props.setSel(String(r.name));
    const miss = (r.missing as string[]) ?? [];
    say(miss.length ? t('st.importedMissing', { n: miss.length, names: miss.join(', ') }) : t('st.imported', { name: String(r.name) }));
  });
  const saveDraft = () => run(async () => {
    const d = props.draft;
    if (!d) return;
    try { await be().style('style_save_json', { style: { ...d, draft: false } }); }
    catch (e) {
      if (!errText(e).startsWith(ERR_EXISTS)) throw e;
      await be().style('style_save_json', { style: { ...d, draft: false }, overwrite: true });
    }
    props.setDraft(null);
    await refresh();
    say(t('st.saved', { name: String(d.name) }));
  });
  const remove = () => run(async () => {
    const n = props.sel;
    if (!n) return;
    await be().style('style_delete', { name: n });
    props.setSel(null);
    await refresh();
    say(t('st.deleted', { name: n }));
  });
  const Item = (p: { r: Row }) => (
    <div class={['fxcl-row', { on: p.r.name === props.sel, bad: !!p.r.error }]} role="option" aria-selected={p.r.name === props.sel ? 'true' : 'false'}
      onClick={() => props.setSel(p.r.name)} onDblClick={() => void newSong()} title={p.r.error ?? p.r.summary}>
      <div class="fxcl-main">
        <span class="fxcl-name ell">{p.r.name}<Show when={p.r.draft}> <span class="styw-badge">{t('st.draft')}</span></Show></span>
        <span class="fxcl-fx ell">{p.r.error ?? [p.r.summary, ...p.r.tags.filter(x => x !== 'Start here')].join(' · ')}</span>
      </div>
    </div>
  );
  return (
    <>
      <input title={t('u.search')} class="fxcl-q" placeholder={t('st.search')} value={q()} onInput={e => setQ(e.currentTarget.value)} aria-label={t('st.search')} />
      <div class="fxcl-list" role="listbox" aria-label={t('st.title')}>
        <Show when={start()} fallback={<div class="fxcl-empty"><span class="spin" /></div>}>
          <Show when={draftRow()}>{d => <Item r={d()} />}</Show>
          <div class="styw-sec">{t('st.startHere')}</div>
          <For each={(start() ?? []).filter(match)}>{r => <Item r={r} />}</For>
          <div class="styw-sec">{t('st.yours')}</div>
          <Show when={mine().filter(match).length} fallback={<div class="fxcl-empty">{t('st.none')}</div>}>
            <For each={mine().filter(match)}>{r => <Item r={r} />}</For>
          </Show>
        </Show>
      </div>
      <Show when={cur()}><Parts sel={props.sel} named={props.named} setErr={props.setErr} setDragging={props.setDragging} /></Show>
      <div class="fxcl-ft">
        <button title={t('u.styleFile')} class="smallbtn" disabled={busy()} onClick={() => void importIt()}>{t('st.import')}</button>
        <button class="smallbtn" disabled={busy()} onClick={() => void styleFromReference()} title={t('st.refTip')}>{t('st.fromRef')}</button>
        <span class="note" />
        <Show when={cur()?.draft}><button title={t('u.styleSave')} class="smallbtn" disabled={busy()} onClick={() => void saveDraft()}>{t('st.saveDraft')}</button></Show>
        <Show when={cur() && !cur()!.factory && !cur()!.draft}><button title={t('u.styleDelete')} class="smallbtn danger" disabled={busy()} onClick={() => void remove()}>{t('st.delete')}</button></Show>
        <button title={t('u.styleFile')} class="smallbtn" disabled={!cur() || busy()} onClick={() => void exportIt()}>{t('st.export')}</button>
        <button title={t('u.styleBlend')} class="smallbtn" disabled={!cur() || busy()} onClick={() => props.setTab('blend')}>{t('st.blendWith')}</button>
        <button title={t('u.styleUse')} class="smallbtn" disabled={!cur() || busy()} onClick={() => props.setTab('restyle')}>{t('st.restyle')}</button>
        <button class="smallbtn primary" disabled={!cur() || busy()} onClick={() => void newSong()} title={t('st.newTip')}>{t('st.newSong')}</button>
      </div>
    </>
  );
}

type Part = { key: string; role: string; name: string };

/** The selected Style's parts. Drag one onto a Channel Rack row, or pick it and a channel here, to
 *  put just that part's sound on that channel: one undo step (`style_apply_part`). */
function Parts(props: Shared & { sel: string | null; named: () => Record<string, unknown>; setDragging: (on: boolean) => void }) {
  const [parts, setParts] = createSignal<Part[]>([]);
  const [pick, setPick] = createSignal<string | null>(null);
  const [chan, setChan] = createSignal<Id | null>(null);
  const [ghost, setGhost] = createSignal<{ x: number; y: number; label: string } | null>(null);
  const [busy, setBusy] = createSignal(false);
  watch(() => props.sel, sel => {
    setParts([]); setPick(null);
    if (!sel) return;
    void be().style('style_mapping', props.named()).then(r => {
      // the bus and master parts sit on inserts: Restyle puts those
      if (props.sel === sel) setParts((r.parts as Part[]).filter(p => p.role !== 'bus' && p.role !== 'master'));
    }, () => { /* no parts to show: Restyle reports why */ });
  });
  const chans = () => S.project.channels ?? [];
  const put = async (p: Part, id: Id) => {
    if (busy()) return;
    setBusy(true); props.setErr(null);
    try {
      await enqueue(() => be().style('style_apply_part', { ...props.named(), part: p.key, chan: id }));
      await resync();
      say(t('st.part.done', { part: p.name, chan: chanById(id)?.name ?? '' }));
    } catch (e) { props.setErr(errText(e)); } finally { setBusy(false); }
  };
  // the drag: past a few pixels the window fades, the Channel Rack row under the pointer is marked,
  // and letting go on it puts the part there
  let marked: HTMLElement | undefined;
  const mark = (row?: HTMLElement) => {
    if (marked === row) return;
    if (marked) delete marked.dataset.sampleDrop;
    marked = row;
    if (row) row.dataset.sampleDrop = 'replace';
  };
  const rowAt = (x: number, y: number) =>
    typeof document.elementFromPoint === 'function' ? document.elementFromPoint(x, y)?.closest<HTMLElement>('.rackwin [data-ch]') ?? undefined : undefined;
  let stop: (() => void) | null = null;
  onCleanup(() => { stop?.(); });
  const down = (e: PointerEvent, p: Part) => {
    if (e.button !== 0 || busy()) return;
    const x0 = e.clientX, y0 = e.clientY;
    let moved = false;
    const move = (ev: PointerEvent) => {
      if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 4) return;
      if (!moved) { moved = true; props.setDragging(true); }
      const row = rowAt(ev.clientX, ev.clientY);
      mark(row);
      const c = row ? chanById(Number(row.dataset.ch)) : undefined;
      setGhost({ x: ev.clientX, y: ev.clientY, label: c ? t('st.part.onto', { part: p.name, chan: c.name }) : p.name });
    };
    const up = (ev: PointerEvent) => {
      stop?.();
      if (!moved) { setPick(p.key); return; }
      const row = rowAt(ev.clientX, ev.clientY);
      const id = row ? Number(row.dataset.ch) : NaN;
      if (Number.isFinite(id) && chanById(id)) void put(p, id);
      else say(t('st.part.miss'));
    };
    stop = () => {
      window.removeEventListener('pointermove', move, true);
      window.removeEventListener('pointerup', up, true);
      mark(); setGhost(null); props.setDragging(false); stop = null;
    };
    window.addEventListener('pointermove', move, true);
    window.addEventListener('pointerup', up, true);
  };
  const picked = () => parts().find(p => p.key === pick()) ?? null;
  return (
    <Show when={parts().length}>
      <div class="styw-parts">
        <span class="styw-sec">{t('st.part.title')}</span>
        <For each={parts()}>{p => (
          <button class={['chip', 'styw-part', { on: pick() === p.key }]} title={t('st.part.tip')} onPointerDown={e => down(e, p)}>{p.name}</button>
        )}</For>
      </div>
      <Show when={picked()}>{p => (
        <div class="styw-line styw-partput">
          <span>{t('st.part.putOn', { part: p().name })}</span>
          <select title={t('u.stylePart')} aria-label={t('st.part.chan')} value={chan() ?? ''} onChange={e => setChan(e.currentTarget.value ? Number(e.currentTarget.value) : null)}>
            <option value="">{t('st.part.chan')}</option>
            <For each={chans()}>{c => <option value={c.id}>{c.name}</option>}</For>
          </select>
          <button title={t('u.stylePart')} class="smallbtn" disabled={busy() || chan() == null || !chanById(chan()!)} onClick={() => void put(p(), chan()!)}>{t('st.part.put')}</button>
        </div>
      )}</Show>
      <Show when={ghost()}>{g => <Portal mount={document.body}><div class="styw-ghost" style={{ left: g().x + 12 + 'px', top: g().y + 12 + 'px' }}>{g().label}</div></Portal>}</Show>
    </Show>
  );
}

function SaveStyle(props: Shared & { done: (name: string) => void }) {
  const [rows, setRows] = createSignal<RoleRow[] | null>(null);
  const [layers, setLayers] = createSignal<Record<string, boolean>>(Object.fromEntries(LAYERS.map(l => [l, true])));
  const [name, setName] = createSignal(S.path ? S.path.split(/[\\/]/).pop()!.replace(/\.(stinstudio|synkopa|wave)$/i, '') : '');
  const [busy, setBusy] = createSignal(false);
  const [exists, setExists] = createSignal(false);
  void (async () => {
    try { setRows((await be().style('style_roles', {})).roles as RoleRow[]); }
    catch (e) { setRows([]); props.setErr(errText(e)); }
  })();
  const setRow = (i: number, patch: Partial<RoleRow>) => setRows(r => r!.map((x, j) => (j === i ? { ...x, ...patch } : x)));
  const save = async (overwrite = false) => {
    if (busy()) return;
    setBusy(true); props.setErr(null); setExists(false);
    try {
      await enqueue(() => Promise.resolve());
      const r = await be().style('style_save', { name: name(), roles: rows(), layers: layers(), overwrite });
      say(t('st.saved', { name: String(r.name) }));
      props.done(String(r.name));
    } catch (e) {
      const m = errText(e);
      if (m.startsWith(ERR_EXISTS) && !overwrite) { setExists(true); props.setErr(t('st.exists', { name: name().trim() })); }
      else props.setErr(m);
    } finally { setBusy(false); }
  };
  return (
    <>
      <label class="styw-line">{t('st.name')}<input title={t('u.nameField')} class="fxcl-q" value={name()} onInput={e => { setName(e.currentTarget.value); setExists(false); }} aria-label={t('st.name')} /></label>
      <div class="fxcl-list" role="list" aria-label={t('st.roles')}>
        <Show when={rows()} fallback={<div class="fxcl-empty"><span class="spin" /></div>}>
          <For each={rows()}>{(r, i) => (
            <div class="fxcl-row styw-role" role="listitem">
              <input title={t('u.nameField')} type="checkbox" checked={r.include} onChange={e => setRow(i(), { include: e.currentTarget.checked })} aria-label={r.name} />
              <span class="fxcl-name ell">{r.name}</span>
              <select title={t('u.stylePart')} value={r.role} disabled={r.insert === 0} onChange={e => setRow(i(), { role: e.currentTarget.value })} aria-label={t('st.roleOf', { name: r.name })}>
                <For each={ROLES.filter(x => (r.chan != null) === (x !== 'bus' && x !== 'master'))}>{x => <option value={x}>{roleName(x)}</option>}</For>
              </select>
            </div>
          )}</For>
        </Show>
      </div>
      <div class="styw-layers">
        <For each={LAYERS}>{l => (
          <label><input title={t('u.styleLayer')} type="checkbox" checked={layers()[l]} onChange={e => setLayers(x => ({ ...x, [l]: e.currentTarget.checked }))} />{t(('st.layer.' + l) as TranslationKey)}</label>
        )}</For>
      </div>
      <div class="fxcl-ft">
        <span class="note">{t('st.saveNote')}</span>
        <Show when={exists()}>
          <button title={t('u.styleSave')} class="smallbtn" disabled={busy()} onClick={() => void save(true)}>{t('st.overwrite')}</button>
        </Show>
        <button title={t('u.styleSave')} class="smallbtn primary" disabled={!name().trim() || busy() || !rows()?.some(r => r.include)} onClick={() => void save()}>{t('st.save')}</button>
      </div>
    </>
  );
}

function Restyle(props: Shared & { sel: string | null; named: () => Record<string, unknown>; close: () => void }) {
  const [map, setMap] = createSignal<MapRow[] | null>(null);
  const [parts, setParts] = createSignal<{ key: string; role: string; name: string }[]>([]);
  const [strength, setStrength] = createSignal(100);
  const [song, setSong] = createSignal(false);
  const [addMissing, setAddMissing] = createSignal(false);
  // after Preview the Restyle is applied: B is it, A is it undone; Keep or Cancel ends the A/B
  const [ab, setAb] = createSignal<'A' | 'B' | null>(null);
  const [busy, setBusy] = createSignal(false);
  void (async () => {
    if (!props.sel) return;
    try {
      const r = await be().style('style_mapping', props.named());
      setMap(r.map as MapRow[]); setParts(r.parts as { key: string; role: string; name: string }[]);
    } catch (e) { setMap([]); props.setErr(errText(e)); }
  })();
  const chans = () => S.project.channels ?? [];
  const setRow = (i: number, v: string) => setMap(m => m!.map((x, j) => {
    if (j !== i) return x;
    if (!v) return { part: x.part };
    const [k, id] = v.split(':');
    return k === 'c' ? { part: x.part, chan: Number(id) } : { part: x.part, insert: Number(id) };
  }));
  const apply = async () => {
    if (busy() || !map()) return;
    setBusy(true); props.setErr(null);
    try {
      const r = await enqueue(() => be().style('style_restyle', { ...props.named(), map: map(), strength: strength() / 100, song: song(), addMissing: addMissing() }));
      await resync();
      setAb('B');
      const miss = ((r.report as { missing?: string[] })?.missing) ?? [];
      say(miss.length ? t('st.restyledMissing', { n: miss.length, names: miss.join(', ') }) : t('st.restyled', { name: props.sel ?? '' }));
    } catch (e) { props.setErr(errText(e)); } finally { setBusy(false); }
  };
  const toA = async () => { if (ab() === 'B') { await A.undo(); setAb('A'); } };
  const toB = async () => { if (ab() === 'A') { await A.redo(); setAb('B'); } };
  const keep = async () => { await toB(); setAb(null); props.close(); };
  const cancel = async () => { await toA(); setAb(null); };
  const strengthWord = () => (strength() <= 0 ? t('st.suggest') : strength() >= 100 ? t('st.full') : `${strength()} %`);
  return (
    <>
      <div class="styw-line">{t('st.restyleWith', { name: props.sel ?? '' })}</div>
      <div class="fxcl-list" role="list" aria-label={t('st.mapping')}>
        <Show when={map()} fallback={<div class="fxcl-empty">{props.sel ? <span class="spin" /> : t('st.pickFirst')}</div>}>
          <For each={map()}>{(m, i) => {
            const part = () => parts().find(p => p.key === m.part);
            const plays = () => part()?.role !== 'master' && part()?.role !== 'bus';
            return (
              <div class="fxcl-row styw-role" role="listitem">
                <span class="fxcl-name ell">{part() ? roleName(part()!.role) : m.part}<span class="fxcl-fx"> {part()?.name}</span></span>
                <select title={t('u.stylePart')} disabled={ab() != null} value={m.chan != null ? `c:${m.chan}` : m.insert != null ? `i:${m.insert}` : ''}
                  onChange={e => setRow(i(), e.currentTarget.value)} aria-label={t('st.partTo', { part: m.part })}>
                  <option value="">{addMissing() && plays() ? t('st.newChannel') : t('st.skip')}</option>
                  <Show when={plays()} fallback={<For each={S.project.inserts}>{ins => <option value={`i:${ins.id}`}>{ins.id === 0 ? 'Master' : ins.name || `Insert ${ins.id}`}</option>}</For>}>
                    <For each={chans()}>{c => <option value={`c:${c.id}`}>{c.name}</option>}</For>
                  </Show>
                </select>
              </div>
            );
          }}</For>
        </Show>
      </div>
      <label class="styw-line">{t('st.strength')}
        <input title={t('u.styleStrength')} type="range" min="0" max="100" step="5" value={strength()} disabled={ab() != null} onInput={e => setStrength(Number(e.currentTarget.value))} aria-label={t('st.strength')} />
        <span class="styw-val">{strengthWord()}</span>
      </label>
      <div class="styw-layers">
        <label title={t('st.songTip')}><input type="checkbox" checked={song()} disabled={ab() != null} onChange={e => setSong(e.currentTarget.checked)} />{t('st.tempoKey')}</label>
        <label><input title={t('u.addMissing')} type="checkbox" checked={addMissing()} disabled={ab() != null} onChange={e => setAddMissing(e.currentTarget.checked)} />{t('st.addMissing')}</label>
      </div>
      <div class="fxcl-ft">
        <Show when={ab()} fallback={
          <>
            <span class="note">{t('st.previewNote')}</span>
            <button title={t('u.listen')} class="smallbtn primary" disabled={!map() || busy()} onClick={() => void apply()}>{t('st.preview')}</button>
          </>
        }>
          <span class="note">{t('st.abNote')}</span>
          <button class={['smallbtn', { on: ab() === 'A' }]} aria-pressed={ab() === 'A' ? 'true' : 'false'} onClick={() => void toA()} title={t('st.aTip')}>A</button>
          <button class={['smallbtn', { on: ab() === 'B' }]} aria-pressed={ab() === 'B' ? 'true' : 'false'} onClick={() => void toB()} title={t('st.bTip')}>B</button>
          <button title={t('u.cancel')} class="smallbtn" onClick={() => void cancel()}>{t('st.cancel')}</button>
          <button title={t('u.putInSong')} class="smallbtn primary" onClick={() => void keep()}>{t('st.keep')}</button>
        </Show>
      </div>
    </>
  );
}

function Blend(props: Shared & { sel: string | null; named: () => Record<string, unknown>; done: (d: Record<string, unknown>) => void }) {
  const [names, setNames] = createSignal<string[]>([]);
  const [b, setB] = createSignal('');
  const [amount, setAmount] = createSignal(50);
  const [slots, setSlots] = createSignal<Slot[]>([]);
  const [sides, setSides] = createSignal<Record<string, 'A' | 'B'>>({});
  const [locked, setLocked] = createSignal<string[]>([]);
  const [out, setOut] = createSignal<Record<string, unknown> | null>(null);
  const [seed, setSeed] = createSignal(1);
  const run = async (roll = false) => {
    if (!props.sel || !b()) return;
    try {
      const a = props.named();
      const args: Record<string, unknown> = { b: b(), amount: amount() / 100, sides: sides(), roll, locked: locked(), seed: seed() };
      if (a.style) args.a = a.style; else args.a = a.name;
      const r = await be().style('style_blend', args);
      setOut(r.style as Record<string, unknown>);
      const s = r.slots as Slot[];
      setSlots(s);
      if (roll) { setSides(Object.fromEntries(s.map(x => [x.id, x.side]))); setSeed(x => x + 1); }
    } catch (e) { props.setErr(errText(e)); }
  };
  void (async () => {
    try {
      const r = await be().style('styles', {});
      const all = [...(r.startHere as Row[]), ...(r.styles as Row[])].map(x => x.name).filter(n => n !== props.sel);
      setNames(all); setB(all[0] ?? '');
      await run();
    } catch (e) { props.setErr(errText(e)); }
  })();
  const flip = (id: string, side: 'A' | 'B') => { setSides(x => ({ ...x, [id]: side })); void run(); };
  const lock = (id: string, on: boolean) => setLocked(x => (on ? [...x, id] : x.filter(y => y !== id)));
  return (
    <>
      <div class="styw-line">
        <span class="ell">A: {props.sel ?? '—'}</span>
        <label>B <select title={t('u.styleBlend')} value={b()} onChange={e => { setB(e.currentTarget.value); void run(); }} aria-label={t('st.blendB')}><For each={names()}>{n => <option value={n}>{n}</option>}</For></select></label>
      </div>
      <label class="styw-line">{t('st.amount')}
        <input title={t('u.styleBlend')} type="range" min="0" max="100" step="5" value={amount()} onInput={e => setAmount(Number(e.currentTarget.value))} onChange={() => void run()} aria-label={t('st.amount')} />
        <span class="styw-val">{amount()} %</span>
      </label>
      <div class="fxcl-list" role="list" aria-label={t('st.choices')}>
        <For each={slots()}>{s => (
          <div class="fxcl-row styw-role" role="listitem" title={`A: ${s.a} · B: ${s.b}`}>
            <span class="fxcl-name ell">{s.label}</span>
            <button class={['chip', { on: s.side === 'A' }]} aria-pressed={s.side === 'A' ? 'true' : 'false'} onClick={() => flip(s.id, 'A')}>A</button>
            <button class={['chip', { on: s.side === 'B' }]} aria-pressed={s.side === 'B' ? 'true' : 'false'} onClick={() => flip(s.id, 'B')}>B</button>
            <label class="styw-lock" title={t('st.lockTip')}><input type="checkbox" checked={locked().includes(s.id)} onChange={e => lock(s.id, e.currentTarget.checked)} />{t('st.lock')}</label>
          </div>
        )}</For>
      </div>
      <div class="fxcl-ft">
        <span class="note ell">{out() ? String(out()!.name) : ''}</span>
        <button class="smallbtn" disabled={!props.sel || !b()} onClick={() => void run(true)} title={t('st.rollTip')}>{t('st.roll')}</button>
        <button title={t('u.styleBlend')} class="smallbtn primary" disabled={!out()} onClick={() => out() && props.done(out()!)}>{t('st.useBlend')}</button>
      </div>
    </>
  );
}

// ------------------------------------------------------------------ the Style macros in the Mixer's title bar

/** The song's Style macros as chips in the Mixer's title bar: drag one up or down and every part
 *  it maps moves at once (one undo step per drag). */
export function StyleMacroChips() {
  const link = () => S.project.stin?.style;
  return (
    <Show when={link()?.macros?.length}>
      <span class="stmacs" title={t('st.macrosTip', { name: link()!.name })}>
        <For each={link()!.macros}>{(m, i) => <MacroChip m={m} i={i()} />}</For>
      </span>
    </Show>
  );
}

function MacroChip(props: { m: LinkedMacro; i: number }) {
  const [live, setLive] = createSignal<number | null>(null);
  let start: { y: number; v: number } | null = null;
  let inFlight = false, want = -1, ended: (() => void) | null = null;
  const label = () => t('st.macroStep', { name: props.m.name });
  const send = async () => {
    if (inFlight || want < 0) return;
    inFlight = true;
    const v = want; want = -1;
    try { await be().style('style_macro', { index: props.i, value: v }); } catch (e) { say(t('st.fail', { err: errText(e) })); }
    inFlight = false;
    if (want >= 0) void send(); else if (ended) { const f = ended; ended = null; f(); }
  };
  const down = (e: PointerEvent) => {
    e.stopPropagation(); e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    start = { y: e.clientY, v: props.m.value };
    void enqueue(() => be().beginGesture(label()));
  };
  const move = (e: PointerEvent) => {
    if (!start) return;
    const v = Math.min(1, Math.max(0, start.v + (start.y - e.clientY) / 120));
    setLive(v); want = v; void send();
  };
  const up = () => {
    if (!start) return;
    start = null;
    const finish = () => void enqueue(() => be().endGesture(label())).then(() => resync()).finally(() => setLive(null));
    if (inFlight || want >= 0) ended = finish; else finish();
  };
  const pct = () => Math.round((live() ?? props.m.value) * 100);
  return (
    <button class="chip stmac" title={t('st.macroTip', { name: props.m.name, n: props.m.targets.length })} aria-label={`${props.m.name} ${pct()} %`}
      onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
      {props.m.name}<span class="stmac-v">{pct()}</span>
    </button>
  );
}
