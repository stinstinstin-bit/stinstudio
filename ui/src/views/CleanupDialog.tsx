import { DemoMessage } from '../ui/DownloadSynkopa';
// "Clean up recording…" dialog: shows whole-take analysis (noise floor, SNR, mains hum, clicks,
// speech vs. music), lets the musician pick repairs and strength, A/B preview Original vs. Cleaned,
// download DeepFilterNet3 on demand for speech, and apply as a new WAV in one undo step.
import { createMemo, Show } from 'solid-js';
import type { CleanupKind } from '../api/types';
import { fmtBytes } from '../lib/format';
import { t } from '../lib/i18n';
import { S } from '../state/store';
import { fmtSpan } from '../state/stems';
import {
  applyCleanup, cancelCleanup, CLEANUP, closeCleanup, effectiveCleanupKind,
  needsSpeechModel, previewCleanup, setCleanupSetting, stopCleanupPreview,
} from '../state/cleanup';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

const pct = (f: number) => Math.round(Math.max(0, Math.min(1, f)) * 100) + '%';

const STAGE_KEY = {
  analyze: 'd.clean.stage.analyze',
  download: 'd.clean.stage.download',
  declick: 'd.clean.stage.declick',
  dehum: 'd.clean.stage.dehum',
  denoise: 'd.clean.stage.denoise',
  apply: 'd.clean.stage.apply',
} as const;

export function CleanupDialog() {
  const clip = createMemo(() => (CLEANUP.win != null ? S.project.clips.find(c => c.id === CLEANUP.win) : undefined));
  const src = () => S.project.sources.find(s => s.id === clip()?.ref);
  const a = () => CLEANUP.analysis;
  const s = () => CLEANUP.settings;
  const busy = () => CLEANUP.busy != null;
  const working = () => CLEANUP.analyzing || busy();
  const hasRepair = () => (s().declick || (s().dehum && !!a()?.hum) || s().denoise) && s().amount > 0;
  const maxDb = () => Math.round(30 * Math.max(0, Math.min(1, s().amount)));
  const needModel = () => needsSpeechModel();
  const size = () => fmtBytes(CLEANUP.model?.bytes ?? 0);
  const modeValue = (): 'auto' | CleanupKind => s().kind ?? 'auto';
  const stageText = () => (CLEANUP.stage ? t(STAGE_KEY[CLEANUP.stage], { pct: pct(CLEANUP.frac) }) : '');
  const barFrac = () => (!CLEANUP.stage ? 0 : CLEANUP.stage === 'analyze' ? 0.15 : Math.max(0.04, CLEANUP.frac));
  const applyLabel = () => (needModel() ? t('d.clean.downloadApply', { size: size() }) : t('d.clean.apply'));

  const blocked = (): string | null => {
    const c = clip();
    if (!c) return null;
    if (c.ref in S.missing) return t('d.clean.missing');
    if (CLEANUP.analyzing) return t('d.clean.stage.analyze', { pct: '' });
    if (!hasRepair()) return t('d.clean.none');
    return null;
  };

  const setMode = (m: 'auto' | CleanupKind) => setCleanupSetting('kind', m === 'auto' ? null : m);

  return (
    <Show when={clip()}>
      {_c => (
        <DialogBoundary name={t('d.clean.title')} close={closeCleanup}>
          <div class="overlay" onPointerDown={closeCleanup}>
            <div
              class="dialog cleandlg"
              aria-labelledby="clean-title"
              ref={el => modal(el, { close: closeCleanup })}
              onPointerDown={e => e.stopPropagation()}
              data-cleanup-dialog
              onKeyDown={e => {
                if (e.code === 'Space' && !(e.target instanceof HTMLInputElement)) {
                  e.preventDefault();
                  if (CLEANUP.playing) stopCleanupPreview();
                  else void previewCleanup('cleaned');
                }
              }}
            >
              <div class="stems-hd">
                <div class="stems-hd-txt">
                  <span id="clean-title" class="stems-title">{t('d.clean.title')}</span>
                  <span class="stems-sub">
                    <span class="ell" title={src()?.name}>{src()?.name}</span>
                    <Show when={src()}>
                      {sr => <span class="mono stems-len">{fmtSpan(sr().dur)} · {Math.round(sr().sr / 100) / 10} kHz</span>}
                    </Show>
                  </span>
                </div>
                <button class="stems-x" onClick={closeCleanup} title={t('d.clean.close') + '\n' + t('u.close')} aria-label={t('d.clean.close')}>×</button>
              </div>

              <Show when={a()} fallback={
                <Show when={CLEANUP.analyzing}>
                  <div class="stems-progress" data-cleanup-progress>
                    <span>{stageText()}</span>
                    <div class="stems-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={15}>
                      <div style={{ width: '15%' }} />
                    </div>
                  </div>
                </Show>
              }>
                {an => (
                  <div class="clean-body">
                    <div class="clean-stats" data-cleanup-stats>
                      <div class="clean-stat">
                        <span class="clean-stat-k">{t('d.clean.stat.noise')}</span>
                        <span class="mono clean-stat-v">{an().noiseDb.toFixed(1)} dBFS</span>
                      </div>
                      <div class="clean-stat">
                        <span class="clean-stat-k">{t('d.clean.stat.snr')}</span>
                        <span class="mono clean-stat-v">{an().snrDb.toFixed(1)} dB</span>
                      </div>
                      <div class="clean-stat">
                        <span class="clean-stat-k">{t('d.clean.stat.hum')}</span>
                        <span class="mono clean-stat-v">
                          {an().hum ? `${Math.round(an().hum!.f0)} Hz` : t('d.clean.stat.none')}
                        </span>
                      </div>
                      <div class="clean-stat">
                        <span class="clean-stat-k">{t('d.clean.stat.clicks')}</span>
                        <span class="mono clean-stat-v">
                          {an().clickCount > 0 ? String(an().clickCount) : t('d.clean.stat.none')}
                        </span>
                      </div>
                    </div>

                    <div class="clean-sec">
                      <span class="clean-lbl">{t('d.clean.mode')}</span>
                      <div class="clean-modes" role="group" aria-label={t('d.clean.mode')}>
                        <button title={t('u.cleanKind')}
                          type="button"
                          class={['clean-mode', { on: modeValue() === 'auto' }]}
                          aria-pressed={modeValue() === 'auto' ? 'true' : 'false'}
                          disabled={busy()}
                          onClick={() => setMode('auto')}
                          data-clean-mode="auto"
                        >
                          {t('d.clean.mode.auto', { kind: t(an().kind === 'speech' ? 'd.clean.kind.speech' : 'd.clean.kind.music') })}
                        </button>
                        <button title={t('u.cleanKind')}
                          type="button"
                          class={['clean-mode', { on: modeValue() === 'music' }]}
                          aria-pressed={modeValue() === 'music' ? 'true' : 'false'}
                          disabled={busy()}
                          onClick={() => setMode('music')}
                          data-clean-mode="music"
                        >
                          {t('d.clean.kind.music')}
                        </button>
                        <button title={t('u.cleanKind')}
                          type="button"
                          class={['clean-mode', { on: modeValue() === 'speech' }]}
                          aria-pressed={modeValue() === 'speech' ? 'true' : 'false'}
                          disabled={busy()}
                          onClick={() => setMode('speech')}
                          data-clean-mode="speech"
                        >
                          {t('d.clean.kind.speech')}
                        </button>
                      </div>
                    </div>

                    <div class="clean-toggles" role="group" aria-label={t('d.clean.repairs')}>
                      <button title={t('u.cleanOne')}
                        type="button"
                        class={['clean-tog', { on: s().declick }]}
                        aria-pressed={s().declick ? 'true' : 'false'}
                        disabled={busy()}
                        onClick={() => setCleanupSetting('declick', !s().declick)}
                        data-clean-toggle="declick"
                      >
                        <span class="clean-dot" />
                        <span class="clean-tog-name">{t('d.clean.declick')}</span>
                        <span class="clean-tog-hint">
                          {an().clickCount > 0 ? t('d.clean.declickFound', { n: an().clickCount }) : t('d.clean.declickHint')}
                        </span>
                      </button>

                      <button title={t('u.cleanOne')}
                        type="button"
                        class={['clean-tog', { on: s().dehum && !!an().hum }]}
                        aria-pressed={s().dehum && !!an().hum ? 'true' : 'false'}
                        disabled={busy() || !an().hum}
                        onClick={() => setCleanupSetting('dehum', !s().dehum)}
                        data-clean-toggle="dehum"
                      >
                        <span class="clean-dot" />
                        <span class="clean-tog-name">{t('d.clean.dehum')}</span>
                        <span class="clean-tog-hint">
                          {an().hum
                            ? t('d.clean.dehumFound', { hz: Math.round(an().hum!.f0), n: an().hum!.harmonics.length })
                            : t('d.clean.dehumNone')}
                        </span>
                      </button>

                      <button title={t('u.cleanOne')}
                        type="button"
                        class={['clean-tog', { on: s().denoise }]}
                        aria-pressed={s().denoise ? 'true' : 'false'}
                        disabled={busy()}
                        onClick={() => setCleanupSetting('denoise', !s().denoise)}
                        data-clean-toggle="denoise"
                      >
                        <span class="clean-dot" />
                        <span class="clean-tog-name">{t('d.clean.denoise')}</span>
                        <span class="clean-tog-hint">
                          {effectiveCleanupKind() === 'speech' ? t('d.clean.denoiseSpeech') : t('d.clean.denoiseMusic', { db: maxDb() })}
                        </span>
                      </button>
                    </div>

                    <div class="clean-amt">
                      <div class="clean-amt-hd">
                        <label for="clean-amount" class="clean-lbl">{t('d.clean.strength')}</label>
                        <span class="mono clean-amt-val">{pct(s().amount)} · −{maxDb()} dB</span>
                      </div>
                      <input title={t('h.dnamt')}
                        id="clean-amount"
                        type="range"
                        min={0}
                        max={100}
                        step={1}
                        value={Math.round(s().amount * 100)}
                        disabled={busy()}
                        onInput={e => setCleanupSetting('amount', Number(e.currentTarget.value) / 100)}
                        data-clean-amount
                      />
                    </div>

                    <div class="clean-ab">
                      <span class="clean-lbl">{t('d.clean.preview')}</span>
                      <div class="clean-ab-btns">
                        <button title={t('u.listen')}
                          type="button"
                          class={['smallbtn', { primary: CLEANUP.playing === 'original' }]}
                          disabled={busy()}
                          onClick={() => void previewCleanup('original')}
                          data-clean-preview="original"
                        >
                          {t('d.clean.original')}
                        </button>
                        <button title={t('u.listen')}
                          type="button"
                          class={['smallbtn', { primary: CLEANUP.playing === 'cleaned' }]}
                          disabled={busy() || !hasRepair()}
                          onClick={() => void previewCleanup('cleaned')}
                          data-clean-preview="cleaned"
                        >
                          {t('d.clean.cleaned')}
                        </button>
                        <Show when={CLEANUP.playing}>
                          <button title={t('u.stopListen')} type="button" class="smallbtn" onClick={stopCleanupPreview} data-clean-stop>
                            {t('d.clean.stop')}
                          </button>
                        </Show>
                      </div>
                    </div>

                    <Show when={busy()}>
                      <div class="stems-progress clean-prog" data-cleanup-progress>
                        <span>{stageText()}</span>
                        <div class="stems-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(barFrac() * 100)}>
                          <div style={{ width: barFrac() * 100 + '%' }} />
                        </div>
                      </div>
                    </Show>

                    <Show when={needModel() && !busy()}>
                      <div class="stems-box clean-box">
                        <span>{t('d.clean.modelNeeded', { size: size() })}</span>
                        <span class="mono sel-text stems-lic ell" title={CLEANUP.model?.licenseUrl}>
                          {t('d.clean.license')}: {CLEANUP.model?.licenseUrl?.replace(/^https?:\/\//, '')}
                        </span>
                      </div>
                    </Show>

                    <Show when={!busy()}>
                      <p class="clean-note">{t('d.clean.what')}</p>
                    </Show>
                  </div>
                )}
              </Show>

              <Show when={CLEANUP.error}>
                <div class="stems-box err" role="alert" data-cleanup-error><DemoMessage text={CLEANUP.error} /></div>
              </Show>

              <div class="stems-foot dlgfoot">
                <Show when={busy()} fallback={
                  <>
                    <button title={t('u.close')} class="smallbtn" onClick={closeCleanup}>{t('d.clean.close')}</button>
                    <button
                      class="smallbtn primary"
                      data-autofocus
                      disabled={working() || !!blocked()}
                      title={blocked() ?? ''}
                      onClick={() => void applyCleanup()}
                      data-cleanup-apply
                    >
                      {applyLabel()}
                    </button>
                  </>
                }>
                  <button title={t('u.cancel')} class="smallbtn" onClick={cancelCleanup} data-cleanup-cancel>{t('d.clean.cancel')}</button>
                </Show>
              </div>
            </div>
          </div>
        </DialogBoundary>
      )}
    </Show>
  );
}
