// Nebula's search: a description such as "warm soft keys without bells" or "ciepłe klawisze bez
// dzwonków" becomes roles, perceptual traits and sources (with what to leave out), matched against
// what the generator measured (ui/src/data/nebula.json). It is a curated English and Polish
// vocabulary with synonyms, inflections and negation, not free-form language understanding: words
// it does not know are reported back as not understood, and name words fall through to the names.

import type { LibFile } from '../api/types';
import { KEYS_CATALOG } from './keysCatalog';
import { RES_PRESETS } from './resonator';

export const ROLES = ['bass', 'keys', 'pad', 'pluck', 'lead', 'bell', 'orchestral', 'texture', 'fx', 'drum'] as const;
export type Role = typeof ROLES[number];
export const TRAITS = ['bright', 'dark', 'warm', 'airy', 'metallic', 'soft', 'punchy', 'short', 'long', 'evolving', 'wide', 'deep', 'noisy', 'sustained', 'plucked'] as const;
export type Trait = typeof TRAITS[number];
export const SOURCES = ['synth', 'hybrid', 'keys', 'resonator', 'musicbox'] as const;
export const SEARCH_SOURCES = [...SOURCES, 'sample', 'vertex', 'grove'] as const;
export type Source = typeof SEARCH_SOURCES[number];

/** One sound of the map file. Sounds the generator could not place carry `flag` and no position. */
export interface NebSound {
  id: string; src: Source; name: string; cat: string; def: string; lufs: number;
  role: Role; roles?: Role[]; x?: number; y?: number;
  /** Trait scores 0..100 in `TRAITS` order: rank against the whole catalog. */
  t?: number[];
  /** The five nearest sounds in the full feature space, nearest first: [id, distance]. */
  nn?: [string, number][];
  f?: { centroid: number; attack: number; sustain: number; ring: number; release: number; motion: number; width: number; harmonicity: number; flatness: number; low: number };
  flag?: string;
  file?: LibFile;
  presetIndex?: number;
  tags?: string[];
}

type Term = { kind: 'trait'; v: Trait } | { kind: 'role'; v: Role } | { kind: 'source'; v: Source };

/** Stems ending in `*` match any ending (Polish inflection, English plurals); others match whole words. Diacritics are folded. */
const LEX: [string, Term[]][] = [];
const add = (term: Term, words: string) => { for (const w of words.split(/\s+/).filter(Boolean)) LEX.push([w, [term]]); };
const tr = (v: Trait, w: string) => add({ kind: 'trait', v }, w);
const ro = (v: Role, w: string) => add({ kind: 'role', v }, w);
const so = (v: Source, w: string) => add({ kind: 'source', v }, w);
tr('bright', 'bright* brilliant* shiny shine* sparkl* crisp* clear clean jasn* blyszcz* swietlist* krystaliczn* czyst* iskrz*');
tr('dark', 'dark* dull muffled murky gloom* shadow* ciemn* mroczn* przytlumion* gluch* ponur*');
tr('warm', 'warm* cozy cosy mellow round* rich analog* ciepl* okragl* przytuln*');
tr('airy', 'air* breath* ethereal wisp* misty powietrz* eteryczn* oddech* zwiewn* mglist*');
tr('metallic', 'metal* glass* tin* steel* chrome metaliczn* szklan* blaszan* stalow*');
tr('soft', 'soft* gentle* smooth* delicate tender quiet felt* velvet* silk* miekk* delikatn* lagodn* gladk* aksamit* cich* subteln* filcow*');
tr('punchy', 'punch* hard* percussive snapp* aggressive* tight* mocn* tward* uderz* perkusyjn* agresywn* ostr* zwart*');
tr('short', 'short* staccato stab* quick brief krotk* zwiezl* szybk*');
tr('long', 'long* ringing linger* endless dlug* wybrzmiew* niekoncz*');
tr('evolving', 'evolv* mov* movement motion animat* wobbl* modulat* puls* swirl* morph* shimmer* chang* zmienn* ruch* rusz* pulsuj* faluj* ewoluuj* plyn* drga* migocz* zyw*');
tr('wide', 'wide* stereo spacious big huge lush vast szerok* przestrzenn* rozlegl* wielk* bujn* obszern*');
tr('deep', 'deep* low* heavy* boom* fat* subby gleb* nisk* ciezk* grub* potezn* tlust*');
tr('noisy', 'nois* grit* dirt* lofi dust* crunch* hiss* rough* gritty grain* szum* brudn* szorstk* zakurz* chrup* zgrzyt* ziarnist*');
tr('sustained', 'sustain* held hold* legato continuous* steady ciagl* trzyman* podtrzym* stal* rown*');
tr('plucked', 'picked struck szarpan* uderzan*');
ro('drum', 'drum* kick* snare* clap* hat* cymbal* percussion* tom* shaker* rim*');
ro('bass', 'bass* bassline* 808* sub bas basy basu basem basow* basik*');
ro('keys', 'key keys keyboard* piano* ep epiano rhodes wurli* organ* clav* klawisz* klawiatur* pianin* fortepian* organ* elektryczn*');
ro('pad', 'pad pads pady padem padow* padzik* plama plamy');
ro('pluck', 'pluck* guitar* harp* koto pizz* gitar* harf*');
ro('lead', 'lead* solo* melod* prowadz* wiodac*');
ro('bell', 'bell* chime* mallet* marimba* vibes vibraphon* glock* kalimba* celest* tine* dzwon* cymbalk* marimb* wibrafon* kurant* pozytywk*');
ro('orchestral', 'string* violin* cello* viola* orchestr* flute* wind* brass* choir* smycz* skrzyp* wiolonczel* altowiol* orkiestr* flet* dete dety detych chor*');
ro('texture', 'textur* drone* atmos* ambien* soundscape* tekstur* dron* atmosfer* tlo tla');
ro('fx', 'fx effect* riser* sweep* impact* whoosh* efekt* przejsci* podmuch*');
so('keys', 'acoustic* real recorded sampled akustyczn* prawdziw* nagran* samplowan*');
so('resonator', 'resonator* physical modeled modelled rezonator* fizyczn*');
so('hybrid', 'hybrid* hybrydow*');
so('synth', 'synth synths synthetic synthesizer* syntetyczn* syntezator* syntez*');

const NEGATE = new Set(['without', 'no', 'not', 'non', 'minus', 'except', 'less', 'bez', 'nie', 'oprocz', 'zadnych', 'zadnego', 'zadnej', 'mniej']);
/** Words that end a negation's reach ("without bells, but warm"). */
const CLOSE = new Set(['but', 'with', 'ale', 'z', 'ze', 'lecz', 'tylko']);
const STOP = new Set([
  'a', 'an', 'the', 'and', 'or', 'of', 'for', 'some', 'little', 'bit', 'slightly', 'very', 'quite', 'really', 'kind', 'sort', 'sound', 'sounds', 'sounding', 'tone', 'tones',
  'that', 'which', 'is', 'like', 'my', 'more', 'something', 'too', 'to', 'in', 'on', 'it', 'its', 'has', 'have', 'i', 'oraz', 'troche', 'lekko', 'nieco', 'bardzo', 'dosc',
  'brzmienie', 'brzmienia', 'brzmieniem', 'dzwiek', 'dzwieku', 'dzwieki', 'cos', 'jakis', 'jakies', 'jak', 'do', 'na', 'w', 'we', 'taki', 'takie', 'ktory', 'ktore', 'troszke', 'lub', 'albo', 'czy',
]);

export const fold = (s: string) => s.toLowerCase().replace(/ł/g, 'l').normalize('NFD').replace(/[̀-ͯ]/g, '');

function lookup(word: string): Term[] | null {
  for (const [stem, terms] of LEX) {
    if (stem.endsWith('*') ? word.startsWith(stem.slice(0, -1)) && word.length >= Math.min(stem.length - 1, 3) : word === stem) return terms;
  }
  return null;
}

export interface Parsed {
  want: Term[];
  avoid: Term[];
  /** Words looked for in names and categories. */
  names: string[];
  /** Descriptor words that also appear in names ("Soft" in "Keys Soft"): a small nudge, not a match. */
  hints: string[];
  /** Words recognized as neither a descriptor nor part of any name. */
  unknown: string[];
}

/** Reads a description. `known` tells a name word (e.g. "Rhodes", "Glass") from a word it does not know. */
export function parseQuery(q: string, known: (word: string) => boolean = () => false): Parsed {
  const out: Parsed = { want: [], avoid: [], names: [], hints: [], unknown: [] };
  let neg = false;
  for (const raw of fold(q).replace(/lo-fi/g, 'lofi').replace(/[^a-z0-9\s,-]/g, ' ').split(/(,|\s+)/)) {
    const w = raw.trim().replace(/^-+|-+$/g, '');
    if (raw === ',') { neg = false; continue; }
    if (!w) continue;
    if (NEGATE.has(w)) { neg = true; continue; }
    if (CLOSE.has(w)) { neg = false; continue; }
    if (STOP.has(w)) continue;
    const terms = lookup(w) ?? (w.includes('-') ? w.split('-').map(lookup).find(Boolean) ?? null : null);
    if (terms) {
      for (const t of terms) (neg ? out.avoid : out.want).push(t);
      // a name word that is also a descriptor ("Glass Keys") still finds the name
      if (known(w) && !neg) out.hints.push(w);
    } else if (known(w)) {
      if (!neg) out.names.push(w);
    } else out.unknown.push(w);
  }
  return out;
}

export interface Hit {
  s: NebSound;
  score: number;
  /** The roles and traits that matched, for chips (`trait:warm`, `role:keys`, `source:keys`, `name`). */
  matched: string[];
}

const score = (s: NebSound, t: Trait) => (s.t ? s.t[TRAITS.indexOf(t)] / 100 : 0.5);

/**
 * The sounds that fit `p`, best first. Roles and sources asked for filter; traits rank (a sound
 * weak in an asked trait drops, one strong in an avoided trait is left out). `label`: a sound's
 * shown name (localized), searched with its id and category.
 */
export function rank(sounds: readonly NebSound[], p: Parsed, label: (s: NebSound) => string): Hit[] {
  const wantRoles = p.want.filter(x => x.kind === 'role').map(x => x.v as Role);
  const avoidRoles = p.avoid.filter(x => x.kind === 'role').map(x => x.v as Role);
  const wantSrc = p.want.filter(x => x.kind === 'source').map(x => x.v as Source);
  const avoidSrc = p.avoid.filter(x => x.kind === 'source').map(x => x.v as Source);
  const wantT = [...new Set(p.want.filter(x => x.kind === 'trait').map(x => x.v as Trait))];
  const avoidT = [...new Set(p.avoid.filter(x => x.kind === 'trait').map(x => x.v as Trait))];
  // "without bells" also keeps out sounds that ring like one
  if (avoidRoles.includes('bell') && !avoidT.includes('metallic')) avoidT.push('metallic');
  // nothing in the query was understood: say so instead of listing everything as if it matched
  if (p.unknown.length && !p.want.length && !p.avoid.length && !p.names.length) return [];
  const hits: Hit[] = [];
  for (const s of sounds) {
    const matched: string[] = [];
    let sc = 0;
    if (p.names.length) {
      const hay = fold(`${label(s)} ${s.name} ${s.cat} ${s.id}`);
      const n = p.names.filter(w => hay.includes(w)).length;
      if (!n && !wantRoles.length && !wantT.length) continue;
      if (n) { sc += 3 * n; matched.push('name'); }
    }
    if (p.hints.length) {
      const hay = fold(`${label(s)} ${s.name}`);
      sc += 0.25 * p.hints.filter(w => hay.includes(w)).length;
    }
    if (avoidSrc.includes(s.src) || avoidRoles.includes(s.role)) continue;
    if (wantRoles.length) {
      if (wantRoles.includes(s.role)) { sc += 1.5; matched.push(`role:${s.role}`); }
      else {
        const second = s.roles?.find(r => wantRoles.includes(r));
        if (!second) continue;
        sc += 0.7; matched.push(`role:${second}`);
      }
    }
    if (s.roles?.some(r => avoidRoles.includes(r))) sc -= 1;
    if (wantSrc.length) {
      if (!wantSrc.includes(s.src)) continue;
      sc += 1; matched.push(`source:${s.src}`);
    }
    let out = false;
    for (const t of wantT) {
      const v = score(s, t);
      sc += (v - 0.5) * 2;
      if (v < 0.35) sc -= 0.75;
      if (v >= 0.6) matched.push(`trait:${t}`);
    }
    for (const t of avoidT) {
      const v = score(s, t);
      if (v > 0.8) { out = true; break; }
      if (v > 0.6) sc -= (v - 0.6) * 5;
    }
    if (out) continue;
    hits.push({ s, score: sc, matched });
  }
  return hits.sort((a, b) => b.score - a.score || label(a.s).localeCompare(label(b.s)));
}

/** The map file: what the generator measured, ranked and placed (crates/engine/examples/nebula_gen.rs). */
export interface NebData {
  version: number; fingerprint: string; seed: number;
  eval: { knn5: number; knn10: number; chance5: number; crossEngine5: number; mapped: number };
  coverage: { source: Source; total: number; mapped: number; omitted: { id: string; reason: string }[] }[];
  regions: { x: number; y: number; r: number; role: Role; trait: string; n: number }[];
  sounds: NebSound[];
}

/** FNV-1a 32, as `crates/engine/src/nebula.rs` `fnv` (the map hashes each Resonator preset's state this way). */
export function fnv(s: string): string {
  let h = 0x811c9dc5;
  const b = new TextEncoder().encode(s);
  for (const x of b) { h ^= x; h = Math.imul(h, 0x01000193) >>> 0; }
  return h.toString(16).padStart(8, '0');
}

/** The sounds a build can make, by map id, with the definition hash the UI can check (Resonator presets). */
export function liveSoundsOf(synth: readonly string[], hybrid: readonly string[]): Map<string, string | null> {
  const m = new Map<string, string | null>();
  for (const n of synth) m.set(`synth/${n}`, null);
  for (const n of hybrid) m.set(`hybrid/${n}`, null);
  for (const i of KEYS_CATALOG) m.set(`keys/${i.id}`, null);
  for (const p of RES_PRESETS) m.set(`resonator/${p.name}`, fnv(JSON.stringify(p.state)));
  m.set('musicbox', null);
  return m;
}

/** What the live catalog says about a sound the map does not describe (new, or changed since). */
export interface LiveMeta { name: string; cat: string; role: Role }

/** A factory category's role, as the generator files it (`crates/engine/src/nebula.rs`). */
export function roleOfCategory(cat: string): Role | null {
  const m: Record<string, Role> = {
    '808': 'bass', Bas: 'bass', Bass: 'bass', Pluck: 'pluck', Arp: 'pluck', 'Plucks & Bells': 'pluck', Lead: 'lead', 'Leads & Winds': 'lead',
    Pad: 'pad', Pads: 'pad', Klawisze: 'keys', 'Lo-fi': 'keys', Keys: 'keys', Dzwonki: 'bell', 'Dęte/Smyczki': 'orchestral', Textures: 'texture', FX: 'fx',
  };
  return m[cat] ?? null;
}

/**
 * The list a stale map still offers: exactly the sounds this build can make. A sound whose
 * definition still matches keeps what was measured; a new or changed one is listed by its live
 * name and category, unmeasured (no position, traits or neighbours); a removed one is gone.
 */
export function reconcile(data: NebData, live: Map<string, string | null>, meta: (id: string) => LiveMeta): NebSound[] {
  const have = new Map(data.sounds.map(s => [s.id, s]));
  return [...live].map(([id, def]) => {
    const s = have.get(id);
    if (s && (def == null || s.def === def)) return s;
    const m = meta(id);
    const src = (id === 'musicbox' ? 'musicbox' : id.slice(0, id.indexOf('/'))) as Source;
    return { id, src, name: m.name, cat: m.cat, def: def ?? '', lufs: 0, role: m.role, flag: 'unmeasured' };
  });
}

/** Why `data` does not describe `live` (a preset added, removed or changed since the map was made), or null. */
export function staleness(data: NebData, live: Map<string, string | null>): string | null {
  const have = new Map(data.sounds.map(s => [s.id, s.def]));
  const missing = [...live.keys()].filter(id => !have.has(id));
  const gone = [...have.keys()].filter(id => !live.has(id));
  const changed = [...live].filter(([id, def]) => def != null && have.has(id) && have.get(id) !== def).map(([id]) => id);
  if (!missing.length && !gone.length && !changed.length) return null;
  return [missing.length ? `new: ${missing.slice(0, 3).join(', ')}` : '', gone.length ? `removed: ${gone.slice(0, 3).join(', ')}` : '', changed.length ? `changed: ${changed.slice(0, 3).join(', ')}` : ''].filter(Boolean).join('; ');
}
