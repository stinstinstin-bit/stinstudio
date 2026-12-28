// Colour tokens. CSS reads the same names as variables (set on the page's root below);
// canvas code reads them from `T`, which is mutated in place when the theme changes. Cached
// canvas layers include `theme.epoch` in their key (frameLoop `Layer`), so they re-render.
import { createSignal } from '../lib/reactive';
import { FAMILY, setShades, skin } from '../lib/color';
import { printTiles } from './print';
import { t } from '../lib/i18n';
import type { TranslationKey } from '../lib/i18n';

export interface Tokens {
  // surfaces
  bg0: string; bg1: string; bg2: string; bg3: string; bg4: string; bg5: string; bg6: string; bg7: string;
  line: string; line2: string; line3: string;
  // text
  fg: string; fgHi: string; fg2: string; fg3: string; fg4: string; fg5: string; fg6: string;
  // accents
  blue: string; blueHi: string; green: string; amber: string; pan: string; red: string; onBg: string;
  // plots (effect windows, editors)
  viz: string; vizPanel: string; vizGrid: string; vizGrid2: string; vizAxis: string; vizLabel: string;
  /** ink on plots: numbers, marks */
  ink: string;
  /** functional lines: automation, EQ, filter, envelope and compressor curves, scopes and waves (CSS `--curve`) */
  curve: string;
  /** "before" signal (spectrum pre, input pitch, input level) */
  pre: string;
  /** "after" signal (spectrum post, corrected pitch, output) */
  post: string;
  playhead: string;
  /** text drawn on a saturated fill */
  onFill: string;
  /** playlist */
  grid: string; gridBar: string; gridBeat: string;
  /** the line between two lanes, the selected lane, a black key's row */
  gridRow: string; gridSel: string; gridBlack: string;
  laneAlt: string; rulerBg: string; rulerText: string; clipBody: string;
  shade: string;
  /** piano keys (pitch views) */
  keyW: string; keyB: string; keyWText: string; keyBText: string;
  /** text on a band/accent-coloured handle */
  onBand: string;
  /** a light-tinted accent fill strength multiplier (light needs a bit more) */
  tint: number;
  /** Piano roll notes: how much of the channel's colour a full-velocity note shows (0..1), over which base */
  noteSat: number; noteBase: string;
  /** playlist clips: body/header mixes of the clip colour with a base, ink for notes/waveforms */
  clipBase: string; clipBodyPct: number; clipHeadPct: number; clipHeadSelPct: number; clipHeadSelTo: string;
  /** a pattern clip has no block behind it: its notes lie on the grid in the clip's colour */
  clipOpen: boolean;
  clipInkTo: string; clipInkPct: number; clipText: string; clipTextSel: string; laneArm: string; gridShade: string;
}

// One look, two sets of values (docs/stinstudio/look). Only the values differ: every name exists in both,
// and nothing outside this file may write a surface, text or line color of its own (hardColors.test.ts).
export const LIGHT: Tokens = {
  bg0: '#eeeaed', bg1: '#ffffff', bg2: '#ffffff', bg3: '#f5f2f4', bg4: '#ffffff', bg5: '#ffffff', bg6: '#fbdcec', bg7: '#ffffff',
  line: '#e3dce0', line2: '#d5d0d4', line3: '#bfb9be',
  fg: '#0c0a0b', fgHi: '#0c0a0b', fg2: '#2e292c', fg3: '#443d41', fg4: '#564e53', fg5: '#564e53', fg6: '#7c7479',
  blue: '#e6127d', blueHi: '#0c0a0b', green: '#6a4aa8', amber: '#8e2f86', pan: '#e6127d', red: '#c8223a', onBg: '#fbdcec',
  viz: '#dfdde0', vizPanel: '#dfdde0', vizGrid: '#cbc8cd', vizGrid2: '#bfbcc2', vizAxis: '#a5a1a8', vizLabel: '#4f494e',
  ink: '#0c0a0b', curve: '#e6127d', pre: '#a09ba3', post: '#e6127d', playhead: '#e6127d', onFill: '#ffffff',
  grid: '#f4f1f3', gridBar: '#a8a0a5', gridBeat: '#ddd8db', gridRow: '#e6e1e4', gridSel: '#fdeaf4', gridBlack: '#ebe7ea', laneAlt: '#f4f1f3', rulerBg: '#ffffff', rulerText: '#564e53', clipBody: '#ffffff',
  shade: 'rgba(255,255,255,.65)',
  keyW: '#ffffff', keyB: '#111012', keyWText: '#4d5157', keyBText: '#ffffff', onBand: '#0b0b0c', tint: 1.4,
  noteSat: 1, noteBase: '#ffffff',
  clipOpen: true, clipBase: '#ffffff', clipBodyPct: 100, clipHeadPct: 100, clipHeadSelPct: 0, clipHeadSelTo: '#d91478',
  clipInkTo: '#000000', clipInkPct: 0, clipText: '#000000', clipTextSel: '#ffffff', laneArm: '#fbdcec', gridShade: 'rgba(70,30,52,.022)',
};

// deep charcoal in clear steps: page, sidebar, lane, panel, control; near-black screens; pink for what is on (look/CHOSEN.md)
export const DARK: Tokens = {
  bg0: '#303035', bg1: '#131315', bg2: '#131315', bg3: '#19191b', bg4: '#131315', bg5: '#131315', bg6: '#36363b', bg7: '#222225',
  line: '#303035', line2: '#424248', line3: '#63626a',
  fg: '#ffffff', fgHi: '#ffffff', fg2: '#efedf0', fg3: '#d6d3d9', fg4: '#bab6be', fg5: '#bab6be', fg6: '#86838c',
  blue: '#ff3d9a', blueHi: '#ffffff', green: '#c4a9ee', amber: '#e0a3da', pan: '#ff3d9a', red: '#ff7083', onBg: '#36363b',
  viz: '#0c0c0d', vizPanel: '#0c0c0d', vizGrid: '#26262a', vizGrid2: '#303035', vizAxis: '#63626a', vizLabel: '#bab6be',
  ink: '#ffffff', curve: '#ff3d9a', pre: '#86838c', post: '#ff3d9a', playhead: '#ff3d9a', onFill: '#000000',
  grid: '#212124', gridBar: '#6b6a72', gridBeat: '#38383d', gridRow: '#2c2c30', gridSel: '#35353a', gridBlack: '#1b1b1d', laneAlt: '#212124', rulerBg: '#131315', rulerText: '#bab6be', clipBody: '#1a1a1c',
  shade: 'rgba(19,19,21,.65)',
  keyW: '#f2f2f5', keyB: '#0c0c0d', keyWText: '#3a3a41', keyBText: '#ffffff', onBand: '#0b0b0c', tint: 1,
  noteSat: 1, noteBase: '#131315',
  clipOpen: true, clipBase: '#131315', clipBodyPct: 100, clipHeadPct: 100, clipHeadSelPct: 0, clipHeadSelTo: '#d91478',
  clipInkTo: '#000000', clipInkPct: 0, clipText: '#000000', clipTextSel: '#ffffff', laneArm: '#3a2230', gridShade: 'rgba(255,255,255,.016)',
};

/** CSS variables that are not canvas tokens. Both themes list the same names. */
type Css = Record<string, string>;
/** `cut`: a cutout look; it brings its own accent and shades for the music's colors. */
export interface ThemeDef { id: 'light' | 'dark' | 'burnt' | 'candy' | 'press' | 'afterdark'; light: boolean; t: Tokens; css: Css; cut?: { accent: string; fill: string; ink: string; shades: Record<string, string> } }
const blend = (a: string, pct: number, b: string): string => '#' + [1, 3, 5].map(i => Math.round((parseInt(a.slice(i, i + 2), 16) * pct + parseInt(b.slice(i, i + 2), 16) * (100 - pct)) / 100).toString(16).padStart(2, '0')).join('');

const LIGHT_CSS: Css = {
  '--outline': '#e2d5dc', // the rim of windows, menus, buttons, fields
  '--sel-bg': '#fbdcec', '--sel-bg2': '#fdeaf4', '--sel-ring': '#e6127d', '--drag-bg': '#fbdcec', '--mixer-bg': '#ffffff', '--dialog-bg': '#ffffff',
  '--on-warm': '#ffffff', '--danger': '#c8223a', '--arm-bg': '#fbeaf2', '--meter-clip': '#d0202f',
  '--knob-track': '#e2d9de', '--knob-cap': '#ffffff', '--knob-cap2': '#eeebed', '--knob-side': '#e4dfe2', '--knob-edge': '#111012', '--knob-grip': 'rgba(17,16,18,.3)', '--knob-shadow': 'rgba(42,26,34,.2)', '--knob-ptr': '#111012', '--fader-cap': '#ffffff', '--fader-line': '#111012',
  '--shadow': 'rgba(32,34,38,.16)', '--shadow2': 'rgba(32,34,38,.10)', '--win-close': '#c42b1c', '--on-win-close': '#ffffff', '--sys-light': '#ffffff', '--sys-dark': '#0b0b0d',
  '--logo-tile': '#1b1c1e', '--logo-top': '#ffffff', '--logo-low': '#ff4fa3', '--fam-drums': FAMILY.drums,
};
const DARK_CSS: Css = {
  '--outline': '#3f353c',
  '--sel-bg': '#36363b', '--sel-bg2': '#303035', '--sel-ring': '#ff3d9a', '--drag-bg': '#36363b', '--mixer-bg': '#131315', '--dialog-bg': '#222225',
  '--on-warm': '#000000', '--danger': '#ff7083', '--arm-bg': '#33142a', '--meter-clip': '#ff4d5e',
  '--knob-track': '#4b4a52', '--knob-cap': '#36363c', '--knob-cap2': '#101012', '--knob-side': '#0b0b0c', '--knob-edge': '#55545c', '--knob-grip': 'rgba(255,255,255,.26)', '--knob-shadow': 'rgba(0,0,0,.55)', '--knob-ptr': '#ffffff', '--fader-cap': '#1c1c1f', '--fader-line': '#ffffff',
  '--shadow': 'rgba(0,0,0,.6)', '--shadow2': 'rgba(0,0,0,.4)',
  '--win-close': '#c42b1c', '--on-win-close': '#ffffff', '--sys-light': '#ffffff', '--sys-dark': '#0b0b0d',
  '--logo-tile': '#2e2e34', '--logo-top': '#ffffff', '--logo-low': '#ff4fa3', '--fam-drums': FAMILY.drums,
};

/**
 * The cutout looks: late-90s comic print, one shape layer (cutout.css) over two sets of values. Numbers from the art
 * direction of Dec 28; every text pairing is at least 4.5:1 (theme.test.tsx). `shades` repaints the music's own
 * colors for the look, on screen only: a song never changes (lib/color.ts `skin`).
 */
interface Print { page: string; side: string; panel: string; raised: string; line: string; text: string; dim: string; accent: string; fill: string; ink: string; second: string; danger: string; screen: string; paper: string;
  /** a title's label, its letters, the second paper, the start screen's banner */ label: string; labelInk: string; sheet: string; banner: string; light?: boolean }
const BURNT: Print = { page: '#141211', side: '#1c1816', panel: '#241e1a', raised: '#302822', line: '#92735c', text: '#f8e9d4', dim: '#c4b39f', accent: '#ff9a52', fill: '#d86b2d', ink: '#15100d', second: '#e4bd8a', danger: '#ff6f5c', screen: '#0e0c0b', paper: '#f1dfc3', label: '#f1dfc3', labelInk: '#15100d', sheet: '#e4bd8a', banner: '#241e1a' };
const CANDY: Print = { page: '#fdf8ef', side: '#f4ecdd', panel: '#f6efe2', raised: '#eae0ce', line: '#7b6f61', text: '#14100f', dim: '#574d47', accent: '#bd0a5e', fill: '#ff4a9c', ink: '#14100f', second: '#0b55bf', danger: '#b0241c', screen: '#ece3d3', paper: '#ffffff', label: '#14100f', labelInk: '#fdf8ef', sheet: '#7fc1ff', banner: '#7fc1ff', light: true };
const PRESS: Print = { page: '#faf9f5', side: '#efede6', panel: '#f3f1ea', raised: '#e4e1d8', line: '#75706a', text: '#111111', dim: '#55514c', accent: '#b51a12', fill: '#f2453a', ink: '#111111', second: '#2f5878', danger: '#a30f2d', screen: '#e6e3da', paper: '#ffffff', label: '#111111', labelInk: '#faf9f5', sheet: '#c3d1df', banner: '#d9d5ca', light: true };
const AFTERDARK: Print = { page: '#0d0f16', side: '#12151f', panel: '#181c29', raised: '#222839', line: '#6d7896', text: '#eef3ff', dim: '#b3bdd6', accent: '#5fb8ff', fill: '#3fa2f5', ink: '#0b0d14', second: '#ff7fbe', danger: '#ff7a7a', screen: '#090b10', paper: '#e8efff', label: '#e8efff', labelInk: '#0b0d14', sheet: '#ff8cc4', banner: '#181c29' };
const cutTokens = (p: Print): Tokens => ({
  ...(p.light ? LIGHT : DARK),
  bg0: p.raised, bg1: p.page, bg2: p.page, bg3: p.side, bg4: p.page, bg5: p.page, bg6: p.raised, bg7: p.panel,
  line: p.raised, line2: blend(p.line, 45, p.page), line3: p.line,
  fg: p.text, fgHi: p.text, fg2: p.text, fg3: blend(p.text, 60, p.dim), fg4: p.dim, fg5: p.dim, fg6: p.line,
  blue: p.accent, blueHi: p.text, green: p.second, amber: p.second, pan: p.accent, red: p.danger, onBg: p.raised,
  viz: p.screen, vizPanel: p.screen, vizGrid: p.panel, vizGrid2: p.raised, vizAxis: p.line, vizLabel: p.dim,
  ink: p.text, curve: p.accent, pre: p.line, post: p.accent, playhead: p.accent, onFill: p.ink,
  grid: p.panel, gridBar: blend(p.line, 78, p.panel), gridBeat: blend(p.line, 22, p.panel), gridRow: p.raised, gridSel: blend(p.line, 30, p.panel), gridBlack: p.light ? blend(p.raised, 70, p.panel) : p.side, laneAlt: p.panel, rulerBg: p.page, rulerText: p.dim, clipBody: p.side,
  shade: p.light ? LIGHT.shade : 'rgba(0,0,0,.5)', keyW: p.paper, keyB: p.light ? p.ink : p.screen, keyWText: p.ink, keyBText: p.light ? p.page : p.text, onBand: p.ink,
  noteBase: p.page, clipBase: p.page, clipHeadSelTo: p.text, clipInkTo: p.ink, clipText: p.ink, clipTextSel: p.light ? p.page : p.ink, laneArm: blend(p.danger, 22, p.page),
});
const cutCss = (p: Print): Css => ({
  ...(p.light ? LIGHT_CSS : DARK_CSS),
  '--outline': blend(p.line, 60, p.page), '--sel-bg': p.raised, '--sel-bg2': p.panel, '--sel-ring': p.accent, '--drag-bg': p.raised, '--mixer-bg': p.page, '--dialog-bg': p.panel,
  '--on-warm': p.ink, '--danger': p.danger, '--arm-bg': blend(p.danger, 22, p.page), '--meter-clip': p.danger,
  '--knob-track': blend(p.line, 55, p.page),
  ...(p.light ? {} : { '--knob-cap': p.raised, '--knob-cap2': p.screen, '--knob-side': p.screen, '--knob-edge': p.line, '--knob-ptr': p.text, '--fader-cap': p.panel }),
  '--label': p.label, '--label-ink': p.labelInk, '--sheet': p.sheet, '--banner': p.banner,
  '--logo-tile': p.fill, '--logo-top': p.paper, '--logo-low': p.ink, '--paper': p.paper, '--print-ink': p.ink, '--second': p.second,
});
/** The music's colors in a cutout look: 14 swatches, then the same five families as lines in a plot. */
const shadesOf = (own: string): Record<string, string> => Object.fromEntries(
  '#e0a3da #c4a9ee #ffc2de #f3a8d0 #ff8fc4 #ffb0d4 #cfc4cc #ff5fa8 #ffd3e6 #eba9cf #d7b8f0 #b9a0ea #a79ea6 #eee8ec #b55cb0 #8c6bd3 #d65f9b #ee3a93 #857c86'.split(' ').map((c, i) => [c, own.split(' ')[i]]));

/** One more look = one Print and its 19 shades here, a name in the texts, a picture in assets/look. */
const cutDef = (id: ThemeDef['id'], p: Print, own: string): ThemeDef => ({ id, light: !!p.light, t: cutTokens(p), css: cutCss(p), cut: { accent: p.accent, fill: p.fill, ink: p.ink, shades: shadesOf(own) } });

/** The looks Settings offers. Ids are saved on this computer, never rename them. */
export const THEMES: ThemeDef[] = [
  { id: 'light', light: true, t: LIGHT, css: LIGHT_CSS },
  { id: 'dark', light: false, t: DARK, css: DARK_CSS },
  cutDef('burnt', BURNT, '#f6a66f #dd6a40 #d9b08c #cba384 #f7dcb8 #fbe8cf #b39c84 #ff8a4a #f3cfa9 #e2a27c #f0b48a #cf7a4e #a89684 #f5e9d8 #f6a66f #dd6a40 #d9b08c #f7dcb8 #9c8a76'),
  cutDef('candy', CANDY, '#ff7ab8 #6fb4ff #ffb3d6 #ff9ccb #ff66ad #ff8cc2 #c9d3df #ff569f #ffd0e4 #f29acb #a9cdff #93a4ff #a5adb8 #e8ecf2 #d1187a #1565d8 #7a4fe0 #bd0a5e #646a76'),
  cutDef('press', PRESS, '#ff7a6b #9fb4c9 #f2b8ae #e89e92 #ff6a5e #ff958a #d0ccc4 #fa5a50 #f7d4cd #dd9a90 #c3d1df #8ba3bb #a9a59e #eceae4 #c4281d #3f6587 #8a4f46 #b01f16 #67635d'),
  cutDef('afterdark', AFTERDARK, '#6fbcff #8c9cff #ff9ccd #f083b8 #ff72b5 #ffb0d6 #c2cde3 #ff5aa6 #ffd2e8 #8fd0ff #b4beff #7f91f5 #98a2ba #e6ebf7 #6fbcff #8c9cff #ff9ccd #ff72b5 #8893ad'),
];
/** As they are shown: the dark ones in one row, the light ones under them. */
export const LOOK_ORDER: ThemeDef[] = [...THEMES].sort((a, b) => Number(a.light) - Number(b.light));
/** Themes of earlier versions, saved on someone's computer: each opens as the one of its own brightness. */
const OLD_THEMES: Record<string, ThemeDef['id']> = {
  soft: 'dark', slate: 'dark', dim: 'dark', midnight: 'dark', violet: 'dark', forest: 'dark', studio: 'dark', rose: 'dark', oled: 'dark',
  paper: 'light', sky: 'light', fog: 'light', sand: 'light',
};
/** A saved theme choice as today's: 'light', 'dark' or 'system'; null when there is none (or it is not a theme). */
export function savedTheme(v: string | null): ThemeMode | null {
  if (!v) return null;
  if (v === 'system' || THEMES.some(t => t.id === v)) return v as ThemeMode;
  return Object.hasOwn(OLD_THEMES, v) ? OLD_THEMES[v] : null;
}

/** The interface typeface: the one place it is named (its file: styles.css `@font-face`). Geist stands in for a
 *  letter it lacks. CSS reads this as `--font`, canvases through `font()`. */
export const FONT = "'Hanken Grotesk', 'Geist Variable', system-ui, sans-serif";
/** The display face, wide and light: only the few large things (the app's and the song's name, window titles, the
 *  transport's numbers). CSS reads it as `--font-display`. */
export const FONT_DISPLAY = "'Unbounded', " + FONT;
/** A canvas font: `font('600 11px')`. */
export const font = (spec: string) => `${spec} ${FONT}`;

/** Display name of a theme in the current language. */
export const themeName = (th: ThemeDef): string => t(('d.theme.' + th.id) as TranslationKey);

/** Current tokens (mutated in place on theme change; read at draw time). */
export const T: Tokens = { ...LIGHT };
/** A theme id from THEMES, or 'system' (follows the computer's setting). */
export type ThemeMode = ThemeDef['id'] | 'system';
export const theme = { epoch: 0, light: true };
const [themeVersion, setThemeVersion] = createSignal(0);
const [themeMode, setThemeModeSig] = createSignal<ThemeMode>('dark');
export { themeMode, themeVersion };

const KEY = 'wave.theme';
let mq: MediaQueryList | null = null;

function resolve(mode: ThemeMode): ThemeDef {
  const id = mode === 'system' ? (mq && !mq.matches ? 'dark' : 'light') : mode;
  return THEMES.find(t => t.id === id) ?? THEMES[1];
}

const VAR_TOKENS = ['bg0', 'bg1', 'bg2', 'bg3', 'bg4', 'bg5', 'bg6', 'bg7', 'line', 'line2', 'line3', 'fg', 'fgHi', 'fg2', 'fg3', 'fg4', 'fg5', 'fg6', 'blue', 'blueHi', 'green', 'amber', 'pan', 'red', 'onBg', 'viz', 'onBand'] as const;

let current: ThemeDef = THEMES[1];
/** The cutout look that is on, or null (reactive). */
export const cutLook = (): ThemeDef | null => { themeVersion(); return current.cut ? current : null; };

function apply(def: ThemeDef) {
  current = def;
  setShades(def.cut?.shades ?? null);
  Object.assign(T, def.t);
  theme.light = def.light;
  theme.epoch++;
  if (typeof document !== 'undefined') {
    const root = document.documentElement;
    root.dataset.theme = def.light ? 'light' : 'dark';
    if (def.cut) { root.dataset.cut = def.id; const [wash, dots] = printTiles(def.t.fg); root.style.setProperty('--tex-wash', wash); root.style.setProperty('--tex-dots', dots); } else delete root.dataset.cut;
    root.style.setProperty('--font', FONT); root.style.setProperty('--font-display', def.cut ? "'Russo One', " + FONT : FONT_DISPLAY);
    root.style.setProperty('--key-w', def.t.keyW); root.style.setProperty('--key-b', def.t.keyB); root.style.setProperty('--key-w-text', def.t.keyWText);
    root.style.setProperty('--grid', def.t.gridBeat); root.style.setProperty('--bar', def.t.gridBar);
    root.style.setProperty('--lane', def.t.grid); // the timeline's and the piano roll's grid, a step apart from the page
    for (const k of VAR_TOKENS) root.style.setProperty('--' + k.replace(/[A-Z]/g, m => '-' + m.toLowerCase()), def.t[k]);
    for (const [k, v] of Object.entries(def.css)) root.style.setProperty(k, v);
  }
  if (def.cut && typeof document !== 'undefined') document.documentElement.style.setProperty('--fam-drums', def.cut.shades[FAMILY.drums]);
  applyAccent();
  setThemeVersion(v => v + 1);
}

/** False until this computer has picked Light or Dark (the first start asks once, views/FirstStart.tsx). */
const [themeChosen, setThemeChosen] = createSignal(false);
export { themeChosen };

/** Switch theme (persisted). */
export function setTheme(mode: ThemeMode) {
  setThemeChosen(true);
  try { localStorage.setItem(KEY, mode); } catch { /* private mode */ }
  setThemeModeSig(mode);
  apply(resolve(mode));
}

/** Read the saved theme and follow the OS when set to "system". Call once at startup. */
export function initTheme() {
  if (typeof window === 'undefined') return;
  mq = window.matchMedia?.('(prefers-color-scheme: light)') ?? null;
  loadAccent();
  let saved: ThemeMode | null = null;
  try { saved = savedTheme(localStorage.getItem(KEY)); } catch { /* ignore */ }
  setThemeChosen(saved != null);
  const mode: ThemeMode = saved ?? 'dark';
  setThemeModeSig(mode);
  apply(resolve(mode));
  mq?.addEventListener?.('change', () => { if (themeMode() === 'system') apply(resolve('system')); });
}

// ---- accent colour: play buttons, active switches, highlights (not the grid, not status colours) ----
/** Accent presets as [dark-theme colour, light-theme colour]. Ids are saved on this computer, never rename them. */
export const ACCENTS: { id: string; c: [string, string] }[] = [
  { id: 'pink', c: ['#ff3d9a', '#e6127d'] },
  { id: 'purple', c: ['#b18cf5', '#7446d6'] },
];
/** Current accent for canvas code (read at draw time). */
export const accent = { color: ACCENTS[0].c[0] };
const ACCENT_KEY = 'wave.accent';
const [accentMode, setAccentModeSig] = createSignal<string>('pink');
export { accentMode };

/** Relative luminance of a #rrggbb colour (WCAG). */
function lum(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const ch = (c: number) => { const v = c / 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * ch((n >> 16) & 255) + 0.7152 * ch((n >> 8) & 255) + 0.0722 * ch(n & 255);
}

/** Text colour drawn on an accent fill: dark ink on bright accents, white on deep ones. */
export const accentInk = (hex: string) => (lum(hex) > 0.18 ? '#000000' : '#ffffff');

/** The accent colour for a preset id in the current theme brightness; one of an earlier version is pink. */
export function accentFor(mode: string, light = theme.light): string {
  const p = ACCENTS.find(a => a.id === mode) ?? ACCENTS[0];
  return p.c[light ? 1 : 0];
}

function applyAccent() {
  const cut = current.cut, c = cut?.accent ?? accentFor(accentMode());
  accent.color = c;
  // what is on, moving or adjustable is drawn in the accent: curves, the playhead, the pan mark
  T.curve = T.post = T.playhead = T.blue = T.pan = c;
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  for (const k of ['--accent', '--curve', '--playhead', '--blue', '--pan']) root.style.setProperty(k, c);
  // the play button is the one solid color on the bar: a deeper shade than the lines, so its icon is white
  const play = accentMode() === 'pink' ? (theme.light ? '#e6127d' : '#ff2e93') : accentFor(accentMode(), true);
  root.style.setProperty('--play', cut?.fill ?? play);
  root.style.setProperty('--on-play', cut?.ink ?? '#ffffff');
  root.style.setProperty('--on-accent', accentInk(c));
  // text on the accent fill: dark ink on bright accents, white on deep ones
  // a filled button: white words on a pink deep enough to read them, the same in light and dark
  const fill = cut?.fill ?? (accentMode() === 'pink' ? '#d80f75' : c);
  root.style.setProperty('--accent-fill', fill);
  root.style.setProperty('--on-accent-fill', cut?.ink ?? (accentMode() === 'pink' ? '#ffffff' : accentInk(c)));
}

/** Switch the accent colour (persisted on this computer, never in a project). */
export function setAccent(mode: string) {
  const m = ACCENTS.some(a => a.id === mode) ? mode : 'pink';
  try { localStorage.setItem(ACCENT_KEY, m); } catch { /* private mode */ }
  setAccentModeSig(m);
  theme.epoch++;
  applyAccent();
  setThemeVersion(v => v + 1);
}

function loadAccent() {
  try { const v = localStorage.getItem(ACCENT_KEY); if (v && ACCENTS.some(a => a.id === v)) setAccentModeSig(v); } catch { /* ignore */ }
}

// ---- colour helpers for canvas ----
const rgbaCache = new Map<string, string>();
/** `hex` at opacity `a` (cached). */
export function rgba(color: string, a: number): string {
  const hex = skin(color), k = hex + a;
  let v = rgbaCache.get(k);
  if (!v) {
    let h = hex.replace('#', '');
    if (h.length === 3) h = h.split('').map(c => c + c).join('');
    const n = parseInt(h.slice(0, 6), 16);
    v = `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`;
    rgbaCache.set(k, v);
  }
  return v;
}
