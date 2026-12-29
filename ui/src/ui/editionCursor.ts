import type { ThemeDef } from './theme';

// Static PNGs get embedded in the frontend; no external URL, pointer listener,
// synthetic overlay, asynchronous canvas, or dependency on SVG cursor support.
const assets = import.meta.glob<string>('../assets/edition-cursors/*.png', { eager: true, import: 'default', query: '?inline' });
export const CURSOR_HOTSPOT = '4 4';
export function editionCursors(def: Pick<ThemeDef, 'id'>): { normal: string; pointer: string } {
  const asset = (role: 'normal' | 'pointer') => {
    const url = assets[`../assets/edition-cursors/${def.id}-${role}.png`];
    const fallback = role === 'normal' ? 'default' : 'pointer';
    return url ? `url("${url}") ${CURSOR_HOTSPOT}, ${fallback}` : fallback;
  };
  return { normal: asset('normal'), pointer: asset('pointer') };
}
/** Preserve text selection, native drag/resize, drawing and precision modes.
 * A plain arrow and a click both use the same edition-specific native PNG. */
export function editionCursorStyle(mode: string): string {
  return mode === 'default' ? 'var(--edition-cursor, default)' :
    mode === 'pointer' ? 'var(--edition-pointer, pointer)' : mode;
}
