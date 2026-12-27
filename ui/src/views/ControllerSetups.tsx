import { For, Show } from 'solid-js';
import { t } from '../lib/i18n';
import { forgetPlaces } from '../state/anyKeyboard';
import { midiStatus } from '../state/midi';
import { controllers, legendOf, refreshControllers, setController } from '../state/controllers';

/** The known controllers that are plugged in: one switch each and what its pads and knobs do. */
export function ControllerSetups() {
  refreshControllers();
  /** A keyboard with no setup of its own: its knobs take their places by themselves. */
  const plainKeyboard = () => { const d = midiStatus()?.connected; return d && !controllers().some(c => c.keyboard?.id === d.id || c.id === d.id) ? d : null; };
  return (
    <section class="mt-section" data-controllers>
      <b class="ctl-title">{t('d.ctl.title')}</b>
      <Show when={controllers().length} fallback={<div class="mt-hint ctl-text">{t('d.ctl.none')}</div>}>
        <For each={controllers()} keyed={c => c.id}>{c => (
          <div data-controller={c().id}>
            <div class="mm-row mt-row">
              <button class={['mm-switch', { on: c().on }]} role="switch" aria-checked={c().on ? 'true' : 'false'}
                aria-label={t('d.ctl.switch', { name: c().name })} title={t('d.ctl.switchTip')} onClick={() => void setController(c(), !c().on)}>
                <span class="mm-knob" />
              </button>
              <span class="mt-binding">{c().name}</span>
            </div>
            <div class="mt-hint ctl-text">{t(`d.ctl.use.${legendOf(c().model)}`)}</div>
            <Show when={c().on && c().error}>
              <div class="mt-error ctl-text" role="alert">{t('d.ctl.error', { error: c().error! })}</div>
            </Show>
          </div>
        )}</For>
        <div class="mt-hint ctl-text">{t('d.ctl.wins')}</div>
      </Show>
      <Show when={plainKeyboard()}>{d => (
        <div data-any-keyboard>
          <div class="mm-row mt-row"><span class="mt-binding">{d().name}</span>
            <button class="smallbtn" title={t('d.any.how')} onClick={() => forgetPlaces(d().name)}>{t('d.any.forget')}</button></div>
          <div class="mt-hint ctl-text">{t('d.any.how')}</div>
        </div>
      )}</Show>
    </section>
  );
}
