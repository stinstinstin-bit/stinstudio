import { DemoMessage } from '../ui/DownloadSynkopa';
// Help ▸ Get free plugins…: browse the awesome-free-vst catalog, see how each plugin did in
// StinStudio's plugin check on this OS, install with one click, open the developer's site or
// source code. The state (catalog, the one running install) lives in state/pluginStore.ts.
import { createMemo, createSignal, For, Show } from 'solid-js';
import type { StorePlugin } from '../api/types';
import { fmtBytes } from '../lib/format';
import { t } from '../lib/i18n';
import {
  cancelStoreInstall, closePluginStore, installStorePlugin, loadStore, openStoreLink, selectStorePlugin, setStoreKind, setStoreQuery,
  STORE, uninstallStorePlugin, visible, type StoreKind,
} from '../state/pluginStore';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

const KINDS: StoreKind[] = ['all', 'instrument', 'effect', 'installed'];
const OS: Record<string, string> = { 'windows-x64': 'Windows', 'linux-x64': 'Linux', 'macos-arm64': 'macOS', 'macos-x64': 'macOS' };
const compact = new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1 });
/** "★ 3.7K" with "3,712 stars on GitHub" as its tooltip; nothing when the catalog has no count. */
function Stars(props: { n: number | null }) {
  return <Show when={props.n != null}><span class="pstore-stars" title={t('d.store.stars', { n: props.n!.toLocaleString() })} data-store-stars={props.n}>★ {compact.format(props.n!)}</span></Show>;
}
const osName = () => OS[STORE.cat?.platform ?? ''] ?? STORE.cat?.platform ?? '';

/** The status dot and its words: what StinStudio's check found on this OS. */
function status(p: StorePlugin): { cls: string; label: string } {
  if (!p.download) return { cls: 'na', label: t('d.store.st.na', { os: osName() }) };
  if (!p.check) return { cls: 'none', label: p.download.kind === 'archive' ? t('d.store.st.unchecked') : t('d.store.st.manual') };
  if (p.check.status === 'works') return { cls: 'works', label: t('d.store.st.works') };
  if (p.check.status === 'issues') return { cls: 'issues', label: t('d.store.st.issues') };
  return { cls: 'fails', label: t('d.store.st.fails') };
}

function Detail(props: { p: StorePlugin }) {
  const p = () => props.p;
  const [shotFailed, setShotFailed] = createSignal<string | null>(null);
  const job = () => (STORE.job?.id === p().id ? STORE.job : null);
  const busyOther = () => !!STORE.job && !job();
  const st = () => status(p());
  const update = () => !!p().installed && p().installed !== p().version;
  const size = () => (p().download?.size ? fmtBytes(p().download!.size!) : '');
  const action = () => {
    const d = p().download;
    if (!d) return null;
    if (d.kind !== 'archive') return 'manual';
    if (p().installed && !update()) return 'installed';
    return 'install';
  };
  return (
    <div class="pstore-detail" data-store-detail={p().id}>
      <Show when={p().screenshot && shotFailed() !== p().screenshot!.url}>
        <div class="pstore-shot">
          <img src={p().screenshot!.url} alt={t('d.store.shotAlt', { name: p().name })} onError={() => setShotFailed(p().screenshot!.url)} />
        </div>
      </Show>
      <div class="pstore-dbody">
        <div class="pstore-title">
          <span class="pstore-name sel-text">{p().name}</span>
          <span class="pstore-ver mono">{p().version}</span>
        </div>
        <div class="pstore-dev">{p().developer} · {p().category || p().kind}<Show when={p().stars != null}> · <Stars n={p().stars} /></Show></div>
        <div class="pstore-links">
          <Show when={p().hasHomepage}><button title={t('u.webPage')} class="smallbtn" onClick={() => openStoreLink(p().id, 'homepage')} data-store-link="homepage">{t('d.store.website')} ↗</button></Show>
          <Show when={p().hasSource}><button title={t('u.webPage')} class="smallbtn" onClick={() => openStoreLink(p().id, 'source')} data-store-link="source">{t('d.store.source')} ↗</button></Show>
          <Show when={p().hasDonate}><button title={t('u.webPage')} class="smallbtn" onClick={() => openStoreLink(p().id, 'donate')} data-store-link="donate">{t('d.store.donate')} ↗</button></Show>
        </div>
        <p class="pstore-desc sel-text">{p().description}</p>
        <Show when={p().notes}><p class="pstore-note">{p().notes}</p></Show>
        <div class={['pstore-check', st().cls]} data-store-check={st().cls}>
          <div class="pstore-check-hd"><i class={['pstore-dot', st().cls]} />{st().label}</div>
          <Show when={p().check}>
            {c => (
              <>
                <Show when={c().problems.length}>
                  <ul><For each={c().problems}>{x => <li class="sel-text">{x}</li>}</For></ul>
                </Show>
                <div class="pstore-check-meta">{t('d.store.checkedOn', { os: osName(), v: c().synkopa ?? '?', date: c().date ?? '?' })}</div>
              </>
            )}
          </Show>
          <div class="pstore-check-meta" data-store-trust>{t('d.store.trust')}</div>
        </div>
        <dl class="pstore-meta">
          <dt>{t('d.store.license')}</dt><dd>{p().license}{p().openSource ? ` · ${t('d.store.oss')}` : ''}</dd>
          <Show when={p().released}><dt>{t('d.store.released')}</dt><dd>{p().released}</dd></Show>
          <Show when={size()}><dt>{t('d.store.download')}</dt><dd>{size()}</dd></Show>
          <Show when={p().installed}><dt>{t('d.store.installedV')}</dt><dd>{p().installed}</dd></Show>
        </dl>
        <Show when={STORE.failed[p().id]}><div class="pstore-err" role="alert" data-store-error>{STORE.failed[p().id]}</div></Show>
      </div>
      <div class="pstore-act dlgfoot">
        <Show when={action() === 'manual'}>
          <span class="pstore-hint">{t('d.store.manualHint')}</span>
          <button title={t('u.webPage')} class="smallbtn primary" onClick={() => openStoreLink(p().id, 'download')} data-store-go>{t('d.store.openDownload')} ↗</button>
        </Show>
        <Show when={action() === null}><span class="pstore-hint">{t('d.store.st.na', { os: osName() })}</span></Show>
        <Show when={action() === 'installed'}>
          <span class="pstore-hint">{t('d.store.installedHint')}</span>
          <button title={t('u.pluginRemove')} class="smallbtn" disabled={STORE.removing === p().id} onClick={() => void uninstallStorePlugin(p().id)} data-store-remove>{t('d.store.remove')}</button>
        </Show>
        <Show when={action() === 'install'}>
          <Show when={job()} fallback={
            <>
              <Show when={p().check?.status === 'fails'}><span class="pstore-hint warn">{t('d.store.failsHint')}</span></Show>
              <Show when={update()}><button title={t('u.pluginRemove')} class="smallbtn" disabled={STORE.removing === p().id} onClick={() => void uninstallStorePlugin(p().id)} data-store-remove>{t('d.store.remove')}</button></Show>
              <button class="smallbtn primary" disabled={busyOther()} title={busyOther() ? t('d.store.busy') : ''} onClick={() => void installStorePlugin(p().id)} data-store-go>
                {update() ? t('d.store.update', { v: p().version }) : p().check?.status === 'fails' ? t('d.store.installAnyway') : t('d.store.install', { size: size() })}
              </button>
            </>
          }>
            {j => (
              <>
                <div class="pstore-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(j().frac * 100)}>
                  <span>{j().frac >= 1 ? t('d.store.installing') : t('d.store.downloading', { pct: Math.round(j().frac * 100) })}</span>
                  <div class="pstore-bar"><div style={{ width: j().frac * 100 + '%' }} /></div>
                </div>
                <button title={t('u.cancel')} class="smallbtn" disabled={j().frac >= 1} onClick={cancelStoreInstall} data-store-cancel>{t('d.store.cancel')}</button>
              </>
            )}
          </Show>
        </Show>
      </div>
    </div>
  );
}

/** The editor screenshot as a small picture in the list; the plugin's initials when there is none. */
function Thumb(props: { p: StorePlugin }) {
  const [failed, setFailed] = createSignal(false);
  return (
    <Show when={props.p.screenshot && !failed()} fallback={<span class="pstore-thumb none" aria-hidden="true">{props.p.name.slice(0, 2)}</span>}>
      <img class="pstore-thumb" src={props.p.screenshot!.url} alt="" loading="lazy" onError={() => setFailed(true)} />
    </Show>
  );
}

export function PluginStore() {
  const list = createMemo(visible);
  const sel = () => STORE.cat?.plugins.find(p => p.id === STORE.sel) ?? null;
  const counts = createMemo(() => {
    const all = STORE.cat?.plugins ?? [];
    return { all: all.length, instrument: all.filter(p => p.kind === 'instrument').length, effect: all.filter(p => p.kind !== 'instrument').length, installed: all.filter(p => p.installed).length };
  });
  const move = (d: number) => {
    const l = list(); if (!l.length) return;
    const i = l.findIndex(p => p.id === STORE.sel);
    selectStorePlugin(l[Math.max(0, Math.min(l.length - 1, (i < 0 ? 0 : i + d)))].id);
    document.querySelector(`[data-store-row="${STORE.sel}"]`)?.scrollIntoView({ block: 'nearest' });
  };
  return (
    <Show when={STORE.open}>
      <DialogBoundary name={t('d.store.title')} close={closePluginStore}>
        <div class="overlay" onPointerDown={closePluginStore}>
          <div class="dialog pstore" aria-labelledby="pstore-title" ref={el => modal(el, { close: closePluginStore })} onPointerDown={e => e.stopPropagation()} data-plugin-store>
            <div class="stems-hd">
              <div class="stems-hd-txt">
                <span id="pstore-title" class="stems-title">{t('d.store.title')}</span>
                <span class="stems-sub">{t('d.store.sub')}</span>
              </div>
              <button class="smallbtn" disabled={STORE.loading} title={t('d.store.refreshTip')} onClick={() => void loadStore(true)} data-store-refresh>{t('d.store.refresh')}</button>
              <button class="stems-x" onClick={closePluginStore} title={t('d.stems.close') + '\n' + t('u.close')} aria-label={t('d.stems.close')}>×</button>
            </div>
            <div class="pstore-bar-top">
              <input title={t('u.search')} class="pstore-q" type="search" placeholder={t('d.store.search')} aria-label={t('d.store.search')} value={STORE.q} data-autofocus
                onInput={e => setStoreQuery(e.currentTarget.value)}
                onKeyDown={e => { if (e.key === 'ArrowDown') { e.preventDefault(); move(1); } else if (e.key === 'ArrowUp') { e.preventDefault(); move(-1); } }} />
              <div class="pstore-kinds" role="tablist">
                <For each={KINDS}>
                  {k => (
                    <button title={t('u.listFilter')} role="tab" aria-selected={STORE.kind === k ? 'true' : 'false'} class={['pstore-kind', { on: STORE.kind === k }]} onClick={() => setStoreKind(k)} data-store-kind={k}>
                      {t(`d.store.kind.${k}` as 'd.store.kind.all')}<span class="mono">{counts()[k]}</span>
                    </button>
                  )}
                </For>
              </div>
            </div>
            <Show when={STORE.cat && STORE.error} fallback={<Show when={STORE.cat?.offline}><div class="pstore-offline" role="status">{t('d.store.offline')}</div></Show>}>
              <div class="pstore-offline" role="status"><DemoMessage text={STORE.error} /></div>
            </Show>
            <Show when={STORE.cat} fallback={
              <div class="pstore-empty" data-store-empty>
                <Show when={STORE.error} fallback={<span>{t('d.store.loading')}</span>}>
                  <span class="pstore-err"><DemoMessage text={STORE.error} /></span>
                  <button title={t('u.retry')} class="smallbtn" onClick={() => void loadStore(true)}>{t('d.store.retry')}</button>
                </Show>
              </div>
            }>
              <div class="pstore-main">
                <div class="pstore-list" role="listbox" aria-label={t('d.store.title')}>
                  <For each={list()} fallback={<div class="pstore-none">{STORE.kind === 'installed' && !STORE.q ? t('d.store.noneInstalled') : t('d.store.noMatch')}</div>}>
                    {p => {
                      const s = () => status(p);
                      return (
                        <div role="option" aria-selected={STORE.sel === p.id ? 'true' : 'false'} class={['pstore-row', { on: STORE.sel === p.id, off: !p.download }]} onClick={() => selectStorePlugin(p.id)} data-store-row={p.id}>
                          <Thumb p={p} />
                          <div class="pstore-row-txt">
                            <span class="pstore-row-name ell">{p.name}</span>
                            <span class="pstore-row-sub"><span class="ell">{p.developer} · {p.category || p.kind}</span><Show when={p.stars != null}><span aria-hidden="true">·</span><Stars n={p.stars} /></Show></span>
                          </div>
                          <Show when={STORE.job?.id === p.id} fallback={
                            <Show when={p.installed} fallback={<i class={['pstore-dot', s().cls]} title={s().label} />}>
                              <span class="pstore-badge" title={t('d.store.installedV') + ' ' + p.installed}>{p.installed !== p.version ? t('d.store.badgeUpdate') : t('d.store.badgeInstalled')}</span>
                            </Show>
                          }>
                            <span class="pstore-badge mono">{Math.round((STORE.job?.frac ?? 0) * 100)}%</span>
                          </Show>
                        </div>
                      );
                    }}
                  </For>
                </div>
                <Show when={sel()} fallback={<div class="pstore-detail pstore-none">{t('d.store.pick')}</div>}>{p => <Detail p={p()} />}</Show>
              </div>
            </Show>
            <div class="pstore-foot">
              <span class="ell mono sel-text" title={STORE.cat?.folder}>{STORE.cat?.folder ? t('d.store.folder', { dir: STORE.cat.folder }) : ''}</span>
            </div>
          </div>
        </div>
      </DialogBoundary>
    </Show>
  );
}
