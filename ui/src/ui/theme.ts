// Colour tokens. CSS reads the same names as variables (set on the page's root below);
// canvas code reads them from `T`, which is mutated in place when the theme changes. Cached
// canvas layers include `theme.epoch` in their key (frameLoop `Layer`), so they re-render.
import { createSignal } from '../lib/reactive';
import { FAMILY } from '../lib/color';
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
  bg0: '#ececef', bg1: '#ffffff', bg2: '#ffffff', bg3: '#f8f8f9', bg4: '#ffffff', bg5: '#ffffff', bg6: '#fdeef6', bg7: '#ffffff',
  line: '#dcdce1', line2: '#d5d5db', line3: '#c4c4cc',
  fg: '#0b0b0c', fgHi: '#0b0b0c', fg2: '#34373c', fg3: '#4b4f55', fg4: '#5d5d65', fg5: '#5d5d65', fg6: '#7e828a',
  blue: '#d9127a', blueHi: '#0b0b0c', green: '#2f7a2a', amber: '#8a5d00', pan: '#d9127a', red: '#c8223a', onBg: '#fde4f1',
  viz: '#ffffff', vizPanel: '#f8f8f9', vizGrid: '#ededf0', vizGrid2: '#dcdce1', vizAxis: '#c4c4cc', vizLabel: '#5d5d65',
  ink: '#0b0b0c', curve: '#d9127a', pre: '#a9adb4', post: '#d9127a', playhead: '#d9127a', onFill: '#ffffff',
  grid: '#f4f4f6', gridBar: '#a9a9b2', gridBeat: '#dedee3', gridRow: '#e9e9ed', gridSel: '#fdeaf4', gridBlack: '#eaeaee', laneAlt: '#f4f4f6', rulerBg: '#ffffff', rulerText: '#5d5d65', clipBody: '#ffffff',
  shade: 'rgba(255,255,255,.65)',
  keyW: '#ffffff', keyB: '#0b0b0c', keyWText: '#4d5157', keyBText: '#ffffff', onBand: '#0b0b0c', tint: 1.4,
  noteSat: 1, noteBase: '#ffffff',
  clipOpen: true, clipBase: '#ffffff', clipBodyPct: 100, clipHeadPct: 100, clipHeadSelPct: 78, clipHeadSelTo: '#ffffff',
  clipInkTo: '#000000', clipInkPct: 0, clipText: '#000000', clipTextSel: '#000000', laneArm: '#fbeaf2', gridShade: 'rgba(31,33,36,.022)',
};

// black and one charcoal in clear steps: page, sidebar, lane, panel, control; pink for what is on (Austin, 2026-12-27)
export const DARK: Tokens = {
  bg0: '#2e2e34', bg1: '#0b0b0d', bg2: '#0b0b0d', bg3: '#131316', bg4: '#0b0b0d', bg5: '#0b0b0d', bg6: '#232328', bg7: '#1d1d20',
  line: '#2d2d33', line2: '#404047', line3: '#60606a',
  fg: '#ffffff', fgHi: '#ffffff', fg2: '#ececf0', fg3: '#d2d2d8', fg4: '#b0b0b8', fg5: '#b0b0b8', fg6: '#7f7f89',
  blue: '#ff3d9a', blueHi: '#ffffff', green: '#8ccb84', amber: '#ecbb5c', pan: '#ff3d9a', red: '#ff7083', onBg: '#27272c',
  viz: '#0b0b0d', vizPanel: '#131316', vizGrid: '#212126', vizGrid2: '#2d2d33', vizAxis: '#60606a', vizLabel: '#b0b0b8',
  ink: '#ffffff', curve: '#ff3d9a', pre: '#7f7f89', post: '#ff3d9a', playhead: '#ff3d9a', onFill: '#000000',
  grid: '#17171a', gridBar: '#60606a', gridBeat: '#36363c', gridRow: '#212126', gridSel: '#232328', gridBlack: '#101013', laneAlt: '#17171a', rulerBg: '#0b0b0d', rulerText: '#b0b0b8', clipBody: '#131316',
  shade: 'rgba(11,11,13,.65)',
  keyW: '#f2f2f5', keyB: '#0b0b0d', keyWText: '#3a3a41', keyBText: '#ffffff', onBand: '#0b0b0c', tint: 1,
  noteSat: 1, noteBase: '#0b0b0d',
  clipOpen: true, clipBase: '#0b0b0d', clipBodyPct: 100, clipHeadPct: 100, clipHeadSelPct: 78, clipHeadSelTo: '#ffffff',
  clipInkTo: '#000000', clipInkPct: 0, clipText: '#000000', clipTextSel: '#000000', laneArm: '#33142a', gridShade: 'rgba(255,255,255,.016)',
};

/** CSS variables that are not canvas tokens. Both themes list the same names. */
type Css = Record<string, string>;
export interface ThemeDef { id: 'light' | 'dark'; light: boolean; t: Tokens; css: Css }

const LIGHT_CSS: Css = {
  '--outline': '#d5d5db', // the rim of windows, menus, buttons, fields
  '--sel-bg': '#fde4f1', '--sel-bg2': '#fdeef6', '--sel-ring': '#c4c4cc', '--drag-bg': '#fde4f1', '--mixer-bg': '#ffffff', '--dialog-bg': '#ffffff',
  '--on-warm': '#ffffff', '--danger': '#c8223a', '--arm-bg': '#fbeaf2', '--meter-clip': '#d0202f',
  '--knob-track': '#d5d5db', '--knob-cap': '#0b0b0c', '--knob-ptr': '#ffffff', '--fader-cap': '#0b0b0c', '--fader-line': '#ffffff',
  '--shadow': 'rgba(32,34,38,.16)', '--shadow2': 'rgba(32,34,38,.10)', '--win-close': '#c42b1c', '--on-win-close': '#ffffff', '--sys-light': '#ffffff', '--sys-dark': '#0b0b0d',
  '--logo-tile': '#1b1c1e', '--logo-top': '#ffffff', '--logo-low': '#ff4fa3', '--fam-drums': FAMILY.drums,
};
const DARK_CSS: Css = {
  '--outline': '#404047',
  '--sel-bg': '#27272c', '--sel-bg2': '#232328', '--sel-ring': '#60606a', '--drag-bg': '#2e2e34', '--mixer-bg': '#0b0b0d', '--dialog-bg': '#1d1d20',
  '--on-warm': '#000000', '--danger': '#ff7083', '--arm-bg': '#33142a', '--meter-clip': '#ff4d5e',
  '--knob-track': '#404047', '--knob-cap': '#ffffff', '--knob-ptr': '#0b0b0d', '--fader-cap': '#ffffff', '--fader-line': '#000000',
  '--shadow': 'rgba(0,0,0,.6)', '--shadow2': 'rgba(0,0,0,.4)',
  '--win-close': '#c42b1c', '--on-win-close': '#ffffff', '--sys-light': '#ffffff', '--sys-dark': '#0b0b0d',
  '--logo-tile': '#2e2e34', '--logo-top': '#ffffff', '--logo-low': '#ff4fa3', '--fam-drums': FAMILY.drums,
};

/** The two themes Settings offers. Ids are saved on this computer, never rename them. */
export const THEMES: ThemeDef[] = [
  { id: 'light', light: true, t: LIGHT, css: LIGHT_CSS },
  { id: 'dark', light: false, t: DARK, css: DARK_CSS },
];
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
const [themeMode, setThemeModeSig] = createSignal<ThemeMode>('light');
export { themeMode, themeVersion };

const KEY = 'wave.theme';
let mq: MediaQueryList | null = null;

function resolve(mode: ThemeMode): ThemeDef {
  const id = mode === 'system' ? (mq && !mq.matches ? 'dark' : 'light') : mode;
  return THEMES.find(t => t.id === id) ?? THEMES[0];
}

const VAR_TOKENS = ['bg0', 'bg1', 'bg2', 'bg3', 'bg4', 'bg5', 'bg6', 'bg7', 'line', 'line2', 'line3', 'fg', 'fgHi', 'fg2', 'fg3', 'fg4', 'fg5', 'fg6', 'blue', 'blueHi', 'green', 'amber', 'pan', 'red', 'onBg', 'viz', 'onBand'] as const;

function apply(def: ThemeDef) {
  Object.assign(T, def.t);
  theme.light = def.light;
  theme.epoch++;
  if (typeof document !== 'undefined') {
    const root = document.documentElement;
    root.dataset.theme = def.light ? 'light' : 'dark';
    root.style.setProperty('--font', FONT); root.style.setProperty('--font-display', FONT_DISPLAY);
    root.style.setProperty('--key-w', def.t.keyW); root.style.setProperty('--key-b', def.t.keyB); root.style.setProperty('--key-w-text', def.t.keyWText);
    root.style.setProperty('--grid', def.t.gridBeat); root.style.setProperty('--bar', def.t.gridBar);
    root.style.setProperty('--lane', def.t.grid); // the timeline's and the piano roll's grid, a step apart from the page
    for (const k of VAR_TOKENS) root.style.setProperty('--' + k.replace(/[A-Z]/g, m => '-' + m.toLowerCase()), def.t[k]);
    for (const [k, v] of Object.entries(def.css)) root.style.setProperty(k, v);
  }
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
  const mode: ThemeMode = saved ?? 'light';
  setThemeModeSig(mode);
  apply(resolve(mode));
  mq?.addEventListener?.('change', () => { if (themeMode() === 'system') apply(resolve('system')); });
}

// ---- accent colour: play buttons, active switches, highlights (not the grid, not status colours) ----
/** Accent presets as [dark-theme colour, light-theme colour]. Ids are saved on this computer, never rename them. */
export const ACCENTS: { id: string; c: [string, string] }[] = [
  { id: 'pink', c: ['#ff3d9a', '#d9127a'] },
  { id: 'green', c: ['#4ec08a', '#1a7f52'] },
  { id: 'blue', c: ['#4f8ef7', '#2563d9'] },
  { id: 'purple', c: ['#b18cf5', '#7446d6'] },
  { id: 'orange', c: ['#f0973f', '#b45309'] },
  { id: 'cyan', c: ['#3cc8dc', '#0c7a8c'] },
];
/** Current accent for canvas code (read at draw time). */
export const accent = { color: ACCENTS[0].c[0] };
const ACCENT_KEY = 'wave.accent';
const [accentMode, setAccentModeSig] = createSignal<string>('pink');
export { accentMode };
const isHex = (v: string) => /^#[0-9a-f]{6}$/i.test(v);

/** Relative luminance of a #rrggbb colour (WCAG). */
function lum(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const ch = (c: number) => { const v = c / 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * ch((n >> 16) & 255) + 0.7152 * ch((n >> 8) & 255) + 0.0722 * ch(n & 255);
}

/** Text colour drawn on an accent fill: dark ink on bright accents, white on deep ones. */
export const accentInk = (hex: string) => (lum(hex) > 0.18 ? '#000000' : '#ffffff');

/** The accent colour for a mode ('pink', a preset id, or a custom #rrggbb) in the current theme brightness. */
export function accentFor(mode: string, light = theme.light): string {
  if (isHex(mode)) return mode.toLowerCase();
  const p = ACCENTS.find(a => a.id === mode) ?? ACCENTS[0];
  return p.c[light ? 1 : 0];
}

function applyAccent() {
  const c = accentFor(accentMode());
  accent.color = c;
  // what is on, moving or adjustable is drawn in the accent: curves, the playhead, the pan mark
  T.curve = T.post = T.playhead = T.blue = T.pan = c;
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  for (const k of ['--accent', '--curve', '--playhead', '--blue', '--pan']) root.style.setProperty(k, c);
  // the play button is the one solid color on the bar: a deeper shade than the lines, so its icon is white
  const play = accentMode() === 'pink' ? (theme.light ? '#e8127f' : '#ff2e93') : accentFor(accentMode(), true);
  root.style.setProperty('--play', play);
  root.style.setProperty('--on-play', '#ffffff');
  root.style.setProperty('--on-accent', accentInk(c));
  // text on the accent fill: dark ink on bright accents, white on deep ones
  root.style.setProperty('--on-accent-fill', accentInk(c));
}

/** Switch the accent colour (persisted on this computer, never in a project). */
export function setAccent(mode: string) {
  const m = isHex(mode) || ACCENTS.some(a => a.id === mode) ? mode : 'pink';
  try { localStorage.setItem(ACCENT_KEY, m); } catch { /* private mode */ }
  setAccentModeSig(m);
  theme.epoch++;
  applyAccent();
  setThemeVersion(v => v + 1);
}

function loadAccent() {
  try { const v = localStorage.getItem(ACCENT_KEY); if (v && (isHex(v) || ACCENTS.some(a => a.id === v))) setAccentModeSig(v); } catch { /* ignore */ }
}

// ---- colour helpers for canvas ----
const rgbaCache = new Map<string, string>();
/** `hex` at opacity `a` (cached). */
export function rgba(hex: string, a: number): string {
  const k = hex + a;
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
