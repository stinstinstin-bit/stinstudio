import { DemoMessage } from '../ui/DownloadSynkopa';
import { createMemo, For, Show } from 'solid-js';
import { be } from '../api/backend';
import { PLUGIN_FORMAT_LABEL, type PluginFolders, type PluginInfo, type PluginScanProblem } from '../api/types';
import { t } from '../lib/i18n';
import { createSignal, onMount } from '../lib/reactive';
import { pluginScan, requestPluginScan, retryPluginScan } from '../state/pluginScan';
import { Icon } from '../ui/icons';
import { DeviceIcon, pluginDevice } from '../ui/deviceIcons';

function PluginGroup(p: { title: string; destination: string; instrument?: boolean; items: PluginInfo[] }) {
  return <Show when={p.items.length}>
    <h3 class="sechd plugin-heading">{p.title} <small>{p.items.length}</small><span>{p.destination}</span></h3>
    <ul class="plugin-inventory plugin-results"><For each={p.items}>{item => <li>
      <span class="plugin-art" aria-hidden="true"><DeviceIcon d={pluginDevice(item, !!p.instrument)} size={28} /></span>
      <div class="plugin-name"><span>{item.name}</span><small>{item.vendor}</small>
        <Show when={item.unsupported}><small class="warn">{item.unsupported}</small></Show>
      </div><span class="plugin-format">{PLUGIN_FORMAT_LABEL[item.format]}</span>
    </li>}</For></ul>
  </Show>;
}

export function PluginSettings() {
  const [query, setQuery] = createSignal('');
  const matching = (items: PluginInfo[]) => {
    const term = query().trim().toLowerCase();
    return items.filter(p => [p.name, p.vendor, p.format, p.category].some(v => v.toLowerCase().includes(term)))
      .sort((a, b) => a.name.localeCompare(b.name) || a.vendor.localeCompare(b.vendor));
  };
  const instruments = createMemo(() => matching(pluginScan()?.instruments ?? []));
  const effects = createMemo(() => matching(pluginScan()?.plugins ?? []));
  const [folders, setFolders] = createSignal<PluginFolders | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal('');
  const [retrying, setRetrying] = createSignal<PluginScanProblem | null>(null);
  const [feedback, setFeedback] = createSignal('');
  const moduleName = (path: string) => path.split(/[\\/]/).at(-1) || path;
  const retry = (problem: PluginScanProblem) => run(async () => {
    setFeedback('');
    setRetrying(problem);
    try {
      const result = await retryPluginScan({ format: problem.format, path: problem.path });
      const remaining = result.problems?.find(row => row.format === problem.format && row.path === problem.path);
      const detected = [...result.plugins, ...(result.instruments ?? [])].some(row => row.format === problem.format && row.path === problem.path);
      const key = remaining ? 'd.ps.retryFailed' : detected ? 'd.ps.retryFound' : 'd.ps.retryNoClasses';
      setFeedback(t(key, { name: moduleName(problem.path) }));
    } finally { setRetrying(null); }
  });
  const run = async (action: () => Promise<void>) => {
    if (busy()) return;
    setBusy(true); setError('');
    try { await action(); } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  const load = () => run(async () => {
    const f = await be().pluginSearchFolders();
    setFolders(f);
    if (f.supported) await requestPluginScan(false);
  });
  const edit = (remove?: string) => run(async () => {
    const path = remove ?? await be().pickFolder();
    if (!path) return;
    setFolders(await be().pluginSearchFolders(path, remove != null));
    await requestPluginScan(true, true);
  });
  onMount(() => { void load(); });
  return <>
    <Show when={error()}><p class="note err" role="alert"><DemoMessage text={error()} /></p></Show>
    <Show when={feedback()}><p class="note" role="status">{feedback()}</p></Show>
    <Show when={folders()} fallback={
      <Show when={error()} fallback={<span class="note">{t('d.set.loading')}</span>}>
        <button title={t('u.retry')} class="smallbtn" onClick={load}>{t('d.ps.retry')}</button>
      </Show>
    }>{f => <Show when={f().supported} fallback={<p class="note">{t('d.ps.unsupported')}</p>}>
      <div class="plugin-scan-actions">
        <label class="plugin-search"><Icon d="M16 16l5 5 M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0z" size={15} />
          <input title={t('u.search')} type="search" aria-label={t('d.ps.search')} placeholder={t('d.ps.search')} value={query()} onInput={e => setQuery(e.currentTarget.value)} />
        </label>
        <button title={t('u.pluginScan')} class="smallbtn" aria-label={t('d.ps.find')} disabled={busy()} onClick={() => run(async () => { await requestPluginScan(true); })}>
          <Icon d="M20 5v5h-5 M20 10a8 8 0 1 0-1 7" size={14} />{busy() ? t('d.set.scanning') : t('d.ps.find')}
        </button>
      </div>
      <details class="plugin-folders"><summary>{t('d.ps.folders')}</summary>
        <ul class="plugin-inventory"><For each={f().standard}>{path => <li>{path}</li>}</For>
          <For each={f().custom}>{path => <li><span>{path}</span><button title={t('u.pluginFolderRemove')} class="smallbtn" disabled={busy()} aria-label={t('d.ps.remove') + ': ' + path} onClick={() => edit(path)}>{t('d.ps.remove')}</button></li>}</For>
        </ul>
        <button title={t('u.pluginFolder')} class="smallbtn" disabled={busy()} onClick={() => edit()}>{t('d.ps.add')}</button>
      </details>
      <Show when={pluginScan()}>{s => <>
        <For each={Object.entries(s().unavailable)}>{entry => <p class="note warn">{entry[0].toUpperCase()} · {entry[1]}</p>}</For>
        <Show when={s().problems?.length}>
          <details class="plugin-folders">
            <summary>{t('d.ps.scanProblems', { n: s().problems?.length ?? 0 })}</summary>
            <p class="note">{t('d.ps.scanProblemsTip')}</p>
            <ul class="plugin-inventory">
              <For each={s().problems} keyed={problem => problem.format + ":" + problem.path}>{problem => <li>
                <div class="plugin-name">
                  <span>{moduleName(problem().path)}</span>
                  <small>{PLUGIN_FORMAT_LABEL[problem().format]} · {t(problem().blocked ? 'd.ps.blocked' : 'd.ps.refused')}</small>
                  <small class="warn">{problem().reason ?? t('d.ps.blockedNoReason')}</small>
                  <small>{problem().path}</small>
                </div>
                <button title={t('u.retry')} class="smallbtn" disabled={busy()} aria-label={t('d.ps.retryNamed', { name: moduleName(problem().path) })}
                  onClick={() => void retry(problem())}>
                  {t(retrying() === problem() ? 'd.set.scanning' : 'd.ps.retry')}
                </button>
              </li>}</For>
            </ul>
          </details>
        </Show>
        <Show when={!error() && !busy() && !s().plugins.length && !s().instruments?.length}><p class="note">{t('d.ps.empty')}</p></Show>
        <Show when={query().trim() && !instruments().length && !effects().length && (s().plugins.length || s().instruments?.length)}><p class="note" role="status">{t('d.ps.noMatch')}</p></Show>
        <PluginGroup instrument destination={t('d.ps.rack')} title={t('d.ps.instruments')} items={instruments()} />
        <PluginGroup destination={t('d.ps.mixer')} title={t('d.ps.effects')} items={effects()} />
      </>}</Show>
    </Show>}</Show>
  </>;
}
