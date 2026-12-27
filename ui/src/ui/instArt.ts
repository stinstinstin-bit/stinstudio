// Flat artwork of StinStudio's own instruments (viewBox 0 0 100 100, no background), in ink on
// the theme's grays, the working part in the accent, like fxArt.ts. Rendered via innerHTML by DeviceIcon inside a round
// plate (a round plate means "instrument"), so keep them static markup without ids.

const svg = (body: string) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none" width="100%" height="100%">${body}</svg>`;
const K = 'currentColor';

/** StinStudio's built-in instruments, as the Channel Rack's "Add channel" menu offers them. */
export type BuiltinInstrument = 'synth' | 'hybrid' | 'keys' | 'musicbox' | 'resonator';

export const INST_ART: Record<BuiltinInstrument, string> = {
  synth: svg(`
  <rect x="8" y="22" width="84" height="58" rx="9" fill="var(--bg0)" stroke="${K}" stroke-width="3"/>
  <rect x="16" y="30" width="44" height="28" rx="4" fill="var(--bg1)"/>
  <polyline points="20,52 32,36 32,52 44,36 44,52 56,36" stroke="var(--accent)" stroke-width="3.5" stroke-linejoin="round" stroke-linecap="round"/>
  <circle cx="74" cy="38" r="8" fill="var(--bg1)" stroke="${K}" stroke-width="2.5"/>
  <line x1="74" y1="38" x2="74" y2="31" stroke="${K}" stroke-width="3" stroke-linecap="round"/>
  <circle cx="74" cy="62" r="8" fill="var(--bg1)" stroke="${K}" stroke-width="2.5"/>
  <line x1="74" y1="62" x2="80" y2="58" stroke="${K}" stroke-width="3" stroke-linecap="round"/>
  <rect x="16" y="64" width="44" height="8" rx="3" fill="var(--bg1)"/>`),
  hybrid: svg(`
  <circle cx="38" cy="50" r="30" fill="var(--bg0)" stroke="${K}" stroke-width="3"/>
  <circle cx="38" cy="50" r="21" stroke="var(--accent)" stroke-width="2.5"/>
  <circle cx="38" cy="50" r="13" stroke="var(--accent)" stroke-width="2.5"/>
  <circle cx="38" cy="50" r="5" fill="var(--bg1)" stroke="${K}" stroke-width="2.5"/>
  <rect x="50" y="30" width="42" height="40" rx="7" fill="var(--bg1)" stroke="${K}" stroke-width="3"/>
  <polyline points="56,56 64,42 72,56 80,42 86,50" stroke="var(--accent)" stroke-width="3.5" stroke-linejoin="round" stroke-linecap="round"/>`),
  keys: svg(`
  <rect x="8" y="24" width="84" height="56" rx="7" fill="var(--bg0)" stroke="${K}" stroke-width="3"/>
  <rect x="14" y="40" width="72" height="34" rx="3" fill="var(--bg1)" stroke="${K}" stroke-width="2.5"/>
  ${[24.3, 34.6, 44.9, 55.1, 65.4, 75.7].map(x => `<line x1="${x}" y1="40" x2="${x}" y2="74" stroke="${K}" stroke-width="2"/>`).join('')}
  ${[21, 31, 52, 62, 72].map(x => `<rect x="${x}" y="40" width="7" height="20" rx="1.5" fill="${K}"/>`).join('')}
  <circle cx="22" cy="32" r="3" fill="var(--bg1)"/><circle cx="32" cy="32" r="3" fill="var(--bg1)"/>
  <rect x="58" y="29" width="24" height="6" rx="3" fill="var(--bg1)"/>`),
  musicbox: svg(`
  <path d="M8 46h66v32a4 4 0 0 1-4 4H12a4 4 0 0 1-4-4z" fill="var(--bg0)" stroke="${K}" stroke-width="3"/>
  <path d="M4 30l8-12h58l8 12z" fill="var(--bg1)" stroke="${K}" stroke-width="3"/>
  <rect x="4" y="30" width="74" height="16" rx="2" fill="var(--bg1)" stroke="${K}" stroke-width="3"/>
  ${[18, 26, 34, 42, 50].map((x, i) => `<rect x="${x}" y="54" width="5" height="${20 - i * 3}" rx="2" fill="var(--bg1)" stroke="${K}" stroke-width="2"/>`).join('')}
  <circle cx="62" cy="62" r="6" fill="var(--bg1)" stroke="${K}" stroke-width="2.5"/>
  <path d="M74 60h12v-10" stroke="${K}" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="86" cy="46" r="5" fill="var(--bg1)" stroke="${K}" stroke-width="2.5"/>`),
  resonator: svg(`
  <rect x="8" y="20" width="84" height="62" rx="10" fill="var(--bg0)" stroke="${K}" stroke-width="3"/>
  <rect x="15" y="27" width="70" height="48" rx="6" fill="var(--bg1)" stroke="${K}" stroke-width="2.5"/>
  <path d="M22 65V42M31 65V34M40 65V47M49 65V32M58 65V44M67 65V51M76 65V56" stroke="var(--accent)" stroke-width="4" stroke-linecap="round"/>
  <circle cx="31" cy="34" r="3.5" fill="var(--bg1)"/>
  <circle cx="49" cy="32" r="3.5" fill="var(--bg1)"/>
  <path d="M18 68h64" stroke="var(--accent)" stroke-width="2.5" stroke-linecap="round"/>`),
};
