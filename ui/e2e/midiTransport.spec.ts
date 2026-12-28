import type { MockBackend } from '../src/api/mock';
import type { MidiTransportButton } from '../src/api/types';
import { expect, MOD, pollEngine, test } from './fixtures';

type MockWindow = Window & { __waveMock: MockBackend };
const note = (number: number): MidiTransportButton => ({ kind: 'note', channel: 0, number });

test('learns an isolated controller, preserves mappings across projects and removes one', async ({ app }) => {
  const send = (button: MidiTransportButton) => app.evaluate(b => (window as unknown as MockWindow).__waveMock.sendMidiTransport(b), button);
  await app.evaluate(() => (window as unknown as MockWindow).__waveMock.midiSelectDevice('mock-keys'));
  await app.keyboard.press(`${MOD}+Alt+m`);
  const dialog = app.getByRole('dialog', { name: /^Links/ });
  await dialog.locator('summary').click();
  await dialog.getByLabel('Control input').selectOption('mock-pads');
  await expect(dialog.getByRole('status')).toHaveText('Mock Pad Controller');
  const learn = async (action: string, key: number) => {
    const row = dialog.locator(`[data-transport-action="${action}"]`);
    await row.getByRole('button', { name: 'Learn', exact: true }).click();
    await expect(row.getByText('Press a hardware button…')).toBeVisible();
    await send(note(key));
    await expect(row.getByRole('button', { name: 'Relearn', exact: true })).toBeVisible();
  };
  await learn('playPause', 48);
  await learn('stop', 49);
  await learn('record', 50);
  await expect(dialog.getByRole('status')).toHaveText('Mock Pad Controller');
  if (process.env.MIDI_TRANSPORT_SCREENSHOT) await dialog.screenshot({ path: process.env.MIDI_TRANSPORT_SCREENSHOT });
  await pollEngine(app, s => s.transport.rec).toBe(false); // learning Record did not arm it
  await dialog.getByRole('button', { name: 'Done' }).click();
  const play = app.locator('[data-act="play"]');
  await app.locator('.patsong').getByRole('button', { name: 'Pat', exact: true }).click();
  await send(note(48));
  await expect(play).toHaveClass(/\bplay\b/); // pattern preview, not song transport
  await send(note(48)); // Note On only a second time
  await expect(play).not.toHaveClass(/\bplay\b/);
  await app.evaluate(() => {
    const m = (window as unknown as MockWindow).__waveMock;
    m.sendMidiTransport({ kind: 'note', channel: 0, number: 48 });
    m.sendMidiTransport({ kind: 'note', channel: 0, number: 49 });
    m.sendMidiTransport({ kind: 'note', channel: 0, number: 50 });
  });
  await pollEngine(app, s => s.transport.rec).toBe(true);
  await expect(play).not.toHaveClass(/\bplay\b/);
  const rec = app.locator('.toolbar button.rec');
  await rec.click(); // disarm before replacing the project
  await pollEngine(app, s => s.transport.rec).toBe(false);
  await app.evaluate(() => (window as unknown as MockWindow).__waveMock.projectNew());
  const recordBind = dialog.locator('[data-transport-action="record"]');
  await app.keyboard.press(`${MOD}+Alt+m`);
  await dialog.locator('summary').click();
  await expect(recordBind.getByRole('button', { name: 'Relearn' })).toBeVisible();
  await recordBind.getByRole('button', { name: 'Remove' }).click();
  await expect(recordBind.getByRole('button', { name: 'Learn', exact: true })).toBeVisible();
  await dialog.getByRole('button', { name: 'Done' }).click();
  await send(note(50));
  await pollEngine(app, s => s.transport.rec).toBe(false);
});

test('offers the Nektar profile, then toggles the playlist loop and restores it through undo', async ({ app }) => {
  await app.evaluate(async () => {
    const m = (window as unknown as MockWindow).__waveMock;
    m.mockMidiInputPorts([{ id: 'midi-1', name: 'Impact LX25+ MIDI1' }, { id: 'midi-2', name: 'Impact LX25+ MIDI2' }]);
    await m.midiSelectDevice('midi-1');
    await m.applyOps([{ op: 'setLoop', loop: { a: 2, b: 7 } }]);
  });
  await app.keyboard.press(`${MOD}+Alt+m`);
  const dialog = app.getByRole('dialog', { name: /^Links/ });
  await dialog.locator('summary').click();
  await expect(dialog.getByText('Nektar Impact LX+')).toBeVisible();
  const loopRow = dialog.locator('[data-transport-action="loop"]');
  await dialog.getByRole('button', { name: 'Apply profile' }).click();
  await expect(loopRow.getByText('CC 102', { exact: false })).toBeVisible();
  await dialog.getByRole('button', { name: 'Done' }).click();
  const cycle = () => app.evaluate(() => {
    const m = (window as unknown as MockWindow).__waveMock;
    const cc = { kind: 'cc' as const, channel: 15, number: 102 };
    m.sendMidiTransport(cc, 127);
    m.sendMidiTransport(cc, 0);
  });
  await cycle();
  await pollEngine(app, s => s.project.loop).toBeNull();
  await cycle();
  await pollEngine(app, s => s.project.loop).toEqual({ a: 2, b: 7 });
  await app.keyboard.press(`${MOD}+z`);
  await pollEngine(app, s => s.project.loop).toBeNull();
});
