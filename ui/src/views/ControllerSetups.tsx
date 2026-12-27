import { For, Show } from 'solid-js';
import { t } from '../lib/i18n';
import { controllers, legendOf, refreshControllers, setController } from '../state/controllers';

/** The known controllers that are plugged in: one switch each and what its pads and knobs do. */
export function ControllerSetups() {
  refreshControllers();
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
    </section>
  );
}
