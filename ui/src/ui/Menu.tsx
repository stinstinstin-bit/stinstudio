import { Glyph } from './Glyph';
import { For, Match, Show, Switch } from 'solid-js';
import { createSignal, onCleanup, onMount } from '../lib/reactive';
import type { MenuItem } from '../state/ui';
import { CHECK_GLYPH, RENAME_GLYPH, menuGlyph, type MenuGlyph } from './menuIcons';
import { closeMenu, menuSurface, U } from '../state/ui';
import { listenAll, winOf } from './surfaces';
import { OnSurface } from './OnSurface';
import { rawOf, S } from '../state/store';
import { commit } from '../state/edit';
import { clamp, dbText } from '../lib/format';
import { t } from '../lib/i18n';
import { Icon } from './icons';
import { gradientColors, SUGGESTED, SWATCHES, FAMILY } from '../lib/color';
import { INST_ICONS, InstIcon } from './instIcons';
import { isPointerEvent, pressKeepsMenu } from './menuPress';
import { PopupBoundary } from './PanelBoundary';
import { DeviceIcon, type DeviceRef } from './deviceIcons';

/** An optional boolean as Solid 1 wrote it into an `aria-*` attribute: "true" / "false", absent when unset. */
const ariaBool = (v: boolean | undefined): 'true' | 'false' | undefined => (v == null ? undefined : v ? 'true' : 'false');

/**
 * The one context menu (items are built by whoever opens it).
 *
 * A press outside an open menu dismisses it, and the whole press is swallowed (a native menu's
 * click-outside: the control under the pointer does not also fire). That used to be a full-screen
 * backdrop div, but a veil sits above the menu bar: the bar's own z-lift is trapped under the
 * toolbar's stacking context, so pressing another title never reached its button and closed the
 * open menu only — one menu per press. Instead a capture listener dismisses everywhere except
 * inside the open menu and on the bar's titles, whose presses (and hover) open or switch menus.
 *
 * A right-press outside is the exception for its `contextmenu`: like a native menu (Windows
 * Explorer), right-clicking something else closes the open menu and opens that thing's menu in
 * the same click. The press itself is still swallowed (a right-press that deletes, as in the
 * Playlist, never fires), only the `contextmenu` reaches the target; when nothing there takes it,
 * its default (the WebView's own menu) is still blocked.
 */
export function ContextMenu() {
  onMount(() => {
    // the release half of an absorbed press: the click (auxclick / contextmenu for the other
    // buttons) must not fire on whatever sits under the pointer; `swallowing` resets on the
    // next press, so a stray button's events from another press are never eaten
    let swallowing = false, right = false;
    // after the target had its say: a contextmenu nobody handled must not show the WebView's menu
    const unhandled = (e: Event) => { if (!e.defaultPrevented) e.preventDefault(); };
    const release = (e: UIEvent) => {
      if (!swallowing) return;
      // a click synthesized without a press (Enter / Space on the focused control, el.click())
      // is not part of the dismissed press and reaches it even while the press is swallowed
      if (!isPointerEvent(e)) return;
      if (e.type === 'contextmenu' && right) {
        right = false;
        (e.view ?? window).addEventListener('contextmenu', unhandled, { once: true });
        return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    const down = (e: PointerEvent) => {
      swallowing = false;
      right = e.button === 2;
      if (!U.menu) return;
      const el = e.target instanceof Element ? e.target : null;
      if (pressKeepsMenu(el)) return;
      closeMenu();
      e.preventDefault(); // the dismissal keeps focus where it was, like a native menu
      e.stopPropagation();
      swallowing = true;
    };
    // in every window: a press in a detached panel's window dismisses the menu too (ui/surfaces.ts)
    const offs = [listenAll('pointerdown', down, true), ...(['pointerup', 'click', 'auxclick', 'contextmenu'] as const).map(t => listenAll(t, release, true))];
    onCleanup(() => { for (const off of offs) off(); });
  });
  return (
    <Show when={U.menu} keyed>
      {/* a menu that fails to build says so in its place (a press there keeps it, like the menu's own) */}
      {menu => (
        <OnSurface win={menuSurface()}>
          <PopupBoundary name={t('d.ui.pn.menu')} x={menu.x} y={menu.y} close={closeMenu} class="ctxmenu">
            <MenuList items={menu.items} x={menu.x} y={menu.y} />
          </PopupBoundary>
        </OnSurface>
      )}
    </Show>
  );
}

/** One menu panel (`ctxmenu` marks it for the press dismissal; `sub` items open a nested panel on hover). */
function MenuList(props: { items: MenuItem[]; x: number; y: number; sub?: boolean; panelRef?: (panel: HTMLDivElement) => void; onEnter?: () => void }) {
  const [open, setOpen] = createSignal<{ i: number; x: number; y: number } | null>(null);
  let el!: HTMLDivElement;
  const [pos, setPos] = createSignal({ x: props.x, y: props.y });
  // Fit the measured menu again when a palette expands.
  onMount(() => {
    const fit = () => {
      const { width, height } = el.getBoundingClientRect();
      const w = winOf(el);
      const zoom = parseFloat(w.document.documentElement.style.getPropertyValue('--ui-zoom')) || 1;
      setPos({
        x: clamp(props.x, 4, Math.max(4, (w.innerWidth - width) / zoom - 4)),
        y: clamp(props.y, 4, Math.max(4, (w.innerHeight - height) / zoom - 4)),
      });
    };
    fit();
    const resize = new ResizeObserver(fit);
    resize.observe(el);
    onCleanup(() => resize.disconnect());
  });
  const openSub = (i: number, b: HTMLElement) => {
    const r = b.getBoundingClientRect(), W = 230;
    setOpen({ i, x: r.right + W > winOf(b).innerWidth ? r.left - W : r.right - 2, y: r.top - 5 });
  };
  // Keep the active submenu while the mouse travels diagonally toward its measured bounds.
  // Client coordinates match getBoundingClientRect even under UI zoom or viewport fitting.
  let child: HTMLDivElement | undefined;
  let previous: { x: number; y: number } | undefined;
  let origin: { x: number; y: number } | undefined;
  let pending: ReturnType<typeof setTimeout> | undefined;
  let deferredAt = 0;
  let candidate: (() => void) | undefined;
  const cancelAim = () => {
    if (pending !== undefined) clearTimeout(pending);
    pending = undefined;
    candidate = undefined;
    origin = undefined;
    deferredAt = 0;
  };
  onCleanup(cancelAim);
  const towardChild = (p: { x: number; y: number }, from: { x: number; y: number }) => {
    if (!child?.isConnected || !previous) return false;
    const r = child.getBoundingClientRect();
    const left = r.left + r.width / 2 < el.getBoundingClientRect().left + el.getBoundingClientRect().width / 2;
    const edge = left ? r.right : r.left;
    const dx = edge - from.x;
    if (Math.abs(dx) < 1 || (left ? dx >= 0 : dx <= 0)) return false;
    if (left ? p.x <= edge || p.x > previous.x : p.x >= edge || p.x < previous.x) return false;
    const fraction = (p.x - from.x) / dx;
    if (fraction < 0 || fraction > 1) return false;
    const top = from.y + (r.top - 8 - from.y) * fraction;
    const bottom = from.y + (r.bottom + 8 - from.y) * fraction;
    return p.y >= top && p.y <= bottom;
  };
  const hover = (e: PointerEvent, action: () => void) => {
    const p = { x: e.clientX, y: e.clientY };
    if (e.pointerType === 'mouse' && open() && previous && towardChild(p, origin ?? previous)) {
      origin ??= previous;
      candidate = action;
      if (pending === undefined) {
        deferredAt = performance.now();
        pending = setTimeout(() => { const next = candidate; cancelAim(); next?.(); }, 300);
      }
      return;
    }
    cancelAim();
    action();
  };
  const trackAim = (e: PointerEvent) => {
    const p = { x: e.clientX, y: e.clientY };
    if (candidate && origin && previous && (p.x !== previous.x || p.y !== previous.y) && (!towardChild(p, origin) || performance.now() - deferredAt >= 300)) {
      const next = candidate;
      cancelAim();
      next();
    }
    previous = p;
  };
  const glyph = (it: { label: string; glyph?: MenuGlyph; checked?: boolean }) => it.glyph ?? (it.checked != null ? (it.checked ? CHECK_GLYPH : null) : menuGlyph(it.label));
  return (
    <>
          <div ref={node => { el = node; props.panelRef?.(node); }} onPointerEnter={() => props.onEnter?.()} onPointerMove={trackAim} class={['menu ctxmenu', { submenu: !!props.sub }]} style={{ left: pos().x + 'px', top: pos().y + 'px' }} onPointerDown={e => e.stopPropagation()}>
            <For each={props.items}>
              {it => (
                <Switch>
                  <Match when={it.t === 'title' && it}>
                    {i => (
                      <div class={['mt', { 'rename-title': !!i().rename }]}>
                        <span class="menu-title-name" title={i().rename ? i().label : undefined}>{i().label}</span>
                        <Show when={i().rename}>{rename => (
                          <button type="button" class="menu-rename" aria-label={rename().label}
                            title={rename().title ? rename().label + ' · ' + rename().title : rename().label}
                            onPointerEnter={e => hover(e, () => setOpen(null))} onClick={() => rename().act()}>
                            <MenuIco g={RENAME_GLYPH} />
                          </button>
                        )}</Show>
                        <Show when={i().detail}>{detail => (
                          <span class="menu-title-detail" title={detail()}>· {detail()}</span>
                        )}</Show>
                      </div>
                    )}
                  </Match>
                  <Match when={it.t === 'sep'}><div class="ms" /></Match>
                  <Match when={it.t === 'sec' && it}>{i => <div class="msec">{i().label}</div>}</Match>
                  <Match when={it.t === 'sub' && it}>
                    {i => {
                      const idx = props.items.indexOf(i());
                      return (
                        <button title={t('u.submenu')} role="menuitem" aria-haspopup="menu" aria-expanded={open()?.i === idx ? 'true' : 'false'} class={['mi', { hot: open()?.i === idx }]} onPointerEnter={e => { const row = e.currentTarget; if (open()?.i === idx) cancelAim(); else hover(e, () => openSub(idx, row)); }} onClick={e => { cancelAim(); openSub(idx, e.currentTarget); }}>
                          <span class="row" style={{ gap: '8px' }}><Show when={i().device} fallback={<MenuIco g={glyph(i())} />}>{d => <MenuDev d={d()} />}</Show><span>{i().label}</span></span>
                          <span class="kbd" aria-hidden="true">›</span>
                        </button>
                      );
                    }}
                  </Match>
                  <Match when={it.t === 'item' && it}>
                    {i => (
                      <button role={i().checked != null ? 'menuitemcheckbox' : 'menuitem'} aria-checked={ariaBool(i().checked)} aria-disabled={ariaBool(i().disabled)} class={['mi', { danger: !!i().danger, dis: !!i().disabled }]} title={i().title ?? ''} onPointerEnter={e => hover(e, () => setOpen(null))}
                        onClick={() => { if (i().disabled) return; closeMenu(); i().act(); }}>
                        <span class="row" style={{ gap: '8px' }}>
                          <Show when={!i().device && i().icon} fallback={<Show when={i().device} fallback={<MenuIco g={glyph(i())} />}>{d => <MenuDev d={d()} />}</Show>}>
                            <span class="tile" style={{ width: '18px', height: '18px', 'border-radius': '4px', background: 'transparent', color: 'var(--fg3)' }}>
                              <Icon d={i().icon!} size={12} sw={2.2} />
                            </span>
                          </Show>
                          <span>{i().label}</span>
                          <Show when={i().glyph && i().checked}><MenuIco g={CHECK_GLYPH} /></Show>
                        </span>
                        <span class="kbd">{i().kbd ?? ''}</span>
                      </button>
                    )}
                  </Match>
                  <Match when={it.t === 'swatches' && it}>
                    {i => <SwatchRow current={i().current} pick={c => { i().pick(c); closeMenu(); }} />}
                  </Match>
                  <Match when={it.t === 'icons' && it}>
                    {i => <TrackIconRow item={i()} />}
                  </Match>
                  <Match when={it.t === 'gain' && it}>
                    {i => {
                      const clip = () => S.project.clips.find(c => c.id === i().clipId);
                      // a clip of the selection: the whole selection gets the same step (one undo step)
                      const set = (d: number) => {
                        const c = clip(); if (!c) return;
                        const cs = U.sel.includes(c.id) ? S.project.clips.filter(x => U.sel.includes(x.id)) : [c];
                        commit([{ op: 'putClips', clips: cs.map(x => ({ ...rawOf(x), gain: clamp(x.gain + d, -24, 12) })) }], t('d.ui.clipvol'));
                      };
                      return (
                        <div class="gainrow">
                          <span style={{ flex: 1, font: '500 12px var(--sans)', color: 'var(--fg)' }}>{t('d.ui.clipvol')}</span>
                          <button title={t('u.clipQuieter')} onClick={() => set(-1)}>−</button>
                          <span style={{ 'min-width': '54px', 'text-align': 'center', font: '500 11px var(--mono)', color: 'var(--blue)' }}>{dbText(clip()?.gain ?? 0)}</span>
                          <button title={t('u.clipLouder')} onClick={() => set(1)}>+</button>
                        </div>
                      );
                    }}
                  </Match>
                  <Match when={it.t === 'chips' && it}>
                    {i => (
                      <div class={['chiprow', { dis: !!i().disabled }]}>
                        <Show when={i().label}><span class="cl">{i().label}</span></Show>
                        <div class="chips" role={i().label ? 'group' : undefined} aria-label={i().label}>
                          <For each={i().options}>{(o, k) => (
                            <button class={{ on: i().active === k() }} disabled={i().disabled}
                              aria-label={i().optionLabels?.[k()]} title={i().optionLabels?.[k()]}
                              onClick={() => { if (i().disabled) return; if (i().close !== false) closeMenu(); i().pick(k()); }}>{o}</button>
                          )}</For>
                        </div>
                      </div>
                    )}
                  </Match>
                  <Match when={it.t === 'rename' && it}>
                    {i => {
                      let el!: HTMLInputElement;
                      onMount(() => { el.value = i().value; setTimeout(() => { el.focus(); el.select(); }, 0); });
                      // Enter or a click elsewhere keeps the name, Escape drops it
                      let done = false;
                      const keep = () => { if (done) return; done = true; const v = el.value.trim(); closeMenu(); if (v) i().done(v); };
                      return <input title={t('u.nameField')} ref={el} onBlur={keep} onKeyDown={e => {
                        e.stopPropagation();
                        if (e.key === 'Enter') keep();
                        if (e.key === 'Escape') { done = true; closeMenu(); }
                      }} />;
                    }}
                  </Match>
                  <Match when={it.t === 'gradient' && it}>
                    {i => <GradientPicker item={i()} />}
                  </Match>
                </Switch>
              )}
            </For>
          </div>
          {/* keyed: hovering another submenu row must swap the panel, not keep the first one */}
          <Show when={open()} keyed>{o => {
            const it = props.items[o.i];
            return it && it.t === 'sub' ? <MenuList items={it.items} x={o.x} y={o.y} sub panelRef={node => { child = node; }} onEnter={cancelAim} /> : null;
          }}</Show>
    </>
  );
}

/** A device's own icon in a menu row: a little bigger than a glyph, so its shape and colour read. */
function MenuDev(props: { d: DeviceRef }) {
  return <span class="mico dev"><DeviceIcon d={props.d} size={16} /></span>;
}

function MenuIco(props: { g: MenuGlyph | null }) {
  return (
    <span class="mico">
      <Show when={props.g}>{g => (
        <Glyph g={g()} size={12} />
      )}</Show>
    </span>
  );
}

function TrackIconRow(props: { item: Extract<MenuItem, { t: 'icons' }> }) {
  const [more, setMore] = createSignal(false);
  const all = Object.keys(INST_ICONS);
  const current = () => props.item.current ?? props.item.suggested;
  const suggestions = () => [...new Set([current(), 'drums', 'bass', 'piano', 'vocal'])]
    .filter((id): id is string => id != null && all.includes(id)).slice(0, 4);
  const moreLabel = () => t(more() ? 'd.ui.iconsLess' : 'd.ui.iconsMore');
  return (
    <div class="iconpick" role="group" aria-label={t('d.ui.trackIcons')}>
      <For each={more() ? all : suggestions()}>{id => {
        const label = () => INST_ICONS[id].label;
        const selected = () => id === current();
        return (
          <button type="button" title={id === props.item.current ? t('d.ui.iconremove', { label: label() }) : label()}
            aria-label={label()} aria-pressed={ariaBool(selected())} class={{ on: selected() }}
            style={{ color: selected() ? (props.item.color ?? 'var(--fg-hi)') : undefined }}
            onClick={() => { props.item.pick(id === props.item.current ? null : id); closeMenu(); }}>
            <InstIcon id={id} size={14} />
          </button>
        );
      }}</For>
      <button type="button" class="iconmore" title={moreLabel()} aria-label={moreLabel()} aria-expanded={ariaBool(more())}
        onClick={() => setMore(!more())}>{more() ? '−' : '+'}</button>
    </div>
  );
}

/**
 * A colour row that stays small: the current colour (when it is not one of them) and five
 * suggestions; "…" opens the full palette and a free colour picker in place.
 */
function SwatchRow(props: { current?: string; pick: (c: string) => void }) {
  const [more, setMore] = createSignal(false);
  const cur = () => props.current?.toLowerCase();
  const row = () => {
    const c = props.current;
    return c && !SUGGESTED.includes(c.toLowerCase()) ? [c, ...SUGGESTED] : SUGGESTED;
  };
  const all = () => {
    const c = props.current;
    return c && !SWATCHES.includes(c.toLowerCase()) ? [c, ...SWATCHES] : SWATCHES;
  };
  const sw = (c: string) => (
    <button title={t('d.ui.color') + '\n' + t('u.swatch')} style={{ background: c, 'box-shadow': c.toLowerCase() === cur() ? '0 0 0 2px var(--bg7), 0 0 0 4px var(--accent)' : 'none' }} onClick={() => props.pick(c)} />
  );
  return (
    <div class="swatches">
      <For each={more() ? all() : row()}>{sw}</For>
      <Show when={!more()} fallback={
        <label class="swmore" title={t('d.ui.colorCustom')}>
          <input title={t('u.swatch')} type="color" value={props.current ?? FAMILY.melodic} onChange={e => props.pick(e.currentTarget.value)} />
          <span>+</span>
        </label>
      }>
        <button class="swmore" title={t('d.ui.colorMore') + '\n' + t('u.swatchMore')} onClick={() => setMore(true)}>…</button>
      </Show>
    </div>
  );
}

/** FL-style two-endpoint gradient picker: choose start & end colours, preview the sweep, apply in one undo step. */
function GradientPicker(props: { item: Extract<MenuItem, { t: 'gradient' }> }) {
  const [from, setFrom] = createSignal(props.item.from || FAMILY.melodic);
  const [to, setTo] = createSignal(props.item.to || FAMILY.vocals);
  const colors = () => gradientColors(from(), to(), props.item.count);
  const apply = () => { const cols = colors(); closeMenu(); props.item.apply(cols); };
  const row = (label: string, val: () => string, set: (c: string) => void) => (
    <div class="gradrow">
      <span class="gradlbl">{label}</span>
      <div class="swatches">
        <For each={SWATCHES}>{c => (
          <button type="button" title={c} style={{ background: c, 'box-shadow': c.toLowerCase() === val().toLowerCase() ? '0 0 0 2px var(--bg7), 0 0 0 4px var(--accent)' : 'none' }}
            onClick={() => set(c)} />
        )}</For>
        <label class="swmore" title={t('d.ui.colorCustom')}>
          <input title={t('u.swatch')} type="color" value={val()} onInput={e => set(e.currentTarget.value)} />
          <span>+</span>
        </label>
      </div>
    </div>
  );
  return (
    <div class="gradpick" onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); apply(); } else if (e.key === 'Escape') { e.preventDefault(); closeMenu(); } }}>
      {row(t('a.ui.gradientFrom'), from, setFrom)}
      {row(t('a.ui.gradientTo'), to, setTo)}
      <div class="gradbar" aria-label={t('a.ui.gradientTitle', { n: props.item.count })}>
        <For each={colors()}>{c => <span style={{ background: c }} />}</For>
      </div>
      <div class="gradact">
        <button title={t('u.gradient')} type="button" class="gradapply" onClick={apply}>{t('a.ui.gradientApply')}</button>
      </div>
    </div>
  );
}
