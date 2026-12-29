// Original music-making cutouts; four art editions share the existing print tokens and wordmark.
// No photos, downloads, run-time drawing, or project data. The art is decorative, not a control.
import { Switch, Match } from 'solid-js';
import { Logo, Wordmark } from './Logo';
import { themeName, type ThemeDef } from './theme';

export function EditionImprint(p: { th: ThemeDef }) {
  return <div class="brmark edition-imprint" data-edition={p.th.id} aria-hidden="true">
    <div class="edition-paper">
      <div class="edition-brand"><Logo size={25} /><Wordmark /></div>
      <div class="edition-copy">
        <span class="edition-name">{themeName(p.th)}</span>
        <span class="edition-tag">for the culture.</span>
      </div>
      <svg class="edition-art" viewBox="0 0 88 74">
        <Switch>
          <Match when={p.th.id === 'candy'}>
            {/* Two-ink record sleeve and vinyl, offset like a physical record-shop flyer. */}
            <path class="edition-sheet" d="M6 9 68 2 76 62 10 70Z"/>
            <path class="edition-fill" d="M2 16 51 5 65 57 13 70Z"/>
            <circle class="edition-ink" cx="56" cy="36" r="30"/>
            <circle class="edition-groove" cx="56" cy="36" r="24"/>
            <circle class="edition-groove" cx="56" cy="36" r="19"/>
            <circle class="edition-fill" cx="56" cy="36" r="11"/>
            <circle class="edition-ink" cx="56" cy="36" r="2"/>
            <path class="edition-paper-ink" d="M40 17 43 13 58 10 60 13 49 15Z"/>
          </Match>
          <Match when={p.th.id === 'burnt'}>
            {/* Live microphone, cable and torn warm-paper ticket. */}
            <path class="edition-fill" d="M3 5 68 2 85 63 9 72Z"/>
            <path class="edition-paper-ink" d="M21 8 68 11 76 54 17 58Z"/>
            <g transform="rotate(27 47 35)">
              <path class="edition-ink" d="M34 9Q34 0 46 0T58 9V25Q57 33 46 33T34 25Z"/>
              <path class="edition-groove" d="M36 10H56M36 14H56M36 18H56M36 22H56"/>
              <path class="edition-ink" d="M40 35H52L50 64 43 66Z"/>
              <path class="edition-line" d="M46 64Q62 76 77 70"/>
            </g>
          </Match>
          <Match when={p.th.id === 'press'}>
            {/* Newspaper ad proof: sampler pads and registration marks. */}
            <path class="edition-sheet" d="M2 3H84V71H2Z"/>
            <path class="edition-groove" d="M4 7H84M4 67H84"/>
            <path class="edition-ink" d="M12 13 76 11 78 60 11 62Z"/>
            <path class="edition-paper-ink" d="M19 20H43V26H19Z"/>
            <g class="edition-paper-ink">
              <path d="M19 32H30V41H19ZM33 32H44V41H33ZM47 32H58V41H47ZM61 32H72V41H61ZM19 44H30V53H19ZM33 44H44V53H33ZM47 44H58V53H47Z"/>
            </g>
            <path class="edition-fill" d="M61 44H72V53H61Z"/>
            <circle class="edition-fill" cx="65" cy="23" r="4"/>
            <path class="edition-line" d="M3 0V10M0 5H8M83 63V74M78 68H88"/>
          </Match>
          <Match when={p.th.id === 'afterdark'}>
            {/* Two overlapping gig-flyer inks, a DJ's headphones in silhouette. */}
            <path class="edition-sheet" d="M7 15 73 4 87 61 18 73Z"/>
            <path class="edition-fill" d="M1 8 61 0 74 66 8 72Z"/>
            <path class="edition-ink" d="M13 42Q9 8 43 5 77 5 76 41L66 41Q67 16 43 15 21 16 23 43Z"/>
            <path class="edition-ink" d="M14 36 25 33 32 59 20 65Q11 62 8 48ZM75 35 64 32 57 59 69 65Q78 61 81 48Z"/>
            <path class="edition-groove" d="M25 42 29 55M62 41 58 55"/>
            <path class="edition-paper-ink" d="M41 28 45 36 54 38 46 41 43 50 40 41 32 38 40 35Z"/>
          </Match>
        </Switch>
      </svg>
    </div>
  </div>;
}
