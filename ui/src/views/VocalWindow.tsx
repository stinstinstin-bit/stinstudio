// The Vocal window: one whole vocal sound, live. Presets on the left, autotune on its own at the top, then the steps the
// voice goes through, each with a switch and one knob. "More" opens a step's own effect. (state/vocalChain.ts)
import { createMemo, For, Show } from 'solid-js';
import { createSignal } from '../lib/reactive';
import { clamp } from '../lib/format';
import { t, tName } from '../lib/i18n';
import { paramDefs } from '../lib/presets';
import * as A from '../state/actions';
import { autoTweak, autoWheel, type Tweak } from '../state/automation';
import { commit } from '../state/edit';
import { plain, S } from '../state/store';
import { say, U } from '../state/ui';
import * as V from '../state/vocalChain';
import { pickVocal, vocalTarget, vocalTracks } from '../state/vocalRec';
import { togglePlay } from '../state/actions';
import { Knob, type KnobSize } from '../ui/Knob';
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
  const on = createMemo(() => V.presetOn(ins(), V.keepTune()));
  return (
    <PanelFrame name={t('d.voc.title')} geom={geom} setGeom={g => setGeom(last = { ...geom(), ...g })} z={62} class="vocwin" minW={720} minH={420} front={() => {}}
      head={<>
        <span class="wintitle">{t('d.voc.title')}</span>
        <select class="sel" title={t('d.voc.trackTip')} aria-label={t('d.voc.track')} value={String(target()?.track.id ?? '')} onChange={e => pickVocal(+e.currentTarget.value)}>
          <For each={vocalTracks(S.project)}>{v => <option value={String(v.track.id)} selected={v.track.id === target()?.track.id}>{v.track.name + (v.sung ? '' : ' (' + t('d.voc.empty') + ')')}</option>}</For>
        </select>
        <button class="smallbtn primary vocplay" title={t('d.voc.playTip')} onClick={() => void togglePlay()}>{t(U.playing ? 'd.voc.pause' : 'd.voc.play')}</button>
      </>}
      controls={<WinControls close={{ tip: t('b.pe.close'), act: () => V.setVocalOpen(false) }} />}>
      <Show when={target()} fallback={<p class="vocnone">{t('d.voc.none')}</p>}>
        <div class="vocbody">
          <div class="voclist" role="listbox" aria-label={t('d.voc.presets')}>
            <Show when={V.mine().length}>
              <h4>{t('d.voc.gMine')}</h4>
              <For each={V.mine()}>{p => <button class="vocp" title={t('d.voc.mineTip')} onClick={() => void V.loadMine(p.name)}><b>{p.name}</b></button>}</For>
            </Show>
            <For each={[['underground', 'd.voc.gUnder'], ['industry', 'd.voc.gInd']] as const}>{([g, label]) => <>
              <h4>{t(label)}</h4>
              <For each={V.VOCAL_PRESETS.filter(p => p.group === g)}>{p => (
                <button class={['vocp', { on: on()?.id === p.id }]} role="option" aria-selected={on()?.id === p.id ? 'true' : 'false'} title={t('d.voc.presetTip')} onClick={() => void V.applyPreset(p)} data-vocal-preset={p.id}>
                  <b>{p.name}</b><small>{p.desc}</small>
                </button>
              )}</For>
            </>}</For>
          </div>
          <div class="vocmain">
            <Tune />
            <div class="vocgrid"><For each={V.SECTIONS.filter(s => s.id !== 'tune')}>{s => <Step s={s} />}</For></div>
            <SaveRow />
          </div>
        </div>
      </Show>
    </PanelFrame>
  );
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
  const formant = () => f()?.params['tune.formant'] ?? 0;
  const shift = (v: number) => { const x = f(); return x ? [A.fxOp({ ...plain(x), params: { ...plain(x.params), 'tune.formant': Math.round((v * 24 - 12) * 2) / 2 } })] : null; };
  return (
    <section class={['voctune', { off: !f() || f()!.bypass }]} data-vocal-step="tune">
      <header><Switch s={s} /><b>{t('d.voc.tune')}</b><label class="vockeep" title={t('d.voc.keepTip')}><input type="checkbox" title={t('d.voc.keepTip')} checked={V.keepTune()} onChange={e => V.setKeepTune(e.currentTarget.checked)} />{t('d.voc.keep')}</label></header>
      <div class="vocrow">
        <Amount s={s} label={t('d.voc.strength')} ends={[t('d.voc.endNatural'), t('d.voc.endRobot')]} />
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
