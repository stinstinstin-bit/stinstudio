// Explicit opt-in; no project edit until capture succeeds. The engine owns the buffer.
import { be } from '../api/backend';
import { replaceState } from './store';
import { selChan, setCurPattern, openRoll } from './pattern';
import { say } from './ui';
import { notify } from './notice';
export async function armMidiCapture() {
  const channel = selChan();
  if (!channel) return say('Select an instrument to capture MIDI');
  try {
    await be().midiCaptureArm(channel.id);
    say('MIDI capture armed: ' + channel.name + '. Play a phrase while stopped, then Capture MIDI.');
  } catch (e) { say(String(e)); notify(String(e)); }
}
export async function clearMidiCapture() {
  try { await be().midiCaptureClear(); say('MIDI capture cleared and disarmed'); }
  catch (e) { say(String(e)); notify(String(e)); }
}
export async function captureMidi() {
  try {
    const id = await be().midiCaptureCommit();
    const state = await be().getState();
    replaceState(state);
    setCurPattern(id, true);
    openRoll(state.project.patterns.find(p => p.id === id)?.notes[0]?.ch);
    say('Captured MIDI as a new editable pattern');
  } catch (e) { say(String(e)); notify(String(e)); }
}
