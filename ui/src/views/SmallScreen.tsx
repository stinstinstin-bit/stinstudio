// The browser demo on a phone or a narrow window: the full desktop window cannot fit there, so
// instead of a squashed, unusable app (and an engine on the server spent on it) the visitor
// gets a note: send the link to a computer, or open it anyway. Widening the window opens it.
import { Show, createSignal, onCleanup } from 'solid-js';
import { render } from '@solidjs/web';
import { t } from '../lib/i18n';
import { enterMobile, mobileLink } from '../state/mobile';

/** The desktop window's own minimum (app/tauri.conf.json is 960 × 600), less some height for
 *  the browser's bars on a small laptop. */
export const MIN_W = 960;
export const MIN_H = 540;
export const tooSmall = (w: number, h: number) => w < MIN_W || h < MIN_H;

const SITE = 'https://miskibin.github.io/synkopa/';

export function SmallScreen(props: { onOpen: (anyway: boolean, mobile?: boolean) => void }) {
  const [sent, setSent] = createSignal<'copied' | 'failed' | null>(null);
  const roomy = () => { if (!tooSmall(innerWidth, innerHeight)) props.onOpen(false); };
  addEventListener('resize', roomy);
  onCleanup(() => removeEventListener('resize', roomy));
  const url = () => location.origin + location.pathname;
  const send = async () => {
    if (navigator.share) {
      try { await navigator.share({ title: 'StinStudio', url: url() }); return; }
      catch (e) { if ((e as Error)?.name === 'AbortError') return; /* closed: nothing to say */ }
    }
    try { await navigator.clipboard.writeText(url()); setSent('copied'); }
    catch { setSent('failed'); } // no clipboard either: the address is shown to copy by hand
  };
  return (
    <main class="smallscreen" data-testid="small-screen">
      <svg viewBox="207 232 610 560" aria-hidden="true"><defs><linearGradient id="ssbg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ff4da6"/><stop offset="1" stop-color="#2878ff"/></linearGradient></defs><g fill="url(#ssbg)"><rect x="207" y="371" width="58" height="150" rx="29"/><rect x="299" y="301" width="58" height="290" rx="29"/><rect x="391" y="264" width="58" height="430" rx="29"/><rect x="483" y="232" width="58" height="560" rx="29"/><rect x="575" y="330" width="58" height="430" rx="29"/><rect x="667" y="433" width="58" height="290" rx="29"/><rect x="759" y="503" width="58" height="150" rx="29"/></g></svg>
      <h1>{t('d.web.small.title')}</h1>
      <p>{t('d.web.small.body', { w: MIN_W })}</p>
      <p>{t('d.web.title')} · {t('d.web.sponsored')} <a href="https://www.simafri.com/en/managed-vps/" target="_blank" rel="noopener">Simafri</a></p>
      <div class="smallscreenbtns">
        <button class="smallbtn" onClick={() => void send()}>{t('d.web.small.send')}</button>
        <a class="smallbtn" href={SITE}>{t('d.web.small.site')}</a>
        <button class="smallbtn primary" data-testid="show-mobile" onClick={() => { enterMobile(); props.onOpen(true, true); }}>{t('d.web.mobile.show')}</button>
        <button class="smallbtn" onClick={() => props.onOpen(true)}>{t('d.web.small.anyway')}</button>
      </div>
      <Show when={sent() === 'copied'}><p class="smallscreennote" role="status">{t('d.web.small.copied')}</p></Show>
      <Show when={sent() === 'failed'}><p class="smallscreennote" role="status">{t('d.web.small.copyBy')} <code class="smallscreenurl">{url()}</code></p></Show>
    </main>
  );
}

/** Resolves at once on a big enough screen; otherwise once the visitor opens the demo anyway
 *  or makes the window big enough. */
export function waitForRoom(root: HTMLElement, opened?: (anyway: boolean, mobile?: boolean) => void): Promise<void> {
  if (!tooSmall(innerWidth, innerHeight) || mobileLink()) return Promise.resolve();
  return new Promise(res => {
    const loading = [...root.childNodes];
    let dispose = () => {};
    let done = false;
    const open = (anyway: boolean, mobile?: boolean) => {
      if (done) return;
      done = true;
      dispose();
      root.replaceChildren(...loading); // the loading bar again while the engine connects
      if (mobile) opened?.(anyway, true); else opened?.(anyway);
      res();
    };
    root.replaceChildren();
    dispose = render(() => <SmallScreen onOpen={open} />, root);
  });
}
