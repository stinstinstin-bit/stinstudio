// The Browser's Grooves tab: the project's groove pool. Each groove with a picture of its first
// bar, what the current pattern takes from its groove, and how much of every groove plays.
import { For, Show } from 'solid-js';
import type { Groove, Op, Pattern } from '../api/types';
import { GROOVE_STEPS } from '../lib/feel';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { commit, Gesture } from '../state/edit';
import { amountOp, amountPct, baseName, grooveRowMenu, grooveUse, patGroove, pool, setGroove, sourceItems, useOp } from '../state/grooves';
import { curPat } from '../state/pattern';
import { openMenu, say } from '../state/ui';
import { NumField, parseNum } from '../ui/Knob';

/** A bar of the groove: a stroke per grid step, moved by its timing and as high as its velocity. */
function Shape(props: { groove: Groove }) {
  const step = () => GROOVE_STEPS[props.groove.base];
  const n = () => Math.round(16 / step());
  const bars = () => Array.from({ length: n() }, (_, i) => {
    const p = props.groove.points[i % props.groove.points.length], h = clamp((p.vel ?? 1) / 2, 0.04, 1) * 22;
    return { x: ((i + 0.5 + (p.shift ?? 0)) / n()) * 160, at: ((i + 0.5) / n()) * 160, h };
  });
  return (
    <svg class="gvshape" viewBox="0 0 160 24" preserveAspectRatio="none" aria-hidden="true">
      <For each={bars()}>{b => <><rect class="grid" x={b.at - 0.25} y="0" width=".5" height="24" /><rect class="hit" x={b.x - 1} y={24 - b.h} width="2" height={b.h} /></>}</For>
    </svg>
  );
}

/** A percent field over an op: a drag is one undo step. */
function Percent(props: { label: TranslationKey; tip: string; value: () => number; min: number; max: number; op: (pct: number) => Op; undo: TranslationKey; disabled?: () => boolean }) {
  let g: Gesture | null = null;
  const apply = (v: number, mode: 'begin' | 'move' | 'end' | 'set' | 'wheel') => {
    const pct = Math.round(clamp(v, props.min, props.max)), op = props.op(pct);
    if (mode === 'begin') { g = new Gesture(t(props.undo)); g.update([op]); }
    else if (mode === 'move') g?.update([op]);
    else if (mode === 'end') { g?.end(); g = null; }
    else commit([op], t(props.undo));
    say(t(props.label) + ' ' + pct + '%');
  };
  return <NumField label={t(props.label)} width={64} value={props.value} text={v => Math.round(v) + '%'} parse={parseNum} title={props.tip} disabled={props.disabled}
    drag={(v, d) => clamp(Math.round(v + d * 0.5), props.min, props.max)} apply={apply} />;
}

export function GroovesTab() {
  const pt = () => curPat() as Pattern | undefined;
  const use = () => { const p = pt(); return p ? grooveUse(p) : null; };
  const field = (k: 'timing' | 'velocity' | 'random', min = 0) => (
    <Percent label={`b.gv.${k}`} tip={t(use() ? `b.gv.${k}Tip` : 'b.gv.noneYet')} value={() => Math.round((use()?.[k] ?? 0) * 100)} min={min} max={100}
      undo="b.gv.undoUse" disabled={() => !use()} op={pct => useOp(pt()!, { [k]: pct / 100 })} />
  );
  return (
    <div class="scroll" data-grooves>
      <div class="bhead">
        <span>{t('b.gv.count', { n: pool().length })}</span>
        <button class="linkbtn add" title={t('b.gv.addTip')} aria-haspopup="menu"
          onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openMenu(r.left, r.bottom + 4, sourceItems(pt())); }}>{t('b.gv.add')}</button>
      </div>
      <div class="gvfields">
        <Percent label="b.gv.amount" tip={t('b.gv.amountTip')} value={amountPct} min={0} max={130} undo="b.gv.undoAmount" op={amountOp} />
      </div>
      <Show when={pt()}>{p => <>
        <div class="bhead top"><span class="ell">{p().name}: {patGroove(p())?.name ?? t('b.gv.none')}</span>
          <Show when={use()}><button title={t('u.takeGroove')} class="linkbtn" onClick={() => setGroove(p(), null)}>{t('b.gv.takeOff')}</button></Show>
        </div>
        <div class="gvfields">{field('timing')}{field('velocity', -100)}{field('random')}</div>
      </>}</Show>
      <div class="plist">
        <Show when={!pool().length}><div class="bempty">{t('b.gv.empty')}</div></Show>
        <For each={pool()} keyed={g => g.id}>{g => (
          <div class={['pitem gvitem', { on: use()?.groove === g().id }]} style={{ '--c': 'var(--amber)' }} role="button" tabindex={0} title={t('b.gv.rowTip')}
            aria-pressed={use()?.groove === g().id ? 'true' : 'false'}
            onClick={() => { const p = pt(); if (p && use()?.groove !== g().id) setGroove(p, g()); }}
            onKeyDown={e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); const p = pt(); if (p) setGroove(p, g()); } }}
            onContextMenu={e => { e.preventDefault(); grooveRowMenu(g(), pt(), e.clientX, e.clientY); }}>
            <div class="prow"><span class="nm">{g().name}</span><span class="meta">{baseName(g().base)}</span></div>
            <Shape groove={g()} />
          </div>
        )}</For>
      </div>
    </div>
  );
}
