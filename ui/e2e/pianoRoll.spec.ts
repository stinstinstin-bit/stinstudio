import type { Page } from '@playwright/test';
import type { Note } from '../src/api/types';
import { drag, engine, expect, MOD, pollEngine, test } from './fixtures';

// The roll is a canvas: read the notes from the engine and check the direction of each move.
const notesOf = async (page: Page, pattern: number, ch: number): Promise<Note[]> =>
  (await engine(page)).project.patterns.find(p => p.id === pattern)!.notes.filter(n => n.ch === ch);
/** Switches the UI language through the app's own i18n module (the one the page loaded). */
const setLang = (page: Page, lang: 'en' | 'pl') =>
  page.evaluate(async l => { const url = '/src/lib/i18n.ts'; ((await import(/* @vite-ignore */ url)) as { setLang(v: string): void }).setLang(l); }, lang);
const same = (a: Note) => (b: Note) => b.step === a.step && b.p === a.p;

test('Piano roll keeps the edit position across pattern loops and resumes Follow on restart', async ({ app }) => {
  await app.keyboard.press('F7');
  const grid = app.locator('.rollwin .parea canvas');
  const time = app.locator('.rollwin .ov[role="scrollbar"]');
  const preview = () => app.evaluate(async () => {
    const url = '/src/state/pattern.ts';
    const { curPat, setPatLoop, togglePreview } = await import(url);
    const id = curPat().id;
    setPatLoop(id, { a: 0, b: 1 });
    await togglePreview(id);
  });
  await preview();
  await expect(app.locator('.parea .pphead')).toHaveCSS('opacity', '0.85');
  await grid.hover();
  await app.keyboard.down('Shift');
  await app.mouse.wheel(0, 1200);
  await app.keyboard.up('Shift');
  await expect.poll(async () => Number(await time.getAttribute('aria-valuenow'))).toBeGreaterThan(0);
  const position = await time.getAttribute('aria-valuenow');
  await app.evaluate(async () => {
    const url = '/src/state/telemetry.ts';
    const { tele } = await import(url);
    let last = tele.frame.patBeat, wraps = 0;
    while (wraps < 2) {
      await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
      const beat = tele.frame.patBeat;
      if (beat < last) wraps++;
      last = beat;
    }
  });
  await expect(time).toHaveAttribute('aria-valuenow', position!);
  await app.keyboard.press('Shift+Digit0');
  await expect(time).toHaveAttribute('aria-valuenow', '0');
  await app.keyboard.down('Shift');
  await app.mouse.wheel(0, 1200);
  await app.keyboard.up('Shift');
  await expect.poll(async () => Number(await time.getAttribute('aria-valuenow'))).toBeGreaterThan(0);
  await preview(); // stop
  await preview(); // restart
  await expect(time).toHaveAttribute('aria-valuenow', '0');
});

test('Piano roll: moving a Playlist clip leaves the docked roll settled', async ({ app }) => {
  await app.keyboard.press('F9'); // keep the whole upper Playlist visible
  await app.locator('.patsong').getByRole('button', { name: 'Song', exact: true }).click();
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  await roll.getByRole('button', { name: /^Dock at the bottom/ }).click();
  await expect(roll).toHaveClass(/\bdocked\b/);
  const grid = (await app.locator('.gridArea').boundingBox())!;
  const { project } = await engine(app);
  const clip = project.clips.find(c => c.kind === 'pat' && c.ref === project.patterns[0].id && c.start > 0)!;
  const bw: number = await app.evaluate(() => JSON.parse(localStorage.getItem('wave.layout') ?? '{}').bw ?? 22);
  const y = grid.y + project.tracks.slice(0, clip.track).reduce((top, track) => top + track.h, 0) + 16;
  const x = grid.x + (clip.start + 2) * bw;
  const slider = app.locator('.songpos');
  const end = Number(await slider.getAttribute('aria-valuemax'));
  const rollCanvas = roll.locator('.parea canvas, .lanecv canvas, .rollruler canvas, canvas.zmini');
  const paints = () => rollCanvas.evaluateAll(items => items.map(c => Number((c as HTMLCanvasElement).dataset.paintCount)));
  await rollCanvas.evaluateAll(async items => {
    for (let i = 0; i < 3; i++) await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
    for (const el of items) {
      const canvas = el as HTMLCanvasElement, ctx = canvas.getContext('2d')!;
      canvas.dataset.paintCount = '0';
      const record = () => { canvas.dataset.paintCount = String(Number(canvas.dataset.paintCount) + 1); };
      const clear = ctx.clearRect, fill = ctx.fillRect;
      ctx.clearRect = (...args) => { record(); clear.apply(ctx, args); };
      ctx.fillRect = (...args) => { record(); fill.apply(ctx, args); };
    }
  });

  await drag(app, { x, y }, { x: x + 8 * bw, y });
  await pollEngine(app, s => s.project.clips.find(c => c.id === clip.id)?.start).toBe(clip.start + 8);
  await expect.poll(async () => Number(await slider.getAttribute('aria-valuemax'))).toBeGreaterThan(end);
  await app.keyboard.press(`${MOD}+z`);
  await pollEngine(app, s => s.project.clips.find(c => c.id === clip.id)?.start).toBe(clip.start);
  await expect(slider).toHaveAttribute('aria-valuemax', String(end));
  await app.evaluate(async () => {
    for (let i = 0; i < 3; i++) await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
  });
  expect(await paints()).toEqual([0, 0, 0, 0]);

  const notes = roll.locator('.parea > canvas');
  const box = (await notes.boundingBox())!;
  await app.mouse.click(box.x + box.width * .3, box.y + box.height * .4);
  await pollEngine(app, s => s.project.patterns[0].notes.length).toBe(project.patterns[0].notes.length + 1);
  await expect.poll(() => notes.getAttribute('data-paint-count').then(Number)).toBeGreaterThan(0);
  await expect(roll.locator('.rollruler canvas')).toHaveAttribute('data-paint-count', '0');
});

test('Piano roll: selecting the same notes again leaves the grid and velocity lane settled', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  const grid = roll.locator('.parea canvas');
  const lane = roll.locator('.lanecv canvas');
  await expect(grid).toBeVisible();
  await app.keyboard.press(`${MOD}+a`);
  await expect(roll.locator('.ptools .note')).toContainText(' sel.');

  const paints = await app.evaluate(async () => {
    const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
    await frame();
    await frame();
    const canvases = [...document.querySelectorAll<HTMLCanvasElement>('.rollwin .parea canvas, .rollwin .lanecv canvas')];
    const contexts = canvases.map(c => c.getContext('2d')!);
    let paints = 0;
    const clear = contexts.map(g => g.clearRect);
    for (const [i, g] of contexts.entries()) g.clearRect = (...args) => { paints++; clear[i].apply(g, args); };
    try {
      for (let i = 0; i < 4; i++) {
        document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', code: 'KeyA', ctrlKey: true, repeat: true, bubbles: true, cancelable: true }));
        await frame();
      }
      return paints;
    } finally {
      for (const [i, g] of contexts.entries()) g.clearRect = clear[i];
    }
  });
  await expect(lane).toBeVisible();
  expect(paints).toBe(0);
});

test('Piano roll: draw, move, transpose and delete a note, with undo', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  await expect(roll).toBeVisible();
  const chName = await roll.getByRole('combobox', { name: /Channel being edited/ }).locator('option:checked').textContent();
  const s0 = await engine(app);
  const pattern = s0.project.patterns[0];
  const pat = pattern.id;
  const ch = s0.project.channels!.find(c => c.name === chName)!.id;
  const before = await notesOf(app, pat, ch);

  const grid = (await roll.locator('.parea > canvas').boundingBox())!;
  const keyboardWidth = (await roll.locator('.rollruler .corner').boundingBox())!.width;
  // The opening view fits the pattern at 6–48 pixels per step. Aim inside the note body.
  const stepWidth = Math.max(6, Math.min(48, (grid.width - keyboardWidth) / (pattern.len * 4)));
  const xAtStep = (step: number) => grid.x + keyboardWidth + (step + 0.25) * stepWidth;
  const p0 = { x: xAtStep(5), y: grid.y + grid.height * 0.3 };
  await app.mouse.click(p0.x, p0.y);
  await pollEngine(app, s => s.project.patterns.find(p => p.id === pat)!.notes.filter(n => n.ch === ch).length).toBe(before.length + 1);
  const drawn = (await notesOf(app, pat, ch)).find(n => !before.some(same(n)))!;
  expect(drawn.len).toBeGreaterThan(0);
  // the pencil's own pick is no selection: FL's stretch handle shows only for notes the user selects
  await expect(roll.locator('.stretchh')).toBeHidden();

  await app.keyboard.press(`${MOD}+c`);
  await app.keyboard.press(`${MOD}+Alt+v`);
  await app.keyboard.press(`${MOD}+Delete`);
  await app.keyboard.press('Shift+d');
  await expect(roll.locator('.ptools [role=radio][title^="Draw (P)"]')).toHaveAttribute('aria-checked', 'true');
  expect(await notesOf(app, pat, ch)).toEqual([...before, drawn]);
  await app.keyboard.press(`${MOD}+Shift+ArrowRight`);
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(same(drawn))).toBe(false);
  await app.keyboard.press(`${MOD}+z`);
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(same(drawn))).toBe(true);
  // The drawn note is the active pick. The shortcut repeats it flush to its end.
  await app.keyboard.press(`${MOD}+b`);
  const copy = { ...drawn, step: drawn.step + drawn.len };
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(same(copy))).toBe(true);
  await app.keyboard.press(`${MOD}+z`);
  await expect.poll(async () => (await notesOf(app, pat, ch)).length).toBe(before.length + 1);

  // drag right: later, same key
  await drag(app, { x: xAtStep(drawn.step), y: p0.y }, { x: xAtStep(drawn.step + 3), y: p0.y });
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(same(drawn))).toBe(false);
  const moved = (await notesOf(app, pat, ch)).find(n => !before.some(same(n)))!;
  expect(moved.step).toBeGreaterThan(drawn.step);
  expect(moved.p).toBe(drawn.p);

  // drag up: higher, same time
  const p1 = { x: xAtStep(moved.step), y: p0.y };
  await drag(app, p1, { x: p1.x, y: p1.y - 60 });
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(same(moved))).toBe(false);
  const up = (await notesOf(app, pat, ch)).find(n => !before.some(same(n)))!;
  expect(up.p!).toBeGreaterThan(moved.p!);
  expect(up.step).toBe(moved.step);

  // right-click deletes it; undo brings it back where it was
  await app.mouse.click(p1.x, p1.y - 60, { button: 'right' });
  await pollEngine(app, s => s.project.patterns.find(p => p.id === pat)!.notes.filter(n => n.ch === ch).length).toBe(before.length);
  await app.keyboard.press(`${MOD}+z`);
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(same(up))).toBe(true);
  // the notes that were there are untouched
  for (const n of before) expect((await notesOf(app, pat, ch)).some(same(n))).toBe(true);
});

test('Piano roll: a drawn note shows no stretch handle until the Select tool picks it', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  await expect(roll.locator('.parea canvas')).toBeVisible();
  const s0 = await engine(app);
  const pattern = s0.project.patterns[0];
  const grid = (await roll.locator('.parea > canvas').boundingBox())!;
  const keyboardWidth = (await roll.locator('.rollruler .corner').boundingBox())!.width;
  const stepWidth = Math.max(6, Math.min(48, (grid.width - keyboardWidth) / (pattern.len * 4)));
  const at = { x: grid.x + keyboardWidth + 5.25 * stepWidth, y: grid.y + grid.height * 0.3 };
  const handle = roll.locator('.stretchh');
  await app.mouse.click(at.x, at.y);
  await pollEngine(app, s => s.project.patterns[0].notes.length).toBe(pattern.notes.length + 1);
  await expect(handle).toBeHidden();
  await roll.getByRole('radio', { name: 'Select (E)' }).click();
  await app.mouse.click(at.x, at.y);
  await expect(handle).toBeVisible();
});

test('Piano roll: the note properties box — knobs act at once, typed text survives, Reset, Accept, Esc', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  await expect(roll).toBeVisible();
  const chName = await roll.getByRole('combobox', { name: /Channel being edited/ }).locator('option:checked').textContent();
  const s0 = await engine(app);
  const pat = s0.project.patterns[0].id;
  const ch = s0.project.channels!.find(c => c.name === chName)!.id;
  const before = await notesOf(app, pat, ch);
  const grid = await roll.locator('canvas').evaluateAll(cs => cs.map(c => c.getBoundingClientRect()).map(r => ({ x: r.x, y: r.y, width: r.width, height: r.height })).sort((a, b) => b.width * b.height - a.width * a.height)[0]);
  const p0 = { x: grid.x + grid.width * 0.25, y: grid.y + grid.height * 0.3 };
  await app.mouse.click(p0.x, p0.y);
  await pollEngine(app, s => s.project.patterns.find(p => p.id === pat)!.notes.filter(n => n.ch === ch).length).toBe(before.length + 1);
  const drawn = (await notesOf(app, pat, ch)).find(n => !before.some(same(n)))!;
  const vel = async () => (await notesOf(app, pat, ch)).find(same(drawn))?.v ?? 1;

  // a double-click opens the box on the note
  await app.mouse.dblclick(p0.x + 2, p0.y);
  const box = app.locator('.rollprops');
  await expect(box).toBeVisible();
  const reset = box.getByRole('button', { name: 'Reset' });
  await expect(reset).toBeDisabled();
  const start = box.locator('input[name=start]');
  await expect(start).toBeFocused();
  const shown = await start.inputValue();
  await expect(box.getByText('Bar:beat:16th', { exact: true })).toBeVisible();
  await expect(box.getByText('Note value', { exact: true })).toBeVisible();
  // one notation: the start reads like the transport (bar:beat:16th), the length like the Snap menu
  expect(shown).toMatch(/^\d+:[1-4]:[1-4](\.\d+)?$/);
  await expect(box.locator('input[name=len]')).toHaveValue(/^\d+(\.\d+)?\/\d+$/);

  // typed, not accepted yet: survives a knob turn, a language switch and an engine state
  await start.fill('2:1');
  await box.locator('input[name=len]').fill('1/12');
  const knob = box.locator('.knob').filter({ hasText: 'VEL' });
  const dial = (await knob.locator('.dial').boundingBox())!;
  await drag(app, { x: dial.x + dial.width / 2, y: dial.y + dial.height / 2 }, { x: dial.x + dial.width / 2, y: dial.y + dial.height / 2 + 60 });
  // the knob acts at once: the engine has the new velocity while the box is open
  await expect.poll(vel).toBeLessThan(0.9);
  await expect(knob.locator('.val')).not.toHaveText('100%');
  await expect(reset).toBeEnabled();
  await setLang(app, 'pl');
  await expect(box.locator('.rphead span').first()).not.toHaveText('Note properties');
  await setLang(app, 'en');
  await app.evaluate(() => (window as unknown as { __waveMock: { applyOps(o: unknown[]): Promise<unknown> } }).__waveMock.applyOps([{ op: 'setBpm', bpm: 131 }]));
  await pollEngine(app, s => s.project.bpm).toBe(131);
  await expect(start).toHaveValue('2:1');

  // Reset puts the velocity back, keeps the box open
  await reset.click();
  await expect.poll(vel).toBe(1);
  await expect(knob.locator('.val')).toHaveText('100%');
  await expect(reset).toBeDisabled();
  await expect(box).toBeVisible();

  // Accept applies the typed start and closes
  await box.getByRole('button', { name: 'Accept' }).click();
  await expect(box).toBeHidden();
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(n => n.p === drawn.p && n.step === 16)).toBe(true);
  const moved = (await notesOf(app, pat, ch)).find(n => n.p === drawn.p && n.step === 16);
  expect(moved!.len).toBeCloseTo(4 / 3, 6);
  await app.keyboard.press(`${MOD}+z`);
  await expect.poll(async () => (await notesOf(app, pat, ch)).some(same(drawn))).toBe(true);

  // Esc closes as it was: a knob turn is undone with it
  await app.mouse.dblclick(p0.x + 2, p0.y);
  await expect(box).toBeVisible();
  await expect(box.locator('input[name=start]')).toHaveValue(shown);
  const dial2 = (await box.locator('.knob').filter({ hasText: 'VEL' }).locator('.dial').boundingBox())!;
  await drag(app, { x: dial2.x + dial2.width / 2, y: dial2.y + dial2.height / 2 }, { x: dial2.x + dial2.width / 2, y: dial2.y + dial2.height / 2 + 60 });
  await expect.poll(vel).toBeLessThan(0.9);
  await app.keyboard.press('Escape');
  await expect(box).toBeHidden();
  await expect.poll(vel).toBe(1);
});

// Px per 16th step of a one-bar pattern in the test viewport: the roll opens fitted, capped at 48.
const PPS = 48, KEYS_W = 48;

test('Piano roll lane: a press takes one note, Fine detunes it, the splitter resizes the lane', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  await expect(roll.locator('.parea canvas')).toBeVisible();
  const { project } = await engine(app);
  const pat = project.patterns[0], ch = (project.channels ?? []).find(c => c.name === 'Kick')!.id;
  // a strummed pair: two stems 12 px apart, and a third note well away
  const set: Note[] = [{ ch, step: 8, len: 2, p: 60 }, { ch, step: 8.25, len: 1.75, p: 64 }, { ch, step: 12, len: 1, p: 60 }];
  await app.evaluate(p => (window as unknown as { __waveMock: { applyOps(o: unknown[]): Promise<unknown> } }).__waveMock.applyOps([{ op: 'putPattern', pattern: p }]),
    { ...pat, notes: [...pat.notes.filter(n => n.ch !== ch), ...set] });
  await pollEngine(app, s => s.project.patterns[0].notes.filter(n => n.ch === ch).length).toBe(3);
  const lane = (await roll.locator('.lanecv canvas').boundingBox())!;
  const xOf = (step: number) => lane.x + KEYS_W + step * PPS;
  const by = async (step: number) => (await notesOf(app, pat.id, ch)).find(n => n.step === step)!;

  // press just right of the first stem and pull down, wobbling toward its neighbour: only the first changes
  await app.mouse.move(xOf(8) + 4, lane.y + 12);
  await app.mouse.down();
  await app.mouse.move(xOf(8) + 9, lane.y + lane.height * 0.5, { steps: 5 });
  await app.mouse.move(xOf(8) + 5, lane.y + lane.height * 0.7, { steps: 5 });
  await app.mouse.up();
  await expect.poll(async () => (await by(8)).v ?? 1).toBeLessThan(0.5);
  expect((await by(8.25)).v ?? 1).toBe(1);
  expect((await by(12)).v ?? 1).toBe(1);

  // Fine: the lane writes the note's fine pitch (up = sharper); one undo step takes it back
  await roll.getByRole('radio', { name: 'Fine' }).click();
  await app.mouse.move(xOf(12) + 3, lane.y + lane.height * 0.5);
  await app.mouse.down();
  await app.mouse.move(xOf(12) + 3, lane.y + 10, { steps: 6 });
  await app.mouse.up();
  await expect.poll(async () => (await by(12)).fine ?? 0).toBeGreaterThan(600);
  expect((await by(8)).fine).toBeUndefined();
  await app.keyboard.press(`${MOD}+z`);
  await expect.poll(async () => (await by(12)).fine).toBeUndefined();

  // the lane's top edge drags it taller; the height is kept with the layout; right-click = the default
  const split = (await roll.locator('.lanesplit').boundingBox())!;
  await drag(app, { x: split.x + split.width / 2, y: split.y + 2 }, { x: split.x + split.width / 2, y: split.y - 98 });
  await expect.poll(async () => Math.round((await roll.locator('.lanerow').boundingBox())!.height)).toBe(210);
  await expect.poll(() => app.evaluate(() => JSON.parse(localStorage.getItem('wave.layout') ?? '{}').rollLaneH)).toBe(210);
  await roll.locator('.lanesplit').click({ button: 'right' });
  await expect.poll(async () => Math.round((await roll.locator('.lanerow').boundingBox())!.height)).toBe(110);
});

test('Piano roll: the stretch handle scales the selected notes in time, on the grid', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  await expect(roll.locator('.parea canvas')).toBeVisible();
  const { project } = await engine(app);
  const pat = project.patterns[0], ch = (project.channels ?? []).find(c => c.name === 'Kick')!.id;
  const before = await notesOf(app, pat.id, ch);
  const from = Math.min(...before.map(n => n.step)), to = Math.max(...before.map(n => n.step + n.len));
  const handle = roll.locator('.stretchh');
  await expect(handle).toBeHidden(); // nothing selected, nothing to stretch
  await app.keyboard.press(`${MOD}+a`);
  await expect(handle).toBeVisible();
  const h = (await handle.boundingBox())!, at = { x: h.x + h.width / 2, y: h.y + h.height / 2 };
  // drag the end out until everything is twice as far from the start (a few px off: it lands on the grid);
  // a step trigger keeps its cell, so the part that scales is up to the last note's start
  const last = before.reduce((a, n) => (n.step + n.len > a.step + a.len ? n : a));
  await drag(app, at, { x: at.x + (last.trig ? last.step - from : to - from) * PPS + 7, y: at.y });
  await expect.poll(async () => (await notesOf(app, pat.id, ch)).map(n => n.step)).toEqual(before.map(n => from + (n.step - from) * 2));
  const after = await notesOf(app, pat.id, ch);
  // held notes get twice as long; a step trigger keeps its cell
  expect(after.map(n => n.len)).toEqual(before.map(n => (n.trig ? n.len : n.len * 2)));
  // the handle floats in the note grid, right of the selection
  const area = (await roll.locator('.parea').boundingBox())!;
  expect(h.y).toBeGreaterThan(area.y);
  // the notes stay selected and the handle follows the new end
  const end = Math.max(...after.map(n => n.step + n.len));
  await expect.poll(async () => Math.round((await handle.boundingBox())!.x - h.x)).toBe((end - to) * PPS);
  await app.keyboard.press(`${MOD}+z`);
  await expect.poll(async () => (await notesOf(app, pat.id, ch)).map(n => [n.step, n.len])).toEqual(before.map(n => [n.step, n.len]));
});

test('Score does not display another channel or fall back to the roll while notation loads', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  const grid = roll.locator('.parea > canvas');
  await roll.getByRole('button', { name: 'Score', exact: true }).click();
  await expect(grid).toHaveAttribute('data-score-state', 'ready');
  await app.evaluate(() => {
    const mock = (window as unknown as { __waveMock: import('../src/api/mock').MockBackend }).__waveMock;
    const original = mock.staffView.bind(mock);
    const gate = new Promise<void>(resolve => {
      (window as unknown as { __releaseScore: () => void }).__releaseScore = resolve;
    });
    mock.staffView = async args => { await gate; return original(args); };
  });
  const channels = roll.locator('select.chsel');
  const current = await channels.inputValue();
  const next = await channels.locator('option').evaluateAll((options, current) =>
    (options as HTMLOptionElement[]).find(option => option.value !== current)?.value, current);
  expect(next).toBeTruthy();
  await channels.selectOption(next!);
  await expect(grid).toHaveAttribute('data-score-state', 'loading');
  await app.evaluate(() => (window as unknown as { __releaseScore: () => void }).__releaseScore());
  await expect(grid).toHaveAttribute('data-score-state', 'ready');
  await roll.getByRole('button', { name: 'Roll', exact: true }).click();
  await expect(grid).toHaveAttribute('data-score-state', 'roll');
});

function observeAuditions(app: Page) {
  // Observe the actual commands from the editor, not just the mock's transient audio flash.
  return app.evaluateHandle(() => {
    type Call = { ch: number; key: number; vel?: number; on: boolean };
    const mock = (window as unknown as { __waveMock: { typingNote(a: Call): Promise<void> } }).__waveMock;
    const calls: Call[] = [];
    const orig = mock.typingNote.bind(mock);
    mock.typingNote = a => { calls.push(a); return orig(a); };
    return calls;
  });
}

test('PAT note audition releases the key when the primary mouse button is lifted first', async ({ app }) => {
  await app.locator('.patsong').getByRole('button', { name: 'Pat', exact: true }).click();
  await app.keyboard.press('F7');
  const grid = app.locator('.rollwin .parea canvas');
  await expect(grid).toBeVisible();
  const b = (await grid.boundingBox())!;
  // Draw a note, then reopen the roll to drag the existing note as a separate gesture.
  const x = b.x + b.width * 0.32;
  const y = b.y + b.height * 0.49;
  await app.mouse.click(x, y);
  const pattern = (await engine(app)).project.patterns[0].id;
  const before = (await engine(app)).project.patterns.find(p => p.id === pattern)!.notes;
  await app.keyboard.press('F7');
  await app.keyboard.press('F7');
  await expect(grid).toBeVisible();
  const calls = await observeAuditions(app);
  await app.mouse.move(x, y);
  await app.mouse.down();
  await expect.poll(() => calls.evaluate(a => a.map(n => n.on))).toEqual([true]);
  await app.mouse.down({ button: 'right' });
  await app.mouse.up({ button: 'left' });
  // When the right button is still held, no pointerup ends the pointer.
  await app.mouse.move(x + 100, y);
  await expect.poll(() => calls.evaluate(a => a.map(n => n.on))).toEqual([true, false]);
  await app.mouse.up({ button: 'right' });
  await expect.poll(async () => (await engine(app)).project.patterns.find(p => p.id === pattern)!.notes).toEqual(before);
  expect(await calls.evaluate(a => a.map(n => [n.ch, n.key]))).toEqual(
    await calls.evaluate(a => a.map(() => [a[0].ch, a[0].key])),
  );
});

for (const end of ['pointercancel', 'lostpointercapture', 'blur'] as const) {
  test(`Piano roll keyboard lane releases the sounding key on ${end}`, async ({ app }) => {
    await app.keyboard.press('F7');
    const grid = app.locator('.rollwin .parea canvas');
    await expect(grid).toBeVisible();
    const calls = await observeAuditions(app);
    await grid.evaluate(el => el.addEventListener('pointerdown', e => { el.dataset.auditionPointer = String((e as PointerEvent).pointerId); }, { once: true }));
    const b = (await grid.boundingBox())!;
    await app.mouse.move(b.x + 12, b.y + b.height * 0.4);
    await app.mouse.down();
    await expect.poll(() => calls.evaluate(a => a.map(n => n.on))).toEqual([true]);
    await grid.evaluate((el, reason) => {
      const id = Number(el.dataset.auditionPointer);
      if (reason === 'blur') window.dispatchEvent(new Event('blur'));
      else if (reason === 'lostpointercapture') el.releasePointerCapture(id);
      else el.dispatchEvent(new PointerEvent(reason, { bubbles: true, pointerId: id }));
    }, end);
    await app.mouse.move(b.x + 12, b.y + b.height * 0.5);
    await expect.poll(() => calls.evaluate(a => a.map(n => n.on))).toEqual([true, false]);
    await app.mouse.move(b.x + 12, b.y + b.height * 0.6);
    await app.mouse.up();
    const events = await calls.evaluate(a => a);
    expect(events).toHaveLength(2);
    expect(events[1]).toMatchObject({ on: false, ch: events[0].ch, key: events[0].key });
  });
}

test('Piano roll shares the title row on wide panels and restores local selectors when narrowed', async ({ app }) => {
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin');
  const channel = roll.locator('.chsel');
  const snap = roll.locator('.gridchip > button');
  const pattern = roll.locator('.patname:has(.sw)');
  const key = roll.locator('.keybadge');
  const rowOffset = async () => (await snap.boundingBox())!.y - (await channel.boundingBox())!.y;
  await expect(snap).toBeVisible();
  await expect.poll(async () => Math.abs(await rowOffset())).toBeLessThan(3);
  await expect(pattern).toBeHidden();
  await expect(key).toBeHidden();
  await expect(app.locator('.toolbar .keybadge')).toBeVisible();
  await expect(app.locator('.toolbar .patselarrow')).toBeVisible();
  await snap.click();
  await expect(roll.locator('.gcpop')).toBeVisible();
  await app.keyboard.press('Escape');
  await app.setViewportSize({ width: 1024, height: 900 });
  await expect(pattern).toBeVisible();
  await expect(key).toBeVisible();
  await expect.poll(rowOffset).toBeGreaterThan(20);
});
