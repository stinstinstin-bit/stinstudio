// Typed wrappers over the Tauri commands/events in docs/architecture.md.
// When `window.__TAURI_INTERNALS__` is absent (plain browser) the in-browser mock is used.
import { autoMobile } from '../state/mobile';
import type { AskApps, AskService } from '../lib/askLink';
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createCommandBackend, toF32 } from './commandBackend';
import type { BeatRange } from '../lib/patLoop';
import type { VertexView, CrestAssisted, LensView, LensVisualView, MidiMap, ProjectMeta, MidiTransportConfig, MidiTransportEvent,
  ClipSample, AutoSample, AutoSampleSpec, ChopExport, ChopImport, ChopKitReady, ChopMemory, SoundFontPreset, PreviewWave,
  AudioConfig, AudioDevices, AudioHost, AudioStatus, LatencyReport, Catalog, CliStatus, ExportAudioOptions, ExportProgress, ExportResult, ExportStemsOptions, ExportStemsResult, ExportVideoOptions, ExportVideoResult, F0ModelStatus, FxChainLoadResult, FxChainPreset, Id, ImportResult, MidiExportResult, MidiImportArgs, MidiImportResult, MidiInfo, MusicXmlExportResult, MusicXmlImportArgs, MusicXmlImportResult, MusicXmlInfo, Relinked, RelinkSearch, StaffViewArgs, StaffViewResult,
  InputInfo, LineRating, VoiceFit, KeysStatus, LibraryFiles, LibraryList, LibraryProgress, SampleAnalysisBatch, SampleAnalyzed, DigArgs, ProjectKey, Melody, MelodyChannel, ControllerFrame, ControllerInfo, ControllerInput, ControllerModel, MidiDevice, MidiNoteEvent, MidiOutputs, MidiStatus, VelocityCurve, ModelProgress, AppInfo, UpdateInfo, UpdateProgress, MusicAnalysis, MetronomeSound, AutoVocalPlan, AutoVocalResult, AutoVocalStyle, MasterListenResult, Op, OpenResult, PitchAnalysis, ProjectTemplate, RecentDraft, RecentProject, PitchTarget, RecoveredProject, RefTune, SaveResult, StateDto, TransportDto, PluginFolders, PluginScan, PluginScanTarget, PluginParam, PluginCrashSuspect, PluginWho, StoreCatalog, StoreLink,
  AudioToMidiArgs, AudioToMidiResult, ExtractGrooveArgs, Groove, RenderVoiceResult, VoiceBanksResult, ExtractStemsResult, StemId, StemModelStatus, StemsProgress,
  CleanupAnalysis, CleanupApplyResult, CleanupModelStatus, CleanupProgress, CleanupSettings,
  ChordAnalysis, ChordDetail, ChordModelStatus, InsertChords, StructureModelStatus, StructureProgress, ChordsToPatternArgs, ChordsToPatternResult, ChordAuditionArgs, ChordAuditionResult, SoundAuditionArgs, SoundAuditionResult,
  HarmonyPlan, HarmonizePlanArgs, HarmonizePreviewArgs, HarmonizeSongArgs, HarmonizeSongPreviewArgs,

} from './types';

/** A key pressed (`down`) or released in a focused plugin window that StinStudio answers (`KeyboardEvent.code` / `.key`). */
export interface PluginKey { id: Id; code: string; key: string; down: boolean; shift: boolean; ctrl: boolean; alt: boolean }

/** `panel`: the drop is on that detached panel's window, `x, y` in its client area (else the main window's). */
export interface OsDropEvent { type: 'over' | 'drop' | 'leave'; paths: string[]; x: number; y: number; panel?: 'rack' | 'roll' | 'mix' }

/** A rectangle in the main window's client area, logical pixels (CSS pixels at 100 % zoom). */
export interface LogicalRect { x: number; y: number; w: number; h: number }

/**
 * What the strip in a plugin window's header reported (FL's wrapper: an instrument channel's LED, pan, volume and
 * mixer box; an effect's mix). Knobs (`vol` / `pan` / `mix`): `start` / `move` / `end` of a drag with the new
 * position 0..1 in `value`, `wheel` (one step, the new position) or `reset`. `mute` / `solo`: the LED.
 * `insertStep`: the mixer box dragged (`value`: inserts from where it was pressed, up = higher) or wheeled (±1).
 * `insertMenu`: the box clicked (`box` / `window`: the box and the plugin window in the main window's logical
 * coordinates, `view` that area's logical size). `insertShow`: the box double-clicked.
 */
export type PluginChan =
  | { id: Id; what: 'vol' | 'pan' | 'mix'; phase: 'start' | 'move' | 'end' | 'wheel' | 'reset'; value: number }
  | { id: Id; what: 'mute' | 'solo' }
  | { id: Id; what: 'insertStep'; phase: 'start' | 'move' | 'end' | 'wheel'; value: number }
  | { id: Id; what: 'insertMenu'; box: LogicalRect | null; window: LogicalRect | null; view: { w: number; h: number } | null }
  | { id: Id; what: 'insertShow' };

/** The strip a plugin window's header shows (`pluginHeaderState`): labels and value texts in the UI's language. */
export interface PluginStrip {
  /** The channel's LED (lit = audible); effects have none. */
  led?: boolean;
  /** Pan, volume (instrument channels) or mix (effects): `pos` 0..1, the arc from `zero`. */
  knobs: { ctl: 'pan' | 'vol' | 'mix'; label: string; pos: number; zero: number; text: string }[];
  /** The mixer box: the insert's number, M for the master, — for "follows the clip's track" (`auto`). */
  insert?: { label: string; auto: boolean };
}

export interface EventMap {
  state: StateDto;
  'project-open-requested': null;
  'native-menu-action': 'settings' | 'new' | 'open' | 'save' | 'save-as' | 'save-version' | 'quit';
  /** The gear in a plugin window's header (StinStudio's header above a plugin's own interface): show StinStudio's window for that effect or plugin channel. */
  'plugin-settings': { id: Id };
  /** The pin in a plugin window's header: the user pinned (`pinned`) or unpinned the window on top of the app. */
  'plugin-pin': { id: Id; pinned: boolean };
  /** The keyboard button in a plugin window's header: every key now goes to the plugin (`toPlugin`), or StinStudio answers its keys first again. */
  'plugin-keys': { id: Id; toPlugin: boolean };
  /** A key StinStudio took from a focused plugin window (typing keyboard, Space, global shortcuts): handle it as if pressed in the main window. */
  'plugin-key': PluginKey;
  /** The strip in a plugin window's header: commit it as project ops (one undo step per gesture). */
  'plugin-chan': PluginChan;
  'library-progress': LibraryProgress;
  /** A voicebank or the g2p pack downloading (`voice_bank_install` / `voice_g2p_install`); `error` set means the install failed. */
  'voice-progress': { name: string; done: number; total: number; error?: string };
  /** A Chop factory instrument rendering into the kits cache (`chopKitPrepare` / `chopKitLoad`): keys done of `total`. */
  'chop-kit': { kit: string; done: number; total: number };
  /** The background sample analysis finished some files (`libraryAnalyze`). */
  'library-analysis': SampleAnalysisBatch;
  /** StinStudio Instruments: the piano started loading, is ready, or is not on this computer. */
  'keys-status': KeysStatus;
  'model-progress': ModelProgress;
  /** A Plugin Store download moved on, or failed (`error`). */
  'store-progress': ModelProgress;
  /** `extractStems` moved on (stage, fraction of the separation done). */
  'stems-progress': StemsProgress;
  /** `cleanupPreview` / `cleanupApply` moved on. */
  'cleanup-progress': CleanupProgress;
  'structure-progress': StructureProgress;
  /** A stem export (`exportStems`) started the next file. */
  'export-progress': ExportProgress;
  /** *Consolidate this track* rendering: `frac` 0..1 (at most once per whole percent). */
  'consolidate-progress': { frac: number };
  /** The update installer is downloading (`updateDownload`). `total` is 0 when the size is unknown. */
  'update-progress': UpdateProgress;
  'audio-status': AudioStatus;
  /** Recording devices that were plugged in while the app runs, by name. */
  'audio-inputs': string[];
  /** Keyboard connected, unplugged or failed, or the choice changed. */
  'midi-status': MidiStatus;
  /** A key went down or up on the MIDI keyboard. */
  'midi-note': MidiNoteEvent;
  /** A pad the live screen took (it does not play a note). */
  'live-pad': { channel: number; key: number; on: boolean };
  /** A controller change arrived (MIDI learn binds the next one). */
  'midi-transport': MidiTransportEvent;
  'midi-cc': { cc: number; value: number };
  /** A knob, fader or button of the MIDI keyboard that no link, setup or transport button took (`channel` 0..15). */
  'midi-move': { cc: number; value: number; channel: number };
  /** A known controller was plugged in or out, or its setup changed. */
  'controllers': ControllerInfo[];
  /** A press or a turn on a controller whose setup is on. */
  'controller-input': { id: string; input: ControllerInput };
}

export interface VariationChoices {
  models: {id: string; name: string; bytes: number; installed: boolean}[];
  devices: string[];
  ready: boolean;
}
/** The Styles verbs (engine `styles::api::COMMANDS`, routed by app/src/styles_actions.rs). */
export type StyleCmd = 'styles' | 'style_get' | 'style_roles' | 'style_save' | 'style_save_json' | 'style_rename' | 'style_delete'
  | 'style_export' | 'style_import' | 'style_mapping' | 'style_restyle' | 'style_apply_part' | 'style_new_song' | 'style_macro'
  | 'style_blend' | 'style_from_reference';
/** The Compass verbs (app/src/compass_actions.rs `COMMANDS`). */
export type CompassCmd = 'compass_templates' | 'compass_analyze' | 'compass_blueprint' | 'compass_dj' | 'compass_transitions' | 'compass_place'
  | 'compass_reference' | 'compass_monitor_prepare' | 'compass_monitor_select' | 'compass_monitor_status' | 'compass_monitor_clear' | 'compass_reference_layout' | 'compass_recreate' | 'compass_coach' | 'compass_lessons' | 'compass_ask';

export interface Backend {
  readonly isMock: boolean;
  getState(): Promise<StateDto>;
  applyOps(ops: Op[], opts?: { label?: string; transient?: boolean; ifRevision?: number }): Promise<{ revision: number }>;
  beginGesture(label?: string): Promise<void>;
  endGesture(label?: string): Promise<void>;
  undo(): Promise<StateDto>;
  redo(): Promise<StateDto>;
  transportPlay(fromBeat: number): Promise<void>;
  transportStop(): Promise<void>;
  /** Session view: launch the slot holding clip `clipId` at the next quantize point (stopped: the
   * song starts and the clip with it). Not an edit and not an undo step, like Play. The launch
   * quantization is the `setLaunchQuantize` op (`applyOps`). */
  sessionLaunch(clipId: Id): Promise<void>;
  /** Launch every slot of a scene; tracks with no slot in it stop their Session clip. */
  sessionLaunchScene(sceneId: Id): Promise<void>;
  /** Stop the Session clip of playlist track `track` (index) at the next quantize point. */
  sessionStop(track: number): Promise<void>;
  sessionStopAll(): Promise<void>;
  /** The live screen's pads as [channel, key], `learn`: the next one pressed too; null = closed. */
  livePads(pads: [number, number][] | null, learn: boolean): Promise<void>;
  /** Keeps the computer awake during a show; says whether it does. */
  liveAwake(on: boolean): Promise<boolean>;
  /** Every track follows the Playlist again at the next quantize point; every Session clip stops there. */
  sessionBackToArrangement(): Promise<void>;
  /** A second Stop (panic): cut every tail still ringing — voices, effect tails, the preview. Not an edit. */
  transportSilence(): Promise<void>;
  /** Records beats `a`..`b` of a track again: plays in from `lead` beats before, keeps only the spot (a new take) and stops by itself. Record must be on. */
  redoSpot(track: number, a: number, b: number, lead: number): Promise<void>;
  /** "Engineer": mixes everything recorded on the clip's track in one undo step; the recordings and the vocal sound stay. */
  engineer(args: { clipId: Id; beatClipId?: Id; label?: string }): Promise<AutoVocalResult>;
  /** Listens to the microphone for `secs` without the song and fits the vocal sounds to the voice; keeps no sound. */
  fitVoice(secs: number, comp: Record<string, number>): Promise<VoiceFit>;
  speechStatus(): Promise<number>;
  speechAuthorize(): Promise<number>;
  speechBegin(): Promise<number>;
  speechListen(id: number): Promise<string>;
  speechEnd(id: number, cancel: boolean): Promise<void>;
  /** Which inputs the chosen recording device has (it is not opened for this). */
  inputInfo(): Promise<InputInfo>;
  /** The peak of every input channel since the last call, linear. */
  inputLevels(): Promise<number[]>;
  /** Plays a few notes on the hardware synth of channel `chan` and times their sound on `track`'s input, ms. */
  measureSynth(track: Id, chan: Id): Promise<number>;
  /** Which take has each line of a comp best; empty when there is nothing to compare. */
  rateTakes(compId: Id): Promise<LineRating[]>;
  /** Turns the microphone up or down by `db` with the system's input volume; the change made, null when it has none. */
  micGain(db: number): Promise<number | null>;
  transportSet(patch: Partial<Pick<TransportDto, 'metro' | 'countIn' | 'rec' | 'monitor' | 'recAudio' | 'recNotes' | 'recQuantize' | 'recAutomation' | 'recAutoLatch' | 'recSource' | 'balance'>>): Promise<TransportDto>;
  /** Whether automation `id` drives its target while playing; `on: false` re-enables it (a tweak had overridden it). */
  automationOverride(id: Id, on: boolean): Promise<TransportDto>;
  subscribeTelemetry(onFrame: (buf: ArrayBuffer) => void): Promise<void>;
  watchFx(ids: Id[]): Promise<void>;
  fxCatalog(): Promise<Catalog>;
  /** `step: false`: the files are loaded for an edit that follows (a sampler channel made from them), which is the undo step. */
  /** `fit`: a placed loop of known tempo is stretched (pitch kept) to the song's and follows its tempo. */
  importAudio(args: { paths: string[]; track?: number; beat?: number; step?: boolean; fit?: boolean }): Promise<ImportResult>;
  /** Native "open files" dialog for audio; null when cancelled. */
  pickAudioFiles(): Promise<string[] | null>;
  /** Explicit timeline paste, not background clipboard access. */
  clipboardAudioFiles?(): Promise<string[] | null>;
  sourcePeaks(id: Id, norm?: boolean, rev?: boolean): Promise<Float32Array>;
  /** Waveform detail finer than `sourcePeaks` (100/s), for a zoomed-in or short sound drawn as
   *  sharp as the screen: tile `tile` of [min,max] pairs at `level`, where a column is 1/2^level
   *  of an overview column (level 0 is the overview). At most 1024 pairs; fewer at the end of
   *  the sound, none past it. */
  sourceWaveTile(id: Id, norm: boolean, rev: boolean, level: number, tile: number): Promise<Float32Array>;
  /** Candidate slice points of a source (the sampler's slice mode): [position 0..1, strength 0..1] pairs. */
  sourceOnsets(id: Id): Promise<Float32Array>;
  /** Like sourcePeaks, but of what the clip actually plays (norm/rev/pitch edits applied); whole source length. */
  clipPeaks(clipId: Id): Promise<Float32Array>;
  /** Pitch curve, levels and note segmentation of an audio clip's source (seconds of the source). */
  pitchAnalyze(clipId: Id): Promise<PitchAnalysis>;
  /** Tune to Reference target of an audio clip: with `reference` a preview for those parameters,
   *  without it the clip's own `tune.reference`. The alignment is cached, so changing parameters is cheap. */
  pitchTarget(clipId: Id, reference?: RefTune): Promise<PitchTarget>;
  /** Which pitch detector analyses (RMVPE when its model is installed, else YIN). */
  f0ModelStatus(): Promise<F0ModelStatus>;
  /** Downloads the RMVPE model (progress: `model-progress`), verifies it, starts using it. */
  f0ModelInstall(): Promise<F0ModelStatus>;
  /** The optional GAME note model: installed or not, and what finds the notes now ("game" | "tracker"). */
  noteModelStatus(): Promise<F0ModelStatus>;
  /** Downloads the GAME note model (progress: `model-progress` with id `game`), SHA-256 checked, unpacks and uses it. */
  noteModelInstall(): Promise<F0ModelStatus>;
  /** Tempo (BPM) and musical key of an audio clip, or key/tempo of the project's active audio clips (excluding `excludeFx`'s insert). */
  musicAnalyze(args?: { clipId?: Id; excludeFx?: Id }): Promise<MusicAnalysis>;
  /** The key the song's pitched notes and audio sound in now, and whether to suggest it over the key in use. Changes nothing. */
  projectKey(): Promise<ProjectKey>;
  /** The chord recognition model (ChordMini): size, licence, whether it is installed. */
  chordsModelStatus(): Promise<ChordModelStatus>;
  /** Downloads the chord model (progress: `model-progress` with id `chordmini`), SHA-256 checked. */
  chordsModelInstall(): Promise<ChordModelStatus>;
  /** The chords of an audio clip on the project's beats. Rejects with `ERR_NO_CHORD_MODEL` when the model is missing.
   *  The first call per source takes a second or two; later ones (other detail, moved clip, new tempo) are instant. */
  chordsAnalyze(clipId: Id, detail?: ChordDetail, structure?: boolean): Promise<ChordAnalysis>;
  /** The Chords effect's timeline: the chords of everything its insert plays (pattern notes exactly; audio clips
   *  through the chord model when installed, else `needsModel`). Its own Chords setting is the detail. The first
   *  call per audio source takes a second or two. */
  /** The chords the Chords effect `fxId`'s insert plays, at `detail` (default: the effect's own setting). */
  chordsInsert(fxId: Id, detail?: ChordDetail): Promise<InsertChords>;
  structureModelStatus(): Promise<StructureModelStatus>;
  structureModelInstall(): Promise<StructureModelStatus>;
  structureCancel(clipId?: Id): Promise<void>;
  /** "Send to piano roll": the clip's chords between project beats `from..to` (default the whole clip) as block chords
   *  (root in the bass, smooth voice leading) in a new pattern on `channel` (default a new StinStudio Keys piano), placed on
   *  the Playlist from the bar of the first chord on a free track below the audio. One undo step. */
  /** Hear a chord loop or part (see `ChordAuditionArgs`); `previewStop` stops it. Not an edit. */
  chordsAudition(args: ChordAuditionArgs): Promise<ChordAuditionResult>;
  /** Nebula: hear a factory instrument on the selected channel's notes (see `SoundAuditionArgs`). Not an edit. */
  soundAudition(args: SoundAuditionArgs): Promise<SoundAuditionResult>;
  chordsToPattern(args: ChordsToPatternArgs): Promise<ChordsToPatternResult>;
  /** "Harmonize" (issue #570): chord progression alternatives under the melody notes of `channel` in `pattern`
   *  (a `select` narrows them; key from the project, inferred or picked). Read-only; the alternatives' `notes`
   *  are what Apply writes. */
  harmonizePlan(args: HarmonizePlanArgs): Promise<HarmonyPlan>;
  /** Hear an alternative: loops the pattern with its chords on a temporary piano. Not an edit; `previewStop` stops it. */
  harmonizePreview(args: HarmonizePreviewArgs): Promise<{ beats: number }>;
  /** Auto chords: chord progression alternatives under what the Playlist plays from `from` to `to`. Read-only. */
  harmonizeSong(args: HarmonizeSongArgs): Promise<HarmonyPlan>;
  /** Hear an Auto chords alternative with the Playlist range, looped. Not an edit; `previewStop` stops it. */
  harmonizeSongPreview(args: HarmonizeSongPreviewArgs): Promise<{ beats: number }>;
  /** The groove of an audio clip or a pattern (`putGroove` adds it to the pool). Read-only. */
  extractGroove(args: ExtractGrooveArgs): Promise<Groove>;
  /** Convert to MIDI (melody): the clip's notes as a new pattern under it in one undo step; `preview` changes nothing. */
  audioToMidi(args: AudioToMidiArgs): Promise<AudioToMidiResult>;
  /** "Auto wokal": measures a vocal clip (key from `beatClipId`, else from the other tracks) and returns the calibrated
   *  insert chain. Read-only; takes a few seconds per minute of audio. `bakeRider`: the rider is left out of
   *  `chain` and returned as `riderBake` — pass its params to `bakeRider` (no live look-ahead delay on the insert). */
  autoVocalPlan(args: { clipId: Id; beatClipId?: Id; style?: AutoVocalStyle; bakeRider?: boolean }): Promise<AutoVocalPlan>;
  /** Renders the Vocal Leveler (`params`: catalog ids, e.g. `plan.riderBake.params`) into an audio clip's audio
   *  (region, clip gain, norm/rev/pitch edits; fades stay) as a new source; the clip (same id) plays it with gain
   *  0 dB. One undo step; the original source stays in the project. Slow: seconds per minute of audio. */
  bakeRider(args: { clipId: Id; params: Record<string, number> }): Promise<{ sourceId: Id; clipId: Id }>;
  /** The voicebanks installed for the voice bake, and whether the phonemizer's g2p pack is ready. */
  voiceBanks(): Promise<VoiceBanksResult>;
  /** Bakes a pattern clip's lyrics into a sung vocal (DiffSinger): renders offline through the installed
   *  bank and swaps the clip `pattern → audio` with the notes kept on their grid positions; the pattern
   *  (notes + lyrics) stays. Muted notes sing as rests, a chord its top note (warned), slide notes are
   *  skipped. Slow: seconds of CPU. */
  renderVoice(args: { clipId: Id; bank?: string; language?: string; ifRevision?: Id }): Promise<RenderVoiceResult>;
  /** Downloads and installs a curated voicebank (the g2p pack comes along when missing). Progress streams as
   *  `voice-progress {name, done, total}` events; a failure arrives the same way. */
  voiceBankInstall(name: string): Promise<{ name: string; dir: string; licenceNote: string; licenceUrl: string; attribution: string; g2p: string | null }>;
  /** Downloads the g2p pack alone (for an already-installed bank). */
  voiceG2pInstall(): Promise<{ dir: string }>;
  /** The whole Auto Vocal journey in one command (`stinstudio auto-vocal`): measures the clip (key from
   *  `beatClipId`), bakes the rider unless `noBake` or the source was baked before, and applies the calibrated
   *  chain to the insert — same-kind effects replaced, an EQ in front stays. The bake and the chain are two undo
   *  steps; `label` names the chain's. Progress arrives as `auto-vocal {clipId, stage}` events
   *  ("plan", "bake", "chain") — `onStage` receives them in the mock too. */
  autoVocal(
    args: { clipId: Id; beatClipId?: Id; style?: AutoVocalStyle; noBake?: boolean; label?: string },
    onStage?: (stage: string) => void,
  ): Promise<AutoVocalResult>;
  /** The Master listens to the whole song as it reaches the effect and sets every control
   *  (`stinstudio master-listen`, app/src/actions.rs `master_listen`): one undo step. `target` overrides
   *  the effect's own Target. Progress 0..1 arrives as `master-listen {fxId, progress}` events —
   *  `onProgress` receives them in the mock too. Rejects with "cancelled" after `masterListenCancel`. */
  masterListen(args: { fxId: Id; target?: number; label?: string }, onProgress?: (p: number) => void): Promise<MasterListenResult>;
  /** Stops a running Master listen; it changes nothing. */
  masterListenCancel(): Promise<void>;
  /** Pulse's Perform Record (engine `pulse_take`): the pads played since the last take as a new pattern; its id, or null when nothing was recorded. */
  pulseTake(chanId: Id): Promise<Id | null>;
  /** Pulse's Extract: a pattern's notes or a recording's hits become the User groove (one undo step); the hits read. */
  pulseExtractGroove(chanId: Id, from: { patternId?: Id; sourceId?: Id }): Promise<number>;
  /** Keystone's Teach overlay (engine `keystone_teach`): the key channel `chanId`'s Keystone plays in and its first `bars` bars' chords with their numerals. */
  keystoneTeach(chanId: Id, bars: number): Promise<{ key: string; bars: { name: string; numeral?: string | null }[] }>;
  /** Chop's Scatter (engine `chop_scatter`, Vocal mode): the slices placed as a new `bars`-bar pattern by the Scatter rows; `seed` re-rolls. Its id, or null when no hit landed. */
  chopScatter(chanId: Id, bars: number, seed: number): Promise<Id | null>;
  /** Carve's Match (engine `carve_match`): bands toward what Learn heard; how many it placed. Rejects with the reason (nothing learned yet). */
  carveMatch(fxId: Id): Promise<number>;
  /** Vertex's Loaded table tuning from a `.scl` or `.tun` file (null clears it); one undo step. Its file name, or null when cleared. */
  /** The waveforms and filter curves of channel `chanId`'s Vertex (`layerB`: its Layer B's), as the engine plays them. */
  vertexView(chanId: Id, layerB: boolean): Promise<VertexView>;
  /** Where in their tables the oscillators of a playing Vertex are now (0..1); null while it is silent. */
  vertexLive(chanId: Id): Promise<number[] | null>;
  vertexTuning(chanId: Id, path: string | null): Promise<string | null>;
  /** Carve's Save reference: keeps the key input's learned curve on the effect. */
  carveSaveReference(fxId: Id): Promise<void>;
  /** Carve's Sketch: bands fitted to a drawn curve of [Hz, dB] points; how many it placed. */
  carveSketch(fxId: Id, points: [number, number][]): Promise<number>;
  /** What a running Lens reads now (spectrum traces, K-meter), or null when it isn't running. */
  lensView(fxId: Id): Promise<LensView | null>;
  lensVisual(fxId: Id, epoch?: number, after?: number): Promise<LensVisualView | null>;
  /** Crest's own Master assistant (engine `crest_assist`): progress 0..1 through `onProgress`; `masterListenCancel` stops it. */
  crestAssist(fxId: Id, onProgress?: (p: number) => void): Promise<CrestAssisted>;
  /** FL's "Sidechain to ▸" and the Compressor window's source menu, as one command (`stinstudio sidechain`):
   *  with `fxId`, that Compressor listens to `from` (`off`: back to its own input); with `from`/`to`, the
   *  target's first free Compressor is keyed or a ducking one is added (`added`); `off` without `fxId`: every
   *  Compressor on `to` keyed from `from` goes back to its own input. The engine validates every key. */
  sidechain(args: { fxId?: Id; from?: Id; to?: Id; off?: boolean; ifRevision?: number; label?: string }): Promise<{ fxId: Id | null; added: boolean; revision: number }>;
  trimClip(clipId: Id): Promise<{ sourceId: Id }>;
  /** FL's "Make unique" for audio clips (all of one source, on one track): they get their own copy of the source
   *  (same file and audio, own name "Name #2" and colour) on a new track right below theirs, routed to a free mixer
   *  insert (no track or channel routed to it, no effects; a new one when none is free), named after the copy.
   *  One undo step; other clips of the source are untouched. Rejects other clip kinds and mixed sources/tracks. */
  makeUnique(clipIds: Id[]): Promise<{ sourceId: Id; track: number; insertId: Id }>;
  /** What a sampler channel playing exactly what audio clip `clipId` plays needs: its part of the file (region), reversed or
   *  normalized like it, a turntable stretch as the sampler's pitch, its fades. A clip with a pitch-keeping stretch, warp
   *  markers, a transposition, pitch edits or fades longer than the sampler's has its part (fades included) rendered into a
   *  new source first (`rendered`); that source is no undo step of its own: the channel added next takes it with it.
   *  Named "<sample> (clip)", rooted at the clip's root key. The caller adds the channel. */
  clipSample(clipId: Id): Promise<ClipSample>;
  /** Auto-samples instrument channel `chanId` (Chop's auto-sampling): every planned note rendered offline, trimmed, looped
   *  and levelled into new sources (no undo step of their own: the channel added next takes them with it), and the Chop
   *  state (Multi mode, its zone map) for the sampler channel that plays them. The caller adds the channel. */
  autoSample(chanId: Id, spec: AutoSampleSpec): Promise<AutoSample>;
  /** What Chop channel `chanId`'s zone map holds in RAM and streams from disk (Stream mode, Purge), and its underruns;
   *  null while it plays no map. */
  chopMemory(chanId: Id): Promise<ChopMemory | null>;
  /** Purge again: the zone map drops the recordings played notes loaded since the last purge (Purge on). */
  chopPurge(chanId: Id): Promise<void>;
  /** Loads an instrument file (`.sfz`, `.sf2`/`.sf3` — `preset` by `SoundFontPreset.index`, the first when omitted —,
   *  `.dspreset`) or a folder of recordings (mapped by their file names) into a Chop Multi: its recordings become new sources
   *  (no undo step of their own: the channel added or changed next takes them with it). Rejects a malformed file with a
   *  message, changing nothing. The caller adds the channel, or puts the map on a Chop in Multi mode. */
  chopImport(path: string, preset?: number): Promise<ChopImport>;
  /** A SoundFont file's presets, by bank and program. */
  chopImportPresets(path: string): Promise<SoundFontPreset[]>;
  /** One of Chop's factory instruments (`kit`: "felt-keys", "choir-ahh") rendered into the kits cache when it is not there
   *  yet (a few seconds, the first time only); the project does not change. Progress: `chop-kit` events, to `onProgress`. */
  chopKitPrepare(kit: string, onProgress?: (done: number, total: number) => void): Promise<ChopKitReady>;
  /** A factory instrument loaded as a Chop Multi, as `chopImport` loads a file (rendered first when not in the cache): its
   *  recordings become the project's media (no undo step of their own: the channel edit that follows takes them). */
  chopKitLoad(kit: string, onProgress?: (done: number, total: number) => void): Promise<ChopImport>;
  /** Saves channel `chanId`'s Chop Multi (part `part`'s map, 0 = part 1 when omitted) as `path` (an `.sfz`) with its
   *  recordings in a `<name> Samples` folder beside it. */
  chopExportSfz(chanId: Id, path: string, part?: number): Promise<ChopExport>;
  /** FL's *Export in place*: the clips rendered (through their inserts and effects, not the master's, tails kept) over the span
   *  they cover into one audio clip on a new track right below them, routed to the master; the originals are muted.
   *  With `range` (the playlist's time selection, beats `[from, to]`) only that span is rendered: the given clips that overlap
   *  it, or with none given every clip that plays there; a clip crossing an edge is split and only its inside part muted.
   *  One undo step. Rejects a selection that renders silent; `exportCancel` stops it (`cancelled`). */
  exportInPlace(clipIds: Id[], range?: [number, number]): Promise<{ sourceId: Id; clipId: Id; track: number } | { cancelled: true }>;
  /** *Bounce to audio* of the Session slot holding clip `clipId`: its loop region rendered once (through the inserts and
   *  effects, not the master's) into the first empty slot below it in its column, or a new scene when there is none; the
   *  slot itself stays. One undo step. Rejects a slot that renders silent; `exportCancel` stops it (`cancelled`). */
  bounceSlot(clipId: Id): Promise<{ sourceId: Id; clipId: Id; track: number; sceneId: Id } | { cancelled: true }>;
  /** FL's *Consolidate this track* with Ableton's Freeze: every clip that plays on `track` rendered like
   *  `exportInPlace` into one audio clip on a new track right below (from the track's first clip, or from bar 1 with
   *  `fromSongStart`); the clips are muted and the channels no unmuted clip plays any more are frozen (`frozen`): a
   *  plugin instrument is unloaded, so the track stops costing CPU. The new track's `consolidated` remembers what it
   *  replaced. One undo step; rejects a track where nothing plays; `exportCancel` stops it (`cancelled`). */
  consolidateTrack(track: number, fromSongStart: boolean): Promise<{ sourceId: Id; clipId: Id; track: number; frozen: Id[] } | { cancelled: true }>;
  /** *Unfreeze*: `track` (the consolidated track or the one it was made from) back as it was — its clips unmuted, its
   *  channels unfrozen, the consolidated track and its audio gone (`lib/consolidate.ts` `unfreezeOps`). One undo step. */
  unfreezeTrack(track: number): Promise<{ revision: number }>;
  /** The stem separation model (HTDemucs): size, licence, whether it is installed. */
  stemsModelStatus(): Promise<StemModelStatus>;
  /** Downloads the stem model (progress: `model-progress` with id `htdemucs`), SHA-256 checked. `stemsCancel` stops it. */
  stemsModelInstall(): Promise<StemModelStatus | { cancelled: true }>;
  /** FL's *Extract stems*: the audio clip separated into `stems` (progress: `stems-progress`), one new track per stem
   *  right below the clip with a clip at the same place playing the same part the same way; the clip is muted. One
   *  undo step. Rejects with `ERR_NO_STEM_MODEL` when the model is missing; `stemsCancel` stops it (`cancelled`). */
  extractStems(clipId: Id, stems: StemId[], map?: boolean): Promise<ExtractStemsResult | { cancelled: true }>;
  /** Stops a running `extractStems` or `stemsModelInstall`; nothing is left behind. */
  stemsCancel(): Promise<void>;
  /** DeepFilterNet3 speech denoising model status (downloaded on demand when Speech mode is used). */
  cleanupModelStatus(): Promise<CleanupModelStatus>;
  /** Downloads the DeepFilterNet3 speech denoising model (`model-progress` with id `deepfilternet3`). */
  cleanupModelInstall(): Promise<CleanupModelStatus | { cancelled: true }>;
  /** Whole-take analysis for *Clean up recording* (noise floor, SNR, mains hum, clicks, speech vs. music). */
  cleanupAnalyze(clipId: Id): Promise<CleanupAnalysis>;
  /** A/B preview for *Clean up recording*: plays `'original'` or `'cleaned'` from `fromS` seconds. */
  cleanupPreview(clipId: Id, settings: CleanupSettings, which: 'original' | 'cleaned', fromS?: number): Promise<{ cancelled: boolean }>;
  /** Applies *Clean up recording* to `clipId`, writing a new WAV and pointing the clip at it in one undo step. */
  cleanupApply(clipId: Id, settings: CleanupSettings): Promise<CleanupApplyResult | { cancelled: true }>;
  /** Cancels a running cleanup download, preview render, or apply. */
  cleanupCancel(): Promise<void>;
  /** Points sources at other files (decoded first), one undo step. Rejects when no file decodes. */
  relinkSources(items: { sourceId: Id; path: string }[]): Promise<Relinked[]>;
  /** Finds the missing sources' files in `folder` (and below) by name; relinks the unambiguous ones of the remembered length. */
  relinkSearch(folder: string): Promise<RelinkSearch>;
  /** Native folder dialog (starting in `start`); null when cancelled. */
  pickFolder(start?: string): Promise<string | null>;
  /** Native "open file" dialog for one audio file (starting in `start`); null when cancelled. */
  pickAudioFile(start?: string): Promise<string | null>;
  /** The parts of a standard MIDI file and what each would become. */
  midiInspect(path: string): Promise<MidiInfo>;
  /** Imports parts as a new pattern on the Playlist (or one part into a channel): one undo step. */
  midiImport(args: MidiImportArgs): Promise<MidiImportResult>;
  /** Writes the song (pattern clips as placed), one pattern, or one channel of a pattern (`channel` needs `pattern`) as a .mid file. */
  midiExport(args: { out: string; pattern?: Id; channel?: Id }): Promise<MidiExportResult>;
  /** A MusicXML score's parts, signature and tempo marks. */
  musicxmlInspect(path: string): Promise<MusicXmlInfo>;
  /** Imports parts as a new pattern on the Playlist (or one part into a channel): one undo step. */
  musicxmlImport(args: MusicXmlImportArgs): Promise<MusicXmlImportResult>;
  /** Writes one pattern as a .musicxml score the notation apps open as a piano part. */
  musicxmlExport(args: { out: string; pattern: Id }): Promise<MusicXmlExportResult>;
  /** One channel's played notes as a notation layout for the Piano Roll's Score view — a read, no undo step. */
  staffView(args: StaffViewArgs): Promise<StaffViewResult>;
  /** Mix assistant (app/src/mix_assist.rs): `mix_assistant` {on?} → {on}; `masking` {from?, to?, scan?}
   *  → {collisions, spots (with scan)}; `unmask` {masker, protect, lo, hi, keyDb} → {fxId, insert, revision} (one undo
   *  step); `mask_ignore` {a, b} → {revision}. */
  mixAssist(cmd: 'mix_assistant' | 'masking' | 'unmask' | 'mask_ignore' | 'auto_mix', args: Record<string, unknown>): Promise<Record<string, unknown>>;
  /** Compass (app/src/compass_actions.rs): `compass_templates` → {templates}; `compass_analyze`
   *  {template?, contrast?} → the song analysis (energy per bar, sections, key, notes…); edits
   *  (`compass_blueprint` {template, replace?}, …) are one undo step each and return {revision}. */
  compass(cmd: CompassCmd, args: Record<string, unknown>): Promise<Record<string, unknown>>;
  /** Racks (app/src/rack_actions.rs), one undo step each (`label` names it): `rack_make` {channels, mode, name}
   *  → {id, revision}; `rack_explode` {id} → {channels, revision}. */
  rack(cmd: 'rack_make' | 'rack_explode', args: Record<string, unknown>): Promise<Record<string, unknown>>;
  /** Styles (app/src/styles_actions.rs): `styles` → {startHere, styles}; `style_get` {name | style}
   *  → {style}; `style_roles` → {roles}; `style_save` {name, roles?, layers?, own?} → {name};
   *  `style_mapping` {name} → {map, parts, roles}; edits (`style_restyle` {name, map?, strength?, song?,
   *  addMissing?, preview?}, `style_apply_part`, `style_new_song`, `style_macro` {index, value,
   *  transient?}) are one undo step each and return {revision}; `style_blend` {a, b, amount, sides?,
   *  roll?, locked?, seed?} → {style, slots}; `style_from_reference` {path} → {style}. */
  style(cmd: StyleCmd, args: Record<string, unknown>): Promise<Record<string, unknown>>;
  /** Native "open" dialog for a .stinstyle file; null when cancelled. */
  pickStyleFile(): Promise<string | null>;
  /** A tuning file for Vertex's Loaded table: Scala `.scl` or `.tun`. */
  pickTuningFile(): Promise<string | null>;
  /** Native "save" dialog for a .stinstyle file, suggesting `name`; null when cancelled. */
  pickStyleSave(name: string): Promise<string | null>;
  /** FX chain presets in the user's library, by name, and the folder they are kept in. */
  fxChains(): Promise<{ dir: string; presets: FxChainPreset[] }>;
  /** Saves the effects of `insert` as preset `name`; an existing name fails with `EXISTS:` unless `overwrite`. */
  fxChainSave(insert: Id, name: string, overwrite?: boolean): Promise<{ name: string; effects: number }>;
  /** Puts a preset on `insert` as one undo step; an insert with effects needs `mode`. Never touches volume, pan or routing. */
  fxChainLoad(insert: Id, name: string, mode?: 'replace' | 'append'): Promise<FxChainLoadResult>;
  /** Share a validated native FX preset without project audio, plugin paths or credentials. */
  fxChainShare(name: string): Promise<{ code: string }>;
  /** Validate and save a shared preset locally; never apply or overwrite automatically. */
  fxChainReceive(code: string): Promise<{ name: string; effects: number }>;
  fxChainRename(name: string, to: string): Promise<{ name: string }>;
  /** Deletes the preset's file for good. */
  fxChainDelete(name: string): Promise<unknown>;
  /** Native "open" dialog for a .mid file; null when cancelled. */
  pickMidiFile(): Promise<string | null>;
  /** Native "open" dialog for a sampler instrument (.sfz, .sf2, .sf3, .dspreset); null when cancelled. */
  pickInstrumentFile(): Promise<string | null>;
  /** Native "save" dialog for an .sfz file, suggesting `name`; null when cancelled. */
  pickSfzSave(name: string): Promise<string | null>;
  /** Native "save" dialog for a .mid file, suggesting `name`; null when cancelled. */
  pickMidiSave(name: string): Promise<string | null>;
  /** Native "open" dialog for a .musicxml file; null when cancelled. */
  pickMusicXmlFile(): Promise<string | null>;
  /** Native "save" dialog for a .musicxml file, suggesting `name`; null when cancelled. */
  pickMusicXmlSave(name: string): Promise<string | null>;
  /** Renders a comp clip to a new source; the clip becomes an ordinary audio clip (one undo step). */
  variationChoices(): Promise<VariationChoices>;
  /** Downloads one variation model; `progress` gets bytes done and total. Rejects with "download cancelled" after `cancelVariationDownload`. */
  downloadVariationModel(id: string, progress?: (done: number, total: number) => void): Promise<void>;
  cancelVariationDownload(): Promise<void>;
  /** Renders `from..to` of an audio, comp or pattern clip once for variations; take 0 is the original. */
  sketchVarySource(id: string, clipId: Id, from: number, to: number): Promise<{ peaks: number[]; takes: number }>;
  /** One more AI variation of the session's source range. */
  sketchVary(id: string, direction: string, options: {model: string; device: string}): Promise<{ index: number; peaks: number[] }>;
  /** Plays take `index` (0 = the original) alone and looped; null stops. */
  sketchVaryAudition(id: string, index: number | null): Promise<void>;
  /** Replaces the source range of the clip with variation `index` (one undo step). */
  sketchVaryReplace(id: string, index: number): Promise<{ clipId: Id; revision: number }>;
  flattenComp(clipId: Id): Promise<{ sourceId: Id }>;
  /** Plays one whole take instead of the comp (null = back to the comp). Live only, not undone. */
  compAudition(compId: Id, takeId: Id | null): Promise<void>;
  /** Plays one clip alone. `from` (seconds of the source): from there, the take with its pitch edits at the
   *  source's own speed, to the end of the clip (the pitch editor's Solo); rejects when nothing is left after it. */
  previewClip(clipId: Id, from?: number): Promise<void>;
  /** The sample editor's keyboard on an audio clip: its sample at MIDI `key`, transposed from the clip's root (plus its
   *  pitch knob) at the sample's own speed, over the clip's region. `vel` 0..1. Rejects for a missing clip. */
  previewClipKey(args: { clipId: Id; key: number; vel?: number }): Promise<void>;
  /** Channels whose notes play over an audio clip (pattern clips in the playlist), best fit to the singing first. */
  melodyChannels(clipId: Id): Promise<MelodyChannel[]>;
  /** The notes `channel` plays over the clip as a melody reference (a copy; `span`: seconds of the source). */
  melodyReference(clipId: Id, channel: Id, span?: [number, number] | null): Promise<{ melody: Melody; fit: number }>;
  /** Start a Generate audio session or recheck setup for the same ID. Hiding the dialog leaves it active. */
  sketchOpen(id: string): Promise<{ ready: boolean; root: string; installable: boolean }>;
  sketchInstall(id: string, progress: (done: number, total: number) => void): Promise<void>;
  sketchSlip(id: string, index: number, start: number): Promise<{peaks:number[]; start:number}>;
  /** Discard unplaced takes and cancel pending work for this session. */
  sketchClose(id: string): Promise<void>;
  sketchCancel(id: string): Promise<void>;
  sketchGenerate(id: string, request: { prompt: string; bpm: number; bars: number; key: string | null; seed: number }): Promise<{ index: number; peaks: number[]; start: number; maxStart: number }>;
  sketchAudition(id: string, index: number | null, anchor: number | null): Promise<void>;
  sketchPlace(id: string, index: number, track: number, beat: number): Promise<ImportResult>;
  /** Play a file alone (the Browser's preview); resolves with its length and waveform (the toolbar's status line). */
  previewFile(path: string): Promise<PreviewWave>;
  /** Hear the loaded factory preset on a short phrase while the transport is stopped. */
  previewSynthPreset(ch: Id, name: string): Promise<void>;
  previewStop(token?: number): Promise<void>;
  /** Play a project source alone (Browser ▸ Project ▸ Audio), from its loaded audio; resolves like `previewFile`. */
  /** `span`: only that part, in seconds of the source (a comp take's recorded part). */
  previewSource(id: Id, span?: [number, number]): Promise<PreviewWave>;
  /** Play one note of a channel now (not an edit). `key` MIDI (default: the channel's root), `vel` 0..1, `pattern`: the one being edited (routing). */
  noteAudition(args: { ch: Id; key?: number; vel?: number; pattern?: Id }): Promise<void>;
  /** Computer keyboard as a piano: key down (`on`) / up on a channel. */
  /** The computer keyboard's sustain pedal (Tab), as a MIDI keyboard's: live and in the take. */
  typingSustain(down: boolean): Promise<void>;
  typingNote(args: { ch: Id; key: number; vel?: number; on: boolean; capture?: boolean }): Promise<void>;
  midiCaptureArm(target: Id): Promise<void>;
  midiCaptureClear(): Promise<void>;
  midiCaptureCommit(): Promise<Id>;
  /** Loop one pattern on its own (null stops), from `from` beats into it (default 0) and only
   *  over `range` (beats; none = the whole pattern). Exclusive with the song transport. Starting
   *  the pattern that plays again jumps to `from`. */
  patternPlay(pattern: Id | null, opts?: { from?: number; range?: BeatRange | null }): Promise<void>;
  /** The playing pattern loop's range (null = the whole pattern), without restarting it. */
  patternLoop(range: BeatRange | null): Promise<void>;
  audioHosts(): Promise<AudioHost[]>;
  audioDevices(host: string): Promise<AudioDevices>;
  audioGetConfig(): Promise<AudioStatus>;
  audioSetConfig(cfg: AudioConfig): Promise<AudioStatus>;
  /** Plays 8 clicks on the output (instead of the mix) for ~5 s while recording the input
   *  (microphone at the speaker, or a cable from an output to an input) and finds them by
   *  cross-correlation. Transport must be stopped. Saves nothing: apply `suggestedOffsetMs`
   *  with `audioSetConfig({ ...cfg, recOffsetMs })`. Rejects when no click came back. */
  audioMeasureLatency(): Promise<LatencyReport>;
  /** MIDI input ports the OS lists right now. */
  midiListDevices(): Promise<MidiDevice[]>;
  midiListOutputs(): Promise<MidiOutputs>;
  midiSetClockPorts(names: string[]): Promise<void>;
  /** Choose the MIDI keyboard (null = none) and open it. Saved with the audio settings and reopened at startup. */
  midiSelectDevice(id: string | null): Promise<MidiStatus>;
  midiGetTransport(): Promise<MidiTransportConfig>;
  midiSetTransport(config: MidiTransportConfig): Promise<MidiTransportConfig>;
  midiTransportLearn(token: number | null): Promise<void>;
  midiStatus(): Promise<MidiStatus>;
  /** Which channel (instrument) the keyboard plays (null = the first pitched channel). With a track armed and transport recording, played notes land as a pattern clip on that track. */
  midiSetTarget(channel: Id | null): Promise<MidiStatus>;
  /** Plays every key at `fixed` (1..127), or at the keyboard's velocity (null); saved across sessions. */
  midiSetVelocity(fixed: number | null): Promise<MidiStatus>;
  /** Shape the keyboard's own velocity (touch curve + output range); the engine sanitizes it. Saved with the app settings. */
  midiSetVelocityCurve(curve: VelocityCurve): Promise<MidiStatus>;
  /** Arms a learned CC binding's pickup anchor: the parameter's normalized value. A binding is inert
   * on the audio thread until this arrives. `sinceRevision` is the project revision that value was
   * read at: the engine drops the anchor once a project was opened or created after it (an ordinary
   * edit does not drop it), and refuses it when the project holds no enabled binding on that CC. */
  armMidiCc(cc: number, anchor: number, sinceRevision: number): Promise<void>;
  /** The MIDI learn banner is up (`true`) or gone: the app forwards controller moves as
   * `midi-cc` events only while it is. */
  midiLearnListen(on: boolean): Promise<void>;
  /** The known controllers that are plugged in, each with a ready-made setup to switch on. */
  controllersList(): Promise<ControllerInfo[]>;
  /** Switches the setup of every controller of `model` on or off; saved for the next start. */
  controllersSet(model: ControllerModel, on: boolean): Promise<ControllerInfo[]>;
  /** What controller `id`'s lights show and its pads play from now on. */
  controllersShow(id: string, frame: ControllerFrame): Promise<void>;
  /** The app-level global MIDI links (they survive opening another project; the mappings
   * manager's Global list). The engine normalizes like a project load and refuses targets
   * that cannot be global (only the master insert and the selected channel survive). */
  globalMidiMaps(): Promise<MidiMap[]>;
  setGlobalMidiMaps(maps: MidiMap[]): Promise<MidiMap[]>;
  /** The Channel Rack channel the UI selects: what the global links' selected-channel
   * targets address right now. A change re-resolves those bindings on the audio thread. */
  setSelectedChannel(id: Id | null): Promise<void>;
  libraryList(): Promise<LibraryList>;
  libraryInstall(id: string): Promise<void>;
  /** StinStudio Instruments: whether the piano's recordings are on this computer and loaded. */
  keysStatus(): Promise<KeysStatus>;
  /** Loads a missing or failed Keys instrument (or a kit's instruments) again. */
  keysRetry(id: string): Promise<KeysStatus>;
  libraryFiles(q: { kit?: string; folder?: string }): Promise<LibraryFiles>;
  /** What library files are: the cached answers now, the rest later as `library-analysis` events. */
  libraryAnalyze(paths: string[]): Promise<SampleAnalyzed[]>;
  /** The `n` analysed files among `among` that sound most like `path`, closest first. */
  librarySimilar(path: string, among: string[], n?: number): Promise<{ path: string; dist: number }[]>;
  /** Dig, the sound browser: one request per op (`scan`, `search`, `match`, `map`, `kit`, `audition`, …). */
  dig<T = unknown>(args: DigArgs): Promise<T>;
  libraryAddFolder(): Promise<string[]>;
  libraryRemoveFolder(path: string): Promise<string[]>;
  /** A new project: empty (eight tracks, the starter kit in the Channel Rack), or with `demo` the built-in demo project. */
  projectNew(demo?: boolean | 'obsidian'): Promise<StateDto>;
  /** The file dialog when `path` is omitted. */
  /** `withoutPlugins`: every plugin of the project stays unloaded (its slot offers Load anyway) — a project that closed StinStudio while opening. */
  projectOpen(path?: string, ifRevision?: number, draftId?: string, withoutPlugins?: boolean): Promise<OpenResult>;
  /** File → Open recent: projects opened or saved lately, newest first (at most 10). */
  draftList(): Promise<RecentDraft[]>;
  draftKeep(): Promise<void>;
  templateList(): Promise<ProjectTemplate[]>;
  templateSave(name: string): Promise<void>;
  templateOpen(name: string, ifRevision?: number): Promise<StateDto>;
  recentProjects(): Promise<RecentProject[]>;
  /** Takes `path` off the recent list; without a path, clears it. */
  recentForget(path?: string): Promise<void>;
  /** Project paths received at launch or forwarded by another instance. */
  takeProjectOpenRequests(): Promise<string[]>;
  /** The save dialog when the project has no path yet or `saveAs`. */
  /** `version`: save beside the current file as the next `Name_N` and continue there (FL's save new version); a project never saved asks for a name. */
  projectSave(saveAs?: boolean, version?: boolean): Promise<SaveResult>;
  projectExportZip(ifRevision: number): Promise<SaveResult>;
  /** Autosave tick: keeps the crash-recovery snapshot of the unsaved changes current, saved project
   *  or not, without touching the project's file (removes it once nothing is unsaved). True when written. */
  recoveryWrite(): Promise<boolean>;
  /** Unsaved projects left behind by a StinStudio that crashed or was killed, newest first. */
  recoveryList(): Promise<RecoveredProject[]>;
  /** Opens a recovered project with its changes unsaved: as its own file again (Save writes there), or untitled. */
  recoveryRestore(id: string): Promise<{ state: StateDto; warnings: string[] }>;
  /** Deletes a recovered project the user does not want. */
  recoveryDiscard(id: string): Promise<void>;
  /** Offline bounce of the master mix to stereo WAV or MP3. */
  exportAudio(opts: ExportAudioOptions): Promise<ExportResult>;
  /**
   * Stem export, like FL Studio's "Split mixer tracks": asks for a folder, then writes one
   * WAV per mixer insert that has sound (named after the insert, after its effects and fader, before the
   * master), plus `Master.wav` (the mix with master effects) when `includeMaster`. Muted inserts and
   * inserts with nothing routed into them get no file; solo is ignored. All files have the same length.
   * Progress: `export-progress`. No file is left behind when aborted.
   */
  exportStems(opts: ExportStemsOptions): Promise<ExportStemsResult>;
  /**
   * Visualizer video export: bounces the mix, draws spectrum bands, an oscilloscope and optional
   * cover art per video frame from it, and encodes WebM (default) or MP4 with the mix as the
   * soundtrack. The ffmpeg binary comes from the PATH, or is downloaded once into the app's
   * Tools directory on first use. Progress: `export-progress` (the download reports its own stage).
   */
  exportVideo(opts: ExportVideoOptions): Promise<ExportVideoResult>;
  /** Pick an image (PNG/JPEG) for the video export's cover art; `null` when dismissed. */
  pickCoverArt(): Promise<string | null>;
  /** A small JPEG data URL of a cover image for the export dialog; rejects (with the reason)
   *  an image the MP3 export could not embed. */
  coverThumb(path: string): Promise<string>;
  /** Abort an in-flight `exportAudio` / `exportStems` / `exportVideo` before a file is finished. */
  exportCancel(): Promise<void>;
  /** Installed effects of every hosted format (VST3; LV2 on Linux). A cold `rescan` is slow. */
  pluginThumbnail(path: string, cid: string): Promise<string | null>;
  pluginSearchFolders(path?: string, remove?: boolean): Promise<PluginFolders>;
  pluginScan(rescan: boolean, retry?: PluginScanTarget): Promise<PluginScan>;
  /** Plugin Store: free plugins for this computer (a copy up to a day old unless `refresh`; the saved copy when offline). */
  storeCatalog(refresh: boolean): Promise<StoreCatalog>;
  /** Downloads (progress: `store-progress`), checks size and SHA-256, installs into the user VST3 folder, rescans. */
  storeInstall(id: string): Promise<StoreCatalog>;
  /** Stops a `storeInstall` download; it then rejects with "install cancelled" and nothing changes. */
  storeCancel(): Promise<void>;
  /** Removes a plugin the store installed, then rescans. Rejects while the plugin is loaded (Windows). */
  storeUninstall(id: string): Promise<StoreCatalog>;
  /** Opens a store plugin's page (or the catalog's, `list`) in the system browser. */
  storeOpen(id: string, which: StoreLink): Promise<void>;
  /** A plugin's own window (VST3; LV2 with an X11 interface on Linux) under StinStudio's header showing `label`. Rejects with
   *  `NO_EDITOR: …` when the plugin has no window of its own, and with the reason when none can be shown here. */
  pluginEditor(fxId: Id, open: boolean, label?: { title: string; subtitle: string }, pinned?: boolean, keysToPlugin?: boolean): Promise<void>;
  /** Tell plugin windows whether the typing keyboard is on: its piano keys then play from a focused plugin window too (`plugin-key`). */
  /** `scale`: the typing keyboard plays the song scale (its middle letter row plays too). */
  pluginTypingKeys(on: boolean, scale?: boolean, straight?: boolean): Promise<void>;
  /** Whether the plugin's own window is open (it may have been closed with its X). */
  pluginEditorOpen(fxId: Id): Promise<boolean>;
  /** What the strip in the header of the plugin window of `fxId` shows (`null`: none); pushed whenever its channel or effect changes. */
  pluginHeaderState(fxId: Id, state: PluginStrip | null): Promise<void>;
  /** The plugin window of `fxId` in the main window's logical client coordinates, and that area's logical size; null when it is not open. */
  pluginEditorRect(fxId: Id): Promise<{ rect: LogicalRect; view: { w: number; h: number } } | null>;
  /** Hide the plugin window of `fxId` (it stays open) or show it again, first moved to `at` (logical client coordinates). Whether it is open. */
  pluginEditorShow(fxId: Id, visible: boolean, at?: { x: number; y: number }): Promise<boolean>;
  /** The plugins that were loaded when the last session ended without exiting (usually empty): StinStudio did not leave through the front door, and one of these may be why. */
  pluginCrashSuspects(): Promise<PluginCrashSuspect[]>;
  /**
   * The last crash as Markdown for a bug report: how and where it crashed (module, stack), the
   * plugins that were loaded, the project that was opening, the build. Home folder written `~`.
   * `null` after a clean exit.
   */
  crashReport(): Promise<string | null>;
  /** Opens a new GitHub issue on StinStudio's repository with `title` and `body` filled in; `fallback` replaces a body too long for a link. */
  openNewIssue(title: string, body: string, fallback: string): Promise<void>;
  /** Puts copied notes or clips (`lib/songClip`) on the system clipboard, for another running copy of the app. */
  songClipWrite(text: string): Promise<void>;
  /** What a copy of the app, this one or another, put on the system clipboard last; null when something else is on it. */
  songClipRead(): Promise<string | null>;
  /** The project StinStudio closed on while opening it last time (it was not reopened at start), until answered; null when none. */
  openingCrash(): Promise<string | null>;
  /** The offer of `openingCrash` was answered or dismissed. */
  openingCrashDismiss(): Promise<void>;
  /** Keep a plugin's module out of future scans (the follow-up to `pluginCrashSuspects`). */
  pluginBlock(format: string, path: string): Promise<void>;
  /** Load a plugin StinStudio's safety check refused (its `fxErrors` entry contains `UNSAFE_PLUGIN`), from now on; every slot with it is retried. */
  pluginLoadAnyway(fxId: Id): Promise<void>;
  /** "Run in a separate process": whether the plugin runs in a process of its own (a crash or hang there stops only that plugin); with `isolated`, the choice from now on for every use of it on this computer, and every open slot with it reloads at once. Resolves to the choice in effect. Not an edit. */
  pluginIsolation(who: PluginWho, isolated?: boolean): Promise<boolean>;
  /** A new instance of a slot's plugin from its latest state (after its separate process stopped: `fxErrors` contains `PLUGIN_STOPPED`). Not an edit. */
  pluginReload(fxId: Id): Promise<void>;
  pluginParams(fxId: Id): Promise<PluginParam[]>;
  /** A live plugin's current state (base64, what `PluginRef.state` stores): an effect or a plugin channel by id. */
  pluginState(fxId: Id): Promise<string>;
  pluginSetParam(fxId: Id, id: number, value: number): Promise<void>;
  cliStatus(): Promise<CliStatus>;
  /** The running version, the version whose release notes were last shown, and whether updates are checked automatically. */
  appInfo(): Promise<AppInfo>;
  /** Asks GitHub Releases for a newer version (null = this is the newest). Rejects when offline or the release is malformed. */
  updateCheck(): Promise<UpdateInfo | null>;
  /** Downloads the update found by `updateCheck` (progress: `update-progress`) and verifies its signature. Nothing restarts. */
  updateDownload(): Promise<void>;
  /** Installs the downloaded update and restarts StinStudio (the call does not return then). Rejects on a failure; the old version keeps running. */
  updateInstall(): Promise<void>;
  updateSetAuto(on: boolean): Promise<void>;
  /** Whether downloads (sample kits, models) skip the HTTPS certificate check: for a company proxy whose root certificate is not installed. Downloads are checksum-verified either way. */
  netIgnoreCertErrors(): Promise<boolean>;
  /** The creator and license every new empty project starts with (Project info ▸ "Use for new
   *  projects"). A per-user setting; never a title. */
  metaDefaults(): Promise<ProjectMeta>;
  /** Keeps `meta`'s creator and license as those defaults (empty fields clear them); replies
   *  with what was stored, sanitized like `setProjectMeta`. */
  setMetaDefaults(meta: ProjectMeta): Promise<ProjectMeta>;
  /** The toolbar's main volume (a fader position, `VOL_UNITY` = 0 dB): how loud the app plays,
   *  independent of the Master fader and of the project. A per-user setting. */
  programVolume(): Promise<number>;
  metronomeSound(sound?: MetronomeSound): Promise<MetronomeSound>;
  /** Sets the main volume at once; `save` writes it to the settings. Returns the clamped value. */
  setProgramVolume(vol: number, save: boolean): Promise<number>;
  netSetIgnoreCertErrors(on: boolean): Promise<void>;
  /** Remembers that the release notes of `version` were shown. */
  updateMarkSeen(version: string): Promise<void>;
  /** Opens the release page of `version` (null = the releases list) in the system browser. */
  openReleasePage(version?: string | null): Promise<void>;
  /** "Ask AI": which AI apps are installed on this computer. */
  askApps(): Promise<AskApps>;
  studioSchema(): Promise<Record<string, unknown>>;
  studioReason(instructions: string, prompt: string): Promise<{answer:string;actions:string[]}>;
  /** "Ask AI": opens `service`'s app (its website with `website`). True when the app was handed `prompt` to
   *  fill in, false when it has to be pasted. Neither sends it. */
  openAsk(service: AskService, prompt: string, website: boolean): Promise<boolean>;
  /** Opens the StinStudio user guide that ships with the app. */
  openDocs(): Promise<void>;
  /** Opens StinStudio's source repository on GitHub in the system browser. */
  openSourceCode(): Promise<void>;
  on<K extends keyof EventMap>(ev: K, cb: (payload: EventMap[K]) => void): Promise<() => void>;
  /** OS file drag & drop with real paths (Tauri) or file names (mock). */
  onOsDrop(cb: (e: OsDropEvent) => void): Promise<() => void>;
  /** Window title (file name + dirty mark). */
  setTitle(title: string): void;
  /** Close a detached panel's own window (`state/detach.ts`; the desktop app's `window.close()` leaves the OS window). */
  closeDetached(id: string): Promise<void>;
  /** Zoom the detached panels' windows to the interface scale (`win.setZoom` zooms only the main webview). */
  setDetachedZoom(z: number): Promise<void>;
  /** Native window controls for the custom title bar; null in the browser mock (no window chrome to drive). */
  readonly win: WindowCtl | null;
}

export interface WindowCtl {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  close(): Promise<void>;
  isMaximized(): Promise<boolean>;
  startDragging(): Promise<void>;
  /** Full screen (F11): no taskbar, no window frame. */
  isFullscreen(): Promise<boolean>;
  setFullscreen(on: boolean): Promise<void>;
  /** Called on every window resize (maximise state may have changed). */
  onResized(cb: () => void): Promise<() => void>;
  /** The user asked to close the window (its X, Alt+F4): decide (save prompts) and call
   *  `destroy()` to really close it, or do nothing to keep it open. */
  onCloseRequested(cb: (destroy: () => Promise<void>) => Promise<void>): Promise<() => void>;
  /** The webview's own zoom (the View menu's scale; keeps text crisp). False = not supported
   *  here, the caller falls back to CSS zoom. */
  setZoom(z: number): Promise<boolean>;
  /** Put the system pointer at a client position (CSS px) of the main window: a drag that hid
   *  the pointer gives it back on the control's grip. Absent or failing: the pointer stays. */
  setCursor?(x: number, y: number): Promise<void>;
}

function tauriWindow(): WindowCtl {
  const w = () => import('@tauri-apps/api/window').then(m => m.getCurrentWindow());
  // the webview's zoom, as last set here: a client px is that many logical px of the window
  let zoom = 1;
  return {
    minimize: async () => (await w()).minimize(),
    toggleMaximize: async () => (await w()).toggleMaximize(),
    close: async () => (await w()).close(),
    isMaximized: async () => (await w()).isMaximized(),
    startDragging: async () => (await w()).startDragging(),
    isFullscreen: async () => (await w()).isFullscreen(),
    setFullscreen: async on => (await w()).setFullscreen(on),
    onResized: async cb => (await w()).onResized(() => cb()),
    onCloseRequested: async cb => {
      const win = await w();
      // one guard at a time: a second close event while the save prompt is open is swallowed
      // (the window stays open) instead of prompting again or destroying mid-prompt
      let guarding = false;
      return win.onCloseRequested(async ev => {
        ev.preventDefault();
        if (guarding) return;
        guarding = true;
        try {
          await cb(async () => { await win.destroy(); });
        } finally {
          guarding = false;
        }
      });
    },
    setZoom: async z => {
      try {
        const { getCurrentWebview } = await import('@tauri-apps/api/webview');
        await getCurrentWebview().setZoom(z);
        zoom = z;
        return true;
      } catch {
        return false;
      }
    },
    setCursor: async (x, y) => {
      try {
        const { LogicalPosition } = await import('@tauri-apps/api/dpi');
        await (await w()).setCursorPosition(new LogicalPosition(x * zoom, y * zoom));
      } catch { /* not supported here (Wayland): the pointer stays where the drag began */ }
    },
  };
}

export function tauriBackend(): Backend {
  const extensions = ['wav', 'mp3', 'flac', 'ogg', 'oga', 'aif', 'aiff', ...(/Macintosh|Mac OS X/i.test(navigator.userAgent) ? ['m4a', 'mp4'] : [])];
  return createCommandBackend({
    invoke,
    listen: <T>(event: string, receive: (payload: T) => void) => listen<T>(event, e => receive(e.payload)),
  }, {
    win: tauriWindow(),
    async subscribeTelemetry(onFrame) {
      const ch = new Channel<ArrayBuffer>();
      ch.onmessage = m => onFrame(m instanceof ArrayBuffer ? m : (toF32(m).buffer as ArrayBuffer));
      await invoke('telemetry_subscribe', { channel: ch });
    },
    clipboardAudioFiles: () => invoke<string[] | null>('clipboard_audio_files'),
    async pickAudioFiles() {
      // tauri-plugin-dialog's command, invoked directly so the UI needs no extra npm dependency.
      const r = await invoke<string | string[] | null>('plugin:dialog|open', {
        options: { multiple: true, directory: false, filters: [{ name: 'Audio', extensions }] },
      });
      return r == null ? null : Array.isArray(r) ? r : [r];
    },
    async pickFolder(start) {
      const r = await invoke<string | null>('plugin:dialog|open', { options: { directory: true, multiple: false, defaultPath: start ?? undefined } });
      return r ?? null;
    },
    async pickAudioFile(start) {
      const r = await invoke<string | string[] | null>('plugin:dialog|open', {
        options: { multiple: false, directory: false, defaultPath: start ?? undefined, filters: [{ name: 'Audio', extensions }] },
      });
      return r == null ? null : Array.isArray(r) ? r[0] ?? null : r;
    },
    async pickInstrumentFile() {
      const r = await invoke<string | string[] | null>('plugin:dialog|open', {
        options: { multiple: false, directory: false, filters: [{ name: 'Sampler instrument', extensions: ['sfz', 'sf2', 'sf3', 'dspreset'] }] },
      });
      return r == null ? null : Array.isArray(r) ? r[0] ?? null : r;
    },
    async pickSfzSave(name) {
      return (await invoke<string | null>('plugin:dialog|save', { options: { defaultPath: name, filters: [{ name: 'SFZ', extensions: ['sfz'] }] } })) ?? null;
    },
    async pickMidiFile() {
      const r = await invoke<string | string[] | null>('plugin:dialog|open', { options: { multiple: false, directory: false, filters: [{ name: 'MIDI', extensions: ['mid', 'midi'] }] } });
      return r == null ? null : Array.isArray(r) ? r[0] ?? null : r;
    },
    async pickMidiSave(name) {
      return (await invoke<string | null>('plugin:dialog|save', { options: { defaultPath: name, filters: [{ name: 'MIDI', extensions: ['mid'] }] } })) ?? null;
    },
    async pickMusicXmlFile() {
      const r = await invoke<string | string[] | null>('plugin:dialog|open', { options: { multiple: false, directory: false, filters: [{ name: 'MusicXML', extensions: ['musicxml', 'xml'] }] } });
      return r == null ? null : Array.isArray(r) ? r[0] ?? null : r;
    },
    async pickTuningFile() {
      const r = await invoke<string | string[] | null>('plugin:dialog|open', { options: { multiple: false, directory: false, filters: [{ name: 'Tuning', extensions: ['scl', 'tun'] }] } });
      return r == null ? null : Array.isArray(r) ? r[0] ?? null : r;
    },
    async pickStyleFile() {
      const r = await invoke<string | string[] | null>('plugin:dialog|open', { options: { multiple: false, directory: false, filters: [{ name: 'Style', extensions: ['stinstyle'] }] } });
      return r == null ? null : Array.isArray(r) ? r[0] ?? null : r;
    },
    async pickStyleSave(name) {
      return (await invoke<string | null>('plugin:dialog|save', { options: { defaultPath: name, filters: [{ name: 'Style', extensions: ['stinstyle'] }] } })) ?? null;
    },
    async pickMusicXmlSave(name) {
      return (await invoke<string | null>('plugin:dialog|save', { options: { defaultPath: name, filters: [{ name: 'MusicXML', extensions: ['musicxml'] }] } })) ?? null;
    },
    projectOpen: (path, ifRevision, draftId, withoutPlugins) => invoke('project_open', { path: path ?? null, ifRevision, draftId, withoutPlugins: withoutPlugins ?? false }),
    projectSave: (saveAs, version) => invoke('project_save', { saveAs: !!saveAs, version: !!version }),
    projectExportZip: ifRevision => invoke('project_export_zip', { ifRevision }),
    exportAudio: opts => invoke('export_audio', { ...opts }),
    exportStems: opts => invoke('export_stems', { ...opts }),
    exportVideo: opts => invoke('export_video', { ...opts }),
    pickCoverArt: () => invoke('pick_cover_art'),
    openReleasePage: version => invoke('open_release_page', { version: version ?? null }),
    askApps: () => invoke('ask_apps'),
    studioSchema: () => invoke('studio_schema'),
    studioReason: (instructions, prompt) => invoke('studio_reason', { instructions, prompt }),
    openAsk: (service, prompt, website) => invoke('open_ask', { service, prompt, website }),
    openDocs: () => invoke('open_docs'),
    openSourceCode: () => invoke('open_source_code'),
    async onOsDrop(cb) {
      const { getCurrentWebview } = await import('@tauri-apps/api/webview');
      const emit = (type: string, paths: string[] | undefined, px: number, py: number, dpr: number, panel?: OsDropEvent['panel']) => {
        const x = px / dpr, y = py / dpr, at = panel ? { panel } : {};
        if (type === 'over' || type === 'enter') cb({ type: 'over', paths: paths ?? [], x, y, ...at });
        else if (type === 'drop') cb({ type: 'drop', paths: paths ?? [], x, y, ...at });
        else cb({ type: 'leave', paths: [], x, y, ...at });
      };
      const offMain = await getCurrentWebview().onDragDropEvent(e => {
        const p = e.payload as { type: string; paths?: string[]; position?: { x: number; y: number } };
        emit(p.type, p.paths, p.position?.x ?? 0, p.position?.y ?? 0, window.devicePixelRatio || 1);
      });
      // a detached panel's window (app/src/detach.rs): already in that page's CSS px
      const offDetached = await listen<{ panel: OsDropEvent['panel']; type: string; paths: string[]; x: number; y: number }>('detached-drop', e => {
        const p = e.payload;
        emit(p.type, p.paths, p.x, p.y, 1, p.panel);
      });
      return () => { offMain(); offDetached(); };
    },
    closeDetached: id => invoke('close_detached', { id }),
    setDetachedZoom: z => invoke('set_detached_zoom', { zoom: z }),
    setTitle(title) {
      document.title = title;
      import('@tauri-apps/api/window').then(m => m.getCurrentWindow().setTitle(title)).catch(() => {});
    },
  });
}

export const isTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

let instance: Backend | null = null;
let webDemo = false;
/** The browser demo (the real engine on a server): no audio or MIDI devices, plugins or updates. */
export const isWebDemo = () => webDemo;
let pending: Promise<Backend> | null = null;
/** The one backend; callers racing at startup share the same instance. */
export function getBackend(): Promise<Backend> {
  if (instance) return Promise.resolve(instance);
  pending ??= (async () => {
    if (isTauri()) instance = tauriBackend();
    else if (typeof location !== 'undefined' && (await import('./webBackend')).engineUrl()) {
      // the browser demo: the real engine on a server (app/src/web.rs)
      const web = await import('./webBackend');
      // a phone: the phone view straight away (state/mobile.ts). A narrow desktop window: a note
      // instead of a squashed studio, and no server engine taken until it opens. Here, not in
      // main.tsx, so nothing that awaits the backend at startup (a saved UI scale) connects
      // before the visitor chose to open it
      const { waitForRoom, tooSmall } = await import('../views/SmallScreen');
      const small = tooSmall(innerWidth, innerHeight);
      const phone = autoMobile(small);
      if (phone) { const a = await import('./analytics'); a.startAnalytics(); a.trackFeature('phone_view'); }
      else if (small) {
        const analytics = await import('./analytics');
        analytics.startAnalytics();
        analytics.trackFeature('small_screen');
        await waitForRoom(document.getElementById('root')!, (anyway, mobile) => analytics.trackFeature(mobile ? 'small_screen_mobile' : anyway ? 'small_screen_open_anyway' : 'small_screen_widened'));
      }
      instance = await web.webBackend(web.engineUrl()!);
      webDemo = true;
      (await import('./analytics')).startAnalytics();
    } else {
      if (typeof innerWidth === 'number') autoMobile((await import('../views/SmallScreen')).tooSmall(innerWidth, innerHeight));
      const { MockBackend } = await import('./mock');
      instance = new MockBackend();
    }
    return instance;
  })();
  return pending;
}
/** Synchronous access after `getBackend()` resolved once (at startup). */
export const be = (): Backend => {
  if (!instance) throw new Error('backend not initialised');
  return instance;
};
