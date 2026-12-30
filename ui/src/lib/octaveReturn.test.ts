import { describe,it,expect } from 'vitest';
import { mockCatalog, sketchProject } from '../api/mockData';
import { applyAll } from './applyOps';
import { octaveReturnPlan } from './octaveReturn';
describe('octave-up wet reverb send',()=>{
  const cat=mockCatalog();
  it('adds the exact wet-only two-effect return and preserves every original lead setting',()=>{
    const p=sketchProject(cat), lead=p.inserts[1], unrelated=p.inserts[2];
    let id=p.nextId+100;
    const plan=octaveReturnPlan(p,cat,lead.id,()=>id++);
    const after=applyAll(p,plan.ops,cat);
    const source=after.inserts.find(m=>m.id===lead.id)!;
    const bus=after.inserts.find(m=>m.id===plan.returnId)!;
    expect({...source,sends:lead.sends}).toEqual(lead);
    expect(after.inserts.find(m=>m.id===unrelated.id)).toEqual(unrelated);
    expect(source.sends!.at(-1)).toEqual({to:bus.id,gain:.22});
    expect(bus.master).toBe(true);
    expect(bus.fx.map(f=>f.type)).toEqual(['lyric','reverb']);
    expect(bus.fx[0].params).toMatchObject({mode:2,'voice.pitch':12,'voice.link':1,mix:100,'voice.harmony':0});
    expect(bus.fx[1].params).toMatchObject({mix:100,size:1.8,pre:32,lo:260,hi:7800,duck:3});
    expect(p.inserts).not.toContainEqual(bus);
    expect(()=>octaveReturnPlan(after,cat,lead.id,()=>id++)).toThrow('already');
  });
  it('rejects master and a lead with no dry destination',()=>{
    const p=sketchProject(cat);let id=9000;
    expect(()=>octaveReturnPlan(p,cat,0,()=>id++)).toThrow('non-master');
    const m=p.inserts[1];m.master=false;m.sends=[];
    expect(()=>octaveReturnPlan(p,cat,m.id,()=>id++)).toThrow('dry destination');
  });
});
