// View > Visuals: the song as a sky of stars and a ring, over the whole screen. A click or Esc goes back; Space plays
// and stops as everywhere.
import { Portrait } from '../ui/Portrait';
import { BrandLockup } from '../ui/Logo';
import { cutLook } from '../ui/theme';
import { Show } from 'solid-js';
import { t } from '../lib/i18n';
import { createSignal, effect, onCleanup } from '../lib/reactive';
import { setFullscreen, isFullscreen } from '../state/fullscreen';
import { baseName } from '../lib/format';
import { S } from '../state/store';
import { modal } from '../ui/modal';
import { Sky } from '../ui/Sky';

const [on, setOn] = createSignal(false);
let wasFull = false;
export const visualsOpen = on;
export function openVisuals() { if (on()) return; wasFull = isFullscreen(); setOn(true); void setFullscreen(true); }
export function closeVisuals() { if (!on()) return; setOn(false); if (!wasFull) void setFullscreen(false); }

function Screen() {
  const [idle, setIdle] = createSignal(false);
  let timer = 0;
  const wake = () => { setIdle(false); clearTimeout(timer); timer = window.setTimeout(() => setIdle(true), 2500); };
  const key = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); closeVisuals(); } };
  effect(() => { wake(); window.addEventListener('keydown', key, true); onCleanup(() => { clearTimeout(timer); window.removeEventListener('keydown', key, true); }); });
  return (
    <div class={['visuals', { idle: idle() }]} role="dialog" aria-label={t('d.vis.title')} ref={el => modal(el, { passKeys: e => e.code === 'Space' })} tabindex={-1} onPointerMove={wake} onClick={closeVisuals}>
      <Sky mode="visual" />
      <Show when={cutLook()}><Portrait /></Show>
      <div class="visname">{S.path ? baseName(S.path) : <BrandLockup size={32}/>}</div>
      <div class="vishint">{t('d.vis.back')}</div>
    </div>
  );
}
export function Visuals() { return <Show when={on()}><Screen /></Show>; }
