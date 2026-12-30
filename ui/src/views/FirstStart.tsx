// The first start offers ten studio editions grouped by actual workspace brightness. Selection is remembered on this computer.
// Room audio follows the saved preference and is scoped to this dialog; opening a song bypasses it.
import { createMemo, For, Show } from 'solid-js';
import { createSignal, watch, onCleanup } from '../lib/reactive';
import { prefs, setPref } from '../state/prefs';
import { S } from '../state/store';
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
import { setTheme, themeChosen, LOOK_ORDER, editionCursors, themeName, posterTitleInk, cherryCoverStock, type ThemeMode } from '../ui/theme';

const LOOK_PHOTOS: Partial<Record<ThemeMode, string>> = { light, dark, burnt, candy, press, afterdark, lime, cobalt, cherry, gold };
const [asking, setAsking] = createSignal<(() => void) | null>(null);

/** Ask for an edition if this computer has not picked yet; resolves when it has. */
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
  const soundOn=()=>prefs().roomSound;
  const [soundPending,setSoundPending]=createSignal(false);
  let soundRequest=0, soundReady=false, pending=false;
  const allowed=()=>!!asking()&&soundOn()&&!document.hidden&&!S.transport.playing&&!S.path;
  // Closing, backgrounding or entering a project only silences this session, not the preference.
  const shutSound=()=>{soundRequest++; sound.close();soundReady=false;pending=false;setSoundPending(false);};
  const startSound=async(gesture=false)=>{
    if(!allowed()||soundReady||(pending&&!gesture))return;
    pending=true;setSoundPending(true);
    const token=++soundRequest;
    const ok=await sound.enable(gesture);
    if(token!==soundRequest||!allowed())return;
    pending=false;setSoundPending(false);soundReady=ok;
    if(ok)sound.play(featured().id);
  };
  watch(asking,value=>{
    if(!value){shutSound();return;}
    const visibility=()=>{if(document.hidden)shutSound();else void startSound();};
    // Autoplay restrictions are not a preference change. A genuine activation anywhere in
    // the chooser can unlock sound, without a dedicated "enable" click. Hover is not activation.
    const activate=(event:Event)=>{
      if(!event.isTrusted||!allowed()||soundReady)return;
      if(event.target instanceof Element&&event.target.closest('.first-room-sound'))return;
      if(event instanceof KeyboardEvent&&(event.repeat||event.metaKey||event.ctrlKey||event.altKey||['Shift','Control','Alt','Meta','Escape'].includes(event.key)))return;
      if(event instanceof PointerEvent&&event.type==='pointerdown'&&event.pointerType!=='mouse')return;
      void startSound(true);
    };
    document.addEventListener('visibilitychange',visibility);
    document.addEventListener('pointerdown',activate,true);
    document.addEventListener('pointerup',activate,true);
    document.addEventListener('keydown',activate,true);
    onCleanup(()=>{
      document.removeEventListener('visibilitychange',visibility);
      document.removeEventListener('pointerdown',activate,true);
      document.removeEventListener('pointerup',activate,true);
      document.removeEventListener('keydown',activate,true);
    });
    void startSound();
  });
  watch([soundOn,()=>S.transport.playing,()=>S.path],([on,playing,path],prev)=>{
    if(prev&&on===prev[0]&&playing===prev[1]&&path===prev[2])return;
    if(!allowed())shutSound();else void startSound();
  });
  onCleanup(shutSound);
  const toggleSound=()=>{
    if(soundOn()){shutSound();setPref('roomSound',false);return;}
    setPref('roomSound',true);void startSound(true);
  };
  const pick = (id: ThemeMode) => { shutSound();setTheme(id); const done = asking(); setAsking(null); done?.(); };
  return (
    <Show when={asking()}>
      <div class="firststart record-shop-opening" style={{'--edition-cursor':editionCursors(featured()).normal,'--edition-pointer':editionCursors(featured()).pointer}} data-opening-motion={prefs().liveSky?"on":"off"} ref={el => modal(el)} tabindex={-1} role="dialog" aria-modal="true" aria-label={t('d.first.title')}>
        <OpeningStarlight />
        <header class="first-sleeve">
          <div class="first-lockup"><Logo size={60}/><Wordmark /></div>

        </header>
        <div class="first-gallery">
          <figure class="first-feature record-cover" data-preview-id={featured().id} data-cover-active={hoverId()===featured().id?'true':'false'} style={{
            '--feature-accent':featureInk(), '--feature-paper':featured().t.bg1, '--feature-ink':featured().t.fg,
            '--cover-stock':featured().css['--paper']??featured().t.bg1, '--cover-printed-ink':featured().cut?.ink??featured().t.fg,
            '--cover-second':featured().css['--second']??featured().t.blue, '--cover-accessible':posterTitleInk(featured()), '--cover-cherry-stock':cherryCoverStock
          }} aria-hidden="true">
            <div class="record-cover-number"><span>{String(LOOK_ORDER.indexOf(featured())+1).padStart(2,'0')}</span><small>/ {LOOK_ORDER.length.toString().padStart(2,'0')}</small></div>
            <Show when={featured()} keyed>{th=><div class="cover-material-layer" data-material-edition={th.id} aria-hidden="true"><i class="cover-detail-a"/><i class="cover-detail-b"/></div>}</Show>
            <div class="record-cover-art"><Show when={featured()} keyed>{th=><EditionReveal th={th} active={hoverId()===th.id} cover/>}</Show></div>
            <figcaption class="record-cover-title">
              <b><For each={themeName(featured()).toLocaleLowerCase().split(' ')}>{(word,i)=><span class={i()===0?'title-first':'title-last'}><For each={Array.from(word)}>{(letter,j)=><span class={`ink-glyph ink-glyph-${j()%5}`}>{letter}</span>}</For></span>}</For></b>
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
              <For each={[false,true]}>{isLight=><section class="edition-rail" data-appearance={isLight?'light':'dark'} aria-label={t(isLight?'d.first.light':'d.first.dark')}>
                <h2 class="edition-rail-title">{t(isLight?'d.first.light':'d.first.dark')}</h2>
                <For each={LOOK_ORDER.filter(th=>th.light===isLight)}>{th => <ThemeCard th={th} on={false} previewActive={featured().id === th.id} photo={EDITION_COVER_IMAGE[th.id]} catalog={LOOK_ORDER.indexOf(th)+1} preview={() => {if(hoverId()!==th.id){preview(th.id);setHoverId(th.id);if(soundReady&&allowed())void sound.play(th.id);}}} previewEnd={() => {if(hoverId()===th.id){setHoverId(null);sound.cancelPending();}}} pick={() => pick(th.id)} />}</For>
              </section>}</For>
            </div>
          </div>
        </div>
        <div class="first-footer">
          <p>{t('d.first.later')}</p>
          <button type="button" class="first-room-sound" title={RECORD_SHOP_CREDIT} aria-label={t('d.first.sound')} aria-pressed={soundOn()?"true":"false"} aria-busy={soundPending()?"true":"false"} onClick={toggleSound}>
            <svg viewBox="0 0 24 24" width="18" height="18" fill="none" aria-hidden="true"><path d="M3 9h4l5-4v14l-5-4H3z" fill="currentColor"/><Show when={soundOn()} fallback={<path d="m15 9 6 6m0-6-6 6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>}><path d="M15 8q5 4 0 8m3-10q7 6 0 12" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></Show></svg>
            {t(soundOn()?'d.first.sound.on':'d.first.sound.off')}
          </button>
        </div>
      </div>
    </Show>
  );
}
