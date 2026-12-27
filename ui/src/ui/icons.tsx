import type { FxKind } from '../api/types';
import { FX_ART } from './fxArt';
import type { TranslationKey } from '../lib/i18n';

export const ICONS = {
  draw: 'M4 15 16 3a2.8 2.8 0 0 1 4 4L8 19l-5 1z M14 5l4 4',
  paint: 'M9 12 18 3a2.1 2.1 0 0 1 3 3l-9 9 M12 16c0 4-4 5-10 5 3-2 1-4 3-7a4 4 0 0 1 7 2Z',
  erase: 'M10 21H7l-4-4a2 2 0 0 1 0-3L14 3a2 2 0 0 1 3 0l4 4a2 2 0 0 1 0 3L10 21H21 M8 9l7 7',
  mute: 'M3 9h4l5-5v16l-5-5H3z M16 9l6 6m0-6-6 6',
  slip: 'M2 12h20M7 7l-5 5 5 5M17 7l5 5-5 5',
  slice: 'M9 6a3 3 0 1 1-6 0 3 3 0 1 1 6 0 M9 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0 M8 8l13 12 M8 16 21 4',
  select: 'M3 7V5q0-2 2-2h2 M11 3h2 M17 3h2q2 0 2 2v2 M21 11v2 M21 17v2q0 2-2 2h-2 M13 21h-2 M7 21H5q-2 0-2-2v-2 M3 13v-2',
  plus: 'M12 5v14 M5 12h14',
  gear: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z',
  vst: 'M4 6h16v12H4z M8 10v4 M12 9v6 M16 11v2',
};

export const FXMETA: Record<FxKind, { icon: string; color: string; /** translation key: show with t() */ tag: TranslationKey }> = {
  eq: { icon: 'M2 17h4c2.5 0 3.5-10 6-10s3.5 10 6 10h4', color: '#5aa9e6', tag: 'c.fxtag.tone' },
  comp: { icon: 'M4 12h16 M12 2v6 M9 5l3 3 3-3 M12 22v-6 M9 19l3-3 3 3', color: '#e0a44a', tag: 'c.fxtag.dynamics' },
  sat: { icon: 'M2 12c1.5-5 2.5-6 4.5-6h3c2 0 3 12 5 12h3c2 0 3-1 4.5-6', color: '#d9678f', tag: 'c.fxtag.warmth' },
  delay: { icon: 'M4 5v14 M9.5 8v11 M14.5 11v8 M19.5 14v5', color: '#7c8cf8', tag: 'c.fxtag.echo' },
  reverb: { icon: 'M4 12h.01 M8 8.5a5 5 0 0 1 0 7 M11.5 5.5a9 9 0 0 1 0 13 M15 2.5a13 13 0 0 1 0 19', color: '#47b8a8', tag: 'c.fxtag.space' },
  limit: { icon: 'M3 4h18 M3 20l3-12 3 12 3-12 3 12 3-12 3 12', color: '#e05263', tag: 'c.fxtag.loudness' },
  tune: { icon: 'M3 18h5v-5h5V8h8 M3 15.5c3 0 3.5-5.5 7-5.5s3.5-3.5 7-3.5', color: '#5fbf8a', tag: 'c.fxtag.tuning' },
  deess: { icon: 'M16.5 6.5C15.6 5 14 4.5 12 4.5c-2.8 0-4.5 1.4-4.5 3.4 0 4.6 9 2.8 9 7.8 0 2.2-2 3.8-4.6 3.8-2 0-3.6-.7-4.6-2.3 M3 12h18', color: '#6fd0e8', tag: 'c.fxtag.sibilance' },
  fet: { icon: 'M3.5 17a8.5 8.5 0 0 1 17 0 M12 17l4.5-6.5 M6.2 11.2l1.2 1 M17.8 11.2l-1.2 1 M12 8.5v1.5', color: '#f07f4f', tag: 'c.fxtag.fetComp' },
  denoise: { icon: 'M2 12h2l1.5-3 1.5 6 1.5-4 1.5 2h2 M13 12c1.5-4 3-6 4.5-6S20 9 22 12 M13 12c1.5 4 3 6 4.5 6S20 15 22 12', color: '#8fb3ff', tag: 'c.fxtag.denoising' },
  voice: { icon: 'M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z M5.5 11a6.5 6.5 0 0 0 13 0 M12 17.5V21 M17.5 3.5l3 2-3 2 M20.5 5.5h-2', color: '#c77ddb', tag: 'c.fxtag.voiceTimbre' },
  vocoder: { icon: 'M3 15v-6 M6.5 18V6 M10 16V8 M13.5 19V5 M17 15V9 M20.5 17V7', color: '#22d3ee', tag: 'c.fxtag.vocoder' },
  warp: { icon: 'M3 18h4l3-12 4 12 3-6h4 M3 6h18', color: '#3fd0c9', tag: 'c.fxtag.warp' },
  pump: { icon: 'M3 6v12c2.5 0 3-12 6-12v12c2.5 0 3-12 6-12v12c2.5 0 3-12 6-12', color: '#f0a24a', tag: 'c.fxtag.pump' },
  half: { icon: 'M2 12c1-4 2-4 3 0s2 4 3 0 M10 12c2.5-8 5-8 7 0s4.5 8 5 0', color: '#a3d65f', tag: 'c.fxtag.slowdown' },
  rider: { icon: 'M3 15c2 0 2-6 4-6s2 8 4 8 2-10 4-10 2 6 4 6h2 M3 12h18', color: '#e8c55a', tag: 'c.fxtag.leveling' },
  chorus: { icon: 'M2 9c2.5-4 5-4 7.5 0s5 4 7.5 0 3.5-2 5 0 M2 15c2.5-4 5-4 7.5 0s5 4 7.5 0 3.5-2 5 0', color: '#6cc4ff', tag: 'c.fxtag.chorus' },
  phaser: { icon: 'M2 12h3l2-5 2 10 2-10 2 10 2-10 2 10 2-5h3', color: '#c58cff', tag: 'c.fxtag.phaser' },
  gate: { icon: 'M2 17h4V7h6v10h4V7h6', color: '#e0c34a', tag: 'c.fxtag.gate' },
  filter: { icon: 'M2 8h9c3 0 4 0 5.5 3S19 18 22 18 M14.5 6.5c1 .8 1.6 2 2 3', color: '#ff7a59', tag: 'c.fxtag.filter' },
  stereo: { icon: 'M12 4v16 M8.5 7.5L4 12l4.5 4.5 M15.5 7.5L20 12l-4.5 4.5', color: '#f58bd5', tag: 'c.fxtag.stereo' },
  multiband: { icon: 'M5 20v-8 M12 20V7 M19 20v-6 M3 12h4 M10 7h4 M17 14h4 M5 4v3 M3.5 5.5L5 4l1.5 1.5', color: '#ff9e3d', tag: 'c.fxtag.multiband' },
  patina: { icon: 'M3 15c1.5-3 3-3 4.5 0s3 3 4.5 0 3-3 4.5 0 3 3 4.5 0 M5 8.5h.01 M10 6.5h.01 M15.5 9h.01 M19.5 6h.01', color: '#e8875a', tag: 'c.fxtag.patina' },
  bloom: { icon: 'M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z M12 10c-1.5-3-1.5-5.5 0-7.5 1.5 2 1.5 4.5 0 7.5z M14 12c3-1.5 5.5-1.5 7.5 0-2 1.5-4.5 1.5-7.5 0z M12 14c1.5 3 1.5 5.5 0 7.5-1.5-2-1.5-4.5 0-7.5z M10 12c-3 1.5-5.5 1.5-7.5 0 2-1.5 4.5-1.5 7.5 0z', color: '#ff9fb8', tag: 'c.fxtag.bloom' },
  forge: { icon: 'M4 18h16 M6 18l3-9h6l3 9 M12 9V4 M9 13h6', color: '#ff7a45', tag: 'c.fxtag.forge' },
  expanse: { icon: 'M3 12c3-6 6-6 9 0s6 6 9 0 M3 17c3-4 6-4 9 0s6 4 9 0', color: '#5fa8ff', tag: 'c.fxtag.expanse' },
  lens: { icon: 'M12 4a8 8 0 1 0 0.01 0 M12 8a4 4 0 1 0 0.01 0 M3 21l4-4', color: '#9fb4d0', tag: 'c.fxtag.lens' },
  contour: { icon: 'M3 18l4-12 4 12 4-12 4 12 M3 21h18', color: '#7ee0a8', tag: 'c.fxtag.contour' },
  carve: { icon: 'M3 14c3 0 4-6 6-6s3 8 6 8 3-4 6-4 M3 21h18', color: '#6cb4ff', tag: 'c.fxtag.carve' },
  crest: { icon: 'M3 18l5-9 4 5 3-9 6 13 M3 6h18', color: '#ffbf5e', tag: 'c.fxtag.crest' },
  grip: { icon: 'M4 18c4 0 5-12 8-12s4 6 8 6 M4 21h16 M4 3v15', color: '#ff6f91', tag: 'c.fxtag.grip' },
  build: { icon: 'M3 20c6 0 10-4 13-14 M13 6h3v3 M20 3v18 M3 20h18', color: '#ffb347', tag: 'c.fxtag.build' },
  master: { icon: 'M4 20V9 M9 20V5 M14 20v-8 M19 20V7 M2.5 4.5h19 M2.5 20.5h19', color: '#f2b84b', tag: 'c.fxtag.master' },
  analyzer: { icon: 'M3 17c2-1 2.5-9 4.5-9s2 6 4 6 2.5-9 4.5-9 2.5 8 5 9 M3 20.5h18', color: '#9fb4d0', tag: 'c.fxtag.analyzer' },
  grove: { icon: 'M12 21V11 M12 11c-4 0-7-3-7-7 4 0 7 3 7 7z M12 14c3 0 6-2 6-6-3 0-6 2-6 6z M7 21h10', color: '#8fd16a', tag: 'c.fxtag.grove' },
  gyre: { icon: 'M3 12c2-5 4-5 6 0s4 5 6 0 4-5 6 0 M12 3a9 9 0 1 0 0.01 0', color: '#5fd0e0', tag: 'c.fxtag.gyre' },
  lyric: { icon: 'M9 3a3 3 0 0 1 6 0v7a3 3 0 0 1-6 0z M5 10a7 7 0 0 0 14 0 M12 17v4 M3 14h3 M18 14h3', color: '#ff7fb2', tag: 'c.fxtag.lyric' },
  stinRack: { icon: 'M3 5h18v5H3Z M3 14h18v5H3Z M7 7.5h.01 M7 16.5h.01 M12 7.5h5 M12 16.5h5', color: '#e0a44a', tag: 'c.fxtag.stinRack' },
  keystone: { icon: 'M4 18h16 M6 18V9l6-5 6 5v9 M10 18v-5h4v5', color: '#a98bff', tag: 'c.fxtag.keystone' },
  chords: { icon: 'M7 3v18 M12 3v18 M17 3v18 M4 7.5h16 M4 12.5h16 M4 17.5h16 M7 10h.01 M12 15h.01 M17 10h.01', color: '#7fd1b9', tag: 'c.fxtag.chords' },
  plugin: { icon: ICONS.vst, color: '#9a8cf0', tag: 'c.fxtag.plugin' },
};
export const FX_ORDER = ['denoise', 'tune', 'voice', 'vocoder', 'lyric', 'gate', 'eq', 'carve', 'filter', 'rider', 'deess', 'comp', 'fet', 'grip', 'sat', 'forge', 'delay', 'half', 'warp', 'pump', 'contour', 'chorus', 'phaser', 'gyre', 'patina', 'bloom', 'grove', 'build', 'stereo', 'multiband', 'reverb', 'expanse', 'limit', 'master', 'crest', 'analyzer', 'lens', 'keystone', 'chords', 'stinRack'] as const;
export const TC = ['#4f8ef7', '#5aa9e6', '#69c3d6', '#47b8a8', '#5fbf8a', '#7c8cf8', '#e0a44a', '#9a8cf0', '#d9678f', '#8b93a1'];

export function Icon(props: { d: string; size?: number; sw?: number }) {
  return (
    <svg width={props.size ?? 14} height={props.size ?? 14} viewBox="0 0 24 24" fill="none" stroke="currentColor"
      stroke-width={props.sw ?? 2} stroke-linecap="round" stroke-linejoin="round"><path d={props.d} /></svg>
  );
}

/** Coloured flat effect icon (no background); `dim` greys it out for bypassed effects. */
export function FxTile(props: { type: FxKind; size: number; icon?: number; dim?: boolean }) {
  return (
    <span class={['fxart', { dim: !!props.dim }]}style={{ width: props.size + 'px', height: props.size + 'px' }}
      innerHTML={FX_ART[props.type] ?? ''} />
  );
}

export function DropdownArrow() {
  return <svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true" style={{ flex: 'none' }}>
    <path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" />
  </svg>;
}
