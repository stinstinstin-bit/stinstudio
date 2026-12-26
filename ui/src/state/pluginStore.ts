// Plugin Store (Help ▸ Get free plugins…, and the effect picker's plugin list): the
// awesome-free-vst catalog for this computer, one install at a time (it runs on while the
// dialog is closed), and what each plugin did in StinStudio's plugin check here.
import { createStore } from '../lib/reactive';
import { be } from '../api/backend';
import type { StoreCatalog, StoreLink, StorePlugin } from '../api/types';
import { t } from '../lib/i18n';
import { requestPluginScan } from './pluginScan';
import { say } from './ui';

export type StoreKind = 'all' | 'instrument' | 'effect' | 'installed';

interface StoreState {
  open: boolean;
  cat: StoreCatalog | null;
  loading: boolean;
  /** The catalog could not be loaded at all (no saved copy either). */
  error: string | null;
  /** The plugin shown on the right. */
  sel: string | null;
  q: string;
  kind: StoreKind;
  /** The install in progress: its id and download fraction. */
  job: { id: string; frac: number } | null;
  /** Why the last install, removal or link of a plugin failed, by id. */
  failed: Record<string, string>;
  /** A removal in progress. */
  removing: string | null;
}

const [st, setSt] = createStore<StoreState>({ open: false, cat: null, loading: false, error: null, sel: null, q: '', kind: 'all', job: null, failed: {}, removing: null });
export const STORE = st;

const msg = (e: unknown) => String((e as Error)?.message ?? e);

export async function loadStore(refresh = false) {
  if (st.loading) return;
  setSt({ loading: true, ...(refresh ? {} : { error: null }) });
  try {
    const cat = await be().storeCatalog(refresh);
    setSt({ cat, error: null });
    keepSelectionVisible();
  } catch (e) {
    setSt('error', msg(e));
  } finally {
    setSt('loading', false);
  }
}

/** The detail panel only shows a plugin the list shows: the first one when the filter hides it. */
function keepSelectionVisible() {
  const shown = visible();
  if (!shown.some(p => p.id === st.sel)) setSt('sel', shown[0]?.id ?? null);
}

export function openPluginStore(kind: StoreKind = 'all') {
  setSt({ open: true, kind, q: '' });
  keepSelectionVisible();
  void loadStore();
}
export const closePluginStore = () => setSt('open', false);
export const setStoreQuery = (q: string) => { setSt('q', q); keepSelectionVisible(); };
export const setStoreKind = (kind: StoreKind) => { setSt('kind', kind); keepSelectionVisible(); };
export const selectStorePlugin = (id: string) => setSt('sel', id);

const rank = (p: StorePlugin) => (p.download?.kind === 'archive' ? 0 : p.download ? 1 : 2) * 3 + (p.check?.status === 'works' ? 0 : p.check?.status === 'issues' ? 1 : 2);

/** The plugins the filter shows: one-click installs first, then what installs from the developer, then the rest. */
export function visible(): StorePlugin[] {
  const q = st.q.trim().toLowerCase();
  return (st.cat?.plugins ?? [])
    .filter(p => st.kind === 'all' || (st.kind === 'installed' ? !!p.installed : st.kind === 'instrument' ? p.kind === 'instrument' : p.kind !== 'instrument'))
    .filter(p => !q || [p.name, p.developer, p.category, p.description, ...p.tags].some(s => s.toLowerCase().includes(q)))
    .sort((a, b) => rank(a) - rank(b) || a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}

const clearFailed = (id: string) => setSt('failed', f => { const { [id]: _, ...rest } = f; return rest; });

/** Downloads and installs `id`; the plugin lists pick it up when it is done. */
export async function installStorePlugin(id: string) {
  if (st.job) return;
  const name = st.cat?.plugins.find(p => p.id === id)?.name ?? id;
  clearFailed(id);
  setSt('job', { id, frac: 0 });
  const off = be().on('store-progress', p => { if (p.id === id && p.total > 0 && st.job) setSt('job', 'frac', p.done / p.total); });
  try {
    setSt('cat', await be().storeInstall(id));
    void requestPluginScan(false).catch(() => {});
    say(t('d.store.say.installed', { name }));
  } catch (e) {
    const m = msg(e);
    if (m === 'install cancelled') say(t('d.store.say.cancelled', { name }));
    else { setSt('failed', id, m); say(t('d.store.say.failed', { name, err: m })); }
  } finally {
    setSt('job', null);
    void off.then(f => f());
  }
}

export const cancelStoreInstall = () => { void be().storeCancel(); };

export async function uninstallStorePlugin(id: string) {
  if (st.removing || st.job?.id === id) return;
  const name = st.cat?.plugins.find(p => p.id === id)?.name ?? id;
  clearFailed(id);
  setSt('removing', id);
  try {
    setSt('cat', await be().storeUninstall(id));
    keepSelectionVisible();
    void requestPluginScan(false).catch(() => {});
    say(t('d.store.say.removed', { name }));
  } catch (e) {
    setSt('failed', id, msg(e));
  } finally {
    setSt('removing', null);
  }
}

export function openStoreLink(id: string, which: StoreLink) {
  be().storeOpen(id, which).catch(e => say(t('d.store.say.linkFailed', { err: msg(e) })));
}
