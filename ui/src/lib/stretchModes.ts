// The warp types of a stretched clip or sample (engine `StretchMode`), as the menus list them.
import type { StretchMode } from '../api/types';
import type { TranslationKey } from './i18n';

export const STRETCH_MODES: { id: StretchMode; label: TranslationKey; tip: TranslationKey; amount?: TranslationKey }[] = [
  { id: 'smooth', label: 'b.sm.wt.smooth', tip: 'b.sm.wt.smoothTip' },
  { id: 'beats', label: 'b.sm.wt.beats', tip: 'b.sm.wt.beatsTip', amount: 'b.sm.wt.ring' },
  { id: 'tones', label: 'b.sm.wt.tones', tip: 'b.sm.wt.tonesTip', amount: 'b.sm.wt.grain' },
  { id: 'texture', label: 'b.sm.wt.texture', tip: 'b.sm.wt.textureTip', amount: 'b.sm.wt.grain' },
  { id: 'song', label: 'b.sm.wt.song', tip: 'b.sm.wt.songTip' },
  { id: 'voice', label: 'b.sm.wt.voice', tip: 'b.sm.wt.voiceTip' },
];
export const stretchMode = (id: StretchMode | undefined) => STRETCH_MODES.find(m => m.id === (id ?? 'smooth')) ?? STRETCH_MODES[0];
