// Both the Plugins sidebar and the Stash's counterpart shortcut share the
// current query. No permanent preferences or song state are changed.
import { createSignal } from '../lib/reactive';
import { setU } from './ui';
export const [pluginQuery, setPluginQuery] = createSignal('');
export function openPluginLookup(query:string) {
  setPluginQuery(query.trim());
  setU({pickOpen:true,browserTab:'plugins'});
}
