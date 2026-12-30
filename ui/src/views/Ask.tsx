import { For, Show } from 'solid-js';
import { be } from '../api/backend';
import { osName } from '../lib/about';
import { ASK_NAMES, ASK_SERVICES, askPrompt, type AskApps, type AskService } from '../lib/askLink';
import { t } from '../lib/i18n';
import { createSignal } from '../lib/reactive';
import { shortcuts } from '../lib/shortcutList';
import { notify } from '../state/notice';
import { rackFloating, rollFloating } from '../state/pattern';
import { prefs, setPref } from '../state/prefs';
import { tucked, U } from '../state/ui';
import { upd } from '../state/updates';
import { APP_GLYPH } from '../ui/menuIcons';
import { modal } from '../ui/modal';
import { DialogBoundary } from '../ui/PanelBoundary';
import { fixedMenus } from './Palette';
import { openStudioAssistant } from '../state/studioAssistant';

const [question, setQuestion] = createSignal<string | null>(null);
/** null while the app looks for them. */
const [apps, setApps] = createSignal<AskApps | null>(null);
const [busy, setBusy] = createSignal(false);

/** View names match the menus, so the assistant can find them in the lists it gets. */
function currentView(): string {
  const parts = [U.mixView ? 'Mix view (F9)' : 'Playlist'];
  if (U.rackWin || rackFloating()) parts.push('Channel rack');
  if (U.rollWin || rollFloating()) parts.push('Piano roll');
  if (U.plugs.some(p => !tucked(p.z))) parts.push('an effect window');
  return parts.join(', ');
}

const message = (q: string) =>
  askPrompt(q, { version: upd().current || null, view: currentView(), menus: fixedMenus(), keys: shortcuts() });

/** Opens the Ask AI window with `q`, or with a general request for help when none was typed. */
export function askAI(q: string = t('d.ask.starter')): void {
  setQuestion(q);
  setApps(null);
  void be().askApps().catch(() => ({ claude: false, chatgpt: false })).then(setApps);
}
export const closeAsk = () => { setQuestion(null); };

const installed = () => ASK_SERVICES.filter(s => apps()?.[s]);
/** The one picked last time when it is still there, else the first found. */
const first = (): AskService | undefined => {
  const last = prefs().askApp;
  return last && installed().includes(last) ? last : installed()[0];
};
const pasteKeys = () => (osName(navigator.userAgent) === 'macOS' ? 'Cmd+V' : 'Ctrl+V');

async function send(service: AskService, website: boolean) {
  const q = question();
  if (!q?.trim() || busy()) return;
  const app = ASK_NAMES[service], text = message(q);
  setBusy(true);
  try {
    try {
      await navigator.clipboard.writeText(text);
    } catch (error) {
      notify(t('d.ask.copyFailed', { error: String(error) }));
      return;
    }
    if (!website) setPref('askApp', service);
    try {
      const filled = await be().openAsk(service, text, website);
      notify(t(filled ? 'd.ask.filled' : 'd.ask.paste', { app, keys: pasteKeys() }));
      closeAsk();
    } catch {
      notify(t('d.ask.openFailed', { app, keys: pasteKeys() }));
    }
  } finally {
    setBusy(false);
  }
}

/** The question, the whole message it becomes, and the apps that can take it. */
export function AskDialog() {
  return (
    <Show when={question() !== null}>
      <DialogBoundary name={t('d.ask.button')} close={closeAsk}>
        <div class="overlay" onPointerDown={closeAsk}>
          <div class="dialog askdlg" aria-label={t('d.ask.button')} ref={el => modal(el, { close: closeAsk })} onPointerDown={e => e.stopPropagation()}>
            <div class="hd"><span>engineer</span><button title={t('u.close')} aria-label={t('a.tb.close')} onClick={closeAsk}>×</button></div>
            <label class="askfield">
              <span>{t('d.ask.question')}</span>
              <textarea title={t('u.askText')} class="textin" rows={3} data-autofocus value={question() ?? ''} onInput={e => setQuestion(e.currentTarget.value)} />
            </label>
            <label class="askfield">
              <span>{t('d.ask.whole')}</span>
              <textarea title={t('u.askWhole')} class="textin askwhole" rows={10} readonly spellcheck="false" value={message(question() ?? '')} />
            </label>
            <p class="muted">{t('d.ask.private')}</p>
            <Show when={apps() && !installed().length}><p class="muted" role="status">{t('d.ask.noApps')}</p></Show>
            <div class="dlgfoot">
              <Show when={installed().length} fallback={
                <Show when={apps()} fallback={<span class="muted">{t('d.ask.looking')}</span>}>
                  <For each={[...ASK_SERVICES]}>{s => (
                    <button title={t('u.askSend')} class="smallbtn" disabled={busy() || !question()?.trim()} onClick={() => void send(s, true)}>{t('d.ask.site', { app: ASK_NAMES[s] })}</button>
                  )}</For>
                </Show>
              }>
                <For each={installed()}>{s => (
                  <button title={t('u.askSend')} class={['smallbtn', { primary: s === first() }]} disabled={busy() || !question()?.trim()} onClick={() => void send(s, false)}>{t('d.ask.open', { app: ASK_NAMES[s] })}</button>
                )}</For>
              </Show>
            </div>
          </div>
        </div>
      </DialogBoundary>
    </Show>
  );
}

/** The labelled button beside the application menus. */
export function AskButton() {
  return (
    <button class="askbtn" title="Studio engineer — ask about or operate StinStudio (F1)" aria-label={t('d.engineer.button')} onClick={() => openStudioAssistant()}>
      <svg width="13" height="13" viewBox={APP_GLYPH.ask.vb} aria-hidden="true"><path d={APP_GLYPH.ask.d} fill="currentColor" /></svg>
      <span>engineer</span>
    </button>
  );
}

/** The Ask button's room when it is turned off: invisible and out of reach, as wide as the button. */
export function AskSlot() {
  return (
    <span class="askbtn askslot" aria-hidden="true">
      <svg width="13" height="13" viewBox={APP_GLYPH.ask.vb}><path d={APP_GLYPH.ask.d} /></svg>
      <span>engineer</span>
    </span>
  );
}
