// Chop, the suite sampler, on a sampler channel (`chop` on the channel; the engine side is
// crates/engine/src/dsp/suite/cstudio.rs): its values, presets, mode and "Restore original sound".
import type { Channel, ChopMemory, ChopMulti, ChopPartSet, ChopState, ChopStream, Id, ParamDef, SuiteInstCatalog } from '../api/types';
import { t } from './i18n';

type Sample = Extract<Channel, { kind: 'sample' }>;

export const chopCatalog = (cat: { chop?: SuiteInstCatalog } | null | undefined) => cat?.chop ?? null;

/** The channel's Chop state, if Chop is on it. */
export const chopOf = (c: Channel): ChopState | null => (c.kind === 'sample' ? c.chop ?? null : null);

/** A row's value: the channel's own, else its default. */
export function stateValue(v: { params: Record<string, number> }, d: ParamDef): number {
  const x = v.params[d.id];
  return x == null || !Number.isFinite(x) ? d.def : Math.min(d.max, Math.max(d.min, d.options ? Math.round(x) : x));
}

/** Modes: Slice 0, Multi 1, Classic 2, Loop 3, Vocal 4 (chop/params.rs). */
export const MODE_CLASSIC = 2, MODE_MULTI = 1, MODE_VOCAL = 4;
/** Rows Classic reads on top of the sampler (cstudio.rs `CLASSIC_ROWS`). */
const CLASSIC_ROWS = ['start', 'pitch', 'tune', 'snap', 'trigger', 'tone', 'era', 'gain', 'pan', 'formant'];

/** Whether `v` plays a Chop instance (cstudio.rs `is_full`); false: the channel's own sampler path. */
export function chopFull(cat: SuiteInstCatalog, v: ChopState): boolean {
  const def = (id: string) => cat.params.find(d => d.id === id);
  const m = def('mode'), mode = m ? stateValue(v, m) : 0;
  if (mode === MODE_MULTI && hasMap(v)) return true;
  if (mode !== MODE_CLASSIC && mode !== MODE_MULTI) return true;
  return CLASSIC_ROWS.some(id => { const d = def(id); return !!d && stateValue(v, d) !== d.def; });
}

export function withChop(c: Channel, v: ChopState | null): Channel {
  if (c.kind !== 'sample') return c;
  const n: Sample = { ...c };
  if (v) n.chop = v; else delete n.chop;
  return n;
}

/** Whether `v` holds a Multi zone map (made by auto-sampling); Multi plays it, the other modes keep it. */
export const hasMap = (v: ChopState) => !!v.multi && (!!v.multi.sfz.trim() || !!v.multi.parts?.some(p => p.sfz.trim()));
/** The zone map, kept through row and preset changes. */
const keepMap = (v: ChopState | null) => (v?.multi ? { multi: v.multi } : {});

export const withChopParam = (c: Channel, id: string, x: number) => { const v = chopOf(c); return v ? withChop(c, { params: { ...v.params, [id]: x }, ...keepMap(v) }) : c; };

/** Factory preset `i` (its overrides on the defaults, as cstudio.rs `load_preset` saves them). */
export function withChopPreset(cat: SuiteInstCatalog, c: Channel, i: number): Channel {
  const p = cat.presets[i];
  if (!p) return c;
  const params: Record<string, number> = {};
  for (const d of cat.params) { const x = p.params[d.id]; if (x != null && x !== d.def) params[d.id] = x; }
  return withChop(c, { params, preset: i, ...keepMap(chopOf(c)) });
}

/** The factory instrument preset `i` plays (Felt Keys, Choir Ahh, Dusty Keys), if it plays one (`SuiteInstCatalog.kits`). */
export const kitOf = (cat: SuiteInstCatalog, i: number) => cat.kits?.find(k => k.preset === i) ?? null;

/** Whether a Chop state's zone map is a factory instrument's (`multi.from` its name). */
export const isKitMap = (cat: SuiteInstCatalog, v: ChopState | null | undefined) => !!v?.multi?.from && !!cat.kits?.some(k => k.name === v.multi!.from);

/** Factory preset `i` with its instrument: the preset's values, the instrument's map (`multi` as `chopKitLoad` answered it,
 *  one part); the channel's own recording stays. */
export function withChopKitPreset(cat: SuiteInstCatalog, c: Channel, i: number, multi: ChopMulti): Channel {
  const v = chopOf(withChopPreset(cat, c, i));
  return v ? withChop(c, { params: v.params, preset: i, multi }) : c;
}

/** The key the first slice is on (chop/data.rs `base_key`). */
export const CHOP_FIRST_KEY = 36;

/**
 * Chop put on a sampler channel that has none: Slice mode, the first preset. Its root becomes the first slice's key, so
 * a hit placed on the grid plays a slice: a short recording has none as high as the sampler's middle C.
 */
export const withChopOn = (cat: SuiteInstCatalog, c: Channel): Channel => {
  const on = withChopPreset(cat, c, 0);
  return on === c ? c : { ...on, root: CHOP_FIRST_KEY };
};

/** Instrument channels that can be auto-sampled into a Chop Multi (anything that plays notes with its own sound). */
export const canAutoSample = (c: Channel) =>
  !c.frozen && !c.midiOut && (c.kind === 'synth' || c.kind === 'hybrid' || c.kind === 'keys' || c.kind === 'musicbox' || c.kind === 'resonator' || c.kind === 'plugin');

/** The auto-sampler's starting plan: two octaves either side of C4, every minor third, three velocity layers. */
export const AUTO_SAMPLE_DEFAULT = { lo: 36, hi: 96, step: 3, layers: 3, rr: 1, hold: 3, tail: 2 };

/** How many takes a plan makes (the engine refuses more than 1024). */
export function autoSampleTakes(s: { lo: number; hi: number; step: number; layers: number; rr: number }): number {
  if (!(s.step >= 1) || s.hi < s.lo) return 0;
  return (Math.floor((s.hi - s.lo) / s.step) + 1) * s.layers * s.rr;
}

/** The channel with its zone map's Stream mode or Purge changed (the map itself kept). */
export function withChopMulti(c: Channel, patch: { stream?: ChopStream; purge?: boolean }): Channel {
  const v = chopOf(c);
  if (!v?.multi) return c;
  const m: ChopMulti = { ...v.multi, ...patch };
  // the engine saves the defaults as nothing (an old map stays as it was)
  if (m.stream === 'auto') delete m.stream;
  if (!m.purge) delete m.purge;
  return withChop(c, { ...v, multi: m });
}

/** Stream mode choices, in the Multi page's order. */
export const CHOP_STREAMS: ChopStream[] = ['auto', 'on', 'off'];
export const chopStream = (v: ChopState | null): ChopStream => v?.multi?.stream ?? 'auto';

/** The zone map's zones as Purge reads them (sfz.rs: a region inherits its `<global>`, `<master>` and `<group>`
 *  opcodes; `key=` sets both ends): the project source each plays and its key range. */
export function mapZones(sfz: string): { src: number; lo: number; hi: number }[] {
  const out: { src: number; lo: number; hi: number }[] = [];
  const NOTE: Record<string, number> = { c: 0, d: 2, e: 4, f: 5, g: 7, a: 9, b: 11 };
  const key = (x: string) => {
    if (/^-?\d+$/.test(x)) return +x;
    const m = /^([a-g])(#|b)?(-?\d+)$/i.exec(x);
    return m ? NOTE[m[1].toLowerCase()] + (m[2] === '#' ? 1 : m[2] === 'b' ? -1 : 0) + 12 * (+m[3] + 1) : NaN;
  };
  let level: Record<string, string>[] = [{}, {}, {}];
  let region: Record<string, string> | null = null;
  const flush = () => {
    if (!region) return;
    const o = { ...level[0], ...level[1], ...level[2], ...region };
    const src = /^src(\d+)$/.exec(o.sample ?? '');
    const both = o.key != null ? key(o.key) : NaN;
    const lo = o.lokey != null ? key(o.lokey) : Number.isNaN(both) ? 0 : both;
    const hi = o.hikey != null ? key(o.hikey) : Number.isNaN(both) ? 127 : both;
    if (src && !Number.isNaN(lo) && !Number.isNaN(hi)) out.push({ src: +src[1], lo: Math.max(0, lo), hi: Math.min(127, hi) });
    region = null;
  };
  for (const tok of sfz.replace(/\/\/[^\n]*/g, ' ').split(/\s+/).filter(Boolean)) {
    const head = /^<(\w+)>$/.exec(tok);
    if (head) {
      flush();
      const h = head[1].toLowerCase();
      if (h === 'global') level = [{}, {}, {}];
      else if (h === 'master') level = [level[0], {}, {}];
      else if (h === 'group') level = [level[0], level[1], {}];
      else if (h === 'region') region = {};
      continue;
    }
    const eq = tok.indexOf('=');
    if (eq <= 0) continue;
    const target = region ?? level[2];
    target[tok.slice(0, eq).toLowerCase()] = tok.slice(eq + 1);
  }
  flush();
  return out;
}

/** The keys channel `c` plays in the song (cstudio.rs `song_keys`, what Purge keeps): every note of its patterns (muted
 *  ones too), an arpeggio's octaves above them, inside the channel's key range. */
export function songKeys(patterns: { notes: { ch: Id; p?: number }[] }[], c: Channel): boolean[] {
  const k = Array<boolean>(128).fill(false);
  const f = c.func;
  const octaves = f && f.arp.mode !== 0 ? Math.min(4, Math.max(1, f.arp.range)) : 1;
  const lo = f?.keyLo ?? 0, hi = f?.keyHi ?? 127;
  for (const n of patterns.flatMap(p => p.notes)) {
    if (n.ch !== c.id) continue;
    const key = n.p ?? c.root;
    for (let o = 0; o < octaves; o++) {
      const x = key + 12 * o;
      if (x <= 127 && x >= lo && x <= hi) k[x] = true;
    }
  }
  return k;
}

/** Bytes as a producer reads them: "840 KB", "48.2 MB", "1.92 GB". */
export function fmtBytes(n: number): string {
  if (n < 1e6) return Math.max(0, Math.round(n / 1e3)) + ' KB';
  if (n < 1e9) return (n / 1e6).toFixed(n < 1e7 ? 2 : 1) + ' MB';
  return (n / 1e9).toFixed(2) + ' GB';
}

/** The memory line: "48.2 MB in RAM · 1.92 GB streamed from disk · 6 of 10 recordings purged · no dropouts". */
export function memoryLine(m: ChopMemory): string {
  const parts = [t('c.chop.mem.ram', { size: fmtBytes(m.ram) })];
  if (m.disk > 0) parts.push(t('c.chop.mem.disk', { size: fmtBytes(m.disk) }));
  else if (m.full > m.ram) parts.push(t('c.chop.mem.whole', { size: fmtBytes(m.full) }));
  if (m.purged > 0) parts.push(t('c.chop.mem.purged', { n: m.purged, total: m.samples }));
  if (m.streamed > 0) parts.push(m.underruns > 0 ? t('c.chop.mem.dropouts', { n: m.underruns }) : t('c.chop.mem.noDropouts'));
  if (m.writing > 0) parts.push(t('c.chop.mem.writing', { n: m.writing }));
  return parts.join(' · ');
}
// ------------------------------------------------------------------ Multi's zone map (SFZ) and parts

/** One SFZ opcode, in the order the map holds it. */
export type SfzOp = [string, string];
/** A header (`<region>`, `<group>`…, or '' for opcodes before any header) with its opcodes, or a line kept as written
 *  (a comment, a `#define`). */
export type SfzItem = { h: string; ops: SfzOp[] } | { raw: string };
export interface SfzDoc { items: SfzItem[] }

const isHead = (x: SfzItem): x is { h: string; ops: SfzOp[] } => 'h' in x;

/** Where the next `<header>` or `opcode=` starts in `s` (sfz.rs `next_token_start`). */
function nextToken(s: string): number {
  for (let i = 0; i < s.length; i++) {
    if (s[i] === '<') return i;
    if (/\s/.test(s[i])) {
      let j = i;
      while (j < s.length && /\s/.test(s[j])) j++;
      let k = j;
      while (k < s.length && !/[\s=<]/.test(s[k])) k++;
      if (k > j && s[k] === '=') return i;
      i = k - 1;
    }
  }
  return s.length;
}

/** The map as headers and opcodes, the way the engine reads it (sfz.rs `tokenize`), keeping comments and `#` lines. */
export function parseSfz(text: string): SfzDoc {
  const items: SfzItem[] = [];
  let cur: { h: string; ops: SfzOp[] } | null = null;
  for (const line of text.split(/\r?\n/)) {
    const ci = line.indexOf('//');
    let code = ci >= 0 ? line.slice(0, ci) : line;
    const comment = ci >= 0 ? line.slice(ci).trim() : '';
    if (code.trim().startsWith('#')) { items.push({ raw: line.trim() }); continue; }
    for (;;) {
      code = code.trimStart();
      if (!code) break;
      if (code[0] === '<') {
        const end = code.indexOf('>');
        if (end < 0) break;
        cur = { h: code.slice(1, end).trim().toLowerCase(), ops: [] };
        items.push(cur);
        code = code.slice(end + 1);
        continue;
      }
      const eq = code.indexOf('=');
      if (eq < 0) break;
      const name = code.slice(0, eq).trim();
      if (!name || /\s/.test(name)) { const w = code.search(/\s/); if (w < 0) break; code = code.slice(w); continue; }
      const after = code.slice(eq + 1), stop = nextToken(after), raw = after.slice(0, stop).trim();
      const value = name.toLowerCase() === 'sample' ? raw : (raw.split(/\s+/)[0] ?? '');
      if (!cur) { cur = { h: '', ops: [] }; items.push(cur); }
      cur.ops.push([name.toLowerCase(), value]);
      code = after.slice(stop);
    }
    if (comment) items.push({ raw: comment });
  }
  return { items };
}

/** The map as text: one header per line with its opcodes, comments and `#` lines kept. Nothing but zones: '' (no map). */
export function writeSfz(doc: SfzDoc): string {
  if (!zonesOf(doc).length) return '';
  return doc.items.map(x => isHead(x) ? [x.h ? `<${x.h}>` : '', ...x.ops.map(([k, v]) => `${k}=${v}`)].filter(Boolean).join(' ') : x.raw)
    .filter(l => l.length).join('\n') + '\n';
}

/** A note name or number as the engine reads it (sfz.rs `parse_key`): c4 = 60. */
export function sfzKey(s: string | undefined): number | null {
  if (s == null) return null;
  const v = s.trim();
  if (/^-?\d+$/.test(v)) { const n = +v; return n >= 0 && n <= 127 ? n : null; }
  const m = /^([a-gA-G])(#|b(?=-?\d))?(-?\d+)$/.exec(v);
  if (!m) return null;
  const base = [0, 2, 4, 5, 7, 9, 11]['cdefgab'.indexOf(m[1].toLowerCase())];
  const k = (+m[3] + 1) * 12 + base + (m[2] === '#' ? 1 : m[2] === 'b' ? -1 : 0);
  return k >= 0 && k <= 127 ? k : null;
}

/** One zone of the map: the `<region>` (its index in `items`), its own opcodes and what it plays with what it inherits
 *  (`<global>`, `<master>`, `<group>`), and the key offset `<control>` sets. */
export interface SfzZone { item: number; own: Record<string, string>; eff: Record<string, string>; keyOffset: number }

/** The zones in map order, each with its inherited opcodes (the engine's header rules: a new `<global>` clears master
 *  and group, a new `<master>` clears group). */
export function zonesOf(doc: SfzDoc): SfzZone[] {
  const out: SfzZone[] = [];
  let g: Record<string, string> = {}, m: Record<string, string> = {}, gr: Record<string, string> = {};
  let off = 0, oct = 0, level = '';
  const into = (r: Record<string, string>, ops: SfzOp[]) => { for (const [k, v] of ops) r[k] = v; };
  doc.items.forEach((x, i) => {
    if (!isHead(x)) return;
    switch (x.h) {
      case 'control':
        for (const [k, v] of x.ops) { if (k === 'note_offset') off = +v || 0; if (k === 'octave_offset') oct = +v || 0; }
        level = 'control'; return;
      case 'global': g = {}; m = {}; gr = {}; into(g, x.ops); level = 'global'; return;
      case 'master': m = {}; gr = {}; into(m, x.ops); level = 'master'; return;
      case 'group': gr = {}; into(gr, x.ops); level = 'group'; return;
      case '': if (level === '') into(g, x.ops); return;
      case 'region': {
        const own: Record<string, string> = {};
        into(own, x.ops);
        out.push({ item: i, own, eff: { ...g, ...m, ...gr, ...own }, keyOffset: off + 12 * oct });
        return;
      }
      default: level = 'skip';
    }
  });
  return out;
}

/** A zone's map as the editor shows it (the engine's defaults where the map says nothing). */
export interface ZoneView {
  lokey: number; hikey: number; lovel: number; hivel: number; root: number;
  tune: number; volume: number; pan: number; loop: boolean; seqLength: number; seqPosition: number; release: boolean;
  xfinLovel: number; xfinHivel: number; xfoutLovel: number; xfoutHivel: number;
  xfinLokey: number; xfinHikey: number; xfoutLokey: number; xfoutHikey: number;
  /** The project source it plays (`src<id>`), or null for anything else. */
  source: number | null;
}

const num = (s: string | undefined, d: number) => { const x = s == null ? NaN : parseFloat(s); return Number.isFinite(x) ? x : d; };

export function zoneView(z: SfzZone): ZoneView {
  const e = z.eff;
  const key = (name: string, d: number) => { const k = sfzKey(e[name]); return k == null ? d : Math.max(0, Math.min(127, k + z.keyOffset)); };
  const one = sfzKey(e.key), oneKey = one == null ? null : one + z.keyOffset;
  const lokey = key('lokey', oneKey ?? 0), hikey = key('hikey', oneKey ?? 127);
  const vel = (name: string, d: number) => Math.max(0, Math.min(127, Math.round(num(e[name], d))));
  const src = /^src(\d+)$/.exec(e.sample ?? '');
  return {
    lokey, hikey, lovel: vel('lovel', 0), hivel: vel('hivel', 127), root: key('pitch_keycenter', oneKey ?? 60),
    tune: num(e.tune ?? e.pitch, 0), volume: num(e.volume ?? e.gain, 0), pan: num(e.pan, 0),
    loop: ['loop_continuous', 'loop_sustain', 'loop_release'].includes(e.loop_mode ?? e.loopmode ?? ''),
    seqLength: Math.max(1, Math.round(num(e.seq_length, 1))), seqPosition: Math.max(1, Math.round(num(e.seq_position, 1))),
    release: e.trigger === 'release' || e.trigger === 'release_key',
    xfinLovel: vel('xfin_lovel', 0), xfinHivel: vel('xfin_hivel', 0), xfoutLovel: vel('xfout_lovel', 127), xfoutHivel: vel('xfout_hivel', 127),
    xfinLokey: key('xfin_lokey', 0), xfinHikey: key('xfin_hikey', 0), xfoutLokey: key('xfout_lokey', 127), xfoutHikey: key('xfout_hikey', 127),
    source: src ? +src[1] : null,
  };
}

/** What an edit sets on a zone: opcodes by name (null removes the zone's own), keys as MIDI numbers. */
export type ZoneEdit = Partial<Record<keyof ZoneView, number | boolean | null>>;

const OPCODE: Record<keyof ZoneView, string> = {
  lokey: 'lokey', hikey: 'hikey', lovel: 'lovel', hivel: 'hivel', root: 'pitch_keycenter', tune: 'tune', volume: 'volume', pan: 'pan',
  loop: 'loop_mode', seqLength: 'seq_length', seqPosition: 'seq_position', release: 'trigger',
  xfinLovel: 'xfin_lovel', xfinHivel: 'xfin_hivel', xfoutLovel: 'xfout_lovel', xfoutHivel: 'xfout_hivel',
  xfinLokey: 'xfin_lokey', xfinHikey: 'xfin_hikey', xfoutLokey: 'xfout_lokey', xfoutHikey: 'xfout_hikey', source: 'sample',
};
const KEYS = new Set<keyof ZoneView>(['lokey', 'hikey', 'root', 'xfinLokey', 'xfinHikey', 'xfoutLokey', 'xfoutHikey']);
/** Opcodes an edit writes under their other spellings: the one the editor writes replaces them. */
const ALIASES: Record<string, string[]> = { tune: ['pitch'], volume: ['gain'], loop_mode: ['loopmode'] };

function opValue(k: keyof ZoneView, x: number | boolean, keyOffset: number): string {
  if (k === 'loop') return x ? 'loop_continuous' : 'no_loop';
  if (k === 'release') return x ? 'release' : 'attack';
  if (k === 'source') return `src${x as number}`;
  const n = x as number;
  if (KEYS.has(k)) return String(Math.max(0, Math.min(127, Math.round(n))) - keyOffset);
  if (k === 'tune') return String(Math.round(n));
  if (k === 'volume') return String(Math.round(n * 10) / 10);
  if (k === 'pan') return String(Math.max(-100, Math.min(100, Math.round(n))));
  return String(Math.round(n));
}

/** The map with zone `zi`'s own opcodes changed by `edit`; every other opcode, zone and line stays as it was. A zone
 *  that sets its keys with `key=` gets them spelled out first, so an edge moves alone. */
export function editZone(doc: SfzDoc, zi: number, edit: ZoneEdit): SfzDoc {
  const z = zonesOf(doc)[zi];
  if (!z) return doc;
  const items = doc.items.slice();
  const reg = items[z.item] as { h: string; ops: SfzOp[] };
  let ops = reg.ops.slice();
  if (ops.some(o => o[0] === 'key') && (edit.lokey != null || edit.hikey != null || edit.root != null)) {
    const v = zoneView(z);
    ops = ops.filter(o => o[0] !== 'key');
    for (const [k, x] of [['lokey', v.lokey], ['hikey', v.hikey], ['pitch_keycenter', v.root]] as const) {
      if (!ops.some(o => o[0] === k)) ops.push([k, String(x - z.keyOffset)]);
    }
  }
  for (const [k, x] of Object.entries(edit) as [keyof ZoneView, number | boolean | null | undefined][]) {
    if (x === undefined) continue;
    const name = OPCODE[k], also = ALIASES[name] ?? [];
    if (x === null) { ops = ops.filter(o => o[0] !== name && !also.includes(o[0])); continue; }
    const val = opValue(k, x, z.keyOffset);
    const at = ops.findIndex(o => o[0] === name || also.includes(o[0]));
    if (at >= 0) { ops[at] = [name, val]; ops = ops.filter((o, i) => i === at || (o[0] !== name && !also.includes(o[0]))); }
    else ops.push([name, val]);
  }
  items[z.item] = { h: 'region', ops };
  return { items };
}

/** The map with a new zone playing project source `source` on keys `lo..hi` (root `root`, every velocity), at the end
 *  under a group of its own (so a group's keys and crossfades above it do not reach it). Its index is the last. */
export function addZone(doc: SfzDoc, source: number, lo: number, hi: number, root: number): SfzDoc {
  const items = doc.items.slice();
  const heads = items.filter(isHead);
  const lastGroup = [...heads].reverse().find(x => x.h === 'group' || x.h === 'master' || x.h === 'global');
  if (lastGroup && lastGroup.h === 'group' && lastGroup.ops.length) items.push({ h: 'group', ops: [] });
  const zs = zonesOf({ items }), off = zs.length ? zs[zs.length - 1].keyOffset : zonesOf(doc).at(-1)?.keyOffset ?? 0;
  const k = (x: number) => String(Math.max(0, Math.min(127, Math.round(x))) - off);
  items.push({ h: 'region', ops: [['sample', `src${source}`], ['lokey', k(Math.min(lo, hi))], ['hikey', k(Math.max(lo, hi))], ['pitch_keycenter', k(root)], ['lovel', '1'], ['hivel', '127']] });
  return { items };
}

/** The map with copies of zones `zis` (each right after its original, under the same headers). */
export function duplicateZones(doc: SfzDoc, zis: number[]): SfzDoc {
  const zs = zonesOf(doc), want = new Set(zis.map(i => zs[i]?.item).filter((x): x is number => x != null));
  const items: SfzItem[] = [];
  doc.items.forEach((x, i) => { items.push(x); if (want.has(i) && isHead(x)) items.push({ h: 'region', ops: x.ops.map(o => [o[0], o[1]] as SfzOp) }); });
  return { items };
}

/** The map without zones `zis`. */
export function deleteZones(doc: SfzDoc, zis: number[]): SfzDoc {
  const zs = zonesOf(doc), gone = new Set(zis.map(i => zs[i]?.item).filter((x): x is number => x != null));
  return { items: doc.items.filter((_, i) => !gone.has(i)) };
}

/** Zones `zis` moved by `dk` keys and `dv` velocities (a drag of their bodies), kept on the keyboard and inside 1..127
 *  velocities as whole blocks. */
export function moveZones(doc: SfzDoc, zis: number[], dk: number, dv: number): SfzDoc {
  const zs = zonesOf(doc), vs = zis.map(i => zs[i] && zoneView(zs[i])).filter((v): v is ZoneView => !!v);
  if (!vs.length) return doc;
  const k = Math.max(-Math.min(...vs.map(v => v.lokey)), Math.min(127 - Math.max(...vs.map(v => v.hikey)), Math.round(dk)));
  const v = Math.max(1 - Math.min(...vs.map(x => Math.max(1, x.lovel))), Math.min(127 - Math.max(...vs.map(x => x.hivel)), Math.round(dv)));
  let d = doc;
  for (const zi of zis) {
    const z = zs[zi]; if (!z) continue;
    const w = zoneView(z), e: ZoneEdit = {};
    if (k) Object.assign(e, { lokey: w.lokey + k, hikey: w.hikey + k, root: w.root + k });
    if (v) Object.assign(e, { lovel: Math.max(1, w.lovel) + v, hivel: w.hivel + v });
    d = editZone(d, zi, e);
  }
  return d;
}

/** One edge of zones `zis` moved by `d` (keys or velocities): every selected zone's same edge moves together, never past
 *  its other edge. */
export function resizeZones(doc: SfzDoc, zis: number[], edge: 'lokey' | 'hikey' | 'lovel' | 'hivel', d: number): SfzDoc {
  const zs = zonesOf(doc);
  let out = doc;
  for (const zi of zis) {
    const z = zs[zi]; if (!z) continue;
    const w = zoneView(z), lo = edge === 'lovel' ? 1 : 0;
    const x = edge === 'lokey' ? Math.max(0, Math.min(w.hikey, w.lokey + d))
      : edge === 'hikey' ? Math.max(w.lokey, Math.min(127, w.hikey + d))
        : edge === 'lovel' ? Math.max(lo, Math.min(w.hivel, Math.max(1, w.lovel) + d))
          : Math.max(Math.max(1, w.lovel), Math.min(127, w.hivel + d));
    out = editZone(out, zi, { [edge]: Math.round(x) });
  }
  return out;
}

/** A part's settings with every field at its value (the model's defaults for absent ones). */
export interface PartSet { chan: number; lokey: number; hikey: number; level: number; pan: number; transpose: number; mute: boolean; solo: boolean
  /** The mixer insert (id) the part plays into on its own output; null: Main. */
  out: number | null
  /** This part's zones play at their recordings' level though the Multi's are older (`ChopMulti.unity` off). */
  unity: boolean }
export const PART_DEFAULT: PartSet = { chan: 0, lokey: 0, hikey: 127, level: 0, pan: 0, transpose: 0, mute: false, solo: false, out: null, unity: false };
/** Most parts one Chop holds (chop/parts.rs `MAX_PARTS`). */
export const MAX_PARTS = 8;

const fullSet = (s: ChopPartSet | undefined): PartSet => ({ ...PART_DEFAULT, ...Object.fromEntries(Object.entries(s ?? {}).filter(([k, v]) => k !== 'sfz' && v != null)) });
/** A part's settings as saved: only what differs from the defaults (the model skips the rest). */
function savedSet(s: PartSet): ChopPartSet {
  const o: ChopPartSet = {};
  for (const k of Object.keys(PART_DEFAULT) as (keyof PartSet)[]) if (s[k] !== PART_DEFAULT[k]) (o as Record<string, unknown>)[k] = s[k];
  return o;
}

/** Every part of a Multi, part 1 first: its settings and zone map. A channel without a Multi has one empty part. */
export function partsOf(v: ChopState | null): { set: PartSet; sfz: string }[] {
  const m = v?.multi;
  return [{ set: fullSet(m?.part), sfz: m?.sfz ?? '' }, ...(m?.parts ?? []).map(p => ({ set: fullSet(p), sfz: p.sfz }))];
}

/** The state with its parts replaced by `parts` (part 1 first); a Multi with nothing in it goes. */
export function withParts(v: ChopState, parts: { set: PartSet; sfz: string }[]): ChopState {
  const [first, ...more] = parts.length ? parts : [{ set: PART_DEFAULT, sfz: '' }];
  const multi: ChopMulti = { sfz: first.sfz };
  if (v.multi?.from) multi.from = v.multi.from;
  // Stream mode and Purge are the whole Multi's (every part's)
  if (v.multi?.stream && v.multi.stream !== 'auto') multi.stream = v.multi.stream;
  if (v.multi?.purge) multi.purge = true;
  // a map made here plays at its recordings' level; an older one keeps its own (12 dB under)
  if (v.multi?.unity || !v.multi) multi.unity = true;
  const ps = savedSet(first.set);
  if (Object.keys(ps).length) multi.part = ps;
  if (more.length) multi.parts = more.map(p => ({ ...savedSet(p.set), sfz: p.sfz }));
  const n: ChopState = { ...v };
  if (!multi.sfz.trim() && !multi.parts && !multi.part) delete n.multi; else n.multi = multi;
  return n;
}

/** Whether part `i`'s zones play at their recordings' level (the whole Multi's `unity`, or the part's own). */
export const partUnity = (v: ChopState | null, i: number) => !v?.multi || !!v.multi.unity || !!partsOf(v)[i]?.set.unity;
/** Part `i`'s zone map set to `sfz`: a map new to an empty part of an older Multi plays at its recordings' level (the
 *  part's own `unity`), as every map made here does, while the Multi's other parts keep theirs. */
export function withPartSfz(v: ChopState, i: number, sfz: string): ChopState {
  const ps = partsOf(v), fresh = !partUnity(v, i) && !ps[i]?.sfz.trim() && !!sfz.trim();
  return withParts(v, ps.map((p, j) => (j === i ? { set: fresh ? { ...p.set, unity: true } : p.set, sfz } : p)));
}
/** Part `i`'s zone map set to `doc`. */
export const withPartMap = (v: ChopState, i: number, doc: SfzDoc) => withPartSfz(v, i, writeSfz(doc));
/** Part `i`'s settings changed by `patch` (kept in range: the engine refuses the rest). */
export function withPartSet(v: ChopState, i: number, patch: Partial<PartSet>): ChopState {
  const clamp = (s: PartSet): PartSet => {
    const lokey = Math.max(0, Math.min(127, Math.round(s.lokey))), hikey = Math.max(lokey, Math.min(127, Math.round(s.hikey)));
    return {
      chan: Math.max(0, Math.min(16, Math.round(s.chan))), lokey, hikey,
      level: Math.max(-60, Math.min(12, Math.round(s.level * 10) / 10)), pan: Math.max(-1, Math.min(1, Math.round(s.pan * 100) / 100)),
      transpose: Math.max(-48, Math.min(48, Math.round(s.transpose))), mute: s.mute, solo: s.solo, out: s.out, unity: s.unity,
    };
  };
  return withParts(v, partsOf(v).map((p, j) => (j === i ? { ...p, set: clamp({ ...p.set, ...patch }) } : p)));
}
/** The mixer inserts (ids) Chop `v`'s parts play into on their own outputs. */
export const partOuts = (v: ChopState | null): number[] => partsOf(v).flatMap(p => (p.set.out == null ? [] : [p.set.out]));
/** Insert `id` left the mixer: the parts that played into it play on Main again (ops.rs `drop_part_outs`). */
export function withoutPartOut(v: ChopState, id: number): ChopState {
  const ps = partsOf(v);
  return ps.some(p => p.set.out === id) ? withParts(v, ps.map(p => (p.set.out === id ? { ...p, set: { ...p.set, out: null } } : p))) : v;
}
/** A new empty part at the end (none past eight). */
export const withPartAdded = (v: ChopState) => { const ps = partsOf(v); return ps.length >= MAX_PARTS ? v : withParts(v, [...ps, { set: PART_DEFAULT, sfz: '' }]); };
/** Part `i` taken out (the next part moves up; the last part left stays). */
export const withPartRemoved = (v: ChopState, i: number) => { const ps = partsOf(v); return ps.length < 2 ? v : withParts(v, ps.filter((_, j) => j !== i)); };
/** Multi's zones in every part (the engine plays them in Multi mode). */
export const zoneCount = (v: ChopState | null) => partsOf(v).reduce((n, p) => n + zonesOf(parseSfz(p.sfz)).length, 0);

// ------------------------------------------------------------------ Layer-select axis, group conditions, loops, drawn envelopes
// The engine reads these as Chop's SFZ extensions (sfz.rs `parse_chop`): `<control> chop_layer_cc=N chop_layer_src=knob|cc`
// with each zone's layer range as `loccN`/`hiccN`; a group's "plays when" as `sw_last`, `sw_down`, `loccN`/`hiccN`,
// `seq_*`, `lorand`/`hirand` or `lochan`/`hichan`; loops as `loop_*` (loop 1) and `loopN_*` (2..4); drawn envelopes as
// ARIA's `egN_*` (eg01 level, eg02 pan, eg03 pitch, eg04 cutoff when the editor makes them).

/** The map's Layer-select axis: the CC its zones' layer ranges are on, and whether Chop's Layer knob drives it. */
export interface LayerAxis { cc: number; knob: boolean }

export function layerAxisOf(doc: SfzDoc): LayerAxis | null {
  let cc: number | null = null, knob = false, any = false;
  for (const x of doc.items) {
    if (!isHead(x) || x.h !== 'control') continue;
    for (const [k, v] of x.ops) {
      if (k === 'chop_layer_cc') { const n = parseInt(v, 10); if (n >= 0 && n < 128) { cc = n; any = true; } }
      if (k === 'chop_layer_src') { knob = v === 'knob'; any = true; }
    }
  }
  return any ? { cc: cc ?? 1, knob } : null;
}

/** The map with its Layer-select axis set (null: none). Moving the axis to another CC moves every zone's layer range
 *  with it. */
export function withLayerAxis(doc: SfzDoc, axis: LayerAxis | null): SfzDoc {
  const old = layerAxisOf(doc);
  let items: SfzItem[] = doc.items.map(x => (isHead(x) ? { h: x.h, ops: x.ops.filter(o => o[0] !== 'chop_layer_cc' && o[0] !== 'chop_layer_src') } : x));
  if (old && axis && old.cc !== axis.cc) {
    const ren = (k: string) => (k === `locc${old.cc}` ? `locc${axis.cc}` : k === `hicc${old.cc}` ? `hicc${axis.cc}` : k);
    items = items.map(x => (isHead(x) && x.h !== 'control' ? { h: x.h, ops: x.ops.filter(o => o[0] !== `locc${axis.cc}` && o[0] !== `hicc${axis.cc}`).map(o => [ren(o[0]), o[1]] as SfzOp) } : x));
  }
  if (axis) {
    const ops: SfzOp[] = [['chop_layer_cc', String(Math.max(0, Math.min(127, Math.round(axis.cc))))], ['chop_layer_src', axis.knob ? 'knob' : 'cc']];
    const ci = items.findIndex(x => isHead(x) && x.h === 'control');
    if (ci >= 0) { const c = items[ci] as { h: string; ops: SfzOp[] }; items[ci] = { h: 'control', ops: [...c.ops, ...ops] }; }
    else items = [{ h: 'control', ops }, ...items];
  }
  // a `<control>` left empty goes
  return { items: items.filter(x => !(isHead(x) && x.h === 'control' && !x.ops.length)) };
}

/** A zone's own opcodes set (a string) or removed (null); the rest of the map as it was. */
export function editZoneOps(doc: SfzDoc, zi: number, set: Record<string, string | null>, drop: (k: string) => boolean = () => false): SfzDoc {
  const z = zonesOf(doc)[zi];
  if (!z) return doc;
  const items = doc.items.slice();
  let ops = (items[z.item] as { h: string; ops: SfzOp[] }).ops.filter(o => !drop(o[0]));
  for (const [k, v] of Object.entries(set)) {
    const at = ops.findIndex(o => o[0] === k);
    if (v === null) { ops = ops.filter(o => o[0] !== k); continue; }
    if (at >= 0) ops[at] = [k, v]; else ops.push([k, v]);
  }
  // `sample=` stays last when it was (its value may hold spaces)
  const si = ops.findIndex(o => o[0] === 'sample');
  if (si >= 0) ops = [...ops.filter((_, i) => i !== si), ops[si]];
  items[z.item] = { h: 'region', ops };
  return { items };
}

/** A zone's layer range (0..127) on axis CC `cc`. */
export function zoneLayer(z: SfzZone, cc: number): { lo: number; hi: number } {
  return { lo: Math.max(0, Math.min(127, Math.round(num(z.eff[`locc${cc}`], 0)))), hi: Math.max(0, Math.min(127, Math.round(num(z.eff[`hicc${cc}`], 127)))) };
}

/** Zone `zi`'s layer range set (its own `loccN`/`hiccN`; the full range writes none unless a group narrows it). */
export function withZoneLayer(doc: SfzDoc, zi: number, cc: number, lo: number, hi: number): SfzDoc {
  const z = zonesOf(doc)[zi];
  if (!z) return doc;
  const a = Math.max(0, Math.min(127, Math.round(Math.min(lo, hi)))), b = Math.max(0, Math.min(127, Math.round(Math.max(lo, hi))));
  // a header above that sets it: the zone's own value must stay written
  const inh = (k: string) => doc.items.some(x => isHead(x) && x.h !== 'region' && x.ops.some(o => o[0] === k));
  return editZoneOps(doc, zi, {
    [`locc${cc}`]: a === 0 && !inh(`locc${cc}`) ? null : String(a),
    [`hicc${cc}`]: b === 127 && !inh(`hicc${cc}`) ? null : String(b),
  });
}

/** One loop of a zone as the editor shows it: when it loops (always, while the key is held, after the release), its
 *  direction, frames (`end` inclusive), repeats (0: endless) and crossfade in ms. */
export interface LoopView { play: 'always' | 'held' | 'release'; kind: 'forward' | 'alternate' | 'backward'; start: number; end: number; count: number; xfadeMs: number }
export const MAX_LOOPS = 4;
const PLAY_OF: Record<string, LoopView['play']> = { loop_continuous: 'always', loop_sustain: 'held', loop_release: 'release' };
const MODE_OF: Record<LoopView['play'], string> = { always: 'loop_continuous', held: 'loop_sustain', release: 'loop_release' };
const kindOf = (v: string | undefined): LoopView['kind'] => (v === 'alternate' || v === 'backward' ? v : 'forward');

/** A zone's loops (loop 1 then `loop2_*`..`loop4_*`), as the engine plays them (a loop needs its end). */
export function loopsOf(z: SfzZone): LoopView[] {
  const e = z.eff, out: LoopView[] = [];
  const one = (mode: string | undefined, startK: string[], endK: string[], typeK: string[], countK: string, xfK: string) => {
    const play = PLAY_OF[mode ?? ''];
    const end = endK.map(k => e[k]).find(v => v != null);
    if (!play || end == null) return;
    out.push({
      play, kind: kindOf(typeK.map(k => e[k]).find(v => v != null)), start: Math.max(0, Math.round(num(startK.map(k => e[k]).find(v => v != null), 0))),
      end: Math.max(0, Math.round(num(end, 0))), count: Math.max(0, Math.round(num(e[countK], 0))), xfadeMs: Math.max(0, Math.round(num(e[xfK], 0) * 1000 * 10) / 10),
    });
  };
  one(e.loop_mode ?? e.loopmode, ['loop_start', 'loopstart'], ['loop_end', 'loopend'], ['loop_type', 'looptype'], 'loop_count', 'loop_crossfade');
  for (let n = 2; n <= MAX_LOOPS; n++) one(e[`loop${n}_mode`], [`loop${n}_start`], [`loop${n}_end`], [`loop${n}_type`], `loop${n}_count`, `loop${n}_crossfade`);
  return out.sort((a, b) => a.start - b.start);
}

const LOOP_OPS = /^(loop_mode|loopmode|loop_start|loopstart|loop_end|loopend|loop_type|looptype|loop_count|loop_crossfade|loop[2-4]_(mode|start|end|type|count|crossfade))$/;

/** Zone `zi`'s loops replaced by `loops` (at most four, in start order: the first as SFZ's own loop opcodes, so other
 *  players loop it too). */
export function withLoops(doc: SfzDoc, zi: number, loops: LoopView[]): SfzDoc {
  const z = zonesOf(doc)[zi];
  if (!z) return doc;
  const ls = loops.slice(0, MAX_LOOPS).map(l => {
    const start = Math.max(0, Math.round(Math.min(l.start, l.end))), end = Math.max(start + 1, Math.round(Math.max(l.start, l.end)));
    return { ...l, start, end, count: Math.max(0, Math.round(l.count)), xfadeMs: Math.max(0, Math.min(10_000, l.xfadeMs)) };
  }).sort((a, b) => a.start - b.start);
  const set: Record<string, string | null> = {};
  ls.forEach((l, i) => {
    const p = i === 0 ? 'loop_' : `loop${i + 1}_`;
    set[`${p}mode`] = MODE_OF[l.play];
    set[`${p}start`] = String(l.start);
    set[`${p}end`] = String(l.end);
    if (l.kind !== 'forward') set[`${p}type`] = l.kind;
    if (l.count) set[`${p}count`] = String(l.count);
    if (l.xfadeMs) set[`${p}crossfade`] = String(Math.round(l.xfadeMs * 10) / 10000);
  });
  // what a group above still says: switched off here
  const inherited = (k: string) => z.own[k] == null && z.eff[k] != null && PLAY_OF[z.eff[k]] != null;
  if (!ls.length && (inherited('loop_mode') || inherited('loopmode'))) set.loop_mode = 'no_loop';
  for (let n = ls.length + 1; n <= MAX_LOOPS; n++) if (n > 1 && inherited(`loop${n}_mode`)) set[`loop${n}_mode`] = 'no_loop';
  return editZoneOps(doc, zi, set, k => LOOP_OPS.test(k));
}

/** A first loop over most of a recording of `frames` frames (from a quarter in to near its end, a 10 ms crossfade). */
export function defaultLoop(frames: number, after?: LoopView): LoopView {
  const f = Math.max(16, Math.round(frames));
  if (after) {
    const s = Math.min(f - 8, after.end + 1), e = Math.min(f - 1, s + Math.max(8, Math.round((f - s) * 0.5)));
    return { play: 'release', kind: 'forward', start: s, end: Math.max(s + 1, e), count: 0, xfadeMs: 10 };
  }
  return { play: 'always', kind: 'forward', start: Math.round(f * 0.25), end: Math.round(f * 0.9) - 1, count: 0, xfadeMs: 10 };
}

/** What a drawn envelope moves. */
export type EnvTarget = 'volume' | 'pan' | 'pitch' | 'cutoff';
export const ENV_TARGETS: EnvTarget[] = ['volume', 'pan', 'pitch', 'cutoff'];
const ENV_N: Record<EnvTarget, number> = { volume: 1, pan: 2, pitch: 3, cutoff: 4 };
const ENV_OP: Record<EnvTarget, string> = { volume: 'ampeg', pan: 'pan', pitch: 'pitch', cutoff: 'cutoff' };
/** One point of a drawn envelope: seconds from the note's start, level (0..1 for volume, −1..1 otherwise), bend −1..1. */
export interface EnvPoint { t: number; level: number; shape: number }
/** A drawn envelope: its points, the one it holds at while the key is down, and its depth (pan %, pitch and cutoff in
 *  cents; volume has none). */
export interface EnvView { points: EnvPoint[]; sustain: number; depth: number }
export const MAX_ENV_POINTS = 32;

const egKey = (n: number, f: string) => `eg${String(n).padStart(2, '0')}_${f}`;
/** The `egN` numbers a zone has, by any spelling (`eg1_` or `eg01_`). */
function egNums(z: SfzZone): number[] {
  const ns = new Set<number>();
  for (const k of Object.keys(z.eff)) { const m = /^eg(\d+)_/.exec(k); if (m) ns.add(+m[1]); }
  return [...ns].sort((a, b) => a - b);
}
const egGet = (z: SfzZone, n: number, f: string) => z.eff[`eg${n}_${f}`] ?? z.eff[egKey(n, f)];

function envNum(z: SfzZone, target: EnvTarget): number | null {
  return egNums(z).find(n => num(egGet(z, n, ENV_OP[target]), 0) !== 0) ?? null;
}

/** Zone `z`'s drawn envelope for `target`, or null when it has none. */
export function envOf(z: SfzZone, target: EnvTarget): EnvView | null {
  const n = envNum(z, target);
  if (n == null) return null;
  const pts: EnvPoint[] = [];
  let t = 0;
  for (let i = 0; i < MAX_ENV_POINTS; i++) {
    const time = egGet(z, n, `time${i}`), level = egGet(z, n, `level${i}`);
    if (time == null && level == null) { if (i > 0) break; continue; }
    t = Math.round((t + Math.max(0, num(time, 0))) * 1e6) / 1e6;
    pts.push({ t, level: Math.max(-1, Math.min(1, num(level, 0))), shape: Math.max(-1, Math.min(1, num(egGet(z, n, `shape${i}`), 0))) });
  }
  if (!pts.length) return null;
  const sustain = Math.max(0, Math.min(pts.length - 1, Math.round(num(egGet(z, n, 'sustain'), 0))));
  return { points: pts, sustain, depth: target === 'volume' ? 0 : num(egGet(z, n, ENV_OP[target]), 0) };
}

/** Zone `zi`'s drawn envelope for `target` set (null: taken off). Times are written as the gaps between points. */
export function withEnv(doc: SfzDoc, zi: number, target: EnvTarget, env: EnvView | null): SfzDoc {
  const z = zonesOf(doc)[zi];
  if (!z) return doc;
  const taken = new Set(ENV_TARGETS.filter(t => t !== target).map(t => envNum(z, t)).filter((n): n is number => n != null));
  const old = envNum(z, target);
  const n = old ?? (taken.has(ENV_N[target]) ? [1, 2, 3, 4].find(k => !taken.has(k) && !egNums(z).includes(k)) ?? ENV_N[target] : ENV_N[target]);
  const mine = (k: string) => new RegExp(`^eg0?${n}_`).test(k);
  const set: Record<string, string | null> = {};
  if (env && env.points.length) {
    const pts = env.points.slice(0, MAX_ENV_POINTS).map(p => ({ ...p, t: Math.max(0, p.t) })).sort((a, b) => a.t - b.t);
    let prev = 0;
    const r = (x: number, d = 4) => String(Math.round(x * 10 ** d) / 10 ** d);
    pts.forEach((p, i) => {
      set[egKey(n, `time${i}`)] = r(p.t - prev);
      prev = p.t;
      set[egKey(n, `level${i}`)] = r(target === 'volume' ? Math.max(0, Math.min(1, p.level)) : Math.max(-1, Math.min(1, p.level)));
      if (p.shape) set[egKey(n, `shape${i}`)] = r(Math.max(-1, Math.min(1, p.shape)), 3);
    });
    set[egKey(n, 'sustain')] = String(Math.max(0, Math.min(pts.length - 1, Math.round(env.sustain))));
    set[egKey(n, ENV_OP[target])] = target === 'volume' ? '1' : r(env.depth, 1);
  } else if (old != null && z.own[`eg${n}_${ENV_OP[target]}`] == null && z.own[egKey(n, ENV_OP[target])] == null) {
    // a group's envelope: switched off on this zone
    set[egKey(n, ENV_OP[target])] = '0';
  }
  return editZoneOps(doc, zi, set, mine);
}

/** A first envelope for `target`: volume up fast, a dip to a sustain and a release; pan a slow sweep; pitch a drop into
 *  the note; cutoff closing from open. */
export function defaultEnv(target: EnvTarget): EnvView {
  switch (target) {
    case 'volume': return { points: [{ t: 0, level: 0, shape: 0 }, { t: 0.01, level: 1, shape: 0 }, { t: 0.3, level: 0.7, shape: 0 }, { t: 0.6, level: 0, shape: 0 }], sustain: 2, depth: 0 };
    case 'pan': return { points: [{ t: 0, level: -1, shape: 0 }, { t: 1, level: 1, shape: 0 }], sustain: 1, depth: 50 };
    case 'pitch': return { points: [{ t: 0, level: 1, shape: 0 }, { t: 0.08, level: 0, shape: 0 }], sustain: 1, depth: 1200 };
    default: return { points: [{ t: 0, level: 1, shape: 0 }, { t: 0.4, level: 0, shape: 0 }], sustain: 1, depth: 4800 };
  }
}

/** When a group's zones play (its "plays when"): always, while a keyswitch is the last one pressed, while a key is held,
 *  while a CC is in a range, on its turn of a round-robin cycle, in a random share, or on MIDI channels. */
export type WhenKind = 'always' | 'keyswitch' | 'held' | 'cc' | 'cycle' | 'random' | 'channel';
export const WHEN_KINDS: WhenKind[] = ['always', 'keyswitch', 'held', 'cc', 'cycle', 'random', 'channel'];
/** `key`: keyswitch / held key; `cc`, `lo`..`hi` (0..127) the CC range; `lo`..`hi` percent for random, channels 1..16
 *  for channel; `pos` of `len` the cycle. */
export interface GroupWhen { kind: WhenKind; key: number; cc: number; lo: number; hi: number; pos: number; len: number }
export const WHEN_DEFAULT: Record<WhenKind, GroupWhen> = {
  always: { kind: 'always', key: 24, cc: 64, lo: 0, hi: 127, pos: 1, len: 2 },
  keyswitch: { kind: 'keyswitch', key: 24, cc: 64, lo: 0, hi: 127, pos: 1, len: 2 },
  held: { kind: 'held', key: 24, cc: 64, lo: 0, hi: 127, pos: 1, len: 2 },
  cc: { kind: 'cc', key: 24, cc: 64, lo: 64, hi: 127, pos: 1, len: 2 },
  cycle: { kind: 'cycle', key: 24, cc: 64, lo: 0, hi: 127, pos: 1, len: 2 },
  random: { kind: 'random', key: 24, cc: 64, lo: 0, hi: 50, pos: 1, len: 2 },
  channel: { kind: 'channel', key: 24, cc: 64, lo: 1, hi: 1, pos: 1, len: 2 },
};

/** The `<group>` header (its index in `items`) zone `zi` plays under, or null when it plays under none. */
export function groupOf(doc: SfzDoc, zi: number): number | null {
  const z = zonesOf(doc)[zi];
  if (!z) return null;
  for (let i = z.item - 1; i >= 0; i--) {
    const x = doc.items[i];
    if (!isHead(x)) continue;
    if (x.h === 'group') return i;
    if (x.h === 'master' || x.h === 'global') return null;
  }
  return null;
}

/** The zones (indices) under group header `gi`. */
export function groupZones(doc: SfzDoc, gi: number): number[] {
  return zonesOf(doc).map((_, i) => i).filter(i => groupOf(doc, i) === gi);
}

const isCond = (k: string, layerCc: number | null) =>
  /^(sw_last|sw_down|seq_length|seq_position|lorand|hirand|lochan|hichan)$/.test(k) || (/^(lo|hi)cc\d+$/.test(k) && k.slice(4) !== String(layerCc));

/** Group `gi`'s condition (the CC of the map's layer axis is the layer's, not a condition). */
export function groupWhen(doc: SfzDoc, gi: number, layerCc: number | null): GroupWhen {
  const x = doc.items[gi];
  const o: Record<string, string> = {};
  if (x && isHead(x)) for (const [k, v] of x.ops) o[k] = v;
  const key = (s: string | undefined) => sfzKey(s) ?? 24;
  if (o.sw_last != null) return { ...WHEN_DEFAULT.keyswitch, key: key(o.sw_last) };
  if (o.sw_down != null) return { ...WHEN_DEFAULT.held, key: key(o.sw_down) };
  const ccs = Object.keys(o).filter(k => isCond(k, layerCc) && /cc\d+$/.test(k));
  if (ccs.length) {
    const cc = +ccs[0].slice(4);
    return { ...WHEN_DEFAULT.cc, cc, lo: Math.round(num(o[`locc${cc}`], 0)), hi: Math.round(num(o[`hicc${cc}`], 127)) };
  }
  if (num(o.seq_length, 1) > 1) return { ...WHEN_DEFAULT.cycle, pos: Math.round(num(o.seq_position, 1)), len: Math.round(num(o.seq_length, 1)) };
  if (o.lorand != null || o.hirand != null) return { ...WHEN_DEFAULT.random, lo: Math.round(num(o.lorand, 0) * 100), hi: Math.round(num(o.hirand, 1) * 100) };
  if (o.lochan != null || o.hichan != null) return { ...WHEN_DEFAULT.channel, lo: Math.round(num(o.lochan, 1)), hi: Math.round(num(o.hichan, 16)) };
  return WHEN_DEFAULT.always;
}

/** The keyswitch range (`sw_lokey`/`sw_hikey`) spanning every key a group switches on or holds, written once (on the
 *  first header that switches), so those keys switch and do not sound. */
function fixSwitchRange(items: SfzItem[]): SfzItem[] {
  let lo = 128, hi = -1, at = -1;
  items.forEach((x, i) => {
    if (!isHead(x)) return;
    for (const [k, v] of x.ops) if (k === 'sw_last' || k === 'sw_down') { const n = sfzKey(v); if (n != null) { lo = Math.min(lo, n); hi = Math.max(hi, n); if (at < 0) at = i; } }
  });
  const had = items.some(x => isHead(x) && x.ops.some(o => o[0] === 'sw_lokey' || o[0] === 'sw_hikey'));
  if (at < 0 && !had) return items;
  const out = items.map(x => (isHead(x) ? { h: x.h, ops: x.ops.filter(o => o[0] !== 'sw_lokey' && o[0] !== 'sw_hikey') } : x));
  if (at >= 0) { const h = out[at] as { h: string; ops: SfzOp[] }; out[at] = { h: h.h, ops: [...h.ops, ['sw_lokey', String(lo)], ['sw_hikey', String(hi)]] }; }
  return out;
}

/** Group `gi`'s condition set to `w` (every zone under it follows). */
export function withGroupWhen(doc: SfzDoc, gi: number, w: GroupWhen, layerCc: number | null): SfzDoc {
  const x = doc.items[gi];
  if (!x || !isHead(x) || x.h !== 'group') return doc;
  const ops: SfzOp[] = x.ops.filter(o => !isCond(o[0], layerCc));
  const c = (v: number, a: number, b: number) => String(Math.max(a, Math.min(b, Math.round(v))));
  switch (w.kind) {
    case 'keyswitch': ops.push(['sw_last', c(w.key, 0, 127)]); break;
    case 'held': ops.push(['sw_down', c(w.key, 0, 127)]); break;
    case 'cc': {
      const cc = c(w.cc, 0, 127);
      ops.push([`locc${cc}`, c(Math.min(w.lo, w.hi), 0, 127)], [`hicc${cc}`, c(Math.max(w.lo, w.hi), 0, 127)]);
      break;
    }
    case 'cycle': { const len = Math.max(2, Math.min(16, Math.round(w.len))); ops.push(['seq_length', String(len)], ['seq_position', c(w.pos, 1, len)]); break; }
    case 'random': ops.push(['lorand', String(Math.max(0, Math.min(100, Math.min(w.lo, w.hi))) / 100)], ['hirand', String(Math.max(0, Math.min(100, Math.max(w.lo, w.hi))) / 100)]); break;
    case 'channel': ops.push(['lochan', c(Math.min(w.lo, w.hi), 1, 16)], ['hichan', c(Math.max(w.lo, w.hi), 1, 16)]); break;
    default: break;
  }
  const items = doc.items.slice();
  items[gi] = { h: 'group', ops };
  return { items: fixSwitchRange(items) };
}

/** Zones `zis` moved under a new `<group>` of their own at the end of the map (each keeps what its old group gave it, now
 *  as its own opcodes), so a condition can be set for them alone. The moved zones are the map's last. */
export function withNewGroup(doc: SfzDoc, zis: number[]): SfzDoc {
  const zs = zonesOf(doc), pick = [...new Set(zis)].filter(i => zs[i]).sort((a, b) => a - b);
  if (!pick.length) return doc;
  const moved: SfzItem[] = pick.map(i => {
    const gi = groupOf(doc, i), g = gi == null ? [] : (doc.items[gi] as { ops: SfzOp[] }).ops;
    const own = (doc.items[zs[i].item] as { ops: SfzOp[] }).ops;
    const ops: SfzOp[] = [...g.filter(o => !own.some(p => p[0] === o[0]) && o[0] !== 'sw_lokey' && o[0] !== 'sw_hikey'), ...own];
    const si = ops.findIndex(o => o[0] === 'sample');
    return { h: 'region', ops: si >= 0 ? [...ops.filter((_, k) => k !== si), ops[si]] : ops };
  });
  const gone = new Set(pick.map(i => zs[i].item));
  const items = doc.items.filter((_, i) => !gone.has(i));
  return { items: fixSwitchRange([...items, { h: 'group', ops: [] }, ...moved]) };
}
