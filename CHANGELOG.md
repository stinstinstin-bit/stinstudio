# Changelog

What changed in each release of StinStudio (called WAVE up to 0.9.21). The newest version comes first; its section is
shown in the app after an update and is published as the release notes (see
`docs/releasing.md`). Write for musicians: what you can do now, not how it works inside.

## 0.9.68 — 2026-12-29

### Changed

- **Edition cursors:** reliable native image cursors distinguish clickable controls from the studio surface, while precision editing and dragging retain their familiar controls.
- **Signalcut:** a compact instrument face, more readable oscillator and filter modules, and direct preset search across its catalog.

## 0.9.67 — 2026-12-29

### Added

- **One sound search** for instruments, presets, effects and individual samples; preview sounds and find familiar counterparts by name.
- **Workspaces** for beatmaking, recording and mixing, with adjustable device controls and a custom layout.
- **Ten studio editions** with individual artwork, colors, typography, themed presets, liner notes and optional motion and sound.
- **Mac menu commands** for common studio actions and safer project closing.

### Changed

- **Private startup:** choose a project or start fresh instead of automatically reopening a previous song.
- **Piano roll readability:** clearer beat, bar and octave boundaries across all editions.
- **Audio import:** MP3 uses the same maintained Rust decoding framework as WAV, FLAC and other supported formats.
- **Security:** updated vulnerable dependencies and tightened local session credentials and release webview restrictions.

## 0.9.66 — 2026-12-28

### Added

- **249 rap sounds for Vertex**: basses and 808s, rage leads, bells, plucks, pads, keys, risers and impacts. Open Vertex, then its filter, and pick rap, rage, plugg, jerk or dark trap.

### Changed

- **The vocal buttons stay after a take**, so Vocal sound, Double and Ad-lib are one click away.
- **The Plugins list says what each effect is for**; its maker shows when you rest the pointer on it.
- **Session view explains itself** when it is empty, and Back to song is always there.
- **Empty steps have an edge**, so you see where to tap.

### Fixed

- **The Mixer window opens whole on the screen**, not half below it.

## 0.9.65 — 2026-12-28

### Added

- **The Vocal window.** Build a whole vocal sound on a take you already recorded: autotune on its own, then clean up, punch, dirt, clarity, limiter, double, echo and space, each with a switch and one knob. It opens with Vocal sound on the recording strip or in the Mixer.
- **18 new vocal presets**, from underground rap to polished pop, each a complete chain. All are equally loud and quick enough to hear while you record.
- **Your own presets.** Save any vocal sound under a name and use it in every song. Keep my autotune lets a preset change everything else.

### Changed

- **Clearer empty steps** in the Channel rack, in every look.

### Fixed

- **A panel in its own window** no longer comes up empty on a Mac.
- **Open and save windows stay with StinStudio.** They could open out of sight, so the app seemed frozen.
- **Nothing recorded is lost by one click.** A song you never saved is kept as a draft, even after Don't save.

## 0.9.63 — 2026-12-28

### Added

- **Four new looks: Burnt, Candy, Newsprint and After dark.** Cut-out letters, torn paper and printed dots: burnt orange on black, a bright comic page in pink and blue, black and red newspaper, or electric blue at night. Pick one at the first start or in Settings, Look; your song keeps its own colors in the file.
- **Your photo as a stencil.** In these looks, Settings turns a photo into a two-tone portrait for the start screen and Visuals. It is made and kept on your computer only.
- **Visuals.** A full screen of stars and a ring that moves with your music (View, Visuals). A quiet star background sits in the sidebar; Settings turns it off.
- **Solo on.** While a track is soloed, one button above the tracks brings all of them back.

### Changed

- **Dark comes first.** The first start offers every look, or follows this computer's setting.
- **One world of colors.** Songs from earlier versions open in the new colors; the old yellow, green and blue are gone.
- **Easier to read.** Muted clips keep clear names, stem tracks start with their part (Drums, Bass), Record is bigger and the clip warning is calmer.

## 0.9.62 — 2026-12-28

### Added

- **A new look.** White or dark with pink, clean type, more air. The first start shows both as real pictures and asks once; Settings changes it, the main color too.
- **Map out a whole song.** Give it one song file and get its stems on their own tracks, with the notes each one plays underneath: kick, snare and hats, bass, chords and melody. Tempo, key and sections come with it. Notes it is not sure of are dimmed, and one undo takes it all back.
- **Record line by line.** Punch in, redo the last line, hear it, add a double or an ad-lib, each with one key or one button on the recording strip. A dropped beat sets the tempo and key, and a two-second check sets your mic before the first take.
- **The best parts of your takes.** Loop a section and StinStudio suggests the strongest part of each pass; change any choice by hand.
- **Engineer.** One button levels and mixes your lead vocal against the beat. Your recordings stay untouched.
- **Fit to my voice.** Sing or rap for a few seconds and the vocal sounds adjust to you.
- **Hear yourself tuned, on time.** The live autotune answers about 15 ms sooner. A slider balances you against the beat in the headphones.
- **Live screen.** Your scenes and clips, large enough for a stage. Launch them from the number keys, the mouse or your pads; nothing else reacts, and the Mac stays awake.
- **Any MIDI keyboard, plugged in and playing.** Its knobs move what is open, its faders the mixer. Link any knob, key or pad to almost anything with Link in the top bar.
- **Play from the computer's keys** laid out like a piano, with Tab as the sustain pedal.
- **Record several inputs at once.** Each track picks its own input, mono or stereo, and an outside synth can be measured so it lands on time.
- **Enhancer.** One big knob makes any sound fuller and louder, in four characters: Clean, Warm, Bright and Smash. Same loudness lets you compare the sound and not the volume.
- **Pictures you can grab.** The Limiter, Compressor, Gate, Delay, Saturator, Filter, Chorus, Phaser and Stereo show the sound moving, and dragging the picture turns the knob.
- **A short effects list.** One strong tool for each job, the rest under More. Type the name of a plugin you know from another program and ours comes up.
- **Draw in Warp.** Draw time and volume curves freehand, or start from 16 named shapes.
- **Vocal sounds.** Spacious, blown-out, cold, choir, natural, raw and more, each heard live while you record.
- **Hover to learn.** Rest the pointer on any control and it says what it does and when to use it.
- **See where sounds clash, and fix it.** Find clashes listens to the song and marks each place on the Playlist where two sounds cover each other, with one plain line on each mark. Fix, or Fix all, then listens again: a mark goes only when the clash is really gone. One undo takes it all back.
- **A guide with the next step.** One line over the Playlist offers the next useful thing for your song and does it, or shows you the button. Skip a step, or hide the guide; Settings brings it back. It works without internet.
- **Auto mix you can judge.** It is one undo now, with an Amount knob, a list of what changed and why, and a Before / After that plays both at the same loudness.

### Fixed

- **Windows stay open when you press Play or Record.** The step window and the Piano roll stepped aside when you pressed a transport button.
- **Back to Arrangement after a long set.** When clips had played past the end of the song, the song started over in silence. It is heard from its first beat now.
- **Chop cuts recordings without words** at their hits instead of finding nothing.
- **The Saturator's picture** no longer shows the sound upside down now and then.

## 0.9.61 — 2026-12-26

### Added

- **Racks and macros.** Select channels in the Channel Rack, right-click and make a rack: one note plays them all, with key and velocity zones for splits and layers, or make a drum rack with one pad per sound. Every rack has eight macro knobs. Right-click any knob or fader and choose Put on a macro, and one turn moves up to 16 of them together. Macros can be automated and linked to MIDI knobs. + Channel → Rack starts an empty one, and cloning a rack copies the channels in it.
- **Plug in a controller and play.** Launchpad, Push, APC, Launchkey and MPK Mini mk3 come with a ready-made setup: open File → MIDI mappings and switch it on. Pads launch your Session clips and light up to show what plays, or play notes in the song's key and your drum rack; knobs and faders move the selected instrument, its rack's macros and the mixer. Anything you linked yourself still wins.
- **Effect racks.** Put effects in a rack on the mixer and run up to eight chains side by side, each with its own volume and pan, then blend them. Drag effects between chains, and put any of their knobs on the rack's eight macros.
- **Scale and Chord on every instrument.** In a channel's Functions, Scale keeps every note you play or draw in the song's key, and Chord turns one note into a whole chord, with presets from minor 7 to house stab. Add the arpeggiator and one key plays the chord note by note.
- **Scale lock in the Piano roll.** Click the padlock beside the song's key and every note you draw, drag or stamp stays in it. Chords keep their shape in the key, and a right-click puts the notes you already have in the key.
- **Marker colors.** Right-click a marker over the Playlist and pick a color, so verses, hooks and drops stand apart on the ruler.
- **Longer songs.** A song can be 4096 bars long (2 hours 16 minutes at 120 BPM) instead of 512.
- **Copy between two open songs.** Notes and Playlist clips copied in one running StinStudio paste into another one with Ctrl+C and Ctrl+V. Clips bring their patterns and audio files along (macOS and Linux).
- **Warp types.** Choose what a time-stretch is made for: Beats keeps every drum hit as sharp as it was recorded, Tones suits bass and lead lines, Texture suits pads, Full song holds whole songs steady, and Voice keeps a singer's character when you change the pitch. For clips on the Playlist and samples on channels.
- **Resample and bounce.** Right-click Record to record what the app itself plays, from the master or the selected mixer track, as an audio take that lands on the beat. In the Session view, right-click a slot and choose Bounce to audio to get its loop, effects included, in the next empty slot below. The guide has a new page on the Session view.
- **Late plugin instruments play in time.** An instrument plugin that reports a delay now lines up with every other channel, clip and effect, alone or inside a rack, while you play and in exports.
- **Play Warp from the keyboard.** Turn on MIDI keys in Warp, pick a source, and notes choose its Time and Volume slots, live or from a pattern: Switch keeps the slot, While held plays it only while the key is down. Right-click a slot to give it your own name.
- **Notes on the grid.** In the Soft look a pattern in the Playlist has no block behind it: its notes lie straight
  on the grid in their own colour, at their full length. Audio clips are solid pastel blocks.
- **Devices that look like Ableton's.** In the Soft look every built-in synth and effect is the same flat grey
  panel with thin knob rings and dark displays. The drawn faceplates are still there in the other themes.
- **Easier on the eyes.** The app starts in a new Soft look: mid greys instead of near-black, off-white text and muted colors. The old look is still there as Graphite, with the Pink accent, in Settings.
- **Grooves, and quantize you can take back.** Pick a groove next to Swing in the Channel Rack and the pattern plays with its timing and accents: classic drum machine shuffles, or one taken from an audio clip or another pattern. The Browser's new Grooves tab keeps them all, with how much of each you hear. Quantizing a channel now leaves your notes as you played them, so you can change the grid, ease it off or turn it off at any time. Select notes first and Ctrl+Q moves only those.

### Fixed

- **The arpeggiator no longer stops the app.** Holding a key on a channel with the arpeggiator on while the song
  played could freeze the sound until you force quit. The steps now follow the grid for as long as you hold.
- **No more beats you didn't make.** A Pulse drum kit starts silent and plays only the notes you give it; its
  built-in groove waits for the Sequencer switch, or use Use as notes to put it in a pattern. New song in Style
  writes its drum beat as a pattern in the Playlist, where you can see and edit it. Saved songs play as before.

## 0.9.60 — 2026-12-26

### Added

- **Vertex shows its sound.** The synth has a new main screen: three oscillators with their wavetables in 3D and the wave they play, the filter's real curve, envelopes, LFOs and macros on one page, with the matrix and effects a click away. Drag an envelope, LFO or macro onto a knob to modulate it.
- **Ableton Live shortcuts.** Settings → Shortcuts → Ableton Live makes Ctrl/Cmd+D duplicate, +E split, +J consolidate, +U quantize and +T add a track, with 0 and M as in Live.
- **StinStudio.** The app is called StinStudio everywhere it shows a name, with a new pink and blue icon. Songs save as .stinstudio files; older .synkopa songs still open.
- **A Plugins tab in the Browser.** Every instrument and effect in one list: the StinStudio suite (Vertex, Pulse, Grove, Chop), the built-in instruments, every instrument and effect plugin, and Compass, Dig, Styles and the Trackpad. Click an instrument, or drag it onto the Channel Rack or a Playlist track, and it becomes its own channel ready to play; click or drag an effect onto a channel or mixer strip. Search matches names and makers.
- **Free plugins inside the app.** Surge XT and Surge XT Effects (with their patches and wavetables), Vaporizer2, Cardinal, Dexed, JC303, OB-Xf, sfizz, Fire, Filt-R, Gate-12, Time-12, the ZL Equalizer, Compressor, Limiter and Splitter, Dragonfly Reverb, CHOW Tape, master_me and Dusk's Multi-Comp and Spectrum Analyzer ship with StinStudio and are in the plugin list on first launch, nothing to install.
- **Instruments straight on the Playlist, no patterns.** Drag an instrument onto a Playlist track and the track plays it: click to make a note clip, double-click it to write notes in the Piano roll, drag its edge to make it longer. Songs made with patterns play as before.
- **Session view.** Audio slots open in the sample editor, and clips drag between the Session view and the Playlist both ways.
- **Chord keys.** With the typing keyboard on in the song-scale layout, keys 1 to 7 play the chords of the song key while the letter rows play the melody.
- **Trackpad instrument.** Plugins › Tools › Trackpad plays the selected channel from the MacBook trackpad: slide sideways for two octaves of the song's scale, up for brighter, press harder for louder.
- **Auto mix.** One button in the Mixer listens to the song once, fixes the clashes, clears the low end off everything but the kick and bass, sets a house balance and masters the song.
- **Compass, Dig and Styles.** Compass reads the song's sections, energy and DJ-readiness over the Playlist, with genre Blueprints, transitions and reference checks. Dig finds sounds that fit the track by role, key, tempo and tone, or by humming them. Styles saves your sound (parts, groove, mix) and applies it to a channel, a new song or a whole song, with 15 factory Styles; new songs from a Style start with the bass ducking under the kick.
- **Build: a build-up into your drop.** Add Build to a track, a bus or the master, or right-click the ruler and choose Add build here. One BUILD amount rises over the bars you choose and ends exactly at a marker named Drop (or the loop end): the low end clears, reverb and echo grow, a noise riser and a snare roll climb, then the drop hits dry. 19 presets, from Classic Lift to Tape Drop. A band over the ruler shows each build; drag its left edge to change the length.
- **Forge, Expanse and Lens.** Three StinStudio suite effects share one face: a mode switch, eight big controls, presets with a Start here filter, and All controls for every setting. Forge shapes tone and drive (31 presets), Expanse builds space from rooms, echo and reverse (33 presets), and Lens checks a mix against a loudness target with readouts for peak-to-loudness, correlation, low-end mono and problems (13 presets). Every control can be automated and mapped to MIDI.
- **Vertex on synth channels.** Play in Vertex on a Synth or Hybrid channel turns it into Vertex, the StinStudio suite synth, with the same face as the suite effects: an Engine switch, eight big controls, 22 presets with Start here, and All controls in groups. Every Vertex control can be automated and mapped to MIDI. Full plays the new engine (slides and the Hybrid recordings are not played there yet); Classic plays the channel's original sound.
- **Record vocals in one click.** The microphone button in the toolbar sets up a vocal track with autotune: pick Rage Lead, Melodic Rap Lead, Dark Flow, Rage Ad-lib or No autotune, press Space and perform. You hear the autotune live in your headphones, and the take is saved clean, so you can change the sound later.
- **Rap vocal presets.** Lyric has nine for hard-tuned rap: Rage Lead, Melodic Rap Lead, Dark Flow, Rage Ad-lib, Alien Ad-lib, Demon Hook, Deep Double, Rage Stack and Wide Hook Doubles. Forge adds Rage Vocal Grit, Mosh Vocal and Dusty Tape Verse.

### Changed

- **Contour and Grip.** Two more suite effects on the shared face. Contour moves sound to the beat: Draw lanes, Pump (sidechain ducking with no kick routed), Time (half-speed, stutter and scratch), Filter and Trance Gate (21 presets). Grip is the dynamics device: Compress in 14 models, Upward, Gate, De-ess and Transient, in 1 to 6 bands, triggered by the sound, a key, notes or the beat (23 presets; kick ducking is in Start here).
- **Carve and Crest.** Carve is the suite EQ: 24 bands that can be static, dynamic (moving with the level, the key or the beat) or spectral, with zero-latency, natural or linear phase, Match, Sketch and Split (23 presets; Bass Gives Way to the Kick dips a bass only when the kick hits). Crest finishes a track or a mix: a limiter in 10 styles, a multiband clipper and a one-knob Master chain with loudness targets and dither (16 presets; Club Master gets a loud house master and keeps the kick). When Crest dithers last on the master, export does not dither again.
- **Keystone in front of an instrument.** Press Keystone on a Synth or plugin channel and pick a style from 72 (house, tech house, UK, techno, Afro and Latin and more) and a part: bass, chords, arp or hook. It plays at once on that channel's instrument, in the song's key. New variation rolls another take, Use as notes writes 4 bars as a pattern, and Export .mid saves them as a file. The Chords effect is now Keystone in Read mode.
- **Gyre and Lyric.** Gyre is the suite's movement device: Chorus, Flange, Phase, Rotary, Tremolo, Shift and Width, tempo-synced and safe in mono (24 presets; Wide Tops Mono Lows widens a synth and keeps the bass in the middle). Lyric is the vocal device: Tune, Edit, Voice (harmonies and formant), Level, Clean and Talk, following the song's key (23 presets; Tight House Topline tunes a lead vocal to the song). Crest's Master Width now widens or narrows the mix and its Low End mono lock really folds the lows to mono.
- **Grove, the texture instrument.** Play in Grove on a Synth channel: four layers on a field you steer, with Haze, Swell, Pump and Drift (16 presets). On a track or bus, Grove turns the audio into grains, resonating chords and shimmer (5 presets; Chords to Pad turns played chords into a pad).
- **More of Vertex.** All 222 presets are in the browser, and loading one past the first 52 now works and names its controls. The layered presets bring their second layer, All controls shows the Acid, step, chord, gesture, bus and layer settings in their own groups, and the Acid line and chord parts follow the song's key.
- **Pulse, the drum machine.** Play in Pulse on a Synth channel. Pick a style from 75 in 11 groups (house, tech house, UK, Afro and Latin, techno and more) and its kit and groove play at once. New kit and New groove make fresh ones for the style, Use as notes writes the groove as a pattern to drag into the song, and Export .mid saves it.
- **Chop, the sampler.** Play in Chop on a sampler channel: Slice cuts the recording by transients, the beat, evenly or by syllable, Loop follows the tempo and Vocal fits chops to the song's key (24 presets). Older sampler channels open as Chop Classic and sound exactly as before.
- **Chop Multi: load, edit and stream sampled instruments.** Load instrument (on a sampler channel, in + Channel → Chop, in Replace, or by dropping the file) reads an SFZ, a SoundFont (SF2 or SF3, picking the preset) or a Decent Sampler preset, or maps a folder of samples by the note, velocity and round robin in their names; Save as SFZ writes it back out with its samples. The zone editor shows every zone by key and velocity: drag, resize, add by dropping samples, and split a Chop into up to 8 parts, each with its own zones, MIDI channel, key range, level, pan, transpose, mute and solo. Velocity Morph blends smoothly between recorded loudness layers, the instruments' filters, filter and pitch envelopes and mod-wheel or controller moves play as their makers set them, Stream plays big libraries from disk with little memory, and Purge keeps only the samples your song plays.
- **Chop Multi, part 2: a full multitimbral sampler.** Each of Chop's parts can play on its own mixer insert (pick its output in the zone editor) and notes keep the MIDI channel they were played, imported or drawn on, so one Chop plays several instruments by channel. While you record, every knob, fader, pedal and the mod wheel you move on a MIDI controller (except ones linked to a parameter) is kept with the take as a controller lane, starting from where the control stood, thinned so it stays easy to edit; it plays back exactly as you heard it, in PAT mode and in every export and bounce, and a bounce that starts later starts where the knob was. In the Piano roll, the lane's CC button picks any controller (a Chop instrument's own names show, like CC 74 · Filter Cutoff): drag to draw, drag a point to move it, right-drag to erase. Exported MIDI files keep each note's channel and the lanes as controller moves, and imported ones bring their controller moves in as lanes. In the zone editor, a Layer axis picks which zones play by Chop's Layer knob, the mod wheel or any controller (drag a zone's layer range), a group can play only on a keyswitch, a held key, a controller range, certain MIDI channels, in turn or at random, each zone has up to four loops (forward, ping-pong or backward, always, while held or after the release, with repeats and a click-free crossfade), and drawn envelopes for volume, pan, pitch and filter whose segments you bend by dragging. Interpolation sets how cleanly recordings play away from their pitch (Eco, Quality, Best). Loaded instruments and new zone maps now play at their recordings' own level, as in other SFZ players (older maps sound exactly as before), and Velocity Morph stays level as it blends into the next layer. Three "Start here" presets play instruments made inside StinStudio, nothing downloaded: Felt Keys (the built-in Resonator as a soft felt piano, sampled at three velocities with Velocity Morph, felt thump and damper sounds on key up), Choir Ahh (a small choir singing "ah" at two dynamics with four round robins that never repeat back to back) and Dusty Keys (Felt Keys through the 12-bit sampler sound). The first use makes the instrument in a few seconds, with progress; a project keeps its recordings, linked rather than copied where the disk allows.
- **Auto-sample into Chop.** Right-click an instrument channel (a synth, Vertex, a plugin) and choose Auto-sample into Chop: pick the keys, the velocity layers and round robins and how long each note is held, and the instrument is recorded key by key into a new sampler channel with Chop in Multi mode. Notes loop without clicks, soft and hard playing blend between the recorded layers, and the copy plays as loud as the original for a fraction of the CPU. The takes are saved with the project.
- **Expanse Convolve: real spaces from impulse responses.** A fifth mode plays 16 rooms, plates, halls, springs and vintage units of our own, or your own WAV, FLAC or AIFF file (IR file… in the title bar; it is saved with the song). Size, Decay, Pre-delay, Tone and Width on the face, trims, Reverse and True stereo in All controls; it adds no latency and changing an IR lets the old one ring out. 11 new presets, Convolve Start, Clap Room IR, Drum Bus Glue and Lush Vocal Plate among them.
- **Older projects upgrade on open.** Reverb and Delay become Expanse Classic, and Saturator, Multiband and Patina become Forge Classic, Pump, Warp, Half-Speed and Filter become Contour Classic, Compressor, FET, Gate and De-esser become Grip Legacy, the EQ becomes Carve Legacy, Limiter and Master become Crest Legacy, Chords becomes Keystone Read, Chorus, Phaser and Stereo become Gyre Classic, Pitch Correct, Pitch & Formant, Vocal Leveler, Denoiser and Vocoder become Lyric Legacy, and Bloom becomes Grove Classic. They sound exactly as before, a copy of the file is kept next to it (name.before-suite), and Restore original sound in the effect brings back the old effect with its automation.
- **Older synth and Hybrid channels open as Vertex Classic.** They sound exactly as before. Switch Engine to Full for the new sound, or Restore original sound to go back to the old synth screen.

### Fixed

- **The microphone on a Mac.** The app now asks macOS for the microphone; before, it had no permission to record from it.
- **Autotune while you monitor.** Lyric's Tune mode with the Live detector is now heard while you record; it used to be skipped with the other effects that add delay.
- **Forge with many bands.** Packing every crossover at the top of the range can no longer stop the sound.
- **Quitting with Cardinal loaded.** On a Mac, StinStudio no longer crashes as it quits when a song uses Cardinal.
- **Every suite control does something.** Each knob, switch and choice in the suite's effects and instruments was played through the engine to check that moving it changes the sound, and the ones that changed nothing now work. Build's Pump, Motion and Stutter, Crest's Punch and dragging a single Style part are finished. Grove's Audio in on a channel plays the mixer track you pick.
- **Pulse.** Each of the 32 lanes can play a recording beside its synth sound (Load… on the lane). Perform's Record writes the pads you played as a new pattern. The Groove choice User plays a groove you Extract from a pattern or a recording. The kick's click follows its pitch.
- **Vertex.** With Layers on, All controls edits Layer A or Layer B. The panel loads the recording for Loaded sample, wavetables into User 1 to 8, a Scala .scl or .tun file for the Loaded table tuning, and picks the mixer track an oscillator in Input mode plays. The Acid factory bank, MPE (pressure, timbre and per-note bend) and the Suite slots' engines all play.
- **Chop and Keystone.** Chop's Vocal mode can Scatter its slices into a new pattern and throws an echo on them, and Chop Classic shows its controls. Keystone's Link follows the other Keystones in the song, and its panel has Teach (play your own part for it to follow) and a 25-key Audition keyboard.

## 0.9.59 — 2026-12-15

### Highlights

- **Nebula: find a sound by describing it.** View → Find a sound… (or + Channel / Replace → Find a sound… in the Channel Rack) puts every factory sound on one map. Type what you are after, such as "warm soft keys without bells", click a result and it plays your pattern on that sound. Nothing changes until you press Add channel or Replace channel.

![Nebula: every factory sound on one map, searched by description](https://raw.githubusercontent.com/stinstinstin-bit/stinstudio/main/site/img/releases/0.9.59/nebula.jpg)

- **Chords under your music.** Right-click a Playlist clip → Auto chords… listens to what plays there, audio loops included, and offers three progressions. Audition each one, then Write chords puts it on a new piano channel in one undo step. In the Piano roll, Tools → Harmonize… (Alt+H) does the same for a single melody.

![Auto chords on the Night Tram demo: three progressions in E minor](https://raw.githubusercontent.com/stinstinstin-bit/stinstudio/main/site/img/releases/0.9.59/autochords.jpg)

### Added

- **FL-style arranging:** merge pattern clips (Ctrl+G), clip groups (Shift+G, Alt+G to ungroup), track groups that fold (track menu → Group with above track) and Cut / Cut by for samplers, so a closed hat chokes the open one.
- **Consolidate this track** (track menu) renders a track to audio and freezes its instruments to save CPU. Unfreeze brings them back.
- **Sidechain into VST3 and CLAP effects** from the plugin window's Sidechain row or the mixer's Sidechain to menu.
- Plugins shown without their own window get knobs in named sections, a search box, an Edited filter and a list view for synths with hundreds of parameters.

### Changed

- After a crash, the dialog names the plugin that most likely caused it, and you choose per plugin: separate process, keep or block. The crash report can be copied or opened as a GitHub issue.
- Key detection trusts the key in a loop's file name ("Pluck 140 Am") and hears minor loops better.
- The audio clip menu is shorter, Channel Rack steps are easier to scan and mixer strips are tidier.
- The Playlist, Piano Roll and Mixer respond faster in big projects.
- Score view writes strummed chords and dragged lengths as clean notation.
- The browser demo works on phones.

### Fixed

- Piano Roll note previews stop when you let go, even if the pointer leaves the window.
- Playlist: expired clips no longer count as hidden layers.

## 0.9.58 — 2026-12-14

### Added

- **Hybrid 2.0.** Layer the synth with your own sample, a StinStudio instrument or one of 24 built-in textures. Play the recording straight or turn it into a cloud of grains, then shape both layers with the XY pad.
- **Plugin isolation.** Choose **Run in a separate process** for a troublesome plugin to help keep your session running if it crashes. StinStudio remembers the choice on this computer.
- **Night Tram** is the new demo song, with guitar and rock drums at 91 BPM. Both Night Tram and OBSIDIAN 2093 are under File → Open recent. Help → Guided start walks you through your first beat.

### Changed

- Vocal Leveler follows changes in singing volume more closely, including quiet entries after a pause. The Voice effect is now called Pitch & Formant.
- The Playlist, Channel Rack and Piano Roll redraw less during edits. The Channel Rack makes long instrument lists easier to browse on smaller screens.

### Fixed

- CLAP plugins could hang while loading in a separate process.
- Ducking and saturation now resume correctly after silence. Short Shift-drags and overlap indicators in the Playlist work more reliably.

- VST3 plugins built with DPF, such as the NULL JSFX collection, now show their own window and their parameters. They used to load with "No plugin window" and "No parameters".
- Waves plugins (WaveShell VST3) and JS_Inflator are found by the plugin scan again. They crashed only as the scanner closed, after reading them, and were blocked for it. If they are listed under Scan problems, click Retry beside them once.
- On Linux with an NVIDIA graphics card, the AppImage is smooth again. Its built-in web engine turned off graphics-card drawing on NVIDIA, so the interface ran slowly and used a full CPU core even when stopped. The .deb was not affected.

## 0.9.57 — 2026-12-13

### Added

- **Vocoder.** A new effect that makes a voice (or a drum loop) speak through a synth, choir pad or talkbox. It works straight away with its built-in carrier, which follows the song's key, or takes your own synth chords through a sidechain. Choose a zero-latency filterbank (8–32 bands) or a smooth LPC talkbox, and drag inside its display to shift the formant and tilt.
- **Transport from your MIDI controller.** File → MIDI mappings… → Transport lets you learn hardware buttons for Play/Stop, Record and Loop. The assignments work in every project, and ready-made profiles fill them in for the Nektar Impact LX+ and Korg nanoKONTROL2.
- **Cover art in MP3 exports.** Export → More → Cover image adds a JPEG or PNG front cover to the MP3 mix, shown by players, phones and file browsers. Each project remembers its own cover. From the command line: `render --out song.mp3 --cover art.jpg`.
- **Reorder mixer inserts.** Drag a Mixer strip by its name to move it, or press Alt+← / → (as in FL Studio); the strip menu also has Move left / Move right. Effects, sends and routing move with the insert, and each move is one undo step.
- **Default creator and license.** Tick "Use creator and license for new projects" in File → Project info, and every new project starts with them, so only the title is left to type.
- The Piano Roll's keys light up while you hold keys on your MIDI controller, even when recording is off.

### Changed

- Command line: `--track N` now counts tracks the way the Playlist names them, so `stinstudio import loop.wav --track 1` lands on Track 1 (it used to land on Track 2). This applies to `import`, `midi import`, `musicxml import`, `takes`, `comp` and `auto-add`; `--track 0` is now refused. Scripts that passed the old 0-based number need 1 added. `stinstudio context` lists each track's `number` next to its `index`; a clip's `track` in project JSON and in `apply` ops still counts from 0.

### Fixed

- On Linux, Windows plugins loaded through yabridge now take mouse clicks where the pointer is. Their editors used to react as if the pointer were lower by the height of the title bar, and further off after the window was moved.
- On Windows, playback no longer crackles when every CPU core is busy: the audio threads now run at the system's "Pro Audio" priority.
- On Linux, the AppImage is smooth again: it now draws the window on the graphics card instead of the CPU, as the .deb does.
- Large projects with many audio clips and long patterns update their track and pattern icons faster.

## 0.9.56 — 2026-12-12

### Fixed

- Retrying a blocked VST3 plugin now allows up to 60 seconds instead of 15, giving slow-loading plugins more time to respond. Regular scans retain the usual timeout.
- Plugin scan diagnostics now identify the last completed or attempted scanning stage when a worker crashes or times out, making compatibility problems easier to investigate.

## 0.9.55 — 2026-12-11

### Fixed

- VST3 instruments and effects that declare many audio buses are no longer rejected by the previous eight-bus limit. The main mono or stereo output remains the one routed to the mixer.

## 0.9.54 — 2026-12-11

### Added

- **Score view.** Switch the Piano Roll to musical notation with grand, treble or bass staves. Follow the notes during playback, click a notehead to select or audition it, and switch back to the roll to edit. The score is read-only.
- **Plugin scan diagnostics.** Settings → Plugins shows skipped VST3 and CLAP modules, explains why they were refused or blocked, and lets you retry an individual module.

### Changed

- Larger, easier-to-grab controls in instrument, sample and effect window headers.

### Fixed

- StinStudio starts on Windows without requiring the optional ONNX/DirectML libraries at launch; the installer includes the required Visual C++ runtime. Windows ASIO build and installation checks were improved.
- Stop releases held MIDI and computer-keyboard notes without cutting effect tails; a second Stop still silences the sound.
- Channel header controls no longer shift as volume readouts change length.
- Improved MusicXML import and export of tuplets, grace notes and pickup measures.

## 0.9.53 — 2026-12-10

### Added

- **Synth 2.0.** Explore new wavetables, expressive presets, stereo unison, textured noise, a tempo-synced arpeggiator and a redesigned synth interface with interactive filter and envelope controls.
- **CLAP plugins.** Add third-party CLAP instruments and effects on Windows, Linux and macOS, with plugin scanning, native editors, parameter automation and project state saving.
- **Bake sung lyrics.** Add lyrics to notes, install a voicebank from the Library and bake a pattern into a vocal audio clip while keeping the original notes editable.
- **Smarter track organization.** Track names and colors can follow their musical content, with take classification and improved channel splitting.

- **Plugin windows on macOS.** A VST3 instrument or effect with its own editor now opens it on a Mac too, under StinStudio's header with the channel's LED, PAN, VOL and mixer box, the gear for the parameter list, the pin and the close button. The windows float above StinStudio while it is the active app; pin one to keep it on top of other apps. With the typing piano on, the letter rows, Space and StinStudio's shortcuts keep working while a plugin window is in front (the keyboard button in the header gives every key to the plugin instead).

### Fixed

- Recorded MIDI takes once again follow the length of their notes.
- Improved handling of CLAP parameter rescans and voicebank archive paths.

## 0.9.52 — 2026-12-10

### Fixed

- **StinStudio starts on macOS again.** 0.9.51 quit right at launch ("wave-app quit unexpectedly", *Library missing: liblzma.5.dylib*) on Macs without Homebrew's `xz` package. The library is now built into the app, and every Mac release is checked so that it loads only libraries macOS itself provides.

## 0.9.51 — 2026-12-09

### Added

- **Make your first beat.** The first start opens a guided screen built from StinStudio's real editors: pick Trap or Lo-Fi, click in the drums the checklist asks for (the Channel Rack outlines the steps still to click), write the 808 and a melody in the Piano roll, arrange the song in the Playlist and export it. Every task is checked against the project, so undo or another way of doing it counts; each step has **Fill in for me** and **Skip**. While the guide is open, the melody snaps to the song's key and stays inside the loop; **Full studio** leaves at any time and keeps the project. **Help → Guided start…** reopens it.
- **Get free plugins.** **Help → Get free plugins…** (also in the effect picker and at the end of the plugin instruments in **+ Channel**) lists free VST3 instruments and effects with a screenshot, license, size, GitHub stars and whether the plugin passed StinStudio's plugin check on your system. **Install** downloads, verifies and installs the plugin and rescans, so it shows up right away; **Update** and **Remove** are there too. CLI: `stinstudio store`.
- **Clean up recording.** Right-click an audio clip (or use **Clean up…** in the Sample editor) to remove clicks, mains hum and background noise from a home take. It detects what the take needs, shows the noise floor, hum and clicks it found, lets you set the strength and A/B the original against the cleaned version before **Apply**. Speech uses a neural denoiser downloaded once. The take is replaced by a cleaned copy in one undo step; timing does not change.
- **MusicXML scores.** **File → Import → MusicXML file…** brings in a score from MuseScore, Sibelius or Finale as a pattern with a Keys channel per part (optionally with the score's key, meter and tempo). The Piano roll menu's **Export pattern as MusicXML…** writes a pattern as a piano score, ready to open in notation software.
- **Project info.** **File → Project info…** sets the song's title, creator and license. Video and MP3 exports carry them as tags, so an upload shows the song's name instead of the file's.
- **Drag a project into the window to open it.** Drop a shared project ZIP (from **File →
  Export → Project as ZIP…**) or a `.stinstudio` file on StinStudio. A ZIP unpacks into a new folder
  beside it and the project opens; nothing existing is overwritten. **File → Open…** takes
  ZIPs too.

### Changed

- **A shorter File menu.** **Import ›** and **Export ›** submenus hold the import and export commands, as in FL Studio. **New project…** is now **New from template…**, the demo project is at the bottom of **Open recent ›**, and **Get free plugins…** moved to **Help**.
- **Song Starter sounds better and keeps two genres.** **Trap** is a two-bar loop at 103 BPM in C minor with a layered snare and clap, hat rolls and an 808 that plays at an audible pitch; **Lo-Fi** has swung tape drums, FM electric piano chords and a warm bass. Pop, House and Ambient are gone.
- **Chords effect: name chords by the capo shape.** With a capo set, **Names → Capo shapes** shows the grip you finger (a Cm with a capo on fret 3 reads Am, "Sounds as Cm").
- **Replace shows the same short list as + Channel.** Right-click a channel → **Replace** now lists Synth, StinStudio Instruments, Hybrid, Music Box, Resonator, **Browse Samples…** and your plugin instruments with **Get free plugins…**, instead of every sample folder first and the plugins at the very bottom. To swap in a sample, drag it from the browser onto the channel.

### Fixed

- **Pitch Correct actually puts the notes on pitch.** The **Natural** preset (also what a new Pitch Correct and Auto vocal — singing start with) left about a third of an amateur singer's notes audibly flat or sharp; it now lands about twice as many, still keeping vibrato and slides. A note that sags or drifts while it is held is pulled back instead of being kept as if it were vibrato, the hard-tune effect no longer flips back and forth between two notes when the voice sits between them, and raspy or breathy sounds are corrected less, so they don't turn grainy. **Pop — hard** is tighter (Retune 10 ms).

## 0.9.50 — 2026-12-08

### Added

- **Chords**, a mixer effect for learning to play a song. While the song plays it shows the chord sounding now and the next one with a countdown in beats, each with the keys to press on a piano (root in the left hand, the chord in the right, moving as little as possible) and a guitar chord box. **Simple** shows only major and minor chords; **Capo** changes the guitar shapes to what you finger with a capo. It reads everything its insert plays: songs through the chord model, pattern notes exactly. On the Master it follows the whole song. CLI: `stinstudio chords --fx ID`.
- **Detached windows for a second monitor.** Right-click the title bar of the Channel Rack, Piano roll or Mixer and choose **Detached (own window)** to give it a window of its own, like FL Studio's Detached option. Move it to any screen; it reopens where you left it, also after a restart. The button in its title bar brings it back into the main window.
- **Resonator**, a new instrument (**+ Channel → Resonator**) that sounds like struck, plucked, bowed or dusted real objects: marimbas, bells, gongs, kalimbas, koto, cello swells, rain on glass. Nothing to download; every note is calculated as it plays.
- **Video export.** In **File → Export**, choose **Video** to render the song as a WebM or MP4 with spectrum bands, an oscilloscope and a progress line drawn from the mix, optional cover art behind them, in 16:9 1080p or 9:16 for Shorts and TikTok. The first video export downloads ffmpeg once if it is not installed.
- **German and Russian** interface languages (**Settings → Language**).

### Changed

- **Plugin faceplates.** Music Box, Resonator and Compressor now have their own look; the window bar, gestures and right-click menus stay the same as everywhere else.
- **Generate audio keeps working when you close its window.** The render or model download continues, the toolbar shows the job and how many takes are ready, and a click reopens the window with everything intact.
- **The Pitch Editor starts in the song key**, and the music dialog has **Set as song key** to make a detected key the project key in one step.

### Fixed

- **Loop edges land on bar lines.** A loop dragged a hair past a bar no longer plays the next bar's downbeat on every pass. Hold Alt to place it freely.
- **Muted channels' notes stay visible** in the Channel Rack instead of turning almost black.

## 0.9.49 — 2026-12-07

### Added

- **Song Starter.** **File → New project…** opens one dialog for every way to start: an empty project, five generated genres under **Factory templates** (lofi, pop, trap, house, ambient) and your own templates under **My templates**. A genre makes a playable sketch in one click: drums, bass, chords and a melody on real instruments, each on its own mixer insert, ready to edit.
- **Pump**, a tempo-synced ducking effect. Pick a curve, its length and depth, and Pump ducks the sound in time with the song. **Follow** makes it follow a kick instead: the notes played into the kick's insert (exact, ghost notes included) or its sound, with a threshold. **Split** ducks only the low end, so the top of a pad or a bass keeps its air.
- **Channel Rack loops like FL Studio.** The loop button in the Rack's title bar loops every channel with notes at the next bar after its last note; a looped row's end is a yellow line you drag to set its length. Each row can have its own step size (1/8, 1/8 triplet, 1/16, 1/16 triplet, 1/32) from its right-click menu.
- **Ctrl+F** opens the Library and puts the cursor in sample search.
- The Browser's **Audio** tab selects several sounds (**Ctrl+click**, **Shift+click**, **Ctrl+A**) and deletes them with **Delete**, together with the clips and sampler channels that play them, in one undo step. Dragging several sounds drops them on the Playlist one track each.
- **Hear a chord loop.** In **Detect tempo, key and chords…**, click **▶** next to a loop card to play it over and over: the song's own bars, the detected chords on the instrument picked for sending (or a piano), or both, with the sounding chord lit. Switching keeps the loop going; **Esc** stops. Click a single chord to hear it once. Nothing is added to the project until you send it.
- **Chord loops.** **Detect tempo, key and chords…** now lists the progressions the song repeats, for example the verse and the chorus, as cards. Each card shows the chords, how many times the loop repeats and where it plays. Each chord is the one most repetitions play, so a bar the detector misheard once is outvoted. Loops are read on the song's own bars even when the recording does not line up with the project's grid or its tempo drifts, and start on the key's root chord where they have one. **Send loop to piano roll** writes the loop once, into a pattern whose clip repeats it under the song.
- **Song sections.** Click **Sections** in the chords part of **Detect tempo, key and chords…** to see the song's intro, verse, chorus, bridge and other sections on the clip's timeline. Click a section to pick its bars. The chord loops are then found on the bars the song really plays and named after their section, for example **Verse** and **Chorus**. Sections use the all-in-one model (about 12 MB), downloaded once; audio not split into stems yet is split first. In the CLI: `stinstudio chords --clip ID --structure` and `stinstudio structure-model --install`.

### Changed

- **AI variations stay in the Generate window, with Replace, and work on patterns.** **Generate variation…** (now also in a pattern clip's menu) renders three variations of the range into the **Variation** tab, listed under the **Original** to compare one by one. **Replace** cuts the clip at the range and puts the chosen variation there as audio on the same track, into the same mixer insert, in one undo step. Variations no longer add takes to a comp, and generating no longer continues in the background after the window closes. CLI: `stinstudio variation` now replaces the range directly. Each take comes back at the loudness of the range it replaces, an empty prompt names the part's instrument (from track, clip or channel names, or a bass line by its low energy), and a take where the model dropped the part is rendered again up to twice.
- **Loop Sketchpad** and **Generate variation** are now one **Generate audio** window with two tabs: **New loop** makes takes from a description, **Variation** reworks part of an audio clip as a new take. Model downloads show their size and percentage and can be cancelled. The variation model list says what each model is good for and marks the recommended one (XL Turbo with a GPU, Turbo otherwise).
- Double-click a comp clip's name bar to open it in the sample editor, as with an audio clip. It shows the take heard where you clicked and has the clip's mute light, pan, volume, mixer insert and fades. **Whole take** plays the shown take over the whole clip, and **Flatten comp** turns the window into the full audio clip editor. Double-clicking the clip's body still shows the take lanes.
- Picking chords on the chord strip snaps to whole bars (hold **Alt** for beats). You can drag either edge of the pick and **Shift**+click to extend it. A picked part lists its chords with repeats folded instead of every chord.
- The **Detect tempo, key and chords…** dialog is redesigned. Tempo and key sit side by side with large readable results. Keys are spelled as they are written (Eb major, not D# major). Loop chords show their Roman numerals in the picked key. The timeline marks the song's form (where loop A, B… play). Click a letter there to pick that loop.
- A detected tempo a hair off a whole BPM, such as 99.97 for a song made at 100, is shown as that whole BPM when the beat grids would stay within a sixteenth of each other over the clip.
- **Master** masters less flat and with more impact. **Listen to the song** now sets a new **Punch** control that lifts the kick and snare on every hit: full on songs driven by drums, off for ballads and piano-and-voice songs. The glue only touches the loudest moments, so quiet parts stay quieter than the chorus. The clipper only joins in when the peaks need more than 4 dB of cutting. The tone EQ no longer brightens a mix whose tone already matches some genre of commercial master.

- The **Warp** editor shows each of its 16 slots as its shape and has Draw and Erase tools for drawing curves directly.
- Double-click a channel window's mixer box to show its insert in the docked Mixer: the window now moves out of the way instead of covering the strips it revealed.
- While a pattern loops, scrolling or zooming the Piano roll keeps it where you are editing; **Shift+0** centres the playhead once. **Ctrl+B** puts the repeat right after the selection, and **Ctrl+Shift+Left/Right** rotates notes by a grid step within their bars.

### Fixed

- Channel Rack knobs no longer jump towards their end when grabbed.
- Turning on a channel loop from a row's right-click menu works again in the desktop app.
- Undo after swapping a sample with a middle-click restores the previous sample.
- Submenus no longer close while you move the mouse diagonally towards them.
- Opening a project without its plugins lets you insert a fresh copy of the same plugin right away.
- A project saved after removing a sound that had a looped sampler channel opens again (it was refused as "not a StinStudio project").
- With **Sections** on, **Send loop to piano roll** makes a pattern exactly as long as the loop, so its repeats stay with the song instead of drifting a bar per pass. A single missed downbeat no longer hides a loop.
- Reopening **Detect tempo, key and chords…** while the sections analysis of the last opening is still stopping waits for it instead of reporting that one is already running.
- Stopping a chord loop, or playing another, stops the render of the previous one at once, so the next one starts without a wait.
- If **Replace** fails for a reason other than the clip having changed (a full disk, an edit still in progress), the rendered variations stay to try again.
- The trap genre in the Song Starter always has its clap channel.
- A generator in the Piano roll that writes past a Bar, Beat or Step loop grows the loop, so the new notes play.
- **− bar** works on a pattern whose channels use the loop button's automatic loops.
- In an odd meter (7/8) the short last cell of a triplet row no longer makes the pattern a bar longer.
- **Ctrl+F** inside the Notebook or a rename field no longer jumps to sample search.

## 0.9.48 — 2026-12-04

### Added

- **Hardware MIDI output.** Right-click a Channel Rack instrument and choose **Output over MIDI** to play an external synth. Enable clock for a port in MIDI settings to sync a drum machine or sequencer to the transport.
- **Tempo-synced LFOs.** Right-click an automatable control and choose **Create LFO automation…** to draw an editable repeating curve. In the Piano roll, **Alt+O** applies a shape to note velocity, pan or fine pitch.
- **Loop Sketchpad.** At the bottom of the Library, describe a part and generate three takes at your project's tempo. Audition them against the song, adjust the loop start, and place the take you want. Generation runs on your CPU after an optional 2.57 GB model download. Supports 1–8 whole bars in constant 4/4 at 30–300 BPM.

### Changed

- Individual recordings used by **StinStudio Instruments** now sit in a collapsed **Instrument samples** section. Expand it to browse the recordings or include them in sample searches.

### Fixed

- TAP tempo works when an audio clip reaches the end of the Playlist.
- Resizing the Mixer across the routing-lane threshold keeps the channel strips mounted.
- MIDI ports used only for notes leave external sequencers running independently when you stop StinStudio. Dense passages reserve space for note releases, and a full MIDI queue retries transport messages.

## 0.9.47 — 2026-12-04

### Added

- **MIDI files in the Piano roll**, as in FL Studio. The Piano roll's new **MIDI** menu imports
  a .mid file into the channel it edits (pick one part, replace or add) and exports that channel,
  or the whole pattern, as a MIDI file. Dropping a .mid onto the Piano roll or a Channel Rack row
  puts its notes into that channel instead of making a new piano channel.
- **Type the tempo**: double-click the BPM readout and enter a value with up to two decimals
  (a comma works too); Enter confirms, Esc cancels, Ctrl+Z undoes it.
- **Metronome sounds**: right-click the metronome button and pick **Classic**, **Wood** or
  **Soft pulse**. The count-in uses it too, and it is remembered for the next start.
- **MIDI keyboard velocity curve**: File → Settings… → MIDI has a curve from Hard to Soft and an
  output range, with a live graph of the last key you played. For keyboards where you have to
  hit hard before a note sounds loud.
- **The toolbar's MIDI button shows what you play**: the key name, the chord (in green), or the
  lowest key and how many more.
- **Pattern recording like FL Studio**: the 1 BAR count-in works in PAT mode, notes appear in
  the Piano roll while you play, and the pattern grows past its end instead of looping back over
  bar 1.
- **Loop takes keep handles**: each loop-recorded take keeps up to a second of audio before and
  after its pass, so a late phrase ending is not cut off. Shift+drag a take lane (or use the Slip
  tool) to slide one take's audio; Ctrl+Shift+drag slides every take of the comp.
- **Quantize audio to the grid**: drag a warp marker onto the Playlist grid (Alt places it by
  ear), or use **Quantize audio to grid** in an audio clip's menu. Small timing fixes on vocals
  stay free of clicks and keep their natural texture.
- **Faster effect picker**: **Suggested** shows the six effects this insert most likely needs
  next, from the kind of sound it carries and what you usually add (Enter or Alt+1…6 adds,
  right-click pins). Search finds effects, plugins and presets, also by the names of well-known
  plugins (*ott*, *pro-q*, *gross beat*) and despite typos.

### Changed

- **The Playlist tempo lane is hidden** until you want it: View → Tempo lane, right-click the
  ruler, or Settings → Look. A song with tempo changes always shows it.
- **The status line gets its whole width**; the tool hint left the toolbar (each tool still
  explains itself on hover).
- **The stretch handle in the Piano roll** appears only for notes you selected, not next to
  every note you draw.
- **Quick visual feedback** while reordering tracks, effects, tabs and rack channels, cutting
  clips and placing points.
- **TAP stays under the mouse** whatever the tempo's number of digits.

### Fixed

- **A project that closes StinStudio while opening is no longer reopened at every start.** The next
  start offers it back: **Open without plugins** (each plugin waits for **Load anyway**, so you
  can find the one that crashes), **Open with plugins**, or **Not now**.
- **A plugin you loaded anyway that crashed StinStudio** is not loaded again at the next start: its
  slot is bypassed and says why.
- **Unplugging or switching an audio device no longer freezes the app.** A lost output is
  reopened once it settles, a lost microphone stops the recording but playback goes on, and
  changing only the input keeps the song playing.

## 0.9.46 — 2026-12-03

### Added

- **Global MIDI links** (FL Studio's global links): bind a controller once, keep it in every
  project. Right-click the master strip's fader, pan, EQ or width knob — or a Channel Rack
  channel's volume or pan — and pick **Link to controller (all projects)**. Master knobs drive
  the master strip of whatever project is open; a channel knob follows the channel the rack
  selects. The project's own link on the same CC wins while it exists, and the mappings dialog
  (Ctrl+Alt+M) lists the app-wide links in an **All projects** group, marking the ones a
  project currently shadows. Saved with the app's settings, not with the song.
- **Fine pitch for single notes** in the Piano roll, as in FL Studio. The lane under the notes
  has a third target, **Fine**: drag a note's bar up or down to detune it by up to an octave
  (10-cent steps, Ctrl for single cents). StinStudio's own instruments play it; a VST3 plugin is
  sent it as the note's tuning, which not every plugin follows.
- **Stretch handle in the Piano roll**, as in FL Studio. Select notes and drag the double arrow
  that appears right of them: their starts and lengths scale together. It lands on the grid; Alt places it
  freely.
- **Slip tool in the Playlist (S)**, as in FL Studio. Drag sideways on an audio, pattern or
  comp clip to slide what it plays inside its edges: the clip stays where it is on the timeline.
  It follows the snap (Alt places freely), stops at the start and end of the content, slips a
  whole selection together, and Esc cancels.
- **Routing cables in the docked Mixer.** A compact cable lane sits under the strips of the
  docked and floating Mixer, so sends can be dragged out without maximizing it; the **Cables**
  chip in its title bar hides the lane when the strips need the room. Sidechains are drawn as
  **SC**, their tooltip names the listening effect, and right-click → **Remove sidechain** works
  docked too.
- **Channel Rack: an Icons switch.** Right-click the rack's title bar (or View → Channel rack)
  and turn off **Icons**: names take the room and are centred. Remembered for the next start.
- **Automation clips are quicker to edit.** Right-click empty space in an envelope to add a
  point (hold and drag to place it), right-click a point to delete it, Shift + right-click for
  its exact value and curve. A **×** at the end of the clip's name bar removes the clip.

### Changed

- **Mute and solo lights work the same in the Playlist, Mixer and Channel Rack.** Green is on,
  amber with a ring is solo, dim red is muted by you, grey is silent because something else is
  soloed. Right-click a light to solo it alone, click another to add it; ending the solo keeps
  the mutes you set.
- **Any mixer insert can leave the Master**, as in FL Studio, not only one that sends
  elsewhere. The maximized Mixer always shows the routing cables, and instead of an **M** under
  every strip the selected insert shows its cable into the Master: click it → **Disconnect from
  the Master**, or drag a strip's dot onto the Master to route it back. An insert heard nowhere
  has a red dot.
- **Channel names in the rack get the room**: the VST3 / INST badges are gone (the icon says
  what a channel is); a plugin that failed to load keeps its red **!**.
- **Alt+Up / Alt+Down move the selected rack channel** whenever the Channel Rack is on screen,
  not only while it has the keyboard focus.
- **Smoother editing in large projects**: dragging many notes in the Piano roll and moving a
  clip in the Playlist redraw several times faster.
- **Linux: less input lag** on WebKitGTK 2.52 and newer, without the Playlist zoom drawing
  out of step.

- **Ctrl + right-drag zooms to exactly what you marked** in the Playlist. The box locks to
  whole tracks while you mark, and on release the marked time and tracks fill the view.
  Ctrl + right-click goes back, track heights included.
- **Finer free positioning with Alt**: clips, edges and slips in the Playlist land on 1/256 of
  a beat (was 1/64), notes in the Piano roll too (was 1/128). The shortest clip a trim leaves
  is half as long.
- **Slice has a scissors icon**, as has Chop in the Piano roll's Tools menu.
- **The pointer stays on the control while you drag it**, as in FL Studio. It hides while you
  drag a mixer fader, an EQ point or EQ fader, a send level or a number field, also with Ctrl or
  Shift for fine steps, and comes back on the control when you let go. Knobs already did this.
- **Mixer meters: left and right sit together in one thin frame**, the same width on every
  track and a little wider. The dB numbers moved from the fader to the meter, where they show
  the level: always on the Master, on other tracks under the pointer.
- **Choose what the mixer tracks show.** Right-click the Mixer's title bar, or a track →
  **Mixer layout**: effects on tracks (off: effects only in the list beside the tracks, and the
  faders and meters use the whole height), EQ on tracks, pan and stereo values, volume in dB,
  and the maximized Mixer's routing cables.
- **The track EQ starts folded and off the tracks.** Click its header under the effect list to
  open it; switch **EQ on tracks** on for the curve on every track. It also stays under a short
  effect list in a lower Mixer instead of disappearing early.
- **Strum keeps the chord's end.** Delayed notes now get shorter instead of ending later
  (FL Studio's Preserve end), so a strummed chord no longer runs into the next one. Untick
  **Keep note ends** in Tools → Strum for the old behaviour.
- **The lane under the Piano roll changes one note at a time.** A press takes only the nearest
  bar, so the close bars of a strummed chord no longer move together. Drag the lane's top edge
  to make it taller.

### Fixed

- **Double-click resets knobs again** (channel volume and pan, the sampler's pitch, Main volume,
  the Mixer's pan and width). A quick nudge still only nudges.
- **Play starts at once again.** With a long look-ahead effect in the mix, Play could light up
  while the position stayed put and nothing played for seconds, on every later Play until a
  restart.
- **A VST3 instrument plays from its own window** before the first note from StinStudio (Vital's
  on-screen keyboard was silent).
- **The root-note knob of a plugin or Music Box window sits in the title bar** with pan and
  volume. It was a larger knob that hung below the bar.
- **Linux: knobs are dragged with a visible pointer.** Dragging a knob could freeze the app on
  Linux. Hiding and holding the pointer is the suspected cause, so it is off there for now: the
  pointer shows and moves with the drag.

## 0.9.45 — 2026-12-02

### Added

- **VST3 plugins on Apple Silicon Macs.** Scan the standard or your own VST3 folders from
  File → Settings… → Plugins, play instruments in the Channel Rack and put effects on the
  mixer. Plugins need an arm64 or Universal build; their parameters use StinStudio's controls
  (the plugins' own editor windows don't open on a Mac yet).
- **Mapping formulas for MIDI links**, as in FL Studio. The curve button on each row of
  File → <strong>MIDI mappings…</strong> picks **Default, Inverted, Log scale, Inverted log
  scale, Switch, Steppy, First half** or **Last half**, and a **smoothing** time (0–2000 ms)
  makes the control glide to the controller's position.
- **The song's key in the Piano roll.** Rows outside the key are clearly shaded and the key's
  notes are lettered on the keyboard. Turn it off under File → Settings… → Look →
  **Highlight the key in the Piano roll**.

### Changed

- **Your sample folders browse as a tree**, as in FL Studio. A folder's sub-folders open level
  by level instead of as one long list of paths, in name order, with every folder's count
  including what is inside it.
- **A sample folder lists up to 50,000 files** (was 5,000), so large libraries show in full.
- **Silent Channel Rack steps**, as in FL Studio: lighting a step no longer plays the channel.
  Note preview (Settings → General) covers the Piano roll, the rack's key lane and presets.
- **A shorter + Channel menu.** The Synthesizer, StinStudio Instruments, Hybrid and Music Box have
  their own rows, every scanned VST3 instrument is listed directly, and **Browse Samples…**
  opens the Browser's Library.
- **Automation clips behave like other clips:** right-click off a point deletes the clip,
  double-click adds a point, and right-click on a point opens its menu.
- **Piano roll notes land on the nearest grid line** to the click, not the line before it, and
  a click on an existing note picks it up instead of stacking a second one.

### Fixed

- **Knobs no longer jump to 0 or full on a tiny drag** (Windows).
- **The song key picker opens above a floating Piano roll** instead of behind it.
- **A project with no key** no longer shades the Piano roll as if it were in C major.
- **The Piano roll repaints when you switch the theme.**

## 0.9.44 — 2026-12-02

### Added

- **An EQ and filter on every mixer track**, as in FL Studio's mixer. Each insert has a low
  shelf, a mid bell and a high shelf (±18 dB), plus a high-pass and a low-pass at 12, 24 or
  48 dB/oct. Edit it under the selected insert's effects as one graph: drag **L / M / H** for
  frequency and gain, drag **HP / LP** sideways (to the edge turns it off). Each strip shows the
  curve; click it to open the editor. Every point can be automated and MIDI-learned.
- **Mixer track widths:** right-click the Mixer's title bar for **Compact**, **Normal** or
  **Wide**. Wide strips add LO / MID / HI / HP / LP knobs.
- **Manage your MIDI links in one list.** File → <strong>MIDI mappings…</strong> (or
  <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>M</kbd>) shows every hardware link of the project: narrow a
  link's **Min/Max** range in controller numbers, **⇄** makes a knob work backwards (rising =
  falling), **On/Off** parks a link without deleting it, and **×** removes it. Every edit is one
  undo step, and a re-armed link picks up from the hardware's position — no jumps.
- **Find where a link's control lives.** The list's **◎** button opens the control's window if
  needed and pulses the control itself — no more hunting for the fader a row drives.
- **Polarity and Swap left and right on Playlist clips**, as on samplers. They apply to every
  clip of the sample, like Reverse.
- **The key of a sample** shows beside the root note when the library knows it (*in G minor*);
  click it to make that key the root.
- **A keyboard for the Synth and the hybrid.** The keyboard button in an instrument's title bar
  shows or hides it for every instrument window (hidden by default).

### Changed

- **One sample window for clips and samplers.** A Playlist clip's window and a sampler's share
  their layout: a light to mute, the same **Length** menu, a **Fades** row with Fade in and
  Fade out knobs, and on a sampler an **Envelope** switch. How a held key plays is one line
  (**Plays**: Once, Loop, Back and forth). **Play from notes** makes a sampler of a clip.
- **Quick buttons that undo themselves.** **No clicks** is a toggle now, and **Fit to …** names
  the length nearest to the sample (*Fit to 4 bars*), so it always works; click it again for
  the sample's own length.
- **Functions behind a gear.** The Synth, StinStudio Instruments, the Music Box and a plugin's
  settings window show Functions from a gear at the left of the title bar instead of a tab bar.
  A plugin's and a Music Box's window has a **Root** knob beside its levels.
- **The mixer light replaces M / S**: click = off / on; right-click, middle click or Ctrl+click =
  solo; again = everything back on. Clicking a dark light during a solo adds that track to it.
- **0 dB on every meter**, with red above it, and wider meters. A short docked mixer shows only
  what fits: at its shortest, names, meters and faders.
- **Shorter context menus.** Rename from the pencil by a Playlist track's, a channel's or a
  clip's name; Fill every 2 / 4 / 8 steps and Split **Here** / **At playhead** are one row each.
- **Pitch Correct** is only in the Pitch editor now (it was a shortcut that added a mixer effect).

### Fixed

- **No console window flashes** at Windows startup while StinStudio checks for running sessions.

## 0.9.43 — 2026-12-02

### Fixed

- **Updates no longer fail when the connection drops.** If the download of a new version is
  interrupted, StinStudio waits a moment and continues where it stopped, and **Try again**
  continues too instead of starting over.

## 0.9.42 — 2026-12-02

### Added

- **Channel settings like FL Studio, for every channel.** Every channel window, and a plugin's
  own window, has one header with the channel's light (click = mute, right-click = solo), **PAN**,
  **VOL** and the mixer box. The **gear** in a plugin's window switches to StinStudio's settings in
  the same place; **Plugin** switches back.
- **Functions for every channel, plugins included:** a key range, **One note at a time** with
  **Glide**, an **Arpeggiator** (up, down, up-down, random), **Repeat notes** (echo), **Swing**
  and **Stops other sounds**. Quick setups: Slide bass, Arp up, Echo 1/8, Shuffle. They work in
  song and pattern playback, in export and on notes you play live.
- **A deeper Sampler.** Quick fixes over the waveform (Trim silence, No clicks, Make it loud,
  Fit to 1 bar), **Once / Loop while held / Back and forth**, a **Length** in beats or bars with
  **Keep its pitch**, and a **Shape** page with Volume, Filter, Pitch and Pan rows, each with its
  own envelope (**Move**) and tempo-synced LFO (**Wobble**), plus quick sounds such as Pluck,
  Swell, Vibrato and Wobble. The **Slice** page cuts at hits, beats or equal parts, with a pad
  per slice.
- **Automate plugin instruments.** Right-click a parameter of Serum, Vital or any VST3
  instrument in its parameter list → **Automate on the playlist** or **Learn MIDI CC…**, as for
  plugin effects.
- **Automate the Channel Rack's volume and pan knobs and the mixer's stereo width** from their
  right-click menu, with MIDI learn too.

### Changed

- **Sharp waveforms everywhere.** The Playlist, the Browser's Audio tab and the Sampler's slice
  view draw audio at full screen resolution, with detail from the actual samples when you zoom
  in, instead of a blocky outline.
- **Plugin icons:** a circle is an instrument and a square an effect, the same in every list,
  menu and the mixer.
- **The gear in an effect plugin's window** opens its parameter list in place of the plugin's
  window, which used to cover it; **Show plugin window** brings the plugin back.
- **The mixer box shows only the insert number** (M for the Master) everywhere, including the
  Playlist track header.

## 0.9.41 — 2026-12-01

### Added

- **Typing piano in the song's scale (FL Studio's scale layouts).** Right-click **Typing piano**
  → **Song scale**: every key of the computer keyboard plays a note of the song key's scale, each
  letter row climbing the scale from its root an octave above the row below, so nothing outside
  the scale can sound. It follows the song key; **Piano layout** brings every note back.
- **More scales for the song key.** Besides Major, Minor and the pentatonics, the key picker
  now offers Harmonic minor and Blues, and under **More scales** Dorian, Phrygian, Phrygian
  dominant, Lydian and Mixolydian. The Piano roll highlights them, scale-aware note tools and
  Pitch Correct follow them, and `stinstudio key A harmonic minor` sets one from the command line.
- **Quick mute by sweeping (FL Studio).** Double right-click empty space in the Piano roll or
  the Playlist, keep the second click held and drag: every note or clip you cross is muted,
  as one undo step. If the first one you cross is muted already, the sweep unmutes instead.
  A right-click on a note or clip still deletes it, and right-drag still deletes everything
  it crosses.
- **Muted notes in the Piano roll.** A muted note stays in the pattern, drawn dark, but does
  not play and is left out of MIDI export. **Alt+M** mutes the selected notes (or unmutes
  them when they are all muted), **Alt+Shift+M** unmutes them.
- **Help → About StinStudio.** Shows the version you are running, when it was released, your
  system and the licence, with links to the user guide, this version's release notes and the
  source code on GitHub.
  **Copy version info** puts the version, release date and system on the clipboard for a bug
  report.
- **The key badge notices when the song changes key.** A moment after each edit, StinStudio
  listens to the melodic notes on the Playlist and the audio clips. When the song clearly
  sounds in another key than the one set (or none is set), a blue arrow appears on the key
  badge; the picker says **Sounds like A minor** with **Use** and **Keep**. Nothing changes
  until you choose, and a kept key is not suggested again. `stinstudio key` prints the same analysis.
- **Loops that fit the song.** The Library now knows which samples are loops and which are
  one-shots, and a loop's tempo and key — read from the file name (`Drums_124_Am.wav`) or found
  by listening in the background, with results cached until a file changes. Under the search, **Loops** and
  **One-shots** show only those, and **Fits** keeps the loops within 5 % of the song tempo (half
  and double time too) in the song's key or its relative (including keyless loops). A loop of known tempo dragged from the Library into a single-tempo song now
  plays at the song tempo: stretched with its pitch kept, exactly its bars long, and following
  later tempo changes. Right-click an analysed sample → **Find similar** lists up to 30 that sound most
  like it.
- **Piano roll on double-click (option).** Turn on **Settings → Editing → Piano roll on
  double-click** and double-clicking a pattern clip in the Playlist opens the **Piano roll**
  on its channel — when the pattern plays through a single channel, as with a melody or a
  bassline. Patterns on several channels (or empty ones) still open the Channel Rack. Off by
  default; the Channel Rack stays the double-click result everywhere otherwise.
- **MIDI learn.** Right-click any automatable parameter — a mixer fader, an effect knob, a
  hosted plugin parameter — and pick **Learn MIDI CC…**, then move a knob or slider on your
  MIDI controller: the binding is saved with the project. A bound control takes over only
  once the knob crosses the parameter's value (FL Studio's pickup), so linking never jumps
  the mix, and values glide in smoothly. The control on screen follows the controller, the
  value is saved and exported, and each controller move is one undo step. While an automation clip drives the parameter the
  envelope wins. The parameter's menu shows the bound CC number with a **Remove MIDI link**
  item. See the guide's MIDI page.

- **Export tail that ends when the sound does.** The export dialog's **Tail** is now **Cut**,
  **Auto** or **Wrap** (FL Studio's Cut, Leave and Wrap remainder). **Auto**, the new default,
  keeps rendering after the end until the last reverb or delay has died away, then stops on
  the last audible sample, up to 30 seconds; stems each ring out as long as they are audible.
  `stinstudio render --tail auto` does the same from the command line.
- **Sampler from a clip plays exactly what the clip plays.** **Add as sampler channel** on an
  audio clip, or dragging the clip onto the Channel Rack, makes a sampler of the part of the
  recording the clip plays, with its pitch, stretch, warp markers, reverse, fades, gain and
  pan, instead of the whole file. One undo step.
- **Middle-click a sample into a Sampler (FL Studio).** In the Browser, middle-click a sample
  to load it into the open Sampler window, else into the selected Sampler channel; the
  channel keeps its root key, envelope and routing. Library rows also get **Send to selected
  sampler**. Samples you only auditioned this way leave the project again when the next one
  replaces them.
- **Shift+drag draws a note to length (FL Studio).** In the Piano roll, Shift+drag on empty
  grid draws a new note whose end follows the pointer; the length becomes the one the next
  click writes. **Ctrl+Shift+drag** now adds a box to the selection.
- **New channels get their own mixer insert (option).** Turn on **Settings → Editing → Route
  new channels to a free mixer insert** and every new channel (sampler, synth, plugin,
  instrument, MIDI import) is routed to a free insert named and coloured after it, in the same
  undo step.
- **Installed plugins and VST3 folders in Settings.** **File → Settings… → Plugins** lists and
  searches your installed plugins, and **VST3 search folders** adds a nonstandard location.
- **Hear synth presets as short phrases.** With **Note preview** on and playback stopped,
  picking a preset in the synth's preset browser plays a short phrase suited to it (a held
  chord for a pad, a low riff for a bass) instead of a single note.

### Changed

- **Clip edges stick to their neighbours.** Moving or trimming a Playlist clip, an edge that
  comes within a few pixels of another clip's edge snaps exactly onto it, between grid lines
  too, so phrases butt together without a micro-gap. Alt turns it off with the grid.
- **Automation clips land next to their track.** **Automate** on a control puts the new clip on
  a lane right below the Playlist track the control belongs to, named after it ("Hats · Pan").
- **Cuts don't click.** Wherever a clip starts or ends inside its audio (after a cut or trim),
  playback fades it over 4 ms. The two halves of a split still play exactly like the original.
- **Moving a warp marker keeps the clip sounding right.** The clip keeps playing its last
  render while the new one is prepared, then crossfades into it, instead of briefly playing
  slower and lower.
- **A simpler export dialog.** One column with Pattern / Song / Selection on top, one quality
  slider for the format and a preview of the range you are exporting.
- **Simpler Settings.** One flat page per section with plain switches, section icons and
  language flags; the transport clock format is now a setting.
- **The effect picker forgives typos.** "kompresr" still finds the Compressor, and search
  ignores accents.
- **Typing piano and Space work inside plugin windows (Windows).** While a plugin editor has
  focus, the computer keyboard still plays notes and Space still starts and stops; the editor
  header can hand the keyboard to the plugin when you need to type into it.
- **The Channel Rack fits the pattern.** A two-bar pattern opens a window two bars wide; drag it
  wider to see the greyed steps past the end. The select light is now a small arrow.
- **Fast right-drag deletes everything it crosses** in the Piano roll and Playlist, not only
  what was under the reported pointer positions.
- **The docked Mixer keeps Master pinned** at the left while the inserts scroll, and the wheel
  over a channel's insert box now goes up with the wheel, as in FL Studio. The Mixer scrolls to
  the insert you pick.
- **Hints off** in Settings also hides the status lines of the Channel Rack and Piano roll.
- A brand-new look for the online user guide.
- **Share projects with muted notes or the new scales only with 0.9.41 or newer.** An older
  version plays muted notes and reads the new scales as chromatic.

## 0.9.40 — 2026-12-01

### Added

- **Warp markers: put single hits on the beat.** Right-click an audio clip and choose **Pin
  markers at transients** (or **Add warp marker here**), then drag a marker's triangle onto the
  grid: the audio around it speeds up or slows down to fit, keeping its pitch. Double-click a
  marker to remove it. Fix a rushed snare or a late vocal word without cutting the clip.
- **Hybrid: a recorded instrument and the synth as one sound.** A new instrument that plays the
  recordings of a StinStudio Instruments instrument together with the synth's oscillators, through
  one filter, one envelope and the synth's effects. 13 presets for bells, keys, plucks, flutes
  and pads, such as Glass Bell, Tape Piano, Kalimba Sky and Lo-Fi Flute; pick another instrument
  in the **Sample layer** strip to keep a sound's shape and change what it is made of. Add it
  from **+ Channel → Hybrid**.
- **Six new instruments in StinStudio Instruments.** **Flute** (sustain, vibrato and staccato; short
  notes play staccato by themselves), **Kalimba**, **Marimba**, **Glockenspiel**, **Tubular Bells**
  and an **FM Electric Piano**, the glassy digital piano of 80s ballads and R&B. All are free
  recordings in the public domain; download each from its card in the instrument library, where
  the flute sits under the new **Winds** filter.
- **Bloom: turn recorded chords into something new.** A new effect with three stages: **Grains**
  (tiny pieces of the last 4 seconds, shifted, reversed and scattered), **Resonate** (tuned
  strings that ring along with your chords, in the song's key) and **Shimmer** (echoes that climb
  in pitch). 23 presets, from Velvet cloud and Glass cathedral to Bells, Scale arpeggio and
  Breathing pad. Shape any preset with the **Motion · Density** pad and the **Pitch** and
  **Space** ribbons; a tempo-synced **Pulse** can sweep the filter, pump the level, gate the
  grains or play a melody in the scale. Presets stay level-matched and Bloom adds no latency.
- **FLAC export.** Pick **FLAC** in the export dialog (or write a `.flac` file from the CLI):
  lossless and far smaller than WAV, in 16- or 24-bit, the format distributors and streaming
  platforms ask for. Stems export to FLAC too.
- **Project templates.** **File → Save as template…** keeps the whole project under a name;
  **File → New from template** reopens one as a fresh unnamed project, so a starting point is
  one click away.
- **Favourite samples.** Right-click a sample in the Library to star it; favourites get their
  own list at the top of the browser, and starred rows show a star.
- **RMS on the mixer meters.** Every strip now shows the loudness (RMS) as a dimmer body under
  the bright peaks, so a snare and a pad at the same peak are no longer the same picture.

### Changed

- **More like FL Studio.** Press and drag a channel's mixer box up or down to pick its insert.
  An instrument you add from **+ Channel** opens its window straight away. The typing keyboard
  comes back on or off as you left it, with its octave. The mouse wheel over the Mixer scrolls
  the strips sideways. A select light on each channel selects it without opening its window,
  and right-clicking a mini piano roll opens the Piano roll. A **Piano roll** button sits in the
  toolbar, and clicking the position clock switches it to minutes:seconds.
- **The synth window fits on a laptop screen.** The amp envelope and the channel's Volume, Pan
  and Root knobs are no longer cut off at the bottom; on a very short screen the window scrolls.
- **Short samples draw in full detail** in the sampler's waveform.
- **Settings → hide the Ask ChatGPT button** (F1 and Help still open it).

### Fixed

- **Sampled instruments play on the beat.** The Kalimba sounded a tenth of a second late, the
  Concert Harp up to 70 ms, the Grand Piano up to 36 ms and the Flute, Upright Piano, Marimba, Glockenspiel and Vibraphone a
  few milliseconds, because their recordings begin with silence. Every note now starts at its
  attack.
- The interface scale you chose is applied when StinStudio starts (it stayed at 100%).
- A tempo change that would stretch part of a warped clip too far is refused with a message,
  instead of leaving the clip playing unwarped and impossible to edit.
- The RMS part of the mixer meters reads correctly while the transport is stopped (playing a
  keyboard or monitoring an input read about 5 dB low).
- Bloom no longer risks a dropout when a track goes quiet at high sample rates, and keeps its
  level matching after a pause instead of starting the next chord too loud or too quiet.

## 0.9.39 — 2026-11-29

### Added

- **Analog warmth in the synth.** Pick a **Filter model** next to the filter types: **Clean**,
  **Ladder** (warm, saturating), **Cascade** (smooth, keeps the bass under resonance) or
  **Bite** (screaming, growling resonance). The new **Analog** card adds **Drift** (each voice
  wanders slightly in pitch and cutoff) and **Variance** (every note gets its own slightly
  different voice), and an **HPF** knob trims the low end. Exports sound the same as playback,
  and existing projects and presets sound unchanged.
- **Synth preset browser.** Click the preset name to search by name, type or filter model,
  filter by category, keep favourites, and step with the up and down arrows while each preset
  plays a preview note. 20 new analog presets, from Snarl Bass to Silk Pad and Ice Arp.
- **Chorus types** on the synth's FX tab: Classic, Juno and Ensemble.

### Changed

- **Knobs work like FL Studio.** Drag up or down from where the knob is; hold **Ctrl** or
  **Shift** for fine moves. The pointer stays put while you drag, so a long drag never stops
  at the screen edge. **Alt+click** or a middle click resets; a double click no longer does.
- **Channel lights in the Channel Rack.** Each channel has a green light that is lit while it
  plays. Click it to turn the channel off or on; right-click or **Ctrl+click** to solo it, and
  do it again to bring every channel back.
- **EQ bands at the edges** of the graph are drawn whole and easy to grab.

### Fixed

- Patina's crackle, hiss and hum fade out when you stop playback instead of running on.
- With a context menu open, right-clicking something else opens its menu straight away.

## 0.9.38 — 2026-11-28

### Added

- **Recent drafts.** Find your last three unnamed sketches in **File → Open recent**. Each
  entry shows when you left the sketch, its tempo and track count. Reopen one to keep working.
- **Recent samples and Collapse all.** Library remembers up to 30 samples you added to a
  project. Click the double arrow beside search to clear the query and collapse all sections.
- **Fit View in the Playlist and Piano roll.** Click the four-corner button or press
  **Shift+4** to fit the full song in the Playlist or the full pattern and its note range in
  the Piano roll. Both views have wider vertical zoom scrollbars.
- **Follow project tempo for audio clips.** Turn it on in the Sample editor to keep an audio
  clip the same length in beats when you change the project BPM. Turn it off to keep the clip
  the same length in seconds. Both settings keep the same part of the source audio.

### Changed

- **Easier editing.** The body of a Playlist clip has wider grips for trimming. Knobs respond
  to horizontal drags, and **Ctrl+A** (**Cmd+A** on macOS) selects the current channel's notes
  in the Piano roll.
- **Less redraw work while editing.** Moving a Playlist clip of the current pattern keeps
  the docked Piano roll steady. Repeating the same note selection leaves its canvas unchanged.
- The website links directly to the latest Windows and macOS installers when available.

### Fixed

- **Windows recording with WASAPI.** Capture has more headroom. When the driver reports the
  timing of dropped input, StinStudio keeps the gap in the take so later audio stays in time
  and softens clicks at its edges. Driver-reported gaps count under **Input dropouts**.
- A failed project switch preserves saved drafts, and selecting an already open draft
  preserves its undo history.
- StinStudio refuses a tempo change that would extend an audio clip beyond the Playlist.
- The Library arrow keys follow the selected row when the same sample also appears in Recent.

## 0.9.37 — 2026-11-27

### Added

- **Time signatures that change during the song.** Right-click the timeline → **Add time
  signature…** and type the meter (3/4, 7/8, 6/8, 5/4…); it shows as a small chip on the ruler.
  Drag the chip to move the change, double-click it to remove it, right-click to retype it. The
  bar lines and numbers, Snap: bar, the bar:beat:16th readouts, pattern lengths and the
  generators all follow the meter where they are, and the metronome and count-in accent the first
  beat of every bar, even a 7/8 bar that starts between beats. Every edit is one undo step.
- **Tempo changes on the Playlist.** A thin tempo lane above the ruler draws the song's tempo as a
  line you edit directly: double-click to add a point and drag it (Shift keeps the tempo, Ctrl
  keeps the position, Alt skips the snap), right-click a point to type a value or make it **glide
  to the next point** for a gradual speed-up or slow-down, double-click a point to delete it. While
  the song plays, the toolbar shows the tempo at the playhead.
- **MIDI files keep their tempo and meter changes.** Importing a MIDI file with *Use the file’s time*
  checked brings every tempo change and time signature along, placed where the notes land; a file
  that starts in 7/8 or 3/4 is no longer forced onto 4/4. Exporting writes the song's tempo
  changes (gliding ones in steps of one beat, with the same timing you hear) and its time
  signatures, so another DAW opens the song in time.
- **Patina, the lo-fi character effect announced with 0.9.36, is now in the app** (it missed
  that build). Vinyl, cassette and tape noise, wow and flutter, drive, bit and sample-rate
  reduction and tape wear in one window, with one Magnitude knob and 16 presets. In the effect
  picker under Tone, or search "lo-fi" or "vinyl".
- **Pop/rock drums and more loops in the Standard library:** 79 acoustic one-shots (kicks,
  snares and a cross stick, closed and open hats, crashes, rides and toms), 15 percussion loops
  in a new **Perc Loops** group (shakers, tambourine, bongos, djembe) and 9 melodic loops (piano,
  plucks, synth chords, guitar, keys). All CC0, free to use in anything you release.
- **Help → User guide** opens the online guide (English or Polish), and **Ask ChatGPT** now
  points it at the guide instead of the source code, so its answers describe what you see.

### Changed

- **Share projects with tempo or meter changes only with 0.9.37 or newer.** Opening such a
  project in 0.9.36 or older and saving it there drops the changes. From this version on, a
  project saved by a newer StinStudio opens with a warning that saving may lose what this version
  does not know.

### Fixed

- **Linux: the deb and rpm packages install the ALSA library they need.** On a minimal system
  without it, StinStudio (and the `stinstudio` command) did not start: "libasound.so.2: cannot open
  shared object file".

## 0.9.36 — 2026-11-26

### Added

- **Patina, a lo-fi character effect.** One window, five modules in a row, each with one big knob
  and a picture of what it is doing: **Noise** (vinyl, dusty vinyl, shellac 78, cassette, reel
  tape, mains hum — made fresh, never a loop; scratches come round once per revolution, and
  Follow / Duck lets the noise ride or step aside from the music), **Wobble** (wow and flutter,
  stereo if you like), **Drive** (the Saturator's five voicings, limited to a band so the bass or
  the air can stay clean), **Digital** (sample rate and bits, with a Smooth filter) and **Wear**
  (tape head losses, soft peak compression and dropouts). **Magnitude** scales everything at
  once, bringing noise and dropouts in last, so a little of it is colour without hiss; **Wander**
  moves every module a little at random. 16 presets from subtle bus glue and warm cassette to
  12-bit drums, VHS, an old 78 and total destruction. Find it in the effect picker under Tone (or
  search "lo-fi", "vinyl", "rc-20").

- **Connect StinStudio to your AI agent as tools.** `stinstudio mcp` serves the command line over the
  Model Context Protocol, so Claude Code, Cursor, VS Code or Codex can read your project, write
  patterns and notes, mix and render without a terminal. Nothing more to install: add a server
  with the command `stinstudio` and the argument `mcp` (Claude Code:
  `claude mcp add --scope user stinstudio -- stinstudio mcp`). Every edit is still one undo step in
  the app. For Claude Code there is also a plugin with a skill that teaches the workflow:
  `/plugin marketplace add stinstinstin-bit/stinstudio`.

### Changed

- **Main volume is how loud StinStudio plays, not the Master fader.** The knob in the toolbar used
  to move the mixer's Master fader. It now works like FL Studio's main volume: it turns the
  song, pattern and sample previews and the metronome up or down on your speakers, and leaves
  the mix alone. Exports, the Master fader and the meters do not change with it. It is
  remembered between sessions and is not part of the project or its undo history.
- **Master aims for Streaming −14 LUFS by default.** Blind listening tests on six mixes (each
  version loudness-matched and rated twice under anonymous names) put the assistant at −14 above
  the same chain at −12, a plain limiter and the unmastered mix; pushing to −12 cost more punch
  than it gave. Streaming services turn louder masters down to about −14 anyway; the louder
  targets are one click away. **Glue time** (under Advanced) makes the band glue faster or slower.

## 0.9.35 — 2026-11-25

### Added
- **Better notes from singing.** Pitch Editor → **Better notes (46 MB)** downloads GAME, a neural
  note finder made for singing (optional; its licence is non-commercial, shown before the
  download). With it, a note sung again on the same pitch becomes two notes instead of one long
  one, vibrato and scoops stay inside their note, and notes end where the singing does — so the
  pitch editor's notes and **Copy notes** into the Piano roll follow the melody as it was sung.
  Without it nothing changes. The chip beside **Copy notes** shows which finder is in use; also
  `stinstudio note-model [--install]`.
- **Convert to MIDI.** Right-click an audio clip → **Convert to MIDI…** turns its melody into Piano roll
  notes in a new pattern right under it, on a new piano or a channel you pick, as one undo step. The
  preview shows the sung pitch and the notes it will write, and follows the settings as you change them:
  the shortest note kept, timing as sung or on a grid, velocity following the singing or fixed, and a
  key range that drops octave slips. Pitch edits on the clip are included. Also `stinstudio audio-to-midi`.

- **Master: a richer, hands-on display.** Drag the five blue dots on the balance graph to shape the
  tone EQ, the dashed lines to move the glue's crossovers, and the orange marks to set each band's
  glue threshold (double-click resets); hovering reads the mix, the master and the EQ at that
  frequency. A Maximus-style column shows each band's level against its threshold and the reduction
  it gets, and a ten-second history shows the peaks in and out with the clipper and limiter at work.
- **Master: stereo width and level per band, and a calmer first view.** Like Maximus, each of the
  three bands has its own width (keep the lows tight or mono, open the highs) and its own level;
  the listen sets the widths from how wide each band arrives (wide lows go mono, narrow highs open
  up to 130 %). The first view shows only loudness, tone, glue, width and the comparison; the
  tone bands, band levels, thresholds, crossovers and clipper are under **Advanced** (and most can
  be dragged in the display).
- **Master stays clean when the target is too loud for the mix.** When reaching the target would
  cut the song's peaks by more than 7.5 dB (audible crunch and pumping), the listen stops at the
  loudest clean level and says so; turn Loudness up to push further. The clipper also takes a
  smaller share (at most 35 %).
- **Master: a mastering chain that listens to your whole song.** Put **Master** on the master
  track and it renders the song up to itself, measures it and sets itself: a gentle tone EQ
  where the balance is clearly off, three-band glue that holds the mix together without tilting
  it, bass to mono when the low end is wide, a clipper that shaves the kick and bass peaks (the
  hi-hats go around it and stay clean), and a
  true-peak limiter that lands exactly on the loudness you pick (Dynamic −16, Streaming −14,
  Balanced −12, Loud −10, Club −8 LUFS) under a −1 dBTP ceiling. Every control stays a knob you
  can turn; **Listen again** after you change the mix. The window shows your mix's balance
  against the reference before and after, what each stage is doing while you play, and warns
  when a target would cut the peaks so hard you will hear it. **Level
  match** turns the master down to the mix's loudness, so the power button compares sound, not
  volume. From the command line: `stinstudio master-listen --fx ID [--target 0..4]`.
- **Downloads work behind a company proxy.** Library kits and models used to fail with
  "invalid peer certificate: UnknownIssuer" on a work computer whose proxy re-signs HTTPS.
  StinStudio now trusts the Windows certificate store like your browser does, and when that is still
  not enough, **Settings → General → Network → Ignore certificate errors** skips the check. The
  error message points to it. Downloads are still verified against their checksums.

- **Mix assistant.** While you play, StinStudio listens for mixer tracks that cover each other: both
  loud in the same frequencies at the same time, bar after bar, like a kick and an 808 at 50 Hz.
  Only then a small amber badge appears on the track that should give way; click it to **Make
  room** or **Ignore this pair**. Nothing changes until you click. Make room adds an ordinary EQ
  whose one dynamic band dips that range only while the other track hits (keyed through the same
  sidechain the Compressor uses), so the 808 keeps its weight between kicks. Switch it off in
  Settings ▸ Editing. From the command line: `stinstudio mix`, `mix fix N`, `mix ignore N`.
- **Sidechain for the EQ.** An EQ with dynamic bands can listen to another mixer track (*Sidechain*
  under its graph): each dynamic band then moves only while that track is loud in the band — duck a
  pad's mids under the vocal, or a bass's low end under the kick.
- **Channel loops.** Right-click a channel in the Channel Rack → *Loop* to make its first steps
  repeat to fill the pattern, as in FL Studio: a 3-step shaker under a 16-step kick, no piano-roll
  copying. The repeats show as ghost steps, a line in the channel's colour marks where the loop
  ends, the playhead shows each row its own position, and *Burn repeats into steps* writes them
  out for good. Setting a loop removes that channel's notes past it (one undo step, nothing
  hidden), and every later write to that channel stops at the loop too; the pattern's
  length and its playlist clips never change because of a loop. From the
  command line: `stinstudio pattern --id 2 --ch shaker --steps "x.x" --loop 3`.

### Changed
- **A shorter audio clip menu.** Right-clicking an audio clip on the Playlist no longer lists what
  has a better place: its volume and stretch method are in the Sample editor (double-click the
  clip), copy and cut are Ctrl+C / Ctrl+X, and the colours sit right under the name without a
  heading. What is left is what you do to a clip from there.
- **One way to write a position everywhere: bar:beat:16th.** The transport, the time rulers (beats
  read 2:3), the status line, menus and the Piano roll's note properties all write the same moment
  the same way, so 2:3:1 on one is 2:3:1 on the other. The transport drops its leading zeros
  (1:1:1 instead of 1:01:01).
- **Note lengths are note values** in the Piano roll's note properties and in its "new note"
  readout, as in the Snap menu: 1/8, 1/12, and 3/16 or 3/8 for the others. Typing a plain number
  still means 16ths.
- **A clearer Piano roll grid:** black-key rows are a shade darker than white-key rows (also with a
  song key set, which used to hide the difference), every row has a fine seam with a stronger one
  under each C, and bar lines stand out over quieter beat and 16th lines, in every theme.
- **Pattern clips follow their pattern.** Making a pattern longer stretches its clips on the Playlist
  up to the next clip on the track, making it shorter shortens them, and a pattern clip no longer
  plays past the pattern's end.
- **Dialogs keep the keyboard to themselves.** Tab cycles inside the open dialog, Esc closes it and
  focus goes back where it was, and shortcuts no longer reach the song behind it. Every dialog has
  the same look.
- **Easier to read and hit.** The smallest text is now 10 px, and toolbar buttons are clickable over
  their full height. The update status sits beside Follow in the toolbar, so the status line keeps
  its room for hints.

### Fixed
- **Master with Level match on** now reaches the loudness target when it listens; before, it set
  itself too quiet and said the target could not be reached.
- **Stop on a Master listen** works as soon as the button appears, also while the listen is still
  waiting for an edit to finish.
- **Mix assistant switched off in Settings stays off** after a restart (it used to start listening
  again while Settings said off).
- **Mix assistant: one fix per clash.** After *Make room* ducks the 808 under the kick, the same clash
  no longer comes back against the bus the kick feeds, offering a second ducking EQ.
- **Convert to MIDI on a transposed clip** writes the keys you hear: the clip's own transpose and the
  octave a resampled stretch moves are included, as in Chords to Pattern.
- **Convert to MIDI opens faster on a clip not analysed yet:** the take is analysed once, instead of
  once for the dialog and again for each preview.
- **Channel loops:** MIDI export keeps every note of the last repeat, and Ctrl+Shift+←/→ shifts a
  looped channel within its loop.
- **Downloads:** a library kit download larger than expected is stopped instead of filling the
  memory, and two note-model installs at once (the app and `stinstudio note-model --install`) no
  longer clash.

## 0.9.34 — 2026-11-24

### Added
- **Chords from audio.** Right-click an audio clip → *Detect tempo, key and chords…* now also shows
  the clip's chords on a strip of its bars (major, minor, 7ths, maj7, m7, sus and diminished, or
  just major and minor with **Simple**), spelled for the song's key and following the clip's own
  transposition. Drag on the strip to pick a part (the Playlist's time selection is picked to
  start with), click a chord to pick it, then **Send to piano roll**: the chords become a new
  pattern of block chords — root in the bass, each chord in the inversion nearest the one before —
  on a new piano or a channel you choose, placed under the clip. Uses the ChordMini model (17 MB,
  MIT licence), downloaded the first time. From the command line: `stinstudio chords --clip ID
  [--to-pattern]`.
- **Two guitars in StinStudio Instruments:** a **Hollow Body Guitar** (a Gretsch, clean: chords,
  rhythm and lines) and a **Jazz Club Guitar** (a Höfner Club archtop, warm and round). Every
  semitone is recorded, with three dynamics, several takes per note and the soft sound of the hand
  damping the strings. They play like a guitar: each note goes onto one of six strings, a chord
  spreads over the strings the way a guitarist would voice it, and a new note on a string stops the
  one it was ringing, so strums and fast lines stay clean instead of piling up. On **Auto**, short
  notes use real staccato recordings. Free downloads (306 and 211 MB) of public-domain recordings
  by Karoryfer Samples.
- **More knobs for every instrument:** **Tone** (darker or brighter), **Width** (narrow a wide
  piano to sit in a mix, or widen it), **Tune** (±1 semitone in cents, to match a recording),
  **Attack** (fade notes in for swells and pads) and **Noise** (the level of the dampers and
  string noises). All can be automated.
- **Scroll through patterns with the mouse wheel** over the pattern name in the Channel Rack or
  the toolbar. Scrolling past the last pattern starts a new empty one; leave it without adding
  anything and it disappears again, so browsing leaves no empty patterns behind.
- **Right-drag on the time rulers, as in FL Studio** (Playlist, Piano roll, Pitch editor): with no
  time selection it draws one; with a selection it grabs the nearer end and moves it, so a right-click
  alone shortens or extends the loop. With no loop, a right-click still opens the ruler menu.

### Changed
- **StinStudio Keys is now StinStudio Instruments**, with a new, larger window. Choosing an instrument
  is a library of cards with each instrument's picture, a short description, category filters
  (Pianos, Electric pianos, Guitars, Strings, Mallets) and a Download button on the ones you do not
  have yet. Click through them while playing the keyboard below, or step with the ‹ › arrows on the
  instrument. The knobs are grouped into Sound, Envelope, Playing and Channel. A new channel is
  named after its instrument ("Grand Piano").
- **The toolbar has two rows, like FL Studio's.** The top row holds what you use all the time at
  one size: the menus, PAT / SONG (orange and green), play / stop / record, the tempo with the
  song key beside it, the pattern selector, one output block (main volume, master level, CPU) and
  the Browser, Channel rack and Mixer buttons. The quieter row under it holds what belongs to the
  control above: the status line under the menus, a **song position slider** under the transport
  (drag it to move the playhead; in PAT it moves through the current pattern), the position under
  the tempo, monitor / metronome / count-in / typing piano under the pattern, and the loop range
  and **Follow** on the right. On a narrow window the least needed parts give way first. The
  Piano roll button is gone: open the roll from a channel or a clip, with F7 or from View.
- **The song key is in the toolbar.** The same tiny keyboard and picker as in the Piano roll; with
  no key chosen it says *No key* and offers to detect one from the audio in the project, and a
  chosen key can be cleared.
- **The Browser's preview shows in the status line:** the sample's name, its waveform (the part
  already heard lit) and the time, while it plays.
- **The Channel Rack is as tall as its channels**, growing and shrinking as you add, remove or
  filter them (FL's *Auto resize*), floating or docked at the bottom. Turn it off with **Auto
  height** in the rack's title-bar menu to keep the height you give it.
- The CPU meter is on by default, beside the main volume (Settings → Audio turns it off).
- **Snap is a compact grid** in the Piano roll and the Playlist: auto (and off) on top, straight
  values in one row and triplets in the next. On auto it shows what auto means at the current zoom
  and outlines that cell. Arrows and Enter pick, Esc closes without nudging notes.
- **Picking a free mixer insert opens the Mixer** on that insert when it is hidden.
- **Clearer time ruler:** bar numbers stand out from beats, and sixteenths are short ticks instead
  of numbers, in the Playlist, Piano roll and Pitch editor alike.
- **Piano roll note properties name their units:** the start is bar, beat and sixteenth (typed with
  colons or dots, like the ruler), and common lengths show as fractions such as 1/8 or 1/12.
- **Ask ChatGPT** (toolbar, Help, F1 and the command palette) opens ChatGPT directly with a StinStudio
  starter prompt and your question; a question too long for a link is copied for you to paste.
- The command palette names the panel in every dock and float command ("Dock Mixer at the bottom").
- **File → Open demo project** opens the demo, asking first about unsaved changes.

### Fixed
- **Switching the Piano roll's lane between VEL and PAN** shows the new lane at once.
- **A wide melody in the Channel Rack** (an 808 spanning two octaves) stays inside its own row
  instead of drawing over the channels above and below.
- **The typing keyboard plays the channel selected in the Channel Rack,** also while another
  channel's window is still open.
- **The `stinstudio` command now works in Git Bash on Windows,** the shell coding agents use there;
  before, only PowerShell and cmd found it.
- **The Gate and Filter windows open wide enough** for their controls instead of at the generic size.
- **Each Settings tab starts at the top** instead of where the previous tab was scrolled to.
- `stinstudio --project FILE ... --label TEXT` names the undo step as asked; before, the label was
  ignored when working on a project file.

## 0.9.33 — 2026-11-23

### Added
- **StinStudio Keys is now a sampled-instrument player, like Kontakt.** Its window has an instrument
  browser: the Grand Piano that ships with the app, an Upright Piano, three electric pianos
  (Wurlitzer, Yamaha CP80, Pianet), a String Section, a Solo Violin, a Concert Harp and a Vibraphone — each a free
  download of 21–198 MB from its button, open recordings you can use in your music. The grand
  piano got richer: four dynamics instead of three, levelled so a harder hit changes the tone
  without jumping in volume, and the soft thud of the dampers when you let a key go. The strings
  play sustain, tremolo, pizzicato or spiccato: pick one in the window or switch while playing with
  the keyswitches tinted red on the keyboard, or leave them on **Auto**, which plays fast notes
  spiccato and long ones with the bow. Release has an **Auto** setting that lets each
  instrument ring the way it was recorded (a harp rings out, a damped piano note stops). Slide
  notes glide every instrument. From the command line: `stinstudio channels --keys --instrument
  wurlitzer`, `--articulation pizzicato`. The installer grows by about 10 MB.
- **Gate and Filter effects.** The **Gate** removes noise and bleed between notes and hits:
  a hum under a guitar, the kick in a snare mic, room noise between vocal phrases. Hysteresis and
  Hold stop it from chattering on decaying notes. A Floor (for example −14 dB) keeps it natural,
  a Ratio turns it into a gentle expander, and Lookahead keeps drum attacks whole. Duck mode turns
  the music down under a voice. Pick another track in its Sidechain box for a trance gate on the
  kick. Its window shows the level against the open and close thresholds, the gain, and an
  open / hold / closed lamp. The **Filter** is a resonant LP / HP / BP / Notch filter (12 or 24 dB),
  with a growling ladder low-pass that self-oscillates and a one-knob DJ filter (left low-pass,
  right high-pass, off in the middle). An LFO synced to the song (sine to sample & hold, stereo
  offset) or the level of the sound (auto-wah) moves the cutoff, and so can another track (a kick
  pumping a pad). Drive and a soft clip add character. Its window draws the response as it moves.
  11 and 12 presets. Both are under Dynamics / Repair and Tone / Modulation in the effect picker,
  and `stinstudio add-fx --type gate|filter` adds them from the command line.
- **Markers on the Playlist, as FL Studio's time markers.** Name the parts of your song (Intro,
  Verse, Hook, Drop) and see them in a strip above the ruler. Press Alt+T to drop a marker where
  the song is (the playhead while it plays) and type its name, or right-click the ruler → Add marker
  here. Click a marker to jump there, drag it to move it (it snaps to the grid; Esc puts it back),
  double-click it to loop the section up to the next marker, and right-click it to rename or delete
  it. Alt+→ / Alt+← (or Alt+Num * / Alt+Num /, as in FL) jump to the next or previous marker, also
  while playing, and Edit → Markers lists them all (the command palette, Ctrl+K, finds them by
  name). Every change is one undo step and markers are saved with the song.
  `stinstudio markers --add Hook --bar 9` and `stinstudio markers --loop Hook` do the same from the
  command line.
- **Sidechain compression: let the kick duck the bass.** Right-click the kick's mixer strip →
  Sidechain to → Bass, as FL Studio's "Sidechain to this track". The bass's Compressor now listens
  to the kick (or one set up for ducking is added and opened), and the bass dips on every hit
  and swells back between them. In the Compressor window, the Sidechain box picks what it listens
  to: its own sound or any other insert. The window then draws the kick's level against the
  gain reduction, so you see the pump. The kick insert doesn't even have to be heard: untick Send to →
  Master on it and it still drives the ducking (a "ghost kick"). The maximized mixer shows each sidechain
  as a dashed cable marked SC, and stems keep their ducking. From the command line:
  `stinstudio sidechain --from 1 --to 3`.
- **Export in place for a time selection.** Draw a loop range on the Playlist ruler and pick File →
  Export loop range in place (or Ctrl+Alt+E with no clip selected): what plays there becomes one
  audio clip, and only that part of the clips is muted; the parts outside keep playing. With clips
  selected, only those are rendered. A bass ducked by the kick stays ducked in the exported audio,
  even when the kick is not part of the selection. `stinstudio export-in-place --from 9 --to 17`.

### Changed
- **Right-click on a clip's name opens its menu.** Right-clicking the bar with the clip's name
  opens its menu. Right-clicking below it still deletes the clip, as in FL Studio, and a
  right-drag still deletes everything it crosses. The menu used to open only from the small icon
  in the corner, and only on a wide enough clip; the status bar now says this when you point at a clip.
- **Calmer colour pickers.** Menus that set a colour show five colours, plus the one in use. The
  "…" box opens the full palette, and its "+" picks any colour you like.

## 0.9.32 — 2026-11-22

### Fixed
- **Bouncing in place from the command line now waits for the StinStudio Keys piano.** A
  `stinstudio export-in-place` of a song that plays StinStudio Keys could render while the piano was
  still loading and bounce silence; it now refuses with a clear message until the piano is
  there, exactly like the app's Export in place. Auto vocal, sidechain and the model download
  run through one shared action too, so the button, the session commands and the command line
  can no longer disagree about guards (a stale project refuses before the rider bake, the
  ducking compressor is chosen the same way) and undo steps keep the names the UI gave them.
- **Zooming the Playlist on Linux no longer flickers.** With Ctrl+wheel on a big song, the view
  could jump sideways or show blank strips (sometimes the whole grid) for a moment on every
  step. StinStudio now starts Linux's web view without the renderer that caused it. If you want that
  renderer back, start StinStudio with `WEBKIT_DISABLE_DMABUF_RENDERER=0`.
- On a slower computer, zooming a big song no longer shows the Playlist briefly drawn off its
  place, with an empty strip at its side, before it sharpens.

## 0.9.31 — 2026-11-21

### Added
- **Music Box, a new built-in instrument.** A cylinder music box modeled from how its steel comb
  rings, so it needs no samples and nothing to install: bass tines ring longest, a harder hit
  sounds brighter, not just louder. Knobs for Ring, Brightness, Body (the wooden box), Mechanical
  (the pin's tick), Spread and Release, all automatable. Pick it from the instrument list, or
  `stinstudio channels --musicbox` from the command line.
- **Record knob moves as automation.** Right-click the record button and leave Automation ticked:
  with the song playing, turn a knob or move a fader and the move is written into that control's
  automation clip (made for you if it has none), one undo step per move. It stops writing when you
  let go; turn on Latch to keep the last value until the song stops. Moving an automated control
  by hand while it plays now takes over from its envelope (the knob shows a grey mark) instead of
  fighting it; right-click → Re-enable automation, or stop, hands it back.
- **Channel groups in the Channel Rack, as FL's filter groups.** Right-click a channel → Group to
  put it in Drums, Bass or a new group; the filter at the rack's top shows every channel, one group or
  the unsorted ones (hidden channels keep playing). Channels added while a group is shown join it, and
  a group can be renamed or ungrouped from the filter. `stinstudio channels --ch Kick --group Drums`
  does the same from the command line.
- **Pan and shift per step in the Channel Rack's graph editor**, as in FL Studio. Next to
  Velocity and Key, Pan places each step left or right, and Shift starts a step a little later
  inside its cell, for pushed hats, flams and hand-made swing. Alt+click puts a step back.
- **Drag a track header to reorder Playlist tracks.** Grab a track's header and drag it up or down;
  a line shows where it lands and the view scrolls at its edges. The track takes its clips, name,
  colour, volume, routing and takes along, in one undo step; Esc puts it back.
- **File → Open recent.** The last ten projects you opened or saved, newest first, one click away.
  Two projects with the same name show their folders. A project that was moved or deleted is
  shown as missing, and "Remove missing projects" and "Clear list" tidy the list. Opening one
  asks about unsaved changes first, like Open.
- **Chop, glue and arpeggiate in the Piano roll, as in FL Studio.** Ctrl+U chops the selected
  notes (or every note of the channel) into pieces one snap step long, for rolls, stutters and
  hi-hat or 808 rhythms; Ctrl+G glues touching notes of the same key back into one. The
  arpeggiator (Alt+A, or Tools → Arpeggiate) turns chords into a run of their notes up, down,
  up and down or at random, with the step, note length and octave range you choose; Alt+U opens
  the chop tool with a piece length of your choice. Each is one undo step, and the same tools
  work from the command line (`stinstudio notes chop|glue|arp`).
- **Slide notes, as in FL Studio.** Turn on Slide in the Piano roll (the glide button next to the
  tools, or S) and the notes you draw become slide notes: they make no sound of their own, they
  bend the notes already playing to their key, and their length is the glide time. An 808 can now
  jump an octave and back in one held note. A slide note is drawn darker, with a triangle at its start; double-click
  a note to switch Slide on or off. Works on samplers, StinStudio Keys and the Synth; plugin
  instruments ignore slide notes, so the button is greyed out for them.

### Changed
- **The clip menu says what Rename and the colours change.** "Rename pattern…" (sample, automation) and
  "Colour of the pattern · 3 clips" make clear that every clip of it follows; the tooltip points to
  Make unique for changing one copy only.
- **One click plays a sample in every Browser tab.** In the AUDIO tab a press now plays the file
  from the top, like the library and FL Studio's browser (it used to take a double-click). Esc
  stops a preview wherever the keyboard is.
- **A calmer dark theme.** In the default Grafit theme the grid, the panels and raised items
  (hover, selection, dialogs) are clearly apart, small labels and dB readouts are easier to read,
  and the top bar is quieter. A track's colour is on its left stripe only.
- **Faster editing.** Dragging notes and clips, zooming, opening and closing windows and loading a
  project all take less time, and the app uses less memory with a large project.
- **A broken panel no longer freezes the app.** If a panel, window, dialog or menu hits an error,
  only that one shows a short message with "Try again"; the rest keeps working and Ctrl+S still
  saves.
- **The mixer box in the sample editor and channel windows works like the Channel Rack's.** A
  click opens the insert list, a double-click gives the sound its own insert named after it, and
  the wheel steps through inserts.
- **The graph editor's Velocity / Key / Pan / Shift switch looks like the Piano roll's**, and
  the Piano roll's Pan button lights purple like its pan handles.

### Fixed
- **A note's length is easier to change in the Piano roll.** The resize handle reaches 10 px into
  the note and a few pixels past its end, so it is much harder to miss.
- **Menu bar:** with a menu open, one click on another title opens it (it took two), and moving
  the mouse across the titles switches menus again. A click outside a menu only closes it, so it
  no longer also presses the button under the mouse.
- **Extract stems works after a tune or a retry.** It failed with "only one environment is
  allowed per process" when another analysis had run first. Its dialog is also tidier: one tile
  per stem in its track's colour, and errors in a red box.
- Clicking a pattern clip always makes its pattern the current one.
- A plugin's parameter slider no longer lets go of the mouse in the middle of a drag.
- The Reference list in the pitch editor and the audio input list in Settings always show the
  real choice.
- Text typed in the note properties box is kept when the language is switched.

## 0.9.30 — 2026-11-19

### Added
- **Drag several patterns at once.** In the Browser's pattern list, Ctrl+click adds a pattern to
  the selection and Shift+click selects a range; drag them onto the Playlist and each lands on its
  own track, from the one you drop on down, all at the same time.
- **A new project has 30 Playlist tracks**, so there is room to arrange from the start.
- **Full screen.** F11 (or View → Full screen) fills the whole screen with StinStudio, no taskbar and
  no window frame; F11 again, or the button in the top-right corner, goes back. Settings → Look →
  "Start in full screen" opens the app that way every time.

### Changed
- **Drop-down lists match the app.** Snap, Edges, the audio and MIDI settings, the Piano roll and
  pitch editor lists and every other drop-down open a dark list in the app's own style instead of
  the system's white one, with the current choice ticked. Keyboard works as before: arrows, Enter,
  Esc (closes only the list, not the dialog behind it) and typing the first letters.
- **Docking shows one arrow per side.** Dragging a window's title bar shows just three arrows, left,
  right and bottom, instead of a cluster of them in the middle of the screen. A window docks next to
  the Playlist: the Piano roll dropped on the bottom arrow goes above the docked Mixer, which stays
  where it is.

### Fixed
- Clicking a sample in the Browser to hear it no longer hides the floating Channel rack.
- **Synth sounds are named in your language.** In English, a channel made from a factory synth
  sound (and its insert and split patterns) no longer carries a Polish name like "Arp Cyfrowy";
  projects saved before are renamed when opened, and names you gave yourself are kept.

## 0.9.29 — 2026-11-19

### Added
- **StinStudio runs on a Mac.** A `.dmg` for Apple Silicon (M1 or later, macOS 13.4 or newer) is part
  of every release from now on, and it updates itself like the Windows and Linux versions. The app
  is not notarized by Apple yet: the first time, open System Settings → Privacy & Security and
  click **Open Anyway**. VST3 plugins are not hosted on macOS yet; the built-in instruments and
  effects are all there.

## 0.9.28 — 2026-11-19

### Changed
- **The Mixer hides like the Channel rack and the Piano roll.** Closed, it is gone: no more title
  bar left at the bottom of the window that opened it on a stray click, and dragging its edge down
  only resizes it instead of folding it away. F9, the Mixer button or View → Mixer bring it back
  where it was.
- **The top bar fits any window.** As room runs out, the least needed parts step aside one at a
  time (the panel buttons' names first, then the count-in and monitor, the metronome, a shorter
  pattern name, the song position while the tempo stays), so nothing overlaps or gets cut off any
  more, with long pattern names and in every language too.
- **The docked Channel rack is one bar wide by default**, so it no longer pushes the Playlist to
  its narrowest; longer patterns scroll. A width you set yourself is kept.

### Fixed
- Double-clicking a track's **Ins** button shows that insert in the Mixer again (a single click
  still opens the routing menu).

## 0.9.27 — 2026-11-19

### Added
- **A new synth sound bank and a more Serum-like synth.** 50 new factory presets (808s, Reese,
  growl, FM and sync basses, acid, future and progressive plucks, supersaw and creamy mono leads,
  evolving pads, choir, FM keys and bells, organ, strings, flute, arps, lo-fi, risers and impacts).
  Six new wavetables you scan with Position (Basic, Formant, Harmonics, Sync, Growl, Comb), a Warp
  per oscillator (Sync, Bend, Asym, FM from the other oscillator), four Macros named after what they
  drive (nearly every preset puts its main moves on them), eight modulation slots and a Rise per LFO for
  delayed vibrato. The oscillator picture now shows the real wave. Old projects keep their sound;
  the old preset names are gone from the list.
- **Find a command (Ctrl+K).** Type what you want to do; every menu command is there with its
  shortcut, what you have selected comes first, and a question that is not a command goes to Ask AI.
- **Pan per note.** The Piano roll's lower lane switches between Velocity and Pan; drag to pan
  notes left and right, or type it in a note's properties. Plays on sampler, Synth and StinStudio Keys
  channels (not on plugins).
- **Stereo.** Width (0 % mono … 200 %), Spread to widen even a mono synth or vocal without any
  loss when the song is summed to mono, Bass mono to keep everything under 120 Hz (or your
  frequency) in the centre for clubs and phones, gain and balance; polarity and L/R swap under
  Advanced. Its window shows the stereo field as a vectorscope with the correlation, the balance,
  and whether your bass is mono.
- **Multiband (OTT).** Upward and downward compression in three bands at once: Depth, Time,
  Upward and Downward are all you need. Each band's level and how far it is lifted or pulled down
  is drawn live; drag the threshold lines and the crossovers right in the display. Quiet room
  noise is not pulled up into hiss, and Depth blends without the phasey dip a plain dry/wet has.
- **Analyzer.** A meter for the master: short-term, integrated and momentary loudness (LUFS, to
  the EBU R128 standard), loudness range, true peak, the loudness of the last 30 s against a
  target, a spectrum whose bass is sharp enough to tell a 41 Hz kick from a 49 Hz 808 (hover it
  to read the frequency and note), a vectorscope and the correlation. It tells you how much
  streaming would turn the song down instead of telling you to hit a number.
- **Slice mode for the sampler (chop a sample).** A new Slice page in the sampler's window cuts the
  sample at its hits (Transients, with a Sensitivity knob that answers instantly) or into 4, 8, 16
  or 32 equal parts (MPC chop). Click a slice to hear it, drag a marker to move it, double-click to
  add or remove one. Each key from the root plays one slice at the sample's own pitch, and a new
  slice cuts the one sounding. Dump to pattern writes one note per slice in the original timing,
  so the pattern plays the sample back as it was at any tempo: move the notes to rechop it.
- **Ten new Reverb presets:** rap vocal (short room), R&B hall, bright pop plate, snare plate,
  warm keys hall, EDM lead hall, ambient pad haze, lo-fi dark room, an 18-second "cosmos", and a
  100 % wet plate for a send. The old presets keep their places.

### Changed
- **Updates download by themselves.** A new version is fetched in the background while you work;
  when it is ready, "Restart to update" appears under the menus and one click restarts into it
  (after asking about unsaved changes). Turn it off in Settings → General → Updates.
- **A roomier What's new.** After an update that skipped versions, the notes of each one open in
  a larger window with the versions listed beside them; the text is bigger and Added, Changed and
  Fixed are coloured.
- **A calmer look.** Panels, mixer channels, windows and menus are told apart by their tone and a
  soft shadow instead of outlines; floating windows stand a step off the app behind them. Buttons
  and fields are filled blocks, so what can be clicked reads at a glance.
- **Piano roll bar, rebuilt.** Tools as one switch, Snap as a chip (with Auto), the song's key shown
  as a badge with its scale on a small keyboard, and Humanize and the other note tools behind
  "Tools" with icons and sliders. The Playlist bar is built from the same pieces.
- **Playlist.** Track names are shown in full (the mixer insert sits beside the volume). Automation
  clips read as curves. Audio clips show stretch, pitch and gain only when selected; a small dot
  marks a clip that has any. A muted track's M stays lit while the rest of the track fades.
- **Mixer.** A dB scale on the faders, the Master set apart, a grip on effect rows, and a "Route
  selected here" button when Channel rack channels are selected.
- **The effect picker opens in the middle of the app** instead of beside the pointer.
- **Dim labels are easier to read** in the dark theme.
- **Effect windows are tidier.** Each group of controls sits in its own frame, packed closer, and
  the how-to line that took the bottom of every window now sits behind a ? in the title bar.
- **A clearer Reverb window.** The picture now shows what you hear: how long each frequency rings
  (bass, middle and treble decay as one curve), with the tail's own spectrum live behind it and
  the low and high cut shaded where the tail is filtered away. Drag the three dots up and down
  and the cut lines sideways; below, the tail in time with the pre-delay to drag and the output
  after the last hit.

### Fixed
- **Undo says what it undoes.** Edit → Undo and Redo name the step ("Undo: Move clips", "Trim
  clip", "Record take", …) instead of a bare Undo.
- **No freeze while trimming or flattening.** Trimming a clip or flattening a comp writes its audio
  in the background; the rest of the app keeps answering.
- **Long sessions stay light on memory.** Audio that no undo step can bring back any more is let
  go, and a recording take stops at 30 minutes (it lands as a clip; playback keeps going).
- **Importing a folder with one bad file** imports the rest and names the file that failed.
- **Settings survive a crash.** The settings file is written safely, so a crash mid-save can no
  longer lose your audio device.

## 0.9.26 — 2026-11-19

### Added
- **Extract stems from an audio clip.** Click the clip's menu → Extract stems…, tick drums, bass,
  vocals and/or the rest, and each stem lands on a new track right below the clip, in the same
  place and with the same length, stretch, pitch, fades and gain; the clip is muted, and one Ctrl+Z
  takes it all back. It runs in the background (about 25 s per minute of audio on a 6-core CPU) with
  progress and Cancel, so you can keep working. The separation model (HTDemucs, 90 MB, MIT licence)
  is downloaded the first time. Also `stinstudio stems --clip ID`.
- **An underrun counter and a CPU meter.** Settings → Audio counts, next to Buffer, every time
  the output ran dry — a buffer rendered too late, or a dropout the driver reports — since a larger
  buffer is the cure; Reset starts a fresh count. Turn on "CPU meter in toolbar" there for FL
  Studio's CPU meter: how much of each audio buffer the mix takes to render (near 100 % the output
  crackles); it flashes red on an underrun and keeps the count until you click it.
- **Ducking on the Delay.** A Ducking knob (0–12 dB, as on the Reverb) pulls the echoes under the
  dry sound and lets them bloom back in the gaps; the delay window shows how much it is ducking.
- **AIFF samples.** `.aif` and `.aiff` files load, preview and show in the Library.

### Changed
- **Reverb decay reaches 20 s** (was 6 s). Saved reverbs keep their decay.
- **Export in place keeps effect tails.** The rendered clip runs on until the reverb or echo has
  died away (up to 30 s) and lands on its own new track, so the tail is not cut at the selection's end.
- **Dock guide previews show exactly where the panel lands.** The blue preview now covers the
  area the dropped Channel Rack, Piano roll or Mixer will really take, at its docked size.
- **Dragging a clip keeps its offset from the grid.** Moving or Shift-copying a clip placed between
  grid lines snaps the distance moved, as in FL, instead of jumping the clip onto a line.
- **Unnamed lanes show their clips' icon.** A playlist lane with no icon and a name that says
  nothing ("Track 7") shows the most common icon of its clips; a pattern that plays one channel
  shows that channel's icon.

### Fixed
- A single dropout reported by the audio driver no longer restarts the audio device; it is counted
  as an underrun instead.
- Samples with "Trap" or "Chord" in their name no longer get the vocal icon; Standard library
  samples take the icon of their library group.
- Zooming the Playlist with Ctrl+wheel no longer jumps sideways and back on Linux.
- Mixer effect rows no longer flicker at one exact mixer height.
- A waveform that failed to load is retried instead of staying empty.

## 0.9.25 — 2026-11-18

### Added
- **Trap hats, snares and claps in the Standard library.** Nine closed hats and three open hats
  (Trap Hat Crisp, Tight, Metal…, Trap Open Hat Smooth…), fourteen snares (Trap Snare Punch, Hard,
  Rage, Low, Clap…) and twelve claps (Trap Clap Thick, Warm, Gritty, Click…), chosen to sit with
  the trap kicks and 808s. The library also takes 2 MB less space, with the same sound.
- **A clip light for the Master.** A meter next to Main volume in the toolbar, and a cap above the
  Master strip's meter in the Mixer, turn solid red when the output goes over 0 dBFS and show the
  highest over (CLIP +5.0) until you click them. The tooltip says where it first clipped.
- **Fixed velocity for the MIDI keyboard.** Settings → MIDI → Velocity: "Fixed" plays and
  records every key at one velocity (100 by default, any 1–127) however hard it is pressed —
  for keyboards without velocity or when you do not want it. "From keyboard" is the default.

### Changed
- **What you hear clips where the export does.** A mix over 0 dBFS used to sound clean in the app
  (Windows hid the overs) and distort in the exported MP3. Playback now clips at full scale too,
  so you hear the problem before you export.
- **The splitter between two docked bottom panels trades their sizes.** With the Playlist already
  as small as it goes, dragging the splitter between the docked Channel rack and Piano roll now
  shrinks the panels in between, nearest first, as in FL. A short Piano roll hides its velocity
  lane so the notes keep the room.

## 0.9.24 — 2026-11-18

### Added
- **Trap kicks and an 808 section in the Standard library.** Fourteen new trap kicks (Brick, Clean,
  Clip, Dark, Hard, Heavy, Knock, Phonk, Punch, Rack, Stomp, Tight, Top…) and fifteen new 808s
  (Zay Warm, Opium Growl, Drill Glide, Sub Pure, Plugg Short…) in a Browser section of their own
  between Percussion and Tonal. Every 808 is pitched at its measured root key, so they swap and layer
  on the same notes.
- **Double-click an empty mixer box to give a channel its own insert** (as in FL). On a channel
  with no insert ("—") it routes the channel to the first unused mixer insert, else a new one,
  named and coloured after the channel, in one undo step. An insert you muted, renamed, set up or
  automate is never taken. The channel and sample windows' MIXER list has the same as
  *+ Free insert*.
- **The Playlist's vertical scrollbar zooms the lanes**, as in FL: drag the thumb to scroll, drag
  either end to make every lane taller or shorter, Ctrl+wheel over it to zoom.
- **Play says why there is no sound.** When the audio output failed to open (a headset driver
  error, an unplugged interface), pressing Play or playing a pattern shows a notice with the
  reason, **Try again** (reopens the device) and **Audio settings**, instead of silently not
  starting.
- **Auto vocal from the command line.** `stinstudio auto-vocal --clip N` measures a vocal take and puts
  the tuned chain on its mixer insert in one call — the same chain the app's Auto vocal button
  builds (pitch correction, vocal rider rendered into the audio, compressors, de-esser, reverb,
  limiter), with `--style hard` for rap tuning, `--beat-clip` to take key and level from the
  beat, and `--plan` to only print the proposal. It works without the app open
  (`stinstudio -p song.stinstudio …`), so scripts and agents can tune vocals too. `stinstudio f0-model --install`
  downloads the RMVPE pitch model (after printing its licence note) and switches the pitch
  detector to it.
- **Add a playlist sound to the Channel Rack from its clip.** Dragging a sample into the Playlist
  plays it there directly (as before, without a rack entry); the audio clip's menu now offers
  "Add as sampler channel" to put the same sound on the rack and the keyboard in one click. The
  item is disabled when the rack already has a channel playing that sample.

### Changed
- **Lighter dock guides.** Moving a floating Channel Rack, Piano roll or Mixer no longer covers
  the workspace with full-size guides: every dock slot shows a small, faint arrow, and the one
  under the pointer lights up with the area the panel would take. A drop anywhere else keeps it
  floating. The dock button, the title-bar right-click menu and View → Window layout dock as before.
- **Less CPU while nothing plays.** Silent tracks and mixer inserts no longer cost anything in
  each audio block: a stopped project uses almost no CPU, and big songs play with more headroom
  (fewer crackles at small buffer sizes).
- **The loading screen shows the StinStudio logo** above the progress bar.

### Fixed
- **Type in value works on pan and EQ Q.** A centred pan (shown "C") and an EQ band's Q accept a
  typed value instead of greying the item out.
- **A sample dropped on the Channel Rack is undone with its channel.** One Ctrl+Z removes both,
  and the file no longer stays in the project's audio list. A file loaded during a knob drag no
  longer makes Ctrl+Z stop half-way through the drag.
- **Lane heights stay with their track.** Undoing a Move up / down no longer hands a resized
  lane's height to the other track, and undoing a rename keeps the height you gave the lane.
- **Plugin parameter sliders reset on Alt+click**, as their menu says.
- **Paint:** a fast diagonal sweep paints every lane it crosses instead of filling the last one.
- **A folder removed from the Browser** forgets that it was open and is not read again.
- **Zooming no longer fights the playhead.** With Follow on and the song playing, every zoom
  step (Ctrl+wheel, Page Up/Down, the presets, a zoom box, the scrollbar) now pauses following
  instead of letting the view get yanked between the zoom's anchor and the playhead — the
  left-and-right stutter while zooming is gone, in the Playlist and the Piano roll.
- **Closing the pitch editor returns to the sampler.** The pitch editor of an audio clip used to
  close the clip's editor window when it opened, so closing the pitch editor left nothing. The
  editor now stays open underneath, and Esc closes the pitch editor first, then the editor —
  also stopping a solo preview the pitch editor left ringing.

## 0.9.23 — 2026-11-18

### Added
- **Export a pattern on its own, as in FL Studio.** The Export dialog has a Pattern range next to
  Song and Loop: it renders the current pattern the way PAT mode plays it, with an empty
  Playlist too, and leaves the project as it is. It is the default in PAT mode and while the
  Playlist is empty. Choosing Song with an empty Playlist now warns that the file would be
  silence and offers to export the pattern instead (it used to write a silent file). Mix and
  stems both work; the command line has `render --pattern`.
- **Controls work like FL.** Ctrl+drag adjusts finely, Alt+click resets, and a control's
  right-click menu has *Type in value*. Grabbing a knob or fader again right after a drag no
  longer resets it.
- **Mixer: select several tracks** with Ctrl+Shift+click; their faders and mutes move together.
  A right-click (or Ctrl/Alt+click) on a mute switch solos, in the Mixer and on Playlist tracks.
- **Playlist:** a slice dragged up or down cuts every clip it crosses; the paint tool paints
  wherever the pointer goes, also leftwards and on other tracks; tracks can be moved up and down
  (their clips and automation follow).
- **Piano roll:** Shift+Up/Down moves notes a semitone, Ctrl+Up/Down an octave, Shift+Left/Right
  a grid step; Ctrl+V pastes where the notes were copied; with nothing selected, Ctrl+B / Ctrl+C
  and the arrows take every note; a note sounds as long as you hold it, at its velocity;
  right-drag in the velocity lane draws a ramp.
- **FL's shortcuts:** Ctrl+D deselects, Ctrl+M switches the metronome, Alt+M mutes the selected
  clips, Ctrl+N saves a new version beside the project (Beat → Beat_2). New project is
  Ctrl+Shift+N. Export in place is in the File menu (Ctrl+Alt+E).
- **StinStudio remembers where you were:** a saved project reopens on its pattern, channel and start
  marker, and the Browser keeps its open folders and scroll position.

### Changed
- **The autosave never writes over your project.** It used to save a saved project into its own
  file every few minutes, so the version you saved yourself could be lost. Now it keeps a
  recovery copy of the unsaved changes instead. If StinStudio closes unexpectedly, the next start
  offers them back as that project, unsaved: save to keep them, or close without saving to keep
  the file as you left it.
- **A new project's Kick, Clap, Hat and Snare play into mixer inserts 1–4**, named after them,
  like FL Studio's template, so a fader or effect there works on the drum straight away.
- **The keyboard goes where you work.** A click in the Playlist takes the keyboard back from the
  Browser's search box, so Space plays. Delete, Ctrl+X/C/V and the arrows edit clips only while
  you work in the Playlist, never behind the Mixer or an editor.
- **PAT mode plays the pattern through its channels' own inserts**, not through the effects of
  the Playlist track its clip sits on. A press on the Playlist grid switches to SONG.
- **Clicks follow FL:** the Channel Rack's left button lights steps and the right one clears
  them; Up/Down pick the channel; two clicks on a channel name open and close its window. A
  library sample plays on the press, from the top each time. Clicking the Browser or a docked
  panel sends floating windows behind the workspace (F5 brings them back), one at a time.
- **Ruler:** a click sets the start position, a drag draws the loop, Ctrl+drag moves the start
  position.
- **Lane heights are not undo steps** any more, and a right-click on empty Playlist space only
  drops the selection.
- **A new logo:** six staggered bars.

### Fixed
- Clicking the Mixer no longer hides open effect windows or the floating Mixer.
- Piano roll: dragging an off-grid note up or down keeps its timing; changing the grid keeps the
  note length; Delete and Ctrl+X only remove a selection; a click on empty grid deselects; a fast
  velocity drag no longer skips notes. Notes drawn after a Channel Rack step stay steps, and
  triplet hats stay steps in the rack.
- Trimming a clip shorter than the grid no longer makes it longer.
- Dropping samples on the Channel Rack is one undo step.
- A click on the Playlist while playing no longer stops the view from following the playhead;
  zooming no longer makes the view stutter between the zoom point and the playhead.
- The sample editor stays open under its pitch editor; an audio clip's menu can add its sample
  as a sampler channel.
- Touching the sampler's envelope knobs no longer switches the envelope on by itself.

## 0.9.22 — 2026-11-17

### Added
- **One sample editor with a keyboard, as in FL Studio.** The editor of an audio clip and of a
  Channel Rack sampler now look and work the same: both end in a piano keyboard. Click a key
  to hear the sample at that note; right-click a key to make it the root note (the note at
  which the sample plays at its own pitch). The root key is lit and named, and the root shows
  above the keyboard. An audio clip's root belongs to its sample (every clip of it shares it),
  is saved with the project, and a sampler channel made from that sample starts on it. The
  keyboards of StinStudio Keys and plugin channels set their root the same way.
- **A sampler's volume envelope, as in FL Studio.** A sampler's editor has two pages: Sample
  (the waveform, its part, pitch, level and the sample's own fades) and Envelope, the FL
  Channel settings ▸ Volume page. Switch the envelope on and every note gets delay, attack,
  hold, decay, sustain and release, drawn as a graph: drag a point sideways to change its time,
  the sustain point up and down for the level, and the dot in a curve up or down to bend the
  attack, decay or release. The same values are on knobs, and each drag is one undo step.
  Dragging a point or turning a knob switches the envelope on. With it on, a note fades over
  the release from its note-off: a key let go or the end of a Piano Roll note. Off, the sample
  plays as recorded. A Channel Rack step still has no note-off and holds the sustain.
- **The first start offers the demo project.** A fresh install asks once whether to open
  OBSIDIAN 2093 or start empty. It does not ask after an update, or when StinStudio was started by
  opening a project file.

### Changed
- **WAVE is now called StinStudio**, with a new logo. Nothing of yours moves: settings, the library,
  recordings and presets stay where they are, and the update replaces the WAVE install (its
  shortcuts become StinStudio shortcuts).
- **Projects are saved as `.synkopa`.** Every `.wave` project still opens, by double-click too, and
  keeps its name until you save it under a new one.
- **The command line is `stinstudio`.** The old `wave` command keeps working, so existing scripts
  need no change.
- **The sampler's One-shot / Gate switch is now the Envelope switch.** Envelope off plays the
  sample as recorded, as One-shot did, and no longer applies attack, decay and sustain: those
  belong to the envelope. Envelope on works like Gate, and a sized Piano Roll note now fades over
  the release from its end instead of stopping there. Projects keep their sound: a sampler that
  was in Gate mode or had an attack or a sustain below 100 % opens with its envelope on.
- **The demo song OBSIDIAN 2093 has a reworked arrangement and mix**: extra vocal and pad
  layers, an 808 cymbal, a new 808 turnaround, a Warp move on the dark vocal and tighter filter
  and reverb transitions.

## 0.9.21 — 2026-11-17

### Added
- **A new demo song: OBSIDIAN 2093**, a 40-bar modern trap track (136 BPM, D# minor) with a
  punchy kick, a warm 808, melodic hooks and filter sweeps automated on a bus. Open it from
  File → Open demo project, or pick it in Settings → General. Six new free (CC0) sounds come
  with it in the standard library: an 808 spin, a crisp trap clap and snare, and three loops.

### Fixed
- **Linux: WAVE starts on Ubuntu 22.04 and Debian 12.** The packages and the AppImage needed a
  newer system library than those systems have and quit at once; they now run on any
  distribution from Ubuntu 22.04 on.
- **The Playlist no longer goes blank after a scroll.** Scrolling, or dragging a clip past the
  edge so the view scrolls with it, could leave the Playlist empty but for a strip at its edge
  (only fades showed) until something else made it redraw. It now always shows every clip and
  the grid.

## 0.9.20 — 2026-11-17

### Added
- **Mixer routing, as in FL Studio.** A mixer insert can send its sound to other inserts: group
  drums into a bus, or send the vocal and the keys to one shared reverb. In the maximized mixer,
  cables under the strips show every send with its level: drag the dot under a strip onto
  another strip to add one, drag (or scroll) a cable's level to change it, double-click for
  100 %, right-click to remove it. The **M** under a strip switches its output into the Master;
  off, it goes only where it sends. Docked, right-click a strip for *Send to* and *Output to
  Master*. A send that would loop back is refused (the strip turns red). Solo follows the
  routing: soloing a bus keeps what feeds it. Plugin delay compensation lines up every path,
  and stems include what is routed into a bus. In the CLI: `wave route` and `wave unroute`.
- **Effects in the mixer strips.** When the mixer is taller, each strip lists its effects
  above the knobs (icon, name, on/bypass dot; click to open), as many as fit; the strip
  itself keeps its size. In the maximized mixer there is always room for five effects, and the faders take the rest of the height.
- **Arrange the windows the way you work.** The Channel rack, the Piano roll and the Mixer can
  each dock to the left, the right or the bottom of the main window, or float. Drag a window's
  title bar and dock guides appear (as in Visual Studio): drop it on an edge, beside the
  Playlist, or on another docked panel's guide to put the two side by side or one above the
  other. Drag a docked panel's title bar to pull it off. Right-click a title bar, or use
  View → Window layout, to dock it without dragging. Every splitter resizes, the Playlist always
  keeps room, and the layout is remembered. View → Window layout → Reset puts it back.
- **Three new themes**: *Dim*, a mid-grey dark theme, and *Fog* (cool) and *Sand* (warm), two
  mid-grey light themes for when white is too bright.
- **Pin a plugin's window on top.** A plugin editor's header has a pin next to the gear: click
  it and the window stays in front of WAVE's, so an instrument you are playing stays in sight
  while you click in the arrangement. The choice is remembered per plugin, and the pin lights
  up while it holds.
- **When WAVE died, the suspects are named.** If the last session ended without exiting (a
  plugin crashed it, or the machine did), the next start lists the plugins that were loaded
  and offers, per plugin, to keep it out of future scans. A normal exit clears the list on its
  own.
- **A plugin that crashes no longer takes WAVE down when you load it.** The first time you use a
  plugin, WAVE tries it in a separate, throw-away process: it creates it, plays sound (or notes)
  through it, saves and restores its settings and closes it. If that test process crashes or
  hangs, the plugin is not loaded into WAVE: its slot says why, and **Load anyway** loads it if
  you want to take the risk. Plugins that pass load straight away from then on (an updated
  plugin is tried again).
- **Zoom much further into the Playlist**, down to single 16ths spread across the screen, for
  detailed drum and edit work. The automatic snap follows down to 1/16 of a beat, and the snap
  menu has 1/8 and 1/16 beat.

### Fixed
- **Linux: plugin windows stay in front of WAVE.** Under Wayland, clicking anywhere in WAVE sent
  plugin windows (Vitalium, Surge XT, …) behind it. WAVE now runs through XWayland there, as
  other Linux DAWs do, so plugin windows stay above it (`WAVE_WAYLAND=1` keeps native Wayland).
- **Linux: LV2 plugins built with JUCE show their own window** (Surge XT, Dexed and others
  needed the `instance-access` feature; they showed only WAVE's parameter list).
- **Mono VST3 effects load.** Effects with a mono input or output (most ZAM plugins, several
  DISTRHO ones) were refused as "not a stereo effect"; they now take the sum of both sides and
  play on both.
- **A plugin that outputs garbage cannot ruin the mix.** An effect that produces invalid samples
  (NaN or infinity, as ZamEQ2 does) is silenced instead of breaking every effect after it and the
  master.

### Changed
- **The Library's sections collapse.** Standard library, Kits to download and Folders each get
  a chevron: click the heading to fold it away and leave your own folders in sight. A search
  still looks everywhere, and what you folded stays folded after a restart.

- **Redesigned Settings.** A bigger window with an icon sidebar (General, Look, Audio, MIDI and
  a new Updates tab), settings grouped into cards, and each option's explanation shown under its
  name instead of hidden in a tooltip. Themes are shown as small previews of the app, grouped
  into dark and light.
- **New channels get their own colour.** Each channel you add takes the next colour from a
  wider palette (blue, amber, green, pink, violet …), so its steps and piano-roll notes stand
  apart from the other channels' instead of all being the same purple. The colour menu offers
  the new colours too.

## 0.9.19 — 2026-11-16

### Added
- **Triplet grids in the Piano roll.** The Grid list has 1/6, 1/12, 1/24 and 1/48 (quarter,
  eighth, 16th and 32nd triplets) next to the straight values, which now run from a whole bar
  down to 1/64. Drawing, moving, resizing and Ctrl+Q quantize follow it, and the roll draws its
  lines. Picking a grid also sets the next drawn note to one grid step (at most a beat).
- **The Mixer shows what each strip carries.** A docked strip shows its effect count (● 3), and an
  insert you have not named shows, quietly after its number, what is routed to it ("2 Hats").

### Changed
- **The browser has three tabs: Patterns, Audio and Library.** Audio lists your own sounds
  (imports, recordings, audio with clips in the Playlist); the starter kit samples the Channel
  Rack plays stay in the rack, so a new project's Audio tab is empty.
- **Channel Rack steps keep their width.** Resizing the window shows more or fewer steps (the
  grid scrolls) instead of stretching or squeezing them.
- **"Automate on the playlist" uses a track that is free where the clip goes**, not only a track
  empty along the whole song; a new track is added at the bottom only when every track is busy
  there. The Playlist scrolls to the new clip.
- **Clip edges and automation points are easier to grab.** A clip's edge trims from a little
  inside it and from just outside it; automation points are bigger, and the first and last
  point sit whole inside the clip instead of half cut off by its border.
- **A right-click on empty Playlist space drops the selection** (the menu still opens).
- **The Channel Rack and the Piano roll share one window frame.** Each title bar ends with the
  same buttons in the same order: dock or float, maximize (Piano roll), close. The Piano roll's
  maximize was only a double-click on its title bar; it now has a button too.
- **Esc closes the window in front**, whichever kind it is. Before, the sample editor and the
  channel settings closed first even behind a Channel Rack or Piano roll you were working in.
- **F5 (or a click on the Playlist) tucks away every floating window**, the sample editor, the
  channel settings and the pitch editor included; F5 again brings them all back.
- **The Mixer is a window like the Channel Rack and the Piano roll.** It has the same title bar:
  float it as a window or dock it back at the bottom, maximize it over the whole workspace
  (or double-click its title bar), and × hides it. **F9 shows and hides the Mixer**, as in FL
  Studio; floating behind other windows, F9 brings it to the front first. Esc hides it when it
  is the window in front. The View menu has *Dock Mixer at the bottom* and *Maximize mixer*.
  The separate Mix view with its Back button is gone: maximize does the same.

### Fixed
- A channel's window opened from the Channel Rack (a click on its name) appeared behind the
  rack, as did the Piano roll opened by a double-click. Every window now comes to the front
  before what was clicked inside it opens another.

## 0.9.18 — 2026-11-16

### Added
- **Chord tools in the Piano roll.** New **Chord stamp** tool (C): pick a chord type (18, from
  major and minor through 9ths to power chords) and an inversion, then click the grid — the
  chord is written with the clicked key as its root; clicking the same spot again replaces it,
  and right-click removes the whole chord. The roll ghosts the chord under the pointer and its
  status bar names it. In the **Tools** strip, *Chord* harmonizes selected single notes into
  chords (diatonic in the project key, or a named type spelled by interval), and *Progression*
  generates one chord per bar from templates like Pop, the minor loop, Trap, Andalusian and an
  8-bar canon — or a seeded *Chance* walk — with optional **Voice-lead** that picks inversions
  so the chords move as little as possible. The same verbs work headless: `wave notes stamp`,
  `wave notes chord` and `wave notes progression` (with `--degrees "0:5:2:6"` for arbitrary
  chord sequences).
- **Plugin windows open straight away, with WAVE's header on top.** Click a plugin instrument
  in the Channel Rack or a plugin effect in the mixer and its own interface opens at once, like
  in FL Studio: a slim WAVE bar on top shows the name, a gear opens WAVE's settings for it
  (parameters, volume, pan, routing) and × closes it. Click the instrument again to close it.
- **Plugin windows on Linux.** VST3 plugins (such as Vitalium and the DISTRHO and ZAM
  plugins) and LV2 plugins with their own interface (such as x42, ZAM and Dragonfly) now show
  their windows on Linux too, also under Wayland through XWayland. LV2 plugins whose interface
  needs GTK or Qt keep WAVE's parameter list.
- **Pattern previews in the Project tab.** Each pattern in the list shows its notes in
  miniature: drum rows and melodic lines laid out like its clips in the Playlist. Its icon
  comes from the instruments it plays, so the patterns made by *Split by channel* read at a
  glance.
- **Playback uses all your CPU cores.** Synths and mixer effect chains are processed in
  parallel while the song plays, like FL Studio's multithreaded processing. A song the size
  of an FL demo project takes about a third of the time per audio buffer that it took before,
  which leaves room against dropouts while you edit. The sound is bit-for-bit the same.
- **Metronome, count-in, input monitoring and the computer keyboard as piano** are in the
  View menu too.
- **The Channel Rack's mixer box works like the one in the sample editor.** Scroll over it to
  route the channel to the next or previous insert, and double-click it to show that insert in
  the mixer. A single click still opens the list.

### Changed
- **The toolbar fits any window size.** On a smaller window the least needed controls step
  aside one by one: the loop readout, the BPM label, count-in and monitoring, the metronome,
  then the panel buttons. Each is still in the View menu or on its key. Nothing is cut off at
  any width.
- **Recording works like FL Studio: nothing to arm.** Press R and Space: the recording goes to the
  first track that has room from the playhead on, or to a new track when every track is in use
  (undo removes that track with the take). The record button on every track is gone; a track's
  menu still has **Record into this track** for recording more takes over what it holds. While
  Record is on, the toolbar shows where the recording will go.
- **Right-click Record to choose what it records: Audio, Notes or both.** In PAT mode, with Notes
  ticked and a MIDI keyboard connected, Record + Space loops the current pattern and adds what you
  play to it, one undo step per recording. Other recordings run the song, and the PAT/SONG switch
  changes to SONG so it shows what plays. With only Notes ticked, the microphone stays closed.
- **Record notes from the computer keyboard** (Ctrl+T, also in the Record menu), with no MIDI
  keyboard needed, and **quantize recorded notes** to 1/16, 1/8 or 1/4 (Record menu → Quantize
  notes). Starts snap to the grid and lengths stay as played.
- **After a recording, a notice says what landed where**, for example "Recorded Take 3 on Pad",
  with **Delete**, and **Show takes** when the recording added takes.

### Fixed
- **The metronome clicks in PAT mode.** It was silent while a pattern looped and seemed to start
  only after switching modes.
- **PAT/SONG always shows what plays.** In SONG mode with an empty playlist, Space played the
  pattern while SONG stayed lit. The switch now changes to PAT, and a notice offers **Add to
  playlist**, which puts the pattern at bar 1. A quick switch between modes no longer flips back.
- **The sample editor no longer sticks over plugin windows.** Clicking an effect or plugin window
  now brings it in front of the sample editor (and the channel settings window); clicking the
  editor brings it back on top.
- DISTRHO-based plugins (Vitalium and others) can now talk between their engine and their
  interface: knobs and displays stay in step.
- **Browsing big sample folders works again.** In a folder with many groups, opening a group
  further down the list could show only a "search to narrow the list" note instead of its
  files. The library list is now virtualized: it draws only the rows on screen, so any folder
  browses fully whatever its size, and a folder beyond the 5000-file walk limit says so
  instead of ending silently.
- **Starting the song while a pattern loops with Record on** now ends the pattern recording and
  plays the song. Before, the song did not start until you stopped first.
- **Changing the pattern loop range while recording in PAT mode** keeps your notes where you
  played them. Before, notes played after the change could land on the wrong steps.
- **Quantized notes stay on the grid on every pass of the loop**, also when the loop is not a
  whole number of grid steps long.
- A pattern loop can no longer start during a notes-only song recording, which left the
  recording stuck until Stop.
- **Linux and macOS: fewer dropouts with multi-core playback.** The audio worker threads now run
  at real-time priority like the audio callback, where the system allows it.

## 0.9.17 — 2026-11-15

### Added
- **Trap sounds and melodic loops in the library.** 38 new sounds you can use freely: five
  808s tuned to their root, kicks, snares, claps, open and closed hats, percussion, impacts,
  risers and sub drops, and a new Loops group of ten keys, piano, pluck, guitar, pad and flute
  loops with their tempo and key in the name.
- **Drop a sample from anywhere onto the Channel Rack.** Drag a file from Explorer or your web
  browser, or a sample from Browser ▸ Project ▸ Audio: on a channel's edge it becomes a new
  sampler there, on its middle it replaces the sample, below the channels it is added at the
  end. The channel it lands on lights up while you drag.
- **Export in place.** Right-click a clip (or press Ctrl+Alt+E) to render the selected clips,
  with their mixer effects, into one audio clip on a new track right below them; the originals
  are muted, and Ctrl+Z undoes it all.
- **Drag effects between mixer channels.** Drag an effect onto another mixer strip to move it
  there (with Ctrl to copy it), or drag the effect list's header to move the whole chain.
- **Stop twice to silence everything.** A second Stop (or Ctrl+H) cuts reverb and delay tails,
  held notes and the preview at once, without a click.
- **Windows at a click.** Buttons for the Browser, the Channel Rack and the Piano roll sit in the
  toolbar and light up when open. Click the pattern name in the toolbar, or a pattern in the
  Browser, to see it in the Channel Rack; switching patterns shows a closed rack.
- **Double-click to jump to the mixer.** Double-click the header of a sample or channel window,
  or a track's icon, and the mixer opens on its channel.
- **Double-click a sample in Browser ▸ Project ▸ Audio to hear it.**
- **Live coding from a text file: `wave watch song.txt`.** Write the song as `wave` commands
  in a file (tempo, step patterns, effects…), start the loop and save: the song changes while
  it plays, every time you save. The file is the song: remove a line and its effect is gone.
  Each save is one undo step; a mistake in the file changes nothing and the terminal names the
  line; an edit you make in WAVE meanwhile is not overwritten. Without the app,
  `wave -p song.wave watch song.txt --render preview.wav` bounces a preview on every save.

### Changed
- **A sample's sound is shared by all its clips**, as in FL Studio: volume, pan, pitch,
  normalize, reverse and the mixer channel set in the sample window change every clip of that
  sample. "Make unique" splits one off.
- **The mixer channel set in a sample window belongs to that sample**, not to the whole
  playlist track (the track's own routing is still in the track menu).
- **The song loops as soon as the last clip ends**: an audio file a hair longer than its bars
  no longer adds an empty bar.
- Track numbers are gone from the playlist headers.

### Fixed
- **Notes you play are heard at once** while the song is stopped. With a long look-ahead effect
  such as the Vocal Rider in the mix, a plugin instrument could sound up to 1.6 s late.
- **"Open plugin GUI" opens the plugin's window in front of WAVE.** It could open behind it and
  look like nothing happened; the button now also follows the window when you close it, and a
  plugin with no window of its own (WAVE Demo Synth) says so.
- Hosted VST3 plugins can no longer repeat their previous block of audio, and effects no longer
  do extra work on the audio thread.

## 0.9.16 — 2026-11-15

### Added
- **WAVE Demo Synth comes with WAVE.** A small VST3 synth (saw, square or triangle through a
  resonant filter, with an envelope) is in the Channel Rack's "+" menu under "Plugin
  instruments (VST3)" right after installing, so you can try plugin instruments before you own
  any. The mod wheel opens its filter.
- **Play your VST3 instruments in the Channel Rack.** Serum, Analog Lab, Vital and the other
  synths you have installed are listed under "Plugin instruments (VST3)" in the Channel Rack's
  "+" and "Replace" menus. Draw notes for them in the Piano roll or the step sequencer, play
  them from your MIDI keyboard (sustain, pitch bend and mod wheel included), open their own
  window from the channel's settings, and export the song with them. Your sound is saved with
  the project. A plugin that is missing on another computer keeps the channel and its notes
  and is marked in the rack.
- **Ask AI how to do something (F1).** Click Ask next to the menus, press F1 or pick Help → Ask
  AI, and type your question, e.g. "can I reorder the effects on a mixer track?". It opens
  ChatGPT with the question and your WAVE version, and since WAVE is open source it checks the
  code and answers with steps. Prefer DeepWiki? Switch to it: your question is copied, paste it there.
- **Icons in the menus.** Every command in File, Edit, View and Help now has an icon.
- **Use LV2 effects on Linux.** WAVE finds the LV2 plugins installed on your system (for example LSP,
  x42, swh and others) next to your VST3s: pick one from Plugins in the effect picker, edit it in
  WAVE's parameter list and automate it. Its settings are saved with the project. Needs liblilv
  (installed with the .deb and .rpm packages; WAVE tells you what to install when it is missing).
- **Plugin delay is compensated.** VST3 and LV2 effects that report a latency (lookahead
  limiters, linear-phase EQs) now stay in time with the rest of the mix.
- **Dock the Channel rack and the Piano roll.** Click the dock button in a window's title bar,
  or use the View menu, to keep the Channel rack on the left of the Playlist and the Piano roll
  under it, so they never get lost behind other windows. Drag their edges to resize them.
  F6 and F7 show, focus and hide a docked panel, and your layout is kept after a restart.
- **Mix view (F9).** Press F9 (or the toolbar's mixer button) to give the whole window to the
  mixer, with a level readout and what plays through each insert. Press F9 or Esc, or click
  Back to arrange, and your Playlist, docked panels and windows come back exactly as you left
  them. Effect windows stay on top while you mix.
- **Route channels to the mixer like in FL Studio.** Shift+click channel names in the Channel
  rack to select several, pick an insert and press Ctrl+L to send them all there, or Shift+Ctrl+L
  to give each its own insert from that one on (new inserts are added and named after the
  channels). Both are in a strip's right-click menu too, and one Ctrl+Z undoes them.
- **Chorus and Phaser effects.** A new Modulation group in the effect picker: Chorus (Chorus,
  Ensemble and Vibrato modes) and Phaser (2 to 12 stages), both with a rate you can sync to
  the tempo, a live display of what they do and presets to start from.
- **Save an insert's effects as an FX chain preset.** Save the whole chain of a mixer insert
  by name and load it onto any insert of any project, replacing what is there or adding to
  it. Loading is one undo step; rename and delete presets in place.
- **Import and export MIDI files.** File → Import MIDI file… (or drop a `.mid` on the Playlist)
  lists the parts in the file with the WAVE instrument each one becomes: drums become
  samplers, pianos WAVE Keys, everything else the closest synth preset. The parts you pick land
  on the Playlist as one pattern, with the file's tempo if you want it. A channel's menu
  imports one part into that channel. Export writes the whole song or one pattern as a
  standard MIDI file, one track per channel.
- **Find missing audio when a project opens.** When samples or recordings were moved, WAVE
  shows a Missing audio dialog: point it at a folder (subfolders included) and it relinks
  everything it finds, lets you choose when several files match, or locate a file by hand.
  Missing clips are marked FILE MISSING in the Playlist and a toolbar chip reopens the dialog.
  Each relink can be undone.
- **Export 16-bit WAV.** CD-quality WAV for the mix or stems next to 24-bit and 32-bit float,
  dithered by default.
- **Watch an export as it renders.** The Export dialog shows the file in progress with a live
  waveform, the bar being rendered, elapsed and remaining time, the peak level with a clipping
  warning, and which stems are done.
- **Copy, paste and reorder in the Channel rack.** Copy and paste a channel's notes from its
  menu, drag channels to reorder them, and drop a sample from the library between two
  channels to add it exactly there.
- **Switch to WASAPI when your ASIO interface is unplugged (Windows).** If the interface goes
  away, the audio notification and Settings → Audio offer Switch to WASAPI to keep playing
  through the default Windows output, and Retry ASIO once it is back.

### Changed
- The Channel rack and the Piano roll remember where you put them when floating, after a restart too.
- A short Channel rack or Piano roll hides its hint line at the bottom to leave room for the notes.
- The mixer under the Playlist has no title bar any more, so the Playlist gets more room. Drag
  its top edge down to collapse it to a thin handle; click the handle or drag it up to bring
  it back at the same height. View → Collapse docked mixer does the same.
- Mixer strips show one name row: the insert number and its name, with the effect count beside
  it. Inserts you have not named show just their number. The docked mixer keeps only the
  controls you need while arranging; the Mix view shows the rest.
- **Sung notes come out as the notes you sang.** The pitch editor keeps vibrato, drift, scoops
  and slides inside their note instead of chopping them into many short ones, splits a note
  you sing again on the same pitch, and keeps quick notes you actually hold. *Copy notes* now
  pastes a melody into the Piano roll that resembles what was sung, with far fewer stray notes.
  Clips whose notes you already edited keep them.
- *Copy notes* keeps the timing you sang instead of snapping to the 1/16 grid, which moved
  notes and dropped quick ones. The pasted notes stay selected: Quantize snaps them in one step.
- The Export dialog is grouped into "What to export" and "File format" and says what it will
  write: the file name or number of files, length, sample rate, format and estimated size.
  Sample rate and tail are remembered, and Enter starts the export.
- A sampler channel's window and the sample window are now one sample editor with the same
  controls in both places.
- Piano roll notes on a sampler stop at their length (or the end of the sample), in One-shot
  mode too. Step sequencer hits still play the sample to its end.

### Fixed
- WAVE recovers when a Focusrite USB interface is not connected: it waits for Windows to
  detect the interface before opening any ASIO driver instead of probing a missing device.

## 0.9.15 — 2026-11-14

### Added
- **Export stems as MP3.** Choose Stems and MP3 in the Export dialog, pick a bitrate,
  and get one file per mixer insert with sound, plus the optional master mix.
- **Share a project as a ZIP.** File → Export project as ZIP packages the project and its referenced
  audio so it can open from a new folder. Unzip it and open the included `.wave` file.
- **Shape sampler hits with Fade In and Fade Out.** Set fades at the edges of the selected
  sample region. Step sequencer hits ring out while piano roll notes can follow the sampler gate.
- **Edit vocal pitch from the command line.** Use `wave pitch` to inspect vocal notes, preview
  shifts and apply edits that open in WAVE's Pitch Editor.

### Changed
- The Playlist, Piano Roll and Pitch Editor share the same time ruler and overview controls.
- The `wave` command prints numbers with up to four decimal places.

### Fixed
- Ctrl-drag starts a selection rectangle in the Playlist even when you start over a clip.

## 0.9.14 — 2026-11-13

### Added
- **Edit and render projects from the command line without opening WAVE.** `wave new song.wave`
  creates a project, and `wave --project song.wave <command>` (or `-p`) runs any edit or read on
  the file and saves it back: change the tempo, write patterns, add effects, then
  `render --out mix.wav` or `--stems` for batch bounces, build servers and AI agents. `script
  edits.txt` runs many commands with one load and one save, and writes nothing if a line fails.
  `--dry-run` tries an edit without saving, `--save-as` writes a copy. A file the app has open is
  never overwritten behind its back.
- **Wrap effect tails on WAV loops.** Choose *Wrap* to hear the end of the delay and reverb at the start of the exported mix or stems. The file is one loop long.
- **Export 24-bit PCM WAV.** Choose it for the mix or stems and enable dithering if needed. WAV defaults to 32-bit float.
- **Open `.wave` projects from Windows File Explorer.** Projects have a document icon and open on double-click. If WAVE is already running, it brings the window forward and asks about unsaved changes before switching projects.
- **Tune a vocal to the melody you played in the piano roll.** Play a melody, sing along to it,
  then in the Piano roll press **♪ Vocal reference** (only the selected notes, or the whole
  channel) — the vocal's pitch editor opens with that melody as its target. Or open the pitch
  editor, choose *To reference* and pick the melody from *Melodies in the project* (they are
  listed by how well they fit what you sang). The vocal keeps its own timing: singing a little
  early or late is fine, the octave nearest your voice is used (a melody played an octave higher
  just works), in a chord the note nearest your voice is taken, and ad-libs with nothing played
  under them stay as sung. The melody is copied into the vocal, so changing the piano roll later
  does not change it until you press *Update*.
- **Correction you can understand: Strength, Speed and Flatten**, with one-click styles
  (Natural, Pop, Tight, Robot). *Speed* is how fast the voice is pulled onto the note — 0 ms is
  the hard "robot" step, around 50 ms tight pop, 100 ms and more keeps the singer's own scoop. The
  line under the controls says in words what *Correct* will do. A reference has its own Speed too.
- **Play and loop in the pitch editor like in the Playlist.** Click the ruler to move the start
  marker (while playing, playback jumps there), drag it to set the loop, double-click to remove
  the loop; Space or *Play* plays the song so you hear the vocal in the mix, and the view follows
  playback. *Solo* plays the vocal alone, with your edits, from the marker.
- **Pitch Correct one click away.** The pitch editor, the sample window and a sampler channel's
  window have a *Pitch Correct* button that puts the real-time tuner on that sound's mixer insert
  (with the editor's key and scale), or opens it when it is already there. The sample window also
  opens the pitch editor.
- **Main volume knob next to Play and Stop**, like FL Studio: it is the Master fader (drag, scroll,
  double-click for 0 dB, right-click to automate).

- **Reshape and generate notes in the Piano roll.** A *Tools* strip in the header humanizes,
  quantizes (optionally to the project's key), strums, fills a Euclidean rhythm, builds a drum
  groove or writes a melody in the key. Every tool has a *seed*: the same seed always gives the
  same notes, so you can try a few, keep the favourite and come back to it. The same tools are on
  the command line (`wave notes …`, `wave key`).
- **Copy sung notes to the Piano roll.** In the pitch editor, Ctrl+C or *Copy notes* puts the
  selected notes (or all) on the note clipboard; Ctrl+V pastes them into any pattern in time.
- **Full-screen Piano roll**, which remembers where you moved or resized it.

### Changed
- A more compact toolbar and pitch editor header. Playlist lanes show their mixer channel only
  when you routed them to one, and *Make unique* no longer creates a mixer insert.

### Fixed
- VST3 presets restore correctly on systems whose language writes decimals with a comma
  (German, Polish, Danish, French…): settings no longer jump to rounded values.
- Melody, Euclid fill and Drum generators replace the channel's notes: applying again (with a
  new seed or with notes selected) no longer stacks a second melody or doubles hits.
- Humanize and Strum leave very quiet notes alone, and scale-aware quantize no longer fails on
  the highest and lowest MIDI notes.
- The Piano roll's key and scale follow the project after undo or opening another project.
- Double-clicking the project that is already open in File Explorer no longer asks to discard its
  changes; WAVE no longer opens another project while recording; crash recovery is offered also
  when WAVE starts by opening a file.
- Closing WAVE, starting a new project or restarting for an update while a project is still
  opening now says why it waits.
- Pitch editor: *Update* melody appears and disappears correctly after Apply, Update and undo, and
  Space or Delete in its Key, Scale or Reference list no longer starts playback or resets notes.
- Command line: `wave bpm 90 --dry-run -p song.wave` edits the file, not the project open in the
  app (switches no longer swallow the word after them); `save --path` inside a script is refused
  instead of silently writing nothing; `wave new --force` never replaces a project the app has open.
- Loop takes keep their recorded ending when you stop on the boundary. Starting partway through a loop also keeps the start of every following pass.
- The pitch editor's preview now plays your pitch edits (it used to play the original recording).
- The reference list no longer offers drum hits and one-shots: only recordings in the playlist or
  a comp, at least a second long.

## 0.9.13 — 2026-11-12

### Added
- **Make unique for audio clips**, like FL Studio. Open an audio clip's menu (click or right-click
  the icon in its top-left corner) and choose *Make unique*: the clip gets its own copy of the
  sample ("Guitar #2", same file, nothing is copied on disk) on a new track right below, sent to a
  free mixer insert named after it, so you can put effects on that one clip. Selected clips of the
  same sample on that track go along. Other clips of the sample stay as they are; Ctrl+Z undoes it
  in one step. From the command line: `wave make-unique --clip ID`.
- **One sample window for audio clips and sampler channels**, like FL Studio. Double-click an audio
  clip and you get the same window as a Channel Rack sampler: the waveform (click it to listen,
  drag the markers for the part that plays and the corner handles for the fades), the file, then
  Reverse, Normalize and the knobs. The MIXER picker sits in the header of both, next to the close
  button; scroll over it to step through the mixer inserts.
- **Transpose audio clips ±12 semitones without changing their length.** PITCH and FINE in the
  sample window. It is rendered once in the background (the Playlist shows `+5 st …` meanwhile and
  the clip plays at its own pitch until it is ready) and saved with the song.
- **Fit an audio clip to 1 or 2 beats or 1, 2, 4 or 8 bars** with one click (*Fit to* in the sample
  window), like FL Studio's TIME → Beat/Bar. Keep pitch stretches it at the same pitch; Resample
  changes speed and pitch together. Lengths that would need more than ¼×–4× are greyed out.
- **Icons in Project → Audio**: every sample shows the icon its clips show in the Playlist.

- **Drop a library sample on a Channel Rack channel to replace its sample**, like FL Studio. The
  row lights up and the label says what will be replaced; the channel keeps its steps, notes and
  mixer routing (a synth or WAVE Keys channel becomes a sampler). Drop on empty rack space for a
  new channel.
- **The standard library grew from 50 to 148 sounds.** More 808 (long, boomy, deep and punchy
  kicks, four more snares, short and long open hats, deeper and brighter toms, a mid conga) and
  six 808 basses, one of them driven so it carries on small speakers. More acoustic drums
  (snares with and without wires, rimshot, cross stick, rope and field drums, group claps, floor
  tom, cymbal bell, choke) and hand percussion: congas, darbuka, frame drum, agogo, cowbells,
  guiro, vibraslap, sleigh bells, log drums, anvil, brake drum.
- **Orchestra.** Three orchestra hits (open, minor, major) built from strings, brass and
  timpani, a strings stab, a brass stab and pizzicato, all on C so they follow the notes you
  play; single notes of tremolo strings, cello, contrabass, trumpet, horn, flute and harp;
  timpani, concert bass drum, gong, tubular bell and an orchestral crash.
- **More tonal one-shots**, each tuned to its key: vibraphone, xylophone, balafon, kalimba,
  hand chime, harpsichord, upright piano, FM piano and clav, pipe organ, tenor sax.
- **FX.** Cymbal swells (short and long) and a bass-drum swell for build-ups, timpani and snare
  rolls, wind chimes, a bell tree and a zap.
- **Search in the Library.** Type in the field above the list: several words must all match
  the name or the group ("808 bass", "orchestra hit"). It looks in the standard library, your
  installed kits and your folders at once.
- **Browse samples with the keyboard.** ↑ and ↓ move through the list and play each sample;
  Enter adds the one you are on as a sampler channel.

### Changed
- **Play, stop and record come first in the toolbar**, right after the project name.
- **The sample window has no Preview, Trim, Pitch… or Tempo / key… buttons any more.** Click the
  waveform to listen. *Trim to the part that plays*, *Edit pitch…* and *Detect tempo and key…* are
  in the clip's menu (the icon in its corner).
- **PAT / SONG switches what is playing**, like FL Studio: while the song plays, PAT (or L) loops
  the current pattern straight away, and SONG goes back to the song, with no Stop in between.
- **The Piano roll zooms out further**: until the whole pattern and the empty bars after it fit.
- **The Library tab is easier to read.** Groups are rows with their own icon, colour and file
  count that open and close with a click anywhere on the row; the open/closed arrows are
  drawn clearly instead of the tiny grey marks. Every sample carries its group's icon, your
  own folders get icons from their names (kicks, snares, hats, bass, vocals …), and the
  standard library has its own section above the kits you can download.
- **Pitched samples show their key** (G#1, C4 …) in the Library, the key a sampler channel
  made from them is rooted at.
- The installer is about 11 MB larger: the new sounds ship inside WAVE and need no download.

### Fixed
- **A new pattern plays at once.** Making or picking a pattern while a pattern loops could keep
  playing the old one until Stop.
- **808 drums get a drum icon.** "808 Kick", "808 Snare" and the like showed the bass icon.

## 0.9.12 — 2026-11-12

### Added
- **Export stems.** *Export → Output: Stems* writes every mixer track that has sound as its own
  WAV, named after the track, with one folder pick, like FL Studio's *Split mixer tracks*: no more
  soloing and bouncing one track at a time. All files have the same length and start together, so
  they line up in another project or DAW. A stem is the track after its own effects and fader,
  before the master; *Master* adds `Master.wav`, the whole mix with the master effects. Muted
  and empty tracks are skipped, solo is ignored, and a cancelled export leaves no half-written
  files. The same from the command line: `wave render --stems --out folder/`.
- **Stretch audio clips in the Playlist.** Drag an audio clip's edge to make it longer or shorter.
  Trim | Stretch (Shift+M) decides what the edge does: in Stretch mode the clip plays slower or
  faster (¼× to 4×) and keeps its pitch. The stretch is rendered once, in the background, when
  you let go; the Playlist shows which clips are still working.
- **Warp: draw how time and volume move over every bar.** A new effect for stutters, rolls,
  half-time, tape stops and starts, reverses, scratches (time) and gates, trance gates and
  sidechain pumps (volume). Each effect holds 16 time and 16 volume slots, ready-made and
  editable: click a slot to edit and play it, drag points on the map (the slope is the speed,
  the dashed line is "stopped", the grey lines are "reversed"), right-click a point for its
  shape or a musical speed (×½, −7 st, stop, reverse). Change slots over the song with an
  automation clip, or live; Trigger sync waits for the next 1/16 … bar, One-shot plays one bar
  and returns, Hold loops the previous or the next bar. Jumps are de-clicked, and drum hits
  keep their attack.
- **A library of 86 ready-made Warp maps.** Right-click a slot → *Library*: stutters, rolls and
  build-ups, half-time, tape stops and brakes, reverses, scratches, glitches (time), and
  sidechain pumps, gates, trance gates, fades, mutes and tremolos (volume).
- **Three new automation curve shapes:** pulse (square), wave and half sine (tape stop / start).

### Changed
- **The Delay is now a full echo unit.** Its time is set in beats ("1/2 beat", "1 1/2 beats",
  triplets and dotted) and follows the song tempo, even tempo changes; or in ms. Inside the
  feedback loop: a resonant filter (LP/HP/BP), sample-rate and bit reduction, a saturator or
  limiter you can drive into self-oscillation (feedback up to 125 %), diffusion that smears
  repeats into a cloud, and an LFO for tape wow, chorus or filter sweeps. Mono, stereo with an
  offset, ping-pong, or no echo at all (a filter / lo-fi / drive unit). Repitch glides the
  pitch when the time changes, like tape; Keep pitch never bends it. Projects with the old
  Delay sound the same.
- **WAVE opens its window right away.** It no longer waits for your last project to load before
  showing anything: the window appears at once and the project comes in while the interface
  starts, so a big session is ready sooner and there is no more clicking the icon again.
- **A much smaller download.** The installers no longer carry the parts of the piano recordings
  that never play (each note rings at most 9 seconds), so the WAVE Keys piano takes about 23 MB
  instead of 138 MB. It sounds the same.
- **One Windows installer.** Releases have only `setup.exe` now. If you installed WAVE from the
  `.msi`, uninstall it and install the `setup.exe` once; updates then arrive by themselves.

## 0.9.11 — 2026-11-12

### Added
- **Your work survives a crash, even before the first save.** A project you never saved is
  copied aside at every autosave (Settings → General → Autosave, every 2 minutes by default).
  If WAVE closes unexpectedly, the next start offers it back: *Recover*, *Delete copy* or
  *Not now*. It opens as an unsaved project, so Ctrl+S asks where to put it.
- **The previous save is kept.** Every save first keeps the file it replaces as
  "Song (backup).wave" next to your project. It opens like any project.
- **JACK on Linux.** Settings → Audio → Driver → JACK uses JACK or PipeWire's JACK at the rate and
  buffer the server runs at. The ALSA audio thread now asks for real-time priority, so small
  buffers drop out less.

### Changed
- **Songs can be four times longer:** 512 bars instead of 128 (almost 12 minutes at 174 BPM).
- **VST3 on Linux says what it can do.** Plugin windows are not available on Linux yet; the
  effect window shows a note instead of a button that failed, and you edit the plugin with
  its parameter list.

## 0.9.10 — 2026-11-12

### Added
- **Automation you edit right on the clip, with curves.** No more double-click to start
  editing: drag any point straight away (Shift locks the value, Ctrl the time, Alt skips the
  snap). Drag the dot halfway between two points to bend that stretch; right-click a point for
  *Single curve*, *Double curve (S)*, *Hold* or *Stairs*, or to type in an exact value in the
  control's own unit ("-6 dB", "1.2k"). Right-click empty space to add a point, double-click a
  point to delete it, Ctrl+drag to select several and move or delete them together. Values show
  as the knob shows them while you drag. What you see is exactly what plays.
- **Piano roll: To new pattern (Ctrl+Shift+X).** Select notes and move them into a new pattern
  in the same place. The playlist keeps playing them: every clip of the old pattern gets a clip
  of the new one on a free track below. One undo step.
- **Stacked clips are visible.** Where clips on a track overlap, the header is hatched; a clip
  that hides others completely shows "×2", "×3"…, and clicking it says so.
- **Audio comes back by itself.** If the audio device or driver stops (PipeWire/ALSA restart,
  an interface unplugged), WAVE reopens it and tells you, instead of freezing the transport
  until you change the audio settings.

### Changed
- **Picking or making a pattern from the toolbar opens the Channel Rack.** Browsing to a
  shorter pattern no longer shrinks the rack, and it reopens as wide as you left it.
- **A closed hand while you drag.** Clips, notes and windows show the grabbing cursor for the
  whole drag (it used to stay an open hand).

### Fixed
- **Opening a saved project failed** with "undefined is not an object
  (…hasOwnProperty…)". Missing audio files are now listed when a project opens.
- **Cancelling the save dialog no longer loses work.** "Save" in the unsaved-changes question
  followed by Cancel used to go on and discard the project.
- The mixer no longer leaves a grabbing cursor behind after you reorder effects.

## 0.9.9 — 2026-11-11

### Added
- **Move around like in FL Studio.** Middle-button drag pans the playlist and the Piano roll;
  the view scrolls by itself when you drag a clip, a note or a selection box to its edge;
  Page Up / Page Down zoom at the pointer, Shift+1 / 2 / 3 are zoom presets, Shift+4 shows
  everything, Ctrl + right-drag zooms to a box and Ctrl + right-click goes back.
- **Piano roll:** it follows the playhead; Alt + wheel over a note changes its velocity;
  Shift or Ctrl pressed while dragging locks the pitch or the time; Ctrl+Q quantizes and
  Ctrl+L makes notes legato; double-click a note for its properties; Shift+I inverts the
  selection and Ctrl+click on a piano key selects every note of that pitch. New notes take
  the velocity of the last note you touched, like its length.
- **Channel Rack:** Ctrl+click on a channel's light solos it, Alt + Up / Down moves the
  channel, Ctrl+C / X / V copy steps between channels and patterns, and the wheel over the
  title bar switches pattern.

### Changed
- **The playlist deletes with a right-click, like FL** (right-drag deletes what it crosses).
  A clip's menu now opens from the icon in its top-left corner.
- **A beat plays on the first Space.** New installs start in PAT mode, and in SONG mode an
  empty playlist plays the pattern you are editing instead of silence.
- **Notes sound while you draw them** (Settings can switch that off).
- **The Channel Rack sizes itself and has room to breathe:** taller rows, bigger steps and a
  margin around the grid. Its width follows the pattern's length in both directions and only
  scrolls once it spans the screen; it grows when you add a channel.
- **The Piano roll opens over the whole work area**, like FL's. Double-click its title bar to
  switch between that and a smaller window. Both windows reopen where you left them.
- A double-click on a pattern always opens the Channel Rack (it used to open the Piano roll
  instead when only one channel played the pattern).
- **Split by channel adds the tracks it needs** instead of stacking clips on the last track.
- **Playlist tracks in a new project are plain lanes**, as in FL: none is tied to a mixer
  insert any more (they play into the master). Send a track to an insert from its header when
  you want to; existing projects keep their routing.
- Stop works like Space; pressing it again while stopped goes back to the start of the song.
- Paste on the playlist lands right after what you copied, and keeps chaining.
- A project with nothing on the playlist opens on the Channel Rack.
- Tool, snap, zoom, follow and the panel layout are remembered between sessions.
- Selecting a channel selects its mixer insert; mixer strips also name the channels routed to them.
- Slate theme: much higher contrast.

### Fixed
- **Interface scale:** at 110 % and above the bottom of the window (the mixer) was cut off.
- **Autosave never ran** until its setting was changed once.
- **A sample could show another sample's waveform** after opening or creating a project.
- Escape closes Export, Settings and the channel window; a rename is kept when you click
  elsewhere; the delete button of an effect no longer fires on the way to the bypass light.
- Keys typed in the Piano roll no longer switch the playlist's tool behind it, and the typing
  keyboard no longer turns itself back on at start.

## 0.9.8 — 2026-11-11

### Added
- **Menus: File, Edit, View, Help.** New, open, save, export and settings live in File; undo,
  redo and the clipboard in Edit; the browser, mixer, Channel Rack, Piano roll, follow and
  zoom in View; shortcuts and updates in Help.
- **Piano roll scrollbars that zoom.** Drag a bar to scroll, drag either end of it to zoom
  time or key height. The keys are taller by default.
- **Shift+drag clones notes** in the Piano roll: the selection (or the note under the pointer)
  is copied and the copies move. Shift+click still adds a note to the selection.
- **Hear what you click.** Holding a key on the Piano roll keyboard plays it, and sliding
  across the keys follows; a click on the waveform in a sampler channel's window plays the sample.
- **Slate theme**: a lighter dark theme (Settings -> Appearance).
- Icons for every instrument and preset in the add-channel menu.

### Changed
- **The status bar at the bottom is gone**, so the playlist and mixer get its space. Messages
  and the tool hint now sit in the toolbar under the menus; the transport is centred.
- **Bigger Channel Rack steps** with more room between them and a gap after every beat.
- A right-click on the mixer sends the floating windows behind, like a click on the playlist.
- **Patterns in the browser are bigger, coloured blocks** with their own right-click menu:
  open, rename, clone, split by channel, add or remove a bar, colour, delete.
- A right-click anywhere in the Piano roll clears the selection.

### Fixed
- **Piano roll: a note dragged past the end of the pattern no longer jumps around.** The
  pattern still grows to fit, but the view keeps its scale while you drag.
- **Trimming, fading, splitting and clip volume work on the whole selection.** Drag the edge
  or the fade handle of one selected clip and every selected clip follows; *Split here* and the
  clip volume buttons in the clip menu do the same.
- **A new selection box on the playlist replaces the old selection** (hold Shift to add to it).
  With the pencil, Ctrl+drag used to keep adding, so a selection never went away. Ctrl+click
  on a clip toggles it with the select tool too.
- **Short clips can be moved again.** A clip a few pixels wide was all trim zone; now narrow
  clips keep a body to grab, and a plain click on an edge or a fade handle changes nothing.
- **After Space, the keyboard stays in the Piano roll or Channel Rack.** Delete, Ctrl+C / V and
  the tool keys used to go to the playlist after a play / stop and could delete a clip there.
- Piano roll: picking a grid, key or channel from the lists no longer leaves the arrow keys
  and Delete stuck in that list; switching pattern clears the note selection.
- Channel Rack: painting steps into the greyed extra bar no longer shifts the grid under the
  pointer.

## 0.9.7 — 2026-11-11

### Added
- **A standard library of samples, built in.** Fifty drum, percussion and tonal one-shots
  (808 and acoustic kicks, snares, claps, hats, cymbals, toms, congas, shakers, an 808 bass,
  marimba, glockenspiel) are in the Library tab from the first start: no download. Drag one onto
  a track for an audio clip, onto the Channel Rack for a new sampler channel, or onto an open
  sampler to swap its sample. The "+ Channel" menu lists them too.
- **A real sampler in the channel window.** Drag the start and end markers on the waveform to
  pick the part that plays; Reverse and Normalize; transpose and fine tune; a volume envelope
  (attack, decay, sustain, release) drawn over the waveform; One-shot (drums: the sample rings
  out) or Gate (bass and melodies: it stops with the note); and cut groups, so a closed hi-hat
  silences the open one.
- **EQ: a band bank beside the graph.** Each band has a shape button, a gain slider and
  FREQ and BW knobs next to the curve; bands that are switched off no longer clutter the graph.
  New presets that only cut: below 20 Hz and above 18 kHz, low cut 80 Hz, low cut 150 Hz
  (vocal), high cut 10 kHz.

### Changed
- **Kick, Clap, Hat and Bass are samples now.** The built-in synthesised instruments, which had
  no waveform and no settings, are gone. A new project starts with Kick, Clap, Hat and Snare
  samplers from the standard library, and you can see and edit each of them. Songs saved with
  the old instruments open with the closest library samples and sound different.
- Drum samples start exactly as recorded: the sampler no longer fades in the first 2 ms, which
  dulled the attack.
- Projects that use library samples open on any computer: they no longer store where the
  library is installed.
- WAVE starts with an empty project (eight tracks, the starter kit and an empty Pattern 1)
  instead of a demo beat.
- A click on the playlist's time ruler switches from PAT to SONG; a pattern loop that is playing
  carries on as the song from there. PAT is shown amber and SONG green.

### Fixed
- A click on a channel's mini piano roll now brings the Piano roll to the front instead of
  leaving it behind the Channel Rack.

## 0.9.6 — 2026-11-11

### Added
- **Patterns like FL Studio.** The current pattern is picked in the toolbar (menu, mouse
  wheel, Num 1-9, + / -); F4 jumps to the next empty one, F2 renames, Shift+Ctrl+C clones.
- **Channel Rack (F6) and Piano roll (F7) are windows of their own.** The rack has compact step
  buttons, a greyed extra bar (click there to make the pattern longer), a graph editor (G) for
  each step's velocity and key, and *Replace* to swap a channel's instrument while keeping its
  notes and routing. The effect picker moved to Shift+F9.
- **Piano roll for every channel**, drums included. Notes of the pattern's other channels show
  as ghost notes (double right-click one to switch to it), and drawing past the end makes the
  pattern longer: its length follows the notes.

### Changed
- **Much smoother editing in big songs.** Drawing and dragging notes in the Piano roll and the
  Channel Rack, turning a channel's knobs and moving a track fader no longer redraw the whole
  playlist (about 3x the frame rate on a 64-track, 1400-clip song).
- **Zooming the playlist stays fluid** on heavy songs: the view follows the wheel at once and
  sharpens when you stop.
- Resizing or opening the mixer no longer redraws the playlist on every frame.

### Fixed
- **Lower CPU after a phrase ends.** Effects fading out on silence (reverb and delay tails,
  filters) could cost more than the music itself; that part of the load is about a quarter lower.
- Dragging one clip on a big song sometimes redrew the whole playlist on every step.

## 0.9.5 — 2026-11-11

### Fixed
- **Chords from the computer keyboard and MIDI keyboard.** Keys you play live now sound
  through the instrument's own mixer track, exactly like the piano roll. Before, they went
  through the track armed for recording (in the starter project the Vocal track, with its
  compressor), which squashed chords and made them sound unnatural.
- **Shift+click selects notes in the piano roll with any tool.** With the pencil, Shift+click
  used to move the clicked note and drop the rest of the selection, so Ctrl+C copied only one
  note. Shift+click now adds or removes a note, Shift+drag adds a box of notes.

## 0.9.4 — 2026-11-11

### Fixed
- **Chords sound like their notes.** Playing several keys at once on the Synth or WAVE Keys
  no longer changes the sound: every note in a chord now sounds exactly as it does alone.
  Before, each new key pulled the others down and the tone pumped and thinned out.
- **Drive on chords.** Poly synth presets with drive (plucks, Keys Dance, Future Chord, arps,
  Brass and more) now saturate each note on its own, so chords stay clean instead of turning
  into a gritty mush.
- **Glide on chords.** With glide on a poly patch, the notes of a chord no longer slide from
  one another: they all glide from the note you played before the chord.

### Good to know
- Poly synth patches and WAVE Keys now play 12 dB quieter, so a full chord fits without
  clipping. Turn the channel up if a single line feels quiet.
- In older projects, pick a drive preset again to get its new per-note drive.

## 0.9.3 — 2026-11-10

### Added
- **Updates inside the app.** WAVE checks GitHub for a new version a few seconds after it
  starts, then every few hours while it stays open. When one is found, a small
  **Update 0.9.x** button appears in the status bar: it shows what is new, downloads the
  installer in the background (you keep working) and only restarts when you say so.
- **What's new after every update.** The first time you start a new version, its release
  notes open once, including the versions you skipped. Settings → General → Updates opens
  them again at any time.
- Settings → General → **Updates**: current version, **Check for updates**, and a switch for
  the automatic check.

### Good to know
- This is the first version that can update itself: install it by hand once, later versions
  arrive in the app.
- Updates are signed; WAVE refuses an installer whose signature does not match.

## 0.9.2 — 2026-11-10

### Added
- **Automate every knob.** Right-click any knob for *Automate* on the playlist, *Select
  automation clips* and *Reset to default*. New automation targets: channel volume and pan
  (Channel Rack), every synth parameter, the WAVE Keys panel, and an audio clip's own gain
  and pan.

### Fixed
- Changing the song during playback no longer drops automated values for a moment (a full
  0 dB blip on the first block after an edit).

## 0.9.1 — 2026-11-10

### Fixed
- **WAVE Keys and the Synth no longer clip on chords.** Both pass an output limiter at -1 dBFS;
  a single note keeps its level.
- **Smoother playlist drags.** Moving clips, dragging the loop range and rubber-band selection
  only repaint what changes (about 60 fps on a 64-track, 1400-clip song instead of 39).

### Added
- **Half-Speed** effect: a tempo-locked slow-down (1.5x / 2x / 4x per loop window).
- 14 new synth presets, harder basses and wider leads.

## 0.9.0 — 2026-11-10

### Added
- **English interface by default, Polish in Settings.** About 1 280 strings are translated.
- New app icon.
- Windows installer built with ASIO and the WAVE Keys piano included.
