// An effect rack's window: its eight macros, then its chains side by side. Every chain hears the same
// sound; what they make of it is added together.
import { FAMILY } from '../lib/color';
import { For, Show } from 'solid-js';
import type { Fx, FxChain, Id, Op } from '../api/types';
import { chainParam, FX_CHAINS_MAX } from '../lib/fxTree';
import { panText, volText } from '../lib/format';
import { t } from '../lib/i18n';
import { MACRO_NAME_MAX } from '../lib/stinRack';
import { closePlug } from '../state/actions';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { commit } from '../state/edit';
import { locateMatches } from '../state/locate';
import { chainName, fxChainsOp, macroHost, newFxChain, patchFxChain, ungroupFx } from '../state/racks';
import { findFx } from '../state/store';
import { openRename, say } from '../state/ui';
import { VOL_UNITY } from '../api/types';
import { MiniKnob } from '../ui/Knob';
import { ICONS, Icon } from '../ui/icons';
import { openFxPicker } from './FxPicker';
import { MacroSection } from './MacroSection';
import { FxSlot } from './Mixer';

function ChainKnob(props: { rack: Id; chain: FxChain; k: 'v' | 'p'; name: string }) {
  let g: Tweak | null = null;
  const pan = () => props.k === 'p';
  const target = () => ({ kind: 'fx' as const, fxId: props.rack, param: chainParam(props.chain.id, props.k) });
  const val = () => autoDisplay(target()) ?? (pan() ? props.chain.pan : props.chain.vol);
  const at = () => (pan() ? (val() + 1) / 2 : val());
  const text = () => (pan() ? panText(val()) : volText(val()));
  const label = () => props.name + ' · ' + t(pan() ? 'b.rack.chainPan' : 'b.rack.chainVol');
  const ops = (v: number): Op[] => patchFxChain(props.rack, props.chain.id, pan() ? { pan: Math.round((v * 2 - 1) * 1000) / 1000 } : { vol: v });
  const reset = () => { commit(ops(pan() ? 0.5 : VOL_UNITY), label()); };
  const key = () => 'fxrk' + props.chain.id + props.k;
  return (
    <span class="rk-ck">
      <MiniKnob key={key()} title={label() + ' · ' + text()} t={at} automated={() => isAutomated(target())} overridden={() => isOverridden(target())} locate={() => locateMatches(target())}
        onStart={() => { g = autoTweak(target(), label(), ops); }} onChange={v => { g?.move(v); say(label() + ' · ' + text()); }} onEnd={() => { g?.end(); g = null; }}
        onReset={reset} onWheel={v => autoWheel(target(), key(), label(), v, ops)} onMenu={(x, y) => paramMenu(x, y, target(), reset, FAMILY.fx)} />
      <span class="mono">{text()}</span>
    </span>
  );
}

export function FxRackPanel(props: { fx: Fx }) {
  const chains = () => props.fx.rack?.chains ?? [];
  const insId = () => findFx(props.fx.id)?.m.id ?? 0;
  const add = () => {
    if (chains().length >= FX_CHAINS_MAX) { say(t('b.rack.full', { n: FX_CHAINS_MAX })); return; }
    commit(fxChainsOp(props.fx.id, list => [...list, newFxChain()]), t('b.rack.addFxChain'));
  };
  const remove = (c: FxChain) => {
    c.fx.forEach(f => closePlug(f.id));
    commit(fxChainsOp(props.fx.id, list => list.filter(x => x.id !== c.id)), t('b.rack.removeChain'));
  };
  const rename = (e: MouseEvent, c: FxChain) => openRename(e.clientX, e.clientY, c.name ?? '',
    v => { commit(patchFxChain(props.fx.id, c.id, { name: [...v.trim()].slice(0, MACRO_NAME_MAX).join('') }), t('b.rack.renameChain')); }, t('b.rack.renameChain'));
  return (
    <div class="rkx">
      <Show when={macroHost(props.fx.id)}>{h => <MacroSection host={h()} />}</Show>
      <section class="fsec">
        <header class="fsec-hd"><span class="fsec-t">{t('b.rack.fxChains')}</span><span class="fsec-s">{t('b.rack.fxChainsSub')}</span></header>
        <div class="rk-tools">
          <button title={t('u.addChain')} class="chip" onClick={add}>{t('b.rack.addFxChain')}</button>
          <button class="chip" title={t('b.rack.ungroupTip')} onClick={() => ungroupFx(props.fx.id)}>{t('b.rack.ungroup')}</button>
        </div>
        <Show when={chains().length} fallback={<p class="rk-hint">{t('b.rack.noChains')}</p>}>
          <div class="rkfxs">
            <For each={chains()} keyed={c => c.id}>{(c, i) => {
              const name = () => chainName(c(), i());
              return (
                <div class={['rkfx', { muted: !!c().muted }]} data-fxchain={c().id} data-fxrack={props.fx.id}>
                  <div class="rkfx-hd">
                    <button class="ledbtn" aria-pressed={c().muted ? 'false' : 'true'} title={t(c().muted ? 'b.rack.chainOn' : 'b.rack.chainOff')} aria-label={t(c().muted ? 'b.rack.chainOn' : 'b.rack.chainOff')}
                      onClick={() => { commit(patchFxChain(props.fx.id, c().id, { muted: !c().muted }), t('b.rack.muteChain')); }}>
                      <span class="led" style={{ background: c().muted ? 'var(--line2)' : 'var(--accent)' }} />
                    </button>
                    <button class="rkm-n rkfx-n" title={t('b.rack.renameTip')} onDblClick={e => rename(e, c())}>{name()}</button>
                    <ChainKnob rack={props.fx.id} chain={c()} k="v" name={name()} />
                    <ChainKnob rack={props.fx.id} chain={c()} k="p" name={name()} />
                    <button class="iconbtn" aria-label={t('b.rack.removeChain')} title={t('b.rack.removeChain')} onClick={() => remove(c())}>×</button>
                  </div>
                  <div class="rkfx-list">
                    <For each={c().fx}>{(f, n) => <FxSlot f={f} n={n() + 1} insId={insId()} />}</For>
                    <button title={t('u.addFx')} class="slot addslot rkfx-add" onClick={e => openFxPicker(insId(), e.clientX, e.clientY, { rack: props.fx.id, chain: c().id })}>
                      <span class="tile addtile"><Icon d={ICONS.plus} /></span><span>{t('c.mix.addFxLabel')}</span>
                    </button>
                  </div>
                </div>
              );
            }}</For>
          </div>
        </Show>
      </section>
    </div>
  );
}
