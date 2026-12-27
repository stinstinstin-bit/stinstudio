import type { Page } from '@playwright/test';
import type { Clip } from '../src/api/types';
import { centre, drag, engine, expect, MOD, pollEngine, test } from './fixtures';

/** Page coordinates of beat `beat` on track `track`, from the grid's box, the zoom and the lane heights. */
async function at(page: Page, track: number, beat: number) {
  const grid = (await page.locator('.gridArea').boundingBox())!;
  const bw: number = await page.evaluate(() => JSON.parse(localStorage.getItem('wave.layout') ?? '{}').bw ?? 22);
  const tracks = (await engine(page)).project.tracks;
  const top = tracks.slice(0, track).reduce((y, t) => y + t.h, 0);
  return { x: grid.x + beat * bw, y: grid.y + top + tracks[track].h / 2 };
}
const clipsOn = (page: Page, track: number) => engine(page).then(s => s.project.clips.filter(c => c.track === track));
const only = (cs: Clip[]) => cs.map(c => ({ start: c.start, kind: c.kind }));

test.describe('Playlist', () => {
  test('all four triplet choices place clips on their musical subdivision', async ({ app }) => {
    const track = 6;
    for (const denominator of [6, 12, 24, 48]) {
      await app.locator('.pltools .gridchip .chip').click();
      await app.locator('.pltools .gcpop').getByRole('radio', { name: '1/' + denominator, exact: true }).click();
      const unit = 4 / denominator;
      const point = await at(app, track, 8 + 1.4 * unit);
      await app.mouse.click(point.x, point.y);
      await expect.poll(async () => (await clipsOn(app, track))[0]?.start).toBeCloseTo(8 + unit, 5);
      await app.keyboard.press(MOD + '+z');
      await expect.poll(() => clipsOn(app, track)).toHaveLength(0);
    }
  });

  test('a trimmed warp pin follows 7/8 bars, Alt and Snap off', async ({ app }) => {
    const track = 6;
    await app.evaluate(async track => {
      const mock = (window as unknown as { __waveMock: import('../src/api/backend').Backend }).__waveMock;
      const { clipIds } = await mock.importAudio({ paths: ['Trimmed.wav'], track, beat: 4.25 });
      const { project } = await mock.getState();
      const c = project.clips.find(x => x.id === clipIds[0])!;
      const t = 3 * 60 / project.bpm;
      await mock.applyOps([
        { op: 'setSigPoints', points: [{ beat: 0, num: 7, den: 8 }] },
        { op: 'putClips', clips: [{ ...c, offset: 1.25, len: 8, warp: [{ at: t, to: t }] }] },
      ]);
      const url = '/src/state/ui.ts';
      (await import(/* @vite-ignore */ url)).setU('snap', 4);
    }, track);
    const { project } = await engine(app);
    const beat = async () => {
      const c = (await clipsOn(app, track))[0];
      return c.start - c.offset + c.warp![0].to * project.bpm / 60;
    };
    const point = async (b: number) => {
      const p = await at(app, track, b);
      return { x: p.x, y: p.y - project.tracks[track].h / 2 + 22 };
    };
    await drag(app, await point(6), await point(6.8));
    await expect.poll(beat).toBeCloseTo(7, 6);
    await app.keyboard.down('Alt');
    await drag(app, await point(7), await point(7.5));
    await app.keyboard.up('Alt');
    await expect.poll(beat).toBeCloseTo(7.5, 1);
    await app.evaluate(async () => {
      const url = '/src/state/ui.ts';
      (await import(/* @vite-ignore */ url)).setU('snap', 0);
    });
    await drag(app, await point(7.5), await point(8.5));
    await expect.poll(beat).toBeCloseTo(8.5, 1);
  });

  test('quantize audio detects pins and restores the entire map in one undo and redo', async ({ app }) => {
    const track = 6;
    await app.evaluate(async track => {
      const mock = (window as unknown as { __waveMock: {
        importAudio(a: { paths: string[]; track: number; beat: number }): Promise<unknown>;
        sourceOnsets(id: number): Promise<Float32Array>;
      } }).__waveMock;
      await mock.importAudio({ paths: ['Late hits.wav'], track, beat: 4 });
      mock.sourceOnsets = async () => new Float32Array([0.131, 1, 0.258, 0.9, 0.377, 0.8]);
    }, track);
    const h = (await engine(app)).project.tracks[track].h;
    const quantize = async () => {
      const pos = await at(app, track, 5);
      await app.mouse.click(pos.x, pos.y - h / 2 + 8, { button: 'right' });
      await app.getByRole('menuitem', { name: 'Timing & quantize' }).hover();
      await app.getByText('Quantize audio to grid', { exact: true }).hover();
      await app.locator('.ctxmenu').getByText('1/16', { exact: true }).click();
    };
    await quantize();
    const read = () => clipsOn(app, track).then(cs => cs[0].warp);
    await expect.poll(read).toHaveLength(3);
    const pins = await read();
    expect(pins!.some(w => Math.abs(w.at - w.to) > 0.001)).toBe(true);
    await app.keyboard.press(`${MOD}+z`);
    await expect.poll(read).toBeUndefined();
    await app.keyboard.press(`${MOD}+y`);
    await expect.poll(read).toEqual(pins);
    await app.keyboard.press(`${MOD}+z`);
    const anchor = await at(app, track, 5);
    await app.mouse.move(anchor.x, anchor.y);
    await app.keyboard.press('Shift+Digit1');
    await expect.poll(() => app.evaluate(() => JSON.parse(localStorage.getItem('wave.layout') ?? '{}').bw)).toBe(64);
    await quantize();
    await expect.poll(read).toEqual(pins);
  });

  test('track lights distinguish manual mute, solo and silence through solo', async ({ app }) => {
    const lights = app.locator('.lane .audibility-light');
    await lights.nth(0).click();
    await lights.nth(1).click({ button: 'right' });
    await expect(lights.nth(0)).toHaveClass(/\bmuted\b/);
    await expect(lights.nth(1)).toHaveClass(/\bsolo\b/);
    await expect(lights.nth(2)).not.toHaveClass(/\b(on|solo|muted)\b/);
    await lights.nth(2).click();
    await expect(lights.nth(2)).toHaveClass(/\bsolo\b/);
    await lights.nth(1).click({ button: 'right' });
    await lights.nth(1).click({ button: 'right' });
    await expect(lights.nth(2)).toHaveAttribute('aria-pressed', 'true');
    await pollEngine(app, s => s.project.tracks.slice(0, 3).map(t => [t.muted, t.solo]))
      .toEqual([[true, false], [false, false], [false, false]]);
    await expect(app.locator('.menu')).toHaveCount(0);
  });

  test('right-click edits automation points and the name bar button deletes the clip', async ({ app }) => {
    const master = (await engine(app)).project.inserts[0].id;
    await app.evaluate(async id => {
      const url = '/src/state/automation.ts';
      ((await import(/* @vite-ignore */ url)) as { automate(t: unknown): void }).automate({ kind: 'insertVol', id });
    }, master);
    await pollEngine(app, s => s.project.clips.filter(c => c.kind === 'auto').length).toBe(1);
    const { project } = await engine(app);
    const clip = project.clips.find(c => c.kind === 'auto')!;
    const points = (s: Awaited<ReturnType<typeof engine>>) => s.project.automations!.find(a => a.id === clip.ref)!.points;
    const initial = project.automations!.find(a => a.id === clip.ref)!.points;
    const h = project.tracks[clip.track].h;
    const envelopeAt = async (t: number, value: number) => {
      const { x, y } = await at(app, clip.track, clip.start + t);
      // One pixel of clip border, 15 of header and three of envelope padding.
      return { x, y: y - h / 2 + 19 + (1 - value) * (h - 23) };
    };
    const added = await envelopeAt(4, 0.25);
    await app.mouse.click(added.x, added.y, { button: 'right' });
    await pollEngine(app, s => points(s).map(p => p.t)).toEqual([0, 4, clip.len]);
    const afterClick = points(await engine(app));
    expect(afterClick[1].v).toBeCloseTo(0.25, 1);

    await drag(app, await envelopeAt(6, 0.25), await envelopeAt(8, 0.75), { button: 'right' });
    await pollEngine(app, s => points(s).map(p => p.t)).toEqual([0, 4, 8, clip.len]);
    expect(points(await engine(app))[2].v).toBeCloseTo(0.75, 1);
    await app.keyboard.press(`${MOD}+z`);
    await pollEngine(app, points).toEqual(afterClick);

    await app.keyboard.down('Shift');
    await app.mouse.click(added.x, added.y, { button: 'right' });
    await app.keyboard.up('Shift');
    await expect(app.getByText('Type in value…', { exact: true })).toBeVisible();
    await app.keyboard.press('Escape');

    await app.mouse.click(added.x, added.y, { button: 'right' });
    await pollEngine(app, points).toEqual(initial);
    expect((await engine(app)).project.clips).toContainEqual(clip);
    await app.keyboard.press(`${MOD}+z`);
    await pollEngine(app, points).toEqual(afterClick);
    await app.keyboard.press(`${MOD}+y`);
    await pollEngine(app, points).toEqual(initial);

    const start = await envelopeAt(0, initial[0].v);
    await app.mouse.click(start.x + 5, start.y, { button: 'right' });
    await pollEngine(app, points).toEqual(initial.slice(1));
    const end = await envelopeAt(clip.len, initial[1].v);
    await app.mouse.click(end.x - 6, end.y, { button: 'right' });
    await expect(app.getByText('An automation needs at least one point')).toBeVisible();
    expect(points(await engine(app))).toEqual(initial.slice(1));

    // At minimum track height, the envelope still cannot be used to erase the clip.
    const lane = app.locator('.lanesCol .lane').nth(clip.track);
    const handle = await centre(lane.locator('.lresize'));
    await drag(app, handle, { ...handle, y: handle.y - h });
    const minHeight = 28;
    await pollEngine(app, s => s.project.tracks[clip.track].h).toBe(minHeight);
    const pos = await at(app, clip.track, clip.start + 4);
    await app.mouse.click(pos.x, pos.y + 7, { button: 'right' });

    const nameY = pos.y - minHeight / 2 + 8;
    await app.mouse.click(pos.x, nameY, { button: 'right' });
    await expect(app.getByText('Delete clip', { exact: true })).toBeVisible();
    await app.keyboard.press('Escape');

    const hasClip = (s: Awaited<ReturnType<typeof engine>>) => s.project.clips.some(c => c.id === clip.id);
    const grid = app.locator('.gridArea .gridCanvas').first();
    // The × is inset from the edge so the right trim grip can still be grabbed.
    await app.mouse.move(end.x - 3, nameY);
    await expect(grid).toHaveCSS('cursor', 'ew-resize');
    await app.mouse.move(end.x - 60, nameY);
    await expect(grid).not.toHaveAttribute('title', 'Delete clip');
    const remove = { x: end.x - 45, y: nameY };
    await app.mouse.move(remove.x, remove.y);
    await expect(grid).toHaveAttribute('title', 'Delete clip');
    await drag(app, remove, { x: end.x - 18, y: nameY });
    await app.mouse.move(pos.x, nameY);
    await app.mouse.move(remove.x, remove.y);
    await expect(grid).toHaveAttribute('title', 'Delete clip');
    await app.mouse.click(remove.x, remove.y);
    await pollEngine(app, hasClip).toBe(false);
    expect(points(await engine(app))).toEqual(initial.slice(1));
    await app.keyboard.press(`${MOD}+z`);
    await pollEngine(app, hasClip).toBe(true);
    expect(points(await engine(app))).toEqual(initial.slice(1));
  });

  test('an 808 slides between overlapping notes: stretch over the next, Alt+click for off and on, right-click deletes', async ({ app }) => {
    const T = 6;
    const ch = await app.evaluate(async track => {
      const mock = (window as unknown as { __waveMock: import('../src/api/backend').Backend }).__waveMock;
      const load = (url: string) => import(/* @vite-ignore */ url);
      const [P, IT, store, edit, ui] = await Promise.all(['pattern', 'instrumentTracks', 'store', 'edit', 'ui'].map(n => load(`/src/state/${n}.ts`)));
      const [id] = await P.importSources([{ path: 'lib:Standard/bass-808-metro.flac' }]);
      const { project } = await mock.getState(), c = store.allocId();
      ui.setU('bw', 88);
      IT.putSoundOnTrack(P.samplerChannel(c, project.sources.find(s => s.id === id)!, 36), track, 0);
      await edit.commit([{ op: 'putTrack', track: { ...store.plain(store.S.project.tracks[track]), h: 160 } }], 'height');
      return c as number;
    }, T);
    const func = async () => (await engine(app)).project.channels!.find(c => c.id === ch)?.func;
    const notes = async () => {
      const { project: p } = await engine(app), c = p.clips.find(c => c.track === T);
      return (p.patterns.find(x => x.id === c?.ref)?.notes ?? []).map(n => ({ step: n.step, len: n.len, key: n.p ?? 36 })).sort((a, b) => a.step - b.step);
    };
    await expect.poll(async () => (await func())?.glide).toBe(100);
    await expect.poll(async () => (await notes()).length).toBe(1);
    const box = async (beat: number, key: number) => {
      const p = await at(app, T, 0), grid = (await app.locator('.gridArea').boundingBox())!;
      const r = await app.evaluate(async ([track, key]) => {
        const load = (url: string) => import(/* @vite-ignore */ url);
        const [L, store] = [await load('/src/lib/timelineNotes.ts'), await load('/src/state/store.ts')];
        const h = 160 - 2 - 15, b = L.rowBox(L.laneRows(store.S.project, track), key, h);
        return b.y + b.h / 2 - 160 / 2 + 1 + 15;
      }, [T, key]);
      return { x: grid.x + beat * 88, y: p.y + r };
    };
    // a second note four semitones up, one beat on
    const second = await box(1.05, 40);
    await app.mouse.click(second.x, second.y);
    await expect.poll(async () => (await notes()).map(n => [n.step, n.key])).toEqual([[0, 36], [4, 40]]);
    // the first one's end dragged over the second's start: both stay whole
    const len0 = (await notes())[0].len / 4, end = await box(len0, 36);
    await drag(app, { x: end.x - 2, y: end.y }, { x: (await box(1.5, 36)).x, y: end.y });
    await expect.poll(async () => (await notes()).map(n => n.step)).toEqual([0, 4]);
    expect((await notes())[0].len).toBeGreaterThan(4);
    expect((await notes())[1].len).toBe(2);
    // Alt+click: off, then on; no note moved
    const was = await notes(), on = await box(0.4, 36);
    if (process.env.SHOT) await app.screenshot({ path: process.env.SHOT + '-on.png' });
    for (const glide of [0, 100]) {
      await app.keyboard.down('Alt');
      await app.mouse.click(on.x, on.y);
      await app.keyboard.up('Alt');
      await expect.poll(async () => (await func())?.glide).toBe(glide);
      expect((await func())?.mono).toBe(true);
      if (process.env.SHOT && !glide) await app.screenshot({ path: process.env.SHOT + '-off.png' });
    }
    expect(await notes()).toEqual(was);
    await app.mouse.click(on.x, on.y, { button: 'right' });
    await expect.poll(async () => (await notes()).map(n => n.step)).toEqual([4]);
  });

  test('draw a clip, move it, delete it, with undo and redo', async ({ app }) => {
    const T = 6; // "Track 7": empty in the sketch
    expect(await clipsOn(app, T)).toEqual([]);
    const ref = (await engine(app)).project.patterns[0];

    // Draw tool click on an empty lane: a clip of the current pattern at the snapped beat
    const p = await at(app, T, 8.2);
    await app.mouse.click(p.x, p.y);
    await pollEngine(app, s => only(s.project.clips.filter(c => c.track === T))).toEqual([{ start: 8, kind: 'pat' }]);
    const [made] = await clipsOn(app, T);
    expect(made.ref).toBe(ref.id);

    // drag it 8 beats later
    const from = await at(app, T, made.start + made.len / 2);
    const to = await at(app, T, made.start + made.len / 2 + 8);
    await drag(app, from, to);
    await pollEngine(app, s => s.project.clips.find(c => c.id === made.id)?.start).toBe(16);
    await expect.poll(async () => (await engine(app)).undoLabel).toBe('Move clips');

    // Ctrl+Z puts it back, Ctrl+Y moves it again
    await app.keyboard.press(`${MOD}+z`);
    await pollEngine(app, s => s.project.clips.find(c => c.id === made.id)?.start).toBe(8);
    await app.keyboard.press(`${MOD}+y`);
    await pollEngine(app, s => s.project.clips.find(c => c.id === made.id)?.start).toBe(16);

    // the moved clip is selected: Delete removes it, undo brings it back
    await app.keyboard.press('Delete');
    await pollEngine(app, s => s.project.clips.some(c => c.id === made.id)).toBe(false);
    await app.keyboard.press(`${MOD}+z`);
    await pollEngine(app, s => s.project.clips.find(c => c.id === made.id)?.start).toBe(16);
  });

  test('a pattern clip\'s right edge stops at the pattern\'s end (#245)', async ({ app }) => {
    const T = 6; // "Track 7": empty in the sketch
    const pat = (await engine(app)).project.patterns[0];
    const p = await at(app, T, 8);
    await app.mouse.click(p.x + 2, p.y);
    await pollEngine(app, s => s.project.clips.filter(c => c.track === T).length).toBe(1);
    const [made] = await clipsOn(app, T);
    expect(made.len).toBe(pat.len);
    // dragged far past the pattern's end: it stays one pass long, and the hint says why
    const edge = await at(app, T, made.start + made.len - 0.1);
    const far = await at(app, T, made.start + made.len + 12);
    await app.mouse.move(edge.x, edge.y);
    await app.mouse.down();
    await app.mouse.move(far.x, far.y, { steps: 8 });
    await expect(app.getByText(`the clip ends where “${pat.name}” ends`)).toBeVisible();
    await app.mouse.up();
    await expect.poll(async () => (await clipsOn(app, T))[0].len).toBe(pat.len);
    // shortened, it grows back only up to the pattern's end
    await drag(app, await at(app, T, made.start + made.len - 0.1), await at(app, T, made.start + 1));
    await expect.poll(async () => (await clipsOn(app, T))[0].len).toBe(1);
    await drag(app, await at(app, T, made.start + 0.95), await at(app, T, made.start + 20));
    await expect.poll(async () => (await clipsOn(app, T))[0].len).toBe(pat.len);
  });

  test('trims a clip at bar one independently of the track header width', async ({ app }) => {
    const track = 6;
    const headerWidth = async () => (await app.locator('.lanesCol').boundingBox())!.width;
    const width = await headerWidth();
    const start = await at(app, track, 0);
    await app.mouse.click(start.x + 5, start.y);
    await expect.poll(async () => (await clipsOn(app, track)).length).toBe(1);
    const [clip] = await clipsOn(app, track);
    const beatOne = await at(app, track, 1);

    await drag(app, { x: start.x + 1, y: start.y }, { x: beatOne.x + 1, y: start.y });
    await expect.poll(async () => (await clipsOn(app, track))[0].start).toBe(1);
    expect(await headerWidth()).toBe(width);

    const end = await at(app, track, clip.len);
    const shorter = await at(app, track, clip.len - 1);
    // Ten pixels inside the displayed right edge is part of the wider body grip.
    await drag(app, { x: end.x - 11, y: end.y }, { x: shorter.x - 11, y: shorter.y });
    await expect.poll(async () => (await clipsOn(app, track))[0].len).toBe(clip.len - 2);

    await drag(app, { x: start.x - 2, y: start.y }, { x: start.x + 22, y: start.y });
    await expect.poll(headerWidth).toBe(width + 24);
    expect((await clipsOn(app, track))[0].len).toBe(clip.len - 2);
  });

  test('double-clicking the left edge of a sample at bar one opens the Sample editor', async ({ app }) => {
    const track = 6;
    await app.evaluate(track => {
      const mock = (window as unknown as { __waveMock: { importAudio(a: { paths: string[]; track: number; beat: number }): Promise<unknown> } }).__waveMock;
      return mock.importAudio({ paths: ['Drum Loop.wav'], track, beat: 0 });
    }, track);
    const pos = await at(app, track, 0);
    await app.mouse.dblclick(pos.x + 1, pos.y);
    await expect(app.locator('.smpwin')).toBeVisible();
  });

  test('a longer pattern grows its clips up to the next clip, says so, and undoes in one step (#245)', async ({ app }) => {
    const T = 6;
    const pat = (await engine(app)).project.patterns[0];
    const L = pat.len;
    // two clips of the current pattern, two beats apart (separate clicks, not a double-click)
    for (const [i, b] of [0.2, L + 2.2].entries()) {
      const q = await at(app, T, b);
      await app.mouse.click(q.x, q.y);
      await pollEngine(app, s => s.project.clips.filter(c => c.track === T).length).toBe(i + 1);
      await app.keyboard.press('Escape');
    }
    expect((await clipsOn(app, T)).map(c => [c.start, c.len]).sort((a, b) => a[0] - b[0])).toEqual([[0, L], [L + 2, L]]);
    // "+ bar" in the Channel Rack
    await app.getByRole('button', { name: 'Channel rack' }).click();
    await app.locator('.rackwin').getByTitle('Add an empty bar at the end (kept even while empty)').click();
    await pollEngine(app, s => s.project.clips.filter(c => c.track === T).sort((a, b) => a.start - b.start).map(c => c.len)).toEqual([L + 2, L + 4]);
    const note = app.getByText(`“${pat.name}” is now`);
    await expect(note).toBeVisible();
    await expect(note).toContainText('stopped at the next clip: 1');
    await app.getByRole('button', { name: 'Undo', exact: true }).click();
    await pollEngine(app, s => [s.project.patterns[0].len, ...s.project.clips.filter(c => c.track === T).map(c => c.len)]).toEqual([L, L, L]);
    await expect(note).toHaveCount(0);
  });

  test('clicking a pattern clip makes its pattern the current one', async ({ app }) => {
    const { patterns, clips } = (await engine(app)).project;
    const sel = app.locator('.patselbtn');
    await expect(sel).toContainText(patterns[0].name);
    const other = clips.find(c => c.kind === 'pat' && c.ref !== patterns[0].id)!;
    const name = patterns.find(p => p.id === other.ref)!.name;
    const p = await at(app, other.track, other.start + Math.min(1, other.len / 2));
    await app.mouse.click(p.x, p.y);
    await expect(sel).toContainText(name);
  });

  test('the clip header opens its menu, and a body right-click or the Delete tool removes the clip', async ({ app }) => {
    const before = (await engine(app)).project.clips;
    const victim = before.find(c => c.track === 0)!;
    const p = await at(app, 0, victim.start + 1);
    const tracks = (await engine(app)).project.tracks;
    // the name bar: the top 15 px of the clip (one px below the lane's top edge)
    const head = { x: p.x, y: p.y - tracks[0].h / 2 + 8 };
    await app.mouse.click(head.x, head.y, { button: 'right' });
    await expect(app.getByText('Rename pattern…', { exact: true })).toBeVisible();
    expect((await engine(app)).project.clips.some(c => c.id === victim.id)).toBe(true);
    await app.keyboard.press('Escape');
    await app.mouse.click(p.x, p.y, { button: 'right' });
    await pollEngine(app, s => s.project.clips.some(c => c.id === victim.id)).toBe(false);

    await app.getByRole('radio', { name: /^Delete \(D\)/ }).click();
    await expect(app.getByRole('radio', { name: /^Delete \(D\)/ })).toBeChecked();
    const next = before.find(c => c.track === 1)!;
    const q = await at(app, 1, next.start + 1);
    await app.mouse.click(q.x, q.y);
    await pollEngine(app, s => s.project.clips.some(c => c.id === next.id)).toBe(false);
    expect((await engine(app)).project.clips).toHaveLength(before.length - 2);
  });

  test('Slip tool (S): a drag slides the audio inside the clip, stops at its ends, Esc cancels, one undo step', async ({ app }) => {
    const T = 6;
    const ids = await app.evaluate(track => {
      const mock = (window as unknown as { __waveMock: { importAudio(a: { paths: string[]; track: number; beat: number }): Promise<{ clipIds: number[] }> } }).__waveMock;
      return mock.importAudio({ paths: ['Drum Loop.wav'], track, beat: 4 });
    }, T);
    const id = ids.clipIds[0];
    const clip = () => engine(app).then(s => s.project.clips.find(c => c.id === id)!);
    const shape = () => clip().then(c => ({ start: c.start, len: c.len, offset: c.offset }));
    await expect.poll(shape).toEqual({ start: 4, len: 16, offset: 0 });
    // the whole sample shows: nothing to slip yet
    await app.keyboard.press('s');
    await expect(app.getByRole('radio', { name: /^Slip \(S\)/ })).toHaveAttribute('aria-checked', 'true');
    const body = async (beat: number) => { const p = await at(app, T, beat); return { x: p.x, y: p.y + 10 }; };
    await drag(app, await body(10), await body(12));
    await expect(app.getByText(/Nothing to slip/)).toBeVisible();
    expect(await shape()).toEqual({ start: 4, len: 16, offset: 0 });

    // trim it to beats 8–16 of the timeline (4 beats into the sample) with the Draw tool
    await app.keyboard.press('p');
    const end = await body(20), to = await body(16);
    await drag(app, { x: end.x - 3, y: end.y }, { x: to.x - 3, y: to.y });
    await expect.poll(async () => (await clip()).len).toBe(12);
    const st = await body(4), st2 = await body(8);
    await drag(app, { x: st.x + 3, y: st.y }, { x: st2.x + 3, y: st2.y });
    await expect.poll(shape).toEqual({ start: 8, len: 8, offset: 4 });

    // slip two beats later: the clip stays, the offset takes the move
    await app.keyboard.press('s');
    await drag(app, await body(12), await body(14));
    await expect.poll(shape).toEqual({ start: 8, len: 8, offset: 2 });
    await expect.poll(async () => (await engine(app)).undoLabel).toBe('Slip clips');

    // dragged far past the sample's start and end: held there
    await drag(app, await body(12), await body(40));
    await expect.poll(shape).toEqual({ start: 8, len: 8, offset: 0 });
    const from = await body(12), far = await body(-20);
    await app.mouse.move(from.x, from.y);
    await app.mouse.down();
    await app.mouse.move(Math.max(0, far.x), far.y, { steps: 8 });
    await expect(app.getByText(/at its end/)).toBeVisible();
    await expect.poll(shape).toEqual({ start: 8, len: 8, offset: 8 });
    // Esc mid-drag puts the audio back; the release then changes nothing
    await app.keyboard.press('Escape');
    await expect(app.getByText('Slip cancelled')).toBeVisible();
    await app.mouse.up();
    await expect.poll(shape).toEqual({ start: 8, len: 8, offset: 0 });

    // each slip is one undo step
    await app.keyboard.press(`${MOD}+z`);
    await expect.poll(shape).toEqual({ start: 8, len: 8, offset: 2 });
    await app.keyboard.press(`${MOD}+z`);
    await expect.poll(shape).toEqual({ start: 8, len: 8, offset: 4 });

    // Alt slips off the grid, on the fine free grid (1/256 beat)
    await app.keyboard.down('Alt');
    const mid = await body(12);
    await drag(app, mid, { x: mid.x - 5, y: mid.y });
    await app.keyboard.up('Alt');
    await expect.poll(async () => (await clip()).offset).not.toBe(4);
    const off = (await clip()).offset;
    expect(off).toBeGreaterThan(4);
    expect(off).toBeLessThan(4.5);
    expect((off * 256) % 1).toBe(0);
    expect((off * 8) % 1).not.toBe(0);
  });

  test('Ctrl+right-drag zoom box: locks to whole lanes, the view shows exactly the box, Ctrl+right-click goes back', async ({ app }) => {
    const view = () => app.evaluate(() => {
      const sc = document.querySelector('.plscroll')!, grid = document.querySelector<HTMLElement>('.gridArea')!;
      const head = document.querySelector('.lanesCol')!.getBoundingClientRect().width, ruler = document.querySelector('.rulerRow')!.getBoundingClientRect().height;
      return { x: sc.scrollLeft, y: sc.scrollTop, w: sc.clientWidth - head, h: sc.clientHeight - ruler, gridW: grid.getBoundingClientRect().width };
    });
    const heights = () => engine(app).then(s => s.project.tracks.map(t => t.h));
    const v0 = await view(), h0 = await heights();
    const bw0 = 22, total = v0.gridW / bw0;
    // from the middle of lane 2 at beat 8 to the middle of lane 4 at beat 20
    const a = await at(app, 1, 8), b = await at(app, 3, 20);
    await app.keyboard.down('Control');
    await app.mouse.move(a.x, a.y);
    await app.mouse.down({ button: 'right' });
    await app.mouse.move(b.x, b.y, { steps: 8 });
    // the box's top and bottom sit on lane boundaries while it is drawn
    const grid = (await app.locator('.gridArea').boundingBox())!, box = (await app.locator('.zoombox').boundingBox())!;
    expect(box.y - grid.y).toBeCloseTo(h0[0], 0);
    expect(box.y + box.height - grid.y).toBeCloseTo(h0[0] + h0[1] + h0[2] + h0[3], 0);
    await app.mouse.up({ button: 'right' });
    await app.keyboard.up('Control');

    // the marked time fills the view across, the marked lanes fill it down
    await expect.poll(async () => { const v = await view(); return Math.round(v.x / (v.gridW / total) * 1000) / 1000; }).toBe(8);
    const v1 = await view(), bw1 = v1.gridW / total;
    expect((v1.x + v1.w) / bw1).toBeCloseTo(20, 6);
    await expect.poll(async () => { const h = await heights(); return h[1] + h[2] + h[3]; }).toBe(v1.h);
    await expect.poll(async () => (await view()).y).toBe((await heights())[0]);
    // lane heights are view state: no undo step
    expect((await engine(app)).undoLabel ?? null).toBeNull();

    // a plain Ctrl+right-click goes back: zoom, scroll and lane heights
    await app.keyboard.down('Control');
    await app.mouse.click(a.x, a.y, { button: 'right' });
    await app.keyboard.up('Control');
    await expect.poll(async () => { const v = await view(); return [v.x, v.y, Math.round(v.gridW / total)]; }).toEqual([v0.x, v0.y, bw0]);
    await expect.poll(heights).toEqual(h0);
  });

  test('dragging a lane header reorders the lanes with their clips; Esc cancels; undo restores', async ({ app }) => {
    const names = () => engine(app).then(s => s.project.tracks.map(t => t.name));
    const start = await names();
    const firstClips = (await clipsOn(app, 0)).map(c => c.id).sort();
    const lane = (i: number) => app.locator('.lanesCol .lane').nth(i);
    const b0 = (await lane(0).boundingBox())!, b2 = (await lane(2).boundingBox())!;
    const from = { x: b0.x + 60, y: b0.y + 12 }, to = { x: b0.x + 60, y: b2.y + b2.height - 4 };

    // lift past a few px: the lane shows lifted and the drop line where it lands; Esc puts it back
    await app.mouse.move(from.x, from.y);
    await app.mouse.down();
    await app.mouse.move(to.x, to.y, { steps: 10 });
    await expect(lane(0)).toHaveClass(/lifted/);
    await expect(app.locator('.laneDropLine')).toBeVisible();
    await app.keyboard.press('Escape');
    await expect(app.locator('.laneDropLine')).toBeHidden();
    await app.mouse.up();
    expect(await names()).toEqual(start);

    // a drag to below the third lane moves the first there, with its clips
    await drag(app, from, to, { steps: 10 });
    await expect.poll(names).toEqual([start[1], start[2], start[0], ...start.slice(3)]);
    expect((await clipsOn(app, 2)).map(c => c.id).sort()).toEqual(firstClips);
    await app.keyboard.press(`${MOD}+z`);
    await expect.poll(names).toEqual(start);
    expect((await clipsOn(app, 0)).map(c => c.id).sort()).toEqual(firstClips);
  });
});
