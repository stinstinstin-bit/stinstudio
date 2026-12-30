// Shared set-up for the journeys: a booted app with the first-run welcome closed, the engine's
// state read straight from the MockBackend (the app's single source of truth, which the page
// publishes on `window.__waveMock` for dev tools), and a guard that fails a test on any uncaught
// page error. Canvas views (Playlist, Piano roll, Channel Rack) are asserted through that state,
// never through pixels.
import { expect, test as base, type Locator, type Page } from '@playwright/test';
import type { StateDto } from '../src/api/types';

export { expect };

/** The engine's current state (what undo, save and playback see), not the UI's optimistic copy. */
export const engine = (page: Page): Promise<StateDto> =>
  page.evaluate(() => (window as unknown as { __waveMock: { getState(): Promise<StateDto> } }).__waveMock.getState());

/** Poll the engine until `pick(state)` passes `check` (an edit is answered asynchronously). */
export const pollEngine = <T>(page: Page, pick: (s: StateDto) => T) => expect.poll(async () => pick(await engine(page)));

/** The centre of a locator's box, in page coordinates. */
export async function centre(l: Locator) {
  const b = (await l.boundingBox())!;
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
}

/** The locator's box stays within a pixel of `box0`: polled, so a refit that is still landing
 *  resolves instead of racing the read, and tolerant, because sub-pixel text layout varies a
 *  hair between machines (a 1/16 px of width). A real move — a part shown or hidden — is
 *  way past a pixel and still fails this. */
export async function boxStays(l: Locator, box0: { x: number; y: number; width: number; height: number }) {
  await expect.poll(async () => {
    const b = await l.boundingBox();
    return !!b && Math.abs(b.x - box0.x) < 1 && Math.abs(b.y - box0.y) < 1 && Math.abs(b.width - box0.width) < 1 && Math.abs(b.height - box0.height) < 1;
  }).toBe(true);
}

/** A press-move-release drag with intermediate moves (canvas views act on pointermove, not on the jump). */
export async function drag(page: Page, from: { x: number; y: number }, to: { x: number; y: number }, opts: { button?: 'left' | 'right'; steps?: number } = {}) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down({ button: opts.button ?? 'left' });
  await page.mouse.move(to.x, to.y, { steps: opts.steps ?? 8 });
  await page.mouse.up({ button: opts.button ?? 'left' });
}

/** Ctrl on Windows/Linux, Meta on macOS: the app accepts either for its shortcuts. */
export const MOD = process.platform === 'darwin' ? 'Meta' : 'Control';

/**
 * The toolbar has refit (lib/toolbarFit.ts). A change outside its ticking parts (the unsaved-
 * changes dot after an edit, a button shown or hidden) refits it on the next animation frame,
 * and near a fit level's edge that hides or shows a part (the Ctrl+K key cap is 20 px): a box
 * measured before that frame is not where it ends up. Two frames: the refit's, then its layout.
 */
export async function toolbarSettled(page: Page) {
  await page.evaluate(() => new Promise<void>(r => requestAnimationFrame(() => requestAnimationFrame(() => r()))));
}

/** The first start asks for Light or Dark, once; everything else waits behind it. */
export const pickLight = (page: Page) => page.getByRole('dialog', { name: 'Choose your edition' }).getByRole('radio', { name: 'White Label', exact: true }).click();

export const test = base.extend<{ app: Page }>({
  app: async ({ page }, use) => {
    const errors: string[] = [];
    page.on('pageerror', e => errors.push(e.message));
    // Knob drags lock the pointer. Under the lock a headless browser's synthetic mouse moves report
    // unreliable movementY (whole pixels locally, dropped moves on CI's Linux), so the journeys drive
    // the unlocked drag; the locked path is covered by the unit tests (ui/Knob.test.tsx).
    await page.addInitScript(() => { delete (Element.prototype as { requestPointerLock?: unknown }).requestPointerLock; });
    // Application readiness is asserted by the edition and welcome dialogs below,
    // not by waiting for every decorative image or audio resource to finish.
    await page.goto('/', { waitUntil: 'domcontentloaded' });
    await pickLight(page);
    // a fresh profile opens the guided start; the journeys leave it for the full studio and keep the sketch the mock starts with
    const welcome = page.getByRole('dialog', { name: 'Make your first beat' });
    await welcome.getByRole('button', { name: 'Full studio' }).first().click();
    await expect(welcome).toBeHidden();
    await use(page);
    expect(errors, 'uncaught errors in the page').toEqual([]);
  },
});
