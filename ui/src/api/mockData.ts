// Data for the in-browser mock backend: the catalog of crates/engine/src/catalog.rs and the
// demo song of crates/engine/src/demo.rs. Only the mock uses these; the real UI reads `fx_catalog`.
import { VOL_UNITY, type AnyBuiltinKind, type Catalog, type SuiteFace, type VertexCatalog, type SuiteInstCatalog, type PulseCatalog, type Clip, type EqBand, type Note, type ParamDef, type Preset, type Project, type WarpMaps } from './types';
import { defaultBands, loadPreset, newFx } from '../lib/presets';
import { newClip } from '../lib/clipOps';
import { addStarterKit, factoryChannel } from '../lib/factory';
export { demoProject, emptyProject } from '../lib/factory';
import { SYNTH_CATALOG } from './synthCatalog';
import { HYBRID_CATALOG } from './hybridCatalog';
import warpFactoryJson from '../../../crates/engine/src/warp_factory.json?raw';
import warpLibraryJson from '../../../crates/engine/src/warp_library.json?raw';
import pumpCurvesJson from '../../../crates/engine/src/pump_curves.json?raw';
import suiteCatalogJson from './suiteCatalog.json?raw';

/** catalog.rs `warp`: the factory slots, from the same file the engine embeds. */
function warpFactory(): WarpMaps {
  const f = JSON.parse(warpFactoryJson) as WarpMaps;
  return { time: f.time, vol: f.vol };
}

const p = (id: string, label: string, min: number, max: number, def: number, unit: string, log = false): ParamDef => ({ id, label, min, max, def, unit, log });
/** catalog.rs `choice`: a discrete parameter (value = index) shown as buttons. */
const choice = (id: string, label: string, def: number, options: string[]): ParamDef => ({ id, label, min: 0, max: options.length - 1, def, unit: '', log: false, options });

/** The suite effects' tables, presets and faces (written by the engine's ui_fx_catalog_fixture test:
 *  too long to copy by hand). */
type SuiteKind = 'forge' | 'expanse' | 'lens' | 'contour' | 'grip' | 'carve' | 'crest' | 'gyre' | 'lyric' | 'grove';
const SUITE = JSON.parse(suiteCatalogJson) as { types: Record<SuiteKind, { name: string; params: ParamDef[] }>; presets: Record<SuiteKind, Preset[]>; suite: Record<SuiteKind, SuiteFace>; vertex: VertexCatalog; chop: SuiteInstCatalog; pulse: PulseCatalog; grove: SuiteInstCatalog };

const DIVS_PL = ['1/16', '1/8', '1/4', '1/2', '1 takt', '2 takty', '4 takty', '8 taktów'];
const SLOTS = Array.from({ length: 16 }, (_, i) => String(i + 1));
const PARAMS: Record<AnyBuiltinKind, ParamDef[]> = {
  forge: SUITE.types.forge.params, expanse: SUITE.types.expanse.params, lens: SUITE.types.lens.params,
  contour: SUITE.types.contour.params, grip: SUITE.types.grip.params, carve: SUITE.types.carve.params, crest: SUITE.types.crest.params,
  gyre: SUITE.types.gyre.params, lyric: SUITE.types.lyric.params, grove: SUITE.types.grove.params,
  eq: [p('out', 'Output', -18, 18, 0, 'dB')],
  comp: [p('thr', 'Thresh', -60, 0, -18, 'dB'), p('ratio', 'Ratio', 1, 20, 4, ':1', true), p('att', 'Attack', 0.1, 100, 10, 'ms', true),
    p('rel', 'Release', 10, 1000, 150, 'ms', true), p('gain', 'Makeup', 0, 24, 0, 'dB'), choice('det', 'Detect', 0, ['Peak', 'RMS'])],
  // catalog.rs SAT (dsp::saturator::idx order)
  sat: [choice('style', 'Style', 0, ['Taśma', 'Konsola', 'Transformator', 'Trioda', 'Pentoda']), p('drive', 'Drive', 0, 100, 40, '%'),
    choice('punish', 'Punish', 0, ['Off', 'On']), p('lowcut', 'Low cut', 10, 1000, 10, 'Hz', true), p('thump', 'Thump', 0, 100, 0, '%'),
    p('tone', 'Tone', -100, 100, 0, '%'), p('highcut', 'High cut', 500, 20000, 20000, 'Hz', true), choice('steep', 'Steep', 0, ['Off', 'On']),
    choice('auto', 'Auto gain', 1, ['Off', 'On']), p('mix', 'Mix', 0, 100, 100, '%'), p('out', 'Output', -24, 12, 0, 'dB'),
    choice('hq', 'Oversampling', 0, ['2×', '4×'])],
  // catalog.rs DELAY (dsp::delay::idx order)
  delay: [p('input', 'Input', 0, 100, 100, '%'), choice('sync', 'Sync', 0, ['Tempo', 'ms']), p('beats', 'Time', 1 / 48, 4, 0.75, 'beat', true),
    p('time', 'Time', 1, 2000, 375, 'ms', true), choice('keep', 'Keep pitch', 0, ['Off', 'On']), p('smooth', 'Smoothing', 0, 100, 40, '%'),
    p('offset', 'Offset', -100, 100, 0, '%'), p('pan', 'Pan', -100, 100, -60, '%'), choice('model', 'Model', 1, ['Mono', 'Stereo', 'Ping-pong', 'Off']),
    p('spread', 'Stereo', 0, 100, 100, '%'), p('fb', 'Feedback', 0, 125, 35, '%'), choice('ftype', 'Filter', 1, ['Off', 'LP', 'HP', 'BP']),
    p('cutoff', 'Cutoff', 20, 20000, 6000, 'Hz', true), p('res', 'Resonance', 0, 100, 0, '%'), p('srate', 'Sample rate', 500, 48000, 48000, 'Hz', true),
    p('bits', 'Bits', 2, 24, 24, 'bit'), choice('dist', 'Distortion', 1, ['Limit', 'Sat']), p('level', 'Threshold', -36, 0, 0, 'dB'),
    p('knee', 'Knee', 0, 100, 50, '%'), p('sym', 'Symmetry', 0, 100, 0, '%'), p('diff', 'Diffusion', 0, 100, 0, '%'),
    p('dspread', 'Diff. spread', 0, 100, 50, '%'), p('rate', 'LFO rate', 0.05, 20, 0.5, 'Hz', true), p('mtime', 'Mod time', 0, 100, 0, '%'),
    p('mcut', 'Mod cutoff', 0, 100, 0, '%'), p('mix', 'Wet', 0, 100, 25, '%'), p('tone', 'Tone', -100, 100, 0, '%'), p('dry', 'Dry', 0, 100, 100, '%'),
    p('duck', 'Ducking', 0, 12, 0, 'dB')],
  // catalog.rs REVERB / LIMIT (v2)
  reverb: [p('size', 'Decay', 0.2, 20, 1, 's', true), p('pre', 'Pre-delay', 0, 150, 25, 'ms'), p('lo', 'Low cut', 20, 1000, 300, 'Hz', true),
    p('hi', 'High cut', 2000, 16000, 7000, 'Hz', true), p('width', 'Width', 0, 100, 100, '%'), p('mix', 'Mix', 0, 100, 15, '%'),
    p('tone', 'Tone', -100, 100, 0, '%'), choice('space', 'Space', 0, ['Plate', 'Room', 'Hall', 'Ambience']), p('duck', 'Ducking', 0, 12, 0, 'dB'),
    p('early', 'Early', 0, 100, 50, '%'), p('bass', 'Bass decay', 0.5, 1.5, 1, '×'), p('mod', 'Modulation', 0, 100, 50, '%')],
  enhance: [choice('mode', 'Character', 0, ['Clean', 'Warm', 'Bright', 'Smash']), p('amount', 'Amount', 0, 100, 40, '%'), choice('match', 'Same loudness', 0, ['Off', 'On'])],
  limit: [p('gain', 'Gain', 0, 24, 0, 'dB'), p('ceil', 'Ceiling', -12, 0, -1, 'dBTP'), p('rel', 'Release', 10, 1000, 80, 'ms', true),
    choice('auto', 'Auto release', 1, ['Off', 'On']), p('look', 'Lookahead', 1, 5, 3, 'ms'), p('link', 'Stereo link', 0, 100, 100, '%'), p('out', 'Output', -12, 0, 0, 'dB')],
  fet: [p('input', 'Input', 0, 36, 8, 'dB'), p('output', 'Output', -24, 12, 0, 'dB'), choice('ratio', 'Ratio', 0, ['4', '8', '12', '20', 'All']),
    p('attack', 'Attack', 20, 800, 300, 'µs', true), p('release', 'Release', 50, 1100, 300, 'ms', true), p('mix', 'Mix', 0, 100, 100, '%')],
  deess: [p('thr', 'Threshold', -60, 0, -32, 'dB'), p('range', 'Range', 0, 24, 8, 'dB'), p('freq', 'Freq', 2000, 16000, 6000, 'Hz', true),
    choice('mode', 'Mode', 0, ['Split', 'Wide']), p('look', 'Lookahead', 0, 15, 5, 'ms'), choice('listen', 'Listen', 0, ['Off', 'S']),
    choice('detect', 'Detect', 0, ['Absolute', 'Relative'])],
  denoise: [p('reduction', 'Reduction', 0, 40, 12, 'dB'), p('sens', 'Sensitivity', 0, 100, 50, '%'), p('smooth', 'Smoothing', 0, 100, 50, '%'),
    choice('learn', 'Profile', 0, ['Adaptive', 'Hold']), choice('listen', 'Listen', 0, ['Off', 'Noise'])],
  tune: [choice('key', 'Key', 0, ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']),
    choice('scale', 'Scale', 0, ['Chromatic', 'Major', 'Minor', 'Maj pent', 'Min pent', 'Harm minor', 'Blues', 'Dorian', 'Phrygian', 'Phryg dom', 'Lydian', 'Mixolydian']),
    p('retune', 'Retune', 0, 400, 20, 'ms'), p('humanize', 'Humanize', 0, 100, 0, '%'), p('flex', 'Flex', 0, 100, 0, '%'),
    p('vibrato', 'Vibrato', 0, 100, 0, '%'), p('transpose', 'Transpose', -12, 12, 0, 'st'), p('formant', 'Formant', -12, 12, 0, 'st'),
    choice('voice', 'Voice', 0, ['Auto', 'Low male', 'Male', 'Female', 'Soprano'])],
  voice: [choice('mode', 'Mode', 0, ['Transpose', 'Quantize', 'Robot']), p('pitch', 'Pitch', -12, 12, 0, 'st'), p('formant', 'Formant', -12, 12, 0, 'st'),
    choice('link', 'Link', 0, ['Off', 'On']), p('drive', 'Drive', 0, 30, 0, 'dB'), p('out', 'Output', -24, 12, 0, 'dB')],
  // catalog.rs RIDER (order = rider::idx)
  rider: [p('amount', 'Amount', 0, 100, 75, '%'), p('phrase', 'Phrase', 0, 100, 45, '%'), p('up', 'Max boost', 0, 12, 5, 'dB'),
    p('down', 'Max cut', 0, 12, 6, 'dB'), choice('speed', 'Speed', 0, ['Sung', 'Rap']), choice('auto', 'Auto target', 1, ['Off', 'On']),
    p('target', 'Target', -60, 0, -24, 'dB'), p('floor', 'Noise floor', -100, -20, -70, 'dB'), choice('look', 'Look-ahead', 2, ['Krótki (+0,3 s opóźnienia)', 'Długi (+1–1,6 s opóźnienia)', 'Na żywo']),
    p('out', 'Output', -24, 24, 0, 'dB'), p('gate', 'Gate', -100, -10, -60, 'dB')],
  // catalog.rs HALF (order = dsp::halftime::idx)
  // catalog.rs WARP (dsp::warp::idx order)
  warp: [choice('tslot', 'Time slot', 0, SLOTS), choice('vslot', 'Volume slot', 0, SLOTS), choice('trig', 'Trigger sync', 0, ['Off', '1/16', '1/8', '1/4', '1/2', '1 takt']),
    choice('pos', 'Position', 0, ['Song', 'Trigger']), choice('oneshot', 'One-shot', 0, ['Off', 'On']), choice('hold', 'Hold', 0, ['Off', 'Poprzedni takt', 'Następny takt']),
    p('tmix', 'Time mix', 0, 100, 100, '%'), p('vmix', 'Volume mix', 0, 100, 100, '%'), p('att', 'Attack', 0, 500, 0, 'ms'), p('rel', 'Release', 0, 1000, 0, 'ms'),
    p('tns', 'Tension', -100, 100, 0, '%'), choice('click', 'Click reduction', 1, ['Off', 'On']), choice('attack', 'Attack protect', 1, ['Off', 'On']), choice('dc', 'DC removal', 1, ['Off', 'On']),
    choice('len', 'Length', 2, ['1/4', '1/2', '1 takt', '2 takty', '4 takty']),
    choice('keys', 'MIDI keys', 0, ['Off', 'Switch', 'While held']), choice('keylo', 'First key', 3, ['C-1', 'C0', 'C1', 'C2', 'C3', 'C4', 'C5', 'C6', 'C7'])],
  // catalog.rs PUMP (dsp::pump::idx order)
  pump: [choice('curve', 'Curve', 0, ['Punch', 'Dip', 'Classic', 'Smooth', 'Linear', 'Late', 'Tight', 'Wide', 'Sub', 'Sub hold', 'Trim', 'Trim fade', 'Suck', 'Swell', 'Pulse', 'Bounce']),
    choice('len', 'Length', 1, ['1/8', '1/4', '1/2', '1/1']), p('mix', 'Mix', 0, 100, 80, '%'), p('slope', 'Slope', -100, 100, 0, '%'),
    choice('trig', 'Trigger', 0, ['Sync', 'Audio', 'MIDI']), p('thr', 'Threshold', -60, 0, -24, 'dB'), p('hold', 'Hold-off', 10, 500, 60, 'ms', true),
    choice('split', 'Bands', 0, ['Full', 'Split']), p('xover', 'Crossover', 40, 1000, 150, 'Hz', true), p('lo', 'Low', 0, 100, 100, '%'), p('hi', 'High', 0, 100, 0, '%')],
  // catalog.rs CHORUS / PHASER (dsp::modulation::chorus_idx / phaser_idx order)
  chorus: [choice('mode', 'Mode', 0, ['Chorus', 'Ensemble', 'Vibrato']), choice('sync', 'Rate', 0, ['Hz', 'Tempo']), p('rate', 'Rate', 0.05, 10, 0.6, 'Hz', true),
    choice('div', 'Rate', 4, ['1/16', '1/8', '1/4', '1/2', '1 takt', '2 takty', '4 takty', '8 taktów']), p('depth', 'Depth', 0, 100, 40, '%'), p('delay', 'Delay', 2, 40, 12, 'ms', true),
    p('fb', 'Feedback', -90, 90, 0, '%'), p('width', 'Width', 0, 200, 100, '%'), p('hp', 'Safe bass', 20, 1000, 20, 'Hz', true),
    p('tone', 'Tone', 1000, 20000, 20000, 'Hz', true), p('mix', 'Mix', 0, 100, 50, '%')],
  phaser: [choice('stages', 'Stages', 1, ['2', '4', '6', '8', '12']), choice('sync', 'Rate', 0, ['Hz', 'Tempo']), p('rate', 'Rate', 0.02, 10, 0.4, 'Hz', true),
    choice('div', 'Rate', 4, ['1/16', '1/8', '1/4', '1/2', '1 takt', '2 takty', '4 takty', '8 taktów']), p('center', 'Center', 100, 8000, 800, 'Hz', true), p('depth', 'Depth', 0, 100, 70, '%'),
    p('fb', 'Feedback', -95, 95, 30, '%'), p('stereo', 'Stereo', 0, 180, 90, '°'), p('mix', 'Mix', 0, 100, 50, '%')],
  // catalog.rs GATE (dsp::gate::idx order); ratio 100 = hard gate (∞), floor −80 = silence
  gate: [p('thr', 'Thresh', -80, 0, -40, 'dB'), p('hyst', 'Hysteresis', 0, 24, 4, 'dB'), p('ratio', 'Ratio', 1, 100, 100, ':1', true),
    p('floor', 'Floor', -80, 0, -80, 'dB'), p('att', 'Attack', 0.1, 50, 1, 'ms', true), p('hold', 'Hold', 0, 500, 40, 'ms'),
    p('rel', 'Release', 5, 2000, 120, 'ms', true), choice('look', 'Lookahead', 0, ['0 ms', '1 ms', '2 ms', '5 ms', '10 ms']), choice('mode', 'Mode', 0, ['Gate', 'Duck']),
    p('schp', 'SC low cut', 20, 4000, 20, 'Hz', true), p('sclp', 'SC high cut', 200, 20000, 20000, 'Hz', true), choice('det', 'Detect', 0, ['Peak', 'RMS']),
    choice('listen', 'SC listen', 0, ['Off', 'On'])],
  // catalog.rs FILTER (dsp::filter::idx order)
  filter: [choice('type', 'Type', 1, ['LP', 'Ladder', 'HP', 'BP', 'Notch', 'DJ']), p('cutoff', 'Cutoff', 20, 20000, 1600, 'Hz', true), p('res', 'Resonance', 0, 100, 25, '%'),
    choice('slope', 'Slope', 1, ['12 dB', '24 dB']), p('drive', 'Drive', 0, 24, 0, 'dB'), p('dj', 'Position', -100, 100, 0, '%'),
    choice('sync', 'Rate', 1, ['Hz', 'Tempo']), p('rate', 'Rate', 0.05, 20, 1, 'Hz', true), choice('div', 'Rate', 2, DIVS_PL),
    choice('shape', 'Shape', 0, ['Sine', 'Triangle', 'Saw up', 'Saw down', 'Square', 'S&H']), p('lfo', 'LFO depth', -5, 5, 0, 'oct'), p('stereo', 'Stereo', 0, 180, 0, '°'),
    p('env', 'Env depth', -6, 6, 0, 'oct'), p('eatt', 'Env attack', 1, 200, 10, 'ms', true), p('erel', 'Env release', 10, 1000, 150, 'ms', true),
    choice('clip', 'Soft clip', 1, ['Off', 'On'])],
  // catalog.rs STEREO (dsp::stereo::idx order)
  stereo: [p('width', 'Width', 0, 200, 100, '%'), p('spread', 'Spread', 0, 100, 0, '%'), choice('bass', 'Bass mono', 0, ['Off', 'On']),
    p('bassf', 'Mono below', 40, 500, 120, 'Hz', true), p('gain', 'Gain', -60, 24, 0, 'dB'), p('pan', 'Pan', -100, 100, 0, '%'),
    choice('invl', 'Invert L', 0, ['Off', 'On']), choice('invr', 'Invert R', 0, ['Off', 'On']), choice('swap', 'Swap L/R', 0, ['Off', 'On'])],
  // catalog.rs ANALYZER
  analyzer: [choice('target', 'Target', 1, ['Off', 'Streaming −14', 'Loud −9', 'Broadcast −23']), choice('slope', 'Slope', 2, ['0 dB', '3 dB', '4.5 dB'])],
  // catalog.rs CHORDS
  chords: [choice('detail', 'Chords', 0, ['Full', 'Simple']), choice('capo', 'Capo', 0, ['None', '1', '2', '3', '4', '5', '6', '7']), choice('names', 'Names', 0, ['Sounding', 'Capo shapes'])],
  stinRack: [],
  keystone: [choice('detail', 'Chords', 0, ['Full', 'Simple']), choice('capo', 'Capo', 0, ['None', '1', '2', '3', '4', '5', '6', '7']), choice('names', 'Names', 0, ['Sounding', 'Capo shapes'])],
  // catalog.rs MULTIBAND (dsp::multiband::idx order)
  multiband: [p('depth', 'Depth', 0, 100, 40, '%'), p('time', 'Time', 10, 1000, 100, '%', true), p('up', 'Upward', 0, 200, 100, '%'),
    p('down', 'Downward', 0, 200, 100, '%'), p('in', 'In gain', -24, 24, 0, 'dB'), p('out', 'Out gain', -24, 24, 0, 'dB'),
    p('xlo', 'Low / mid', 30, 1000, 88.3, 'Hz', true), p('xhi', 'Mid / high', 500, 16000, 2500, 'Hz', true),
    p('gl', 'Low gain', -24, 24, 0, 'dB'), p('gm', 'Mid gain', -24, 24, 0, 'dB'), p('gh', 'High gain', -24, 24, 0, 'dB'),
    p('dl', 'Low down thresh', -72, 0, -33.8, 'dB'), p('dm', 'Mid down thresh', -72, 0, -30.3, 'dB'), p('dh', 'High down thresh', -72, 0, -35.5, 'dB'),
    p('ul', 'Low up thresh', -90, 0, -40.8, 'dB'), p('um', 'Mid up thresh', -90, 0, -41.8, 'dB'), p('uh', 'High up thresh', -90, 0, -40.8, 'dB')],
  // catalog.rs PATINA (dsp::patina::idx order)
  patina: [p('amount', 'Magnitude', 0, 100, 100, '%'),
    p('noise', 'Noise', 0, 100, 0, '%'), choice('ntype', 'Noise type', 0, ['Winyl', 'Winyl — kurz', 'Szelak 78', 'Kaseta', 'Taśma szpulowa', 'Brum']),
    p('ntone', 'Noise tone', -100, 100, 0, '%'), p('nfollow', 'Follow', -100, 100, 0, '%'), choice('nroute', 'Noise route', 0, ['Po', 'Przed']),
    p('wobble', 'Wobble', 0, 100, 0, '%'), p('wrate', 'Wow rate', 0.1, 8, 0.6, 'Hz', true), p('flutter', 'Flutter', 0, 100, 25, '%'), p('wstereo', 'Wobble stereo', 0, 100, 0, '%'),
    p('drive', 'Drive', 0, 100, 0, '%'), choice('dstyle', 'Drive style', 0, ['Taśma', 'Konsola', 'Transformator', 'Trioda', 'Pentoda']),
    p('dlow', 'Band low', 20, 2000, 20, 'Hz', true), p('dhigh', 'Band high', 500, 20000, 20000, 'Hz', true),
    p('digital', 'Digital', 0, 100, 0, '%'), p('srate', 'Rate', 1000, 48000, 12000, 'Hz', true), p('bits', 'Bits', 2, 16, 12, 'bit'), p('dsmooth', 'Smooth', 0, 100, 40, '%'),
    p('wear', 'Wear', 0, 100, 0, '%'), choice('tape', 'Tape', 0, ['Kaseta', 'Taśma 19 cm/s', 'Taśma 38 cm/s']), p('drops', 'Dropouts', 0, 100, 0, '%'), choice('dstereo', 'Dropouts stereo', 0, ['Mono', 'Stereo']),
    p('wander', 'Wander', 0, 100, 30, '%'), p('lowcut', 'Low cut', 20, 1000, 20, 'Hz', true), p('highcut', 'High cut', 1000, 20000, 20000, 'Hz', true),
    p('tone', 'Tone', -100, 100, 0, '%'), p('width', 'Width', 0, 200, 100, '%'), p('out', 'Output', -24, 12, 0, 'dB')],
  // catalog.rs BLOOM (dsp::bloom::idx order)
  bloom: [choice('route', 'Routing', 0, ['Serial', 'Modal', 'Parallel']),
    p('gmix', 'Grains', 0, 100, 100, '%'), p('gsize', 'Grain size', 10, 800, 240, 'ms', true), p('gdens', 'Density', 1, 48, 18, '/s', true),
    choice('gsync', 'Grain sync', 0, ['Free', '1/32', '1/16', '1/8', '1/4', '1/2', '1 bar']), p('gspray', 'Spray', 0, 4, 0.45, 's'),
    p('gpitch', 'Grain pitch', -24, 24, 0, 'st'), choice('gpmode', 'Pitch spray mode', 1, ['Octaves', 'Oct + 5th', 'Detune', 'Free', 'Scale']),
    p('gpspray', 'Pitch spray', 0, 100, 35, '%'), p('grev', 'Reverse', 0, 100, 75, '%'), p('gpan', 'Pan spread', 0, 100, 85, '%'),
    p('gfb', 'Grain feedback', 0, 80, 35, '%'), choice('ghold', 'Hold', 0, ['Off', 'On']),
    p('rmix', 'Resonate', 0, 100, 0, '%'), choice('rkey', 'Key', 0, ['Song', 'C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']),
    choice('rscale', 'Scale', 0, ['Song', 'Chromatic', 'Major', 'Minor', 'Maj pent', 'Min pent']), choice('rvoice', 'Voicing', 1, ['Fifths', 'Triad', 'Scale']),
    p('rdecay', 'Decay', 0.02, 12, 1.5, 's', true), p('rbright', 'Brightness', 0, 100, 50, '%'), p('rinharm', 'Inharmonicity', 0, 100, 0, '%'),
    p('smix', 'Shimmer', 0, 100, 40, '%'), choice('spitch', 'Interval', 0, ['+12', '+7', '−12', '+24', '±12', 'Detune', 'Rev +12']),
    p('samt', 'Shift', 0, 100, 0, '%'), p('sfb', 'Feedback', 0, 98, 75, '%'), p('sdiff', 'Diffusion', 0, 100, 90, '%'),
    p('stime', 'Time', 15, 1500, 180, 'ms', true), choice('ssync', 'Time sync', 0, ['Free', '1/16', '1/8', '1/8.', '1/4', '1/4.', '1/2']),
    p('sdamp', 'Damping', 800, 16000, 3500, 'Hz', true),
    p('density', 'Density', -100, 100, 0, '%'), p('pitch', 'Pitch', -100, 100, 0, '%'), p('motion', 'Motion', -100, 100, 0, '%'), p('space', 'Space', -100, 100, 0, '%'),
    p('duck', 'Duck', 0, 100, 0, '%'), p('lowcut', 'Low cut', 20, 1000, 140, 'Hz', true), p('highcut', 'High cut', 1000, 20000, 20000, 'Hz', true),
    choice('lrate', 'Pulse rate', 0, ['Off', '1/16', '1/8', '1/4', '1/2', '1 bar', '2 bars']), choice('lshape', 'Pulse shape', 0, ['Sine', 'Triangle', 'Ramp', 'Square', 'Random']),
    p('ldepth', 'Pulse depth', 0, 100, 50, '%'), choice('ltarget', 'Pulse target', 0, ['Filter', 'Pump', 'Grains', 'Pitch']),
    p('fcut', 'Filter', 200, 20000, 20000, 'Hz', true), p('fres', 'Resonance', 0, 100, 0, '%'), p('drive', 'Drive', 0, 100, 0, '%')],
  // catalog.rs MASTER (dsp::master::idx order)
  master: [choice('target', 'Target', 1, ['Dynamic −16', 'Streaming −14', 'Balanced −12', 'Loud −10', 'Club −8']),
    p('drive', 'Loudness', 0, 24, 0, 'dB'), p('ceil', 'Ceiling', -6, 0, -1, 'dBTP'), p('tone', 'Tone', 0, 100, 100, '%'),
    p('sub', 'Sub', -6, 6, 0, 'dB'), p('low', 'Low', -6, 6, 0, 'dB'), p('mid', 'Mid', -6, 6, 0, 'dB'), p('pres', 'Presence', -6, 6, 0, 'dB'), p('air', 'Air', -6, 6, 0, 'dB'),
    p('xlo', 'Low / mid', 40, 500, 120, 'Hz', true), p('xhi', 'Mid / high', 1000, 8000, 2800, 'Hz', true),
    p('tl', 'Low thresh', -40, 0, 0, 'dB'), p('tm', 'Mid thresh', -40, 0, 0, 'dB'), p('th', 'High thresh', -40, 0, 0, 'dB'),
    p('ratio', 'Ratio', 1, 4, 2, ':1'), p('wl', 'Low width', 0, 150, 100, '%'), p('wm', 'Mid width', 0, 150, 100, '%'), p('wh', 'High width', 0, 150, 100, '%'),
    p('clip', 'Clip', 0, 100, 0, '%'), choice('match', 'Level match', 0, ['Off', 'On']),
    p('gl', 'Low level', -12, 12, 0, 'dB'), p('gm', 'Mid level', -12, 12, 0, 'dB'), p('gh', 'High level', -12, 12, 0, 'dB'), p('gt', 'Glue time', 25, 400, 100, '%', true),
    p('punch', 'Punch', 0, 100, 0, '%')],
  // catalog.rs VOCODER (dsp::vocoder::idx order)
  vocoder: [
    choice('engine', 'Engine', 0, ['Filterbank', 'LPC']),
    choice('source', 'Carrier', 0, ['Internal', 'Sidechain', 'On Carrier', 'Self']),
    choice('wave', 'Wave', 0, ['Saw', 'Pulse', 'Glottal', 'Chord', 'Noise']),
    choice('note', 'Note', 0, ['Song', 'C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']),
    p('oct', 'Octave', -2, 2, 0, 'oct'),
    choice('bands', 'Bands', 2, ['8', '16', '24', '32']),
    choice('scale', 'Scale', 0, ['ERB', 'Log', 'Retro']),
    choice('slope', 'Slope', 0, ['12 dB', '18 dB', '24 dB']),
    p('formant', 'Formant', -12, 12, 0, 'st'),
    p('bw', 'Bandwidth', 25, 200, 100, '%'),
    p('depth', 'Depth', 0, 200, 100, '%'),
    p('tilt', 'Tilt', -100, 100, 0, '%'),
    p('attack', 'Attack', 0.5, 50, 3, 'ms', true),
    p('release', 'Release', 15, 500, 55, 'ms', true),
    choice('det', 'Detect', 0, ['Peak', 'RMS']),
    p('hold', 'Min hold', 0, 30, 4, 'ms'),
    p('enhance', 'Enhance', 0, 100, 60, '%'),
    p('drive', 'Drive', 0, 100, 15, '%'),
    p('unvoiced', 'Unvoiced', 0, 100, 35, '%'),
    p('uvsens', 'UV sens', 0, 100, 50, '%'),
    choice('uvspd', 'UV speed', 0, ['Fast', 'Slow']),
    p('hf', 'HF through', 0, 100, 20, '%'),
    p('traces', 'Traces', 0, 100, 0, '%'),
    choice('freeze', 'Freeze', 0, ['Off', 'On']),
    p('width', 'Width', 0, 100, 50, '%'),
    p('gate', 'Band gate', -80, -10, -65, 'dB'),
    p('level', 'Leveler', 0, 100, 40, '%'),
    p('punch', 'Punch', 0, 100, 35, '%'),
    p('mix', 'Mix', 0, 100, 100, '%'),
    p('out', 'Output', -24, 12, 0, 'dB'),
  ],
  half: [choice('speed', 'Speed', 1, ['1.5×', '2×', '4×']), choice('loop', 'Loop', 4, ['1/16', '1/8', '1/4', '1/2', '1 takt', '2 takty', '4 takty', '8 taktów']),
    p('smooth', 'Smooth', -100, 100, 10, '%'), p('lo', 'Band low', 20, 20000, 20, 'Hz', true), p('hi', 'Band high', 20, 20000, 20000, 'Hz', true),
    choice('solo', 'Band solo', 0, ['Off', 'On']), p('mix', 'Mix', 0, 100, 100, '%')],
  // catalog.rs BUILD (dsp::build::params::PARAMS order)
  build: [p('build', 'BUILD', 0, 100, 0, '%'), choice('mode', 'Mode', 0, ['Bars', 'Hand', 'Wash', 'Trigger']),
    choice('length', 'Length', 3, ['1 bar', '2 bars', '4 bars', '8 bars', '16 bars', '32 bars']),
    choice('curve', 'Curve', 1, ['Linear', 'Rise', 'S', 'Late']), choice('dir', 'Direction', 0, ['Up', 'Down']),
    choice('gap', 'Gap', 2, ['Off', '1/4 bar', '1/2 bar', '1 bar']), choice('tails', 'Tails', 0, ['Cut', 'Keep']),
    choice('hit', 'Hit', 0, ['None', 'Impact', 'Sub drop', 'Reverse kick', 'Downlifter']), p('headroom', 'Headroom', 0, 6, 3, 'dB'),
    p('sweep', 'Sweep', 0, 100, 70, '%'), p('sweep_in', 'Sweep entry', 0, 90, 0, '%'),
    choice('sweep_curve', 'Sweep curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']), choice('dip', 'Dip', 0, ['Off', 'On']),
    p('lowcut', 'Low cut', 60, 400, 120, 'Hz', true), p('space', 'Space', 0, 100, 60, '%'), p('space_in', 'Space entry', 0, 90, 25, '%'),
    choice('space_curve', 'Space curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']),
    choice('echo', 'Echo time', 1, ['1/4', 'Dotted 1/8', '1/8', '1/16']), choice('wash', 'Wash', 0, ['Off', 'On']),
    p('sduck', 'Ducking', 0, 12, 0, 'dB'), p('air', 'Air', 0, 100, 50, '%'), p('air_in', 'Air entry', 0, 90, 0, '%'),
    choice('air_curve', 'Air curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']), choice('color', 'Noise colour', 0, ['White', 'Pink']),
    p('peak', 'Noise peak early', 0, 50, 25, '%'), choice('tone', 'Tone', 1, ['Saw', 'Supersaw', 'Shepard']),
    p('tone_lvl', 'Tone level', 0, 100, 0, '%'), p('roll', 'Roll', 0, 100, 0, '%'), p('roll_in', 'Roll entry', 0, 90, 0, '%'),
    choice('roll_curve', 'Roll curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']),
    choice('rhit', 'Roll hit', 0, ['909 snare', 'Clap', 'Noise tick', 'Rim']), choice('steps', 'Steps', 0, ['Late', 'Even', 'Early']),
    p('fill', 'Fill', 0, 100, 0, '%'), p('swing', 'Swing', 0, 50, 0, '%'), p('width', 'Width', 0, 100, 60, '%'),
    p('width_in', 'Width entry', 0, 90, 0, '%'), choice('width_curve', 'Width curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']),
    p('mono_hz', 'Mono below', 80, 250, 150, 'Hz', true), p('crush', 'Crush', 0, 100, 0, '%'), p('crush_in', 'Crush entry', 0, 90, 0, '%'),
    choice('crush_curve', 'Crush curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']),
    choice('voice', 'Drive voicing', 0, ['Warm', 'Hard', 'Tube', 'Fold']), p('tilt', 'Tone tilt', -100, 100, 0, '%'),
    choice('crush_highs', 'Crush only the highs', 0, ['Off', 'On']), p('pitch', 'Pitch', 0, 100, 0, '%'), p('pitch_in', 'Pitch entry', 0, 90, 0, '%'),
    choice('pitch_curve', 'Pitch curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']), choice('pitch_mode', 'Pitch mode', 0, ['Glide', 'Step']),
    choice('keep_lows', 'Keep lows', 1, ['Off', 'On']), p('glue', 'Glue', 0, 100, 0, '%'), p('glue_time', 'Glue time', 25, 400, 100, '%', true),
    p('pump', 'Pump', 0, 100, 0, '%'), p('pump_in', 'Pump entry', 0, 90, 0, '%'),
    choice('pump_curve', 'Pump curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']),
    choice('pump_shape', 'Pump shape', 0, ['Smooth pump', 'Hard gate', 'Tremolo']), p('pump_pan', 'Pan amount', 0, 100, 0, '%'),
    choice('pump_band', 'Pump bands', 0, ['Whole sound', 'Highs only']), choice('pump_place', 'Pump place', 0, ['Before Space', 'After Space']),
    p('motion', 'Motion', 0, 100, 0, '%'), p('motion_in', 'Motion entry', 0, 90, 0, '%'),
    choice('motion_curve', 'Motion curve', 0, ['Build', 'Linear', 'Rise', 'S', 'Late']),
    choice('motion_type', 'Motion type', 0, ['Phaser', 'Flanger', 'Chorus']), choice('motion_sync', 'Sync rate', 0, ['Off', 'On']),
    choice('stutter', 'Stutter', 0, ['Off', 'Last bar', 'Last 2 bars', 'Last 4 bars']),
    choice('tape', 'Tape stop', 0, ['Off', '1/4 beat', '1/2 beat']), choice('reverse', 'Reverse slices', 0, ['Off', 'On']),
    choice('fake', 'Half-time fake drop', 0, ['Off', 'On']), choice('in_key', 'In key', 1, ['Off', 'On'])],
};
const NAMES: Record<AnyBuiltinKind, string> = { eq: 'Parametric EQ', comp: 'Compressor', sat: 'Saturator', delay: 'Delay', reverb: 'Reverb', limit: 'Limiter', enhance: 'Enhancer',
  fet: 'FET Compressor', deess: 'De-esser', tune: 'Pitch Correct', denoise: 'Denoiser', voice: 'Pitch & Formant', vocoder: 'Vocoder', rider: 'Vocal Leveler', half: 'Half-Speed', warp: 'Warp', pump: 'Pump', chorus: 'Chorus', phaser: 'Phaser', gate: 'Gate', filter: 'Filter',
  stereo: 'Stereo', analyzer: 'Analyzer', multiband: 'Multiband', patina: 'Patina', bloom: 'Bloom', build: 'Build', master: 'Master', chords: 'Chords', forge: 'Forge', expanse: 'Expanse', lens: 'Lens', contour: 'Contour', grip: 'Grip', carve: 'Carve', crest: 'Crest', keystone: 'Keystone', gyre: 'Gyre', lyric: 'Lyric', grove: 'Grove', stinRack: 'Rack' };

type BandEdit = [number, boolean | null, number | null, number | null, number | null];
function eqp(name: string, out: number, edits: BandEdit[]): Preset {
  const bands: EqBand[] = defaultBands();
  for (const [i, on, f, g, q] of edits) {
    const b = bands[i];
    if (on != null) b.on = on; if (f != null) b.f = f; if (g != null) b.g = g; if (q != null) b.q = q;
  }
  return { name, params: { out }, bands };
}
/** catalog.rs `eqo`: only the listed bands stay on; cut bands get `slope`. */
function eqo(name: string, out: number, slope: number, edits: BandEdit[]): Preset {
  const p = eqp(name, out, edits);
  p.bands!.forEach((b, i) => {
    if (!edits.some(e => e[0] === i)) b.on = false;
    else if (b.type === 'lowcut' || b.type === 'highcut') b.slope = slope;
  });
  return p;
}
const pr = (name: string, params: Record<string, number>): Preset => ({ name, params });
/** catalog.rs `dly` / `dly_ms`: synced (beats) or free (ms) delay presets. */
const dly = (name: string, beats: number, fb: number, mix: number, kv: Record<string, number> = {}): Preset => ({ name, params: { ...kv, sync: 0, beats, fb, mix } });
const dlyMs = (name: string, time: number, fb: number, mix: number, kv: Record<string, number> = {}): Preset => ({ name, params: { ...kv, sync: 1, time, fb, mix } });
const T = true, n = null;

/** catalog.rs chorus presets: (name, mode, rate, depth, delay, feedback, width, safe bass, tone, mix). */
const cho = (name: string, mode: number, rate: number, depth: number, delay: number, fb: number, width: number, hp: number, tone: number, mix: number, kv: Record<string, number> = {}): Preset =>
  ({ name, params: { mode, rate, depth, delay, fb, width, hp, tone, mix, ...kv } });
/** catalog.rs phaser presets: (name, stages index, rate, center, depth, feedback, stereo, mix). */
const pha = (name: string, stages: number, rate: number, center: number, depth: number, fb: number, stereo: number, mix: number, kv: Record<string, number> = {}): Preset =>
  ({ name, params: { stages, rate, center, depth, fb, stereo, mix, ...kv } });

/** catalog.rs stereo presets: (name, width, spread, bass mono, mono below). */
const ste = (name: string, width: number, spread: number, bass: number, bassf: number): Preset => ({ name, params: { width, spread, bass, bassf } });
/** catalog.rs multiband presets: (name, depth, time, up, down, in, out, low/mid, mid/high, band gains). */
const mbp = (name: string, depth: number, time: number, up: number, down: number, inp: number, out: number, xlo: number, xhi: number, g: [number, number, number]): Preset =>
  ({ name, params: { depth, time, up, down, in: inp, out, xlo, xhi, gl: g[0], gm: g[1], gh: g[2] } });

/** catalog.rs gate presets: (name, thresh, hysteresis, ratio, floor, attack, hold, release, look, SC low cut, SC high cut). */
const gte = (name: string, thr: number, hyst: number, ratio: number, floor: number, att: number, hold: number, rel: number, look: number, schp: number, sclp: number, kv: Record<string, number> = {}): Preset =>
  ({ name, params: { ...kv, thr, hyst, ratio, floor, att, hold, rel, look, schp, sclp } });
/** catalog.rs filter presets: (name, type, cutoff, resonance, drive); `lfo(depth, div, shape)` locks the LFO to the song. */
const flt = (name: string, type: number, cutoff: number, res: number, drive: number, kv: Record<string, number> = {}): Preset =>
  ({ name, params: { ...kv, type, cutoff, res, drive } });
const lfo = (depth: number, div: number, shape: number) => ({ sync: 1, lfo: depth, div, shape });
const [F_LP, F_LADDER, F_HP, F_BP, F_DJ] = [0, 1, 2, 3, 5];

const PRESETS: Record<AnyBuiltinKind, Preset[]> = {
  forge: SUITE.presets.forge, expanse: SUITE.presets.expanse, lens: SUITE.presets.lens,
  contour: SUITE.presets.contour, grip: SUITE.presets.grip, carve: SUITE.presets.carve, crest: SUITE.presets.crest,
  gyre: SUITE.presets.gyre, lyric: SUITE.presets.lyric, grove: SUITE.presets.grove,
  gate: [
    gte('Bramka — uniwersalna', -40, 4, 100, -80, 1, 40, 120, 0, 20, 20000),
    gte('Wokal — naturalne czyszczenie', -45, 6, 3, -14, 4, 80, 220, 2, 120, 8000, { det: 1 }),
    gte('Stopa — krótko i mocno', -22, 4, 100, -30, 0.2, 35, 110, 2, 20, 300),
    gte('Werbel — bez przesłuchów', -20, 5, 8, -14, 0.3, 40, 160, 2, 180, 3500),
    gte('Tomy — czyste wybrzmienie', -24, 6, 100, -24, 0.4, 70, 340, 2, 70, 900),
    gte('Gitara — bez szumu i brumu', -50, 6, 6, -60, 1.5, 50, 180, 0, 100, 5000, { det: 1 }),
    gte('Ekspander — delikatnie', -32, 3, 1.8, -10, 8, 60, 280, 0, 20, 20000, { det: 1 }),
    gte('Trance gate (sidechain)', -24, 2, 100, -80, 1, 15, 45, 1, 20, 20000),
    gte('Ducking — bas pod stopę', -20, 2, 100, -12, 1.5, 20, 130, 1, 40, 300, { mode: 1 }),
    gte('Ducking — muzyka pod lektora', -30, 4, 4, -10, 15, 180, 450, 2, 150, 6000, { mode: 1, det: 1 }),
    gte('Gated reverb — werbel lat 80.', -18, 3, 100, -80, 0.5, 140, 65, 1, 20, 20000),
  ],
  filter: [
    flt('Ciepły low-pass (ladder)', F_LADDER, 1600, 25, 3),
    flt('House — zamknięty low-pass', F_LADDER, 420, 35, 4),
    flt('Narastanie — high-pass (4 takty)', F_HP, 490, 45, 2, { ...lfo(3, 6, 2), slope: 0 }),
    flt('Wah — ćwierćnuty', F_BP, 750, 68, 6, { ...lfo(1.4, 2, 1), slope: 0 }),
    flt('Auto-wah — gitara, bas', F_BP, 320, 62, 5, { env: 3.2, eatt: 4, erel: 110 }),
    flt('Rytmiczny filtr 1/8', F_LADDER, 380, 40, 4, lfo(3.5, 1, 3)),
    flt('Lo-fi — telefon', F_BP, 1350, 28, 12),
    flt('Dub — rezonans stereo', F_LADDER, 680, 78, 8, { ...lfo(2.2, 2, 0), stereo: 110, env: 0.6, erel: 240 }),
    flt('Pompowanie (sidechain od stopy)', F_LADDER, 14000, 20, 2, { env: -4.5, eatt: 2, erel: 140 }),
    flt('Acid — 303', F_LADDER, 260, 86, 14, { ...lfo(1, 0, 3), env: 3.8, eatt: 2, erel: 90 }),
    flt('S&H — losowe kroki 1/16', F_LP, 900, 55, 0, lfo(2, 0, 5)),
    flt('DJ — przejście', F_DJ, 1600, 30, 0),
  ],
  stereo: [
    ste('Bez zmian', 100, 0, 0, 120),
    ste('Bas w mono (120 Hz)', 100, 0, 1, 120),
    ste('Szerzej, bas w mono', 140, 0, 1, 150),
    ste('Mono → stereo (spread)', 100, 60, 1, 150),
    ste('Wokal — dubel szeroki', 120, 35, 1, 200),
    ste('Pad — bardzo szeroko', 170, 40, 1, 200),
    ste('Węziej (70 %)', 70, 0, 0, 120),
    ste('Mono', 0, 0, 0, 120),
  ],
  master: [],
  // catalog.rs build presets (dsp::build::params::presets): overrides on top of the defaults
  build: [
    pr('Classic Lift', {}),
    pr('Dark Dip', {air: 35, air_in: 60, dip: 1, gap: 1, length: 2, peak: 0, space: 40, space_in: 0, sweep: 80, width: 0}),
    pr('Alien Swell', {air: 40, gap: 0, motion: 30, space: 100, space_in: 0, sweep: 0, wash: 1, width: 70}),
    pr('Deep Breath', {air: 0, gap: 0, space: 35, space_in: 0, sweep: 35, tails: 1, width: 40}),
    pr('Gap and Tail', {air: 40, gap: 3, hit: 3, space: 50, space_in: 0, sweep: 50, tails: 1, width: 0}),
    pr('Snare Climb', {air: 0, gap: 1, hit: 1, pitch: 30, rhit: 0, roll: 85, space: 45, space_in: 0, sweep: 50, sweep_in: 50, width: 0}),
    pr('Endless Climb', {air: 80, gap: 0, glue: 40, headroom: 5, hit: 1, length: 4, peak: 0, roll: 60, roll_in: 50, space: 50, space_in: 0, sweep: 0, tone: 2, tone_lvl: 100, width: 80}),
    pr('Pump Wash', {air: 30, gap: 0, hit: 3, pump: 80, pump_place: 1, space: 70, space_in: 0, sweep: 55, tails: 1, wash: 1, width: 0}),
    pr('Crush Ramp', {air: 0, crush: 85, crush_highs: 1, gap: 0, hit: 2, pitch: 40, pitch_in: 50, space: 0, stutter: 1, sweep: 50, width: 0}),
    pr('Tape Drop', {air: 0, length: 2, space: 30, space_in: 0, stutter: 2, sweep: 40, tails: 1, tape: 2, width: 0}),
    pr('Swirl', {air: 0, gap: 0, motion: 70, pump: 50, pump_in: 70, pump_pan: 100, pump_shape: 2, space: 50, space_in: 0, sweep: 60, width: 0}),
    pr('Semitone Lift', {air: 40, gap: 0, headroom: 5, hit: 1, pitch: 100, pitch_mode: 1, roll: 70, roll_curve: 2, space: 0, sweep: 50, tone: 0, tone_lvl: 100, width: 0}),
    pr('Fake Out', {fake: 1, gap: 0, hit: 1}),
    pr('Downlifter', {air: 50, dir: 1, gap: 0, hit: 4, length: 2, peak: 0, space: 50, space_in: 0, sweep: 70, width: 0}),
    pr('Wash Easy', {mode: 2, space: 65, space_in: 15, sweep: 70, width: 50}),
    pr('Wash Dark', {dip: 1, mode: 2, space: 50, sweep: 70, width: 30}),
    pr('Wash Wide', {mode: 2, mono_hz: 150, space: 55, sweep: 55, width: 90}),
    pr('Wash Long', {mode: 2, space: 100, space_in: 30, sweep: 60, wash: 1, width: 60}),
    pr('Wash Club Safe', {mode: 2, space: 40, sweep: 45, width: 40}),
  ],
  // catalog.rs bloom presets: overrides on top of the defaults
  bloom: [
    pr('Aksamitna chmura', {}),
    pr('Szklana katedra', { gsize: 600, gdens: 10, gspray: 1, gpmode: 0, gpspray: 20, grev: 50, gfb: 20, rmix: 0, smix: 70, spitch: 6, samt: 70, sfb: 68, sdiff: 80, sdamp: 4500, duck: 40, lowcut: 260, highcut: 11000 }),
    pr('Smyczki z gitary', { gsize: 650, gdens: 20, gspray: 0.6, gpspray: 0, grev: 0, gpan: 70, gfb: 0, rmix: 30, rvoice: 1, rdecay: 3, rbright: 40, smix: 45, samt: 0, sfb: 75, sdiff: 90, sdamp: 4500, lowcut: 100 }),
    pr('Zamrożony akord', { gsize: 800, gdens: 24, gspray: 0.4, gpspray: 0, grev: 50, gpan: 70, gfb: 70, rmix: 0, smix: 50, samt: 0, sfb: 85, sdiff: 95, sdamp: 5000, lowcut: 80 }),
    pr('Lodowiec', { gsize: 800, gdens: 8, gspray: 3, gpmode: 0, gpspray: 30, grev: 50, gfb: 50, rmix: 60, rvoice: 0, rdecay: 8, rbright: 35, rinharm: 5, smix: 60, spitch: 2, samt: 30, sfb: 85, sdiff: 95, sdamp: 2600, lowcut: 110, gpitch: 0 }),
    pr('Organy podziemne', { gsize: 700, gdens: 12, gspray: 1.5, gpmode: 0, gpspray: 60, grev: 60, gfb: 20, rmix: 0, rvoice: 1, rdecay: 2.2, rbright: 30, smix: 75, spitch: 2, samt: 60, sfb: 80, sdiff: 90, sdamp: 2500, lowcut: 90 }),
    pr('Anielski pył', { gsize: 120, gdens: 16, gspray: 0.25, gpitch: 12, gpspray: 0, grev: 0, gpan: 90, gfb: 0, rmix: 0, smix: 65, spitch: 1, samt: 60, sfb: 65, sdiff: 90, ssync: 3, sdamp: 6000, duck: 50, lowcut: 240, highcut: 9000 }),
    pr('Odwrócona aureola', { gmix: 100, gsize: 450, gdens: 12, gspray: 0.5, gpspray: 0, grev: 100, gpan: 70, gfb: 15, rmix: 0, smix: 50, spitch: 0, samt: 45, sfb: 60, sdiff: 70, sdamp: 3500, lowcut: 220, highcut: 10000 }),
    pr('Kryształowe echa', { gmix: 40, gsize: 200, gdens: 8, gspray: 0.1, gpspray: 0, grev: 100, gfb: 0, rmix: 0, smix: 50, spitch: 0, samt: 70, sfb: 55, sdiff: 15, ssync: 2, sdamp: 6000, duck: 30, lowcut: 180, highcut: 10000 }),
    pr('Oktawa w górę', { gsize: 250, gdens: 20, gspray: 0.6, gpitch: 12, gpmode: 0, gpspray: 20, grev: 30, gfb: 10, rmix: 0, smix: 40, spitch: 0, samt: 30, sfb: 70, sdiff: 90, sdamp: 6000, lowcut: 200, highcut: 9000 }),
    pr('Zatopiony gamelan', { route: 1, gmix: 60, gsize: 95, gdens: 12, gspray: 0.3, gpmode: 0, gpspray: 30, grev: 40, gpan: 75, gfb: 0, rmix: 85, rvoice: 1, rdecay: 2.8, rbright: 72, rinharm: 62, smix: 35, samt: 0, sfb: 70, sdiff: 90, sdamp: 6000 }),
    pr('Pozytywka', { gmix: 0, rmix: 100, rvoice: 0, rdecay: 0.9, rbright: 88, rinharm: 84, smix: 40, spitch: 0, samt: 50, sfb: 55, sdiff: 25, ssync: 1, sdamp: 12000, lowcut: 250 }),
    pr('Dzwony', { gmix: 0, rmix: 100, rvoice: 0, rdecay: 6, rbright: 60, rinharm: 70, smix: 45, samt: 20, sfb: 80, sdiff: 90, sdamp: 6000, lowcut: 100 }),
    pr('Struny rezonansowe', { gmix: 0, rmix: 100, rvoice: 2, rdecay: 5, rbright: 45, rinharm: 10, smix: 35, samt: 0, sfb: 60, sdiff: 85, sdamp: 6000, lowcut: 60 }),
    pr('Arpeggio skali', { gsync: 3, gsize: 180, gspray: 0.15, gpmode: 4, gpspray: 0, grev: 0, gpan: 60, gfb: 0, rmix: 0, smix: 35, samt: 0, sfb: 70, sdiff: 85, sdamp: 5000, lrate: 2, lshape: 4, ldepth: 100, ltarget: 3, lowcut: 150 }),
    pr('Oddychający pad', { lrate: 3, lshape: 2, ldepth: 75, ltarget: 1, smix: 45 }),
    pr('Filtrowany puls', { gsize: 300, gdens: 20, fcut: 5000, fres: 60, drive: 35, lrate: 2, lshape: 3, ldepth: 70, ltarget: 0, smix: 30, lowcut: 120 }),
    pr('Pryzmat 1/16', { gsync: 2, gsize: 110, gspray: 0.15, gpmode: 0, gpspray: 40, grev: 45, gpan: 85, gfb: 0, rmix: 70, rvoice: 1, rdecay: 0.18, rbright: 75, rinharm: 20, smix: 25, lowcut: 120, samt: 0, sfb: 60, sdiff: 85, sdamp: 6000 }),
    pr('Szklane krople', { gsync: 2, gsize: 120, gspray: 0.1, gpmode: 1, gpspray: 40, grev: 0, gpan: 80, gfb: 0, rmix: 0, smix: 45, spitch: 0, samt: 50, sfb: 60, sdiff: 60, ssync: 0, sdamp: 6000, lowcut: 300, highcut: 9000 }),
    pr('Wstecz na ósemki', { gsync: 3, gsize: 220, gspray: 0.25, gpspray: 0, grev: 100, gpan: 50, gfb: 0, rmix: 0, smix: 30, samt: 0, sfb: 60, sdiff: 85, sdamp: 7000, lowcut: 80 }),
    pr('Mgła', { gsize: 140, gdens: 24, gspray: 1.2, gpmode: 2, gpspray: 60, grev: 60, gpan: 100, gfb: 0, rmix: 0, smix: 55, samt: 0, sfb: 62, sdiff: 95, sdamp: 4000, lowcut: 260, highcut: 7000 }),
    pr('Zardzewiała struna', { route: 1, gsize: 160, gdens: 12, gspray: 0.8, gpmode: 0, gpspray: 0, grev: 80, gfb: 0, rmix: 60, rvoice: 1, rdecay: 3.5, rbright: 55, rinharm: 6, smix: 35, samt: 0, sfb: 70, sdiff: 90, sdamp: 4000, lowcut: 90, drive: 45, fcut: 6500, fres: 20 }),
    pr('Pod wodą', { gsize: 300, gdens: 10, gspray: 0.5, gpitch: -12, gpspray: 0, grev: 30, gfb: 10, rmix: 0, smix: 50, samt: 0, sfb: 70, sdiff: 90, sdamp: 1500, lowcut: 150, highcut: 20000, fcut: 2400, fres: 35, lrate: 5, lshape: 0, ldepth: 45, ltarget: 0 }),
  ],
  // catalog.rs patina presets: overrides on top of the defaults
  patina: [
    pr('Ciepła kaseta', { noise: 25, ntype: 3, nfollow: 30, wobble: 18, wrate: 0.7, flutter: 30, drive: 25, wear: 30, highcut: 16000 }),
    pr('Taśma — klej na bus', { wobble: 6, wrate: 0.8, drive: 18, wear: 15, tape: 2, lowcut: 25, wander: 20 }),
    pr('Tylko szum winylu', { noise: 40, ntype: 0 }),
    pr('Winyl — kurz i trzaski', { noise: 28, ntype: 1, nfollow: 45, wobble: 15, wrate: 0.556, flutter: 10, drive: 20, dstyle: 3, dlow: 150, dhigh: 8000, wear: 15, tape: 1, lowcut: 40, highcut: 14000, width: 90 }),
    pr('Lo-fi hip-hop — klawisze', { noise: 35, nfollow: 35, wobble: 40, wrate: 1, wstereo: 40, drive: 30, dstyle: 3, dlow: 200, dhigh: 6000, digital: 15, srate: 22000, dsmooth: 45, wear: 35, drops: 10, lowcut: 60, highcut: 11000, tone: -20, width: 110 }),
    pr('Sampler 12-bit — bębny', { digital: 85, srate: 26040, bits: 12, dsmooth: 50, drive: 25, dstyle: 2, wear: 12, tape: 1, highcut: 15000, wander: 10 }),
    pr('Lo-fi house — akordy', { noise: 30, ntype: 1, nfollow: 65, wobble: 24, wrate: 2, wstereo: 60, drive: 30, dlow: 180, dhigh: 9000, digital: 20, srate: 22000, wear: 34, tape: 1, drops: 14, dstereo: 1, lowcut: 50, highcut: 11500, tone: -15, width: 115 }),
    pr('Rozmarzony pad', { noise: 15, ntype: 4, nfollow: 50, wobble: 45, wrate: 0.4, flutter: 15, wstereo: 100, drive: 15, dlow: 250, dhigh: 10000, wear: 20, tape: 1, drops: 8, dstereo: 1, highcut: 13000, width: 130, out: 1.5 }),
    pr('Wokal — ziarno', { drive: 30, dstyle: 1, dlow: 600, dhigh: 7500, wobble: 8, wrate: 1.4, wear: 12, tape: 2, lowcut: 80 }),
    pr('808 — kolor', { drive: 45, dstyle: 3, dlow: 90, dhigh: 3500, digital: 15, srate: 24000, dsmooth: 55, wear: 10, tape: 2, wander: 10 }),
    pr('Walkman', { noise: 25, ntype: 3, nfollow: 40, wobble: 36, wrate: 1.3, flutter: 60, wstereo: 30, drive: 22, wear: 50, drops: 18, dstereo: 1, lowcut: 95, highcut: 8000, width: 85, out: 1 }),
    pr('VHS — wspomnienie', { noise: 30, ntype: 3, nfollow: 40, wobble: 58, wrate: 0.9, flutter: 65, wstereo: 80, drive: 28, dlow: 120, dhigh: 9000, wear: 52, drops: 35, dstereo: 1, wander: 60, lowcut: 55, highcut: 6500, tone: -25, width: 115, out: 1 }),
    pr('Stara płyta 78', { noise: 32, ntype: 2, nfollow: 50, wobble: 30, wrate: 1.3, flutter: 20, drive: 45, dstyle: 3, dlow: 250, dhigh: 5000, wear: 30, lowcut: 220, highcut: 5200, tone: -10, width: 0, out: 2 }),
    pr('Telefon / radio AM', { noise: 30, ntype: 5, drive: 45, dstyle: 4, dlow: 400, dhigh: 3200, digital: 60, srate: 8000, bits: 8, dsmooth: 30, wear: 20, lowcut: 380, highcut: 3400, tone: 5, width: 0, out: 3 }),
    pr('Zepsuta kaseta', { noise: 32, ntype: 3, nroute: 1, nfollow: 30, wobble: 80, wrate: 0.7, flutter: 55, wstereo: 60, drive: 45, dstyle: 4, dlow: 150, dhigh: 7000, wear: 70, drops: 65, dstereo: 1, wander: 65, lowcut: 70, highcut: 8000, tone: -20, out: 1.5 }),
    pr('Totalna destrukcja', { noise: 40, ntype: 2, nroute: 1, nfollow: 60, wobble: 90, wrate: 0.85, flutter: 80, wstereo: 90, drive: 85, dstyle: 4, dlow: 100, dhigh: 12000, digital: 80, srate: 7500, bits: 6, dsmooth: 30, wear: 75, drops: 75, dstereo: 1, wander: 70, lowcut: 65, highcut: 6000 }),
  ],
  analyzer: [pr('Streaming (−14 LUFS)', { target: 1 }), pr('Głośno (−9 LUFS)', { target: 2 }), pr('Broadcast (−23 LUFS)', { target: 3 })],
  multiband: [
    mbp('Domyślny — klej', 40, 100, 100, 100, 0, 0, 88.3, 2500, [0, 0, 0]),
    mbp('Klasyczny OTT (100 %)', 100, 100, 100, 100, 0, 0, 88.3, 2500, [0, 0, 0]),
    mbp('Hi-haty — chrupko', 45, 40, 110, 90, 0, 0, 120, 3200, [-6, -1, 2]),
    mbp('Lead — gęsto', 65, 80, 125, 110, 0, -1.5, 100, 2400, [-3, 1, 1.5]),
    mbp('808 — trzyma dół', 40, 160, 40, 120, 0, 0, 90, 1200, [0, -1, -6]),
    mbp('Wokal — bliżej', 25, 90, 90, 85, 0, 0, 110, 3000, [-6, 0, 1.5]),
    mbp('Pad — powietrze', 50, 150, 140, 60, 0, -1, 150, 3500, [-3, -1, 2]),
    mbp('Master — lekko', 12, 150, 55, 75, 0, 0, 95, 2800, [0, 0, 0]),
  ],
  chorus: [
    cho('Klasyczny chorus', 0, 0.6, 40, 12, 0, 100, 20, 20000, 50),
    cho('Wokal — zagęszczenie', 0, 0.35, 18, 16, 0, 130, 150, 12000, 22),
    cho('Szeroki syntezator', 1, 0.5, 55, 14, 0, 180, 20, 16000, 50),
    cho('Vintage — dwa BBD', 0, 0.5, 70, 5, 0, 160, 80, 7000, 50),
    cho('Czysta gitara lat 80', 0, 0.9, 45, 8, 15, 140, 60, 10000, 45),
    cho('Bas — stabilny dół', 0, 0.45, 35, 10, 0, 120, 250, 9000, 45),
    cho('Smyczki — ensemble', 1, 0.7, 35, 18, 0, 160, 100, 9000, 60),
    cho('Wir z tempem (1 takt)', 1, 0.6, 50, 15, -30, 200, 120, 14000, 45, { sync: 1, div: 4 }),
    cho('Vibrato', 2, 5.5, 35, 12, 0, 0, 20, 20000, 100),
  ],
  phaser: [
    pha('Klasyczny, 4 stopnie', 1, 0.5, 900, 70, 0, 90, 50),
    pha('Delikatny', 0, 0.2, 1200, 45, 10, 60, 35),
    pha('Głębokie przemiatanie', 4, 0.08, 700, 90, 45, 120, 50),
    pha('Funk — gitara (1/8)', 2, 0.4, 1100, 60, 55, 0, 50, { sync: 1, div: 1 }),
    pha('Odrzutowiec', 4, 0.05, 1500, 85, 85, 30, 50),
    pha('Wir stereo', 3, 0.3, 800, 75, 35, 180, 50),
    pha('Pusty (ujemny feedback)', 2, 0.35, 600, 70, -60, 90, 50),
    pha('Pad — przemiatanie (2 takty)', 3, 0.4, 900, 80, 40, 90, 50, { sync: 1, div: 5 }),
  ],
  eq: [
    eqp('Flat', 0, []),
    eqp('Wokal — obecność', 0, [[0, T, 100, n, n], [2, n, 300, -2.5, 1.2], [4, n, 3500, 3, 0.9], [5, n, 10000, 2.5, n]]),
    eqp('Kick — punch', 0, [[0, T, 30, n, n], [1, n, 60, 3, n], [2, n, 350, -4, 1.4], [4, n, 4000, 3, 1.2]]),
    eqp('Bas — czysty dół', 0, [[0, T, 35, n, n], [1, n, 80, 2, n], [2, n, 250, -3, n], [6, T, 8000, n, n]]),
    eqo('Mud cut', 0, 12, [[0, T, 60, n, n], [2, n, 300, -4, 1.5]]),
    eqp('Air / połysk', 0, [[4, n, 5000, 1, n], [5, n, 12000, 4, n]]),
    eqo('Pasmo — wytnij dół i górę', 0, 24, [[0, T, 120, n, n], [6, T, 9000, n, n]]),
    eqo('Telefon / lo-fi', 2, 24, [[0, T, 400, n, n], [3, n, 1500, 4, 0.8], [6, T, 3200, n, n]]),
    eqp('Master — smile', 0, [[1, n, 80, 1.5, n], [3, n, 1000, -0.5, 0.6], [5, n, 10000, 1.5, n]]),
    eqo('Wytnij < 20 Hz i > 18 kHz', 0, 24, [[0, T, 20, n, n], [6, T, 18000, n, n]]),
    eqo('Low cut 80 Hz', 0, 24, [[0, T, 80, n, n]]),
    eqo('Low cut 150 Hz (wokal)', 0, 24, [[0, T, 150, n, n]]),
    eqo('High cut 10 kHz', 0, 24, [[6, T, 10000, n, n]]),
  ],
  comp: [
    pr('Domyślny', { thr: -18, ratio: 4, att: 10, rel: 150, gain: 0 }),
    pr('Wokal — wyrównanie', { thr: -20, ratio: 3, att: 5, rel: 120, gain: 4 }),
    pr('Drum bus — glue', { thr: -14, ratio: 2, att: 30, rel: 200, gain: 2 }),
    pr('Kick — punch', { thr: -16, ratio: 4, att: 25, rel: 80, gain: 3 }),
    pr('Bas — kontrola', { thr: -22, ratio: 5, att: 3, rel: 90, gain: 4 }),
    pr('Delikatny', { thr: -12, ratio: 1.5, att: 20, rel: 250, gain: 1 }),
    pr('Smash', { thr: -35, ratio: 12, att: 0.5, rel: 60, gain: 12 }),
  ],
  sat: [
    pr('Domyślny', { style: 0, drive: 40 }),
    pr('Wokal — ciepło', { style: 0, drive: 35, lowcut: 80, tone: 10, highcut: 16000 }),
    pr('Wokal — lampa', { style: 3, drive: 45, lowcut: 70, highcut: 15000 }),
    pr('Rap — ziarno', { style: 1, drive: 58, lowcut: 100, tone: 25, highcut: 14000 }),
    pr('Bębny — smash', { style: 1, drive: 80, lowcut: 30, thump: 30, mix: 70 }),
    pr('Bas — waga', { style: 2, drive: 50, lowcut: 35, thump: 40, tone: -20 }),
    pr('Lo-fi głośnik', { style: 4, drive: 60, lowcut: 300, thump: 35, tone: 20, highcut: 4500, steep: 1 }),
    pr('Równoległe zgniecenie', { style: 4, drive: 90, punish: 1, mix: 30 }),
    pr('Taśma — klej na bus', { style: 0, drive: 22, highcut: 18000 }),
  ],
  delay: [
    dly('Ósemka 1/8', 0.5, 35, 22),
    dly('Ping-pong 1/8', 0.5, 50, 30, { model: 2, pan: -70, cutoff: 7000 }), dly('Ping-pong kropkowana 1/8', 0.75, 50, 30, { model: 2, pan: -70, cutoff: 7000 }),
    dly('Ping-pong 1/4', 1, 45, 28, { model: 2, pan: -70, cutoff: 6000 }),
    dly('Kropkowana 1/8', 0.75, 40, 22), dly('Ćwierćnuta 1/4', 1, 30, 22), dly('Triola 1/8T', 1 / 3, 35, 20),
    dlyMs('Slapback', 90, 0, 25, { ftype: 1, cutoff: 7000 }),
    dly('Wysyłka — 100 % wet', 0.75, 40, 100, { dry: 0, tone: 25 }),
    dly('Taśma — dub', 1.5, 70, 30, { cutoff: 2400, res: 20, level: -10, knee: 70, sym: 30, mtime: 18, rate: 0.6, smooth: 65, diff: 15 }),
    dly('Dub — samooscylacja', 0.75, 108, 28, { cutoff: 1200, res: 55, level: -9, knee: 80, smooth: 80 }),
    dly('Lo-fi / bitcrush', 0.5, 45, 30, { ftype: 0, srate: 8000, bits: 8, level: -6 }),
    dly('Rozmyte echo (ambient)', 1, 60, 30, { cutoff: 4500, diff: 70, dspread: 70, mtime: 10, rate: 0.3 }),
    dlyMs('Chorus / dublowanie', 14, 15, 45, { ftype: 0, offset: 40, mtime: 55, rate: 0.7, keep: 1 }),
    dlyMs('Multi-FX: filtr + drive (bez echa)', 100, 0, 100, { model: 3, dry: 0, cutoff: 1800, res: 55, level: -14, mcut: 45, rate: 0.25 }),
  ],
  reverb: ([
    ['Vocal Plate', 1.0, 25, 300, 7000, 100, 15, 0, 0, 3, 0.8], ['Vocal Room', 0.6, 10, 250, 8000, 90, 12, -10, 1, 0, 0.9],
    ['Vocal Hall', 2.0, 35, 250, 6500, 100, 14, -20, 2, 4, 0.8], ['Ambience', 0.4, 0, 200, 9000, 100, 12, 10, 3, 0, 1.0],
    ['Ballada — długi plate', 2.4, 40, 350, 6000, 100, 18, -30, 0, 6, 0.8], ['Bębny — pokój', 0.7, 0, 150, 9000, 80, 12, 0, 1, 0, 1.0],
    ['Wysyłka — hala 100 %', 2.2, 20, 200, 7000, 100, 100, -10, 2, 0, 0.9],
    ['Wokal — rap, krótko', 0.5, 10, 400, 7500, 80, 10, 0, 1, 5, 0.7], ['Wokal — R&B, hala', 2.6, 45, 250, 6500, 100, 16, -20, 2, 5, 0.8],
    ['Wokal — pop, jasny plate', 1.8, 60, 350, 9000, 100, 18, 25, 0, 6, 0.7], ['Werbel — plate', 1.1, 0, 250, 9000, 100, 20, 10, 0, 0, 0.9],
    ['Klawisze — ciepła hala', 2.2, 20, 200, 5500, 100, 22, -30, 2, 0, 1.1], ['Lead — EDM, hala', 3.5, 30, 300, 9000, 100, 25, 10, 2, 6, 0.9],
    ['Pad — ambientowa mgła', 8.0, 60, 200, 7000, 100, 35, -10, 2, 0, 1.0, 80, 20], ['Lo-fi — ciemny pokój', 1.0, 15, 300, 3500, 100, 25, -60, 1, 0, 1.0],
    ['Kosmos — 18 s', 18, 80, 250, 6000, 100, 40, -20, 2, 0, 0.9, 100, 10], ['Wysyłka — plate 100 %', 1.5, 20, 300, 8000, 100, 100, 0, 0, 0, 0.8],
  ] as [string, ...number[]][]).map(([name, size, pre, lo, hi, width, mix, tone, space, duck, bass, mod, early]) =>
    pr(name, { size, pre, lo, hi, width, mix, tone, space, duck, early: early ?? 50, bass, mod: mod ?? 50 })),
  enhance: [
    pr('Clean', { mode: 0, amount: 40 }),
    pr('Warm', { mode: 1, amount: 40 }),
    pr('Bright', { mode: 2, amount: 40 }),
    pr('Smash', { mode: 3, amount: 50 }),
    pr('Loud beat', { mode: 3, amount: 80 }),
    pr('Vocal lift', { mode: 2, amount: 30 }),
    pr('808 weight', { mode: 1, amount: 65 }),
  ],
  limit: [
    pr('Bezpieczny', { gain: 0, ceil: -1 }), pr('Streaming −1 dBTP', { gain: 4, ceil: -1, rel: 80 }),
    pr('Głośny master', { gain: 7, ceil: -1, rel: 120 }), pr('Bardzo głośny', { gain: 10, ceil: -0.5, rel: 150, look: 5 }),
    pr('Przezroczysty', { gain: 3, ceil: -1, rel: 250, look: 5 }),
  ],
  fet: [
    pr('Wokal — klasyk', { input: 8, output: -2, ratio: 0, attack: 400, release: 250, mix: 100 }),
    pr('Wokal — z przodu', { input: 12, output: -4, ratio: 1, attack: 200, release: 150, mix: 100 }),
    pr('Bas — kontrola', { input: 10, output: -3, ratio: 2, attack: 600, release: 400, mix: 100 }),
    pr('Równoległa kompresja', { input: 18, output: -6, ratio: 4, attack: 100, release: 120, mix: 45 }),
    pr('All buttons — smash', { input: 20, output: -10, ratio: 4, attack: 60, release: 100, mix: 100 }),
  ],
  deess: [
    pr('Wokal — domyślny', { thr: -32, range: 8, freq: 6000, mode: 0, look: 5, listen: 0 }),
    pr('Ostre „s”', { thr: -36, range: 12, freq: 6500, mode: 0, look: 8, listen: 0 }),
    pr('Delikatnie', { thr: -26, range: 5, freq: 7000, mode: 0, look: 5, listen: 0 }),
    pr('Wokal żeński', { thr: -32, range: 8, freq: 8000, mode: 0, look: 6, listen: 0 }),
    pr('Wokal męski', { thr: -32, range: 8, freq: 5000, mode: 0, look: 6, listen: 0 }),
    pr('Szerokopasmowy', { thr: -30, range: 6, freq: 6000, mode: 1, look: 5, listen: 0 }),
  ],
  denoise: [
    pr('Wokal — delikatnie', { reduction: 8, sens: 35, smooth: 50 }),
    pr('Wokal — szum pokoju', { reduction: 14, sens: 50, smooth: 60 }),
    pr('Telefon / dyktafon', { reduction: 20, sens: 65, smooth: 70 }),
    pr('Mocno', { reduction: 30, sens: 80, smooth: 80 }),
  ],
  tune: [
    pr('Naturalny', { retune: 20, vibrato: 60 }),
    pr('Delikatna korekta', { retune: 40, humanize: 30, flex: 30, vibrato: 70 }),
    pr('Pop — mocno', { retune: 10, vibrato: 20 }),
    pr('Efekt robota', { retune: 0 }),
  ],
  voice: [
    pr('Domyślny', {}), pr('Głębszy, pełniejszy', { formant: -2 }),
    pr('Oktawa w dół', { pitch: -12, formant: -2 }), pr('Oktawa w górę', { pitch: 12, formant: 2 }),
    pr('Zmiana płci ↓', { pitch: -4, formant: -4 }), pr('Zmiana płci ↑', { pitch: 4, formant: 4 }),
    pr('Chipmunk', { pitch: 7, link: 1 }), pr('Demon', { pitch: -7, formant: -6, drive: 12, out: -4 }),
    pr('Hard tune + drive', { mode: 1, drive: 10, out: -3 }), pr('Robot', { mode: 2, drive: 6, out: -2 }),
  ],
  rider: [
    pr('Wokal — śpiew', { amount: 75, phrase: 45, up: 5, down: 6, speed: 0, auto: 1, look: 2 }),
    pr('Rap', { amount: 75, phrase: 45, up: 5, down: 6, speed: 1, auto: 1, look: 2 }),
    pr('Delikatnie', { amount: 30, phrase: 10, up: 3, down: 4, speed: 0, auto: 1, look: 2 }),
    pr('Mocno', { amount: 80, phrase: 30, up: 8, down: 9, speed: 0, auto: 1, look: 2 }),
    pr('Wokal — śpiew (długi look-ahead, opóźnienie)', { amount: 50, phrase: 20, up: 5, down: 6, speed: 0, auto: 1, look: 1 }),
  ],
  warp: [
    pr('Domyślny', {}), pr('Half-time', { tslot: 1 }), pr('Sidechain 1/4', { vslot: 1 }), pr('Tape stop (pół taktu)', { tslot: 8 }),
    pr('Stutter 1/8 + bramka', { tslot: 5, vslot: 4 }), pr('Wyzwalanie na żywo (co ćwierćnutę, one-shot)', { trig: 3, oneshot: 1 }),
  ],
  // the curves are its presets (the buttons in the window)
  pump: [],
  chords: [],
  keystone: [],
  stinRack: [],
  // catalog.rs vocoder presets
  vocoder: [
    pr('Classic 24-Band', { engine: 0, source: 0, wave: 0, bands: 2, scale: 0, slope: 0, formant: 0, bw: 100, depth: 100, tilt: 10, attack: 3, release: 55, enhance: 60, drive: 15, unvoiced: 35, hf: 22, width: 50, punch: 35 }),
    pr('Daft Robot', { engine: 0, source: 0, wave: 1, bands: 1, scale: 2, slope: 1, formant: 1.5, bw: 80, depth: 135, tilt: 25, attack: 1.5, release: 32, enhance: 70, drive: 35, unvoiced: 45, hf: 15, width: 35, punch: 55 }),
    pr('Choir Pad', { engine: 0, source: 0, wave: 3, bands: 2, scale: 0, slope: 0, formant: 0, bw: 115, depth: 105, tilt: 5, attack: 8, release: 110, det: 1, enhance: 55, drive: 10, unvoiced: 20, hf: 18, traces: 48, width: 85, punch: 15 }),
    pr('Glottal Talkbox', { engine: 1, source: 0, wave: 2, bands: 2, formant: 2, bw: 72, depth: 115, tilt: 18, enhance: 65, drive: 28, unvoiced: 30, hf: 28, punch: 45 }),
    pr('Deep Monster', { engine: 0, source: 0, wave: 0, oct: -1, bands: 2, scale: 0, slope: 2, formant: -7, bw: 85, depth: 125, tilt: -35, attack: 4, release: 70, enhance: 50, drive: 50, unvoiced: 25, hf: 12, width: 40, punch: 40 }),
    pr('Crystal Whisper', { engine: 0, source: 0, wave: 4, bands: 3, scale: 0, slope: 0, formant: 3, bw: 110, depth: 115, tilt: 35, attack: 2, release: 65, enhance: 40, drive: 0, unvoiced: 20, hf: 55, traces: 32, width: 90, punch: 30 }),
    pr('External Synth', { engine: 0, source: 1, bands: 2, scale: 0, slope: 0, formant: 0, bw: 100, depth: 110, tilt: 10, attack: 2.5, release: 50, enhance: 75, drive: 20, unvoiced: 40, hf: 25, width: 65, punch: 45 }),
    pr('Stereo Pad Mod', { engine: 0, source: 2, bands: 2, scale: 0, slope: 1, formant: 0, bw: 105, depth: 110, tilt: 12, attack: 5, release: 80, det: 1, enhance: 70, drive: 15, unvoiced: 30, hf: 22, traces: 30, width: 40, punch: 30 }),
    pr('Ethereal Traces', { engine: 0, source: 0, wave: 3, bands: 3, scale: 0, slope: 0, formant: 4, bw: 90, depth: 120, tilt: 20, attack: 10, release: 120, det: 1, enhance: 60, drive: 8, unvoiced: 15, hf: 15, traces: 52, width: 100, punch: 10 }),
    pr('Drum Resynth', { engine: 0, source: 3, bands: 1, scale: 1, slope: 1, formant: 5, bw: 55, depth: 160, tilt: 20, attack: 0.8, release: 35, hold: 1, enhance: 50, drive: 30, unvoiced: 0, hf: 35, width: 80, punch: 60 }),
  ],
  half: ([
    ['Half-time — 1 takt', 1, 4, 10, 20, 20000, 0, 100], ['Bębny — ósemki, punch', 1, 1, -12, 20, 20000, 0, 100],
    ['Szesnastki — oktawa w dół', 1, 0, -8, 20, 20000, 0, 100], ['Triola — kwinta niżej', 0, 2, 10, 20, 20000, 0, 100],
    ['Kwinta — harmonia 50 %', 0, 3, 20, 20, 20000, 0, 50], ['4× — tekstura', 2, 4, 45, 20, 20000, 0, 100],
    ['Swell — od tyłu', 1, 3, 80, 20, 20000, 0, 100], ['FX — swoop', 1, 2, -70, 20, 20000, 0, 100],
    ['Tylko góra (sub zostaje)', 1, 4, 10, 150, 20000, 0, 100], ['Środek pasma — solo', 1, 2, 10, 300, 4000, 1, 100],
  ] as [string, ...number[]][]).map(([name, speed, loop, smooth, lo, hi, solo, mix]) => pr(name, { speed, loop, smooth, lo, hi, solo, mix })),
};

/** catalog.rs `BUILTIN` (also the order of the "add effect" menu). */
export const BUILTIN: AnyBuiltinKind[] = ['denoise', 'tune', 'voice', 'vocoder', 'lyric', 'gate', 'eq', 'carve', 'filter', 'rider', 'deess', 'comp', 'fet', 'grip', 'multiband', 'enhance', 'sat', 'forge', 'delay', 'half', 'warp', 'pump', 'contour', 'chorus', 'phaser', 'gyre', 'patina', 'bloom', 'grove', 'build', 'stereo', 'reverb', 'expanse', 'limit', 'master', 'crest', 'analyzer', 'lens', 'keystone'];

export function mockCatalog(): Catalog {
  return {
    types: Object.fromEntries([...BUILTIN, 'stinRack' as const].map(k => [k, { name: NAMES[k], params: PARAMS[k] }])),
    presets: Object.fromEntries([...BUILTIN, 'stinRack' as const].map(k => [k, PRESETS[k]])),
    synth: structuredClone(SYNTH_CATALOG),
    hybrid: structuredClone(HYBRID_CATALOG),
    warp: warpFactory(),
    warpLibrary: (({ time, vol }) => ({ time, vol }))(JSON.parse(warpLibraryJson)),
    pump: JSON.parse(pumpCurvesJson),
    suite: structuredClone(SUITE.suite),
    vertex: structuredClone(SUITE.vertex),
    chop: structuredClone(SUITE.chop),
    pulse: structuredClone(SUITE.pulse),
    grove: structuredClone(SUITE.grove),
  };
}

const TC = ['#e0a3da', '#f3a8d0', '#ffd3e6', '#ffc2de', '#d7b8f0', '#c4a9ee', '#eba9cf', '#b9a0ea', '#ff8fc4', '#cfc4cc'];
const COLORS = [0, 6, 5, 3, 4, 8, 9, 9];

function base(names: string[], insNames: string[], cat: Catalog): Project {
  const p: Project = {
    version: 3, bpm: 128, tracks: [], patterns: [], sources: [], clips: [], loop: null, nextId: 1000, automations: [],
    inserts: [{ id: 0, name: 'Master', color: '#d5dae2', vol: VOL_UNITY, pan: 0, width: 1, muted: false, solo: false, fx: [] }],
  };
  insNames.forEach((name, i) => p.inserts.push({ id: i + 1, name, color: TC[COLORS[i]], vol: VOL_UNITY, pan: 0, width: 1, muted: false, solo: false, fx: [] }));
  names.forEach((name, i) => p.tracks.push({ id: i + 1, name, color: TC[COLORS[i]], muted: false, solo: false, arm: false, vol: VOL_UNITY, h: 56, insert: i + 1 }));
  p.inserts[0].fx.push(newFx(cat, 900, 'limit', p.bpm));
  return p;
}

/**
 * A sketch of a song (demo.rs `sketch_project`): three short patterns on the starter kit plus
 * a gated 808 bass, a vocal chain and a drum-bus compressor. Small and fixed: tests build on it.
 */
export function sketchProject(cat: Catalog): Project {
  const p = base(['Drums', 'Hats', 'Bass', 'Pad', 'Perc', 'Vocal', 'Track 7', 'Track 8'],
    ['Drums', 'Hats', 'Bass', 'Pad', 'Perc', 'Vocal', 'Insert 7', 'Insert 8'], cat);
  p.tracks[5].arm = true;
  const [kick, clap, hat] = addStarterKit(p);
  const bass = factoryChannel(p, 'bass-808.flac')!;
  const b = p.channels!.find(c => c.id === bass)!;
  b.name = 'Bass';
  if (b.kind === 'sample') b.sampler.env = true;
  const note = (ch: number, step: number, len: number, key?: number): Note => ({ ch, step, len, p: key, trig: false });
  p.patterns = [
    { id: 1, name: 'Beat', color: '#e0a3da', len: 4,
      notes: ([[0, kick], [4, kick], [8, kick], [12, kick], [10, kick], [4, clap], [12, clap]] as [number, number][]).map(([s, c]) => ({ ...note(c, s, 1), trig: true })) },
    { id: 2, name: 'Hats', color: '#eba9cf', len: 4, notes: [2, 6, 10, 14, 15, 7].map(s => ({ ...note(hat, s, 1), trig: true })) },
    { id: 3, name: 'Bass', color: '#c4a9ee', len: 8,
      notes: [[0, 3, 33], [4, 2, 33], [6, 2, 40], [8, 4, 36], [14, 2, 38], [16, 3, 29], [20, 2, 29], [22, 2, 36], [24, 6, 31], [30, 2, 34]].map(([s, l, k]) => note(bass, s, l, k)) },
  ];
  const clip = (id: number, track: number, start: number, len: number, ref: number): Clip => newClip(id, track, start, len, 'pat', ref);
  p.clips = [clip(1, 0, 0, 16, 1), clip(2, 0, 16, 16, 1), clip(3, 1, 8, 24, 2), clip(4, 2, 0, 32, 3)];
  const eq = loadPreset(cat, newFx(cat, 902, 'eq', p.bpm), 1, p.bpm);
  p.inserts[6].fx = [eq, newFx(cat, 903, 'comp', p.bpm), newFx(cat, 904, 'reverb', p.bpm)];
  p.inserts[1].fx = [loadPreset(cat, newFx(cat, 905, 'comp', p.bpm), 2, p.bpm)];
  return p;
}
