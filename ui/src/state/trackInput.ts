// Each track's own input: which channels of the audio interface it records and hears. Tracks armed
// with different inputs record together, each into takes of its own; two on the same input take turns.
import { be } from '../api/backend';
import type { Id, InputInfo, Op, Track, TrackInput } from '../api/types';
import { t } from '../lib/i18n';
import { createSignal } from '../lib/reactive';
import { applyAudioConfig, audioStatus, openAudioSettings } from './audioWatch';
import { commit } from './edit';
import { notify } from './notice';
import { chanById } from './pattern';
import { plain, rawOf, S } from './store';
import { say, U, type MenuItem } from './ui';

const [info, setInfo] = createSignal<InputInfo>({ name: null, channels: 0, names: [] });
export { info as inputInfo };
/** Asks which inputs the chosen device has (without opening it). */
export const refreshInputs = () => be().inputInfo().then(i => { setInfo(i); }, () => {});

/** "Guitar" or "Input 3", "Inputs 3 + 4". */
export function inputName(i: Pick<TrackInput, 'ch' | 'stereo'>): string {
  const own = info().names[i.ch];
  if (i.stereo) return own && info().names[i.ch + 1] ? `${own} + ${info().names[i.ch + 1]}` : t('d.in.pair', { a: i.ch + 1, b: i.ch + 2 });
  return own ? `${i.ch + 1} · ${own}` : t('d.in.one', { n: i.ch + 1 });
}
export const settingsInput = () => audioStatus()?.inputChannel ?? 0;
/** The channels a track takes, whatever it says or leaves to the settings. */
const chansOf = (x: Pick<Track, 'input'>) => (x.input ? (x.input.stereo ? [x.input.ch, x.input.ch + 1] : [x.input.ch]) : [settingsInput()]);
const LANES = 8;
/** Arms or disarms track `i`: the armed tracks on other inputs stay armed, one on the same input hands over. */
export function armOps(tracks: readonly Track[], i: number): { ops: Op[]; armed: number } {
  const on = !tracks[i].arm, mine = chansOf(tracks[i]);
  let left = LANES - 1;
  const want = tracks.map((x, j) => (j === i ? on : x.arm && (!on || (!chansOf(x).some(c => mine.includes(c)) && left-- > 0))));
  return { armed: want.filter(Boolean).length, ops: tracks.flatMap((x, j) => (x.arm === want[j] ? [] : [{ op: 'putTrack' as const, track: { ...plain(x), arm: want[j] } }])) };
}

export function setInput(i: number, input: TrackInput | undefined) {
  const tr = S.project.tracks[i]; if (!tr) return;
  const next: Track = { ...plain(tr), input };
  if (!input) delete next.input;
  void commit([{ op: 'putTrack', track: next }], t('d.in.label'));
  say(tr.name + ' ← ' + (input ? inputName(input) : t('d.in.settings', { name: inputName({ ch: settingsInput() }) })));
}
/** The instrument that sends its notes to a synth: the track's own, else the selected one. */
const synthOf = (tr: Track): Id | null => [tr.instrument, U.selCh].find(id => id != null && !!chanById(id)?.midiOut) ?? null;
/** Lines a hardware synth's track up: plays a few notes on it and times their sound. */
export async function lineUpSynth(i: number) {
  const tr = rawOf(S.project).tracks[i], ch = tr && synthOf(tr); if (!tr) return;
  if (ch == null) return notify(t('d.in.synthHow'), [], 15000);
  say(t('d.in.synthGo'));
  try {
    const ms = await be().measureSynth(tr.id, ch), now = S.project.tracks.findIndex(x => x.id === tr.id); if (now < 0) return;
    await commit([{ op: 'putTrack', track: { ...plain(S.project.tracks[now]), input: { ...(tr.input ?? { ch: settingsInput() }), synthMs: Math.round(ms * 100) / 100 } } }], t('d.in.synth'));
    notify(t('d.in.synthDone', { ms: ms.toFixed(1) }));
  } catch (e) { notify(t('d.act.err', { err: String(e) }), [], 15000); }
}

export function inputItems(i: number): MenuItem[] {
  const tr = S.project.tracks[i], at = tr.input, n = Math.max(info().channels, (at?.ch ?? 0) + (at?.stereo ? 2 : 1), 1);
  const item = (label: string, on: boolean, input: TrackInput | undefined): MenuItem => ({ t: 'item', label, checked: on, act: () => setInput(i, input) });
  const is = (ch: number, stereo: boolean) => at?.ch === ch && !!at.stereo === stereo;
  return [
    ...(info().name ? [{ t: 'title', label: info().name! } as MenuItem] : []),
    item(t('d.in.settings', { name: inputName({ ch: settingsInput() }) }), !at, undefined),
    ...Array.from({ length: n }, (_, ch) => item(inputName({ ch }), is(ch, false), { ch })),
    ...(n > 1 ? [{ t: 'sec', label: t('d.in.stereo') } as MenuItem, ...Array.from({ length: Math.floor(n / 2) }, (_, k) => item(inputName({ ch: k * 2, stereo: true }), is(k * 2, true), { ch: k * 2, stereo: true }))] : []),
    { t: 'sep' },
    { t: 'item', label: t('d.in.synth'), title: t('d.in.synthTip'), checked: at?.synthMs != null, act: () => void lineUpSynth(i) },
    ...(at?.synthMs != null ? [{ t: 'item', label: t('d.in.synthOff'), act: () => { const { synthMs: _, ...rest } = plain(at); setInput(i, rest); } } as MenuItem] : []),
    { t: 'item', label: t('d.in.device'), act: openAudioSettings },
  ];
}

// ---- levels

/** Peak of every channel, held a moment; empty while nothing listens. */
const [levels, setLevels] = createSignal<readonly number[]>([]);
/** How loud track `x` comes in (0..1) and whether it is too loud. */
export const levelOf = (x: Pick<Track, 'input'>) => { const v = Math.max(0, ...chansOf(x).map(c => levels()[c] ?? 0)); return { v, clip: v >= 0.99 }; };
const HOLD = 0.75;

/** Call once at app start. */
export function startInputs(): () => void {
  void refreshInputs();
  const off = be().on('audio-inputs', fresh => {
    const name = fresh[0]; if (!name) return;
    void refreshInputs();
    if (audioStatus()?.input === name) return;
    notify(t('d.in.here', { name }), [{ label: t('d.in.use'), act: () => { const c = audioStatus(); if (c) void applyAudioConfig({ host: c.host, output: c.output, input: name, sampleRate: c.sampleRate, bufferSize: c.bufferSize, inputChannel: null }).then(refreshInputs); } }], 20000);
  });
  let busy = false;
  const iv = setInterval(() => {
    const on = S.transport.monitor || (S.transport.rec && S.transport.recAudio && S.transport.recSource < 0);
    if (!on) { if (levels().length) setLevels([]); return; }
    if (busy) return;
    busy = true;
    be().inputLevels().then(l => setLevels(was => l.map((v, k) => { const h = (was[k] ?? 0) * HOLD; return Math.max(v, h < 1e-3 ? 0 : h); })), () => {}).finally(() => { busy = false; });
  }, 90);
  return () => { clearInterval(iv); void off.then(f => f()); };
}
