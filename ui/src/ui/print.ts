// The cutout looks' print texture and the two-tone photo: made here, on this computer, from numbers alone.

/** Repeats exactly every 256 px: the four corners around a point come from a small wrapped grid of random values. */
export function wash(x: number, y: number, cells: number, seed: number): number {
  const at = (i: number, j: number) => { let h = (((i % cells) + cells) % cells) * 374761393 + (((j % cells) + cells) % cells) * 668265263 + seed * 69069; h = Math.imul(h ^ (h >>> 13), 1274126177); return ((h ^ (h >>> 16)) >>> 0) / 4294967295; };
  const u = x * cells / 256, v = y * cells / 256, i = Math.floor(u), j = Math.floor(v), s = (t: number) => t * t * (3 - 2 * t), a = s(u - i), b = s(v - j);
  return (at(i, j) * (1 - a) + at(i + 1, j) * a) * (1 - b) + (at(i, j + 1) * (1 - a) + at(i + 1, j + 1) * a) * b;
}
const tiles = new Map<string, [string, string]>();
/** [ink wash, halftone dots] as CSS images, made once per ink (#rrggbb). */
export function printTiles(ink: string): [string, string] {
  const have = tiles.get(ink), n = parseInt(ink.slice(1), 16);
  if (have) return have;
  const cv = document.createElement('canvas'); cv.width = cv.height = 256;
  let g: CanvasRenderingContext2D | null = null;
  try { g = cv.getContext('2d'); } catch { /* no canvas */ }
  if (!g?.createImageData) return ['none', 'none'];
  const im = g.createImageData(256, 256);
  for (let y = 0; y < 256; y++) for (let x = 0; x < 256; x++) {
    const v = wash(x, y, 16, 7) * 0.65 + wash(x, y, 64, 11) * 0.35, k = (y * 256 + x) * 4;
    im.data[k] = n >> 16; im.data[k + 1] = n >> 8 & 255; im.data[k + 2] = n & 255; im.data[k + 3] = Math.max(0, v - 0.4) * 20;
  }
  g.putImageData(im, 0, 0);
  const a = `url(${cv.toDataURL()})`;
  g.clearRect(0, 0, 256, 256); g.fillStyle = ink;
  for (let j = 0; j < 32; j++) for (let i = 0; i < 32; i++) {
    const x = i * 8 + (j % 2 ? 4 : 0) + 2, y = j * 8 + 4;
    g.globalAlpha = 0.5; g.beginPath(); g.arc(x, y, 0.7 + wash(x, y, 8, 3) * 1.1, 0, 6.2832); g.fill();
  }
  const made: [string, string] = [a, `url(${cv.toDataURL()})`];
  tiles.set(ink, made);
  return made;
}

/**
 * A photo as a stencil: light parts gone, dark parts solid (alpha), so a look prints it in its own ink. Levels are
 * stretched between the photo's 5% darkest and lightest, softened a little, cut at `cut`; lone specks are dropped.
 */
export function stencil(px: Uint8ClampedArray, w: number, h: number, cut = 0.52): Uint8ClampedArray {
  const n = w * h, l = new Float32Array(n), out = new Uint8ClampedArray(n * 4);
  for (let i = 0; i < n; i++) l[i] = 0.2126 * px[i * 4] + 0.7152 * px[i * 4 + 1] + 0.0722 * px[i * 4 + 2];
  const s = Float32Array.from(l).sort(), lo = s[Math.floor(n * 0.05)], hi = s[Math.floor(n * 0.95)], r = Math.max(1, hi - lo), on = new Uint8Array(n);
  const at = (x: number, y: number) => l[Math.min(h - 1, Math.max(0, y)) * w + Math.min(w - 1, Math.max(0, x))];
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    let v = at(x, y) * 4 + (at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1)) * 2 + at(x - 1, y - 1) + at(x + 1, y - 1) + at(x - 1, y + 1) + at(x + 1, y + 1);
    v = (v / 16 - lo) / r; on[y * w + x] = v < cut && px[(y * w + x) * 4 + 3] > 127 ? 1 : 0;
  }
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    let c = 0;
    for (let b = -1; b < 2; b++) for (let a = -1; a < 2; a++) if (x + a >= 0 && x + a < w && y + b >= 0 && y + b < h) c += on[(y + b) * w + x + a];
    out[(y * w + x) * 4 + 3] = c >= 5 ? 255 : 0;
  }
  return out;
}
