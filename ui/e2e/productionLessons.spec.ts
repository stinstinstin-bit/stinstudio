import { engine, expect, test, pickLight } from './fixtures';
test('onboarding listening room is optional and does not alter the project',async({page})=>{
 const errors:string[]=[];page.on('pageerror',e=>errors.push(e.message));
 await page.goto('/');await pickLight(page);
 const before=(await engine(page)).project;
 await page.locator('[data-production-lessons]').click();
 const room=page.locator('[data-lesson-room]');
 await expect(room).toBeVisible();await page.screenshot({path:'../target/lesson-room-light.png'});await expect(room.getByRole('status')).toHaveText('Choose A or B to listen.');
 for(const id of ['gain','mask','monitor','duck','mono','crush','swing','chop','sweep','harmonics','glide','echo','parallel','width','space','envelope']){
  await room.locator(`[data-lesson-id="${id}"]`).click();
  await room.locator('[data-lesson-a]').click();
  await expect(room.getByRole('status')).toContainText('Playing example A');
  await room.locator('[data-lesson-b]').click();
  await expect(room.getByRole('status')).toContainText('Playing example B');
  await room.getByRole('button',{name:'Stop',exact:true}).click();
  await expect(room.getByRole('status')).toHaveText('Choose A or B to listen.');
 }
 await room.getByRole('searchbox',{name:'find a technique'}).fill('disclosure');
 await expect(room.locator('[data-lesson-id]')).toHaveCount(1);
 await room.locator('[data-lesson-id="sweep"]').click();
 await expect(room.getByText('Guy Lawrence of Disclosure',{exact:false})).toBeVisible();
 await room.getByRole('searchbox',{name:'find a technique'}).fill('808');
 await expect(room.locator('[data-lesson-id="glide"]')).toBeVisible();
 await room.getByRole('searchbox',{name:'find a technique'}).fill('house filter');
 await expect(room.locator('[data-lesson-id="sweep"]')).toBeVisible();
 await room.getByRole('searchbox',{name:'find a technique'}).fill('hip hop');
 await expect(room.locator('[data-lesson-id="swing"]')).toBeVisible();
 await room.getByRole('searchbox',{name:'find a technique'}).fill('not a lesson xyz');
 await expect(room.getByText('no matching techniques')).toBeVisible();
 await room.getByRole('searchbox',{name:'find a technique'}).clear();
 await expect(room.locator('[data-lesson-id]')).toHaveCount(16);
 await page.keyboard.press('Escape');await expect(room).toHaveCount(0);
 expect((await engine(page)).project).toEqual(before);expect(errors).toEqual([]);
});

test('Compass Learn opens the same room and keyboard closure preserves the project',async({app})=>{
 const before=(await engine(app)).project;
 await app.locator('.cmp-chip').click();
 await app.getByRole('tab',{name:'Learn',exact:true}).click();
 await app.locator('[data-production-lessons]').click();
 const room=app.locator('[data-lesson-room]');await expect(room).toBeVisible();
 await room.locator('[data-lesson-id="duck"]').click();
 await expect(room.getByRole('heading',{name:'give the kick room'})).toBeVisible();
 await app.setViewportSize({width:900,height:650});
 await app.screenshot({path:'../target/lesson-room-compact.png'});
 await app.keyboard.press('Escape');await expect(room).toHaveCount(0);
 expect((await engine(app)).project).toEqual(before);
});

 test('dark edition and narrow lesson room remain usable',async({page})=>{
 const errors:string[]=[];page.on('pageerror',e=>errors.push(e.message));
 await page.goto('/');
 await page.getByRole('dialog',{name:'Choose your edition'}).getByRole('radio',{name:'Black Wax',exact:true}).click();
 await page.locator('[data-production-lessons]').click();
 const room=page.locator('[data-lesson-room]');await expect(room).toBeVisible();
 await room.locator('[data-lesson-id="crush"]').click();await room.locator('[data-lesson-b]').click();
 await expect(room.getByRole('status')).toContainText('Playing example B');
 await page.screenshot({path:'../target/lesson-room-dark.png'});
 await page.setViewportSize({width:590,height:690});
 await expect(room.getByRole('heading',{name:'break the signal'})).toBeVisible();
 await expect.poll(async()=>room.evaluate(e=>e.scrollWidth<=e.clientWidth+2)).toBe(true);
 await page.screenshot({path:'../target/lesson-room-narrow.png'});
 await page.keyboard.press('Escape');await expect(room).toHaveCount(0);
 expect(errors).toEqual([]);
 });
