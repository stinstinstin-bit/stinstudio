// "Fit to my voice": rap for twenty seconds without a beat, and every vocal sound is set for that voice
// and microphone. Several people, or microphones, can each have one.
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { stop } from './actions';
import { audioStatus, openAudioSettings, warnIfNoAudio } from './audioWatch';
import { commit } from './edit';
import { notify } from './notice';
import { rawOf, S } from './store';
import { openRename, U, type MenuItem } from './ui';
import { compParams, refitOps } from './vocalRec';
import { forgetVoice, saveVoice, useVoice, voice, voices } from './voices';

const SECS = 20;
/** The room this close under the voice is heard on the take. */
const NOISY_DB = 30;
let busy = false;

/** Sets the armed vocal track for the voice in use; the next ones are made for it. */
async function refit() {
  const p = rawOf(S.project), arm = p.tracks.find(x => x.arm), ins = arm && p.inserts.find(m => m.id === arm.insert && m.id !== 0);
  const ops = ins ? refitOps(ins) : [];
  if (ops.length) await commit(ops, t('d.fit.label'));
}
export async function fitVoice(name = voice()?.name) {
  if (busy || warnIfNoAudio()) return;
  busy = true;
  if (U.playing || U.patPlaying) await stop();
  let left = SECS;
  const tick = () => notify(t('d.fit.go', { n: left }), [], 2500);
  tick();
  const iv = setInterval(() => { if (--left > 0) tick(); }, 1000);
  try {
    const fit = await be().fitVoice(SECS, compParams());
    clearInterval(iv);
    const mic = audioStatus()?.input, base = mic ?? t('d.fit.voice');
    let own = name ?? base; for (let n = 2; !name && voices().some(v => v.name === own); n++) own = `${base} ${n}`;
    saveVoice({ ...fit, name: own });
    await refit();
    const noisy = fit.voiceDb - fit.roomDb < NOISY_DB;
    notify(t('d.fit.done') + (fit.deessThr != null ? ' ' + t('d.fit.s') : '') + (noisy ? ' ' + t('d.fit.noisy') : ''), [
      { label: t('d.fit.name'), act: () => openRename(window.innerWidth / 2, 120, own, v => { const x = voices().find(y => y.name === own); if (x && v.trim()) { forgetVoice(own); saveVoice({ ...x, name: v.trim() }); } }) },
      { label: t('d.lvl.again'), act: () => void fitVoice(own) },
    ], 20000);
  } catch (e) {
    notify(t('d.act.err', { err: String(e).replace(/^Error: /, '') }), [{ label: t('d.lvl.again'), act: () => void fitVoice(name) }, { label: t('d.vrec.mic'), act: openAudioSettings }], 20000);
  } finally { clearInterval(iv); busy = false; }
}
const use = (name: string | null) => { useVoice(name); void refit(); };

/** Its part of the microphone button's menu. */
export function fitMenu(): MenuItem[] {
  const go: MenuItem = { t: 'item', label: t(voices().length ? 'd.fit.new' : 'd.fit.btn'), title: t('d.fit.tip'), act: () => void fitVoice(undefined) };
  if (!voices().length) return [go];
  return [{ t: 'sub', label: t('d.fit.menu', { name: voice()?.name ?? t('d.fit.none') }), items: [
    ...voices().map((v): MenuItem => ({ t: 'item', label: v.name, checked: voice()?.name === v.name, act: () => use(v.name) })),
    { t: 'item', label: t('d.fit.none'), title: t('d.fit.noneTip'), checked: !voice(), act: () => use(null) },
    { t: 'sep' }, go,
    ...(voice() ? [{ t: 'item', label: t('d.fit.redo', { name: voice()!.name }), act: () => void fitVoice() } as MenuItem, { t: 'item', label: t('d.fit.forget', { name: voice()!.name }), danger: true, act: () => forgetVoice(voice()!.name) } as MenuItem] : []),
  ] }];
}
