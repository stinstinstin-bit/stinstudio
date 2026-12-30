// Actual Chromium rendering against a deterministic *test-only* data packet. Native DSP is
// separately checked by the engine test, not replaced by mock animations.
import { engine, expect, pollEngine, test } from './fixtures';

test('find live Lens, render stereo samples and FFT columns, switch back to spectrum', async ({app}) => {
  await app.getByRole('combobox',{name:'Choose your edition'}).selectOption('candy');
  await expect(app.locator('html')).toHaveAttribute('data-current-edition','candy');
  await app.evaluate(() => {
    let sent = false;
    const mock = (window as any).__waveMock;
    mock.lensVisual = async (_id: number, _epoch?: number, after?: number) => {
      const scope = new Uint8Array(1024*8); const d = new DataView(scope.buffer);
      for (let i=0;i<1024;i++) {
        d.setFloat32(i*8, .65*Math.sin(i*.045), true);
        d.setFloat32(i*8+4, .38*Math.cos(i*.071), true);
      }
      const columns = sent ? 0 : 64;
      const hist = new Uint8Array(columns*512);
      for (let j=0;j<columns;j++) for(let k=0;k<512;k++)
        hist[j*512+k]=Math.max(0, 225-8*Math.abs(k-(180+j*2)));
      sent=true;
      const enc=(xs:Uint8Array)=>btoa(Array.from(xs,x=>String.fromCharCode(x)).join(''));
      return {epoch:1, written:64, reset:after===undefined, columns, bands:512, history:enc(hist),
        columnSeconds:1024/48000, lowHz:20, highHz:20000, scope:enc(scope),scopeCount:1024,sampleRate:48000,k:[-10,-12]};
    };
  });
  await app.locator('.strip[data-ins="1"] .nmrow').click();
  const n0=(await engine(app)).project.inserts.find(m=>m.id===1)!.fx.length;
  await app.getByText('Add effect',{exact:true}).click();
  const search=app.getByPlaceholder('Search effects, presets and plugins');
  await search.fill('oscilloscope'); await search.press('Enter');
  await pollEngine(app,s=>s.project.inserts.find(m=>m.id===1)!.fx.length).toBe(n0+1);
  const added=(await engine(app)).project.inserts.find(m=>m.id===1)!.fx[n0];
  expect(added.type).toBe('lens');
  const win=app.locator(`[data-fxwin="${added.id}"]`);
  await expect(win.getByRole('status')).toContainText('Measured audio');
  await expect(win).toContainText('21.3 ms');
  const cv=win.locator('canvas[aria-label="Scrolling measured spectrogram"]');
  await expect(cv).toBeVisible();
  // Measured fixture pixels above the floor show that the columns reached the actual canvas.
  await expect.poll(()=>cv.evaluate((node:HTMLCanvasElement)=> {
    const a=node.getContext('2d')!.getImageData(420,0,90,260).data;
    let bright=0; for(let i=0;i<a.length;i+=4) if(Math.max(a[i],a[i+1],a[i+2])>150) bright++;
    return bright;
  })).toBeGreaterThan(50);
  if (process.env.LENS_SHOT) await win.screenshot({path:process.env.LENS_SHOT});
  await win.getByRole('button',{name:'Show controls',exact:true}).click();
  await expect(win.locator('.suiteface')).toBeVisible();
  await win.getByRole('button',{name:'Hide controls',exact:true}).click();
  await expect(win.locator('.suiteface')).toBeHidden();
  await win.getByRole('button',{name:'Spectrum',exact:true}).click();
  await expect(win.locator('.suiteface')).toBeVisible();
  await expect(win.locator('canvas.lens-spec-canvas')).toBeVisible();
  await expect(cv).toHaveCount(0);
});
