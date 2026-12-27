import { settleSelection } from '../ui/editMotion';
// The song's key as a badge (toolbar and Piano roll): a tiny keyboard marks the scale's notes (root
// brightest), the name beside it; a click opens the root and scale pickers. One key for the whole
// project. With no key known it says so — the keyboard dims and the picker offers detection.
import { createMemo, For, Show } from 'solid-js';
import { Portal } from '@solidjs/web';
import { createSignal, effect, onCleanup } from '../lib/reactive';
import { t, type TranslationKey } from '../lib/i18n';
import { NOTE_NAMES } from '../lib/pitch';
import { COMMON_SCALES, parentMajor, SCALES, scaleMask } from '../lib/pattern';
import { modeOf } from '../lib/projectKey';
import { commit } from '../state/edit';
import { S } from '../state/store';
import { keyName, setKeyOp, songKey } from '../state/songKey';
import * as A from '../state/actions';
import { keepCurrentKey, keySuggestion, projectKeyInfo, recheckProjectKey, watchProjectKey } from '../state/keySuggest';

const WHITE = [0, 2, 4, 5, 7, 9, 11];
const BLACK: [number, number][] = [[1, 0], [3, 1], [6, 3], [8, 4], [10, 5]];

/** The tiny keyboard: each pitch class lit by its role in the key (`none` = no key known: all plain). */
export function MiniKeys(props: { root: number; scale: number; known: boolean }) {
  const cls = (pc: number) => {
    if (!props.known) return 'out';
    if (pc === props.root) return 'root';
    return (scaleMask(props.scale) >> ((pc - props.root + 12) % 12)) & 1 ? 'in' : 'out';
  };
  return (
    <svg class="minikeys" width="43" height="16" viewBox="0 0 43 16" aria-hidden="true">
      <For each={WHITE}>{(pc, i) => <rect x={i() * 6 + 0.5} y="0.5" width="5" height="15" rx="1" class={cls(pc)} />}</For>
      <For each={BLACK}>{([pc, i]) => <rect x={i * 6 + 4} y="0" width="4" height="9" rx="1" class={'bk ' + cls(pc)} />}</For>
    </svg>
  );
}

/** Width of the picker (styles.css `.toolpop.keypop`), to keep it inside the window. */
const POP_W = 448;
/** The circle of fifths, clockwise from C at the top; each major's relative minor sits inside it. */
const FIFTHS = [0, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10, 5];
const C = 100, R_OUT = 98, R_MID = 66, R_IN = 38;
const polar = (r: number, deg: number) => { const a = (deg - 90) * Math.PI / 180; return [C + r * Math.cos(a), C + r * Math.sin(a)] as const; };
/** A ring segment from `r0` to `r1`, centred on `deg`, a hair under 30° wide (the gaps draw the lines). */
function wedge(r0: number, r1: number, deg: number) {
  const a0 = deg - 14.4, a1 = deg + 14.4;
  const [x0, y0] = polar(r1, a0), [x1, y1] = polar(r1, a1), [x2, y2] = polar(r0, a1), [x3, y3] = polar(r0, a0);
  return `M${x0} ${y0}A${r1} ${r1} 0 0 1 ${x1} ${y1}L${x2} ${y2}A${r0} ${r0} 0 0 0 ${x3} ${y3}Z`;
}

/**
 * Pick the key on the circle of fifths: majors on the outer ring, each one's relative minor (the
 * same notes) just inside it, so neighbours are the closely related keys. The key in use is
 * filled, its relative tinted (same notes, other mode), the key the song sounds in marked with a dot.
 */
function Fifths(props: { root: number; minor: boolean | null; scale: number; label: string; known: boolean; sug: { root: number; minor: boolean } | null; onPick: (root: number, minor: boolean, el: HTMLElement) => void }) {
  const ring = (minor: boolean) => FIFTHS.map((maj, i) => ({ root: minor ? (maj + 9) % 12 : maj, deg: i * 30, minor }));
  const isOn = (r: number, minor: boolean) => props.known && props.root === r && (props.minor ?? false) === minor;
  /** The keys with the same notes as the one in use (its parent major and that major's relative
   *  minor: C major / A minor for D dorian), tinted; none for harmonic minor, blues and the like. */
  const isRel = (r: number, minor: boolean) => {
    const up = parentMajor(props.scale);
    if (!props.known || up == null || isOn(r, minor)) return false;
    const major = (props.root + up) % 12;
    return minor ? (major + 9) % 12 === r : major === r;
  };
  const isSug = (r: number, minor: boolean) => !!props.sug && props.sug.root === r && props.sug.minor === minor;
  const label = (r: number, minor: boolean) => NOTE_NAMES[r] + (minor ? 'm' : '');
  const name = (r: number, minor: boolean) => NOTE_NAMES[r] + ' ' + t(minor ? 'b.sc.minor' : 'b.sc.major').toLowerCase();
  const press = (r: number, minor: boolean, e: Event) => props.onPick(r, minor, e.currentTarget as HTMLElement);
  return (
    <svg class="fifths" width="200" height="200" viewBox="0 0 200 200" role="radiogroup" aria-label={t('b.sk.circle')}>
      <For each={[...ring(false), ...ring(true)]}>{w => {
        const [lx, ly] = polar(w.minor ? (R_IN + R_MID) / 2 : (R_MID + R_OUT) / 2, w.deg);
        const [dx, dy] = polar(w.minor ? R_MID - 7 : R_OUT - 7, w.deg);
        return (
          <g class={['wedge', w.minor ? 'min' : 'maj', { on: isOn(w.root, w.minor), rel: isRel(w.root, w.minor) }]} role="radio" tabindex="0"
            aria-checked={isOn(w.root, w.minor) ? 'true' : 'false'} aria-label={name(w.root, w.minor)} data-root={w.root} data-minor={w.minor ? '1' : '0'}
            onClick={e => press(w.root, w.minor, e)} onKeyDown={e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); press(w.root, w.minor, e); } }}>
            <title>{name(w.root, w.minor) + '\n' + t('u.setKey')}</title>
            <path d={wedge(w.minor ? R_IN : R_MID + 1, w.minor ? R_MID - 1 : R_OUT, w.deg)} />
            <text x={lx} y={ly} dy="0.35em">{label(w.root, w.minor)}</text>
            <Show when={isSug(w.root, w.minor)}><circle class="sugdot" cx={dx} cy={dy} r="2.6" /></Show>
          </g>
        );
      }}</For>
      <text class="ctr" x={C} y={C - 3} text-anchor="middle">{props.known ? NOTE_NAMES[props.root] : '–'}</text>
      <text class="ctrsub" x={C} y={C + 14} text-anchor="middle">{props.known ? props.label : t('b.sk.none').toLowerCase()}</text>
    </svg>
  );
}

/** One octave from C with the scale's notes lit and named (the root brightest). */
function ScaleKeys(props: { root: number; scale: number; known: boolean }) {
  const role = (pc: number) => (!props.known ? 'out' : pc === props.root ? 'root' : (scaleMask(props.scale) >> ((pc - props.root + 12) % 12)) & 1 ? 'in' : 'out');
  const W = 26;
  return (
    <svg class="scalekeys" width={W * 7} height="58" viewBox={`0 0 ${W * 7} 58`} aria-hidden="true">
      <For each={WHITE}>{(pc, i) => (
        <g class={role(pc)}>
          <rect x={i() * W + 0.5} y="0.5" width={W - 2} height="57" rx="3" />
          <Show when={role(pc) !== 'out'}><text x={i() * W + W / 2 - 0.5} y="50" text-anchor="middle">{NOTE_NAMES[pc]}</text></Show>
        </g>
      )}</For>
      <For each={BLACK}>{([pc, i]) => (
        <g class={'bk ' + role(pc)}>
          <rect x={i * W + W - 9.5} y="0" width="17" height="33" rx="2.5" />
          <Show when={role(pc) !== 'out'}><text x={i * W + W - 1} y="27" text-anchor="middle">{NOTE_NAMES[pc]}</text></Show>
        </g>
      )}</For>
    </svg>
  );
}

/**
 * The badge and its picker. `onPicked` runs after a root or scale is chosen (the Piano roll gives
 * the keyboard back to its grid). The picker is placed under the badge in the window's coordinates,
 * so a toolbar or title bar that clips its children does not cut it off.
 */
export function KeyBadge(props: { class?: string; onPicked?: (el: HTMLElement) => void }) {
  const k = createMemo(songKey, { equals: (a, b) => a.root === b.root && a.scale === b.scale && a.from === b.from });
  watchProjectKey();
  /** A key the song sounds in now that fits clearly better than the one in use. */
  const sug = createMemo(keySuggestion);
  /** The suggestion as a scale of the same family as the current one (a pentatonic stays pentatonic). */
  /** A key of the other mode keeps the scale family when it can: a Dorian song picking a minor key stays Dorian, a pentatonic one pentatonic. */
  const sugScale = (minor: boolean) => { const s = k().scale; return modeOf(s) === minor ? s : minor ? 2 : 1; };
  /** "More scales" open: by the user, or because the scale in use is one of them. */
  const [moreOpen, setMoreOpen] = createSignal(false);
  const showMore = () => moreOpen() || (k().from !== 'none' && !COMMON_SCALES.has(k().scale));
  const sugName = () => { const g = sug(); return g ? keyName({ root: g.root, scale: sugScale(g.minor) }) : ''; };
  const scaleLabel = (id: number) => { const sc = SCALES.find(x => x[1] === id); return sc ? t(sc[0]).toLowerCase() : ''; };
  const scaleBtn = (l: TranslationKey, id: number) => (
    <button role="radio" title={t(l)} aria-checked={k().from !== 'none' && k().scale === id ? 'true' : 'false'} class={{ on: k().from !== 'none' && k().scale === id, wide: id === 9 }}
      onClick={e => pick(k().root, id, e.currentTarget)}>{t(l)}</button>
  );
  /** What the suggestion was heard in: "From 34 notes and 2 audio clips". */
  const fromText = () => {
    const i = projectKeyInfo(), notes = i?.notes ?? 0, clips = i?.audioClips ?? 0;
    return t(!clips ? 'b.sk.fromNotes' : !notes ? 'b.sk.fromAudio' : 'b.sk.from', { notes, clips });
  };
  const take = () => {
    const g = sug(); if (!g) return;
    const scale = sugScale(g.minor);
    commit([setKeyOp(g.root, scale)], t('b.sk.applied', { key: keyName({ root: g.root, scale }) }));
    recheckProjectKey();
  };
  const [open, setOpen] = createSignal<{ x: number; y: number } | null>(null);
  let box!: HTMLDivElement;
  let popEl: HTMLDivElement | undefined;
  effect(() => {
    if (!open()) return;
    const away = (e: PointerEvent) => { const n = e.target as Node; if (!box.contains(n) && !popEl?.contains(n)) setOpen(null); };
    // Esc dismisses the picker no matter where the keyboard lives (after a pick the roll's grid
    // has it, and the window's own Escape clears the note selection): capture here, first
    const esc = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault(); e.stopPropagation();
      setOpen(null);
    };
    document.addEventListener('pointerdown', away, true);
    document.addEventListener('keydown', esc, true);
    onCleanup(() => {
      document.removeEventListener('pointerdown', away, true);
      document.removeEventListener('keydown', esc, true);
    });
  });
  const toggle = (el: HTMLElement) => {
    if (open()) return setOpen(null);
    const r = el.getBoundingClientRect();
    setOpen({ x: Math.max(8, Math.min(r.left, window.innerWidth - POP_W - 8)), y: r.bottom + 6 });
  };
  const pick = (root: number, scale: number, el: HTMLElement) => {
    const changed = k().from === 'none' || root !== k().root || scale !== k().scale;
    commit([setKeyOp(root, scale)], t('b.pr.keySet'));
    if (changed) settleSelection(el.matches('.wedge') ? el.querySelector('text') : el);
    // the badge, not the clicked button: the picker lives on the page's top layer (a Portal),
    // so only the badge still sits inside the window that should get the keyboard back
    props.onPicked?.(box);
  };
  const tip = () => sug() ? t('b.sk.upd.tip', { key: sugName() }) : k().from === 'set' ? t('b.pr.songKeyTip') : k().from === 'tune' ? t('b.pe.keyAuto') : t('b.sk.noneTip');
  const hasAudio = () => S.project.clips.some(c => c.kind === 'audio');
  return (
    <div class={'keybox ' + (props.class ?? '')} ref={box}>
      <button class={['keybadge', { on: !!open(), none: k().from === 'none', upd: !!sug() }]} aria-haspopup="dialog" aria-expanded={open() ? 'true' : 'false'} title={tip()}
        onClick={e => toggle(e.currentTarget)}>
        <MiniKeys root={k().root} scale={k().scale} known={k().from !== 'none'} />
        <span class="kname">{k().from === 'none' ? t('b.sk.none') : keyName(k())}</span>
        <Show when={k().from === 'tune'}><span class="kauto">auto</span></Show>
        {/* the song moved to another key: the update mark takes the chevron's place (the bar's
            columns are shared with the status line, so the badge must not grow) */}
        <Show when={sug()} fallback={<svg width="8" height="8" viewBox="0 0 8 8"><path d="M1 2.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>}>
          <svg class="kupd" width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 11a8 8 0 0 0-14.7-4.3L3 9m0-6v6h6M4 13a8 8 0 0 0 14.7 4.3L21 15m0 6v-6h-6" /></svg>
        </Show>
      </button>
      {/* on the page's top layer: the toolbar is a stacking context of its own, so a picker drawn
          inside it opened behind a floating window (the Piano roll) */}
      <Show when={open()}>{pos => (<Portal>
        <div class="toolpop keypop" ref={el => { popEl = el; }} role="dialog" aria-label={t('b.pr.songKey')} style={{ position: 'fixed', left: pos().x + 'px', top: pos().y + 'px', right: 'auto' }}>
          <div class="tphd">{t('b.pr.songKey')}</div>
          <Show when={sug()}>
            <div class="keysug" role="status">
              <div class="ksname">{t('b.sk.sounds', { key: sugName() })}</div>
              <div class="tpnote">{fromText()}</div>
              <div class="ksbtns">
                <button class="smallbtn primary" title={t('b.sk.use.tip', { key: sugName() })} onClick={() => { take(); setOpen(null); }}>{t('b.sk.use', { key: sugName() })}</button>
                <Show when={k().from !== 'none'}>
                  <button class="smallbtn" title={t('b.sk.keep.tip')} onClick={() => keepCurrentKey()}>{t('b.sk.keep', { key: keyName(k()) })}</button>
                </Show>
              </div>
            </div>
          </Show>
          <div class="keybody">
            <Fifths root={k().root} minor={modeOf(k().scale)} scale={k().scale} label={scaleLabel(k().scale)} known={k().from !== 'none'} sug={sug()}
              onPick={(root, minor, el) => pick(root, sugScale(minor), el)} />
            <div class="keyside">
              <div class="sclabel">{t('b.sk.common')}</div>
              <div class="scalelist" role="radiogroup" aria-label={t('b.sk.common')}>
                <For each={SCALES.filter(x => COMMON_SCALES.has(x[1]))}>{([l, id]) => scaleBtn(l, id)}</For>
              </div>
              <button title={t('u.allChoices')} type="button" class="scmore" aria-expanded={showMore() ? 'true' : 'false'} onClick={() => setMoreOpen(!showMore())}>
                <svg class={['chev', { open: showMore() }]} width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 5l7 7-7 7" /></svg>
                {t('b.sk.more')}
              </button>
              <Show when={showMore()}>
                <div class="scalelist" role="radiogroup" aria-label={t('b.sk.more')}>
                  <For each={SCALES.filter(x => !COMMON_SCALES.has(x[1]))}>{([l, id]) => scaleBtn(l, id)}</For>
                </div>
              </Show>
              <ScaleKeys root={k().root} scale={k().scale} known={k().from !== 'none'} />
            </div>
          </div>
          <div class="keyfoot">
            <Show when={k().from === 'set'}>
              <button class="smallbtn" title={t('b.sk.clearTip')} onClick={() => { commit([setKeyOp(null, k().scale)], t('b.sk.cleared')); setOpen(null); }}>{t('b.sk.clear')}</button>
            </Show>
            <Show when={k().from !== 'set' && hasAudio()}>
              <button title={t('u.detectKey')} class="smallbtn" onClick={() => { setOpen(null); A.openMusicAnalysis({}); }}>{t('a.tb.detectProj')}</button>
            </Show>
          </div>
          <div class="tpnote">{t('b.pr.songKeyNote')}</div>
        </div>
      </Portal>)}</Show>
    </div>
  );
}
