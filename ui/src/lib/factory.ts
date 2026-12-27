// The standard library and the project the program starts with, as the engine defines them
// (crates/engine/src/factory.rs, demo.rs). `api/factory.json` is generated from the engine and a
// test there fails when it is out of date, so the in-browser mock cannot drift from it.
import data from '../api/factory.json';
import { SAMPLE_ROOT, samplerDefault, VOL_UNITY, type Channel, type Id, type Project, type Source } from '../api/types';

export interface FactoryFile { file: string; name: string; group: string; root: number; pitched: boolean; dur: number; ch: number; bytes: number; color: string }
export const FACTORY_KIT: string = data.kit;
export const FACTORY_FILES: readonly FactoryFile[] = data.files;
const unlisted = new Set(data.unlisted);
export const FACTORY_LISTED_FILES = FACTORY_FILES.filter(f => !unlisted.has(f.file));
export const LIB_SCHEME = 'lib:';
export const libPath = (file: string) => `${LIB_SCHEME}${FACTORY_KIT}/${file}`;
/** The standard-library file a stored path names (`lib:Standard/<file>`), if it is one. */
let byPath: Map<string, FactoryFile> | undefined;
export const factoryFile = (path: string) => (byPath ??= new Map(FACTORY_FILES.map(f => [libPath(f.file), f]))).get(path);
/** File name → channel name of a new project's Channel Rack (model.rs `STARTER_KIT`). */
export const STARTER_KIT: readonly [string, string][] = [['kick-808-short.flac', 'Kick'], ['clap-808.flac', 'Clap'], ['hat-808-closed.flac', 'Hat'], ['snare-808.flac', 'Snare']];

export const emptyProject = (): Project => structuredClone(data.empty) as unknown as Project;
/** What a new song opens with: the first tracks play the starter kit (demo.rs `starter_project`). */
export const starterProject = (): Project => {
  const p = emptyProject();
  (p.channels ?? []).slice(0, STARTER_KIT.length).forEach((c, i) => {
    const t = p.tracks[i]; if (t) p.tracks[i] = { ...t, instrument: c.id, name: c.name, color: c.color, insert: c.insert ?? 0 };
  });
  return p;
};
export const demoProject = (song: true | 'obsidian' = true): Project => structuredClone(song === 'obsidian' ? data.obsidian : data.demo) as unknown as Project;

/** The project source of a standard-library file: the one already there, or a new one (factory.rs `source`). */
export function factorySource(p: Project, file: string): Id | null {
  const f = FACTORY_FILES.find(x => x.file === file); if (!f) return null;
  const path = libPath(file), have = p.sources.find(s => s.path === path);
  if (have) return have.id;
  const s: Source = { id: p.nextId++, name: f.name, color: f.color, path, dur: f.dur, sr: 44100, ch: f.ch, peakDb: -1 };
  p.sources.push(s);
  return s.id;
}
/** The sampler channel of a standard-library file: the first there is, or a new one (model.rs `factory_channel`). */
export function factoryChannel(p: Project, file: string): Id | null {
  const f = FACTORY_FILES.find(x => x.file === file), source = factorySource(p, file);
  if (!f || source == null) return null;
  const chans = p.channels ?? (p.channels = []);
  const have = chans.find(c => c.kind === 'sample' && c.source === source);
  if (have) return have.id;
  const c: Channel = { id: p.nextId++, name: f.name, color: f.color, kind: 'sample', source, sampler: samplerDefault(), vol: VOL_UNITY, pan: 0, mute: false, solo: false, insert: null, root: f.root ?? SAMPLE_ROOT };
  chans.push(c);
  return c.id;
}
/** Kick, Clap, Hat, Snare samplers (model.rs `add_starter_kit`); returns their ids. */
export function addStarterKit(p: Project): Id[] {
  return STARTER_KIT.map(([file, name]) => {
    const id = factoryChannel(p, file)!;
    p.channels!.find(c => c.id === id)!.name = name;
    return id;
  });
}

/**
 * The sources the browser's Audio tab lists: the user's audio (imports, recordings, edits, and any
 * sample with a clip in the Playlist). A standard-library sample that only a sampler channel plays
 * (a new project's starter kit) belongs to the Channel Rack and is left out.
 */
export function browserSources(p: Project): Source[] {
  const onClip = new Set(p.clips.filter(c => c.kind === 'audio').map(c => c.ref));
  const inRack = new Set((p.channels ?? []).flatMap(c => c.kind === 'sample' ? [c.source] : []));
  return p.sources.filter(s => !(s.path.startsWith(LIB_SCHEME) && inRack.has(s.id) && !onClip.has(s.id)));
}
