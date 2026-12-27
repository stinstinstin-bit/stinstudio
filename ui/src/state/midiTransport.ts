import { be } from '../api/backend';
import type { MidiDevice, MidiTransportAction, MidiTransportConfig, MidiTransportEvent } from '../api/types';
import { t } from '../lib/i18n';
import { applyTransportProfile, type TransportProfile } from '../lib/midiTransportProfiles';
import { createSignal } from '../lib/reactive';
import { modalOpen } from '../ui/modal';
import * as A from './actions';
import { cancelCcLearn, ccLearning } from './ccArm';
import { commit, projectRevision, replacedAtOf } from './edit';
import { midiStatus } from './midi';
import { patMode } from './pattern';
import { S } from './store';
import { say, U } from './ui';

export const transportActions = ['playPause', 'stop', 'record', 'loop', 'undo', 'redo', 'togglePatternSong'] as const;
const [config, setConfig] = createSignal<MidiTransportConfig | null>(null);
const [armed, setArmed] = createSignal<{ action: MidiTransportAction; token: number; project: ReturnType<typeof replacedAtOf> } | null>(null);
const [busy, setBusy] = createSignal(false);
const [error, setError] = createSignal('');
export { config as transportConfig, armed as transportArmed, busy as transportBusy, error as transportError };
let serial = 0;
let learnQueue: Promise<void> = Promise.resolve();
let actionQueue: Promise<unknown> = Promise.resolve();
let lastLoop: { project: ReturnType<typeof replacedAtOf>; range: { a: number; b: number } } | undefined;

export const transportCcConflict = (cc: number) => [S.project.ccMaps ?? [], S.globalMaps ?? []]
  .some(maps => maps.some(m => m.enabled && m.cc === cc));

function sendArm(token: number | null) {
  const b = be();
  learnQueue = learnQueue.catch(() => {}).then(() => b.midiTransportLearn(token));
  return learnQueue;
}
export function cancelTransportLearn() {
  if (!armed()) return false;
  setArmed(null);
  void sendArm(null).catch(() => {});
  return true;
}
export function maintainTransportLearn(open: boolean, parameterArmed: boolean) {
  const a = armed();
  if (a && (!open || parameterArmed || a.project !== replacedAtOf())) cancelTransportLearn();
}
export async function armTransport(action: MidiTransportAction) {
  if (!midiStatus()?.transport?.connected || busy()) return;
  setError('');
  cancelCcLearn();
  const token = ++serial;
  setArmed({ action, token, project: replacedAtOf() });
  try { await sendArm(token); }
  catch (e) { if (armed()?.token === token) { setArmed(null); setError(String(e)); } }
}
async function save(next: MidiTransportConfig) {
  if (busy()) return;
  cancelTransportLearn();
  setBusy(true);
  setError('');
  try { setConfig(await be().midiSetTransport(next)); }
  catch (e) { setError(String(e)); }
  finally { setBusy(false); }
}
export function selectTransportInput(input: MidiDevice | null) {
  const c = config();
  if (c) void save({ ...c, input });
}
export function installTransportProfile(profile: TransportProfile, device: MidiDevice) {
  const c = config();
  if (c) void save(applyTransportProfile(c, profile, device, midiStatus()?.connected ?? null));
}
/** Makes a button of the connected keyboard do `action`, without a learn. */
export async function bindTransportButton(action: MidiTransportAction, button: MidiTransportConfig['bindings'][number]['button']) {
  const c = config(), device = midiStatus()?.transport?.connected ?? midiStatus()?.connected;
  if (!c || !device) return;
  await save({ ...c, bindings: [...c.bindings.filter(b => b.action !== action), { action, device, button }] });
}
export function removeTransportBinding(action: MidiTransportAction) {
  const c = config();
  if (c) void save({ ...c, bindings: c.bindings.filter(b => b.action !== action) });
}

async function toggleLoop(project: ReturnType<typeof replacedAtOf>) {
  if (!patMode() && S.transport.rec && U.playing) return say(t('d.mt.recordingLoop'));
  const current = S.project.loop;
  const restore = lastLoop && lastLoop.project === project ? lastLoop.range : null;
  if (!current && !restore) return say(t('d.mt.drawLoop'));
  const range = current ? { a: current.a, b: current.b } : null;
  const revision = projectRevision();
  if (await commit([{ op: 'setLoop', loop: current ? null : restore }], t('d.act.loop'), {
    guard: () => replacedAtOf() === project,
    ifRevision: revision,
  }) && range) lastLoop = { project, range };
}

export function startMidiTransport() {
  let alive = true;
  const b = be();
  setConfig(null);
  setError('');
  lastLoop = undefined;
  void b.midiGetTransport().then(c => { if (alive) setConfig(c); }, e => { if (alive) setError(String(e)); });
  const off = b.on('midi-transport', (ev: MidiTransportEvent) => {
    const st = midiStatus()?.transport;
    if (!alive || !st || ev.generation !== st.generation || ev.device.id !== st.connected?.id) return;
    const project = replacedAtOf();
    const conflict = () => ev.shared && ev.button.kind === 'cc' && transportCcConflict(ev.button.number);
    if (ev.token !== null) {
      const c = config(), a = armed();
      if (!c || a?.token !== ev.token || a.project !== project || !U.midiMaps || ccLearning()) return;
      setArmed(null);
      if (conflict()) { setError(t('d.mt.conflict')); return; }
      if (c.bindings.some(x => x.action !== a.action && x.device.id === ev.device.id && x.button.kind === ev.button.kind
        && x.button.channel === ev.button.channel && x.button.number === ev.button.number)) {
        setError(t('d.mt.duplicate')); return;
      }
      void save({ ...c, bindings: [
        ...c.bindings.filter(x => x.action !== a.action),
        { action: a.action, device: ev.device, button: ev.button },
      ] });
      return;
    }
    if (!ev.action || modalOpen() || U.midiMaps || busy() || conflict()) return;
    actionQueue = actionQueue.then(async () => {
      if (!alive || replacedAtOf() !== project || modalOpen() || U.midiMaps || busy() ||
        midiStatus()?.transport?.generation !== ev.generation || conflict()) return;
      switch (ev.action) {
        case 'playPause': return A.togglePlay();
        case 'stop': return A.stop(!(U.playing || U.patPlaying));
        case 'record': return A.toggleRec();
        case 'loop': return toggleLoop(project);
        case 'undo': return A.undo();
        case 'redo': return A.redo();
        case 'togglePatternSong': return A.switchMode(!patMode());
      }
    }).catch(e => say(String(e)));
  });
  return () => { alive = false; cancelTransportLearn(); void off.then(dispose => dispose()); };
}
