// Chop, the suite sampler, on a sampler channel (`chop` on the channel; the engine side is
// crates/engine/src/dsp/suite/cstudio.rs): its values, presets, mode and "Restore original sound".
import type { Channel, ChopMulti, ChopPartSet, ChopState, ParamDef, SuiteInstCatalog } from '../api/types';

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
export const MODE_CLASSIC = 2, MODE_MULTI = 1;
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

/** Chop put on a sampler channel that has none: Slice mode, the first preset. */
export const withChopOn = (cat: SuiteInstCatalog, c: Channel) => withChopPreset(cat, c, 0);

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
    loop: (e.loop_mode ?? e.loopmode) === 'loop_continuous' || (e.loop_mode ?? e.loopmode) === 'loop_sustain',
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
export interface PartSet { chan: number; lokey: number; hikey: number; level: number; pan: number; transpose: number; mute: boolean; solo: boolean }
export const PART_DEFAULT: PartSet = { chan: 0, lokey: 0, hikey: 127, level: 0, pan: 0, transpose: 0, mute: false, solo: false };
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
  const ps = savedSet(first.set);
  if (Object.keys(ps).length) multi.part = ps;
  if (more.length) multi.parts = more.map(p => ({ ...savedSet(p.set), sfz: p.sfz }));
  const n: ChopState = { ...v };
  if (!multi.sfz.trim() && !multi.parts && !multi.part) delete n.multi; else n.multi = multi;
  return n;
}

/** Part `i`'s zone map set to `doc`. */
export const withPartMap = (v: ChopState, i: number, doc: SfzDoc) =>
  withParts(v, partsOf(v).map((p, j) => (j === i ? { ...p, sfz: writeSfz(doc) } : p)));
/** Part `i`'s settings changed by `patch` (kept in range: the engine refuses the rest). */
export function withPartSet(v: ChopState, i: number, patch: Partial<PartSet>): ChopState {
  const clamp = (s: PartSet): PartSet => {
    const lokey = Math.max(0, Math.min(127, Math.round(s.lokey))), hikey = Math.max(lokey, Math.min(127, Math.round(s.hikey)));
    return {
      chan: Math.max(0, Math.min(16, Math.round(s.chan))), lokey, hikey,
      level: Math.max(-60, Math.min(12, Math.round(s.level * 10) / 10)), pan: Math.max(-1, Math.min(1, Math.round(s.pan * 100) / 100)),
      transpose: Math.max(-48, Math.min(48, Math.round(s.transpose))), mute: s.mute, solo: s.solo,
    };
  };
  return withParts(v, partsOf(v).map((p, j) => (j === i ? { ...p, set: clamp({ ...p.set, ...patch }) } : p)));
}
/** A new empty part at the end (none past eight). */
export const withPartAdded = (v: ChopState) => { const ps = partsOf(v); return ps.length >= MAX_PARTS ? v : withParts(v, [...ps, { set: PART_DEFAULT, sfz: '' }]); };
/** Part `i` taken out (the next part moves up; the last part left stays). */
export const withPartRemoved = (v: ChopState, i: number) => { const ps = partsOf(v); return ps.length < 2 ? v : withParts(v, ps.filter((_, j) => j !== i)); };
/** Multi's zones in every part (the engine plays them in Multi mode). */
export const zoneCount = (v: ChopState | null) => partsOf(v).reduce((n, p) => n + zonesOf(parseSfz(p.sfz)).length, 0);
