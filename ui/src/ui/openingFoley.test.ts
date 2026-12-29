import { describe,it,expect } from 'vitest';
import { FOLEY_RATE,renderOpeningCue,type OpeningCue } from './openingFoley';
const ids:OpeningCue[]=['dark','burnt','afterdark','lime','cobalt','cherry','light','candy','press','gold','room'];
describe('original record-shop Foley',()=>{
  it('renders eleven deterministic stereo, finite, distinct, non-silent and click-free samples',()=>{
    const signatures=new Set<string>();
    for(const id of ids){
      const [l,r]=renderOpeningCue(id),[l2,r2]=renderOpeningCue(id);
      expect(l).toEqual(l2);expect(r).toEqual(r2);expect(l.length).toBe(Math.round(FOLEY_RATE*(id==='room'?12:1.12)));
      let peak=0,sum=0,stereo=0;const sig=[];
      for(let i=0;i<l.length;i++){
        peak=Math.max(peak,Math.abs(l[i]),Math.abs(r[i]));sum+=l[i]*l[i]+r[i]*r[i];stereo+=Math.abs(l[i]-r[i]);
        if(i%137===0)sig.push(l[i].toFixed(5));
      }
      expect(Number.isFinite(sum)).toBe(true);expect(peak).toBeGreaterThan(.01);expect(peak).toBeLessThanOrEqual(id==='room'?.096:.361);
      expect(Math.sqrt(sum/(2*l.length))).toBeGreaterThan(.001);expect(stereo).toBeGreaterThan(1);
      expect(Math.abs(l[0])).toBe(0);expect(Math.abs(r[r.length-1])).toBe(0);
      signatures.add(sig.join(','));
    }
    expect(signatures.size).toBe(ids.length);
  });
});
