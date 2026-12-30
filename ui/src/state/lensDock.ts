// A visual workspace preference, not a project edit. Existing Lens processors supply the data.
import { createRoot } from 'solid-js';
import { createSignal, effect } from '../lib/reactive';
import type { Edge } from '../lib/dock';
import { clamp } from '../lib/format';
import { leaveMixView } from './mixView';
import * as A from './actions';

export interface LensDockState { open: boolean; edge: Edge; width: number; height: number }
export const defaultLensDock = (): LensDockState => ({ open: false, edge: 'right', width: 320, height: 224 });
const KEY = 'wave.lensDock';
export function parseLensDock(raw: string | null): LensDockState {
  const d = defaultLensDock();
  try {
    const x = JSON.parse(raw ?? '{}') ?? {};
    if (typeof x !== 'object') return d;
    return {
      open: x.open === true,
      edge: x.edge === 'left' || x.edge === 'bottom' || x.edge === 'right' ? x.edge : d.edge,
      width: Number.isFinite(x.width) ? clamp(Math.round(x.width), 200, 1000) : d.width,
      height: Number.isFinite(x.height) ? clamp(Math.round(x.height), 150, 900) : d.height,
    };
  } catch { return d; }
}
const stored = () => { try { return parseLensDock(localStorage.getItem(KEY)); } catch { return defaultLensDock(); } };
const [lensDock, setState] = createSignal(stored());
export { lensDock };
createRoot(() => effect(() => { const state = lensDock(); try { localStorage.setItem(KEY, JSON.stringify(state)); } catch { /* private window */ } }));
export function toggleLensDock() {
  if (!lensDock().open) { leaveMixView(); A.playlistFront(); }
  setState(x => ({ ...x, open: !x.open }));
}
export function closeLensDock() { setState(x => ({ ...x, open: false })); }
export function setLensDockEdge(edge: Edge) { setState(x => ({ ...x, edge, open: true })); }
export function setLensDockSize(edge: Edge, size: number) {
  setState(x => ({ ...x, ...(edge === 'bottom' ? { height: clamp(Math.round(size), 150, 900) } : { width: clamp(Math.round(size), 200, 1000) }) }));
}
