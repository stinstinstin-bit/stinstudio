// "Suggested" in the add-effect picker: the few effects most likely wanted on this insert, from what
// the insert carries (vocals, drums, bass… guessed from its name, its channels and its clips), what
// this user adds to that kind of sound, how recently, and what the chain already holds. Usage is a
// per-computer convenience kept in localStorage by the picker; everything here is pure.
import type { BuiltinKind, Id, Project } from '../api/types';
import { channelIcon, guessIcon, patternIcon, sampleIcon, trackIcon } from '../ui/instIcons';

/** What an insert carries, as far as names and routing tell ('other': nothing says). */
export type Sound = 'vocal' | 'drums' | 'bass' | 'piano' | 'guitar' | 'synth' | 'fx' | 'sample' | 'bus' | 'master' | 'other';
const SOUNDS: readonly Sound[] = ['vocal', 'drums', 'bass', 'piano', 'guitar', 'synth', 'fx', 'sample', 'bus', 'master', 'other'];
const asSound = (id: string | null | undefined): Sound | null => (id && (SOUNDS as readonly string[]).includes(id) ? id as Sound : null);

/**
 * What insert `insId` carries: the master is the master; else its own name ("Lead Vox"), else the
 * most common kind among what actually plays into it: channels routed to it, audio clips (their own
 * insert, else their track's), comp clips (the comp's name, else its takes' samples), and pattern
 * clips' channels that follow their track; a track's own icon or name counts double while the track
 * sends something here. An insert nothing plays into but others send to is a bus.
 */
export function insertSound(p: Project, insId: Id): Sound {
  if (insId === 0) return 'master';
  const ins = p.inserts.find(i => i.id === insId);
  if (!ins) return 'other';
  const own = asSound(guessIcon(ins.name));
  if (own && own !== 'other') return own;
  const src = (id: number) => p.sources.find(s => s.id === id);
  const chans = new Map((p.channels ?? []).map(c => [c.id, c] as const));
  const votes = new Map<Sound, number>();
  const vote = (id: string | null | undefined, w = 1) => { const s = asSound(id); if (s && s !== 'other') votes.set(s, (votes.get(s) ?? 0) + w); };
  // channels with their own insert play there whatever the clip's track says
  for (const c of p.channels ?? []) if (c.insert === insId) vote(channelIcon(c, src));
  const feeds = new Set<number>(); // tracks with at least one clip sounding here
  for (const c of p.clips) {
    const track = p.tracks[c.track];
    if (!track) continue;
    if (c.kind === 'audio' || c.kind === 'comp') {
      if ((c.insert ?? track.insert) !== insId) continue;
      feeds.add(c.track);
      if (c.kind === 'audio') { const s = src(c.ref); if (s) vote(sampleIcon(s)); continue; }
      const comp = p.comps?.find(x => x.id === c.ref);
      const named = comp && guessIcon(comp.name);
      if (named) { vote(named); continue; }
      for (const id of new Set(comp?.takes.map(t => t.ref) ?? [])) { const s = src(id); if (s) vote(sampleIcon(s)); }
    } else if (c.kind === 'pat' && track.insert === insId) {
      const pat = p.patterns.find(x => x.id === c.ref);
      if (!pat) continue;
      // only the channels that follow the clip's track sound on its insert
      const here = new Set(pat.notes.map(n => n.ch).filter(ch => chans.has(ch) && chans.get(ch)!.insert == null));
      if (!here.size && pat.notes.length) continue;
      feeds.add(c.track);
      for (const ch of here) vote(channelIcon(chans.get(ch)!, src));
      if (!pat.notes.length) vote(patternIcon(pat, chans, src));
    }
  }
  // a track's own icon or name says what it is for, while it plays here or holds nothing yet
  p.tracks.forEach((t, ti) => {
    if (t.insert !== insId) return;
    if (!feeds.has(ti) && p.clips.some(c => c.track === ti)) return;
    vote(trackIcon(t), 2);
  });
  let best: Sound | null = null, bn = 0;
  for (const [s, n] of votes) if (n > bn) { best = s; bn = n; }
  if (best) return best;
  return p.inserts.some(i => i.sends?.some(s => s.to === insId)) ? 'bus' : 'other';
}

// ---------------------------------------------------------------- usage

/** One effect's use on one kind of sound: `s` decayed count as of `t` (ms), `n` plain count. */
export interface Use { s: number; n: number; t: number }
/** Uses per kind of sound ('*' = any), per effect key (a built-in kind or a plugin key). */
export type Usage = Partial<Record<Sound | '*', Record<string, Use>>>;

/** A use counts half after a month: what you add now matters more than last year's habit. */
const HALF_LIFE = 30 * 24 * 3600e3;
/** Effects remembered per kind of sound (the least used are forgotten first). */
const KEEP = 48;

export const decayed = (u: Use | undefined, now: number) => (u ? u.s * 0.5 ** (Math.max(0, now - u.t) / HALF_LIFE) : 0);

/** `usage` with one more use of `key` on `sound` (and on any sound), bounded per sound. */
export function recordUse(usage: Usage, sound: Sound, key: string, now: number): Usage {
  const next: Usage = { ...usage };
  for (const k of sound === 'other' ? ['*'] as const : [sound, '*'] as const) {
    const row = { ...(next[k] ?? {}) };
    const u = row[key];
    row[key] = { s: decayed(u, now) + 1, n: (u?.n ?? 0) + 1, t: now };
    const keys = Object.keys(row);
    if (keys.length > KEEP) {
      keys.sort((a, b) => decayed(row[a], now) - decayed(row[b], now));
      for (const drop of keys.slice(0, keys.length - KEEP)) if (drop !== key) delete row[drop];
    }
    next[k] = row;
  }
  return next;
}

/** Reads stored usage, dropping anything malformed (it is only a convenience). */
export function parseUsage(raw: unknown): Usage {
  const out: Usage = {};
  if (!raw || typeof raw !== 'object') return out;
  for (const [k, row] of Object.entries(raw as Record<string, unknown>)) {
    if (k !== '*' && !asSound(k)) continue;
    if (!row || typeof row !== 'object') continue;
    const clean: Record<string, Use> = {};
    for (const [key, u] of Object.entries(row as Record<string, unknown>)) {
      const v = u as Partial<Use> | null;
      if (v && Number.isFinite(v.s) && Number.isFinite(v.n) && Number.isFinite(v.t) && v.s! >= 0 && v.n! >= 0) clean[key] = { s: v.s!, n: v.n!, t: v.t! };
    }
    out[k as Sound | '*'] = clean;
  }
  return out;
}

// ---------------------------------------------------------------- ranking

/** Where an effect usually sits in a chain (clean-up first, then tone, dynamics, colour, space, final loudness). */
export const STAGE: Record<BuiltinKind, number> = {
  denoise: 0, gate: 1, tune: 1, voice: 2, vocoder: 2, eq: 2, filter: 2, deess: 3, comp: 3, fet: 3, rider: 3,
  multiband: 4, enhance: 4, sat: 4, patina: 4, chorus: 5, phaser: 5, warp: 5, pump: 5, half: 5,
  stereo: 6, delay: 6, reverb: 6, bloom: 6, build: 7, forge: 3, expanse: 6, lens: 9, contour: 5, grip: 3, carve: 2, crest: 8, gyre: 5, lyric: 1, grove: 6, master: 7, limit: 8, analyzer: 9, chords: 9, keystone: 9, stinRack: 9,
};

/** One strong tool for each job: what the effects list shows. The rest is under More, and the search finds all. */
export const MAIN: readonly BuiltinKind[] = ['tune', 'eq', 'comp', 'limit', 'reverb', 'delay', 'sat', 'multiband', 'deess', 'gate', 'denoise', 'warp', 'enhance', 'filter', 'chorus', 'phaser', 'stereo', 'master'];

/** What engineers commonly reach for first on each kind of sound, most common first (a starting point until the user's own habits take over). */
export const COMMON: Record<Sound, readonly BuiltinKind[]> = {
  vocal: ['tune', 'eq', 'comp', 'deess', 'reverb', 'delay', 'rider', 'sat'],
  drums: ['comp', 'eq', 'sat', 'enhance', 'gate', 'reverb', 'filter', 'multiband'],
  bass: ['eq', 'sat', 'comp', 'pump', 'multiband', 'filter', 'stereo'],
  piano: ['eq', 'comp', 'reverb', 'chorus', 'delay', 'sat'],
  guitar: ['eq', 'comp', 'sat', 'delay', 'reverb', 'chorus'],
  synth: ['eq', 'filter', 'chorus', 'delay', 'reverb', 'sat', 'phaser'],
  fx: ['filter', 'reverb', 'delay', 'warp', 'bloom', 'half'],
  sample: ['eq', 'filter', 'comp', 'sat', 'enhance', 'patina', 'half'],
  bus: ['comp', 'eq', 'sat', 'reverb', 'delay', 'limit'],
  master: ['master', 'eq', 'multiband', 'limit', 'stereo', 'analyzer'],
  other: ['eq', 'comp', 'reverb', 'delay', 'sat', 'filter'],
};

/** Why an effect is suggested, shown under it. */
export type Why =
  | { kind: 'pinned' }
  | { kind: 'sound'; n: number }
  | { kind: 'often'; n: number }
  | { kind: 'after'; key: string }
  | { kind: 'common' };

export interface SuggestInput {
  sound: Sound;
  /** Keys of the effects already on the insert, in chain order. */
  chain: readonly string[];
  /** Keys that can be added here (built-ins listed by the picker, plugins that load). */
  available: readonly string[];
  usage: Usage;
  /** Keys the user pinned, in the order pinned; always suggested first. */
  pins: readonly string[];
  now: number;
  count?: number;
}

const stageOf = (key: string): number | null => (key in STAGE ? STAGE[key as BuiltinKind] : null);

/**
 * The effects to suggest, best first: pinned ones, then by how much the user adds each to this
 * kind of sound (weighted most) and to anything, what is common on it, and whether it fits
 * after the chain's last effect. Effects already on the insert are left out (adding a second is
 * rare, and the list is for what comes next).
 */
export function suggest(o: SuggestInput): { key: string; why: Why }[] {
  const count = o.count ?? 6;
  const avail = new Set(o.available);
  const on = new Set(o.chain);
  const out: { key: string; why: Why }[] = [];
  for (const k of o.pins) if (avail.has(k) && !on.has(k) && out.length < count && !out.some(x => x.key === k)) out.push({ key: k, why: { kind: 'pinned' } });
  const mine = o.usage[o.sound === 'other' ? '*' : o.sound] ?? {}, any = o.usage['*'] ?? {};
  const common = COMMON[o.sound];
  const last = [...o.chain].reverse().find(k => stageOf(k) != null);
  const lastStage = last ? stageOf(last)! : -1;
  /** How much this sound and the user's habits call for `k` (0: nothing does). */
  const want = (k: string) => {
    const ci = common.indexOf(k as BuiltinKind);
    const prior = ci < 0 ? 0 : 1.5 * (common.length - ci) / common.length;
    // habits grow with use but level off (log), so a long habit on drums cannot crowd out what vocals need
    return 2.5 * Math.log1p(decayed(mine[k], o.now)) + 0.7 * Math.log1p(decayed(any[k], o.now)) + prior;
  };
  /** Whether `k` usually comes after the chain's last effect: it orders what is wanted, never adds or drops one. */
  const fit = (k: string) => { const st = stageOf(k); return st == null || lastStage < 0 ? 0 : st >= lastStage ? 0.3 : -0.6; };
  const rest = o.available.filter(k => !on.has(k) && !out.some(x => x.key === k))
    .map(k => [k, want(k)] as const).filter(([, w]) => w > 0)
    .map(([k, w]) => [k, w + fit(k)] as const)
    .sort((a, b) => b[1] - a[1]);
  let saidAfter = false;
  for (const [k] of rest) {
    if (out.length >= count) break;
    const m = mine[k]?.n ?? 0, a = any[k]?.n ?? 0, st = stageOf(k);
    // "after EQ" names the chain once, on the best next step; the rest say why they fit the sound
    const after = !saidAfter && last && st != null && st > lastStage;
    const why: Why = o.sound !== 'other' && m >= 2 ? { kind: 'sound', n: m }
      : a >= 2 ? { kind: 'often', n: a }
      : after ? { kind: 'after', key: last! }
      : { kind: 'common' };
    if (why.kind === 'after') saidAfter = true;
    out.push({ key: k, why });
  }
  return out;
}
