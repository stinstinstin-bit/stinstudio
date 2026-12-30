import { engine, expect, MOD, pollEngine, test } from './fixtures';

test('Capture MIDI is searchable and lands played typing notes as one editable undo step', async ({ app }) => {
  await app.keyboard.press(MOD + '+k');
  const search = app.getByRole('searchbox');
  await search.fill('capture midi');
  await expect(app.getByText('Capture MIDI as new pattern', { exact: true })).toBeVisible();
  await app.keyboard.press('Escape'); // clear the query
  await app.keyboard.press('Escape'); // close the palette
  await expect(app.getByRole('dialog', { name: 'Find a command' })).toBeHidden();

  const before = await engine(app);
  const button = app.getByRole('button', { name: 'Capture MIDI', exact: true });
  const command = async (name: string) => {
    await button.click();
    await app.getByRole('menuitem', { name, exact: true }).click();
  };
  await command('Arm MIDI capture for selected instrument');
  await expect(app.locator('[data-readout]')).toContainText('MIDI capture armed');
  await command('Capture MIDI as new pattern');
  await expect(app.locator('[data-readout]')).toContainText('No captured notes');
  expect((await engine(app)).project.patterns).toEqual(before.project.patterns);

  await app.keyboard.press(MOD + '+t');
  await app.keyboard.press('F7');
  await app.keyboard.press('KeyA', { delay: 100 });
  await app.keyboard.press('KeyS', { delay: 100 });
  expect((await engine(app)).transport.rec).toBe(false);
  expect((await engine(app)).project.patterns).toEqual(before.project.patterns);
  await command('Capture MIDI as new pattern');
  await pollEngine(app, s => s.undoLabel).toBe('Capture MIDI');
  const after = await engine(app);
  const captured = after.project.patterns.find(p => !before.project.patterns.some(o => o.id === p.id));
  expect(captured?.name).toBe('Captured MIDI');
  expect(captured?.notes.map(n => n.p)).toEqual([60, 62]);
  expect(captured?.notes.every(n => n.len > 0)).toBe(true);
  expect(after.project.clips).toEqual(before.project.clips);
  await expect(app.locator('.rollwin')).toBeVisible();
  await command('Capture MIDI as new pattern');
  await expect(app.locator('[data-readout]')).toContainText('Arm MIDI capture first');
  expect((await engine(app)).project.patterns).toHaveLength(after.project.patterns.length);
  await app.keyboard.press(MOD + '+z');
  await pollEngine(app, s => s.project.patterns).toEqual(before.project.patterns);

  // Project replacement must not transfer notes to a different song, even reusing IDs.
  await command('Arm MIDI capture for selected instrument');
  await app.keyboard.press('KeyA', { delay: 60 });
  await app.evaluate(() => (window as unknown as { __waveMock: { projectNew(): Promise<unknown> } }).__waveMock.projectNew());
  await command('Capture MIDI as new pattern');
  await expect(app.locator('[data-readout]')).toContainText('Arm MIDI capture first');
});
