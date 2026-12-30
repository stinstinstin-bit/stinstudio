import { describe, expect, it } from 'vitest';
import type { Fx, Insert } from '../api/types';
import { masterLens } from './LensDock';
import { defaultLensDock, parseLensDock } from '../state/lensDock';
import { readableInk } from './fx/LensLive';

const fx = (id: number, bypass = false): Fx => ({id, type:'lens', bypass, params:{}});
const insert = (id:number, fx:Fx[]): Insert => ({id, name:'Master', color:'', vol:1, pan:0, muted:false, solo:false, fx});
describe('master Lens monitor', () => {
  it('uses only the last enabled direct master Lens and reports its exact position', () => {
    const a = fx(1), b = fx(2), c = fx(3,true);
    expect(masterLens(insert(0,[a,b,c]))).toEqual({fx:b,slot:1,total:3});
    expect(masterLens(insert(1,[b]))).toBeNull();
    expect(masterLens(insert(0,[c]))).toBeNull();
    expect(masterLens(undefined)).toBeNull();
  });
  it('restores local layout safely and rejects invalid positions and numbers', () => {
    expect(parseLensDock('bad')).toEqual(defaultLensDock());
    expect(parseLensDock('{"open":true,"edge":"bottom","width":32,"height":9999}')).toEqual({open:true,edge:'bottom',width:200,height:900});
    expect(parseLensDock('{"open":"yes","edge":"top"}')).toEqual(defaultLensDock());
  });
  it('retains suitably contrasted accents and adapts light and dark near-invisible colors', () => {
    expect(readableInk([240,80,160],[0,0,0],[255,255,255])).toEqual([240,80,160]);
    expect(readableInk([245,245,245],[255,255,255],[0,0,0])).not.toEqual([245,245,245]);
    expect(readableInk([10,10,10],[0,0,0],[0,0,0],4.5)).not.toEqual([10,10,10]);
  });
});
