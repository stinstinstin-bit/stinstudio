// The trackpad instrument's window (state/trackpad.ts): a pad of the song scale's notes. Touch
// and slide on the MacBook trackpad (click and drag with a mouse): left to right is pitch, up is
// brighter, pressing harder is louder. It plays the selected channel; while recording, the notes
// go into the take like typed ones.
import { For, Show } from 'solid-js';
import { t } from '../lib/i18n';
import { noteName } from '../lib/pitch';
import { selChan } from '../state/pattern';
import { closeTrackpad, padAt, padCell, padCells, padKey, padUp, padVelocity, trackpadOpen } from '../state/trackpad';
import { scaleText } from '../state/typingKeys';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

export function TrackPad() {
  let pad: HTMLDivElement | undefined;
  // Force Touch: WebKit reports the force of the press on the element under the finger
  let force: number | null = null;
  let down = false;
  const at = (e: PointerEvent | MouseEvent) => {
    const r = pad!.getBoundingClientRect();
    const x = Math.min(0.9999, Math.max(0, (e.clientX - r.left) / r.width));
    const y = Math.min(1, Math.max(0, (e.clientY - r.top) / r.height));
    return { i: Math.floor(x * padCells()), b: 1 - y };
  };
  const press = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    pad!.setPointerCapture(e.pointerId);
    down = true;
    const p = at(e);
    padAt(p.i, p.b, padVelocity(force, e.pressure));
  };
  const move = (e: PointerEvent) => {
    if (!down) return;
    const p = at(e);
    padAt(p.i, p.b, padVelocity(force, e.pressure));
  };
  const lift = () => { if (!down) return; down = false; force = null; padUp(); };
  const forced = (e: Event) => { const f = (e as MouseEvent & { webkitForce?: number }).webkitForce; if (typeof f === 'number') force = f; };
  return (
    <Show when={trackpadOpen()}>
      <DialogBoundary name={t('c.tp.title')} close={closeTrackpad}>
        <div class="overlay" onPointerDown={closeTrackpad}>
          <div class="dialog trackpad" aria-labelledby="tp-title" ref={el => modal(el, { close: closeTrackpad })} onPointerDown={e => e.stopPropagation()}>
            <div class="stems-hd">
              <div class="stems-hd-txt">
                <span id="tp-title" class="stems-title">{t('c.tp.title')}</span>
                <span class="stems-sub">{t('c.tp.sub', { ch: selChan()?.name ?? '—', scale: scaleText() })}</span>
              </div>
              <button class="stems-x" onClick={closeTrackpad} title={t('c.tp.close')} aria-label={t('c.tp.close')}>×</button>
            </div>
            <div class="tppad" ref={el => { pad = el; el.addEventListener('webkitmouseforcechanged', forced); el.addEventListener('webkitmouseforcedown', forced); }}
              onPointerDown={press} onPointerMove={move} onPointerUp={lift} onPointerCancel={lift} onLostPointerCapture={lift}
              style={{ 'grid-template-columns': `repeat(${padCells()}, 1fr)` }} role="application" aria-label={t('c.tp.padTip')} title={t('c.tp.padTip')}>
              <For each={Array.from({ length: padCells() }, (_, i) => i)}>
                {i => <div class={['tpcell', { on: padCell() === i, root: i % (padCells() / 2) === 0 }]}><span>{noteName(padKey(i))}</span></div>}
              </For>
            </div>
            <div class="tphint">{t('c.tp.hint')}</div>
          </div>
        </div>
      </DialogBoundary>
    </Show>
  );
}
