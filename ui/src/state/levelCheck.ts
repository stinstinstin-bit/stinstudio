// "Check my mic level": listens to a few seconds of the loudest line, says in plain words whether it
// fits, and turns the microphone up or down when asked to. Records nothing.
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { judgeLevel } from '../lib/micLevel';
import { stop } from './actions';
import { openAudioSettings, warnIfNoAudio } from './audioWatch';
import { notify, type NoticeAction } from './notice';
import { S, setTransport } from './store';
import { tele } from './telemetry';
import { say, U } from './ui';

/** Voice wanted before the answer, and how long to wait for it. */
const VOICE_MS = 2000, WAIT_MS = 9000, STEP_MS = 30;
/** Counts as voice rather than the room. */
const VOICE = 0.006;
let run = 0;
/** Record was turned on for the check, so the check turns it off again. */
let opened = false;

export async function checkLevel() {
  if (warnIfNoAudio()) return;
  if (U.playing) await stop();
  const mine = ++run;
  // Record opens the microphone without playing it back: no howling on speakers
  try {
    if (!S.transport.monitor && !S.transport.rec) { setTransport(await be().transportSet({ rec: true, recAudio: true, recSource: -1 })); opened = true; }
  }
  catch (e) { say(t('d.act.err', { err: String(e) })); return; }
  notify(t('d.lvl.go'), [], WAIT_MS + 1000);
  let peak = 0, voiced = 0;
  const t0 = performance.now();
  // a microphone just opened gives a click or silence first
  while (performance.now() - t0 < WAIT_MS && voiced < VOICE_MS) {
    await new Promise(r => setTimeout(r, STEP_MS));
    if (mine !== run) return; // pressed again: the newer check goes on
    if (performance.now() - t0 < 250) continue;
    const v = tele.frame.inLevel;
    peak = Math.max(peak, v);
    if (v > VOICE) voiced += STEP_MS;
  }
  if (opened) try { opened = false; setTransport(await be().transportSet({ rec: false })); } catch (e) { console.warn(e); }
  const again: NoticeAction = { label: t('d.lvl.again'), act: () => void checkLevel() };
  const mic: NoticeAction = { label: t('d.vrec.mic'), act: openAudioSettings };
  const v = judgeLevel(peak);
  if (v.kind === 'none') return notify(t('d.lvl.none'), [mic, again], 15000);
  if (v.kind === 'good') return notify(t('d.lvl.good'));
  const { kind, change } = v;
  notify(t(kind === 'low' ? 'd.lvl.low' : 'd.lvl.high'), [{ label: t('d.lvl.set'), act: () => void setMic(change, again) }, again], 20000);
}

async function setMic(change: number, again: NoticeAction) {
  const done = await be().micGain(change).catch(() => null);
  // no volume of its own, or already at its end
  const set = done != null && Math.abs(done) >= 0.5;
  notify(t(set ? 'd.lvl.isSet' : change > 0 ? 'd.lvl.knobUp' : 'd.lvl.knobDown'), [again], 20000);
}
