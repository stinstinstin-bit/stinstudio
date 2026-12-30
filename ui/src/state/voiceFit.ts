// "Fit to my voice": rap for twenty seconds without a beat, and every vocal sound is set for that voice
// and microphone. Several people, or microphones, can each have one.
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { audioStatus, openAudioSettings, refreshAudioStatus, warnIfNoAudio } from './audioWatch';
import { acceptReply, enqueue, projectRevision } from './edit';
import { notify } from './notice';
import { S } from './store';
import { openRename, U, type MenuItem } from './ui';
import { compParams, refitOps } from './vocalRec';
import { forgetVoice, saveVoice, setupCompatibility, useVoice, voice, voiceForSetup, voices } from './voices';

const SECS = 20;
/** The room this close under the voice is heard on the take. */
const NOISY_DB = 30;
let busy = false;

/** Sets the armed vocal track for the voice in use; the next ones are made for it. */
async function refit(expected=projectRevision()) {
  const result=await enqueue(async()=>{
    const live=await be().getState();if(live.revision!==expected)return null;
    const p=live.project,arm=p.tracks.find(x=>x.arm),ins=arm&&p.inserts.find(m=>m.id===arm.insert&&m.id!==0);
    const ops=ins?refitOps(ins):[];if(!ops.length)return null;
    await be().applyOps(ops,{label:t('d.fit.label'),ifRevision:expected});return be().getState();
  });
  if(result)acceptReply(result);
  return result!=null;
}
export async function fitVoice(name?:string) {
  if (busy || warnIfNoAudio()) return;
  if (U.playing || U.patPlaying || U.previewing || S.transport.playing || S.transport.rec || S.transport.monitor) {notify(t('d.fit.idle'));return;}
  busy = true;
  const revision=projectRevision();
  let left = SECS;
  const tick = () => notify(t('d.fit.go', { n: left }), [], 2500);
  tick();
  const iv = setInterval(() => { if (--left > 0) tick(); }, 1000);
  try {
    const fit = await be().fitVoice(SECS, compParams());
    clearInterval(iv);
    await refreshAudioStatus();
    const mic = fit.setup?.actualInput ?? audioStatus()?.input, base = mic ?? t('d.fit.voice');
    let own = name ?? base; for (let n = 2; !name && voices().some(v => v.name === own); n++) own = `${base} ${n}`;
    saveVoice({ ...fit, name: own, fittedAt:new Date().toISOString() });
    const applied=await refit(revision);
    const noisy = fit.voiceDb - fit.roomDb < NOISY_DB;
    const message=!voiceForSetup()?t('d.fit.savedMismatch'):applied?t('d.fit.done'):t('d.fit.saved');
    notify(message + (fit.deessThr != null ? ' ' + t('d.fit.s') : '') + (noisy ? ' ' + t('d.fit.noisy') : ''), [
      { label: t('d.fit.name'), act: () => openRename(window.innerWidth / 2, 120, own, v => { const x = voices().find(y => y.name === own); if (x && v.trim()) { forgetVoice(own); saveVoice({ ...x, name: v.trim() }); } }) },
      { label: t('d.lvl.again'), act: () => void fitVoice(own) },
    ], 20000);
  } catch (e) {
    notify(t('d.act.err', { err: String(e).replace(/^Error: /, '') }), [{ label: t('d.lvl.again'), act: () => void fitVoice(name) }, { label: t('d.vrec.mic'), act: openAudioSettings }], 20000);
  } finally { clearInterval(iv); busy = false; }
}
const use = (name: string | null) => { useVoice(name); void refit().catch(e=>notify(t('d.act.err',{err:String(e)}))); };

/** Its part of the microphone button's menu. */
export function fitMenu(): MenuItem[] {
  const go: MenuItem = { t: 'item', label: t(voices().length ? 'd.fit.new' : 'd.fit.btn'), title: t('d.fit.tip'), act: () => void fitVoice(undefined) };
  if (!voices().length) return [go];
  const selected=voice();
  const active=voiceForSetup();
  const note=(v:NonNullable<typeof selected>)=>{
    const state=setupCompatibility(v,audioStatus());
    return state==='match'?'':t(state==='mismatch'?'d.fit.mismatch':'d.fit.unverified');
  };
  return [{ t: 'sub', label: t('d.fit.menu', { name: selected ? selected.name+(active?'':` · ${t('d.fit.inactive')}`) : t('d.fit.none') }), items: [
    ...voices().map((v): MenuItem => ({ t: 'item', label: v.name+(note(v)?` · ${note(v)}`:''), title: v.setup?`${v.setup.actualInput} · ${v.setup.inputChannel+1} · ${v.setup.inputRate} Hz${note(v)?` · ${t('d.fit.useManual')}`:''}`:t('d.fit.useManual'), checked: active?.name === v.name, act: () => use(v.name) })),
    { t: 'item', label: t('d.fit.none'), title: t('d.fit.noneTip'), checked: !selected, act: () => use(null) },
    { t: 'sep' }, go,
    ...(selected ? [{ t: 'item', label: t('d.fit.redo', { name: selected.name }), act: () => void fitVoice(selected.name) } as MenuItem, { t: 'item', label: t('d.fit.forget', { name: selected.name }), danger: true, act: () => forgetVoice(selected.name) } as MenuItem] : []),
  ] }];
}
