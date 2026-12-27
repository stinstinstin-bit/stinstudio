import { DemoMessage } from '../ui/DownloadSynkopa';
// "StinStudio did not exit cleanly": offered once at start.
// - A project that closed StinStudio while it was opening is not reopened at start: it is offered
//   back here, with its plugins, without them (each slot then offers Load anyway), or later.
// - The plugins that were loaded when the last session died (one of them may be why). Each gets one
//   choice: run it in a separate process (the default for the plugin the crash points at), keep it
//   as it is, or block it from future scans. The choices apply together, with the answer to the
//   project, so the dialog is one decision rather than a row of buttons per plugin.
// - The crash report (engine-built: crash kind, module, stack, plugins, build) can be copied or sent
//   to a new GitHub issue, so a report carries everything needed to look into it.
import { For, Show } from 'solid-js';
import { createSignal, onMount } from '../lib/reactive';
import { be } from '../api/backend';
import type { PluginCrashSuspect } from '../api/types';
import { t } from '../lib/i18n';
import { projectOpen } from '../state/actions';
import { say } from '../state/ui';
import { setPluginIsolation } from '../state/pluginWindows';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

export type CrashChoice = 'isolate' | 'keep' | 'block';
const CHOICES: CrashChoice[] = ['isolate', 'keep', 'block'];

/** One plugin, whatever number of slots it was loaded in: format, class and module. */
const keyOf = (s: PluginCrashSuspect) => `${s.format}|${s.cid}|${s.path}`;
/**
 * The engine lists one suspect per loaded slot; the user decides per plugin. Repeated instances
 * merge into one, keeping the cause any of them carries, and the plugin the crash points at first.
 */
export const mergeSuspects = (list: PluginCrashSuspect[]): PluginCrashSuspect[] => {
  const byKey = new Map<string, PluginCrashSuspect>();
  for (const s of list) {
    const k = keyOf(s), had = byKey.get(k);
    if (!had) byKey.set(k, s);
    else if (!had.cause && s.cause) byKey.set(k, { ...had, cause: s.cause });
  }
  const all = [...byKey.values()];
  return [...all.filter(s => s.cause), ...all.filter(s => !s.cause)];
};

/** The file name of a project path, without its extension. */
const fileName = (p: string) => p.split(/[\\/]/).pop()?.replace(/\.(stinstudio|synkopa|wave)$/i, '') ?? p;
/** A plugin path short enough for one line: its last three parts (the whole path is the tooltip). */
export const shortPath = (p: string) => {
  if (p.split(/[\\/]/).length <= 4) return p;
  const m = /[\\/]([^\\/]+[\\/]){2}[^\\/]+$/.exec(p);
  return m ? '…' + m[0] : p;
};

export function PluginCrash() {
  const [suspects, setSuspects] = createSignal<PluginCrashSuspect[]>([]);
  const [opening, setOpening] = createSignal<string | null>(null);
  const [choice, setChoice] = createSignal<Record<string, CrashChoice>>({});
  /** Choices already saved (a later one may have failed): shown as done, never applied twice. */
  const [applied, setApplied] = createSignal<Record<string, CrashChoice>>({});
  const [busy, setBusy] = createSignal(false);
  const [err, setErr] = createSignal('');
  const [showOthers, setShowOthers] = createSignal(false);
  const [report, setReport] = createSignal<string | null>(null);
  onMount(async () => {
    try {
      const [s, o, r] = await Promise.all([be().pluginCrashSuspects(), be().openingCrash(), be().crashReport().catch(() => null)]);
      setReport(r);
      const merged = mergeSuspects(s);
      if (merged.length) {
        setSuspects(merged);
        // The plugin the crash points at runs separately by default; the others were only loaded.
        setChoice(Object.fromEntries(merged.map(x => [keyOf(x), x.cause ? 'isolate' : 'keep'])));
      }
      if (o) setOpening(o);
    } catch (e) {
      console.warn('crash suspects:', e);
    }
  });

  const culprits = () => suspects().filter(s => s.cause);
  const others = () => suspects().filter(s => !s.cause);
  const lead = () => culprits()[0];
  const title = () => {
    const c = lead();
    if (c) return t(c.cause!.certain ? 'd.crash.titleCrashed' : 'd.crash.titleLikely', { name: c.name });
    return t(opening() != null ? 'd.crash.titleOpening' : 'd.crash.title');
  };
  const sub = () => {
    const o = opening();
    if (o != null) return t(lead() ? 'd.crash.whileOpening' : 'd.crash.openingHint', { name: fileName(o) });
    return t(lead() ? 'd.crash.lastSession' : 'd.crash.loadedHint');
  };
  const done = (s: PluginCrashSuspect) => applied()[keyOf(s)];
  const pick = (s: PluginCrashSuspect) => done(s) ?? choice()[keyOf(s)] ?? 'keep';
  const pending = () => suspects().filter(s => !done(s) && pick(s) !== 'keep');

  /** Apply every plugin choice; on a failure the dialog stays up with the error. */
  const apply = async (): Promise<boolean> => {
    for (const s of pending()) {
      try {
        if (pick(s) === 'block') {
          await be().pluginBlock(s.format, s.path);
          say(t('d.pcrash.blocked', { name: s.name }));
        } else {
          await setPluginIsolation({ format: s.format, cid: s.cid, path: s.path }, true);
          say(t('d.pcrash.isolated', { name: s.name }));
        }
        setApplied(a => ({ ...a, [keyOf(s)]: pick(s) }));
      } catch (e) {
        setErr(t('d.crash.applyFailed', { name: s.name, err: e instanceof Error ? e.message : String(e) }));
        return false;
      }
    }
    return true;
  };
  const close = () => {
    if (opening() != null) void be().openingCrashDismiss().catch(() => {});
    setSuspects([]);
    setOpening(null);
  };
  /** Not now / Esc / ×: nothing is applied and the project is not opened. */
  const dismiss = () => { if (!busy()) close(); };
  const finish = async (open: 'with' | 'without' | null) => {
    if (busy()) return;
    setBusy(true);
    setErr('');
    const ok = await apply();
    setBusy(false);
    if (!ok) return;
    const path = opening();
    close();
    if (path && open) void projectOpen(path, undefined, open === 'without');
  };
  const copyReport = async (quiet = false) => {
    const r = report();
    if (!r) return false;
    try {
      await navigator.clipboard.writeText(r);
      if (!quiet) say(t('d.crash.copied'));
      return true;
    } catch (e) {
      setErr(t('d.crash.copyFailed', { err: e instanceof Error ? e.message : String(e) }));
      return false;
    }
  };
  /** A new issue with the report filled in; the report also goes to the clipboard, for a link too long to carry it. */
  const reportIssue = async () => {
    const r = report();
    if (!r) return;
    const c = lead();
    const issueTitle = c ? `Crash: ${c.name} (${c.cause!.what})` : opening() != null ? 'Crash while opening a project' : 'Crash';
    const ask = '### What were you doing?\n<!-- e.g. reopened a project with one instrument -->\n\n\n### Crash report\n';
    await copyReport(true);
    try {
      await be().openNewIssue(issueTitle, ask + r, ask + 'Paste the crash report here: StinStudio copied it to the clipboard.\n');
      say(t('d.crash.issueOpened'));
    } catch (e) {
      setErr(t('d.crash.issueFailed', { err: e instanceof Error ? e.message : String(e) }));
    }
  };
  /**
   * Once the plugin the crash points at runs in a separate process, opening with plugins is the
   * main answer. Block is not enough: it keeps the plugin out of scans, but a project's saved
   * slots still load it.
   */
  const primaryOpensWith = () => culprits().length > 0 && culprits().every(s => pick(s) === 'isolate');
  /** Arrow keys move the choice within a group, like native radios (one Tab stop per group). */
  const onRadioKey = (e: KeyboardEvent, s: PluginCrashSuspect) => {
    const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
    const to = e.key === 'Home' ? 0 : e.key === 'End' ? CHOICES.length - 1 : step ? (CHOICES.indexOf(pick(s)) + step + CHOICES.length) % CHOICES.length : -1;
    if (to < 0) return;
    e.preventDefault();
    setChoice(m => ({ ...m, [keyOf(s)]: CHOICES[to] }));
    ((e.currentTarget as HTMLElement).children[to] as HTMLElement | undefined)?.focus();
  };

  const Card = (p: { s: PluginCrashSuspect }) => (
    <li class={['crashcard', { culprit: !!p.s.cause }]}>
      <div class="crashcard-hd">
        <span class="crashcard-name" title={p.s.name}>{p.s.name}</span>
        <span class="crashcard-fmt">{p.s.format.toUpperCase()}</span>
        <Show when={p.s.cause}>
          {c => (
            <span class="crashcard-cause" title={[c().what, c().thread ? t('d.pcrash.thread', { thread: c().thread! }) : ''].filter(Boolean).join(' · ')}>
              {t(c().certain ? 'd.pcrash.tagCrashed' : 'd.pcrash.tagLikely')}
            </span>
          )}
        </Show>
      </div>
      <div class="crashcard-path mono" title={p.s.path}><bdi>{shortPath(p.s.path)}</bdi></div>
      <div class="crashseg" role="radiogroup" aria-label={t('d.crash.choiceFor', { name: p.s.name })} onKeyDown={e => { if (!done(p.s) && !busy()) onRadioKey(e, p.s); }}>
        <For each={CHOICES}>
          {c => (
            <button title={t('u.crashChoice')}
              role="radio"
              aria-checked={pick(p.s) === c ? 'true' : 'false'}
              tabindex={pick(p.s) === c ? 0 : -1}
              class={{ on: pick(p.s) === c }}
              disabled={busy() || !!done(p.s)}
              onClick={() => setChoice(m => ({ ...m, [keyOf(p.s)]: c }))}
            >{t(`d.crash.${c}`)}</button>
          )}
        </For>
      </div>
      <p class="crashcard-hint">{done(p.s) ? t(done(p.s) === 'block' ? 'd.pcrash.blocked' : 'd.pcrash.isolated', { name: p.s.name }) : t(`d.crash.${pick(p.s)}Tip`)}</p>
    </li>
  );

  return (
    <Show when={suspects().length > 0 || opening() != null}>
      <DialogBoundary name={title()} close={dismiss}>
      <div class="overlay" onPointerDown={dismiss}>
        <div class="dialog crashdlg" role="dialog" aria-label={title()} ref={el => modal(el, { close: dismiss })} onPointerDown={e => e.stopPropagation()}>
          <div class="crashdlg-hd">
            <div class="crashdlg-hdtext">
              <h2 class="crashdlg-title">{title()}</h2>
              <p class="crashdlg-sub" title={opening() ?? undefined}>{sub()}</p>
            </div>
            <button title={t('u.close')} class="crashdlg-x" onClick={dismiss} aria-label={t('d.ocrash.later')}>×</button>
          </div>
          <Show when={culprits().length}>
            <ul class="crashlist"><For each={culprits()}>{s => <Card s={s} />}</For></ul>
          </Show>
          <Show when={others().length}>
            <Show when={culprits().length} fallback={<ul class="crashlist"><For each={others()}>{s => <Card s={s} />}</For></ul>}>
              <button title={t('u.more')} class="crashmore" aria-expanded={showOthers() ? 'true' : 'false'} onClick={() => setShowOthers(v => !v)}>
                <span class="crashmore-arrow" aria-hidden="true">{showOthers() ? '▾' : '▸'}</span>
                {t('d.crash.others', { n: others().length })}
              </button>
              <Show when={showOthers()}>
                <ul class="crashlist"><For each={others()}>{s => <Card s={s} />}</For></ul>
              </Show>
            </Show>
          </Show>
          <Show when={report()}>
            <div class="crashreport">
              <span>{t('d.crash.reportLead')}</span>
              <button title={t('u.crashCopy')} onClick={() => void copyReport()}>{t('d.crash.copy')}</button>
              <button title={t('u.crashReport')} onClick={() => void reportIssue()}>{t('d.crash.report')}</button>
            </div>
          </Show>
          <Show when={err()}><p class="note warn" role="alert"><DemoMessage text={err()} /></p></Show>
          <div class="crashdlg-foot">
            <Show when={opening() != null} fallback={
              <>
                <div style={{ flex: 1 }} />
                <button title={t('u.close')} class="smallbtn" disabled={busy()} onClick={dismiss}>{t('d.ocrash.later')}</button>
                <button title={t('u.close')} class="smallbtn primary" data-autofocus disabled={busy()} onClick={() => void finish(null)}>
                  {t(pending().length ? 'd.crash.apply' : 'd.pcrash.dismiss')}
                </button>
              </>
            }>
              <button title={t('u.close')} class="smallbtn crashdlg-later" disabled={busy()} onClick={dismiss}>{t('d.ocrash.later')}</button>
              <div style={{ flex: 1 }} />
              <Show when={primaryOpensWith()} fallback={
                <>
                  <button title={t('u.crashNormal')} class="smallbtn" disabled={busy()} onClick={() => void finish('with')}>{t('d.ocrash.normal')}</button>
                  <button title={t('u.crashSafe')} class="smallbtn primary" data-autofocus disabled={busy()} onClick={() => void finish('without')}>{t('d.ocrash.safe')}</button>
                </>
              }>
                <button title={t('u.crashSafe')} class="smallbtn" disabled={busy()} onClick={() => void finish('without')}>{t('d.ocrash.safe')}</button>
                <button title={t('u.crashNormal')} class="smallbtn primary" data-autofocus disabled={busy()} onClick={() => void finish('with')}>{t('d.crash.open', { name: fileName(opening()!) })}</button>
              </Show>
            </Show>
          </div>
        </div>
      </div>
      </DialogBoundary>
    </Show>
  );
}
