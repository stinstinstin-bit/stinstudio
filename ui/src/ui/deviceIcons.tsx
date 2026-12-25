// One icon per device, the same wherever it appears (Settings → Plugins, Add channel, Channel Rack,
// FX picker, mixer slots). The shape says the role and the drawing says the kind:
//   - StinStudio's own effects: their coloured artwork (fxArt.ts), as before;
//   - StinStudio's own instruments: their coloured artwork (instArt.ts) on a round plate;
//   - third-party plugins: a thin outline, round for an instrument and square for an effect,
//     holding a glyph of the plugin's category (or its initials, Settings → Look → Plugin icons).
// Samples never use any of these: they stay a bare instrument glyph (instIcons.tsx).
import { Match, Show, Switch } from 'solid-js';
import type { Channel, Fx, FxKind, PluginInfo, PluginRef } from '../api/types';
import { pluginScan } from '../state/pluginScan';
import { prefs } from '../state/prefs';
import { FXMETA, FxTile } from './icons';
import { INST_ART, type BuiltinInstrument } from './instArt';

export type { BuiltinInstrument } from './instArt';

/** What an icon stands for. A plugin needs its name and its scanned category, nothing else. */
export type DeviceRef =
  | { t: 'fx'; kind: FxKind }
  | { t: 'inst'; kind: BuiltinInstrument }
  | { t: 'plugin'; instrument: boolean; name: string; category?: string };

export const pluginDevice = (p: Pick<PluginInfo, 'name' | 'category'>, instrument: boolean): DeviceRef =>
  ({ t: 'plugin', instrument, name: p.name, category: p.category });

/** Outline glyphs (24×24 stroke paths) for kinds of instruments a scan reports. */
const INST_GLYPH = {
  synth: 'M3 15l4-8 4 8 4-8 4 8 M3 20h18',
  sampler: 'M4 4h7v7H4z M13 4h7v7h-7z M4 13h7v7H4z M13 13h7v7h-7z',
  keys: 'M3 5h18v14H3z M8 5v8 M12 5v8 M16 5v8 M8 13v6 M12 13v6 M16 13v6',
} as const;

// First match wins. Categories are VST3 subcategories ("Fx|Delay", "Instrument|Sampler") and LV2
// classes ("Equaliser", "Limiter"); several can be joined with "|".
const EFFECT_RULES: [RegExp, FxKind][] = [
  [/equali[sz]|\beq\b/i, 'eq'],
  [/limit/i, 'limit'],
  [/gate|expander/i, 'gate'],
  [/dynamic|compress/i, 'comp'],
  [/delay|echo/i, 'delay'],
  [/reverb|room|spatial/i, 'reverb'],
  [/distort|satur|amplifier|simulator|waveshap/i, 'sat'],
  [/filter/i, 'filter'],
  [/phaser/i, 'phaser'],
  [/chorus|flang|modulat/i, 'chorus'],
  [/pitch/i, 'tune'],
  [/analy[sz]/i, 'analyzer'],
  [/restor|noise/i, 'denoise'],
  [/master/i, 'master'],
  [/stereo|surround/i, 'stereo'],
];
const INST_RULES: [RegExp, keyof typeof INST_GLYPH][] = [
  [/sampler|drum/i, 'sampler'],
  [/piano|keys|organ/i, 'keys'],
];

/** The outline glyph of a third-party plugin, from its category; the generic plugin glyph when it says nothing we know. */
export function pluginGlyph(category: string | undefined, instrument: boolean): string {
  const c = category ?? '';
  if (instrument) return INST_GLYPH[INST_RULES.find(([re]) => re.test(c))?.[1] ?? 'synth'];
  const kind = EFFECT_RULES.find(([re]) => re.test(c))?.[1];
  return kind ? FXMETA[kind].icon : FXMETA.plugin.icon;
}

/**
 * A plugin's initials: the first letters of its first two words ("Valhalla Room" VR, "Pro-Q 3" PQ,
 * "Vital 2" V2), of a camel-case name's parts ("EchoBoy" EB), else its first two letters ("Sitala" Si).
 */
export function monogram(name: string): string {
  const words = name.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
  const w = words[0] ?? '?';
  const parts = w.match(/\p{Lu}[\p{Ll}\p{N}]*/gu);
  if (parts && parts.length >= 2) return parts[0][0] + parts[1][0];
  return w.slice(0, 2).replace(/^./, ch => ch.toUpperCase());
}

/** A device's icon, `size` px square. `dim`: greyed out (a bypassed effect). */
export function DeviceIcon(p: { d: DeviceRef; size: number; dim?: boolean; title?: string }) {
  const box = () => ({ width: p.size + 'px', height: p.size + 'px' });
  return (
    <Switch>
      <Match when={p.d.t === 'fx' && p.d}>{d => <FxTile type={d().kind} size={p.size} dim={p.dim} />}</Match>
      <Match when={p.d.t === 'inst' && p.d}>{d =>
        <span class={['devicon own', { dim: !!p.dim }]} title={p.title} style={box()}><span class="art" innerHTML={INST_ART[d().kind]} /></span>
      }</Match>
      <Match when={p.d.t === 'plugin' && p.d}>{d =>
        <span class={['devicon ext', d().instrument ? 'inst' : 'fx', { dim: !!p.dim }]} title={p.title} style={box()}>
          <Show when={prefs().pluginIcons === 'letters'} fallback={
            <svg width={Math.round(p.size * .58)} height={Math.round(p.size * .58)} viewBox="0 0 24 24" fill="none" stroke="currentColor"
              stroke-width={p.size < 18 ? 2.2 : 1.75} stroke-linecap="round" stroke-linejoin="round"><path d={pluginGlyph(d().category, d().instrument)} /></svg>
          }><span class="mono" style={{ 'font-size': Math.max(7, Math.round(p.size * .38)) + 'px' }}>{monogram(d().name)}</span></Show>
        </span>
      }</Match>
    </Switch>
  );
}

/** The category the last scan found for a hosted plugin (projects keep no category), if any. */
export function scannedCategory(ref: Pick<PluginRef, 'cid' | 'format'>, instrument: boolean): string | undefined {
  const s = pluginScan();
  const list = (instrument ? s?.instruments : s?.plugins) ?? [];
  return list.find(p => p.cid === ref.cid && p.format === ref.format)?.category;
}

/** A mixer slot's device: a built-in effect's kind, or the hosted plugin it holds. */
export function fxDevice(f: Pick<Fx, 'type' | 'plugin'>): DeviceRef {
  return f.type === 'plugin' && f.plugin
    ? { t: 'plugin', instrument: false, name: f.plugin.name, category: scannedCategory(f.plugin, false) }
    : { t: 'fx', kind: f.type };
}

/** A channel's device when its names say nothing about what it plays; null for a sample channel. */
export function channelDevice(c: Channel): DeviceRef | null {
  switch (c.kind) {
    case 'synth': case 'hybrid': case 'keys': case 'musicbox': case 'resonator': return { t: 'inst', kind: c.kind };
    case 'plugin': return { t: 'plugin', instrument: true, name: c.plugin.name, category: scannedCategory(c.plugin, true) };
    default: return null;
  }
}
