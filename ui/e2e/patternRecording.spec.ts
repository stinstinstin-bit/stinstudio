import { engine, expect, MOD, pollEngine, test } from './fixtures';

// Recording into a pattern from the computer keyboard (PAT mode, Record armed): a bar of
// count-in first, the notes in the Piano roll as they are played, and the pattern extending
// past its end instead of looping back over its first bar. One undo step takes the take back.
test('PAT-mode recording counts in, shows notes live and extends the pattern', async ({ app }) => {
  // a fast tempo keeps the journey short: a beat is 0.2 s
  await app.evaluate(() => (window as unknown as { __waveMock: { applyOps(o: unknown[]): Promise<unknown> } }).__waveMock.applyOps([{ op: 'setBpm', bpm: 300 }]));
  const before = (await engine(app)).project.patterns.map(p => ({ id: p.id, len: p.len, n: p.notes.length }));
  await app.keyboard.press(`${MOD}+t`); // the computer keyboard plays notes
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  await expect(roll).toBeVisible();
  await app.locator('.toolbar button.rec').click();
  await pollEngine(app, s => s.transport.rec).toBe(true);
  await pollEngine(app, s => s.transport.countIn).toBe(true);
  const clock = app.locator('.clock');
  const live = roll.locator('.parea > canvas').first();

  await app.keyboard.press('Space');
  await expect(clock).toHaveText(/^COUNT [1-4]$/); // one bar of count-in, like the song's
  await expect(clock).not.toHaveText(/^COUNT/);

  await app.keyboard.down('KeyA');
  await expect(live).toHaveAttribute('data-rec-notes', '1'); // the held key shows before it is let go
  await app.keyboard.up('KeyA');

  // the pattern plays on past its end while recording (it used to wrap to bar 1)
  const bars = Math.max(...before.map(p => p.len)) / 4;
  await expect.poll(async () => Number((await clock.textContent())?.split(':')[0]), { timeout: 30_000 }).toBeGreaterThan(bars);
  await app.keyboard.down('KeyS');
  await expect(live).toHaveAttribute('data-rec-notes', '2');
  await app.keyboard.up('KeyS');

  await app.keyboard.press('Space'); // stop: the take lands
  await expect(live).toHaveAttribute('data-rec-notes', '0');
  const after = (await engine(app)).project.patterns;
  const grown = after.find(p => { const b = before.find(x => x.id === p.id); return b && p.notes.length === b.n + 2; })!;
  expect(grown, 'the two notes joined the playing pattern').toBeTruthy();
  const was = before.find(b => b.id === grown.id)!;
  expect(grown.len).toBeGreaterThan(was.len);
  expect(grown.len % 4).toBe(0); // whole bars over what was played
  expect(Math.max(...grown.notes.map(n => n.step + n.len))).toBeGreaterThan(was.len * 4);
  await pollEngine(app, s => s.undoLabel).toBe('Record notes');

  // typing is still on: undo from the Edit shortcut, then check the pattern is as it was
  await app.keyboard.press(`${MOD}+z`);
  await pollEngine(app, s => { const p = s.project.patterns.find(x => x.id === grown.id)!; return [p.notes.length, p.len]; }).toEqual([was.n, was.len]);
});
