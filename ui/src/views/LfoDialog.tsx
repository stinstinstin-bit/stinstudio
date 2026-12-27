// The LFO tool dialog (issue #478): the shape, rate and swing of an LFO written as ordinary
// automation points. The preview is drawn from the exact points that will be written, with
// the `valueAt` the playlist draws with — so it cannot disagree with the result.
import { T } from '../ui/theme';
import { createMemo, Show } from 'solid-js';
import { createSignal, effect } from '../lib/reactive';
import type { AutoPoint } from '../api/types';
import { autoValueText, createAutomationOps, targetLabel, valueAt } from '../lib/automation';
import { LFO_RATES, lfoPoints, type LfoParams } from '../lib/lfo';
import { t, type TranslationKey } from '../lib/i18n';
import { commit } from '../state/edit';
import { allocId, rawOf, S } from '../state/store';
import { recordingNow } from '../state/automation';
import { revealInPlaylist, say, setU, shiftTakesOpen, U } from '../state/ui';
import { modal } from '../ui/modal';

const SHAPES = ['sine', 'tri', 'sawUp', 'sawDown', 'square', 'random'] as const;
type Shape = (typeof SHAPES)[number];

/** Shape glyphs, one cycle each (the same curves the preview draws). */
const SHAPE_ICON: Record<Shape, string> = {
  sine: 'M1 8c2.5-7 5-7 10 0s7.5 7 10 0',
  tri: 'M1 13 6 3l5 10 5-10 5 10',
  sawUp: 'M1 13 8 3l1 10 7-10 1 10 4-6',
  sawDown: 'M1 3l7 10 1-10 7 10 1-10 4 6',
  square: 'M1 13V3h7v10h7V3h6',
  random: 'M1 13V5h4v6h4V4h4v8h4V7h4',
};

const SHAPE_KEY: Record<Shape, TranslationKey> = {
  sine: 'a.au.lfo.sine', tri: 'a.au.lfo.tri', sawUp: 'a.au.lfo.sawUp',
  sawDown: 'a.au.lfo.sawDown', square: 'a.au.lfo.square', random: 'a.au.lfo.random',
};

export function LfoDialog() {
  const [shape, setShape] = createSignal<Shape>('sine');
  const [rate, setRate] = createSignal(1);
  const [depth, setDepth] = createSignal(0.7);
  const [center, setCenter] = createSignal(0.5);
  const [phase, setPhase] = createSignal(0);
  const [fade, setFade] = createSignal(0);
  const [seed, setSeed] = createSignal(1);
  const req = () => U.lfo;
  const len = () => {
    const r = req();
    if (r?.mode === 'create') return r.len;
    return clipAuto()?.len ?? 16;
  };
  const clipAuto = () => {
    const r = req();
    if (!r || r.mode !== 'clip') return undefined;
    const c = S.project.clips.find(x => x.id === r.clipId);
    return c && c.kind === 'auto' ? c : undefined;
  };
  const auto = () => {
    const c = clipAuto();
    return c ? (S.project.automations ?? []).find(a => a.id === c.ref) : undefined;
  };
  const target = () => {
    const r = req();
    return r?.mode === 'create' ? r.target : auto()?.target;
  };
  const label = createMemo(() => {
    const r = req();
    const tv = target();
    if (!r || !tv) return '';
    return targetLabel(S.project, S.catalog, tv, r.mode === 'create' ? r.paramLabel : undefined);
  });
  const params = (): LfoParams => ({ shape: shape(), rate: rate(), depth: depth(), center: center(), phase: phase(), fade: fade(), seed: seed() });
  const points = createMemo(() => lfoPoints(len(), params()));
  const rangeText = createMemo(() => {
    const tv = target();
    if (!tv) return '';
    const lo = Math.max(0, center() - depth() / 2), hi = Math.min(1, center() + depth() / 2);
    try {
      return autoValueText(S.project, S.catalog, tv, lo) + ' … ' + autoValueText(S.project, S.catalog, tv, hi);
    } catch { return ''; }
  });

  const draw = (cv: HTMLCanvasElement) => {
    const ctx = cv.getContext('2d');
    if (!ctx) return;
    const l = len();
    const W = cv.width, H = cv.height;
    const top = 10, bot = H - 10;
    const y = (v: number) => bot - v * (bot - top);
    const x = (t: number) => (t / Math.max(1e-9, l)) * W;
    ctx.clearRect(0, 0, W, H);
    const css = getComputedStyle(document.documentElement);
    const line = css.getPropertyValue('--line').trim();
    const faint = css.getPropertyValue('--bg4').trim();
    const fg4 = css.getPropertyValue('--fg4').trim();
    const r = req();
    const col = (r?.mode === 'create' ? r.color : auto()?.color) ?? T.curve;
    ctx.fillStyle = css.getPropertyValue('--viz').trim();
    ctx.fillRect(0, 0, W, H);
    for (let b = 0; b * 4 <= l + 1e-9; b++) {
      const gx = x(b * 4);
      ctx.strokeStyle = b % 4 === 0 ? line : faint;
      ctx.lineWidth = b % 4 === 0 ? 2 : 1;
      ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, H); ctx.stroke();
      if (b % 4 === 0 && b * 4 < l) {
        ctx.fillStyle = fg4; ctx.font = '600 10px system-ui';
        ctx.fillText(String(b / 4 + 1), gx + 4, 14);
      }
    }
    const pts = points();
    if (!pts.length) return;
    // center line + the swing band
    const lo = Math.max(0, center() - depth() / 2), hi = Math.min(1, center() + depth() / 2);
    ctx.fillStyle = col + '14';
    ctx.fillRect(0, y(hi), W, y(lo) - y(hi));
    ctx.strokeStyle = line; ctx.setLineDash([5, 5]); ctx.lineWidth = 1;
    ctx.beginPath(); ctx.moveTo(0, y(center())); ctx.lineTo(W, y(center())); ctx.stroke();
    ctx.setLineDash([]);
    // the envelope: sampled with the playlist's own valueAt, then filled
    ctx.beginPath();
    for (let px = 0; px <= W; px += 2) {
      const v = valueAt(pts, (px / W) * l);
      if (v == null) continue;
      px === 0 ? ctx.moveTo(px, y(v)) : ctx.lineTo(px, y(v));
    }
    ctx.strokeStyle = col; ctx.lineWidth = 2; ctx.stroke();
    ctx.lineTo(x(pts[pts.length - 1].t ? (pts[pts.length - 1].t / Math.max(1e-9, l)) * W : W), bot);
    ctx.lineTo(0, bot); ctx.closePath();
    ctx.fillStyle = col + '1e'; ctx.fill();
    for (const q of pts) {
      ctx.fillStyle = T.ink;
      ctx.fillRect(x(q.t) - 2.5, y(q.v) - 2.5, 5, 5);
      ctx.strokeStyle = col; ctx.lineWidth = 1.5;
      ctx.strokeRect(x(q.t) - 2.5, y(q.v) - 2.5, 5, 5);
    }
  };

  let cvRef: HTMLCanvasElement | undefined;
  effect(() => { points(); req(); if (cvRef) draw(cvRef); });

  const apply = () => {
    const r = req();
    if (!r) return;
    const pts: AutoPoint[] = JSON.parse(JSON.stringify(points())) as AutoPoint[];
    if (!pts.length) { say(t('a.au.lfoTooDense')); return; }
    if (r.mode === 'create') {
      // plain objects only: r itself lives in the UI store, and a proxy does not survive
      // the ops' clone on the way to the engine (same rule the capture path obeys)
      const target = JSON.parse(JSON.stringify(r.target)) as typeof r.target;
      const color = r.color ?? T.curve;
      const name = targetLabel(S.project, S.catalog, target, r.paramLabel);
      const ids = S.project.tracks.map(tr => tr.id);
      const res = createAutomationOps(rawOf(S.project), S.catalog, target, name, color, r.start, r.len, allocId, r.current, recordingNow(), pts);
      commit(res.ops, t('a.au.lfoLabel'));
      if (res.inserted != null) shiftTakesOpen(ids, res.track, res.inserted);
      setU('sel', [res.clipId]);
      revealInPlaylist(res.track, r.start);
      say(t('a.au.lfoCreated', { name, n: res.track + 1 }));
    } else {
      const c = clipAuto();
      const a = auto();
      if (!c || !a) return;
      const shifted = pts.map(q => ({ ...q, t: q.t + c.offset }));
      const next = JSON.parse(JSON.stringify(a)) as typeof a;
      commit([{ op: 'putAutomation', automation: { ...next, points: shifted } }], t('a.au.lfoLabel'));
      say(t('a.au.lfoRegen', { name: a.name }));
    }
    setU('lfo', null);
  };

  return (
    <Show when={req()}>
      <div class="overlay" onClick={e => { if (e.target === e.currentTarget) setU('lfo', null); }}>
        <div class="dialog lfo-dlg" role="dialog" aria-modal="true" ref={el => modal(el, { close: () => setU('lfo', null) })}>
          <div class="hd"><span>{t('a.au.lfoTitle', { name: label() })}</span><button title={t('u.close')} onClick={() => setU('lfo', null)}>×</button></div>
          <canvas ref={el => (cvRef = el)} width="1040" height="190" style={{ width: '100%', height: '95px', display: 'block', 'border-radius': '6px', border: '1px solid var(--line)' }} />
          <div class="lfo-note">{t('a.au.lfoNote', { range: rangeText() })}</div>
          <div class="form" style={{ 'margin-top': '8px' }}>
            <label>{t('a.au.lfoShape')}</label>
            <div class="seg" role="radiogroup">
              {SHAPES.map(s => (
                <button role="radio" aria-checked={shape() === s ? 'true' : 'false'} class={{ on: shape() === s }} title={t(SHAPE_KEY[s])} onClick={() => setShape(s)}>
                  <svg width="22" height="16" viewBox="0 0 22 16"><path d={SHAPE_ICON[s]} fill="none" stroke="currentColor" stroke-width="1.6" /></svg>
                </button>
              ))}
              <Show when={shape() === 'random'}>
                <button class="smallbtn" style={{ 'margin-left': '6px' }} title={t('a.au.lfoRerollTip')} onClick={() => setSeed(Math.floor(Math.random() * 0xffffff))}>{t('a.au.lfoReroll')}</button>
              </Show>
            </div>
            <label>{t('a.au.lfoRate')}</label>
            <select title={t('h.rate')} class="sel" aria-label={t('a.au.lfoRate')} value={String(rate())} onChange={e => setRate(+e.currentTarget.value || 1)}>
              {LFO_RATES.map(r => <option value={String(r.b)}>{r.note}{fmtCycles(len(), r.b)}</option>)}
            </select>
            <label>{t('a.au.lfoRange')}</label>
            <div style={{ display: 'flex', 'align-items': 'center', gap: '8px' }}>
              <span class="lfo-lab">{t('a.au.lfoDepth')}</span>
              <input title={t('h.moddepth')} type="range" min="0" max="1" step="0.01" value={depth()} onInput={e => setDepth(+e.currentTarget.value)} />
              <span class="lfo-val">{Math.round(depth() * 100)}%</span>
              <span class="lfo-lab">{t('a.au.lfoCenter')}</span>
              <input title={t('u.lfoCenter')} type="range" min="0" max="1" step="0.01" value={center()} onInput={e => setCenter(+e.currentTarget.value)} />
              <span class="lfo-val">{Math.round(center() * 100)}%</span>
            </div>
            <label>{t('a.au.lfoStart')}</label>
            <div style={{ display: 'flex', 'align-items': 'center', gap: '8px' }}>
              <span class="lfo-lab">{t('a.au.lfoPhase')}</span>
              <input title={t('h.lfophase')} type="range" min="0" max="1" step="0.01" value={phase()} onInput={e => setPhase(+e.currentTarget.value)} />
              <span class="lfo-val">{Math.round(phase() * 360)}°</span>
              <span class="lfo-lab">{t('a.au.lfoFade')}</span>
              <input title={t('h.lfofade')} type="range" min="0" max="16" step="0.5" value={fade()} onInput={e => setFade(+e.currentTarget.value)} />
              <span class="lfo-val">{fade() > 0 ? fade() + t('a.au.lfoBeatsUnit') : '—'}</span>
            </div>
            <label>{t('a.au.lfoRegion')}</label>
            <div>
              <Show when={req()?.mode === 'create'} fallback={t('a.au.lfoRegionClip')}>
                {t('a.au.lfoRegionCreate', { pos: String(Math.round((req() as { start: number }).start * 100) / 100), bars: String(Math.round(((req() as { len: number }).len / 4) * 10) / 10) })}
              </Show>
            </div>
          </div>
          <div style={{ display: 'flex', 'justify-content': 'flex-end', gap: '8px', 'margin-top': '12px' }}>
            <button title={t('u.cancel')} class="smallbtn" onClick={() => setU('lfo', null)}>{t('a.pl.cancel')}</button>
            <button title={t('u.apply')} class="smallbtn" style={{ background: 'var(--blue)', color: 'var(--on-accent)', 'font-weight': 600 }} onClick={apply}>
              {req()?.mode === 'create' ? t('a.au.lfoApplyCreate') : t('a.au.lfoApplyRegen')}
            </button>
          </div>
        </div>
      </div>
    </Show>
  );
}

const fmtCycles = (len: number, b: number) => (len > 0 ? ' · ×' + (Math.round((len / b) * 10) / 10) : '');
