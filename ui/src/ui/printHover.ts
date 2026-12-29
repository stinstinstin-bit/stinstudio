// Pointer-local hover decoration only. No animation timer or global mouse listener.
import { cutLook } from './theme';

const hovered = new WeakMap<HTMLElement, { rect: DOMRect; x: number; y: number }>();
export function printEnter(e: PointerEvent & { currentTarget: HTMLElement }) {
  const el = e.currentTarget;
  if (e.pointerType !== 'mouse' || !cutLook() || window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches) return;
  hovered.set(el, {rect: el.getBoundingClientRect(), x: 0, y: 0});
}
export function printMove(e: PointerEvent & { currentTarget: HTMLElement }) {
  const el = e.currentTarget, h = hovered.get(el);
  if (!h || !h.rect.width || !h.rect.height) return;
  const x = Math.round(Math.max(-3, Math.min(3, (e.clientX - h.rect.left) / h.rect.width * 6 - 3)));
  const y = Math.round(Math.max(-2, Math.min(2, (e.clientY - h.rect.top) / h.rect.height * 4 - 2)));
  if (x !== h.x) { el.style.setProperty('--ink-x', x + 'px'); h.x = x; }
  if (y !== h.y) { el.style.setProperty('--ink-y', y + 'px'); h.y = y; }
}
export function printLeave(e: PointerEvent & { currentTarget: HTMLElement }) {
  const el = e.currentTarget;
  if (!hovered.delete(el)) return;
  el.style.removeProperty('--ink-x'); el.style.removeProperty('--ink-y');
}
