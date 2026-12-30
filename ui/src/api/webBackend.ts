import type { Backend } from './backend';
import { trackCommand } from './analytics';
import { createCommandBackend, type BackendPlatform } from './commandBackend';
import type { ExportResult, OpenResult, SaveResult } from './types';

/**
 * The browser demo's backend: the real StinStudio engine on a server (`synkopa-web`, app/src/web.rs),
 * one engine per visitor, over a WebSocket. Commands and events are the desktop ones; the
 * engine's audio arrives as 48 kHz PCM and plays through an AudioWorklet with a small jitter buffer.
 * File dialogs become the browser's own file picker and downloads.
 */

type Pending = { ok: (v: unknown) => void; err: (e: Error) => void };

/** Played audio waits this long in the browser before it starts (network jitter). */
const START_MS = 90;
/** More buffered than this (the server clock ran ahead): the oldest audio is dropped. */
const MAX_MS = 400;

const WORKLET = `
class Pcm extends AudioWorkletProcessor {
  constructor() {
    super();
    this.q = []; this.off = 0; this.have = 0; this.playing = false;
    this.port.onmessage = e => {
      const d = e.data;
      if (d === 'flush') { this.q = []; this.off = 0; this.have = 0; this.playing = false; return; }
      this.q.push(d); this.have += d.length >> 1;
      while (this.have > ${MAX_MS * 48} && this.q.length > 1) { const x = this.q.shift(); this.have -= (x.length >> 1) - (this.off >> 1); this.off = 0; }
    };
  }
  process(_in, outs) {
    const l = outs[0][0], r = outs[0][1] || outs[0][0], n = l.length;
    if (!this.playing) { if (this.have >= ${START_MS * 48}) this.playing = true; else return true; }
    for (let i = 0; i < n; i++) {
      const b = this.q[0];
      if (!b) { this.playing = false; this.have = 0; break; }
      l[i] = b[this.off] / 32768; r[i] = b[this.off + 1] / 32768;
      this.off += 2; this.have--;
      if (this.off >= b.length) { this.q.shift(); this.off = 0; }
    }
    return true;
  }
}
registerProcessor('synkopa-pcm', Pcm);
`;

class Player {
  private ctx: AudioContext | null = null;
  private node: AudioWorkletNode | null = null;
  private starting: Promise<void> | null = null;

  constructor() {
    // browsers start audio only from a user gesture
    const unlock = () => { void this.start(); };
    window.addEventListener('pointerdown', unlock, true);
    window.addEventListener('keydown', unlock, true);
  }

  start(): Promise<void> {
    if (this.ctx) return this.ctx.state === 'running' ? Promise.resolve() : this.ctx.resume();
    this.starting ??= (async () => {
      const ctx = new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' });
      const url = URL.createObjectURL(new Blob([WORKLET], { type: 'text/javascript' }));
      await ctx.audioWorklet.addModule(url);
      URL.revokeObjectURL(url);
      const node = new AudioWorkletNode(ctx, 'synkopa-pcm', { numberOfInputs: 0, outputChannelCount: [2] });
      node.connect(ctx.destination);
      this.ctx = ctx; this.node = node;
      await ctx.resume();
    })();
    return this.starting;
  }

  push(pcm: Int16Array) {
    if (this.node && this.ctx?.state === 'running') this.node.port.postMessage(pcm, [pcm.buffer]);
  }

  flush() { this.node?.port.postMessage('flush'); }
}

// App.tsx sets the title to the project basename, an optional dirty marker and the app name.
export function downloadStem(title: string): string {
  return title.replace(/(?: •)? — StinStudio$/, '')
    .replace(/\.(?:stinstudio|synkopa|wave|zip)$/i, '')
    .replace(/[^\p{L}\p{M}\p{N}_ —.-]+/gu, '')
    .trim().replace(/[. ]+$/, '') || 'Song';
}

function download(bytes: Uint8Array<ArrayBuffer>, name: string, type: string) {
  const url = URL.createObjectURL(new Blob([bytes], { type }));
  const a = document.createElement('a');
  a.href = url; a.download = name;
  document.body.appendChild(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

function pickFiles(accept: string, multiple: boolean): Promise<File[] | null> {
  return new Promise(res => {
    const inp = document.createElement('input');
    inp.type = 'file'; inp.accept = accept; inp.multiple = multiple;
    inp.onchange = () => res(inp.files && inp.files.length ? [...inp.files] : null);
    inp.oncancel = () => res(null);
    inp.click();
  });
}

async function base64(f: File): Promise<string> {
  const url = await new Promise<string>((res, rej) => {
    const r = new FileReader();
    r.onload = () => res(r.result as string);
    r.onerror = () => rej(r.error ?? new Error('could not read the file'));
    r.readAsDataURL(f);
  });
  return url.slice(url.indexOf(',') + 1);
}

const unavailable = (what: string) => Promise.reject(new Error(`${what} is not available in the browser demo: download StinStudio for it`));

/** Where the engine server is: the build's `VITE_ENGINE_URL` (a path on this site, or a ws(s) URL).
 *  `?engine=ws://…` picks another one in development builds only: on the public demo a shared
 *  link must not send a visitor's projects to someone else's server. */
export function engineUrl(): string | null {
  const q = new URLSearchParams(location.search).get('engine');
  if (q && import.meta.env.DEV) return q;
  const env: unknown = import.meta.env.VITE_ENGINE_URL;
  return engineUrlFrom(typeof env === 'string' ? env : undefined);
}

export function engineUrlFrom(env: string | undefined): string | null {
  if (!env) return null;
  if (env.startsWith('ws')) return env;
  return `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}${env}`;
}

// Match MAX_JOBS and the inline commands in app/src/web.rs. Startup and waveform
// requests can arrive in a burst. Never hold playback or cancellation behind them.
const inline = new Set(['telemetry_subscribe', 'typing_note', 'note_audition', 'transport_play',
  'transport_stop', 'preview_stop', 'export_cancel', 'get_state']);

export function webJobs() {
  let active = 0;
  const waiting: (() => void)[] = [];
  return async <T>(command: string, send: () => Promise<T>): Promise<T> => {
    if (inline.has(command)) return send();
    if (active < 4) active++;
    else await new Promise<void>(resolve => waiting.push(resolve));
    try {
      return await send();
    } finally {
      const next = waiting.shift();
      if (next) next();
      else active--;
    }
  };
}

export async function webBackend(url: string): Promise<Backend> {
  const ws = new WebSocket(url);
  ws.binaryType = 'arraybuffer';
  const pending = new Map<number, Pending>();
  const listeners = new Map<string, Set<(p: unknown) => void>>();
  let next = 1;
  let telemetry: ((b: ArrayBuffer) => void) | null = null;
  const player = new Player();
  /** Counters for tests and support: audio blocks received, telemetry frames. */
  const stats = { audioBlocks: 0, frames: 0 };
  (window as unknown as { __synkopaWeb?: typeof stats }).__synkopaWeb = stats;
  /** Picked audio files by the stand-in path the UI passes back to `importAudio`. */
  const picked = new Map<string, File>();
  const keep = (f: File) => { const key = `browser:${picked.size + 1}/${f.name}`; picked.set(key, f); return key; };

  const emit = (ev: string, p: unknown) => listeners.get(ev)?.forEach(f => f(p));
  ws.onmessage = m => {
    if (typeof m.data === 'string') {
      const msg = JSON.parse(m.data) as { id?: number; ok?: unknown; err?: string; event?: string; payload?: unknown };
      if (msg.event) { emit(msg.event, msg.payload); return; }
      const p = msg.id != null ? pending.get(msg.id) : undefined;
      if (!p) return;
      pending.delete(msg.id!);
      if (msg.err != null) p.err(new Error(msg.err)); else p.ok(msg.ok ?? null);
      return;
    }
    const buf = m.data as ArrayBuffer;
    const tag = new Uint8Array(buf, 0, 1)[0];
    if (tag === 1) { stats.frames++; telemetry?.(buf.slice(1)); }
    else if (tag === 2) stats.audioBlocks++, player.push(new Int16Array(buf.slice(1)));
    else if (tag === 3) {
      const id = new DataView(buf).getUint32(1, true);
      const p = pending.get(id);
      if (p) { pending.delete(id); p.ok(buf.slice(5)); }
    }
  };
  const closed = new Promise<never>((_, rej) => {
    ws.onclose = () => {
      const e = new Error('the connection to the StinStudio engine was lost: reload the page to start again');
      pending.forEach(p => p.err(e)); pending.clear();
      emit('engine-lost', null);
      rej(e);
    };
  });
  closed.catch(() => {});
  // the server says `ready` once this visitor's engine is set up, or `busy` when it is full
  await new Promise<void>((res, rej) => {
    const offReady = () => { listeners.get('ready')?.clear(); listeners.get('busy')?.clear(); };
    (listeners.get('ready') ?? listeners.set('ready', new Set()).get('ready')!).add(() => { offReady(); res(); });
    (listeners.get('busy') ?? listeners.set('busy', new Set()).get('busy')!).add(n => {
      offReady();
      rej(new Error(`The browser demo is full right now (${n} people are using it). Try again in a few minutes, or download StinStudio.`));
    });
    ws.onerror = () => rej(new Error(`cannot reach the StinStudio engine at ${url}`));
    closed.catch(rej);
  });

  const run = webJobs();
  const invoke = <T>(command: string, args?: Record<string, unknown>): Promise<T> => run<T>(command, () => {
    if (ws.readyState !== WebSocket.OPEN) return Promise.reject(new Error('the connection to the StinStudio engine was lost: reload the page'));
    trackCommand(command, args);
    const id = next++;
    return new Promise<T>((ok, err) => {
      pending.set(id, { ok: ok as (v: unknown) => void, err });
      ws.send(JSON.stringify({ id, cmd: command, args: args ?? {} }));
    });
  });
  const listen = async <T>(event: string, receive: (payload: T) => void) => {
    let s = listeners.get(event);
    if (!s) listeners.set(event, s = new Set());
    const f = receive as (p: unknown) => void;
    s.add(f);
    return () => { s!.delete(f); };
  };

  const { MockBackend } = await import('./mock');
  const host = new MockBackend();
  const platform: BackendPlatform = {
    win: null,
    async subscribeTelemetry(onFrame) { telemetry = onFrame; await invoke('telemetry_subscribe'); },
    async onOsDrop(cb) {
      // files dragged in from the desktop: kept here, uploaded when the UI imports them
      const audio = (f: File) => f.type.startsWith('audio') || /\.(wav|mp3|ogg|flac|m4a|aif+)$/i.test(f.name);
      const over = (e: DragEvent) => { if (e.dataTransfer && [...e.dataTransfer.types].includes('Files')) { e.preventDefault(); cb({ type: 'over', paths: [], x: e.clientX, y: e.clientY }); } };
      const leave = (e: DragEvent) => { if (!e.relatedTarget) cb({ type: 'leave', paths: [], x: 0, y: 0 }); };
      const drop = (e: DragEvent) => {
        if (!e.dataTransfer?.files.length) return;
        e.preventDefault();
        cb({ type: 'drop', paths: [...e.dataTransfer.files].filter(audio).map(keep), x: e.clientX, y: e.clientY });
      };
      window.addEventListener('dragover', over); window.addEventListener('dragleave', leave); window.addEventListener('drop', drop);
      return () => { window.removeEventListener('dragover', over); window.removeEventListener('dragleave', leave); window.removeEventListener('drop', drop); };
    },
    setTitle: title => { document.title = title; },
    closeDetached: id => host.closeDetached(id),
    setDetachedZoom: z => host.setDetachedZoom(z),
    async pickAudioFiles() {
      const files = await pickFiles('audio/*,.wav,.mp3,.flac,.ogg,.aif,.aiff', true);
      if (!files) return null;
      return files.map(keep);
    },
    pickAudioFile: () => unavailable('Choosing a file by path'),
    pickFolder: () => unavailable('Folders'),
    pickMidiFile: () => unavailable('MIDI import'),
    pickInstrumentFile: () => unavailable('Loading sampler instruments'),
    pickSfzSave: () => unavailable('Saving SFZ instruments'),
    pickStyleFile: () => unavailable('Style files'),
    pickTuningFile: () => unavailable('Tuning files'),
    pickStyleSave: () => unavailable('Style files'),
    pickMidiSave: () => unavailable('MIDI export'),
    pickMusicXmlFile: () => unavailable('MusicXML import'),
    pickMusicXmlSave: () => unavailable('MusicXML export'),
    pickCoverArt: () => unavailable('Cover art'),
    async projectOpen(path) {
      if (path) return unavailable('Opening a project by path');
      const files = await pickFiles('.stinstudio,.synkopa,.wave,.zip,application/json,application/zip', false);
      if (!files) return { cancelled: true } as OpenResult;
      const f = files[0];
      return invoke<OpenResult>('web_project_open', { name: f.name, data: await base64(f) });
    },
    async projectSave() {
      // [kind][file]: 0 = a .stinstudio, 1 = a project ZIP carrying the audio you imported
      const buf = await invoke<ArrayBuffer>('web_project_save');
      const zip = new Uint8Array(buf, 0, 1)[0] === 1;
      const stem = downloadStem(document.title);
      const name = `${stem}.${zip ? 'zip' : 'stinstudio'}`;
      download(new Uint8Array(buf.slice(1)), name, zip ? 'application/zip' : 'application/json');
      return { path: name } as SaveResult;
    },
    projectExportZip: () => unavailable('Project ZIP export'),
    async exportAudio(opts) {
      const r = await invoke<ArrayBuffer | ExportResult>('web_export_audio', { ...opts });
      // a cancelled export answers { cancelled: true } instead of a file
      if (!(r instanceof ArrayBuffer)) return r;
      const buf = r;
      const len = new DataView(buf).getUint32(0, true);
      const report = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 4, len))) as Record<string, unknown>;
      const ext = (opts as { format?: string }).format ?? 'wav';
      const name = `${downloadStem(document.title)}.${ext}`;
      download(new Uint8Array(buf.slice(4 + len)), name, ext === 'mp3' ? 'audio/mpeg' : ext === 'flac' ? 'audio/flac' : 'audio/wav');
      return { ...report, out: name } as ExportResult;
    },
    exportStems: () => unavailable('Stem export'),
    exportVideo: () => unavailable('Video export'),
    askApps: () => host.askApps(),
    studioSchema: async () => ({}),
    studioReason: () => Promise.reject(Error("Local model unavailable in web demo")),
    openAsk: (service, prompt, website) => host.openAsk(service, prompt, website),
    openDocs: () => host.openDocs(),
    openSourceCode: () => host.openSourceCode(),
    openReleasePage: version => host.openReleasePage(version),
  };
  const engine = createCommandBackend({ invoke, listen }, platform);
  return {
    ...engine,
    // a stopped song must not keep playing what is still buffered
    transportStop: async () => { const r = await engine.transportStop(); player.flush(); return r; },
    transportSilence: async () => { const r = await engine.transportSilence(); player.flush(); return r; },
    async importAudio(a) {
      // the visitor's own files are uploaded first; then all of them (and any library sounds)
      // import as one batch: one undo step, laid out across tracks like the desktop
      const paths: string[] = [];
      for (const p of a.paths) {
        const f = picked.get(p);
        paths.push(f ? (await invoke<{ path: string }>('web_upload', { name: f.name, data: await base64(f) })).path : p);
      }
      return engine.importAudio({ ...a, paths });
    },
  };
}
