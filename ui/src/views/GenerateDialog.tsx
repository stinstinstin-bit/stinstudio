import { DemoMessage } from '../ui/DownloadSynkopa';
import { createMemo, For, Show } from 'solid-js';
import { Portal, type JSX } from '@solidjs/web';
import type { Clip } from '../api/types';
import { t } from '../lib/i18n';
import { onMount, watch } from '../lib/reactive';
import { fmtBytes } from '../lib/format';
import { S } from '../state/store';
import { U } from '../state/ui';
import { prefs, setPref } from '../state/prefs';
import { closeGenerate, discardGenerate, generateOpener, generateSession, generateView, openGenerate, projectKey, setGenerateMode, type GenerateMode, type GenerateSession } from '../state/generate';
import {
  variation, openVariation, variationSetup, selectedModel, downloadSelectedModel, cancelModelDownload, refreshVariationSetup,
} from '../state/variation';
import { modal } from '../ui/modal';
import { DialogBoundary } from '../ui/PanelBoundary';

function waveform(peaks: number[]) {
  return peaks.map((v, i) => {
    const h = Math.max(.4, 17 * v);
    return `M${i} ${18 - h}v${2 * h}`;
  }).join(' ');
}
/** Research pilot (docs/research/ace-step-pilot, PR #505): Turbo rendered four bars about 4x faster than Base on a
 *  six-thread CPU and won the blind votes against it; XL was preferred over Base by the producer, at GPU-scale cost. */
const MODEL_NOTE: Record<string, 'gen.m.Turbo' | 'gen.m.Base' | 'gen.m.XL Turbo' | 'gen.m.XL Base'> =
  { Turbo: 'gen.m.Turbo', Base: 'gen.m.Base', 'XL Turbo': 'gen.m.XL Turbo', 'XL Base': 'gen.m.XL Base' };
/** XL Turbo when the renderer found a GPU, otherwise Turbo. */
const recommendedModel = () => variationSetup.choices?.devices.some(d => d !== 'CPU') ? 'XL Turbo' : 'Turbo';
/** The single audio, comp or pattern clip the user has selected, the source a Variation tab opened from the Library uses. */
function selectedSourceClip(): Clip | undefined {
  const picked = S.project.clips.filter(c => U.sel.includes(c.id) && c.kind !== 'auto');
  return picked.length === 1 ? picked[0] : undefined;
}

/** Bytes, percent and Cancel for one download. Used for the first install and for each extra model. */
function Progress(props: { label: string; done: number; total: number; cancel: () => void }) {
  const pct = () => props.total > 0 ? Math.min(100, Math.round(100 * props.done / props.total)) : 0;
  return <div class="gen-dl" role="status">
    <div class="gen-dl-row"><span class="ell">{props.label}</span>
      <span class="gen-dl-num">{fmtBytes(props.done)} / {fmtBytes(props.total)} · {pct()}%</span></div>
    <div class="gen-bar" role="progressbar" aria-label={props.label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct()}><i style={{ width: pct() + '%' }} /></div>
    <div class="gen-dl-row"><span class="gen-hint">{t('gen.downloadContinues')}</span>
      <button title={t('u.cancel')} type="button" class="smallbtn" onClick={props.cancel}>{t('d.pitch.cancel')}</button></div>
  </div>;
}

/** Context of the request, as compact chips: source, range, tempo, key and chords. */
function Chips(props: { items: (string | null | undefined | false)[]; children?: JSX.Element }) {
  return <div class="gen-ctx"><For each={props.items.filter((x): x is string => !!x)}>{c => <span class="gen-chip">{c}</span>}</For>{props.children}</div>;
}

export function GenerateHost() {
  return <Show when={generateView.open && generateSession()} keyed>{session => <GenerateWindow session={session} />}</Show>;
}

export function GenerateChip() {
  const active = () => {
    const s = generateSession();
    return !!(s?.busy() || s?.installing() || variationSetup.downloading);
  };
  const label = () => {
    const s = generateSession();
    if (!s) return '';
    if (s.busy()) return s.preparing() ? t('gen.preparing') : t('sk.rendering', { n: s.renderNumber() });
    if (s.installing() || variationSetup.downloading) {
      const { done, total } = s.installing() ? s.progress() : variationSetup;
      const label = s.installing() ? t('gen.installing') : t('gen.downloading', { name: variationSetup.downloading });
      return total > 0 ? label + ' · ' + Math.min(100, Math.round(100 * done / total)) + '%' : label;
    }
    if (s.error() || variationSetup.error) return t('gen.attention');
    const n = s.takes().length + s.varTakes().length;
    return n === 1 ? t('gen.oneReady') : n > 1 ? t('gen.takesReady', { n }) : '';
  };
  // Keep the opener in the DOM while the dialog is open so the modal can restore focus to it.
  return <Show when={generateSession()}>
    <button type="button" class="tsw" style={{ display: generateView.open || !label() ? 'none' : undefined }}
      title={t('gen.title') + '\n' + t('u.genOpen')} aria-haspopup="dialog" onClick={e => openGenerate(generateView.mode, e.currentTarget)}>
      <Show when={active()}><span class="spin" aria-hidden="true" /></Show>
      <span class="lbl" aria-live="polite">{label()}</span>
    </button>
  </Show>;
}

function GenerateWindow({ session }: { session: GenerateSession }) {
  const {
    setup, prompt, setPrompt, bars, setBars, takes, selected, playing, withProject, setWithProject,
    busy, switching, error, setError, installing, progress, renderNumber, adjusting, range, anchor,
    length, validLength, picked, supported, canGenerate, fail, refresh, stopAudition,
    cancel, install, generate, audition, slip, place, direction, setDirection, original, varTakes,
    varSel, varPlaying, preparing, varRange, varCanGenerate, stopAll, generateVar, auditionVar, replace,
  } = session;
  const mode = () => generateView.mode;
  const harmony = createMemo(session.harmony);
  const close = closeGenerate;
  let loopInput: HTMLInputElement | undefined, varInput: HTMLInputElement | undefined;
  const focusPrompt = () => queueMicrotask(() => (mode() === 'loop' ? loopInput : varInput)?.focus());
  watch(() => setup()?.ready, ready => { if (ready) focusPrompt(); });
  onMount(() => { if (mode() === 'variation') refreshVariationSetup(); });

  const switchMode = (next: GenerateMode) => {
    if (next === mode() || busy() || installing() || variationSetup.downloading || switching()) return;
    setError('');
    void stopAll();
    if (next === 'variation' && !variation()) {
      const c = selectedSourceClip();
      const loop = S.project.loop;
      if (c) { openVariation(c, loop && loop.a >= c.start && loop.a < c.start + c.len ? loop.a : c.start); focusPrompt(); return; }
    }
    setGenerateMode(next);
    if (next === 'variation') refreshVariationSetup();
    focusPrompt();
  };

  /** Shared first-time setup: the renderer and its three shared weight files. */
  const SetupPanel = () => <div class="gen-body">
    <Show when={setup()} fallback={<Show when={error()} fallback={<p class="gen-note"><span class="spin" aria-hidden="true" />{t('gen.checking')}</p>}>
      {/* the check failed: the error shows below; checking again is the way on */}
      <div class="gen-line"><button title={t('u.retry')} class="smallbtn" onClick={refresh}>{t('sk.recheck')}</button></div>
    </Show>}>{info =>
      <Show when={info().root} fallback={<p class="gen-note">{t('sk.desktop')}</p>}>
        <Show when={info().installable} fallback={<div class="gen-line"><p class="gen-note">{t('sk.devSetup')}</p><button title={t('u.retry')} class="smallbtn" onClick={refresh}>{t('sk.recheck')}</button></div>}>
          <Show when={installing()} fallback={<div class="gen-line"><p class="gen-note">{t('sk.setup')}</p>
            <button title={t('u.download')} class="smallbtn primary" onClick={install}>{t('sk.install')}</button></div>}>
            <Progress label={t('gen.installing')} done={progress().done} total={progress().total} cancel={cancel} />
          </Show>
        </Show>
      </Show>}
    </Show>
  </div>;

  const loopReady = () => !!setup()?.ready;
  const primaryLabel = () => busy() ? t('d.pitch.cancel')
    : (mode() === 'loop' ? takes().length : varTakes().length) ? t('sk.another') : t('gen.generate3');

  return <Portal mount={document.querySelector('.app') ?? document.body}><DialogBoundary name="Generate audio" close={close}>
    <div class="overlay" onPointerDown={close}><div class="dialog gendlg" ref={el => modal(el, { close }, generateOpener())} role="dialog" aria-modal="true" aria-label={t('gen.title')}
      onPointerDown={e => e.stopPropagation()}>
      <div class="gen-hd">
        <div class="seg2 gen-tabs" role="tablist" aria-label={t('gen.title')}>
          <For each={[['loop', 'gen.loop'], ['variation', 'gen.variation']] as const}>{([m, key]) =>
            <button title={t('u.modePick')} type="button" role="tab" class={{ on: mode() === m }} aria-selected={mode() === m ? 'true' : 'false'}
              disabled={mode() !== m && (busy() || installing() || !!variationSetup.downloading || switching())}
              onClick={() => switchMode(m)}>{t(key)}</button>}</For>
        </div>
        <button title={t('u.close')} class="stems-x" aria-label={t('d.stems.close')} onClick={close}>×</button>
      </div>

      <Show when={mode() === 'loop'}>
        <Show when={loopReady()} fallback={<SetupPanel />}>
          <Chips items={[range() && t('gen.bars', { a: 1 + anchor() / 4, b: 1 + anchor() / 4 + length() }), S.project.bpm + ' BPM', projectKey() ?? t('sk.noKey'), harmony()]}>
            <Show when={!range()}><span class="gen-bars">{t('sk.bars')}<div class="seg2 small"><For each={[1, 2, 4, 8]}>{n =>
              <button title={t('u.howMany')} type="button" disabled={busy()} class={{ on: bars() === n }} aria-pressed={bars() === n ? 'true' : 'false'} onClick={() => setBars(n)}>{n}</button>}</For></div></span></Show>
          </Chips>
          <div class="gen-body">
            <input title={t('u.genPrompt')} class="textin gen-prompt" ref={el => { loopInput = el; }} value={prompt()} maxlength={400} placeholder={t('sk.prompt')} aria-label={t('sk.prompt')} disabled={busy()}
              onInput={e => setPrompt(e.currentTarget.value)} onKeyDown={e => { if (e.key === 'Enter' && !e.isComposing) void generate(); }} />
            <div class="gen-hint">{t('gen.loopHint')}</div>
            <Show when={range() && !validLength()}><div class="stems-box">{t('sk.lengthError')}</div></Show>
            <Show when={!supported()}><div class="stems-box">{t('sk.meter')}</div></Show>
            <Show when={takes().length > 0 || busy()}><div class="gen-takes">
              <For each={takes()}>{take =>
                <button title={t('u.listen')} type="button" class={['gen-take', { on: take.index === selected() }]} disabled={switching() || adjusting() || S.transport.rec}
                  onClick={() => audition(take.index)} aria-pressed={playing() === take.index ? 'true' : 'false'}>
                  <span class="gen-play" aria-hidden="true">{playing() === take.index ? 'Ⅱ' : '▶'}</span>
                  <span class="gen-take-name">{t('sk.take', { n: take.index + 1 })}</span>
                  <svg viewBox={`0 0 ${take.peaks.length} 36`} preserveAspectRatio="none" aria-hidden="true"><path d={waveform(take.peaks)} stroke="currentColor" /></svg>
                </button>}</For>
              <Show when={busy()}><div class="gen-take pending" role="status"><span class="spin" aria-hidden="true" /><span>{t('sk.rendering', { n: renderNumber() })}</span></div></Show>
              <Show when={picked()}>{current => <div class="gen-trim"><label for="gen-loop-start">{t('sk.start')}</label>
                <input title={t('h.sstart')} id="gen-loop-start" type="range" min={0} max={current().maxStart} step={48} value={current().start} disabled={switching()}
                  onInput={e => void slip(+e.currentTarget.value)} />
                <output>{Math.round((current().start - current().autoStart) / 48)} ms</output>
                <button title={t('u.trimAuto')} type="button" class="smallbtn" disabled={switching() || current().start === current().autoStart} onClick={() => slip(current().autoStart)}>{t('sk.reset')}</button>
              </div>}</Show>
            </div></Show>
          </div>
        </Show>
      </Show>

      <Show when={mode() === 'variation'}>
        <Show when={variation()} fallback={<div class="gen-body"><p class="gen-note">{t('gen.varEmpty')}</p></div>}>{j => <>
          <Chips items={[j().name, varRange(), S.project.bpm + ' BPM']} />
          <div class="gen-body">
            <input title={t('u.genPrompt')} class="textin gen-prompt" ref={el => { varInput = el; }} value={direction()} maxlength={500} placeholder={t('gen.varPrompt')} aria-label={t('a.var.direction')}
              disabled={busy()} onInput={e => setDirection(e.currentTarget.value)} onKeyDown={e => { if (e.key === 'Enter' && !e.isComposing) void generateVar(); }} />
            <div class="gen-hint">{t('gen.varHint')}</div>
            <Show when={variationSetup.choices} fallback={<Show when={!variationSetup.error}><p class="gen-note"><span class="spin" aria-hidden="true" />{t('gen.checking')}</p></Show>}>{choices =>
              <Show when={choices().ready} fallback={<Show when={setup() && !setup()!.ready} fallback={<div class="gen-line"><p class="gen-note">{t('gen.noDevice')}</p>
                <button title={t('u.retry')} class="smallbtn" onClick={refreshVariationSetup}>{t('sk.recheck')}</button></div>}><SetupPanel /></Show>}>
                <Show when={selectedModel() && !selectedModel()!.installed}>
                  <Show when={variationSetup.downloading} fallback={<div class="gen-line"><p class="gen-note">{t('gen.needModel', { name: selectedModel()!.name })}</p>
                    <button title={t('u.download')} class="smallbtn primary" onClick={() => void downloadSelectedModel()}>{t('a.var.download')} · {fmtBytes(selectedModel()!.bytes)}</button></div>}>
                    <Progress label={t('gen.downloading', { name: selectedModel()!.name })} done={variationSetup.done} total={variationSetup.total} cancel={cancelModelDownload} />
                  </Show>
                </Show>
              </Show>}
            </Show>
            <Show when={!original() && !busy() && variationSetup.choices?.ready && selectedModel() && MODEL_NOTE[selectedModel()!.name]}>{key =>
              <p class="gen-model"><strong>{selectedModel()!.name}</strong>{selectedModel()!.name === recommendedModel() ? <span class="gen-rec">{t('gen.rec')}</span> : null}{t(key())}</p>}</Show>
            <Show when={original() || busy()}><div class="gen-takes">
              <For each={[...(original() ? [original()!] : []), ...varTakes()]}>{take =>
                <button title={t('u.listen')} type="button" class={['gen-take', { on: take.index === varSel(), orig: take.index === 0 }]} disabled={switching() || S.transport.rec}
                  onClick={() => auditionVar(take.index)} aria-pressed={varPlaying() === take.index ? 'true' : 'false'}>
                  <span class="gen-play" aria-hidden="true">{varPlaying() === take.index ? 'Ⅱ' : '▶'}</span>
                  <span class="gen-take-name">{take.index ? t('gen.var', { n: take.index }) : t('gen.original')}</span>
                  <svg viewBox={`0 0 ${take.peaks.length} 36`} preserveAspectRatio="none" aria-hidden="true"><path d={waveform(take.peaks)} stroke="currentColor" /></svg>
                </button>}</For>
              <Show when={busy()}><div class="gen-take pending" role="status"><span class="spin" aria-hidden="true" />
                <span>{preparing() ? t('gen.preparing') : t('gen.varRendering', { n: renderNumber() })}</span></div></Show>
            </div></Show>
            <p class="gen-hint gen-fine">{t('gen.varNote')}</p>
            <Show when={variationSetup.error}><p class="stems-box err" role="alert"><DemoMessage text={variationSetup.error} /></p></Show>
          </div>
        </>}</Show>
      </Show>

      <Show when={error()}><div class="stems-box err gen-err" role="alert"><DemoMessage text={error()} /></div></Show>

      <div class="gen-foot">
        <Show when={mode() === 'loop' && loopReady()}>
          <label class="gen-check"><input title={t('u.withSong')} type="checkbox" checked={withProject()} disabled={switching() || adjusting()} onChange={async e => {
            const value = e.currentTarget.checked; setWithProject(value);
            if (playing() != null) { try { await stopAudition(); } catch (err) { fail(err); } }
          }} />{t('gen.withSong')}</label>
        </Show>
        <Show when={mode() === 'variation' && variation() && variationSetup.choices?.ready}>
          <select title={t('u.genModel')} class="sel gen-sel" aria-label={t('a.var.model')} disabled={!!variationSetup.downloading || busy()} onChange={e => setPref('variationModel', e.currentTarget.value)}>
            <For each={variationSetup.choices?.models}>{m => <option value={m.id} selected={prefs().variationModel === m.id}>{m.name}{m.name === recommendedModel() ? ' · ' + t('gen.rec') : ''}{m.installed ? '' : ' · ' + fmtBytes(m.bytes)}</option>}</For>
          </select>
          <select title={t('u.genModel')} class="sel gen-sel" aria-label={t('a.var.device')} disabled={busy()} onChange={e => setPref('variationDevice', e.currentTarget.value)}>
            <option value="" selected={!prefs().variationDevice}>Auto</option>
            <For each={variationSetup.choices?.devices}>{d => <option value={d} selected={prefs().variationDevice === d}>{d}</option>}</For>
            <Show when={prefs().variationDevice && !variationSetup.choices?.devices.includes(prefs().variationDevice)}>
              <option selected disabled>{prefs().variationDevice} · {t('a.var.unavailable')}</option>
            </Show>
          </select>
        </Show>
        <span class="gen-spacer" />
        <Show when={takes().length || varTakes().length || busy()}>
          <button title={t('u.genDiscard')} type="button" class="smallbtn" disabled={switching()} onClick={() => void discardGenerate()}>{t('gen.discard')}</button>
        </Show>
        <Show when={mode() === 'loop' && loopReady()}>
          <button title={t('u.genGo')} type="button" class={['smallbtn', { primary: !takes().length && !busy() }]} disabled={!busy() && !canGenerate()}
            onClick={() => busy() ? cancel() : generate()}>{primaryLabel()}</button>
          <Show when={takes().length > 0}>
            <button title={t('u.putInSong')} type="button" class="smallbtn primary" disabled={busy() || switching() || adjusting()} onClick={place}>{t('sk.add')}</button>
          </Show>
        </Show>
        <Show when={mode() === 'variation' && variation()}>
          <button title={t('u.genGo')} type="button" class={['smallbtn', { primary: !varTakes().length && !busy() }]} disabled={!busy() && !varCanGenerate()}
            onClick={() => busy() ? cancel() : generateVar()}>{primaryLabel()}</button>
          <Show when={varTakes().length > 0}>
            <button type="button" class="smallbtn primary" disabled={!varSel() || switching() || busy()} title={t('gen.replaceTip')} onClick={replace}>{t('gen.replace')}</button>
          </Show>
        </Show>
      </div>
    </div></div>
  </DialogBoundary></Portal>;
}
