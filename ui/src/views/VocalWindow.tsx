// The Vocal window: one whole vocal sound, live. Presets on the left, autotune on its own at the top, then the steps the
// voice goes through, each with a switch and one knob. "More" opens a step's own effect. (state/vocalChain.ts)
import { createMemo, For, Show, onCleanup } from 'solid-js';
import { createSignal, watch } from '../lib/reactive';
import { clamp } from '../lib/format';
import { t, tName } from '../lib/i18n';
import { be } from '../api/backend';
import { paramDefs } from '../lib/presets';
import * as A from '../state/actions';
import { autoTweak, autoWheel, type Tweak } from '../state/automation';
import { commit } from '../state/edit';
import { plain, S } from '../state/store';
import { say, U } from '../state/ui';
import * as V from '../state/vocalChain';
import { suggestVocal, refineSuggestion, applyVocalSuggestion, type VocalSuggestion } from '../state/vocalAssistant';
import { parseVocalControl, suggestVocalControl, applyVocalControl, type VocalControlSuggestion } from '../state/vocalControls';
import { pickVocal, vocalTarget, vocalTracks } from '../state/vocalRec';
import { togglePlay } from '../state/actions';
import { prefs, setPref } from '../state/prefs';
import { pttBindingLabel } from '../lib/pttBinding';
import { armPttBinding, bindState, cancelPttBinding, clearPttBinding, cancelPtt, pttLease, pttTransportBlocked } from '../state/vocalPtt';
import { Knob, type KnobSize } from '../ui/Knob';
import { assistantInitialQuery, openStudioAssistant, studioAssistantOpen, closeStudioAssistant, assistantHistory, rememberAssistant, clearAssistantConversation } from '../state/studioAssistant';
import { reasonStudio, type EngineerPlan } from '../state/studioPlanner';
import { studioCommands } from './Palette';
import { DialogBoundary } from '../ui/PanelBoundary';
import { PanelFrame, WinControls, type Geom } from './PanelFrame';

/** Where it was left, while the app is open. */
let last: Geom | null = null;
const place = (): Geom => { const w = Math.min(980, innerWidth - 32), h = Math.min(640, innerHeight - 32); return { x: Math.round((innerWidth - w) / 2), y: Math.round((innerHeight - h) / 2), w, h }; };

export function VocalHost() {
  return <Show when={V.vocalOpen()}><DialogBoundary name={t('d.voc.title')} close={() => V.setVocalOpen(false)}><VocalWindow /></DialogBoundary></Show>;
}

function VocalWindow() {
  const [geom, setGeom] = createSignal<Geom>(last && last.x + 80 < innerWidth && last.y + 80 < innerHeight && last.w <= innerWidth && last.h <= innerHeight ? last : place());
  const target = createMemo(() => vocalTarget(S.project));
  const ins = () => target()?.insert;
  const [query, setQuery] = createSignal(''), [exchange, setExchange] = createSignal(false);
  const matches = (value: string) => query().trim().toLowerCase().split(/\s+/).filter(Boolean).every(w => value.toLowerCase().includes(w));
  const myMatches = createMemo(() => V.mine().filter(p => matches(p.name + ' ' + p.effects.map(f => f.name).join(' '))));
  const factoryMatches = createMemo(() => V.VOCAL_PRESETS.filter(p => matches([p.name,p.desc,p.group,...(p.aliases ?? []),p.tune ? 'autotune pitch correction' : 'dry no tuning', p.double ? 'double harmony wide' : '', p.dirt ? 'distortion saturation grit' : '', p.space ? 'reverb' : '',p.echo ? 'delay echo' : ''].join(' '))));
  const on = createMemo(() => V.presetOn(ins(), V.keepTune()));
  return (
    <PanelFrame name={t('d.voc.title')} geom={geom} setGeom={g => setGeom(last = { ...geom(), ...g })} z={62} class="vocwin" minW={720} minH={420} front={() => {}}
      head={<>
        <span class="wintitle">{t('d.voc.title')}</span>
        <select class="sel" title={t('d.voc.trackTip')} aria-label={t('d.voc.track')} value={String(target()?.track.id ?? '')} onChange={e => pickVocal(+e.currentTarget.value)}>
          <For each={vocalTracks(S.project)}>{v => <option value={String(v.track.id)} selected={v.track.id === target()?.track.id}>{v.track.name + (v.sung ? '' : ' (' + t('d.voc.empty') + ')')}</option>}</For>
        </select>
        <button class="smallbtn" data-vocal-exchange aria-pressed={exchange() ? 'true' : 'false'} title={t('d.voc.exchangeHint')} onClick={() => setExchange(!exchange())}>{t(exchange() ? 'd.voc.backVocals' : 'd.voc.exchange')}</button>
        <button class="smallbtn primary vocplay" title={t('d.voc.playTip')} onClick={() => void togglePlay()}>{t(U.playing ? 'd.voc.pause' : 'd.voc.play')}</button>
      </>}
      controls={<WinControls close={{ tip: t('b.pe.close'), act: () => V.setVocalOpen(false) }} />}>
      <Show when={!exchange()} fallback={<PresetExchange />}><Show when={target()} fallback={<div class="vocmain"><button class="smallbtn primary" title="Open the project-wide assistant without needing a vocal track." onClick={()=>openStudioAssistant()}>Open Studio engineer (PTT)</button><p class="vocnone">{t('d.voc.none')}</p></div>}>
        <div class="vocbody">
          <div class="voclist" role="listbox" aria-label={t('d.voc.presets')}>
            <div class="voc-search-row"><input class="sel vocsearch" type="search" data-vocal-search title={t('u.search')} aria-label={t('d.voc.searchPresets')} placeholder={t('d.voc.searchPresets')} value={query()} onInput={e => setQuery(e.currentTarget.value)} /><Show when={query()}><button class="smallbtn" title={t('d.voc.clearSearch')} aria-label={t('d.voc.clearSearch')} data-vocal-clear onClick={() => setQuery('')}>×</button></Show></div>
            <Show when={myMatches().length}>
              <h4>{t('d.voc.gMine')}</h4>
              <For each={myMatches()}>{p => <button class="vocp" title={t('d.voc.mineTip')} onClick={() => void V.loadMine(p.name)}><b>{p.name}</b></button>}</For>
            </Show>
            <For each={[['underground', 'd.voc.gUnder'], ['industry', 'd.voc.gInd']] as const}>{([g, label]) => <>
              <Show when={factoryMatches().some(p => p.group === g)}><h4>{t(label)}</h4></Show>
              <For each={factoryMatches().filter(p => p.group === g)}>{p => (
                <button class={['vocp', { on: on()?.id === p.id }]} role="option" aria-selected={on()?.id === p.id ? 'true' : 'false'} title={t('d.voc.presetTip')} onClick={() => void V.applyPreset(p)} data-vocal-preset={p.id}>
                  <b>{p.name}</b><small>{p.desc}</small>
                </button>
              )}</For>
            </>}</For>
            <Show when={!myMatches().length && !factoryMatches().length}><p class="vocnote" role="status">{t('d.voc.noPresetMatches')}</p></Show>
          </div>
          <div class="vocmain">
            <button class="smallbtn" title="Ask, plan or speak to the project-wide studio assistant." onClick={()=>openStudioAssistant()}>Studio engineer (PTT)</button>
            <Tune />
            <div class="vocgrid"><For each={V.SECTIONS.filter(s => s.id !== 'tune')}>{s => <Step s={s} />}</For></div>
            <SaveRow />
          </div>
        </div>
      </Show></Show>
    </PanelFrame>
  );
}

export function StudioAssistantHost() {
  return <Show when={studioAssistantOpen()}><DialogBoundary name="Studio engineer" close={closeStudioAssistant}><StudioAssistantPanel /></DialogBoundary></Show>;
}
function StudioAssistantPanel() {
  const [geom, setGeom] = createSignal<Geom>(place());
  return <PanelFrame name="Studio engineer" geom={geom} setGeom={g=>setGeom({...geom(),...g})} z={75} class="vocwin" minW={620} minH={400} front={()=>{}}
      head={<span class="wintitle">Studio engineer · PTT</span>} controls={<WinControls close={{tip:t('b.pe.close'),act:closeStudioAssistant}} />}>
      <div class="vocmain" style={{"overflow-y":"auto"}}><VocalEngineer /></div>
    </PanelFrame>;
}
function VocalEngineer() {
  const [general,setGeneral]=createSignal<EngineerPlan|null>(null);
  const [words, setWords] = createSignal(assistantInitialQuery()), [busy, setBusy] = createSignal(false), [preview, setPreview] = createSignal<VocalSuggestion | null>(null), [message, setMessage] = createSignal('');
  const [control, setControl] = createSignal<VocalControlSuggestion|null>(null);
  const [speaking, setSpeaking] = createSignal<'idle' | 'permission' | 'listening' | 'thinking'>('idle');
  const [holding, setHolding] = createSignal(false);
  const [speechReady,setSpeechReady]=createSignal<number|null>(null);
  watch(assistantInitialQuery,q=>{if(q)setWords(q);});
  void be().speechStatus().then(setSpeechReady).catch(()=>setSpeechReady(1));
  let alive = true, generation = 0, speechId: number | null = null;
  const cancelSpeech = () => {
    generation++; setHolding(false); setSpeaking('idle');
    if (speechId !== null) { const id = speechId; speechId = null; void be().speechEnd(id, true).catch(() => {}); }
  };
  const loseWindow = () => { if (speaking() !== 'idle') cancelSpeech(); };
  window.addEventListener('blur', loseWindow);
  onCleanup(() => { window.removeEventListener('blur', loseWindow); alive = false; cancelPttBinding(); cancelPtt(); cancelSpeech(); });
  watch(pttTransportBlocked, blocked => { if (blocked && speaking() !== 'idle') cancelSpeech(); });
  const talk = async () => {
    if (speaking() !== 'idle' || busy() || pttTransportBlocked()) return;
    const seq = ++generation, current = () => alive && seq === generation;
    let transcribed=false;
    setSpeaking('permission'); setMessage('');
    try {
      let status = await be().speechStatus();
      if (!current()) return;
      if (status === 2) status = await be().speechAuthorize();
      if (!current()) return;
      setSpeechReady(status); if (status !== 0) { setMessage(t('d.voc.speechUnavailable')); return; }
      const id = await be().speechBegin();
      if (!current()) { await be().speechEnd(id, true); return; }
      speechId = id;
      setSpeaking('listening');
      const words = await be().speechListen(id);
      if (current()) { setWords(words); setMessage(t('d.voc.speechReview')); transcribed=!!words.trim(); }
    } catch (e) { if (current()) setMessage(String(e).replace(/^Error: /,'')); }
    finally { if (current()) { speechId = null; setHolding(false); setSpeaking('idle'); if(transcribed) queueMicrotask(()=>{if(current())void plan();}); } }
  };
  const finish = () => {
    const id = speechId; if (id === null) return;
    setHolding(false); setSpeaking('thinking'); void be().speechEnd(id, false).catch(e => setMessage(String(e)));
  };
  // A hold is an input lease: release during authorization or asynchronous begin
  // cancels its generation, so a late result cannot start an unintended capture.
  const startHold = () => {
    if (holding() || busy() || speaking() !== 'idle' || pttTransportBlocked()) return false;
    setHolding(true); void talk(); return true;
  };
  const releaseHold = () => {
    if (!holding()) return;
    setHolding(false);
    if (speechId !== null && speaking() === 'listening') finish();
    else cancelSpeech();
  };
  const cancelHold = () => { if (holding()) cancelSpeech(); };
  const holdKey = (e: KeyboardEvent) => e.key === ' ' || e.key === 'Enter';
  let boundHolding=false;
  watch(pttLease, lease => {
    if (lease.held) { if (!boundHolding) boundHolding=startHold(); }
    else if (boundHolding) { boundHolding=false; if (lease.cancelled) cancelHold(); else releaseHold(); }
  });
  const plan = async () => {
    if (busy() || speaking() !== 'idle' || !words().trim()) return;
    const current = preview(), refined = current && refineSuggestion(current, words());
    if (refined) { setPreview(refined); setMessage(''); setWords(''); return; }
    setBusy(true); setMessage(''); setPreview(null); setControl(null); setGeneral(null);
    try {
      const action = parseVocalControl(words());
      if (action && vocalTarget(S.project)) setControl(suggestVocalControl(action));
      else if (vocalTarget(S.project)?.sung && /fit (?:my|the) voice|fit (?:my|the) vocal/i.test(words())) setPreview(await suggestVocal(words()));
      else {const q=words(),result=await reasonStudio(q,studioCommands());setGeneral(result);rememberAssistant(q,result.answer);}
      // Keep the question/transcript visible for review and follow-up.
    }
    catch (e) { setMessage(String(e).replace(/^Error: /,'')); }
    finally { setBusy(false); }
  };
  const apply = async () => {
    const p = preview(); if (!p || busy() || speaking() !== 'idle') return;
    setBusy(true);
    try { const ok = await applyVocalSuggestion(p); setMessage(t(ok ? 'd.voc.engineerApplied' : 'd.voc.engineerStale')); setPreview(null); }
    finally { setBusy(false); }
  };
  return <section class="vocengineer" data-vocal-engineer aria-label={t('d.voc.engineerTitle')}>
    <div class="vocengineer-row" style={{"justify-content":"space-between"}}><b>Studio engineer</b><button class="smallbtn" type="button" title="Forget this assistant conversation without changing your project." onClick={()=>{clearAssistantConversation();setGeneral(null);setMessage('');setWords('');}}>New conversation</button></div><small>Ask a question or create a sound, melody, mix or edit. Your project is never changed by speech capture alone.</small>
    <form class="vocengineer-row" onSubmit={e => { e.preventDefault(); void plan(); }}>
      <input class="sel" data-vocal-engineer-command title="Ask about StinStudio or describe the change you want." value={words()} aria-label={t('d.voc.engineerPrompt')} placeholder="Ask or tell StinStudio what to do…" onInput={e => setWords(e.currentTarget.value)} />
      <button class="smallbtn primary" type="submit" title="Get an answer or prepare an editable action plan." disabled={busy() || speaking() !== 'idle' || !words().trim()}>Ask / plan</button>
      <button type="button" class={['smallbtn primary', { on: holding() }]} data-vocal-engineer-ptt title={t('d.voc.speechHoldTip')}
        aria-label={t('d.voc.speechHold')} aria-pressed={holding() ? 'true' : 'false'} disabled={busy() || pttTransportBlocked() || (!holding() && speaking() !== 'idle')}
        onPointerDown={e => { if (e.button !== 0 || speaking() !== 'idle' || busy()) return; e.preventDefault(); e.stopPropagation(); e.currentTarget.focus(); e.currentTarget.setPointerCapture?.(e.pointerId); startHold(); }}
        onPointerUp={releaseHold} onPointerCancel={cancelHold} onLostPointerCapture={cancelHold} onBlur={cancelHold}
        onKeyDown={e => { if (holdKey(e)) { e.preventDefault(); e.stopPropagation(); if (!e.repeat) startHold(); } }}
        onKeyUp={e => { if (holdKey(e)) { e.preventDefault(); e.stopPropagation(); releaseHold(); } }}>
        {t(holding() ? 'd.voc.speechRelease' : 'd.voc.speechHold')}
      </button>
      <button type="button" class="smallbtn" data-vocal-engineer-bind title={t('d.voc.pttBindTip')} disabled={speaking() !== 'idle'}
        onClick={() => bindState() === 'idle' ? armPttBinding() : cancelPttBinding()}>
        {bindState() !== 'idle' ? t('d.voc.pttCancelBind') : prefs().pttBinding ? pttBindingLabel(prefs().pttBinding) : t('d.voc.pttBind')}
      </button>
      <Show when={prefs().pttBinding && bindState() === 'idle'}><button type="button" class="smallbtn" title={t('d.voc.pttClearTip')} onClick={clearPttBinding}>{t('d.voc.pttClear')}</button></Show>
      <Show when={speaking() === 'idle'}><button class="smallbtn" type="button" title={t('d.voc.speechTalkTip')} disabled={busy() || pttTransportBlocked()} onClick={() => void talk()}>{t('d.voc.speechTalk')}</button></Show>
      <Show when={speaking() === 'listening'}><button type="button" class="smallbtn primary" title={t('d.voc.speechFinishTip')} onClick={finish}>{t('d.voc.speechFinish')}</button></Show>
      <Show when={speaking() !== 'idle'}><button type="button" class="smallbtn" title={t('d.voc.speechCancelTip')} onClick={cancelSpeech}>{t('d.voc.engineerCancel')}</button></Show>
    </form>
    <Show when={speechReady()===2}><button class="smallbtn" type="button" title="Enable the system’s local speech recognition so push-to-talk can listen when held." onClick={async()=>{try{const status=await be().speechAuthorize();setSpeechReady(status);setMessage(status===0?'Voice enabled. Hold PTT to speak.':t('d.voc.speechUnavailable'));}catch(e){setMessage(String(e));}}}>Enable voice recognition</button></Show>
    <Show when={bindState() !== 'idle'}><small role='status'>{bindState() === 'invalid' ? 'That key is reserved. Try Option+Shift+P or a letter, F-key or another chord.' : 'Press the desired key or chord now. Escape cancels. A single key can override its DAW shortcut, but never text entry.'}</small></Show>
    <Show when={!prefs().pttBinding && bindState()==='idle'}><button class="smallbtn" type="button" title="Assign the recommended push-to-talk keyboard chord." onClick={()=>setPref('pttBinding','Alt+Shift+KeyP')}>Use Option/Alt + Shift + P</button></Show>
    <Show when={assistantHistory().length>1}><details><summary>Earlier in this conversation</summary><For each={assistantHistory().slice(0,-1)}>{entry=><p style={{"white-space":"pre-wrap"}}><b>{entry.question}</b><br/>{entry.answer}</p>}</For></details></Show>
    <Show when={general()}>{g=><div class="vocengineer-preview" aria-live="polite"><p style={{"white-space":"pre-wrap"}}>{g().answer}</p><For each={g().actions??[]}>{a=><small>• {a}</small>}</For><Show when={g().run}><div class="vocengineer-row"><button class="smallbtn primary" title="Execute these reviewed, undoable project changes." disabled={busy()||speaking()!=='idle'} onClick={async()=>{const run=g().run;if(!run)return;setBusy(true);try{const result=await run();setMessage(result);rememberAssistant(words(),result);setGeneral(null);}catch(e){setMessage(String(e).replace(/^Error: /,''));}finally{setBusy(false);}}}>Apply plan</button><button class="smallbtn" title="Dismiss this proposed plan without changing the project." onClick={()=>setGeneral(null)}>Cancel plan</button></div></Show></div>}</Show>
    <Show when={pttTransportBlocked()}><small>{t('d.voc.pttTransport')}</small></Show>
    <Show when={speaking() !== 'idle'}><small role='status'>{t(speaking() === 'listening' ? 'd.voc.speechListening' : 'd.voc.speechWorking')}</small></Show>
    <Show when={control()}>{c => <div class="vocengineer-preview" aria-live="polite">
      <b>{c().trackName} · {c().description}</b>
      <div class="vocengineer-row"><button class="smallbtn primary" title={t('d.voc.engineerApplyTip')} disabled={busy() || speaking() !== 'idle'} onClick={async()=>{const p=c(); setBusy(true); try{const ok=await applyVocalControl(p);setMessage(t(ok?'d.voc.engineerApplied':'d.voc.engineerStale'));setControl(null);}finally{setBusy(false);}}}>{t('d.voc.engineerApply')}</button><button class="smallbtn" title={t('d.voc.engineerCancelTip')} onClick={()=>setControl(null)}>{t('d.voc.engineerCancel')}</button></div>
    </div>}</Show>
    <Show when={preview()}>{p => <div class="vocengineer-preview" aria-live="polite">
      <b>{p().preset.name} · {p().trackName}</b><small>{p().preset.desc}</small>
      <small>{t('d.voc.engineerMeasured')} {p().plan.analysis.wordLevelDb.toFixed(1)} dB / {p().plan.analysis.noiseFloorDb.toFixed(1)} dB.</small>
      <Show when={p().multipleTakes}><small>{t('d.voc.engineerOneTake')}</small></Show>
      <For each={p().plan.warnings}>{w => <small>{w}</small>}</For>
      <small>{t('d.voc.engineerRefine')}</small>
      <div class="vocengineer-row"><button class="smallbtn primary" title={t('d.voc.engineerApplyTip')} disabled={busy() || speaking() !== 'idle'} onClick={() => void apply()}>{t('d.voc.engineerApply')}</button><button class="smallbtn" title={t('d.voc.engineerCancelTip')} onClick={() => setPreview(null)}>{t('d.voc.engineerCancel')}</button></div>
    </div>}</Show>
    <Show when={message()}><small role="status">{message()}</small></Show>
  </section>;
}

const fx = (s: V.Section) => V.fxOf(vocalTarget(S.project)?.insert, s);

/** A section's one knob: every turn is heard at once, one undo step per turn. */
function Amount(p: { s: (typeof V.SECTIONS)[number]; size?: KnobSize; label?: string; ends?: [string, string] }) {
  let g: Tweak | null = null;
  const f = () => fx(p.s.id), at = () => (f() ? V.amountOf(p.s.id, f()!) : 0), name = () => p.label ?? t(p.s.label);
  const ops = (a: number) => { const x = f(); return x ? [A.fxOp(V.withAmount(p.s.id, plain(x), clamp(a, 0, 1)))] : null; };
  return (
    <Knob key={'voc' + p.s.id} size={p.size ?? 'lg'} label={name()} title={t(p.s.tip)} t={at} ends={p.ends} text={() => Math.round(at() * 100) + '%'}
      onStart={() => { g = autoTweak(null, name(), ops); }} onChange={v => { g?.move(v); say(name() + ' ' + Math.round(v * 100) + '%'); }} onEnd={() => { g?.end(); g = null; }}
      onReset={() => { const o = ops(0.5); if (o) void commit(o, name()); }} onWheel={v => autoWheel(null, 'voc' + p.s.id, name(), v, ops)} />
  );
}

function Switch(p: { s: (typeof V.SECTIONS)[number] }) {
  const on = () => !!fx(p.s.id) && !fx(p.s.id)!.bypass;
  return <button class={['vocsw', { on: on() }]} role="switch" aria-checked={on() ? 'true' : 'false'} title={t('d.voc.switchTip')} aria-label={t(p.s.label)} onClick={() => V.toggleSection(p.s.id)}><i /></button>;
}

function Step(p: { s: (typeof V.SECTIONS)[number] }) {
  const f = () => fx(p.s.id);
  return (
    <section class={['vocstep', { off: !f() || f()!.bypass }]} data-vocal-step={p.s.id}>
      <header><Switch s={p.s} /><b>{t(p.s.label)}</b></header>
      <Amount s={p.s} label={t('d.voc.amount')} />
      <button class="smallbtn" title={t('d.voc.moreTip')} disabled={!f()} onClick={() => f() && A.openPlug(f()!.id)}>{t('d.voc.more')}</button>
    </section>
  );
}

function Tune() {
  const s = V.SECTIONS.find(x => x.id === 'tune')!, f = () => fx('tune');
  const def = (id: string) => paramDefs(S.catalog, 'lyric').find(d => d.id === id);
  const pick = (id: 'tune.key' | 'tune.scale', label: string) => (
    <label class="vocsel">{label}
      <select class="sel" title={t('d.voc.keyTip')} aria-label={label} value={String(f()?.params[id] ?? 0)} disabled={!f()} onChange={e => V.setTune({ [id]: +e.currentTarget.value })}>
        <For each={def(id)?.options ?? []}>{(o, i) => <option value={String(i())} selected={(f()?.params[id] ?? 0) === i()}>{o === 'Song' ? t('d.voc.fromSong') : tName(o)}</option>}</For>
      </select>
    </label>
  );
  let g: Tweak | null = null;
  const formant = () => f() ? V.asLyricTune(f()!).params['tune.formant'] ?? 0 : 0;
  const shift = (v: number) => { const x = f(); const base = x ? V.asLyricTune(plain(x)) : null; return base ? [A.fxOp({ ...base, params: { ...base.params, 'tune.formant': Math.round((v * 24 - 12) * 2) / 2 } })] : null; };
  return (
    <section class={['voctune', { off: !f() || f()!.bypass }]} data-vocal-step="tune">
      <header><Switch s={s} /><b>{t('d.voc.tune')}</b><label class="vockeep" title={t('d.voc.keepTip')}><input type="checkbox" title={t('d.voc.keepTip')} checked={V.keepTune()} onChange={e => V.setKeepTune(e.currentTarget.checked)} />{t('d.voc.keep')}</label></header>
      <div class="vocrow">
        <Amount s={s} label={t('d.voc.strength')} ends={['0%', '100%']} />
        <Knob key="vocformant" size="lg" label={t('d.voc.formant')} title={t('d.voc.formantTip')} t={() => (formant() + 12) / 24} zero={() => 0.5} text={() => (formant() > 0 ? '+' : '') + formant()}
          onStart={() => { g = autoTweak(null, t('d.voc.formant'), shift); }} onChange={v => g?.move(v)} onEnd={() => { g?.end(); g = null; }} onReset={() => V.setTune({ 'tune.formant': 0 })} onWheel={v => autoWheel(null, 'vocformant', t('d.voc.formant'), v, shift)} />
        <div class="voctunes">
          <div class="vocchips" role="radiogroup" aria-label={t('d.voc.tune')}>
            <For each={V.TUNES}>{x => <button class={['smallbtn', { primary: V.tuneOn(f()) === x.id }]} role="radio" aria-checked={V.tuneOn(f()) === x.id ? 'true' : 'false'} title={t('d.voc.tuneTip')} onClick={() => V.setTune(x.set)}>{t(x.label)}</button>}</For>
            <button class="smallbtn" title={t('d.voc.moreTip')} disabled={!f()} onClick={() => f() && A.openPlug(f()!.id)}>{t('d.voc.more')}</button>
          </div>
          <div class="vocsels">{pick('tune.key', t('d.voc.key'))}{pick('tune.scale', t('d.voc.scale'))}</div>
          <Show when={f() && (f()!.params['tune.key'] ?? 0) === 0 && S.project.key == null}><p class="vochint">{t('d.voc.noKey')}</p></Show>
        </div>
      </div>
    </section>
  );
}

function SaveRow() {
  const [name, setName] = createSignal(''), [ask, setAsk] = createSignal(false), [err, setErr] = createSignal('');
  const save = async (over = false) => {
    if (!name().trim()) return;
    const r = await V.saveMine(name(), over);
    if (r === 'exists') return void setAsk(true);
    setAsk(false); setErr(r === 'ok' ? '' : r); if (r === 'ok') setName('');
  };
  return (
    <form class="vocsave" onSubmit={e => { e.preventDefault(); void save(ask()); }}>
      <input class="sel" title={t('d.voc.nameTip')} aria-label={t('d.voc.name')} placeholder={t('d.voc.name')} maxlength={60} value={name()} onInput={e => { setName(e.currentTarget.value); setAsk(false); }} />
      <button type="submit" class="smallbtn primary" title={t('d.voc.saveTip')} disabled={!name().trim()}>{t(ask() ? 'd.voc.replace' : 'd.voc.save')}</button>
      <span class="vocnote">{err() || t(ask() ? 'd.voc.exists' : 'd.voc.note')}</span>
    </form>
  );
}

/** Local preset exchange. Shared data never includes a voice, audio, project or a plugin binary.
 * A pasted code is inert until the explicit Save action, and the backend validates it.
 * The same library is used by the mixer; no second storage or login is required. */
function PresetExchange() {
  const [name, setName] = createSignal(''), [code, setCode] = createSignal(''), [incoming, setIncoming] = createSignal('');
  const [busy, setBusy] = createSignal(false), [message, setMessage] = createSignal(''), [error, setError] = createSignal(false);
  let shareBox: HTMLTextAreaElement | undefined;
  const report = (text: string, err = false) => { setMessage(text); setError(err); };
  const exportCode = async () => {
    if (!name() || busy()) return;
    setBusy(true);
    try { const r = await be().fxChainShare(name()); setCode(r.code); try { await navigator.clipboard.writeText(r.code); report(t('d.voc.exchangeCopied')); } catch { report(t('d.voc.exchangeReady')); } }
    catch (e) { report(String(e).replace(/^Error: /, ''), true); }
    finally { setBusy(false); }
  };
  const copy = async () => {
    if (!code()) return;
    try { await navigator.clipboard.writeText(code()); report(t('d.voc.exchangeCopied')); }
    catch { shareBox?.focus(); shareBox?.select(); report(t('d.voc.exchangeSelect')); }
  };
  const receive = async () => {
    if (!incoming().trim() || busy()) return;
    setBusy(true);
    try {
      const r = await be().fxChainReceive(incoming().trim());
      await V.refreshMine(); setIncoming(''); report(t('d.voc.exchangeSaved', { name: r.name }));
    } catch (e) { report(String(e).replace(/^Error: /, ''), true); }
    finally { setBusy(false); }
  };
  return <div class="vocmain voc-exchange" data-vocal-exchange-panel>
    <header><b>{t('d.voc.exchange')}</b></header>
    <p class="vochint">{t('d.voc.exchangeHint')}</p>
    <div class="voc-exchange-grid"><section class="vocstep voc-exchange-card">
      <header><b>{t('d.voc.exchangeShare')}</b></header>
      <label>{t('d.voc.gMine')} <select title={t('d.voc.exchangeShare')} aria-label={t('d.voc.exchangeShare')} class="sel" value={name()} onChange={e => { setName(e.currentTarget.value); setCode(''); }}>
        <option value="">{t('d.voc.exchangeChoose')}</option>
        <For each={V.mine()}>{p => <option value={p.name}>{p.name}</option>}</For>
      </select></label>
      <button type="button" class="smallbtn" title={t('d.voc.exchangeGenerate')} data-vocal-share disabled={!name() || busy()} onClick={() => void exportCode()}>{t('d.voc.exchangeGenerate')}</button>
      <Show when={code()}>
        <textarea class="sel" rows={2} readonly value={code()} ref={el => { shareBox = el; }} title={t('d.voc.exchangeCodeTip')} aria-label={t('d.voc.exchangeCode')} data-vocal-share-code />
        <button class="smallbtn primary" title={t('d.voc.exchangeCopyTip')} onClick={() => void copy()}>{t('d.voc.exchangeCopy')}</button>
      </Show>
    </section>
    <section class="vocstep voc-exchange-card">
      <header><b>{t('d.voc.exchangeReceive')}</b></header>
      <textarea class="sel" rows={4} maxlength={65536} spellcheck={false} value={incoming()} onInput={e => setIncoming(e.currentTarget.value)} title={t('d.voc.exchangePaste')} aria-label={t('d.voc.exchangePaste')} placeholder={t('d.voc.exchangePaste')} data-vocal-receive-code />
      <button class="smallbtn primary" title={t('d.voc.exchangeStore')} data-vocal-receive disabled={!incoming().trim() || busy()} onClick={() => void receive()}>{t('d.voc.exchangeStore')}</button>
    </section>
    </div><Show when={message()}><p class={['vocnote', {err:error()}]} role={error() ? 'alert' : 'status'} data-vocal-exchange-status>{message()}</p></Show>
  </div>;
}
