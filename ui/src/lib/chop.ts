// Chop, the suite sampler, on a sampler channel (`chop` on the channel; the engine side is
// crates/engine/src/dsp/suite/cstudio.rs): its values, presets, mode and "Restore original sound".
import type { Channel, ChopMemory, ChopMulti, ChopState, ChopStream, Id, ParamDef, SuiteInstCatalog } from '../api/types';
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
export const hasMap = (v: ChopState) => !!v.multi?.sfz.trim();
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
