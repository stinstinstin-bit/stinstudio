import { afterEach, describe, expect, it } from 'vitest';
import { stencil, wash } from './print';
import { mix, noteInk, previewInk, setShades, skin, SWATCHES, VIZ, FAMILY } from '../lib/color';
import { THEMES, setTheme, T } from './theme';

const lum = (h: string) => { const c = [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255).map(v => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)); return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; };
const ratio = (a: string, b: string) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
afterEach(() => setShades(null));

describe('cutout looks', () => {
  for (const th of THEMES.filter(x => x.cut)) it(`${th.id}: words read, and every color of a song has a shade of its own`, () => {
    for (const bg of [th.t.bg1, th.t.bg3, th.t.bg6, th.t.bg7]) for (const fg of [th.t.fg, th.t.fg3, th.t.fg4, th.t.blue, th.t.red]) expect(ratio(fg, bg), `${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5);
    const s = th.cut!.shades;
    expect(ratio(th.cut!.ink, th.cut!.fill)).toBeGreaterThanOrEqual(4.5);
    for (const c of SWATCHES) { expect(s[c.toLowerCase()], c).toMatch(/^#[0-9a-f]{6}$/); expect(ratio(th.t.clipText, s[c.toLowerCase()]), c).toBeGreaterThanOrEqual(4.5); }
    for (const c of Object.values(VIZ)) expect(ratio(s[c.toLowerCase()], th.t.viz), c).toBeGreaterThanOrEqual(3);
    setShades(s);
    for (const c of SWATCHES) expect(ratio(previewInk(c, th.light), th.t.viz), c).toBeGreaterThanOrEqual(3);
    // painting twice changes nothing
    for (const v of Object.values(s)) expect(s[v]).toBeUndefined();
  });
  it('Black Wax factory colors use pink ink without rewriting custom track colors or leaking into other editions', () => {
    const th=THEMES.find(x=>x.id==='dark')!;
    expect(th.cut).toBeUndefined();
    setTheme('dark');
    for (const c of SWATCHES) {
      const mapped=skin(c);expect(mapped).toBe(th.displayShades![c]);expect(ratio(mapped,th.t.grid),c).toBeGreaterThanOrEqual(3);expect(skin(mapped)).toBe(mapped);
    }
    expect(skin('#123456')).toBe('#123456');
    setTheme('light');expect(skin('#c4a9ee')).toBe(THEMES[0].displayShades!['#c4a9ee']);
  });
  it('24K uses warm metallic stock and no green factory role ink', () => {
    const th=THEMES.find(x=>x.id==='gold')!;
    for (const hex of Object.values(th.cut!.shades)) {
      const [r,g,b]=[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16));
      expect(g > r + 12 && g > b + 12,hex).toBe(false);
    }
  });
  it('White Label uses legible preview ink on silver stock', () => {
    const th=THEMES.find(x=>x.id==='light')!;
    setShades(null);
    for (const c of SWATCHES) expect(ratio(previewInk(c,true),th.t.viz),c).toBeGreaterThanOrEqual(3);
  });
  it('repaints a swatch on screen, leaves a color picked by hand, and goes back', () => {
    const before = mix('#ff8fc4', 50, '#000000');
    setShades(THEMES.find(x => x.id === 'burnt')!.cut!.shades);
    expect(skin('#FF8FC4')).toBe('#f4cfa0'); expect(skin('#ff8fc42e')).toBe('#f4cfa02e'); expect(skin('#123456')).toBe('#123456'); expect(skin('var(--fg)')).toBe('var(--fg)');
    expect(mix('#ff8fc4', 50, '#000000')).not.toBe(before);
    setShades(null);
    expect(skin('#ff8fc4')).toBe('#ff8fc4'); expect(mix('#ff8fc4', 50, '#000000')).toBe(before);
  });
  it('all edition family notes retain strong separation from actual alternating arrangement lanes', () => {
    for (const th of THEMES) {
      setTheme(th.id);
      for (const c of Object.values(FAMILY)) {
        const ink=noteInk(c,th.light);
        for (const backdrop of [T.grid,T.laneAlt]) expect(ratio(ink,backdrop),th.id+' '+c).toBeGreaterThanOrEqual(3);
      }
      expect(new Set(Object.values(FAMILY).map(c=>noteInk(c,th.light))).size,th.id).toBe(5);
      expect(T.gridBar).not.toBe(T.gridBeat);expect(T.grid).not.toBe(T.laneAlt);
    }
  });
  it('the print repeats without a seam', () => { for (let i = 0; i < 256; i += 17) { expect(wash(256, i, 16, 7)).toBeCloseTo(wash(0, i, 16, 7), 9); expect(wash(i, 256, 64, 11)).toBeCloseTo(wash(i, 0, 64, 11), 9); } });
  it('a photo becomes two tones: dark solid, light gone, a lone speck dropped', () => {
    const w = 20, px = new Uint8ClampedArray(w * w * 4).fill(255);
    const dark = (x: number, y: number) => px.fill(20, (y * w + x) * 4, (y * w + x) * 4 + 3);
    for (let y = 0; y < w; y++) for (let x = 0; x < 9; x++) dark(x, y);
    dark(15, 10);
    const o = stencil(px, w, w), a = (x: number, y: number) => o[(y * w + x) * 4 + 3];
    expect([a(3, 10), a(15, 10), a(18, 3)]).toEqual([255, 0, 0]);
  });
});
