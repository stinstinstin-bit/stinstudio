import type { IconDefinition } from '@fortawesome/free-solid-svg-icons';
import { factoryFile } from '../lib/factory';
import { t, type TranslationKey } from '../lib/i18n';
import {
  faDrum, faGuitar, faHeadphones, faMicrophone, faMusic, faRecordVinyl, faWandMagicSparkles, faWaveSquare,
} from '@fortawesome/free-solid-svg-icons';

/** Filled instrument glyph: viewBox + path (Font Awesome Free, CC BY 4.0, or our own 24×24 drawings). */
type Glyph = { vb: string; d: string; label: string; eo?: boolean };

const fa = (i: IconDefinition, label: TranslationKey): Glyph => {
  const [w, h, , , d] = i.icon;
  return { vb: `0 0 ${w} ${h}`, d: Array.isArray(d) ? d.join(' ') : d, get label() { return t(label); } };
};

/** Own drawings where Font Awesome only has Pro icons (piano, bass guitar). */
const PIANO = 'M4 9.5C4 5.91 6.91 3 10.5 3C14.09 3 17 5.91 17 9.5C17 10.74 17.78 11.83 18.96 12.22C20.78 12.83 22 14.54 22 16.46V18C22 19.66 20.66 21 19 21H7C5.34 21 4 19.66 4 18V9.5ZM6.5 14.5H7.75V17C7.75 17.41 8.09 17.75 8.5 17.75C8.91 17.75 9.25 17.41 9.25 17V14.5H10.25V17C10.25 17.41 10.59 17.75 11 17.75C11.41 17.75 11.75 17.41 11.75 17V14.5H12.75V17C12.75 17.41 13.09 17.75 13.5 17.75C13.91 17.75 14.25 17.41 14.25 17V14.5H16.25V17C16.25 17.41 16.59 17.75 17 17.75C17.41 17.75 17.75 17.41 17.75 17V14.5H19.5V18.5H6.5V14.5Z';
const BASS = 'M20.2 1.8C20.9 1.1 22.1 1.1 22.8 1.8C23.4 2.4 23.5 3.3 23 4.1L20.6 7.3C20.1 8 19.2 8.2 18.5 7.8L13.8 12.5C15.1 12.4 16.3 13.2 16.7 14.4C17.2 15.8 16.6 17.3 15.5 18.4L13.4 20.5C11.3 22.6 7.9 22.6 5.8 20.5L4.5 19.2C2.4 17.1 2.4 13.7 4.5 11.6L7.6 8.5C8.7 7.4 10.4 7 11.7 7.7C12.5 8.1 12.9 9 12.6 9.8C12.3 10.5 11.5 10.8 10.8 10.5C10.3 10.3 9.7 10.4 9.3 10.8L8.8 11.3C9.6 11.8 10.6 11.8 11.4 11.2L17.2 5.4C16.8 4.7 17 3.8 17.6 3.2L19.1 1.8H20.2ZM8.3 13.6C8.6 13.3 9.1 13.3 9.4 13.6L11.4 15.6C11.7 15.9 11.7 16.4 11.4 16.7C11.1 17 10.6 17 10.3 16.7L8.3 14.7C8 14.4 8 13.9 8.3 13.6ZM6.2 15.7C6.5 15.4 7 15.4 7.3 15.7L9.3 17.7C9.6 18 9.6 18.5 9.3 18.8C9 19.1 8.5 19.1 8.2 18.8L6.2 16.8C5.9 16.5 5.9 16 6.2 15.7Z';

/** Track icons in picker order. Ids are saved in the project, never rename them. */
export const INST_ICONS: Record<string, Glyph> = {
  vocal: fa(faMicrophone, 'b.ii.vocal'),
  guitar: fa(faGuitar, 'b.ii.guitar'),
  bass: { vb: '0 0 24 24', d: BASS, get label() { return t('b.ii.bass'); }, eo: true },
  piano: { vb: '0 0 24 24', d: PIANO, get label() { return t('b.ii.piano'); }, eo: true },
  drums: fa(faDrum, 'b.ii.drums'),
  synth: fa(faWaveSquare, 'b.ii.synth'),
  sample: fa(faRecordVinyl, 'b.ii.sample'),
  fx: fa(faWandMagicSparkles, 'b.ii.fx'),
  bus: fa(faHeadphones, 'b.ii.bus'),
  other: fa(faMusic, 'b.ii.other'),
};

// Small stroke symbols for controls. Keep the filled glyphs for tiny canvas previews.
const outlines: Record<string, string> = {
  vocal: 'M8 6a4 4 0 0 1 8 0v5a4 4 0 0 1-8 0Z M4 10v1a8 8 0 0 0 16 0v-1 M12 19v3',
  drums: 'M3 10q9-4 18 0v9q-9 4-18 0Z M3 10q9 4 18 0 M8 12v8 M16 12v8 M5 2l6 4 M20 2l-5 3',
  synth: 'M2 12h3l3-9 5 18 3-14 3 5h3',
  bass: 'M4 7c7-8 17 0 10 8l-7 6 M6 11a2 2 0 1 1 0-4 2 2 0 1 1 0 4 M20 8v.4 M20 13v.4',
  piano: 'M3 4h18v16H3z M9 4v16 M15 4v16 M7 5v7 M13 5v7',
  sample: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0 M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
  guitar: 'M12 9c-2-2-4-1-5 2-5 0-6 5-3 8s8 2 8-3c3-1 4-3 2-5Z M10 13l10-10 M18 3h3v3',
  bus: 'M3 15v-3a9 9 0 0 1 18 0v3 M3 14h5v6H3z M16 14h5v6h-5z',
  fx: 'M10 4l2 7 7 2-7 2-2 7-2-7-6-2 6-2Z M19 2v6 M16 5h6',
  other: 'M9 17V6l12-3v12 M9 17a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0 M21 15a3.5 3 0 1 1-7 0 3.5 3 0 1 1 7 0',
};

// Distinguish neighbouring drum lanes without introducing new project icon IDs.
function drumOutline(name: string) {
  if (/\b(kicks?|stopa)\b/i.test(name)) return 'M21 11a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z M6 18l-2 4 M18 18l2 4 M12 20v-6 M10 13h4';
  if (/\b(snares?|werbel)\b/i.test(name)) return 'M3 9h18v9H3z M3 12h18 M7 12v6 M17 12v6 M5 3l8 4 M19 3l-5 3';
  if (/\b((hi[- ]?)?hats?|cymbals?|talerz)\b/i.test(name)) return 'M12 2v3 M3 10Q12 4 21 10Z M3 14h18 M12 14v7 M8 22l4-3 4 3';
  return outlines.drums;
}

export function InstIcon(props: { id?: string | null; size?: number; name?: string }) {
  const g = () => props.id ? INST_ICONS[props.id] : undefined;
  return <>{g() && (
    <svg class="insticon" width={props.size ?? 14} height={props.size ?? 14} viewBox="0 0 24 24"
      fill="none" stroke="currentColor" stroke-width={2.2} stroke-linejoin="round" stroke-linecap="round" aria-label={g()!.label}>
      <path d={props.id === 'drums' && props.name ? drumOutline(props.name) : outlines[props.id!]} />
    </svg>
  )}</>;
}

// ---------------------------------------------------------------- automatic icons
// Shown whenever the user has not picked one: a guess from the name, else from what plays.

const RULES: [RegExp, string][] = [
  // "rap" and "chór" only as words: "Kick Trap" is a drum, "Chord" a synth
  [/vo[ck]|wokal|g[łl]os|\brap\b|\bch[óo]r(?!d)|adlib|\bmic|\bvox|\bvoice|zwrotk|refren|nagran/i, 'vocal'],
  // drum words before bass: "808 Kick" is a drum, "808 Bass" a bass
  [/kick|snare|hat|clap|perc|drum|b[ęe]b|beat|\btoms?\b|cymb|\bride\b|crash|shaker|\brim|stopa|werbel|talerz|conga|bongo|cajon|cowbell|tambo|clave|maraca|\bsnap\b|stick/i, 'drums'],
  [/bass|\bbas\b|\bbasy?\b|808|\bsub\b/i, 'bass'],
  [/piano|pian|keys|rhodes|klaw|organ|organy/i, 'piano'],
  [/guit|gitar/i, 'guitar'],
  [/synth|syntez|lead|\bpad|pluck|arp|chord|akord|string|smycz|bell/i, 'synth'],
  [/\bfx\b|riser|sweep|impact|noise|efekt|transition|whoosh/i, 'fx'],
  [/loop|sampl|vinyl|chop|p[ęe]tl|\btape\b/i, 'sample'],
  [/\bbus\b|send|grup|odsłuch|reverb|delay|pog[łl]os/i, 'bus'],
];

/** Names already guessed: the rules are pure, and the same few names are read on every edit (each pattern, lane and channel). */
const guessed = new Map<string, string | null>();
const GUESSED_MAX = 1024;

/** Icon id guessed from a name, or null. */
export function guessIcon(name: string | null | undefined): string | null {
  if (!name) return null;
  const hit = guessed.get(name);
  if (hit !== undefined) return hit;
  let id: string | null = null;
  for (const [re, r] of RULES) if (re.test(name)) { id = r; break; }
  if (guessed.size >= GUESSED_MAX) guessed.clear();
  guessed.set(name, id);
  return id;
}

/** A track's icon: the picked one, else a guess from its name. */
export const trackIcon = (t: { icon?: string | null; name: string }): string | null => t.icon ?? guessIcon(t.name);

/** What each standard-library group is: the library already knows, the name need not be read. */
const LIB_GROUP_ICON: Record<string, string> = {
  Kicks: 'drums', Snares: 'drums', Claps: 'drums', Hats: 'drums', Cymbals: 'drums', Toms: 'drums', Percussion: 'drums',
  808: 'bass', FX: 'fx',
};
/** The icon of a standard-library file's group, when the group says what the file is (not Tonal, Orchestra, Loops). */
const libIcon = (path: string | null | undefined): string | null => {
  const f = path ? factoryFile(path) : undefined;
  return (f && LIB_GROUP_ICON[f.group]) || null;
};

/** A sample's icon: its standard-library group (Kicks, 808…) when it is one of the library's files, else a guess from its name. */
export function sampleIcon(s: { name: string; path?: string | null }): string | null {
  return libIcon(s.path) ?? guessIcon(s.name);
}

type ChannelKind = 'sample' | 'synth' | 'hybrid' | 'keys' | 'musicbox' | 'resonator' | 'plugin' | 'stinRack';
type ChannelLike = { name: string; kind: ChannelKind; source?: number };
/** A source by id (a sample channel's sample), for icons read from what the sample is. */
export type SourceOf = (id: number) => { name: string; path: string } | undefined;

/** What a channel's sample group or names say it plays (Kick, Lead…), or null when they say nothing. */
export function channelHint(c: ChannelLike, src?: SourceOf): string | null {
  const s = c.kind === 'sample' && c.source != null ? src?.(c.source) : undefined;
  return libIcon(s?.path) ?? guessIcon(c.name) ?? (s ? guessIcon(s.name) : null);
}

/**
 * A Channel Rack row's icon: a standard-library sample's group first (the library knows a
 * "Sleigh Bells" is percussion), then the channel's name, then its sample's name, then
 * 'piano', 'synth' (also a plugin instrument) or 'sample'.
 */
export function channelIcon(c: ChannelLike, src?: SourceOf): string {
  const i = channelHint(c, src);
  if (i) return i;
  if (c.kind === 'keys') return 'piano';
  if (c.kind === 'musicbox' || c.kind === 'resonator') return 'synth';
  return c.kind === 'synth' || c.kind === 'hybrid' || c.kind === 'plugin' || c.kind === 'stinRack' ? 'synth' : 'sample';
}

/**
 * A pattern's icon. A pattern that plays one channel (what "Split by channel" makes) shows that
 * channel's icon: its name repeats the parent pattern's ("Beat – 808"). Otherwise the name, else
 * the most used channel icon among its notes.
 */
export function patternIcon(p: { name: string; notes: readonly { ch: number }[] }, chans: ReadonlyMap<number, ChannelLike>, src?: SourceOf): string | null {
  const ch0 = p.notes[0]?.ch;
  if (ch0 !== undefined && p.notes.every(x => x.ch === ch0)) { const c = chans.get(ch0); if (c) return channelIcon(c, src); }
  const g = guessIcon(p.name); if (g) return g;
  // Notes per channel first, then one icon per channel: a long pattern has thousands of notes on a few channels.
  // Channels keep the order of their first note, so icons keep theirs too and ties go the same way.
  const perCh = new Map<number, number>();
  for (const x of p.notes) perCh.set(x.ch, (perCh.get(x.ch) ?? 0) + 1);
  const n = new Map<string, number>();
  for (const [ch, k] of perCh) { const c = chans.get(ch); if (c) { const id = channelIcon(c, src); n.set(id, (n.get(id) ?? 0) + k); } }
  return mostUsed(n);
}

function mostUsed(n: ReadonlyMap<string, number>): string | null {
  let best: string | null = null, bn = 0;
  for (const [id, k] of n) if (k > bn) { best = id; bn = k; }
  return best;
}

/**
 * Per track, the icon shown when the track has none of its own and its name says nothing ("Track 7"):
 * the most common icon of the clips on it, so the lanes "Split by channel" fills are marked like
 * their clips. Null where the track has its own icon or holds no clip with one.
 */
export function laneAutoIcons(p: {
  tracks: readonly { icon?: string | null; name: string }[];
  clips: readonly { track: number; kind: string; ref: number }[];
  patterns: readonly { id: number; name: string; notes: readonly { ch: number }[] }[];
  channels?: readonly (ChannelLike & { id: number })[];
  sources: readonly { id: number; name: string; path: string }[];
}): (string | null)[] {
  const need = p.tracks.map(t => !trackIcon(t));
  if (!need.some(Boolean)) return p.tracks.map(() => null);
  const srcs = new Map(p.sources.map(s => [s.id, s])), src: SourceOf = id => srcs.get(id);
  const chans = new Map((p.channels ?? []).map(c => [c.id, c]));
  const pats = new Map(p.patterns.map(x => [x.id, x]));
  const patIcon = new Map<number, string | null>(), counts = p.tracks.map(() => new Map<string, number>());
  for (const c of p.clips) {
    if (!need[c.track]) continue;
    let id: string | null = null;
    if (c.kind === 'pat') {
      id = patIcon.get(c.ref) ?? null;
      if (!patIcon.has(c.ref)) { const pt = pats.get(c.ref); id = pt ? patternIcon(pt, chans, src) : null; patIcon.set(c.ref, id); }
    } else if (c.kind === 'audio') { const s = srcs.get(c.ref); id = s ? sampleIcon(s) : null; }
    if (id) counts[c.track].set(id, (counts[c.track].get(id) ?? 0) + 1);
  }
  return counts.map((n, i) => (need[i] ? mostUsed(n) : null));
}

const paths = new Map<string, { p: Path2D; s: number; w: number; h: number; eo: boolean }>();
/** Draw a glyph filled with the current fillStyle into a size×size box at (x, y). */
export function drawGlyph(g: CanvasRenderingContext2D, id: string, x: number, y: number, size: number) {
  const gl = INST_ICONS[id]; if (!gl) return;
  let c = paths.get(id);
  if (!c) { const [, , w, h] = gl.vb.split(' ').map(Number); c = { p: new Path2D(gl.d), s: 1 / Math.max(w, h), w, h, eo: !!gl.eo }; paths.set(id, c); }
  const k = size * c.s;
  g.save(); g.translate(x + (size - c.w * k) / 2, y + (size - c.h * k) / 2); g.scale(k, k); g.fill(c.p, c.eo ? 'evenodd' : 'nonzero'); g.restore();
}
