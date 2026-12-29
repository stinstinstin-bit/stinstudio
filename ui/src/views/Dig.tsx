// View ▸ Dig…: the sound browser built around "what fits this track?" (dig.md). Library and
// Match list sounds ranked for the song (its key and tempo), the Map places every sound by how it
// sounds, Kit rolls a drum kit by Pulse's styles (lock, re-roll, Swap), Stack loops that go
// together, Layer a partner for the selected sound, Hum matches a recorded beatbox or hummed line,
// Make renders a sound with the suite's synths or opens Generate audio. A press auditions in key
// and in time; a double press loads the sound into a new sampler channel. State: state/dig.ts.
import { For, Show } from 'solid-js';
import { createSignal, effect, onCleanup } from '../lib/reactive';
import { t } from '../lib/i18n';
import { ROLE_PALETTES, skin } from '../lib/color';
import { be } from '../api/backend';
import type { DigRole, DigSound } from '../api/types';
import {
  closeDig, DIG, DIG_MODES, DIG_ROLES, digAudition, digHum, digKit, digLayer, digMake, digMakeRequest, digStack, digStop, digSwap, setDig,
  setDigMode, toggleKitLock, toggleStackLock, type DigMode, type KeyFit,
} from '../state/dig';
import { addSamplerFiles } from '../state/pattern';
import { NEB, nebOpener, openNebula } from '../state/nebula';
import { generateSession, openGenerate } from '../state/generate';
import { say } from '../state/ui';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';
import { useSize } from './patternShared';

/** A role's colour: the app's role families (Channel Rack colours). */
export function digColor(r: DigRole): string {
  const p = ROLE_PALETTES;
  const m: Record<DigRole, string> = {
    kick: p.drums[0], snare: p.drums[1], clap: p.drums[2], hat: p.drums[3], openHat: p.drums[3], perc: p.drums[1], ride: p.fx[0], crash: p.fx[2],
    bass: p.bass[0], chord: p.piano[0], lead: p.synth[0], pad: p.synth[1], vocal: p.vocal[0], fx: p.fx[1], drums: p.drums[0], other: p.bus[0],
  };
  return m[r];
}
const MODE_NAME: Record<DigMode, string> = { library: 'Library', map: 'Map', match: 'Match', kit: 'Kit', stack: 'Stack', layer: 'Layer', hum: 'Hum', make: 'Make' };
const ROLE_NAME: Record<DigRole, string> = {
  kick: 'Kick', snare: 'Snare', clap: 'Clap', hat: 'Hat', openHat: 'Open hat', perc: 'Perc', ride: 'Ride', crash: 'Crash', bass: 'Bass', chord: 'Chords',
  lead: 'Lead', pad: 'Pad', vocal: 'Vocal', fx: 'FX', drums: 'Drums', other: 'Other',
};

/** Loads sounds into new sampler channels (one undo step each, as the Browser's drop does). */
async function addToRack(paths: string[]) {
  const n = await addSamplerFiles(paths.map(path => ({ path })));
  if (n) say(t('d.dig.added', { n }));
}

function Row(props: { s: DigSound; extra?: string }) {
  return (
    <div role="option" aria-selected={DIG.sel === props.s.path ? 'true' : 'false'} class={['neb-row', 'dig-row', { on: DIG.sel === props.s.path }]}
      onClick={() => void digAudition(props.s.path)} onDblClick={() => void addToRack([props.s.path])} title={props.s.why?.join(' · ') ?? ''} data-dig-row={props.s.path}>
      <i class="neb-dot" style={{ background: skin(digColor(props.s.role)) }} />
      <span class="neb-row-name ell">{props.s.name}</span>
      <Show when={props.extra}><span class="dig-extra">{props.extra}</span></Show>
      <span class="neb-src mono">{props.s.badge}</span>
      <Show when={props.s.shift}><span class="neb-src mono" title={t('d.dig.shiftTip')}>{(props.s.shift! > 0 ? '+' : '') + props.s.shift}</span></Show>
    </div>
  );
}

function List(props: { items: DigSound[]; extra?: (s: DigSound) => string | undefined }) {
  return (
    <div class="neb-list dig-list" role="listbox" aria-label={t('d.dig.title')} tabindex={0} data-dig-list>
      <For each={props.items} fallback={<div class="pstore-none">{t('d.dig.none')}</div>}>{s => <Row s={s} extra={props.extra?.(s)} />}</For>
    </div>
  );
}

function DigMap() {
  let wrap!: HTMLDivElement, cv!: HTMLCanvasElement;
  const size = useSize(() => wrap);
  const [hover, setHover] = createSignal<string | null>(null);
  const draw = () => {
    const { w, h } = size(); if (!w || !h || !cv) return;
    const dpr = window.devicePixelRatio || 1;
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext('2d'); if (!g) return;
    const css = getComputedStyle(wrap);
    const fg = css.getPropertyValue('--fg-hi').trim(), fg5 = css.getPropertyValue('--fg5').trim();
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    g.font = '500 11px ' + (css.getPropertyValue('--sans') || 'sans-serif');
    g.textAlign = 'center';
    for (const z of DIG.zones) {
      g.fillStyle = skin(digColor(z.role)) + '14';
      g.beginPath(); g.arc(z.x * w, z.y * h, z.r * Math.min(w, h) + 10, 0, Math.PI * 2); g.fill();
      g.fillStyle = fg5;
      g.fillText(`${ROLE_NAME[z.role]} · ${z.count}`, z.x * w, (z.y - z.r) * h - 8);
    }
    for (const p of DIG.points) {
      g.fillStyle = skin(digColor(p.role));
      const on = p.path === DIG.sel || p.path === hover();
      g.beginPath(); g.arc(p.x * w, p.y * h, on ? 5 : 2.5, 0, Math.PI * 2); g.fill();
      if (on) { g.strokeStyle = fg; g.lineWidth = 1.5; g.beginPath(); g.arc(p.x * w, p.y * h, 7, 0, Math.PI * 2); g.stroke(); }
    }
  };
  let raf = 0;
  effect(() => { void [size(), DIG.points, DIG.zones, DIG.sel, hover()]; cancelAnimationFrame(raf); raf = requestAnimationFrame(draw); });
  onCleanup(() => cancelAnimationFrame(raf));
  const nearest = (e: MouseEvent) => {
    const r = cv.getBoundingClientRect(), { w, h } = size();
    let best: string | null = null, d = 10 * 10;
    for (const p of DIG.points) {
      const e2 = (p.x * w - (e.clientX - r.left)) ** 2 + (p.y * h - (e.clientY - r.top)) ** 2;
      if (e2 < d) { d = e2; best = p.path; }
    }
    return best;
  };
  // hover to hear: the sound under the pointer plays once the pointer rests on it
  let timer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(timer));
  const onMove = (e: MouseEvent) => {
    const p = nearest(e);
    if (p === hover()) return;
    setHover(p);
    clearTimeout(timer);
    if (p) timer = setTimeout(() => void digAudition(p), 160);
  };
  return (
    <div class="neb-map dig-map" ref={wrap} data-dig-map>
      <canvas ref={cv} onMouseMove={onMove} onMouseLeave={() => setHover(null)} onDblClick={e => { const p = nearest(e); if (p) void addToRack([p]); }} />
      <div class="neb-map-tools">
        <button class={['pstore-kind', { on: DIG.drumsOnly }]} aria-pressed={DIG.drumsOnly ? 'true' : 'false'} title={t('d.dig.drumsTip')} onClick={() => setDig({ drumsOnly: !DIG.drumsOnly })} data-dig-drums>{t('d.dig.drums')}</button>
      </div>
    </div>
  );
}

function KitPane() {
  return (
    <div class="dig-pane" data-dig-kit>
      <div class="dig-bar">
        <select title={t('u.styleKind')} class="sel" value={DIG.kitStyle} aria-label={t('d.dig.style')} onChange={e => setDig({ kitStyle: e.currentTarget.value })} data-dig-style>
          <For each={DIG.styles.length ? DIG.styles : [DIG.kitStyle]}>{s => <option value={s}>{s}</option>}</For>
        </select>
        <select title={t('u.howMany')} class="sel" value={String(DIG.kitSize)} aria-label={t('d.dig.slots')} onChange={e => setDig({ kitSize: Number(e.currentTarget.value) })}>
          <For each={[8, 12, 16]}>{n => <option value={String(n)}>{t('d.dig.slotsN', { n })}</option>}</For>
        </select>
        <button class="smallbtn" title={t('d.dig.sendTip')} disabled={!DIG.kit.some(s => s.sound)} onClick={() => void addToRack(DIG.kit.flatMap(s => (s.sound ? [s.sound.path] : [])))} data-dig-send>{t('d.dig.send')}</button>
      </div>
      <div class="dig-shelf">
        <For each={DIG.kit}>
          {s => (
            <div class={['dig-tile', { locked: s.locked, on: !!s.sound && DIG.sel === s.sound.path }]} data-dig-slot={s.lane}>
              <div class="dig-tile-hd">
                <i class="neb-dot" style={{ background: skin(digColor(s.role)) }} />
                <span class="ell">{s.name}</span>
                <button class={['dig-lock', { on: s.locked }]} aria-pressed={s.locked ? 'true' : 'false'} title={(s.locked ? t('d.dig.unlock') : t('d.dig.lock')) + '\n' + t('u.lockOne')} onClick={() => toggleKitLock(s.lane)} data-dig-lock={s.lane}>{s.locked ? '■' : '□'}</button>
              </div>
              <button title={t('u.digSound')} class="dig-tile-name ell" disabled={!s.sound} onClick={() => s.sound && void digAudition(s.sound.path)}>{s.sound?.name ?? t('d.dig.empty')}</button>
              <div class="dig-swap">
                <button class="smallbtn" disabled={!s.sound} title={t('d.dig.swapTip')} onClick={() => void digSwap(s.lane, -1)} aria-label={t('d.dig.swapPrev')}>‹</button>
                <button class="smallbtn" disabled={!s.sound} title={t('d.dig.swapTip')} onClick={() => void digSwap(s.lane, 1)} aria-label={t('d.dig.swapNext')} data-dig-swap={s.lane}>›</button>
              </div>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}

function StackPane() {
  return (
    <div class="dig-pane" data-dig-stack>
      <div class="dig-bar">
        <select title={t('u.styleKind')} class="sel" value={DIG.stackGenre} aria-label={t('d.dig.genre')} onChange={e => setDig({ stackGenre: e.currentTarget.value })}>
          <For each={DIG.genres.length ? DIG.genres : [DIG.stackGenre]}>{s => <option value={s}>{s}</option>}</For>
        </select>
        <select title={t('u.howMany')} class="sel" value={String(DIG.stackSize)} aria-label={t('d.dig.layers')} onChange={e => setDig({ stackSize: Number(e.currentTarget.value) })}>
          <For each={[2, 3, 4, 5, 6]}>{n => <option value={String(n)}>{t('d.dig.layersN', { n })}</option>}</For>
        </select>
        <button title={t('u.putInSong')} class="smallbtn" disabled={!DIG.stack.some(l => l.sound)} onClick={() => void addToRack(DIG.stack.flatMap(l => (l.sound ? [l.sound.path] : [])))}>{t('d.dig.send')}</button>
      </div>
      <div class="dig-shelf">
        <For each={DIG.stack}>
          {(l, i) => (
            <div class={['dig-tile', { locked: DIG.stackLocks.includes(i()) }]} data-dig-layer={i()}>
              <div class="dig-tile-hd">
                <i class="neb-dot" style={{ background: skin(digColor(l.role)) }} />
                <span class="ell">{ROLE_NAME[l.role]}</span>
                <button class={['dig-lock', { on: DIG.stackLocks.includes(i()) }]} aria-pressed={DIG.stackLocks.includes(i()) ? 'true' : 'false'} title={t('d.dig.lock') + '\n' + t('u.lockOne')} onClick={() => toggleStackLock(i())}>{DIG.stackLocks.includes(i()) ? '■' : '□'}</button>
              </div>
              <button title={t('u.digSound')} class="dig-tile-name ell" disabled={!l.sound} onClick={() => l.sound && void digAudition(l.sound.path)}>{l.sound?.name ?? t('d.dig.empty')}</button>
              <span class="neb-src mono">{l.sound?.badge ?? ''}</span>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}

function HumPane() {
  const pick = async () => {
    const p = await be().pickAudioFile();
    if (p) await digHum(p);
  };
  return (
    <div class="dig-pane" data-dig-hum>
      <div class="dig-bar">
        <button class="smallbtn primary" onClick={() => void pick()} data-dig-hum-pick title={t('u.humPick')}>{t('d.dig.humPick')}</button>
        <span class="dig-note">{t('d.dig.humHint')}</span>
      </div>
      <Show when={DIG.hum}>
        {h => (
          <div class="dig-cols">
            <div><div class="neb-dlabel">{t('d.dig.humMelody', { n: h().notes })}</div><List items={h().melody} /></div>
            <div><div class="neb-dlabel">{t('d.dig.humRhythm', { n: h().taps })}</div><List items={h().rhythm} /></div>
            <div><div class="neb-dlabel">{t('d.dig.humKit')}</div><List items={h().kit.flatMap(k => (k.sound ? [k.sound] : []))} /></div>
          </div>
        )}
      </Show>
    </div>
  );
}

function MakePane() {
  const [role, setRole] = createSignal<DigRole>(DIG.role ?? 'kick');
  const generate = async (e: MouseEvent) => {
    const r = await digMakeRequest();
    openGenerate('loop', e.currentTarget as HTMLElement);
    if (r) { generateSession()?.setPrompt(r.prompt); generateSession()?.setBars(r.bars); }
  };
  return (
    <div class="dig-pane" data-dig-make>
      <div class="dig-bar">
        <select title={t('u.styleKind')} class="sel" value={role()} aria-label={t('d.dig.role')} onChange={e => setRole(e.currentTarget.value as DigRole)} data-dig-make-role>
          <For each={DIG_ROLES.filter(r => r !== 'drums' && r !== 'vocal')}>{r => <option value={r}>{ROLE_NAME[r]}</option>}</For>
        </select>
        <button class="smallbtn primary" title={t('d.dig.makeTip')} onClick={() => void digMake(role(), Math.floor(Math.random() * 1000))} data-dig-make-go>{t('d.dig.make')}</button>
        <button class="smallbtn" title={t('d.dig.generateTip')} onClick={e => void generate(e)} data-dig-generate>{t('d.dig.generate')}</button>
      </div>
      <p class="dig-note">{t('d.dig.makeHint')}</p>
    </div>
  );
}

function LayerPane() {
  return (
    <div class="dig-pane" data-dig-layer-pane>
      <Show when={DIG.sel} fallback={<p class="dig-note">{t('d.dig.layerHint')}</p>}>
        <div class="dig-bar"><button title={t('u.layerFind')} class="smallbtn" onClick={() => DIG.sel && void digLayer(DIG.sel)}>{t('d.dig.layerFind')}</button></div>
      </Show>
      <List items={DIG.partners} extra={s => s.adds && t(`d.dig.adds.${s.adds}` as 'd.dig.adds.body')} />
    </div>
  );
}

export function Dig() {
  const roll = () => (DIG.mode === 'stack' ? void digStack(true) : void digKit(true));
  const likeThis = async () => {
    if (!DIG.sel) return;
    const near = await be().dig<DigSound[]>({ op: 'near', path: DIG.sel, n: 40, among: 'sameKind' }).catch(() => null);
    if (!near) return;
    if (DIG.mode !== 'library' && DIG.mode !== 'match') setDigMode('library');
    setNearList(near);
  };
  // LIKE THIS lists the sounds nearest the selected one until the search changes
  const [nearList, setNearList] = createSignal<DigSound[] | null>(null);
  effect(() => { void [DIG.text, DIG.role, DIG.keyFit, DIG.kind]; setNearList(null); });
  const items = () => nearList() ?? DIG.hits;
  return (
    <Show when={DIG.open}>
      <DialogBoundary name={t('d.dig.title')} close={closeDig}>
        <div class="overlay" onPointerDown={closeDig}>
          <div class="dialog neb dig" aria-labelledby="dig-title" ref={el => modal(el, { close: () => (DIG.playing ? void digStop() : closeDig()) })} onPointerDown={e => e.stopPropagation()} data-dig>
            <div class="stems-hd">
              <div class="stems-hd-txt">
                <span id="dig-title" class="stems-title">{t('d.dig.title')}</span>
                <span class="stems-sub">{t('d.dig.sub')}</span>
              </div>
              <Show when={DIG.fromStash}><button class="smallbtn" title={t('d.dig.backStash')} data-dig-back-stash onClick={() => { const target = NEB.target; const from = nebOpener(); closeDig(); void openNebula(target ?? undefined, from ?? null, true); }}>{t('d.dig.backStash')}</button></Show>
              <button class="stems-x" onClick={closeDig} title={t('d.dig.close') + '\n' + t('u.close')} aria-label={t('d.dig.close')}>×</button>
            </div>
            <div class="neb-roles" role="tablist">
              <For each={DIG_MODES}>
                {m => <button title={t('u.modePick')} role="tab" aria-selected={DIG.mode === m ? 'true' : 'false'} class={['pstore-kind', { on: DIG.mode === m }]} onClick={() => setDigMode(m)} data-dig-mode={m}>{MODE_NAME[m]}</button>}
              </For>
              <span class="neb-count mono" data-dig-count>{t('d.dig.count', { n: items().length, total: DIG.total })}</span>
            </div>
            <div class="pstore-bar-top dig-face">
              <input class="pstore-q" type="search" placeholder={t('d.dig.search')} title={t('d.dig.searchTip')} aria-label={t('d.dig.search')} value={DIG.text} data-autofocus data-dig-q
                onInput={e => setDig({ text: e.currentTarget.value })} />
              <select class="sel" value={DIG.role ?? ''} aria-label={t('d.dig.role')} title={t('d.dig.roleTip')} onChange={e => setDig({ role: (e.currentTarget.value || null) as DigRole | null })} data-dig-role>
                <option value="">{t('d.dig.anyRole')}</option>
                <For each={DIG_ROLES}>{r => <option value={r}>{ROLE_NAME[r]}</option>}</For>
              </select>
              <select class="sel" value={DIG.keyFit} aria-label={t('d.dig.fits')} title={t('d.dig.fitsTip')} onChange={e => setDig({ keyFit: e.currentTarget.value as KeyFit })} data-dig-fits>
                <For each={['off', 'same', 'friendly', 'any'] as const}>{k => <option value={k}>{t(`d.dig.fits.${k}`)}</option>}</For>
              </select>
              <button class={['pstore-kind', { on: DIG.tempo }]} aria-pressed={DIG.tempo ? 'true' : 'false'} title={t('d.dig.tempoTip')} onClick={() => setDig({ tempo: !DIG.tempo })} data-dig-tempo>{t('d.dig.tempo')}</button>
              <button class="pstore-kind" disabled={!DIG.sel} title={t('d.dig.likeTip')} onClick={() => void likeThis()} data-dig-like>{t('d.dig.like')}</button>
              <label class="dig-knob" title={t('d.dig.toneTip')}>{t('d.dig.tone')}<input type="range" min="-1" max="1" step="0.1" value={DIG.tone} onChange={e => setDig({ tone: Number(e.currentTarget.value) })} data-dig-tone /></label>
              <label class="dig-knob" title={t('d.dig.punchTip')}>{t('d.dig.punch')}<input type="range" min="-1" max="1" step="0.1" value={DIG.punch} onChange={e => setDig({ punch: Number(e.currentTarget.value) })} data-dig-punch /></label>
              <button class="pstore-kind" title={t('d.dig.rollTip')} aria-label={t('d.dig.roll')} disabled={DIG.mode !== 'kit' && DIG.mode !== 'stack'} onClick={roll} data-dig-roll>⚄</button>
            </div>
            <div class="dig-main">
              <Show when={DIG.mode === 'library' || DIG.mode === 'match'}><List items={items()} extra={s => (DIG.mode === 'match' ? s.why?.[0] : undefined)} /></Show>
              <Show when={DIG.mode === 'map'}><DigMap /></Show>
              <Show when={DIG.mode === 'kit'}><KitPane /></Show>
              <Show when={DIG.mode === 'stack'}><StackPane /></Show>
              <Show when={DIG.mode === 'layer'}><LayerPane /></Show>
              <Show when={DIG.mode === 'hum'}><HumPane /></Show>
              <Show when={DIG.mode === 'make'}><MakePane /></Show>
            </div>
            <div class="pstore-act neb-foot">
              <span class={['neb-status', 'ell', { err: !!DIG.error }]} role="status" aria-live="polite" data-dig-status>{DIG.error ?? (DIG.busy ? t('d.dig.busy') : DIG.playing ? t('d.dig.playing') : t('d.dig.idle'))}</span>
              <button title={t('u.stopListen')} class="smallbtn" disabled={!DIG.playing} onClick={() => void digStop()} data-dig-stop>{t('d.dig.stop')}</button>
              <button class="smallbtn primary" disabled={!DIG.sel} title={t('d.dig.addTip')} onClick={() => DIG.sel && void addToRack([DIG.sel])} data-dig-add>{t('d.dig.add')}</button>
            </div>
          </div>
        </div>
      </DialogBoundary>
    </Show>
  );
}
