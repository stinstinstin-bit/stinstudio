// The native Lyric Tune processor's live meter slots and scale targets, on its main face.
// All changes are the same undoable Fx parameter operations the engine already understands.
import { For, Show } from 'solid-js';
import type { Fx } from '../../api/types';
import { createSignal, onCleanup, onMount } from '../../lib/reactive';
import { hzToMidi, noteName, NOTE_NAMES, scaleMask } from '../../lib/pitch';
import * as A from '../../state/actions';
import { commit } from '../../state/edit';
import { findFx, plain, S } from '../../state/store';
import { onFxFrame } from '../../state/telemetry';
import { U } from '../../state/ui';
import { vocalClips } from './LyricEdit';

type State = 'target' | 'through' | 'removed' | 'outside';
export function tuningMask(params: Record<string, number>, songRoot: number | null | undefined, songScale: number): number {
  const k = Math.round(params['tune.key'] ?? 0);
  const sc = Math.round(params['tune.scale'] ?? 0);
  const root = k > 0 ? k - 1 : songRoot ?? 0;
  const rel = scaleMask(sc > 0 ? sc - 1 : songScale);
  return ((rel << root) | (rel >> (12 - root))) & 0xfff;
}
export function targetState(pc: number, mask: number, removed: number, through: number): State {
  const bit = 1 << pc;
  if (removed & bit) return 'removed';
  if (!(mask & bit)) return 'outside';
  return through & bit ? 'through' : 'target';
}
/** Cycle in-scale targets: tune -> let through -> remove -> tune. Never remove every allowed
 * target; native Lyric otherwise intentionally falls back to chromatic instead of an empty scale. */
export function nextNoteMasks(pc: number, mask: number, removed: number, through: number) {
  const bit = 1 << pc;
  if (!(mask & bit)) return null;
  const state = targetState(pc, mask, removed, through);
  if (state === 'target') return { removed, through: through | bit };
  if (state === 'through') {
    if (!(mask & ~(removed | bit))) return { removed, through: through & ~bit };
    return { removed: removed | bit, through: through & ~bit };
  }
  return { removed: removed & ~bit, through: through & ~bit };
}
const blank = { input: '—', target: '—', output: '—', confidence: 0, correction: '—', targetPC: -1 };
export function pitchReading(m: ArrayLike<number>, ref = 440) {
  if (!(m[0] > 0 && m[1] > 0 && m[2] > 0 && m[3] > 0)) return blank;
  const midi = (hz: number) => hzToMidi(hz * 440 / ref);
  const name = (hz: number) => noteName(midi(hz));
  return { input: name(m[0]), target: name(m[1]), output: name(m[2]), confidence: Math.round(Math.min(1, m[3]) * 100),
    correction: (m[5] >= 0 ? '+' : '') + Math.round(m[5]) + '¢', targetPC: ((Math.round(midi(m[1])) % 12) + 12) % 12 };
}

export function LyricTunePanel(props: { fx: Fx }) {
  const f = () => findFx(props.fx.id)?.f ?? props.fx;
  const mask = () => tuningMask(f().params, S.project.key, S.project.scale ?? 1);
  const removed = () => Math.round(f().params['tune.removed'] ?? 0) & 0xfff;
  const through = () => Math.round(f().params['tune.through'] ?? 0) & 0xfff;
  const setMasks = (m: { removed: number; through: number }) => {
    const x = findFx(props.fx.id)?.f; if (!x) return;
    void commit([A.fxOp({ ...plain(x), params: { ...plain(x.params), 'tune.removed': m.removed, 'tune.through': m.through } })], 'Pitch note targets');
  };
  const cycle = (pc: number) => { const m = nextNoteMasks(pc, mask(), removed(), through()); if (m) setMasks(m); };
  const [read, setRead] = createSignal(blank);
  onMount(() => {
    let last = 0;
    const off = onFxFrame(props.fx.id, (a, at) => {
      if (at - last < 75) return;
      last = at;
      setRead(pitchReading(a.meters, f().params['tune.ref'] ?? 440));
    });
    const stale = window.setInterval(() => { if (performance.now() - last > 350) setRead(blank); }, 250);
    onCleanup(() => { off(); window.clearInterval(stale); });
  });
  const targetClip = () => { const clips = vocalClips(props.fx.id); return clips.find(c => U.sel.includes(c.id)) ?? clips[0]; };
  const graph = () => { const c = targetClip(); if (c) A.openPitchEditor(c.id); };
  return (
    <section class="lyric-tune-panel" aria-label="Live pitch correction">
      <div class="lyric-tune-meter" aria-label="Measured pitch">
        <div><span>input</span><b>{read().input}</b></div>
        <div class="lyric-tune-target"><span>target</span><b>{read().target}</b></div>
        <div><span>output</span><b>{read().output}</b></div>
        <div><span>correction</span><b>{read().correction}</b></div>
        <div><span>confidence</span><b>{read().confidence ? read().confidence + '%' : '—'}</b></div>
      </div>
      <div class="ctlrow lyric-target-head">
        <b>note targets</b><span class="lab">tune · let through · remove</span>
        <button class="smallbtn" disabled={!removed() && !through()} title="Restore all pitch classes in the selected scale to their normal tuning targets." onClick={() => setMasks({ removed: 0, through: 0 })}>reset</button>
      </div>
      <div class="lyric-note-strip" role="group" aria-label="Pitch-class targets">
        <For each={NOTE_NAMES}>{(n, i) => {
          const state = () => targetState(i(), mask(), removed(), through());
          return <button disabled={!(mask() & (1 << i())) || Math.round(f().params['tune.notes'] ?? 0) === 1}
            class={['lyric-note', state(), { measured: read().targetPC === i() }]}
            aria-label={n + ': ' + state()} title={n + ' · ' + state() + ' · click to cycle'}
            onClick={() => cycle(i())}>{n}<small>{state() === 'through' ? 'pass' : state() === 'target' ? 'tune' : state() === 'removed' ? 'off' : '—'}</small></button>;
        }}</For>
      </div>
      <Show when={Math.round(f().params['tune.notes'] ?? 0) === 1}><span class="lab">MIDI target mode is active; play held notes to select targets.</span></Show>
      <div class="ctlrow">
        <button class="smallbtn" title="Detect the backing track key, excluding this vocal insert" onClick={() => A.openMusicAnalysis({ fxId: props.fx.id })}>detect key</button>
        <button class="smallbtn" title="Open the selected vocal clip's non-destructive pitch editor" disabled={!targetClip()} onClick={graph}>edit notes</button>
        <Show when={!targetClip()}><span class="lab">Record or import a vocal clip to edit individual notes.</span></Show>
      </div>
    </section>
  );
}
