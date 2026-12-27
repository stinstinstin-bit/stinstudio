// The browser demo's first-visit note: what differs from the app (latency, what is missing),
// so a delay or a refused command reads as a known limit, not a broken product.
import { Show, createSignal } from 'solid-js';
import { isWebDemo } from '../api/backend';
import { DownloadSynkopaLink } from '../ui/DownloadSynkopa';
import { t } from '../lib/i18n';

const KEY = 'synkopa.webDemoNotice.v2';
const seen = () => { try { return localStorage.getItem(KEY) === '1'; } catch { return false; } };

export function WebDemoNotice() {
  const [open, setOpen] = createSignal(isWebDemo() && !seen());
  const close = () => {
    setOpen(false);
    try { localStorage.setItem(KEY, '1'); } catch { /* private window: shown again next visit */ }
  };
  return (
    <Show when={open()}>
      <aside class="webnotice" role="note" aria-label={t('d.web.title')} data-testid="web-demo-notice">
        <b>{t('d.web.title')}</b>
        <p>{t('d.web.body')}</p>
        <div class="webnoticebtns">
          <a class="webnoticelink" href="privacy.html" target="_blank" rel="noopener">{t('d.web.privacy')}</a>
          <DownloadSynkopaLink class="smallbtn primary" />
          <button title={t('u.close')} class="smallbtn" onClick={close}>{t('d.web.ok')}</button>
        </div>
      </aside>
    </Show>
  );
}
