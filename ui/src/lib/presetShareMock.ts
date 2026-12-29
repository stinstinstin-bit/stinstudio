// Browser-demo parity only. The native Rust importer is the real security boundary.
import type { Catalog, Fx, FxKind, EqBand } from '../api/types';
const allowed = new Set<FxKind>(['deess','lyric','fet','eq','sat','limit','chorus','delay','reverb','comp','tune','gate','denoise','stereo']);
const clean = (f: Fx, cat: Catalog): Fx => {
  if (!allowed.has(f.type) || !cat.types[f.type]) throw new Error('This effect cannot be shared.');
  const defs = new Map(cat.types[f.type]!.params.map(d=>[d.id,d]));
  const params:Record<string,number> = {};
  for (const [k,v] of Object.entries(f.params)) {
    const d = defs.get(k); if (!d || typeof v !== 'number' || !Number.isFinite(v) || v < d.min || v > d.max || (d.options != null && !Number.isInteger(v))) throw new Error('Invalid preset parameter: ' + k);
    params[k] = v;
  }
  if (typeof f.bypass !== 'boolean' || (f.mix != null && (!Number.isFinite(f.mix) || f.mix < 0 || f.mix > 1))) throw new Error('Invalid effect state.');
  let bands: EqBand[] | undefined;
  if (f.type === 'eq') {
    if (!Array.isArray(f.bands) || f.bands.length > 24) throw new Error('Invalid EQ bands.');
    bands = f.bands.map(b => {
      if (typeof b.on !== 'boolean' || !['lowcut','lowshelf','peak','highshelf','highcut','notch','bandpass','tilt'].includes(b.type) ||
         !((b.f >= 10 && b.f <= 22000) && (b.g >= -30 && b.g <= 30) && (b.q >= .025 && b.q <= 40))) throw new Error('Invalid EQ band.');
      if (b.slope != null && ![12,24,36,48].includes(b.slope)) throw new Error('Invalid EQ slope.');
      if (b.place != null && !['stereo','left','right','mid','side'].includes(b.place)) throw new Error('Invalid EQ placement.');
      if (b.dynamic != null && !(b.dynamic.range >= -30 && b.dynamic.range <= 30 && b.dynamic.thr >= -80 && b.dynamic.thr <= 0)) throw new Error('Invalid dynamic EQ.');
      return {on:b.on,type:b.type,f:b.f,g:b.g,q:b.q,slope:b.slope??12,place:b.place??'stereo',...(b.dynamic ? {dynamic:{range:b.dynamic.range,thr:b.dynamic.thr}}:{})};
    });
  } else if (f.bands != null) throw new Error('Only EQ has bands.');
  if (['plugin','maps','key','listen','original','morph','curve','rack'].some(k => k in f)) throw new Error('Unsupported preset metadata.');
  return {id:0,type:f.type,bypass:f.bypass,mix:f.mix??1,preset:null,params,...(bands ? {bands}: {})};
};
export function mockShare(name: string, fx: Fx[], cat: Catalog): string {
  if (!fx.length || fx.length > 16) throw new Error('A share code must have 1–16 supported effects.');
  const code = JSON.stringify({format:'stinstudio-preset',version:1,name,fx:fx.map(f=>clean(f,cat))});
  if (new TextEncoder().encode(code).length > 65536) throw new Error('Share code too large.');
  return code;
}
export function mockReceive(code: string, cat: Catalog): {name:string;fx:Fx[]} {
  if (new TextEncoder().encode(code).length > 65536) throw new Error('Share code too large.');
  let value: any;
  try { value = JSON.parse(code); } catch { throw new Error('Invalid share code.'); }
  if (!value || typeof value !== 'object' || Object.keys(value).some(k=>!['format','version','name','fx'].includes(k)) ||
    value.format !== 'stinstudio-preset' || value.version !== 1 || typeof value.name !== 'string' ||
    !Array.isArray(value.fx) || !value.fx.length || value.fx.length > 16) throw new Error('Invalid share code.');
  for (const f of value.fx) {
    if (!f || typeof f !== 'object' || Object.keys(f).some(k=>!['id','type','bypass','mix','preset','params','bands'].includes(k)) ||
        f.id !== 0 || f.preset !== null || !f.params || typeof f.params !== 'object' || Array.isArray(f.params)) throw new Error('Unsupported preset metadata.');
  }
  return {name:value.name,fx:value.fx.map((f:Fx)=>clean(f,cat))};
}
