// Theme-specific, original printed worlds and small studio Easter eggs.
import { Logo, Wordmark, BrandLockup } from './Logo';
import { themeName, setTheme, LOOK_ORDER, type ThemeDef } from './theme';
import { For, Show } from 'solid-js';
import { t } from '../lib/i18n';
import { EditionArt } from './EditionArt';

import { citation, quoteText, type EditionNoteSelection } from './editionNotes';

export function EditionImprint(p: { th: ThemeDef; notes: EditionNoteSelection }) {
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
        <button type="button" class="edition-quote" title={citation(p.notes.hover) + (p.notes.hover !== p.notes.printed ? '\n'+citation(p.notes.printed) : '')} aria-label={citation(p.notes.hover) + (p.notes.hover !== p.notes.printed ? '. Liner note: '+citation(p.notes.printed) : '')}>
          <span class="quote-rest">liner notes</span>
          <span class="quote-reveal" data-quote-author={p.notes.hover.author}>{quoteText(p.notes.hover)}<small><Show when={p.notes.hover.original} fallback={<>— {p.notes.hover.author}</>}><BrandLockup size={13} class="studio-signature"/></Show></small></span>
        </button>
      </div>
      <EditionArt id={p.th.id} class="edition-art" compact />
    </div>
  </div>;
}

export function EditionBackdrop(p: { th: ThemeDef; notes: EditionNoteSelection }) {
  return <div class="edition-backdrop" data-backdrop={p.th.id} aria-hidden="true">
    <div class="edition-poster">
      <EditionArt id={p.th.id} class="edition-poster-art"/>
      <div class="edition-poster-caption">
        <div class="edition-liner-note" data-note-index={p.notes.index} data-note-original={p.notes.printed.original ? "true" : "false"} data-note-source={p.notes.printed.source} data-note-work={p.notes.printed.work}>
          <span>{quoteText(p.notes.printed)}</span><cite class={p.notes.printed.original ? 'original-signature' : undefined}><Show when={p.notes.printed.original} fallback={p.notes.printed.author}><BrandLockup size={16} class="studio-signature"/></Show></cite>
        </div>
      </div>
    </div>
  </div>;
}
