// Compass: a strip docked over the Playlist. The song is a trail seen from the side: the energy
// line is the ridge (darker under breaks, brighter under drops), sections are flags on it, the
// blueprint's target is a dotted ridge behind, a reference song another. The side holds the mode
// tabs and their cards. Nothing here edits the song until a button that names the edit is pressed.
import { createMemo, createSignal, For, Match, Show, Switch } from 'solid-js';
import { t } from '../lib/i18n';
import {
  analyzeSong, askCompass, checkDj, COMPASS_MODES, compassAnalysis, compassAnswer, compassBusy, compassChains, compassComparison, compassContrast,
  compassDj, compassEdges, compassLessons, compassLevel, compassMode, compassOpen, compassRefPath, compassTemplate, compassTemplates, compassTempoKey,
  compassTips, copyReferenceLayout, energyY, KIND_TONE, layOutTemplate, loadEdges, loadLessons, loadReference, loadTips, pickContrast, pickTemplate,
  placeMove, recreateReference, setCompassMode, setCompassTempoKey, toggleCompass, type CoachLevel, type CompassMode, type CompassSection,
} from '../state/compass';
import { LessonShelfButton } from './ProductionLessons';
import { onMount } from '../lib/reactive';
import { guideStart, openGuide } from '../state/guide';
import type { StarterId } from '../state/starter';

const H = 64;
const BAR_W = 8;

/** The ridge: an SVG path through one point per bar. */
function ridge(values: readonly (number | null)[]): string {
  let d = '';
  values.forEach((v, i) => {
    if (v == null || !isFinite(v)) return;
    const x = i * BAR_W + BAR_W / 2, y = H - 4 - energyY(v) * (H - 12);
    d += (d === '' || values[i - 1] == null ? 'M' : 'L') + x.toFixed(1) + ' ' + y.toFixed(1);
  });
  return d;
}

function Trail() {
  const a = compassAnalysis;
  const bars = () => a()?.energy.length ?? 0;
  const secs = createMemo<CompassSection[]>(() => {
    const r = a();
    if (!r) return [];
    return r.markedSections.length ? r.markedSections : r.sections;
  });
  const fill = () => {
    const e = a()?.energy ?? [];
    if (!e.length) return '';
    return ridge(e) + `L${(e.length - 0.5) * BAR_W} ${H}L${BAR_W / 2} ${H}Z`;
  };
  return (
    <div class="cmp-trail" role="img" aria-label={t('c.compass.trailLabel')}>
      <Show when={bars() > 0} fallback={<div class="cmp-empty">{t('c.compass.noAnalysis')}</div>}>
        <svg viewBox={`0 0 ${bars() * BAR_W} ${H}`} preserveAspectRatio="none" width="100%" height={H}>
          <For each={secs()}>{s => (
            <rect x={s.startBar * BAR_W} y={0} width={s.bars * BAR_W} height={H} fill={KIND_TONE[s.kind]} opacity={s.kind === 'drop' ? 0.16 : 0.07} />
          )}</For>
          <path d={fill()} class="cmp-ridge-fill" />
          <path d={ridge(a()?.energy ?? [])} class="cmp-ridge" vector-effect="non-scaling-stroke" />
          <Show when={a()?.target}>{tg => <path d={ridge(tg())} class="cmp-target" vector-effect="non-scaling-stroke" />}</Show>
          <Show when={compassComparison()}>{c => <path d={ridge(c().energy.slice(0, bars()))} class="cmp-ref" vector-effect="non-scaling-stroke" />}</Show>
        </svg>
        <div class="cmp-flags">
          <For each={secs()}>{s => (
            <span class="cmp-flag" style={{ left: (s.startBar / bars()) * 100 + '%', '--tone': KIND_TONE[s.kind] }} title={t('c.compass.flagTip', { name: s.name, bar: s.startBar + 1, bars: s.bars })}>
              {s.name}
            </span>
          )}</For>
        </div>
      </Show>
    </div>
  );
}

function Blueprint() {
  const tp = () => compassTemplates().find(x => x.id === compassTemplate());
  return (
    <div class="cmp-pane">
      <label class="cmp-row">
        <span class="cmp-lbl">{t('c.compass.template')}</span>
        <select class="cmp-select" value={compassTemplate()} onChange={e => pickTemplate(e.currentTarget.value)} title={t('c.compass.templateTip')}>
          <For each={compassTemplates()}>{x => <option value={x.id}>{x.name}</option>}</For>
        </select>
      </label>
      <Show when={tp()}>{x => (
        <>
          <div class="cmp-note">{x().note} <span class="mono">{x().bpm[0]}–{x().bpm[1]} BPM</span></div>
          <ol class="cmp-parts">
            <For each={x().parts}>{p => (
              <li style={{ '--tone': KIND_TONE[p.kind] }}>
                <span>{p.name}</span>
                <span class="mono">{p.bars}{p.beatOnly ? ` · ${t('c.compass.beatOnly', { n: p.beatOnly })}` : ''}</span>
              </li>
            )}</For>
          </ol>
          <button class="cmp-btn primary" onClick={() => void layOutTemplate()} title={t('c.compass.layTip')}>{t('c.compass.lay')}</button>
        </>
      )}</Show>
    </div>
  );
}

function Energy() {
  const a = compassAnalysis;
  return (
    <div class="cmp-pane">
      <label class="cmp-row" title={t('c.compass.contrastTip')}>
        <span class="cmp-lbl">{t('c.compass.contrast')}</span>
        <input type="range" min="0" max="1" step="0.05" value={String(compassContrast())} onChange={e => pickContrast(Number(e.currentTarget.value))} />
      </label>
      <Show when={a()} fallback={<div class="cmp-note">{t('c.compass.noAnalysis')}</div>}>{r => (
        <>
          <div class="cmp-facts">
            <span>{t('c.compass.songEnergy', { n: r().songEnergy })}</span>
            <Show when={r().keyName}><span>{r().keyName} · <span class="mono">{r().camelot}</span></span></Show>
            <span class="mono">{r().loudness.integrated.toFixed(1)} LUFS</span>
          </div>
          <Show when={r().notes.length} fallback={<div class="cmp-note">{t('c.compass.notesNone')}</div>}>
            <ul class="cmp-cards">
              <For each={r().notes}>{n => <li class="cmp-card"><span class="mono">{n.bar + 1}</span> {n.text}</li>}</For>
            </ul>
          </Show>
        </>
      )}</Show>
    </div>
  );
}

const mark = (ok: boolean) => <span class={ok ? 'ok' : 'bad'} aria-hidden="true">{ok ? '✓' : '✕'}</span>;

function Dj() {
  const d = compassDj;
  return (
    <div class="cmp-pane">
      <button title={t('u.check')} class="cmp-btn" disabled={compassBusy()} onClick={() => void checkDj()}>{t('c.compass.check')}</button>
      <Show when={d()}>{r => (
        <>
          <div class="cmp-facts">
            <span>{r().ready ? t('c.compass.dj.ready') : t('c.compass.dj.notReady')}</span>
            <Show when={r().keyCode}><span class="mono">{r().keyCode}</span></Show>
            <span>{t('c.compass.songEnergy', { n: r().energy })}</span>
          </div>
          <ul class="cmp-cards">
            <For each={r().checks}>{c => <li class="cmp-check">{mark(c.ok)}<span>{c.text}</span></li>}</For>
          </ul>
        </>
      )}</Show>
    </div>
  );
}

function Transitions() {
  return (
    <div class="cmp-pane">
      <button title={t('u.check')} class="cmp-btn" disabled={compassBusy()} onClick={() => void loadEdges()}>{t('c.compass.check')}</button>
      <Show when={compassEdges().length} fallback={<div class="cmp-note">{t('c.compass.tr.none')}</div>}>
        <ul class="cmp-cards">
          <For each={compassEdges()}>{e => (
            <li class="cmp-card">
              <div class="cmp-facts"><span class="mono">{e.edge.bar + 1}</span><span>{e.edge.toName}</span></div>
              <For each={e.moves}>{m => (
                <div class="cmp-row" title={m.text}>
                  <span style={{ flex: 1 }}>{m.name}</span>
                  <Show when={m.buildPreset} fallback={<span class="cmp-lbl">{t('c.compass.tr.byHand')}</span>}>
                    <button class="cmp-btn" title={t('c.compass.tr.tip')} onClick={() => void placeMove(e, m)}>{t('c.compass.tr.place')}</button>
                  </Show>
                </div>
              )}</For>
            </li>
          )}</For>
        </ul>
      </Show>
    </div>
  );
}

function Reference() {
  const c = compassComparison;
  return (
    <div class="cmp-pane">
      <div class="cmp-row">
        <button title={t('u.refLoad')} class="cmp-btn" disabled={compassBusy()} onClick={() => void loadReference()}>{t('c.compass.ref.load')}</button>
        <Show when={compassRefPath()}>{p => <span class="cmp-lbl" style={{ overflow: 'hidden', 'text-overflow': 'ellipsis' }} title={p()}>{p().split(/[\\/]/).pop()}</span>}</Show>
      </div>
      <Show when={c()} fallback={<div class="cmp-note">{t('c.compass.ref.none')}</div>}>{r => (
        <>
          <div class="cmp-facts">
            <span class="mono">{r().bpm.toFixed(1)} BPM</span>
            <Show when={r().keyName}><span>{r().keyName}</span></Show>
            <span class="mono">{r().loudnessDb > 0 ? '+' : ''}{r().loudnessDb.toFixed(1)} LU</span>
          </div>
          <ul class="cmp-cards"><For each={r().notes}>{n => <li class="cmp-card">{n}</li>}</For></ul>
          <div class="cmp-lbl">{t('c.compass.ref.tonal')}</div>
          <div class="cmp-tonal" role="img" aria-label={t('c.compass.ref.tonal')}>
            <For each={r().tonal}>{b => (
              <div class="cmp-band" title={`${b.band} ${b.db > 0 ? '+' : ''}${b.db.toFixed(1)} dB`}>
                <div class="cmp-band-bar" style={b.db > 0 ? { height: Math.min(50, Math.abs(b.db) * 4) + '%', bottom: '50%' } : { height: Math.min(50, Math.abs(b.db) * 4) + '%', top: '50%' }} />
              </div>
            )}</For>
          </div>
          <button class="cmp-btn" title={t('c.compass.ref.copyTip')} onClick={() => void copyReferenceLayout()}>{t('c.compass.ref.copy')}</button>
        </>
      )}</Show>
    </div>
  );
}

function Recreate() {
  return (
    <div class="cmp-pane">
      <Show when={compassRefPath()} fallback={<>
        <div class="cmp-note">{t('c.compass.ref.none')}</div>
        <button title={t('u.refLoad')} class="cmp-btn" onClick={() => void loadReference()}>{t('c.compass.ref.load')}</button>
      </>}>
        <label class="cmp-row"><input title={t('u.optTempoKey')} type="checkbox" checked={compassTempoKey()} onChange={e => setCompassTempoKey(e.currentTarget.checked)} />{t('c.compass.rc.tempo')}</label>
        <button class="cmp-btn primary" title={t('c.compass.rc.tip')} onClick={() => void recreateReference()}>{t('c.compass.rc.lay')}</button>
      </Show>
      <Show when={compassChains().length}>
        <div class="cmp-lbl">{t('c.compass.rc.chains')}</div>
        <ul class="cmp-cards">
          <For each={compassChains()}>{ch => (
            <li class="cmp-card"><b>{ch.part}</b> <span class="mono">{ch.chain.join(' → ')}</span><div class="cmp-note">{ch.why}</div></li>
          )}</For>
        </ul>
      </Show>
    </div>
  );
}

const LEVELS: readonly CoachLevel[] = ['quiet', 'normal', 'teach'];

function Coach() {
  return (
    <div class="cmp-pane">
      <div class="cmp-row">
        <div class="cmp-tabs" role="radiogroup" aria-label={t('c.compass.m.coach')}>
          <For each={LEVELS}>{lv => (
            <button title={t('u.level')} role="radio" aria-checked={compassLevel() === lv ? 'true' : 'false'} class={{ on: compassLevel() === lv }} onClick={() => void loadTips(lv)}>
              {t(`c.compass.coach.${lv}` as const)}
            </button>
          )}</For>
        </div>
        <button title={t('u.check')} class="cmp-btn" disabled={compassBusy()} onClick={() => void loadTips()}>{t('c.compass.check')}</button>
      </div>
      <Show when={compassTips().length} fallback={<div class="cmp-note">{t('c.compass.coach.none')}</div>}>
        <ul class="cmp-cards">
          <For each={compassTips()}>{tip => (
            <li class="cmp-card">
              <Show when={tip.bar != null}><span class="mono">{(tip.bar ?? 0) + 1}</span></Show>{tip.text}
              <Show when={compassLevel() === 'teach'}><div class="cmp-note">{tip.why}</div></Show>
            </li>
          )}</For>
        </ul>
      </Show>
    </div>
  );
}

function Learn() {
  onMount(() => { if (!compassLessons().length) void loadLessons(); });
  return (
    <div class="cmp-pane">
      <LessonShelfButton class="cmp-btn primary" />
      <ul class="cmp-cards">
        <For each={compassLessons()}>{l => (
          <li class="cmp-card">
            <div class="cmp-row"><b style={{ flex: 1 }}>{l.name}</b>
              <Show when={l.guide}>{g => <button title={t('u.guideStart')} class="cmp-btn" onClick={() => { openGuide(); void guideStart(g() as StarterId); }}>{t('c.compass.learn.start')}</button>}</Show>
            </div>
            <Show when={!l.guide}><ol class="cmp-steps"><For each={l.steps}>{st => <li>{st}</li>}</For></ol></Show>
          </li>
        )}</For>
      </ul>
    </div>
  );
}

function Ask() {
  const [q, setQ] = createSignal('');
  const send = () => { if (q().trim()) void askCompass(q().trim()); };
  return (
    <div class="cmp-pane">
      <div class="cmp-row">
        <input title={t('u.askText')} class="cmp-select" value={q()} placeholder={t('c.compass.ask.placeholder')} aria-label={t('c.compass.ask.placeholder')}
          onInput={e => setQ(e.currentTarget.value)} onKeyDown={e => { if (e.key === 'Enter') send(); }} />
        <button title={t('u.askText')} class="cmp-btn" onClick={send}>{t('c.compass.ask.send')}</button>
      </div>
      <Show when={compassAnswer()}>{a => (
        <div class="cmp-card">
          {a().text}
          <For each={a().aboutSong}>{l => <div class="cmp-note">{l}</div>}</For>
          <Show when={a().mode}>{m => <button title={t('u.modePick')} class="cmp-btn" onClick={() => setCompassMode(m())}>{t(`c.compass.m.${m()}` as const)}</button>}</Show>
        </div>
      )}</Show>
    </div>
  );
}

/** The modes built so far, in the design's order. */
const BUILT: ReadonlySet<CompassMode> = new Set<CompassMode>(COMPASS_MODES);

export function CompassPanel() {
  const modes = () => COMPASS_MODES.filter(m => BUILT.has(m));
  return (
    <Show when={compassOpen()}>
      <section class="compass" aria-label={t('c.compass.title')}>
        <div class="cmp-main">
          <Trail />
        </div>
        <div class="cmp-side">
          <div class="cmp-head">
            <div class="cmp-tabs" role="tablist" aria-label={t('c.compass.modes')}>
              <For each={modes()}>{m => (
                <button title={t('u.modePick')} role="tab" aria-selected={compassMode() === m ? 'true' : 'false'} class={{ on: compassMode() === m }} onClick={() => setCompassMode(m)}>
                  {t(`c.compass.m.${m}` as const)}
                </button>
              )}</For>
            </div>
            <button class="cmp-btn" disabled={compassBusy()} onClick={() => void analyzeSong()} title={t('c.compass.analyzeTip')}>
              {compassBusy() ? t('c.compass.analyzing') : t('c.compass.analyze')}
            </button>
            <button class="cmp-x" aria-label={t('c.compass.close')} title={t('c.compass.close') + '\n' + t('u.close')} onClick={() => toggleCompass(false)}>×</button>
          </div>
          <Switch fallback={<Blueprint />}>
            <Match when={compassMode() === 'energy'}><Energy /></Match>
            <Match when={compassMode() === 'dj'}><Dj /></Match>
            <Match when={compassMode() === 'transitions'}><Transitions /></Match>
            <Match when={compassMode() === 'reference'}><Reference /></Match>
            <Match when={compassMode() === 'recreate'}><Recreate /></Match>
            <Match when={compassMode() === 'coach'}><Coach /></Match>
            <Match when={compassMode() === 'learn'}><Learn /></Match>
            <Match when={compassMode() === 'ask'}><Ask /></Match>
          </Switch>
        </div>
      </section>
    </Show>
  );
}
