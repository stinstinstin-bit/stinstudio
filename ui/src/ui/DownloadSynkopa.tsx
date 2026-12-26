import { REPO_URL } from '../lib/askLink';
import { t } from '../lib/i18n';

export function DownloadSynkopaLink(props: { class?: string; label?: string }) {
  // Keep the native Enter activation; enclosing dialogs use Enter to submit.
  return (
    <a class={props.class ?? 'demo-download-link'} href={`${REPO_URL}/releases/latest`} target="_blank" rel="noopener"
      onKeyDown={e => { if (e.key === 'Enter') e.stopPropagation(); }}>
      {props.label ?? t('d.web.download')}
    </a>
  );
}

// Browser-only errors can come from the client or server and can be wrapped in
// another message (including before the backend connects). Keep the rest as text.
export function DemoMessage(props: { text: string | null | undefined }) {
  return <>{props.text?.split(/(\bdownload StinStudio\b)/gi).map((part, i) =>
    i % 2 === 0 ? part : <DownloadSynkopaLink label={part} />
  )}</>;
}
