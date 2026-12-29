import {test,expect} from './fixtures';
const themes=[['Black Wax','dark'],['Burnt Sleeve','burnt'],['Midnight Session','afterdark'],['Acid Test','lime'],['Blueprint','cobalt'],['Cherry 45','cherry'],['White Label','light'],['Sugar Rush','candy'],['Press Run','press'],['24K','gold']] as const;
test('every actual edition 4K: photographic art, individual color ink, unclipped titles and contrast',async({browser},info)=>{
 test.setTimeout(180000);const ctx=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:process.env.STIN_EDITION_PRINT_4K==="1"?3:1,baseURL:info.project.use.baseURL});const page=await ctx.newPage();await page.goto('/');
 const dialog=page.getByRole('dialog',{name:'Choose your edition'});await expect(dialog).toBeVisible();await page.evaluate(()=>document.fonts.ready);
 for(let j=0;j<themes.length;j++){
  const [name,id]=themes[j];await dialog.getByRole('radio',{name,exact:true}).hover();
  const cover=dialog.locator('.record-cover');await expect(cover).toHaveAttribute('data-preview-id',id);
  await page.evaluate(async()=>{await document.fonts.ready;await Promise.all(Array.from(document.images,x=>x.decode().catch(()=>{})));await Promise.all(Array.from(document.querySelectorAll('.record-cover-art svg image'),el=>{const im=new Image();im.src=el.getAttribute('href')!;return im.decode();}));for(const a of document.querySelector('.record-cover')!.getAnimations({subtree:true})){try{a.finish();}catch{}}});
  const got=await cover.evaluate(el=>{
    const canvas=document.createElement('canvas').getContext('2d')!;
    function luminance(c:string){canvas.clearRect(0,0,1,1);canvas.fillStyle=c;canvas.fillRect(0,0,1,1);const rgb=canvas.getImageData(0,0,1,1).data;return [.2126,.7152,.0722].reduce((sum,w,i)=>{let s=rgb[i]/255;return sum+w*(s<=.04045?s/12.92:((s+.055)/1.055)**2.4);},0)}
    const bg=luminance(getComputedStyle(el).backgroundColor),bounds=el.getBoundingClientRect(),preview=el.querySelector('.record-preview-print')!.getBoundingClientRect();
    const nodes=Array.from(el.querySelectorAll('.record-cover-title b>span,.record-cover-ink strong,.record-cover-ink small,.record-cover-number'));
    const ratios=nodes.map(t=>{const fg=luminance(getComputedStyle(t).color);return(Math.max(bg,fg)+.05)/(Math.min(bg,fg)+.05)});
    const clipped=nodes.filter(n=>{let b=n.getBoundingClientRect();return b.right>bounds.right-.2||b.left<bounds.left||b.bottom>preview.top+1 && b.left>=preview.left-10||n.scrollWidth>n.clientWidth+2}).map(n=>n.textContent);
    return {ratios,clipped,background:getComputedStyle(el).backgroundColor,title:getComputedStyle(el.querySelector('.record-cover-title b')!).color};
  });
  console.log(name,JSON.stringify(got));expect(Math.min(...got.ratios)).toBeGreaterThanOrEqual(4.5);expect(got.clipped).toEqual([]);
  if(process.env.STIN_EDITION_PRINT_4K==='1')await page.screenshot({path:'../target/unified-editions-'+String(j+1).padStart(2,'0')+'-'+id+'-4k.png'});
 }
 await ctx.close();
});
