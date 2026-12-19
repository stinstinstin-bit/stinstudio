// Chop on sampler channels and Pulse on Synth channels: their title-bar offers and their faces
// (SuiteInstPanel), plus Pulse's genre browser, new-kit and new-groove buttons, and its groove
// written as the channel's notes or exported as a .mid file.
import { For, Show } from 'solid-js';
import type { Channel, PulseCatalog, SuiteInstCatalog } from '../api/types';
import { chopCatalog, chopFull, chopOf, withChop, withChopOn, withChopParam, withChopPreset } from '../lib/chop';
import { t, tName } from '../lib/i18n';
import { newSeed, pulseCatalog, pulseOf, pulseOffOp, pulsePresetOp, pulseStyleOp, styleGroups, withPulseParam } from '../lib/pulse';
import { createSignal } from '../lib/reactive';
import * as A from '../state/actions';
import { commit } from '../state/edit';
import { chanOp } from '../state/pattern';
import { allocId, S } from '../state/store';
import { say } from '../state/ui';
import { SuiteInstPanel, type SuiteInst } from './SuiteInstPanel';

const CHOP = '#f2c14e';
const PULSE = '#f08a4b';

// ------------------------------------------------------------------ Chop

const chopInst = (cat: SuiteInstCatalog): SuiteInst => ({
  name: 'Chop', color: CHOP, cat,
  state: chopOf,
  withParam: withChopParam,
  preset: (c, i) => [chanOp(withChopPreset(cat, c, i))],
  off: c => [chanOp(withChop(c, null))],
  offLabel: t('c.suite.restore'), offTip: t('c.chop.restoreTip'),
  note: c => { const v = chopOf(c); return v && chopFull(cat, v) ? t('c.chop.fullNote') : t('c.chop.classicNote'); },
  compact: c => { const v = chopOf(c); return !v || !chopFull(cat, v); },
});

/** "Play in Chop" for a sampler channel without it (Slice mode, its first preset), as a chip. */
export function ChopChip(props: { c: Channel }) {
  return (
    <Show when={chopCatalog(S.catalog)}>
      {cat => (
        <button class="chip cwchop" title={t('c.chop.offerTip')}
          onClick={() => { commit([chanOp(withChopOn(cat(), props.c))], t('c.chop.on')); say(t('c.chop.on')); }}>{t('c.chop.use')}</button>
      )}
    </Show>
  );
}

export function ChopFace(props: { c: Channel }) {
  return <Show when={chopCatalog(S.catalog)}>{cat => <SuiteInstPanel c={props.c} inst={chopInst(cat())} />}</Show>;
}

// ------------------------------------------------------------------ Pulse

/** "Play in Pulse" for a Synth channel without it: the first-open kit (Up the Warehouse). */
export function PulseChip(props: { c: Channel }) {
  return (
    <Show when={pulseCatalog(S.catalog)}>
      <button class="chip cwpulse" title={t('c.pulse.offerTip')}
        onClick={() => { commit([pulsePresetOp(props.c.id, 0)], t('c.pulse.on')); say(t('c.pulse.on')); }}>{t('c.pulse.use')}</button>
    </Show>
  );
}

const pulseInst = (cat: PulseCatalog): SuiteInst => ({
  name: 'Pulse', color: PULSE, cat,
  state: pulseOf,
  withParam: withPulseParam,
  preset: (c, i) => [pulsePresetOp(c.id, i)],
  off: c => [pulseOffOp(c.id)],
  offLabel: t('c.pulse.off'), offTip: t('c.pulse.offTip'),
  note: c => { const v = pulseOf(c); const s = v?.style != null ? cat.styles[v.style] : undefined; return s ? `${s.name} · ${Math.round(s.bpm)} BPM` : t('c.pulse.note'); },
  extra: c => <Genres c={c} cat={cat} />,
});

export function PulseFace(props: { c: Channel }) {
  return <Show when={pulseCatalog(S.catalog)}>{cat => <SuiteInstPanel c={props.c} inst={pulseInst(cat())} />}</Show>;
}

/** The genre browser: a group, then a style (its kit and groove load at once); a new kit or
 *  groove of the style; the groove as the channel's notes, or as a .mid file. */
function Genres(props: { c: Channel; cat: PulseCatalog }) {
  const v = () => pulseOf(props.c);
  const style = () => v()?.style;
  const groups = () => styleGroups(props.cat);
  const [group, setGroup] = createSignal(0);
  const shown = () => groups()[style() != null ? groups().findIndex(g => g.styles.some(s => s.i === style())) : group()] ?? groups()[0];
  const load = (i: number, kitSeed = 0, grooveSeed = 0) => {
    const name = props.cat.styles[i]?.name ?? '';
    commit([pulseStyleOp(props.c.id, i, kitSeed, grooveSeed)], t('c.pulse.style', { name }));
    say(t('c.pulse.style', { name }));
  };
  const asNotes = (exportIt: boolean) => {
    const id = allocId();
    commit([{ op: 'pulseGroove', chanId: props.c.id, patternId: id, var: 0, bars: 2 }], t('c.pulse.toNotes'));
    say(t('c.pulse.toNotesSay'));
    if (exportIt) void A.midiExport(id);
  };
  return (
    <div class="pulse-genres">
      <label class="ctlrow"><span class="lab">{t('c.pulse.group')}</span>
        <select class="sel" value={String(groups().indexOf(shown()))} onChange={e => { setGroup(+e.currentTarget.value); const s = groups()[+e.currentTarget.value]?.styles[0]; if (s) load(s.i); }}>
          <For each={groups()}>{(g, i) => <option value={String(i())}>{tName(g.group)}</option>}</For>
        </select>
      </label>
      <div class="suite-chips">
        <For each={shown()?.styles ?? []}>
          {s => <button class={['chip', { on: s.i === style() }]} title={`${Math.round(s.bpm)} BPM`} onClick={() => load(s.i)}>{s.name}</button>}
        </For>
      </div>
      <Show when={style() != null}>
        <div class="suite-chips">
          <button class="smallbtn" title={t('c.pulse.newKitTip')} onClick={() => load(style()!, newSeed(), v()?.grooveSeed ?? 0)}>{t('c.pulse.newKit')}</button>
          <button class="smallbtn" title={t('c.pulse.newGrooveTip')} onClick={() => load(style()!, v()?.kitSeed ?? 0, newSeed())}>{t('c.pulse.newGroove')}</button>
          <button class="smallbtn" title={t('c.pulse.toNotesTip')} onClick={() => asNotes(false)}>{t('c.pulse.toNotes')}</button>
          <button class="smallbtn" title={t('c.pulse.exportTip')} onClick={() => asNotes(true)}>{t('c.pulse.export')}</button>
        </div>
      </Show>
    </div>
  );
}
