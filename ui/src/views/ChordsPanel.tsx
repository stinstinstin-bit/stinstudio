import { editionCursorStyle } from '../ui/editionCursor';
import { DemoMessage } from '../ui/DownloadSynkopa';
// The tempo and key dialog's Chords section (an audio clip). What a musician usually wants is the progression the
// song cycles, so that leads: the loops the engine found (verse, chorus…) as cards with their chords in time, how
// often and where they play, one picked; "Send to piano roll" writes the picked loop as a pattern of its own length
// whose clip repeats it under the song. For anything else (a bridge, a turnaround) the strip below shows every
// chord on the clip's bars: drag to pick bars (Alt: beats), drag a picked edge to move it, Shift+click to extend,
// click a chord to pick it, double-click for the whole clip.
// Sections (opt-in, a download): the all-in-one model hears the song's form (intro, verse, chorus…) and its
// downbeats; the strip shows the sections (click one to pick its bars), the loops are found on the downbeats and
// named after the section they play in.
import { createMemo, For, Show, untrack } from 'solid-js';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { be } from '../api/backend';
import { ERR_NO_CHORD_MODEL, ERR_NO_STEM_MODEL, ERR_NO_STRUCTURE_MODEL } from '../api/errors';
import type { ChordAnalysis, ChordAuditionArgs, ChordAuditionMix, ChordAuditionResult, ChordLoop, ChordSegment, Id, Section, SectionLabel, StructureProgressStage } from '../api/types';
import { chordsIn, defaultChordRange, foldRepeats, romanNumeral } from '../lib/chords';
import { fmtBytes, fmtPos } from '../lib/format';
import { t } from '../lib/i18n';
import { barAt, beatAtBar, compiledSig } from '../lib/signatures';
import { tempoClock } from '../lib/tempoLane';
import { tele } from '../state/telemetry';
import {
  cancelStructureDownload, CHORDS, installChordModel, installStructureModels, refreshChordModel, refreshStructureModels, sendChordsToRoll,
  setAuditionMix, setChordDetail, setSections, STRUCT_STAGES,
} from '../state/chords';
import { say } from '../state/ui';
import { channels, selChan } from '../state/pattern';
import { S } from '../state/store';
import { Segmented } from '../ui/Knob';
import { radioKeys } from '../ui/radioKeys';

/** "Bars 5–8" for whole bars, else the positions: "5.3 – 7.1". */
function spanText(a: number, b: number): string {
  const sig = compiledSig(S.project.sigPoints);
  const ba = barAt(sig, a + 1e-6), bb = barAt(sig, b - 1e-6);
  if (Math.abs(beatAtBar(sig, ba) - a) < 1e-6 && Math.abs(beatAtBar(sig, bb + 1) - b) < 1e-6)
    return bb <= ba ? t('d.chords.bar', { a: ba + 1 }) : t('d.chords.bars', { a: ba + 1, b: bb + 1 });
  return t('d.chords.span', { a: fmtPos(a), b: fmtPos(b) });
}

/** Where a loop plays: "Bars 1–16, 25–40". */
function spansText(l: ChordLoop): string {
  const sig = compiledSig(S.project.sigPoints);
  const parts = l.spans.map(([a, b]) => { const x = barAt(sig, a + 1e-6) + 1, y = barAt(sig, b - 1e-6) + 1; return x === y ? `${x}` : `${x}–${y}`; });
  return t(parts.length === 1 && !parts[0].includes('–') ? 'd.chords.bar' : 'd.chords.barsList', { a: parts.join(', ') });
}

/** "(Am F C G) ×6 · Dm E": a chord run with its repeats folded. */
const foldedText = (segs: readonly ChordSegment[]) =>
  foldRepeats(segs.map(s => s.name)).map(g => (g.times > 1 ? `(${g.names.join(' ')}) ×${g.times}` : g.names.join(' '))).join(' · ');

/** A, B, C…: the loops are named like song sections. */
const loopLetter = (i: number) => String.fromCharCode(65 + i);

const SECTION_LABELS: readonly SectionLabel[] = ['intro', 'verse', 'chorus', 'bridge', 'inst', 'solo', 'break', 'outro'];
/** A section's name in the musician's language: "Chorus". */
const sectionName = (l: SectionLabel) => t(`d.chords.sec.label.${l}` as const);
/** A loop's name: the section it plays in ("Verse", "Verse 2", from the engine, said in the musician's language),
 *  else its letter. */
function loopName(l: ChordLoop | undefined, i: number): string {
  const m = l?.name ? /^(\w+)(?: (\d+))?$/.exec(l.name) : null;
  const label = m?.[1].toLowerCase() as SectionLabel | undefined;
  if (!m || !label || !SECTION_LABELS.includes(label)) return l?.name ?? loopLetter(i);
  return m[2] ? `${sectionName(label)} ${m[2]}` : sectionName(label);
}
const minor = (s: ChordSegment) => s.quality === 'min' || s.quality === 'm7' || s.quality === 'dim';

/** Fewest pixels per beat on the strip: a one-bar chord keeps room for its name (the strip scrolls). */
const MIN_PX_PER_BEAT = 8;
/** A press this close to a picked edge moves that edge. */
const EDGE_PX = 6;

type Pick = { loop: number } | { range: [number, number] };

/** `keyRoot`/`minor`: the key picked in the dialog (of the audio as recorded; the chords' Roman numerals follow it
 *  and the clip's own transposition). */
export function ChordsPanel(props: { clipId: Id; keyRoot?: number | null; minor?: boolean }) {
  const clip = () => S.project.clips.find(c => c.id === props.clipId);
  const [res, setRes] = createSignal<ChordAnalysis | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [err, setErr] = createSignal<string | null>(null);
  const [needModel, setNeedModel] = createSignal(false);
  const [pick, setPick] = createSignal<Pick | null>(null);
  // the last range picked on the strip, kept while a loop is picked so "Part of the clip" returns to it
  const [lastRange, setLastRange] = createSignal<[number, number] | null>(null);
  const [busy, setBusy] = createSignal(false);
  // a melodic channel the musician has selected, else a new piano
  const melodic = () => channels().filter(c => c.kind !== 'sample');
  const [channel, setChannel] = createSignal<Id | null>(untrack(() => { const c = selChan(); return c && c.kind !== 'sample' ? c.id : null; }));
  refreshChordModel();

  // what the chords depend on: the clip's place, region, speed and pitch, the tempo and signatures
  const key = createMemo(() => {
    const c = clip();
    return c ? [c.id, c.start, c.len, c.offset, c.stretch ?? 1, c.pitch ?? 0, !!c.resample, !!c.rev, !!c.norm, c.ref, S.project.bpm,
      JSON.stringify(S.project.sigPoints ?? []), CHORDS.detail].join('|') : '';
  });
  // bumped when the model has been installed
  const [installed, setInstalled] = createSignal(0);
  /** Keeps the musician's pick on a new analysis while it still applies (a loop by where it plays and its chords);
   *  else a Playlist time selection over the clip, the longest-playing loop, or the whole clip. */
  const adopt = (r: ChordAnalysis) => {
    const prev = shown();
    const fits = (g: [number, number]) => g[0] >= r.start - 1e-6 && g[1] <= r.end + 1e-6;
    const loop = S.project.loop;
    const last = lastRange();
    if (!last || !fits(last)) setLastRange(defaultChordRange(r, loop));
    const cur = pick();
    if (cur && 'range' in cur && fits(cur.range)) return;
    if (cur && 'loop' in cur) {
      const was = prev?.loops[cur.loop];
      const names = (l: ChordLoop) => l.chords.map(s => s.name).join(' ');
      const k = !was ? cur.loop : Math.max(
        r.loops.findIndex(l => Math.abs(l.start - was.start) < 1e-3 && Math.abs(l.len - was.len) < 1e-3),
        r.loops.findIndex(l => names(l) === names(was)));
      if (k >= 0 && k < r.loops.length) { if (k !== cur.loop) setPick({ loop: k }); return; }
    }
    const sel = !!loop && loop.b > r.start + 1e-6 && loop.a < r.end - 1e-6;
    setPick(!sel && r.loops.length ? { loop: 0 } : { range: defaultChordRange(r, loop) });
  };
  let req = 0;
  effect(() => {
    if (!key()) return;
    installed();
    const id = ++req;
    setLoading(true); setErr(null);
    be().chordsAnalyze(props.clipId, CHORDS.detail)
      .then(r => {
        if (id !== req) return;
        setNeedModel(false);
        if (!untrack(withSections)) adopt(r);
        setRes(r);
      })
      .catch(e => {
        if (id !== req) return;
        const msg = String((e as Error)?.message ?? e);
        if (msg.startsWith(ERR_NO_CHORD_MODEL)) { setNeedModel(true); setRes(null); } else setErr(msg);
      })
      .finally(() => { if (id === req) setLoading(false); });
  });

  // ---- sections: a second, slower analysis over the chords (the stems and the all-in-one model) ----
  refreshStructureModels();
  const [sec, setSec] = createSignal<{ key: string; r: ChordAnalysis } | null>(null);
  const [secRun, setSecRun] = createSignal<{ stage: StructureProgressStage; frac: number } | null>(null);
  const [secErr, setSecErr] = createSignal<string | null>(null);
  // the song is not separated yet and the stem model is missing (known only once the engine says so)
  const [needStems, setNeedStems] = createSignal(false);
  // bumped when the sections' models have been installed, or to try again
  const [secTry, setSecTry] = createSignal(0);
  const needAllin1 = () => CHORDS.sections && CHORDS.structModel != null && !CHORDS.structModel.installed;
  const secReady = () => CHORDS.sections && !!CHORDS.structModel?.installed && !needStems();
  /** The sections analysis of what is on screen, when the musician wants sections and it is done. */
  const withSections = () => { const s = sec(); return CHORDS.sections && s && s.key === key() ? s.r : null; };
  const shown = () => withSections() ?? res();
  let secReq = 0;
  let secJob: Promise<unknown> | null = null;
  const offProgress = be().on('structure-progress', p => {
    if (p.clipId === props.clipId && secRun() && p.stage !== 'complete') setSecRun({ stage: p.stage, frac: p.frac });
  });
  onCleanup(() => {
    void offProgress.then(f => f());
    // the dialog closed: a run still going is stopped (opening it again starts over, or answers from the cache)
    secReq++;
    if (secJob) void be().structureCancel(props.clipId);
  });
  const runSections = async (id: number, k: string) => {
    // one analysis at a time: a run for the clip as it was is stopped first
    if (secJob) { void be().structureCancel(props.clipId); await secJob.catch(() => {}); }
    if (id !== secReq) return;
    setSecErr(null);
    setSecRun({ stage: 'prepare', frac: 0 });
    const job = be().chordsAnalyze(props.clipId, CHORDS.detail, true);
    secJob = job;
    try {
      const r = await job;
      if (id !== secReq) return;
      adopt(r);
      setSec({ key: k, r });
    } catch (e) {
      if (id !== secReq) return;
      const msg = String((e as Error)?.message ?? e);
      if (msg.startsWith(ERR_NO_STEM_MODEL)) setNeedStems(true);
      else if (msg.startsWith(ERR_NO_STRUCTURE_MODEL)) refreshStructureModels();
      else if (msg !== 'cancelled') setSecErr(msg);
    } finally {
      if (secJob === job) secJob = null;
      if (id === secReq) setSecRun(null);
    }
  };
  effect(() => {
    const k = key();
    secTry();
    if (!k || !secReady() || !res()) return;
    if (untrack(sec)?.key === k) return;
    const id = ++secReq;
    void untrack(() => runSections(id, k));
  });
  /** "Sections" switched off, or the run cancelled: the chords stay, the sections go. */
  const stopSections = () => {
    secReq++;
    if (secJob) void be().structureCancel(props.clipId);
    setSecRun(null); setSecErr(null);
    const r = res();
    if (r && withSections()) adopt(r);
    setSections(false);
  };
  const toggleSections = () => {
    if (CHORDS.sections) { stopSections(); return; }
    setNeedStems(false); setSecErr(null);
    setSections(true);
    refreshStructureModels();
  };
  const downloadSections = async () => {
    if (await installStructureModels(needStems())) { setNeedStems(false); setSecTry(n => n + 1); }
  };
  const secSize = () => fmtBytes((needAllin1() ? CHORDS.structModel?.bytes ?? 0 : 0) + (needStems() ? CHORDS.stemModel?.bytes ?? 0 : 0));

  const pickedLoop = () => { const p = pick(), r = shown(); return p && 'loop' in p && r ? r.loops[p.loop] ?? null : null; };
  const range = () => { const p = pick(); return p && 'range' in p ? p.range : null; };
  const setRange = (g: [number, number]) => { setPick({ range: g }); setLastRange(g); };
  const picked = () => { const r = shown(), g = range(); return r && g ? chordsIn(r.segments, g[0], g[1]) : []; };
  const canSend = () => !!pickedLoop() || picked().length > 0;
  const send = async () => {
    const r = shown(), p = pick();
    if (!r || !p || !canSend() || busy()) return;
    setBusy(true);
    const where = 'loop' in p ? { loop: p.loop } : { from: p.range[0], to: p.range[1] };
    // the detail that produced the loops on screen (a Simple/Detailed switch may still be analysing)
    // with sections the loops were found on the song's downbeats: the engine looks them up the same way (cached)
    await sendChordsToRoll({ clipId: r.clipId, ...where, detail: r.detail, channel: channel(), ...(r.structure ? { structure: true } : {}) });
    setBusy(false);
  };
  const size = () => fmtBytes(CHORDS.model?.bytes ?? 0);
  /** The chord's Roman numeral in the picked key, as the clip sounds. */
  const numeral = (s: ChordSegment) => {
    const r = shown();
    return props.keyRoot == null || !r ? '' : romanNumeral(s.root, s.quality, props.keyRoot + r.transpose, !!props.minor);
  };
  const pickedIndex = () => { const p = pick(); return p && 'loop' in p ? p.loop : -1; };

  // ---- hearing a loop: the song's own bars, its chords on the picked instrument, or both, looped ----
  type Audition = {
    token: number; loop: number | null; result?: ChordAuditionResult;
    rendering: boolean; refresh: boolean; clock: ReturnType<typeof tempoClock>;
  };
  const [playing, setPlaying] = createSignal<(ChordAuditionResult & { loop: number }) | null>(null);
  const [requestedLoop, setRequestedLoop] = createSignal<number | null>(null);
  const [phase, setPhase] = createSignal(0);
  const auditionClock = createMemo(() => tempoClock(S.project.tempoPoints, S.project.bpm));
  let raf = 0, active: Audition | null = null;
  const forget = () => {
    active = null;
    cancelAnimationFrame(raf);
    setPlaying(null);
    setRequestedLoop(null);
  };
  const stopPlaying = () => {
    const token = active?.token;
    forget();
    if (token != null) void be().previewStop(token);
  };
  const frame = () => {
    const session = active, p = session?.result;
    if (!session) return;
    if (p) {
      const { chordAuditionId: id, chordAuditionPos: secs } = tele.frame;
      if (id === p.id && secs >= 0) {
        if (session.loop != null) {
          const beat = session.clock.beatAt(session.clock.secondsAt(p.from) + secs);
          setPhase(Math.min(1, Math.max(0, (beat - p.from) / p.beats)));
        }
      } else if (!session.rendering && ((id - p.id) >>> 0) < 0x80000000) {
        // The callback reached this audition (or a newer one), and ours is gone.
        forget();
        return;
      }
    }
    raf = requestAnimationFrame(frame);
  };
  type Location = { [K in 'loop' | 'chord' | 'from' | 'to']?: ChordAuditionArgs[K] };
  const renderAudition = async (session: Audition, r: ChordAnalysis, where: Location, once: boolean) => {
    session.rendering = true;
    try {
      do {
        session.refresh = false;
        const a = await be().chordsAudition({
          clipId: r.clipId, ...where, detail: r.detail, channel: channel(), mix: once ? 'chords' : CHORDS.auditionMix,
          ...(r.structure ? { structure: true } : {}), once, token: session.token, replace: !!session.result,
        });
        if (active !== session) {
          await be().previewStop(session.token);
          return;
        }
        session.result = a;
        if (session.loop != null) setPlaying({ ...a, loop: session.loop });
      } while (session.refresh);
    } catch (e) {
      if (active !== session) return;
      stopPlaying();
      const err = String((e as Error)?.message ?? e);
      if (err !== 'cancelled') say(t('d.chords.play.fail', { err }));
    } finally {
      session.rendering = false;
    }
  };
  const startAudition = (r: ChordAnalysis, where: Location, once: boolean) => {
    stopPlaying();
    const session: Audition = {
      token: Math.floor(Math.random() * Number.MAX_SAFE_INTEGER),
      loop: once ? null : where.loop ?? null,
      clock: auditionClock(), rendering: false, refresh: false,
    };
    active = session;
    setPhase(0);
    setRequestedLoop(session.loop);
    raf = requestAnimationFrame(frame);
    void renderAudition(session, r, where, once);
  };
  /** ▶ on a card: loop `i` (again: stop it). It becomes the picked loop, what Send writes. */
  const playLoop = (i: number) => {
    const r = shown();
    if (!r) return;
    if (active?.loop === i) { stopPlaying(); return; }
    setPick({ loop: i });
    startAudition(r, { loop: i }, false);
  };
  const refreshPlaying = () => {
    const r = shown(), p = active;
    if (!r || p?.loop == null) return;
    if (p.rendering) p.refresh = true;
    else void renderAudition(p, r, { loop: p.loop }, false);
  };
  const pickMix = (m: ChordAuditionMix) => {
    setAuditionMix(m);
    refreshPlaying();
  };
  /** One chord, once, on the instrument (a click on it while no loop plays). */
  const playChord = (where: Location) => {
    const r = shown();
    if (!r || active?.loop != null) return;
    startAudition(r, where, true);
  };
  effect(() => { channel(); untrack(refreshPlaying); });
  effect(() => { key(); shown(); CHORDS.sections; auditionClock(); untrack(stopPlaying); });
  const esc = (e: KeyboardEvent) => { if (e.key === 'Escape' && active) { e.preventDefault(); e.stopImmediatePropagation(); stopPlaying(); } };
  window.addEventListener('keydown', esc, true);
  onCleanup(() => { window.removeEventListener('keydown', esc, true); stopPlaying(); });

  return (
    <div class="chords" data-chords>
      <div class="row" style={{ 'justify-content': 'space-between', gap: '8px' }}>
        <span class="tag9">{t('d.chords.title')}</span>
        <Show when={res()}>
          <div class="row" style={{ gap: '8px' }}>
            <button class={['smallbtn chords-secbtn', { on: CHORDS.sections }]} aria-pressed={CHORDS.sections ? 'true' : 'false'} data-chords-sections
              title={t('d.chords.sec.tip')} onClick={toggleSections}>
              {t('d.chords.sec.button')}
            </button>
            <Segmented small options={[t('d.chords.full'), t('d.chords.simple')]} value={() => (CHORDS.detail === 'simple' ? 1 : 0)}
              pick={i => setChordDetail(i === 1 ? 'simple' : 'full')} title={t('d.chords.detailTip')} />
          </div>
        </Show>
      </div>

      <Show when={res() && CHORDS.sections && (needAllin1() || needStems() || CHORDS.structDownload)}>
        <div class="chords-box" data-chords-sec-consent>
          <span>{needAllin1() && needStems() ? t('d.chords.sec.needBoth', { size: secSize() })
            : needStems() ? t('d.chords.sec.needStems', { size: secSize() }) : t('d.chords.sec.needModel', { size: secSize() })}</span>
          <Show when={needAllin1()}>
            <span class="mono sel-text chords-lic ell" title={CHORDS.structModel?.licenseNote}>{t('d.stems.license')}: {CHORDS.structModel?.licenseUrl?.replace(/^https?:\/\//, '')}</span>
          </Show>
          <Show when={CHORDS.structDownload} fallback={
            <div class="row" style={{ 'justify-content': 'flex-end', gap: '8px' }}>
              <Show when={CHORDS.structError}><span class="chords-err" role="alert">{CHORDS.structError}</span></Show>
              <button title={t('u.cancel')} class="smallbtn" onClick={stopSections}>{t('d.chords.sec.notNow')}</button>
              <button title={t('u.download')} class="smallbtn primary" data-chords-sec-download onClick={() => void downloadSections()}>
                {CHORDS.structError ? t('d.stems.retry') : t('d.chords.download', { size: secSize() })}
              </button>
            </div>
          }>
            {d => (
              <div class="row chords-secrun">
                <span class="chords-secrun-txt">{t(d().model === 'allin1' ? 'd.chords.sec.dlModel' : 'd.chords.sec.dlStems', { pct: Math.round(d().frac * 100) + '%' })}</span>
                <div class="stems-bar" role="progressbar" aria-label={t('d.chords.sec.downloading')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(d().frac * 100)}>
                  <div style={{ width: d().frac * 100 + '%' }} />
                </div>
                <button title={t('u.cancel')} class="smallbtn" onClick={cancelStructureDownload}>{t('d.stems.cancel')}</button>
              </div>
            )}
          </Show>
        </div>
      </Show>
      <Show when={secRun()}>
        {s => (
          <div class="chords-box" data-chords-sec-run>
            <div class="row chords-secrun">
              <div class="spin" />
              <span class="chords-secrun-txt">{t(STRUCT_STAGES[s().stage], { pct: Math.round(s().frac * 100) + '%' })}</span>
              <Show when={s().stage === 'separate'}>
                <div class="stems-bar" role="progressbar" aria-label={t('d.chords.sec.separating')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(s().frac * 100)}>
                  <div style={{ width: s().frac * 100 + '%' }} />
                </div>
              </Show>
              <button title={t('u.cancel')} class="smallbtn" data-chords-sec-cancel onClick={stopSections}>{t('d.stems.cancel')}</button>
            </div>
            <span class="chords-lic">{t('d.chords.sec.slow')}</span>
          </div>
        )}
      </Show>
      <Show when={secErr()}>
        <div class="chords-box" role="alert">
          <div class="row" style={{ gap: '8px' }}>
            <span class="chords-err">{t('d.chords.sec.failed', { err: secErr()! })}</span>
            <button title={t('u.retry')} class="smallbtn" onClick={() => { setSecErr(null); setSecTry(n => n + 1); }}>{t('d.stems.retry')}</button>
          </div>
        </div>
      </Show>

      <Show when={needModel()}>
        <div class="chords-box">
          <span>{t('d.chords.modelNeeded', { size: size() })}</span>
          <span class="mono sel-text chords-lic ell" title={CHORDS.model?.licenseNote}>{t('d.stems.license')}: {CHORDS.model?.licenseUrl?.replace(/^https?:\/\//, '')}</span>
          <Show when={CHORDS.download != null} fallback={
            <div class="row" style={{ 'justify-content': 'flex-end', gap: '8px' }}>
              <Show when={CHORDS.error}><span class="chords-err" role="alert"><DemoMessage text={CHORDS.error} /></span></Show>
              <button title={t('u.download')} class="smallbtn primary" data-chords-download onClick={() => void installChordModel().then(ok => { if (ok) setInstalled(n => n + 1); })}>
                {CHORDS.error ? t('d.stems.retry') : t('d.chords.download', { size: size() })}
              </button>
            </div>
          }>
            <div class="stems-bar" role="progressbar" aria-label={t('d.chords.downloading')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((CHORDS.download ?? 0) * 100)}>
              <div style={{ width: (CHORDS.download ?? 0) * 100 + '%' }} />
            </div>
          </Show>
        </div>
      </Show>

      <Show when={loading() && !res() && !needModel()}>
        <div class="row" style={{ gap: '8px', color: 'var(--fg3)', padding: '6px 0' }}><div class="spin" /><span>{t('d.chords.analyzing')}</span></div>
      </Show>
      <Show when={err()}>
        <div class="note err"><DemoMessage text={err()} /></div>
      </Show>

      <Show when={shown()}>
        {r => (
          <Show when={r().segments.length} fallback={<span class="note">{t('d.chords.none')}</span>}>
            <div class={['chords-loops', { dim: loading() }]} role="radiogroup" aria-label={t('d.chords.loops')} onKeyDown={radioKeys} data-chords-loops>
              <For each={r().loops}>
                {(l, i) => (
                  <>
                    <LoopCard loop={l} letter={loopLetter(i())} name={loopName(l, i())} on={pickedLoop() === l} pick={() => setPick({ loop: i() })} numeral={numeral}
                      playing={playing()?.loop === i()} requested={requestedLoop() === i()} phase={phase} play={() => playLoop(i())}
                      playChord={chord => playChord({ loop: i(), chord })} />
                    <Show when={playing()?.loop === i()}>
                      <div class="chords-hear" data-chords-hear>
                        <span>{t('d.chords.play.hear')}</span>
                        <Segmented small options={[t('d.chords.play.song'), t('d.chords.play.chords'), t('d.chords.play.both')]}
                          value={() => (['song', 'chords', 'both'] as const).indexOf(CHORDS.auditionMix)}
                          pick={k => pickMix((['song', 'chords', 'both'] as const)[k])} title={t('d.chords.play.mixTip')} />
                        <span class="chords-hear-where">{t('d.chords.play.where', { at: spanText(playing()!.from, playing()!.to) })}</span>
                      </div>
                    </Show>
                  </>
                )}
              </For>
              <Show when={!r().loops.length}>
                <span class="note">{t('d.chords.noLoop')}</span>
              </Show>
              <button title={t('u.songPart')} class={['chords-part', { on: !!range() }]} role="radio" aria-checked={range() ? "true" : "false"} data-chords-part
                onClick={() => { setPick({ range: lastRange() ?? [r().start, r().end] }); }}>
                <span class="chords-part-hd">{t('d.chords.part')}</span>
                <span class="chords-part-seq ell" title={range() ? picked().map(s => s.name).join(' ') : ''}>
                  {range() ? spanText(range()![0], range()![1]) + ' — ' + (foldedText(picked()) || t('d.chords.partEmpty')) : t('d.chords.partTip')}
                </span>
              </button>
            </div>

            <div class="chords-strip-hd">
              <span class="tag9">{t('d.chords.allChords')}</span>
              <span class="chords-hint">{t('d.chords.stripHint')}</span>
              <button title={t('u.wholeClip')} class="smallbtn chords-whole" onClick={() => setRange([r().start, r().end])} data-chords-whole>{t('d.chords.wholeClip')}</button>
            </div>
            <ChordStrip res={r()} range={range} setRange={setRange} loop={pickedLoop} picked={pickedIndex} pickLoop={i => setPick({ loop: i })}
              dim={loading() || !!secRun()} playChord={(from, to) => playChord({ from, to })} />

            <div class="row chords-foot">
              <span class="mono chords-range" data-chords-range>
                {pickedLoop()
                  ? t('d.chords.loopFoot', { x: loopName(pickedLoop()!, pickedIndex()), bars: pickedLoop()!.bars, bar: barAt(compiledSig(S.project.sigPoints), pickedLoop()!.start + 1e-6) + 1 })
                  : range() ? (picked().length === 1 ? t('d.chords.count1') : t('d.chords.count', { n: picked().length })) : ''}
              </span>
              <div style={{ flex: 1 }} />
              <select class="sel chords-ch" title={t('d.chords.channelTip')} value={channel() ?? ''} data-chords-channel
                onChange={e => setChannel(e.currentTarget.value === '' ? null : Number(e.currentTarget.value))}>
                <option value="">{t('d.chords.newPiano')}</option>
                <For each={melodic()}>{c => <option value={c.id}>{c.name}</option>}</For>
              </select>
              <button class="smallbtn primary" disabled={!canSend() || busy()} onClick={() => void send()} data-chords-send
                title={pickedLoop() ? t('d.chords.sendLoopTip') : t('d.chords.sendTip')}>
                {pickedLoop() ? t('d.chords.sendLoop') : t('d.chords.send')}
              </button>
            </div>
            <Show when={r().transpose !== 0}>
              <span class="note">{t('d.chords.transposed', { n: (r().transpose > 0 ? '+' : '−') + Math.abs(r().transpose) })}</span>
            </Show>
          </Show>
        )}
      </Show>
    </div>
  );
}

/** One loop: its chords drawn in time over its bars (each with its Roman numeral in the key), its length and how
 *  often it plays. Where it plays is lit on the timeline below. */
function LoopCard(p: {
  loop: ChordLoop; letter: string; name: string; on: boolean; pick: () => void; numeral: (s: ChordSegment) => string;
  playing: boolean; requested: boolean; phase: () => number; play: () => void; playChord: (i: number) => void;
}) {
  const l = () => p.loop;
  const pct = (b: number) => (b / Math.max(1e-6, l().len)) * 100 + '%';
  const unsure = (s: ChordSegment) => s.confidence < 0.6;
  const now = (s: ChordSegment) => p.playing && p.phase() * l().len >= s.start - 1e-6 && p.phase() * l().len < s.end;
  return (
    <div class={['chords-loop-row', { playing: p.playing }]}>
    <button class="chords-play" data-chords-play={p.letter} aria-pressed={p.requested ? 'true' : 'false'} aria-busy={p.requested && !p.playing ? 'true' : 'false'}
      aria-label={t(p.requested ? 'd.chords.play.stopAria' : 'd.chords.play.aria', { x: p.name })}
      title={t(p.requested ? 'd.chords.play.stopTip' : 'd.chords.play.tip')} onClick={() => p.play()}>
      <svg viewBox="0 0 16 16" aria-hidden="true">{p.requested ? <rect x="4" y="4" width="8" height="8" rx="1" /> : <path d="M5 3.5v9l8-4.5z" />}</svg>
    </button>
    <button class={['chords-loop', { on: p.on }]} role="radio" aria-checked={p.on ? 'true' : 'false'} onClick={() => p.pick()} data-chords-loop={p.letter}
      title={spansText(l())}
      aria-label={t('d.chords.loopAria', { x: p.name, chords: l().chords.map(s => s.name).join(' '), bars: l().bars, n: l().repeats })}>
      <span class={['chords-loop-letter', { named: p.name !== p.letter }]} title={p.name}>{p.name}</span>
      <span class="chords-loop-bars">
        <For each={Array.from({ length: l().bars - 1 }, (_, i) => i + 1)}>
          {k => <i class="chords-loop-barline" style={{ left: pct((k * l().len) / l().bars) }} />}
        </For>
        <For each={l().chords}>
          {(s, i) => (
            <span class={['chords-loop-chord', minor(s) ? 'minor' : 'major', { unsure: unsure(s), now: now(s) }]} data-chords-loop-chord
              style={{ left: pct(s.start), width: `calc(${pct(s.end)} - ${pct(s.start)})` }} onClick={() => p.playChord(i())}
              title={(unsure(s) ? t('d.chords.unsure', { name: s.name, n: Math.round(s.confidence * 100) }) : s.name) + ' · ' + t('d.chords.play.chordTip')}>
              <b>{s.name}</b>
              <Show when={p.numeral(s)}><small>{p.numeral(s)}</small></Show>
            </span>
          )}
        </For>
        <Show when={p.playing}><i class="chords-loop-head" style={{ left: p.phase() * 100 + '%' }} /></Show>
      </span>
      <span class="chords-loop-meta">
        <b>×{l().repeats}</b>
        <span>{t(l().bars === 1 ? 'd.chords.loopBars1' : 'd.chords.loopBars', { n: l().bars })}</span>
      </span>
    </button>
    </div>
  );
}

/** Every chord of the clip on its bars. Drag to pick bars (Alt: beats), drag a picked edge to move it, Shift+click
 *  to extend the pick, click a chord to pick it, double-click for the whole clip. A picked loop outlines its
 *  repetitions. */
function ChordStrip(p: {
  res: ChordAnalysis; range: () => [number, number] | null; setRange: (r: [number, number]) => void; loop: () => ChordLoop | null;
  picked: () => number; pickLoop: (i: number) => void; dim: boolean; playChord: (from: number, to: number) => void;
}) {
  let inner!: HTMLDivElement;
  const [width, setWidth] = createSignal(0);
  onMount(() => {
    const ro = new ResizeObserver(() => setWidth(inner.clientWidth));
    ro.observe(inner);
    setWidth(inner.clientWidth);
    onCleanup(() => ro.disconnect());
  });
  const len = () => Math.max(1e-6, p.res.end - p.res.start);
  const pct = (b: number) => ((b - p.res.start) / len()) * 100 + '%';
  const sig = () => compiledSig(S.project.sigPoints);
  // bar numbers: about every 48 px
  const bars = createMemo(() => {
    const pxBar = (width() / len()) * 4 || 1;
    const every = [1, 2, 4, 8, 16, 32, 64].find(n => n * pxBar >= 48) ?? 128;
    const out: { beat: number; n: number }[] = [];
    const s = sig();
    for (let k = barAt(s, p.res.start - 1e-6), g = 0; g < 100_000; k++, g++) {
      const b = beatAtBar(s, k);
      if (b >= p.res.end) break;
      if (b >= p.res.start - 1e-6 && k % every === 0) out.push({ beat: b, n: k + 1 });
    }
    return out;
  });
  const beatAt = (x: number) => {
    const r = inner.getBoundingClientRect();
    const b = p.res.start + ((x - r.left) / Math.max(1, r.width)) * len();
    return Math.min(p.res.end, Math.max(p.res.start, b));
  };
  const clampB = (b: number) => Math.min(p.res.end, Math.max(p.res.start, b));
  /** The nearest bar line (Alt: beat) to `b`. */
  const snap = (b: number, fine: boolean) => {
    if (fine) return clampB(Math.round(b));
    const s = sig(), k = barAt(s, b);
    const a = beatAtBar(s, k), z = beatAtBar(s, k + 1);
    return clampB(b - a < z - b ? a : z);
  };
  /** The bar `b` is in (Alt: its beat). */
  const cell = (b: number, fine: boolean): [number, number] => {
    if (fine) { const a = Math.floor(b); return [clampB(a), clampB(a + 1)]; }
    const s = sig(), k = barAt(s, b);
    return [clampB(beatAtBar(s, k)), clampB(beatAtBar(s, k + 1))];
  };
  const pxPerBeat = () => inner.getBoundingClientRect().width / len();
  const edgeAt = (b: number, g: [number, number] | null) =>
    !g ? -1 : Math.abs(b - g[0]) * pxPerBeat() <= EDGE_PX ? 0 : Math.abs(b - g[1]) * pxPerBeat() <= EDGE_PX ? 1 : -1;
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    const x0 = e.clientX, at = beatAt(x0), g = p.range();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    // a picked edge under the pointer: move it, the other edge stays
    const edge = edgeAt(at, g);
    const fixed = edge === 0 ? g![1] : edge === 1 ? g![0] : null;
    let moved = false;
    const move = (m: PointerEvent) => {
      if (!moved && Math.abs(m.clientX - x0) < 4) return;
      moved = true;
      const b = beatAt(m.clientX);
      if (fixed != null) {
        const s = snap(b, m.altKey);
        if (Math.abs(s - fixed) > 1e-6) p.setRange([Math.min(s, fixed), Math.max(s, fixed)]);
        return;
      }
      // whole bars from the one pressed to the one under the pointer (Alt: beats)
      const c0 = cell(at, m.altKey), c1 = cell(b, m.altKey);
      p.setRange([Math.min(c0[0], c1[0]), Math.max(c0[1], c1[1])]);
    };
    const up = (u: PointerEvent) => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up);
      if (moved || fixed != null) return;
      const s = p.res.segments.find(x => at >= x.start && at < x.end);
      const hit: [number, number] = s ? [s.start, s.end] : cell(at, u.altKey);
      // Shift: grow the pick to take in what was clicked
      if (u.shiftKey && g) p.setRange([Math.min(g[0], hit[0]), Math.max(g[1], hit[1])]);
      else {
        p.setRange(hit);
        // a click on one chord: hear it
        if (s) p.playChord(s.start, s.end);
      }
    };
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up);
  };
  const hover = (e: PointerEvent) => { inner.style.cursor = editionCursorStyle(edgeAt(beatAt(e.clientX), p.range()) >= 0 ? 'ew-resize' : ''); };
  const isPicked = (s: Section) => { const g = p.range(); return !!g && Math.abs(g[0] - s.start) < 1e-6 && Math.abs(g[1] - s.end) < 1e-6; };
  const tip = (s: ChordSegment) => t('d.chords.segTip', { name: s.name, from: fmtPos(s.start), beats: +(s.end - s.start).toFixed(2), n: Math.round(s.confidence * 100) });
  // the picked loop's full repetitions inside its stretches
  const reps = createMemo(() => {
    const l = p.loop();
    if (!l) return [];
    const out: [number, number][] = [];
    for (const [a, b] of l.spans) {
      for (let k = Math.ceil((a - l.start) / l.len - 1e-6); l.start + (k + 1) * l.len <= b + 1e-6; k++) out.push([l.start + k * l.len, l.start + (k + 1) * l.len]);
    }
    return out;
  });

  return (
    <div class={['chords-strip', { dim: p.dim }]}>
      <div class="chords-inner" ref={inner} style={{ 'min-width': len() * MIN_PX_PER_BEAT + 'px' }}
        onPointerDown={down} onPointerMove={hover} onDblClick={() => p.setRange([p.res.start, p.res.end])} data-chords-strip
        title={t('d.chords.stripTip')}>
        <div class="chords-ruler">
          <For each={bars()}>{b => <span style={{ left: pct(b.beat) }}>{b.n}</span>}</For>
        </div>
        {/* the song's sections as the all-in-one model hears them (click one to pick its bars); without them, the
            song's form as the loops make it: where each loop plays, by its letter */}
        <Show when={p.res.structure?.sections.length} fallback={
          <div class="chords-form">
            <For each={p.res.loops}>
              {(l, i) => (
                <For each={l.spans}>
                  {sp => (
                    <button class={['chords-form-band', { on: p.picked() === i() }]} tabindex={-1} data-chords-band={loopLetter(i())}
                      style={{ left: pct(sp[0]), width: `calc(${pct(sp[1])} - ${pct(sp[0])})` }}
                      title={t('d.chords.bandTip', { x: loopName(l, i()) })}
                      onPointerDown={e => { e.stopPropagation(); }} onClick={() => p.pickLoop(i())}>
                      {loopName(l, i())}
                    </button>
                  )}
                </For>
              )}
            </For>
          </div>
        }>
          <div class="chords-form" data-chords-secs>
            <For each={p.res.structure!.sections}>
              {s => (
                <button class={['chords-sec', s.label, { on: isPicked(s) }]} tabindex={-1} data-chords-sec={s.label}
                  style={{ left: pct(s.start), width: `calc(${pct(s.end)} - ${pct(s.start)})` }}
                  title={t('d.chords.sec.bandTip', { name: sectionName(s.label), at: spanText(s.start, s.end), n: Math.round(s.confidence * 100) })}
                  onPointerDown={e => { e.stopPropagation(); }} onClick={() => p.setRange([s.start, s.end])}>
                  <span>{sectionName(s.label)}</span>
                </button>
              )}
            </For>
          </div>
        </Show>
        <div class="chords-lane">
          <For each={p.res.segments}>
            {s => (
              <div class={['chords-seg', minor(s) ? 'minor' : 'major']}
                style={{ left: pct(s.start), width: `calc(${pct(s.end)} - ${pct(s.start)})`, opacity: 0.45 + 0.55 * s.confidence }} title={tip(s)}>
                <span>{s.name}</span>
              </div>
            )}
          </For>
        </div>
        <For each={reps()}>{g => <div class="chords-rep" style={{ left: pct(g[0]), width: `calc(${pct(g[1])} - ${pct(g[0])})` }} />}</For>
        <Show when={p.range()}>
          {g => (
            <>
              <div class="chords-shade" style={{ left: 0, width: pct(g()[0]) }} />
              <div class="chords-shade" style={{ left: pct(g()[1]), right: 0 }} />
              <div class="chords-sel" style={{ left: pct(g()[0]), width: `calc(${pct(g()[1])} - ${pct(g()[0])})` }} />
            </>
          )}
        </Show>
      </div>
    </div>
  );
}
