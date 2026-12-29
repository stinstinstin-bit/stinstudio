// Theme-specific, original printed worlds and small studio Easter eggs.
import { Logo, Wordmark } from './Logo';
import { themeName, posterTitleInk, type ThemeDef } from './theme';
import { EditionArt } from './EditionArt';
import { EDITION_COPY } from './editionCopy';

interface EditionQuote { text: string; author?: string; source?: string }
const QUOTES: Record<string, [string, EditionQuote]> = {
  dark: [EDITION_COPY.dark.title, {text:EDITION_COPY.dark.detail}],
  light: [EDITION_COPY.light.title, {text:EDITION_COPY.light.detail}],
  candy: [EDITION_COPY.candy.title, { text: EDITION_COPY.candy.detail }],
  burnt: [EDITION_COPY.burnt.title, { text: 'you had better make some noise.', author: 'Malcolm X', source: 'The Autobiography of Malcolm X (1965), p. 17' }],
  press: [EDITION_COPY.press.title, { text: 'I choose to reflect the times', author: 'Nina Simone', source: 'https://www.ninasimone.com/1960-1969/' }],
  afterdark: [EDITION_COPY.afterdark.title, { text: 'I just put in the work.', author: 'LeBron James', source: 'https://www.nba.com/lakers/news/191126-lebron-incomparable-17th-season' }],
  lime: [EDITION_COPY.lime.title, { text: 'Float like a butterfly, sting like a bee.', author: 'Muhammad Ali', source: 'https://npg.si.edu/blog/portrait-muhammad-ali-henry-casselli' }],
  cobalt: [EDITION_COPY.cobalt.title, { text: 'the place in which I’ll fit will not exist until I make it.', author: 'James Baldwin', source: '1957 letter to Sol Stein, Native Sons (2004), pp. 96–97' }],
  cherry: [EDITION_COPY.cherry.title, { text: EDITION_COPY.cherry.detail }],
  gold: [EDITION_COPY.gold.title, { text: 'So I made music my mother', author: 'Quincy Jones', source: 'https://amhistory.si.edu/jazz/Jones-Quincy/Jones_Quincy_Transcript.pdf#page=2' }],
};
const quotes = (id: ThemeDef['id']) => QUOTES[id] ?? QUOTES.candy;

export function EditionImprint(p: { th: ThemeDef }) {
  return <div class="brmark edition-imprint" data-edition={p.th.id}>
    <div class="edition-paper">
      <div class="edition-brand"><Logo size={25} /><Wordmark /></div>
      <div class="edition-copy">
        <span class="edition-name">{themeName(p.th)}</span>
        <button type="button" class="edition-quote" title={quotes(p.th.id)[1].source ?? quotes(p.th.id)[1].text} aria-label={quotes(p.th.id)[1].author ? quotes(p.th.id)[1].text + ' — ' + quotes(p.th.id)[1].author + '. ' + quotes(p.th.id)[1].source : quotes(p.th.id)[1].text}>
          <span class="quote-rest">{quotes(p.th.id)[0]}</span>
          <span class="quote-reveal" data-quote-author={quotes(p.th.id)[1].author ?? ''}>{quotes(p.th.id)[1].author ? '“' + quotes(p.th.id)[1].text + '”' : quotes(p.th.id)[1].text}{quotes(p.th.id)[1].author && <small>— {quotes(p.th.id)[1].author}</small>}</span>
        </button>
      </div>
      <EditionArt id={p.th.id} class="edition-art" compact />
    </div>
  </div>;
}

export function EditionBackdrop(p: { th: ThemeDef }) {
  return <div class="edition-backdrop" data-backdrop={p.th.id} aria-hidden="true" style={{'--poster-title-ink':posterTitleInk(p.th),'--poster-title-paper':p.th.t.bg3}}>
    <div class="edition-poster">
      <EditionArt id={p.th.id} class="edition-poster-art"/>
      <span class="edition-poster-name">{themeName(p.th)}</span>
    </div>
  </div>;
}
