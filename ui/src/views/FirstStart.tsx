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
import { createRecordStoreAudio, RECORD_SHOP_CREDIT } from '../ui/recordStoreAudio';
import { OpeningStarlight } from '../ui/OpeningStarlight';
import { EditionReveal, EDITION_COVER_IMAGE } from '../ui/EditionReveal';
import { EDITION_COLORS } from '../ui/editionCopy';
import '../record-shop-opening.css';
import { Logo, Wordmark } from '../ui/Logo';
import { modal } from '../ui/modal';
import { ThemeCard } from '../ui/ThemeCard';
import { setTheme, themeChosen, LOOK_ORDER, themeName, posterTitleInk, cherryCoverStock, type ThemeMode } from '../ui/theme';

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
  const sound=createRecordStoreAudio();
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
    if(token===soundRequest&&asking()){setSoundPending(false);setSoundOn(ok);}
  };
  const pick = (id: ThemeMode) => { shutSound();setTheme(id); const done = asking(); setAsking(null); done?.(); };
  return (
    <Show when={asking()}>
      <div class="firststart record-shop-opening" data-opening-motion={prefs().liveSky?"on":"off"} ref={el => modal(el)} tabindex={-1} role="dialog" aria-modal="true" aria-label={t('d.first.title')}>
        <OpeningStarlight />
        <header class="first-sleeve">
          <div class="first-lockup"><Logo size={60}/><Wordmark /></div>

        </header>
        <div class="first-gallery">
          <figure class="first-feature record-cover" data-preview-id={featured().id} style={{
            '--feature-accent':featureInk(), '--feature-paper':featured().t.bg1, '--feature-ink':featured().t.fg,
            '--cover-stock':featured().css['--paper']??featured().t.bg1, '--cover-printed-ink':featured().cut?.ink??featured().t.fg,
            '--cover-second':featured().css['--second']??featured().t.blue, '--cover-accessible':posterTitleInk(featured()), '--cover-cherry-stock':cherryCoverStock
          }} aria-hidden="true">
            <div class="record-cover-number"><span>{String(LOOK_ORDER.indexOf(featured())+1).padStart(2,'0')}</span><small>/ {LOOK_ORDER.length.toString().padStart(2,'0')}</small></div>
            <div class="record-cover-art"><Show when={featured()} keyed>{th=><EditionReveal th={th} active={hoverId()===th.id} cover/>}</Show></div>
            <figcaption class="record-cover-title">
              <b><For each={themeName(featured()).toLocaleLowerCase().split(' ')}>{(word,i)=><span class={i()===0?'title-first':'title-last'}>{word}{' '}</span>}</For></b>
              <div class="record-cover-ink"><strong>{EDITION_COLORS[featured().id].title}</strong><small>{EDITION_COLORS[featured().id].detail}</small>
                <span class="record-cover-swatches"><i/><i/><i/></span>
              </div>
            </figcaption>
            <div class="record-preview-print">
              <span>studio preview</span>
              <div class="first-feature-image"><Show when={featured()} keyed>{th => <img src={LOOK_PHOTOS[th.id]} alt="" width="1280" height="800" />}</Show></div>
            </div>
          </figure>
          <div class="first-choices record-catalog">
            <div class="record-catalog-head"><h1>{t('d.first.title')}</h1></div>
            <div class="firstpick" role="radiogroup" aria-label={t('d.first.title')}>
              <For each={LOOK_ORDER}>{(th,i) => <ThemeCard th={th} on={false} previewActive={featured().id === th.id} photo={EDITION_COVER_IMAGE[th.id]} catalog={i()+1} preview={() => {if(hoverId()!==th.id){preview(th.id);setHoverId(th.id);if(soundOn())void sound.play(th.id);}}} previewEnd={() => {if(hoverId()===th.id)setHoverId(null);}} pick={() => pick(th.id)} />}</For>
            </div>
          </div>
        </div>
        <button class="firstsys" role="radio" aria-checked="false" title={t('u.theme')} onClick={() => pick('system')} data-first-system><b>{t('d.set.theme.sys')}</b><small>{t('d.set.theme.sys.tip')}</small></button>
        <div class="first-footer">
          <p>{t('d.first.later')}</p>
          <button type="button" class="first-room-sound" title={RECORD_SHOP_CREDIT} aria-label={t('d.first.sound')} aria-pressed={soundOn()?"true":"false"} aria-busy={soundPending()?"true":"false"} onClick={()=>void toggleSound()}>
            <svg viewBox="0 0 24 24" width="18" height="18" fill="none" aria-hidden="true"><path d="M3 9h4l5-4v14l-5-4H3z" fill="currentColor"/><Show when={soundOn()} fallback={<path d="m15 9 6 6m0-6-6 6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>}><path d="M15 8q5 4 0 8m3-10q7 6 0 12" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></Show></svg>
            {t(soundOn()?'d.first.sound.on':'d.first.sound.off')}
          </button>
        </div>
      </div>
    </Show>
  );
}
