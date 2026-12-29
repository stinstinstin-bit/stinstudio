// The guide's line over the Playlist (state/guideNext.ts), and auto mix's result: Before / After at equal
// loudness, how much of it, what changed. The result is shared with the Mixer's title bar.
import { Show } from 'solid-js';
import { t } from '../lib/i18n';
import { createSignal } from '../lib/reactive';
import { autoMixBusy, autoMixResult, openAutoMixLines, setAutoMixAmount } from '../state/autoMix';
import { compareSide, comparing, endCompare, toggleCompare, type CompareKind } from '../state/compare';
import { guideStep, hideGuide, pointAt, skipStep } from '../state/guideNext';
import { hideClashes } from '../state/clashes';
import { guiding } from '../state/guide';
import { isMobile } from '../state/mobile';
import { Knob } from '../ui/Knob';

const stop = (e: Event) => e.stopPropagation();

/** Before | After, and × to stop comparing. */
export function CompareSwitch(props: { kind: CompareKind }) {
  const side = () => compareSide(props.kind);
  const pick = (to: 'before' | 'after') => { if (side() !== to) void toggleCompare(); };
  return (
    <Show when={side()}>
      <div class="seg cmpseg" role="radiogroup" aria-label={t('c.cmp.label')} title={t('c.cmp.tip')} onPointerDown={stop}>
        <button role="radio" class={{ on: side() === 'before' }} aria-checked={side() === 'before' ? 'true' : 'false'} disabled={comparing()} onClick={() => pick('before')}>{t('c.am.showBefore')}</button>
        <button role="radio" class={{ on: side() === 'after' }} aria-checked={side() === 'after' ? 'true' : 'false'} disabled={comparing()} onClick={() => pick('after')}>{t('c.am.showAfter')}</button>
      </div>
    </Show>
  );
}

/** After auto mix: compare, the Amount knob, what changed. */
export function AutoMixResult() {
  // the knob moves at once; the song follows when it is let go (the step is taken back and put again)
  const [drag, setDrag] = createSignal<number | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const now = () => drag() ?? autoMixResult()?.amount ?? 1;
  const send = () => { clearTimeout(timer); const v = drag(); if (v != null) void setAutoMixAmount(v).finally(() => setDrag(null)); };
  const wheel = (v: number) => { setDrag(v); clearTimeout(timer); timer = setTimeout(send, 450); };
  return (
    <Show when={autoMixResult()}>
      <div class="amres" onPointerDown={stop}>
        <CompareSwitch kind="mix" />
        <div class={['amknob', { off: autoMixBusy() || compareSide('mix') !== 'after' }]} inert={autoMixBusy() || compareSide('mix') !== 'after'}>
          <Knob key="automix" size="hd" label={t('c.am.amount')} title={t('c.am.amountTip')} t={now} text={() => Math.round(Math.max(0.1, now()) * 100) + '%'} headerValueChars={4}
            onStart={() => {}} onChange={setDrag} onEnd={send} onReset={() => { setDrag(1); send(); }} onWheel={wheel} />
        </div>
        <button class="smallbtn" title={t('c.am.whatTip')} onClick={e => openAutoMixLines(e.clientX, e.clientY)}>{t('c.am.what')}</button>
        <button class="ibtn" title={t('c.cmp.endTip')} aria-label={t('c.cmp.endTip')} disabled={comparing()} onClick={endCompare}>×</button>
      </div>
    </Show>
  );
}

export function SongGuide() {
  const step = () => (guiding() || isMobile() ? null : guideStep());
  const result = () => !guiding() && !isMobile() && (autoMixResult() != null || compareSide('clash') != null);
  /** Lines the user asked for close; the guide's own offers can be skipped or the guide hidden. */
  const asked = () => ['again', 'fixAll', 'left'].includes(step()?.id ?? '');
  return (
    <Show when={step() || result()}>
      <div class="sguide" role="region" aria-label={t('c.gd.title')} onPointerDown={stop}>
        <Show when={autoMixResult()} fallback={<CompareSwitch kind="clash" />}><AutoMixResult /></Show>
        <Show when={step()}>{s => (
          <>
            <span class="sgtext" role="status" title={s().text}>{s().text}</span>
            <Show when={s().act}>{a => <button class="smallbtn primary" title={s().text + " · " + a().label} onClick={e => a().run(e)}>{a().label}</button>}</Show>
            <Show when={s().more}>{a => <button class="smallbtn" title={s().text + " · " + a().label} onClick={e => a().run(e)}>{a().label}</button>}</Show>
            <Show when={s().point}>{p => <button class="smallbtn" title={t('c.gd.showTip')} onClick={() => pointAt(p())}>{t('c.gd.show')}</button>}</Show>
            <Show when={s().id !== 'busy'}>
              <Show when={!asked()} fallback={<button class="ibtn" title={t('c.cl.close')} aria-label={t('c.cl.close')} onClick={hideClashes}>×</button>}>
                <button class="smallbtn" title={t('c.gd.skipTip')} onClick={() => skipStep(s().id)}>{t('c.gd.skip')}</button>
                <button class="ibtn" title={t('c.gd.hide')} aria-label={t('c.gd.hide')} onClick={hideGuide}>×</button>
              </Show>
            </Show>
          </>
        )}</Show>
      </div>
    </Show>
  );
}
