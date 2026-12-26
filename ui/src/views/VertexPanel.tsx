// Vertex, the suite synth, on a Synth or Hybrid channel's page (the engine side is
// dsp/suite/vstudio.rs). The shared suite face's layout: the Engine switch as the mode row,
// "Restore original sound", and on the Full engine the eight big controls (named by the preset),
// the presets with their "Start here" set, and "All controls" in the table's groups. On the
// Classic engine the built-in synth's (or Hybrid's) own editor shows below it in the channel
// window, because that patch is what plays. A channel without Vertex gets one button to put it on.
import { createMemo, For, Show } from 'solid-js';
import { be } from '../api/backend';
import type { AutoTarget, Channel, ParamDef, VertexCatalog, VertexState } from '../api/types';
import { createSignal } from '../lib/reactive';
import { t, tName } from '../lib/i18n';
import { pFmt, pNorm, pVal } from '../lib/presets';
import { presetPicks, presetTags } from '../lib/suite';
import { ENGINE, isFull, layerState, macroNames, restoredChannel, vertexCatalog, vertexGroups, vertexOf, vertexValue, withVertexLayerParam, withVertex, withVertexOn, withVertexParam, withVertexPreset, type VertexLayer } from '../lib/vertex';
import { autoTweak, autoWheel, paramMenu, type Tweak } from '../state/automation';
import { commit, resync } from '../state/edit';
import { chanById, chanOp } from '../state/pattern';
import { S } from '../state/store';
import { openMenu, say } from '../state/ui';
import { DropdownArrow } from '../ui/icons';
import { Knob, Segmented } from '../ui/Knob';

const COLOR = '#a78bfa';

/** "Play in Vertex" for a Synth or Hybrid channel without it (its Full engine, Init preset), as a
 * title-bar chip, so the window keeps the built-in synth's proportions. */
export function VertexChip(props: { c: Channel }) {
  const cat = () => vertexCatalog(S.catalog);
  return (
    <Show when={cat()}>
      {vc => (
        <button class="chip cwvertex" title={t('c.vertex.offerTip')}
          onClick={() => { commit([chanOp(withVertexOn(vc(), props.c))], t('c.vertex.on')); say(t('c.vertex.on')); }}>{t('c.vertex.use')}</button>
      )}
    </Show>
  );
}

/** A Vertex row's automation target: the channel's instrument parameter, by row index. */
const target = (chanId: number, cat: VertexCatalog, id: string): AutoTarget | null => {
  const i = cat.params.findIndex(d => d.id === id);
  return i < 0 ? null : { kind: 'pluginInst', chanId, paramId: i };
};

export function VertexPanel(props: { c: Channel }) {
  const cat = () => vertexCatalog(S.catalog);
  const ch = () => chanById(props.c.id) ?? props.c;
  const v = (): VertexState => vertexOf(ch()) ?? { params: {} };
  const def = (id: string) => cat()?.params.find(d => d.id === id);
  const set = (id: string, x: number, label: string) => commit([chanOp(withVertexParam(ch(), id, x))], label);
  const full = () => isFull(v());
  // Layers on: All controls edits Layer A or Layer B
  const [edit, setEdit] = createSignal<VertexLayer>('a');
  const layered = () => { const d = def('layer_mode'); return !!d && vertexValue(v(), d) > 0; };
  const layer = (): VertexLayer => (layered() ? edit() : 'a');
  const setLayer = (id: string, x: number, label: string) => commit([chanOp(withVertexLayerParam(ch(), layer(), id, x))], layer() === 'b' ? t('c.vertex.layerEdit', { label }) : label);
  const [filter, setFilter] = createSignal<string>('Start here');
  const picks = () => {
    const vc = cat(); if (!vc) return [];
    return presetPicks(vc.face, filter() === 'Start here' ? { startHere: true } : filter() ? { tag: filter() } : {})
      .filter(i => vc.presets[i]).map(i => ({ i, name: vc.presets[i].name }));
  };
  const tagMenu = (e: MouseEvent) => {
    const vc = cat(); if (!vc) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), tags = presetTags(vc.face);
    openMenu(r.left, r.bottom + 4, [{ t: 'title', label: t('c.suite.presets') },
      { t: 'item', label: t('c.suite.startHere'), act: () => setFilter('Start here') },
      { t: 'item', label: t('c.suite.allPresets'), act: () => setFilter('') }, { t: 'sep' },
      ...tags.map(tag => ({ t: 'item' as const, label: tag, kbd: tag === filter() ? '●' : '', act: () => setFilter(tag) }))], 120 + tags.length * 26);
  };
  const loadPreset = (i: number) => {
    const vc = cat(); if (!vc) return;
    commit([chanOp(withVertexPreset(vc, ch(), i))], t('c.vertex.preset', { name: tName(vc.presets[i].name) }));
    say(t('c.vertex.preset', { name: tName(vc.presets[i].name) }));
  };
  const restore = () => { commit([chanOp(restoredChannel(ch()))], t('c.vertex.restored')); say(t('c.vertex.restored')); };
  const [all, setAll] = createSignal(false);
  const [open, setOpen] = createSignal<Record<string, boolean>>({});
  const groups = createMemo(() => { const vc = cat(); return vc ? vertexGroups(vc) : []; });
  const names = () => { const vc = cat(); return vc ? macroNames(vc, v()) : []; };
  const engineDef = () => def(ENGINE);
  return (
    <Show when={cat()}>
      {vc => (
        <div class="suiteface vertexface" style={{ '--fxc': COLOR }}>
          <div class="suite-up" role="note">
            <span><b>Vertex</b> · {full() ? t('c.vertex.fullNote') : t('c.vertex.classicNote')}</span>
            <button class="smallbtn" title={t('c.vertex.restoreTip')} onClick={restore}>{t('c.suite.restore')}</button>
          </div>
          <Show when={engineDef()}>
            {d => (
              <div class="ctlrow suite-mode">
                <Segmented options={(d().options ?? []).map(o => tName(o))} value={() => vertexValue(v(), d())} color={COLOR} title={t('c.vertex.engineTip')}
                  pick={i => { set(ENGINE, i, tName(d().label)); say(t('c.vertex.engineSay', { name: tName(d().options?.[i] ?? '') })); }} />
              </div>
            )}
          </Show>
          <Show when={full()}>
            <div class="suite-big">
              <For each={vc().face.faces[0] ?? []}>
                {(id, i) => <Show when={def(id)}>{d => (
                  <div class="suite-ctl" title={vc().face.tips[id] ?? ''}><VKnob ch={ch} cat={vc()} d={d()} label={names()[i()] ?? tName(d().label)} size="lg" set={set} /></div>
                )}</Show>}
              </For>
            </div>
            <div class="suite-presets">
              <button class="smallbtn suite-filter" title={t('c.suite.filterTip')} onClick={tagMenu}>
                {filter() === 'Start here' ? t('c.suite.startHere') : filter() || t('c.suite.allPresets')}<DropdownArrow />
              </button>
              <div class="suite-chips">
                <For each={picks()}>
                  {pr => <button class={['chip', { on: pr.i === v().preset }]} onClick={() => loadPreset(pr.i)}>{tName(pr.name)}</button>}
                </For>
              </div>
            </div>
            <button class={['smallbtn advbtn', { on: all() }]} title={t('c.suite.allTip')} onClick={() => setAll(a => !a)}>
              {all() ? t('c.suite.lessControls') : t('c.suite.allControls')}
            </button>
            <VertexFiles c={ch()} />
            <Show when={all()}>
              <Show when={layered()}>
                <div class="ctlrow suite-mode" title={t('c.vertex.layerTip')}>
                  <Segmented small label={t('c.vertex.layerPick')} options={[t('c.vertex.layerA'), t('c.vertex.layerB')]} value={() => (edit() === 'b' ? 1 : 0)} color={COLOR}
                    pick={i => setEdit(i === 1 ? 'b' : 'a')} />
                </div>
              </Show>
              <div class="suite-all">
                <For each={groups()}>
                  {g => (
                    <div class="fxsec adv">
                      <button class={['fxsec-h suite-group', { on: !!open()[g.group] }]} aria-expanded={open()[g.group] ? "true" : "false"}
                        onClick={() => setOpen(m => ({ ...m, [g.group]: !m[g.group] }))}>{groupName(g.group)} · {g.rows.length}</button>
                      <Show when={open()[g.group]}>
                        <div class="fxsec-b"><For each={g.rows}>{d => <VRow ch={ch} cat={vc()} d={d} set={setLayer} layer={layer} />}</For></div>
                      </Show>
                    </div>
                  )}
                </For>
              </div>
            </Show>
          </Show>
        </div>
      )}
    </Show>
  );
}

const GROUPS: Record<string, string> = {
  face: 'c.suite.main', global: 'c.vertex.g.global', env: 'c.vertex.g.env', lfo: 'c.vertex.g.lfo', osc: 'c.vertex.g.osc', sub: 'c.vertex.g.sub',
  noise: 'c.vertex.g.noise', filter: 'c.vertex.g.filter', bus: 'c.vertex.g.bus', arp: 'c.vertex.g.arp', matrix: 'c.vertex.g.matrix',
  voice2: 'c.vertex.g.voice2', acid: 'c.vertex.g.acid', steps: 'c.vertex.g.steps', lanes: 'c.vertex.g.lanes', chord: 'c.vertex.g.chord',
  gesture: 'c.vertex.g.gesture', buses: 'c.vertex.g.buses', filter2: 'c.vertex.g.filter2', osc2: 'c.vertex.g.osc2', clips: 'c.vertex.g.clips', m3: 'c.vertex.g.m3',
};
const groupName = (g: string) => (GROUPS[g] ? t(GROUPS[g] as Parameters<typeof t>[0]) : g);

type Ctl = { ch: () => Channel; cat: VertexCatalog; d: ParamDef; set: (id: string, x: number, label: string) => void; layer?: () => VertexLayer };

/** A row's value on the layer the control edits. */
const rowValue = (p: Ctl) => vertexValue(layerState(vertexOf(p.ch()) ?? { params: {} }, p.layer?.() ?? 'a'), p.d);

/** A row in "All controls": a choice as buttons or a dropdown, anything else as a knob. */
function VRow(props: Ctl) {
  const v = () => rowValue(props);
  return (
    <Show when={props.d.options} fallback={<VKnob {...props} label={tName(props.d.label)} size="sm" />}>
      {opts => (
        <Show when={opts().length <= 4} fallback={
          <label class="ctlrow vertex-dd"><span class="lab">{tName(props.d.label)}</span>
            <select class="sel" value={String(v())} onChange={e => props.set(props.d.id, +e.currentTarget.value, tName(props.d.label))}>
              <For each={opts()}>{(o, i) => <option value={String(i())}>{tName(o)}</option>}</For>
            </select>
          </label>}>
          <Segmented small label={tName(props.d.label)} options={opts().map(o => tName(o))} value={v} color={COLOR}
            pick={i => props.set(props.d.id, i, tName(props.d.label))} />
        </Show>
      )}
    </Show>
  );
}

/** A Vertex knob: drag, wheel and reset edit the channel's value (one undo step per gesture); the
 *  menu automates it as the channel's instrument parameter. */
function VKnob(props: Ctl & { label: string; size: 'sm' | 'lg' }) {
  const v = () => rowValue(props);
  const lay = () => props.layer?.() ?? 'a';
  // Layer B's rows are no instrument parameter of their own: they edit, they don't automate
  const tg = () => (lay() === 'b' ? null : target(props.ch().id, props.cat, props.d.id));
  const ops = (n: number) => [chanOp(withVertexLayerParam(props.ch(), lay(), props.d.id, pVal(props.d, n)))];
  let g: Tweak | null = null;
  return (
    <Knob key={'vtx' + props.ch().id + props.d.id} label={props.label} size={props.size} color={COLOR}
      t={() => pNorm(props.d, v())} text={() => pFmt(props.d, v())}
      zero={() => (props.d.min < 0 && props.d.max > 0 && !props.d.log ? pNorm(props.d, 0) : 0)}
      onStart={() => { g = autoTweak(tg(), props.label, ops, { color: COLOR, paramLabel: props.label }); }}
      onChange={n => { g?.move(n); say(props.label + ' ' + pFmt(props.d, pVal(props.d, n))); }}
      onEnd={() => { g?.end(); g = null; }}
      onReset={() => props.set(props.d.id, props.d.def, props.label)}
      onMenu={(x, y) => { const a = tg(); if (a) paramMenu(x, y, a, () => props.set(props.d.id, props.d.def, props.label), COLOR, { paramLabel: props.label }); }}
      onWheel={n => autoWheel(tg(), 'vtx' + props.ch().id + props.d.id, props.label, n, ops, { color: COLOR, paramLabel: props.label })} />
  );
}

/** Vertex's own files and its input: the recording "Loaded sample" plays, wavetables User 1–8, the
 *  Loaded table tuning, and (with an oscillator in Input mode) the mixer insert it hears. */
function VertexFiles(props: { c: Channel }) {
  const v = (): VertexState => vertexOf(chanById(props.c.id) ?? props.c) ?? { params: {} };
  const put = (n: VertexState, label: string) => { commit([chanOp(withVertex(chanById(props.c.id) ?? props.c, n))], label); say(label); };
  const name = (id?: number) => (id == null ? '' : S.project.sources.find(s => s.id === id)?.name ?? t('c.pulse.sampleMissing'));
  const usesInput = () => ['a', 'b', 'c'].some(o => (v().params[`osc${o}_mode`] ?? 0) === 10);
  const importOne = async (): Promise<number | null> => {
    const path = await be().pickAudioFile();
    if (!path) return null;
    const r = await be().importAudio({ paths: [path], step: false });
    const sid = r.sourceIds[0];
    if (sid != null && !S.project.sources.some(s => s.id === sid)) await resync();
    if (sid == null || !S.project.sources.some(s => s.id === sid)) throw new Error(r.errors[0]?.error ?? 'the file did not load');
    return sid;
  };
  const fail = (e: unknown) => say(t('c.vertex.fileFail', { err: String(e).replace(/^Error: /, '') }));
  const loadSample = async () => {
    try { const id = await importOne(); if (id != null) put({ ...v(), sample: id }, t('c.vertex.sampleSay', { name: name(id) })); } catch (e) { fail(e); }
  };
  const [slot, setSlot] = createSignal(0);
  const loadTable = async () => {
    try {
      const id = await importOne();
      if (id != null) put({ ...v(), tables: { ...(v().tables ?? {}), [String(slot())]: id } }, t('c.vertex.tableSay', { n: slot() + 1, name: name(id) }));
    } catch (e) { fail(e); }
  };
  const clearTable = (k: string) => { const tables = { ...(v().tables ?? {}) }; delete tables[k]; const n: VertexState = { ...v(), tables }; if (!Object.keys(tables).length) delete n.tables; put(n, t('c.vertex.tableOff', { n: +k + 1 })); };
  const loadTuning = async () => {
    try {
      const path = await be().pickTuningFile();
      if (!path) return;
      const file = await be().vertexTuning(props.c.id, path);
      say(t('c.vertex.tuningSay', { name: file ?? '' }));
    } catch (e) { fail(e); }
  };
  const clearTuning = async () => { try { await be().vertexTuning(props.c.id, null); say(t('c.vertex.tuningOff')); } catch (e) { fail(e); } };
  const setInput = (x: string) => {
    const id = x === '' ? undefined : +x;
    const n: VertexState = { ...v() }; if (id == null) delete n.input; else n.input = id;
    put(n, id == null ? t('c.vertex.inputOff') : t('c.vertex.inputSay', { name: S.project.inserts.find(m => m.id === id)?.name ?? '' }));
  };
  const own = () => (chanById(props.c.id) ?? props.c).insert;
  return (
    <div class="vertex-files">
      <div class="ctlrow" title={t('c.vertex.sampleTip')}>
        <span class="lab">{t('c.vertex.sample')}</span>
        <span class="pulse-sample-name">{name(v().sample) || t('c.vertex.none')}</span>
        <button class="smallbtn" onClick={() => void loadSample()}>{v().sample != null ? t('c.pulse.sampleReplace') : t('c.pulse.sampleLoad')}</button>
        <Show when={v().sample != null}><button class="smallbtn" onClick={() => { const n = { ...v() }; delete n.sample; put(n, t('c.vertex.sampleOff')); }}>{t('c.pulse.sampleClear')}</button></Show>
      </div>
      <For each={Object.entries(v().tables ?? {}).sort((a, b) => +a[0] - +b[0])}>
        {([k, id]) => (
          <div class="ctlrow pulse-sample">
            <span class="lab">{t('c.vertex.userTable', { n: +k + 1 })}</span>
            <span class="pulse-sample-name">{name(id)}</span>
            <button class="smallbtn" onClick={() => clearTable(k)}>{t('c.pulse.sampleClear')}</button>
          </div>
        )}
      </For>
      <div class="ctlrow" title={t('c.vertex.tableTip')}>
        <select class="sel" aria-label={t('c.vertex.tableSlot')} value={String(slot())} onChange={e => setSlot(+e.currentTarget.value)}>
          <For each={[0, 1, 2, 3, 4, 5, 6, 7]}>{i => <option value={String(i)}>{t('c.vertex.userTable', { n: i + 1 })}</option>}</For>
        </select>
        <button class="smallbtn" onClick={() => void loadTable()}>{t('c.vertex.tableLoad')}</button>
      </div>
      <div class="ctlrow" title={t('c.vertex.tuningTip')}>
        <span class="lab">{t('c.vertex.tuning')}</span>
        <span class="mut">{v().tuning ? t('c.vertex.tuningOn') : t('c.vertex.none')}</span>
        <button class="smallbtn" onClick={() => void loadTuning()}>{t('c.vertex.tuningLoad')}</button>
        <Show when={v().tuning}><button class="smallbtn" onClick={() => void clearTuning()}>{t('c.pulse.sampleClear')}</button></Show>
      </div>
      <Show when={usesInput()}>
        <label class="ctlrow" title={t('c.vertex.inputTip')}>
          <span class="lab">{t('c.grove.input')}</span>
          <select class="sel" value={String(v().input ?? '')} onChange={e => setInput(e.currentTarget.value)}>
            <option value="">{t('c.grove.inputNone')}</option>
            <For each={S.project.inserts.filter(m => m.id !== 0 && m.id !== own())}>{m => <option value={String(m.id)}>{m.name}</option>}</For>
          </select>
        </label>
      </Show>
    </div>
  );
}
