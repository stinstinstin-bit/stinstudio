import { describe, expect, it, vi } from 'vitest';
import type { BackendPlatform, CommandTransport } from './commandBackend';
import { createCommandBackend } from './commandBackend';

function client() {
  const invoke = vi.fn(async (_command: string, _args?: Record<string, unknown>): Promise<unknown> => undefined);
  const callbacks = new Map<string, (payload: unknown) => void>();
  const off = vi.fn();
  const connect = vi.fn(async () => {});
  const transport: CommandTransport = {
    invoke: <T>(command: string, args?: Record<string, unknown>) => invoke(command, args) as Promise<T>,
    async listen<T>(event: string, receive: (payload: T) => void) {
      callbacks.set(event, payload => receive(payload as T));
      await connect();
      return () => { callbacks.delete(event); off(); };
    },
  };
  const exportProject = vi.fn(async () => ({ path: 'Example.zip' }));
  const unexpected = () => { throw new Error('Unexpected platform call'); };
  const platform: BackendPlatform = {
    win: null, projectExportZip: exportProject,
    subscribeTelemetry: unexpected, onOsDrop: unexpected, setTitle: unexpected,
    closeDetached: unexpected, setDetachedZoom: unexpected, pickAudioFiles: unexpected,
    pickAudioFile: unexpected, pickFolder: unexpected, pickMidiFile: unexpected, pickMidiSave: unexpected,
    pickInstrumentFile: unexpected, pickSfzSave: unexpected,
    pickMusicXmlFile: unexpected, pickMusicXmlSave: unexpected, pickCoverArt: unexpected, pickStyleFile: unexpected, pickStyleSave: unexpected, pickTuningFile: unexpected,
    projectOpen: unexpected, projectSave: unexpected, exportAudio: unexpected, exportStems: unexpected,
    exportVideo: unexpected, askApps: unexpected, studioSchema: unexpected, studioReason: unexpected, openAsk: unexpected, openDocs: unexpected,
    openSourceCode: unexpected, openReleasePage: unexpected,
  };
  const backend = createCommandBackend(transport, platform);
  return { backend, invoke, off, connect, exportProject, emit: (event: string, payload: unknown) => callbacks.get(event)?.(payload) };
}

describe('shared engine-command backend', () => {
  it('uses the same project revision, gesture and transport arguments for any host', async () => {
    const { backend, invoke, exportProject } = client();
    const ops = [{ op: 'setBpm' as const, bpm: 105 }];
    await backend.beginGesture('Tempo');
    await backend.applyOps(ops, { label: 'Tempo', transient: true, ifRevision: 7 });
    await backend.endGesture();
    await backend.transportPlay(2);
    await backend.transportStop();
    await backend.undo();
    expect(invoke.mock.calls).toEqual([
      ['begin_gesture', { label: 'Tempo' }],
      ['apply_ops', { ops, label: 'Tempo', transient: true, ifRevision: 7 }],
      ['end_gesture', { label: null }],
      ['transport_play', { fromBeat: 2 }],
      ['transport_stop', undefined],
      ['undo', undefined],
    ]);
    await expect(backend.projectExportZip(8)).resolves.toEqual({ path: 'Example.zip' });
    expect(exportProject).toHaveBeenCalledWith(8);
    expect(invoke).toHaveBeenCalledTimes(6);
  });

  it('sends the Session view commands with their engine argument names', async () => {
    const { backend, invoke } = client();
    await backend.sessionLaunch(300);
    await backend.sessionLaunchScene(201);
    await backend.sessionStop(2);
    await backend.sessionStopAll();
    await backend.sessionBackToArrangement();
    expect(invoke.mock.calls).toEqual([
      ['session_launch', { clipId: 300 }],
      ['session_launch_scene', { sceneId: 201 }],
      ['session_stop', { track: 2 }],
      ['session_stop_all', undefined],
      ['session_back_to_arrangement', undefined],
    ]);
  });

  it('decodes waveform bytes without including the rest of the backing buffer', async () => {
    const { backend, invoke } = client();
    const data = new Float32Array([1, -.25, .75, 4]);
    invoke.mockResolvedValueOnce(new Uint8Array(data.buffer, 4, 8));
    const peaks = await backend.sourceWaveTile(9, false, true, 0, 3);
    expect(Array.from(peaks)).toEqual([-.25, .75]);
    expect(invoke).toHaveBeenCalledWith('source_wave_tile', { id: 9, norm: false, rev: true, level: 0, tile: 3 });
  });

  it('passes event payloads through and detaches the listener', async () => {
    const { backend, off, emit } = client();
    const cap = vi.fn();
    const stop = await backend.on('project-open-requested', cap);
    emit('project-open-requested', null);
    stop();
    emit('project-open-requested', null);
    expect(cap).toHaveBeenCalledExactlyOnceWith(null);
    expect(off).toHaveBeenCalledTimes(1);
  });

  it('keeps progress filtering and unsubscribes after a failed command', async () => {
    const { backend, invoke, off, emit } = client();
    const stage = vi.fn();
    const failure = new Error('render failed');
    invoke.mockImplementationOnce(async () => {
      emit('auto-vocal', { clipId: 2, stage: 'other project' });
      emit('auto-vocal', { clipId: 1, stage: 'rendering' });
      throw failure;
    });
    await expect(backend.autoVocal({ clipId: 1 }, stage)).rejects.toBe(failure);
    expect(stage).toHaveBeenCalledExactlyOnceWith('rendering');
    expect(off).toHaveBeenCalledTimes(1);
  });

  it('does not cancel a different client waiting for its own progress subscription', async () => {
    const a = client(), b = client();
    let releaseA!: () => void;
    let releaseB!: () => void;
    a.connect.mockImplementationOnce(() => new Promise(resolve => { releaseA = resolve; }));
    b.connect.mockImplementationOnce(() => new Promise(resolve => { releaseB = resolve; }));
    const first = a.backend.downloadVariationModel('a');
    const second = b.backend.downloadVariationModel('b');
    await a.backend.cancelVariationDownload();
    releaseA();
    releaseB();
    await expect(first).rejects.toThrow('download cancelled');
    await expect(second).resolves.toBeUndefined();
    expect(a.invoke).toHaveBeenCalledTimes(1);
    expect(b.invoke).toHaveBeenCalledWith('download_variation_model', { id: 'b' });
    expect(a.off).toHaveBeenCalledTimes(1);
    expect(b.off).toHaveBeenCalledTimes(1);
  });
});
