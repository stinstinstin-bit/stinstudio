import { expect, test } from './fixtures';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

// A silent recording from real browser frames; uses the browser's built-in encoder, no external ffmpeg.
test('launch motion records the actual opening page', async ({ browser }, info) => {
  test.setTimeout(45000);
  const context = await browser.newContext({ viewport:{width:1280,height:800}, baseURL:info.project.use.baseURL });
  const page = await context.newPage();
  await page.goto('/');
  const chooser = page.getByRole('dialog',{name:'Pick your pressing'});
  await expect(chooser).toBeVisible();
  await page.evaluate(() => document.fonts.ready.then(()=>undefined));
  await expect(chooser.locator('.shoot-route')).toHaveCount(7);
  await expect(chooser.locator('.fibre-star')).toHaveCount(244);
  await expect(chooser.locator('.fibre-shoot').first()).toHaveCSS('animation-name','fibre-shoot');
  const routes=await chooser.locator('.shoot-route').evaluateAll(els=>els.map(e=>({...((e as HTMLElement).dataset)})));
  for(const k of ['routeAngle','routeLength','routeCycle','routeTravel']) expect(new Set(routes.map(r=>r[k])).size).toBe(7);
  const frames: string[] = [];
  const origin=Date.now();
  for(let i=0;i<70;i++){
    const delay=origin+i*100-Date.now();
    if(delay>0) await page.waitForTimeout(delay);
    frames.push((await page.screenshot({type:'jpeg',quality:82})).toString('base64'));
  }
  expect(new Set(frames).size).toBeGreaterThan(12);
  await page.screenshot({path:'../target/edition-chooser.png'});
  // The same captured images are played at their original 10 fps through Chrome's native recorder.
  // This is merely evidence of the opening scene, never an altered design or a synthesized recording.
  const encoder = await context.newPage();
  const data = await encoder.evaluate(async images => {
    const canvas=document.createElement('canvas'); canvas.width=1280; canvas.height=800;
    document.body.append(canvas);
    const g=canvas.getContext('2d')!;
    const decoded=await Promise.all(images.map(async s=>{const i=new Image();i.src='data:image/jpeg;base64,'+s;await i.decode();return i;}));
    g.drawImage(decoded[0],0,0);
    const stream=canvas.captureStream(10);
    const recorder=new MediaRecorder(stream,{mimeType:'video/mp4;codecs=avc1.42001f',videoBitsPerSecond:3500000});
    const chunks:Blob[]=[];
    const done=new Promise<Blob>(r=>{recorder.onstop=()=>r(new Blob(chunks,{type:'video/mp4'}));});
    recorder.ondataavailable=e=>{if(e.data.size)chunks.push(e.data);};
    recorder.start();
    for(const im of decoded){g.drawImage(im,0,0);await new Promise(r=>setTimeout(r,100));}
    recorder.stop(); const blob=await done; stream.getTracks().forEach(t=>t.stop());
    return await new Promise<string>(r=>{const f=new FileReader();f.onload=()=>r(String(f.result).split(',')[1]);f.readAsDataURL(blob);});
  },frames);
  expect(data.length).toBeGreaterThan(10000);
  writeFileSync(resolve('../target/stinstudio-starlight-opening.mp4'),Buffer.from(data,'base64'));
  await context.close();
});
