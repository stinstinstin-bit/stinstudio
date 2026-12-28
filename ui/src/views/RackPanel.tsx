// A rack's page in the channel window: its eight macros, and the channels it plays (key and velocity zones for layers, one pad each for a drum rack).
import { skin } from '../lib/color';
import { For, Show } from 'solid-js';
import type { Channel, Id, RackChain } from '../api/types';
import { clamp } from '../lib/format';
import { t } from '../lib/i18n';
import { noteName } from '../lib/pitch';
import type { RackChannel } from '../lib/stinRack';
import { chanById, channels } from '../state/pattern';
import { addChain, chainChoices, explodeRack, macroHost, setChain, setRack, setRackMode } from '../state/racks';
import { openMenu, say } from '../state/ui';
import { ChannelIcon } from '../ui/ChannelIcon';
import { parseNum, Segmented } from '../ui/Knob';
import { ChannelLed } from './ChannelWindow';
import { MacroSection, pctParse, pctText, RackNum } from './MacroSection';

/** "C4", "f#3" or a key number → the key. */
export function parseKey(s: string): number | null {
  const m = /^\s*([a-g])([#b]?)(-?\d+)\s*$/i.exec(s);
  if (!m) { const n = parseNum(s); return n == null ? null : clamp(Math.round(n), 0, 127); }
  const pc = { c: 0, d: 2, e: 4, f: 5, g: 7, a: 9, b: 11 }[m[1].toLowerCase() as 'c'];
  return clamp(pc + (m[2] === '#' ? 1 : m[2] ? -1 : 0) + (Number(m[3]) + 1) * 12, 0, 127);
}

export function RackPanel(props: { c: RackChannel; open: (id: Id) => void }) {
  const live = () => (chanById(props.c.id) as RackChannel | undefined) ?? props.c;
  const rack = () => live().rack;
  const drums = () => rack().mode === 'drums';

  const ChainRow = (p: { x: RackChain; i: number }) => {
    const ch = () => channels().find(c => c.id === p.x.chan);
    const w = (patch: Partial<RackChain>) => setChain(live(), p.i, patch);
    const key = (s: string) => parseKey(s);
    const k = (f: string) => 'rkc' + props.c.id + ':' + p.i + f;
    const free = (v: number) => !rack().chains.some((x, i) => i !== p.i && x.pad === v);
    return (
      <Show when={ch()}>{c => (
        <div class={['rkchain', { muted: c().mute }]} data-chain={p.x.chan}>
          <ChannelLed channel={c as () => Channel} />
          <button class="cname" title={t('b.rack.openChain')} onClick={() => props.open(p.x.chan)}>
            <span class="cicon" style={{ color: skin(c().color) }}><ChannelIcon c={c()} size={11} deviceSize={15} /></span><span class="ell">{c().name}</span>
          </button>
          <Show when={drums()} fallback={<>
            <RackNum k={k('lo')} label="b.rack.keyLo" value={() => p.x.keyLo} text={noteName} parse={key} step={0.2} lo={() => 0} hi={() => p.x.keyHi} write={v => w({ keyLo: Math.round(v) })} />
            <RackNum k={k('hi')} label="b.rack.keyHi" value={() => p.x.keyHi} text={noteName} parse={key} step={0.2} lo={() => p.x.keyLo} hi={() => 127} write={v => w({ keyHi: Math.round(v) })} />
            <RackNum k={k('vl')} label="b.rack.velLo" value={() => p.x.velLo} text={pctText} parse={pctParse} step={0.005} lo={() => 0} hi={() => p.x.velHi} write={v => w({ velLo: Math.round(v * 100) / 100 })} />
            <RackNum k={k('vh')} label="b.rack.velHi" value={() => p.x.velHi} text={pctText} parse={pctParse} step={0.005} lo={() => p.x.velLo} hi={() => 1} write={v => w({ velHi: Math.round(v * 100) / 100 })} />
            <RackNum k={k('tr')} label="b.rack.transpose" value={() => p.x.transpose ?? 0} text={v => (v > 0 ? '+' : '') + Math.round(v)} parse={parseNum} step={0.1} lo={() => -48} hi={() => 48} write={v => w({ transpose: Math.round(v) })} />
          </>}>
            <RackNum k={k('pad')} label="b.rack.pad" value={() => p.x.pad ?? 0} text={v => (p.x.pad == null ? '—' : noteName(v))} parse={key} step={0.2} lo={() => 0} hi={() => 127}
              write={v => { const n = Math.round(v); if (!free(n)) { say(t('b.rack.padTaken', { note: noteName(n) })); return; } return w({ pad: n }); }} width={96} />
          </Show>
          <button class="iconbtn" aria-label={t('b.rack.removeChain')} title={t('b.rack.removeChain')}
            onClick={() => setRack(live(), { chains: rack().chains.filter((_, i) => i !== p.i) }, t('b.rack.removeChain'))}>×</button>
        </div>
      )}</Show>
    );
  };

  const addMenu = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), list = chainChoices();
    openMenu(r.left, r.bottom + 2, list.length
      ? list.map(c => ({ t: 'item' as const, label: c.name, act: () => addChain(live(), c) }))
      : [{ t: 'item', label: t('b.rack.noFree'), disabled: true, act: () => {} }]);
  };

  return (
    <div class="rkx">
      <Show when={macroHost(props.c.id)}>{h => <MacroSection host={h()} />}</Show>
      <section class="fsec">
        <header class="fsec-hd"><span class="fsec-t">{t('b.rack.chains')}</span><span class="fsec-s">{t(drums() ? 'b.rack.drumsSub' : 'b.rack.layersSub')}</span></header>
        <div class="rk-tools">
          <Segmented title={t('u.rackMode')} options={[t('b.rack.layers'), t('b.rack.drumsMode')]} value={() => (drums() ? 1 : 0)} pick={i => setRackMode(live(), i ? 'drums' : 'layers')} small />
          <button title={t('u.addChain')} class="chip" onClick={addMenu}>{t('b.rack.addChain')}</button>
          <button class="chip" title={t('b.rack.explodeTip')} onClick={() => void explodeRack(live())}>{t('b.rack.explode')}</button>
        </div>
        <Show when={rack().chains.length} fallback={<p class="rk-hint">{t('b.rack.empty')}</p>}>
          <For each={rack().chains.map((_, i) => i)}>{i => <Show when={rack().chains[i]}>{x => <ChainRow x={x()} i={i} />}</Show>}</For>
        </Show>
      </section>
    </div>
  );
}
