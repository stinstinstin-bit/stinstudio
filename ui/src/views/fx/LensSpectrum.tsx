// Lens's spectrum and K-meter: what the running Lens reads (engine `lens_view`), drawn a few
// times a second. The spectrum's settings shape the traces in the engine (averaging, hold,
// fall, smoothing, slope, main and second trace, freeze); View low / View high set the
// frequency range shown here; K-system and Levels set the K-meter.
import { skin } from '../../lib/color';
import { T } from '../../ui/theme';
import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import type { Fx, LensView } from '../../api/types';
import { be } from '../../api/backend';
import { createSignal, onCleanup, onMount } from '../../lib/reactive';
import { t } from '../../lib/i18n';
import { LensLive } from './LensLive';

const W = 360, H = 140;
const DB_TOP = 6, DB_BOTTOM = -96;
const K_NAMES = ['K-20', 'K-14', 'K-12'];

/** x of `hz` between `lo` and `hi` on a log axis, 0..1. */
export const logX = (hz: number, lo: number, hi: number) => (Math.log(hz / lo) / Math.log(hi / lo));
/** y of `db` on the spectrum's scale, 0 (top) .. 1. */
export const dbY = (db: number) => (DB_TOP - Math.max(DB_BOTTOM, Math.min(DB_TOP, db))) / (DB_TOP - DB_BOTTOM);

export function LensSpectrum(props: { fx: Fx; legacy?: () => JSX.Element }) {
  const [mode, setMode] = createSignal<'live' | 'spectrum'>('live');
  const [controls, setControls] = createSignal(false);
  return <div class="lens-visual" data-focus={mode() === 'live' && !controls() ? 'true' : 'false'}>
    <div class="lens-visual-tabs" role="group" aria-label="Lens display">
      <button type="button" title="View measured stereo waveforms and scrolling frequency history." class={mode() === 'live' ? 'active' : ''} aria-pressed={mode() === 'live' ? 'true' : 'false'} onClick={() => setMode('live')}>Live</button>
      <button type="button" title="Open the original full spectrum analyzer and loudness controls." class={mode() === 'spectrum' ? 'active' : ''} aria-pressed={mode() === 'spectrum' ? 'true' : 'false'} onClick={() => setMode('spectrum')}>Spectrum</button>
      <Show when={mode() === 'live'}><button type="button" class="lens-controls-toggle" title="Expand or collapse measurement and analyzer controls." aria-pressed={controls() ? 'true' : 'false'} onClick={() => setControls(v => !v)}>{controls() ? 'Hide controls' : 'Show controls'}</button></Show>
    </div>
    <Show when={mode() === 'live'} fallback={<>{props.legacy?.()}<LensTrace fx={props.fx} /></>}><LensLive fx={props.fx} /></Show>
  </div>;
}

function LensTrace(props: { fx: Fx }) {
  const [view, setView] = createSignal<LensView | null>(null);
  let canvas: HTMLCanvasElement | undefined;
  const lo = () => Math.max(10, props.fx.params.viewlo ?? 20);
  const hi = () => Math.max(lo() * 2, props.fx.params.viewhi ?? 20000);

  const draw = () => {
    const c = canvas?.getContext('2d'); const v = view();
    if (!c || !canvas) return;
    const css = getComputedStyle(canvas);
    const ink = css.getPropertyValue('--accent').trim();
    const dim = css.getPropertyValue('--text-2').trim();
    c.clearRect(0, 0, W, H);
    c.strokeStyle = T.vizGrid2; c.lineWidth = 1;
    for (const hz of [100, 1000, 10000]) {
      if (hz <= lo() || hz >= hi()) continue;
      const x = logX(hz, lo(), hi()) * W; c.beginPath(); c.moveTo(x, 0); c.lineTo(x, H); c.stroke();
    }
    if (!v) return;
    const trace = (ys: number[], color: string, width: number) => {
      c.strokeStyle = skin(color); c.lineWidth = width; c.beginPath();
      let started = false;
      for (let i = 0; i < v.freqs.length; i++) {
        const f = v.freqs[i];
        if (f < lo() || f > hi() || ys[i] <= -199) continue;
        const x = logX(f, lo(), hi()) * W, y = dbY(ys[i]) * H;
        if (started) c.lineTo(x, y); else { c.moveTo(x, y); started = true; }
      }
      c.stroke();
    };
    trace(v.peak, dim, 1);
    trace(v.second, dim, 1.5);
    trace(v.main, ink, 2);
  };

  onMount(() => {
    let alive = true;
    const tick = async () => {
      if (!alive) return;
      if (!document.hidden && canvas?.getClientRects().length) {
        try { const v = await be().lensView(props.fx.id); if (alive) setView(v); } catch { if (alive) setView(null); }
      }
      draw();
      if (alive) setTimeout(tick, 200);
    };
    void tick();
    onCleanup(() => { alive = false; });
  });

  const k = () => K_NAMES[Math.round(props.fx.params.ksys ?? 1)] ?? 'K-14';
  const kTxt = (x: number) => (Number.isFinite(x) && x > -60 ? (x > 0 ? '+' : '') + x.toFixed(1) : '—');
  return (
    <div class="lens-spectrum">
      <canvas ref={canvas} width={W} height={H} class="lens-spec-canvas" aria-label={t('c.lens.spectrum')} />
      <Show when={view()} fallback={<div class="lab">{t('c.lens.specIdle')}</div>}>
        {v => <div class="lab">{k()}: L {kTxt(v().k[0])} · R {kTxt(v().k[1])}</div>}
      </Show>
    </div>
  );
}
