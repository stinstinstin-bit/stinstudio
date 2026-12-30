// In-app walkthrough: factual, short walkthroughs of the shipped UI, not a project-edit script.
// The paths and controls are from Toolbar, Playlist, the native editors and site/docs.
export type TourDestination = 'song' | 'audio' | 'browser' | 'stash' | 'dig' | 'rack' |
  'roll' | 'devices' | 'vocal' | 'mixer' | 'session' | 'live' | 'midi' | 'visuals' |
  'export' | 'settings' | 'palette' | 'ask';
export type TourGroup = 'Start' | 'Create' | 'Record & edit' | 'Mix & perform' | 'Finish & learn';
export interface TourChapter {
  id: string;
  group: TourGroup;
  title: string;
  search: string;
  where: string;
  steps: readonly string[];
  advanced: readonly string[];
  destination?: TourDestination;
  destinationLabel?: string;
  moreDestinations?: readonly { destination: TourDestination; label: string }[];
}
export const TOUR_GROUPS: readonly TourGroup[] = ['Start', 'Create', 'Record & edit', 'Mix & perform', 'Finish & learn'];

export const TOUR_CHAPTERS: readonly TourChapter[] = [
  {
    id: 'projects', group: 'Start', title: 'Projects & your workspace', search: 'file new template demo save as version autosave recent draft recover theme edition settings workspaces browser shortcuts layout FL Studio Ableton BandLab',
    where: 'File → New from template… · View → Workspace · Help → Guided start…',
    steps: [
      'Start empty, use a genre sketch or open a saved template. Night Tram and OBSIDIAN 2093 are available from File → Open recent.',
      'Use Song for the timeline, Steps for the Channel Rack, Notes for the Piano roll, Mixer for routing and effects, and Devices for the selected sound’s chain.',
      'Save the project before trying major edits. Return to Help → Feature walkthrough anytime; Guided start is a separate hands-on beat lesson.',
    ],
    advanced: ['File → Save as version creates another version; Save as template lets you reuse a project setup. File → Project info stores title, creator and license.', 'View → Layout docks or floats your rack, roll and mixer; View → Workspace chooses a working layout. Settings → Look changes appearance and UI scale.'],
    destination: 'song', destinationLabel: 'Show Song timeline',
    moreDestinations: [{ destination: 'settings', label: 'Open Settings' }],
  },
  {
    id: 'audio-device', group: 'Start', title: 'Connect audio & microphone', search: 'input output mic microphone iphone headphone interface driver sample rate buffer latency monitoring ASIO WASAPI Core Audio JACK ALSA MIDI',
    where: 'File → Settings… → Audio',
    steps: ['Select the output and input device, or use Auto when available. Check that the meter reacts to your microphone before recording.', 'Use headphones for live monitoring to avoid speaker feedback. If you hear crackling, check the audio device and buffer settings before adding effects.', 'With transport and monitoring stopped, use Record vocals with… → Fit to my voice for a 20-second setup-specific profile. Refit when the microphone changes. Then arm only the intended track and listen to a short test.'],
    advanced: ['Use the audio latency measurement and available buffer settings to balance responsiveness and stability; the device and project rates may differ.', 'MIDI device input, velocity and controller setup are in the audio/MIDI settings. Driver availability varies by operating system.'],
    destination: 'audio', destinationLabel: 'Open audio settings',
  },
  {
    id: 'sounds', group: 'Create', title: 'Find a sound, sample or preset', search: 'stash sound search nebula deep cut dig browser favorites favourites kicks drums bass violin loops samples instruments synth presets Serum equivalent',
    where: 'View → The Stash · Sound Search… · Browser',
    steps: ['Open The Stash and search by the sound you need: kick, violin, bass or a synth preset.', 'Audition before adding or replacing a sound. The Browser also exposes samples, patterns and instrument/plugin collections.', 'Use favorites and recent samples to keep sounds you return to close at hand.'],
    advanced: ['Deep Cut searches the library by sound, words, key, tempo and other properties; build a kit or layered stack from matching material.', 'Use search terms describing the function or familiar plugin names to find built-in counterparts rather than assuming third-party presets are compatible.'],
    destination: 'stash', destinationLabel: 'Open The Stash',
    moreDestinations: [{ destination: 'dig', label: 'Open Deep Cut' }, { destination: 'browser', label: 'Show Browser' }],
  },
  {
    id: 'patterns', group: 'Create', title: 'Drums, patterns & groove', search: 'Channel rack step sequencer Pulse kick hats clap drum machine 808 swing groove shift dynamics velocity pattern FL clone pattern',
    where: 'Steps / Channel Rack (F6)',
    steps: ['Select a pattern or create one with the + beside the pattern selector.', 'Click step cells in the drum rows to build a rhythm; use pattern playback to hear the loop.', 'Choose a sound for another channel, then develop another pattern for a new song section. Place patterns in Song to arrange them.'],
    advanced: ['Use per-channel loop lengths, swing and velocity/pan/shift lanes for movement. Pulse offers curated kits, grooves, seeded variations and writing the result as notes.', 'Overlapping notes on supported 808 tracks create slides; audition the ending pitch and keep the low end clear.'],
    destination: 'rack', destinationLabel: 'Open Channel Rack',
  },
  {
    id: 'notes', group: 'Create', title: 'Piano roll, melody & harmony', search: 'piano roll notes midi chords stamps scale key harmony lock quantize 808 glide arpeggio score staff humanize generator keystone',
    where: 'Notes / Piano roll (F7) · song key badge',
    steps: ['Choose an instrument channel in a pattern, then open the Piano roll.', 'Draw, move and resize notes on its grid; listen with pattern playback. Use the song key and scale guides to keep a melody in context.', 'Edit note velocity and quantize only where it improves the musical feel. Try chord stamps for harmony.'],
    advanced: ['Explore chord inversions, voice-leading, melody/progression generators and note-level velocity, pan and pitch shapes.', 'Keystone can play key-aware chord, bass, arp or hook patterns in front of an instrument; write the parts as notes when useful.'],
    destination: 'roll', destinationLabel: 'Open Piano roll',
  },
  {
    id: 'instruments', group: 'Create', title: 'Play & design instruments', search: 'Vertex synth wavetable Pulse drums Chop sampler Hybrid keys piano music box Resonator Grove Keystone subtractive modulation oscillators presets synthesis',
    where: 'Channel Rack → instrument channel · Devices',
    steps: ['Add an instrument from the Browser or Channel Rack. Use an existing pattern and open its instrument window.', 'Start from a preset, then play notes to hear the difference when changing its main controls.', 'The suite includes Vertex synth, Pulse drums, Chop sampling, Grove and Keystone, with different instrument-specific controls.'],
    advanced: ['Vertex and the core wavetable controls expose oscillators, voice/unison and modulation; the sampled Keys instruments, Hybrid, Resonator and Music Box offer other synthesis and playing styles.', 'Open the fuller parameter groups instead of treating the main knobs as the limit. Save a useful sound for later.'],
    destination: 'browser', destinationLabel: 'Show Browser',
  },
  {
    id: 'racks', group: 'Create', title: 'Racks, devices & reusable chains', search: 'instrument rack drum rack effect fx chain saved preset macros eight layer parallel MIDI learn devices plugin drag and drop Ableton macro variations snapshots recall',
    where: 'Devices · Channel Rack / Mixer rack and chain panels',
    steps: ['Select an instrument or mixer track and show its Devices chain to see processing in order.', 'Use a rack to group related instruments or effects; its macros expose shared controls. Name the rack and set practical macro ranges.', 'Save useful effect chains or racks for reuse. In the rack Macros panel, name and save a variation, then choose it and Recall to switch all eight knob positions together.'],
    advanced: ['Instrument/drum racks and FX racks expose their deeper chains. Map macro destinations deliberately, and use parallel wet/dry paths only when the effect rack supports them.', 'To use your hardware, right-click an automatable knob for MIDI learn; File → Links: knobs and keys… lets you inspect and adjust mappings.'],
    destination: 'devices', destinationLabel: 'Show Devices',
  },
  {
    id: 'arrangement', group: 'Record & edit', title: 'Arrange a song & import a beat', search: 'playlist arrangement beat import WAV MP3 MP4 audio drag drop clips marker tempo bpm time signature fade split reverse normalize warp stretch bounce',
    where: 'Song timeline · File → Import · clip right-click menus',
    steps: ['Drop a local WAV, MP3 or supported MP4 audio track from your computer or Browser on an empty song lane; you can also paste a copied local audio file in the Song timeline. Place patterns on other lanes.', 'Use the timeline tools to draw, select, move, resize, slice and mute clips; arrange sections rather than requiring every part to repeat.', 'Set the song tempo and key, and play from the timeline to check the beat, sections and transitions.'],
    advanced: ['Use clip fades, gain and pan; time stretch or warp markers when the sample needs alignment without unwanted pitch changes. Choose a suitable stretch mode.', 'Use tempo automation, meter changes, named markers and groups to organize larger arrangements. Shift+M toggles clip edge stretching; Alt+T adds a marker.'],
    destination: 'song', destinationLabel: 'Show Song timeline',
  },
  {
    id: 'recording', group: 'Record & edit', title: 'Record leads, doubles & ad-libs', search: 'microphone vocal rap singing beat bandlab takes record monitoring punch loop comp best parts line by line double adlib',
    where: 'View → Record vocals with… · View → Record line by line',
    steps: ['Import a beat or create an arrangement. Choose a microphone and a vocal sound from Record vocals with…; wear headphones when monitoring.', 'Start recording intentionally and stop when the take is done. The vocal sound is monitored through effects while the source take stays editable.', 'After recording a lead, use Double or Ad-lib in Record line by line for separate takes on supporting lanes.'],
    advanced: ['Loop takes support comping: select useful parts, crossfade transitions and listen to the full phrase. Punch in or redo the last line when one phrase needs replacing.', 'Use count-in and latency settings for timing; review the take before replacing or processing it.'],
    destination: 'audio', destinationLabel: 'Open audio settings',
    moreDestinations: [{ destination: 'song', label: 'Show Song timeline' }],
  },
  {
    id: 'vocal', group: 'Record & edit', title: 'Vocal presets, tuning & engineer', search: 'autotune auto tune pitch correction Natural Classic Robot High Pitch amount strength key deesser clean denoise clicks breath compression leveling static mixing voice fit preset vocal engineer text push to talk PTT assistant style adaptive save share exchange octave-up octave reverb shimmer wet return parallel send',
    where: 'Vocal sound / Change its sound… · Vocal engineer',
    steps: ['Record or select a vocal track, then open its Vocal window. Search presets by sound, apply one and listen against the beat.', 'Choose a tuning style and amount independently from other effects. Set the song key when known; do not rely on an uncertain guess.', 'Ask the Vocal engineer for a specific change by typing; where speech is enabled, hold its push-to-talk control, then release. Review the proposed change before applying.'],
    advanced: ['Use clean/leveling, tone, compression, de-essing, pitch/formant and space controls as needed. Compare at a similar volume; avoid excessive processing.', 'For octave reverb without pitching the lead, right-click its mixer strip → Add Octave-up reverb send… or ask the Studio engineer “add octave-up reverb to [insert name]”. Adjust the send level; mute the return for dry-only. Its Lyric and reverb controls are editable.', 'Save your own chain. Preset exchange generates or receives a local share code for supported built-in effects only; it does not send your voice or publish to a public gallery.'],
    destination: 'vocal', destinationLabel: 'Open Vocal window',
  },
  {
    id: 'audioediting', group: 'Record & edit', title: 'Edit audio, pitch & samples', search: 'sample editor chop slices transient audio reverse normalize fades tempo warp sample rate stretch repitch slip pitch editor comp tune to reference',
    where: 'Double-click an audio clip · clip right-click menus',
    steps: ['Open the sample editor from the audio clip; inspect the waveform, audition and adjust the part you intend to use.', 'For a vocal note that needs individual correction, open the pitch editor and audition a small range before moving pitch blocks.', 'For rhythmic samples, use slice or transient markers in Chop, then trigger the pieces in a pattern.'],
    advanced: ['Tune to Reference works with your own guide take; precise corrections, formant and timing settings should preserve the performance.', 'Use slip editing, pitch-preserving stretching, repitch or warp depending on whether you intend to change pitch and timing together.'],
    destination: 'song', destinationLabel: 'Show Song timeline',
  },
  {
    id: 'analysis', group: 'Record & edit', title: 'Analyze, map & transform audio', search: 'stems split stem separation chord detect key tempo song map audio to MIDI sung melody basic pitch Generate audio variation offline model resolution',
    where: 'Right-click an audio clip · File → Import → Map out a song (stems and notes)…',
    steps: ['Use the audio clip’s analysis options to estimate tempo, key or chords. Review the result before applying it to a song.', 'Send detected notes or chords to a pattern if you need editable MIDI. Listen and correct uncertain notes.', 'Stem separation and Map out a song help turn supplied audio into components; use audio you are authorized to edit.'],
    advanced: ['Some local analysis models need a one-time download. Stem separation and detection are estimates, not guarantees of exact results.', 'Generate and variation tools are separate optional workflows; check availability and provider requirements before using them.'],
    destination: 'song', destinationLabel: 'Show Song timeline',
  },
  {
    id: 'mixing', group: 'Mix & perform', title: 'Mixer, routing & effects', search: 'mix EQ Carve compressor Grip limiter Crest Forge saturation reverb Expanse delay Lens analyzer Contour automation Gyre stereo Lyric Grove effect plugins VST CLAP LV2 sidechain buses send Pan fader',
    where: 'Mixer (F9) · Devices · effect picker',
    steps: ['Select a mixer insert, set track levels and pan, and listen for the elements that mask one another.', 'Open an effect slot and search by the processing you need. Adjust its controls while watching the real signal display.', 'Try bypassing the effect at a similar output level. Keep intentional changes, not processing that only adds volume.'],
    advanced: ['Carve covers EQ, Grip dynamics, Forge drive, Expanse space, Contour movement, Gyre modulation/width, Lyric vocals, Lens analysis and Crest limiting/mastering. Other effects cover creative tasks.', 'Use insert routing, buses/sends, sidechain routing and saved FX chains as appropriate. Third-party plugin editors and formats depend on the operating system.'],
    destination: 'mixer', destinationLabel: 'Open Mixer',
  },
  {
    id: 'automation', group: 'Mix & perform', title: 'Automation & expressive control', search: 'automation clip envelope curve LFO latch record knob movements tempo mapping MIDI modulation step motion filter cutoff volume fade controller',
    where: 'Right-click an automatable knob · Song timeline',
    steps: ['Find an automatable effect, mixer or instrument control, then right-click to create automation.', 'Place or edit the automation clip on the timeline. Use points and curve shape to define how the value changes.', 'Play the section and compare the movement with the static setting. Leave headroom for the loudest point.'],
    advanced: ['Use the LFO automation tool for cyclic movement; Piano roll note-expression tools include velocity, pan and fine-pitch shapes.', 'Recorded knob movements, latch and re-enable controls let you capture a performance and edit it afterward.'],
    destination: 'song', destinationLabel: 'Show Song timeline',
  },
  {
    id: 'mix-assist', group: 'Mix & perform', title: 'Mix assistance & mastering', search: 'find clashes fix clashes mix assistant auto mix master loudness LUFS true peak clipping dynamics headroom balance masking Crest Lens',
    where: 'Mixer / Song Guide → Find Clashes · Master',
    steps: ['Balance the mix first, then use Find Clashes to identify competing elements. Examine the affected range and listen before taking the suggested fix.', 'In the mixer’s Auto Mix, choose Preserve my mix to review measured overlaps without changing levels or master. House mix + master is a separate creative choice.', 'Check loudness, clipping, low-end compatibility and dynamics before export. A louder master is not automatically better.'],
    advanced: ['Lens and loudness analysis support objective checks; Crest and Master can shape dynamics and target loudness. Compare before and after at matched loudness.', 'Use undo when a suggested change damages the groove, timbre or balance.'],
    destination: 'mixer', destinationLabel: 'Open Mixer',
  },
  {
    id: 'performance', group: 'Mix & perform', title: 'Session, live performance & MIDI', search: 'session view clip launcher scene launch quantization live screen pads controller keyboard typing midi out clock link knobs Launchpad Push MIDI learn',
    where: 'View → Session view / Live screen · File → Links: knobs and keys…',
    steps: ['Switch to Session view to work with clip slots and scenes rather than a linear arrangement. Choose launch quantization for the musical timing you intend.', 'Open Live screen for a performance-oriented layout. Learn or configure controller actions before a set.', 'Use a MIDI keyboard or typing keyboard for playing; inspect mapped controls through Links: knobs and keys.'],
    advanced: ['MIDI out and clock can drive external instruments when configured. Controller setup, learn, curve, range and invert settings allow personal mappings.', 'Return to the arrangement with the Song view or Tab; save the project before a performance.'],
    destination: 'session', destinationLabel: 'Show Session view',
    moreDestinations: [{ destination: 'live', label: 'Open Live screen' }, { destination: 'midi', label: 'Open MIDI mappings' }],
  },
  {
    id: 'plugins', group: 'Mix & perform', title: 'Third-party plugins & controllers', search: 'VST VST3 CLAP LV2 AU plugin manager plugin scan editor crash isolation external hardware controller mapping delay compensation',
    where: 'Browser → Plugins · File → Settings…',
    steps: ['Use the installed plugins list to find available instruments and effects. Scan or configure plugin folders in Settings where needed.', 'Choose an instrument or mixer effect by function. Open its own editor if supported, or use the parameter UI.', 'Keep your important project and preset saved before changing a plugin or scanning a large library.'],
    advanced: ['VST3 and CLAP are supported on desktop targets; Linux also supports LV2 effects. Not every plugin format or editor is compatible on every platform.', 'Plugin scanning is separate from playing; inspect available plugin details and only install software you trust.'],
    destination: 'browser', destinationLabel: 'Show Browser',
  },
  {
    id: 'export', group: 'Finish & learn', title: 'Export, stems & video', search: 'render export WAV MP3 FLAC 16-bit 24-bit 32-bit float bounce stems video visualizer WebM MP4 MIDI ZIP sharing portable project audio files',
    where: 'File → Export → Audio… / Video… / Song as MIDI… / Project as ZIP…',
    steps: ['Select the intended song, loop or pattern range. Open Audio export, then choose appropriate format and quality.', 'For collaborators, use stems or MIDI when you need editable parts; use a project ZIP for the necessary project assets.', 'For visuals, open Visuals or Video export and choose a supported size and format. Check the result after rendering.'],
    advanced: ['Audio export supports WAV, FLAC and MP3; selected inserts can be rendered as stems. Check peak/clipping and tails before delivery.', 'Use in-place bounce to transform a chosen clip selection or loop into audio intentionally. Keep editable originals if you need future revisions.'],
    destination: 'export', destinationLabel: 'Open Audio export',
    moreDestinations: [{ destination: 'visuals', label: 'Open Visuals' }],
  },
  {
    id: 'learning', group: 'Finish & learn', title: 'Learn, discover & get help', search: 'producer playbook learn by ear lessons help guide tutorial walkthrough shortcuts command palette settings Ask AI offline CLI MCP scripting theme accessibility',
    where: 'Help → Guided start… / User guide / Ask AI / Commands',
    steps: ['Guided start is a hands-on song lesson. The Producer playbook contains original, optional A/B listening lessons for production techniques.', 'Stay in control: the Feature walkthrough explains what the tools do and does not change your song. Return at any time from Help.', 'Use the command palette and built-in hover help to find a command; read the User guide for detailed operation.'],
    advanced: ['Ask AI is a separate optional tool with its own controls. Scripting with the local stinstudio CLI and MCP can edit projects with undoable commands.', 'Settings contains appearance, audio, MIDI, accessibility and help preferences; tailor the workspace to your own workflow.'],
    destination: 'palette', destinationLabel: 'Open command palette',
  },
];

function searchable(value: string): string {
  return value.normalize('NFKD').replace(/\p{Diacritic}/gu, '').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
}
export function filterTour(query: string): readonly TourChapter[] {
  const words = searchable(query).split(/\s+/).filter(Boolean);
  if (!words.length) return TOUR_CHAPTERS;
  return TOUR_CHAPTERS.filter(c => {
    const text = searchable([c.title, c.group, c.search, c.where, ...c.steps, ...c.advanced, c.destinationLabel ?? ''].join(' '));
    return words.every(word => text.includes(word));
  });
}
