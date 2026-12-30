// Effect search for the add-effect picker. People type the name of the plugin their hands know
// ("grossbeat", "pro-q", "rc20"), often misspelt or as it sounds ("grosbit", "melodajn"). Each
// built-in effect carries the names of the well-known plugins it stands in for, and matching forgives
// typos and spelling-by-ear, but a real match always wins over a stand-in: typing "fabfilter" lists
// the FabFilter plugins you own first and StinStudio's EQ after them.
import type { BuiltinKind } from '../api/types';
import { editDistance, fold, typoBudget } from './fuzzy';

/**
 * Well-known effects each built-in effect stands in for: plugin and stock-device names across
 * FL Studio, Ableton Live, Logic, Bitwig, REAPER and the common third-party makers. Product names,
 * the same in every language (the translated describing words live in `c.picker.kw.*`).
 */
export const FX_ALIASES: Record<BuiltinKind, readonly string[]> = {
  eq: ['Pro-Q', 'FabFilter Pro-Q', 'Parametric EQ 2', 'Fruity Parametric EQ', 'EQ Eight', 'EQ Three', 'Channel EQ', 'ReaEQ', 'Kirchhoff EQ', 'TDR Nova', 'SlickEQ', 'Pultec', 'EQP-1A', 'Neve 1073', '1073', 'API 550', 'SSL EQ', 'Maag EQ', 'Q10', 'Renaissance EQ', 'Ozone EQ', 'Linear Phase EQ', 'equalizer', 'equaliser'],
  filter: ['Fruity Love Philter', 'Fruity Free Filter', 'Auto Filter', 'AutoFilter', 'Fruity Filter', 'Volcano', 'FilterFreak', 'Love Philter', 'One Knob Filter', 'DJ Filter', 'Ladder Filter', 'Filter 8'],
  comp: ['Pro-C', 'FabFilter Pro-C', 'Glue Compressor', 'Fruity Compressor', 'Fruity Limiter', 'CLA-76', '1176', 'LA-2A', 'LA2A', 'SSL Bus Compressor', 'SSL G-Master', 'Renaissance Compressor', 'VC 76', 'Distressor', 'Kotelnikov', 'Molot', 'DC1A', 'ReaComp', 'Opto', 'VCA compressor'],
  fet: ['1176', 'CLA-76', 'FET compressor', 'Bluey'],
  deess: ['Pro-DS', 'FabFilter Pro-DS', 'Renaissance DeEsser', 'DeEsser', 'R-DeEsser', 'Sibilance', 'De-esser'],
  gate: ['Pro-G', 'FabFilter Pro-G', 'Fruity Gate', 'Drum Gate', 'Noise Gate', 'ReaGate', 'Gate'],
  sat: ['WaveShaper', 'Fruity WaveShaper', 'Distructor', 'Fast Dist', 'Fruity Fast Dist', 'Saturn', 'FabFilter Saturn', 'Decapitator', 'Trash', 'Radiator', 'Fruity Blood Overdrive', 'Fruity Soft Clipper', 'Roar', 'Saturator', 'Drum Buss', 'Pedal', 'Krush', 'Ohmicide', 'Sausage Fattener', 'Kramer Tape', 'J37', 'Softube Tape', 'StandardCLIP', 'KClip', 'Clipper', 'overdrive', 'distortion', 'fuzz'],
  patina: ['RC-20', 'RC20', 'Retro Color', 'XLN RC-20', 'Vinyl', 'iZotope Vinyl', 'SketchCassette', 'Lossy', 'Redux', 'Decimort', 'Bitcrusher', 'Speakerphone', 'Lofi', 'Lo-fi'],
  forge: ['Saturation', 'Distortion', 'Drive', 'Bass', 'Multiband', 'OTT', 'Tape', 'Lo-fi', 'Wear', 'Squash', 'Trash', 'Decapitator', 'Saturn'],
  expanse: ['Reverb', 'Delay', 'Echo', 'Space', 'Room', 'Hall', 'Plate', 'Reverse', 'Shimmer', 'Valhalla', 'Echoboy', 'Tape echo'],
  contour: ['Pump', 'Sidechain', 'Duck', 'Kickstart', 'LFOTool', 'ShaperBox', 'VolumeShaper', 'Trance Gate', 'Gross Beat', 'Half-Speed', 'Warp', 'Filter', 'LFO', 'Wobble', 'Gate'],
  carve: ['EQ', 'Equalizer', 'Parametric', 'Dynamic EQ', 'Pro-Q', 'Soothe', 'Resonance', 'Match EQ', 'Linear phase', 'Mid/Side', 'Sidechain EQ', 'Low cut', 'High cut', 'Notch', 'Tilt'],
  crest: ['Limiter', 'Clipper', 'Mastering', 'Master', 'Loudness', 'LUFS', 'True peak', 'Pro-L', 'Ozone', 'StandardCLIP', 'Maximizer', 'Dither', 'Ceiling'],
  grove: ['Bloom', 'Granular', 'Grains', 'Resonator', 'Shimmer', 'Texture', 'Pad', 'Ambient', 'Portal', 'Arturia Efx', 'Freeze'],
  gyre: ['Fruity Frequency Shifter', 'Chorus', 'Flanger', 'Phaser', 'Rotary', 'Leslie', 'Tremolo', 'Autopan', 'Frequency shifter', 'Ring mod', 'Stereo', 'Width', 'Imager', 'Haas', 'Bass mono', 'Ensemble', 'Dimension'],
  lyric: ['Pitch Correct', 'Auto-Tune', 'Melodyne', 'Tune', 'Harmonizer', 'Harmony', 'Formant', 'Vocal Leveler', 'Vocal Rider', 'Denoise', 'De-hum', 'Breath', 'Vocoder', 'Talkbox', 'Robot'],
  grip: ['Transient Processor', 'Transient Shaper', 'Compressor', 'Dynamics', 'Sidechain', 'Glue', 'FET', '1176', 'LA-2A', 'Opto', 'VCA', 'SSL', 'Pro-C', 'Upward', 'OTT', 'Gate', 'Expander', 'De-esser', 'Transient', 'Multiband'],
  lens: ['Analyzer', 'Meter', 'LUFS', 'Loudness', 'Spectrum', 'SPAN', 'Youlean', 'Correlation', 'Mix check', 'Visualizer', 'Visualiser', 'Waveform', 'Oscilloscope', 'Spectrogram', 'Wave Candy'],
  build: ['Riser', 'Build-up', 'Buildup', 'Transition', 'Transit', 'The Riser', 'uplifter', 'sweep', 'white noise riser', 'snare roll', 'drop'],
  bloom: ['Portal', 'Output Portal', 'Fragments', 'Crystallizer', 'Granulator', 'Shimmer', 'Valhalla Shimmer', 'Resonator', 'Spectral Resonator', 'granular'],
  delay: ['Fruity Delay', 'Fruity Delay 2', 'EchoBoy', 'Timeless', 'FabFilter Timeless', 'H-Delay', 'Fruity Delay 3', 'Delay 3', 'Fruity Delay Bank', 'Simple Delay', 'Ping Pong Delay', 'Echo', 'Valhalla Delay', 'Replika', 'TAL-Dub', 'ReaDelay', 'Tape Delay'],
  reverb: ['Luxeverb', 'Fruity Reeverb', 'Valhalla Room', 'ValhallaRoom', 'Valhalla VintageVerb', 'VintageVerb', 'Valhalla Plate', 'Pro-R', 'FabFilter Pro-R', 'Fruity Reeverb 2', 'Reeverb', 'Fruity Convolver', 'Hybrid Reverb', 'Convolution Reverb', 'Raum', 'ChromaVerb', 'Space Designer', 'Little Plate', 'Seventh Heaven', 'H-Reverb', 'RVerb', 'Cinematic Rooms', 'Supermassive', 'Lexicon', 'ReaVerb'],
  enhance: ['Soundgoodizer', 'Fruity Soundgoodizer', 'Maximus', 'Sausage Fattener', 'OneKnob Louder', 'OneKnob Phatter', 'Fresh Air', 'Vitamin', 'Aural Exciter', 'Enhancer'],
  limit: ['Pro-L', 'FabFilter Pro-L', 'Fruity Limiter', 'L1', 'L2', 'L3', 'Ozone Maximizer', 'Maximizer', 'Smart:limit', 'Elevate', 'Brickwall', 'Limiter'],
  master: ['Ozone', 'iZotope Ozone', 'Mastering Assistant', 'Master Assistant', 'Maximus', 'Fruity Maximus', 'LANDR', 'Lurssen', 'Tonal Balance', 'Mastering'],
  multiband: ['Fruity Multiband Compressor', 'OTT', 'Xfer OTT', 'Maximus', 'Multiband Dynamics', 'Pro-MB', 'FabFilter Pro-MB', 'C4', 'C6', 'Multipressor', 'Multiband Compressor'],
  stereo: ['Utility', 'Stereo Shaper', 'Fruity Stereo Shaper', 'Fruity Stereo Enhancer', 'Stereo Enhancer', 'Ozone Imager', 'Imager', 'S1 Imager', 'MicroShift', 'Wider', 'Panipulator', 'Bass Mono'],
  stinRack: ['Audio Effect Rack', 'Effect Rack', 'Patcher', 'Macro', 'Parallel', 'Chains', 'Snap Heap', 'Multipass'],
  keystone: ['Chords', 'Scaler', 'Chord detector', 'Chord viewer', 'Captain Chords', 'Cthulhu', 'Arpeggiator', 'Bassline generator', 'Chord generator', 'Scale'],
  chords: ['Chordify', 'Chord AI', 'Chord detector', 'Chord finder', 'Chord Track', 'Moises', 'Capo', 'Scaler', 'Chord viewer'],
  analyzer: ['Fruity Spectroman', 'dB Meter', 'SPAN', 'Voxengo SPAN', 'Youlean', 'Youlean Loudness Meter', 'Wave Candy', 'Spectrum', 'Insight', 'Loudness Meter', 'Spectrum Analyzer', 'Correlation Meter'],
  chorus: ['Hyper Chorus', 'Chorus-Ensemble', 'Fruity Chorus', 'TAL-Chorus-LX', 'Juno Chorus', 'Dimension D', 'ValhallaUberMod', 'Choroboros', 'Ensemble'],
  phaser: ['Phaser-Flanger', 'Fruity Phaser', 'Fruity Flanger', 'Flanger', 'Phase 90', 'PhaseMistress', 'Flangus'],
  tune: ['Auto-Tune', 'Autotune', 'Antares Auto-Tune', 'Auto-Tune Pro', 'Melodyne', 'NewTone', 'Pitcher', 'Graillon', 'Waves Tune', 'MetaTune', 'Pitch Correction', 'Flex Pitch'],
  voice: ['Voice', 'Little AlterBoy', 'AlterBoy', 'Graillon', 'Pitch Shifter', 'Pitcher', 'Transposer', 'Harmony Engine', 'Formant'],
  vocoder: ['Fruity Vocoder', 'Vocodex', 'Image-Line Vocodex', 'Orange Vocoder', 'Zynaptiq Orange Vocoder', 'VocalSynth', 'iZotope VocalSynth', 'MVocoder', 'OVox', 'Waves OVox', 'Softube Vocoder', 'XILS Vocoder', 'EMS 5000', 'Fruity Vocoder', 'Ableton Vocoder', 'Talkbox', 'Talk Box', 'Robot Voice', 'LPC'],
  rider: ['Vocal Rider', 'Waves Vocal Rider', 'AutoRider', 'Level Rider'],
  denoise: ['RX', 'iZotope RX', 'Voice De-noise', 'Dialogue Isolate', 'Clarity Vx', 'Goyo', 'NS1', 'X-Noise', 'Z-Noise', 'De-hum', 'Noise Reduction'],
  warp: ['Gross Beat', 'GrossBeat', 'Effectrix', 'Stutter Edit', 'Beat Repeat', 'BeatRepeat', 'dBlue Glitch', 'ShaperBox', 'Trance Gate', 'Tape Stop'],
  pump: ['Kickstart', 'Kickstart 2', 'VolumeShaper', 'LFOTool', 'Duck', 'Sidechain', 'Pump', 'Ducking'],
  half: ['HalfTime', 'Cableguys HalfTime', 'Half Time', 'Time Stretch', 'Slowdown'],
};

/** What an entry is searched by. Every field is free text; `aliases` are names of other products. */
export interface SearchDoc {
  name: string;
  /** The maker of a hosted plugin. */
  vendor?: string;
  /** The plugin's own category ("Fx|EQ"), or a built-in effect's tag. */
  category?: string;
  /** Describing words, translated ("echo", "pogłos"). */
  keywords?: string;
  /** Names of the well-known plugins a built-in effect stands in for. */
  aliases?: readonly string[];
  /** One-line description: matched exactly only (too long and loose for typos). */
  desc?: string;
}

/**
 * How far each field's match is from the best one, within a tier. Tiers come first: a match in the
 * entry's own fields (0) always outranks one only through what it stands in for (1), which outranks
 * a match spelt by ear (2), which outranks a typo (3).
 */
const RANK = { prefix: 0, name: 1, vendor: 2, category: 3, keywords: 4, alias: 5, desc: 6 } as const;
type Field = Exclude<keyof typeof RANK, 'prefix'>;
const BY_EAR = 10, TYPO = 20;
const TIER = 1000;

/**
 * Spelling by ear: the same key for words that sound alike in English or are typed the way a
 * Polish speaker hears them ("grossbeat" ~ "grosbit", "melodyne" ~ "melodajn", "phaser" ~ "fazer").
 */
export function soundKey(w: string): string {
  return w
    .replace(/ph/g, 'f').replace(/ck/g, 'k').replace(/[cq]/g, 'k').replace(/x/g, 'ks').replace(/w/g, 'v').replace(/z/g, 's')
    .replace(/(ee|ea|ie|ei|aj|ai|ay|y)/g, 'i').replace(/(oo|ou)/g, 'u').replace(/au/g, 'o')
    .replace(/([a-z])\1+/g, '$1')
    .replace(/([^aeiou])e\b/g, '$1');
}

/** Words of a text (folded): split on anything but letters and digits. */
const words = (s: string) => fold(s).split(/[^a-z0-9]+/).filter(Boolean);
/** Whole phrases with the gaps squeezed out ("Gross Beat" → "grossbeat"), so "grossbeat" and "gross beat" are one. */
const squeeze = (s: string) => words(s).join('');

/** A field as search terms: its words and, for multi-word phrases, the squeezed phrase. */
interface Terms { words: string[]; phrases: string[] }
function terms(field: string | readonly string[] | undefined): Terms {
  const list = field == null ? [] : typeof field === 'string' ? [field] : field;
  const ws: string[] = [], ps: string[] = [];
  for (const f of list) { ws.push(...words(f)); const p = squeeze(f); if (p) ps.push(p); }
  return { words: ws, phrases: ps };
}

/** Prepared search terms of an entry (build once per entry, match many queries). */
export type Prepared = Record<Field, Terms>;
export function prepare(d: SearchDoc): Prepared {
  return {
    name: terms(d.name), vendor: terms(d.vendor), category: terms(d.category), keywords: terms(d.keywords), alias: terms(d.aliases), desc: terms(d.desc),
  };
}

/** How well one typed word `w` (folded, no gaps) matches one term `t`: 0 prefix, 1 inside, then by ear, then typo; -1 none. */
function matchTerm(w: string, t: string, typos: boolean): number {
  if (t.startsWith(w)) return 0;
  if (w.length >= 2 && t.includes(w)) return 1;
  if (!typos || w.length < 3) return -1;
  const kw = soundKey(w), kt = soundKey(t);
  if (kw.length >= 3 && kt.startsWith(kw)) return BY_EAR;
  const max = typoBudget(w.length), kmax = typoBudget(kw.length);
  if (kmax && editDistance(kw, kt, kmax) <= kmax) return TYPO;
  if (!max) return -1;
  if (editDistance(w, t, max) <= max) return TYPO;
  // a word still being typed: a start of the term, a letter or two longer or shorter
  for (let n = Math.max(1, w.length - max); n <= Math.min(t.length - 1, w.length + max); n++) {
    if (editDistance(w, t.slice(0, n), max) <= max) return TYPO;
  }
  return -1;
}

/** Best match of typed word `w` across an entry's fields as `tier * TIER + rank` (lower is better), or -1. */
function matchWord(w: string, p: Prepared): number {
  let best = -1;
  for (const f of Object.keys(p) as Field[]) {
    const { words: ws, phrases } = p[f];
    const typos = f !== 'desc';
    for (const t of [...phrases, ...ws]) {
      const m = matchTerm(w, t, typos);
      if (m < 0) continue;
      // in the name, a word that starts it ranks above one found inside it
      const rank = f === 'name' ? (m === 0 ? RANK.prefix : RANK.name) : RANK[f];
      const tier = m === TYPO ? 3 : m === BY_EAR ? 2 : f === 'alias' ? 1 : 0;
      const cost = tier * TIER + rank;
      if (best < 0 || cost < best) best = cost;
    }
  }
  return best;
}

/**
 * How well `query` matches an entry: a cost, lower is better (0: the name starts with it), or -1
 * for no match. Every typed word must match somewhere; the whole query without gaps is also tried
 * against whole phrases, so "gross beat", "grossbeat" and "grosbit" all find Gross Beat's stand-in.
 */
export function matchScore(query: string, p: Prepared): number {
  const qs = words(query);
  if (!qs.length) return -1;
  const whole = qs.length > 1 ? matchWord(qs.join(''), p) : -1;
  // the query's tier is its weakest word's; within a tier, the ranks add up
  let tier = 0, sum = 0;
  for (const w of qs) {
    const m = matchWord(w, p);
    if (m < 0) return whole;
    tier = Math.max(tier, Math.floor(m / TIER)); sum += m % TIER;
  }
  const all = tier * TIER + sum;
  return whole >= 0 ? Math.min(whole, all) : all;
}

/** The same for instruments, by the shelf's id (`lib/pluginShelf.ts`): search only, never shown. */
export const INST_ALIASES: Record<string, readonly string[]> = {
  chop: ['Slicex', 'Fruity Slicer', 'Fruity Granulizer', 'DirectWave', 'Simpler', 'Sampler', 'Slicer', 'Kontakt', 'Serato Sample', 'MPC'],
  pulse: ['FPC', 'Fruity Drumpad', 'Drumpad', 'Drumaxx', 'Drum Rack', 'Drum machine', 'BassDrum', 'Battery', '808', 'Drumazon', 'Drumspillage', 'Kick 2'],
  vertex: ['Sytrus', 'Harmor', 'FLEX', 'Serum', 'Serum 2', 'Harmless', 'Vital', 'Massive', 'Massive X', 'Wavetable', 'Morphine', 'Pigments', 'Phase Plant', 'Dune', 'Spire', 'Sylenth1', 'Diva'],
  synth: ['3x Osc', '3xOsc', 'TripleOscillator', 'Toxic Biohazard', 'Poizone', 'GMS', 'Analog', 'Drift', 'Subtractor'],
  keys: ['FL Keys', 'Piano', 'Keyscape', 'Grand piano', 'Strings', 'Pianoteq', 'Addictive Keys', 'Lounge Lizard', 'LABS', 'Kontakt'],
  hybrid: ['Omnisphere', 'Alchemy', 'Hybrid 3', 'Falcon', 'Kontakt', 'Analog Lab', 'Pigments'],
  grove: ['Granulator', 'Granulator III', 'Granulator 3', 'Output Portal', 'Quanta', 'Quanta 2', 'Straylight', 'Fragments'],
  resonator: ['Sculpture', 'Collision', 'Chromaphone', 'Physical modeling', 'Physical modelling', 'Modal synth'],
  musicbox: ['Music box', 'Musicbox', 'Celesta', 'Toy piano'],
};
/** Workflows, not assertions of identical sound or compatibility. */
export const TOOL_ALIASES:Record<string,readonly string[]> = {
  nebula: ['Splice', 'Loopcloud', 'ADSR Sample Manager', 'Sound browser', 'Find sounds'],
  dig: ['Sound Similarity', 'XO', 'Atlas 2', 'Find similar sounds'],
  compass: ['Song guide', 'Production coach', 'Arrangement guide'],
  styles: ['Song templates', 'Project templates', 'Style presets'],
  trackpad: ['XY pad', 'Performance pad', 'Touch control'],
};
/** Recognize a whole familiar product name, even without spaces/hyphens or
 * with a numeric edition suffix. Keep literal matches ahead of suggestions. */
export function exactAlias(query:string, aliases:readonly string[]):string|undefined {
  const q=squeeze(query);if(q.length<2)return undefined;
  return aliases.find(a=>{const k=squeeze(a);return k===q||(k.length>=4&&q.startsWith(k)&&/^\d+$/.test(q.slice(k.length))&&!/\d$/.test(k));});
}
export function nativeCounterpartIds(query:string):{kind:'instrument'|'effect'|'tool';id:string}[] {
  const result:{kind:'instrument'|'effect'|'tool';id:string}[]=[];
  for(const [kind,dict] of [['instrument',INST_ALIASES],['effect',FX_ALIASES],['tool',TOOL_ALIASES]] as const)
    for(const [id,aliases] of Object.entries(dict))if(exactAlias(query,aliases))result.push({kind,id});
  return result;
}
/** What opens a recording to trim and clean it. */
export const EDITOR_ALIASES = ['Edison', 'Audacity', 'RX editor', 'Newtone'];
