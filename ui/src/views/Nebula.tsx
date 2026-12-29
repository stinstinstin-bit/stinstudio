import { editionCursorStyle } from '../ui/editionCursor';
// View ▸ Find a sound… / Channel Rack + ▸ Find a sound… / Replace ▸ Find a sound…: Nebula (issue #569).
// Every factory sound on one map, placed by how it sounds (measured offline, ui/src/data/nebula.json),
// searchable by description and heard on the selected channel's own notes. State: state/nebula.ts.
import { createMemo, For, Show } from 'solid-js';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { t, tName } from '../lib/i18n';
import { ROLES, SEARCH_SOURCES, TRAITS, type NebSound, type Role, type Source, type Trait } from '../lib/nebulaSearch';
import { fmtBytes } from '../lib/format';
import { keysInstrument } from '../lib/keysCatalog';
import { noteName } from '../lib/pitch';
import { noteInk, ROLE_PALETTES } from '../lib/color';
import { cutLook, displayLabel, theme, themeVersion } from '../ui/theme';
import {
  addSelected, isAvailable, downloadSelectedInstrument, cancelReplace, closeNebula, fallbackText, lostAutomation, NEB, nebOpener, replaceSelected, results, resultTotal, resetNebFilters, selectSound, setNebFavsOnly, setNebMode, setNebQuery,
  setNebRole, setNebSource, setNebView, soundById, soundName, stopAudition, toggleFav, previewSelected, stashPlaying, stashRecording,
} from '../state/nebula';
import { openDig } from '../state/dig';
import { openPluginLookup } from '../state/pluginLookup';
import { nativeCounterpartIds } from '../lib/fxSearch';
import { fxDisplayName, toolDisplayName } from '../lib/brandNames';
import { S } from '../state/store';
import { shelfInstruments } from '../lib/pluginShelf';
import type { BuiltinKind } from '../api/types';
import { chanById, curPat } from '../state/pattern';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';
import { useSize } from './patternShared';

/** A role's colour on the map and in the list: the app's own role families (Channel Rack colours). */
export const ROLE_COLOR: Record<Role, string> = {
  bass: ROLE_PALETTES.bass[0], keys: ROLE_PALETTES.piano[0], pad: ROLE_PALETTES.synth[0], pluck: ROLE_PALETTES.guitar[0], lead: ROLE_PALETTES.vocal[0],
  bell: ROLE_PALETTES.piano[1], orchestral: ROLE_PALETTES.piano[0], texture: ROLE_PALETTES.sample[0], fx: ROLE_PALETTES.bus[0], drum: ROLE_PALETTES.drums[0],
};
// Display only: the same role inks as the active edition's tracks. Keep old plain themes unchanged.
const roleColor = (r: Role) => cutLook() ? noteInk(ROLE_COLOR[r], theme.light) : ROLE_COLOR[r];
const roleLabel = (r: Role) => t(`d.neb.r.${r}` as 'd.neb.r.bass');
const traitLabel = (x: string) => t(`d.neb.t.${x}` as 'd.neb.t.warm');
const srcLabel = (s: Source) => t(`d.neb.src.${s}` as 'd.neb.src.synth');
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const trait = (s: NebSound, x: Trait) => (s.t ? s.t[TRAITS.indexOf(x)] : 0);
/** The traits a sound is most known for (score 70+), strongest first. */
const strongest = (s: NebSound, n = 4) => (s.t ? TRAITS.filter(x => trait(s, x) >= 70).sort((a, b) => trait(s, b) - trait(s, a)).slice(0, n) : []);

/** `matching`: the sounds that pass the search and filters; null when nothing filters (all lit). */
function NebMap(props: { matching: Set<string> | null }) {
  let wrap!: HTMLDivElement, cv!: HTMLCanvasElement;
  const size = useSize(() => wrap);
  const [hover, setHover] = createSignal<string | null>(null);
  const placed = () => (NEB.data?.sounds ?? []).filter(s => s.x != null && s.y != null);
  // each axis fills its side (the generator spreads both over 0..1)
  const sx = () => size().w * 0.94, sy = () => size().h * 0.9;
  const scale = () => Math.min(sx(), sy());
  const toScreen = (x: number, y: number) => {
    const v = NEB.view;
    return [(x - v.cx) * sx() * v.k + size().w / 2, (y - v.cy) * sy() * v.k + size().h / 2] as const;
  };
  const fromScreen = (px: number, py: number) => {
    const v = NEB.view;
    return [(px - size().w / 2) / (sx() * v.k) + v.cx, (py - size().h / 2) / (sy() * v.k) + v.cy] as const;
  };
  const nearest = (px: number, py: number) => {
    let best: string | null = null, d = 12 * 12;
    for (const s of placed()) {
      const [x, y] = toScreen(s.x!, s.y!);
      const e = (x - px) ** 2 + (y - py) ** 2;
      if (e < d) { d = e; best = s.id; }
    }
    return best;
  };
  const draw = () => {
    const { w, h } = size(); if (!w || !h || !cv) return;
    const dpr = window.devicePixelRatio || 1;
    // a notice above the map changes only its height: the backing store follows both sides
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext('2d'); if (!g) return;
    const css = getComputedStyle(wrap);
    const fg = css.getPropertyValue('--fg-hi').trim(), fg5 = css.getPropertyValue('--fg5').trim(), bg = css.getPropertyValue('--bg1').trim();
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    // regions, named by what most of their sounds are
    g.font = '500 11px ' + (css.getPropertyValue('--sans') || 'sans-serif');
    g.textAlign = 'center';
    for (const r of NEB.data?.regions ?? []) {
      const [x, y] = toScreen(r.x, r.y), rad = r.r * scale() * NEB.view.k;
      const grad = g.createRadialGradient(x, y, 0, x, y, rad + 18);
      grad.addColorStop(0, roleColor(r.role) + '1c'); grad.addColorStop(1, roleColor(r.role) + '00');
      g.fillStyle = grad; g.beginPath(); g.arc(x, y, rad + 18, 0, Math.PI * 2); g.fill();
    }
    const sel = soundById(NEB.sel), playing = NEB.status.kind === 'playing' ? NEB.status.id : null;
    const near = new Set(sel?.nn?.map(n => n[0]) ?? []);
    if (sel?.x != null) {
      const [sx, sy] = toScreen(sel.x, sel.y!);
      g.setLineDash([3, 3]); g.lineWidth = 1; g.strokeStyle = fg5;
      for (const id of near) {
        const o = soundById(id); if (o?.x == null) continue;
        const [x, y] = toScreen(o.x, o.y!);
        g.beginPath(); g.moveTo(sx, sy); g.lineTo(x, y); g.stroke();
      }
      g.setLineDash([]);
    }
    for (const s of placed()) {
      const [x, y] = toScreen(s.x!, s.y!);
      if (x < -10 || y < -10 || x > w + 10 || y > h + 10) continue;
      const on = !props.matching || props.matching.has(s.id) || s.id === NEB.sel;
      g.globalAlpha = on ? 1 : 0.16;
      g.fillStyle = roleColor(s.role);
      const r = s.id === NEB.sel ? 6.5 : near.has(s.id) ? 5 : 4;
      g.beginPath(); g.arc(x, y, r, 0, Math.PI * 2); g.fill();
      if (NEB.favs.includes(s.id)) { g.strokeStyle = fg; g.lineWidth = 1; g.beginPath(); g.arc(x, y, r + 2.5, 0, Math.PI * 2); g.stroke(); }
      if (s.id === NEB.sel || s.id === playing) { g.strokeStyle = fg; g.lineWidth = 2; g.beginPath(); g.arc(x, y, r + 3, 0, Math.PI * 2); g.stroke(); }
    }
    g.globalAlpha = 1;
    for (const r of NEB.data?.regions ?? []) {
      const [x, y] = toScreen(r.x, r.y);
      const label = displayLabel(cap(t('d.neb.region', { trait: traitLabel(r.trait), role: roleLabel(r.role).toLowerCase() })));
      g.lineWidth = 3; g.strokeStyle = bg; g.fillStyle = fg5;
      g.strokeText(label, x, y - r.r * scale() * NEB.view.k - 6); g.fillText(label, x, y - r.r * scale() * NEB.view.k - 6);
    }
    // the hovered and the selected sound's names
    for (const id of new Set([hover(), NEB.sel])) {
      const s = soundById(id); if (s?.x == null) continue;
      const [x, y] = toScreen(s.x, s.y!);
      g.font = '600 12px ' + (css.getPropertyValue('--sans') || 'sans-serif');
      g.lineWidth = 4; g.strokeStyle = bg; g.fillStyle = fg;
      g.strokeText(displayLabel(soundName(s)), x, y - 11); g.fillText(displayLabel(soundName(s)), x, y - 11);
    }
  };
  let raf = 0;
  const redraw = () => { cancelAnimationFrame(raf); raf = requestAnimationFrame(draw); };
  effect(() => {
    // everything the picture depends on
    void [size(), NEB.view.cx, NEB.view.cy, NEB.view.k, NEB.sel, NEB.favs.length, NEB.status.kind, hover(), props.matching, NEB.data, themeVersion()];
    redraw();
  });
  onCleanup(() => cancelAnimationFrame(raf));
  let drag: { x: number; y: number; cx: number; cy: number; moved: boolean } | null = null;
  const local = (e: PointerEvent | WheelEvent | MouseEvent) => { const r = cv.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] as const; };
  const onDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    cv.setPointerCapture?.(e.pointerId);
    drag = { x: e.clientX, y: e.clientY, cx: NEB.view.cx, cy: NEB.view.cy, moved: false };
  };
  const onMove = (e: PointerEvent) => {
    if (drag) {
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) drag.moved = true;
      if (drag.moved) setNebView({ ...NEB.view, cx: drag.cx - dx / (sx() * NEB.view.k), cy: drag.cy - dy / (sy() * NEB.view.k) });
      return;
    }
    const [x, y] = local(e);
    setHover(nearest(x, y));
  };
  const onUp = (e: PointerEvent) => {
    const d = drag; drag = null;
    if (!d || d.moved) return;
    const [x, y] = local(e);
    const id = nearest(x, y);
    if (id) selectSound(id);
  };
  const onWheel = (e: WheelEvent) => {
    e.preventDefault();
    const [px, py] = local(e);
    const [mx, my] = fromScreen(px, py);
    const k = Math.min(12, Math.max(0.6, NEB.view.k * Math.exp(-e.deltaY * 0.0015)));
    // zoom around the pointer: the point under it stays put
    setNebView({ k, cx: mx - (px - size().w / 2) / (sx() * k), cy: my - (py - size().h / 2) / (sy() * k) });
  };
  onMount(() => cv.addEventListener('wheel', onWheel, { passive: false }));
  onCleanup(() => cv?.removeEventListener('wheel', onWheel));
  return (
    <div class="neb-map" ref={wrap} data-neb-map>
      <canvas ref={cv} role="img" aria-label={t('d.neb.mapLabel', { n: placed().length })} title={t('d.neb.mapLabel', { n: placed().length })}
        style={{ width: size().w + 'px', height: size().h + 'px', cursor: editionCursorStyle(hover() ? 'pointer' : 'grab') }}
        onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp} onPointerLeave={() => setHover(null)}
        onDblClick={() => setNebView({ cx: 0.5, cy: 0.5, k: 1 })} />
      <div class="neb-map-tools">
        <button title={t('u.nebFit')} class="smallbtn" onClick={() => setNebView({ cx: 0.5, cy: 0.5, k: 1 })} data-neb-fit>{t('d.neb.fit')}</button>
        <Show when={NEB.sel}><button title={t('u.nebClear')} class="smallbtn" onClick={() => { stopAudition(); selectSound(null); }} data-neb-clear>{t('d.neb.clear')}</button></Show>
      </div>
    </div>
  );
}

function SampleWave(props: { peaks: number[]; secs: number }) {
  const bars = createMemo(() => {
    const n = Math.floor(props.peaks.length / 2), count = Math.min(240, n);
    return Array.from({ length: count }, (_, i) => {
      const a = Math.floor(i * n / count), b = Math.max(a + 1, Math.floor((i + 1) * n / count));
      let h = 0;
      for (let j = a; j < b; j++) h = Math.max(h, -props.peaks[2 * j], props.peaks[2 * j + 1]);
      return { x: i * 240 / count, h: Math.max(0.25, Math.min(1, h) * 22) };
    });
  });
  return <div class="neb-sample-wave" data-neb-wave>
    <svg viewBox="0 0 240 48" preserveAspectRatio="none" aria-hidden="true"><For each={bars()}>{b => <line x1={b.x} x2={b.x} y1={24-b.h} y2={24+b.h} stroke="currentColor" stroke-width=".8" />}</For></svg>
    <span class="mono">{props.secs.toFixed(2)} s</span>
  </div>;
}

function Detail(props: { s: NebSound; matched: string[] }) {
  const s = () => props.s;
  const fav = () => NEB.favs.includes(s().id);
  const key = () => s().src === 'keys' ? keysInstrument(s().id.slice(5)) : undefined;
  const preview = () => { const a = NEB.status; return a.kind === 'samplePlaying' && a.id === s().id ? a : null; };
  const chips = () => {
    const m = props.matched.filter(x => x.startsWith('trait:')).map(x => x.slice(6));
    return [...new Set([...m, ...strongest(s())])].slice(0, 6).map(x => ({ x, hit: m.includes(x) }));
  };
  return (
    <div class="neb-detail" data-neb-detail={s().id}>
      <div class="neb-dtitle">
        <i class="neb-dot" style={{ background: roleColor(s().role) }} />
        <span class="neb-dname sel-text">{soundName(s())}</span>
        <button class={['neb-fav', { on: fav() }]} aria-pressed={fav() ? 'true' : 'false'} title={fav() ? t('d.neb.favRemove') : t('d.neb.favAdd')} aria-label={fav() ? t('d.neb.favRemove') : t('d.neb.favAdd')} onClick={() => toggleFav(s().id)} data-neb-fav>★</button>
      </div>
      <div class="neb-dsub">{srcLabel(s().src)} · {tName(s().cat)} · {roleLabel(s().role)}<For each={s().roles ?? []}>{r => <span> · {roleLabel(r)}</span>}</For></div>
      <Show when={props.matched.length}><div class="neb-dlabel">{t('d.neb.matched')}</div></Show>
      <div class="neb-chips">
        <Show when={props.matched.includes('name')}><span class="neb-chip hit">{t('d.neb.nameMatch')}</span></Show>
        <For each={chips()}>{c => <span class={['neb-chip', { hit: c.hit }]} data-neb-trait={c.x}>{traitLabel(c.x)}</span>}</For>
        <For each={props.matched.filter(x => x.startsWith('role:'))}>{r => <span class="neb-chip hit" data-neb-role-hit={r.slice(5)}>{roleLabel(r.slice(5) as Role)}</span>}</For>
      </div>
      <Show when={!isAvailable(s())}>
        <p class="neb-flag" role="status">{t(NEB.keyAvailability[key()?.id ?? ''] === false ? 'd.neb.unavailable' : 'd.neb.libraryUnknown')}</p>
        <Show when={key() && NEB.keyAvailability[key()!.id] === false}>
          <Show when={NEB.keyProgress[key()!.id] == null} fallback={<p class="neb-measured">{t('b.kp.downloading', { name: key()!.name, n: Math.round((NEB.keyProgress[key()!.id] ?? 0) * 100) })}</p>}>
            <button class="smallbtn" title={t('u.download')} data-neb-download onClick={() => void downloadSelectedInstrument()}>{t('b.kp.download', { size: fmtBytes(key()!.bytes) })}</button>
          </Show>
          <Show when={NEB.keyError[key()!.id]}><p class="neb-flag" role="alert">{NEB.keyError[key()!.id]}</p></Show>
        </Show>
      </Show>
      <Show when={s().file}><p class="neb-measured" title={s().file!.path}>{t('d.neb.samplePreview')}<Show when={s().file!.pitched && s().file!.root != null}> · {noteName(s().file!.root!)}</Show></p><Show when={preview()}>{p => <SampleWave peaks={p().peaks} secs={p().secs} />}</Show></Show>
      <Show when={!s().file}><Show when={s().f} fallback={<p class="neb-flag">{s().presetIndex != null ? t('d.neb.nativePreset') : s().flag === 'unmeasured' ? t('d.neb.unmeasured') : t('d.neb.flagged', { why: s().flag ?? '?' })}</p>}>
        {f => <p class="neb-measured mono">{t('d.neb.measured', { a: Math.max(1, Math.round(f().attack * 1000)), r: f().ring.toFixed(1), c: Math.round(f().centroid) })}</p>}
      </Show></Show>
      <Show when={s().nn?.length}>
        <div class="neb-dlabel">{t('d.neb.near')}</div>
        <div class="neb-near">
          <For each={(s().nn ?? []).map(n => n[0])}>
            {id => {
              const o = () => soundById(id);
              return (
                <Show when={o()}>
                  {n => (
                    <button title={t('u.nebSound')} class="neb-near-row" onClick={() => selectSound(id)} data-neb-near={id}>
                      <i class="neb-dot" style={{ background: roleColor(n().role) }} />
                      <span class="ell">{soundName(n())}</span>
                      <span class="neb-src">{srcLabel(n().src)}</span>
                    </button>
                  )}
                </Show>
              );
            }}
          </For>
        </div>
      </Show>
    </div>
  );
}

export function Nebula() {
  const res = createMemo(() => (NEB.open ? results() : { hits: [], unknown: [] }));
  // a search with no result dims the whole map, as it empties the list
  // Named plugin searches should route to real native devices, not a fabricated
  // preset or a sample whose name merely resembles the competitor.
  const counterparts=createMemo(()=>{
    if (!NEB.open) return [];
    const cat = S.catalog;
    if (!cat) return [];
    const matches = nativeCounterpartIds(NEB.q);
    if (!matches.length) return [];
    const shelf = shelfInstruments(cat, null);
    const instruments = [...shelf.suite, ...shelf.builtin];
    return [...new Set(matches.flatMap(x => {
      if (x.kind === 'effect') {
        const effect = cat.types[x.id as BuiltinKind];
        return effect ? [fxDisplayName(x.id, tName(effect.name))] : [];
      }
      if (x.kind === 'instrument') {
        const item = instruments.find(i => 'inst' in i && i.inst === x.id);
        return item ? [item.name] : [];
      }
      return [toolDisplayName(x.id, x.id)];
    }))].slice(0,4);
  });
  const matching = createMemo(() => (NEB.q.trim() || NEB.role || NEB.src !== 'all' || NEB.favsOnly ? new Set(res().hits.map(h => h.s.id)) : null));
  const [limit, setLimit] = createSignal(200);
  effect(() => { void [NEB.q, NEB.src, NEB.role, NEB.favsOnly, NEB.open]; setLimit(200); });
  const visibleHits = createMemo(() => res().hits.slice(0, limit()));
  const hasMap = createMemo(() => !NEB.stale && !!NEB.data && (!NEB.q.trim() ? (matching() === null || res().hits.some(h => h.s.x != null)) : res().hits.filter(h => h.s.x != null).length > 2));
  const hitOf = (id: string | null) => res().hits.find(h => h.s.id === id);
  const sel = () => soundById(NEB.sel);
  const target = () => chanById(NEB.target ?? -1);
  const status = () => {
    const st = NEB.status;
    if (st.kind === 'idle') return t(stashRecording() ? 'd.neb.recordingBrowse' : stashPlaying() && sel() && !sel()!.file ? 'd.neb.liveBrowse' : 'd.neb.idle');
    const s = soundById(st.id), name = s ? soundName(s) : '';
    if (st.kind === 'rendering') return t('d.neb.rendering', { name });
    if (st.kind === 'error') return st.msg;
    if (st.kind === 'samplePlaying') return t('d.neb.samplePlaying', { name });
    if (st.r.silent) return t('d.neb.silent', { name });
    const what = st.r.fallback ? fallbackText(st.r.fallback) : st.r.mode === 'pattern' ? t('d.neb.on', { n: st.r.notes, channel: target()?.name ?? '', pattern: curPat()?.name ?? '' }) : t('d.neb.onNote');
    return `${st.r.cached ? t('d.neb.cached', { name }) : t('d.neb.ready', { name, ms: st.ms })} · ${what}`;
  };
  const move = (d: number) => {
    const l = res().hits; if (!l.length) return;
    const i = l.findIndex(h => h.s.id === NEB.sel);
    const idx = Math.max(0, Math.min(l.length - 1, i < 0 ? 0 : i + d));
    if (idx >= limit()) setLimit(Math.ceil((idx + 1) / 200) * 200);
    const next = l[idx].s.id;
    selectSound(next, true, true);
    document.querySelector(`[data-neb-row="${next.replace(/["\\]/g, '\\$&')}"]`)?.scrollIntoView({ block: 'nearest' });
  };
  const commitChoice = (replace: boolean) => {
    if (NEB.committing || stashRecording()) return;
    const h = hitOf(NEB.sel) ?? (NEB.q.trim() ? res().hits[0] : undefined);
    if (!h || !isAvailable(h.s)) return;
    if (NEB.sel !== h.s.id) selectSound(h.s.id, false);
    if (replace) { if (target()) void replaceSelected(); }
    else void addSelected();
  };
  const keys = (e: KeyboardEvent) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); move(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); move(-1); }
    else if (e.key === 'Enter') {
      e.preventDefault(); e.stopPropagation(); if (e.repeat) return;
      if (e.altKey) {
        const h = hitOf(NEB.sel) ?? res().hits[0]; if (!h) return;
        selectSound(h.s.id, false); void previewSelected();
      } else commitChoice(e.shiftKey || (!(e.metaKey || e.ctrlKey) && NEB.intent === 'replace'));
    }
  };
  const esc = () => (NEB.status.kind !== 'idle' ? stopAudition() : closeNebula());
  return (
    <Show when={NEB.open}>
      <DialogBoundary name={t('d.neb.title')} close={closeNebula}>
        <div class="overlay" onPointerDown={closeNebula}>
          <div class="dialog neb" aria-labelledby="neb-title" ref={el => modal(el, { close: esc }, nebOpener())} onPointerDown={e => e.stopPropagation()} data-nebula>
            <div class="stems-hd">
              <div class="stems-hd-txt">
                <span id="neb-title" class="stems-title">{t('d.neb.title')}</span>
                <span class="stems-sub">{t('d.neb.sub')}</span>
              </div>
              <button class="stems-x" onClick={closeNebula} title={t('d.neb.close')} aria-label={t('d.neb.close')}>×</button>
            </div>
            <div class="pstore-bar-top">
              <input title={t('u.search')} class="pstore-q" type="search" placeholder={t('d.neb.search')} aria-label={t('d.neb.search')} value={NEB.q} data-autofocus data-neb-q
                onInput={e => setNebQuery(e.currentTarget.value)} onKeyDown={keys} />
              <select title={t('u.nebSound')} class="sel" value={NEB.src} aria-label={t('d.neb.allSrc')} onChange={e => setNebSource(e.currentTarget.value as Source | 'all')} data-neb-src>
                <option value="all">{t('d.neb.allSrc')}</option>
                <For each={SEARCH_SOURCES}>{s => <option value={s}>{srcLabel(s)}</option>}</For>
              </select>
              <button class="smallbtn neb-dig" title={t('d.dig.menuTip')} data-neb-fit onClick={() => { const text = NEB.q; const role = NEB.role === 'drum' ? 'drums' : NEB.role === 'keys' ? 'chord' : NEB.role === 'bass' || NEB.role === 'pad' || NEB.role === 'lead' || NEB.role === 'fx' ? NEB.role : null; closeNebula(); void openDig('match', { text, role }); }}>{t('d.neb.fitSounds')}</button>
              <button title={t('u.listFilter')} class={['pstore-kind', 'neb-favs', { on: NEB.favsOnly }]} aria-pressed={NEB.favsOnly ? 'true' : 'false'} onClick={() => setNebFavsOnly(!NEB.favsOnly)} data-neb-favs>★ {t('d.neb.favs')}</button>
            </div>
            <Show when={counterparts().length>0}>
              <div class="neb-roles" data-native-counterparts>
                <button class="smallbtn" title={t('d.neb.nativeMatchTip')} onClick={()=>{const q=NEB.q;closeNebula();openPluginLookup(q);}}>{t('d.neb.nativeMatch')}: {counterparts().join(' · ')} →</button>
              </div>
            </Show>
            <div class="neb-roles" role="tablist">
              <button title={t('u.listFilter')} role="tab" aria-selected={NEB.role == null ? 'true' : 'false'} class={['pstore-kind', { on: NEB.role == null }]} onClick={() => setNebRole(null)} data-neb-role="all">{t('d.neb.all')}</button>
              <For each={ROLES}>
                {r => (
                  <button title={t('u.listFilter')} role="tab" aria-selected={NEB.role === r ? 'true' : 'false'} class={['pstore-kind', { on: NEB.role === r }]} onClick={() => setNebRole(NEB.role === r ? null : r)} data-neb-role={r}>
                    <i class="neb-dot" style={{ background: roleColor(r) }} />{roleLabel(r)}
                  </button>
                )}
              </For>
              <span class="neb-count mono" data-neb-count>{t('d.neb.count', { n: res().hits.length, total: resultTotal() })}</span>
            </div>
            <Show when={res().unknown.length}><div class="neb-unknown" role="status" data-neb-unknown>{t('d.neb.unknown', { words: res().unknown.join(', ') })}</div></Show>
            <Show when={NEB.libraryLoading}><div class="neb-unknown" role="status">{t('d.neb.libraryLoading')}</div></Show>
            <Show when={NEB.libraryPartial}><div class="neb-unknown" role="status">{t('d.neb.libraryPartial')}</div></Show>
            <Show when={NEB.stale}><div class="pstore-offline" role="status" data-neb-stale title={NEB.stale!}>{t('d.neb.stale')}</div></Show>
            <div class={['neb-main', { stale: !hasMap(), 'list-only': !hasMap() }]}>
              <Show when={hasMap()}><NebMap matching={matching()} /></Show>
              <div class="neb-side">
                <div class="neb-list" role="listbox" aria-label={t('d.neb.list')} tabindex={0} onKeyDown={keys} data-neb-list>
                  <For each={visibleHits()} fallback={<div class="pstore-none"><span>{NEB.favsOnly ? t('d.neb.noFavorites') : t('d.neb.noMatch')}</span><button class="smallbtn" data-neb-reset title={t('d.neb.reset')} onClick={resetNebFilters}>{t('d.neb.reset')}</button></div>}>
                    {h => (
                      <div role="option" aria-selected={NEB.sel === h.s.id ? 'true' : 'false'} class={['neb-row', { on: NEB.sel === h.s.id }]} onClick={() => selectSound(h.s.id)} onDblClick={() => { selectSound(h.s.id, false); commitChoice(NEB.intent === 'replace'); }} data-neb-row={h.s.id}>
                        <i class="neb-dot" style={{ background: roleColor(h.s.role) }} />
                        <span class="neb-row-name ell" title={soundName(h.s)}>{soundName(h.s)}</span><Show when={!hasMap() && h.s.cat}><span class="neb-row-category ell">{h.s.cat}</span></Show>
                        <Show when={NEB.favs.includes(h.s.id)}><span class="neb-star" aria-hidden="true">★</span></Show>
                        <span class="neb-src">{isAvailable(h.s) ? srcLabel(h.s.src) : t(NEB.keyAvailability[h.s.id.slice(5)] === false ? 'd.neb.notInstalled' : 'd.neb.libraryUnknown')}</span>
                      </div>
                    )}
                  </For>
                  <Show when={res().hits.length > limit()}><button class="smallbtn" title={t('u.listFilter')} onClick={() => setLimit(limit() + 200)}>{t('d.neb.moreResults')}</button></Show>
                </div>
                <Show when={sel()}>{s => <Detail s={s()} matched={hitOf(s().id)?.matched ?? []} />}</Show>
              </div>
            </div>
            <Show when={NEB.confirm}>
              <div class="neb-confirm" role="alert" data-neb-confirm>
                <span>{t('d.neb.autoWarn', { n: lostAutomation(), channel: target()?.name ?? '', name: sel() ? soundName(sel()!) : '' })}</span>
                <button title={t('u.cancel')} class="smallbtn" onClick={cancelReplace}>{t('d.neb.cancel')}</button>
                <button title={t('u.replaceAnyway')} class="smallbtn danger" onClick={() => replaceSelected(true)} data-neb-replace-anyway>{t('d.neb.replaceAnyway')}</button>
              </div>
            </Show>
            <div class="pstore-act neb-foot">
              <Show when={!sel()?.file} fallback={<span class="neb-mode-note">{t('d.neb.previewSample')}</span>}>
              <div class="pstore-kinds" role="radiogroup" title={t('d.neb.modeTip')}>
                <For each={['pattern', 'note'] as const}>
                  {m => <button role="radio" aria-checked={NEB.mode === m ? 'true' : 'false'} class={['pstore-kind', { on: NEB.mode === m }]} disabled={!!sel()?.file} onClick={() => setNebMode(m)} data-neb-mode={m}>{t(`d.neb.mode.${m}`)}</button>}
                </For>
              </div></Show>
              <span class={['neb-status', 'ell', { err: NEB.status.kind === 'error' }]} role="status" aria-live="polite" title={status()} data-neb-status={NEB.status.kind}>{status()}</span>
              <button class="smallbtn" data-neb-preview disabled={!sel() || !isAvailable(sel()!) || stashRecording()} title={t(stashPlaying() && sel() && !sel()!.file ? 'd.neb.soloPreviewTip' : 'd.neb.previewTip')} onClick={() => void previewSelected()}>{t(stashPlaying() && sel() && !sel()!.file ? 'd.neb.soloPreview' : 'd.neb.preview')}</button>
              <button class="smallbtn" disabled={NEB.status.kind === 'idle'} title={t('d.neb.stopTip')} onClick={stopAudition} data-neb-stop>{t('d.neb.stop')}</button>
              <button class={['smallbtn', { primary: NEB.intent === 'add' }]} disabled={stashRecording() || NEB.committing || !sel() || !isAvailable(sel()!)} title={sel() ? t('d.neb.addTip', { name: soundName(sel()!) }) + ' · Ctrl/Cmd+Enter' : 'Ctrl/Cmd+Enter'} onClick={addSelected} data-neb-add>{t('d.neb.add')}</button>
              <button class={['smallbtn', { primary: NEB.intent === 'replace' }]} disabled={stashRecording() || NEB.committing || !sel() || !target() || !isAvailable(sel()!)} title={!target() ? t('d.neb.replaceNone') : sel() ? t('d.neb.replaceTip', { channel: target()!.name, name: soundName(sel()!) }) + ' · Shift+Enter' : ''}
                onClick={() => replaceSelected()} data-neb-replace>{target() ? t('d.neb.replace', { channel: target()!.name }) : t('d.neb.replaceAny')}</button>
            </div>
          </div>
        </div>
      </DialogBoundary>
    </Show>
  );
}
