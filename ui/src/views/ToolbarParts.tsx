// Parts of the toolbar's second row: the song position slider (FL's, under the transport), the
// position readout, and the status line, which shows the Browser's preview (FL shows the clicked
// sample there) and otherwise what the last action did and what the tool does.
import { For, Show } from 'solid-js';
import { createSignal, onCleanup, onMount } from '../lib/reactive';
import { t } from '../lib/i18n';
import { clamp, fmtClock, fmtPos, fmtTime } from '../lib/format';
import { exportSeconds, songEnd } from '../lib/export';
import { prefs, setPref } from '../state/prefs';
import { arrVersion, rawOf, S } from '../state/store';
import { setU, U } from '../state/ui';
import { curBeat, tele } from '../state/telemetry';
import { curPat, patMode, patStartOf, previewPattern, setPatStart } from '../state/pattern';
import * as A from '../state/actions';
import * as MK from '../state/markers';
import { addFrameTask, fitCanvas } from '../ui/frameLoop';
import { track } from '../ui/drag';
import { shownPreview } from '../state/previewWave';
import { barAt, barBeatsAt, beatAtBar, compiledSig, isBarStart } from '../lib/signatures';
import { barLenMap, barOf } from '../lib/pattern';
import { createMemo } from 'solid-js';

const BEATS_PER_BAR = 4;
/** The track's inset from the slider's ends (styles.css `.songpos .sptrack`): the handle stays whole at both ends. */
const INSET = 6;
/** The signature map the readouts count bars by: the song's meters, or the current pattern's own bar grid in PAT. */
const sigs = createMemo(() => compiledSig(S.project.sigPoints));
const readoutMap = (pat: number | null) => (pat != null ? barLenMap(barOf(S.project.patterns.find(x => x.id === pat) ?? { bar: 4 })) : sigs());
/** One bar of what the slider follows (the signature at its position; the pattern's own bar in PAT). */
const barStepAt = (at: number, pat: number | null) => (pat != null ? barOf(S.project.patterns.find(x => x.id === pat) ?? { bar: 4 }) : barBeatsAt(sigs(), at));

/** What the slider and the readout follow: the song (SONG) or the current pattern (PAT, FL's Piano roll position). */
function position(): { at: number; pat: number | null } {
  if (patMode()) {
    const pt = curPat();
    if (!pt) return { at: 0, pat: null };
    const playing = U.patPlaying && previewPattern() === pt.id && tele.frame.patBeat >= 0;
    // a pattern recording's count-in reads like the song's: COUNT n, before the pattern starts
    if (playing && tele.frame.patCount > 0) return { at: -tele.frame.patCount, pat: pt.id };
    return { at: playing ? tele.frame.patBeat : patStartOf(pt.id), pat: pt.id };
  }
  return { at: curBeat(), pat: null };
}

/** Moves the start (and the playhead, when it plays) to `beat` of what the slider follows. */
function seekTo(beat: number, pat: number | null) {
  if (pat != null) setPatStart(pat, beat);
  else A.seekSong(beat);
}

/**
 * FL's song position slider: where the playhead is in the song (SONG) or in the current pattern
 * (PAT); a press or drag moves it there, snapped to the beat (Shift: to the 16th). While playing
 * the handle follows the pointer and the jump happens on release, so the song is not restarted at
 * every pixel; stopped, the start marker follows the drag. ← → move a bar (Shift: a beat), Home / End.
 */
export function SongPos() {
  let el!: HTMLDivElement, fill!: HTMLDivElement, head!: HTMLDivElement;
  const [drag, setDrag] = createSignal<number | null>(null);
  const songLen = createMemo(() => { arrVersion(); return songEnd(rawOf(S.project)); });
  const len = createMemo(() => patMode()
    ? Math.max(curPat()?.len ?? BEATS_PER_BAR, 1)
    : Math.max(songLen(), S.project.loop?.b ?? 0, BEATS_PER_BAR));
  let shown = -1;
  onMount(() => onCleanup(addFrameTask(() => {
    const s = position(), d = drag();
    const f = Math.round(clamp((d ?? s.at) / len(), 0, 1) * 2000) / 2000;
    if (f === shown) return;
    shown = f;
    // the handle rides the track, which is inset by INSET on both sides
    head.style.left = `calc(${INSET}px + (100% - ${2 * INSET}px) * ${f})`;
    fill.style.width = f * 100 + '%';
    el.setAttribute('aria-valuenow', String(Math.round((d ?? s.at) * 100) / 100));
  })));
  const beatAt = (clientX: number, fine: boolean) => {
    const r = el.getBoundingClientRect(), length = len(), q = fine ? 0.25 : 1;
    const f = clamp((clientX - r.left - INSET) / Math.max(1, r.width - 2 * INSET), 0, 1);
    return clamp(Math.round((f * length) / q) * q, 0, Math.max(0, length - (position().pat != null ? q : 0)));
  };
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault(); el.focus({ preventScroll: true });
    const pat = position().pat, live = !(U.playing || U.patPlaying);
    const go = (ev: PointerEvent) => {
      const b = beatAt(ev.clientX, ev.shiftKey);
      setDrag(b);
      setU('readout', t('a.tb.posAt', { pos: fmtPos(b, readoutMap(position().pat)) }));
      if (live) seekTo(b, pat);
    };
    go(e);
    track(go, () => { const b = drag(); setDrag(null); if (b != null && !live) seekTo(b, pat); }, 'ew-resize');
  };
  const key = (e: KeyboardEvent) => {
    const s = position(), length = len(), step = e.shiftKey ? 1 : barStepAt(s.at, s.pat);
    let b: number | null = null;
    if (e.key === 'Home') b = 0;
    else if (e.key === 'End') b = s.pat != null ? length - 1 : length;
    else if (e.shiftKey || s.pat != null) {
      // a fixed grid: the beat step, or the pattern's own (constant) bar grid in PAT
      if (e.key === 'ArrowRight') b = Math.floor(s.at / step + 1e-6) * step + step;
      else if (e.key === 'ArrowLeft') b = Math.ceil(s.at / step - 1e-6) * step - step;
    } else {
      // the song's bars: bar lines of the map, however unevenly the meters lay them
      const map = sigs(), bar = barAt(map, s.at);
      if (e.key === 'ArrowRight') b = beatAtBar(map, bar + 1);
      else if (e.key === 'ArrowLeft') b = beatAtBar(map, Math.max(0, isBarStart(map, s.at) ? bar - 1 : bar));
    }
    if (b == null) return;
    e.preventDefault(); e.stopPropagation();
    seekTo(clamp(b, 0, length), s.pat);
  };
  const loop = () => (patMode() ? null : S.project.loop);
  return (
    <div ref={el} class="songpos" role="slider" tabindex={0} aria-label={patMode() ? t('a.tb.posPat') : t('a.tb.posSong')} aria-valuemin={0} aria-valuemax={len()}
      title={patMode() ? t('a.tb.posPatTip') : t('a.tb.posSongTip')} onPointerDown={down} onKeyDown={key}>
      <div class="sptrack">
        <Show when={loop()}>{l => <div class="sploop" style={{ left: (l().a / len()) * 100 + '%', width: (Math.max(0, l().b - l().a) / len()) * 100 + '%' }} />}</Show>
        <div ref={fill} class={['spfill', { pat: patMode() }]} />
        <Show when={!patMode()}>
          <For each={MK.markers()}>{m => <div class="spmark" style={{ left: clamp(m.at / len(), 0, 1) * 100 + '%' }} title={m.name} />}</For>
        </Show>
      </div>
      <div ref={head} class="sphead" />
    </div>
  );
}

/**
 * The position as bar:beat:step, of the song or (PAT) of the current pattern, like the slider;
 * a click switches it to minutes:seconds:centiseconds and back (FL's time display). Song time
 * follows the tempo map; a pattern plays at the project's base tempo.
 */
export function PosReadout() {
  let el!: HTMLSpanElement;
  let last = '';
  // the song's tempo map as plain sorted points, rebuilt only when the project's tempo changes
  // (a new object then): the frame task below skips all work while neither it nor the position moved
  const tempo = createMemo(() => ({ bpm: S.project.bpm, pts: (S.project.tempoPoints ?? []).map(p => ({ beat: p.beat, bpm: p.bpm, ramp: p.ramp })).sort((a, b) => a.beat - b.beat) }));
  let lastAt = NaN, lastPat: number | null = null, lastTempo: unknown = null;
  const seconds = (at: number, pat: number | null) => { const m = tempo(); return exportSeconds(0, at, m.bpm, 0, pat != null ? undefined : m.pts); };
  onMount(() => onCleanup(addFrameTask(() => {
    const w = position(), time = prefs().clockTime;
    if (time) {
      if (w.at === lastAt && w.pat === lastPat && tempo() === lastTempo) return;
      lastAt = w.at; lastPat = w.pat; lastTempo = tempo();
    } else lastAt = NaN; // back to seconds later: write them again
    const s = !time ? fmtClock(w.at, readoutMap(w.pat))
      : w.at < 0 ? fmtClock(w.at)
      : fmtTime(seconds(w.at, w.pat));
    if (s !== last) { last = s; el.textContent = s; }
  })));
  return <span ref={el} class="clock" role="button" tabindex={0} title={t(prefs().clockTime ? 'a.tb.clockTimeTip' : 'a.tb.clockTip')}
    onClick={() => setPref('clockTime', !prefs().clockTime)}
    onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); setPref('clockTime', !prefs().clockTime); } }}>1:1:1</span>;
}

const fmtSecs = (s: number) => (s < 10 ? s.toFixed(2) : s < 60 ? s.toFixed(1) : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`);

/**
 * The Browser's preview in the status line: the sample's name, its waveform (the part already
 * heard bright) and where it is. Drawn per frame only while a preview plays; nothing to click.
 */
export function PreviewLine() {
  let cv!: HTMLCanvasElement, time!: HTMLSpanElement;
  let drawn = '';
  onMount(() => onCleanup(addFrameTask(() => {
    const w = shownPreview();
    if (!w || !cv?.isConnected || !time) return;
    const W = cv.clientWidth, H = cv.clientHeight;
    if (!W || !H) return;
    const pos = Math.max(0, tele.frame.previewPos), f = w.secs > 0 ? clamp(pos / w.secs, 0, 1) : 0;
    const k = `${w.key}|${W}|${H}|${Math.round(f * W)}`;
    const tx = fmtSecs(pos) + ' / ' + fmtSecs(w.secs) + ' s';
    if (time.textContent !== tx) time.textContent = tx;
    if (k === drawn) return;
    drawn = k;
    fitCanvas(cv, W, H);
    const g = cv.getContext('2d')!, dpr = window.devicePixelRatio || 1;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    const n = w.peaks.length / 2, css = getComputedStyle(cv);
    const on = css.getPropertyValue('--pv-on').trim(), off = css.getPropertyValue('--pv-off').trim();
    const mid = H / 2, played = f * W;
    // one bar every 2 px: the loudest of the pairs under it
    for (let x = 0; x < W; x += 2) {
      const a = Math.floor((x / W) * n), b = Math.max(a + 1, Math.floor(((x + 2) / W) * n));
      let mx = 0;
      for (let i = a; i < b && i < n; i++) mx = Math.max(mx, -w.peaks[i * 2], w.peaks[i * 2 + 1]);
      const h = Math.max(0.5, Math.min(1, mx) * (mid - 0.5));
      g.fillStyle = x < played ? on : off;
      g.fillRect(x, mid - h, 1, h * 2);
    }
  })));
  return (
    <Show when={shownPreview()}>{w => (
      <span class="pvline" title={w().name}>
        <span class="pvname">{w().name}</span>
        <canvas ref={cv} class="pvwave" aria-hidden="true" />
        <span ref={time} class="pvtime" />
      </span>
    )}</Show>
  );
}
