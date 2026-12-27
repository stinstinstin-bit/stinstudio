import { DemoMessage } from '../ui/DownloadSynkopa';
import { settleSelection } from '../ui/editMotion';
// Export: what to render (pattern, song or the ruler selection, drawn as a small overview with the
// tail), as one mix or stems, how the tail ends, and one quality slider from MP3 128 kbps to WAV
// 32-bit float with the file size. Sample rate, dither and an MP3 mix's cover image sit under More. While it renders, the dialog shows the engine's progress: the file in progress, a live peak waveform,
// the song position, elapsed and remaining time, render speed and the peak level.
import { guideExported } from '../state/guide';
import { For, Show } from 'solid-js';
import { createSignal, onCleanup, onMount } from '../lib/reactive';
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { baseName, fmtBytes } from '../lib/format';
import {
  exportBytes, exportOverall, exportRange, exportRemaining, exportSeconds, fmtExportLen, fmtMs, hasLoop, patternProject,
  QUALITY_STOPS, qualityIndex, qualityText, stemInserts, wavePath,
  type ExportEncoding,
} from '../lib/export';
import type { AutoTailResult, ExportAudioOptions, ExportProgress } from '../api/types';
import { RangeMap } from './exportRangeMap';
import { S } from '../state/store';
import { say, setU, U } from '../state/ui';
import { cancelExportOrClose } from '../state/actions';
import { modePattern, patMode, previewPattern } from '../state/pattern';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';
import { coverFor, rememberCover } from '../lib/exportCover';
import { projectId } from '../state/keySuggest';

/** FL Studio's three tail modes: Cut remainder, Leave remainder (here: Auto, the tail as long as
 *  it is audible), Wrap remainder (a WAV of the loop only). */
type TailMode = 'cut' | 'auto' | 'wrap';
/** The saved mode; before Auto the dialog saved an index into Cut, 2 s, 8 s, Wrap (both fixed tails become Auto). */
const savedTail = (s: Saved): TailMode =>
  s.tailMode === 'cut' || s.tailMode === 'wrap' || s.tailMode === 'auto' ? s.tailMode : s.tail === 0 ? 'cut' : s.tail === 3 ? 'wrap' : 'auto';
const RATES = [48000, 44100] as const;
const FKEY = 'wave.export.fmt';

type Saved = {
  /** The quality slider's encoding, for a mix and for stems (each keeps its own). */
  enc?: ExportEncoding; stemsEnc?: ExportEncoding;
  /** Before the slider: the format ('wav' | 'flac' | 'mp3'; `mp3`/`stemsMp3` before FLAC) and its settings. */
  fmt?: string; stemsFmt?: string; mp3?: boolean; stemsMp3?: boolean; kb?: number; wavBits?: number; flacBits?: number;
  stems?: boolean; master?: boolean; dither?: boolean; dither16?: boolean; rate?: number;
  /** `tail` is the pre-Auto index (Cut, 2 s, 8 s, Wrap); `tailMode` replaced it. */
  tail?: number; tailMode?: TailMode; more?: boolean;
};

/** `aria-checked` takes the strings. */
const ck = (on: boolean) => (on ? 'true' : 'false');

/** The slider stop a saved dialog had: its encoding, or one built from the settings before the slider. */
const savedQuality = (s: Saved, stems: boolean): number => {
  const enc = stems ? s.stemsEnc : s.enc;
  if (enc && typeof enc === 'object') return qualityIndex(enc);
  const f = stems ? s.stemsFmt ?? (s.stemsMp3 ? 'mp3' : undefined) : s.fmt ?? (s.mp3 ? 'mp3' : undefined);
  if (f === 'mp3') return qualityIndex({ format: 'mp3', kbps: s.kb ?? 320 });
  if (f === 'flac') return qualityIndex({ format: 'flac', bits: s.flacBits === 16 ? 16 : 24 });
  if (f === 'wav' || s.wavBits) return qualityIndex({ format: 'wav', bits: s.wavBits === 16 ? 16 : s.wavBits === 24 ? 24 : 32 });
  return qualityIndex(null);
};

export function Export() {
  return <Show when={U.exportOpen}><DialogBoundary name={t('a.ex.title')} close={() => void cancelExportOrClose()}><ExportDialog /></DialogBoundary></Show>;
}

function ExportDialog() {
  const saved: Saved = (() => { try { return (JSON.parse(localStorage.getItem(FKEY) ?? '{}') ?? {}) as Saved; } catch { return {}; } })();
  const loopOk = () => hasLoop(S.project.loop);
  // FL's export modes: the pattern PAT mode plays, or the song (or its loop). The pattern is the
  // default in PAT mode and while the Playlist is empty, where the song would be silence.
  const pat = () => { const id = previewPattern(); return S.project.patterns.find(p => p.id === id) ?? modePattern() ?? null; };
  const [kind, setKind] = createSignal<'pattern' | 'song' | 'loop'>(pat() && (patMode() || !S.project.clips.length) ? 'pattern' : 'song');
  const rangeKind = () => kind() === 'pattern' ? (pat() ? 'pattern' : 'song') : kind() === 'loop' && !loopOk() ? 'song' : kind();
  const useLoop = () => rangeKind() === 'loop';
  const patId = () => rangeKind() === 'pattern' ? pat()!.id : null;
  /** Song chosen while the Playlist is empty: it would render silence, so the export waits for a choice. */
  const songEmpty = () => rangeKind() !== 'pattern' && !S.project.clips.length;
  const [tailMode, setTailMode] = createSignal<TailMode>(savedTail(saved));
  const [rateI, setRateI] = createSignal(Math.max(0, RATES.indexOf((saved.rate ?? 48000) as 48000)));
  const [mixQ, setMixQ] = createSignal(savedQuality(saved, false));
  const [stemsQ, setStemsQ] = createSignal(savedQuality(saved, true));
  const [stems, setStems] = createSignal(!!saved.stems);
  const [master, setMaster] = createSignal(saved.master !== false);
  const [more, setMore] = createSignal(saved.more === true);
  // 16-bit is dithered unless turned off (truncation distortion is audible there); 24-bit keeps its own choice
  const [dither24, setDither24] = createSignal(saved.dither === true);
  const [dither16, setDither16] = createSignal(saved.dither16 !== false);
  const remember = () => {
    try {
      localStorage.setItem(FKEY, JSON.stringify({
        enc: QUALITY_STOPS[mixQ()], stemsEnc: QUALITY_STOPS[stemsQ()], stems: stems(), master: master(),
        dither: dither24(), dither16: dither16(), rate: RATES[rateI()], tailMode: tailMode(), more: more(),
      } satisfies Saved));
    } catch { /* ignore */ }
  };
  const q = () => stems() ? stemsQ() : mixQ();
  const setQ = (i: number) => {
    const v = Math.max(0, Math.min(QUALITY_STOPS.length - 1, i));
    if (v === q()) return;
    (stems() ? setStemsQ : setMixQ)(v); remember();
  };
  const enc = (): ExportEncoding => QUALITY_STOPS[q()];
  const fmt = () => enc().format;
  const mp3 = () => fmt() === 'mp3';
  const wav = () => fmt() === 'wav';
  const flac = () => fmt() === 'flac';
  /** The PCM bit depth; MP3 has none (16, so its unused dither choice reads like the 16-bit one). */
  const pcmBits = (): 16 | 24 | 32 | null => { const e = enc(); return e.format === 'mp3' ? null : e.bits; };
  const bits = () => pcmBits() ?? 16;
  const dither = () => pcmBits() === 16 ? dither16() : pcmBits() === 24 && dither24();
  const setDither = (v: boolean) => { (bits() === 16 ? setDither16 : setDither24)(v); remember(); };
  const canWrap = () => wav() && useLoop();
  const tailChoice = (): TailMode => tailMode() === 'wrap' && !canWrap() ? 'auto' : tailMode();
  const wrapWhy = () => !useLoop() ? t('a.ex.wrapNeedsSel') : t('a.ex.wrapNeedsWav');
  const encText = () => qualityText(enc()) + (dither() ? ' + dither' : '');
  // the MP3 mix's cover image (More ▸ Cover image): remembered per project, previewed as a
  // thumbnail; an image the app cannot read shows why and never rides into the export
  const coverProject = projectId();
  const [cover, setCoverPath] = createSignal(coverFor(coverProject));
  const [thumb, setThumb] = createSignal<string | null>(null);
  const [coverErr, setCoverErr] = createSignal('');
  let thumbSeq = 0;
  const loadThumb = (path: string) => {
    const mine = ++thumbSeq;
    if (!path) return;
    be().coverThumb(path).then(
      url => { if (mine === thumbSeq) setThumb(url); },
      e => { if (mine === thumbSeq) setCoverErr(String(e).replace(/^Error: /, '')); },
    );
  };
  const setCover = (path: string) => { setCoverPath(path); setThumb(null); setCoverErr(''); rememberCover(coverProject, path); loadThumb(path); };
  loadThumb(cover());
  const pickCover = async () => {
    try { const p = await be().pickCoverArt(); if (p) setCover(p); } catch (e) { say(String(e)); }
  };
  const coverName = () => cover().split(/[\\/]/).pop() ?? '';
  const withCover = () => mp3() && !stems();

  const stemNames = () => {
    const id = patId(), p = id != null ? patternProject(S.project, id) : S.project;
    return [...(master() ? ['Master'] : []), ...stemInserts(p).map(m => m.name.trim() || `Insert ${m.id}`)];
  };
  const nFiles = () => stemNames().length;
  const range = () => exportRange(S.project, useLoop(), patId());
  // a pattern bounce plays at one constant tempo (the base BPM, like PAT mode): the song's
  // map would apply to pattern-local beats
  // an automatic tail's length is known only once rendered: the summary shows the length without it, "+ tail"
  const seconds = () => exportSeconds(range().from, range().to, S.project.bpm, 0, patId() != null ? undefined : S.project.tempoPoints);
  const bytes = () => exportBytes(seconds(), RATES[rateI()], enc()) * (stems() ? nFiles() : 1);
  const songName = () => (S.path ? baseName(S.path).replace(/\.(stinstudio|synkopa|wave)$/i, '') : 'Song') + '.' + fmt();

  // ---- progress
  const [busy, setBusy] = createSignal(false);
  const [err, setErr] = createSignal<string | null>(null);
  const [prog, setProg] = createSignal<ExportProgress | null>(null);
  const [startedAt, setStartedAt] = createSignal(0);
  const [now, setNow] = createSignal(0);
  onMount(() => {
    const un = be().on('export-progress', p => {
      if (!busy()) return;
      // the clock starts with the render, not while the save dialog is open
      if (!prog()) { setStartedAt(Date.now()); setNow(Date.now()); }
      setProg(p);
    });
    const tick = setInterval(() => { if (busy() && prog()) setNow(Date.now()); }, 250);
    onCleanup(() => { clearInterval(tick); void un.then(f => f()); });
  });
  const elapsed = () => Math.max(0, now() - startedAt());
  const overall = () => prog() ? exportOverall(prog()!) : 0;
  const remaining = () => exportRemaining(elapsed(), overall());
  // audio seconds rendered per wall-clock second, over the whole export so far
  const speed = () => {
    const p = prog();
    if (!p || elapsed() < 600) return null;
    const audio = (p.done + (p.stage === 'render' ? p.frac : p.stage === 'prepare' ? 0 : 1)) * seconds();
    return audio / (elapsed() / 1000);
  };
  const peakDb = () => {
    const pk = prog()?.peak ?? 0;
    return pk < 1e-5 ? '-∞ dBFS' : (20 * Math.log10(pk)).toFixed(1) + ' dBFS';
  };
  const over = () => (prog()?.peak ?? 0) > 1;
  const posText = () => {
    const p = prog(), r = range();
    if (!p) return '';
    // a wrapped loop never passes `to`: its second pass starts over at `from`
    if (p.stage === 'render' && p.beat >= r.to - 1e-6) return t('a.ex.sTail');
    return t('a.ex.pos', { pos: Math.min(Math.floor(p.beat / 4) + 1, Math.ceil(r.to / 4)), end: Math.ceil(r.to / 4) });
  };
  const stageText = () => {
    const p = prog();
    if (!p) return stems() ? t('a.ex.waitFolder') : t('a.ex.waitPick');
    if (p.stage === 'prepare') return t('a.ex.sPrepare');
    if (p.stage === 'write') return t('a.ex.sWrite', { fmt: mp3() ? 'MP3' : flac() ? 'FLAC' : 'WAV' });
    return stems() ? t('a.ex.pStem', { i: Math.min(p.done + 1, p.total), n: p.total, name: p.name }) : t('a.ex.pMix', { name: p.name || songName() });
  };

  const close = () => { if (!busy()) setU('exportOpen', false); };

  const start = async () => {
    if (busy() || (stems() && nFiles() === 0) || songEmpty()) return;
    setBusy(true); setU('exportBusy', true); setErr(null); setProg(null);
    try {
      const common = { useLoop: useLoop(), pattern: patId(), tail: 0, autoTail: tailChoice() === 'auto', sampleRate: RATES[rateI()] };
      const options: ExportAudioOptions = mp3()
        ? { ...common, format: 'mp3', mp3Kbps: (enc() as { kbps: number }).kbps, coverArt: !stems() && cover() && !coverErr() ? cover() : undefined }
        : flac()
        ? { ...common, format: 'flac', wavBits: bits(), dither: dither() }
        : { ...common, format: 'wav', wavBits: bits(), dither: dither(), wrapTail: tailChoice() === 'wrap' };
      if (stems()) {
        const r = await be().exportStems({ ...options, includeMaster: master() });
        setU('exportBusy', false);
        if (!U.exportOpen) return; // dialog was closed (Escape) while bouncing
        if (r.cancelled) {
          if (prog()) say(t('a.ex.cancelled'));
          setBusy(false); setProg(null);
          return;
        }
        const clipped = r.files.reduce((n, f) => n + f.stats.clippedSamples, 0);
        const clip = clipped > 0 ? ' · ' + t('a.ex.clipped', { n: clipped }) : '';
        const skipped = r.skipped.length ? ' · ' + t('a.ex.stemsSkipped', { n: r.skipped.length, names: r.skipped.join(', ') }) : '';
        say(t('a.ex.doneStems', { n: r.files.length, dir: baseName(r.dir), len: fmtExportLen(r.files[0].stats.seconds), clip, skipped }) + tailText(r) + tookText());
        setU('exportOpen', false);
        return;
      }
      const r = await be().exportAudio(options);
      setU('exportBusy', false);
      if (!U.exportOpen) return; // dialog was closed (Escape) while bouncing
      if (r.cancelled) {
        if (prog()) say(t('a.ex.cancelled'));
        setBusy(false); setProg(null);
        return;
      }
      const peak = r.stats.silent ? t('a.ex.silence') : r.stats.peakDbfs.toFixed(1) + ' dBFS';
      const clip = r.stats.clippedSamples > 0 ? ' · ' + t('a.ex.clipped', { n: r.stats.clippedSamples }) : '';
      say(t('a.ex.done', { name: baseName(r.out), len: fmtExportLen(r.stats.seconds), peak, clip }) + tailText(r) + tookText());
      guideExported(r.out, fmt());
      setU('exportOpen', false);
    } catch (e) {
      setU('exportBusy', false);
      if (!U.exportOpen) return;
      setErr(String(e));
      setBusy(false); setProg(null);
    }
  };
  /** What the automatic tail kept, and a warning when something kept sounding to the limit. */
  const tailText = (r: AutoTailResult & { tail: number }) =>
    !r.autoTail ? '' : r.tailLimited ? ' · ' + t('a.ex.tailLimited', { s: r.tail.toFixed(0) }) : r.tail > 0.05 ? ' · ' + t('a.ex.tailKept', { s: r.tail.toFixed(1) }) : '';
  const tookText = () => prog() ? ' · ' + t('a.ex.took', { t: fmtMs(Date.now() - startedAt()) }) : '';

  const cancel = () => {
    if (busy()) {
      void be().exportCancel().catch(() => {});
      return;
    }
    setU('exportOpen', false);
  };

  const fileState = (i: number) => {
    const p = prog();
    if (!p) return '';
    return i < p.done ? 'ok' : i === p.done && p.stage !== 'done' ? 'cur' : '';
  };

  return (
    <div class="overlay" onPointerDown={() => close()}>
      <div class="dialog exdlg" aria-label={t('a.ex.title')} ref={el => modal(el, { close: () => void cancelExportOrClose() })} onPointerDown={e => e.stopPropagation()}
        onKeyDown={e => {
          if (e.key === 'Enter' && !e.repeat && !busy() && (e.target as HTMLElement).tagName !== 'BUTTON') { e.preventDefault(); void start(); }
        }}>
        <div class="hd"><span>{t('a.ex.title')}</span><button title={t('u.close')} disabled={busy()} onClick={() => setU('exportOpen', false)} aria-label={t('a.ex.cancel')}>×</button></div>
        <Show when={!busy()} fallback={
          <div class="exprog" aria-live="polite">
            <div class="row exhead">
              <span class="exname" title={prog()?.name}>{stageText()}</span>
              <span class="mono">{Math.floor(overall() * 100)} %</span>
            </div>
            <div class={['exwave', { idle: !prog() || prog()!.stage === 'prepare' }]}>
              <svg viewBox="0 0 240 48" preserveAspectRatio="none" aria-hidden="true">
                <path d={wavePath(prog()?.wave ?? [], 240, 48)} />
                <Show when={prog()?.stage === 'render'}><rect class="head" x={Math.min(239.5, (prog()!.frac) * 240)} y="0" width="0.6" height="48" /></Show>
              </svg>
            </div>
            <div class={['prog', { busy: !prog() }]}><div style={prog() ? { width: (overall() * 100).toFixed(1) + '%' } : {}} /></div>
            <div class="exstats mono">
              <span>{posText()}</span>
              <span>
                {prog() ? t('a.ex.elapsed', { t: fmtMs(elapsed()) }) : ''}
                <Show when={remaining() != null}>{' · ' + t('a.ex.left', { t: fmtMs(remaining()!) })}</Show>
                <Show when={speed() != null}>{' · ' + t('a.ex.speed', { x: speed()! >= 10 ? Math.round(speed()!) : speed()!.toFixed(1) })}</Show>
              </span>
            </div>
            <Show when={prog()}>
              <div class="exstats mono">
                <span class={{ exover: over() && !(wav() && bits() === 32) }}>
                  {t('a.ex.peak', { db: peakDb() })}{over() ? ' · ' + (wav() && bits() === 32 ? t('a.ex.peakFloat') : t('a.ex.peakClip')) : ''}
                </span>
                <span>{encText()} · {RATES[rateI()] / 1000} kHz</span>
              </div>
            </Show>
            <Show when={stems()}>
              <div class="exstems">
                <For each={stemNames()}>{(n, i) => <span class={fileState(i())} title={n}>{fileState(i()) === 'ok' ? '✓ ' : ''}{n}</span>}</For>
              </div>
            </Show>
            <div class="dlgfoot">
              <button title={t('u.cancel')} class="smallbtn" data-autofocus onClick={cancel}>{t('a.ex.cancel')}</button>
            </div>
          </div>
        }>
          <div class="exbody">
            <div class="exseg" role="radiogroup" aria-label={t('a.ex.range')}>
              <Show when={pat()}>
                <button role="radio" aria-checked={ck(rangeKind() === 'pattern')} class={{ on: rangeKind() === 'pattern' }} title={t('a.ex.patternTip', { name: pat()!.name })}
                  onClick={() => setKind('pattern')}>{t('a.ex.pattern')}</button>
              </Show>
              <button role="radio" aria-checked={ck(rangeKind() === 'song')} class={{ on: rangeKind() === 'song' }} title={t('a.ex.songTip')}
                onClick={() => setKind('song')}>{t('a.ex.song')}</button>
              <button role="radio" aria-checked={ck(rangeKind() === 'loop')} class={{ on: rangeKind() === 'loop' }} disabled={!loopOk()}
                title={loopOk() ? t('a.ex.selTip') : t('a.ex.selNone')} onClick={() => setKind('loop')}>{t('a.ex.selection')}</button>
            </div>
            <div class="exmap">
              <RangeMap project={S.project} pattern={patId()} loop={useLoop()} tail={tailChoice()} />
              <span class="mono">{fmtExportLen(seconds())}</span>
            </div>

            <div class="expair">
              <div class="exseg tall" role="radiogroup" aria-label={t('a.ex.output')}>
                <button role="radio" aria-checked={ck(!stems())} class={{ on: !stems() }} title={t('a.ex.mixTip')} onClick={e => { if (stems() !== false) settleSelection(e.currentTarget.querySelector('svg')); setStems(false); remember(); }}>
                  <svg viewBox="0 0 30 14" aria-hidden="true"><path d="M2 7h2l1.5-4 2 8 2-6 2 4 2-5 2 7 2-6 2 5 2-3 1.5 2H28" /></svg>{t('a.ex.mix')}
                </button>
                <button role="radio" aria-checked={ck(stems())} class={{ on: stems() }} title={t('a.ex.outputTip')} onClick={e => { if (stems() !== true) settleSelection(e.currentTarget.querySelector('svg')); setStems(true); remember(); }}>
                  <svg viewBox="0 0 30 14" aria-hidden="true"><path d="M4 2.5h22M4 7h22M4 11.5h22" /></svg>{t('a.ex.stems')}
                </button>
              </div>
              <div class="exseg tall" role="radiogroup" aria-label={t('a.ex.tail')}>
                <button role="radio" aria-checked={ck(tailChoice() === 'cut')} class={{ on: tailChoice() === 'cut' }} title={t('a.ex.cutTip')}
                  onClick={e => { if (tailChoice() !== 'cut') settleSelection(e.currentTarget.querySelector('svg')); setTailMode('cut'); remember(); }}>
                  <svg viewBox="0 0 30 14" aria-hidden="true"><path d="M3 7l2-4 2 8 2-6 2 5 2-6 2 7 2-4M19 1v12" /></svg>{t('a.ex.cut')}
                </button>
                <button role="radio" aria-checked={ck(tailChoice() === 'auto')} class={{ on: tailChoice() === 'auto' }} title={t('a.ex.tailTip')}
                  onClick={e => { if (tailChoice() !== 'auto') settleSelection(e.currentTarget.querySelector('svg')); setTailMode('auto'); remember(); }}>
                  <svg viewBox="0 0 30 14" aria-hidden="true"><path d="M2 7l2-4 2 8 2-6 2 5 2-5 2 4 2-3 2 2 2-1.5 2 1 2-.5 2 .3H28" /></svg>{t('a.ex.auto')}
                </button>
                <button role="radio" aria-checked={ck(tailChoice() === 'wrap')} class={{ on: tailChoice() === 'wrap' }} disabled={!canWrap()}
                  title={canWrap() ? t('a.ex.wrapTip') : wrapWhy()} onClick={e => { if (tailChoice() !== 'wrap') settleSelection(e.currentTarget.querySelector('svg')); setTailMode('wrap'); remember(); }}>
                  <svg viewBox="0 0 30 14" aria-hidden="true"><path d="M2 5l2-3.5 2 7 2-5 2 3.5 2-2.5 2 1.8 2-1 2 .6h3a3.3 3.3 0 0 1 0 6.6H5.5M8 9.4 5.5 12 8 14.6" /></svg>{t('a.ex.wrap')}
                </button>
              </div>
            </div>
            <Show when={stems()}>
              <label class="exchk" title={t('a.ex.masterTip')}>
                <input type="checkbox" checked={master()} onChange={e => { setMaster(e.currentTarget.checked); remember(); }} />{t('a.ex.includeMaster')}
              </label>
            </Show>

            <Quality index={q} pick={setQ} size={fmtBytes(bytes())} />

            <button title={t('u.more')} class={['exmore', { open: more() }]} aria-expanded={ck(more())} onClick={() => { setMore(!more()); remember(); }}><i />{t('a.ex.more')}</button>
            <Show when={more()}>
              <div class="exmorebox">
                <div class="exseg" role="radiogroup" aria-label={t('a.ex.rate')} title={t('a.ex.rateTip')}>
                  <For each={RATES}>{(r, i) => (
                    <button role="radio" aria-checked={ck(rateI() === i())} class={{ on: rateI() === i() }} onClick={() => { setRateI(i()); remember(); }}>{r === 48000 ? '48 kHz' : '44.1 kHz'}</button>
                  )}</For>
                </div>
                <Show when={pcmBits() === 16 || pcmBits() === 24}>
                  <label class="exchk" title={t('a.ex.ditherTip')}>
                    <input type="checkbox" checked={dither()} onChange={e => setDither(e.currentTarget.checked)} />{t('a.ex.dither')}
                  </label>
                </Show>
                <Show when={withCover()}>
                  <div class={['excov', { bad: !!coverErr() }]}>
                    <button class="excov-pick" data-ex-cover title={coverErr() ? t('a.ex.coverBad', { err: coverErr() }) : cover() || t('a.ex.coverTip')}
                      onClick={() => void pickCover()}>
                      <Show when={thumb()} fallback={<svg class="excov-ph" viewBox="0 0 20 20" aria-hidden="true"><rect x="2.5" y="3.5" width="15" height="13" rx="2" /><circle cx="13" cy="7.6" r="1.6" /><path d="M3 14.5l4.5-4.8 3.4 3.4 2-2 4.1 3.9" /></svg>}>{u => <img src={u()} alt="" />}</Show>
                      <span>{cover() ? coverName() : t('a.ex.cover')}</span>
                    </button>
                    <Show when={cover()}>
                      <button class="excov-x" aria-label={t('a.ex.coverClear')} title={t('a.ex.coverClear')} onClick={() => setCover('')}>×</button>
                    </Show>
                  </div>
                </Show>
              </div>
            </Show>

            <Show when={songEmpty()}>
              <div class="note err row exnote">
                <span>{pat() ? t('a.ex.songEmpty') : t('a.ex.songEmptyNoPat')}</span>
                <Show when={pat()}><button title={t('u.exportPattern')} class="smallbtn" onClick={() => setKind('pattern')}>{t('a.ex.usePattern', { name: pat()!.name })}</button></Show>
              </div>
            </Show>
            <Show when={!songEmpty() && stems() && nFiles() === 0}><div class="note err">{t('a.ex.stemsNone')}</div></Show>
            <Show when={err()}><div class="note err"><DemoMessage text={err()} /></div></Show>
          </div>
          <div class="dlgfoot exfoot">
            <span class="exfile mono" title={stems() ? stemNames().join(', ') : songName()}>{stems() ? t('a.ex.sumFiles', { n: nFiles() }) : songName()}</span>
            <button title={t('u.cancel')} class="smallbtn" onClick={cancel}>{t('a.ex.cancel')}</button>
            <button title={t('u.exportGo')} class="smallbtn primary" data-autofocus disabled={(stems() && nFiles() === 0) || songEmpty()} onClick={() => void start()}>{stems() ? t('a.ex.goStems') : t('a.ex.go')}</button>
          </div>
        </Show>
      </div>
    </div>
  );
}

/** The quality slider: stops from MP3 128 kbps to WAV 32-bit float, dragged, clicked or stepped
 *  with the arrow keys. Its fill turns from green to red as the file grows. */
function Quality(p: { index: () => number; pick: (i: number) => void; size: string }) {
  const n = QUALITY_STOPS.length;
  /** Stop `i` as a % of the track, inset so the thumb never hangs over an end. */
  const pos = (i: number) => 5 + i * 90 / (n - 1);
  const groups = [['MP3', 0, 2, 2], ['FLAC', 3, 4, 4], ['WAV', 5, 7, 6]] as const;
  let track!: HTMLDivElement;
  let thumb!: HTMLDivElement;
  const pick = (index: number) => {
    const next = Math.max(0, Math.min(n - 1, index));
    if (next === p.index()) return;
    p.pick(next);
    settleSelection(thumb);
  };
  const at = (x: number) => {
    const r = track.getBoundingClientRect();
    if (r.width > 0) pick(Math.round(((x - r.left) / r.width * 100 - 5) / (90 / (n - 1))));
  };
  const enc = () => QUALITY_STOPS[p.index()];
  return (
    <div class="exq">
      <div class="exqtop"><b>{qualityText(enc())}</b><span class="mono">≈ {p.size}</span></div>
      <div class="exqtrack" ref={track} tabindex="0" role="slider" aria-label={t('a.ex.quality')} title={t('a.ex.qualityTip')}
        aria-valuemin={0} aria-valuemax={n - 1} aria-valuenow={p.index()} aria-valuetext={qualityText(enc())}
        style={{ '--q': String(p.index() / (n - 1)) }}
        onPointerDown={e => { if (e.button !== 0) return; track.setPointerCapture(e.pointerId); at(e.clientX); }}
        onPointerMove={e => { if (track.hasPointerCapture(e.pointerId)) at(e.clientX); }}
        onKeyDown={e => {
          const d = e.key === 'ArrowLeft' || e.key === 'ArrowDown' ? -1 : e.key === 'ArrowRight' || e.key === 'ArrowUp' ? 1 : 0;
          if (d) { e.preventDefault(); e.stopPropagation(); pick(p.index() + d); }
          else if (e.key === 'Home') { e.preventDefault(); pick(0); }
          else if (e.key === 'End') { e.preventDefault(); pick(n - 1); }
        }}>
        <div class="fill" style={{ width: `calc(${pos(p.index())}% + 13px)` }} />
        <For each={QUALITY_STOPS}>{(_, i) => <i style={{ left: pos(i()) + '%' }} />}</For>
        <div class="thumb" ref={thumb} style={{ left: pos(p.index()) + '%' }} />
      </div>
      <div class="exqgroups">
        <For each={groups}>{([g, a, b, i]) => (
          <button title={t('u.genre')} tabindex="-1" class={{ on: enc().format === g.toLowerCase() }} style={{ left: (pos(a) + pos(b)) / 2 + '%' }} onClick={() => pick(i)}>{g}</button>
        )}</For>
      </div>
    </div>
  );
}

