// Carve's Match and Sketch: the actions their modes need (engine `carve_match`,
// `carve_save_reference`, `carve_sketch`). Match: with Learn on while the song plays, Apply
// match writes bands toward the key input (or the saved curve), Save reference keeps the key's
// curve. Sketch: draw the curve you want across the frequencies; on release Carve fits bands.
import { T } from '../../ui/theme';
import { Show } from 'solid-js';
import type { Fx } from '../../api/types';
import { be } from '../../api/backend';
import { createSignal } from '../../lib/reactive';
import { t } from '../../lib/i18n';
import { say } from '../../state/ui';
import { logX } from './LensSpectrum';

const MODE_MATCH = 1, MODE_SKETCH = 2;
const W = 360, H = 120, LO = 20, HI = 20000, DB = 18;

/** The (Hz, dB) point at (x, y) of the sketch pad. */
export function padPoint(x: number, y: number): [number, number] {
  const fx = Math.max(0, Math.min(1, x / W)), fy = Math.max(0, Math.min(1, y / H));
  return [LO * Math.pow(HI / LO, fx), DB - fy * 2 * DB];
}

export function CarveActions(props: { fx: Fx }) {
  const mode = () => Math.round(props.fx.params.mode ?? 0);
  const [busy, setBusy] = createSignal(false);
  const run = async (f: () => Promise<string>) => {
    if (busy()) return;
    setBusy(true);
    try { say(await f()); } catch (e) { say(String((e as Error)?.message ?? e)); } finally { setBusy(false); }
  };
  const apply = () => run(async () => t('c.carve.matched', { n: await be().carveMatch(props.fx.id) }));
  const save = () => run(async () => { await be().carveSaveReference(props.fx.id); return t('c.carve.saved'); });

  let pad: HTMLCanvasElement | undefined;
  let stroke: [number, number][] = [];
  const at = (e: PointerEvent): [number, number] => {
    const r = pad!.getBoundingClientRect();
    return [(e.clientX - r.left) * (W / r.width), (e.clientY - r.top) * (H / r.height)];
  };
  const paint = () => {
    const c = pad?.getContext('2d'); if (!c) return;
    c.clearRect(0, 0, W, H);
    c.strokeStyle = T.vizGrid2; c.beginPath(); c.moveTo(0, H / 2); c.lineTo(W, H / 2); c.stroke();
    if (!stroke.length) return;
    c.strokeStyle = getComputedStyle(pad!).getPropertyValue('--accent').trim(); c.lineWidth = 2; c.beginPath();
    stroke.forEach(([hz, db], i) => {
      const x = logX(hz, LO, HI) * W, y = (DB - db) / (2 * DB) * H;
      if (i) c.lineTo(x, y); else c.moveTo(x, y);
    });
    c.stroke();
  };
  const down = (e: PointerEvent) => { pad!.setPointerCapture(e.pointerId); stroke = [padPoint(...at(e))]; paint(); };
  const move = (e: PointerEvent) => { if (!stroke.length || !(e.buttons & 1)) return; stroke.push(padPoint(...at(e))); paint(); };
  const up = () => {
    const pts = stroke;
    if (pts.length < 2) return;
    void run(async () => t('c.carve.sketched', { n: await be().carveSketch(props.fx.id, pts) }));
  };

  return (
    <>
      <Show when={mode() === MODE_MATCH}>
        <div class="ctlrow">
          <button class="smallbtn" disabled={busy()} title={t('c.carve.applyTip')} onClick={apply}>{t('c.carve.apply')}</button>
          <button class="smallbtn" disabled={busy()} title={t('c.carve.saveTip')} onClick={save}>{t('c.carve.save')}</button>
          <span class="lab">{props.fx.curve ? t('c.carve.hasCurve') : t('c.carve.howMatch')}</span>
        </div>
      </Show>
      <Show when={mode() === MODE_SKETCH}>
        <div class="carve-sketch">
          <canvas ref={pad} width={W} height={H} class="carve-pad" aria-label={t('c.carve.pad')}
            onPointerDown={down} onPointerMove={move} onPointerUp={up} />
          <div class="lab">{t('c.carve.howSketch')}</div>
        </div>
      </Show>
    </>
  );
}
