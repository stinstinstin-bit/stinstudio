// One floating sample editor for Playlist audio clips and Channel Rack sampler channels.
import { previewInk, skin } from '../lib/color';
import { STRETCH_MODES, stretchMode } from '../lib/stretchModes';
import type { StretchMode } from '../api/types';
import { ChopChip, ChopFace, ChopLoadChip } from './SuiteInstruments';
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { be } from '../api/backend';
import { CLIP_PITCH, SAMPLE_ROOT, SAMPLER, samplerDefault, type AutoTarget, type Channel, type Clip, type Id, type Op, type SamplerState, type Source } from '../api/types';
import { fitClip, MIN_CLIP_LEN, muteOps, nearestFit, putSoundClips, TOTAL, warpActive } from '../lib/clipOps';
import { baseName, clamp, dbg, dbText, panText } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { envelopeGraph, msText, STAGES, TENSION_KEY, type Bent, type Stage } from '../lib/sampler';
import * as A from '../state/actions';
import * as CA from '../state/comp';
import { takeAt, takeSeconds, usedBeats } from '../lib/comp';
import { autoDisplay, autoTweak, autoWheel, controlMenu, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { locateMatches } from '../state/locate';
import { openStems } from '../state/stems';
import { openCleanup } from '../state/cleanup';
import { commit, Gesture } from '../state/edit';
import { audition, chanById, chanOp, chanSource, replaceWithFile, samplerFromClip } from '../state/pattern';
import { getPeaks, peaksVersion, waveRange } from '../state/peaks';
import { insName, plain, S } from '../state/store';
import { tele } from '../state/telemetry';
import { closeDeviceDock, openMenu, say, setU, U, type SampleTarget } from '../state/ui';
import { showInsert } from '../state/mixView';
import { track } from '../ui/drag';
import { addFrameTask, fitCanvas, Layer } from '../ui/frameLoop';
import { channelIcon, InstIcon, sampleIcon } from '../ui/instIcons';
import { InsertPicker } from '../ui/InsertPicker';
import { Knob, type KnobSize } from '../ui/Knob';
import { PianoKeys, type KeyPlayer } from '../ui/PianoKeys';
import { NOTE_NAMES, noteName } from '../lib/pitch';
import { requestInfo, sampleInfo } from '../state/sampleInfo';
import { accent, cutLook, rgba, T, theme } from '../ui/theme';
import { chanHeardInsert, ChannelHeadStrip } from './ChannelWindow';
import { ChannelFrame } from './ChannelFrame';
import { outerZ } from '../state/winOrder';
import { SlicePanel } from './SlicePanel';
import { FunctionsPage, funcActive, funcRange } from './ChannelFunc';
import { cutActive, cutByOf, withCut, withCutBy } from '../lib/cutGroups';
import { ModPage, targetOn } from './SamplerMod';
import { WindowBoundary } from '../ui/PanelBoundary';

type SampleChannel = Extract<Channel, { kind: 'sample' }>;
type Fade = 'fadeIn' | 'fadeOut';
type Handle = 'start' | 'end' | Fade;

export function SampleEditor() {
  // Remount controls when the target changes, so an in-progress gesture keeps its original target.
  const target = createMemo(() => {
    const ed = U.editor;
    return ed ? { kind: ed.kind, id: ed.id } : null;
  });
  // a failure of the window itself (its title bar, its body) keeps a frame that moves and closes
  return (
    <Show when={target()} keyed>{ed => (
      <WindowBoundary name={t('d.ui.pn.sample')} class="chanwin smpwin" geom={() => U.editor} z={outerZ(U.editor?.z ?? 0)} front={() => A.editorFront()} close={A.closeEditor}
        closeTip={t('d.smp.close')} move={(x, y) => setU('editor', e => e && { ...e, x, y })}>
        <EditorTarget target={ed} />
      </WindowBoundary>
    )}</Show>
  );
}

function EditorTarget(props: { target: SampleTarget }) {
  const id = props.target.id;
  if (props.target.kind === 'clip') {
    // a Playlist clip, or a Session slot's (its edits go to the slot: state/edit `slotEdits`)
    const any = () => S.project.clips.find(c => c.id === id) ?? S.project.stin?.session?.slots?.find(s => s.clip.id === id)?.clip;
    const clip = () => { const c = any(); return c?.kind === 'audio' ? c : undefined; };
    const source = () => {
      const ref = clip()?.ref;
      return S.project.sources.find(s => s.id === ref);
    };
    // a comp clip shows its takes; flattened, the same clip is an audio clip and the window follows it
    const comp = () => { const c = any(); return c?.kind === 'comp' && CA.compById(c.ref) ? c : undefined; };
    return <Show when={!!comp()} fallback={<Show when={clip() && source()}><ClipSample clip={() => clip()!} source={() => source()!} /></Show>}>
      <CompSample id={id} clip={() => comp()!} />
    </Show>;
  }
  const channel = () => { const c = chanById(id); return c?.kind === 'sample' ? c : undefined; };
  return <Show when={channel()}>{c => <ChannelSample channel={c} />}</Show>;
}

type WaveRegion = { start: number; end: number; fadeIn: number; fadeOut: number };
type DragEdit = { op: Op; status: string };
interface WaveProps {
  source: () => Source | undefined;
  color: () => string;
  normalized: () => boolean;
  reversed: () => boolean;
  gain?: () => number;
  region: () => WaveRegion;
  preview: () => void;
  previewPosition?: () => number | null;
  title: TranslationKey;
  drag: (handle: Handle) => (delta: number) => DragEdit | undefined;
  reset?: (handle: Handle) => void;
  /** Shown only: no region or fade markers to drag (a comp's take, whose edges the comp decides). */
  readOnly?: boolean;
  /** A sampler's loop, in the waveform's display fractions; null while it plays once. `xfade`
   *  is the crossfade's width before the loop (after it when the sample plays reversed). */
  loop?: () => { start: number; end: number; xfade: number; pingpong: boolean; reversed: boolean } | null;
  loopDrag?: (handle: LoopHandle) => (delta: number) => DragEdit | undefined;
}
type LoopHandle = 'loopStart' | 'loopEnd' | 'loopMove' | 'loopXfade';
const LOOP_LABELS = { loopStart: 'b.sm.loopStart', loopEnd: 'b.sm.loopEnd', loopMove: 'b.sm.loopMove', loopXfade: 'b.sm.loopXfade' } as const;

/** The behaviour behind the rows every sample window shows (see `EditorFrame`). */
interface SampleRows {
  /** Trim silence: the region to where the sound is. */
  trim: () => void;
  /** No clicks: short fades at both ends, on or off. */
  fades: { on: () => boolean; set: (on: boolean) => void };
  /** Make it loud: normalize, on or off. */
  loud: { on: () => boolean; set: (on: boolean) => void };
  /** Fit to the nearest whole length (`len` beats): on while it is that long; `why` it cannot be done now. */
  fit: { len: () => number; on: () => boolean; toggle: () => void; why?: () => string | null };
  /** The Length chip's text and its menu. */
  length: { text: () => string; menu: (e: MouseEvent) => void };
  /** `hidden`: while it would do nothing (a sampler at its recorded length), it is not drawn at all. */
  keepPitch: { on: () => boolean; set: (on: boolean) => void; tip: () => TranslationKey; disabled?: () => boolean; hidden?: () => boolean };
  /** Between Keep its pitch and Fine: what one kind alone has there (a clip's Follow the song's tempo and render status). */
  lengthExtra?: JSX.Element;
  fine: JSX.Element;
  /** Fade in and Fade out as knobs (FL's IN and OUT): the same values as the corner handles of the waveform,
   *  tied to the ends of the sound. Both kinds have them. */
  fadeKnobs: JSX.Element;
  /** A sampler's note envelope as knobs (FL's envelope knobs), behind its switch. A clip has no notes, so none. */
  envelope?: { knobs: JSX.Element; on: () => boolean; toggle: () => void };
}

function EditorFrame(props: {
  embeddedWidth?: number;
  name: string; description: string; color: string; icon: JSX.Element; wave: WaveProps;
  fileInfo: JSX.Element; fileAction?: JSX.Element;
  /** Tools for this sound (pitch editor, stems, pitch correction), beside the file name. */
  tools?: JSX.Element; channelId?: number;
  /** The mixer insert this sound is heard through: a double-click on the header shows it in the mixer. */
  insert: () => Id | null | undefined;
  toggle: (key: 'reverse' | 'norm') => void;
  /** The header strip (FL's channel settings strip): pan, volume, pitch, the mixer box. */
  head: JSX.Element;
  /** What a clip and a sampler both have, drawn here once: the Quick fixes and the Length row. Each
   *  kind supplies only what its buttons do to its own data. */
  rows: SampleRows;
  /** Rows only this kind has, after the shared ones (a sampler's play modes). */
  details?: JSX.Element;
  /** A sampler's volume envelope: a second page, behind Sample | Envelope tabs (FL's SMP and INS pages). */
  envelope?: { on: () => boolean; page: () => JSX.Element };
  /** More icons beside Reverse on the waveform (a sampler's polarity and stereo swap). */
  toggles?: JSX.Element;
  /** The channel's Functions page (FL's Miscellaneous settings): key range, mono, arp, echo. */
  functions?: { on: () => boolean; page: () => JSX.Element };
  /** A sampler's slice mode: a third page (FL Slicex, Simpler's Slice); `on` while the channel has slices. */
  slices?: { on: () => boolean; page: () => JSX.Element };
  /** The keyboard at the bottom (FL Channel settings): plays the sample; right-click a key sets its root. */
  keys: { player: KeyPlayer; root: () => number; setRoot: (key: number) => void; range?: () => readonly [number, number] | undefined };
}) {
  const editor = () => props.embeddedWidth ? { x: 0, y: 0, w: props.embeddedWidth, z: 0 } : U.editor!;
  // the key the sample sounds in, when the library's analysis knows it (from its name, or by listening): a quiet
  // mark on the keyboard at the nearest such key to the root, and one click makes it the root
  const path = () => props.wave.source()?.path;
  effect(() => { const p = path(); if (p) void requestInfo([p]); });
  const sampleKey = () => { const p = path(); return (p ? sampleInfo(p)?.key : undefined) ?? null; };
  const keyHint = () => {
    const k = sampleKey(); if (!k) return null;
    const r = props.keys.root(), d = (((k.root - r) % 12) + 12) % 12;
    return clamp(r + (d > 6 ? d - 12 : d), 0, 127);
  };
  const keyText = () => { const k = sampleKey()!; return NOTE_NAMES[k.root] + ' ' + t(k.minor ? 'b.sc.minor' : 'b.sc.major').toLowerCase(); };
  const move = (x: number, y: number) => setU('editor', ed => ed && { ...ed, x, y });
  const resize = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const start = editor().w, sx = e.clientX;
    track(ev => {
      const max = window.innerWidth - 20;
      const w = clamp(start + ev.clientX - sx, Math.min(520, max), max);
      setU('editor', ed => ed && { ...ed, w, x: clamp(ed.x, 0, window.innerWidth - w) });
    }, null, 'ew-resize');
  };

  return (
    <ChannelFrame class="smpwin" embedded={!!props.embeddedWidth} editor={!props.embeddedWidth} geom={editor} front={props.embeddedWidth ? () => {} : () => A.editorFront()} move={props.embeddedWidth ? () => {} : move} close={props.embeddedWidth ? () => closeDeviceDock() : A.closeEditor} closeTip={t('d.smp.close')} channelId={props.channelId}
      icon={props.icon} color={skin(props.color)} name={props.name} description={props.description} showInsert={() => showInsert(props.insert())}
      strip={props.head}
      // a clip's preview plays on its own: a second click stops it
      preview={{ act: () => (props.channelId == null && U.previewing ? void be().previewStop() : props.wave.preview()), stop: () => props.channelId == null && U.previewing, disabled: () => !props.wave.source() }}
      boundary={t('d.ui.pn.sample')} resize={props.embeddedWidth ? undefined : { start: resize, tip: t('d.smp.resize') }}>
      {/* a sampler's pages; a Playlist clip has the one page, so no tab row */}
      <Show when={props.envelope}>
      <div class="smptabrow">
        <div class="seg smptabs" role="tablist" aria-label={t('b.sm.tabs')}>
          <button title={t('u.sampleTab')} role="tab" aria-selected={page() === 'sample' ? 'true' : 'false'} class={{ on: page() === 'sample' }} onClick={() => setPage('sample')}>{t('b.sm.tabSample')}</button>
          <Show when={props.envelope}>{env => (
            <button role="tab" aria-selected={page() === 'env' ? 'true' : 'false'} class={{ on: page() === 'env' }} onClick={() => setPage('env')}
              title={t(env().on() ? 'b.sm.tabEnvOn' : 'b.sm.tabEnvOff')}>
              {t('b.sm.tabEnv')}<i class={['envdot', { lit: env().on() }]} />
            </button>
          )}</Show>
          <Show when={props.slices}>{sl => (
            <button role="tab" aria-selected={page() === 'slice' ? 'true' : 'false'} class={{ on: page() === 'slice' }} onClick={() => setPage('slice')}
              title={t(sl().on() ? 'd.sl.tabOn' : 'd.sl.tabOff')}>
              {t('d.sl.tab')}<i class={['envdot', { lit: sl().on() }]} />
            </button>
          )}</Show>
          <Show when={props.functions}>{fn => (
            <button role="tab" aria-selected={page() === 'func' ? 'true' : 'false'} class={{ on: page() === 'func' }} onClick={() => setPage('func')}
              title={t(fn().on() ? 'b.fn.tabOn' : 'b.fn.tabOff')}>
              {t('b.fn.tab')}<i class={['envdot', { lit: fn().on() }]} />
            </button>
          )}</Show>
        </div>
      </div>
      </Show>
      <Show when={props.slices && page() === 'slice'}>{props.slices!.page()}</Show>
      <Show when={props.functions && page() === 'func'}>{props.functions!.page()}</Show>
      <Show when={!(props.slices && page() === 'slice') && !(props.functions && page() === 'func')}>
      <Show when={props.envelope && page() === 'env'} fallback={<>
        <div class="shquick smpquick">
          <span class="shql">{t('b.q.title')}</span>
          <QuickBtn label="b.q.trim" tip="b.q.trimTip" act={props.rows.trim} />
          <QuickBtn label="b.q.noClicks" tip="b.q.noClicksTip" on={props.rows.fades.on} act={() => props.rows.fades.set(!props.rows.fades.on())} />
          <QuickBtn label="b.q.loud" tip="b.q.loudTip" on={props.rows.loud.on} act={() => props.rows.loud.set(!props.rows.loud.on())} />
          <QuickBtn label="b.q.bar" tip="b.q.barTip" text={() => t('b.q.fit', { len: fitLabel(props.rows.fit.len()) })} tipText={() => t('b.q.fitTip', { len: fitLabel(props.rows.fit.len()) })}
            on={props.rows.fit.on} act={props.rows.fit.toggle} why={props.rows.fit.why} />
        </div>
        <div class="smpwavebox">
          <SampleWave {...props.wave} />
          <div class="wtools">
            <button class={['ib', { on: props.wave.reversed() }]} aria-pressed={props.wave.reversed() ? 'true' : 'false'} title={t('b.sm.reverseTitle')} aria-label={t('b.sm.reverse')}
              onClick={() => props.toggle('reverse')}>
              <svg width="15" height="13" viewBox="0 0 16 14" aria-hidden="true"><path d="M14 4H3M6 1 3 4l3 3M2 10h11M10 7l3 3-3 3" fill="none" stroke="currentColor" stroke-width="1.5" /></svg>
            </button>
            {props.toggles}
          </div>
        </div>
        <div class="chsrc">
          <span class="ell" title={props.wave.source()?.path ?? ''}>{baseName(props.wave.source()?.path ?? '') || t('b.cw.noFile')}</span>
          <span class="mono">{props.fileInfo}</span>
          {props.fileAction}
          {props.tools}
        </div>
        <div class="smprow smpfit">
          <span class="tag9">{t('d.smp.len')}</span>
          <button class="chip smplen" aria-haspopup="menu" title={t('b.sm.lenTip')} onClick={e => props.rows.length.menu(e)}>
            <span>{props.rows.length.text()}</span>
            <svg width="9" height="9" viewBox="0 0 10 10" aria-hidden="true"><path d="M2 3.5 5 6.5 8 3.5" fill="none" stroke="currentColor" stroke-width="1.5" /></svg>
          </button>
          <Show when={!props.rows.keepPitch.hidden?.()}>
            <Check on={props.rows.keepPitch.on} label="b.sm.keepPitch" tip={props.rows.keepPitch.tip()} disabled={props.rows.keepPitch.disabled} set={props.rows.keepPitch.set} />
          </Show>
          {props.rows.lengthExtra}
          <span class="sp" />
          {props.rows.fine}
        </div>
        <div class="smprow smpenvrow" data-fades-row>
          <span class="tag9">{t('b.sm.fadesRow')}</span>
          <div class="smpenvknobs">{props.rows.fadeKnobs}</div>
          {/* a sampler's envelope: only its switch until it is on, so nothing sits there dimmed */}
          <Show when={props.rows.envelope}>{env => <>
            <span class="sp" />
            <button class={['smptog', { on: env().on() }]} data-envelope-switch aria-pressed={env().on() ? 'true' : 'false'} title={t('b.sm.envTitle')} onClick={() => env().toggle()}>{t('b.sm.env')}</button>
          </>}</Show>
        </div>
        <Show when={props.rows.envelope?.on() && props.rows.envelope}>{env => (
          <div class="smprow smpenvrow" data-envelope-row>
            <span class="tag9">{t('b.sm.env')}</span>
            <div class="smpenvknobs">{env().knobs}</div>
          </div>
        )}</Show>
        {props.details}
      </>}>{props.envelope!.page()}</Show>
      </Show>
      <div class="pkhead">
        <span>{t('b.pk.root')}</span>
        <b class="mono">{noteName(props.keys.root())}</b>
        <Show when={sampleKey()}>
          <button class={['pkkey', { is: keyHint() === props.keys.root() }]} data-sample-key disabled={keyHint() === props.keys.root()}
            title={t(keyHint() === props.keys.root() ? 'b.pk.keyIsRoot' : sampleKey()!.from === 'name' ? 'b.pk.keyTipName' : 'b.pk.keyTipAudio', { note: noteName(keyHint()!) })}
            onClick={() => props.keys.setRoot(keyHint()!)}><i />{t('b.pk.key', { key: keyText() })}</button>
        </Show>
        <span class="hint">{t('b.pk.rootHint')}</span>
      </div>
      <PianoKeys player={props.keys.player} lo={36} hi={96} root={props.keys.root()} onRoot={props.keys.setRoot} range={props.keys.range?.()}
        hint={keyHint() ?? undefined} hintTitle={sampleKey() ? t('b.pk.key', { key: keyText() }) : undefined} />
    </ChannelFrame>
  );
}

const HANDLE_LABELS = { start: 'd.smp.regstart', end: 'd.smp.regend', fadeIn: 'd.smp.fadein.tip', fadeOut: 'd.smp.fadeout.tip' } as const;
const FADE_LABELS = { fadeIn: 'd.smp.k.fadein', fadeOut: 'd.smp.k.fadeout' } as const;
const HANDLES = ['start', 'end', 'fadeIn', 'fadeOut'] as const;

function SampleWave(props: WaveProps) {
  let box!: HTMLDivElement, canvas!: HTMLCanvasElement, line!: HTMLDivElement;
  const layer = new Layer();
  let dirty = true, epoch = -1;

  effect(() => {
    props.source(); props.color(); props.normalized(); props.reversed(); props.gain?.();
    props.region(); props.loop?.(); peaksVersion();
    dirty = true;
  });
  onMount(() => {
    const observer = new ResizeObserver(() => { dirty = true; });
    observer.observe(box);
    const stop = addFrameTask(() => {
      if (epoch !== theme.epoch) { epoch = theme.epoch; dirty = true; }
      if (dirty) { dirty = false; draw(); }
      if (!props.previewPosition) return;
      const pos = props.previewPosition();
      line.style.opacity = pos == null ? '0' : '1';
      if (pos != null) line.style.transform = `translateX(${pos * box.clientWidth}px)`;
    });
    onCleanup(() => { observer.disconnect(); stop(); });
  });

  const draw = () => {
    const w = box.clientWidth, h = box.clientHeight;
    if (!w || !h) return;
    fitCanvas(canvas, w, h);
    const g = canvas.getContext('2d')!, dpr = window.devicePixelRatio || 1;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    const src = props.source(), norm = props.normalized(), rev = props.reversed();
    const overview = src && getPeaks(src.id, norm, rev), gain = props.gain?.() ?? 1, color = props.color();
    const key = [src?.id, norm, rev, gain, color, peaksVersion()].join('|');
    const image = layer.get(w, h, key, (l, lw, lh) => {
      l.fillStyle = T.viz; l.fillRect(0, 0, lw, lh);
      l.fillStyle = T.vizGrid2; l.fillRect(0, Math.floor(lh / 2), lw, 1);
      if (!src || !overview) return;
      // one column per device pixel: a short sample is drawn from detail of its samples (the
      // overview gives a one-shot a few dozen columns, a staircase); it draws until that arrives
      const bins = overview.length / 2, mid = lh / 2, amp = mid * 0.95, cols = Math.max(1, Math.round(lw * dpr));
      const wave = waveRange(src.id, norm, rev, overview, bins / cols);
      l.fillStyle = (cutLook() || theme.light) ? previewInk(color, theme.light) : skin(color); l.beginPath();
      for (let k = 0; k < cols; k++) {
        const [mn, mx] = wave(k / cols * bins, (k + 1) / cols * bins);
        const y1 = mid - clamp(mx * gain, 0, 1) * amp, y2 = mid - clamp(mn * gain, -1, 0) * amp;
        l.rect(k / dpr, y1, 1 / dpr, Math.max(0.6, y2 - y1));
      }
      l.fill();
    });
    g.drawImage(image, 0, 0, w, h);
    if (!src) return;

    const { start, end, fadeIn, fadeOut } = props.region();
    const a = start * w, b = end * w, fi = fadeIn * w, fo = fadeOut * w;
    g.fillStyle = T.shade; g.beginPath();
    g.moveTo(a, h); g.lineTo(a + fi, 0); g.lineTo(a, 0); g.closePath();
    g.moveTo(b - fo, 0); g.lineTo(b, h); g.lineTo(b, 0); g.closePath(); g.fill();
    g.strokeStyle = T.ink; g.lineWidth = 1.5; g.beginPath();
    if (fi) { g.moveTo(a, h); g.lineTo(a + fi, 0); }
    if (fo) { g.moveTo(b - fo, 0); g.lineTo(b, h); }
    g.stroke();
    g.fillStyle = rgba(T.viz, 0.78); g.fillRect(0, 0, a, h); g.fillRect(b, 0, w - b, h);

    g.fillStyle = T.fgHi;
    g.fillRect(Math.round(a), 0, 1, h); g.fillRect(Math.round(a), 0, 6, 6);
    g.fillRect(Math.round(b) - 1, 0, 1, h); g.fillRect(Math.round(b) - 6, h - 6, 6, 6);

    // the loop: a green band with its bar along the bottom, and the crossfade's wedge
    const lp = props.loop?.();
    if (lp) {
      const la = lp.start * w, lb = lp.end * w, xw = lp.xfade * w, bar = 12;
      g.fillStyle = rgba(accent.color, 0.1); g.fillRect(la, 0, lb - la, h);
      if (xw > 0.5) {
        g.fillStyle = rgba(accent.color, 0.24); g.beginPath();
        if (lp.reversed) { g.moveTo(lb + xw, h); g.lineTo(lb, bar); g.lineTo(lb, h); }
        else { g.moveTo(la - xw, h); g.lineTo(la, bar); g.lineTo(la, h); }
        g.closePath(); g.fill();
      }
      g.fillStyle = skin(accent.color);
      g.fillRect(Math.round(la), 0, 1.5, h); g.fillRect(Math.round(lb) - 1, 0, 1.5, h);
      g.fillRect(la, h - bar, lb - la, bar);
      // its direction on the bar: one arrow, or two for ping-pong
      const m = (la + lb) / 2, y = h - bar / 2;
      g.strokeStyle = T.viz; g.lineWidth = 1.5; g.beginPath();
      g.moveTo(m - 16, y); g.lineTo(m + 16, y); g.moveTo(m + 12, y - 3); g.lineTo(m + 16, y); g.lineTo(m + 12, y + 3);
      if (lp.pingpong) { g.moveTo(m - 12, y - 3); g.lineTo(m - 16, y); g.lineTo(m - 12, y + 3); }
      g.stroke();
    }
  };
  const loopAt = (e: MouseEvent) => (e.target as HTMLElement).closest<HTMLElement>('[data-loop-handle]')?.dataset.loopHandle as LoopHandle | undefined;
  const loopDown = (e: PointerEvent, handle: LoopHandle) => {
    if (e.button !== 0 || !props.loopDrag) return;
    e.preventDefault(); e.stopPropagation();
    const edit = props.loopDrag(handle), sx = e.clientX, width = box.clientWidth;
    const gesture = new Gesture(t(LOOP_LABELS[handle]));
    track(ev => {
      const next = edit((ev.clientX - sx) / width);
      if (next) { gesture.update([next.op]); say(next.status); }
    }, () => gesture.end(), handle === 'loopMove' ? 'grabbing' : 'ew-resize');
  };

  const handleAt = (e: MouseEvent) => (e.target as HTMLElement).closest<HTMLElement>('[data-sample-handle]')?.dataset.sampleHandle as Handle | undefined;
  const down = (e: PointerEvent) => {
    if (e.button !== 0 || !props.source()) return;
    const lh = loopAt(e);
    if (lh) { loopDown(e, lh); return; }
    const handle = handleAt(e);
    if (!handle) { props.preview(); return; }
    e.preventDefault(); e.stopPropagation();
    const edit = props.drag(handle), sx = e.clientX, width = box.clientWidth;
    const gesture = new Gesture(t(HANDLE_LABELS[handle]));
    track(ev => {
      const next = edit((ev.clientX - sx) / width);
      if (next) { gesture.update([next.op]); say(next.status); }
    }, () => gesture.end(), 'ew-resize');
  };
  const position = (handle: Handle) => {
    const { start, end, fadeIn, fadeOut } = props.region();
    switch (handle) {
      case 'start': return start;
      case 'end': return end;
      case 'fadeIn': return start + fadeIn;
      case 'fadeOut': return end - fadeOut;
    }
  };

  return (
    <div ref={box} class="smpwave" title={t(props.title)} onPointerDown={down}
      // only on a marker: two clicks on the waveform are two auditions (FL), never a reset of the trim
      onDblClick={e => { const h = handleAt(e); if (h) props.reset?.(h); }}>
      <canvas ref={canvas} />
      <Show when={props.source() && !props.readOnly}>
        <For each={HANDLES}>{handle => <div data-sample-handle={handle} title={t(HANDLE_LABELS[handle])}
          style={{ left: position(handle) * 100 + '%' }} />}</For>
      </Show>
      <Show when={props.source() && props.loop?.()}>{lp => <>
        <div data-loop-handle="loopMove" class="smploopbar" title={t('b.sm.loopMove')} style={{ left: lp().start * 100 + '%', width: (lp().end - lp().start) * 100 + '%' }} />
        <div data-loop-handle="loopStart" class="smploopedge" title={t('b.sm.loopStart')} style={{ left: lp().start * 100 + '%' }} />
        <div data-loop-handle="loopEnd" class="smploopedge" title={t('b.sm.loopEnd')} style={{ left: lp().end * 100 + '%' }} />
        <div data-loop-handle="loopXfade" class="smpxfade" title={t('b.sm.loopXfade')}
          style={{ left: (lp().reversed ? lp().end + lp().xfade : lp().start - lp().xfade) * 100 + '%' }} />
      </>}</Show>
      <Show when={props.previewPosition}><div ref={line} class="smppreview" /></Show>
    </div>
  );
}

interface SampleKnobProps {
  id: string; label: TranslationKey; title?: TranslationKey; position: () => number; display: () => string;
  op: (position: number) => Op; wheelOp?: (position: number) => Op; zero?: number; defaultPosition: number;
  target?: () => AutoTarget; color?: () => string; arc?: string; menuTip?: TranslationKey;
  /** `hd`: the window header's small knob. */
  size?: KnobSize;
  headerValueChars?: number;
}

/** The warp type of a stretch that keeps its pitch, and the one amount some types have. */
function WarpType(props: { id: string; mode: StretchMode | undefined; amount: number | undefined; set: (m: StretchMode) => void; amountOp: (v: number) => Op }) {
  const m = () => stretchMode(props.mode);
  return <>
    <button class="chip smplen" aria-haspopup="menu" aria-label={t('b.sm.wt.title')} title={t(m().tip)} onClick={e => {
      const r = e.currentTarget.getBoundingClientRect();
      openMenu(r.left, r.bottom + 2, [{ t: 'title', label: t('b.sm.wt.title') },
        ...STRETCH_MODES.map(x => ({ t: 'item' as const, label: t(x.label), title: t(x.tip), checked: x === m(), act: () => props.set(x.id) }))]);
    }}>
      <span>{t(m().label)}</span>
      <svg width="9" height="9" viewBox="0 0 10 10" aria-hidden="true"><path d="M2 3.5 5 6.5 8 3.5" fill="none" stroke="currentColor" stroke-width="1.5" /></svg>
    </button>
    <Show when={m().amount}>
      <SampleKnob size="hd" id={props.id + 'warpAmount'} label={m().amount!} title={m().id === 'beats' ? 'b.sm.wt.ringTip' : 'b.sm.wt.grainTip'} position={() => props.amount ?? 0.5}
        display={() => Math.round((props.amount ?? 0.5) * 100) + ' %'} defaultPosition={0.5} op={v => props.amountOp(Math.round(v * 100) / 100)} />
    </Show>
  </>;
}

function SampleKnob(props: SampleKnobProps) {
  let gesture: Tweak | null = null;
  const label = () => t(props.label);
  const reset = () => commit([props.op(props.defaultPosition)], label());
  const staticOps = (v: number) => [props.op(v)];
  return <Knob key={props.id} size={props.size} headerValueChars={props.headerValueChars} color={props.arc} label={label()} title={t(props.title ?? 'd.smp.knob.tip')}
    t={props.position} text={props.display} zero={props.zero == null ? undefined : () => props.zero!}
    automated={() => !!props.target && isAutomated(props.target())}
    overridden={() => !!props.target && isOverridden(props.target())}
    locate={() => !!props.target && locateMatches(props.target())}
    onMenu={props.target || props.menuTip ? (x, y) => {
      if (props.target) paramMenu(x, y, props.target(), reset, props.color?.());
      else if (props.menuTip) controlMenu(x, y, label(), reset, t(props.menuTip));
    } : undefined}
    onStart={() => { gesture = autoTweak(props.target?.() ?? null, label(), staticOps); }}
    onChange={v => { gesture?.move(v); say(label() + ' ' + props.display()); }}
    onEnd={() => { gesture?.end(); gesture = null; }}
    onReset={reset}
    onWheel={v => autoWheel(props.target?.() ?? null, props.id, label(), v, staticOps)} />;
}


/** How a sampler plays its part: a picture and a sentence each (FL's SMP loop modes, Simpler's). */
const PLAY_TILES: { mode: number; label: TranslationKey; tip: TranslationKey; path: string }[] = [
  { mode: 0, label: 'b.sm.oneShot', tip: 'b.sm.oneShotTip', path: 'M2 11h30M28 7l4 4-4 4' },
  { mode: 1, label: 'b.sm.forward', tip: 'b.sm.forwardTip', path: 'M6 5h20a5 5 0 0 1 0 10H6a5 5 0 0 1 0-10M10 2 6 5l4 3' },
  { mode: 2, label: 'b.sm.pingPong', tip: 'b.sm.pingPongTip', path: 'M4 11h28M8 7l-4 4 4 4M28 7l4 4-4 4' },
];
/** Beside Reverse on the waveform, for a sampler and a Playlist clip alike: polarity, and the stereo swap of a stereo file. */
function WaveToggles(props: { polarity: () => boolean; swap: () => boolean; stereo: () => boolean; setPolarity: (on: boolean) => void; setSwap: (on: boolean) => void }) {
  return <>
    <button class={['ib', { on: props.polarity() }]} data-polarity aria-pressed={props.polarity() ? 'true' : 'false'} title={t('b.sm.polarityTitle')} aria-label={t('b.sm.polarity')}
      onClick={() => props.setPolarity(!props.polarity())}>
      <svg width="15" height="15" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="5" fill="none" stroke="currentColor" stroke-width="1.5" /><path d="M3 13 13 3" stroke="currentColor" stroke-width="1.5" /></svg>
    </button>
    <Show when={props.stereo()}>
      <button class={['ib', { on: props.swap() }]} data-swap aria-pressed={props.swap() ? 'true' : 'false'} title={t('b.sm.swapTitle')} aria-label={t('b.sm.swap')}
        onClick={() => props.setSwap(!props.swap())}>
        <svg width="26" height="13" viewBox="0 0 26 13" aria-hidden="true"><text x="0" y="10.5" font-size="10" font-weight="600" font-family="var(--mono), monospace" fill="currentColor">L</text><text x="20" y="10.5" font-size="10" font-weight="600" font-family="var(--mono), monospace" fill="currentColor">R</text><path d="M8.5 4.5h8M14.5 2.5l2 2-2 2M17.5 9h-8M11.5 7l-2 2 2 2" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" /></svg>
      </button>
    </Show>
  </>;
}
/** A quick fix over the waveform: one click does it (lit while it holds, for a toggle). */
function QuickBtn(props: { label: TranslationKey; tip: TranslationKey; act: () => void; on?: () => boolean; why?: () => string | null;
  /** Its text and tooltip when they depend on the sample (Fit to the nearest whole length). */
  text?: () => string; tipText?: () => string }) {
  // `why` is the reason it cannot be done now: the button dims, and a hover or a click says it
  const why = () => props.why?.() || null;
  return <button class={['shq', { on: !!props.on?.(), dis: !!why() }]} data-quick={props.label} title={why() ?? props.tipText?.() ?? t(props.tip)} aria-disabled={why() ? 'true' : undefined}
    aria-pressed={props.on ? (props.on() ? 'true' : 'false') : undefined} onClick={() => { const w = why(); if (w) say(w); else props.act(); }}>{props.text?.() ?? t(props.label)}</button>;
}
/** A labelled checkbox in the app's style. */
function Check(props: { on: () => boolean; label: TranslationKey; tip?: TranslationKey; disabled?: () => boolean; set: (on: boolean) => void }) {
  return <button class={['smpchk', { on: props.on(), dis: !!props.disabled?.() }]} role="checkbox" aria-checked={props.on() ? 'true' : 'false'} disabled={props.disabled?.()}
    title={props.tip ? t(props.tip) : undefined} onClick={() => props.set(!props.on())}><i />{t(props.label)}</button>;
}
/** Where the sound starts and ends in the file (fractions), past near-silence at both ends: null while the peaks load. */
function audibleSpan(id: Id): [number, number] | null {
  const pk = getPeaks(id); if (!pk) return null;
  const bins = pk.length / 2, loud = (i: number) => Math.max(Math.abs(pk[2 * i]), Math.abs(pk[2 * i + 1])) > 0.01;
  let a = 0, b = bins - 1;
  while (a < bins && !loud(a)) a++;
  while (b > a && !loud(b)) b--;
  if (a >= bins) return null;
  return [Math.max(0, (a - 1) / bins), Math.min(1, (b + 2) / bins)];
}
const fitLabel = (b: number) => b < 4 ? t(b <= 1 ? 'd.smp.fit.beat' : 'd.smp.fit.beats', { n: b === 0.25 ? '1/4' : b === 0.5 ? '1/2' : b }) : t(b === 4 ? 'd.smp.fit.bar' : b < 20 ? 'd.smp.fit.bars' : 'd.smp.fit.barsMany', { n: b / 4 });
/** The Length menu: beats, then whole bars (FL's TIME → Beat / Bar). */
const LENGTHS = [1, 2, 4, 8, 12, 16, 32] as const;
/** A fade knob's travel: 0 to the longest fade there is room for (`max`, any unit), finer at the short end. */
const fadeToT = (value: number, max: number) => max > 0 ? Math.sqrt(clamp(value / max, 0, 1)) : 0;
const fadeFromT = (position: number, max: number) => max * clamp(position, 0, 1) ** 2;
const fileFormat = (src: Source) => Math.round(src.sr / 100) / 10 + ' kHz · ' + (src.ch === 1 ? 'mono' : 'stereo');
const pitchText = (v: number, unit: string) => (v > 0 ? '+' : '') + v + ' ' + unit;

function ClipSample(props: { clip: () => Clip; source: () => Source }) {
  const c = props.clip, src = props.source;
  const id = 'clip' + c().id;
  const spb = () => 60 / S.project.bpm, stretch = () => c().stretch ?? 1;
  const durB = () => src().dur / spb() * stretch();
  const seconds = (b: number) => b * spb() / stretch();
  const trackInsert = () => S.project.tracks[c().track]?.insert ?? 0;
  // the clip's own insert (every clip of the sample shares it), else its track's
  const insert = () => { const own = c().insert; return own != null && S.project.inserts.some(m => m.id === own) ? own : trackInsert(); };
  const busy = () => c().id in S.stretching;
  // a clip has the Sample page only (the others are about notes, which it does not have)
  onMount(() => setPage('sample'));
  const [making, setMaking] = createSignal(false);
  /** This clip as a Channel Rack sampler, shown in this window's place on the tab that asked for it. */
  const toSampler = async () => {
    if (making()) return;
    setMaking(true);
    const clipId = c().id;
    try {
      const ch = await samplerFromClip(clipId);
      // a render can take a while: the window may have been closed, or given to another sound, meanwhile
      const ed = U.editor;
      if (ch != null && ed?.kind === 'clip' && ed.id === clipId) A.openSampleEditor({ kind: 'channel', id: ch });
    } finally { setMaking(false); }
  };
  // the sound (volume, pan, pitch, normalize, reverse) is the sample's: every clip of it follows (FL)
  const siblings = () => S.project.clips.filter(x => x.kind === 'audio' && x.ref === c().ref);
  const put = (patch: Partial<Clip>): Op => putSoundClips(siblings().map(x => plain(x)), plain(c()), patch);
  // every click on the waveform plays from the top (FL); the header's ■ stops
  // not a Browser preview: the status line must not keep showing the last sample's waveform
  const preview = () => { setU('previewPath', null); void be().previewClip(c().id).catch(e => say(String(e))); };
  const previewPosition = () => {
    const f = tele.frame;
    if (!f.previewing || f.previewPos < 0) return null;
    const rendered = (c().pitch || (stretch() !== 1 && !c().resample)) && !busy();
    return clamp(f.previewPos / (src().dur * (rendered && !c().resample ? stretch() : 1)), 0, 1);
  };
  const drag = (handle: Handle) => {
    const old = plain(c()), beatSec = spb(), duration = durB();
    return (delta: number) => {
      const d = delta * duration, next = { ...old };
      if (handle === 'start') {
        next.offset = clamp(old.offset + d, Math.max(0, old.offset - old.start), old.offset + old.len - MIN_CLIP_LEN);
        next.start += next.offset - old.offset;
        next.len -= next.offset - old.offset;
      } else if (handle === 'end') {
        next.len = clamp(old.len + d, MIN_CLIP_LEN, Math.min(duration - old.offset, TOTAL - old.start));
      } else {
        const other = handle === 'fadeIn' ? old.fadeOut : old.fadeIn;
        next[handle] = clamp(old[handle] + d * beatSec * (handle === 'fadeIn' ? 1 : -1), 0, Math.max(0, old.len * beatSec - other));
      }
      const status = handle === 'fadeIn' || handle === 'fadeOut' ? t(FADE_LABELS[handle]) + ' ' + msText(next[handle] * 1000)
        : seconds(next.offset).toFixed(3) + ' – ' + seconds(next.offset + next.len).toFixed(3) + ' s';
      return { op: { op: 'putClips' as const, clips: [next] }, status };
    };
  };
  const semi = () => Math.trunc(Math.round((c().pitch ?? 0) * 100) / 100);
  const fine = () => Math.round(((c().pitch ?? 0) - semi()) * 100);
  const pitch = (s: number, f: number) => put({ pitch: Math.round(clamp(s + f / 100, -CLIP_PITCH, CLIP_PITCH) * 100) / 100 });
  const level = (key: 'gain' | 'pan') => {
    const gain = key === 'gain', lo = gain ? -24 : -1, hi = gain ? 12 : 1;
    const target = () => ({ kind: gain ? 'clipGain' as const : 'clipPan' as const, id: c().id });
    const v = () => autoDisplay(target()) ?? c()[key];
    return <SampleKnob size="hd" headerValueChars={gain ? 9 : undefined} id={id + key} label={gain ? 'd.smp.k.vol' : 'd.smp.k.pan'}
      position={() => (v() - lo) / (hi - lo)} display={() => gain ? dbText(v()) : panText(v())} zero={gain ? undefined : -lo / (hi - lo)}
      defaultPosition={-lo / (hi - lo)} op={x => put({ [key]: lo + x * (hi - lo) })} target={target} color={() => skin(src().color)} arc={gain ? undefined : 'var(--pan)'} />;
  };
  /** A fade of the clip as a knob (the same value as its corner handle on the waveform). */
  const fadeKnob = (key: 'fadeIn' | 'fadeOut') => {
    // seconds: as long as the clip leaves room for beside the other fade
    const limit = () => Math.max(0, c().len * spb() - c()[key === 'fadeIn' ? 'fadeOut' : 'fadeIn']);
    return <SampleKnob size="hd" id={id + key} label={FADE_LABELS[key]} title={key === 'fadeIn' ? 'b.sm.fadeInKnobTip' : 'b.sm.fadeOutKnobTip'}
      position={() => fadeToT(c()[key], limit())} display={() => msText(c()[key] * 1000)} defaultPosition={0}
      op={v => ({ op: 'putClips', clips: [{ ...plain(c()), [key]: Math.round(fadeFromT(v, limit()) * 1000) / 1000 }] })} />;
  };
  const toggleMute = () => { const on = !c().muted; commit(muteOps([plain(c())], on), t(on ? 'a.pl.mute' : 'a.pl.unmute')); say(src().name + ' · ' + t(on ? 'b.pe.ledMuted' : 'b.pe.ledActive')); };
  /** The whole length nearest to what the clip plays unstretched: what Quick offers to fit it to. */
  const near = () => {
    const own = c().len / stretch(), tempo = sampleInfo(src().path)?.tempo;
    // a loop whose tempo is known is as many beats long as it was made: 4 bars at 140 BPM are 4 bars, not 3.4 at 120
    const musical = tempo && src().dur > 0 ? (own * spb() / src().dur) * tempo.beats : own;
    return nearestFit(musical, TOTAL - c().start);
  };
  const atNear = () => Math.abs(c().len - near()) < 1e-6;
  /** The menu's length the clip plays now, if it is one of them. */
  const fitted = () => [...LENGTHS, near()].find(b => Math.abs(c().len - b) < 1e-6);
  const fit = (b: number) => {
    const n = fitClip(plain(c()), b, src()?.dur ?? 0); if (!n) { say(t('d.smp.fit.no', { len: fitLabel(b) })); return; }
    commit([{ op: 'putClips', clips: [n] }], t('d.smp.fit.op'));
    say(t('d.smp.fit.say', { len: fitLabel(b), k: (n.stretch ?? 1).toFixed(2) }) + (n.resample ? '' : t('d.smp.fit.keep')));
  };
  /** Back to the speed it was recorded at (the fit undone): the same audio, unstretched. */
  const unfit = () => {
    if (stretch() === 1) return;
    const own = c().len / stretch();
    const n = fitClip(plain(c()), own, src()?.dur ?? 0); if (!n) { say(t('d.smp.fit.no', { len: (own * spb()).toFixed(2) + ' s' })); return; }
    // as recorded there is no stretch for a tempo change to follow (the fit had switched that on)
    commit([{ op: 'putClips', clips: [{ ...n, followTempo: false }] }], t('d.smp.fit.op')); say(t('b.q.barOffSay'));
  };

  return <EditorFrame name={src().name} description={t('d.smp.kind', { track: S.project.tracks[c().track]?.name ?? '' }) + (siblings().length > 1 ? ' · ' + t('d.smp.shared', { n: siblings().length }) : '')} insert={() => insert() ?? 0}
    color={skin(src().color)} icon={<InstIcon id={sampleIcon(src()) ?? 'sample'} size={14} />}
    wave={{
      source: src, color: () => src().color, normalized: () => c().norm, reversed: () => c().rev,
      gain: () => dbg(c().gain), preview, previewPosition, title: 'd.smp.waveTip', drag,
      region: () => {
        const duration = durB();
        return { start: c().offset / duration, end: (c().offset + c().len) / duration,
          fadeIn: c().fadeIn / spb() / duration, fadeOut: c().fadeOut / spb() / duration };
      },
    }}
    fileInfo={seconds(c().offset).toFixed(2) + '–' + seconds(c().offset + c().len).toFixed(2) + ' / ' + src().dur.toFixed(2) + ' s · ' + fileFormat(src())}
    head={<>
      {/* the channel strip's LED, for this clip: lit while it plays */}
      <button class={['rkled', { on: !c().muted }]} data-clip-led aria-pressed={c().muted ? 'false' : 'true'} aria-label={t('b.pe.ledLabel', { name: src().name })}
        title={t('b.sm.clipLed', { state: t(c().muted ? 'b.pe.ledMuted' : 'b.pe.ledActive') })}
        onPointerDown={e => { e.stopPropagation(); e.preventDefault(); if (e.button === 0) toggleMute(); }}
        onClick={e => { if (e.detail === 0) toggleMute(); }}><span /></button>
      {level('pan')}{level('gain')}
      <SampleKnob size="hd" id={id + 'semi'} label="d.smp.k.pitch" title="d.smp.k.pitchTip" position={() => (semi() + CLIP_PITCH) / (2 * CLIP_PITCH)}
        display={() => pitchText(semi(), 'st')} defaultPosition={0.5} zero={0.5}
        op={v => pitch(Math.round((2 * v - 1) * CLIP_PITCH), fine())}
        wheelOp={v => {
          const delta = (2 * v - 1) * CLIP_PITCH - semi();
          return pitch(semi() + Math.sign(delta) * Math.max(1, Math.round(Math.abs(delta))), fine());
        }} menuTip="d.smp.noAutoPitch" />
      <InsertPicker value={c().insert != null && S.project.inserts.some(m => m.id === c().insert) ? c().insert! : null} master
        nullLabel={t('d.smp.likeTrack', { name: insName(S.project.inserts.find(m => m.id === trackInsert()) ?? S.project.inserts[0]) })}
        ops={insert => [put({ insert })]} free={{ name: src().name, color: src().color }}
        label={t('d.smp.routing')} wheelKey={id + 'route'} title={t('d.smp.mixer.tip', { track: S.project.tracks[c().track]?.name ?? '' })} />
    </>}
    tools={<>
      <button class="smallbtn" title={t('d.smp.pitchEd.tip')} onClick={() => { const cid = c().id; A.stopSamplePreview(); A.openPitchEditor(cid); }}>
        {t('d.smp.pitchEd')}{c().tune ? ' •' : ''}
      </button>
      <button class="smallbtn" title={t('a.pl.extractStemsTip')} onClick={() => openStems(c().id)} data-smp-stems>{t('d.smp.stems')}</button>
      <button class="smallbtn" title={t('a.pl.cleanupTip')} disabled={c().ref in S.missing} onClick={() => openCleanup(c().id)} data-smp-cleanup>{t('d.smp.cleanup')}</button>
      {/* Shape, Slice and Functions work on notes, which a clip has none of: this is the way to them */}
      <button class="smallbtn" data-to-sampler disabled={making()} title={t('b.sm.toSamplerTip')} onClick={() => void toSampler()}>{t(making() ? 'd.smp.rendering' : 'b.sm.toSampler')}</button>
    </>}
    toggle={key => {
      const k = key === 'reverse' ? 'rev' : 'norm';
      const on = !c()[k];
      commit([put({ [k]: on })], t(key === 'reverse' ? 'b.sm.reverse' : 'b.sm.norm'));
      say(t(key === 'reverse' ? (on ? 'd.smp.rev.on' : 'd.smp.rev.off') : (on ? 'd.smp.norm.on' : 'd.smp.norm.off')));
    }}
    toggles={<WaveToggles polarity={() => !!c().polarity} swap={() => !!c().swapStereo} stereo={() => src().ch !== 1}
      setPolarity={on => { commit([put({ polarity: on })], t('b.sm.polarity')); say(src().name + ' · ' + t('b.sm.polarity') + ' ' + t(on ? 'b.fn.on' : 'b.fn.off').toLowerCase()); }}
      setSwap={on => { commit([put({ swapStereo: on })], t('b.sm.swap')); say(src().name + ' · ' + t('b.sm.swap') + ' ' + t(on ? 'b.fn.on' : 'b.fn.off').toLowerCase()); }} />}
    rows={{
      trim: () => {
        const sp = audibleSpan(src().id); if (!sp) return;
        const old = plain(c()), duration = durB(), off = sp[0] * duration, end = sp[1] * duration;
        const next = { ...old, offset: off, start: old.start + (off - old.offset), len: Math.max(MIN_CLIP_LEN, end - off) };
        commit([{ op: 'putClips', clips: [next] }], t('b.q.trim')); say(t('b.q.trimSay'));
      },
      fades: {
        on: () => c().fadeIn > 0 && c().fadeOut > 0,
        set: on => {
          commit([put(on ? { fadeIn: Math.max(c().fadeIn, 0.004), fadeOut: Math.max(c().fadeOut, 0.015) } : { fadeIn: 0, fadeOut: 0 })], t('b.q.noClicks'));
          say(t(on ? 'b.q.noClicksSay' : 'b.q.noClicksOffSay'));
        },
      },
      loud: { on: () => c().norm, set: on => { commit([put({ norm: on })], t('b.sm.norm')); say(t(on ? 'd.smp.norm.on' : 'd.smp.norm.off')); } },
      fit: {
        // any stretch counts as fitted: "nearest" moves with the tempo and a late tempo analysis,
        // and the second click must still give the clip its own length back
        len: () => (stretch() !== 1 ? fitted() ?? near() : near()), on: () => stretch() !== 1,
        toggle: () => (stretch() !== 1 ? unfit() : atNear() ? say(t('b.q.fitAlready', { len: fitLabel(near()) })) : fit(near())),
        why: () => stretch() !== 1 || atNear() || fitClip(plain(c()), near(), src()?.dur ?? 0) ? null : t('d.smp.fit.no', { len: fitLabel(near()) }),
      },
      length: {
        text: () => fitted() ? fitLabel(fitted()!) : stretch() === 1 ? t('b.sm.asRecorded') : (c().len * spb()).toFixed(2) + ' s',
        menu: e => {
          const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
          openMenu(r.left, r.bottom + 2, [{ t: 'title', label: t('d.smp.lenTitle', { bpm: Math.round(S.project.bpm) }) },
            // the speed it was recorded at, then beats and bars
            { t: 'item' as const, label: t('b.sm.asRecorded'), kbd: (c().len / stretch() * spb()).toFixed(2) + ' s', checked: stretch() === 1 && !fitted(), act: unfit },
            ...LENGTHS.map(b => {
              const allowed = !!fitClip(plain(c()), b, src()?.dur ?? 0);
              return { t: 'item' as const, label: fitLabel(b), kbd: (b * spb()).toFixed(2) + ' s', checked: fitted() === b, disabled: !allowed,
                title: t(allowed ? 'd.smp.fit.tip' : 'd.smp.fit.no', { len: fitLabel(b) }), act: () => fit(b) };
            })]);
        },
      },
      keepPitch: { on: () => !c().resample, set: on => A.setStretchMethod(c(), !on), tip: () => (warpActive(c()) ? 'd.smp.resampleWarped' : 'd.smp.methodTip'), disabled: () => warpActive(c()) },
      lengthExtra: <>
        <Show when={!c().resample}>
          <WarpType id={id} mode={c().stretchMode} amount={c().stretchAmount} set={m => A.setStretchMode(c(), m)}
            amountOp={v => ({ op: 'putClips', clips: [{ ...plain(c()), stretchAmount: v }] })} />
        </Show>
        <Check on={() => !!c().followTempo} label="b.sm.followSong" tip="d.smp.followTempoTip"
          set={on => commit([{ op: 'putClips', clips: [{ ...plain(c()), followTempo: on }] }], t('d.smp.followTempo'))} />
        <span class={['smpstat mono', { bad: !!S.stretching[c().id] }]} title={S.stretching[c().id] || ''}>
          {busy() ? (S.stretching[c().id] ? t('d.smp.renderFail') : t('d.smp.rendering')) : stretch() !== 1 ? '×' + stretch().toFixed(2) : ''}
        </span>
      </>,
      fine: <SampleKnob size="hd" id={id + 'fine'} label="d.smp.k.fine" title="d.smp.k.fineTip" position={() => (fine() + 100) / 200}
        display={() => pitchText(fine(), 'ct')} defaultPosition={0.5} zero={0.5}
        op={v => pitch(semi(), Math.round(v * 200 - 100))} menuTip="d.smp.noAutoPitch" />,
      fadeKnobs: <>{fadeKnob('fadeIn')}{fadeKnob('fadeOut')}</>,
    }}
    keys={{
      player: { play: (key, vel, on) => { if (!on) return undefined; setU('previewPath', null); return be().previewClipKey({ clipId: c().id, key, vel }); } },
      root: () => c().root ?? SAMPLE_ROOT,
      setRoot: key => { commit([put({ root: key })], t('d.smp.rootCh')); say(t('b.pk.rootSay', { name: src().name, note: noteName(key) })); },
    }}
  />;
}

/**
 * A comp clip in the sample window: what the comp plays as a whole (its LED, pan, volume, mixer
 * insert and fades: the clip's, as for an audio clip) over one of its takes, the one heard where
 * it was opened. Pitch, length and the other sound tools work on one file: Flatten makes the comp
 * one, and this window then shows it as an audio clip.
 */
function CompSample(props: { id: Id; clip: () => Clip }) {
  const c = props.clip;
  const id = 'comp' + props.id;
  const comp = () => CA.compById(c().ref);
  const takes = () => comp()?.takes ?? [];
  const take = () => { const want = U.editor?.take; return takes().find(x => x.id === want) ?? takes().find(x => x.id === takeAt(c(), comp()!, c().offset)) ?? takes()[0]; };
  const src = () => { const tk = take(); return tk ? S.project.sources.find(x => x.id === tk.ref) : undefined; };
  const color = () => take()?.color ?? S.project.tracks[c().track]?.color ?? src()?.color ?? 'var(--fg4)';
  const spb = () => 60 / S.project.bpm;
  const trackInsert = () => S.project.tracks[c().track]?.insert ?? 0;
  const insert = () => { const own = c().insert; return own != null && S.project.inserts.some(m => m.id === own) ? own : trackInsert(); };
  onMount(() => setPage('sample'));
  // the clip's own: a copy of the clip plays the same comp at its own level, pan and insert
  const put = (patch: Partial<Clip>): Op => ({ op: 'putClips', clips: [{ ...plain(c()), ...patch }] });
  const used = (tid: Id) => usedBeats(comp()!, tid) > 0;
  /** The take plays over the whole clip already: nothing for Use whole take to do. */
  const whole = () => {
    const tk = take(), cp = comp(); if (!tk || !cp) return true;
    const lo = Math.max(tk.start, c().offset), hi = Math.min(tk.start + tk.len, c().offset + c().len);
    return hi <= lo || cp.regions.some(r => r.take === tk.id && r.from <= lo + 1e-6 && r.to >= hi - 1e-6);
  };
  const pick = (tid: Id) => setU('editor', ed => ed && { ...ed, take: tid });
  /** The seconds of its recording the shown take plays, within the file. */
  const secs = (): [number, number] | null => {
    const tk = take(), s = src(); if (!tk || !s) return null;
    const [a, b] = takeSeconds(c(), tk, S.project.bpm, S.project.tempoPoints);
    return [clamp(a, 0, s.dur), clamp(b, 0, s.dur)];
  };
  // the take's own part, not the lead-in and tail its loop pass keeps around it
  const preview = () => {
    const s = src(), sp = secs(); if (!s || !sp) return;
    setU('previewPath', null);
    void be().previewSource(s.id, sp).catch(e => say(String(e)));
  };
  const previewPosition = () => {
    const f = tele.frame, s = src();
    if (!f.previewing || f.previewPos < 0 || !s || !s.dur) return null;
    return clamp(f.previewPos / s.dur, 0, 1);
  };
  const level = (key: 'gain' | 'pan') => {
    const gain = key === 'gain', lo = gain ? -24 : -1, hi = gain ? 12 : 1;
    return <SampleKnob size="hd" headerValueChars={gain ? 9 : undefined} id={id + key} label={gain ? 'd.smp.k.vol' : 'd.smp.k.pan'} menuTip="d.smp.compNoAuto"
      position={() => (c()[key] - lo) / (hi - lo)} display={() => gain ? dbText(c()[key]) : panText(c()[key])} zero={gain ? undefined : -lo / (hi - lo)}
      defaultPosition={-lo / (hi - lo)} op={x => put({ [key]: lo + x * (hi - lo) })} color={color} arc={gain ? undefined : 'var(--pan)'} />;
  };
  const fadeKnob = (key: 'fadeIn' | 'fadeOut') => {
    const limit = () => Math.max(0, c().len * spb() - c()[key === 'fadeIn' ? 'fadeOut' : 'fadeIn']);
    return <SampleKnob size="hd" id={id + key} label={FADE_LABELS[key]} title={key === 'fadeIn' ? 'b.sm.fadeInKnobTip' : 'b.sm.fadeOutKnobTip'}
      position={() => fadeToT(c()[key], limit())} display={() => msText(c()[key] * 1000)} defaultPosition={0}
      op={v => put({ [key]: Math.round(fadeFromT(v, limit()) * 1000) / 1000 })} />;
  };
  const toggleMute = () => { const on = !c().muted; commit(muteOps([plain(c())], on), t(on ? 'a.pl.mute' : 'a.pl.unmute')); say((comp()?.name ?? '') + ' · ' + t(on ? 'b.pe.ledMuted' : 'b.pe.ledActive')); };
  const resize = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const start = U.editor!.w, sx = e.clientX;
    track(ev => {
      const max = window.innerWidth - 20;
      const w = clamp(start + ev.clientX - sx, Math.min(520, max), max);
      setU('editor', ed => ed && { ...ed, w, x: clamp(ed.x, 0, window.innerWidth - w) });
    }, null, 'ew-resize');
  };
  const span = () => {
    const sp = secs(), d = src()?.dur; if (!sp || !d) return { start: 0, end: 1, fadeIn: 0, fadeOut: 0 };
    return { start: sp[0] / d, end: sp[1] / d, fadeIn: 0, fadeOut: 0 };
  };

  return (
    <ChannelFrame class="smpwin" editor geom={() => U.editor!} front={() => A.editorFront()} move={(x, y) => setU('editor', ed => ed && { ...ed, x, y })}
      close={A.closeEditor} closeTip={t('d.smp.close')}
      icon={<InstIcon id={(src() && sampleIcon(src()!)) ?? 'sample'} size={14} />} color={skin(color())} name={comp()?.name ?? ''}
      description={t('d.smp.compKind', { track: S.project.tracks[c().track]?.name ?? '', takes: CA.takesLabel(takes().length) })}
      showInsert={() => showInsert(insert())}
      strip={<>
        <button class={['rkled', { on: !c().muted }]} data-clip-led aria-pressed={c().muted ? 'false' : 'true'} aria-label={t('b.pe.ledLabel', { name: comp()?.name ?? '' })}
          title={t('b.sm.clipLed', { state: t(c().muted ? 'b.pe.ledMuted' : 'b.pe.ledActive') })}
          onPointerDown={e => { e.stopPropagation(); e.preventDefault(); if (e.button === 0) toggleMute(); }}
          onClick={e => { if (e.detail === 0) toggleMute(); }}><span /></button>
        {level('pan')}{level('gain')}
        <InsertPicker value={c().insert != null && S.project.inserts.some(m => m.id === c().insert) ? c().insert! : null} master
          nullLabel={t('d.smp.likeTrack', { name: insName(S.project.inserts.find(m => m.id === trackInsert()) ?? S.project.inserts[0]) })}
          ops={ins => [put({ insert: ins })]} free={{ name: comp()?.name ?? '', color: color() }}
          label={t('d.smp.routing')} wheelKey={id + 'route'} title={t('d.smp.compMixer.tip', { track: S.project.tracks[c().track]?.name ?? '' })} />
      </>}
      preview={{ act: () => (U.previewing ? void be().previewStop() : preview()), stop: () => U.previewing, disabled: () => !src() }}
      boundary={t('d.ui.pn.sample')} resize={{ start: resize, tip: t('d.smp.resize') }}>
      <div class="smprow" data-comp-takes>
        <span class="tag9">{t('d.smp.take')}</span>
        <label class="chip" title={t('d.smp.takeTip')}>
          <select aria-label={t('d.smp.take')} value={take()?.id ?? ''} onChange={e => pick(Number(e.currentTarget.value))}>
            <For each={takes()}>{tk => <option value={tk.id}>{tk.name + (used(tk.id) ? '' : ' · ' + t('d.smp.takeUnused'))}</option>}</For>
          </select>
        </label>
        <button class="smallbtn" data-whole-take disabled={whole()} title={t(whole() ? 'd.smp.wholeTakeIs' : 'd.smp.wholeTakeTip')}
          onClick={() => { const tk = take(), cp = comp(); if (tk && cp) CA.useWholeTake({ clip: c(), comp: cp }, tk); }}>{t('a.cp.wholeTake')}</button>
      </div>
      <div class="smpwavebox">
        <SampleWave source={src} color={color} normalized={() => false} reversed={() => false} region={span} preview={preview} previewPosition={previewPosition}
          title="d.smp.takeWaveTip" readOnly drag={() => () => undefined} />
      </div>
      <div class="chsrc">
        <span class="ell" title={src()?.path ?? ''}>{baseName(src()?.path ?? '') || t('b.cw.noFile')}</span>
        <span class="mono">{src() && secs() ? secs()![0].toFixed(2) + '–' + secs()![1].toFixed(2) + ' / ' + src()!.dur.toFixed(2) + ' s · ' + fileFormat(src()!) : ''}</span>
        <button class="smallbtn" data-flatten title={t('d.smp.flattenTip')} onClick={() => CA.flatten(c().id)}>{t('a.pl.flattenComp')}</button>
      </div>
      <div class="smprow smpenvrow" data-fades-row>
        <span class="tag9">{t('b.sm.fadesRow')}</span>
        <div class="smpenvknobs">{fadeKnob('fadeIn')}{fadeKnob('fadeOut')}</div>
      </div>
    </ChannelFrame>
  );
}

export function DockedSampleEditor(props: { channel: SampleChannel; width: number }) {
  return <ChannelSample channel={() => { const c = chanById(props.channel.id); return c?.kind === 'sample' ? c : props.channel; }} embeddedWidth={props.width} />;
}
function ChannelSample(props: { channel: () => SampleChannel; embeddedWidth?: number }) {
  const c = props.channel, id = 'channel' + c().id;
  const s = () => c().sampler ?? samplerDefault();
  const src = () => chanSource(c()), duration = () => src()?.dur ?? 0;
  const put = (patch: Partial<SamplerState>) => chanOp(c(), { sampler: { ...plain(s()), ...patch } });
  const set = (patch: Partial<SamplerState>, label: TranslationKey, heard: string) => {
    commit([put(patch)], t(label)); say(c().name + ' · ' + heard);
  };
  const fadeKey = { fadeIn: 'fadeInMs', fadeOut: 'fadeOutMs' } as const;
  const fadeValue = (key: Fade) => s()[fadeKey[key]] ?? 0;
  const fadeLimit = () => Math.min(SAMPLER.fadeMaxMs, (s().end - s().start) * duration() * 1000);
  const region = (): WaveRegion => {
    const st = s(), len = st.end - st.start, ms = duration() * 1000;
    return { start: st.reverse ? 1 - st.end : st.start, end: st.reverse ? 1 - st.start : st.end,
      fadeIn: ms ? Math.min(len, fadeValue('fadeIn') / ms) : 0, fadeOut: ms ? Math.min(len, fadeValue('fadeOut') / ms) : 0 };
  };
  const drag = (handle: Handle) => {
    const initial = region(), reverse = s().reverse;
    return (delta: number) => {
      if (!src()) return;
      if (handle === 'fadeIn' || handle === 'fadeOut') {
        const f = initial[handle] + delta * (handle === 'fadeIn' ? 1 : -1);
        const ms = clamp(f * duration() * 1000, 0, fadeLimit());
        return { op: put({ [fadeKey[handle]]: ms }), status: t(FADE_LABELS[handle]) + ' · ' + msText(ms) };
      }
      const position = initial[handle] + delta;
      const key = reverse ? (handle === 'start' ? 'end' : 'start') : handle;
      const fraction = Math.round((reverse ? 1 - position : position) * 1000) / 1000;
      const value = key === 'start' ? clamp(fraction, 0, s().end - SAMPLER.minSpan) : clamp(fraction, s().start + SAMPLER.minSpan, 1);
      return { op: put({ [key]: value }), status: t(handle === 'start' ? 'b.sm.startSay' : 'b.sm.endSay', { pct: Math.round((reverse ? 1 - value : value) * 100) }) };
    };
  };
  const reset = (handle: Handle) => {
    if (handle === 'fadeIn' || handle === 'fadeOut') {
      if (fadeValue(handle)) commit([put({ [fadeKey[handle]]: 0 })], t(FADE_LABELS[handle]));
    } else if (s().start !== 0 || s().end !== 1) commit([put({ start: 0, end: 1 })], t('b.sm.region'));
  };
  // the loop, in display fractions (a reversed sample shows the file backwards)
  const loopMode = () => s().loopMode ?? 0;
  const loopFile = () => ({ a: clamp(s().loopStart ?? s().start, s().start, s().end), b: clamp(s().loopEnd ?? s().end, s().start, s().end) });
  const loopRegion = () => {
    if (!loopMode() || c().slices?.length) return null;
    const { a, b } = loopFile(), rev = s().reverse, xf = duration() ? (s().loopXfadeMs ?? 0) / 1000 / duration() : 0;
    return { start: rev ? 1 - b : a, end: rev ? 1 - a : b, xfade: xf, pingpong: loopMode() === 2, reversed: rev };
  };
  const loopDrag = (handle: LoopHandle) => {
    const { a, b } = loopFile(), rev = s().reverse, xf0 = s().loopXfadeMs ?? 0, span = SAMPLER.minSpan;
    const round = (x: number) => Math.round(x * 10000) / 10000;
    return (delta: number) => {
      if (!src()) return;
      // in file fractions: a reversed display runs the other way
      const d = rev ? -delta : delta;
      if (handle === 'loopXfade') {
        const ms = clamp(xf0 - d * duration() * 1000, 0, Math.min(SAMPLER.loopXfadeMs, (a - s().start) * duration() * 1000, (b - a) * duration() * 1000));
        return { op: put({ loopXfadeMs: Math.round(ms) }), status: t('b.sm.loopXfade') + ' · ' + msText(ms) };
      }
      let na = a, nb = b;
      if (handle === 'loopMove') { const w = b - a; na = clamp(a + d, s().start, s().end - w); nb = na + w; }
      // the display's left edge is the file's end when reversed
      else if ((handle === 'loopStart') !== rev) na = clamp(a + d, s().start, b - span);
      else nb = clamp(b + d, a + span, s().end);
      return { op: put({ loopStart: round(na), loopEnd: round(nb) }), status: t('b.sm.loopSay', { a: (na * duration()).toFixed(2), b: (nb * duration()).toFixed(2) }) };
    };
  };
  const setLoop = (mode: number) => {
    // a new loop starts on the whole selected part
    const patch: Partial<SamplerState> = { loopMode: mode };
    if (mode && !loopMode()) Object.assign(patch, { loopStart: s().start, loopEnd: s().end });
    set(patch, 'b.sm.loop', t(mode === 0 ? 'b.sm.oneShot' : mode === 1 ? 'b.sm.forward' : 'b.sm.pingPong'));
  };
  const bpm = () => S.project.bpm || 120;
  /** The whole length nearest to the selected part as recorded: what Quick offers to fit it to. */
  const near = () => {
    const part = s().end - s().start, tempo = src() ? sampleInfo(src()!.path)?.tempo : undefined;
    // a loop whose tempo is known is as many beats long as it was made, whatever the song's tempo
    return nearestFit(tempo ? part * tempo.beats : duration() * part * bpm() / 60, SAMPLER.lengthBeats);
  };
  const lengthMenu = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openMenu(r.left, r.bottom + 2, [{ t: 'title', label: t('d.smp.lenTitle', { bpm: Math.round(bpm()) }) },
      { t: 'item', label: t('b.sm.asRecorded'), kbd: src() ? (duration() * (s().end - s().start)).toFixed(2) + ' s' : '', checked: !(s().length ?? 0),
        act: () => set({ length: 0 }, 'd.smp.len', t('b.sm.asRecorded')) },
      ...LENGTHS.map(b => ({ t: 'item' as const, label: fitLabel(b), kbd: (b * 60 / bpm()).toFixed(2) + ' s', checked: s().length === b,
        act: () => set({ length: b }, 'd.smp.len', fitLabel(b)) }))]);
  };
  /** A fade of the sample as a knob (the same value as its corner handle on the waveform). */
  const fadeKnob = (key: Fade) => {
    return <SampleKnob size="hd" id={id + 'k' + key} label={FADE_LABELS[key]} title={key === 'fadeIn' ? 'b.sm.fadeInKnobTip' : 'b.sm.fadeOutKnobTip'}
      position={() => fadeToT(fadeValue(key), fadeLimit())} display={() => msText(fadeValue(key))} defaultPosition={0}
      op={v => put({ [fadeKey[key]]: Math.round(fadeFromT(v, fadeLimit())) })} />;
  };
  /** One stage of the note envelope as a knob (the same values as the Shape page's graph). */
  const stageKnob = (stage: Stage) => {
    const scale = STAGES.find(x => x.key === stage)!;
    return <SampleKnob size="hd" id={id + 'k' + stage} label={STAGE_LABELS[stage][0]} title={STAGE_LABELS[stage][1]} position={() => scale.toT(s()[stage])}
      display={() => msText(s()[stage])} defaultPosition={scale.toT(stageDefault(stage))} op={v => put({ [stage]: scale.fromT(v) })} />;
  };
  const samplerKnob = (key: 'semi' | 'fine', unit: string, size?: KnobSize) => {
    const { min, max } = SAMPLER[key];
    return <SampleKnob size={size} id={id + key} label={key === 'semi' ? 'd.smp.k.pitch' : 'd.smp.k.fine'}
      title={key === 'semi' ? 'b.sm.pitchTitle' : 'b.sm.fineTitle'} position={() => (s()[key] - min) / (max - min)}
      display={() => pitchText(Math.round(s()[key]), unit)} defaultPosition={0.5} zero={0.5}
      op={v => put({ [key]: Math.round(min + v * (max - min)) })} />;
  };

  return <EditorFrame embeddedWidth={props.embeddedWidth} name={c().name} description={t('b.cw.kSampler')} channelId={c().id} insert={() => chanHeardInsert(c()) ?? 0}
    color={skin(c().color)} icon={<InstIcon id={channelIcon(c(), (id: number) => S.project.sources.find(s => s.id === id))} size={14} />}
    wave={{
      source: src, color: () => c().color, normalized: () => s().norm, reversed: () => s().reverse, region,
      preview: () => { if (src()) audition(c().id, c().root, 0.9, true); }, title: 'b.sm.waveTitle', drag, reset,
      loop: loopRegion, loopDrag,
    }}
    toggles={<WaveToggles polarity={() => !!s().polarity} swap={() => !!s().swapStereo} stereo={() => src()?.ch !== 1}
      setPolarity={on => set({ polarity: on }, 'b.sm.polarity', t(on ? 'b.fn.on' : 'b.fn.off'))}
      setSwap={on => set({ swapStereo: on }, 'b.sm.swap', t(on ? 'b.fn.on' : 'b.fn.off'))} />}
    rows={{
      trim: () => {
        const sp = src() && audibleSpan(src()!.id); if (!sp) return;
        set({ start: Math.round(sp[0] * 1000) / 1000, end: Math.round(sp[1] * 1000) / 1000 }, 'b.q.trim', t('b.q.trimSay'));
      },
      fades: {
        on: () => (s().fadeInMs ?? 0) > 0 && (s().fadeOutMs ?? 0) > 0,
        set: on => set(on ? { fadeInMs: Math.max(s().fadeInMs ?? 0, 4), fadeOutMs: Math.max(s().fadeOutMs ?? 0, 15) } : { fadeInMs: 0, fadeOutMs: 0 }, 'b.q.noClicks', t(on ? 'b.q.noClicksSay' : 'b.q.noClicksOffSay')),
      },
      loud: { on: () => s().norm, set: on => set({ norm: on }, 'b.sm.norm', t(on ? 'b.sm.normOn' : 'b.sm.normOff')) },
      fit: {
        // any length counts as fitted (the nearest one moves with the song's tempo): a second
        // click always gives the sample its own length back
        len: () => s().length || near(), on: () => !!s().length,
        toggle: () => set(s().length ? { length: 0 } : { length: near(), keepPitch: true }, 'd.smp.len', s().length ? t('b.sm.asRecorded') : fitLabel(near())),
      },
      length: { text: () => s().length ? fitLabel(s().length!) : t('b.sm.asRecorded'), menu: lengthMenu },
      keepPitch: {
        on: () => !!s().keepPitch, set: on => set({ keepPitch: on }, 'd.smp.method', t(on ? 'a.pl.keepPitch' : 'a.pl.resample')),
        tip: () => 'd.smp.methodTip', hidden: () => !s().length,
      },
      lengthExtra: <Show when={s().length && s().keepPitch}>
        <WarpType id={id} mode={s().stretchMode} amount={s().stretchAmount} amountOp={v => put({ stretchAmount: v })}
          set={m => set({ stretchMode: m }, 'b.sm.wt.title', t(stretchMode(m).label))} />
      </Show>,
      fine: samplerKnob('fine', 'ct', 'hd'),
      fadeKnobs: <>{fadeKnob('fadeIn')}{fadeKnob('fadeOut')}</>,
      envelope: {
        on: () => s().env,
        toggle: () => set({ env: !s().env }, 'b.sm.env', t(s().env ? 'b.sm.envOff' : 'b.sm.envOn')),
        knobs: <>
          {stageKnob('delay')}{stageKnob('attack')}{stageKnob('hold')}{stageKnob('decay')}
          <SampleKnob size="hd" id={id + 'ksustain'} label="b.sm.sustain" title="b.sm.sustainTitle" position={() => s().sustain}
            display={() => Math.round(s().sustain * 100) + ' %'} defaultPosition={1} op={v => put({ sustain: Math.round(v * 100) / 100 })} />
          {stageKnob('release')}
        </>,
      },
    }}
    fileInfo={<Show when={src()}>{file => (file().dur * (s().end - s().start)).toFixed(2) + ' s · ' + fileFormat(file())}</Show>}
    fileAction={<>
      <button class="smallbtn" onClick={() => void replaceWithFile(c())} title={t('b.cw.changeSampleTitle')}>{t('b.cw.changeSampleBtn')}</button>
      {/* Chop, the suite sampler, offered beside the file (the window keeps its size) */}
      <Show when={!c().chop}><ChopChip c={c()} /></Show>
      {/* Chop Multi from another sampler's instrument or a folder of samples, and its SFZ save */}
      <ChopLoadChip c={c()} />
    </>}
    head={<ChannelHeadStrip channel={c} pitch={samplerKnob('semi', 'st', 'hd')} insert={
      <InsertPicker value={c().insert} nullLabel={t('b.cw.likeClipTrack')} ops={insert => [chanOp(c(), { insert })]} free={{ name: c().name, color: c().color }}
        label={t('d.smp.routing')} wheelKey={id + 'route'} title={t('b.cw.mixerTip')} />} />}
    toggle={key => {
      const on = !s()[key];
      set({ [key]: on }, key === 'reverse' ? 'b.sm.reverse' : 'b.sm.norm',
        t(key === 'reverse' ? (on ? 'b.sm.reverseOn' : 'b.sm.reverseOff') : (on ? 'b.sm.normOn' : 'b.sm.normOff')));
    }}
    details={<>
      {/* Chop on the channel: its face (one line in Classic, where this sampler plays) */}
      <Show when={c().chop}><ChopFace c={c()} /></Show>
      {/* how a held key plays it: three choices in one line, and what to drag once there is a loop */}
      <Show when={!c().slices?.length}>
        <div class="smprow smpplay">
          <span class="tag9">{t('b.sm.play')}</span>
          <div class="seg smptiles" role="radiogroup" aria-label={t('b.sm.play')}>
            <For each={PLAY_TILES}>{tile => (
              <button role="radio" aria-checked={loopMode() === tile.mode ? 'true' : 'false'} class={['smptile', { on: loopMode() === tile.mode }]} title={t(tile.tip)} onClick={() => setLoop(tile.mode)}>
                <svg viewBox="0 0 36 22" aria-hidden="true"><path d={tile.path} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg>
                {t(tile.label)}
              </button>
            )}</For>
          </div>
          <Show when={loopMode()}><span class="smphint ell" title={t('b.sm.loopHintFull')}>{t('b.sm.loopHint')}</span></Show>
          <Show when={loopMode() === 1}>
            <span class="smpstat mono" title={t('b.sm.loopXfade')}>{t('b.sm.xfadeShort')} {msText(s().loopXfadeMs ?? 0)}</span>
          </Show>
        </div>
      </Show>
    </>}
    envelope={{ on: () => (['vol', 'flt', 'pit', 'pan'] as const).some(k => targetOn(s(), k)),
      page: () => <ModPage id={id} name={() => c().name} s={s} put={put} volume={() => <EnvelopePanel id={id} name={() => c().name} color={() => skin(c().color)} s={s} put={put} />} /> }}
    functions={{ on: () => funcActive(c()) || cutActive(s()), page: () => <FunctionsPage channel={c} cut={<>
      <CutRow label="b.sm.cutLabel" tip="b.sm.cutTip" value={() => s().cut}
        pick={n => set(withCut(s(), n), 'b.sm.cut', n ? t('b.sm.cutSay', { n }) : t('b.sm.cutNoneSay'))} />
      <CutRow label="b.sm.cutByLabel" tip="b.sm.cutByTip" value={() => cutByOf(s())}
        pick={n => set(withCutBy(s(), n), 'b.sm.cutBy', n ? t('b.sm.cutBySay', { n }) : t('b.sm.cutByNoneSay'))} />
      <span class="fncutsum" aria-live="polite">{cutSummary(s())}</span>
    </>} /> }}
    slices={{ on: () => !!c().slices?.length, page: () => <SlicePanel channel={c} source={src} /> }}
    keys={{
      player: { ch: c().id },
      root: () => c().root,
      setRoot: key => { commit([chanOp(c(), { root: key })], t('b.cw.rootCh')); say(t('b.pk.rootSay', { name: c().name, note: noteName(key) })); },
      range: () => funcRange(c()),
    }}
  />;
}

/** Which page of a sampler's editor is open: the sample, its volume envelope (FL's SMP and INS pages) or its slices. */
const [page, setPage] = createSignal<'sample' | 'env' | 'slice' | 'func'>('sample');

const STAGE_LABELS = {
  delay: ['b.sm.delay', 'b.sm.delayTitle'], attack: ['b.sm.attack', 'b.sm.attackTitle'], hold: ['b.sm.hold', 'b.sm.holdTitle'],
  decay: ['b.sm.decay', 'b.sm.decayTitle'], release: ['b.sm.release', 'b.sm.releaseTitle'],
} as const satisfies Record<Stage, [TranslationKey, TranslationKey]>;
const BEND_LABELS = { attack: 'b.sm.attackTension', decay: 'b.sm.decayTension', release: 'b.sm.releaseTension' } as const satisfies Record<Bent, TranslationKey>;
const stageDefault = (stage: Stage) => stage === 'release' ? SAMPLER.release.def : 0;
const tensionText = (k: number) => k ? (k > 0 ? '+' : '') + Math.round(k * 100) + ' %' : '0';
const GRAPH_H = 112, GRAPH_PAD = 7;

/**
 * The sampler's volume envelope page (FL Studio's Channel settings ▸ Volume): the Envelope switch, a
 * DAHDSR graph whose points and curves drag, and the same values on knobs. Only the switch turns the
 * envelope on (FL); while it is off the graph is dimmed and the hint says the shape is not heard.
 */
function EnvelopePanel(props: { id: string; name: () => string; color: () => string; s: () => SamplerState; put: (patch: Partial<SamplerState>) => Op }) {
  const s = props.s;
  // FL: the Envelope switch alone arms it. A knob turned while it is off only prepares the shape, so a one-shot is not cut short by a stray touch
  const edit = (patch: Partial<SamplerState>) => props.put(patch);
  let box!: HTMLDivElement;
  const [width, setWidth] = createSignal(0);
  onMount(() => {
    const observer = new ResizeObserver(() => setWidth(box.clientWidth));
    observer.observe(box);
    setWidth(box.clientWidth);
    onCleanup(() => observer.disconnect());
  });
  const graph = createMemo(() => envelopeGraph(s(), Math.max(60, width()), GRAPH_H, GRAPH_PAD));
  const range = GRAPH_H - 2 * GRAPH_PAD;
  const stageText = (stage: Stage) => msText(s()[stage]);

  const toggle = () => {
    const on = !s().env;
    commit([props.put({ env: on })], t('b.sm.env'));
    say(props.name() + ' · ' + t(on ? 'b.sm.envOn' : 'b.sm.envOff'));
  };
  /** Drags a stage's point: sideways is its time (on its knob's scale); the decay point also moves the sustain ↕. */
  const dragPoint = (e: PointerEvent, stage: Stage) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const scale = STAGES.find(x => x.key === stage)!, start = scale.toT(s()[stage]), sustain = s().sustain;
    const sx = e.clientX, sy = e.clientY, travel = graph().travel, label = t(STAGE_LABELS[stage][0]);
    const gesture = new Gesture(label);
    track(ev => {
      const patch: Partial<SamplerState> = { [stage]: scale.fromT(start + (ev.clientX - sx) / travel) };
      let status = label + ' ' + msText(patch[stage]!);
      if (stage === 'decay') {
        patch.sustain = Math.round(clamp(sustain - (ev.clientY - sy) / range, 0, 1) * 100) / 100;
        status += ' · ' + t('b.sm.sustain') + ' ' + Math.round(patch.sustain * 100) + ' %';
      }
      gesture.update([edit(patch)]); say(status);
    }, () => gesture.end(), stage === 'decay' ? 'move' : 'ew-resize');
  };
  /** Drags a curve's dot ↕: up bows the segment up, down bows it down. */
  const dragBend = (e: PointerEvent, stage: Bent) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const key = TENSION_KEY[stage], start = s()[key], sy = e.clientY, label = t(BEND_LABELS[stage]);
    const gesture = new Gesture(label);
    track(ev => {
      const k = Math.round(clamp(start - (ev.clientY - sy) / (range / 2), -1, 1) * 100) / 100;
      gesture.update([edit({ [key]: k })]); say(label + ' ' + tensionText(k));
    }, () => gesture.end(), 'ns-resize');
  };
  const resetStage = (stage: Stage) => {
    const patch: Partial<SamplerState> = { [stage]: stageDefault(stage), ...(stage === 'decay' ? { sustain: 1 } : {}) };
    commit([edit(patch)], t(STAGE_LABELS[stage][0]));
  };

  const stageKnob = (stage: Stage) => {
    const scale = STAGES.find(x => x.key === stage)!;
    return <SampleKnob id={props.id + stage} label={STAGE_LABELS[stage][0]} title={STAGE_LABELS[stage][1]} position={() => scale.toT(s()[stage])}
      display={() => stageText(stage)} defaultPosition={scale.toT(stageDefault(stage))} op={v => edit({ [stage]: scale.fromT(v) })} />;
  };
  const bendKnob = (stage: Bent) => {
    const key = TENSION_KEY[stage];
    return <SampleKnob id={props.id + key} label={BEND_LABELS[stage]} title="b.sm.tensionTitle" position={() => (s()[key] + 1) / 2}
      display={() => tensionText(s()[key])} defaultPosition={0.5} zero={0.5} op={v => edit({ [key]: Math.round((v * 2 - 1) * 100) / 100 })} />;
  };

  return <>
    <div class="smprow">
      <button class={['smptog', { on: s().env }]} aria-pressed={s().env ? 'true' : 'false'} title={t('b.sm.envTitle')} onClick={toggle}>{t('b.sm.env')}</button>
      <span class="envhint">{t(s().env ? 'b.sm.envOnHint' : 'b.sm.envOffHint')}</span>
    </div>
    <div ref={box} class={['envgraph', { off: !s().env }]} title={t('b.sm.graphTitle')}>
      <svg width={width()} height={GRAPH_H} aria-hidden="true">
        <line class="envoff" x1={graph().noteOff} x2={graph().noteOff} y1={2} y2={GRAPH_H - 2} />
        <text class="envofftext" x={graph().noteOff - 4} y={GRAPH_H - 6} text-anchor="end">{t('b.sm.noteOff')}</text>
        <path class="envfill" d={graph().path + ` L${GRAPH_PAD},${GRAPH_H - GRAPH_PAD} Z`} style={{ fill: skin(props.color()) }} />
        <path class="envline" d={graph().path} style={{ stroke: skin(props.color()) }} />
        <For each={graph().bends}>{b => (
          <circle class="envbend" cx={b.x} cy={b.y} r={4} onPointerDown={e => dragBend(e, b.stage)}
            onDblClick={() => commit([edit({ [TENSION_KEY[b.stage]]: 0 })], t(BEND_LABELS[b.stage]))}>
            <title>{t(BEND_LABELS[b.stage]) + ' ' + tensionText(s()[TENSION_KEY[b.stage]]) + ' · ' + t('b.sm.bendTip')}</title>
          </circle>
        )}</For>
        <For each={STAGES.map(x => x.key)}>{stage => (
          <rect class={['envpt', { sus: stage === 'decay' }]} x={graph().points[stage].x - 5} y={graph().points[stage].y - 5} width={10} height={10} rx={2}
            onPointerDown={e => dragPoint(e, stage)} onDblClick={() => resetStage(stage)}>
            <title>{t(STAGE_LABELS[stage][0]) + ' ' + stageText(stage) + (stage === 'decay' ? ' · ' + t('b.sm.sustain') + ' ' + Math.round(s().sustain * 100) + ' %' : '') + ' · ' + t(stage === 'decay' ? 'b.sm.decayPointTip' : 'b.sm.pointTip')}</title>
          </rect>
        )}</For>
      </svg>
    </div>
    <div class="smpknobs">
      <div class="smpgrp">
        {stageKnob('delay')}{stageKnob('attack')}{stageKnob('hold')}{stageKnob('decay')}
        <SampleKnob id={props.id + 'sustain'} label="b.sm.sustain" title="b.sm.sustainTitle" position={() => s().sustain}
          display={() => Math.round(s().sustain * 100) + ' %'} defaultPosition={1} op={v => edit({ sustain: Math.round(v * 100) / 100 })} />
        {stageKnob('release')}
      </div>
    </div>
    <div class="smpknobs envbends">
      <div class="smpgrp">{bendKnob('attack')}{bendKnob('decay')}{bendKnob('release')}</div>
    </div>
  </>;
}

/** One of the sampler's two cut pickers (FL's Cut / Cut by): none or a group 1..8. */
function CutRow(props: { label: TranslationKey; tip: TranslationKey; value: () => number; pick: (n: number) => void }) {
  return (
    <div class="fncutrow" title={t(props.tip)}>
      <span class="fncutl">{t(props.label)}</span>
      <div class="fnpick fncutg" role="radiogroup" aria-label={t(props.label)}>
        <For each={Array.from({ length: SAMPLER.cutGroups + 1 }, (_, i) => i)}>{n => (
          <button role="radio" aria-checked={props.value() === n ? 'true' : 'false'} class={{ on: props.value() === n }}
            title={(n ? t('b.sm.groupN', { n }) : t('b.sm.cutNone')) + '\n' + t('u.cutGroup')} onClick={() => props.pick(n)}>{n || '—'}</button>
        )}</For>
      </div>
    </div>
  );
}

/** What the two pickers do together, in words. */
function cutSummary(s: SamplerState): string {
  const cut = s.cut, by = cutByOf(s);
  if (!cut && !by) return t('b.sm.cutSumNone');
  if (cut && cut === by) return t('b.sm.cutSumSelf', { n: cut });
  const a = cut ? t('b.sm.cutSumCuts', { n: cut }) : '';
  const b = by ? t('b.sm.cutSumBy', { n: by }) : '';
  return [a, b].filter(Boolean).join(' · ');
}
