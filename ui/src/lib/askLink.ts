// "Ask AI": the message for the Claude or ChatGPT app. It is built from what this version of the
// app has (its feature list, menus and keys), shown in full before it goes anywhere, and holds
// nothing personal: no song, track, file or folder names. app/src/ask.rs opens the apps.
import features from '../../../FEATURES.md?raw';

export type AskService = 'claude' | 'chatgpt';
export const ASK_SERVICES: readonly AskService[] = ['claude', 'chatgpt'];
/** Which AI apps are installed on this computer (`ask::Installed`). */
export type AskApps = Record<AskService, boolean>;
export const ASK_NAMES: Record<AskService, string> = { claude: 'Claude', chatgpt: 'ChatGPT' };
/** Opened only when neither app is installed and the person picks one; `ask.rs` has the same addresses. */
export const ASK_SITES: Record<AskService, string> = { claude: 'https://claude.ai/new', chatgpt: 'https://chatgpt.com/' };

/** The source repository (Help ▸ About StinStudio ▸ Source code); `links::REPO_URL` in the engine. */
export const REPO_URL = 'https://github.com/stinstinstin-bit/stinstudio';
/** What Help ▸ User guide opens where the guide is not bundled; `links::DOCS_URL` in the engine. */
export const DOCS_URL = `${REPO_URL}#readme`;

/** The most of one area's features the message lists: enough to know what exists, short enough to read. */
const AREA_CHARS = 290;

/** The "What is in the box" table of FEATURES.md as one plain line per area. */
export function featureLines(md: string = features): string[] {
  const out: string[] = [];
  for (const row of md.matchAll(/^\| \*\*(.+?)\*\* \| (.+) \|$/gm)) {
    const text = row[2].replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').replace(/\*\*|`/g, '');
    // whole items only (they are separated by ";", or by "," in a plain list)
    let line = '';
    for (const item of text.split(/(?<=[;,]) /)) {
      if (line && line.length + item.length > AREA_CHARS) break;
      line += (line ? ' ' : '') + item;
    }
    out.push(`${row[1]}: ${line.replace(/[;,]$/, '')}`);
  }
  return out;
}

export interface AskContext {
  version: string | null;
  /** The windows open right now, by their names in the menus. */
  view: string | null;
  /** The app's menus: a name and its commands. */
  menus: { menu: string; items: string[] }[];
  /** [what it does, keys] */
  keys: [string, string][];
}

/** The whole message. The instructions are English (the models follow them best) and ask for the question's language. */
export function askPrompt(question: string, ctx: AskContext): string {
  const lines = [
    `I use ${ctx.version ? `StinStudio ${ctx.version}` : 'StinStudio'}, a free, open-source music studio (a DAW). Help me with the question at the end.`,
    'I am not a technical person: answer in plain language, in short steps, and name the exact menu, button or key. Answer in the language of my question.',
    'Go by the lists below, which come from my version of the app. If they do not show that StinStudio can do something, say you are not sure or that it cannot, instead of guessing. Do not describe another program\'s menus.',
  ];
  if (ctx.view) lines.push(`Open on my screen now: ${ctx.view}.`);
  lines.push('', 'WHAT IT HAS', ...featureLines().map(l => `- ${l}`));
  if (ctx.menus.length) lines.push('', 'MENUS', ...ctx.menus.map(m => `- ${m.menu}: ${m.items.join(', ')}`));
  if (ctx.keys.length) lines.push('', 'KEYS (on a Mac, Cmd works where this says Ctrl)', ...ctx.keys.map(([what, key]) => `- ${what}: ${key}`));
  lines.push('', `MY QUESTION: ${question.trim()}`);
  return lines.join('\n');
}
