import { skin } from '../../lib/color';
import { DropdownArrow } from '../../ui/icons';
import { openChoice } from '../../ui/SelectPopup';
// Pump's two bar controls that replace Trigger + Source and Bands + amounts:
// * Follow ▾: "Tempo" (Sync), or the insert whose kick starts each duck. Picking an insert also
//   picks how Pump hears it: its notes (MIDI, exact timing) when channels play notes into it,
//   its sound (Audio) otherwise; Advanced can force either.
// * Lows only: Kickstart's band button — only the sound under the crossover ducks.
import { Show } from 'solid-js';
import type { Fx, Id } from '../../api/types';
import { notesReach } from '../../lib/pump';
import { t } from '../../lib/i18n';
import * as A from '../../state/actions';
import { commit } from '../../state/edit';
import { keyBlock } from '../../state/sidechain';
import { findFx, insName, plain, S } from '../../state/store';
import { say, type MenuItem } from '../../state/ui';


function put(fx: Fx, ch: { key?: Id | null; params?: Record<string, number> }, label: string) {
  const f = findFx(fx.id)?.f; if (!f) return;
  const nf = { ...plain(f), params: { ...plain(f.params), ...(ch.params ?? {}) } } as Fx;
  if ('key' in ch) { if (ch.key == null) delete nf.key; else nf.key = ch.key; }
  commit([A.fxOp(nf)], label);
}

export function PumpFollow(props: { fx: Fx }) {
  const trig = () => Math.round(props.fx.params.trig ?? 0);
  const src = () => (props.fx.key == null ? undefined : S.project.inserts.find(m => m.id === props.fx.key));
  const open = (e: MouseEvent) => {
    const ff = findFx(props.fx.id); if (!ff) return;
    const own = ff.m.id, lab = t('c.fx.pump.follow');
    const others = S.project.inserts.filter(m => m.id !== 0 && m.id !== own);
    const items: MenuItem[] = [
      { t: 'item', label: t('c.fx.pump.tempo'), checked: trig() === 0, act: () => { put(props.fx, { key: null, params: { trig: 0 } }, lab); say(A.fxName(props.fx) + ' · ' + lab + ': ' + t('c.fx.pump.tempo')); } },
      { t: 'sec', label: t('c.fx.pump.kickFrom') },
      ...others.map(m => {
        const why = m.id === props.fx.key ? null : keyBlock(own, m.id, props.fx);
        return { t: 'item' as const, label: insName(m), checked: trig() > 0 && props.fx.key === m.id, disabled: !!why, title: why ?? undefined, act: () => {
          const midi = notesReach(S.project, m.id);
          put(props.fx, { key: m.id, params: { trig: midi ? 2 : 1 } }, lab);
          say(A.fxName(props.fx) + ' · ' + lab + ': ' + insName(m) + ' (' + t(midi ? 'c.fx.pump.byNotes' : 'c.fx.pump.bySound') + ')');
        } };
      }),
      { t: 'sep' },
      { t: 'item', label: t('c.fx.pump.ownSound'), checked: trig() === 1 && props.fx.key == null, act: () => put(props.fx, { key: null, params: { trig: 1 } }, lab) },
    ];
    openChoice(e, items);
  };
  const how = () => (trig() === 2 ? t('c.fx.pump.byNotes') : t('c.fx.pump.bySound'));
  return (
    <button class={['smallbtn fxdd', { warn: trig() === 2 && !src() }]} aria-haspopup="listbox" data-pump-follow title={t('c.fx.pump.followTip')} onClick={open}>
      <span class="lab">{t('c.fx.pump.follow')}</span>
      <Show when={trig() > 0} fallback={<span class="v">{t('c.fx.pump.tempo')}</span>}>
        <Show when={src()} fallback={<span class="v">{trig() === 2 ? t('c.sc.pickSource') : t('c.fx.pump.ownSound')}</span>}>
          {m => <><span class="scdot" style={{ background: skin(m().color) }} /><span class="v ell">{insName(m())}</span><span class="lab">{how()}</span></>}
        </Show>
      </Show>
      <DropdownArrow />
    </button>
  );
}

export function PumpLows(props: { fx: Fx }) {
  const on = () => (props.fx.params.split ?? 0) >= 0.5;
  return (
    <button class={['smallbtn fxdd', { on: on() }]} aria-pressed={on() ? 'true' : 'false'} data-pump-lows title={t('c.fx.pump.lowsTip')}
      onClick={() => { put(props.fx, { params: { split: on() ? 0 : 1 } }, t('c.fx.pump.lows')); say(A.fxName(props.fx) + ' · ' + t('c.fx.pump.lows') + (on() ? ' off' : ' on')); }}>
      {t('c.fx.pump.lows')}
    </button>
  );
}
