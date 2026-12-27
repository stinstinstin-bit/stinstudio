// Keystone's own controls on its channel (kstudio.rs; the rows are `KeystoneCatalog.params`): every
// row in groups under "All controls", the Teach overlay (the key and each bar's chord and numeral,
// engine `keystone_teach`) and the Audition piano (keys played through Keystone into the channel's
// instrument). A row edit is one `putKeystone` step.
import { T } from '../ui/theme';
import { For, Show } from 'solid-js';
import { be } from '../api/backend';
import type { Channel, KeystoneCatalog, KeystoneState, ParamDef } from '../api/types';
import { stateValue } from '../lib/chop';
import { t, tName } from '../lib/i18n';
import { paramTip } from '../lib/paramHelp';
import { keystoneOf } from '../lib/keystone';
import { pFmt, pNorm, pVal } from '../lib/presets';
import { createSignal, onCleanup, watch } from '../lib/reactive';
import { commit } from '../state/edit';
import { S } from '../state/store';
import { say } from '../state/ui';
import { Knob, Segmented } from '../ui/Knob';


/** Rows grouped by the word their id starts with (`arp_rate`, `arp_gate` → arp); single rows go with the first group. */
export function keystoneGroups(defs: ParamDef[]): { group: string; rows: ParamDef[] }[] {
  const head = (d: ParamDef) => d.id.split('_')[0];
  const count = new Map<string, number>();
  for (const d of defs) count.set(head(d), (count.get(head(d)) ?? 0) + 1);
  const out: { group: string; rows: ParamDef[] }[] = [];
  for (const d of defs) {
    const g = (count.get(head(d)) ?? 0) > 1 ? head(d) : '';
    let x = out.find(o => o.group === g);
    if (!x) out.push(x = { group: g, rows: [] });
    x.rows.push(d);
  }
  return out;
}

export function KeystoneControls(props: { c: Channel; cat: KeystoneCatalog }) {
  const v = (): KeystoneState => keystoneOf(S.project, props.c.id) ?? { params: {} };
  const val = (id: string) => { const d = props.cat.params.find(x => x.id === id); return d ? stateValue(v(), d) : 0; };
  const set = (id: string, x: number, label: string) =>
    commit([{ op: 'putKeystone', chanId: props.c.id, keystone: { ...v(), params: { ...v().params, [id]: x } } }], label);
  const [all, setAll] = createSignal(false);
  const [open, setOpen] = createSignal<Record<string, boolean>>({});
  return (
    <>
      <Show when={val('teach') >= 0.5}><Teach c={props.c} /></Show>
      <Show when={val('audition') >= 0.5}><Audition c={props.c} /></Show>
      <div class="suite-chips">
        <button class={['smallbtn', { on: val('teach') >= 0.5 }]} title={t('c.keystone.teachTip')} onClick={() => set('teach', val('teach') >= 0.5 ? 0 : 1, t('c.keystone.teach'))}>{t('c.keystone.teach')}</button>
        <button class={['smallbtn', { on: val('audition') >= 0.5 }]} title={t('c.keystone.auditionTip')} onClick={() => set('audition', val('audition') >= 0.5 ? 0 : 1, t('c.keystone.audition'))}>{t('c.keystone.audition')}</button>
        <button class={['smallbtn advbtn', { on: all() }]} title={t('c.suite.allTip')} onClick={() => setAll(a => !a)}>
          {all() ? t('c.suite.lessControls') : t('c.suite.allControls')}
        </button>
      </div>
      <Show when={all()}>
        <div class="suite-all">
          <For each={keystoneGroups(props.cat.params)}>
            {g => (
              <div class="fxsec adv">
                <button title={t('u.group')} class={['fxsec-h suite-group', { on: !!open()[g.group] }]} aria-expanded={open()[g.group] ? 'true' : 'false'}
                  onClick={() => setOpen(m => ({ ...m, [g.group]: !m[g.group] }))}>{g.group || t('c.suite.main')} · {g.rows.length}</button>
                <Show when={open()[g.group]}>
                  <div class="fxsec-b"><For each={g.rows}>{d => <Row c={props.c} d={d} value={() => stateValue(v(), d)} set={set} />}</For></div>
                </Show>
              </div>
            )}
          </For>
        </div>
      </Show>
    </>
  );
}

function Row(props: { c: Channel; d: ParamDef; value: () => number; set: (id: string, x: number, label: string) => void }) {
  const label = () => tName(props.d.label);
  const [drag, setDrag] = createSignal<number | null>(null);
  const shown = () => drag() ?? props.value();
  return (
    <Show when={props.d.options} fallback={
      <Knob title={paramTip('keystoneInst', props.d.id, label(), t('d.ui.knob.tip'))} key={`keystone${props.c.id}${props.d.id}`} label={label()} size="sm" color={T.curve}
        t={() => pNorm(props.d, shown())} text={() => pFmt(props.d, shown())}
        onStart={() => setDrag(props.value())}
        onChange={n => { const x = pVal(props.d, n); setDrag(x); say(`${label()} ${pFmt(props.d, x)}`); }}
        onEnd={() => { const x = drag(); setDrag(null); if (x != null && x !== props.value()) props.set(props.d.id, x, label()); }}
        onReset={() => props.set(props.d.id, props.d.def, label())}
        onWheel={n => props.set(props.d.id, pVal(props.d, n), label())} />}>
      {opts => (
        <Show when={opts().length <= 4} fallback={
          <label class="ctlrow vertex-dd"><span class="lab">{label()}</span>
            <select class="sel" title={paramTip('keystoneInst', props.d.id, label())} value={String(props.value())} onChange={e => props.set(props.d.id, +e.currentTarget.value, label())}>
              <For each={opts()}>{(o, i) => <option value={String(i())}>{tName(o)}</option>}</For>
            </select>
          </label>}>
          <Segmented small title={paramTip('keystoneInst', props.d.id, label())} label={label()} options={opts().map(o => tName(o))} value={props.value} color={T.curve} pick={i => props.set(props.d.id, i, label())} />
        </Show>
      )}
    </Show>
  );
}

/** The Teach overlay: the key, then each of the first four bars' chord and its numeral in the key. */
function Teach(props: { c: Channel }) {
  const [info, setInfo] = createSignal<{ key: string; bars: { name: string; numeral?: string | null }[] } | null>(null);
  let alive = true;
  onCleanup(() => { alive = false; });
  watch(() => [keystoneOf(S.project, props.c.id), S.project.key, S.project.bpm] as const, () => {
    be().keystoneTeach(props.c.id, 4).then(x => { if (alive) setInfo(x); }, () => { if (alive) setInfo(null); });
  });
  return (
    <div class="keystone-teach" role="note">
      <Show when={info()} fallback={<span class="mut">{t('c.keystone.teachNone')}</span>}>
        {i => (
          <>
            <span class="lab">{t('c.keystone.teachKey', { key: i().key })}</span>
            <div class="suite-chips">
              <For each={i().bars}>
                {(b, n) => <span class="chip" title={t('c.keystone.teachBar', { n: n() + 1 })}>{b.name}{b.numeral ? ` · ${b.numeral}` : ''}</span>}
              </For>
            </div>
          </>
        )}
      </Show>
    </div>
  );
}

const WHITE = [0, 2, 4, 5, 7, 9, 11];

/** The Audition piano: two octaves from C3; a key plays through Keystone into the channel's instrument while held. */
function Audition(props: { c: Channel }) {
  const keys = Array.from({ length: 25 }, (_, i) => 48 + i);
  const down = new Set<number>();
  const play = (k: number, on: boolean) => {
    if (on === down.has(k)) return;
    if (on) down.add(k); else down.delete(k);
    void be().typingNote({ ch: props.c.id, key: k, vel: 0.8, on });
  };
  onCleanup(() => { for (const k of [...down]) play(k, false); });
  return (
    <div class="keystone-piano" role="group" aria-label={t('c.keystone.audition')} onPointerLeave={() => { for (const k of [...down]) play(k, false); }}>
      <For each={keys}>
        {k => (
          <button title={t('u.padKey')} class={['kp-key', { black: !WHITE.includes(k % 12) }]} aria-label={String(k)}
            onPointerDown={e => { e.preventDefault(); play(k, true); }} onPointerUp={() => play(k, false)} onPointerLeave={() => play(k, false)} />
        )}
      </For>
    </div>
  );
}
