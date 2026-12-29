// Theme-specific, original printed worlds and small studio Easter eggs.
import { Logo, Wordmark, BrandLockup } from './Logo';
import { themeName, setTheme, LOOK_ORDER, type ThemeDef } from './theme';
import { For, Show } from 'solid-js';
import { t } from '../lib/i18n';
import { EditionArt } from './EditionArt';

// Original editorial homage, not an endorsement. Short prose excerpts from
// identified pre-1931 publications; no contemporary movie lines, song lyrics,
// recordings, artist likenesses, brand marks, or modern translations.
interface EditionQuote { text: string; author: string; source: string; work: string; original?: boolean }
const studioNote = (text:string):EditionQuote => ({text,author:'StinStudio',source:'original studio writing',work:'Original liner note',original:true});
// Only recognizable historical figures with exact archival sources. No forced
// name-dropping: the remaining lines are original edition-specific studio copy.
const QUOTES: Record<ThemeDef['id'],EditionQuote> = {
  dark: {text:'its chief charm is not in melody, but in rhythms.',author:'James Weldon Johnson',work:'The Book of American Negro Poetry, introduction (1922)',source:'https://www.gutenberg.org/cache/epub/11986/pg11986-images.html'},
  light: {text:'the artist can fashion a beautiful thing',author:'Oscar Wilde',work:'The Soul of Man (1891)',source:'https://www.gutenberg.org/files/1017/1017-h/1017-h.htm'},
  burnt: {text:'If there is no struggle, there is no progress.',author:'Frederick Douglass',work:'West India Emancipation speech (1857)',source:'https://www.nps.gov/frdo/learn/historyculture/thoughts-for-all-time.htm'},
  candy: studioNote('Sweet on the ears. Mean on the speakers.'),
  press: {text:'The people must know before they can act',author:'Ida B. Wells',work:'Southern Horrors (1892)',source:'https://www.gutenberg.org/files/14975/14975-h/14975-h.htm'},
  afterdark: studioNote('Last train home. One more take.'),
  lime: {text:'Crear es la palabra de pase de esta generación.',author:'José Martí',work:'Nuestra América (1891), original Spanish; Granos de oro (1917)',source:'https://www.gutenberg.org/cache/epub/43861/pg43861-images.html'},
  cobalt: studioNote('Patch it wrong. Find a new sound.'),
  cherry: studioNote('The hook gets you in. The groove keeps you there.'),
  gold: {text:'I have begun everything with the idea that I could succeed',author:'Booker T. Washington',work:'Up from Slavery (1901)',source:'https://www.gutenberg.org/files/2376/2376-h/2376-h.htm'},
};
// Hover reveals a distinct original studio note; historic excerpts stay visible on the poster.
const HOVER_NOTES: Partial<Record<ThemeDef['id'],EditionQuote>> = {
  dark: studioNote('Find the break. Let the room do the rest.'),
  light: studioNote('No cover art. Just the record.'),
  burnt: QUOTES.burnt,
  candy: studioNote('Unwrap the sample. Keep the good part.'),
  press: QUOTES.press,
  afterdark: studioNote('When the city goes quiet, the studio gets loud.'),
  lime: studioNote('Turn the cutoff till the room bends.'),
  cobalt: studioNote('The wiring is only the beginning.'),
  cherry: studioNote('Let the groove carry the record.'),
  gold: QUOTES.gold,
};
const quotes = (id:ThemeDef['id']) => HOVER_NOTES[id] ?? QUOTES[id];
const printed = (id:ThemeDef['id']) => QUOTES[id];
const citation = (q:EditionQuote) => q.original ? `${q.text} — StinStudio liner note` : `${q.text} — ${q.author}. ${q.work}. ${q.source}`;
const quoteText = (q:EditionQuote) => q.original ? q.text : '“'+q.text+'”';

export function EditionImprint(p: { th: ThemeDef }) {
  return <div class="brmark edition-imprint" data-edition={p.th.id}>
    <div class="edition-paper">
      <div class="edition-brand"><Logo size={25} /><Wordmark /></div>
      <div class="edition-copy">
        <div class="edition-switch">
          <span class="edition-name" aria-hidden="true">{themeName(p.th)}<span class="edition-chevron" aria-hidden="true"/></span>
          <select class="edition-select" aria-label={t('d.first.title')} title={t('d.first.title')} value={p.th.id} onChange={e => setTheme(e.currentTarget.value as ThemeDef['id'])}>
            <optgroup label={t('d.first.dark')}><For each={LOOK_ORDER.filter(th=>!th.light)}>{th=><option value={th.id}>{themeName(th)}</option>}</For></optgroup>
            <optgroup label={t('d.first.light')}><For each={LOOK_ORDER.filter(th=>th.light)}>{th=><option value={th.id}>{themeName(th)}</option>}</For></optgroup>
          </select>
        </div>
        <button type="button" class="edition-quote" title={citation(quotes(p.th.id)) + (quotes(p.th.id) !== printed(p.th.id) ? '\n'+citation(printed(p.th.id)) : '')} aria-label={citation(quotes(p.th.id)) + (quotes(p.th.id) !== printed(p.th.id) ? '. Liner note: '+citation(printed(p.th.id)) : '')}>
          <span class="quote-rest">liner notes</span>
          <span class="quote-reveal" data-quote-author={quotes(p.th.id).author}>{quoteText(quotes(p.th.id))}<small><Show when={quotes(p.th.id).original} fallback={<>— {quotes(p.th.id).author}</>}><BrandLockup size={13} class="studio-signature"/></Show></small></span>
        </button>
      </div>
      <EditionArt id={p.th.id} class="edition-art" compact />
    </div>
  </div>;
}

export function EditionBackdrop(p: { th: ThemeDef }) {
  return <div class="edition-backdrop" data-backdrop={p.th.id} aria-hidden="true">
    <div class="edition-poster">
      <EditionArt id={p.th.id} class="edition-poster-art"/>
      <div class="edition-poster-caption">
        <div class="edition-liner-note" data-note-source={printed(p.th.id).source} data-note-work={printed(p.th.id).work}>
          <span>{quoteText(printed(p.th.id))}</span><cite class={printed(p.th.id).original ? 'original-signature' : undefined}><Show when={printed(p.th.id).original} fallback={printed(p.th.id).author}><BrandLockup size={16} class="studio-signature"/></Show></cite>
        </div>
      </div>
    </div>
  </div>;
}
