// The guided start's screens (state/guide.ts): the genre picker, then one editor at a time
// — the real Channel Rack, Piano roll and Playlist — under a bar of the four steps, with a
// card that says what to do next and ticks it off as the project changes.
import { For, Show, createMemo } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { NOTE_NAMES } from '../lib/pitch';
import { keyName, songKey } from '../state/songKey';
import { notify } from '../state/notice';
import { Icon } from '../ui/icons';
import { play, projectNew } from '../state/actions';
import { setU, U } from '../state/ui';
import { S } from '../state/store';
import { G, GUIDE_STAGES, backingNames, closeGuide, melodyLimits, guideHeard, goStage, guideBackToPicker, guideClear, guideFill, guidePlay, guideStart, stageDone, tasks, type GuideStage } from '../state/guide';
import { STYLES, starterStyle, type StarterId } from '../state/starter';
import { askChatGPT } from './Ask';
import { PaneBody } from './PatDock';
import { Playlist } from './Playlist';
import { APP_GLYPH } from '../ui/menuIcons';
import factory from '../api/factory.json';
import { watch, createSignal, onMount } from '../lib/reactive';

const openSource = () => void be().openSourceCode().catch(e => notify(t('a.about.sourceFailed', { error: String(e) })));
const discord = () => void be().openDiscord().catch(e => notify(t('a.mn.discordFailed', { error: String(e) })));

/** A miniature of the actual bundled arrangement, measured in beats. */
function DemoArrangement() {
  const song = factory.demo;
  const end = Math.max(...song.clips.map(c => c.start + c.len));
  const rows = song.tracks.slice(0, 10);
  return (
    <svg class="gdemoarr" viewBox={`0 0 ${end} 40`} preserveAspectRatio="none" aria-hidden="true">
      <For each={song.clips.filter(c => c.track < rows.length)}>{c =>
        <rect x={c.start} y={c.track * 4} width={Math.max(.5, c.len - .5)} height="3" rx=".45" fill={rows[c.track].color} />
      }</For>
    </svg>
  );
}

function BeatStrip(props: { id: StarterId }) {
  const voices = starterStyle(props.id).drums;
  return (
    <div class="gstrip" aria-hidden="true">
      <For each={['Kick', 'Snare', 'Hat']}>{kit => {
        const hits = voices.find(v => v.kit === kit)!.steps;
        return <For each={Array.from({ length: 16 }, (_, i) => i)}>{i => <i class={hits.includes(i) ? kit : ''} />}</For>;
      }}</For>
    </div>
  );
}

export function GuidePicker() {
  const [opening, setOpening] = createSignal(false);
  const busy = () => opening() || G.busy;
  const demo = async (listen: boolean) => {
    if (busy()) return;
    setOpening(true);
    try {
      if (!await projectNew(true)) return;
      closeGuide();
      if (listen) await play(0);
    } finally { setOpening(false); }
  };
  const start = async (id: StarterId) => {
    if (await guideStart(id) && G.open && G.stage === 'drums') await play(0);
  };
  return (
    <div class="guide gpick" role="dialog" aria-label={t('g.pick.title')}>
      <main class="gpickbody">
        <section class="gstart">
          <div class="gbrand"><img alt="" src="/favicon.png" width="30" height="30" />StinStudio</div>
          <h1>{t('g.pick.title')}</h1>
          <p class="gsub">{t('g.pick.sub')}</p>
          <div class="gchoices">
            <For each={STYLES}>{s => (
              <button class="glesson" data-testid={`guide-genre-${s.id}`} disabled={busy()} onClick={() => void start(s.id)}>
                <span class="glisten"><Icon d="M6 4l13 8-13 8z" size={17} /></span>
                <span class="gname">{t(`d.starter.${s.id}`)}<small>{s.bpm} BPM · {NOTE_NAMES[s.key]} {t(s.scale === 2 ? 'g.minor' : 'g.major')}</small></span>
                <BeatStrip id={s.id} />
                <span class="gopen">{t('g.pick.start')} <Icon d="M5 12h14m-6-6 6 6-6 6" size={15} /></span>
              </button>
            )}</For>
          </div>
          <h2 class="galt">{t('g.pick.experienced')}</h2>
          <div class="gchoices">
            <div class="gdemorow">
              <button class="glisten" title={t('g.demoPlay')} aria-label={t('g.demoPlay')} disabled={busy()} onClick={() => void demo(true)}>
                <Icon d="M6 4l13 8-13 8z" size={17} />
              </button>
              <button class="groute" aria-label={t('g.pick.demo')} disabled={busy()} onClick={() => void demo(false)}>
                <span class="gname">{t('g.pick.demo')}<small>{factory.demo.meta.title} · {factory.demo.bpm} BPM</small></span>
                <DemoArrangement />
                <Icon d="M5 12h14m-6-6 6 6-6 6" size={16} />
              </button>
            </div>
            <button class="gstudio" disabled={busy()} onClick={closeGuide}>
              <span class="glisten"><Icon d="M3 4h18v16H3z M8 4v16m0-6h13" size={17} /></span>
              {t('g.full')} <Icon d="M5 12h14m-6-6 6 6-6 6" size={16} />
            </button>
          </div>
          <div class="ghelp">
            <Show when={busy()}><span role="status">{t('g.pick.loading')}</span></Show>
            <span class="gspacer" />
            <HelpButtons />
            <button class="smallbtn" title={t('a.about.sourceTip')} onClick={openSource}>GitHub</button>
          </div>
        </section>
      </main>
    </div>
  );
}

function HelpButtons() {
  const ask = () => {
    const st = G.stage, cur = st ? tasks(st).find(x => !x.done) : undefined;
    void askChatGPT(st && G.genre
      ? t('g.ask.step', { genre: t(`d.starter.${G.genre}`), step: t(`g.st.${st}`), task: cur?.label ?? t('g.done') })
      : t('d.ask.starter'));
  };
  return (
    <>
      <button class="askbtn" title={t('d.ask.tip')} onClick={ask}>
        <svg width="13" height="13" viewBox={APP_GLYPH.ask.vb} aria-hidden="true"><path d={APP_GLYPH.ask.d} fill="currentColor" /></svg>
        <span>{t('g.askBtn')}</span>
      </button>
      <button class="smallbtn" title={t('d.news.discord.tip')} onClick={discord}>{t('d.news.discord')}</button>
    </>
  );
}

/** The step's editor: the real one, docked into the guide's frame. */
function StageBody(props: { stage: GuideStage }): JSX.Element {
  return (
    <div class={['gwork', props.stage]}>
      <Show when={props.stage === 'drums'}><PaneBody id="rack" /></Show>
      <Show when={props.stage === 'melody'}><PaneBody id="roll" /></Show>
      <Show when={props.stage === 'arrange' || props.stage === 'export'}><Playlist /></Show>
    </div>
  );
}

const FILL = { drums: 'g.fill.drums', arrange: 'g.fill.arrange' } as const;
const NEXT = { melody: 'g.next.melody', arrange: 'g.next.arrange', export: 'g.next.export' } as const;

function Coach(props: { stage: GuideStage }) {
  let heading!: HTMLHeadingElement;
  onMount(() => heading.focus({ preventScroll: true }));
  const list = createMemo(() => tasks(props.stage));
  const current = () => list().find(x => !x.done);
  const done = () => !current();
  const i = () => GUIDE_STAGES.indexOf(props.stage);
  const next = () => GUIDE_STAGES[i() + 1];
  // the melody is the user's own: no fill for it
  const fillable = () => props.stage === 'drums' || props.stage === 'arrange';
  const clearable = () => props.stage === 'drums' || props.stage === 'melody';
  const completed = () => list().filter(x => x.done).length;
  return (
    <aside class="gcoach">
      <div class="gcoachbody">
        <div class="ghead"><h2 ref={heading} tabindex={-1}>{t(`g.st.${props.stage}`)}</h2><span>{completed()} / {list().length}</span></div>
        <progress value={completed()} max={Math.max(1, list().length)} aria-label={t(`g.st.${props.stage}`)} />
        <div class="gprompt" aria-live="polite" aria-atomic="true">
          <Show when={current()}>{task => (
            <p class="gcurrent">{task().label}</p>
          )}</Show>
          <Show when={done()}><p class="gwin">✓ {props.stage === 'export' ? t('g.exported') : t('g.complete')}</p></Show>
          <Show when={!done() && current()?.id !== 'listen'}>
            <p class="ghow">{t(current()?.id === 'breathe' ? 'g.breakTip' : `g.how.${props.stage}`)}</p>
          </Show>
        </div>
        <div class="gtools">
          <Show when={fillable() && !done() && current()?.id !== 'listen' && current()?.id !== '808'}>
            <button class="smallbtn" onClick={() => void guideFill(props.stage)}>{t(FILL[props.stage as 'drums' | 'arrange'])}</button>
          </Show>
        </div>
      </div>
      <details class="gdetails">
        <summary>{t('g.stepsLabel')}</summary>
        <Show when={props.stage === 'melody' && backingNames().length}>
          <p class="gadded">{t('g.added', { names: backingNames().join(', ') })}</p>
        </Show>
        <Show when={props.stage === 'melody' && melodyLimits()}>
          {lim => <p class="glimit">{t('g.limits', { key: keyName(songKey()), bars: lim().bars })}</p>}
        </Show>
        <p class="gwhy">{t(`g.why.${props.stage}`)}</p>
        <ol class="gtasks">
          <For each={list()}>{(x, k) => (
            <li class={['ggoal', { done: x.done, cur: x.id === current()?.id }]}>
              <span>{x.done ? '✓' : k() + 1}</span>{x.label}
            </li>
          )}</For>
        </ol>
        <Show when={clearable()}><button class="smallbtn gclear" onClick={() => void guideClear(props.stage)}>{t('g.clear')}</button></Show>
      </details>
      <div class="gacts">
        <Show when={i() > 0}><button class="smallbtn" onClick={() => goStage(GUIDE_STAGES[i() - 1])}>{t('g.previous')}</button></Show>
        <Show when={next()} fallback={
          <button class="smallbtn primary" onClick={() => G.exported ? closeGuide() : setU('exportOpen', true)}>{G.exported ? t('g.finish') : t('g.exportOpen')}</button>
        }>
          {n => <button class={['smallbtn', { primary: done(), gskip: !done() }]} data-testid="guide-next" onClick={() => goStage(n())}>{done() ? t(NEXT[n() as Exclude<GuideStage, 'drums'>]) : t('g.skip')}</button>}
        </Show>
      </div>
    </aside>
  );
}

export function GuideShell() {
  const stage = () => G.stage!;
  // any way of playing counts for a listening task (Space, the button, the transport)
  watch(() => (U.playing ? S.revision : -1), r => { if (r >= 0) guideHeard(); });
  return (
    <div class="guide gshell">
      <header class="gbar">
        <button class="smallbtn" title={t('g.backTip')} onClick={guideBackToPicker}>‹ {G.genre ? t(`d.starter.${G.genre}`) : ''}</button>
        <nav class="gsteps" aria-label={t('g.stepsLabel')}>
          <For each={GUIDE_STAGES}>{(st, k) => (
            <button class={['gstep', { on: st === stage(), ok: stageDone(st) }]} aria-current={st === stage() ? 'step' : undefined} onClick={() => goStage(st)}>
              {k() + 1}. {t(`g.st.${st}`)}
            </button>
          )}</For>
        </nav>
        <span class="gspacer" />
        <button class={['smallbtn', 'gplay', { primary: !U.playing }]} data-testid="guide-play" title={U.playing ? t('g.stop') : t('g.playTip')} onClick={guidePlay}>
          <Icon d={U.playing ? 'M6 6h12v12H6z' : 'M6 4l13 8-13 8z'} size={15} />
          {U.playing ? t('g.stop') : t('g.play')}
        </button>
        <span class="gbpm" title={t('g.bpmTip')}>{Math.round(S.project.bpm)} BPM</span>
        <span class="gspacer" />
        <HelpButtons />
        <button class="smallbtn" title={t('g.fullTip')} onClick={closeGuide}>{t('g.full')}</button>
      </header>
      <div class="gmain">
        <Show when={stage()} keyed>{st => <Coach stage={st} />}</Show>
        <StageBody stage={stage()} />
      </div>
    </div>
  );
}
