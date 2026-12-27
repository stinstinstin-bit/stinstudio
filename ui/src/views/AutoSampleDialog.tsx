// Chop's auto-sampling ("Auto-sample…" in an instrument channel's menu): pick the keys, the step
// between them, the velocity layers, round robins and how long each note is held, then the channel
// is played note by note offline into a new sampler channel with Chop in Multi mode
// (state/pattern.ts `autoSampleChannel`; the engine side is engine/autosample.rs and
// dsp/suite/chop/autosample.rs).
import { For, Show } from 'solid-js';
import type { AutoSampleSpec, Id } from '../api/types';
import { t } from '../lib/i18n';
import { createSignal } from '../lib/reactive';
import { AUTO_SAMPLE_DEFAULT, autoSampleTakes } from '../lib/chop';
import { autoSampleChannel } from '../state/pattern';
import { S } from '../state/store';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

const NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
/** "C4" for MIDI 60, as the Piano roll labels keys. */
export const keyName = (k: number) => NAMES[k % 12] + (Math.floor(k / 12) - 1);
const KEYS = Array.from({ length: 128 }, (_, k) => k);
const STEPS = [1, 2, 3, 4, 6, 12];

const [win, setWin] = createSignal<{ chan: Id } | null>(null);
const [busy, setBusy] = createSignal(false);
/** The plan, kept between openings (the last one used). */
const [plan, setPlan] = createSignal<AutoSampleSpec>({ ...AUTO_SAMPLE_DEFAULT });

/** Opens the dialog for instrument channel `chan`. */
export const openAutoSample = (chan: Id) => setWin({ chan });

/** Seconds of rendering the plan asks for (each take's hold and tail; the engine renders faster than that). */
export const autoSampleSeconds = (s: AutoSampleSpec) => autoSampleTakes(s) * (s.hold + s.tail + 0.05);

export function AutoSampleDialog() {
  const close = () => { if (!busy()) setWin(null); };
  const chan = () => (S.project.channels ?? []).find(c => c.id === win()?.chan);
  const set = <K extends keyof AutoSampleSpec>(k: K, v: number) => setPlan({ ...plan(), [k]: v });
  const takes = () => autoSampleTakes(plan());
  const tooMany = () => takes() > 1024;
  const run = async () => {
    const w = win(); if (!w || busy() || tooMany() || !takes()) return;
    setBusy(true);
    try { if (await autoSampleChannel(w.chan, plan())) setWin(null); } finally { setBusy(false); }
  };
  const num = (k: 'hold' | 'tail', lo: number, hi: number, label: string) => (
    <input title={t('u.autoSampleSet')} class="textin" style={{ width: '64px' }} type="number" min={lo} max={hi} step="0.5" aria-label={label} value={plan()[k]} disabled={busy()}
      onChange={e => { const x = +e.currentTarget.value; set(k, Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : plan()[k]); }} />
  );
  const keySel = (k: 'lo' | 'hi', label: string) => (
    <select title={t('u.autoSampleSet')} class="sel" aria-label={label} value={String(plan()[k])} disabled={busy()} onChange={e => set(k, +e.currentTarget.value)}>
      <For each={KEYS}>{x => <option value={String(x)}>{keyName(x)}</option>}</For>
    </select>
  );
  const seg = (k: 'step' | 'layers' | 'rr', opts: number[], label: string) => (
    <div class="seg" role="radiogroup" aria-label={label}>
      <For each={opts}>{n => <button title={t('u.autoSampleSet')} type="button" role="radio" aria-checked={plan()[k] === n ? 'true' : 'false'} class={{ on: plan()[k] === n }} disabled={busy()} onClick={() => set(k, n)}>{n}</button>}</For>
    </div>
  );
  return (
    <Show when={win() && chan()}>
      {c => (
        <DialogBoundary name={t('c.as.title')} close={close}>
          <div class="overlay" onPointerDown={close}>
            <div class="dialog dlgsm" role="dialog" aria-modal="true" aria-labelledby="as-hd" ref={el => modal(el, { close })} onPointerDown={e => e.stopPropagation()}>
              <div class="hd"><span id="as-hd">{t('c.as.title')} · {c().name}</span><button title={t('u.close')} aria-label={t('d.ui.cancel')} disabled={busy()} onClick={close}>×</button></div>
              <p class="dlgtext">{t('c.as.intro')}</p>
              <div class="form">
                <label>{t('c.as.range')}</label>
                <div style={{ display: 'flex', 'align-items': 'center', gap: '6px' }}>{keySel('lo', t('c.as.from'))}<span>–</span>{keySel('hi', t('c.as.to'))}</div>
                <label>{t('c.as.step')}</label>
                {seg('step', STEPS, t('c.as.step'))}
                <label>{t('c.as.layers')}</label>
                {seg('layers', [1, 2, 3, 4, 6, 8], t('c.as.layers'))}
                <label>{t('c.as.rr')}</label>
                {seg('rr', [1, 2, 3, 4], t('c.as.rr'))}
                <label>{t('c.as.length')}</label>
                <div style={{ display: 'flex', 'align-items': 'center', gap: '6px' }}>{num('hold', 0.1, 20, t('c.as.hold'))}<span>{t('c.as.holdUnit')}</span>{num('tail', 0, 10, t('c.as.tail'))}<span>{t('c.as.tailUnit')}</span></div>
              </div>
              <p class="dlgtext" role="status">
                <Show when={plan().lo <= plan().hi} fallback={t('c.as.badRange')}>
                  <Show when={!tooMany()} fallback={t('c.as.tooMany', { n: takes() })}>
                    {t('c.as.summary', { n: takes(), min: Math.max(1, Math.round(autoSampleSeconds(plan()) / 60)) })}
                  </Show>
                </Show>
              </p>
              <div class="dlgfoot">
                <button title={t('u.cancel')} class="smallbtn" disabled={busy()} onClick={close}>{t('d.ui.cancel')}</button>
                <button title={t('u.autoSample')} class="smallbtn primary" data-autofocus disabled={busy() || tooMany() || !takes()} onClick={() => void run()}>
                  {busy() ? t('c.as.running') : t('c.as.go')}
                </button>
              </div>
            </div>
          </div>
        </DialogBoundary>
      )}
    </Show>
  );
}
