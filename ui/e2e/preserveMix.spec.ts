import { test,expect,engine,MOD } from './fixtures';
test('mixer offers gentle review before edits, optional house mastering, and one-step undo',async({app})=>{
  const before=await engine(app);
  await app.evaluate(async paths=>{
    const m=(window as any).__waveMock;
    const {newFx}=await import(/* @vite-ignore */ paths[0]);
    const st=await m.getState(),cat=await m.fxCatalog();
    const [a,b]=st.project.inserts.filter((i:any)=>i.id!==0).slice(0,2);
    const fx=newFx(cat,st.project.nextId,'eq',st.project.bpm);
    fx.key=b.id;fx.bands=[{on:true,type:'peak',f:350,g:0,q:1,place:'stereo',dynamic:{range:-2.6,thr:-20}}];
    const real=m.mixAssist.bind(m);
    m.mixAssist=async(cmd:string,args:any)=>{
      if(cmd!=='auto_mix'||!args.preview)return real(cmd,args);
      const now=await m.getState();return {baseRevision:now.revision,projectAt:now.replacedAt,ops:[{op:'putFx',insertId:a.id,fx}],fixed:[{masker:a.name,protect:b.name,lo:280,hi:440,maxDb:2.6}],levelled:[],lowCut:[]};
    };
  },['/src/lib/presets.ts']);
  const button=app.locator('.mvauto').first();
  await expect(button).toBeVisible();await button.click();
  await expect(app.getByRole('menuitem',{name:'House mix + master',exact:true})).toBeVisible();
  await app.getByRole('menuitem',{name:'Preserve my mix',exact:true}).click();
  await expect(app.getByText('Review mix changes',{exact:true})).toBeVisible();
  await expect(app.getByText(/≤2\.6 dB.*280–440 Hz/)).toBeVisible();
  expect((await engine(app)).project).toEqual(before.project);
  await app.getByRole('menuitem',{name:'Cancel',exact:true}).click();
  expect((await engine(app)).project).toEqual(before.project);
  await button.click();await app.getByRole('menuitem',{name:'Preserve my mix',exact:true}).click();
  await app.getByRole('menuitem',{name:'Apply cleanup',exact:true}).click();
  await expect.poll(async()=> (await engine(app)).project.inserts.flatMap(i=>i.fx).length).toBe(before.project.inserts.flatMap(i=>i.fx).length+1);
  const after=await engine(app);expect(after.project.clips).toEqual(before.project.clips);expect(after.project.inserts[0]).toEqual(before.project.inserts[0]);expect(after.project.inserts.map(i=>i.vol)).toEqual(before.project.inserts.map(i=>i.vol));
  await app.keyboard.press(`${MOD}+z`);
  await expect.poll(async()=> (await engine(app)).project.inserts).toEqual(before.project.inserts);
});
