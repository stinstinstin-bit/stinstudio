import { Show } from 'solid-js';
import { cutLook } from './theme';
/** The app's mark: two halves of a wave, one turned against the other (app/icons/stinstudio-logo.svg). */
export function Logo(p: { size: number }) {
  return (
    <svg class="logo" width={p.size} height={p.size} viewBox="0 0 64 64" aria-hidden="true">
      <rect width="64" height="64" rx="14" fill="var(--logo-tile)" />
      <path d="M32 8a12 12 0 0 0 0 24z" fill="var(--logo-top)" /><path d="M32 32a12 12 0 0 1 0 24z" fill="var(--logo-low)" />
    </svg>
  );
}

/** A few large words cut from different pages, letter by letter. Only for the app's name and big titles. */
export function Ransom(p: { text: string }) {
  return <span class="ransom" aria-hidden="true">{[...p.text].map((c, i) => <i class={`r${(i * 7 + c.charCodeAt(0)) % 6}`}>{c}</i>)}</span>;
}

/** Where each star sits: right or left edge offset, top, size (in em of the name) and when it dims. */
const STARS: [string, string, number, number][] = [['calc(100% + .1em)', '-.3em', 0.5, 0], ['calc(100% + .62em)', '.28em', 0.26, 1.6], ['-.42em', '-.34em', 0.28, 2.7], ['58%', '-.62em', 0.2, 3.6]];
/** The app's name as its mark: lowercase, a few four-pointed stars around it. */
export function Wordmark() {
  return (
    <span class={['wordmark', { cutout: !!cutLook() }]} aria-label="StinStudio">
      <Show when={cutLook()} fallback={<span aria-hidden="true">stinstudio</span>}><Ransom text="stinstudio" /></Show>
      {STARS.map(([left, top, size, wait]) => (
        <svg aria-hidden="true" viewBox="0 0 24 24" style={{ left, top, width: size + 'em', height: size + 'em' }}>
          <path fill="currentColor" style={{ 'animation-delay': wait + 's' }} d="M12 0c.9 7.4 3.7 10.9 12 12-8.3 1.1-11.1 4.6-12 12-.9-7.4-3.7-10.9-12-12 8.3-1.1 11.1-4.6 12-12z" />
        </svg>
      ))}
    </span>
  );
}
