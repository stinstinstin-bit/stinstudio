// The first start asks one thing: Dark, Light or like the computer. One click, remembered on this computer (Settings → Look
// changes it). A song opened by double-click never waits for it: main.tsx offers it only when none was.
import { For, Show } from 'solid-js';
import { createSignal } from '../lib/reactive';
import { t } from '../lib/i18n';
import light from '../assets/look/light.jpg';
import dark from '../assets/look/dark.jpg';
import burnt from '../assets/look/burnt.jpg';
import candy from '../assets/look/candy.jpg';
import press from '../assets/look/press.jpg';
import afterdark from '../assets/look/afterdark.jpg';
import lime from '../assets/look/lime.jpg';
import cobalt from '../assets/look/cobalt.jpg';
import cherry from '../assets/look/cherry.jpg';
import gold from '../assets/look/gold.jpg';
import { Sky } from '../ui/Sky';
import { Logo, Wordmark } from '../ui/Logo';
import { modal } from '../ui/modal';
import { ThemeCard } from '../ui/ThemeCard';
import { setTheme, themeChosen, LOOK_ORDER, type ThemeMode } from '../ui/theme';

const LOOK_PHOTOS: Partial<Record<ThemeMode, string>> = { light, dark, burnt, candy, press, afterdark, lime, cobalt, cherry, gold };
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
        <Sky mode="stage" />
        <div class="first-meteors" aria-hidden="true"><i/><i/><i/><i/><i/></div>
        <header class="first-sleeve">
          <div class="first-lockup"><Logo size={60}/><Wordmark /></div>
          <div class="first-headline"><h1>{t('d.first.title')}</h1><span>vol. 01 / studio editions</span></div>
        </header>
        <div class="firstpick" role="radiogroup" aria-label={t('d.first.title')}>
          <For each={LOOK_ORDER}>{(th, i) => <ThemeCard th={th} on={th.id === 'dark'} photo={LOOK_PHOTOS[th.id]} catalog={i()+1} pick={() => pick(th.id)} />}</For>
        </div>
        <button class="firstsys" role="radio" aria-checked="false" title={t('u.theme')} onClick={() => pick('system')} data-first-system><b>{t('d.set.theme.sys')}</b><small>{t('d.set.theme.sys.tip')}</small></button>
        <p>{t('d.first.later')}</p>
      </div>
    </Show>
  );
}
