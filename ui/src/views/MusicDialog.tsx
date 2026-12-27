import { DemoMessage } from '../ui/DownloadSynkopa';
import { For, Show } from 'solid-js';
import { createSignal, effect } from '../lib/reactive';
import { be } from '../api/backend';
import type { KeyCandidate, MusicAnalysis } from '../api/types';
import { keyUsesFlats } from '../lib/chords';
import { isPitchCorrect } from '../lib/suite';
import { t } from '../lib/i18n';
import { NOTE_NAMES } from '../lib/pitch';
import * as A from '../state/actions';
import { findFx, insName, S } from '../state/store';
import { U } from '../state/ui';
import { DialogBoundary } from '../ui/PanelBoundary';
import { ChordsPanel } from './ChordsPanel';
import { modal } from '../ui/modal';
import { radioKeys } from '../ui/radioKeys';

/** "100" for a whole BPM (what the detector settles on for produced music), else "123.40". */
const fmtBpm = (b: number) => (Number.isInteger(b) ? String(b) : b.toFixed(2));
/** A note spelled for a key: Eb in Eb major, D# in E major. */
const noteName = (pc: number, flats: boolean) => (flats ? FLAT_NAMES : NOTE_NAMES)[((pc % 12) + 12) % 12];
const FLAT_NAMES = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
/** "Eb major", "F# minor": the tonic spelled as the key writes it. */
const keyLabel = (root: number, minor: boolean) => `${noteName(root, keyUsesFlats(root, minor))} ${t(minor ? 'd.music.minor' : 'd.music.major')}`;

export function MusicDialog() {
  const [loading, setLoading] = createSignal(false);
  const [err, setErr] = createSignal<string | null>(null);
  const [res, setRes] = createSignal<MusicAnalysis | null>(null);
  const [selBpm, setSelBpm] = createSignal<number | null>(null);
  const [selKey, setSelKey] = createSignal<KeyCandidate | null>(null);
  let reqId = 0;

  effect(() => {
    const w = U.musicWin;
    if (!w) return;
    const id = ++reqId;
    setLoading(true);
    setErr(null);
    setRes(null);
    be()
      .musicAnalyze({ clipId: w.clipId, excludeFx: w.fxId })
      .then(r => {
        if (id !== reqId) return;
        setRes(r);
        setSelBpm(r.tempo?.bpm ?? null);
        setSelKey(r.key ? { root: r.key.root, minor: r.key.minor, score: r.key.candidates[0]?.score ?? 1 } : null);
        setLoading(false);
      })
      .catch(e => {
        if (id !== reqId) return;
        setErr(String(e));
        setLoading(false);
      });
  });

  const clip = () => {
    const cid = U.musicWin?.clipId;
    return cid != null ? S.project.clips.find(c => c.id === cid) : undefined;
  };
  const srcName = () => {
    const c = clip();
    if (c) return S.project.sources.find(s => s.id === c.ref)?.name ?? t('d.music.clip');
    const fxId = U.musicWin?.fxId;
    if (fxId != null) {
      const ff = findFx(fxId);
      return ff ? t('d.music.backing.ex', { name: insName(ff.m) }) : t('d.music.backing');
    }
    return t('d.music.allclips');
  };
  const tuneCount = () => {
    let n = 0;
    for (const ins of S.project.inserts) for (const f of ins.fx) if (isPitchCorrect(f)) n++;
    return n;
  };

  return (
    <Show when={U.musicWin}>
      <DialogBoundary name={t('d.ui.pn.music')} close={A.closeMusicAnalysis}>
      <div class="overlay" onPointerDown={A.closeMusicAnalysis}>
        <div class="dialog" aria-label={t(U.musicWin?.clipId != null ? 'd.music.titleClip' : 'd.music.title', { name: srcName() })} ref={el => modal(el, { close: A.closeMusicAnalysis })}
          style={{ width: U.musicWin?.clipId != null ? 'min(780px, 94vw)' : 'min(520px, 92vw)' }} onPointerDown={e => e.stopPropagation()} data-music-dialog>
          <div class="hd">
            <span>{t(U.musicWin?.clipId != null ? 'd.music.titleClip' : 'd.music.title', { name: srcName() })}</span>
            <button title={t('u.close')} aria-label={t('d.upd.btn.close')} onClick={A.closeMusicAnalysis}>×</button>
          </div>
          <Show when={loading()}>
            <div class="row" style={{ gap: '10px', padding: '24px 0', 'justify-content': 'center', color: 'var(--fg3)' }}>
              <div class="spin" />
              <span>{t('d.music.analyzing')}</span>
            </div>
          </Show>
          <Show when={err()}>
            <div class="note err" style={{ padding: '12px 0' }}><DemoMessage text={err()} /></div>
          </Show>
          <Show when={!loading() && !err() && res()}>
            {r => (
              <div class="mres-body">
                <div class={['mres-row', { pair: U.musicWin?.clipId != null }]}>
                {/* ---- TEMPO ---- */}
                <section class="mres" aria-label={t('d.music.tempoAria')} data-music-tempo>
                  <div class="mres-hd">
                    <span class="tag9">{t('d.music.tempo')}</span>
                    <Show when={r().tempo}>
                      {tp => <span class="mres-conf">{t('d.music.confidence', { n: Math.round(tp().confidence * 100) })}</span>}
                    </Show>
                  </div>
                  <Show when={r().tempo} fallback={<span class="note">{t('d.music.notempo')}</span>}>
                    {tp => (
                      <>
                        <div class="mres-cands" role="radiogroup" onKeyDown={radioKeys} aria-label={t('d.music.tempo')}>
                          <For each={[...tp().candidates].sort((a, b) => a.bpm - b.bpm)}>
                            {c => {
                              const tag = () => (c.bpm === tp().bpm ? t('d.music.main') : c.bpm < tp().bpm ? t('d.music.half') : t('d.music.double'));
                              const on = () => selBpm() === c.bpm;
                              return (
                                <button title={t('u.musicGuess')} class={['mres-cand', { on: on(), main: c.bpm === tp().bpm }]} role="radio" aria-checked={on() ? 'true' : 'false'}
                                  onClick={() => setSelBpm(c.bpm)}>
                                  <span class="mres-big mono">{fmtBpm(c.bpm)}</span>
                                  <span class="mres-tag">{tag()}</span>
                                </button>
                              );
                            }}
                          </For>
                        </div>
                        <div class="mres-act">
                          <button class="smallbtn primary" disabled={selBpm() == null} title={U.musicWin?.clipId != null ? t('d.music.fitnote') : undefined}
                            onClick={() => { if (selBpm() != null) A.applyDetectedTempo(selBpm()!, U.musicWin?.clipId); }}>
                            {t('d.music.settempo', { bpm: fmtBpm(selBpm() ?? tp().bpm) })}
                          </button>
                          <Show when={U.musicWin?.clipId != null}>
                            <span class="mres-note">{t('d.music.fitnoteShort')}</span>
                          </Show>
                        </div>
                      </>
                    )}
                  </Show>
                </section>

                {/* ---- KEY ---- */}
                <section class="mres" aria-label={t('d.music.keyAria')} data-music-key>
                  <div class="mres-hd">
                    <span class="tag9">{t('d.music.key')}</span>
                    <Show when={r().key}>
                      {k => (
                        <span class="mres-conf">
                          {t('d.music.confidence', { n: Math.round(k().confidence * 100) })}
                          <Show when={Math.abs(k().tuningCents) >= 3}>
                            {t('d.music.tuning', { sign: k().tuningCents > 0 ? '+' : '−', n: Math.abs(Math.round(k().tuningCents)) })}
                          </Show>
                        </span>
                      )}
                    </Show>
                  </div>
                  <Show when={r().key} fallback={<span class="note">{t('d.music.nokey')}</span>}>
                    {k => (
                      <>
                        <div class="mres-cands" role="radiogroup" onKeyDown={radioKeys} aria-label={t('d.music.key')}>
                          <For each={k().candidates}>
                            {(c, i) => {
                              const on = () => selKey()?.root === c.root && selKey()?.minor === c.minor;
                              return (
                                <button title={t('u.musicGuess')} class={['mres-cand', 'key', { on: on(), main: i() === 0 }]} role="radio" aria-checked={on() ? 'true' : 'false'}
                                  onClick={() => setSelKey(c)}>
                                  <span class="mres-big">{keyLabel(c.root, c.minor)}</span>
                                  <span class="mres-tag">{i() === 0 ? t('d.music.main') : t('d.music.alt', { n: i() + 1 })}</span>
                                </button>
                              );
                            }}
                          </For>
                        </div>

                        {/* how strongly each note sounds: the key's tonic lit */}
                        <div class="mres-chroma" aria-hidden="true">
                          <For each={NOTE_NAMES}>
                            {(_, pc) => {
                              const v = () => Math.max(0.06, k().chroma[pc()] ?? 0);
                              const isRoot = () => selKey()?.root === pc();
                              const flats = () => { const sk = selKey(); return sk ? keyUsesFlats(sk.root, sk.minor) : false; };
                              return (
                                <div class={['mres-pc', { on: isRoot() }]}>
                                  <i style={{ height: Math.round(v() * 100) + '%' }} />
                                  <span>{noteName(pc(), flats())}</span>
                                </div>
                              );
                            }}
                          </For>
                        </div>

                        <div class="mres-act">
                          <button title={t('u.setKey')} class={['smallbtn', { primary: U.musicWin?.fxId == null }]} disabled={!selKey()}
                            onClick={() => { const sk = selKey(); if (sk) A.setProjectKey(sk.root, sk.minor); }}>
                            {t('d.music.setproject', { key: selKey() ? keyLabel(selKey()!.root, selKey()!.minor) : '' })}
                          </button>
                          <Show when={tuneCount() === 0}><span class="mres-note">{t('d.music.addpc')}</span></Show>
                        </div>
                        <Show when={tuneCount() > 0}>
                          <div class="mres-act">
                            <Show when={U.musicWin?.fxId != null}>
                              <button title={t('u.setKey')} class="smallbtn primary" disabled={!selKey()}
                                onClick={() => { const sk = selKey(); if (sk) A.applyKeyToTune(sk.root, sk.minor, U.musicWin!.fxId); }}>
                                {t('d.music.setthis', { key: selKey() ? keyLabel(selKey()!.root, selKey()!.minor) : '' })}
                              </button>
                            </Show>
                            <Show when={U.musicWin?.fxId == null || tuneCount() > 1}>
                              <button title={t('u.setKey')} class={['smallbtn', { primary: U.musicWin?.fxId == null }]} disabled={!selKey()}
                                onClick={() => { const sk = selKey(); if (sk) A.applyKeyToTune(sk.root, sk.minor, 'all'); }}>
                                {t('d.music.setall', { n: tuneCount() })}
                              </button>
                            </Show>
                          </div>
                        </Show>
                      </>
                    )}
                  </Show>
                </section>
                </div>

                {/* ---- CHORDS (an audio clip) ---- */}
                <Show when={U.musicWin?.clipId != null}>
                  <ChordsPanel clipId={U.musicWin!.clipId!} keyRoot={selKey()?.root ?? null} minor={!!selKey()?.minor} />
                </Show>
              </div>
            )}
          </Show>
        </div>
      </div>
      </DialogBoundary>
    </Show>
  );
}
