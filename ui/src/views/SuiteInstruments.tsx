import { instrumentDisplayName } from '../lib/brandNames';
// Chop on sampler channels, Pulse and Grove on Synth channels and Keystone in front of an instrument: their
// title-bar offers and their faces
// (SuiteInstPanel), plus Pulse's genre browser, new-kit and new-groove buttons, and its groove
// written as the channel's notes or exported as a .mid file.
import { T } from '../ui/theme';
import { For, Show } from 'solid-js';
import { be } from '../api/backend';
import type { Channel, PulseCatalog, SuiteInstCatalog } from '../api/types';
import { chopCatalog, chopFull, chopOf, hasMap, isKitMap, kitOf, MODE_MULTI, MODE_VOCAL, partsOf, withChop, withChopOn, withChopParam, withChopPreset, zoneCount } from '../lib/chop';
import { groveCatalog, groveListens, groveOf, groveSources, withGrove, withGroveInput, withGroveOn, withGroveParam, withGrovePreset } from '../lib/grove';
import { t, tName } from '../lib/i18n';
import { keystoneCatalog, keystoneFamilies, keystoneLive, keystoneOf, keystoneOffOp, keystoneStyleOp } from '../lib/keystone';
import { newSeed, pulseCatalog, pulseOf, pulseOffOp, pulsePresetOp, pulseSamples, pulseStyleOp, styleGroups, withPulseParam, withPulseSample } from '../lib/pulse';
import { createSignal } from '../lib/reactive';
import * as A from '../state/actions';
import { commit, resync } from '../state/edit';
import { chanById, channels, chanOp } from '../state/pattern';
import { chopKitPreset, chopLoadFolder, chopLoadInstrument, chopSaveSfz, isInstrumentFile, kitLoading, loadsInto } from '../state/chopImport';
import { allocId, S } from '../state/store';
import { openMenu, say } from '../state/ui';
import { ChopMemoryPanel } from './ChopMemory';
import { KeystoneControls } from './KeystoneControls';
import { ChopParts } from './ChopZones';
import { SuiteInstPanel, type SuiteInst } from './SuiteInstPanel';


// ------------------------------------------------------------------ Chop

const chopInst = (cat: SuiteInstCatalog): SuiteInst => ({
  name: instrumentDisplayName('chop', 'Chop'), help: 'chop', color: T.curve, cat,
  state: chopOf,
  withParam: withChopParam,
  preset: (c, i) => [chanOp(withChopPreset(cat, c, i))],
  // Felt Keys, Choir Ahh, Dusty Keys: the factory instrument loads with the preset
  presetAsync: (c, i) => (kitOf(cat, i) ? chopKitPreset(c, i) : null),
  presetBusy: i => { const k = kitOf(cat, i); return !!k && kitLoading() === k.kit; },
  off: c => [chanOp(withChop(c, null))],
  offLabel: t('c.suite.restore'), offTip: t('c.chop.restoreTip'),
  note: c => {
    const v = chopOf(c);
    if (v && hasMap(v) && chopFull(cat, v) && (v.params.mode ?? 0) === MODE_MULTI) {
      const n = partsOf(v).length, zones = zoneCount(v);
      if (n === 1 && isKitMap(cat, v)) return t('c.chop.kitNote', { from: tName(v.multi?.from ?? '') });
      // an import keeps the file's name (a folder's with a slash); auto-sampling the channel's
      const from = v.multi?.from ?? '', loaded = isInstrumentFile(from) || from.endsWith('/');
      if (from && n === 1) return t(loaded ? 'c.chop.importNote' : 'c.chop.multiNote', { from: loaded ? from.replace(/\/$/, '') : from });
      return t('c.chop.multiZones', { zones, parts: n });
    }
    if (v && (v.params.mode ?? 0) === MODE_MULTI) return t('c.chop.multiEmpty');
    return v && chopFull(cat, v) ? t('c.chop.fullNote') : t('c.chop.classicNote');
  },
  // Classic shows its face too (a Classic row moved puts Chop's instance in); only Multi waits for a map
  compact: c => { const v = chopOf(c); return !v || ((v.params.mode ?? 0) === MODE_MULTI && !chopFull(cat, v)); },
  // Multi playing a zone map: its memory (Stream mode, Purge, what it holds)
  extra: c => {
    const v = chopOf(c);
    return <>
      <Show when={v && hasMap(v) && chopFull(cat, v) && (v.params.mode ?? 0) === MODE_MULTI}><ChopMemoryPanel c={c} color={T.curve} /></Show>
      <Show when={(v?.params.mode ?? 0) === MODE_VOCAL}><ChopScatter c={c} /></Show>
    </>;
  },
  // Multi's parts and zone editor, also before there is a map (the first zone makes it)
  pages: c => <Show when={(chopOf(c)?.params.mode ?? 0) === MODE_MULTI}><ChopParts c={c} /></Show>,
});

/** Vocal's Scatter: the slices placed as a new pattern by the Scatter rows (Kind, Density, Pitch and
 *  Velocity range, the allowed spots, Avoid); Re-roll places them again with a new seed. */
function ChopScatter(props: { c: Channel }) {
  const [bars, setBars] = createSignal(4);
  const [busy, setBusy] = createSignal(false);
  const go = async (seed: number) => {
    setBusy(true);
    try {
      const id = await be().chopScatter(props.c.id, bars(), seed);
      say(id == null ? t('c.chop.scatterNone') : t('c.chop.scatterSay', { name: props.c.name, bars: bars() }));
    } catch (e) { say(t('c.chop.scatterFail', { err: String(e).replace(/^Error: /, '') })); }
    setBusy(false);
  };
  return (
    <div class="ctlrow" title={t('c.chop.scatterTip')}>
      <span class="lab">{t('c.chop.scatter')}</span>
      <select class="sel" aria-label={t('c.chop.scatterBars')} value={String(bars())} onChange={e => setBars(+e.currentTarget.value)}>
        <For each={[2, 4, 8, 16]}>{n => <option value={String(n)}>{t('c.chop.scatterBarsN', { n })}</option>}</For>
      </select>
      <button class="smallbtn" disabled={busy()} onClick={() => void go(1)}>{t('c.chop.scatterGo')}</button>
      <button class="smallbtn" disabled={busy()} title={t('c.chop.scatterRerollTip')} onClick={() => void go(newSeed())}>{t('c.chop.scatterReroll')}</button>
    </div>
  );
}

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

/** "Load instrument…" (beside the sample, with "Play in Chop"): an SFZ, SoundFont or Decent Sampler file or a folder of
 *  samples into Chop Multi — this channel's zones when its Chop is in Multi mode, else a new channel after it — and
 *  "Save as SFZ…" for a Chop Multi with zones. */
export function ChopLoadChip(props: { c: Channel }) {
  const menu = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), at = { x: Math.round(r.left), y: Math.round(r.bottom + 4) };
    const c = chanById(props.c.id) ?? props.c, v = chopOf(c), into = loadsInto(c);
    const after = () => { const i = channels().findIndex(x => x.id === c.id); return i < 0 ? undefined : i + 1; };
    const target = into ? { into: c } : { index: after };
    openMenu(at.x, at.y, [
      { t: 'title', label: into ? t('c.ci.intoTitle', { name: c.name }) : t('c.ci.newTitle') },
      { t: 'item', label: t('c.ci.file'), title: t('c.ci.fileTip'), act: () => void chopLoadInstrument(target, at) },
      { t: 'item', label: t('c.ci.folder'), title: t('c.ci.folderTip'), act: () => void chopLoadFolder(target) },
      { t: 'sep' },
      { t: 'item', label: t('c.ci.save'), title: v && hasMap(v) ? t('c.ci.saveTip') : t('c.ci.saveNone'), disabled: !(v && hasMap(v)), act: () => void chopSaveSfz(c) },
    ], 160);
  };
  return (
    <Show when={chopCatalog(S.catalog)}>
      <button class="chip cwchop" title={t('c.ci.chipTip')} aria-haspopup="menu" onClick={menu}>{t('c.ci.chip')}</button>
    </Show>
  );
}

export function ChopFace(props: { c: Channel }) {
  return <Show when={chopCatalog(S.catalog)}>{cat => <SuiteInstPanel c={props.c} inst={chopInst(cat())} />}</Show>;
}

// ------------------------------------------------------------------ Grove

/** "Play in Grove" for a Synth channel without it: the first "Start here" preset. */
export function GroveChip(props: { c: Channel }) {
  return (
    <Show when={groveCatalog(S.catalog)}>
      {cat => (
        <button class="chip cwgrove" title={t('c.grove.offerTip')}
          onClick={() => { commit([chanOp(withGroveOn(cat(), props.c))], t('c.grove.on')); say(t('c.grove.on')); }}>{t('c.grove.use')}</button>
      )}
    </Show>
  );
}

const groveInst = (cat: SuiteInstCatalog): SuiteInst => ({
  name: instrumentDisplayName('grove', 'Grove'), help: 'grove', color: T.curve, cat,
  state: groveOf,
  withParam: withGroveParam,
  preset: (c, i) => [chanOp(withGrovePreset(cat, c, i))],
  off: c => [chanOp(withGrove(c, null))],
  offLabel: t('c.grove.off'), offTip: t('c.grove.offTip'),
  note: () => t('c.grove.note'),
  extra: c => <GroveInput c={c} />,
});

/** In Audio in: the mixer track whose audio Grove plays (any but the master and this channel's own). */
function GroveInput(props: { c: Channel }) {
  const set = (v: string) => {
    const id = v === '' ? null : +v;
    const name = S.project.inserts.find(m => m.id === id)?.name ?? '';
    commit([chanOp(withGroveInput(props.c, id))], id == null ? t('c.grove.inputOff') : t('c.grove.inputSay', { name }));
    say(id == null ? t('c.grove.inputOff') : t('c.grove.inputSay', { name }));
  };
  return (
    <Show when={groveListens(props.c)}>
      <label class="ctlrow" title={t('c.grove.inputTip')}>
        <span class="lab">{t('c.grove.input')}</span>
        <select class="sel" value={String(groveOf(props.c)?.input ?? '')} onChange={e => set(e.currentTarget.value)}>
          <option value="">{t('c.grove.inputNone')}</option>
          <For each={groveSources(S.project.inserts, props.c)}>{m => <option value={String(m.id)}>{m.name}</option>}</For>
        </select>
      </label>
      <Show when={groveOf(props.c)?.input == null}><div class="mut">{t('c.grove.inputHint')}</div></Show>
    </Show>
  );
}

export function GroveFace(props: { c: Channel }) {
  return <Show when={groveCatalog(S.catalog)}>{cat => <SuiteInstPanel c={props.c} inst={groveInst(cat())} />}</Show>;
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
  name: instrumentDisplayName('pulse', 'Pulse'), help: 'pulse', color: T.curve, cat,
  state: pulseOf,
  withParam: withPulseParam,
  preset: (c, i) => [pulsePresetOp(c.id, i)],
  off: c => [pulseOffOp(c.id)],
  offLabel: t('c.pulse.off'), offTip: t('c.pulse.offTip'),
  note: c => { const v = pulseOf(c); const s = v?.style != null ? cat.styles[v.style] : undefined; return s ? `${s.name} · ${Math.round(s.bpm)} BPM` : t('c.pulse.note'); },
  extra: c => <><Genres c={c} cat={cat} /><PulseTake c={c} /><PulseGroove c={c} /><PulseSamples c={c} /></>,
});

export function PulseFace(props: { c: Channel }) {
  return <Show when={pulseCatalog(S.catalog)}>{cat => <SuiteInstPanel c={props.c} inst={pulseInst(cat())} />}</Show>;
}

/** Perform's Record, made real: with Record on, the pads played while the song plays are kept; this
 *  writes them as a new pattern (each hit on its lane's trigger key) and starts the next take. */
function PulseTake(props: { c: Channel }) {
  const perform = () => (pulseOf(props.c)?.params.mode ?? 0) === 2;
  const recording = () => (pulseOf(props.c)?.params.perf_rec ?? 0) >= 0.5;
  const [busy, setBusy] = createSignal(false);
  const write = async () => {
    setBusy(true);
    try {
      const id = await be().pulseTake(props.c.id);
      say(id == null ? t('c.pulse.takeEmpty') : t('c.pulse.takeSay', { name: props.c.name }));
    } catch (e) { say(t('c.pulse.takeFail', { err: String(e).replace(/^Error: /, '') })); }
    setBusy(false);
  };
  return (
    <Show when={perform()}>
      <div class="ctlrow">
        <button class="smallbtn" disabled={busy()} title={t('c.pulse.takeTip')} onClick={() => void write()}>{t('c.pulse.take')}</button>
        <Show when={!recording()}><span class="mut">{t('c.pulse.takeHint')}</span></Show>
      </div>
    </Show>
  );
}

/** Extract, made real: a pattern's notes or a recording's hits become the groove template "User"
 *  (timing and velocity per 16th of two bars), and the Groove choice moves to User. */
function PulseGroove(props: { c: Channel }) {
  const has = () => (pulseOf(props.c)?.userGroove?.length ?? 0) === 64;
  const [from, setFrom] = createSignal('');
  const pick = () => from() || (S.project.patterns[0] ? `p${S.project.patterns[0].id}` : S.project.sources[0] ? `s${S.project.sources[0].id}` : '');
  const [busy, setBusy] = createSignal(false);
  const go = async () => {
    const f = pick();
    if (!f) return;
    setBusy(true);
    try {
      const id = +f.slice(1);
      const n = await be().pulseExtractGroove(props.c.id, f[0] === 'p' ? { patternId: id } : { sourceId: id });
      say(t('c.pulse.grooveSay', { n }));
    } catch (e) { say(t('c.pulse.grooveFail', { err: String(e).replace(/^Error: /, '') })); }
    setBusy(false);
  };
  return (
    <div class="ctlrow" title={t('c.pulse.grooveTip')}>
      <span class="lab">{t('c.pulse.grooveUser')}</span>
      <span class="mut">{has() ? t('c.pulse.grooveHas') : t('c.vertex.none')}</span>
      <select class="sel" aria-label={t('c.pulse.grooveFrom')} value={pick()} onChange={e => setFrom(e.currentTarget.value)}>
        <For each={S.project.patterns}>{p => <option value={`p${p.id}`}>{t('c.pulse.groovePattern', { name: p.name })}</option>}</For>
        <For each={S.project.sources}>{s => <option value={`s${s.id}`}>{t('c.pulse.grooveAudio', { name: s.name })}</option>}</For>
      </select>
      <button class="smallbtn" disabled={busy() || !pick()} onClick={() => void go()}>{t('c.pulse.grooveExtract')}</button>
    </div>
  );
}

/** Pulse's lanes: 32 (the first kit uses 12, the rest are free for samples). */
const PULSE_LANES = 32;

/** Each lane's sample layer: a recording that plays beside the lane's synth sound when the lane is hit
 *  (its level, tune and start are the lane's Sample rows; the kick lane also follows Kick › Sample layer). */
function PulseSamples(props: { c: Channel }) {
  const loaded = () => pulseSamples(pulseOf(props.c));
  const free = () => Array.from({ length: PULSE_LANES }, (_, i) => i).filter(i => !loaded().some(s => s.lane === i));
  const [pick, setPick] = createSignal(-1);
  const lane = () => (pick() >= 0 && free().includes(pick()) ? pick() : free()[0] ?? -1);
  const name = (id: number) => S.project.sources.find(s => s.id === id)?.name ?? t('c.pulse.sampleMissing');
  const load = async (l: number) => {
    try {
      const path = await be().pickAudioFile();
      if (!path) return;
      // the lane taking it is the undo step
      const r = await be().importAudio({ paths: [path], step: false });
      const sid = r.sourceIds[0];
      if (sid != null && !S.project.sources.some(s => s.id === sid)) await resync();
      const src = S.project.sources.find(s => s.id === sid);
      if (!src) throw new Error(r.errors[0]?.error ?? 'the file did not load');
      const c = chanById(props.c.id) ?? props.c;
      const msg = t('c.pulse.sampleSay', { lane: l + 1, name: src.name });
      commit([chanOp(withPulseSample(c, l, src.id))], msg);
      say(msg);
    } catch (e) { say(t('c.pulse.sampleFail', { err: String(e).replace(/^Error: /, '') })); }
  };
  const clear = (l: number) => {
    const c = chanById(props.c.id) ?? props.c;
    const msg = t('c.pulse.sampleOff', { lane: l + 1 });
    commit([chanOp(withPulseSample(c, l, null))], msg);
    say(msg);
  };
  return (
    <div class="pulse-samples">
      <div class="lab" title={t('c.pulse.samplesTip')}>{t('c.pulse.samples')}</div>
      <For each={loaded()}>
        {s => (
          <div class="ctlrow pulse-sample">
            <span class="lab">{t('c.pulse.lane', { n: s.lane + 1 })}</span>
            <span class="pulse-sample-name" title={S.project.sources.find(x => x.id === s.source)?.path ?? ''}>{name(s.source)}</span>
            <button class="smallbtn" title={t('c.pulse.sampleLoadTip')} onClick={() => void load(s.lane)}>{t('c.pulse.sampleReplace')}</button>
            <button class="smallbtn" title={t('c.pulse.sampleClearTip')} onClick={() => clear(s.lane)}>{t('c.pulse.sampleClear')}</button>
          </div>
        )}
      </For>
      <Show when={lane() >= 0}>
        <div class="ctlrow">
          <select title={t('u.lanePick')} class="sel" aria-label={t('c.pulse.sampleLane')} value={String(lane())} onChange={e => setPick(+e.currentTarget.value)}>
            <For each={free()}>{i => <option value={String(i)}>{t('c.pulse.lane', { n: i + 1 })}</option>}</For>
          </select>
          <button class="smallbtn" title={t('c.pulse.sampleLoadTip')} onClick={() => void load(lane())}>{t('c.pulse.sampleLoad')}</button>
        </div>
      </Show>
    </div>
  );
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
        <select title={t('u.stylePick')} class="sel" value={String(groups().indexOf(shown()))} onChange={e => { setGroup(+e.currentTarget.value); const s = groups()[+e.currentTarget.value]?.styles[0]; if (s) load(s.i); }}>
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

// ------------------------------------------------------------------ Keystone


/** "Keystone" for a channel without it: Deep house chords in the song's key, at once. */
export function KeystoneChip(props: { c: Channel }) {
  return (
    <Show when={keystoneCatalog(S.catalog)}>
      {cat => (
        <button class="chip cwkeystone" title={t('c.keystone.offerTip')}
          onClick={() => {
            const deep = Math.max(0, cat().styles.findIndex(s => s.name === 'Deep house'));
            commit([keystoneStyleOp(props.c.id, deep, 1)], t('c.keystone.on'));
            say(t('c.keystone.on'));
          }}>{t('c.keystone.use')}</button>
      )}
    </Show>
  );
}

/** Keystone in front of the channel's instrument: a family, then a style; the part (bass, chords,
 *  arp, hook); a new variation; the part as the channel's notes, or as a .mid file; off. */
export function KeystoneFace(props: { c: Channel }) {
  return (
    <Show when={keystoneCatalog(S.catalog)}>
      {cat => {
        const v = () => keystoneOf(S.project, props.c.id);
        const style = () => v()?.style;
        const part = () => v()?.part ?? 0;
        const fams = () => keystoneFamilies(cat());
        const [fam, setFam] = createSignal(0);
        const shown = () => fams()[style() != null ? fams().findIndex(g => g.styles.some(s => s.i === style())) : fam()] ?? fams()[0];
        const load = (i: number, p = part(), seed = 0) => {
          const name = `${cat().styles[i]?.name ?? ''} ${cat().parts[p] ?? ''}`;
          commit([keystoneStyleOp(props.c.id, i, p, seed)], t('c.keystone.style', { name }));
          say(t('c.keystone.style', { name }));
        };
        const asNotes = (exportIt: boolean) => {
          const id = allocId();
          commit([{ op: 'keystoneNotes', chanId: props.c.id, patternId: id, bars: 4 }], t('c.keystone.toNotes'));
          say(t('c.keystone.toNotesSay'));
          if (exportIt) void A.midiExport(id);
        };
        return (
          <div class="pulse-genres keystone-face" style={{ '--fxc': T.curve }}>
            <div class="ctlrow">
              <span class="lab">Keystone</span>
              <span class="mut ell">{keystoneLive(props.c) ? t('c.keystone.live') : t('c.keystone.printOnly')}</span>
              <button class="smallbtn" title={t('c.keystone.offTip')} onClick={() => { commit([keystoneOffOp(props.c.id)], t('c.keystone.off')); say(t('c.keystone.off')); }}>{t('c.keystone.off')}</button>
            </div>
            <label class="ctlrow"><span class="lab">{t('c.pulse.group')}</span>
              <select title={t('u.stylePick')} class="sel" value={String(fams().indexOf(shown()))} onChange={e => { setFam(+e.currentTarget.value); const s = fams()[+e.currentTarget.value]?.styles[0]; if (s) load(s.i); }}>
                <For each={fams()}>{(g, i) => <option value={String(i())}>{g.family}</option>}</For>
              </select>
            </label>
            <div class="suite-chips">
              <For each={shown()?.styles ?? []}>
                {s => <button class={['chip', { on: s.i === style() }]} title={`${Math.round(s.bpm)} BPM`} onClick={() => load(s.i)}>{s.name}</button>}
              </For>
            </div>
            <Show when={style() != null}>
              <div class="suite-chips">
                <For each={cat().parts}>
                  {(name, i) => <button title={t('h.ks.gen')} class={['chip', { on: i() === part() }]} onClick={() => load(style()!, i())}>{name}</button>}
                </For>
              </div>
              <div class="suite-chips">
                <button class="smallbtn" title={t('c.keystone.newTip')} onClick={() => load(style()!, part(), newSeed())}>{t('c.keystone.new')}</button>
                <button class="smallbtn" title={t('c.keystone.toNotesTip')} onClick={() => asNotes(false)}>{t('c.keystone.toNotes')}</button>
                <button class="smallbtn" title={t('c.keystone.exportTip')} onClick={() => asNotes(true)}>{t('c.keystone.export')}</button>
              </div>
            </Show>
            <Show when={v()}><KeystoneControls c={props.c} cat={cat()} /></Show>
          </div>
        );
      }}
    </Show>
  );
}
