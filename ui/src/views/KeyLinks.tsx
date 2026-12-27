import { For, Show } from 'solid-js';
import { comboText } from '../lib/keyCombo';
import { t } from '../lib/i18n';
import { KEY_MODES, keyLinks, nameOfLink, resetKeys, setMode, unlinkKey } from '../state/keyLinks';
import { setU } from '../state/ui';
import { setPaletteOpen } from './Palette';

/** The links of the computer's own keys: what each does, how a knob answers, remove, add. */
export function KeyLinks() {
  const add = () => { setU('midiMaps', false); setPaletteOpen(true); };
  return (
    <section class="mt-section" data-key-links>
      <b class="ctl-title">{t('d.key.title')}</b>
      <Show when={keyLinks().length} fallback={<div class="mt-hint ctl-text">{t('d.key.none')}</div>}>
        <For each={keyLinks()}>{l => (
          <div class="mm-row mt-row">
            <kbd>{comboText(l.combo)}</kbd>
            <span class="mt-binding ell">{nameOfLink(l)}</span>
            <Show when={'target' in l ? l : null}>{k => (
              <span class="keymodes" role="radiogroup" aria-label={t('d.key.how')}>
                <For each={KEY_MODES}>{m => <button class={['smallbtn', { on: k().mode === m }]} role="radio" aria-checked={k().mode === m ? 'true' : 'false'} title={t(`d.key.modeTip.${m}`)} onClick={() => setMode(l.combo, m)}>{t(`d.key.mode.${m}`)}</button>}</For>
              </span>
            )}</Show>
            <button class="smallbtn" title={t('d.key.removeTip')} onClick={() => unlinkKey(l)}>{t('d.key.remove')}</button>
          </div>
        )}</For>
      </Show>
      <div class="mm-row mt-row">
        <button class="smallbtn" title={t('d.key.addTip')} onClick={add}>{t('d.key.add')}</button>
        <Show when={keyLinks().length > 1}><button class="smallbtn" title={t('d.key.resetTip')} onClick={resetKeys}>{t('d.key.reset')}</button></Show>
      </div>
    </section>
  );
}
