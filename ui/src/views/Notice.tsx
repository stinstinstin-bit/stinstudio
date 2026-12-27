import { DemoMessage } from '../ui/DownloadSynkopa';
import { For, Show } from 'solid-js';
import { t } from '../lib/i18n';
import { dismissNotice, holdNotice, notice } from '../state/notice';
import { ChipBoundary } from '../ui/PanelBoundary';

/** The transient notice with its follow-up buttons (see `notify`). */
export function Notice() {
  return <Show when={notice()}>{n => (
    <div class="notice-toast" onPointerEnter={() => holdNotice(null)} onPointerLeave={() => holdNotice(4000)}>
      {/* behind an error boundary: a failure says so in one line, × still dismisses it */}
      <ChipBoundary name={t('d.ui.pn.message')}>
        <div class="audio-toast-message" role="status"><DemoMessage text={n().msg} /></div>
        <For each={n().actions}>{a => (
          <button title={n().msg} class={['smallbtn', { danger: !!a.danger }]} onClick={() => { dismissNotice(); a.act(); }}>{a.label}</button>
        )}</For>
      </ChipBoundary>
      <button title={t('u.close')} class="ibtn" aria-label={t('d.audio.dismiss')} onClick={dismissNotice}>×</button>
    </div>
  )}</Show>;
}
