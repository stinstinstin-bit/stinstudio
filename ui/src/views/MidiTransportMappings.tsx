import { DemoMessage } from '../ui/DownloadSynkopa';
import { For, Show } from 'solid-js';
import { be } from '../api/backend';
import type { MidiDevice, MidiTransportAction } from '../api/types';
import { t } from '../lib/i18n';
import { applyTransportProfile, detectAkaiControlPort, detectProfilePort, transportProfiles } from '../lib/midiTransportProfiles';
import { createSignal } from '../lib/reactive';
import { keyName, midiStatus } from '../state/midi';
import {
  armTransport, cancelTransportLearn, installTransportProfile, removeTransportBinding, selectTransportInput, transportActions,
  transportArmed, transportBusy, transportCcConflict, transportConfig, transportError,
} from '../state/midiTransport';

export function MidiTransportMappings() {
  const [ports, setPorts] = createSignal<MidiDevice[]>([]);
  const refresh = () => void be().midiListDevices().then(setPorts).catch(() => {});
  const status = () => midiStatus()?.transport;
  const input = () => transportConfig()?.input;
  const deviceFor = (id: string) => ports().find(d => d.id === id) ?? null;
  const connected = () => status()?.connected;
  const displayedInput = () => input() ? connected()?.id ?? input()?.id ?? '' : '';
  const moveAllowed = (d: MidiDevice) => !transportConfig()?.bindings.length || connected()?.id === d.id;
  const akai = () => {
    const d = detectAkaiControlPort(ports());
    return d && d.id !== connected()?.id && moveAllowed(d) ? d : null;
  };
  const presets = () => {
    const cfg = transportConfig();
    if (!cfg) return [];
    return transportProfiles.flatMap(profile => {
      const device = detectProfilePort(ports(), profile);
      if (!device || !moveAllowed(device)) return [];
      const next = applyTransportProfile(cfg, profile, device, midiStatus()?.connected ?? null);
      return next.bindings.length > cfg.bindings.length ? [{ profile, device }] : [];
    });
  };
  const row = (action: MidiTransportAction) => {
    const binding = () => transportConfig()?.bindings.find(b => b.action === action);
    const learning = () => transportArmed()?.action === action;
    const active = () => {
      const d = binding()?.device, live = connected();
      return !!(d && live && (d.id === live.id
        || (d.name === live.name && ports().filter(p => p.name === d.name).length === 1)));
    };
    const label = () => {
      const b = binding();
      if (!b) return '—';
      const msg = b.button.kind === 'note' ? keyName(b.button.number) : 'CC ' + b.button.number;
      return `${msg} · ${t('d.mt.channel', { ch: b.button.channel + 1 })} · ${b.device.name}`;
    };
    const conflict = () => {
      const b = binding();
      return b?.button.kind === 'cc' && active() && status()?.shared && transportCcConflict(b.button.number);
    };
    return <div class="mm-row mt-row" data-transport-action={action}>
      <span>{t(`d.mt.${action}`)}</span>
      <span class="mt-binding" title={label()}>{learning() ? t('d.mt.press') : label()}
        <Show when={conflict()}><small>{t('d.mt.conflict')}</small></Show>
        <Show when={binding() && !active() && !learning()}><small>{t('d.mt.inactive')}</small></Show>
      </span>
      <button title={t('u.learnMidi')} class="mm-done mt-btn" type="button" disabled={!connected() || transportBusy()}
        onClick={() => learning() ? cancelTransportLearn() : void armTransport(action)}>
        {t(learning() ? 'd.mt.cancel' : binding() ? 'd.mt.relearn' : 'd.mt.learn')}
      </button>
      <Show when={binding()}>
        <button title={t('u.unlinkMidi')} class="mm-done mt-btn mt-remove" type="button" disabled={transportBusy()}
          onClick={() => removeTransportBinding(action)}>{t('d.mt.remove')}</button>
      </Show>
    </div>;
  };
  return <details class="mt-section" onToggle={e => {
    if (e.currentTarget.open) refresh();
    else cancelTransportLearn();
  }}>
    <summary>{t('d.mt.title')} <span>· {t('d.mt.global')}</span></summary>
    <div class="mt-controls">
      <label>{t('d.mt.input')}
        <select title={t('u.midiDevice')} class="sel mt-port" value={displayedInput()} disabled={!transportConfig() || transportBusy()}
          onFocus={refresh} onChange={e => selectTransportInput(deviceFor(e.currentTarget.value))}>
          <option value="">{t('d.mt.keyboard')}</option>
          <Show when={input() && !deviceFor(displayedInput())}><option value={displayedInput()}>{input()?.name}</option></Show>
          <For each={ports()}>{d => <option value={d.id}>{d.name}</option>}</For>
        </select>
      </label>
      <div class="mt-status" role="status"><DemoMessage text={status()?.error ?? (connected() ? connected()?.name : t('d.mt.disconnected'))} /></div>
      <div class="mt-hint">{t('d.mt.hint')}</div>
      <Show when={akai()}>{device => <div class="mt-preset">
        <span>{t('d.mt.akaiPort')}</span>
        <button title={t('u.midiDevice')} class="mm-done" type="button" disabled={transportBusy()}
          onClick={() => selectTransportInput(device())}>{t('d.mt.usePort')}</button>
      </div>}</Show>
      <For each={presets()}>{({ profile, device }) => <div class="mt-preset">
        <span><strong>{profile.name}</strong> · {t(`d.mt.${profile.id}Mode`)}</span>
        <button title={t('u.apply')} class="mm-done" type="button" disabled={transportBusy()}
          onClick={() => installTransportProfile(profile, device)}>{t('d.mt.applyPreset')}</button>
      </div>}</For>
      <Show when={transportError()}><div class="mt-error" role="alert">{transportError()}</div></Show>
    </div>
    <For each={transportActions}>{row}</For>
  </details>;
}
