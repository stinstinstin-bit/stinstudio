// The live screen (state/live.ts): made to be read from a step away and hit without looking. A press
// launches on the way down; the only way out is a button held for a second.
import { skin } from '../lib/color';
import { createMemo, For, Show } from 'solid-js';
import { SESSION_TRACKS_MAX, type Scene } from '../api/types';
import { t } from '../lib/i18n';
import { createSignal, onCleanup, onMount } from '../lib/reactive';
import { fmtPos } from '../lib/format';
import * as A from '../state/actions';
import { Gesture } from '../state/edit';
import * as L from '../state/live';
import * as SV from '../state/session';
import { S, srcOf } from '../state/store';
import { songPosition } from '../state/markers';
import { compiledSig } from '../lib/signatures';
import { Sky } from '../ui/Sky';
import { addFrameTask } from '../ui/frameLoop';

const HOLD_MS = 1000;
const tracks = () => S.project.tracks.map((tr, i) => ({ tr, i })).slice(0, SESSION_TRACKS_MAX).filter(x => SV.slots().some(s => s.clip.track === x.i));
const linked = (act: L.LiveAct) => L.padLinks().some(l => l.act === act);
const waits = (act: L.LiveAct) => L.linking()?.act === act;

/** The bar and beat, and four lights that count it, from the engine's clock. */
function Clock() {
  const sigs = createMemo(() => compiledSig(S.project.sigPoints));
  let pos!: HTMLSpanElement, lights!: HTMLDivElement;
  onMount(() => {
    let was = '';
    onCleanup(addFrameTask(() => {
      const b = songPosition(), text = fmtPos(b, sigs()).split(':').slice(0, 2).join(':');
      if (text === was) return;
      was = text; pos.textContent = text;
      const beat = Number(text.split(':')[1]) - 1;
      for (let i = 0; i < lights.children.length; i++) lights.children[i].classList.toggle('on', S.transport.playing && i === beat % lights.children.length);
    }));
  });
  return <div class="livclock"><span ref={pos}>1:1</span><div class="livlights" ref={lights}><i /><i /><i /><i /></div></div>;
}

/** Faster or slower only while it is held, to slide back in time with someone else. */
function Nudge(p: { by: number; label: string; tip: string }) {
  let g: Gesture | null = null, was = 0;
  const down = () => { was = S.project.bpm; g = new Gesture(t('d.live.nudge')); g.update([{ op: 'setBpm', bpm: was * (1 + p.by) }]); };
  const up = () => { if (!g) return; g.update([{ op: 'setBpm', bpm: was }]); g.end(); g = null; };
  onCleanup(up);
  return <button class="livbtn sq" title={p.tip} aria-label={p.tip} onPointerDown={e => { e.currentTarget.setPointerCapture(e.pointerId); down(); }} onPointerUp={up} onPointerCancel={up}>{p.label}</button>;
}

function Leave() {
  const [held, setHeld] = createSignal(false);
  let timer = 0;
  const stop = () => { clearTimeout(timer); setHeld(false); };
  onCleanup(stop);
  return (
    <button class={['livbtn', 'livleave', { held: held() }]} title={t('d.live.leaveTip')} data-live-leave
      onPointerDown={() => { setHeld(true); timer = window.setTimeout(() => { stop(); L.closeLive(); }, HOLD_MS); }} onPointerUp={stop} onPointerLeave={stop} onPointerCancel={stop}>
      {t('d.live.leave')}
    </button>
  );
}

function Row(p: { sc: Scene; n: number }) {
  const act = () => `s:${p.sc.id}` as const;
  const mine = () => SV.slots().filter(s => s.scene === p.sc.id);
  const on = () => mine().length > 0 && mine().every(s => SV.trackState(s.clip.track).clip === s.clip.id);
  const soon = () => mine().some(s => SV.isQueued(s.clip.track, s.clip.id));
  return (
    <>
      <button class={['livscene', { on: on(), soon: soon(), waits: waits(act()), linked: linked(act()) }]} title={t('d.ses.launchSceneTip')} onPointerDown={() => L.doAct(act())} data-live-scene={p.sc.id}>
        <Show when={p.n <= 9}><kbd>{p.n}</kbd></Show><span class="ell">{p.sc.name}</span>
      </button>
      <For each={tracks()}>{x => {
        const slot = () => SV.slotAt(x.i, p.sc.id);
        return (
          <Show when={slot()} fallback={<div class="livnone" />}>{s => {
            const a = () => `c:${s().clip.id}` as const;
            const src = () => srcOf(s().clip) as { name?: string; color?: string } | undefined;
            return (
              <button class={['livclip', { on: SV.trackState(x.i).clip === s().clip.id, soon: SV.isQueued(x.i, s().clip.id), waits: waits(a()), linked: linked(a()) }]}
                style={{ '--c': skin(src()?.color ?? x.tr.color) }} title={t('d.ses.launchTip')} onPointerDown={() => L.doAct(a())} data-live-clip={s().clip.id}>
                <span class="ell">{src()?.name ?? ''}</span>
              </button>
            );
          }}</Show>
        );
      }}</For>
    </>
  );
}

export function LiveScreen() {
  return (
    <Show when={L.live()}>
      <div class="live" role="dialog" aria-modal="true" aria-label={t('d.live.title')} onContextMenu={e => e.preventDefault()}>
        <Sky mode="stage" />
        <div class="livtop">
          <Clock />
          <div class="livbpm"><b>{S.project.bpm.toFixed(1)}</b><small>{t('a.tb.lblTempo')}</small></div>
          <button class="livbtn" title={t('a.tb.tapTip')} onPointerDown={() => L.liveTap()}>TAP</button>
          <Nudge by={-0.03} label="−" tip={t('d.live.slower')} />
          <Nudge by={0.03} label="+" tip={t('d.live.faster')} />
          <span class="grow" />
          <button class={['livbtn', { sel: !!L.linking() }]} title={t('d.live.padsTip')} aria-pressed={L.linking() ? 'true' : 'false'} onClick={() => L.toggleLinking()} data-live-pads>{t('d.live.pads')}</button>
          <Leave />
        </div>
        <Show when={L.linking()}>{l => (
          <div class="livhint" role="status">
            {l().act ? t('d.live.hitPad') : t('d.live.pickFirst')}
            <Show when={L.padLinks().length}><button class="livbtn small" title={t('d.live.forgetTip')} onClick={() => L.forgetPads()}>{t('d.live.forget')}</button></Show>
          </div>
        )}</Show>
        <Show when={SV.scenes().length} fallback={<div class="livempty">{t('d.live.empty')}</div>}>
          <div class="livgrid" style={{ 'grid-template-columns': `minmax(180px, 1.4fr) repeat(${tracks().length}, minmax(96px, 1fr))` }}>
            <div /><For each={tracks()}>{x => <div class="livhead ell">{x.tr.name}</div>}</For>
            <For each={SV.scenes()}>{(sc, i) => <Row sc={sc} n={i() + 1} />}</For>
          </div>
        </Show>
        <div class="livbottom">
          <Show when={!S.transport.playing}><button class="livbtn big go" title={t('d.live.playTip')} onPointerDown={() => void A.play()}>{t('d.live.play')}</button></Show>
          <button class={['livbtn', 'big', { waits: waits('stop'), linked: linked('stop') }]} title={t('d.live.stopTip')} onPointerDown={() => L.doAct('stop')}><kbd>0</kbd>{t('d.live.stop')}</button>
          <span class="grow" />
          <button class={['livbtn', 'big', 'cut', { waits: waits('silence'), linked: linked('silence') }]} title={t('d.live.silenceTip')} onPointerDown={() => L.doAct('silence')}><kbd>Esc</kbd>{t('d.live.silence')}</button>
        </div>
      </div>
    </Show>
  );
}
