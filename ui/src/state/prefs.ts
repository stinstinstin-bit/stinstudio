// User preferences kept on this computer (localStorage), applied live. The theme lives in
// ui/theme.ts; audio and MIDI devices are saved by the engine.
import { createSignal } from '../lib/reactive';
import type { AskService } from '../lib/askLink';
import { parseLang, setLang, type Lang } from '../lib/i18n';
import { getBackend } from '../api/backend';
import * as A from './actions';
import { U } from './ui';
import { setFullscreen } from './fullscreen';
import { setAssistant } from './mixAssist';
import { setHoverTips } from '../ui/hoverTips';
import { validPttBinding } from '../lib/pttBinding';

export const RACK_LABELS = { min: 200, initial: 248, max: 336 } as const;

export interface Prefs {
  variationModel: string;
  variationDevice: string;
  /** interface language */
  lang: Lang;
  /** interface zoom, 0.8–1.5 */
  uiScale: number;
  /** instrument icons on playlist clips */
  clipIcons: boolean;
  /** the Piano roll shows the song's key (when one is known): rows out of it dimmed, its own lifted,
   *  and the same on the roll's keyboard */
  rollKeyHl: boolean;
  /** the Piano roll keeps drawn, moved and stamped notes on the song's key */
  scaleLock: boolean;
  /** play notes while drawing / dragging them in the piano roll (and the rack's key lane), and presets
   *  while browsing them; lighting a Channel Rack step is silent, as in FL */
  noteAudition: boolean;
  /** autosave interval in minutes (0 = off): a saved project is saved to its file, one that
   *  was never saved gets a crash-recovery copy (app/src/recovery.rs) */
  autosaveMin: number;
  /** show the tool hint in the toolbar's hint line */
  hints: boolean;
  /** resting the pointer on a control says what it does (ui/hoverTips.ts) */
  hoverTips: boolean;
  /** FL's CPU meter (load + underrun count) in the toolbar's output block, beside the volume; on
   *  by default. The underrun count is always in Settings → Audio. */
  cpuMeter: boolean;
  /** open the app in full screen (F11 toggles it any time) */
  startFullscreen: boolean;
  /** room between the Channel Rack's step buttons (state/pattern.ts RACK_SPACINGS) */
  rackLabelWidth: number;
  rackSpacing: 'normal' | 'roomy' | 'wide';
  /** FL's Channel Rack "Auto resize: Minimum height": the rack is as tall as its channels need
   *  (floating, or alone in a bottom dock strip), up to the room there is */
  rackAutoH: boolean;
  /** each channel row shows its icon before its name (right-click the rack's title bar). Off: the
   *  name gets the icon's room — long plugin names fit — and is centred */
  rackIcons: boolean;
  /** the mix assistant: while playing, inserts covering each other get a badge on their strip */
  mixAssistant: boolean;
  /** the guide's line over the Playlist: the next useful step for the song (state/guideNext.ts) */
  songGuide: boolean;
  /** the Ask ChatGPT button in the toolbar (F1 and Help → Ask ChatGPT work either way) */
  askButton: boolean;
  /** The AI app "Ask AI" opened last ('' = none yet): offered first. */
  askApp: AskService | '';
  /** the toolbar clock shows minutes:seconds:centiseconds instead of bar:beat:16th (FL: click the time display) */
  clockTime: boolean;
  /** FL's "Edit patterns in > Piano roll": double-click on a playlist pattern clip that plays
   *  through one channel opens the Piano roll on that channel; off (and patterns on several
   *  channels, or none): the Channel Rack always */
  dblPatternRoll: boolean;
  /** FL's auto routing: every new channel (a sampler, a synth or plugin, a MIDI import) also lands
   *  on a mixer insert of its own — the first free one, else a new one after the last, named and
   *  coloured after the channel */
  routeFreeInsert: boolean;
  /** the keyboard at the bottom of an instrument's window (the Synth, StinStudio Instruments, a Music Box, a
   *  plugin's settings): hidden until the piano button in its title bar shows it, for every such window */
  chanKeys: boolean;
  /** how wide the Mixer's strips are (right-click the Mixer's title bar): compact leaves the
   *  strip EQ out, normal shows its curve, wide also a knob per band and filter */
  mixStrip: MixStrip;
  /** the strip EQ's editor under the selected insert's effects is open */
  mixEqOpen: boolean;
  /** what the Mixer's strips show (right-click the Mixer's title bar or a strip): the insert's
   *  effects as rows (off: the rack beside the strips is the one place for them, and the faders
   *  and meters take the room) */
  mixFxRows: boolean;
  /** the strip EQ on Normal and Wide strips (its curve; knobs too on Wide) */
  mixStripEq: boolean;
  /** the values under the pan and stereo knobs */
  mixKnobVals: boolean;
  /** the fader's dB readout at the foot of a strip */
  mixDbFoot: boolean;
  /** the routing cables, send dots and "M" buttons of the maximized Mixer */
  mixRouting: boolean;
  /** the Playlist's tempo lane above the ruler (Settings → Look, View → Tempo lane); off by
   *  default. A song with a tempo map shows the lane either way (lib/tempoLane tempoLaneShown) */
  tempoLane: boolean;
  /** The live background (ui/Sky.tsx) behind the start screen, sidebar, transport and live screen. */
  liveSky: boolean;
  /** One short local sonic signature on empty-studio launch. */
  startupSound: boolean;
  /** Edition-specific cues, only while the opening chooser is visible. */
  roomSound: boolean;
  /** third-party plugins drawn as a glyph of their category, or as their initials */
  pluginIcons: 'glyph' | 'letters';
  /** which program's shortcuts the keys follow where the two differ (state/liveKeys.ts) */
  shortcuts: 'fl' | 'live';
  /** Explicit DAW-local hold-to-talk chord (empty = unbound). */
  pttBinding: string;
}

export type MixStrip = 'compact' | 'normal' | 'wide';
export const MIX_STRIPS: MixStrip[] = ['compact', 'normal', 'wide'];

/** the interface scales offered (Settings → Look, View → Interface scale) */
export const UI_SCALES = [0.8, 0.9, 1, 1.1, 1.25, 1.5] as const;

const KEY = 'wave.prefs';
const DEFAULTS: Prefs = { variationModel: 'acestep-v15-turbo-Q4_K_M.gguf', variationDevice: '', lang: 'en', uiScale: 1, clipIcons: true, rollKeyHl: true, scaleLock: false, noteAudition: true, autosaveMin: 2, hints: true, hoverTips: true, cpuMeter: true, startFullscreen: false, rackLabelWidth: RACK_LABELS.initial, rackSpacing: 'normal', rackAutoH: true, rackIcons: true, mixAssistant: true, songGuide: true, askButton: true, askApp: '', clockTime: false, dblPatternRoll: false, routeFreeInsert: false, chanKeys: false, pluginIcons: 'glyph', mixStrip: 'normal', mixEqOpen: false, mixFxRows: true, mixStripEq: false, mixKnobVals: true, mixDbFoot: true, mixRouting: true, tempoLane: false, liveSky: true, startupSound: true, roomSound: true, shortcuts: 'fl', pttBinding: 'Alt+Shift+KeyP' };

function load(): Prefs {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    const rackLabelWidth = Number.isInteger(v.rackLabelWidth) && v.rackLabelWidth >= RACK_LABELS.min && v.rackLabelWidth <= RACK_LABELS.max
    ? v.rackLabelWidth : RACK_LABELS.initial;
    return { ...DEFAULTS, ...v, roomSound: typeof v.roomSound === 'boolean' ? v.roomSound : DEFAULTS.roomSound, rackLabelWidth, lang: parseLang(v.lang), uiScale: (UI_SCALES as readonly number[]).includes(v.uiScale) ? v.uiScale : DEFAULTS.uiScale, rackSpacing: ['roomy', 'wide'].includes(v.rackSpacing) ? v.rackSpacing : 'normal', pluginIcons: v.pluginIcons === 'letters' ? 'letters' : 'glyph', shortcuts: v.shortcuts === 'live' ? 'live' : 'fl', pttBinding: validPttBinding(v.pttBinding ?? DEFAULTS.pttBinding), mixStrip: MIX_STRIPS.includes(v.mixStrip) ? v.mixStrip : 'normal' }; } catch { return { ...DEFAULTS }; }
}

const [prefs, setPrefsSig] = createSignal<Prefs>(DEFAULTS);
export { prefs };

export function setPref<K extends keyof Prefs>(k: K, v: Prefs[K]) {
  const next = { ...prefs(), [k]: v };
  setPrefsSig(next);
  try { localStorage.setItem(KEY, JSON.stringify(next)); } catch { /* private window */ }
  applyPref(k, next);
}

export function resetPrefs() {
  setPrefsSig({ ...DEFAULTS });
  try { localStorage.removeItem(KEY); } catch { /* ignore */ }
  for (const k of Object.keys(DEFAULTS) as (keyof Prefs)[]) applyPref(k, DEFAULTS);
}

let timer: ReturnType<typeof setInterval> | null = null;

function applyPref(k: keyof Prefs, p: Prefs) {
  if (k === 'lang') setLang(p.lang);
  // off: no hint line under the menus, and no status / hint line at the bottom of the Channel
  // rack and the Piano roll either (styles.css `.nohints`)
  if (k === 'hints' && typeof document !== 'undefined') document.documentElement.classList.toggle('nohints', !p.hints);
  if (k === 'hoverTips') setHoverTips(p.hoverTips);
  if (k === 'uiScale') void applyScale(p.uiScale);
  // switching it on (or off) in Settings shows what it does now, not only at the next start
  if (k === 'startFullscreen') void setFullscreen(p.startFullscreen);
  if (k === 'mixAssistant') void setAssistant(p.mixAssistant);
  if (k === 'autosaveMin') {
    if (timer) clearInterval(timer);
    timer = null;
    // the autosave is a recovery snapshot (recovery.rs), saved project or not: it never writes
    // over the project's own file, so the last save stays as the user made it
    if (p.autosaveMin > 0) timer = setInterval(() => {
      if (U.openingProject) return;
      void A.recoveryTick(); // also drops a stale snapshot once nothing is unsaved
    }, p.autosaveMin * 60_000);
  }
}

async function applyScale(z: number) {
  // the webview's own zoom keeps text crisp; a browser (or a refusing webview) falls back to CSS zoom.
  // The saved scale is applied at startup, before the backend is up: wait for it (be() would throw
  // and the scale silently stayed at 100% on every launch).
  const b = await getBackend();
  if (await b.win?.setZoom(z) === true) {
    // the detached panels' windows are webviews of their own: they follow (and new ones open at it)
    await b.setDetachedZoom(z).catch(() => {});
    return;
  }
  // CSS zoom. 100vh is measured before the zoom, so the app would be z times the window's
  // height and its bottom (the mixer) cut off: --ui-zoom lets the layout divide it back out.
  const st = document.documentElement.style as CSSStyleDeclaration & { zoom: string };
  st.zoom = z === 1 ? '' : String(z);
  if (z === 1) st.removeProperty('--ui-zoom'); else st.setProperty('--ui-zoom', String(z));
}

/** Load and apply saved preferences. Call once at startup. */
export function initPrefs() {
  const p = load();
  setPrefsSig(p);
  setLang(p.lang);
  // full screen needs the window (the backend): main.tsx applies it once that is up
  for (const k of Object.keys(p) as (keyof Prefs)[]) if (k !== 'startFullscreen' && p[k] !== DEFAULTS[k]) applyPref(k, p);
  // autosave is a timer, not a value: it must start at the default interval too (it never ran
  // until the setting was changed once)
  if (p.autosaveMin === DEFAULTS.autosaveMin) applyPref('autosaveMin', p);
}
