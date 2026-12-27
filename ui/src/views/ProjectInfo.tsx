import { DemoMessage } from '../ui/DownloadSynkopa';
// File ▸ Project info: the song's title, creator and license — the tags exported audio (MP3)
// and video files carry. One op, one undo step; the fields clamp exactly like the engine clamps
// them, so an unchanged dialog never lands in the undo history. "Use for new projects" keeps
// the creator and license — what stays the same from song to song — as a per-user setting
// every new empty project starts with (Cubase's "Personalization", Studio One's user name).
import { Show } from 'solid-js';
import { createSignal } from '../lib/reactive';
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { MAX_META_LEN, type ProjectMeta } from '../api/types';
import { commit } from '../state/edit';
import { S } from '../state/store';
import { say } from '../state/ui';
import { DialogBoundary } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';

const [open, setOpen] = createSignal(false);
export const openProjectInfo = () => setOpen(true);
export const closeProjectInfo = () => setOpen(false);

/** Each dialog opening counts itself, so a Save whose backend reply lands after the user
 *  cancelled and reopened closes nothing but its own opening. */
let openings = 0;

export function ProjectInfo() {
  return (
    <Show when={open()}>
      <DialogBoundary name={t('a.pi.title')} close={closeProjectInfo}>
        <ProjectInfoDialog />
      </DialogBoundary>
    </Show>
  );
}

/** Trimmed the way the engine's `sanitized` trims — by code point, not UTF-16 units: the same
 *  clamp here and in the op applier means "what the fields show" and "what the op stores"
 *  never drift apart. */
const trim = (v: string) => [...v.trim()].slice(0, MAX_META_LEN).join('');

function ProjectInfoDialog() {
  const mine = ++openings;
  // read on every open: undo, a script or another window may have changed the info since.
  // The revision rides on the commit: if the info changes while the dialog sits open (the
  // CLI, another window), the save refuses instead of overwriting the newer fields.
  const atRevision = S.revision;
  const [title, setTitle] = createSignal(S.project.meta?.title ?? '');
  const [creator, setCreator] = createSignal(S.project.meta?.creator ?? '');
  const [license, setLicense] = createSignal(S.project.meta?.license ?? '');
  const changed = () => {
    const m = S.project.meta ?? {};
    return trim(title()) !== (m.title ?? '') || trim(creator()) !== (m.creator ?? '') || trim(license()) !== (m.license ?? '');
  };
  // the new-project defaults: `null` until the settings answer (the box stays disabled till
  // then). The box starts ticked when this project's creator and license ARE the defaults;
  // ticked on Save stores the fields as the defaults, unticked from ticked clears them.
  const [defs, setDefs] = createSignal<ProjectMeta | null>(null);
  const [useDefault, setUseDefault] = createSignal(false);
  const [defsErr, setDefsErr] = createSignal('');
  let wasDefault = false;
  const isDefault = (d: ProjectMeta, c: string, l: string) => !!(d.creator || d.license) && (d.creator ?? '') === c && (d.license ?? '') === l;
  void be().metaDefaults().then(d => {
    if (mine !== openings) return;
    wasDefault = isDefault(d, trim(creator()), trim(license()));
    setUseDefault(wasDefault);
    setDefs(d);
  }).catch(e => { if (mine === openings) setDefsErr(String(e).replace(/^Error: /, '')); });
  const defaultsChanged = () => {
    const d = defs();
    if (!d) return false;
    if (!useDefault()) return wasDefault;
    return !isDefault(d, trim(creator()), trim(license()));
  };
  const saveDefaults = async () => {
    if (!defaultsChanged()) return true;
    const next: ProjectMeta = useDefault() ? { creator: trim(creator()), license: trim(license()) } : {};
    try {
      setDefs(await be().setMetaDefaults(next));
      return true;
    } catch (e) {
      say(t('a.pi.defaultsFail', { err: String(e) }));
      return false;
    }
  };
  const save = async () => {
    if (!(await saveDefaults()) || mine !== openings) return;
    if (!changed()) return closeProjectInfo();
    const meta: ProjectMeta = {};
    for (const [k, v] of [['title', title()], ['creator', creator()], ['license', license()]] as const) {
      const c = trim(v);
      if (c) meta[k] = c;
    }
    void commit([{ op: 'setProjectMeta', meta }], t('a.pi.title'), { guard: () => true, ifRevision: atRevision }).then(ok => {
      if (ok && mine === openings) closeProjectInfo();
    });
  };

  return (
    <div class="overlay" onPointerDown={closeProjectInfo}>
      <div class="dialog pidlg" role="dialog" aria-label={t('a.pi.title')} ref={el => modal(el, { close: closeProjectInfo })}
        onPointerDown={e => e.stopPropagation()}
        onKeyDown={e => {
          if (e.key === 'Enter' && !e.repeat && !e.isComposing && (e.target as HTMLElement).tagName === 'INPUT') {
            e.preventDefault();
            void save();
          }
        }}>
        <div class="hd"><span>{t('a.pi.title')}</span><button title={t('u.close')} aria-label={t('a.tb.close')} onClick={closeProjectInfo}>×</button></div>
        <div class="pibody">
          <span class="note">{t('a.pi.tip')}</span>
          <label class="plab">{t('a.pi.fTitle')}
            <input title={t('u.infoField')} class="textin" maxlength={MAX_META_LEN} value={title()} data-autofocus data-pi-title
              spellcheck="false" onInput={e => setTitle(e.currentTarget.value)} />
          </label>
          <label class="plab">{t('a.pi.fCreator')}
            <input title={t('u.infoField')} class="textin" maxlength={MAX_META_LEN} value={creator()} data-pi-creator
              spellcheck="false" onInput={e => setCreator(e.currentTarget.value)} />
          </label>
          <label class="plab">{t('a.pi.fLicense')}
            <input title={t('u.infoField')} class="textin" maxlength={MAX_META_LEN} value={license()} data-pi-license
              spellcheck="false" onInput={e => setLicense(e.currentTarget.value)} />
          </label>
          <label class="exchk" title={defsErr() ? t('a.pi.defaultsUnavailable', { err: defsErr() }) : t('a.pi.useDefaultTip')}>
            <input type="checkbox" data-pi-default checked={useDefault()} disabled={!defs()}
              onChange={e => setUseDefault(e.currentTarget.checked)} />{t('a.pi.useDefault')}
          </label>
          <Show when={defsErr()}>
            <span class="note pierr" role="status"><DemoMessage text={t('a.pi.defaultsUnavailable', { err: defsErr() })} /></span>
          </Show>
        </div>
        <div class="dlgfoot">
          <button title={t('u.cancel')} class="smallbtn" onClick={closeProjectInfo}>{t('a.ex.cancel')}</button>
          <button title={t('u.infoSave')} class="smallbtn primary" disabled={!changed() && !defaultsChanged()} onClick={() => void save()}>{t('a.pi.save')}</button>
        </div>
      </div>
    </div>
  );
}
