// The cutout looks' stencil portrait: an original drawing, or a photo picked in Settings > Look. The photo is cut to two
// tones here and only that small picture is kept, on this computer; nothing is sent anywhere and no song holds it.
import { Show } from 'solid-js';
import { createSignal } from '../lib/reactive';
import { stencil } from './print';

const KEY = 'stin.portrait';
const read = () => { try { const v = localStorage.getItem(KEY); return v?.startsWith('data:image/png') ? v : null; } catch { return null; } };
const [photo, setPhoto] = createSignal<string | null>(read());
export { photo };
export function clearPhoto() { try { localStorage.removeItem(KEY); } catch { /* private mode */ } setPhoto(null); }
/** False when the file is no picture this computer can open. */
export async function pickPhoto(file: Blob): Promise<boolean> {
  const from = URL.createObjectURL(file);
  try {
    const im = new Image(); im.src = from; await im.decode(); // the system's own reader: iPhone photos too
    const k = Math.min(1, 512 / Math.max(im.width, im.height)), w = Math.max(1, Math.round(im.width * k)), h = Math.max(1, Math.round(im.height * k));
    const cv = document.createElement('canvas'); cv.width = w; cv.height = h;
    const g = cv.getContext('2d')!; g.drawImage(im, 0, 0, w, h);
    const d = g.getImageData(0, 0, w, h); d.data.set(stencil(d.data, w, h)); g.putImageData(d, 0, 0);
    const url = cv.toDataURL('image/png');
    try { localStorage.setItem(KEY, url); } catch { /* shows until the app closes */ }
    setPhoto(url); return true;
  } catch { return false; } finally { URL.revokeObjectURL(from); }
}

/** Two tones: `--print-ink` shapes on the torn paper behind them. */
export function Portrait() {
  return (
    <div class="portrait" aria-hidden="true">
      <div class="slab" />
      <Show when={photo()} fallback={
        <svg viewBox="0 0 200 220">
          <g fill="var(--print-ink)">
            <path d="M42 108C38 52 66 20 104 19c40 0 66 32 61 88l-13 3c3-44-15-74-49-75-32 0-51 27-48 74z" />
            <path d="M31 98l22-6 6 54-20 4c-9-3-13-13-14-25-1-13 1-22 6-27zM174 96l-18-4-8 54 19 5c9-3 13-13 14-25 1-14-1-25-7-30z" />
            <path d="M60 78c8-24 24-35 45-34 23 1 38 15 42 38-15-9-26-19-32-31-9 15-28 25-55 27z" />
            <path d="M66 100l30-5 3 9-12 6-20-1zM113 96l30 5-1 9-20 1-11-6z" />
            <path d="M108 104l10 30-6 7-16-1 3-6 9-1z" /><path d="M82 157l22-7 24 7-10 4-14-2-11 3zM90 168l28 0-13 7z" />
            <path d="M147 104c2 28-3 52-17 68l-19 17 1 14 44 17H200v-9l-41-17-2-31c8-15 10-35 7-57zM62 118c1 24 8 44 22 58l8 8v18l-52 18H8l1-10 58-20 2-15C60 160 54 140 54 119z" />
          </g>
        </svg>
      }>{src => <div class="cutphoto" style={{ '--photo': `url(${src()})` }} />}</Show>
    </div>
  );
}
