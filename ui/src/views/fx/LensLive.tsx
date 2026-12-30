// Live Lens reads the engine's existing audio/FFT rings; no generated signal or animation clock.
import type { Fx, LensVisualView } from '../../api/types';
import { be } from '../../api/backend';
import { T, accent } from '../../ui/theme';
import { createSignal, onCleanup, onMount } from '../../lib/reactive';

const COLS = 256, BANDS = 512, W = 512, H = 260;
export const bytes = (base64: string) => Uint8Array.from(atob(base64), c => c.charCodeAt(0));
export function scopeSamples(data: string, n: number): Float32Array {
  const b = bytes(data);
  if (n < 0 || n > 1024 || b.length !== n * 8) throw new Error('Invalid scope payload');
  const v = new DataView(b.buffer), out = new Float32Array(n * 2);
  for (let i = 0; i < out.length; i++) out[i] = v.getFloat32(i * 4, true);
  return out;
}

/** Keep measured traces legible on both very dark and very light editions. */
export function readableInk(ink: number[], base: number[], fg: number[], minimum = 3): number[] {
  const luminance = (rgb: number[]) => rgb.reduce((sum, value, i) => {
    const t = value / 255;
    return sum + (t <= .04045 ? t / 12.92 : Math.pow((t+.055)/1.055,2.4)) * [.2126,.7152,.0722][i];
  }, 0);
  const bg = luminance(base);
  const contrast = (rgb: number[]) => (Math.max(bg,luminance(rgb))+.05)/(Math.min(bg,luminance(rgb))+.05);
  const target = contrast(fg) >= minimum ? fg : contrast([0,0,0]) > contrast([255,255,255]) ? [0,0,0] : [255,255,255];
  for (let i=0;i<=20;i++) {
    const t = i/20;
    const rgb = ink.map((x,j)=>Math.round(x+(target[j]-x)*t));
    if (contrast(rgb) >= minimum) return rgb;
  }
  return target;
}

export function LensLive(props: { fx: Fx }) {
  let scope: HTMLCanvasElement | undefined, spectrogram: HTMLCanvasElement | undefined;
  const [status, setStatus] = createSignal('Waiting for audio');
  const [scale, setScale] = createSignal('—');
  const [duration, setDuration] = createSignal('—');
  const [frequency, setFrequency] = createSignal('—');
  const [level, setLevel] = createSignal('—');
  let epoch: number | undefined, after: number | undefined;
  let head = 0, count = 0;
  const history = new Uint8Array(COLS * BANDS);
  const off = document.createElement('canvas'); off.width = COLS; off.height = BANDS;
  const oc = off.getContext('2d');
  let scopeInkKey = '', scopeInk = accent.color;
  let paletteKey = '', colors = new Uint8ClampedArray(256 * 3);
  const paintColumn = (index: number) => {
    if (!oc) return;
    const col = oc.createImageData(1, BANDS);
    for (let i = 0; i < BANDS; i++) {
      const v = history[index * BANDS + i] * 3, j = (BANDS - i - 1) * 4;
      col.data[j] = colors[v]; col.data[j+1] = colors[v+1]; col.data[j+2] = colors[v+2]; col.data[j+3] = 255;
    }
    oc.putImageData(col, index, 0);
  };
  const swatch = (css: string) => {
    if (!oc) return [0, 0, 0];
    const sample = document.createElement('canvas'); sample.width = sample.height = 1;
    const c = sample.getContext('2d')!;
    c.fillStyle = css || accent.color; c.fillRect(0, 0, 1, 1);
    return Array.from(c.getImageData(0,0,1,1).data).slice(0, 3);
  };
  const drawHistory = (v: LensVisualView) => {
    const c = spectrogram?.getContext('2d');
    if (!spectrogram || !c || !oc) return;
    const css = getComputedStyle(spectrogram), inkColor = css.getPropertyValue('--accent').trim() || accent.color;
    const key = [inkColor, T.viz, T.fgHi].join('|');
    const recolor = key !== paletteKey;
    if (recolor) {
      paletteKey = key;
      const base = swatch(T.viz), peak = readableInk(swatch(T.fgHi), base, swatch(T.fgHi), 4.5), ink = readableInk(swatch(inkColor), base, peak);
      for (let i = 0; i < 256; i++) {
        const t = Math.pow(i / 255, 1.65);
        const a = Math.min(1, t * 1.75), b = Math.max(0, (t - .57) / .43);
        for (let j = 0; j < 3; j++) colors[i*3+j] = (base[j] + (ink[j] - base[j]) * a) * (1-b) + peak[j]*b;
      }
      for (let i = 0; i < COLS; i++) paintColumn(i);
    }
    const reset = v.reset || epoch !== v.epoch || (after !== undefined && after + v.columns !== v.written);
    if (!recolor && !reset && v.columns === 0) return;
    if (reset) {
      head = count = 0; history.fill(0); oc.clearRect(0,0,COLS,BANDS);
    }
    const data = bytes(v.history);
    if (v.bands !== BANDS || v.columns > COLS || data.length !== v.columns * BANDS) throw new Error('Invalid spectrum payload');
    for (let i = 0; i < v.columns; i++) {
      history.set(data.subarray(i*BANDS, (i+1)*BANDS), head*BANDS);
      paintColumn(head); head = (head + 1) % COLS; count = Math.min(COLS, count + 1);
    }
    epoch = v.epoch; after = v.written;
    c.fillStyle = T.viz; c.fillRect(0, 0, W, H);
    c.imageSmoothingEnabled = false;
    const first = (head + COLS - count) % COLS, a = Math.min(count, COLS-first), x = (COLS-count)*W/COLS;
    if (a) c.drawImage(off, first, 0, a, BANDS, x, 0, a*W/COLS, H);
    if (count-a) c.drawImage(off, 0, 0, count-a, BANDS, x+a*W/COLS, 0, (count-a)*W/COLS, H);
    c.strokeStyle = T.vizGrid2; c.lineWidth = 1;
    for (const hz of [100, 1000, 10000]) {
      const y = H * (1-Math.log(hz/v.lowHz)/Math.log(v.highHz/v.lowHz));
      if (y > 0 && y < H) {
        c.beginPath(); c.moveTo(0,y); c.lineTo(W,y); c.stroke();
        c.font='10px sans-serif'; c.fillStyle=T.vizLabel; c.fillText(hz >= 1000 ? (hz/1000)+'k' : String(hz), 5, Math.max(10,y-3));
      }
    }
  };
  const drawScope = (v: LensVisualView) => {
    const c = scope?.getContext('2d');
    if (!scope || !c) return;
    const data = scopeSamples(v.scope, v.scopeCount), css = getComputedStyle(scope);
    c.fillStyle = T.viz; c.fillRect(0,0,W,H);
    c.strokeStyle = T.vizGrid; c.lineWidth=1;
    for (let x=0;x<W;x+=W/8) { c.beginPath(); c.moveTo(x,0); c.lineTo(x,H); c.stroke(); }
    for (const y of [H/4,H/2,H*3/4]) { c.beginPath(); c.moveTo(0,y); c.lineTo(W,y); c.stroke(); }
    const ink = css.getPropertyValue('--accent').trim() || accent.color;
    const scopeKey = [ink, T.fgHi, T.viz].join('|');
    if (scopeInkKey !== scopeKey) {
      scopeInkKey=scopeKey;
      const rgb=readableInk(swatch(ink),swatch(T.viz),swatch(T.fgHi),4.5);
      scopeInk='rgb('+rgb.join(',')+')';
    }
    for (let channel=0;channel<2;channel++) {
      c.strokeStyle = scopeInk; c.shadowColor=ink; c.shadowBlur=5; c.lineWidth=1.8; c.globalAlpha=channel ? .75 : 1; c.beginPath();
      const mid = H * (.25+channel*.5);
      for (let i=0;i<v.scopeCount;i++) {
        const x=i*W/Math.max(1,v.scopeCount-1), y=mid-Math.max(-1,Math.min(1,data[i*2+channel]))*H*.22;
        if (i===0) c.moveTo(x,y); else c.lineTo(x,y);
      }
      c.stroke();
    }
    c.globalAlpha=1; c.shadowBlur=0;
  };
  onMount(() => {
    let alive=true, timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      if (!alive) return;
      let delay=250;
      if (!document.hidden && scope?.getClientRects().length && getComputedStyle(scope).visibility !== 'hidden' && !scope.closest('.workcol.away')) {
        try {
          const v = await be().lensVisual(props.fx.id, epoch, after);
          if (!alive) return;
          if (v) {
            drawScope(v); drawHistory(v);
            setStatus(v.scopeCount ? 'Measured audio · live' : 'Waiting for audio');
            const db = (x: number) => Number.isFinite(x) && x > -60 ? x.toFixed(1) : '—';
            setLevel('L '+db(v.k[0])+' · R '+db(v.k[1]));
            setScale((v.scopeCount/v.sampleRate*1000).toFixed(1)+' ms');
            setDuration((COLS*v.columnSeconds).toFixed(1)+' s');
            setFrequency(Math.round(v.lowHz)+' Hz – '+(v.highHz/1000).toFixed(1)+' kHz');
            delay=40;
          } else {
            setStatus('Waiting for audio');
            scope?.getContext('2d')?.clearRect(0,0,W,H);
            spectrogram?.getContext('2d')?.clearRect(0,0,W,H);
            epoch=after=undefined;
          }
        } catch { if (alive) { setStatus('Waiting for audio'); epoch=after=undefined; scope?.getContext('2d')?.clearRect(0,0,W,H); spectrogram?.getContext('2d')?.clearRect(0,0,W,H); } }
      }
      if (alive) timer=setTimeout(tick,delay);
    };
    void tick();
    onCleanup(() => { alive=false; if (timer) clearTimeout(timer); });
  });
  return <div class="lens-live">
    <div class="lens-live-pane"><header>Waveform <span>{scale()}</span></header>
      <div class="lens-live-plot"><canvas ref={scope} width={W} height={H} aria-label="Live stereo waveform" /><div class="lens-live-l">L</div><div class="lens-live-r">R</div></div>
      <footer>Real stereo samples · ±1 FS</footer>
    </div>
    <div class="lens-live-pane"><header>Spectrogram <span>{duration()} history</span></header>
      <div class="lens-live-plot"><canvas ref={spectrogram} width={W} height={H} aria-label="Scrolling measured spectrogram" /></div>
      <footer>{frequency()} · −120 to 0 dB <span>past → now</span></footer>
    </div>
    <div class="lens-live-status" role="status">{status()} <span title="K-system meter">{level()}</span></div>
  </div>;
}
