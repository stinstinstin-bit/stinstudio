// Music Box: the modeled tine instrument's page in the channel window, on the Ivory faceplate.
// Left, the instrument and what it is; right, a display of how long its tines ring and the six
// knobs in the three parts of the instrument they act on: the tine (ring, brightness, the pin's
// tick), the box (body, spread) and the key (release). No install step: the DSP is in the program.
import { For } from 'solid-js';
import { MB_BODY, MB_BRIGHTNESS, MB_MECHANICAL, MB_RELEASE, MB_RING, MB_SPREAD, type Channel, type MusicBoxState } from '../api/types';
import art from '../art/musicbox.webp';
import { clamp } from '../lib/format';
import { tineT60 } from '../lib/musicbox';
import { t, type TranslationKey } from '../lib/i18n';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { locateMatches } from '../state/locate';
import { commit } from '../state/edit';
import { chanById, chanOp } from '../state/pattern';
import { say } from '../state/ui';
import { Knob } from '../ui/Knob';

type MbChannel = Extract<Channel, { kind: 'musicbox' }>;
type MbParam = 'ring' | 'brightness' | 'body' | 'mechanical' | 'spread' | 'release';

/** Release knob travel is logarithmic: 40 ms .. 3 s (like StinStudio Instruments). */
const relT = (ms: number) => Math.log(ms / MB_RELEASE.min) / Math.log(MB_RELEASE.max / MB_RELEASE.min);
const relMs = (t: number) => Math.round(MB_RELEASE.min * Math.pow(MB_RELEASE.max / MB_RELEASE.min, clamp(t, 0, 1)));
const relText = (ms: number) => (ms >= 1000 ? (ms / 1000).toFixed(2) + ' s' : Math.round(ms) + ' ms');
const secText = (s: number) => (s >= 10 ? s.toFixed(1) : s.toFixed(2)) + ' s';

/** Three tines across the comb the display draws: low, middle and high. */
const TINES: { name: string; f0: number }[] = [
  { name: 'C4', f0: 261.63 },
  { name: 'C5', f0: 523.25 },
  { name: 'C6', f0: 1046.5 },
];

/** The ring display: each tine's level over time after it is plucked (a key held down), the
 *  pin's tick at the start, and how fast a note fades once its key comes up. */
function RingDisplay(props: { ring: () => number; mechanical: () => number; release: () => number }) {
  const W = 420, H = 118, L = 8, R = 8, T = 18, B = 16;
  const t60s = () => TINES.map(x => tineT60(x.f0, props.ring()));
  // the time axis fits the longest tine, in whole seconds
  const span = () => Math.max(1, Math.ceil(Math.max(...t60s()) * 1.05));
  const x = (s: number) => L + (s / span()) * (W - L - R);
  const y = (a: number) => H - B - a * (H - T - B);
  const curve = (t60: number) => {
    const pts: string[] = [];
    const end = Math.min(span(), t60);
    for (let i = 0; i <= 48; i++) {
      const s = (end * i) / 48;
      pts.push(`${x(s).toFixed(1)},${y(Math.pow(10, (-3 * s) / t60)).toFixed(1)}`);
    }
    return 'M' + pts.join('L');
  };
  // the release: the middle tine let go after half a second. The engine multiplies the tine's own
  // decay by a fade that falls 60 dB over Release, so the curve always lies under the held one.
  const rel = () => {
    const t60 = t60s()[1], up = Math.min(0.5, span() / 4), d = props.release() / 1000;
    const end = Math.min(span(), up + d), pts: string[] = [];
    for (let i = 0; i <= 32; i++) {
      const s = up + ((end - up) * i) / 32;
      pts.push(`${x(s).toFixed(1)},${y(Math.pow(10, (-3 * s) / t60 - (3 * (s - up)) / d)).toFixed(1)}`);
    }
    return 'M' + pts.join('L');
  };
  const tick = () => clamp(props.mechanical() / 100, 0, 1);
  return (
    <div class="mbx-lcd flcd" title={t('b.mb.displayTip')}>
      <svg viewBox={`0 0 ${W} ${H}`} aria-label={t('b.mb.displayLabel')}>
        <line x1={L} y1={H - B} x2={W - R} y2={H - B} stroke="var(--lcd-grid)" stroke-width="1" />
        <For each={Array.from({ length: span() + 1 }, (_, i) => i)}>{s => (
          <g>
            <line x1={x(s)} y1={T} x2={x(s)} y2={H - B} stroke="var(--lcd-grid)" stroke-width="0.7" stroke-dasharray="2 2" />
            <text x={Math.min(x(s) + 2, W - R - 14)} y={H - 4} fill="var(--lcd-dim)" font-size="10" font-family="var(--mono)">{s} s</text>
          </g>
        )}</For>
        {/* the pin's tick: a spike at the pluck, as tall as Mechanical */}
        <line x1={x(0) + 1} y1={H - B} x2={x(0) + 1} y2={y(tick())} stroke="var(--lcd-hi)" stroke-width="2.4" stroke-linecap="round" />
        <For each={t60s()}>{(t60, i) => (
          <path d={curve(t60)} fill="none" stroke="var(--lcd-ink)" stroke-opacity={1 - i() * 0.28} stroke-width={i() === 1 ? 2 : 1.4} />
        )}</For>
        <path d={rel()} fill="none" stroke="var(--lcd-hi)" stroke-width="1.4" stroke-dasharray="3 3" />
      </svg>
      <div class="flcd-meta mbx-lcd-meta">
        <For each={TINES}>{(tn, i) => <span>{tn.name} {secText(t60s()[i()])}</span>}</For>
        <span class="mbx-rel">{t('b.mb.keyUp')} {relText(props.release())}</span>
      </div>
    </div>
  );
}

export function MusicBoxPanel(props: { c: MbChannel }) {
  const live = () => chanById(props.c.id) as MbChannel;
  const wheelKey = (lab: string) => 'mb' + lab + props.c.id;

  // one knob: `tv`/`text` read and show it, `patch` writes the new MusicBoxState
  const knob = (lab: TranslationKey, titleKey: TranslationKey, tv: () => number, text: () => string, patch: (v: number) => MusicBoxState, def: number, param: MbParam, color: string) => {
    let g: Tweak | null = null;
    const op = (v: number) => [chanOp(live(), { musicBox: patch(v) } as Partial<Channel>)];
    const target = () => ({ kind: 'musicBox' as const, chanId: props.c.id, param });
    const reset = () => commit(op(def), t('b.mb.gest', { name: t(lab) }));
    return (
      <Knob key={wheelKey(lab)} label={t(lab)} title={t('b.mb.knobTitle', { title: t(titleKey) })} t={tv} text={text} color={color}
        automated={() => isAutomated(target())}
        overridden={() => isOverridden(target())}
        locate={() => locateMatches(target())}
        onMenu={(x, y) => paramMenu(x, y, target(), reset, props.c.color)}
        onStart={() => { g = autoTweak(target(), t('b.mb.gest', { name: t(lab) }), v => op(v)); }}
        onChange={v => { g?.move(v); say(props.c.name + ' · ' + t(lab).toLowerCase() + ' ' + text()); }}
        onEnd={() => { g?.end(); g = null; }}
        onReset={reset}
        onWheel={v => autoWheel(target(), wheelKey(lab), t('b.mb.gest', { name: t(lab) }), v, vv => op(vv))} />
    );
  };

  // the knobs show the automated value while it plays
  const kBase = () => live()?.musicBox ?? props.c.musicBox;
  const at = (param: MbParam) => autoDisplay({ kind: 'musicBox', chanId: props.c.id, param });
  const k = () => ({
    ring: at('ring') ?? kBase().ring,
    brightness: at('brightness') ?? kBase().brightness,
    body: at('body') ?? kBase().body,
    mechanical: at('mechanical') ?? kBase().mechanical,
    spread: at('spread') ?? kBase().spread,
    release: at('release') ?? kBase().release,
  });
  const pct = (lab: TranslationKey, tip: TranslationKey, param: 'brightness' | 'body' | 'mechanical' | 'spread', def: number, color: string) =>
    knob(lab, tip, () => k()[param] / 100, () => Math.round(k()[param]) + ' %', v => ({ ...kBase(), [param]: Math.round(clamp(v, 0, 1) * 100) }), def / 100, param, color);
  const ringT = (pc: number) => (pc - MB_RING.min) / (MB_RING.max - MB_RING.min);

  const C_TINE = 'var(--mb-tine)', C_BOX = 'var(--mb-box)', C_KEY = 'var(--mb-key)';
  return (
    <div class="mbx face face-ivory">
      <div class="mbx-plate">
        <img class="mbx-art" src={art} alt="" draggable={false} />
        <div class="mbx-name">{t('b.mb.name')}</div>
        <div class="mbx-desc">{t('b.mb.desc')}</div>
      </div>
      <div class="mbx-main">
        <RingDisplay ring={() => k().ring} mechanical={() => k().mechanical} release={() => k().release} />
        <div class="mbx-secs">
          <section class="fsec" style={{ '--sec': C_TINE }}>
            <header class="fsec-hd"><span class="fsec-t">{t('b.mb.secTine')}</span><span class="fsec-s">{t('b.mb.secTineSub')}</span></header>
            <div class="fknobs">
              {knob('b.mb.ring', 'b.mb.ringTip', () => ringT(k().ring), () => Math.round(k().ring) + ' %', v => ({ ...kBase(), ring: MB_RING.min + Math.round(clamp(v, 0, 1) * (MB_RING.max - MB_RING.min)) }), ringT(MB_RING.def), 'ring', C_TINE)}
              {pct('b.mb.brightness', 'b.mb.brightnessTip', 'brightness', MB_BRIGHTNESS.def, C_TINE)}
              {pct('b.mb.mechanical', 'b.mb.mechanicalTip', 'mechanical', MB_MECHANICAL.def, C_TINE)}
            </div>
          </section>
          <section class="fsec" style={{ '--sec': C_BOX }}>
            <header class="fsec-hd"><span class="fsec-t">{t('b.mb.secBox')}</span><span class="fsec-s">{t('b.mb.secBoxSub')}</span></header>
            <div class="fknobs fknobs-2">
              {pct('b.mb.body', 'b.mb.bodyTip', 'body', MB_BODY.def, C_BOX)}
              {pct('b.mb.spread', 'b.mb.spreadTip', 'spread', MB_SPREAD.def, C_BOX)}
            </div>
          </section>
          <section class="fsec" style={{ '--sec': C_KEY }}>
            <header class="fsec-hd"><span class="fsec-t">{t('b.mb.secKey')}</span></header>
            <div class="fknobs fknobs-col">
              {knob('b.mb.release', 'b.mb.releaseTip', () => relT(k().release), () => relText(k().release), v => ({ ...kBase(), release: relMs(v) }), relT(MB_RELEASE.def), 'release', C_KEY)}
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
