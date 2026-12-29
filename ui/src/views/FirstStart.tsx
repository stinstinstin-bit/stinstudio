// The first start asks one thing: Dark, Light or like the computer. One click, remembered on this computer (Settings → Look
// changes it). A song opened by double-click never waits for it: main.tsx offers it only when none was.
import { createMemo, For, Show } from 'solid-js';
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
import { OpeningStarlight } from '../ui/OpeningStarlight';
import { EditionReveal } from '../ui/EditionReveal';
import { Logo, Wordmark } from '../ui/Logo';
import { modal } from '../ui/modal';
import { ThemeCard } from '../ui/ThemeCard';
import { setTheme, themeChosen, LOOK_ORDER, themeName, type ThemeMode } from '../ui/theme';

const LOOK_PHOTOS: Partial<Record<ThemeMode, string>> = { light, dark, burnt, candy, press, afterdark, lime, cobalt, cherry, gold };
const PRESSING_NOTES: Partial<Record<ThemeMode, string>> = {
  dark:'charcoal / signature pink', light:'white paper / signature pink',
  burnt:'burnished orange / scorched sleeve', candy:'candy pink / hand-cut artwork',
  press:'print ink / newspaper paper', afterdark:'midnight violet / mint',
  lime:'acid lime / deep black', cobalt:'cobalt ink / blueprint',
  cherry:'cherry red / oxblood', gold:'porcelain / gold record',
};
const [asking, setAsking] = createSignal<(() => void) | null>(null);

/** Ask for Light or Dark if this computer has not picked yet; resolves when it has. */
export function askTheme(): Promise<void> {
  if (themeChosen()) return Promise.resolve();
  return new Promise(done => setAsking(() => done));
}

export function FirstStart() {
  const [previewId, preview] = createSignal<ThemeMode>('candy');
  const [hoverId, setHoverId] = createSignal<ThemeMode|null>(null);
  const featured = createMemo(() => LOOK_ORDER.find(th => th.id === previewId()) ?? LOOK_ORDER[0]);
  const featureInk = () => featured().cut?.fill ?? featured().css['--logo-low'];
  const pick = (id: ThemeMode) => { setTheme(id); const done = asking(); setAsking(null); done?.(); };
  return (
    <Show when={asking()}>
      <div class="firststart" ref={el => modal(el)} tabindex={-1} role="dialog" aria-modal="true" aria-label={t('d.first.title')}>
        <OpeningStarlight />
        <header class="first-sleeve">
          <div class="first-lockup"><Logo size={60}/><Wordmark /></div>
          <div class="first-headline"><h1>{t('d.first.title')}</h1><span>vol. 01 / studio editions</span></div>
        </header>
        <div class="first-gallery">
          <figure class="first-feature" data-preview-id={featured().id} style={{
            '--feature-accent':featureInk(), '--feature-paper':featured().t.bg1, '--feature-ink':featured().t.fg
          }} aria-hidden="true">
            <div class="first-feature-top"><span>studio preview</span><span>{String(LOOK_ORDER.indexOf(featured())+1).padStart(2,'0')} / {LOOK_ORDER.length}</span></div>
            <div class="first-feature-image">
              <Show when={featured()} keyed>{th => <img src={LOOK_PHOTOS[th.id]} alt="" width="1280" height="805" />}</Show>
            </div>
            <figcaption><b>{themeName(featured())}</b><span>{PRESSING_NOTES[featured().id]}</span></figcaption>
          </figure>
          <div class="first-choices">
            <div class="first-edition-stage"><Show when={featured()} keyed>{th=><EditionReveal th={th} active={hoverId()===th.id}/>}</Show></div>
            <div class="firstpick" role="radiogroup" aria-label={t('d.first.title')}>
              <For each={LOOK_ORDER}>{(th,i) => <ThemeCard th={th} on={false} previewActive={featured().id === th.id} photo={LOOK_PHOTOS[th.id]} catalog={i()+1} preview={() => {preview(th.id);setHoverId(th.id);}} previewEnd={() => {if(hoverId()===th.id)setHoverId(null);}} pick={() => pick(th.id)} />}</For>
            </div>
          </div>
        </div>
        <button class="firstsys" role="radio" aria-checked="false" title={t('u.theme')} onClick={() => pick('system')} data-first-system><b>{t('d.set.theme.sys')}</b><small>{t('d.set.theme.sys.tip')}</small></button>
        <p>{t('d.first.later')}</p>
      </div>
    </Show>
  );
}
