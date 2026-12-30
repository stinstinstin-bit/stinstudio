import { fxBrandAliases, fxDisplayName, instrumentBrandAliases } from '../lib/brandNames';
// Add-effect picker (issue #18): opens over the app, search-first and keyboard-complete.
// Empty search: "Suggested" (what this insert most likely needs next, from what it carries, the
// user's own habits and its chain; Alt+1…6 adds one), then every effect by name in category
// columns, then the hosted plugins. Typing: one ranked list of effects, plugins and presets that
// also finds our effects by the names of the plugins they stand in for ("grossbeat" → Warp) and
// forgives typos. A preset column follows the focused effect; anything can be dragged onto a
// mixer strip. Right-click pins an effect to Suggested.
import { createMemo, For, Show } from 'solid-js';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { PLUGIN_FORMAT_LABEL, type BuiltinKind, type Fx, type Id, type PluginInfo } from '../api/types';
import { t as tr, tName, type TranslationKey } from '../lib/i18n';
import { presetList } from '../lib/presets';
import { EDITOR_ALIASES, INST_ALIASES, FX_ALIASES, matchScore, prepare, type Prepared } from '../lib/fxSearch';
import { shelfInstruments, type ShelfInst } from '../lib/pluginShelf';
import { clickInstrument } from './PluginsTab';
import { MAIN, decayed, insertSound, parseUsage, recordUse, suggest, type Sound, type Usage, type Why } from '../lib/fxSuggest';
import * as A from '../state/actions';
import { S } from '../state/store';
import { ensurePluginScan, pluginScan, runPluginScan } from '../state/pluginScan';
import { say, setU, U } from '../state/ui';
import { openNotebook } from '../state/notebook';
import { NOTEBOOK_ICON } from './Notebook';
import { FX_ORDER, FXMETA, FxTile, Icon } from '../ui/icons';
import { DeviceIcon, pluginDevice } from '../ui/deviceIcons';
import { pluginThumb } from '../state/pluginThumbs';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

/** What each built-in effect is for, in one line (the tooltip of its row). */
const DESC: Record<BuiltinKind, TranslationKey> = {
  denoise: 'c.picker.desc.denoise', tune: 'c.picker.desc.tune', voice: 'c.picker.desc.voice', vocoder: 'c.picker.desc.vocoder', eq: 'c.picker.desc.eq',
  rider: 'c.picker.desc.rider', deess: 'c.picker.desc.deess', comp: 'c.picker.desc.comp', gate: 'c.picker.desc.gate',
  filter: 'c.picker.desc.filter', fet: 'c.picker.desc.fet', sat: 'c.picker.desc.sat', delay: 'c.picker.desc.delay',
  half: 'c.picker.desc.half', warp: 'c.picker.desc.warp', pump: 'c.picker.desc.pump', chorus: 'c.picker.desc.chorus', phaser: 'c.picker.desc.phaser',
  stereo: 'c.picker.desc.stereo', multiband: 'c.picker.desc.multiband', patina: 'c.picker.desc.patina', bloom: 'c.picker.desc.bloom', build: 'c.picker.desc.build', forge: 'c.picker.desc.forge', contour: 'c.picker.desc.contour', grip: 'c.picker.desc.grip', carve: 'c.picker.desc.carve', crest: 'c.picker.desc.crest', gyre: 'c.picker.desc.gyre', grove: 'c.picker.desc.grove', lyric: 'c.picker.desc.lyric', expanse: 'c.picker.desc.expanse', lens: 'c.picker.desc.lens',
  master: 'c.picker.desc.master', analyzer: 'c.picker.desc.analyzer', chords: 'c.picker.desc.chords', keystone: 'c.picker.desc.keystone', stinRack: 'c.picker.desc.stinRack', reverb: 'c.picker.desc.reverb', limit: 'c.picker.desc.limit', enhance: 'c.picker.desc.enhance',
};

/** Describing words people search by, translated (the plugin names they stand in for are `FX_ALIASES`). */
const KW: Record<BuiltinKind, TranslationKey> = {
  denoise: 'c.picker.kw.denoise', tune: 'c.picker.kw.tune', voice: 'c.picker.kw.voice', vocoder: 'c.picker.kw.vocoder',
  eq: 'c.picker.kw.eq', deess: 'c.picker.kw.deess', rider: 'c.picker.kw.rider', comp: 'c.picker.kw.comp', gate: 'c.picker.kw.gate', filter: 'c.picker.kw.filter',
  fet: 'c.picker.kw.fet', sat: 'c.picker.kw.sat', delay: 'c.picker.kw.delay', half: 'c.picker.kw.half', warp: 'c.picker.kw.warp', pump: 'c.picker.kw.pump',
  chorus: 'c.picker.kw.chorus', phaser: 'c.picker.kw.phaser',
  stereo: 'c.picker.kw.stereo', multiband: 'c.picker.kw.multiband', patina: 'c.picker.kw.patina', bloom: 'c.picker.kw.bloom', build: 'c.picker.kw.build', forge: 'c.picker.kw.forge', contour: 'c.picker.kw.contour', grip: 'c.picker.kw.grip', carve: 'c.picker.kw.carve', crest: 'c.picker.kw.crest', gyre: 'c.picker.kw.gyre', grove: 'c.picker.kw.grove', lyric: 'c.picker.kw.lyric', expanse: 'c.picker.kw.expanse', lens: 'c.picker.kw.lens', master: 'c.picker.kw.master', analyzer: 'c.picker.kw.analyzer', chords: 'c.picker.kw.chords', keystone: 'c.picker.kw.keystone', stinRack: 'c.picker.kw.stinRack',
  reverb: 'c.picker.kw.reverb', limit: 'c.picker.kw.limit', enhance: 'c.picker.kw.enhance',
};

/** The short list: one strong tool for each job (`MAIN`), by what it does. */
const MAIN_GROUPS: { label: TranslationKey; types: BuiltinKind[] }[] = [
  { label: 'c.picker.cat.vocal', types: ['tune', 'deess', 'denoise'] },
  { label: 'c.picker.cat.dyn', types: ['comp', 'limit', 'enhance', 'multiband', 'gate', 'master'] },
  { label: 'c.picker.cat.tone', types: ['eq', 'filter', 'sat'] },
  { label: 'c.picker.cat.space', types: ['reverb', 'delay', 'warp'] },
  { label: 'c.picker.cat.mod', types: ['chorus', 'phaser', 'stereo'] },
];
/** "More": every other built-in once, in category columns (the FET compressor lives inside Compressor). */
const GROUPS: { label: TranslationKey; types: BuiltinKind[] }[] = [
  { label: 'c.picker.cat.dyn', types: ['grip', 'comp', 'gate', 'pump', 'multiband', 'enhance', 'crest', 'limit', 'master'] },
  { label: 'c.picker.cat.tone', types: ['carve', 'forge', 'eq', 'filter', 'sat', 'patina'] },
  { label: 'c.picker.cat.space', types: ['expanse', 'reverb', 'delay', 'half', 'warp', 'grove', 'bloom', 'build'] },
  { label: 'c.picker.cat.mod', types: ['contour', 'gyre', 'chorus', 'phaser'] },
  { label: 'c.picker.cat.vocal', types: ['lyric', 'tune', 'voice', 'vocoder', 'deess', 'rider'] },
  { label: 'c.picker.cat.repair', types: ['denoise'] },
  { label: 'c.picker.cat.image', types: ['lens', 'stereo', 'analyzer'] },
  { label: 'c.picker.cat.learn', types: ['keystone'] },
  { label: 'c.picker.cat.rack', types: ['stinRack'] },
];

const SOUND_LABEL: Record<Exclude<Sound, 'other'>, TranslationKey> = {
  vocal: 'c.picker.sound.vocal', drums: 'c.picker.sound.drums', bass: 'c.picker.sound.bass', piano: 'c.picker.sound.piano',
  guitar: 'c.picker.sound.guitar', synth: 'c.picker.sound.synth', fx: 'c.picker.sound.fx', sample: 'c.picker.sound.sample',
  bus: 'c.picker.sound.bus', master: 'c.picker.sound.master',
};
const soundLabel = (s: Sound) => (s === 'other' ? '' : tr(SOUND_LABEL[s]));

/** A row or tile: a built-in effect, a scanned plugin, a project tool, or (in search) one preset of a built-in. */
/** `base`: a preset row's effect key (usage and pins belong to the effect; plugin keys may hold any character, so it is never parsed out of `key`). */
type Entry = { key: string; base?: string; builtin?: BuiltinKind; plugin?: PluginInfo; tool?: 'notebook' | 'editor' | 'inst'; inst?: ShelfInst; name: string; desc: string; preset?: number; presetName?: string };
/** The key usage and pins are kept under: the effect's, also for one of its preset rows. */
const effectKey = (e: Entry) => e.base ?? e.key;
/** What a list position holds: the entry, and under a suggestion, why it is there. */
type Item = { e: Entry; why?: Why };

// ---- per-user conveniences (best effort, never required)
const LS_USAGE = 'wave.fxpicker.usage', LS_PINS = 'wave.fxpicker.pins', LS_FAV = 'wave.fxpicker.fav', LS_RECENT = 'wave.fxpicker.recent';
const loadJson = (k: string): unknown => { try { return JSON.parse(localStorage.getItem(k) ?? 'null'); } catch { return null; } };
const loadKeys = (k: string): string[] | null => { const v = loadJson(k); return Array.isArray(v) ? v.filter(x => typeof x === 'string') : null; };
const save = (k: string, v: unknown) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch { /* storage unavailable */ } };
/** Usage starts from the old "Recent" list, so suggestions are not blank after the update. */
const firstUsage = (): Usage => {
  const stored = loadJson(LS_USAGE);
  if (stored) return parseUsage(stored);
  const now = Date.now();
  return (loadKeys(LS_RECENT) ?? []).reduceRight<Usage>((u, key) => recordUse(u, 'other', key, now), {});
};
const [usage, setUsage] = createSignal<Usage>(firstUsage());
/** Pins start from the old Favourites. */
const [pins, setPins] = createSignal<string[]>(loadKeys(LS_PINS) ?? loadKeys(LS_FAV) ?? []);
const remember = (sound: Sound, key: string) => { const u = recordUse(usage(), sound, key, Date.now()); setUsage(u); save(LS_USAGE, u); };
const togglePin = (key: string, name: string) => {
  const on = pins().includes(key);
  const p = on ? pins().filter(k => k !== key) : [...pins(), key];
  setPins(p); save(LS_PINS, p);
  say(tr(on ? 'c.picker.unpinned' : 'c.picker.pinned', { name }));
};

/** Project tools that open their own window instead of adding an effect. */
const tools = (): Entry[] => [{ key: 'tool:notebook', tool: 'notebook', name: tr('c.picker.notebook'), desc: tr('c.picker.notebookDesc') }];

/** Usage/pin key of a plugin (VST3 keeps the key it had before LV2/CLAP support). */
const pluginKey = (p: { format: string; cid: string }) => (p.format === 'vst3' ? 'vst:' : p.format + ':') + p.cid;
/** Usage key of an effect on an insert ('fet' counts as the Compressor it is listed under). */
const fxKey = (f: Fx) => (f.type === 'plugin' ? (f.plugin ? pluginKey(f.plugin) : 'plugin') : f.type === 'fet' ? 'comp' : f.type);

/** A built-in's presets as the picker lists them: the Compressor also holds the FET (1176) ones. */
const presetsOf = (t: BuiltinKind) => {
  const one = (k: BuiltinKind) => presetList(S.catalog, k).map((p, i) => ({ name: tName(p.name), type: k, idx: i }));
  return t === 'comp' ? [...one('comp'), ...one('fet').map(p => ({ ...p, name: 'FET · ' + p.name }))] : one(t);
};

/** Opens the picker for an insert (or a chain of a rack on it), anchored at (x, y) — or centred when no point is given (F8). */
export function openFxPicker(insId: Id, x?: number, y?: number, into?: A.IntoChain) {
  setU('fxPicker', { insId, x: x ?? -1, y: y ?? -1, into });
}

export function FxPickerHost() {
  return <Show when={U.fxPicker}>{p => <DialogBoundary name={tr('d.ui.pn.fxPicker')} close={() => setU('fxPicker', null)}><FxPicker insId={p().insId} into={p().into} /></DialogBoundary>}</Show>;
}

const W = 880, H = 560;
/** Presets shown in search results at most (the effect's full list is in the preset column). */
const MAX_PRESET_HITS = 8;

function FxPicker(props: { insId: Id; into?: A.IntoChain }) {
  const [more, setMore] = createSignal(false);
  const [q, setQ] = createSignal('');
  const [focus, setFocus] = createSignal(0);
  const [presetFocus, setPresetFocus] = createSignal(-1); // -1: the list has the keyboard
  let input!: HTMLInputElement, list!: HTMLDivElement;
  const close = () => setU('fxPicker', null);
  onMount(() => { ensurePluginScan(); setTimeout(() => input?.focus(), 0); });

  const ins = () => S.project.inserts.find(i => i.id === props.insId);
  const insName = () => { const m = ins(); return m ? (m.id === 0 ? 'Master' : m.name) : ''; };
  const sound = createMemo(() => insertSound(S.project, props.insId));

  const builtins = createMemo<Entry[]>(() => FX_ORDER.filter(t => t !== 'fet' && !(t === 'stinRack' && props.into) && S.catalog?.types[t]).map(t => ({
    key: t, builtin: t, name: t === 'comp' ? tr('c.picker.compressor') : fxDisplayName(t, tName(S.catalog!.types[t]!.name)), desc: DESC[t] ? tr(DESC[t]) : tr(FXMETA[t].tag),
  })));
  const plugins = createMemo<Entry[]>(() => (pluginScan()?.plugins ?? []).map(p => ({
    key: pluginKey(p), plugin: p, name: p.name,
    desc: p.unsupported ? tr('c.picker.unsupported') : [p.vendor, p.category].filter(Boolean).join(' · '),
  })).sort((a, b) => a.name.localeCompare(b.name)));
  const all = createMemo(() => [...builtins(), ...plugins(), ...tools()]);
  const byKey = createMemo(() => new Map(all().map(e => [e.key, e] as const)));
  /** Why a plugin format is missing on this machine (LV2 without liblilv), shown above the plugin list. */
  const unavailable = () => Object.values(pluginScan()?.unavailable ?? {}).filter((s): s is string => !!s);

  // ---- empty search: Suggested, All effects, Plugins
  const suggested = createMemo<Item[]>(() => {
    // from the short list, and whatever this person uses or pinned
    const mine = (k: string) => (MAIN as readonly string[]).includes(k) || pins().includes(k) || (usage()['*']?.[k]?.n ?? 0) > 0;
    const avail = [...builtins().map(e => e.key).filter(mine), ...plugins().filter(e => !e.plugin!.unsupported).map(e => e.key)];
    return suggest({ sound: sound(), chain: (ins()?.fx ?? []).map(fxKey), available: avail, usage: usage(), pins: pins(), now: Date.now() })
      .map(s => ({ e: byKey().get(s.key)!, why: s.why })).filter(i => i.e);
  });
  const column = (g: { label: TranslationKey; types: BuiltinKind[] }) => ({ label: tr(g.label), items: g.types.map(t => byKey().get(t)).filter((e): e is Entry => !!e) });
  const mainGroups = createMemo(() => MAIN_GROUPS.map(column).filter(g => g.items.length));
  const moreGroups = createMemo(() => (more() ? [
    ...GROUPS.map(g => column({ ...g, types: g.types.filter(t => !MAIN.includes(t)) })).filter(g => g.items.length),
    { label: tr('c.picker.cat.tools'), items: tools() },
  ] : []));
  const groups = createMemo(() => [...mainGroups(), ...moreGroups()]);
  /** Found by the search only: the instruments, and the editor for recordings. */
  const extras = createMemo<Entry[]>(() => {
    const sh = shelfInstruments(S.catalog, null);
    return [...sh.suite, ...sh.builtin].map((it): Entry => ({ key: it.key, tool: 'inst', inst: it, name: it.name, desc: tr('c.picker.instDesc') }))
      .concat({ key: 'tool:editor', tool: 'editor', name: tr('c.picker.editor'), desc: tr('c.picker.editorDesc') });
  });

  // ---- search: one ranked list of effects, plugins and matching presets
  const docs = createMemo(() => new Map<string, Prepared>([...all(), ...extras()].map(e => [e.key, prepare(
    e.builtin ? { name: e.name + ' ' + e.builtin, category: tr(FXMETA[e.builtin].tag), keywords: tr(KW[e.builtin]) + (e.builtin === 'comp' ? ' ' + tr(KW.fet) : ''), aliases: e.builtin === 'comp' ? [...FX_ALIASES.comp, ...FX_ALIASES.fet] : [...FX_ALIASES[e.builtin], ...fxBrandAliases(e.builtin)], desc: e.desc }
      : e.plugin ? { name: e.name, vendor: e.plugin.vendor, category: e.plugin.category, keywords: tr('c.picker.kwVst') }
        : e.inst ? { name: e.name, aliases: e.inst.kind === 'plugin' ? [] : [...(INST_ALIASES[e.inst.inst] ?? []), ...instrumentBrandAliases(e.inst.inst)] }
          : { name: e.name, keywords: tr('c.picker.kwTool'), desc: e.desc, aliases: e.tool === 'editor' ? EDITOR_ALIASES : [] },
  )] as const)));
  /** Each built-in's presets, built once per catalog and language (stable rows for the preset column). */
  const presetCache = createMemo(() => new Map(builtins().map(e => [e.builtin!, presetsOf(e.builtin!)] as const)));
  const presetDocs = createMemo(() => builtins().flatMap(e => presetCache().get(e.builtin!)!.map((p, i) => ({ e: { ...e, key: e.key + '#' + i, base: e.key, preset: i, presetName: p.name } as Entry, doc: prepare({ name: p.name }) }))));
  const useOf = (e: Entry) => decayed(usage()['*']?.[effectKey(e)], Date.now());
  const results = createMemo<Entry[]>(() => {
    const s = q().trim();
    if (!s) return [];
    const hits: [Entry, number][] = [];
    for (const e of [...all(), ...extras()]) { const sc = matchScore(s, docs().get(e.key)!); if (sc >= 0) hits.push([e, sc]); }
    // presets by their own name only, never by a typo (there are hundreds); after an effect that matches as well
    const ph: [Entry, number][] = [];
    for (const p of presetDocs()) { const sc = matchScore(s, p.doc); if (sc >= 0 && sc < 3000) ph.push([p.e, sc + 0.5]); }
    ph.sort((a, b) => a[1] - b[1]);
    hits.push(...ph.slice(0, MAX_PRESET_HITS));
    return hits.sort((a, b) => a[1] - b[1] || useOf(b[0]) - useOf(a[0]) || Number(!!a[0].plugin) - Number(!!b[0].plugin) || a[0].name.localeCompare(b[0].name))
      .map(([e]) => e);
  });

  /** Every focusable position, in reading order. */
  const items = createMemo<Item[]>(() => q().trim() ? results().map(e => ({ e })) : [...suggested(), ...groups().flatMap(g => g.items.map(e => ({ e }))), ...plugins().map(e => ({ e }))]);
  const base = { groups: () => suggested().length, plugins: () => suggested().length + groups().reduce((n, g) => n + g.items.length, 0) };
  effect(() => { q(); setFocus(0); setPresetFocus(-1); });
  const cur = () => items()[Math.min(focus(), items().length - 1)]?.e;
  const curPresets = () => { const e = cur(); return e?.builtin ? presetCache().get(e.builtin) ?? [] : []; };

  const add = (e: Entry | undefined, preset?: number, to = props.insId) => {
    if (!e) return;
    const into = to === props.insId ? props.into : undefined; // dragged onto another strip: onto that insert
    if (e.tool === 'notebook') { openNotebook(); close(); return; }
    if (e.inst) { clickInstrument(e.inst, { x: window.innerWidth / 2, y: window.innerHeight / 3 }); close(); return; }
    if (e.tool === 'editor') {
      const clips = S.project.clips.filter(c => c.kind === 'audio'), c = clips.find(x => U.sel.includes(x.id)) ?? clips[0];
      if (c) { A.openEditor(c.id); close(); } else say(tr('c.picker.editorNone'));
      return;
    }
    if (e.builtin) { const p = preset != null ? presetCache().get(e.builtin)?.[preset] : undefined; A.addFx(to, p?.type ?? e.builtin, p?.idx, into); }
    else if (e.plugin) { if (!A.addPlugin(to, e.plugin, into)) return; }
    remember(insertSound(S.project, to), e.builtin ?? e.key);
    close();
  };
  const addItem = (i: number) => { const e = items()[i]?.e; add(e, e?.preset); };

  // ---- keyboard: arrows move by what is on screen (tiles, columns, rows)
  const rect = (i: number) => list?.querySelector(`[data-i="${i}"]`)?.getBoundingClientRect();
  const step = (dx: number, dy: number) => {
    const r = rect(focus()); if (!r) return focus();
    const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
    let best = focus(), bestD = Infinity;
    for (let i = 0; i < items().length; i++) {
      if (i === focus()) continue;
      const t = rect(i); if (!t) continue;
      const tx = t.left + t.width / 2, ty = t.top + t.height / 2;
      const along = dx ? (tx - cx) * dx : (ty - cy) * dy;
      if (along < 4) continue;
      const d = along + 3 * (dx ? Math.abs(ty - cy) : Math.abs(tx - cx));
      if (d < bestD) { bestD = d; best = i; }
    }
    return best;
  };
  const keep = (i: number) => { setFocus(i); queueMicrotask(() => list?.querySelector(`[data-i="${i}"]`)?.scrollIntoView({ block: 'nearest' })); };
  const onKey = (e: KeyboardEvent) => {
    e.stopPropagation();
    const n = items().length;
    if (e.key === 'Escape') { e.preventDefault(); if (presetFocus() >= 0) return setPresetFocus(-1); if (q()) return setQ(''); return close(); }
    // Alt+1…6: add a suggestion without moving to it
    if (e.altKey && /^Digit[1-9]$/.test(e.code) && !q().trim()) {
      const i = Number(e.code.slice(5)) - 1;
      if (i < suggested().length) { e.preventDefault(); addItem(i); }
      return;
    }
    // Alt+P: pin or unpin the focused effect (right-click does the same)
    if (e.altKey && e.code === 'KeyP') { e.preventDefault(); return pin(cur()); }
    if (presetFocus() >= 0) {
      const np = curPresets().length;
      if (e.key === 'ArrowDown') { e.preventDefault(); setPresetFocus(Math.min(np - 1, presetFocus() + 1)); }
      else if (e.key === 'ArrowUp') { e.preventDefault(); setPresetFocus(Math.max(0, presetFocus() - 1)); }
      else if (e.key === 'ArrowLeft') { e.preventDefault(); setPresetFocus(-1); }
      else if (e.key === 'Enter') { e.preventDefault(); add(cur(), presetFocus()); }
      return;
    }
    if (!n) return;
    if (e.key === 'ArrowRight') {
      if (q() && input.selectionStart !== input.value.length) return; // moving the caret in the search text
      e.preventDefault();
      const next = step(1, 0);
      // nothing further right: step into the preset column
      if (next === focus() && curPresets().length) return setPresetFocus(Math.max(0, cur()?.preset ?? 0));
      keep(next);
    } else if (e.key === 'ArrowLeft') {
      if (q() && input.selectionStart !== 0) return;
      e.preventDefault(); keep(step(-1, 0));
    } else if (e.key === 'ArrowDown') { e.preventDefault(); keep(step(0, 1)); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); keep(step(0, -1)); }
    else if (e.key === 'Enter') {
      e.preventDefault();
      if (e.shiftKey && curPresets().length) setPresetFocus(Math.max(0, cur()?.preset ?? 0)); else addItem(focus());
    } else if (e.key === 'Tab') e.preventDefault(); // focus stays in the search field
  };

  // ---- drag a row onto a mixer strip / the effect rack
  const [drag, setDrag] = createSignal<{ e: Entry; x: number; y: number; over: Id | null } | null>(null);
  const insAt = (x: number, y: number): Id | null => {
    const el = document.elementFromPoint(x, y)?.closest('[data-ins]') as HTMLElement | null;
    return el ? Number(el.dataset.ins) : null;
  };
  const down = (ev: PointerEvent, i: number) => {
    if (ev.button !== 0) return;
    const e = items()[i].e;
    setFocus(i); setPresetFocus(-1);
    const x0 = ev.clientX, y0 = ev.clientY;
    let dragging = false;
    const mv = (m: PointerEvent) => {
      if (!dragging && Math.hypot(m.clientX - x0, m.clientY - y0) < 6) return;
      dragging = true;
      setDrag({ e, x: m.clientX, y: m.clientY, over: insAt(m.clientX, m.clientY) });
    };
    const up = (u: PointerEvent) => {
      window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up);
      // find the drop target while the picker is still click-through, then end the drag
      const target = dragging ? insAt(u.clientX, u.clientY) : null;
      setDrag(null);
      if (!dragging) return add(e, e.preset);
      if (e.tool || target == null) return;
      add(e, e.preset, target);
    };
    window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
  };
  onCleanup(() => setDrag(null));
  const pin = (e: Entry | undefined) => { if (e && !e.tool) togglePin(effectKey(e), e.name); };

  // centred over the app, like the command palette: wherever it was opened from it is in the same
  // place and never cut by a window edge
  const pos = () => {
    const vw = window.innerWidth, vh = window.innerHeight, m = 12;
    const w = Math.min(W, vw - 2 * m), h = Math.min(H, vh - 2 * m);
    return { left: (vw - w) / 2, top: Math.max(m, (vh - h) / 2.4), w, h };
  };

  const whyText = (w: Why | undefined) => {
    if (!w) return '';
    const s = soundLabel(sound());
    switch (w.kind) {
      case 'pinned': return tr('c.picker.why.pinned');
      case 'sound': return tr('c.picker.why.sound', { n: w.n, sound: s });
      case 'often': return tr('c.picker.why.often', { n: w.n });
      case 'after': return tr('c.picker.why.after', { fx: byKey().get(w.key)?.name ?? '' });
      case 'common': return s ? tr('c.picker.why.common', { sound: s }) : tr('c.picker.why.start');
    }
  };
  const tip = (e: Entry) => e.plugin?.unsupported ? tr('c.picker.unsupportedTip', { why: e.plugin.unsupported })
    : (e.desc ? e.desc + '\n' : '') + (e.tool ? tr('c.picker.tipOpen') : tr('c.picker.tipAdd'));
  /** The props every focusable row and tile shares. */
  const row = (i: number, e: Entry) => ({
    'data-i': i,
    title: tip(e),
    onPointerDown: (ev: PointerEvent) => down(ev, i),
    onPointerEnter: () => presetFocus() < 0 && setFocus(i),
    onContextMenu: (ev: MouseEvent) => { ev.preventDefault(); pin(e); },
  });
  const isPinned = (e: Entry) => pins().includes(e.key);
  const Columns = (p: { list: () => { label: string; items: Entry[] }[]; from: () => number }) => (
                <div class="fxp-cols">
                  <For each={p.list()}>
                    {(g, gi) => (
                      <div class="fxp-grp">
                        <div class="fxp-gn">{g.label}</div>
                        <For each={g.items}>
                          {(e, j) => {
                            const i = () => p.from() + p.list().slice(0, gi()).reduce((n, x) => n + x.items.length, 0) + j();
                            return (
                              <div class={['fxp-li', { focus: focus() === i() && presetFocus() < 0 }]} {...row(i(), e)}>
                                <EntryIcon e={e} size={18} /><span class="ell">{e.name}</span>
                                <Show when={isPinned(e)}><PinMark /></Show>
                              </div>
                            );
                          }}
                        </For>
                      </div>
                    )}
                  </For>
                </div>
  );

  return (
    <div class="fxpick-veil" style={{ 'pointer-events': drag() ? 'none' : 'auto' }} onPointerDown={close}>
      <div class="fxpick" aria-label={tr('d.ui.pn.fxPicker')} ref={el => modal(el, { close })} style={{ left: pos().left + 'px', top: pos().top + 'px', width: pos().w + 'px', height: pos().h + 'px', 'pointer-events': drag() ? 'none' : 'auto', opacity: drag() ? 0.35 : 1 }}
        onPointerDown={e => e.stopPropagation()}>
        <div class="fxp-hd">
          <span class="fxp-search">
            <Icon d="M10.5 18a7.5 7.5 0 1 1 0-15 7.5 7.5 0 0 1 0 15z M21 21l-5.2-5.2" size={14} />
            <input title={tr('u.search')} ref={input} data-autofocus placeholder={tr('c.picker.search')} value={q()} onInput={e => setQ(e.currentTarget.value)} onKeyDown={onKey} spellcheck="false" aria-label={tr('c.picker.search')} />
            <Show when={q()}><button class="fxp-clear" title={tr('c.picker.clear') + '\n' + tr('u.clear')} onClick={() => { setQ(''); input.focus(); }}>×</button></Show>
          </span>
          <span class="fxp-dest">{tr('c.picker.to')} <b>{insName()}</b></span>
          <button class="fxp-x" onClick={close} title={tr('c.fx.close') + '\n' + tr('u.close')}>×</button>
        </div>
        <div class="fxp-body">
          <div class="fxp-main" ref={list}>
            <Show when={q().trim()} fallback={
              <>
                <Show when={suggested().length}>
                  <div class="fxp-h">{tr('c.picker.suggested')}<Show when={soundLabel(sound())}><span> · {soundLabel(sound())}</span></Show></div>
                  <div class="fxp-sug">
                    <For each={suggested()}>
                      {(it, i) => (
                        <div class={['fxp-s', { focus: focus() === i() && presetFocus() < 0 }]} {...row(i(), it.e)}>
                          <Show when={i() < 9}><span class="fxp-k">{i() + 1}</span></Show>
                          <EntryIcon e={it.e} size={34} />
                          <span class="fxp-sn ell">{it.e.name}</span>
                          <span class={['fxp-why ell', { pin: it.why?.kind === 'pinned' }]}>{whyText(it.why)}</span>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
                <div class="fxp-h">{tr('c.picker.mainFx')}</div>
                <Columns list={mainGroups} from={base.groups} />
                <button class="fxp-more" aria-expanded={more() ? 'true' : 'false'} title={tr('c.picker.moreTip')} onClick={() => { setMore(!more()); input.focus(); }} data-fx-more>
                  {tr(more() ? 'c.picker.less' : 'c.picker.more', { n: builtins().filter(e => !MAIN.includes(e.builtin!)).length })}
                </button>
                <Columns list={moreGroups} from={() => base.groups() + mainGroups().reduce((n, g) => n + g.items.length, 0)} />
                <div class="fxp-h">
                  {tr('c.picker.cat.vst')}<Show when={pluginScan()}><span> · {plugins().length}</span></Show>
                  <span class="grow" />
                  <button class="fxp-link" disabled={!pluginScan()} title={tr('d.set.rescan.tip')} onClick={() => void runPluginScan(true)}>{tr('d.set.rescan')}</button>
                </div>
                <For each={unavailable()}>{s => <div class="fxp-note" title={s}>{s}</div>}</For>
                <Show when={pluginScan()} fallback={<div class="fxp-note">{tr('c.picker.scanning')}</div>}>
                  <Show when={plugins().length} fallback={<div class="fxp-note">{tr('c.picker.noPlugins')}</div>}>
                    <div class="fxp-plugs">
                      <For each={plugins()}>
                        {(e, j) => (
                          <div class={['fxp-li', { focus: focus() === base.plugins() + j() && presetFocus() < 0, off: !!e.plugin?.unsupported }]} {...row(base.plugins() + j(), e)}>
                            <EntryIcon e={e} size={18} /><span class="ell">{e.name}</span>
                            <Show when={isPinned(e)}><PinMark /></Show>
                            <span class="fxp-ctx ell">{e.plugin!.vendor}</span>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </Show>
              </>
            }>
              <For each={results()} fallback={<div class="fxp-empty">{tr('c.picker.noMatch')}</div>}>
                {(e, i) => (
                  <div class={['fxp-row', { focus: focus() === i() && presetFocus() < 0, off: !!e.plugin?.unsupported }]} {...row(i(), e)}>
                    <EntryIcon e={e} size={22} />
                    <Show when={e.presetName != null} fallback={<span class="fxp-rn ell">{e.name}</span>}>
                      <span class="fxp-rn ell"><span class="fxp-of">{e.name} ›</span> {e.presetName}</span>
                    </Show>
                    <span class="fxp-ctx ell">{e.presetName != null ? tr('c.picker.preset')
                      : e.plugin ? [e.plugin.vendor, PLUGIN_FORMAT_LABEL[e.plugin.format]].filter(Boolean).join(' · ')
                        : e.builtin ? tr(FXMETA[e.builtin].tag) : ''}</span>
                    <Show when={isPinned(e)}><PinMark /></Show>
                    <span class="grow" />
                    <Show when={e.presetName == null && (usage()['*']?.[e.builtin ?? e.key]?.n ?? 0) >= 2}>
                      <span class="fxp-ctx">{tr('c.picker.why.often', { n: usage()['*']![e.builtin ?? e.key].n })}</span>
                    </Show>
                  </div>
                )}
              </For>
            </Show>
          </div>
          <aside class="fxp-presets">
            <Show when={cur()} fallback={<div class="fxp-empty">—</div>}>
              {e => (
                <>
                  <div class="fxp-ph">
                    <EntryIcon e={e()} size={22} />
                    <span class="ell">{e().name}</span>
                  </div>
                  <Show when={e().plugin}>{pl => <PluginThumb plugin={pl()} />}</Show>
                  <Show when={curPresets().length} fallback={<div class="fxp-note">{e().plugin?.unsupported ? tr('c.picker.unsupportedTip', { why: e().plugin!.unsupported! }) : e().plugin ? tr('c.picker.pluginPresets') : e().tool ? e().desc : tr('c.picker.noPresets')}</div>}>
                    <div class="fxp-plabel">{tr('c.picker.addWithPreset')}</div>
                    <For each={curPresets()}>
                      {(p, pi) => (
                        <button title={tr('u.presetPick')} class={['fxp-pi', { focus: presetFocus() === pi(), hit: presetFocus() < 0 && e().preset === pi() }]} onClick={() => add(e(), pi())} onPointerEnter={() => setPresetFocus(pi())} onPointerLeave={() => setPresetFocus(-1)}>
                          <span class="ell">{p.name}</span>{pi() === 0 && <span class="fxp-def">{tr('c.picker.default')}</span>}
                        </button>
                      )}
                    </For>
                  </Show>
                </>
              )}
            </Show>
          </aside>
        </div>
        <div class="fxp-ft">
          <Show when={!q().trim() && suggested().length}><span><kbd>Alt</kbd>+<kbd>1</kbd>…<kbd>{Math.min(9, suggested().length)}</kbd> {tr('c.picker.kSuggest')}</span></Show>
          <span><kbd>↑↓←→</kbd> {tr('c.picker.kSelect')}</span><span><kbd>Enter</kbd> {tr('c.picker.kAdd')}</span><span><kbd>⇧ Enter</kbd> {tr('c.picker.kPresets')}</span>
          <span class="grow" /><span><kbd>Alt</kbd>+<kbd>P</kbd> / {tr('c.picker.kPin')}</span>
        </div>
      </div>
      <Show when={drag()}>
        {d => (
          <div class="fxp-ghost" style={{ left: d().x + 12 + 'px', top: d().y + 8 + 'px' }}>
            <EntryIcon e={d().e} size={20} />
            <span>{d().e.presetName != null ? d().e.name + ' › ' + d().e.presetName : d().e.name}</span>
            <span class="to">{d().over != null ? '→ ' + (d().over === 0 ? 'Master' : S.project.inserts.find(i => i.id === d().over)?.name ?? '') : tr('c.picker.dropHere')}</span>
          </div>
        )}
      </Show>
    </div>
  );
}

/** Marks an effect pinned to Suggested. */
function PinMark() {
  return <span class="fxp-pin" title={tr('c.picker.why.pinned')}><Icon d="M9 4h6l-1 5 3 3v2H7v-2l3-3z M12 14v6" size={11} /></span>;
}

/** A picker entry's icon: a built-in effect's artwork, a plugin's outline, the Notebook's tile. */
function EntryIcon(p: { e: Entry; size: number }) {
  return (
    <Show when={p.e.builtin} fallback={
      <Show when={p.e.plugin} fallback={
        <span style={{ display: "inline-flex", color: "var(--blue-hi)" }}><Icon d={NOTEBOOK_ICON} size={p.size} /></span>
      }>{pl => <DeviceIcon d={pluginDevice(pl(), false)} size={p.size} />}</Show>
    }>{b => <FxTile type={b()} size={p.size} />}</Show>
  );
}

/** The plugin's own picture (VST3 only), big enough to recognize; nothing when it has none. */
function PluginThumb(p: { plugin: PluginInfo }) {
  const [src, setSrc] = createSignal<string | null>(null);
  effect(() => {
    const pl = p.plugin;
    setSrc(null);
    let live = true;
    void pluginThumb(pl).then(v => { if (live) setSrc(v); });
    onCleanup(() => { live = false; });
  });
  return <Show when={src()}>{u => <img class="fxp-thumb" src={u()} alt="" onError={() => setSrc(null)} />}</Show>;
}
