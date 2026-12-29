import { instrumentDisplayName } from '../lib/brandNames';
import { skin } from '../lib/color';
import { DropdownArrow } from '../ui/icons';
import { DemoMessage } from '../ui/DownloadSynkopa';
// The Hybrid's page in the channel window, on the Prism faceplate: a synth and a sample layer
// (an instrument's recordings, a built-in texture or the user's own sample, played straight or as
// grains). Two views, one click apart. Play: the preset browser, the four named macros and an XY
// pad over the first two, the sound source, a display of how the layer reads its recording, and
// the four Sculpt knobs that work the same on every preset. Edit: every parameter, the synth side
// beside the sample side, then modulation, effects and the arpeggiator. Every control is a
// parameter of the channel, so edits are `putChannel` ops (undo, automation, menus as on the Synth).
import { For, Show } from 'solid-js';
import { Portal, type JSX } from '@solidjs/web';
import { createSignal, effect, onCleanup, onMount, watch } from '../lib/reactive';
import { be } from '../api/backend';
import { HYBRID_MACRO_MAX, HYBRID_TEX, type Channel, type HybridCatalog, type KeysStatus, type SynthCatalog } from '../api/types';
import { t, tName } from '../lib/i18n';
import { pFmt, pNorm, pVal } from '../lib/presets';
import { catalogFor, clampSynth, hybridLayerName, withMacroName, withSynthParam } from '../lib/synth';
import { autoTweak, captureArmed, capturePair, noteManualTweak } from '../state/automation';
import { commit, Gesture } from '../state/edit';
import { chanOp, hybridInstrument, hybridSampleFile, hybridSampleSource } from '../state/pattern';
import { plain, S } from '../state/store';
import { say } from '../state/ui';
import { track } from '../ui/drag';
import { themeVersion, T, font } from '../ui/theme';
import { SynthBrowser } from './SynthBrowser';
import { AdsrPlot, Card, Choice, dragSrc, FilterPlot, FxTab, K, ModChip, ModTab, Osc, synthCtx, synthPresets, type Ctx } from './SynthPanel';

type HyCh = Channel & { kind: 'hybrid' };
type View = 'play' | 'edit';
type SrcTab = 'inst' | 'tex' | 'own';

/** Hybrid section accents (styles.css `.face-prism`). */
const C_SRC = 'var(--hy-source)', C_MAC = 'var(--hy-macro)', C_SCULPT = 'var(--hy-source)', C_LAYER = 'var(--hy-source)', C_GRAIN = 'var(--hy-macro)';

const [view, setView] = createSignal<View>('play');
/** The shown view (tests, Locate). */
export const hybridPanelView = view;
export const setHybridPanelView = setView;

/** Parameters only the Play view shows (macros, Sculpt). */
const PLAY_ONLY = /^(macro[1-4]|hy_(balance|tone|space|env))$/;
/** Parameters shown in both views. */
const BOTH = /^(v_glide|fx_out|v_mode)$/;
/** Locate: bring up the view that shows the parameter; one in both views keeps the current one. */
export function showHybridParam(param: string): void {
  if (BOTH.test(param)) return;
  setView(PLAY_ONLY.test(param) ? 'play' : 'edit');
}

/** `side`: the channel's root knob, beside Output in the top bar. */
export function HybridPanel(props: { c: Channel; toolbar?: HTMLDivElement; side?: JSX.Element }) {
  const cat = () => (S.catalog?.hybrid ? catalogFor(S.catalog, props.c) : undefined);
  return (
    <Show when={cat()} fallback={<div class="note" style={{ padding: '14px' }}>{t('b.sp.unavailable')}</div>}>
      {c => <Panel cat={c()} hc={S.catalog!.hybrid} c={props.c} toolbar={props.toolbar} side={props.side} />}
    </Show>
  );
}

function VoiceMode(props: { ctx: Ctx }) {
  return (
    <div class="hyb-voice">
      <Choice ctx={props.ctx} id="v_mode" select />
      <K ctx={props.ctx} id="v_glide" label="Glide" color={C_SCULPT} size="hd" />
    </div>
  );
}

function Panel(props: { cat: SynthCatalog; hc: HybridCatalog; c: Channel; toolbar?: HTMLDivElement; side?: JSX.Element }) {
  const ctx = synthCtx(props);
  const ch = () => ctx.ch() as HyCh;
  const pr = synthPresets(props.cat, ctx.ch);
  const Toolbar = () => (
    <div class="hyb-top face-prism" onDblClick={e => e.stopPropagation()}>
      <span class="hyb-plate" aria-hidden="true">{instrumentDisplayName('hybrid', 'Hybrid')}</span>
      <div class="syn-preset">
        <button class="arrow" title={t('b.sp.prev') + '\n' + t('u.presetPrev')} onClick={() => pr.step(-1)}>‹</button>
        <button class="name" title={t('b.hx.presetTip')} onClick={() => { setView('play'); queueMicrotask(() => document.querySelector<HTMLInputElement>('.hyb-browse .fxp-search input')?.focus()); }}>
          <span class="ell">{pr.presetName() ? tName(pr.presetName()!) : t('b.sp.custom')}</span>
        </button>
        <button class="arrow" title={t('b.sp.next') + '\n' + t('u.presetNext')} onClick={() => pr.step(1)}>›</button>
        <button class="syn-init" title={t('b.hx.initTip')} onClick={pr.initPatch}>{t('b.sp.init')}</button>
      </div>
      <div class="hyb-views" role="tablist" aria-label={t('b.hx.viewTip')} title={t('b.hx.viewTip')}>
        <button role="tab" aria-selected={view() === 'play' ? 'true' : 'false'} class={{ on: view() === 'play' }} onClick={() => setView('play')}>{t('b.hx.view.play')}</button>
        <button role="tab" aria-selected={view() === 'edit' ? 'true' : 'false'} class={{ on: view() === 'edit' }} onClick={() => setView('edit')}>{t('b.hx.view.edit')}</button>
      </div>
      <div class="hyb-topk">
        <K ctx={ctx} id="fx_out" label={t('b.sp.output')} color={C_SCULPT} size="hd" />
        <Show when={props.side}>{props.side}</Show>
      </div>
    </div>
  );
  return (
    <div class={['hyb face face-prism', { 'syn-dragging': dragSrc() != null }]} data-hybrid-view={view()}>
      <Show when={props.toolbar} fallback={<Toolbar />}>
        {host => <Portal mount={host()}><Toolbar /></Portal>}
      </Show>
      <Show when={view() === 'play'} fallback={<EditView ctx={ctx} hc={props.hc} />}>
        <div class="hyb-play">
          <section class="fsec hyb-browse" style={{ '--sec': C_MAC }}>
            <SynthBrowser cat={props.cat} current={pr.presetName()} load={pr.browseLoad} close={() => {}} embedded />
          </section>
          <div class="hyb-mid">
            <SourcePicker ctx={ctx} hc={props.hc} play />
            <section class="fsec hyb-sculpt" style={{ '--sec': C_SCULPT }}>
              <header class="fsec-hd"><span class="fsec-t">{t('b.hx.sculpt')}</span><VoiceMode ctx={ctx} /></header>
              <div class="fknobs fknobs-4">
                <K ctx={ctx} id="hy_tone" label={t('b.hx.tone')} color={C_SCULPT} size="lg" hint={t('b.hx.toneTip')} />
                <K ctx={ctx} id="hy_space" label={t('b.hx.space')} color={C_SCULPT} size="lg" hint={t('b.hx.spaceTip')} />
                <K ctx={ctx} id="hy_env" label={t('b.hx.env')} color={C_SCULPT} size="lg" hint={t('b.hx.envTip')} />
                <K ctx={ctx} id="hy_balance" label={t('b.hx.balance')} color={C_SCULPT} size="lg" hint={t('b.hx.balanceTip')} />
              </div>
            </section>
          </div>
          <div class="hyb-perf">
            <XyPad ctx={ctx} ch={ch} />
            <Macros ctx={ctx} ch={ch} />
          </div>
        </div>
      </Show>
    </div>
  );
}

// ------------------------------------------------------------------ macros

/** The name Macro `n` shows: the channel's, else "Macro n" in the interface's language. */
const macroLabel = (c: HyCh, n: number) => c.hybrid.macros?.[n - 1]?.trim() || t('b.hx.macroN', { n });

/** Where the matrix sends Macro `n` (matrix source 8 + n), by destination name. */
function macroTargets(c: Ctx, n: number): string[] {
  const out: string[] = [];
  for (let s = 1; s <= 8; s++) {
    if (Math.round(c.v(`m${s}_src`)) !== 8 + n || c.v(`m${s}_amt`) === 0) continue;
    const name = c.def(`m${s}_dst`)?.options?.[Math.round(c.v(`m${s}_dst`))];
    if (name && !out.includes(tName(name))) out.push(tName(name));
  }
  return out;
}

function Macros(props: { ctx: Ctx; ch: () => HyCh }) {
  return (
    <section class="fsec hyb-macros" style={{ '--sec': C_MAC }}>
      <header class="fsec-hd"><span class="fsec-t">{t('b.hx.macros')}</span></header>
      <div class="fknobs fknobs-4">
        <For each={[1, 2, 3, 4]}>{n => <MacroKnob ctx={props.ctx} ch={props.ch} n={n} />}</For>
      </div>
    </section>
  );
}

/** One macro: a big knob under its name; double-click the name to rename it (an undo step). */
function MacroKnob(props: { ctx: Ctx; ch: () => HyCh; n: number }) {
  const [editing, setEditing] = createSignal(false);
  const name = () => macroLabel(props.ch(), props.n);
  const targets = () => macroTargets(props.ctx, props.n);
  let input: HTMLInputElement | undefined;
  const rename = (to: string) => {
    setEditing(false);
    const c = props.ch(), next = withMacroName(c.hybrid, props.n, to);
    if (JSON.stringify(next) === JSON.stringify(c.hybrid.macros ?? [])) return;
    commit([chanOp(c, { hybrid: plain({ ...c.hybrid, macros: next }) } as Partial<Channel>)], t('b.hx.macroRenameUndo'));
    say(t('b.hx.macroRenamed', { n: props.n, name: macroLabel(props.ch(), props.n) }));
  };
  const start = () => { setEditing(true); queueMicrotask(() => { input?.focus(); input?.select(); }); };
  return (
    <div class={['hyb-macro', { free: !targets().length }]} data-macro={props.n}
      onDblClick={e => { if ((e.target as HTMLElement).closest('.lab')) start(); }}>
      <K ctx={props.ctx} id={`macro${props.n}`} label={name()} color={C_MAC} size="lg"
        hint={(targets().length ? t('b.hx.macroTo', { list: targets().join(', ') }) : t('b.hx.macroFree')) + '\n' + t('b.hx.macroRename')} />
      <Show when={editing()}>
        <input title={t('u.nameField')} ref={el => { input = el; }} class="hyb-mname" maxlength={HYBRID_MACRO_MAX} value={name()} aria-label={t('b.hx.macroRenameUndo')} spellcheck={false}
          onKeyDown={e => {
            e.stopPropagation();
            if (e.key === 'Enter') { e.preventDefault(); rename(e.currentTarget.value); }
            else if (e.key === 'Escape') { e.preventDefault(); setEditing(false); }
          }}
          onBlur={e => { if (editing()) rename(e.currentTarget.value); }} />
      </Show>
    </div>
  );
}

/**
 * The XY pad: X is Macro 1, Y is Macro 2 — the same values as their knobs, no mapping of its
 * own. A drag is one undo step (or, while automation records, one take of both); a double click
 * puts both back to their defaults.
 */
function XyPad(props: { ctx: Ctx; ch: () => HyCh }) {
  const c = props.ctx;
  const d1 = () => c.def('macro1')!, d2 = () => c.def('macro2')!;
  const x = () => pNorm(d1(), c.v('macro1')), y = () => pNorm(d2(), c.v('macro2'));
  const n1 = () => macroLabel(props.ch(), 1), n2 = () => macroLabel(props.ch(), 2);
  const label = () => `${n1()} / ${n2()}`;
  const tell = () => say(`${n1()} ${pFmt(d1(), c.v('macro1'))} · ${n2()} ${pFmt(d2(), c.v('macro2'))}`);
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = (e.currentTarget as HTMLElement).querySelector('.hyb-xy-in') ?? (e.currentTarget as HTMLElement), r = el.getBoundingClientRect();
    if (e.detail === 2 || e.altKey) { c.setMany({ macro1: d1().def, macro2: d2().def }, label()); tell(); return; }
    const t1 = c.target('macro1'), t2 = c.target('macro2');
    const caps = captureArmed() ? capturePair(label(), t1, t2, T.curve) : null;
    if (!caps) { noteManualTweak(t1); noteManualTweak(t2); }
    const g = caps ? null : new Gesture(label());
    const at = (cx: number, cy: number) => {
      const nx = Math.max(0, Math.min(1, (cx - r.left) / r.width)), ny = Math.max(0, Math.min(1, 1 - (cy - r.top) / r.height));
      if (caps) { caps[0].move(nx); caps[1].move(ny); }
      else {
        let next: Channel = c.ch();
        next = withSynthParam(c.cat, next, 'macro1', clampSynth(d1(), pVal(d1(), nx)));
        next = withSynthParam(c.cat, next, 'macro2', clampSynth(d2(), pVal(d2(), ny)));
        g!.update([chanOp(next)]);
      }
      tell();
    };
    at(e.clientX, e.clientY);
    track(ev => at(ev.clientX, ev.clientY), () => { caps?.forEach(k => k.end()); g?.end(); }, 'grabbing');
  };
  return (
    <section class="fsec hyb-xysec" style={{ '--sec': C_MAC }}>
      <header class="fsec-hd"><span class="fsec-t">XY</span></header>
      <div class="hyb-xy flcd" role="group" aria-label={t('b.hx.xyLabel', { x: n1(), y: n2() })} title={t('b.hx.xyTip', { x: n1(), y: n2() })}
        onPointerDown={down} onContextMenu={e => e.preventDefault()}>
        <div class="hyb-xy-in">
          <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
            <For each={[0, 25, 50, 75, 100]}>{g => <><line x1={g} y1="0" x2={g} y2="100" class="grid" /><line x1="0" y1={g} x2="100" y2={g} class="grid" /></>}</For>
            <line x1={x() * 100} y1="0" x2={x() * 100} y2="100" class="cross" />
            <line x1="0" y1={(1 - y()) * 100} x2="100" y2={(1 - y()) * 100} class="cross" />
          </svg>
          <span class="hyb-xy-dot" style={{ left: x() * 100 + '%', top: (1 - y()) * 100 + '%' }} />
        </div>
        <span class="hyb-xy-ax x ell">{n1()} {pFmt(d1(), c.v('macro1'))}</span>
        <span class="hyb-xy-ax y ell">{n2()} {pFmt(d2(), c.v('macro2'))}</span>
      </div>
    </section>
  );
}

// ------------------------------------------------------------------ the sound source

/**
 * What the sample layer plays: one of StinStudio Instruments (a kit that is not on this computer
 * downloads from here; until then only the synth sounds), a built-in texture, or the user's own
 * recording (a file picked here or dropped from the Browser onto the window, or audio already in
 * the project).
 */
function SourcePicker(props: { ctx: Ctx; hc: HybridCatalog; play?: boolean }) {
  const [expanded, setExpanded] = createSignal(!props.play);
  let trigger: HTMLButtonElement | undefined;
  const ch = () => props.ctx.ch() as HyCh;
  const h = () => ch().hybrid;
  const kind = (): SrcTab => (h().sample != null ? 'own' : h().instrument.startsWith(HYBRID_TEX) ? 'tex' : 'inst');
  const [tab, setTab] = createSignal<SrcTab>(kind());
  // a preset or an undo that changes the source shows its tab
  watch(kind, k => setTab(k), { defer: true });

  const [st, setSt] = createSignal<KeysStatus | null>(null);
  const [dl, setDl] = createSignal<{ kit: string; p: number } | null>(null);
  const [err, setErr] = createSignal<string | null>(null);
  const [dlErr, setDlErr] = createSignal<string | null>(null);
  const refresh = () => void be().keysStatus().then(s => { setErr(null); setSt(s); }).catch(e => setErr(String(e)));
  const all = () => st()?.instruments ?? [];
  const curInst = () => (kind() === 'inst' ? all().find(i => i.id === h().instrument) ?? null : null);
  const busy = () => { const d = dl(), i = curInst(); return d && i && d.kit === i.kit ? d.p : null; };
  onMount(() => {
    refresh();
    const offs = [
      be().on('keys-status', setSt),
      be().on('library-progress', p => {
        if (dl()?.kit !== p.id) return;
        if (p.error) { setDl(null); setDlErr(p.error); } else if (p.total) setDl({ kit: p.id, p: p.done / p.total });
      }),
    ];
    onCleanup(() => offs.forEach(o => void o.then(un => un())));
  });
  watch(() => h().instrument, () => { setDlErr(null); refresh(); }, { defer: true });
  const download = async () => {
    const i = curInst(); if (!i || dl() != null) return;
    setErr(null); setDlErr(null); setDl({ kit: i.kit, p: 0 });
    try { await be().libraryInstall(i.kit); say(t('b.kp.downloaded', { name: i.name })); }
    catch (e) { setDlErr(String(e)); }
    finally { setDl(null); refresh(); }
  };
  const retry = () => { setErr(null); void be().keysRetry(h().instrument).then(setSt).catch(e => setErr(String(e))); };

  const now = () => hybridLayerName(h(), S.project.sources, props.hc);
  const nowKind = () => t(kind() === 'own' ? 'b.hx.src.own' : kind() === 'tex' ? 'b.hx.src.texOne' : 'b.hx.src.instOne');
  const texTip = (x: { group: string; held: boolean; pitched: boolean }) =>
    [tName(x.group), t(x.held ? 'b.hx.tex.held' : 'b.hx.tex.oneShot'), x.pitched ? '' : t('b.hx.tex.unpitched')].filter(Boolean).join(' · ');
  const tabs: [SrcTab, string][] = [['inst', 'b.hx.src.inst'], ['tex', 'b.hx.src.tex'], ['own', 'b.hx.src.own']];
  // the playing source in view when its tab shows (a list longer than the box)
  let body: HTMLDivElement | undefined;
  effect(() => { expanded(); tab(); h().instrument; h().sample; all(); queueMicrotask(() => { const on = body?.querySelector<HTMLElement>('.hyb-chip.on'); if (on && body) body.scrollTop = Math.max(0, on.offsetTop - 30); }); });
  const ownMissing = () => (h().sample != null ? S.missing[String(h().sample)] : undefined);
  return (
    <section class="fsec hyb-src" style={{ '--sec': C_SRC }}
      onKeyDown={e => {
        if (props.play && expanded() && e.key === 'Escape') {
          e.stopPropagation();
          setExpanded(false);
          trigger?.focus();
        }
      }}>
      <header class="fsec-hd">
        <span class="fsec-t">{t('b.hx.src')}</span>
        <Show when={props.play} fallback={<span class="hyb-src-now ell" title={now()}>{now()}</span>}>
          <button ref={el => { trigger = el; }} class="hyb-toggle" aria-expanded={expanded() ? 'true' : 'false'}
            title={nowKind() + ': ' + now()} onClick={() => setExpanded(!expanded())}>
            <span class="hyb-src-now ell">{now()}</span>
            <DropdownArrow />
          </button>
          <Choice ctx={props.ctx} id="smp_play" title={t('b.hx.playTip')} labels={[t('b.hx.play.sample'), t('b.hx.play.grain')]} />
        </Show>
      </header>
      <Show when={expanded()} fallback={<LayerDisplay ctx={props.ctx} />}>
        <div class="hyb-tabs" role="tablist" aria-label={t('b.hx.src')}>
          <For each={tabs}>{([id, k]) => (
            <button title={t('u.hybridSrc')} role="tab" aria-selected={tab() === id ? 'true' : 'false'} class={{ on: tab() === id, cur: kind() === id }} data-src-tab={id} onClick={() => setTab(id)}>
              {t(k as 'b.hx.src.inst')}
            </button>
          )}</For>
        </div>
        <div class="hyb-src-body" ref={el => { body = el; }}>
          <Show when={tab() === 'inst'}>
            <div class="hyb-chips" role="listbox" aria-label={t('b.hx.src.inst')}>
              <For each={all().length ? all() : []} fallback={<span class="hyb-hint"><DemoMessage text={err() ?? t('b.hy.loading')} /></span>}>{i => (
                <button role="option" aria-selected={kind() === 'inst' && h().instrument === i.id ? 'true' : 'false'} class={['hyb-chip', { on: kind() === 'inst' && h().instrument === i.id }]}
                  data-inst={i.id} title={i.installed ? i.description : t('b.hx.inst.notHere', { mb: Math.max(1, Math.round(i.bytes / 1e6)) })}
                  onClick={() => hybridInstrument(ch(), i.id)}>
                  <span class="ell">{i.name}</span><Show when={!i.installed}><span class="dl" aria-hidden="true">↓</span></Show>
                </button>
              )}</For>
            </div>
          </Show>
          <Show when={tab() === 'tex'}>
            <div class="hyb-texgroups">
              <For each={props.hc.textureGroups}>{g => (
                <div class="hyb-texg">
                  <span class="hyb-texg-t">{tName(g)}</span>
                  <div class="hyb-chips">
                    <For each={props.hc.textures.filter(x => x.group === g)}>{x => {
                      const id = HYBRID_TEX + x.id;
                      const on = () => kind() === 'tex' && h().instrument === id;
                      return (
                        <button class={['hyb-chip', { on: on(), shot: !x.held }]} data-tex={x.id} aria-pressed={on() ? 'true' : 'false'} title={texTip(x)}
                          onClick={() => hybridInstrument(ch(), id)}>
                          <span class="ell">{x.name}</span><Show when={!x.held}><span class="dl" aria-hidden="true">•</span></Show>
                        </button>
                      );
                    }}</For>
                  </div>
                </div>
              )}</For>
            </div>
          </Show>
          <Show when={tab() === 'own'}>
            <div class="hyb-own">
              <div class="hyb-own-act">
                <button title={t('u.hybridSrc')} class="smallbtn" data-choose-file onClick={() => void hybridSampleFile(ch())}>{t('b.hx.src.choose')}</button>
                <span class="hyb-hint">{t('b.hx.src.drop')}</span>
              </div>
              <Show when={ownMissing()}>{m => <span class="hyb-warn">{t('b.hx.src.ownMissing', { why: m() })}</span>}</Show>
              <Show when={S.project.sources.length} fallback={<span class="hyb-hint">{t('b.hx.src.noAudio')}</span>}>
                <span class="hyb-texg-t">{t('b.hx.src.project')}</span>
                <div class="hyb-chips">
                  <For each={S.project.sources}>{s => (
                    <button class={['hyb-chip', { on: h().sample === s.id }]} data-source={s.id} aria-pressed={h().sample === s.id ? 'true' : 'false'} title={s.path}
                      onClick={() => hybridSampleSource(ch(), s.id)}>
                      <span class="ell">{s.name}</span>
                    </button>
                  )}</For>
                </div>
              </Show>
            </div>
          </Show>
        </div>
      </Show>
      {/* the instrument's state on this computer: one click from its download */}
      <Show when={kind() === 'inst' && curInst()}>{i => (
        <div class="hyb-src-state">
          <Show when={busy() != null}><span>{t('b.hy.downloading', { pct: Math.round(busy()! * 100) })}</span></Show>
          <Show when={busy() == null && !i().installed}>
            <span class="hyb-warn">{t('b.hy.missing')}</span>
            <button title={t('u.download')} class="smallbtn" disabled={dl() != null} onClick={download}>{t('b.hy.download', { mb: Math.max(1, Math.round(i().bytes / 1e6)) })}</button>
          </Show>
          <Show when={busy() == null && i().installed && i().state === 'loading'}><span>{t('b.hy.loading')}</span></Show>
          <Show when={busy() == null && i().state === 'error'}>
            <span class="hyb-warn"><DemoMessage text={i().error ?? t('b.hy.failed')} /></span>
            <button title={t('u.retry')} class="smallbtn" onClick={retry}>{t('b.kp.retry')}</button>
          </Show>
        </div>
      )}</Show>
      <Show when={dlErr()}>{m => <div class="hyb-src-state"><span class="hyb-warn"><DemoMessage text={m()} /></span></div>}</Show>
    </section>
  );
}

// ------------------------------------------------------------------ the display

/** A grain window at phase `ph` 0..1 for Window `shape` 0..1 (mirrors `voice::window`: a narrow
 *  Gaussian into a Hann below the middle, the Hann opening into a flat top above). */
export function grainWindow(ph: number, shape: number): number {
  const hann = (u: number) => 0.5 - 0.5 * Math.cos(2 * Math.PI * Math.max(0, Math.min(1, u)));
  const gauss = (u: number) => Math.exp(-0.5 * ((u - 0.5) / 0.15) ** 2);
  if (shape <= 0.5) { const hv = hann(ph), g = gauss(ph); return g + (hv - g) * shape * 2; }
  const flat = (shape - 0.5) * 1.7, taper = (1 - flat) * 0.5;
  const u = ph < taper ? (ph / taper) * 0.5 : ph > 1 - taper ? 0.5 + ((ph - (1 - taper)) / taper) * 0.5 : 0.5;
  return hann(u);
}

/** Pitch scatter snapped like the engine (`voice::snap`): free, octaves, fifths and octaves, semitones. */
export function snapScatter(s: number, steps: number): number {
  if (steps === 1) return Math.round(s / 12) * 12;
  if (steps === 2) { const a = Math.abs(s); return [0, 7, 12, 19, 24].reduce((b, x) => (Math.abs(x - a) < Math.abs(b - a) ? x : b), 0) * Math.sign(s); }
  if (steps === 3) return Math.round(s);
  return s;
}

/**
 * The layer's display. Granular: where in the recording the playhead starts and which way and how
 * fast it scans (or that it is frozen), how far grains spray from it, and half a second of the
 * grain stream: each grain's window (its shape and size), how many there are a second, how their
 * timing and pitch scatter and how many play backwards. Sample: the start offset into each
 * recording, the oscillators' fade-in, and where the layer goes (the synth's filter, or its own).
 * There is no waveform: the panel has no access to the recording's samples.
 */
function LayerDisplay(props: { ctx: Ctx }) {
  const c = props.ctx;
  const grain = () => Math.round(c.v('smp_play')) === 1;
  let cv!: HTMLCanvasElement;
  const ids = ['smp_play', 'smp_route', 'smp_start', 'smp_oscfade', 'lf_type', 'lf_cutoff', 'gr_pos', 'gr_scan', 'gr_freeze', 'gr_size', 'gr_density', 'gr_spray', 'gr_jitter', 'gr_pitch', 'gr_steps', 'gr_reverse', 'gr_shape'];
  const paint = () => {
    const w = cv.clientWidth, hh = cv.clientHeight; if (!w || !hh) return;
    const dpr = window.devicePixelRatio || 1;
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(hh * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(hh * dpr); }
    const g = cv.getContext('2d'); if (!g) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, hh);
    const css = getComputedStyle(cv), col = (k: string) => css.getPropertyValue(k).trim();
    const C = { bg: col('--face-lcd'), ink: col('--face-lcd-ink'), hi: col('--face-lcd-hi'), dim: col('--face-lcd-dim'), grid: col('--face-lcd-grid'), alt: col('--hy-macro') };
    g.fillStyle = C.bg; g.fillRect(0, 0, w, hh);
    g.font = font('11px'); g.lineJoin = g.lineCap = 'round';
    if (grain()) drawGrains(g, w, hh, c, C); else drawSample(g, w, hh, c, C);
  };
  onMount(() => { const ro = new ResizeObserver(paint); ro.observe(cv); onCleanup(() => ro.disconnect()); });
  effect(() => { for (const id of ids) c.v(id); themeVersion(); paint(); });

  // drag: Granular moves the position, Sample the start offset (one undo step; double click resets)
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const id = grain() ? 'gr_pos' : 'smp_start', d = c.def(id); if (!d) return;
    const r = cv.getBoundingClientRect();
    if (e.detail === 2 || e.altKey) { c.set(id, d.def); return; }
    const span = sampleSpan(c);
    const tw = autoTweak(c.target(id), tName(d.label), n => [chanOp(withSynthParam(c.cat, c.ch(), id, pVal(d, n)))], { color: T.curve });
    const at = (cx: number) => {
      const nx = Math.max(0, Math.min(1, (cx - r.left - PAD) / Math.max(1, r.width - 2 * PAD)));
      const v = clampSynth(d, grain() ? nx * 100 : Math.round(nx * span));
      tw.move(pNorm(d, v));
      say(`${tName(d.label)} ${pFmt(d, v)}`);
    };
    at(e.clientX);
    track(ev => at(ev.clientX), () => tw.end(), 'grabbing');
  };
  const tip = () => t(grain() ? 'b.hx.disp.grainTip' : 'b.hx.disp.sampleTip');
  return (
    <>
      <div class="flcd hyb-disp" title={tip()}>
        <canvas ref={cv} role="img" aria-label={t('b.hx.disp.label')} onPointerDown={down} />
      </div>
      <Show when={!grain()}>
        <AdsrPlot ctx={c} k={Math.round(c.v('smp_route')) === 1 ? 'la' : 'amp'} />
      </Show>
    </>
  );
}

const PAD = 10;
/** The Sample display's time axis (ms): the start offset and the fade-in, with room after. */
const sampleSpan = (c: Ctx) => Math.max(600, Math.ceil(Math.max(c.v('smp_start'), c.v('smp_oscfade')) * 1.25 / 100) * 100);

type Pal = { bg: string; ink: string; hi: string; dim: string; grid: string; alt: string };

function drawGrains(g: CanvasRenderingContext2D, w: number, h: number, c: Ctx, C: Pal) {
  const pos = c.v('gr_pos') / 100, scan = c.v('gr_scan'), frozen = Math.round(c.v('gr_freeze')) === 1;
  const size = c.v('gr_size'), dens = c.v('gr_density'), spray = (c.v('gr_spray') / 100) ** 2 * 0.5 * 1000;
  const jit = c.v('gr_jitter') / 100, pitch = c.v('gr_pitch'), steps = Math.round(c.v('gr_steps')), rev = c.v('gr_reverse') / 100, shape = c.v('gr_shape') / 100;
  const x0 = PAD, x1 = w - PAD, W = x1 - x0;
  // lane 1: the recording, its start position and the scan
  const ly = 22, lh = 16;
  g.fillStyle = C.dim; g.fillText(t('b.hx.disp.recording'), x0, 12);
  g.fillStyle = C.grid; g.fillRect(x0, ly, W, lh);
  const px = x0 + pos * W;
  g.strokeStyle = C.hi; g.lineWidth = 2; g.beginPath(); g.moveTo(px, ly - 4); g.lineTo(px, ly + lh + 4); g.stroke();
  // scan: an arrow from the playhead, as long as the speed (200 % = a quarter of the lane)
  const right = `${t('b.hx.disp.pos')} ${Math.round(pos * 100)} %`;
  if (frozen || Math.abs(scan) < 0.5) {
    g.fillStyle = C.ink; g.fillText(frozen ? t('b.hx.disp.frozen') : t('b.hx.disp.still'), Math.min(px + 6, x1 - 60), ly + lh - 4);
  } else {
    const len = (Math.abs(scan) / 200) * W * 0.25, dir = Math.sign(scan), ay = ly + lh / 2;
    g.strokeStyle = C.ink; g.lineWidth = 2; g.beginPath(); g.moveTo(px, ay); g.lineTo(px + dir * len, ay); g.stroke();
    g.fillStyle = C.ink; g.beginPath(); g.moveTo(px + dir * (len + 6), ay); g.lineTo(px + dir * len, ay - 4); g.lineTo(px + dir * len, ay + 4); g.closePath(); g.fill();
  }
  g.fillStyle = C.hi; const rt = `${right} · ${frozen ? t('b.hx.disp.frozen') : t('b.hx.disp.scan', { pct: Math.round(scan) })} · ${t('b.hx.disp.spray', { ms: Math.round(spray) })}`;
  const room = Math.max(1, W - g.measureText(t('b.hx.disp.recording')).width - 10);
  g.fillText(rt, x1 - Math.min(room, g.measureText(rt).width), 12, room);
  // lane 2: half a second of grains (time →), each window's height and shape, raised by its pitch
  const top = ly + lh + 18, bot = h - 16, mid = pitch > 0 ? (top + bot) / 2 : bot - 5, half = mid - top;
  const span = 500, tx = (ms: number) => x0 + (ms / span) * W;
  g.fillStyle = C.dim; g.fillText(t('b.hx.disp.stream'), x0, top - 5);
  g.strokeStyle = C.grid; g.lineWidth = 1; g.beginPath();
  for (let ms = 0; ms <= span; ms += 100) { const x = Math.round(tx(ms)) + 0.5; g.moveTo(x, top); g.lineTo(x, bot); }
  g.moveTo(x0, Math.round(mid) + 0.5); g.lineTo(x1, Math.round(mid) + 0.5); g.stroke();
  let seed = 0x2545f491;
  const rnd = () => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return ((seed >>> 0) / 0xffffffff) * 2 - 1; };
  let at = 0, n = 0;
  g.save(); g.beginPath(); g.rect(x0, top - 2, W, bot - top + 4); g.clip();
  while (at < span && n < 400) {
    const st = snapScatter(pitch * rnd(), steps), back = rnd() * 0.5 + 0.5 < rev;
    const yOff = pitch > 0 ? -(st / 24) * half * 0.45 : 0, amp = half * (pitch > 0 ? 0.55 : 0.9);
    g.beginPath();
    for (let i = 0; i <= 24; i++) {
      const ph = i / 24, x = tx(at + ph * size), y = mid + yOff - grainWindow(ph, shape) * amp;
      i ? g.lineTo(x, y) : g.moveTo(x, y);
    }
    const color = back ? C.alt : C.ink;
    g.fillStyle = skin(color); g.globalAlpha = 0.14; g.fill();
    g.strokeStyle = skin(color); g.globalAlpha = 0.9; g.lineWidth = 1.4; g.stroke(); g.globalAlpha = 1;
    at += (1000 / dens) * (1 + jit * 0.9 * rnd()); n++;
  }
  g.restore();
  const overlap = (size * dens) / 1000;
  const meta = t('b.hx.disp.grains', { size: Math.round(size), n: dens >= 10 ? Math.round(dens) : dens.toFixed(1), o: overlap.toFixed(1) }) + (rev > 0 ? ' · ' + t('b.hx.disp.reverse', { pct: Math.round(rev * 100) }) : '');
  g.fillStyle = C.hi; g.fillText(meta, x0, h - 4, W);
}

function drawSample(g: CanvasRenderingContext2D, w: number, h: number, c: Ctx, C: Pal) {
  const start = c.v('smp_start'), fade = c.v('smp_oscfade'), own = Math.round(c.v('smp_route')) === 1;
  const span = sampleSpan(c), x0 = PAD, x1 = w - PAD, W = x1 - x0, tx = (ms: number) => x0 + (ms / span) * W;
  const ticks = (top: number, bot: number) => {
    g.strokeStyle = C.grid; g.lineWidth = 1; g.beginPath();
    for (let ms = 0; ms <= span; ms += 100) { const x = Math.round(tx(ms)) + 0.5; g.moveTo(x, top); g.lineTo(x, bot); }
    g.stroke();
  };
  // lane 1: each recording, and the start of it the layer skips (its attack)
  const ly = 20, lh = 14;
  g.fillStyle = C.dim; g.fillText(t('b.hx.disp.recording'), x0, 12);
  g.fillStyle = C.grid; g.fillRect(x0, ly, W, lh);
  g.globalAlpha = 0.5; g.fillStyle = C.ink; g.fillRect(tx(start), ly, x1 - tx(start), lh); g.globalAlpha = 1;
  g.strokeStyle = C.hi; g.lineWidth = 2; g.beginPath(); g.moveTo(tx(start), ly - 4); g.lineTo(tx(start), ly + lh + 4); g.stroke();
  g.fillStyle = C.hi; const lab = t('b.hx.disp.start', { ms: Math.round(start) });
  g.fillText(lab, Math.max(x0 + 80, x1 - g.measureText(lab).width), 12);
  // lane 2: after the key goes down, the layer at once and the oscillators fading in
  const top = ly + lh + 22, bot = h - 22;
  g.fillStyle = C.dim; g.fillText(t('b.hx.disp.afterKey'), x0, top - 6);
  ticks(top, bot);
  const full = top + 4;
  g.strokeStyle = C.ink; g.lineWidth = 2; g.beginPath(); g.moveTo(x0, full); g.lineTo(x1, full); g.stroke();
  g.strokeStyle = C.alt; g.setLineDash([4, 3]); g.beginPath(); g.moveTo(x0, bot);
  g.lineTo(tx(Math.min(fade, span)), full + 3); g.lineTo(x1, full + 3); g.stroke(); g.setLineDash([]);
  g.fillStyle = C.hi; const fl = t('b.hx.disp.fade', { ms: Math.round(fade) });
  g.fillText(fl, Math.max(x0 + 80, x1 - g.measureText(fl).width), top - 6);
  // legend and route
  const lf = c.def('lf_type')?.options?.[Math.round(c.v('lf_type'))] ?? '';
  const fc = c.def('lf_cutoff');
  const route = own
    ? t('b.hx.disp.routeOwn', { filter: Math.round(c.v('lf_type')) === 0 ? t('b.hx.disp.noFilter') : `${lf} ${fc ? pFmt(fc, c.v('lf_cutoff')) : ''}`.trim() })
    : t('b.hx.disp.routeSynth');
  let x = x0;
  const key = (color: string, mark: string, text: string) => { g.fillStyle = skin(color); g.fillText(mark, x, h - 6); x += g.measureText(mark).width + 4; g.fillStyle = C.hi; g.fillText(text, x, h - 6); x += g.measureText(text).width + 12; };
  key(C.ink, '━', t('b.hx.disp.layer'));
  key(C.alt, '┅', t('b.hx.disp.osc'));
  g.fillStyle = C.ink; g.fillText(route, Math.max(x, x1 - g.measureText(route).width), h - 6, Math.max(1, x1 - x));
}

// ------------------------------------------------------------------ the Edit view

/** A section that only matters in another mode: drawn, but greyed out, out of reach, and saying why. */
function Gate(props: { off: boolean; why: string; children: JSX.Element }) {
  let el!: HTMLDivElement;
  effect(() => { el.inert = props.off; });
  return (
    <div ref={el} class={['hyb-gate', { off: props.off }]} aria-disabled={props.off ? 'true' : undefined} data-why={props.off ? props.why : undefined}>
      {props.children}
    </div>
  );
}

function EditView(props: { ctx: Ctx; hc: HybridCatalog }) {
  const c = props.ctx;
  const ch = () => c.ch() as HyCh;
  const own = () => Math.round(c.v('smp_route')) === 1;
  const grains = () => Math.round(c.v('smp_play')) === 1;
  return (
    <div class="hyb-edit">
      <div class="syn-strip hyb-modbar" title={t('b.sp.modDragTip')}>
        <span class="syn-slab">MOD</span>
        <ModChip src={1} label="ENV" color={T.curve} />
        <ModChip src={2} label="LFO 1" color={T.curve} />
        <ModChip src={3} label="LFO 2" color={T.curve} />
        <ModChip src={4} label="VEL" color={T.curve} />
        <For each={[1, 2, 3, 4]}>{n => <span title={macroLabel(ch(), n)}><ModChip src={8 + n} label={'M' + n + ' ' + macroLabel(ch(), n)} color={C_MAC} /></span>}</For>
        <VoiceMode ctx={c} />
      </div>
      <div class="hyb-sides">
        <div class="hyb-side" role="group" aria-label={t('b.hx.synthSide')}>
          <div class="hyb-sgrid">
            <Osc ctx={c} n={1} />
            <Osc ctx={c} n={2} />
            <Card title={t('b.sp.subNoise')} color={T.curve} head={<><Choice ctx={c} id="sub_oct" /><Choice ctx={c} id="noise_mode" select /></>}>
              <div class="syn-kgrid syn-k3">
                <K ctx={c} id="sub_level" label="Sub" color={T.curve} />
                <K ctx={c} id="noise_level" label={t('b.sp.noise')} color={T.curve} />
                <K ctx={c} id="noise_color" label={t('b.sp.colour')} color={T.curve} />
              </div>
            </Card>
            <Card title="Unison" color={T.curve} head={<><Choice ctx={c} id="uni_voices" /><Choice ctx={c} id="an_phase" title={t('b.sp.phaseHint')} /></>}>
              <div class="syn-kgrid syn-k5">
                <K ctx={c} id="uni_detune" label="Detune" color={T.curve} />
                <K ctx={c} id="uni_width" label={t('b.sp.width')} color={T.curve} />
                <K ctx={c} id="uni_blend" label={t('b.sp.blend')} color={T.curve} />
                <K ctx={c} id="an_drift" label={t('b.sp.drift')} color={T.curve} hint={t('b.sp.driftHint')} />
                <K ctx={c} id="an_var" label={t('b.sp.variance')} color={T.curve} hint={t('b.sp.varianceHint')} />
              </div>
            </Card>
            <Card title={t('b.sp.filter')} color={T.curve} head={<><Choice ctx={c} id="flt_model" select title={t('b.sp.model') + ': ' + t('b.sp.modelHint')} /><Choice ctx={c} id="flt_type" select /></>}>
              <FilterPlot ctx={c} />
              <div class="syn-kgrid syn-k6 hyb-fltk">
                <K ctx={c} id="flt_cutoff" label="Cutoff" color={T.curve} />
                <K ctx={c} id="flt_res" label={t('b.hx.resShort')} color={T.curve} hint={t('b.sp.resonance')} />
                <K ctx={c} id="flt_drive" label="Drive" color={T.curve} />
                <K ctx={c} id="flt_env" label={t('b.hx.envShort')} color={T.curve} hint={t('b.sp.envelope')} />
                <K ctx={c} id="flt_key" label="Key" color={T.curve} />
                <K ctx={c} id="flt_hpf" label={t('b.sp.hpf')} color={T.curve} hint={t('b.sp.hpfHint')} offAt={20.5} />
              </div>
            </Card>
            <Card title={t('b.hx.ampEnv')} color={T.curve}>
              <AdsrPlot ctx={c} k="amp" />
              <div class="syn-kgrid syn-k4">
                <K ctx={c} id="amp_a" label={t('b.sp.attack')} color={T.curve} />
                <K ctx={c} id="amp_d" label={t('b.sp.decay')} color={T.curve} />
                <K ctx={c} id="amp_s" label={t('b.sp.sustain')} color={T.curve} />
                <K ctx={c} id="amp_r" label={t('b.sp.release')} color={T.curve} />
              </div>
            </Card>
          </div>
        </div>
        <div class="hyb-side" role="group" aria-label={t('b.hx.sampleSide')}>
          <SourcePicker ctx={c} hc={props.hc} />
          <Card title={t('b.hx.layer')} color={C_LAYER} head={<>
            <span title={t('b.hx.routeTip')}><Choice ctx={c} id="smp_route" title={t('b.hx.routeTip')} labels={[t('b.hx.route.synth'), t('b.hx.route.own')]} /></span>
            <span title={t('b.hx.playTip')}><Choice ctx={c} id="smp_play" title={t('b.hx.playTip')} labels={[t('b.hx.play.sample'), t('b.hx.play.grain')]} /></span>
          </>}>
            <div class="syn-kgrid syn-k6">
              <K ctx={c} id="smp_level" label={t('b.hy.level')} color={C_LAYER} hint={t('b.hy.levelHint')} />
              <div class={{ 'syn-off': !own() }} title={own() ? undefined : t('b.hx.panHint')}>
                <K ctx={c} id="smp_pan" label={t('b.sp.pan')} color={C_LAYER} hint={own() ? undefined : t('b.hx.panHint')} />
              </div>
              <K ctx={c} id="smp_coarse" label={t('b.hy.coarse')} color={C_LAYER} />
              <K ctx={c} id="smp_fine" label={t('b.hy.fine')} color={C_LAYER} />
              <K ctx={c} id="smp_start" label={t('b.hy.start')} color={C_LAYER} hint={t('b.hy.startHint')} />
              <K ctx={c} id="smp_oscfade" label={t('b.hy.oscFade')} color={T.curve} hint={t('b.hy.oscFadeHint')} />
            </div>
          </Card>
          <div class="hyb-pair">
            <Gate off={!own()} why={t('b.hx.needOwn')}>
              <Card title={t('b.hx.lfilter')} color={C_LAYER} head={<Show when={!own()} fallback={<Choice ctx={c} id="lf_type" select />}><span class="hyb-need">{t('b.hx.needOwn')}</span></Show>}>
                <div class="syn-kgrid syn-k4">
                  <K ctx={c} id="lf_cutoff" label="Cutoff" color={C_LAYER} />
                  <K ctx={c} id="lf_res" label={t('b.sp.resonance')} color={C_LAYER} />
                  <K ctx={c} id="lf_env" label={t('b.hx.lfEnv')} color={C_LAYER} hint={t('b.hx.lfEnvHint')} />
                  <K ctx={c} id="lf_key" label="Key" color={C_LAYER} />
                </div>
              </Card>
            </Gate>
            <Gate off={!own()} why={t('b.hx.needOwn')}>
              <Card title={t('b.hx.lenv')} color={C_LAYER} head={<Show when={!own()}><span class="hyb-need">{t('b.hx.needOwn')}</span></Show>}>
                <AdsrPlot ctx={c} k="la" />
                <div class="syn-kgrid syn-k4">
                  <K ctx={c} id="la_a" label={t('b.sp.attack')} color={C_LAYER} />
                  <K ctx={c} id="la_d" label={t('b.sp.decay')} color={C_LAYER} />
                  <K ctx={c} id="la_s" label={t('b.sp.sustain')} color={C_LAYER} />
                  <K ctx={c} id="la_r" label={t('b.sp.release')} color={C_LAYER} />
                </div>
              </Card>
            </Gate>
          </div>
          <Gate off={!grains()} why={t('b.hx.needGrain')}>
            <Card title={t('b.hx.granular')} color={C_GRAIN} head={<Show when={!grains()} fallback={<><Choice ctx={c} id="gr_freeze" title={t('b.hx.gr.freezeTip')} labels={[t('b.hx.gr.run'), t('b.hx.gr.freeze')]} /><Choice ctx={c} id="gr_steps" select title={t('b.hx.gr.stepsTip')} /></>}><span class="hyb-need">{t('b.hx.needGrain')}</span></Show>}>
              <div class="syn-kgrid syn-k5">
                <K ctx={c} id="gr_pos" label={t('b.hx.gr.pos')} color={C_GRAIN} />
                <K ctx={c} id="gr_scan" label={t('b.hx.gr.scan')} color={C_GRAIN} hint={t('b.hx.gr.scanTip')} />
                <K ctx={c} id="gr_size" label={t('b.hx.gr.size')} color={C_GRAIN} />
                <K ctx={c} id="gr_density" label={t('b.hx.gr.density')} color={C_GRAIN} />
                <K ctx={c} id="gr_shape" label={t('b.hx.gr.window')} color={C_GRAIN} hint={t('b.hx.gr.windowTip')} />
                <K ctx={c} id="gr_spray" label={t('b.hx.gr.spray')} color={C_GRAIN} hint={t('b.hx.gr.sprayTip')} />
                <K ctx={c} id="gr_jitter" label={t('b.hx.gr.timing')} color={C_GRAIN} />
                <K ctx={c} id="gr_pitch" label={t('b.hx.gr.pitch')} color={C_GRAIN} />
                <K ctx={c} id="gr_reverse" label={t('b.hx.gr.reverse')} color={C_GRAIN} />
                <K ctx={c} id="gr_spread" label={t('b.hx.gr.spread')} color={C_GRAIN} />
              </div>
            </Card>
          </Gate>
        </div>
      </div>
      <ModTab ctx={c} />
      <FxTab ctx={c} />
      <div class="syn-grid hyb-arp">
        <div class={['syn-arpbar fsec', { dim: Math.round(c.v('arp_mode')) === 0 }]} style={{ '--sec': T.curve }}>
          <div class="syn-arp-hd">
            <span class="fsec-hd">ARP</span>
            <Choice ctx={c} id="arp_mode" />
          </div>
          <div class="syn-arp-ctl">
            <span class="syn-slab">{t('b.sp.rate')}</span>
            <Choice ctx={c} id="arp_rate" select />
            <span class="syn-slab">{t('b.sp.range')}</span>
            <Choice ctx={c} id="arp_oct" />
            <div class="syn-arp-gate">
              <K ctx={c} id="arp_gate" label={t('b.sp.gate')} color={T.curve} size="sm" />
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

