// Help ▸ About StinStudio: the running version, its release date, the licence, the user guide, the
// release notes and the source code, and "Copy version info" for a bug report.
import { Show } from 'solid-js';
import { BrandLockup } from '../ui/Logo';
import { be } from '../api/backend';
import { LICENSE_NAME, osName, versionInfoText, type AboutInfo } from '../lib/about';
import { t } from '../lib/i18n';
import { createSignal, onCleanup } from '../lib/reactive';
import { notify } from '../state/notice';
import { releaseDateOf } from '../state/updates';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';
import { fmtDate } from './Updates';

const [aboutOpen, setAboutOpen] = createSignal(false);
export const openAbout = () => setAboutOpen(true);
export const closeAbout = () => setAboutOpen(false);

export function About() {
  return (
    <Show when={aboutOpen()}>
      <DialogBoundary name={t('a.about.title')} close={closeAbout}>
        <AboutDialog />
      </DialogBoundary>
    </Show>
  );
}

/** How long "Copied" stays on the button. */
const COPIED_MS = 2000;

function AboutDialog() {
  // read on every open: the same source as Settings ▸ Updates (`app_info`), and current after an update
  const [version, setVersion] = createSignal<string | null | undefined>(undefined); // undefined = still reading
  let live = true;
  onCleanup(() => { live = false; });
  be().appInfo().then(i => { if (live) setVersion(i.version || null); }).catch(() => { if (live) setVersion(null); });

  const info = (): AboutInfo => {
    const v = version() ?? null;
    return { version: v, date: v ? releaseDateOf(v) : null, os: osName(navigator.userAgent) };
  };
  const [copied, setCopied] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(timer));
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(versionInfoText(info()));
      if (!live) return;
      setCopied(true);
      clearTimeout(timer);
      timer = setTimeout(() => setCopied(false), COPIED_MS);
    } catch (e) {
      notify(t('a.about.copyFailed', { error: String(e) }));
    }
  };
  const openDocs = () => void be().openDocs().catch(e => notify(t('a.mn.docsFailed', { error: String(e) })));
  const openNotes = () => void be().openReleasePage(version() ?? null).catch(e => notify(t('a.about.notesFailed', { error: String(e) })));

  const openSource = () => void be().openSourceCode().catch(e => notify(t('a.about.sourceFailed', { error: String(e) })));

  return (
    <div class="overlay" onPointerDown={closeAbout}>
      <div class="dialog dlgsm aboutdlg" aria-label={t('a.about.title')} ref={el => modal(el, { close: closeAbout })} onPointerDown={e => e.stopPropagation()}>
        <div class="hd"><BrandLockup size={25}/><button title={t('u.close')} aria-label={t('a.tb.close')} onClick={closeAbout}>×</button></div>
        <dl class="aboutfacts">
          <dt>{t('a.about.version')}</dt>
          <dd class="mono" data-testid="about-version">
            {version() === undefined ? '…' : version() ?? <span class="muted">{t('a.about.unknown')}</span>}
          </dd>
          <Show when={info().date}>{d => <><dt>{t('a.about.released')}</dt><dd>{fmtDate(d())}</dd></>}</Show>
          <Show when={info().os}>{os => <><dt>{t('a.about.system')}</dt><dd>{os()}</dd></>}</Show>
          <dt>{t('a.about.license')}</dt>
          <dd>{t('a.about.licenseText', { license: LICENSE_NAME })}</dd>
        </dl>
        <p class="muted" data-testid="about-based-on">{t('a.about.basedOn')}</p>
        <div class="aboutlinks">
          <button class="linkbtn" title={t('a.about.docsTip')} onClick={openDocs}>{t('a.mn.docs')}</button>
          <button class="linkbtn" title={t('a.about.notesTip')} disabled={version() === undefined} onClick={openNotes}>{t('a.about.notes')}</button>
          <button class="linkbtn" title={t('a.about.sourceTip')} onClick={openSource}>{t('a.about.source')}</button>
        </div>
        <div class="dlgfoot">
          <button class="smallbtn aboutcopy" title={t('a.about.copyTip')} disabled={version() === undefined} onClick={() => void copy()}>
            {copied() ? t('a.about.copied') : t('a.about.copy')}
          </button>
          <button title={t('u.close')} class="smallbtn primary" data-autofocus onClick={closeAbout}>{t('a.tb.close')}</button>
        </div>
      </div>
    </div>
  );
}
