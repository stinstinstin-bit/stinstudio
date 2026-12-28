// Chop's Multi page, Memory: Stream mode (Auto / On / Off), Purge with "Purge again", and what the zone map holds in RAM,
// streams from disk and has purged, with its dropouts (engine dsp/suite/chop/stream.rs, engine/chop_memory.rs). The
// figures are read once a second while the page is open.
import { skin } from '../lib/color';
import { Show } from 'solid-js';
import type { Channel, ChopMemory } from '../api/types';
import { be } from '../api/backend';
import { CHOP_STREAMS, chopOf, chopStream, memoryLine, withChopMulti } from '../lib/chop';
import { t } from '../lib/i18n';
import { createSignal, effect, onCleanup } from '../lib/reactive';
import { commit } from '../state/edit';
import { chanById, chanOp } from '../state/pattern';
import { S } from '../state/store';
import { say } from '../state/ui';
import { Segmented } from '../ui/Knob';

const STREAM_LABEL = { auto: 'c.chop.mem.auto', on: 'c.chop.mem.on', off: 'c.chop.mem.off' } as const;

export function ChopMemoryPanel(props: { c: Channel; color: string }) {
  const ch = () => chanById(props.c.id) ?? props.c;
  const v = () => chopOf(ch());
  const [mem, setMem] = createSignal<ChopMemory | null>(null);
  let live = true;
  const load = () => { be().chopMemory(props.c.id).then(m => { if (live) setMem(m); }, () => {}); };
  effect(() => {
    // a new map, Stream or Purge: read the figures again at once
    void S.revision;
    load();
  });
  const iv = window.setInterval(load, 1000);
  onCleanup(() => { live = false; clearInterval(iv); });
  const setStream = (i: number) => {
    const mode = CHOP_STREAMS[i] ?? 'auto';
    const label = t('c.chop.mem.streamSet', { mode: t(STREAM_LABEL[mode]) });
    void commit([chanOp(withChopMulti(ch(), { stream: mode }))], label);
    say(label);
  };
  const purge = () => !!v()?.multi?.purge;
  const togglePurge = () => {
    const on = !purge();
    const label = on ? t('c.chop.mem.purgeOn') : t('c.chop.mem.purgeOff');
    void commit([chanOp(withChopMulti(ch(), { purge: on }))], label);
    say(label);
  };
  const again = () => {
    be().chopPurge(props.c.id).then(() => { say(t('c.chop.mem.againDone')); load(); }, e => say(String(e)));
  };
  return (
    <div class="chop-mem ctlrow" role="group" aria-label={t('c.chop.mem.title')}>
      <Segmented small label={t('c.chop.mem.stream')} title={t('c.chop.mem.streamTip')} color={skin(props.color)}
        options={CHOP_STREAMS.map(m => t(STREAM_LABEL[m]))} value={() => CHOP_STREAMS.indexOf(chopStream(v()))} pick={setStream} />
      <button class={['chip', { on: purge() }]} title={t('c.chop.mem.purgeTip')} aria-pressed={purge() ? 'true' : 'false'}
        onClick={togglePurge}>{t('c.chop.mem.purge')}</button>
      <Show when={purge()}>
        <button class="smallbtn" title={t('c.chop.mem.againTip')} onClick={again}>{t('c.chop.mem.again')}</button>
      </Show>
      <span class="chop-mem-line" title={mem()?.streamed ? t('c.chop.mem.dropoutTip') : ''} aria-live="polite">
        {mem() ? memoryLine(mem()!) : t('c.chop.mem.reading')}
      </span>
    </div>
  );
}
