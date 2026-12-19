// Lens's readouts beside its screen: the numbers a mix check needs that the Analyzer's screen
// does not show (dsp/suite/lens/mod.rs `meters`, slots 10..29), refreshed a few times a second.
import { For } from 'solid-js';
import type { Id } from '../../api/types';
import { createSignal, onCleanup, onMount } from '../../lib/reactive';
import { t, type TranslationKey } from '../../lib/i18n';
import { onFxFrame } from '../../state/telemetry';

const NONE = -69.5;
const lu = (v: number) => (v <= NONE ? '—' : v.toFixed(1));
const signed = (v: number, unit: string) => (v <= NONE ? '—' : (v > 0 ? '+' : '') + v.toFixed(1) + unit);
const corr = (v: number) => (Number.isFinite(v) ? v.toFixed(2) : '—');

/** [label, meter slot, format]: in the order a mix check reads them. */
export const LENS_READOUTS: [TranslationKey, number, (v: number) => string][] = [
  ['c.lens.mMax', 10, v => lu(v) + (v <= NONE ? '' : ' LUFS')],
  ['c.lens.sMax', 11, v => lu(v) + (v <= NONE ? '' : ' LUFS')],
  ['c.lens.psr', 12, v => lu(v) + (v <= NONE ? '' : ' LU')],
  ['c.lens.plr', 13, v => lu(v) + (v <= NONE ? '' : ' LU')],
  ['c.lens.peak', 14, v => signed(v, ' dBFS')],
  ['c.lens.clips', 15, v => String(Math.max(0, Math.round(v)))],
  ['c.lens.toTarget', 17, v => signed(v, ' LU')],
  ['c.lens.corr', 19, corr],
  ['c.lens.bandCorr', 20, corr],
  ['c.lens.lowSide', 21, v => signed(v, ' dB')],
  ['c.lens.monoLoss', 22, v => signed(v, ' dB')],
  ['c.lens.problems', 23, v => String(Math.max(0, Math.round(v)))],
];

export function LensReadouts(props: { fxId: Id }) {
  const [vals, setVals] = createSignal<number[]>(LENS_READOUTS.map(() => NONE - 1));
  onMount(() => {
    let last = 0;
    const off = onFxFrame(props.fxId, (a, at) => {
      if (at - last < 150) return;
      last = at;
      setVals(LENS_READOUTS.map(([, slot]) => a.meters[slot] ?? NONE - 1));
    });
    onCleanup(off);
  });
  return (
    <div class="lensread" role="group" aria-label={t('c.lens.readouts')}>
      <For each={LENS_READOUTS}>
        {([label, , fmt], i) => (
          <div class="lensread-row"><span class="lab">{t(label)}</span><span class="v">{fmt(vals()[i()])}</span></div>
        )}
      </For>
    </div>
  );
}
