import { Show } from 'solid-js';
import { cutLook } from './theme';

// The splice mark: two opposing tape loops, each cut at a waveform-shaped junction.
// This exact silhouette is used everywhere, irrespective of color edition.
export const STIN_SPLICE = [
  'M55 8H28C15 8 7 16 7 28V34L20 25 29 32 40 23H55L48 16Z',
  'M9 56H36C49 56 57 48 57 36V30L44 39 35 32 24 41H9L16 48Z',
] as const;

export function Logo(p: { size: number }) {
  return <svg class="logo stin-logo" width={p.size} height={p.size} viewBox="0 0 64 64" aria-hidden="true">
    <path class="mark-tile" d="M5 1H53L63 11V59L58 63H11L1 53V5Z" fill="var(--logo-tile)" />
    <g class="mark-ink" fill="var(--logo-low)">
      <path d={STIN_SPLICE[0]} /><path d={STIN_SPLICE[1]} />
    </g>
  </svg>;
}

const STARS: [string, string, number, number][] = [
  ['calc(100% + .09em)', '-.16em', .32, 0], ['calc(100% + .37em)', '.23em', .16, 1.6],
];

export function MixedWord(p: { text: string }) {
  const rhythm = p.text === 'stinstudio' ? [0, 0, 2, 3, 0, 0, 1, 3, 2, 3] : [0, 1, 2, 3, 0, 1, 3, 2, 0, 3];
  return <span class="mixed-letters" aria-hidden="true">{Array.from(p.text.toLocaleLowerCase()).map((c, i) => <i class={`m${rhythm[i % rhythm.length]}`}>{c === ' ' ? '\u00a0' : c}</i>)}</span>;
}

/** Original Claude-designed collage lettering, restored as the main wordmark. */
export function Ransom(p: {text:string}) {
  return <span class="ransom" aria-hidden="true">{[...p.text].map((c,i)=><i class={`r${(i*7+c.charCodeAt(0))%6}`}>{c}</i>)}</span>;
}

/** One lowercase lockup with the original collage typography. */
export function Wordmark() {
  return <span class={['wordmark', { cutout: !!cutLook() }]} aria-label="StinStudio">
    <span class="brand-word" aria-hidden="true"><Show when={cutLook()} fallback="stinstudio"><Ransom text="stinstudio"/></Show></span>
    {STARS.map(([left, top, size, wait]) => <svg class="wordmark-star" aria-hidden="true" viewBox="0 0 24 24"
      style={{ left, top, width: size + 'em', height: size + 'em' }}>
      <path fill="currentColor" style={{ 'animation-delay': wait + 's' }} d="M12 0c.9 7.4 3.7 10.9 12 12-8.3 1.1-11.1 4.6-12 12-.9-7.4-3.7-10.9-12-12 8.3-1.1 11.1-4.6 12-12z" />
    </svg>)}
  </span>;
}
