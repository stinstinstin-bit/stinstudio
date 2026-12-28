// The live background: a sky of small stars that drifts, and breathes with the song. Three strengths: `quiet` behind the
// start screen, the sidebar and the transport; `stage` behind the live screen; `visual` for View > Visuals, where the
// stars fly and the song draws a ring. It never costs the music: sound runs on its own thread, this draws at most 30
// times a second, thins itself out when a drawing takes long, and rests when the computer is busy, the
// window is hidden, nothing plays and nothing moves, or the system asks for less motion.
import { prefs } from '../state/prefs';
import { tele } from '../state/telemetry';
import { Show } from 'solid-js';
import { onCleanup, onMount } from '../lib/reactive';
import { addFrameTask, fitCanvas } from './frameLoop';
import { FAMILY, skin } from '../lib/color';
import { rgba, T, theme } from './theme';

export type SkyMode = 'quiet' | 'stage' | 'visual';
const LILAC = FAMILY.bass, RING = 180;

/** What the song does now, 0..1: how loud it is, and a kick that fades. */
export class Pulse {
  level = 0; kick = 0; private slow = 0;
  step(peak: number, dt: number) {
    const p = Math.min(1, Math.max(0, peak));
    this.level += (p - this.level) * Math.min(1, dt * (p > this.level ? 18 : 4));
    if (p > this.slow * 1.25 + 0.06) this.kick = Math.max(this.kick, Math.min(1, (p - this.slow) * 2));
    this.slow += (p - this.slow) * Math.min(1, dt * 6);
    this.kick *= Math.exp(-dt * 5);
  }
}
/** How many stars a surface of `w` × `h` gets. */
export const starCount = (mode: SkyMode, w: number, h: number) => Math.round(Math.min(mode === 'visual' ? 320 : mode === 'stage' ? 130 : 70, w * h / (mode === 'visual' ? 4500 : 9000)));

interface Star { x: number; y: number; z: number; r: number; t: number; hue: number; four: boolean }
const star = (): Star => ({ x: Math.random(), y: Math.random(), z: 0.25 + Math.random() * 0.75, r: 0.5 + Math.random() ** 3 * 1.7, t: Math.random() * 6.28, hue: Math.random(), four: Math.random() < 0.13 });

/** One four-pointed star, `r` from its middle to a point. */
function sparkle(g: CanvasRenderingContext2D, x: number, y: number, r: number) {
  const k = r * 0.16;
  g.moveTo(x, y - r); g.quadraticCurveTo(x + k, y - k, x + r, y); g.quadraticCurveTo(x + k, y + k, x, y + r);
  g.quadraticCurveTo(x - k, y + k, x - r, y); g.quadraticCurveTo(x - k, y - k, x, y - r);
}

/** The screens that lie over the whole studio: under them the quiet skies rest. */
let covers = 0;

const calm = typeof matchMedia === 'function' ? matchMedia('(prefers-reduced-motion: reduce)') : null;

function SkyCanvas(p: { mode: SkyMode }) {
  let cv!: HTMLCanvasElement;
  onMount(() => {
    const pulse = new Pulse(), ring = new Float32Array(RING);
    let stars: Star[] = [], share = 1, cost = 0, last = 0, drawn = '', head = 0, spin = 0;
    if (p.mode !== 'quiet') { covers++; onCleanup(() => { covers--; }); }
    onCleanup(addFrameTask(now => {
      if (document.hidden || (p.mode === 'quiet' && covers)) return;
      const f = tele.frame, busy = f.cpu > 0.8, dt = Math.min(0.1, (now - last) / 1000);
      if (now - last < (busy ? 200 : p.mode === 'quiet' && !(f.playing || f.patBeat >= 0) ? 200 : 32)) return;
      const visual = p.mode === 'visual', W = cv.clientWidth, H = cv.clientHeight; if (!W || !H) return;
      last = now;
      const m = f.ins.get(0), playing = f.playing || f.patBeat >= 0;
      pulse.step(playing && m ? Math.max(m.l, m.r) : 0, dt);
      const want = Math.round(starCount(p.mode, W, H) * share);
      while (stars.length < want) stars.push(star());
      if (stars.length > want) stars.length = want;
      // less motion asked for: one still picture, again only when its size or the theme changes
      const key = `${W}x${H}:${theme.epoch}:${want}`;
      if (calm?.matches && key === drawn) return;
      // nothing is heard: the sidebar's sky stands still; while recording nothing moves beside the words
      if (p.mode === 'quiet' && key === drawn && ((!playing && pulse.level < 0.01) || f.recording)) return;
      drawn = key;
      const t0 = performance.now();
      // a whole screen of glow needs no more than 3 million points
      if (visual) { const q = Math.min(devicePixelRatio || 1, 1.5, Math.sqrt(3e6 / (W * H))), w = Math.round(W * q), h = Math.round(H * q); if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; } } else fitCanvas(cv, W, H);
      const g = cv.getContext('2d')!, d = cv.width / W;
      g.setTransform(d, 0, 0, d, 0, 0); g.clearRect(0, 0, W, H);
      const loud = pulse.level, kick = pulse.kick, dim = theme.light ? 0.5 : 0.75, base = p.mode === 'quiet' ? 0.3 : 0.55;
      const inks = [theme.light ? T.fg6 : T.fgHi, T.curve, skin(LILAC)], move = calm?.matches ? 0 : 1;
      for (let c = 0; c < 3; c++) {
        g.fillStyle = inks[c];
        for (const s of stars) {
          if ((s.hue < 0.55 ? 0 : s.hue < 0.82 ? 1 : 2) !== c) continue;
          s.t += dt * (0.6 + s.z);
          if (visual) { // outwards from the middle, faster with the song
            const vx = s.x - 0.5, vy = s.y - 0.5, v = move * dt * (0.05 + loud * 0.5 + kick * 0.7) * s.z;
            s.x += vx * v; s.y += vy * v;
            if (s.x < -0.02 || s.x > 1.02 || s.y < -0.02 || s.y > 1.02) { const a = Math.random() * 6.28, q = 0.03 + Math.random() * 0.12; s.x = 0.5 + Math.cos(a) * q; s.y = 0.5 + Math.sin(a) * q; }
          } else {
            s.y -= move * dt * 0.006 * s.z * (1 + loud * 2.5); s.x += move * dt * 0.002 * s.z;
            if (s.y < -0.02) { s.y = 1.02; s.x = Math.random(); }
            if (s.x > 1.02) s.x = -0.02;
          }
          const far = visual ? Math.min(1, Math.hypot(s.x - 0.5, s.y - 0.5) * 2.4) : 1;
          g.globalAlpha = Math.max(0, Math.min(1, dim * far * (base + 0.35 * Math.sin(s.t) * s.z + kick * 0.6 + loud * 0.25))) * (0.4 + 0.6 * s.z);
          if (g.globalAlpha < 0.02) continue;
          const r = s.r * (1 + kick * 0.7) * (visual ? 0.6 + far : 1);
          g.beginPath();
          if (s.four) sparkle(g, s.x * W, s.y * H, r * 3.4); else g.arc(s.x * W, s.y * H, r * 0.75, 0, 6.29);
          g.fill();
        }
      }
      if (visual) {
        head = (head + 1) % RING; ring[head] = loud; spin += move * dt * 0.15;
        const R = Math.min(W, H) * (0.17 + 0.03 * kick), cx = W / 2, cy = H / 2;
        const glow = g.createRadialGradient(cx, cy, R * 0.3, cx, cy, R * 2.4);
        g.globalAlpha = 0.1 + 0.35 * loud + 0.25 * kick; glow.addColorStop(0, T.curve); glow.addColorStop(1, rgba(T.curve, 0));
        g.fillStyle = glow; g.fillRect(cx - R * 2.4, cy - R * 2.4, R * 4.8, R * 4.8);
        for (const [ink, k, a] of [[skin(LILAC), 1.1, 0.35], [T.curve, 1, 1]] as const) {
          // the last seconds, mirrored so the ring closes, rounded through the middles between its points
          const at = (i: number): [number, number] => {
            const j = (i %= RING) <= RING / 2 ? i : RING - i, h = (n: number) => ring[(head - Math.min(n, RING - 1) + RING) % RING];
            const v = (h(j) + 2 * h(j + 1) + 3 * h(j + 2) + 2 * h(j + 3) + h(j + 4)) / 9, q = R * k + v * R * 0.55 * (1 - j / RING), w = i / RING * 6.2832 + spin;
            return [cx + Math.cos(w) * q, cy + Math.sin(w) * q];
          };
          g.beginPath();
          for (let i = 0, a = at(0); i <= RING; i++) {
            const b = at(i + 1), mx = (a[0] + b[0]) / 2, my = (a[1] + b[1]) / 2;
            if (i) g.quadraticCurveTo(a[0], a[1], mx, my); else g.moveTo(mx, my);
            a = b;
          }
          g.closePath(); g.globalAlpha = a; g.strokeStyle = ink; g.lineWidth = (k > 1 ? 1 : 2) + kick * 2; g.lineJoin = 'round'; g.stroke();
        }
      }
      g.globalAlpha = 1;
      // a drawing that takes long loses stars until it does not
      cost += (performance.now() - t0 - cost) * 0.1;
      if (cost > (visual ? 6 : 2)) share = Math.max(0.25, share * 0.97); else if (cost < 1 && share < 1) share = Math.min(1, share * 1.01);
    }));
  });
  return <canvas ref={cv} class="sky" data-sky={p.mode} aria-hidden="true" />;
}

/** The sky as the first child of a surface; it lies over the surface's own color and under everything on it. */
export function Sky(p: { mode: SkyMode }) {
  return <Show when={p.mode === 'visual' || prefs().liveSky}><SkyCanvas mode={p.mode} /></Show>;
}
