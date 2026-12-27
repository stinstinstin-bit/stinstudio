// The synth's preset browser: opens in the synth page in place of the tabs, so a sound can be
// heard while browsing. Search-first (name, category, filter model), a category rail with counts,
// Favourites (per user, best effort), one row per preset with what it is (category, filter model,
// voice mode). A click loads and keeps the browser open; ↑↓ load the next one (audition while
// stepping, like a hardware synth's preset knob); Enter or a double click closes; Esc closes.
// With note preview enabled, each load auditions a phrase while the transport is stopped.
import { createMemo, For, Show } from 'solid-js';
import { createSignal, effect, onMount } from '../lib/reactive';
import type { SynthCatalog, SynthPreset } from '../api/types';
import { t, tName } from '../lib/i18n';
import { MODEL } from '../lib/synth';
import { Icon } from '../ui/icons';

const LS_FAV = 'wave.synth.fav';
const loadFavs = (): string[] => { try { const v = JSON.parse(localStorage.getItem(LS_FAV) ?? '[]'); return Array.isArray(v) ? v.filter(x => typeof x === 'string') : []; } catch { return []; } };
const [favs, setFavs] = createSignal<string[]>(loadFavs());
const toggleFav = (name: string) => {
  const f = favs().includes(name) ? favs().filter(n => n !== name) : [...favs(), name];
  setFavs(f);
  try { localStorage.setItem(LS_FAV, JSON.stringify(f)); } catch { /* storage unavailable */ }
};

/** The filter model's name for a preset (Clean is not worth a word). */
export function presetModel(cat: SynthCatalog, p: SynthPreset): string | null {
  const m = Math.round(p.params.flt_model ?? 0);
  if (m === MODEL.clean) return null;
  const opts = cat.sections.flatMap(s => s.params).find(d => d.id === 'flt_model')?.options;
  return opts?.[m] ?? null;
}
const voiceMode = (p: SynthPreset) => (Math.round(p.params.v_mode ?? 0) === 0 ? null : 'Mono');

/** Presets matching `q` (every word in the name, category, filter model or "analog"), best first. */
export function searchPresets(cat: SynthCatalog, list: SynthPreset[], q: string): SynthPreset[] {
  const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return list;
  const score = (p: SynthPreset) => {
    const name = (p.name + ' ' + tName(p.name)).toLowerCase();
    const model = presetModel(cat, p);
    const meta = [p.category, tName(p.category), model ?? '', model ? 'analog' : '', voiceMode(p) ?? 'poly'].join(' ').toLowerCase();
    let s = 0;
    for (const w of words) {
      if (name.split(/\s+/).some(x => x.startsWith(w))) s += 0; else if (name.includes(w)) s += 1; else if (meta.includes(w)) s += 2; else return -1;
    }
    return s;
  };
  return list.map(p => [p, score(p)] as const).filter(([, s]) => s >= 0).sort((a, b) => a[1] - b[1]).map(([p]) => p);
}

export function SynthBrowser(props: {
  cat: SynthCatalog;
  current: string | null;
  load: (name: string) => void;
  close: () => void;
  /** Part of a page (the Hybrid's Play view) rather than in place of it: it stays open, so Enter
   *  and a double click only load, Esc only clears the search. */
  embedded?: boolean;
}) {
  const [q, setQ] = createSignal('');
  const [rail, setRail] = createSignal<string>(props.current ? (props.cat.presets.find(p => p.name === props.current)?.category ?? 'all') : 'all');
  let input!: HTMLInputElement, list!: HTMLDivElement;
  onMount(() => setTimeout(() => input?.focus(), 0));

  const shown = createMemo(() => {
    const all = props.cat.presets;
    if (q().trim()) return searchPresets(props.cat, all, q());
    if (rail() === 'fav') return favs().map(n => all.find(p => p.name === n)).filter((p): p is SynthPreset => !!p);
    if (rail() === 'all') return all;
    return all.filter(p => p.category === rail());
  });
  const at = () => shown().findIndex(p => p.name === props.current);
  const reveal = (name: string) => queueMicrotask(() => list?.querySelector(`[data-name="${name.replace(/["\\]/g, '\\$&')}"]`)?.scrollIntoView?.({ block: 'nearest' }));
  effect(() => { if (props.current) reveal(props.current); });
  const pick = (p: SynthPreset | undefined) => { if (p) { props.load(p.name); reveal(p.name); } };

  const onKey = (e: KeyboardEvent) => {
    e.stopPropagation();
    const n = shown().length;
    if (e.key === 'Escape') { if (q()) { e.preventDefault(); setQ(''); } else if (!props.embedded) { e.preventDefault(); props.close(); } else (e.currentTarget as HTMLElement | null)?.blur?.(); }
    else if (e.key === 'Enter') { e.preventDefault(); if (at() < 0 && n) pick(shown()[0]); if (!props.embedded) props.close(); }
    else if (!n) return;
    else if (e.key === 'ArrowDown') { e.preventDefault(); pick(shown()[at() < 0 ? 0 : Math.min(n - 1, at() + 1)]); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); pick(shown()[at() < 0 ? n - 1 : Math.max(0, at() - 1)]); }
  };

  const count = (id: string) => (id === 'all' ? props.cat.presets.length : id === 'fav' ? props.cat.presets.filter(p => favs().includes(p.name)).length : props.cat.presets.filter(p => p.category === id).length);
  const rails = () => ['all', 'fav', ...props.cat.categories.filter(c => count(c) > 0)];
  const railName = (id: string) => (id === 'all' ? t('b.sp.allPresets') : id === 'fav' ? t('c.picker.cat.fav') : tName(id));

  return (
    <div class={['synb', { embedded: !!props.embedded }]} onKeyDown={onKey}>
      <div class="synb-hd">
        <span class="fxp-search">
          <Icon d="M10.5 18a7.5 7.5 0 1 1 0-15 7.5 7.5 0 0 1 0 15z M21 21l-5.2-5.2" size={14} />
          <input ref={input} placeholder={t('b.sp.searchPresets')} title={t('b.sp.searchPresetsTip')} aria-label={t('b.sp.searchPresetsTip')} value={q()} onInput={e => setQ(e.currentTarget.value)} spellcheck="false" />
          <Show when={q()}><button class="fxp-clear" title={t('c.picker.clear') + '\n' + t('u.clear')} onClick={() => { setQ(''); input.focus(); }}>×</button></Show>
        </span>
        <Show when={!props.embedded}>
          <span class="synb-keys"><kbd>↑↓</kbd> {t('b.sp.kStep')} <kbd>Enter</kbd> {t('b.sp.kDone')}</span>
          <button title={t('u.close')} class="smallbtn" onClick={props.close}>{t('b.sp.done')}</button>
        </Show>
      </div>
      <div class="synb-body">
        <nav class="fxp-rail">
          <For each={rails()}>{id => (
            <button class={{ on: rail() === id && !q() }} title={railName(id)} onClick={() => { setRail(id); setQ(''); input.focus(); }}>
              <span>{railName(id)}</span><span class="n">{count(id) || ''}</span>
            </button>
          )}</For>
        </nav>
        <div class="synb-list" ref={list}>
          <For each={shown()} fallback={<div class="fxp-empty">{rail() === 'fav' && !q() ? t('b.sp.emptyFav') : t('c.picker.noMatch')}</div>}>
            {p => {
              const model = () => presetModel(props.cat, p);
              return (
                <div class={['synb-row', { on: p.name === props.current }]} data-name={p.name}
                  onClick={e => { if (e.detail <= 1) pick(p); }} onDblClick={() => { if (!props.embedded) props.close(); }} title={props.embedded ? undefined : t('b.sp.rowTip')}>
                  <span class="nm ell">{tName(p.name)}</span>
                  <span class="tags">
                    <Show when={rail() === 'all' || rail() === 'fav' || q()}><span class="tag cat">{tName(p.category)}</span></Show>
                    <Show when={model()}><span class="tag">{model()}</span></Show>
                    <Show when={voiceMode(p)}><span class="tag">{voiceMode(p)}</span></Show>
                  </span>
                  <button class={['fxp-star', { on: favs().includes(p.name) }]} title={favs().includes(p.name) ? t('c.picker.favRemove') : t('c.picker.favAdd')}
                    onClick={e => { e.stopPropagation(); toggleFav(p.name); }} onDblClick={e => e.stopPropagation()}>{favs().includes(p.name) ? '★' : '☆'}</button>
                </div>
              );
            }}
          </For>
        </div>
      </div>
    </div>
  );
}
