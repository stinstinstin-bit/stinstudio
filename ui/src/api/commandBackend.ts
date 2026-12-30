import type { Backend } from './backend';
import type { DigArgs, Id, Relinked, RelinkSearch } from './types';

/** Command/event transport only. The command mapping does not know about Tauri or the browser. */
export interface CommandTransport {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, receive: (payload: T) => void): Promise<() => void>;
}

/** Behaviors that need a host-specific implementation, not just a request to the engine. */
export type BackendPlatform = Pick<Backend,
  | 'win' | 'subscribeTelemetry' | 'onOsDrop' | 'setTitle' | 'closeDetached' | 'setDetachedZoom'
  | 'clipboardAudioFiles' | 'pickAudioFiles' | 'pickAudioFile' | 'pickFolder' | 'pickMidiFile' | 'pickMidiSave' | 'pickInstrumentFile' | 'pickSfzSave'
  | 'pickMusicXmlFile' | 'pickMusicXmlSave' | 'pickCoverArt' | 'pickStyleFile' | 'pickStyleSave' | 'pickTuningFile'
  | 'projectOpen' | 'projectSave' | 'projectExportZip' | 'exportAudio' | 'exportStems' | 'exportVideo'
  | 'askApps' | 'studioSchema' | 'studioReason' | 'openAsk' | 'openDocs' | 'openSourceCode' | 'openReleasePage'
>;

export const toF32 = (r: unknown): Float32Array => {
  if (r instanceof ArrayBuffer) return new Float32Array(r.slice(0, r.byteLength - (r.byteLength % 4)));
  if (ArrayBuffer.isView(r)) { const b = r as ArrayBufferView; return new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength - (b.byteLength % 4))); }
  if (Array.isArray(r)) {
    // A Vec<u8> serialised as JSON numbers: reinterpret as little-endian bytes.
    const u8 = Uint8Array.from(r as number[]);
    return new Float32Array(u8.buffer, 0, u8.byteLength >> 2);
  }
  return new Float32Array(0);
};

/** Use the same command map and event handling for every real engine client. */
export function createCommandBackend({ invoke, listen }: CommandTransport, platform: BackendPlatform): Backend {
  /** Runs a Chop kit command, passing its `chop-kit` progress events for `kit` to `onProgress` (best-effort, like Auto
   *  Vocal's stages: a failed listen() never masks the command's result). */
  const withKitProgress = async <T>(kit: string, onProgress: ((done: number, total: number) => void) | undefined, run: () => Promise<T>): Promise<T> => {
    const off = onProgress
      ? listen<{ kit?: string; done?: number; total?: number }>('chop-kit', p => {
          if (p.kit === kit && typeof p.done === 'number' && typeof p.total === 'number') onProgress(p.done, p.total);
        }).catch(() => null)
      : null;
    try {
      return await run();
    } finally {
      void off?.then(unlisten => unlisten?.(), () => {});
    }
  };
  // A cancel covers the most recent download in this client only.
  let variationDownloadStart = 0, variationDownloadCancelled = 0;
  return {
    ...platform,
    isMock: false,
    getState: () => invoke('get_state'),
    applyOps: (ops, opts) => invoke('apply_ops', { ops, label: opts?.label ?? null, transient: opts?.transient ?? false, ifRevision: opts?.ifRevision ?? null }),
    beginGesture: label => invoke('begin_gesture', { label: label ?? null }),
    endGesture: label => invoke('end_gesture', { label: label ?? null }),
    undo: () => invoke('undo'),
    redo: () => invoke('redo'),
    transportPlay: fromBeat => invoke('transport_play', { fromBeat }),
    transportStop: () => invoke('transport_stop'),
    sessionLaunch: clipId => invoke('session_launch', { clipId }),
    sessionLaunchScene: sceneId => invoke('session_launch_scene', { sceneId }),
    sessionStop: track => invoke('session_stop', { track }),
    sessionStopAll: () => invoke('session_stop_all'),
    livePads: (pads, learn) => invoke('live_pads', { pads, learn }),
    liveAwake: on => invoke('live_awake', { on }),
    sessionBackToArrangement: () => invoke('session_back_to_arrangement'),
    transportSilence: () => invoke('transport_silence'),
    redoSpot: (track, a, b, lead) => invoke('redo_spot', { track, a, b, lead }),
    engineer: a => invoke('engineer', { clipId: a.clipId, beatClipId: a.beatClipId ?? null, label: a.label ?? null }),
    fitVoice: (secs, comp) => invoke('fit_voice', { secs, comp }),
    speechStatus: () => invoke('speech_status'),
    speechAuthorize: () => invoke('speech_authorize'),
    speechBegin: () => invoke('speech_begin'),
    speechListen: id => invoke('speech_listen', { id }),
    speechEnd: (id, cancel) => invoke('speech_end', { id, cancel }),
    inputInfo: () => invoke('input_info'),
    inputLevels: () => invoke('input_levels'),
    measureSynth: (track, chan) => invoke('measure_synth', { track, chan }),
    rateTakes: compId => invoke('rate_takes', { compId }),
    micGain: db => invoke('mic_gain', { db }),
    transportSet: patch => invoke('transport_set', patch),
    automationOverride: (id, on) => invoke('automation_override', { id, on }),
    watchFx: ids => invoke('watch_fx', { ids }),
    fxCatalog: () => invoke('fx_catalog'),
    importAudio: a => invoke('import_audio', { paths: a.paths, track: a.track ?? null, beat: a.beat ?? null, step: a.step ?? true, fit: a.fit ?? false }),
    sourcePeaks: async (id, norm, rev) => toF32(await invoke('source_peaks', { id, norm: !!norm, rev: !!rev })),
    sourceWaveTile: async (id, norm, rev, level, tile) => toF32(await invoke('source_wave_tile', { id, norm, rev, level, tile })),
    sourceOnsets: async id => toF32(await invoke('source_onsets', { id })),
    clipPeaks: async clipId => toF32(await invoke('clip_peaks', { clipId })),
    pitchAnalyze: clipId => invoke('pitch_analyze', { clipId }),
    pitchTarget: (clipId, reference) => invoke('pitch_target', { clipId, reference: reference ?? null }),
    f0ModelStatus: () => invoke('f0_model_status'),
    f0ModelInstall: () => invoke('f0_model_install'),
    noteModelStatus: () => invoke('note_model_status'),
    noteModelInstall: () => invoke('note_model_install'),
    projectKey: () => invoke('project_key'),
    musicAnalyze: a => invoke('music_analyze', { clipId: a?.clipId ?? null, excludeFx: a?.excludeFx ?? null }),
    chordsModelStatus: () => invoke('chords_model_status'),
    chordsModelInstall: () => invoke('chords_model_install'),
    chordsAnalyze: (clipId, detail, structure = false) => invoke('chords_analyze', { clipId, detail: detail ?? null, structure }),
    chordsInsert: (fxId, detail) => invoke('chords_insert', { fxId, detail: detail ?? null }),
    structureModelStatus: () => invoke('structure_model'),
    structureModelInstall: () => invoke('structure_model_install'),
    structureCancel: clipId => invoke('structure_cancel', { clipId: clipId ?? null }),
    chordsAudition: args => invoke('chords_audition', { args }),
    soundAudition: args => invoke('sound_audition', { args }),
    harmonizePlan: a => invoke('harmonize_plan', { args: a ?? {} }),
    harmonizePreview: a => invoke('harmonize_preview', { args: a }),
    harmonizeSong: a => invoke('harmonize_song', { args: a }),
    harmonizeSongPreview: a => invoke('harmonize_song_preview', { args: a }),

    chordsToPattern: args => invoke('chords_to_pattern', { args }),
    extractGroove: args => invoke('extract_groove', { args }),
    audioToMidi: args => invoke('audio_to_midi', { args }),
    autoVocalPlan: a => invoke('auto_vocal_plan', { clipId: a.clipId, beatClipId: a.beatClipId ?? null, style: a.style ?? null, bakeRider: a.bakeRider ?? null }),
    bakeRider: a => invoke('bake_rider', { clipId: a.clipId, params: a.params }),
    voiceBanks: () => invoke('voice_banks'),
    voiceBankInstall: name => invoke('voice_bank_install', { name }),
    voiceG2pInstall: () => invoke('voice_g2p_install'),
    renderVoice: a => invoke('render_voice', { clipId: a.clipId, bank: a.bank ?? null, language: a.language ?? null, ifRevision: a.ifRevision ?? null }),
    autoVocal: async (a, onStage) => {
      // stage events are best-effort: a failed listen() must never mask the command's result,
      // and a journey only hears its own clip's stages (the payload carries the clipId)
      const off = onStage
        ? listen<{ clipId?: Id; stage?: string }>('auto-vocal', p => {
            if (p.clipId === a.clipId) onStage(p.stage ?? '');
          }).catch(() => null)
        : null;
      try {
        return await invoke('auto_vocal', { clipId: a.clipId, beatClipId: a.beatClipId ?? null, style: a.style ?? null, noBake: a.noBake ?? null, label: a.label ?? null });
      } finally {
        void off?.then(unlisten => unlisten?.(), () => {});
      }
    },
    masterListen: async (a, onProgress) => {
      // progress events are best-effort, like Auto Vocal's stages
      const off = onProgress
        ? listen<{ fxId?: Id; progress?: number }>('master-listen', p => {
            if (p.fxId === a.fxId && typeof p.progress === 'number') onProgress(p.progress);
          }).catch(() => null)
        : null;
      try {
        return await invoke('master_listen', { fxId: a.fxId, target: a.target ?? null, label: a.label ?? null });
      } finally {
        void off?.then(unlisten => unlisten?.(), () => {});
      }
    },
    masterListenCancel: () => invoke('master_listen_cancel'),
    carveMatch: fxId => invoke('carve_match', { fxId }),
    pulseTake: chanId => invoke('pulse_take', { chanId }),
    pulseExtractGroove: (chanId, from) => invoke('pulse_extract_groove', { chanId, patternId: from.patternId ?? null, sourceId: from.sourceId ?? null }),
    vertexView: (chanId, layerB) => invoke('vertex_view', { chanId, layerB }),
    vertexLive: chanId => invoke('vertex_live', { chanId }),
    vertexTuning: (chanId, path) => invoke('vertex_tuning', { chanId, path }),
    keystoneTeach: (chanId, bars) => invoke('keystone_teach', { chanId, bars }),
    chopScatter: (chanId, bars, seed) => invoke('chop_scatter', { chanId, bars, seed }),
    carveSaveReference: fxId => invoke('carve_save_reference', { fxId }),
    carveSketch: (fxId, points) => invoke('carve_sketch', { fxId, points }),
    lensView: fxId => invoke('lens_view', { fxId }),
    lensVisual: (fxId, epoch, after) => invoke('lens_visual', { fxId, epoch, after }),
    crestAssist: async (fxId, onProgress) => {
      const off = onProgress
        ? listen<{ fxId?: Id; progress?: number }>('crest-assist', p => {
            if (p.fxId === fxId && typeof p.progress === 'number') onProgress(p.progress);
          }).catch(() => null)
        : null;
      try {
        return await invoke('crest_assist', { fxId });
      } finally {
        void off?.then(unlisten => unlisten?.(), () => {});
      }
    },
    sidechain: a => invoke('sidechain', { fxId: a.fxId ?? null, from: a.from ?? null, to: a.to ?? null, off: a.off ?? null, ifRevision: a.ifRevision ?? null, label: a.label ?? null }),
    trimClip: clipId => invoke('trim_clip', { clipId }),
    makeUnique: clipIds => invoke('make_unique', { clipIds }),
    clipSample: clipId => invoke('clip_sample', { clipId }),
    autoSample: (chanId, spec) => invoke('auto_sample', { chanId, spec }),
    chopMemory: chanId => invoke('chop_memory', { chanId }),
    chopPurge: chanId => invoke('chop_purge', { chanId }),
    chopImport: (path, preset) => invoke('chop_import', { path, preset: preset ?? null }),
    chopImportPresets: path => invoke('chop_import_presets', { path }),
    chopKitPrepare: (kit, onProgress) => withKitProgress(kit, onProgress, () => invoke('chop_kit_prepare', { kit })),
    chopKitLoad: (kit, onProgress) => withKitProgress(kit, onProgress, () => invoke('chop_kit_load', { kit })),
    chopExportSfz: (chanId, path, part) => invoke('chop_export_sfz', { chanId, path, part: part ?? null }),
    bounceSlot: clipId => invoke('bounce_slot', { clipId }),
    exportInPlace: (clipIds, range) => invoke('export_in_place', { clipIds, range: range ?? null }),
    consolidateTrack: (track, fromSongStart) => invoke('consolidate_track', { track, fromSongStart }),
    unfreezeTrack: track => invoke('unfreeze_track', { track }),
    stemsModelStatus: () => invoke('stems_model_status'),
    stemsModelInstall: () => invoke('stems_model_install'),
    variationChoices: () => invoke('variation_choices'),
    downloadVariationModel: async (id, progress) => {
      // a Cancel that lands while the listener is still being attached must stop the start too
      const start = ++variationDownloadStart;
      const off = await listen<{ id:string; done:number; total:number }>('variation-download-progress', p => {
        if (p.id === id) progress?.(p.done, p.total);
      });
      try {
        if (variationDownloadCancelled === start) throw new Error('download cancelled');
        await invoke('download_variation_model', { id });
      } finally { off(); }
    },
    cancelVariationDownload: () => { variationDownloadCancelled = variationDownloadStart; return invoke('cancel_variation_download'); },
    sketchVarySource: (id, clipId, from, to) => invoke('sketch_vary_source', { id, clipId, from, to }),
    sketchVary: (id, direction, options) => invoke('sketch_vary', { id, direction, options }),
    sketchVaryAudition: (id, index) => invoke('sketch_vary_audition', { id, index }),
    sketchVaryReplace: (id, index) => invoke('sketch_vary_replace', { id, index }),
    extractStems: (clipId, stems, map) => invoke('extract_stems', { clipId, stems, map }),
    stemsCancel: () => invoke('stems_cancel'),
    cleanupModelStatus: () => invoke('cleanup_model_status'),
    cleanupModelInstall: () => invoke('cleanup_model_install'),
    cleanupAnalyze: clipId => invoke('cleanup_analyze', { clipId }),
    cleanupPreview: (clipId, settings, which, fromS) => invoke('cleanup_preview', { clipId, settings, which, fromS: fromS ?? null }),
    cleanupApply: (clipId, settings) => invoke('cleanup_apply', { clipId, settings }),
    cleanupCancel: () => invoke('cleanup_cancel'),
    relinkSources: async items => (await invoke<{ relinked: Relinked[] }>('relink_sources', { args: { items } })).relinked,
    relinkSearch: async folder => (await invoke<{ search: RelinkSearch }>('relink_search', { args: { folder } })).search,
    mixAssist: (cmd, args) => invoke('mix_assist', { cmd, args }),
    rack: (cmd, args) => invoke('rack', { cmd, args }),
    compass: (cmd, args) => invoke('compass', { cmd, args }),
    style: (cmd, args) => invoke('style', { cmd, args }),
    fxChains: () => invoke('fx_chain', { cmd: 'fx_chains', args: {} }),
    fxChainSave: (insert, name, overwrite = false) => invoke('fx_chain', { cmd: 'fx_chain_save', args: { insert, name, overwrite } }),
    fxChainLoad: (insert, name, mode) => invoke('fx_chain', { cmd: 'fx_chain_load', args: { insert, name, mode } }),
    fxChainShare: name => invoke('fx_chain', { cmd: 'fx_chain_share', args: { name } }),
    fxChainReceive: code => invoke('fx_chain', { cmd: 'fx_chain_receive', args: { code } }),
    fxChainRename: (name, to) => invoke('fx_chain', { cmd: 'fx_chain_rename', args: { name, to } }),
    fxChainDelete: name => invoke('fx_chain', { cmd: 'fx_chain_delete', args: { name } }),
    midiInspect: path => invoke('midi', { cmd: 'midi_inspect', args: { path } }),
    midiImport: args => invoke('midi', { cmd: 'midi_import', args }),
    midiExport: args => invoke('midi', { cmd: 'midi_export', args }),
    musicxmlInspect: path => invoke('musicxml', { cmd: 'musicxml_inspect', args: { path } }),
    musicxmlImport: args => invoke('musicxml', { cmd: 'musicxml_import', args }),
    musicxmlExport: args => invoke('musicxml', { cmd: 'musicxml_export', args }),
    staffView: args => invoke('musicxml', { cmd: 'staff_view', args }),
    flattenComp: clipId => invoke('flatten_comp', { clipId }),
    compAudition: (compId, takeId) => invoke('comp_audition', { compId, takeId }),
    previewClip: (clipId, from) => invoke('preview_clip', { clipId, from: from ?? null }),
    previewClipKey: a => invoke('preview_clip_key', { clipId: a.clipId, key: a.key, vel: a.vel ?? null }),
    melodyChannels: clipId => invoke('melody_channels', { clipId }),
    melodyReference: (clipId, channel, span) => invoke('melody_reference', { clipId, channel, span: span ?? null }),
    sketchOpen: id => invoke('sketch_open', { id }),
    sketchInstall: async (id, progress) => {
      const off = await listen<{ id:string; done:number; total:number }>('sketch-install-progress', p => {
        if (p.id === id && p.total > 0) progress(p.done, p.total);
      });
      try { await invoke('sketch_install', { id }); } finally { off(); }
    },
    sketchSlip: (id,index,start) => invoke('sketch_slip', {id,index,start}),
    sketchClose: id => invoke('sketch_close', { id }),
    sketchCancel: id => invoke('sketch_cancel', { id }),
    sketchGenerate: (id, request) => invoke('sketch_generate', { id, request }),
    sketchAudition: (id, index, anchor) => invoke('sketch_audition', { id, index, anchor }),
    sketchPlace: (id, index, track, beat) => invoke('sketch_place', { id, index, track, beat }),
    previewFile: path => invoke('preview_file', { path }),
    previewSynthPreset: (ch, name) => invoke('preview_synth_preset', { ch, name }),
    previewStop: token => invoke('preview_stop', { token }),
    previewSource: (id, span) => invoke('preview_source', { id, from: span?.[0] ?? null, to: span?.[1] ?? null }),
    typingSustain: down => invoke('typing_sustain', { down }),
    typingNote: a => invoke('typing_note', { ch: a.ch, key: a.key, vel: a.vel ?? null, on: a.on, capture: a.capture ?? null }),
    midiCaptureArm: target => invoke('midi_capture_arm', { target }),
    midiCaptureClear: () => invoke('midi_capture_clear'),
    midiCaptureCommit: () => invoke('midi_capture_commit'),
    noteAudition: a => invoke('note_audition', { ch: a.ch, key: a.key ?? null, vel: a.vel ?? null, pattern: a.pattern ?? null }),
    patternPlay: (pattern, o) => invoke('pattern_play', { pattern, from: o?.from ?? null, range: o?.range ? [o.range.a, o.range.b] : null }),
    patternLoop: range => invoke('pattern_loop', { range: range ? [range.a, range.b] : null }),
    audioHosts: () => invoke('audio_hosts'),
    audioDevices: host => invoke('audio_devices', { host }),
    audioGetConfig: () => invoke('audio_get_config'),
    // Sent both as `config` and flattened, so either command signature deserialises it.
    audioSetConfig: cfg => invoke('audio_set_config', { config: cfg, ...cfg }),
    audioMeasureLatency: () => invoke('audio_measure_latency'),
    midiListDevices: () => invoke('midi_list_devices'),
    midiListOutputs: () => invoke('midi_list_outputs'),
    midiSetClockPorts: names => invoke('midi_set_clock_ports', { names }),
    midiSelectDevice: id => invoke('midi_select_device', { id }),
    midiStatus: () => invoke('midi_status'),
    midiGetTransport: () => invoke('midi_get_transport'),
    midiSetTransport: config => invoke('midi_set_transport', { config }),
    midiTransportLearn: token => invoke('midi_transport_learn', { token }),
    midiSetTarget: channel => invoke('midi_set_target', { channel }),
    midiSetVelocity: fixed => invoke('midi_set_velocity', { fixed }),
    midiSetVelocityCurve: curve => invoke('midi_set_velocity_curve', { curve }),
    armMidiCc: (cc, anchor, sinceRevision) => invoke('midi_arm_cc', { cc, anchor, sinceRevision }),
    controllersList: () => invoke('controllers_list'),
    controllersSet: (model, on) => invoke('controllers_set', { model, on }),
    controllersShow: (id, frame) => invoke('controllers_show', { id, frame }),
    midiLearnListen: on => invoke('midi_learn_listen', { on }),
    libraryList: () => invoke('library_list'),
    libraryInstall: id => invoke('library_install', { id }),
    keysStatus: () => invoke('keys_status'),
    keysRetry: (id: string) => invoke('keys_retry', { id }),
    libraryFiles: q => invoke('library_files', { kit: q.kit ?? null, folder: q.folder ?? null }),
    libraryAnalyze: paths => invoke('library_analyze', { paths }),
    librarySimilar: (path, among, n) => invoke('library_similar', { path, among, n: n ?? null }),
    dig: <T,>(args: DigArgs) => invoke<T>('dig', { args }),
    libraryAddFolder: () => invoke('library_add_folder'),
    libraryRemoveFolder: path => invoke('library_remove_folder', { path }),
    projectNew: demo => invoke('project_new', { demo: demo ?? false }),
    draftList: () => invoke('draft_list'),
    draftKeep: () => invoke('draft_keep'),
    templateList: () => invoke('template_list'),
    templateSave: name => invoke('template_save', { name }),
    templateOpen: (name, ifRevision) => invoke('template_open', { name, ifRevision: ifRevision ?? null }),
    takeProjectOpenRequests: () => invoke('take_project_open_requests'),
    recentProjects: () => invoke('recent_projects'),
    recentForget: path => invoke('recent_forget', { path: path ?? null }),
    recoveryWrite: () => invoke('recovery_write'),
    recoveryList: () => invoke('recovery_list'),
    recoveryRestore: id => invoke('recovery_restore', { id }),
    recoveryDiscard: id => invoke('recovery_discard', { id }),
    exportCancel: () => invoke('export_cancel'),
    pluginThumbnail: (path, cid) => invoke('plugin_thumbnail', { path, cid }),
    pluginSearchFolders: (path, remove) => invoke('plugin_search_folders', { path: path ?? null, remove: remove ?? false }),
    pluginScan: (rescan, retry) => invoke('plugin_scan', { rescan, retry }),
    storeCatalog: refresh => invoke('store_catalog', { refresh }),
    storeInstall: id => invoke('store_install', { id }),
    storeCancel: () => invoke('store_cancel'),
    storeUninstall: id => invoke('store_uninstall', { id }),
    storeOpen: (id, which) => invoke('store_open', { id, which }),
    pluginEditor: (fxId, open, label, pinned, keysToPlugin) => invoke('plugin_editor', { fxId, open, title: label?.title, subtitle: label?.subtitle, pinned, keysToPlugin }),
    pluginTypingKeys: (on, scale, straight) => invoke('plugin_typing_keys', { on, scale: scale ?? false, straight: straight ?? false }),
    pluginEditorOpen: fxId => invoke('plugin_editor_open', { fxId }),
    pluginHeaderState: (fxId, state) => invoke('plugin_header_state', { fxId, state }),
    pluginEditorRect: fxId => invoke('plugin_editor_rect', { fxId }),
    pluginEditorShow: (fxId, visible, at) => invoke('plugin_editor_show', { fxId, visible, x: at?.x, y: at?.y }),
    pluginCrashSuspects: () => invoke('plugin_crash_suspects'),
    crashReport: () => invoke('crash_report'),
    openNewIssue: (title, body, fallback) => invoke('open_new_issue', { title, body, fallback }),
    songClipWrite: text => invoke('song_clip_write', { text }),
    songClipRead: () => invoke('song_clip_read'),
    openingCrash: () => invoke('opening_crash'),
    openingCrashDismiss: () => invoke('opening_crash_dismiss'),
    pluginBlock: (format, path) => invoke('plugin_block', { format, path }),
    pluginLoadAnyway: fxId => invoke('plugin_load_anyway', { fxId }),
    pluginIsolation: (who, isolated) => invoke('plugin_isolation', { ...who, isolated: isolated ?? null }),
    pluginReload: fxId => invoke('plugin_reload', { fxId }),
    pluginParams: fxId => invoke('plugin_params', { fxId }),
    pluginState: fxId => invoke('plugin_state', { fxId }),
    pluginSetParam: (fxId, id, value) => invoke('plugin_set_param', { fxId, id, value }),
    cliStatus: () => invoke('cli_status'),
    appInfo: () => invoke('app_info'),
    updateCheck: () => invoke('update_check'),
    updateDownload: () => invoke('update_download'),
    updateInstall: () => invoke('update_install'),
    updateSetAuto: on => invoke('update_set_auto', { on }),
    netIgnoreCertErrors: () => invoke('net_ignore_cert_errors'),
    coverThumb: path => invoke('cover_thumb', { path }),
    metaDefaults: () => invoke('meta_defaults'),
    setMetaDefaults: meta => invoke('set_meta_defaults', { meta }),
    globalMidiMaps: () => invoke('global_midi_maps'),
    setGlobalMidiMaps: maps => invoke('set_global_midi_maps', { maps }),
    setSelectedChannel: id => invoke('set_selected_channel', { id: id ?? null }),
    programVolume: () => invoke('program_volume'),
    metronomeSound: sound => invoke('metronome_sound', { sound }),
    setProgramVolume: (vol, save) => invoke('set_program_volume', { vol, save }),
    netSetIgnoreCertErrors: on => invoke('net_set_ignore_cert_errors', { on }),
    updateMarkSeen: version => invoke('update_mark_seen', { version }),
    on: (ev, cb) => listen(ev, cb),
  };
}
