import { createMemo, For, Show } from 'solid-js';
import { createSignal, batch } from '../lib/reactive';
import { lang } from '../lib/i18n';
import { filterTour, TOUR_CHAPTERS, TOUR_GROUPS, type TourChapter, type TourDestination } from '../lib/featureTour';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';
import './FeatureTour.css';

// Entry is explicit from Help or the guided start. State is session-local: no project operations,
// no persisted first-run requirement, no microphone, network, rendering or audio playback.
const [open, setOpen] = createSignal(false);
const [chapterId, setChapterId] = createSignal(TOUR_CHAPTERS[0].id);
const [reviewed, setReviewed] = createSignal<ReadonlySet<string>>(new Set());
export const openFeatureTour = () => setOpen(true);
export const closeFeatureTour = () => setOpen(false);
export function resetFeatureTour() {
  batch(() => { setChapterId(TOUR_CHAPTERS[0].id); setReviewed(new Set<string>()); });
}
const TITLES = { en: 'Feature walkthrough', pl: 'Przewodnik po funkcjach', de: 'Funktionsrundgang', ru: 'Обзор функций' };
export const featureTourLabel = () => TITLES[lang()];
const destinationNotice = 'Opening a view closes this walkthrough. Reopen from Help to pick up here.';

export function FeatureTourButton(props: { class?: string } = {}) {
  return <button type="button" class={props.class} data-feature-tour-open title={featureTourLabel()} onClick={openFeatureTour}>{featureTourLabel()}</button>;
}

interface TourProps {
  canLaunch: () => boolean;
  launch: (destination: TourDestination) => void;
}

function TourRoom(p: TourProps) {
  const [query, setQuery] = createSignal('');
  const results = createMemo(() => filterTour(query()));
  const chapter = createMemo(() => results().find(c => c.id === chapterId()) ?? results()[0]);
  const index = () => results().findIndex(c => c.id === chapter()?.id);
  let heading: HTMLHeadingElement | undefined;
  const select = (id: string, focus = false) => {
    setChapterId(id);
    if (focus) heading?.focus({ preventScroll: true });
  };
  const changeQuery = (value: string) => {
    const list = filterTour(value);
    const id = list.find(c => c.id === chapterId()) ?? list[0];
    batch(() => { setQuery(value); if (id) setChapterId(id.id); });
  };
  const review = (c: TourChapter) => {
    setReviewed(old => { const next = new Set(old); next.add(c.id); return next; });
    if (index() < results().length - 1) select(results()[index() + 1].id, true);
  };
  const replay = () => {
    batch(() => { setQuery(''); resetFeatureTour(); });
    heading?.focus({ preventScroll: true });
  };
  const launch = (c: TourChapter, destination = c.destination) => {
    if (!destination || !p.canLaunch()) return;
    // Remember the chapter even when it was reached from search. The feature's own real
    // controls remain the only way of modifying a song or beginning a recording.
    setChapterId(c.id);
    closeFeatureTour();
    p.launch(destination);
  };
  return <DialogBoundary name={featureTourLabel()} close={closeFeatureTour}>
    <div class="overlay feature-tour-overlay" onPointerDown={closeFeatureTour}>
      <div class="dialog feature-tour" aria-labelledby="ft-heading" ref={el => modal(el, { close: closeFeatureTour })} data-feature-tour
          onPointerDown={e => e.stopPropagation()}>
        <header class="ft-header">
          <div><small>stinstudio / field guide</small><h1 id="ft-heading">{featureTourLabel()}</h1></div>
          <button class="smallbtn" title="Close walkthrough (Esc)" aria-label="Close walkthrough" onClick={closeFeatureTour}>×</button>
        </header>
        <div class="ft-progress" lang="en">
          <span role="status" aria-live="polite">{reviewed().size} / {TOUR_CHAPTERS.length} chapters reviewed</span>
          <progress aria-label="Walkthrough chapters reviewed" value={reviewed().size} max={TOUR_CHAPTERS.length}/>
          <button class="smallbtn" title="Clear walkthrough review progress and start with the first chapter" onClick={replay}>Replay from start</button>
        </div>
        <Show when={lang() !== 'en'}><p class="ft-language" lang="en">Walkthrough text is currently available in English.</p></Show>
        <div class="ft-body" lang="en">
          <nav class="ft-index" aria-label="Walkthrough chapters">
            <label for="ft-search">Find any feature</label>
            <input id="ft-search" type="search" class="sel" title="Search tool names, topics and instructions across all walkthrough chapters" data-autofocus value={query()} placeholder="Try vocal, waveform, automation…" onInput={e => changeQuery(e.currentTarget.value)}/>
            <Show when={query()}>
              <button class="smallbtn" title="Clear the search and show every walkthrough chapter" onClick={() => changeQuery('')}>Clear search</button>
            </Show>
            <span class="ft-count" role="status" aria-live="polite">{results().length} chapters</span>
            <For each={TOUR_GROUPS}>{group => <Show when={results().some(c => c.group === group)}>
              <h3>{group}</h3>
              <For each={results().filter(c => c.group === group)}>{c =>
                <button class="ft-choice" title="Read the selected feature walkthrough chapter" data-tour-id={c.id} aria-current={chapter()?.id === c.id ? 'step' : undefined} onClick={() => select(c.id)}>
                  {c.title}<Show when={reviewed().has(c.id)}><small aria-label="Reviewed">Reviewed</small></Show>
                </button>
              }</For>
            </Show>}</For>
          </nav>
          <Show when={chapter()} fallback={<article class="ft-reading"><h2>No matching features</h2><p>Try a shorter term such as "mix", "MIDI" or "audio".</p></article>}>
            {c => <article class="ft-reading">
              <p class="ft-kicker">{c().group} / {TOUR_CHAPTERS.indexOf(c()) + 1}</p>
              <h2 ref={el => { heading = el; }} tabindex={-1}>{c().title}</h2>
              <section class="ft-where"><b>Where to find it</b><p>{c().where}</p></section>
              <h3>Try it yourself</h3>
              <ol class="ft-steps"><For each={c().steps}>{step => <li>{step}</li>}</For></ol>
              <details class="ft-details"><summary>Advanced controls</summary><ul><For each={c().advanced}>{step => <li>{step}</li>}</For></ul></details>
              <Show when={c().destination}>
                <div class="ft-practice">
                  <Show when={p.canLaunch()} fallback={<p>Open the full studio first to try this feature, then return here from Help.</p>}>
                    <div class="ft-destinations"><button class="smallbtn primary" title={c().destinationLabel + '; return to the walkthrough from Help'} data-tour-launch onClick={() => launch(c())}>{c().destinationLabel}</button>
                    <For each={c().moreDestinations ?? []}>{d => <button class="smallbtn" title={d.label + '; return to the walkthrough from Help'} data-tour-destination={d.destination} onClick={() => launch(c(), d.destination)}>{d.label}</button>}</For></div>
                    <p>{destinationNotice}</p>
                  </Show>
                </div>
              </Show>
              <div class="ft-controls">
                <button class="smallbtn" title="Return to the previous chapter" disabled={index() <= 0} onClick={() => select(results()[index() - 1].id, true)}>Previous</button>
                <button class="smallbtn" title="Move to the next chapter without marking this one reviewed" disabled={index() >= results().length - 1} onClick={() => select(results()[index() + 1].id, true)}>Skip / next</button>
                <button class="smallbtn primary" title="Mark this chapter as reviewed and continue; this is reading progress only" disabled={reviewed().has(c().id) && index() >= results().length - 1} onClick={() => review(c())}>{reviewed().has(c().id) ? 'Next reviewed' : 'Mark reviewed'}</button>
              </div>
            </article>}
          </Show>
        </div>
        <footer class="ft-footer" lang="en"><span>Optional · no automatic project changes · reopen anytime from Help</span><button class="smallbtn" title="Close the walkthrough; return from Help whenever you want" onClick={closeFeatureTour}>Back to studio</button></footer>
      </div>
    </div>
  </DialogBoundary>;
}

/** Mounted once alongside the existing keyboard Help dialog. */
export function FeatureTour(p: TourProps) {
  return <Show when={open()}><TourRoom {...p}/></Show>;
}
