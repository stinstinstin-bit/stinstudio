// What each effect is for, in a word or two: the Plugins list shows it beside the name (its maker is on hover).
import type { TranslationKey } from './i18n';
import type { ShelfFx } from './pluginShelf';

type Purpose = 'clean' | 'tune' | 'tone' | 'even' | 'grit' | 'move' | 'echo' | 'room' | 'wide' | 'loud' | 'look' | 'mix';
const BUILTIN: Record<string, Purpose> = {
  denoise: 'clean', gate: 'clean', deess: 'clean', tune: 'tune', voice: 'tune', vocoder: 'tune', lyric: 'tune',
  eq: 'tone', carve: 'tone', filter: 'tone', rider: 'even', comp: 'even', fet: 'even', grip: 'even', multiband: 'even',
  enhance: 'loud', sat: 'grit', forge: 'grit', patina: 'grit', delay: 'echo', half: 'move', warp: 'move', pump: 'move', contour: 'move', chorus: 'wide', phaser: 'move',
  gyre: 'move', bloom: 'room', grove: 'mix', build: 'move', stereo: 'wide', reverb: 'room', expanse: 'room', limit: 'loud', master: 'loud', crest: 'loud', analyzer: 'look', lens: 'look', keystone: 'look', stinRack: 'mix',
};
const PLUGIN: [RegExp, Purpose][] = [
  [/dragonfly/i, 'room'], [/tape/i, 'grit'], [/^fire$/i, 'grit'], [/filt-?r|equalizer/i, 'tone'], [/gate-?12|time-?12/i, 'move'], [/comp/i, 'even'],
  [/limiter|master_me/i, 'loud'], [/spectrum|analyz/i, 'look'], [/splitter|cardinal|surge/i, 'mix'],
];
export function purposeOf(f: ShelfFx): TranslationKey | null {
  const p = f.kind === 'builtin' ? BUILTIN[f.type] : PLUGIN.find(([re]) => re.test(f.name))?.[1];
  return p ? (`d.fxp.${p}` as TranslationKey) : null;
}
