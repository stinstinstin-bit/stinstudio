// Compass: a strip docked over the Playlist. The song is a trail seen from the side: the energy
// line is the ridge (darker under breaks, brighter under drops), sections are flags on it, the
// blueprint's target is a dotted ridge behind, a reference song another. The side holds the mode
// tabs and their cards. Nothing here edits the song until a button that names the edit is pressed.
import { createMemo, For, Match, Show, Switch } from 'solid-js';
import { t } from '../lib/i18n';
import {
  analyzeSong, COMPASS_MODES, compassAnalysis, compassBusy, compassContrast, compassMode, compassOpen, compassTemplate, compassTemplates,
  energyY, KIND_TONE, layOutTemplate, pickContrast, pickTemplate, setCompassMode, toggleCompass, type CompassMode, type CompassSection,
} from '../state/compass';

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
        <input type="range" min="0" max="1" step="0.05" value={compassContrast()} onChange={e => pickContrast(Number(e.currentTarget.value))} />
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

/** The modes built so far, in the design's order. */
const BUILT: ReadonlySet<CompassMode> = new Set<CompassMode>(['blueprint', 'energy']);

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
                <button role="tab" aria-selected={compassMode() === m ? 'true' : 'false'} class={{ on: compassMode() === m }} onClick={() => setCompassMode(m)}>
                  {t(`c.compass.m.${m}` as const)}
                </button>
              )}</For>
            </div>
            <button class="cmp-btn" disabled={compassBusy()} onClick={() => void analyzeSong()} title={t('c.compass.analyzeTip')}>
              {compassBusy() ? t('c.compass.analyzing') : t('c.compass.analyze')}
            </button>
            <button class="cmp-x" aria-label={t('c.compass.close')} title={t('c.compass.close')} onClick={() => toggleCompass(false)}>×</button>
          </div>
          <Switch fallback={<Blueprint />}>
            <Match when={compassMode() === 'energy'}><Energy /></Match>
          </Switch>
        </div>
      </section>
    </Show>
  );
}
