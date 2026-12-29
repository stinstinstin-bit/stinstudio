// Light and Dark as pictures of the app: drawn small from each theme's own values for Settings, and as real
// pictures of a song (assets/look) for the first start (views/FirstStart.tsx).
import { t } from '../lib/i18n';
import { For } from 'solid-js';
import { FAMILY } from '../lib/color';
import { accentFor, themeMode, themeName, type ThemeDef } from './theme';

/** Lanes of the little song: family, then clips as [start, length] in bars of 48. */
const LANES: [keyof typeof FAMILY, [number, number][]][] = [
  ['drums', [[6, 16], [22, 8], [32, 16]]], ['drums', [[6, 24], [32, 16]]], ['bass', [[6, 24], [32, 16]]],
  ['melodic', [[0, 14], [24, 14], [40, 8]]], ['melodic', [[0, 48]]], ['vocals', [[6, 12], [18, 10], [32, 13]]], ['vocals', [[14, 4], [24, 5], [38, 6]]], ['fx', [[0, 5], [30, 4]]],
];
/** One turn of the wave in the little instrument. */
const WAVE = Array.from({ length: 41 }, (_, i) => { const x = i / 40; return `${i ? 'L' : 'M'}${(52 + x * 56).toFixed(1)} ${(92 - 6 * Math.sin(x * 12.6) - 2.4 * Math.sin(x * 25.1 + 0.6)).toFixed(1)}`; }).join('');

export function ThemePreview(p: { th: ThemeDef }) {
  const k = () => p.th.t, acc = () => p.th.cut?.accent ?? accentFor('pink', p.th.light), clip = (c: string) => p.th.cut?.shades[c] ?? c;
  return (
    <svg class="tpic" viewBox="0 0 176 110" aria-hidden="true">
      <rect width="176" height="110" fill={k().bg1} />
      <rect width="26" height="110" fill={k().bg3} />
      <For each={[12, 18, 24, 30, 36, 46, 52, 58, 64, 70]}>{(y, i) => <rect x="4" y={y} width={i() % 3 ? 14 : 11} height="1.6" rx=".8" fill={i() === 3 ? k().fg : k().fg6} />}</For>
      <rect x="30" y="5" width="16" height="2" rx="1" fill={k().fg} />
      <rect x="78" y="5" width="9" height="2" rx="1" fill={k().fg} /><rect x="90" y="5" width="9" height="2" rx="1" fill={k().fg6} />
      <rect x="162" y="3.500" width="10" height="5" rx="1" fill={k().bg0} />
      <rect x="50" y="12" width="126" height="48" fill={k().grid} />
      <For each={LANES}>{([fam, clips], i) => <>
        <rect x="30" y={14.4 + i() * 6} width={i() % 2 ? 9 : 12} height="1.6" rx=".8" fill={k().fg4} />
        <For each={clips}>{([a, len]) => <rect x={50 + a * 2.625} y={12.6 + i() * 6} width={len * 2.625 - 0.5} height="4.800" rx=".6" fill={clip(FAMILY[fam])} />}</For>
      </>}</For>
      <rect x="112" y="12" width=".7" height="48" fill={acc()} />
      <For each={[70, 80, 122, 132]}>{x => <rect x={x} y="67" width="6" height="2" rx="1" fill={k().fg} />}</For>
      <circle cx="101" cy="68" r="4.400" fill={acc()} /><path d="M99.800 66v4l3.200-2z" fill={p.th.css['--logo-top']} />
      <path d={WAVE} fill="none" stroke={acc()} stroke-width="1.200" stroke-linecap="round" stroke-linejoin="round" />
      <For each={[124, 138, 152, 166]}>{(x, i) => <>
        <circle cx={x} cy="90" r="4" fill={p.th.css['--knob-cap']} />
        <path d={i() % 2 ? `M${x - 3.7} 93.700a5.200 5.200 0 1 1 7.400 -7.400` : `M${x - 3.7} 93.700a5.200 5.200 0 0 1 0 -7.400`} fill="none" stroke={acc()} stroke-width=".8" stroke-linecap="round" />
        <rect x={x - 3} y="99" width="6" height="1.600" rx=".8" fill={k().fg4} />
      </>}</For>
    </svg>
  );
}

/** One theme to pick: its picture and its name. */
export function ThemeCard(p: { th: ThemeDef; pick: () => void; on?: boolean; photo?: string; catalog?: number; preview?: () => void; previewActive?: boolean; previewEnd?: () => void }) {
  const on = () => p.on ?? themeMode() === p.th.id;
  return (
    <button title={t('u.theme')} class={['themecard', { on: on(), previewing: !!p.previewActive }]} role="radio" aria-label={themeName(p.th)} style={p.catalog != null ? { "--sleeve-accent": p.th.cut?.fill ?? p.th.css["--logo-low"], "--sleeve-paper": p.th.t.bg1, "--sleeve-ink": p.th.t.fg } : undefined} aria-checked={on() ? 'true' : 'false'} onPointerEnter={() => p.preview?.()} onPointerLeave={e=>{if(!e.currentTarget.matches(':focus-visible')) p.previewEnd?.();}} onFocus={() => p.preview?.()} onBlur={e=>{if(!e.currentTarget.matches(':hover')) p.previewEnd?.();}} onClick={() => p.pick()}>
      {p.photo ? <img class="tpic" src={p.photo} alt="" width="1280" height="805" /> : <ThemePreview th={p.th} />}
      <span class="nm">{p.catalog != null && <small class="edition-catalog" aria-hidden="true">{String(p.catalog).padStart(2, "0")}</small>}{themeName(p.th)}</span>
    </button>
  );
}
