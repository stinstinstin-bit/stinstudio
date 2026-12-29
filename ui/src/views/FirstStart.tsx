// The first start offers ten studio editions or the system appearance. Selection is remembered on this computer.
// Room audio is opt-in and scoped to this dialog; opening an existing song bypasses the chooser.
import { createMemo, For, Show } from 'solid-js';
import { createSignal, watch, onCleanup } from '../lib/reactive';
import { prefs } from '../state/prefs';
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
import { createOpeningAudio } from '../ui/openingFoley';
import { OpeningStarlight } from '../ui/OpeningStarlight';
import { EditionReveal } from '../ui/EditionReveal';
import { Logo, Wordmark } from '../ui/Logo';
import { modal } from '../ui/modal';
import { ThemeCard } from '../ui/ThemeCard';
import { setTheme, themeChosen, LOOK_ORDER, themeName, type ThemeMode } from '../ui/theme';

const LOOK_PHOTOS: Partial<Record<ThemeMode, string>> = { light, dark, burnt, candy, press, afterdark, lime, cobalt, cherry, gold };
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
  const sound=createOpeningAudio();
  const [soundOn,setSoundOn]=createSignal(false);
  const [soundPending,setSoundPending]=createSignal(false);
  let soundRequest=0;
  const shutSound=()=>{soundRequest++; sound.close();setSoundOn(false);setSoundPending(false);};
  watch(asking, value=>{
    if(!value){shutSound();return;}
    const visibility=()=>{if(document.hidden)shutSound();};
    document.addEventListener('visibilitychange',visibility);
    onCleanup(()=>document.removeEventListener('visibilitychange',visibility));
  });
  onCleanup(shutSound);
  const toggleSound=async()=>{
    if(soundOn()||soundPending()){shutSound();return;}
    setSoundPending(true);
    const token=++soundRequest;
    const ok=await sound.enable();
    if(token===soundRequest&&asking()){setSoundPending(false);setSoundOn(ok);if(ok)sound.play(previewId() as Exclude<ThemeMode,'system'>);}
  };
  const pick = (id: ThemeMode) => { shutSound();setTheme(id); const done = asking(); setAsking(null); done?.(); };
  return (
    <Show when={asking()}>
      <div class="firststart" data-opening-motion={prefs().liveSky?"on":"off"} ref={el => modal(el)} tabindex={-1} role="dialog" aria-modal="true" aria-label={t('d.first.title')}>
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
              <Show when={featured()} keyed>{th => <div class="first-print-change" data-print-edition={th.id}>
                <img src={LOOK_PHOTOS[th.id]} alt="" width="1280" height="805" />
                <i class="first-print-fold first-print-fold-left"/><i class="first-print-fold first-print-fold-right"/>
              </div>}</Show>
            </div>
            <figcaption><b>{themeName(featured())}</b></figcaption>
          </figure>
          <div class="first-choices">
            <div class="first-edition-stage"><Show when={featured()} keyed>{th=><EditionReveal th={th} active={hoverId()===th.id}/>}</Show></div>
            <div class="firstpick" role="radiogroup" aria-label={t('d.first.title')}>
              <For each={LOOK_ORDER}>{(th,i) => <ThemeCard th={th} on={false} previewActive={featured().id === th.id} photo={LOOK_PHOTOS[th.id]} catalog={i()+1} preview={() => {if(hoverId()!==th.id){preview(th.id);setHoverId(th.id);if(soundOn())sound.play(th.id);}}} previewEnd={() => {if(hoverId()===th.id)setHoverId(null);}} pick={() => pick(th.id)} />}</For>
            </div>
          </div>
        </div>
        <button class="firstsys" role="radio" aria-checked="false" title={t('u.theme')} onClick={() => pick('system')} data-first-system><b>{t('d.set.theme.sys')}</b><small>{t('d.set.theme.sys.tip')}</small></button>
        <div class="first-footer">
          <p>{t('d.first.later')}</p>
          <button type="button" class="first-room-sound" aria-label={t('d.first.sound')} aria-pressed={soundOn()?"true":"false"} aria-busy={soundPending()?"true":"false"} onClick={()=>void toggleSound()}>
            <svg viewBox="0 0 24 24" width="18" height="18" fill="none" aria-hidden="true"><path d="M3 9h4l5-4v14l-5-4H3z" fill="currentColor"/><Show when={soundOn()} fallback={<path d="m15 9 6 6m0-6-6 6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>}><path d="M15 8q5 4 0 8m3-10q7 6 0 12" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></Show></svg>
            {t(soundOn()?'d.first.sound.on':'d.first.sound.off')}
          </button>
        </div>
      </div>
    </Show>
  );
}
