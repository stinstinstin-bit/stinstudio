// The one window shell of everything that makes a sound: a Sampler, a Playlist clip, the Synth,
// StinStudio Instruments, a Music Box and a plugin's settings. The title bar is the same in all of them
// (FL's channel settings strip): an optional lead button, the icon, the name and what it is, the strip
// (light, pan, volume, pitch, mixer box), then the window's own buttons, Preview and Close. The body is
// whatever the kind draws. A change here changes every one of these windows.
import { skin } from '../lib/color';
import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import type { Id } from '../api/types';
import { captureOn } from '../lib/reactive';
import { t } from '../lib/i18n';
import { outerZ } from '../state/winOrder';
import { PanelBoundary } from '../ui/PanelBoundary';
import { moveWindow } from './FxWindow';

export function ChannelFrame(props: {
  /** Same editor embedded in the device dock rather than a floating window. */
  embedded?: boolean;
  /** Extra classes on the window, for a kind's own styles (`smpwin`). */
  class?: string;
  geom: () => { x: number; y: number; w: number; z?: number };
  front: () => void;
  move: (x: number, y: number) => void;
  close: () => void;
  closeTip: string;
  /** The Channel Rack channel shown, if it is one (`data-channel-window`). */
  channelId?: Id;
  /** The window is the sample editor (`data-editor`: its shortcuts and focus handling). */
  editor?: boolean;
  icon: JSX.Element;
  color: string;
  name: string;
  description: string;
  /** Optional instrument controls next to the channel name. */
  toolbar?: JSX.Element;
  /** A double-click on the title bar shows the insert the sound is heard through. */
  showInsert: () => void;
  /** First in the title bar, before the icon (an instrument's Functions gear). */
  lead?: JSX.Element;
  /** The channel strip: light, pan, volume, pitch, mixer box. */
  strip: JSX.Element;
  /** The window's own buttons, between the strip and Preview (the keyboard switch). */
  actions?: JSX.Element;
  /** Preview: `stop` while it plays something a second click should stop (a clip's ■). */
  preview: { act: () => void; stop?: () => boolean; disabled?: () => boolean };
  /** After Preview, before Close (a plugin's own-window button). */
  after?: JSX.Element;
  /** The name a failure of the body is reported under. */
  boundary: string;
  /** The body scrolls under a title bar that stays put, on a screen too short for the window. */
  scroll?: boolean;
  /** A grip in the corner that changes the window's width. */
  resize?: { start: (e: PointerEvent) => void; tip: string };
  children: JSX.Element;
}) {
  const g = props.geom;
  return (
    <div class={['win chanwin', props.class, { 'device-embedded': !!props.embedded }]} data-editor={props.editor ? '' : undefined} data-channel-window={props.embedded ? undefined : props.channelId} data-docked-channel={props.embedded ? props.channelId : undefined}
      style={props.embedded ? { width: g().w + 'px' } : { left: g().x + 'px', top: g().y + 'px', width: g().w + 'px', 'max-height': props.scroll ? `calc(100vh - ${g().y + 8}px)` : undefined, 'z-index': outerZ(g().z) }}
      ref={captureOn('pointerdown', () => props.front())}>
      <div class="winhd" onPointerDown={e => { if (!props.embedded) moveWindow(e, g, props.move); }} title={t('b.cw.headTip')}
        onDblClick={e => { if (!(e.target as HTMLElement).closest('button, select, input')) props.showInsert(); }}>
        {props.lead}
        <span class="chicon" style={{ color: skin(props.color) }}>{props.icon}</span>
        <span class="title ell" style={{ 'min-width': '0', flex: '0 1 auto' }} title={props.name}>{props.name}</span>
        <span class="sub ell">{props.description}</span>
        <div style={{ flex: 1, 'min-width': '0' }}>{props.toolbar}</div>
        <div class="winstrip">{props.strip}</div>
        {props.actions}
        <button class="iconbtn" aria-label={t('b.cw.previewTitle')} title={t('b.cw.previewTitle')} disabled={props.preview.disabled?.()}
          onClick={() => props.preview.act()}>{props.preview.stop?.() ? '■' : '▶'}</button>
        {props.after}
        <Show when={!props.embedded}><button class="closebtn" aria-label={props.closeTip} title={props.closeTip} onClick={() => props.close()}>×</button></Show>
      </div>
      {/* the body behind an error boundary: a failure shows in the window, whose title bar still moves and closes it */}
      <div class={props.scroll ? 'chbody' : 'chfill'}>
        <PanelBoundary name={props.boundary}>{props.children}</PanelBoundary>
      </div>
      <Show when={props.resize}>{r => <div class="resizer" onPointerDown={e => r().start(e)} title={r().tip} />}</Show>
    </div>
  );
}
