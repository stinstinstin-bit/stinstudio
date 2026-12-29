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
// Absolute shade endpoint for perceptual grid mixing, not a painted surface.
export const gridShadeFloor = '#000000';
export const LIGHT: Tokens = {
  bg0: '#ced2da', bg1: '#fefefe', bg2: '#fefefe', bg3: '#cbd3df', bg4: '#fbf9f5', bg5: '#fefefe', bg6: '#f9d4e5', bg7: '#dde3eb',
  line: '#c6cbd3', line2: '#a9b0bb', line3: '#878f9b',
  fg: '#0c0a0b', fgHi: '#0c0a0b', fg2: '#292d36', fg3: '#393f49', fg4: '#454b56', fg5: '#454b56', fg6: '#626a78',
  blue: '#e6127d', blueHi: '#0c0a0b', green: '#6a4aa8', amber: '#8e2f86', pan: '#e6127d', red: '#c8223a', onBg: '#f9d4e5',
  viz: '#d5deeb', vizPanel: '#d5deeb', vizGrid: '#bdc3ce', vizGrid2: '#aab2bf', vizAxis: '#838e9d', vizLabel: '#3e4550',
  ink: '#0c0a0b', curve: '#e6127d', pre: '#7b8594', post: '#e6127d', playhead: '#e6127d', onFill: '#fefefe',
  grid: '#e0e6ef', gridBar: '#8c95a4', gridBeat: '#ced3dc', gridRow: '#d7dce4', gridSel: '#f8d6e7', gridBlack: '#cdd3dd', laneAlt: '#e0e6ef', rulerBg: '#fefefe', rulerText: '#454b56', clipBody: '#fefefe',
  shade: 'rgba(255,255,255,.65)',
  keyW: '#fefefe', keyB: '#111012', keyWText: '#4d5157', keyBText: '#fefefe', onBand: '#0b0b0c', tint: 1.4,
  noteSat: 1, noteBase: '#fefefe',
  clipOpen: true, clipBase: '#fefefe', clipBodyPct: 100, clipHeadPct: 100, clipHeadSelPct: 0, clipHeadSelTo: '#d91478',
  clipInkTo: '#000000', clipInkPct: 0, clipText: '#000000', clipTextSel: '#fefefe', laneArm: '#f9d4e5', gridShade: 'rgba(70,30,52,.022)',
};

// deep charcoal in clear steps: page, sidebar, lane, panel, control; near-black screens; pink for what is on (look/CHOSEN.md)
export const DARK: Tokens = {
  bg0: '#343039', bg1: '#17151b', bg2: '#17151b', bg3: '#26212c', bg4: '#17151b', bg5: '#17151b', bg6: '#40333f', bg7: '#201d26',
  line: '#343039', line2: '#424248', line3: '#63626a',
  fg: '#ffffff', fgHi: '#ffffff', fg2: '#efedf0', fg3: '#d6d3d9', fg4: '#bab6be', fg5: '#bab6be', fg6: '#86838c',
  blue: '#ff3d9a', blueHi: '#ffffff', green: '#c4a9ee', amber: '#e0a3da', pan: '#ff3d9a', red: '#ff7083', onBg: '#40333f',
  viz: '#100e14', vizPanel: '#100e14', vizGrid: '#28222d', vizGrid2: '#343039', vizAxis: '#63626a', vizLabel: '#bab6be',
  ink: '#ffffff', curve: '#ff3d9a', pre: '#86838c', post: '#ff3d9a', playhead: '#ff3d9a', onFill: '#000000',
  grid: '#24212a', gridBar: '#726676', gridBeat: '#3a333e', gridRow: '#342d38', gridSel: '#35353a', gridBlack: '#1d1922', laneAlt: '#24212a', rulerBg: '#17151b', rulerText: '#bab6be', clipBody: '#221d28',
  shade: 'rgba(19,19,21,.65)',
  keyW: '#f2f2f5', keyB: '#100e14', keyWText: '#3a3a41', keyBText: '#ffffff', onBand: '#0b0b0c', tint: 1,
  noteSat: 1, noteBase: '#17151b',
  clipOpen: true, clipBase: '#17151b', clipBodyPct: 100, clipHeadPct: 100, clipHeadSelPct: 0, clipHeadSelTo: '#d91478',
  clipInkTo: '#000000', clipInkPct: 0, clipText: '#000000', clipTextSel: '#ffffff', laneArm: '#3a2230', gridShade: 'rgba(255,255,255,.016)',
};

/** CSS variables that are not canvas tokens. Both themes list the same names. */
type Css = Record<string, string>;
/** `cut`: a cutout look; it brings its own accent and shades for the music's colors. */
export interface ThemeDef { id: 'light' | 'dark' | 'burnt' | 'candy' | 'press' | 'afterdark' | 'lime' | 'cobalt' | 'cherry' | 'gold'; light: boolean; t: Tokens; css: Css; displayShades?: Record<string,string>; cut?: { accent: string; fill: string; ink: string; shades: Record<string, string> } }
const blend = (a: string, pct: number, b: string): string => '#' + [1, 3, 5].map(i => Math.round((parseInt(a.slice(i, i + 2), 16) * pct + parseInt(b.slice(i, i + 2), 16) * (100 - pct)) / 100).toString(16).padStart(2, '0')).join('');

// Stable editorial paper stocks for the cut-letter brand, independent of the workspace palette.
const WORDMARK_STOCK: Css = {
  '--wordmark-paper-ivory':'#f1e9da', '--wordmark-paper-news':'#e2d9c9', '--wordmark-paper-oat':'#f5eddf',
  // Physical printed heading stocks/inks remain constant when the chooser previews another workspace theme.
  '--edition-light-rail-ink':'#291d18', '--edition-light-rail-stock':'#f0e9d6', '--edition-cutout-shadow':'#1114',
  '--edition-press-overlay-strong':'#f0e5cfed', '--edition-press-overlay-soft':'#f0e5cf65', '--edition-press-shadow':'#45332150',
  '--edition-press-title':'#803c34', '--edition-candy-title-shadow':'#631234', '--edition-candy-title-shadow-soft':'#63123455',
};
const LIGHT_CSS: Css = {
  ...WORDMARK_STOCK,
  '--outline': '#acb3bf', // the rim of windows, menus, buttons, fields
  '--sel-bg': '#f9d4e5', '--sel-bg2': '#f8d6e7', '--sel-ring': '#e6127d', '--drag-bg': '#f9d4e5', '--mixer-bg': '#ffffff', '--dialog-bg': '#ffffff',
  '--on-warm': '#ffffff', '--danger': '#c8223a', '--arm-bg': '#fbeaf2', '--meter-clip': '#d0202f',
  '--knob-track': '#b9c0cb', '--knob-cap': '#ffffff', '--knob-cap2': '#d0d5df', '--knob-side': '#b5bdc9', '--knob-edge': '#222933', '--knob-grip': 'rgba(17,16,18,.3)', '--knob-shadow': 'rgba(42,26,34,.2)', '--knob-ptr': '#222933', '--fader-cap': '#ffffff', '--fader-line': '#222933',
  '--shadow': 'rgba(32,34,38,.16)', '--shadow2': 'rgba(32,34,38,.10)', '--win-close': '#c42b1c', '--on-win-close': '#ffffff', '--sys-light': '#ffffff', '--sys-dark': '#0b0b0d',
  '--logo-tile': '#1b1c1e', '--logo-top': '#ffffff', '--logo-low': '#ff4fa3', '--fam-drums': FAMILY.drums,
};
const DARK_CSS: Css = {
  ...WORDMARK_STOCK,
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
const CANDY: Print = { page: '#ffe5ef', side: '#f5bdd9', panel: '#e4d8f6', raised: '#e2a8cc', line: '#9a5d86', text: '#29142d', dim: '#52314d', accent: '#850a49', fill: '#f080b6', ink: '#29142d', second: '#53318d', danger: '#881332', screen: '#c8b7e5', paper: '#fff3fa', label: '#562443', labelInk: '#fff3fa', sheet: '#b9a8e7', banner: '#ffb7d9', light: true };
const BURNT: Print = { page: '#21150e', side: '#3e2517', panel: '#322218', raised: '#513522', line: '#b88a65', text: '#fff0d8', dim: '#e3c6a4', accent: '#ffad67', fill: '#f58d43', ink: '#211109', second: '#efcb90', danger: '#ff8c81', screen: '#160c08', paper: '#f9e5c0', label: '#f9e5c0', labelInk: '#211109', sheet: '#d6aa72', banner: '#3d2114' };
const PRESS: Print = { page: '#f9efdc', side: '#d9caac', panel: '#d8e0c6', raised: '#b4c6a5', line: '#5c7159', text: '#202b20', dim: '#3b4d39', accent: '#802626', fill: '#ce8c74', ink: '#202b20', second: '#315842', danger: '#902b24', screen: '#dce4cc', paper: '#fff5df', label: '#2d4736', labelInk: '#fff6e4', sheet: '#abbf9d', banner: '#d3bf99', light: true };
const AFTERDARK: Print = { page: '#17152b', side: '#32264b', panel: '#262541', raised: '#463658', line: '#a294c1', text: '#f8effc', dim: '#dbcaef', accent: '#d5baff', fill: '#c4a0f4', ink: '#190e2b', second: '#9ebcff', danger: '#ff9cae', screen: '#101020', paper: '#f2e5fc', label: '#f2e5fc', labelInk: '#190e2b', sheet: '#73bdb9', banner: '#302041' };
const LIME: Print = { page: '#141b0c', side: '#2b3b13', panel: '#22300f', raised: '#3c4b1e', line: '#9eb67a', text: '#f2fbdc', dim: '#d3e6b5', accent: '#d3ff55', fill: '#c5f243', ink: '#141a0a', second: '#9ee6a9', danger: '#ffac9f', screen: '#0c1408', paper: '#f2f5d4', label: '#c5f243', labelInk: '#141a0a', sheet: '#82ad49', banner: '#233015' };
const COBALT: Print = { page: '#10203a', side: '#284168', panel: '#1b3154', raised: '#2e4b71', line: '#91b5df', text: '#f1f8ff', dim: '#d3e3fb', accent: '#9ad7ff', fill: '#80c7ff', ink: '#0d1a32', second: '#b2e5f6', danger: '#ffafaf', screen: '#0a192d', paper: '#f2f5ed', label: '#eaf2ff', labelInk: '#0d1a32', sheet: '#88a9e0', banner: '#1e3b69' };
const CHERRY: Print = { page: '#220b0c', side: '#4c1217', panel: '#401011', raised: '#5b1c1a', line: '#c98078', text: '#fff0e8', dim: '#f2c3b9', accent: '#ff725b', fill: '#f44840', ink: '#210908', second: '#ffc0aa', danger: '#ffb1a1', screen: '#170708', paper: '#fff0e4', label: '#fff0e4', labelInk: '#210908', sheet: '#efa999', banner: '#501616' };
const GOLD: Print = { page: '#fffdf4', side: '#e9cb85', panel: '#f9e9c8', raised: '#ddbd75', line: '#977331', text: '#2c200b', dim: '#59401a', accent: '#704308', fill: '#efbf39', ink: '#291b08', second: '#795c36', danger: '#8c2423', screen: '#ecd49a', paper: '#fffdf4', label: '#38290d', labelInk: '#fff8df', sheet: '#ead29a', banner: '#ead296', light: true };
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
  ...(p.light ? { '--knob-cap': p.raised, '--knob-cap2': p.panel, '--knob-side': p.screen, '--knob-edge': p.line, '--knob-ptr': p.text, '--fader-cap': p.fill, '--fader-line': p.text } : { '--knob-cap': p.raised, '--knob-cap2': p.screen, '--knob-side': p.screen, '--knob-edge': p.line, '--knob-ptr': p.text, '--fader-cap': p.panel }),
  '--label': p.label, '--label-ink': p.labelInk, '--sheet': p.sheet, '--banner': p.banner,
  '--logo-tile': p.fill, '--logo-top': p.paper, '--logo-low': p.ink, '--paper': p.paper, '--print-ink': p.ink, '--second': p.second,
});
/** The music's colors in a cutout look: 14 swatches, then the same five families as lines in a plot. */
const shadesOf = (own: string): Record<string, string> => Object.fromEntries(
  '#e0a3da #c4a9ee #ffc2de #f3a8d0 #ff8fc4 #ffb0d4 #cfc4cc #ff5fa8 #ffd3e6 #eba9cf #d7b8f0 #b9a0ea #a79ea6 #eee8ec #b55cb0 #8c6bd3 #d65f9b #ee3a93 #857c86'.split(' ').map((c, i) => [c, own.split(' ')[i]]));

/** The neutral editions are still base looks (no cut-only behavior); their
 * own working stock and screen-only factory-color maps are independent. */
const BLACK_WAX: Tokens = {...DARK,
  bg0:'#3a2236',bg1:'#141217',bg2:'#141217',bg3:'#36152d',bg4:'#151217',bg5:'#141217',bg6:'#3e1932',bg7:'#251725',
  line:'#3a2236',line2:'#66304f',line3:'#955577',fg2:'#f5e8f0',fg3:'#e9d5e2',fg4:'#dfbed1',fg5:'#dfbed1',
  onBg:'#3e1932',viz:'#100b12',vizPanel:'#100b12',vizGrid:'#2f1930',vizGrid2:'#482440',vizAxis:'#955577',vizLabel:'#dfbed1',
  grid:'#271522',gridBar:'#98627e',gridBeat:'#49273d',gridRow:'#3b1f31',gridSel:'#482440',gridBlack:'#21131d',laneAlt:'#271522',rulerBg:'#141217',rulerText:'#dfbed1',clipBody:'#2a1423',
};
const BLACK_WAX_CSS:Css={...DARK_CSS,'--outline':'#713653','--sel-bg':'#51223d','--sel-bg2':'#36152d','--drag-bg':'#51223d','--mixer-bg':'#141217','--dialog-bg':'#251725','--knob-track':'#63334f','--knob-edge':'#a44e7b','--fader-cap':'#3e1932'};
const WHITE_LABEL:Tokens={...LIGHT,bg1:'#fcfaf5',bg2:'#fcfaf5',bg3:'#d9dde4',bg4:'#fcfaf5',bg5:'#fcfaf5',bg6:'#d9e2ec',bg7:'#e5e9ef',bg0:'#c9cdd7',grid:'#e5e9f0',gridBeat:'#cdd3de',gridRow:'#d3d9e2',gridBlack:'#cdd4e1',laneAlt:'#e5e9f0',rulerBg:'#fcfaf5',viz:'#d9e0eb',vizPanel:'#d9e0eb'};
export const WHITE_LABEL_ACCENT = '#315e9a';
const WHITE_LABEL_CSS:Css={...LIGHT_CSS,'--dialog-bg':'#fcfaf5','--mixer-bg':'#fcfaf5','--outline':'#a4adb9','--sel-bg':'#d9e2ec','--sel-bg2':'#dbe2ea','--sel-ring':'#315e9a','--drag-bg':'#dbe2ea','--logo-low':'#395d82'};
const WAX_SHADES=shadesOf('#ff72be #92b5ff #cfa4ff #e7b9ff #ff9a84 #ffc298 #c9bbc8 #ff4cab #f6c2ed #a3dfe2 #bdd8ff #a7a4f4 #a6a0af #f8e6ef #ff72be #92b5ff #cfa4ff #ff9a84 #b9adb9');
const LABEL_SHADES=shadesOf('#adc5e8 #cfb4e5 #b7d8d9 #c6dfda #e7b4a4 #e6c9a9 #c4cad1 #8fb4db #e5e0d6 #e8b18b #a7cce4 #b1b0d8 #a9afb3 #e9e7e3 #315e9a #775295 #28777e #a54a35 #616977');

/** One more look = one Print and its 19 shades here, a name in the texts, a picture in assets/look. */
const cutDef = (id: ThemeDef['id'], p: Print, own: string): ThemeDef => ({ id, light: !!p.light, t: cutTokens(p), css: cutCss(p), cut: { accent: p.accent, fill: p.fill, ink: p.ink, shades: shadesOf(own) } });

/** The looks Settings offers. Ids are saved on this computer, never rename them. */
export const THEMES: ThemeDef[] = [
  { id: 'light', light: true, t: WHITE_LABEL, css: WHITE_LABEL_CSS, displayShades: LABEL_SHADES },
  { id: 'dark', light: false, t: BLACK_WAX, css: BLACK_WAX_CSS, displayShades: WAX_SHADES },
  cutDef('burnt', BURNT, '#f6a06b #8bbdcb #d9bd78 #e8c38f #f4cfa0 #fbe1bc #b7a18c #ff8850 #f2cd9d #f2e4a3 #b5d3e3 #9fb3d1 #a18a76 #f5e7d0 #f6a06b #8bbdcb #d9bd78 #f4cfa0 #a79a86'),
  cutDef('candy', CANDY, '#eb82af #8b9dcc #93d4c4 #c2b0e1 #f795b6 #f3bfd1 #bfb6c9 #ef5b98 #f4cddd #e9b38f #b2b5e3 #a1a3d1 #a299af #f4e9ec #a9226c #405eaa #276f70 #b62267 #665973'),
  cutDef('press', PRESS, '#ce9383 #8faec8 #b9cba7 #d7c8a5 #d0aaae #e7c5b1 #bfcbc0 #cf897a #ead7c2 #c5aedb #bec8af #91ac9b #a6afa1 #e5e6da #a04a45 #365c86 #476b54 #98536a #586a59'),
  cutDef('afterdark', AFTERDARK, '#cbaff4 #9ebcff #89d8d3 #c9c0f2 #f2a4cf #f2c0e0 #b2a5cb #ed87c0 #f2c9e7 #8fd8c6 #d4b8f6 #94a9ce #9888aa #e0d5eb #d5b2ff #9ebcff #89d8d3 #f2a4cf #a093b7'),
  cutDef('lime', LIME, '#d3ef79 #9fcbf7 #9cd8bc #cad8a3 #f5c487 #edf4bd #b6c4a0 #b6eb47 #e4f2d3 #ebb9d0 #a6e0bc #7cba90 #a1b28d #e7ecd8 #d3ef79 #9fcbf7 #9cd8bc #f5c487 #9daf89'),
  cutDef('cobalt', COBALT, '#79aff6 #bda7f1 #82d7e8 #9aadea #f4bd8e #dbe7f6 #adbdd3 #6db6fa #c6e6ff #f2d898 #87d3e4 #899ed7 #9daac5 #e4ecf5 #79aff6 #bda7f1 #82d7e8 #f4bd8e #a0b6d0'),
  cutDef('cherry', CHERRY, '#ff7561 #a9bdf7 #f7c184 #e88b72 #ec9dcc #ffd0b9 #c4a9a0 #ff5447 #ffc8a9 #f6d18a #f0ad84 #d79376 #aa8e89 #f7e3d6 #ff7561 #a9bdf7 #f7c184 #ec9dcc #b89a8c'),
  cutDef('gold', GOLD, '#e1b852 #b1c0dc #e5aa83 #d9c7b0 #d9a8b8 #eadac4 #c8b9a5 #e0b952 #f4e5bb #edb1a0 #ecd2b2 #c4a07c #bab3a2 #eee9dc #91631b #485f8a #934e2a #8b4567 #776a4d'),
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
/** Opaque print ink uses the edition's accessible accent shade, not the paler decoration fill. */
export const posterTitleInk = (th: ThemeDef): string => th.cut?.accent ?? (th.light ? CANDY.accent : DARK.blue);
/** Cherry 45's launch print stock is explicitly deep cherry red; editor palette stays unchanged. */
export const cherryCoverStock = '#9c2437';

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
/** The actual resolved edition, including the two neutral base palettes and system mode. */
export const editionLook = (): ThemeDef => { themeVersion(); return current; };
/** The cutout look that is on, or null (reactive). */
export const cutLook = (): ThemeDef | null => { themeVersion(); return current.cut ? current : null; };
/** Canvas labels use the same lowercase presentation as editorial HTML. Data and musical notation are unchanged.
 * Theme epoch already invalidates cached drawing layers on a change. */
export const displayLabel = (s: string): string => s.toLowerCase();

/** Native CSS cursors; cache the immutable artwork, not mouse positions. Strict
 * percent encoding keeps literal SVG parentheses out of CSS/recording URL
 * parsing, while native cursor hotspot and resize/drag modes stay intact. */
const editionCursorCache = new WeakMap<ThemeDef, { normal:string; pointer:string }>();
export function editionCursors(def:ThemeDef):{ normal:string; pointer:string } {
  const cached = editionCursorCache.get(def);
  if (cached) return cached;
  // Two opposite edges remain visible on any grid or clip. The miniature
  // black pressed record has etched grooves, a specular arc, paper label
  // and spindle hole; its center label and arrow carry the edition color.
  const label = def.cut?.fill ?? def.css['--logo-low'];
  const darkEdge = def.css['--sys-dark'], lightEdge = def.css['--sys-light'];
  const cursor = (pointer: boolean) => {
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><g stroke-linejoin="round"><path d="M3 2 20 13 12 15 10 24 3 2Z" fill="${label}" stroke="${darkEdge}" stroke-width="3.6"/><path d="M3 2 20 13 12 15 10 24 3 2Z" fill="${label}" stroke="${lightEdge}" stroke-width="1.65"/></g>${pointer ? `<g transform="translate(23.5 23.5)"><circle r="7.5" fill="${darkEdge}" stroke="${lightEdge}" stroke-width="1.2"/><circle r="6.5" fill="none" stroke="#7e7881" stroke-width=".55"/><circle class="record-groove" r="5.7" fill="none" stroke="#56515b" stroke-width=".5"/><circle r="4.8" fill="none" stroke="#8b8590" stroke-width=".45"/><circle r="3.9" fill="none" stroke="#57505a" stroke-width=".45"/><path d="M-5.8-2.2A6.2 6.2 0 0 1 1.4-6 M-4.8-1.7A5.2 5.2 0 0 1 1.1-5 M3.5 4.5A5.7 5.7 0 0 0 5.7 .2" fill="none" stroke="#d5cfd6" stroke-width=".62" opacity=".9"/><circle r="3.05" fill="${label}" stroke="${darkEdge}" stroke-width=".45"/><path d="M-1.8-.9H1.7 M-1.4 1.2H1.1" stroke="${darkEdge}" stroke-width=".36" opacity=".75"/><circle r=".77" fill="${lightEdge}" stroke="${darkEdge}" stroke-width=".35"/></g>` : ''}</svg>`;
    return 'url("data:image/svg+xml,' + encodeURIComponent(svg).replace(/[!'()*]/g, c => '%' + c.charCodeAt(0).toString(16).toUpperCase()) + '") 3 2, ' + (pointer ? 'pointer' : 'default');
  };
  const result = { normal: cursor(false), pointer: cursor(true) };
  editionCursorCache.set(def,result);
  return result;
}

function apply(def: ThemeDef) {
  current = def;
  const shades = def.cut?.shades ?? def.displayShades;
  setShades(shades ?? null);
  Object.assign(T, def.t);
  T.gridBar = blend(def.t.gridBar, 86, def.t.fg);
  T.gridBeat = blend(def.t.gridBeat, 78, def.t.fg);
  T.gridRow = blend(def.t.gridRow, 72, def.t.fg);
  T.laneAlt = blend(def.t.grid, 90, def.t.fg);
  T.gridShade = def.light ? 'rgba(0,0,0,.035)' : 'rgba(255,255,255,.038)';
  theme.light = def.light;
  theme.epoch++;
  if (typeof document !== 'undefined') {
    const root = document.documentElement;
    root.dataset.theme = def.light ? 'light' : 'dark';
    root.dataset.currentEdition = def.id;
    const cursors = editionCursors(def);
    root.style.setProperty('--edition-cursor',cursors.normal);
    root.style.setProperty('--edition-pointer',cursors.pointer);
    if (def.cut) { root.dataset.cut = def.id; const [wash, dots] = printTiles(def.t.fg); root.style.setProperty('--tex-wash', wash); root.style.setProperty('--tex-dots', dots); } else delete root.dataset.cut;
    root.style.setProperty('--font', FONT); root.style.setProperty('--font-display', def.cut ? "'Russo One', " + FONT : FONT_DISPLAY);
    root.style.setProperty('--key-w', def.t.keyW); root.style.setProperty('--key-b', def.t.keyB); root.style.setProperty('--key-w-text', def.t.keyWText);
    root.style.setProperty('--grid', T.gridBeat); root.style.setProperty('--bar', T.gridBar);
    root.style.setProperty('--lane', T.grid); // the timeline's and the piano roll's grid, a step apart from the page
    for (const k of VAR_TOKENS) root.style.setProperty('--' + k.replace(/[A-Z]/g, m => '-' + m.toLowerCase()), T[k]);
    for (const [k, v] of Object.entries(def.css)) root.style.setProperty(k, v);
  }
  if (shades && typeof document !== 'undefined') document.documentElement.style.setProperty('--fam-drums', shades[FAMILY.drums]);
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
  const cut = current.cut, labelDefault = current.id === 'light' && accentMode() === 'pink', c = cut?.accent ?? (labelDefault ? WHITE_LABEL_ACCENT : accentFor(accentMode()));
  accent.color = c;
  // what is on, moving or adjustable is drawn in the accent: curves, the playhead, the pan mark
  T.curve = T.post = T.playhead = T.blue = T.pan = c;
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  for (const k of ['--accent', '--curve', '--playhead', '--blue', '--pan']) root.style.setProperty(k, c);
  // the play button is the one solid color on the bar: a deeper shade than the lines, so its icon is white
  const play = accentMode() === 'pink' ? (theme.light ? '#e6127d' : '#ff2e93') : accentFor(accentMode(), true);
  root.style.setProperty('--play', cut?.fill ?? (labelDefault ? c : play));
  root.style.setProperty('--on-play', cut?.ink ?? '#ffffff');
  root.style.setProperty('--on-accent', accentInk(c));
  // text on the accent fill: dark ink on bright accents, white on deep ones
  // a filled button: white words on a pink deep enough to read them, the same in light and dark
  const fill = cut?.fill ?? (labelDefault ? c : accentMode() === 'pink' ? '#d80f75' : c);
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
