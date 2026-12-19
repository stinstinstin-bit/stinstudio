// Dig for the mock backend (tests and the offline demo): the standard library's files with a
// role from their names, and simple answers for every op the UI sends. The real ranking, map and
// rolls are the engine's (`crates/engine/src/dig`); this only keeps the panel usable without it.
import type { DigArgs, DigKitSlot, DigRole, DigSound, SampleInfo } from './types';

export interface MockDigFile { path: string; name: string; group: string }

const WORDS: [DigRole, RegExp][] = [
  ['kick', /\b(kick|bd|bass ?drum)\b/i], ['snare', /\bsnare|\bsd\b/i], ['clap', /\bclap|snap/i],
  ['openHat', /open ?hat|\boh\b/i], ['hat', /hat|\bhh\b/i], ['ride', /\bride/i], ['crash', /crash|cymbal/i],
  ['perc', /perc|tom|rim|conga|bongo|shaker|tamb|cowbell|clave/i], ['vocal', /vox|vocal|voice/i],
  ['fx', /\bfx\b|riser|impact|sweep|noise/i], ['bass', /bass|\bsub\b|808/i], ['pad', /pad|string/i],
  ['chord', /chord|stab|piano|keys|organ|rhodes/i], ['lead', /lead|pluck|arp|synth|bell/i], ['drums', /loop|groove|beat|top/i],
];

export const mockRole = (name: string, group: string): DigRole => WORDS.find(([, re]) => re.test(name) || re.test(group))?.[0] ?? 'other';

const LANES: [number, string, DigRole][] = [[0, 'Kick', 'kick'], [1, 'Clap', 'clap'], [2, 'Snare', 'snare'], [3, 'Closed hat', 'hat'], [4, 'Open hat', 'openHat'], [13, 'Perc', 'perc'], [5, 'Ride', 'ride'], [12, 'Crash', 'crash']];

function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}

/** Answers one Dig request over `files`; `info` gives a file's (mock) analysis. */
export function mockDig(args: DigArgs, files: MockDigFile[], info: (f: MockDigFile) => SampleInfo): unknown {
  const sound = (f: MockDigFile): DigSound => {
    const i = info(f);
    return { path: f.path, name: f.name, kind: i.kind, dur: i.dur, role: mockRole(f.name, f.group), badge: i.tempo ? `${Math.round(i.tempo.bpm)} BPM` : '', tags: [], bpm: i.tempo?.bpm ?? null, bright: (hash(f.path) % 100) / 100 };
  };
  const all = files.map(sound);
  const find = (p: unknown) => all.find(s => s.path === p);
  switch (args.op) {
    case 'scan': return { files: all.length, analyse: 0, kept: all.length, gone: 0, moved: 0, queued: 0 };
    case 'options': return { kitStyles: ['Rolling tech house', 'Deep house', 'UK garage'], stackGenres: ['Rolling tech house', 'Deep house'], roles: [] };
    case 'search': case 'match': {
      const q = (args.query ?? {}) as { text?: string; roles?: DigRole[]; kind?: string; limit?: number };
      const words = (q.text ?? '').toLowerCase().split(/\s+/).filter(Boolean);
      const hits = all.filter(s => (!q.roles?.length || q.roles.includes(s.role)) && (!q.kind || s.kind === q.kind)
        && words.every(w => `${s.name} ${s.role}`.toLowerCase().includes(w)));
      return { total: all.length, hits: hits.slice(0, q.limit || 200).map(s => ({ ...s, score: 1, shift: 0, ratio: 1, why: [] })) };
    }
    case 'map': return {
      zones: [],
      points: all.filter(s => !args.drums || ['kick', 'snare', 'clap', 'hat', 'openHat', 'perc', 'ride', 'crash'].includes(s.role))
        .map(s => ({ path: s.path, x: (hash(s.path) % 1000) / 1000, y: (hash(s.path + 'y') % 1000) / 1000, role: s.role })),
    };
    case 'near': case 'layer': case 'fill': {
      const me = find(args.path);
      return all.filter(s => s !== me && (!me || s.role === me.role)).slice(0, Number(args.n ?? 10));
    }
    case 'swap': {
      const me = find(args.path);
      const same = all.filter(s => me && s.role === me.role && s !== me);
      return same.length ? same[(Math.abs(Number(args.step ?? 1)) - 1) % same.length] : me ?? null;
    }
    case 'kit': {
      const seed = Number(args.seed ?? 0);
      const locks = (args.locks ?? []) as { lane: number; path: string }[];
      const slots: DigKitSlot[] = LANES.map(([lane, name, role]) => {
        const lock = locks.find(l => l.lane === lane);
        const pool = all.filter(s => s.role === role && s.kind === 'oneShot');
        const pick = lock ? find(lock.path) : pool.length ? pool[(seed + lane) % pool.length] : undefined;
        return { lane, name, role, locked: !!lock, sound: pick ?? null };
      });
      return { style: args.style ?? null, seed, slots };
    }
    case 'stack': return { genre: args.genre ?? 'Rolling tech house', bpm: 124, key: null, layers: [] };
    case 'hum': return { heard: { taps: [], rhythm: [], notes: [], contour: [], bpm: 120 }, pulseNotes: [], melody: [], rhythm: [], kit: [] };
    case 'makeRequest': return { prompt: String(args.text ?? '') || 'house groove', bpm: 124, bars: 4 };
    case 'make': return { path: '', name: '' };
    case 'audition': return { stretch: 1, semis: 0, gain: 1, beats: null };
    case 'stop': case 'check': return null;
    default: throw new Error(`Dig has no op \`${args.op}\``);
  }
}
