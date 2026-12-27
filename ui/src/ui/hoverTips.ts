// "Hover help" switched off (Settings): no control shows its tip. Tips are plain `title`s, which the
// browser draws itself, so while the switch is off the titles under the pointer are taken away and
// given back as it moves on: screen readers and everything else still find them in place.
interface Kept { put: () => void; el: Element }
let kept: Kept[] = [];
let off = false;

/** The elements the pointer is on, from `el` to the page. */
const chain = (el: Element | null) => { const out: Element[] = []; for (; el; el = el.parentElement) out.push(el); return out; };

function strip(target: EventTarget | null) {
  const over = target instanceof Element ? chain(target) : [];
  kept = kept.filter(k => { if (over.includes(k.el)) return true; k.put(); return false; });
  for (const el of over) {
    const tip = el.getAttribute('title');
    if (tip) {
      // a tip that changed under the pointer replaces the one kept before
      kept = kept.filter(k => k.el !== el);
      kept.push({ el, put: () => { if (!el.hasAttribute('title')) el.setAttribute('title', tip); } });
      el.removeAttribute('title');
    }
    // a drawing's tip is a <title> inside it
    const inner = el instanceof SVGElement ? [...el.children].find(c => c.tagName.toLowerCase() === 'title')?.firstChild : null;
    if (inner instanceof Text && inner.data) {
      const text = inner.data;
      kept.push({ el, put: () => { if (!inner.data) inner.data = text; } });
      inner.data = '';
    }
  }
}
const onMove = (e: Event) => strip(e.target);
const onLeave = () => strip(null);

/** Turn the tips on or off for this window. */
export function setHoverTips(on: boolean) {
  if (on === !off || typeof document === 'undefined') return;
  off = !on;
  const act = off ? 'addEventListener' : 'removeEventListener';
  document[act]('pointerover', onMove, true);
  document[act]('pointermove', onMove, true);
  document.documentElement[act]('pointerleave', onLeave);
  if (on) strip(null);
}
