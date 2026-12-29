
// Record-groove splice: two offset pressed grooves and a physical tape-edit segment.
export const STIN_SPLICE = [
  'M31 7C17 7 7 18 7 32C7 43 13 51 22 55L27 44C21 42 18 38 18 32C18 24 23 19 30 18L34 7Z',
  'M41 9C51 13 57 22 57 32C57 46 47 57 33 57H30L35 46C42 45 46 39 46 32C46 26 43 22 37 20Z',
  'M32 24H38L32 40H26Z',
] as const;

export function Logo(p: { size: number }) {
  return <svg class="logo stin-logo" width={p.size} height={p.size} viewBox="0 0 64 64" aria-hidden="true">
    <path class="mark-tile" d="M6 1H54L63 10V58L58 63H10L1 54V6Z" fill="var(--logo-tile)" />
    <g class="mark-ink" fill="var(--logo-low)">
      <path d={STIN_SPLICE[0]} /><path d={STIN_SPLICE[1]} /><path d={STIN_SPLICE[2]} />
    </g>
  </svg>;
}

export function MixedWord(p: { text: string }) {
  const rhythm = p.text === 'stinstudio' ? [0, 0, 2, 3, 0, 0, 1, 3, 2, 3] : [0, 1, 2, 3, 0, 1, 3, 2, 0, 3];
  return <span class="mixed-letters" aria-hidden="true">{Array.from(p.text.toLocaleLowerCase()).map((c, i) => <i class={`m${rhythm[i % rhythm.length]}`}>{c === ' ' ? '\u00a0' : c}</i>)}</span>;
}

/** Original Claude-designed collage lettering, restored as the main wordmark. */
export function Ransom(p: {text:string}) {
  return <span class="ransom" aria-hidden="true">{[...p.text].map((c,i)=><i class={`r${(i*7+c.charCodeAt(0))%6}`}>{c}</i>)}</span>;
}

/** One original upright collage wordmark in every setting, with no streamer-style stars. */
export function Wordmark() {
  return <span class="wordmark cutout" aria-label="StinStudio">
    <span class="brand-word" aria-hidden="true"><Ransom text="stinstudio"/></span>
  </span>;
}

/** The complete signature: splice mark + original cutout lettering.
 * Use for standalone brand/author placements, not protocol names, paths or prose.
 * The artwork never changes; active theme tokens supply the ink and paper. */
export function BrandLockup(p: { size: number; class?: string }) {
  return <span class={'brand-lockup '+(p.class ?? '')} role="img" aria-label="StinStudio" style={{'--lockup-size':p.size+'px','--lockup-scale':String(p.size/24)}}>
    <Logo size={p.size}/><Wordmark/>
  </span>;
}
