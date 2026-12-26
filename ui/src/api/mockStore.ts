// The Plugin Store as the in-browser mock serves it: a small copy of the awesome-free-vst catalog
// seen from Windows, with the engine's rules (app/src/plugin_store.rs): one-click installs only
// for pinned archives, links only for https pages the catalog has, removal only of what the
// store installed.
import type { StoreCatalog, StorePlugin } from './types';

const SHOTS = 'https://raw.githubusercontent.com/miskibin/awesome-free-vst/main/screenshots/';

const base = { notes: null, released: null, hasDonate: false, installed: null, stars: null } as const;

export const MOCK_STORE: StorePlugin[] = [
  { ...base, id: 'surge-xt', name: 'Surge XT', developer: 'Surge Synth Team', kind: 'instrument', category: 'synth',
    description: 'Deep hybrid synth with wavetable, FM, sample and virtual-analog oscillators, two filter units per voice and a large effects rack.',
    tags: ['wavetable', 'fm', 'subtractive', 'mpe'], license: 'GPL-3.0', openSource: true, hasHomepage: true, hasSource: true, stars: 3712, version: '1.3.4', released: '2024-08-11',
    screenshot: { url: SHOTS + 'surge-xt-linux-x64.png', width: 0, height: 0 }, download: { kind: 'archive', size: 61_234_567 },
    check: { status: 'works', synkopa: '0.9.50', date: '2026-12-09', problems: [] } },
  { ...base, id: 'dexed', name: 'Dexed', developer: 'Pascal Gauthier (asb2m10)', kind: 'instrument', category: 'synth',
    description: 'Six-operator FM synth modelled on the DX7 that loads original DX7 sysex patch banks, with an editor that shows every operator.',
    tags: ['fm', 'dx7', 'vintage'], license: 'GPL-3.0', openSource: true, hasHomepage: true, hasSource: true, stars: 1561, version: '1.1.1',
    screenshot: { url: SHOTS + 'dexed-linux-x64.png', width: 0, height: 0 }, download: { kind: 'archive', size: 9_876_543 }, check: { status: 'works', synkopa: '0.9.50', date: '2026-12-09', problems: [] } },
  { ...base, id: 'stochas', name: 'Stochas', developer: 'Surge Synth Team', kind: 'instrument', category: 'creative',
    description: 'Probability-driven step sequencer that sends MIDI to other instruments, for evolving patterns that never quite repeat.',
    notes: 'A MIDI sequencer: it makes no sound itself. Route its MIDI to an instrument.',
    tags: ['sequencer', 'midi', 'generative'], license: 'GPL-3.0', openSource: true, hasHomepage: true, hasSource: true, version: '1.4.0',
    screenshot: { url: SHOTS + 'stochas-linux-x64.png', width: 0, height: 0 }, download: { kind: 'archive', size: 7_400_000 },
    check: { status: 'issues', synkopa: '0.9.50', date: '2026-12-09', problems: ['audio: Stochas stays silent for a held chord with its default settings'] } },
  { ...base, id: 'dragonfly-reverb', name: 'Dragonfly Reverb', developer: 'Michael Willis', kind: 'effect', category: 'reverb',
    description: 'Four algorithmic reverbs (hall, room, plate, early reflections) with musical defaults and a low CPU cost.',
    tags: ['hall', 'plate', 'room'], license: 'GPL-3.0', openSource: true, hasHomepage: true, hasSource: true, stars: 548, version: '3.2.10',
    screenshot: { url: SHOTS + 'dragonfly-reverb-linux-x64.png', width: 0, height: 0 }, download: { kind: 'archive', size: 12_500_000 }, check: { status: 'works', synkopa: '0.9.50', date: '2026-12-09', problems: [] } },
  { ...base, id: 'gate12', name: 'Gate-12', developer: 'tiagolr', kind: 'effect', category: 'modulation',
    description: 'Trance gate and volume shaper with drawable envelopes, twelve switchable patterns and MIDI or audio triggering.',
    tags: ['gate', 'envelope', 'sidechain'], license: 'GPL-3.0', openSource: true, hasHomepage: true, hasSource: true, version: '1.3.3',
    screenshot: null, download: { kind: 'archive', size: 5_100_000 },
    check: { status: 'fails', synkopa: '0.9.50', date: '2026-12-09', problems: ['editor: the plugin crashed during `editor` (exit code: 0xc0000005)'] } },
  { ...base, id: 'chow-tape-model', name: 'CHOW Tape Model', developer: 'Chowdhury DSP', kind: 'effect', category: 'distortion',
    description: 'Physical model of a reel-to-reel tape machine: hysteresis saturation, wow and flutter, loss and degradation.',
    tags: ['tape', 'saturation', 'lofi'], license: 'GPL-3.0', openSource: true, hasHomepage: true, hasSource: true, hasDonate: true, version: '2.11.4',
    screenshot: null, download: { kind: 'installer', size: null }, check: null },
  { ...base, id: 'cardinal', name: 'Cardinal', developer: 'DISTRHO', kind: 'bundle', category: 'modular',
    description: 'Self-contained modular rack based on VCV Rack with over a thousand open-source modules, as an instrument or an effect.',
    tags: ['modular', 'vcv'], license: 'GPL-3.0', openSource: true, hasHomepage: true, hasSource: true, version: '26.02',
    screenshot: null, download: { kind: 'page', size: null }, check: null },
];

/** The mock's catalog with what it installed. */
export function mockStoreCatalog(installed: ReadonlyMap<string, string>, offline: string | null): StoreCatalog {
  return {
    plugins: MOCK_STORE.map(p => ({ ...p, installed: installed.get(p.id) ?? null })).sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())),
    fetched: Math.floor(Date.now() / 1000) - 3600,
    offline,
    platform: 'windows-x64',
    folder: 'C:\\Users\\you\\AppData\\Local\\Programs\\Common\\VST3\\StinStudio Store',
  };
}
