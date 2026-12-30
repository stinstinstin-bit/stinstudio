import { VOL_UNITY } from '../src/api/types';
import { boxStays, centre, drag, engine, expect, MOD, pollEngine, test, toolbarSettled } from './fixtures';

test.describe('Transport', () => {
  test('Main volume turns with a vertical drag only (FL); a double click or Alt+click resets it', async ({ app }) => {
    const knob = app.locator('.mainvol .miniknob');
    const current = () => app.evaluate(() => {
      const mock = (window as unknown as { __waveMock: { programVolume(): Promise<number> } }).__waveMock;
      return mock.programVolume();
    });
    const from = await centre(knob);
    // 150 px is the whole travel: 30 px up = +20 %
    await drag(app, from, { x: from.x, y: from.y - 30 }, { steps: 6 });
    await expect.poll(current).toBeCloseTo(VOL_UNITY + 0.2, 5);
    await drag(app, from, { x: from.x, y: from.y + 60 }, { steps: 6 });
    await expect.poll(current).toBeCloseTo(VOL_UNITY - 0.2, 5);
    // sideways does nothing
    await drag(app, from, { x: from.x + 40, y: from.y });
    await expect.poll(current).toBeCloseTo(VOL_UNITY - 0.2, 5);
    // the quick drags above were nudges, never a reset; a double click is
    await knob.dblclick();
    await expect.poll(current).toBe(VOL_UNITY);
    // a drag straight after it turns the knob again; Alt+click resets too
    await drag(app, from, { x: from.x, y: from.y + 30 }, { steps: 6 });
    await expect.poll(current).toBeCloseTo(VOL_UNITY - 0.2, 5);
    await knob.click({ modifiers: ['Alt'] });
    await expect.poll(current).toBe(VOL_UNITY);
  });

  test('manual BPM accepts decimals and TAP stays under the cursor across digit counts', async ({ app }) => {
    // Keep the toolbar at its full layout. Responsive breakpoints have their own tests.
    await app.setViewportSize({ width: 1920, height: 900 });
    await app.evaluate(() => document.fonts.ready.then(() => undefined));
    const bpm = app.locator('.clockbox .bpm[role="button"]');
    const input = app.getByRole('textbox', { name: 'BPM' });
    const tap = app.locator('[data-tap]');

    await bpm.dblclick();
    await expect(input).toBeFocused();
    await input.fill('90');
    await input.press('Enter');
    await pollEngine(app, s => s.project.bpm).toBe(90);
    // the edit made the project dirty: its dot may refit the toolbar (not what this test is about)
    await expect(app.locator('.toolbar .dirty')).toBeVisible();
    await toolbarSettled(app);
    const tapBox = await tap.boundingBox();
    await bpm.dblclick();
    await expect(input).toBeFocused();
    await toolbarSettled(app); // the input's opening may itself refit: let it land before measuring
    const openBox = await input.boundingBox();
    await input.fill('100,25');
    await boxStays(input, openBox!); // more digits, same box: the input never grows with its text
    await input.press('Enter');
    await pollEngine(app, s => s.project.bpm).toBe(100.25);
    await expect(bpm).toHaveText('100.25');
    await toolbarSettled(app);
    await boxStays(tap, tapBox!);
    await tap.click();
    await expect(tap).toHaveClass(/\bon\b/);

    await bpm.dblclick();
    await input.fill('1000');
    await input.press('Enter');
    await expect(input).toBeFocused();
    await input.press('Escape');
    await expect(input).toBeHidden();
    await pollEngine(app, s => s.project.bpm).toBe(100.25);

    await app.keyboard.press(`${MOD}+z`);
    await pollEngine(app, s => s.project.bpm).toBe(90);
  });

  test('right-click changes the metronome sound and remembers it across reloads', async ({ app }) => {
    const metro = app.locator('.metrobtn');
    const classic = app.getByRole('menuitemcheckbox', { name: 'Classic' });
    const wood = app.getByRole('menuitemcheckbox', { name: 'Wood' });
    await metro.click({ button: 'right' });
    await expect(classic).toBeChecked();
    await wood.click();
    await expect(metro).toHaveAttribute('aria-pressed', 'false');
    await metro.click({ button: 'right' });
    await expect(wood).toBeChecked();

    await app.reload({ waitUntil: 'domcontentloaded' });
    await metro.click({ button: 'right' });
    await expect(wood).toBeChecked();
    await app.keyboard.press('Escape');
    await metro.click();
    await expect(metro).toHaveAttribute('aria-pressed', 'true');
  });

  test('in SONG mode play runs the song clock, stop returns it to the start', async ({ app }) => {
    const play = app.locator('[data-act="play"]');
    const clock = app.getByText('1:1:1', { exact: true });
    await expect(clock).toBeVisible();
    await app.locator('.patsong').getByRole('button', { name: 'Song', exact: true }).click();
    await expect(play).toHaveAttribute('title', 'Play / Stop (Space)');
    await play.click();
    await expect(play).toHaveClass(/\bplay\b/);
    await expect(clock).toBeHidden(); // the position moved on
    await app.getByRole('button', { name: /^Stop \(back to the start marker/ }).click();
    await expect(play).not.toHaveClass(/\bplay\b/);
    await expect(clock).toBeVisible();
    await pollEngine(app, s => s.transport.playing).toBe(false);
  });

  test('Space loops the pattern in PAT mode and plays the song in SONG mode', async ({ app }) => {
    const play = app.locator('[data-act="play"]');
    await expect(play).toHaveAttribute('title', /PAT mode/);
    await app.keyboard.press('Space');
    await expect(play).toHaveClass(/\bplay\b/);
    await expect(app.getByText(/Beat looping/)).toBeVisible();
    await app.keyboard.press('Space');
    await expect(play).not.toHaveClass(/\bplay\b/);
    await app.locator('.patsong').getByRole('button', { name: 'Song', exact: true }).click();
    await expect(play).toHaveAttribute('title', 'Play / Stop (Space)');
    await app.keyboard.press('Space');
    await expect(play).toHaveClass(/\bplay\b/);
    await pollEngine(app, s => s.transport.playing).toBe(true);
    await app.keyboard.press('Space');
    await pollEngine(app, s => s.transport.playing).toBe(false);
  });
});

test('keyboard: tool keys, the command palette and undo from the keyboard', async ({ app }) => {
  const tools = app.getByRole('radiogroup', { name: 'Playlist tools' });
  await app.keyboard.press('d');
  await expect(tools.getByRole('radio', { name: /^Delete \(D\)/ })).toBeChecked();
  await app.keyboard.press('p');
  await expect(tools.getByRole('radio', { name: /^Draw \(P\)/ })).toBeChecked();

  // Ctrl+K: find "Add a bar" (current pattern) by typing, run it with Enter
  const pat = (await engine(app)).project.patterns[0];
  await app.keyboard.press(`${MOD}+k`);
  const palette = app.getByRole('dialog', { name: 'Find a command' });
  await expect(palette).toBeVisible();
  await expect(palette.getByRole('searchbox')).toBeFocused();
  await app.keyboard.type('add a bar');
  const first = palette.getByRole('option').first();
  await expect(first).toHaveAttribute('aria-selected', 'true');
  await expect(first).toContainText('Add a bar');
  await app.keyboard.press('Enter');
  await expect(palette).toBeHidden();
  await pollEngine(app, s => s.project.patterns[0].len).toBe(pat.len + 4);

  // the Edit menu's shortcut takes it back
  await app.keyboard.press(`${MOD}+z`);
  await pollEngine(app, s => s.project.patterns[0].len).toBe(pat.len);
});
