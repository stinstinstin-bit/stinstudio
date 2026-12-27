// sRGB colour mixing (what the prototype did with CSS color-mix), cached.
const cache = new Map<string, string>();

function parse(hex: string): [number, number, number] {
  let h = hex.replace('#', '');
  if (h.length === 3) h = h.split('').map(c => c + c).join('');
  const n = parseInt(h.slice(0, 6), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** `pct` percent of `a` mixed with `b`. */
export function mix(a: string, pct: number, b: string): string {
  const k = a + pct + b;
  let v = cache.get(k);
  if (v) return v;
  const x = parse(a), y = parse(b), t = pct / 100;
  v = 'rgb(' + x.map((c, i) => Math.round(c * t + y[i] * (1 - t))).join(',') + ')';
  cache.set(k, v);
  return v;
}

export function alpha(hex: string, a: number): string {
  const [r, g, b] = parse(hex);
  return `rgba(${r},${g},${b},${a})`;
}

/**
 * The music's colors, the same in both themes (docs/stinstudio/look): one per family, with a paler second
 * shade where a family usually has several tracks. Black names and waves read on every one of them.
 */
export const FAMILY = { drums: '#e0a3da', bass: '#c4a9ee', melodic: '#ffc2de', vocals: '#ff8fc4', fx: '#cfc4cc' } as const;
const PALE = { melodic: '#f3a8d0', vocals: '#ffb0d4' } as const;

/** The same families as lines and names in a plot: strong enough to read on the light gray and the near-black screens. */
export const VIZ = { drums: '#b55cb0', bass: '#8c6bd3', melodic: '#d65f9b', vocals: '#ee3a93', fx: '#857c86' } as const;

/** Colors new channels of no known role cycle through: the families, told apart at a glance. */
export const CHANNEL_PALETTE: string[] = [FAMILY.melodic, FAMILY.drums, FAMILY.bass, FAMILY.vocals, PALE.melodic, PALE.vocals, FAMILY.fx];
/** The color menu's first row: the five families; the rest are one click away. */
export const SUGGESTED: string[] = Object.values(FAMILY);
/**
 * The color menu's swatches, one family that fits the look (docs/stinstudio/look/CHOSEN.md): pinks, orchids, lilacs and
 * grays of the same softness. Black waveforms and names read on each, and each has a deep twin for notes on the light
 * grid (`noteInk`). A song's older color shows beside them, and "+" picks any other.
 */
export const SWATCHES = ['#ff5fa8', FAMILY.vocals, PALE.vocals, FAMILY.melodic, '#ffd3e6', PALE.melodic, '#eba9cf',
  FAMILY.drums, '#d7b8f0', FAMILY.bass, '#b9a0ea', FAMILY.fx, '#a79ea6', '#eee8ec'];

/**
 * The colour for a new channel, given the colours already in use (rack order): the least used
 * palette colour, ties broken by palette order, never the same as the last channel's colour.
 */
export function nextChannelColor(used: readonly string[]): string {
  return nextFromPalette(CHANNEL_PALETTE, used);
}

function nextFromPalette(palette: readonly string[], used: readonly string[]): string {
  const count = new Map<string, number>();
  for (const c of used) count.set(c.toLowerCase(), (count.get(c.toLowerCase()) ?? 0) + 1);
  const last = used.length ? used[used.length - 1].toLowerCase() : null;
  let best = palette[0], bestN = Infinity;
  for (const c of palette) {
    if (palette.length > 1 && c.toLowerCase() === last) continue;
    const n = count.get(c.toLowerCase()) ?? 0;
    if (n < bestN) { best = c; bestN = n; }
  }
  return best;
}

/** Family colors keyed by instrument icon id (`INST_ICONS`): tracks, channels and takes of one role look alike. */
export const ROLE_PALETTES: Readonly<Record<string, readonly string[]>> = {
  vocal: [FAMILY.vocals, PALE.vocals], drums: [FAMILY.drums], bass: [FAMILY.bass],
  piano: [FAMILY.melodic, PALE.melodic], guitar: [FAMILY.melodic, PALE.melodic], synth: [FAMILY.melodic, PALE.melodic],
  sample: [FAMILY.melodic, PALE.melodic], other: [FAMILY.melodic, PALE.melodic], fx: [FAMILY.fx], bus: [FAMILY.fx],
};
/** The role colors of earlier versions: a song that has them keeps them (`isInRolePalette`), nothing new gets them. */
const OLD_ROLE_PALETTES: Readonly<Record<string, readonly string[]>> = {
  vocal: ['#e05a8a', '#e05263', '#d9678f', '#ec7ca3'],
  drums: ['#e8a33d', '#f07f4f', '#e0a44a', '#e8c55a'],
  bass: ['#8f6ee8', '#9a8cf0', '#7c8cf8', '#a87ce8'],
  piano: ['#4f8ef7', '#5aa9e6', '#6cc4ff'],
  guitar: ['#5fbf8a', '#72c77a', '#a3d65f'],
  synth: ['#c77ddb', '#b574e8', '#d88be3'],
  sample: ['#47b8a8', '#56c0b8', '#69c3d6'],
  fx: ['#d4c24e', '#c9d455', '#e2b84f'],
  bus: ['#8b93a1', '#7c8aa3', '#9aa3b2'],
  other: ['#4f8ef7', '#47b8a8', '#5fbf8a'],
};

/** Whether `color` already belongs to `role`'s family, today's or an earlier version's. */
export function isInRolePalette(role: string | null | undefined, color: string | null | undefined): boolean {
  if (!role || !color) return false;
  const low = color.toLowerCase();
  return !!ROLE_PALETTES[role]?.includes(low) || !!OLD_ROLE_PALETTES[role]?.includes(low);
}

/**
 * Picks the least-used shade in `role`'s colour family (never repeating the last shade when the
 * family has more than one), falling back to `nextChannelColor` when `role` is unknown.
 */
export function nextRoleColor(role: string | null | undefined, used: readonly string[]): string {
  const pal = role ? ROLE_PALETTES[role] : undefined;
  return pal?.length ? nextFromPalette(pal, used) : nextChannelColor(used);
}

function toHex(r: number, g: number, b: number): string {
  const c = (v: number) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, '0');
  return `#${c(r)}${c(g)}${c(b)}`;
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255, gn = g / 255, bn = b / 255;
  const max = Math.max(rn, gn, bn), min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0);
  else if (max === gn) h = (bn - rn) / d + 2;
  else h = (rn - gn) / d + 4;
  return [h * 60, s, l];
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const hn = (((h % 360) + 360) % 360) / 360;
  if (s <= 1e-6) { const v = Math.round(l * 255); return [v, v, v]; }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const hue2rgb = (t: number) => {
    const tn = t < 0 ? t + 1 : t > 1 ? t - 1 : t;
    if (tn < 1 / 6) return p + (q - p) * 6 * tn;
    if (tn < 1 / 2) return q;
    if (tn < 2 / 3) return p + (q - p) * (2 / 3 - tn) * 6;
    return p;
  };
  return [hue2rgb(hn + 1 / 3) * 255, hue2rgb(hn) * 255, hue2rgb(hn - 1 / 3) * 255];
}

/**
 * Smooth shortest-arc HSL gradient of `count` hex colours from `fromHex` to `toHex` (inclusive).
 * When one endpoint is achromatic (grey/black/white), it borrows the other endpoint's hue so the
 * sweep does not detour through red.
 */
export function gradientColors(fromHex: string, toHexColor: string, count: number): string[] {
  if (count <= 0) return [];
  if (count === 1) return [toHex(...parse(fromHex))];
  let [h1, s1, l1] = rgbToHsl(...parse(fromHex));
  let [h2, s2, l2] = rgbToHsl(...parse(toHexColor));
  if (s1 < 1e-3 && s2 >= 1e-3) h1 = h2;
  else if (s2 < 1e-3 && s1 >= 1e-3) h2 = h1;
  let dh = h2 - h1;
  if (dh > 180) dh -= 360;
  if (dh < -180) dh += 360;
  const out: string[] = [];
  for (let i = 0; i < count; i++) {
    const t = i / (count - 1);
    const [r, g, b] = hslToRgb(h1 + dh * t, s1 + (s2 - s1) * t, l1 + (l2 - l1) * t);
    out.push(toHex(r, g, b));
  }
  return out;
}

const inks = new Map<string, string>();
/**
 * A track's color as ink on the light grid: the same hue, deep and strong enough to read (the pale clip colors
 * are fills). `light` false gives the color back as it is: pale notes glow on the dark grid.
 */
export function noteInk(hex: string, light: boolean): string {
  if (!light || !/^#[0-9a-f]{6}$/i.test(hex)) return hex;
  let v = inks.get(hex);
  if (!v) {
    const n = parseInt(hex.slice(1), 16), r = (n >> 16) / 255, g = (n >> 8 & 255) / 255, b = (n & 255) / 255;
    const mx = Math.max(r, g, b), mn = Math.min(r, g, b), d = mx - mn, l = (mx + mn) / 2;
    const h = !d ? 0 : mx === r ? ((g - b) / d + 6) % 6 : mx === g ? (b - r) / d + 2 : (r - g) / d + 4;
    const s = !d ? 0 : d / (1 - Math.abs(2 * l - 1)), S = s < 0.15 ? s : Math.max(0.55, Math.min(0.78, s)), L = Math.min(l, 0.4);
    const f = (k: number) => { const q = (k + h * 2) % 12; return L - S * Math.min(L, 1 - L) * Math.max(-1, Math.min(q - 3, 9 - q, 1)); };
    v = '#' + [0, 8, 4].map(k => Math.round(f(k) * 255).toString(16).padStart(2, '0')).join('');
    inks.set(hex, v);
  }
  return v;
}

/**
 * An older song's color as one of the look's families, by what it was: oranges and yellows (drums) to orchid, blues and
 * purples to lilac, greens and teals to blush, reds and pinks to pink, grays to gray. A color of the look stays.
 */
export function lookColor(hex: string): string {
  const c = hex.toLowerCase();
  if (!/^#[0-9a-f]{6}$/.test(c) || SWATCHES.includes(c)) return hex;
  const n = parseInt(c.slice(1), 16), r = n >> 16, g = n >> 8 & 255, b = n & 255, mx = Math.max(r, g, b), d = mx - Math.min(r, g, b);
  if (d < 32) return FAMILY.fx;
  const h = 60 * (mx === r ? ((g - b) / d + 6) % 6 : mx === g ? (b - r) / d + 2 : (r - g) / d + 4);
  return h < 15 || h >= 320 ? FAMILY.vocals : h < 75 ? FAMILY.drums : h < 190 ? FAMILY.melodic : h < 285 ? FAMILY.bass : FAMILY.drums;
}
