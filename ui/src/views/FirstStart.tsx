// The first start asks one thing: Light or Dark. One click, remembered on this computer (Settings → Look
// changes it). A song opened by double-click never waits for it: main.tsx offers it only when none was.
import { For, Show } from 'solid-js';
import { createSignal } from '../lib/reactive';
import { t } from '../lib/i18n';
import light from '../assets/look/light.jpg';
import dark from '../assets/look/dark.jpg';
import { Logo } from '../ui/Logo';
import { modal } from '../ui/modal';
import { ThemeCard } from '../ui/ThemeCard';
import { setTheme, themeChosen, THEMES, type ThemeMode } from '../ui/theme';

const [asking, setAsking] = createSignal<(() => void) | null>(null);

/** Ask for Light or Dark if this computer has not picked yet; resolves when it has. */
export function askTheme(): Promise<void> {
  if (themeChosen()) return Promise.resolve();
  return new Promise(done => setAsking(() => done));
}

export function FirstStart() {
  const pick = (id: ThemeMode) => { setTheme(id); const done = asking(); setAsking(null); done?.(); };
  return (
    <Show when={asking()}>
      <div class="firststart" ref={el => modal(el)} tabindex={-1} role="dialog" aria-modal="true" aria-label={t('d.first.title')}>
        <Logo size={80} />
        <div class="firstpick" role="radiogroup" aria-label={t('d.first.title')}>
          <For each={THEMES}>{th => <ThemeCard th={th} on={th.light} photo={th.light ? light : dark} pick={() => pick(th.id)} />}</For>
        </div>
        <p>{t('d.first.later')}</p>
      </div>
    </Show>
  );
}
