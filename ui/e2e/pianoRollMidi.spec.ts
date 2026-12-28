import type { MockBackend } from '../src/api/mock';
import { expect, MOD, test } from './fixtures';

type MockWindow = Window & { __waveMock: MockBackend };

test('Piano roll lights held MIDI keys and clears each key on release or disconnect', async ({ app }) => {
  const mockKey = (key: number, velocity: number) =>
    app.evaluate(([k, v]) => (window as unknown as MockWindow).__waveMock.mockMidiKey(k, v), [key, velocity] as const);
  const connect = (id: string | null) =>
    app.evaluate(device => (window as unknown as MockWindow).__waveMock.midiSelectDevice(device), id);

  await connect('mock-keys');
  await app.keyboard.press('F7');
  const roll = app.locator('.rollwin .parea > canvas');
  await expect(roll).toBeVisible();
  await expect(roll).toHaveAttribute('data-score-state', 'roll');
  // Read a thin strip inside the painted keys (no text, note grid or playhead). Compare it
  // with itself rather than hard-coding theme colours or DPI.
  const keyStrip = () => roll.evaluate((canvas: HTMLCanvasElement) =>
    Array.from(canvas.getContext('2d')!.getImageData(3, 0, 1, canvas.height).data).join(','));
  const empty = await keyStrip();

  await mockKey(60, 90);
  await expect.poll(keyStrip).not.toBe(empty);
  const first = await keyStrip();
  await mockKey(64, 90);
  await expect.poll(keyStrip).not.toBe(first);
  if (process.env.PIANO_MIDI_SCREENSHOT) await app.screenshot({ path: process.env.PIANO_MIDI_SCREENSHOT });

  await mockKey(64, 0);
  await expect.poll(keyStrip).toBe(first);
  await app.keyboard.press(`${MOD}+t`);
  await app.keyboard.down('KeyA'); // the typing keyboard's default MIDI pitch is also 60
  await mockKey(60, 0);
  await expect.poll(keyStrip).toBe(first);
  await app.keyboard.up('KeyA');
  await expect.poll(keyStrip).toBe(empty);

  await mockKey(60, 90);
  await mockKey(64, 90);
  await expect.poll(keyStrip).not.toBe(empty);
  await connect(null);
  await expect.poll(keyStrip).toBe(empty);
});
