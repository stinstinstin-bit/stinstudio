// Browser UX only: the supplied data packet is a deterministic fixture; native Lens is the audio source.
import {engine, expect, pollEngine,test} from './fixtures';
test('dock actual master Lens next to the arrangement and notes without implicit project edits',async({app})=>{
  const project0=await engine(app);
  const master0=project0.project.inserts.find(x=>x.id===0)!;
  await app.getByRole('button',{name:'Lens monitor',exact:true}).click();
  const dock=app.locator('[data-lens-dock]');
  await expect(dock).toBeVisible();
  expect((await engine(app)).project.inserts.find(x=>x.id===0)!.fx).toEqual(master0.fx);
  const add=dock.getByRole('button',{name:'Add Lens to master',exact:true});
  if(await add.isVisible()){
    await add.click();
    await pollEngine(app,s=>s.project.inserts.find(x=>x.id===0)!.fx.length).toBe(master0.fx.length+1);
  }
  const master=(await engine(app)).project.inserts.find(x=>x.id===0)!;
  const lens=master.fx.filter(f=>f.type==='lens'&&!f.bypass).at(-1)!;
  expect(lens).toBeTruthy();
  await expect(dock.getByRole('status')).toContainText('Waiting for audio');
  await app.evaluate((id)=>{
    const mock=(window as any).__waveMock;
    mock.lensVisual=async(fxId:number,epoch?:number,after?:number)=>{
      if(fxId!==id) return null;
      const scope=new Uint8Array(1024*8), d=new DataView(scope.buffer);
      for(let i=0;i<1024;i++){d.setFloat32(i*8,.6*Math.sin(i*.045),true);d.setFloat32(i*8+4,.4*Math.cos(i*.071),true);}
      const cols=epoch===undefined?64:0, hist=new Uint8Array(cols*512);
      for(let j=0;j<cols;j++)for(let k=0;k<512;k++)hist[j*512+k]=Math.max(0,225-8*Math.abs(k-(180+j*2)));
      const enc=(b:Uint8Array)=>btoa(Array.from(b,x=>String.fromCharCode(x)).join(''));
      return {epoch:1,written:64,reset:after===undefined,columns:cols,bands:512,history:enc(hist),columnSeconds:1024/48000,lowHz:20,highHz:20000,scope:enc(scope),scopeCount:1024,sampleRate:48000,k:[-10,-12]};
    };
  },lens.id);
  await expect(dock.getByRole('status')).toContainText('Measured audio');
  await expect(dock.locator('canvas[aria-label="Live stereo waveform"]')).toBeVisible();
  await expect(dock.locator('canvas[aria-label="Scrolling measured spectrogram"]')).toBeVisible();
  await expect(dock).toContainText('pre-EQ / pre-fader');
  await dock.getByRole('button',{name:'Dock notes'}).click();
  await expect(app.locator('.rollwin.docked')).toBeVisible();
  await expect(app.locator('.workrow')).toBeVisible();
  const pos=dock.getByRole('combobox',{name:'Lens dock position'});
  await pos.selectOption('left');
  await expect(dock).toHaveAttribute('data-lens-dock','left');
  await pos.selectOption('bottom');
  await expect(dock).toHaveAttribute('data-lens-dock','bottom');
  await dock.getByRole('button',{name:'Dock notes'}).click();
  await expect(dock.getByRole('status')).toContainText('Measured audio');
  const before=(await dock.boundingBox())!.height;
  await app.getByRole('separator',{name:'Resize Lens monitor'}).press('Shift+ArrowUp');
  await expect.poll(async()=>(await dock.boundingBox())!.height).toBeGreaterThan(before);
  if(process.env.LENS_DOCK_SHOT) await app.screenshot({path:process.env.LENS_DOCK_SHOT});
  await dock.getByRole('button',{name:'Close Lens monitor'}).click();
  await expect(dock).toHaveCount(0);
  expect((await engine(app)).project.inserts.find(x=>x.id===0)!.fx).toEqual(master.fx);
  await app.getByRole('button',{name:'Lens monitor',exact:true}).click();
  await expect(dock).toHaveAttribute('data-lens-dock','bottom');
  await expect(dock.getByRole('status')).toContainText('Measured audio');
});
