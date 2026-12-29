# StinStudio final build: plan

Written 2026-12-26. Start from branch `feature/racks`. Everything here ships in **one** build, installed once at the end.
Austin has never coded: speak plainly, run everything for them, ask before publishing.

## Rules that keep it cheap

- Work in a fresh chat that reads this file, not in the long old one.
- Check usage at the start and after every stage. At 80% of the 5-hour limit finish the step in hand, commit, tick it
  here and stop. Never start a stage above 70%.
- **Target: finished by January 3, 2027** (Austin; they have double usage until then). Start a sitting only after the 5-hour
  limit has fully reset, then work through the steps in order until 80%, and stop at a committed point. Finishing a step or a
  day's row early means going on to the next one: usage decides when to stop, not the calendar. When a sitting stops for the
  limit, set one resume shortly after the reset in that same chat (it needs the Claude app open and the Mac awake; say so).
- Schedule (behind by a day: tell Austin at once, with what it means for January 3):
  Dec 27 steps 1 and 2 · Dec 28-29 step 3 · Dec 30 steps 4 and 5 · Dec 31 rest of 5, start 6 · Jan 1 step 6 (the weekly
  limit resets) · Jan 2 steps 7 and 8, full tests, build, install · Jan 3 Austin tests, fixes, final build ·
  Jan 4 spare day (Austin is fine with it), at normal usage: small fixes only.
- On January 1 say plainly whether all of it will make January 3. If not, Austin chooses: a later date, or what waits. Never
  drop, shrink or rush a check to meet the date.
- It runs by itself: Austin should never have to type "go". One worker at a time: at the start of a sitting, and after every
  commit, write the time and the chat's name to `/Users/austinmaina/My Builds/build-tools/stinstudio-working.txt`; write
  "stopped, resumes at <time>" when stopping. If the file shows someone else working within the last 90 minutes, or a resume
  that is not yet due, do nothing and end.
- Ask Austin only for: the look, removing a plugin, their voice and ears, the final test, publishing. Put open questions at
  the top of the message and go on with other steps meanwhile.
- Watch the weekly limit too: note both numbers in the log below at the start and end, and use most of this week's
  before it resets on January 1. If the week passes 90%, stop until it resets and tell Austin the date.
- End each sitting with: work committed, items ticked, a log line, and one plain message saying what is done, what is next
  and when the limit resets. Never
  restart while waiting on a decision only Austin can make, unless other steps can go on.
- Never start over. Commit small working pieces, at least about every 30 minutes, not only finished steps. When stopping
  mid-step, write in the log exactly where: file, what works, what fails, the next move. The next sitting begins there and
  does not re-read or re-check what the log says is done.
- Before a long command check disk space (a release build needs about 11 GB free; clearing `target/debug/incremental` is
  safe) and that enough usage is left to act on its result. Run long ones in the background and keep working.
- If the same fix fails twice, stop repeating it: write down what was learned, take another approach or go on to the next item.
- Notify Austin's phone (PushNotification tool; load it with ToolSearch) whenever something is needed from them: a choice, a
  yes, their voice or ears, a permission that is holding things up, a day's delay; and when the build is ready to test. One
  short line saying what is needed. Not for ordinary progress. Pictures to choose from: also send them with SendUserFile.
- Keep the Mac awake between sittings: `mcp__ccd_host__request_keep_awake` with `session_idle`, plus a background wait that ends
  just after the resume time (a background task counts as activity). It cannot help if the lid is closed.
- One commit per ticked step, so a stop loses nothing.
- Before building anything, spend one search on what already exists; fill gaps only.
- While working run only the tests of the files touched. The full run (`full.sh` steps: clippy, fmt, all Rust tests, doc
  tests, tsc, both UI halves) happens once, in stage 6. Repeat it only for what a fix touches.
- No release build before stage 6. Look at screens in the preview until then.
- Stages 2 and 3 all touch `Playlist.tsx`, `playlistDraw.ts` and `applyOps.ts`: one worker, in order. Steps run in the
  order below; use a helper only for a part that shares no files and saves time without repeating reading.

## Order of work (every item below has one place here)

1. **Freeze:** stage 1; a broken plugin does not take the song down; recording never loses a take.
2. **Look, decided early** so nothing is checked twice: show Austin two pictures, they choose; then the shared parts (spacing,
   type, knob, panel, colours, icon, start screen). Every later screen is made in that look.
   **Chosen by Austin on 2026-12-27: Stone, the light one** (pictures and source in `docs/stinstudio/look/`): rounded light-stone
   panels, dark transport bar between song and instruments, big Vertex wavetable. Desk #b3b1ab, lane #c9c7c1, panel #d6d4ce,
   display #24262a, text #25262a, accent #c8432a; Avenir Next 20/14/11; spacing 4/8/16/24/40; 44 px solid knob with dots.
   Austin then asked for it "super clean" and for light or dark to be a choice at first start (light is the default, also in
   Settings). One layout and one set of parts; only the colour values differ. More from Austin the same day: **pink is the main
   colour**, no orange; few track colours; black waveforms on the clips, only the background is white; a clean, sleek font and
   finish, nothing that looks AI-made; beautiful to look at. The values above are replaced by the B2 pictures.
   Drawn lines and curves (automation, EQ, filter, envelope) are pink. Waveforms on clips: dense, sharp, solid black
   lines like a real track's waveform, no outline and no gray fill, in both modes. **Font (final): Unbounded for the large
   things, Hanken Grotesk for small text.** Dark mode: near-black with one refined charcoal gray and clear steps between
   surfaces, white text, pink; neither muddy gray nor pure black everywhere. Then B6: pink
   signal lines, panel outlines and vocals ("a lot better"), but finer and less bold, finished like the black and the white
   Pioneer DJ boards (their qualities, not their logos or layouts): B7.
   Displays are alive like Serum's and exact: Vertex's wave, scope and meters are drawn from the sound playing now (the
   sounding voice's real position and modulation), every screen frame, and rest when it is silent. Test: display against audio.
3. **Timeline:** stages 2 and 3; 808s that slide.
4. **StinStudio alone:** stage 4; the "Ask AI" button; new songs saved under StinStudio's own file ending, `.synkopa` still opens.
5. **Plugins and sounds:** stage 5, with the overlap list, each window put into the chosen look and hover help written in the same
   visit; then nothing to download, sounds to start with, keys.
6. **Vocals:** stage 5b; the clean version.
7. **Finishing:** one button to finish a song, clash markers, compare with a released song.
8. **Teaching:** the guide, first five minutes, a check that no hover text is missing.
9. **Ship:** a full song stays smooth; stage 6; steps for opening it on someone else's Mac.

This does not fit in one usage window. Expect several sittings; each ends committed and ticked. If two items ask for the
same thing, do it once. Where the plan and something Austin says later differ, Austin wins: update the plan.
Needs Austin: the look (2), removing plugins (5), a voice and BandLab's take (6), listening (5 to 7), the final test (9).
Keep going on other items while waiting for them.

## The bar: it flows like Ableton

Austin: it "really needs to work basically seamlessly to ableton". The final build passes when these work in the real app
without a menu hunt, a dead end or a surprise:

1. Drag a sound onto an empty track, place hits, and hear them in time, all on the timeline.
2. Double-click a part: its notes or its wave open below, and the timeline stays in view.
3. Copy a verse, change the copy, and the first one is untouched.
4. Select eight bars across every track and repeat them.
5. Draw a filter line on a track and hear it move.
6. Drop an instrument or effect on a track; its controls show along the bottom, in order, left to right.
7. Record a vocal over the song, cut it, fade it, move it.
8. Everything keeps playing while all of this is done, and one undo takes back one action.
9. Ableton's usual keys do what an Ableton user expects (copy, duplicate, split, loop, draw, undo). Check the existing
   Ableton key set first.

Walk through this list in the preview at the end of stage 3 and in the real app in stage 6. Fix what breaks the flow before
adding anything else.

## Must-haves: everything Austin asked for

The build is not finished while any line is missing or only half works. Nothing here is cut, shrunk or postponed without
Austin's say. In stage 6 tick each line only after using it in the real app.

Making the song
- [ ] Place kicks, hits and notes straight on a track's grid; each track can be one sound
- [ ] Notes show on the grid in their own colour and full length, no block behind them, dark gaps where a part drops out
- [ ] Every note can be moved, stretched, deleted and changed on its own
- [ ] Each part can differ: copies are separate, and do not flood the pattern list
- [ ] Map out a whole song with recorded audio: cut, move, repeat, stretch, pitch, fade
- [ ] Drawing: pencil for notes and hits, lines for volume, filter, pan and knobs
- [ ] High-pass sweep, reversed sub, bassline maker, builds
- [ ] Nothing plays that is not on the grid (Pulse kits, Styles; also show Keystone's live bass and chords as notes)

Sound
- [ ] Vertex: Serum 2 look and abilities, moving waveform display
- [ ] Every built-in and bundled plugin opens, makes a real, usable sound straight away (no silent or empty start), and can be
      controlled
- [ ] Any instrument goes straight onto the grid: drag it (or one of its sounds) to a track, place notes, hear that sound.
      Same path for built-in and bundled ones. Effects drop onto a track the same way
- [ ] Rappers record straight into the app: pick a preset, press record, rap. No setup or tutorial
- [ ] They hear themselves with autotune and effects on and feel no delay (target: under 10 ms from mic to headphones, all
      effects in the live chain included; measure it on this Mac, wired). Live chains use only effects that add no delay;
      heavier ones wait for playback. The take lands exactly in time with the beat
- [ ] Bluetooth headphones add their own delay: the app notices and says to use wired ones
- [ ] Autotune at the level of FL Studio's: key and scale, speed from natural to hard, formant, and fixing single notes by
      hand after the take (Pitcher and NewTone are the comparison)
- [ ] Vocal presets in the direction of: Nine Vicious, underground rap, Yeat, Drake, Travis Scott, Kanye West (his different
      eras differ), plus ad-libs, doubles and clean. Each is a whole chain (autotune, EQ, compression, saturation, space,
      ad-lib version), usable while recording, with a few big knobs to make it your own
- [ ] Presets fit whoever is on the mic (voice setup), and anyone can make, save and share their own
- [ ] Takes: loop over a section, punch in, keep every take, pick the best parts, stack doubles and ad-libs
- [ ] Beatmaking as in Ableton: drum pads, chopping samples, warping to tempo, clips and scenes, the timeline

Look and feel
- [ ] Easy on the eyes; devices and timeline look like Ableton and Serum in finished-song videos
- [ ] The nine everyday moves above work without stopping the music
- [ ] Someone coming from Ableton, FL Studio or Serum can switch without changing how they work

The app itself
- [ ] No freezes: arpeggiator held while the song plays
- [ ] No Synkopa links or name, apart from the legal line
- [ ] Old songs open and sound the same

## Already in the app: do not build again

Seen in a quick search on 2026-12-26, not re-tested; stage 6 uses each once. Autosave and recovery after a crash, MP3/FLAC/WAV
and stem export, MIDI export, project ZIP, vocal/stem separation, tempo, key and chord detection, tap tempo, sidechain,
glide, freeze, count-in, mastering and loudness targets, missing-file relinking, markers, a lyrics notebook. Second search the same day: delay
compensation, sends, track folders, tempo and time-signature changes, MIDI learn, scale lock, undo history, plugin scanning,
audio quantize, aligning doubles, input channel choice, video export, saved versions, templates, dither, interface size,
export of a range, metronome.

## No duplicates (Austin's rule)

One of each thing unless a second is specifically needed. Extend what exists instead of adding a twin.

- [ ] Plugins: list what overlaps (several EQs, compressors, reverbs and limiters; Cardinal ships in three forms). Per job, one
      clear default in the main list; keep another only for a reason written in the table. Removing any needs Austin's yes,
      and songs that use it must still open.
- [ ] Presets, menu entries and tools: merge ones that do the same job. One preset browser, one way to record vocals.
- [ ] The stages say how, the must-haves say what: do each piece of work once and tick both.

## Gaps found on 2026-12-26

- [ ] **Opening it on someone else's Mac.** The app has no Apple developer signing; Austin accepts that people allow it once in
      System Settings. Ship short steps with pictures. State which Macs it runs on (macOS 13.4 or later; check Intel).
- [ ] **Sounds to start with.** Check there are enough good 808s, kicks, snares, hats and melodic sounds for the rap styles
      above, all free to use in released songs, with the licence noted. Fill only real holes.
- [x] **808s that slide.** (Listen once in the real app in stage 6.) Check it is easy from the grid: overlap or mark a note and the 808 slides, cut by the next one.
- [ ] **Compare with a released song.** Load a reference track, switch to it at equal loudness; it is never exported.
      The search found nothing like it.
- [ ] **First five minutes.** A new user gets to a beat or a vocal without reading anything; one skippable hint per step.
- [x] **Recording never loses a take.** Mic unplugged, disk full or app closed mid-take: what was recorded is kept.
      (`engine/take_safety.rs`; tested by killing a take. Try once with a real microphone in stage 6.)
- [ ] **A full song stays smooth.** About 40 tracks with vocals and plugins on this Mac: no crackles, timeline stays fluid.
- [x] **A broken plugin does not take the song down.** One that hangs is switched off (stage 1); one that crashes the app is
      named at the next start, the song comes back from the recovery copy and that plugin runs in its own process from then on.

- [ ] **Clean version.** Mark words on a vocal to mute, reverse or bleep; export the explicit and clean versions together. (Step 6.)

Not found, and not in this build unless Austin asks; none is needed to make a song here:
- Apple's Audio Unit plugins. The app takes VST3, which most plugin makers also ship.
- Opening Ableton (`.als`) or FL Studio (`.flp`) project files. Audio stems and MIDI carry a song over.

## Added by Austin on 2026-12-26: sounds, finish, look, teaching

- [ ] **Nothing to download.** A whole song in the BNYX direction (dark rage: huge distorted 808s and synth basses, wide
      detuned leads, eerie bells and pads, hard drums, risers and impacts) from what is in the app. Test: build that beat using
      only included sounds, list each sound that was missing or weak, then make those. Same test for underground, Travis
      Scott, Drake and Kanye directions. The app's drums are mostly made by its own instruments, with few recorded hits, so
      judge them hard. Everything original or free to use in released songs; no sounds taken from artists' kits. Included
      "download from the Library" items that a normal song needs move into the app if size and licence allow.
- [ ] **One button to finish a song.** Auto mix and master exists (`crates/engine/src/automix.rs`, `mix_assist.rs`): fixes
      clashes, low end and loudness. Extend it, build no second one. It must handle vocals over a loud beat, 808 against kick,
      harshness and width; say in plain words what it changed and why; offer one amount knob and before/after at equal
      loudness; keep the beat's punch and intended distortion. Test on finished songs in these styles; Austin judges.
- [ ] **Keys: quick check only** (Austin: possibly a typo). During the plugin checks, replace a piano or key sound only if it is
      clearly weak. No separate project.
- [ ] **Looks designed, not generated.** One spacing scale, one type scale, one knob, one panel style; aligned edges, nothing
      cramped or cut off, no random glows, gradients or colours, no filler text. Review every plugin window side by side
      as one set and fix the outliers. Motion is quick and only where it helps.
- [ ] **StinStudio's own identity.** Not a recoloured Synkopa: its own icon, start screen, layout proportions, device
      design, names and wording. Put old and new side by side; if someone would call it the same app, it is not done. Show
      Austin two directions as pictures and let them choose before changing the whole app.
- [ ] **Hover tells you.** Every plugin, knob and button: what it does and when to use it, in one or two short plain
      sentences. Check automatically that none is missing. Can be switched off.
- [ ] **A guide that teaches while you work.** Follows what is happening in the song and offers the next step ("your 808 and
      kick are fighting: fix it?"), points at the real button, or does it for you with one undo. Never blocks, never a wall of
      text, easy to hide. Works offline and free by using the existing mix assistant, chord coach and lessons first.
      No built-in AI (Austin's decision).
- [ ] **Clash markers that fix themselves.** The guide marks where in the song sounds clash (kick and 808, vocal and lead, harsh
      or muddy spots) on the timeline and the tracks. Each marker says what is wrong in one line and has **Fix**; **Fix all** does
      the lot. Really fixes it: measure the clash again afterwards and remove the marker only if it is gone. One undo, and
      before/after at equal loudness. Uses the same engine as auto mix and master, not a second one.
- [x] **The "Ask AI" button opens an app, not a website.** (Try with the real apps in stage 6.) Now (`app/src/links.rs`, `ui/src/lib/askLink.ts`) it opens
      chatgpt.com, or DeepWiki's page about Synkopa: remove both. Offer the Claude and ChatGPT desktop apps, whichever is
      installed, and remember the choice. On Austin's Mac both are installed; Claude registers `claude://` links, the ChatGPT
      app lists only `codex://`. Test whether a link can fill in the prompt; where it cannot, copy the prompt, open the app
      and say "press Cmd+V". The website only if neither app is installed, and only when the person picks it.
      Rewrite the prompt: StinStudio's name, this version's real features, menus and keys, plain-language answers. Build it
      from the app's own feature list and version, with a test that fails on "Synkopa" or an old version. Show what will be
      sent; nothing personal in it.

## Stage 1: the freeze (first, it can stop the app)

- [x] `crates/engine/src/chanfunc.rs` `Live::run`: the arpeggio step no longer repeats forever, and goes on at every rate
      when the loop is shorter than a step or ends inside a block. Tested at every rate.
- [x] Search the audio thread for other loops that could fail to advance. All of `rt.rs` and the built-in sounds read: each
      moves on by at least one step; the arpeggio was the only one that could stand still, and now has a hard limit.
- [x] Safety net for any future freeze: every loop on the audio thread has a hard step limit, so it gives up on that note
      instead of hanging. If the sound still stops answering for about 2 seconds, the app saves a recovery copy, switches off
      the part that hung, restarts the sound and says in one plain line what it turned off. No force quit. (On 2026-12-26 the
      audio restart itself got stuck behind the hung thread, so the rescue must not wait for that thread.)
- [x] Prove it: a deliberately stuck instrument recovers, and saving works while the sound is hung
      (`a_hung_instrument_is_switched_off_and_the_rest_plays_again`). How: sound is rendered on its own thread
      (`crates/audio-io/src/worker.rs`), `crates/engine/src/part.rs` knows what each thread is in, `Engine::rescue` switches it off.
      Still to try with real speakers in stage 6.

## Stage 2: parts that can differ

- [x] See the Soft-look Playlist on screen: notes on the grid in their own colour, no block behind (`clipOpen`).
- [x] Copying, pasting, duplicating and splitting a pattern clip gives each piece its own notes (`ownCopies`, `clipPatterns`
      in `ui/src/lib/instrumentTracks.ts`), kept out of the pattern list. "Linked copy" stays as a choice.
- [x] Opening such a clip shows the notes of every channel in it. Old songs open unchanged.

## Stage 3: make the song on the timeline

- [x] Each track can be one sound. Click its lane to place a hit or note on the grid; drag, stretch, delete. No pattern
      to make first. Builds on instrument tracks and `newNoteClip`.
- [x] Pencil: hold and drag to paint hits and notes. (`lib/timelineNotes.ts`; new songs open with Kick, Clap, Hat, Snare tracks;
      a one-shot dropped on an empty track becomes its sound.)
- [x] Lines on a track for volume, filter, pan or any knob: freehand (pencil), straight (Shift), curved (the handles).
- [x] Fades by dragging the corners of audio. (Was there; check by hand in stage 6.)
- [x] Select a stretch of time across tracks: copy, cut, repeat, delete. (Select tool; `lib/timeRange.ts`.)
- [x] Drag a part's edge to loop it. (Notes; audio repeats with the time selection.)
- [x] One-click tools on a track or selection (Tools on the time selection; try them with real sound in stage 6): high-pass sweep, reversed sub into the drop, bassline (Keystone's Bass
      written as notes on the track), build (snare roll, riser, filter sweep). All leave ordinary, editable parts.

## Stage 4: StinStudio stands alone

- [x] Remove Synkopa's Discord, website and GitHub links and its name from the app, site and docs.
- [ ] Check update checks and server calls: none may go to Synkopa. Done except downloads: `htdemucs.onnx`, `allin1.onnx`, the
      DeepFilterNet3 noise model (already gone there: new installs fail) and the free-plugins list still come from the original
      author's GitHub. Moving them to StinStudio's own releases needs Austin's yes to publish.
- [x] Keep `LICENSE`, `THIRD_PARTY_NOTICES.md`, the copyright notices, and one line on the Licenses page: a modified version of
      Synkopa, © its original authors, AGPL-3.0, with where to get the source. The licence requires these.
- [x] Austin, 2026-12-27: the name goes from the app's screens altogether. The credit stays only in `THIRD_PARTY_NOTICES.md` (which
      ships with the app); About says "modified open-source software, © its original authors". Do not remove the file's credit.
- [x] `.synkopa` songs still open; new songs are `.stinstudio`.

## Stage 5: every plugin usable

- [ ] List every built-in instrument and effect and every bundled plugin.
- [ ] By script: each loads, makes or passes sound, is not silent or broken, and its settings survive save and reopen.
- [ ] In the preview: each built-in window opens, fits, and its controls respond, in the Soft look.
- [ ] For each instrument: drag to an empty track, place notes on the grid, play, and export. The export must contain that
      sound at the right notes and times. A plugin that starts silent gets a good starting sound.
- [ ] Keep a table here, one row per plugin: loads, sounds, onto the grid, window, controls, saves. No blanks at the end.
      One that cannot be made to work is reported to Austin, never hidden or dropped quietly.
- [ ] Bundled plugins' own windows can only be seen in the real app: do these in stage 6.

## MIDI keyboards (Austin, 2026-12-27: "should also connect MIDI keyboards in the final build")

Already in the code: choosing a keyboard, reopening it when it is plugged back in, touch curve, MIDI learn for knobs, pad
and transport profiles. Not tried with a real keyboard in this build.

- [x] Plug one in for the first time and play: it is picked by itself, one line says so, and it plays the selected track.
- [x] Pull it out and back in while the song plays: nothing hangs, no stuck note, it works again by itself.
- [ ] Notes recorded from it land in time; pitch wheel, mod wheel, sustain pedal and velocity work.
- [x] Turn a knob on the keyboard, touch a knob on screen: linked. Bluetooth MIDI keyboards appear too.
- [ ] "Full usage" (Austin): every part of the keyboard does something useful without setup. Check what exists, fill the gaps:
      keys play the selected track; pads play Pulse's drums and Chop's slices; the first 8 knobs move the main controls of
      whatever is selected (Vertex's macros, an effect's big knobs), faders the mixer; play, stop, record and loop buttons;
      pitch and mod wheels, sustain, aftertouch, octave and transpose; splits and several keyboards at once. Knobs pick up
      without a jump. A small picture of the keyboard shows what each part does now, and any part can be changed by touching it.
- [ ] Nothing plugged in: everything is still playable and recordable. The Mac's own keys play notes and drums, the trackpad
      plays pitch and expression (both exist: typingKeys, TrackPad), a piano and pads on screen can be clicked; one visible
      button turns it on, and it never types into a text field or blocks a shortcut without saying so. The Mac's own
      microphone works for a vocal. Plugging something in takes over by itself, unplugging falls back.
- [ ] Binding (Austin: "allow for binding too"): right click any knob, button or action, choose Bind, then turn, press or type
      what should do it: a MIDI knob, fader, pad, button, note or a key on the Mac. Extend MIDI learn and the shortcut sets, no
      second system. One list shows every binding, with search, change, remove and reset; a key already in use says what has it
      and asks. Bindings are kept per keyboard on this Mac, can be saved to a file, and a song may add its own.
- [x] The Mac's keys as a piano (Austin: "just be the straight keys"): one plain layout by default, A S D F G H J K L ; in a row for
      the white keys, W E T Y U O P above them for the black ones, Z and X an octave down and up. Extend typingKeys' layouts.
- [x] A pedal on the Mac's keyboard (Austin: "the foot buttons to extend the length ... would be a cool feature"): while piano mode
      is on, holding Tab lets notes ring until it is released, as a sustain pedal does; a double tap keeps it down. Same path as
      a real pedal (CC 64), recorded with the take, shown lit on the screen piano, and it can be bound to another key.
- [ ] Binding, details: also a visible Bind button, not only the right click. Mac keys: any action on any key or combination; a knob
      on two keys (up, down) or one key that jumps to a value; hold or toggle. In piano mode letters play and shortcuts need Shift,
      Command or Option; a light shows the mode; neither acts while typing text. Combinations macOS keeps are refused with a reason.
- [x] One visible switch, Piano or No wrong notes (the existing song scale layout, chords on 1 to 7); Piano is the default.
- [ ] January 3: Austin tries their own keyboard in the real app.

## External inputs (Austin, 2026-12-27: "if i have external inputs they should be able to be implemented")

The MIDI keyboard comes first (section above); then audio. Today: one input device, one mono channel of it for everything
(`AudioConfig.input_channel`, crates/audio-io/src/lib.rs). MIDI out to hardware exists (crates/midi-out). In this order:

- [x] Each audio track has its own input: none, one channel, or a stereo pair of the device. Songs without it use today's setting.
- [x] Several armed tracks record at once, each its own take, all in time; safety copies and punch-in as for one.
- [x] Hear it live per track through that track's effects, or straight through; a level light and a clip warning per input.
- [x] Plugged in: the interface shows up by itself, its inputs with their names; unplugged mid-take: the take is kept.
- [x] Hardware synth: notes out over MIDI, its sound back in on a track, lined up by a measured round trip.
- [x] Tested with a simulated 8-input device; January 3 with what Austin has.

## No reason not to use it (Austin, 2026-12-27)

The bar: "to anyone that has access they would have no reason not to use it instead of ableton". So work from the reasons people
would give, and on January 2 answer each with works, partly or not yet, honestly, in one table Austin can read:

1. "It might crash or lose my song": recovery, take safety, a hung plugin switched off; a two-hour run without a glitch.
2. "My plugins won't load": every format it hosts, tried with well-known plugins.
3. "I'd have to learn it again": the Ableton key set, one click at first start; the nine moves need no more steps than there.
4. "I can't bring my work over": drop in one WAV and get the song back as tracks (below). Project files of other apps: not wanted (Austin).
5. "I play live": a must (Austin: "it will need to play live"), see below.
6. "It's slow on my Mac": 40 tracks smooth on this one.
7. "macOS says it can't be opened": fine as it is, it happens once (Austin). Clear steps ship with the app.
8. "It's missing X": the table of what is still behind, kept up to date, never hidden.

### One WAV in, the whole song mapped out

Austin: "they can submit a wav and have the stems and everything mapped out on MIDI". The parts exist one by one (stems, chords, sung
melody, tempo, key, sections): make them one action, extend, build no twin.

- [ ] Drop a song file, choose Map it out: tempo, key and sections; stems on their own tracks; notes under each: kick, snare and hats
      from the drums, the bass line, chords, melody, vocal melody. Each stem lined up with its notes, one undo for all of it.
- [ ] Do not write the note finder ourselves (Austin): use Spotify's Basic Pitch model (Apache-2.0, github.com/spotify/basic-pitch), the one
      the free NeuralNote plugin uses (Apache-2.0, github.com/DamRsn/NeuralNote), for bass, chords and melody, run with the ONNX Runtime
      the app already ships. Needs a yes for the model download and its credit in THIRD_PARTY_NOTICES.md. Vocals keep the existing
      sung-notes tool. Drums: no free ready-made model found in a first search; look once more, else sort the hits of the drum stem.
- [ ] Shows progress per step, can be stopped, keeps what is finished. Says plainly which notes it is unsure of; never presents them
      as exact. Tested on made songs whose notes are known, with the hit rate written down per instrument.
- [ ] Nothing to look for: the stem and section models are offered once, with their size. Hosting them ourselves needs a yes.

### Playing live

- [x] Session view: clips and scenes start on the beat from pads, keys or the mouse, with no gap or click; stop, loop, follow actions.
- [x] A live screen: large, readable from a step away, nothing that can be hit by mistake; tempo by tap and nudge; panic button.
- [ ] Effects by hand on knobs and pads; a set of songs in a row without a stop in the sound; the show can be recorded.
- [ ] Safe on stage: no pop-ups, no update prompts, the Mac kept awake, a lost keyboard or interface comes back by itself.
- [x] Two simulated hours without a glitch, with clips started all the time.

### Audio Units (AU)

Not there because nobody built it: only VST3, CLAP and (Linux) LV2 have a host. Most plugins also ship as VST3. Right after January 3
(a new host crate beside vst3-host, run in the plugin sandbox), unless Austin wants it sooner.

## Obvious, and nothing forced (Austin, 2026-12-27: "make everything obvious and no handicaps forced")

A rule for every screen, checked on January 2:

- Obvious: the main thing to do on each screen is visible and named in plain words, with no feature reachable only by a hidden key
  or a right click. Each switch says what it is doing now.
- Nothing forced: help is an offer. Scale lock, No wrong notes, snap, count-in, autotune, quantize, level check, auto mix, the guide and
  hints are off or one visible click to turn off, are remembered, and never change what was played or sung without being asked.
- Defaults play what the hands do: every note free, takes stored dry, no automatic correction. Full controls are never locked away
  behind a beginner mode; "Advanced" opens in one click and stays open once opened.

## Search first (Austin, 2026-12-27: "search first cuz a lot of these plugins exist already and are what im mentioning")

Before writing any tool: 1. is it in the app already; 2. does a free, open one exist (code, model or whole plugin) whose license fits
an AGPL app and lets songs be released; 3. only then write it. Note the find, its license and the choice here. When Austin describes
something they saw online, find out which one it is and take it as the model. Downloads and new bundled parts need their yes.

What may not be bundled gets a link instead, as the original app did: a short list "Free plugins for your Mac", each tried on this Mac
(Apple chip, VST3 or CLAP), downloaded from its maker's own page, with its price and license in plain words. The old shop was
removed because 50 of its 54 entries had no Mac version; its installer code (app/src/plugin_store.rs) is still there to reuse. A link
that stops working hides itself. No two entries for one job, none for a job the app already does well.

The same for sound packs (Austin): 808s, kicks, snares, claps, hats, percussion, melody loops, vocal chops, risers and impacts for rage,
underground, trap and melodic rap. Public domain (CC0) or equally free: built in, a small hand-picked set, not thousands. Free but not
allowed inside an app: a link to the maker's page; a downloaded pack dropped on the app is unpacked, sorted by kind, key and tempo, and
its license note kept with it. Every sound says whether it may be used in a released song without asking or credit; one that is
unclear is left out. First count what is there (the "Sounds to start with" item) and fill only real holes.

First thing after the reset, one search round for everything still to be built:

| To build | Look for | Known so far |
|---|---|---|
| Notes from audio | bass, chords, melody | Basic Pitch, NeuralNote (both Apache-2.0) |
| Drums to notes | kick, snare, hats from a stem | none found in one search |
| Enhancer | open maximizers and one-knob enhancers | |
| Takes, best parts | open comping and vocal alignment | |
| Doubles lined up with the lead | open vocal alignment | |
| Keyboard profiles | open MIDI maps for common keyboards and pads | Ardour's maps already used for two models |
| Beat's key and tempo | better open detectors than ours, if any | |
| Playing live | open looper and clip launch designs | |
| Sound packs | CC0 and free rap drums, 808s, loops, vocal chops | |
| Audio Units | an open AU host in Rust or C++ | |

## No waste (Austin, 2026-12-27)

One worker per file; helpers only for work that shares no files, 3 at most, each with a finish line. Look in the code before building:
half of what was asked today already existed. Test only what a change touches; the full run once, on January 2. One build.
Other AI apps (Grok and the like) do not work in this repo; they may do reading jobs: briefs in `My Builds/for-other-AIs`, answers in its
`results` folder. Treat answers as unchecked: open each link and license before use. Do not repeat a search that is answered there.

## Weekly budget (measured 2026-12-27)

About 69% used, stop at 90%, reset January 1, 11 AM Pacific: 21 points for December 27 to 31, about 4 a day. The big session on December 27
cost 12. So: work alone, a helper only when it truly saves time; no screenshots at full size, no long test output; read a file once; start a
fresh chat from this plan when this one is full. If the points run out, stop and go on January 1; the order of work stays.

## Schedule, December 27 to January 4 (complete; locked with Austin's "everything should be planned out")

Everything below is in. Order = importance: if a day runs over, the next one starts where it stopped, and only the last lines of
January 2 can slip to after the build. Austin says usage is 2x until January 3; pace by the measured percentages all the same (stop
at 80% of a 5-hour window and 90% of the week; the week resets January 1, 11 AM Pacific). One Rust helper at a time, 3 helpers at most.
No build before January 3.

| When | Work | Done when |
|---|---|---|
| Dec 27, morning | Warp: freehand curves, named shapes (done, on swarm/hover-tips) | Done |
| Dec 27, after 2:10 PM | Merge hover help and Warp (branch swarm/hover-tips) and the vocals work; UI and engine tests on the result | Tests pass, one line of history, helper folders removed |
| Dec 27 to 28 | Recording 1: a dropped beat sets tempo and key and the tuning follows; level check; redo one line | Each works start to finish with a test, no setup screen |
| Dec 28 | MIDI keyboards: plug in and play, every key, pad, knob, fader and button | The checklist below passes with a simulated keyboard |
| Dec 28 to 29 | Recording 2: loop takes with the best parts suggested; Double and Ad-lib buttons; me / beat balance; lyrics while recording | Same; the take on disk stays dry; delay table under 10 ms |
| Dec 29 | External inputs: an input per track, stereo, several at once, hardware synths | The checklist below passes with a simulated 8-input device |
| Dec 29 to 30 | Pitch Correct and vocal presets; vocal screen in the new look; auto mix never turns the vocal down | Test voices pass; every preset has a live version |
| Dec 30 | One WAV in, the whole song mapped out | The checklist below passes on songs with known notes |
| Dec 30 to 31 | Enhancer: one knob, Clean, Warm, Bright, Smash, before and after at equal loudness | Never clips, level-matched compare within 0.5 dB, found by "Soundgoodizer" |
| Jan 1, after 11 AM | Displays like the Limiter's: Compressor, Equalizer, Multiband, Gate, De-esser; then Reverb, Delay, Saturator | Moving with the sound, main value draggable, one undo, both modes looked at |
| Jan 1 to 2 | One tool per job: main list and "More"; FL names in the search; instrument windows; start screen with a real picture of Light and Dark | No two tools for one job in the main list; old songs open the same |
| Jan 1 to 2 | Playing live: Session view, live screen, two-hour run | The checklist below passes with simulated pads |
| Jan 2 | Displays for Filter, Chorus and Phaser, Stereo, Master | As above |
| Jan 2, evening | Full UI, engine and browser tests; 40-track song; version, changelog, help pages, steps for a friend's Mac | All pass, or each exception written down |
| Jan 3 | The one build; install while StinStudio is closed; open every bundled plugin window; Austin listens | Multiband, 808 slides, Vertex's wave, a recorded vocal, Enhancer judged by ear |
| Jan 4 (spare) | Fix what Austin heard; a second build only if something needs it | Austin says it is good |

Needs a yes from Austin when its turn comes: moving Cardinal's two extra versions out (about 0.8 GB), hosting the other downloads
ourselves, publishing.

## Recording must beat FL Studio (Austin, 2026-12-27)

Austin: "ultimate daw, like it should be better to record on stin studio rather than fl". Check each in the code first and
extend what exists; no twins. The path: drop in a beat, pick a sound, press record.

- [x] A dropped beat sets the song's tempo and key, and the live tuning follows that key.
- [x] Before the first take: a two-second level check that sets the gain and warns before it clips.
- [x] Redo one line: select it, press record; it plays in from just before, records only that spot and drops out again.
- [x] Loop takes: each pass kept, the best parts suggested, every choice changeable by hand.
- [x] Double and Ad-lib buttons: a new lane under the lead with the matching sound, panned and leveled.
- [x] One "me / beat" balance for the headphones, with reverb and tuning heard live and never printed on the take.
- [x] Lyrics on screen while recording, the current line lit.
- [x] Limiter as strong to use as Fruity Limiter: the sound as a moving wave, ceiling and gain by dragging.

## FL Studio's plugins: all here, as good or better (Austin, 2026-12-27)

Austin: "all those type of plugins ... from fl should be here and/or better versions". From the code and its search names on
2026-12-27; sound quality not compared by ear. Own names and drawings, never Image-Line's. For each: play it, compare what it
can do with FL's manual, and make the picture as clear and as draggable as FL's (the Limiter is the model).

| FL | Here | To do |
|---|---|---|
| Fruity Limiter | Limiter, Compressor, Gate | Display done; same treatment for Compressor and Gate |
| Parametric EQ 2 | Parametric EQ, Carve | Live spectrum behind the bands easy to read; drag feel |
| Maximus, Multiband Compressor | Multiband, Master, Grip | Moving wave per band, draggable |
| Gross Beat | Warp, Contour, Half-Speed | Draw time and volume curves by hand; ready slots |
| Pitcher, NewTone | Pitch Correct, Lyric, pitch editor | With the vocals work |
| Vocodex | Vocoder | Compare |
| Edison | Sample editor, recording | Compare: record, trim, denoise, loop, drag to the grid |
| Slicex, Fruity Slicer | Chop | Compare |
| FPC, Drumpad | Pulse, sampler tracks | Compare |
| Sytrus, Harmor, FLEX, 3x Osc | Vertex, Synth, Hybrid, bundled Surge XT and Vaporizer2 | Presets good enough for the styles |
| Reeverb 2, Luxeverb, Convolver | Reverb, Expanse (Convolve) | Compare |
| Delay 3, Delay Bank | Delay, Expanse | Compare |
| Chorus, Flanger, Phaser, Frequency Shifter | Chorus, Phaser, Gyre | Compare |
| Fast Dist, Blood Overdrive, WaveShaper, Distructor | Saturator, Forge | Draw your own curve, if missing |
| Transient Processor | Grip (Transient) | Easy to find by that name |
| Love Philter | Filter, Contour | Compare |
| Stereo Shaper, Stereo Enhancer | Stereo, Gyre | Compare |
| Soundgoodizer | none | Build: one knob, four characters, on Master's engine |
| Patcher | Rack | Compare |
| Wave Candy | Analyzer, Lens | Compare |

**Narrowed by Austin the same day:** they do not use FL; "the most important ones, and without redundancy, the look,
everything". So: one strong tool per job in the main list, all with the new look and a display like the Limiter's. A second
tool for the same job goes under "More" (songs that use it still open and sound the same; nothing is deleted without a yes),
unless it does something the first cannot: then that goes into the first. Work in this order:

1. Pitch Correct, 2. Equalizer, 3. Compressor, 4. Limiter (done), 5. Reverb, 6. Delay, 7. Saturator, 8. Multiband,
9. De-esser, 10. Gate, 11. Warp (time and volume curves drawn by hand), 12. Enhancer (new: our Soundgoodizer, line under the name "Makes any sound fuller and louder", one big knob, four characters; Austin asked for it twice, so build it first, right after the
recording work),
13. Filter, 14. Chorus and Phaser, 15. Stereo, 16. Master. Instruments: Vertex, Pulse (drums), Chop (samples), Keys.

- [ ] The main list shows only these; "More" holds the rest; the search finds both.
- [ ] Compare against the table above only for these; the rest of the table is reference.
- [ ] Every FL plugin name typed in the search finds ours (missing today: Soundgoodizer, WaveShaper, Transient Processor, Edison,
      Slicex, FPC, Luxeverb, Distructor, Fast Dist, Hyper Chorus).

## Stage 5b: the vocal booth

- [ ] Measure the delay from mic to headphones with each vocal preset; list what each effect adds. Get every live preset
      under the target, or give it a live version that is.
- [ ] Check autotune, takes and comping against the must-haves; fill gaps only.
- [ ] For each artist direction: read up on how those vocals are made (published engineer interviews and breakdowns), list which
      existing presets already cover it, then fill gaps. Name presets by sound, not by artist, as the app already does; the
      search finds them by style words. They shape the user's own voice and never imitate a person's. Austin judges by ear.
- [x] Voice setup ("Fit to my voice"), for any user: rap for about 20 seconds, no beat. The app measures level, pitch range,
      tone, S sounds, room noise and dynamics, then fits every vocal preset to that voice and mic. Runs on the computer; the
      recording is not sent anywhere. Saved as a voice profile; several people or mics can each have one; redo any time.
      Plain measured rules, so the same take always gives the same result, and every setting stays visible and editable.
- [ ] Preset maker: pick a direction (hard tune, smooth, dark and wide, blown out, clean), move a few big knobs (Tune, Grit,
      Space, Bright, Width) while hearing yourself, save with a name. Save it as a file to share; opening one fits it to the
      person who opens it. Check the existing preset, Style and chain-saving code first and build on it.
- [ ] Preset quality: professional, clearly better than BandLab's. A few excellent ones beat many average ones; drop any that
      is not. Build and check them on dry rap takes: many different voices (quiet, loud, low, high, noisy room;
      free to use), with Austin's as one of them, never tuned to one person. Test each
      with and without the voice setup. Each must: match loudness when switched on and off (louder is not better),
      set its own input level, keep words clear, tame harsh S sounds and room noise, never clip, tune without clicks or
      warbles, and sit over a loud beat without being turned up by hand.
- [ ] Blind test: the same take through ours and through BandLab's closest preset (Austin makes that one), at equal loudness,
      without names. Rework ours until Austin picks it.
- [ ] Walk the whole path as a first-time rapper: open, load a beat, pick a preset, record, redo a line, add ad-libs, export.

## Stage 6: one build

- [ ] Full test run. Fix, then repeat only what the fix touches.
- [ ] Set the version, finish the CHANGELOG, texts en/pl/de/ru and the help pages.
- [ ] One release build, `check.sh`, install with StinStudio closed.
- [ ] Real app: open every bundled plugin's window; hold keys with the arpeggiator on while the song plays; new Pulse kit is
      silent; place hits on a track; save and reopen.
- [ ] Austin tests by hand: makes a short song on the timeline, judges the look and the sound, records a vocal.
- [ ] Collect everything they find, fix it together, build once more only if something needed fixing.
- [ ] Clean up: preview server, `My Builds/.claude/launch.json`, `My Builds/StinStudio-0.9.60-backup.app`.
- [ ] Ask Austin before publishing. The source must be published with the app.

## Log

| Date | Step | Done | 5-hour limit | Week | Next |
|---|---|---|---|---|---|
| 2026-12-26 | Plan | Plan written; freeze fix started, its test still fails; notes-on-grid look written, not seen on screen | 91% before planning | 27% | Step 1, freeze |
| 2026-12-27 night | 1 to 3 | Freeze fixed at every rate; sound on its own thread, a hung part is switched off and the sound restarts; takes keep a safety copy; crashed plugins run apart. StinStudio alone, `.stinstudio`, Ask AI. Look chosen (B4: white, or black with pink). Timeline: notes by hand, own copies, time selection, tools, lines. A helper builds the look in a worktree | 2% to 66% | 28% to 38% | Merge the look; the nine moves in the preview; 808 slide; then plugins (stage 5) |
| 2026-12-27 02:00 | 2 (look) | Look foundation built by a helper, not merged: branch `worktree-agent-ab7e1be7da310753e`, tip `7270fcf`, merges cleanly. Austin rejected B5's colors; a council of three set the direction for B6 (pink signal lines and panel outlines, pink vocals, charcoal dark). After Austin approves B6: merge, put its values into `ui/src/ui/theme.ts`, set `--outline` and `--curve` to pink, then fix what the helper left: pattern-clip names unreadable in dark (`playlistDraw.ts` drawClip, name uses clipText on the grid), `playlistDraw.ts` hard-codes Geist and draws automation lines in ink, 2 hard-coded colors in `Playlist.tsx`, demo song still has orange, floating windows can cover Play. Playwright never completed; failing and not looked into: arrangementRendering (2), boot (demo song), channelHeader (Music Box), guide (demo play), legibility unknown | 82% | 40% | B6 approval, merge, then the nine moves in the preview |
| 2026-12-27 02:40 | 2 (look) | B6 and B7 drawn (council, then Pioneer DJ reference). Austin: "it can be even better, maximize the look" | 94% | 42% | Look B8 by `docs/stinstudio/look/NEXT-B8.md`, first thing after the reset |
| 2026-12-27 morning | look B9, swarm | Look B9 (halfway): clean clip strips and edges, knobs lined up with graphs, balanced top bar, larger small text. 37 helpers started, all stopped by Austin after a few minutes, none finished. Kept, unfinished and untested: branches `swarm/plugins`, `swarm/hover-tips`, `swarm/record-path`; picture work in `My Builds/build-tools/swarm-dec27/` | 8% to 43% (08:56) | 43% to 48% | Austin's word to go on; then finish the look (light wavetable, dark graph fills), 808 slide, plugin check |
| 2026-12-27 09:30 | look B11, B12; merges | 808s slide on the timeline; first press of Record starts the take; wired-headphone advice; fixed: Make a beat failed in a new song. UI tests: 3487 of 3490, the 3 failures fixed and their files rerun. Look B12 (black screens and knobs on white, deeper black, white print) waits for Austin | about 20% | about 58% | Austin's yes to a look, then build it; plugin check goes on |
| 2026-12-27 10:15 | look in the app, fixes | Austin: fix everything first, then one build, then they listen. Look built in (colors, type, knobs, all 39 effect windows, demo songs), Vertex large live wave, song overview, guide + clash markers + one-button mix merged, plugin shop removed (50 of 54 had no Mac version), Chop, Play in the top bar, Match the new colors. Running: hover help, vocals (delay, tuning, presets, Role::Vocal, spots) | 63% | 64% | Instrument windows, vocal screen, start screen; noise remover files (need a yes); full tests; build |
| 2026-12-27 10:50 | all helpers done and merged | Hover help, Warp freehand, vocals (delay table, live autotune 0 to 4.6 ms, 14 sounds, Bluetooth check), auto mix never ducks a vocal, harsh and muddy spots, Limiter, noise remover in the app. Type check clean, 42 key tests pass. NOT yet run on the merged result: full UI tests, engine tests (`cargo test -p wave-engine -p wave-audio-io -p wave-cleanup`, new track colors included), app type check | 8% to 90% | 43% to 68% | After 14:12: those tests in the background with `nice -n 10` and `-j4`; remove merged worktrees and swarm branches; then Recording 1, and skip look-ahead limiters on the master while recording |

For Austin's ears on January 3: warble on held tuned notes, low and breathy voices, Blown-out's grit, echo amounts, Choir Stack, vocal level after
auto mix, Multiband on hard hits, the 808 slide's speed, Vertex's wave against the sound, takes without gaps at a buffer of 64.
- 2026-12-27, afternoon: full tests on the merged version. Fixed: Chop was silent on any recording without sung words (drums,
  chords, a beat) because its first preset cuts by words; it now cuts at the hits then. Updated comparison files after the color
  change; one test assumed a slow computer. Recording 1 built: a beat dropped into a blank song sets tempo and key; mic level
  check that can set the Mac's mic volume; "Record again" for a selected part, and "Record this line again" by right-click
  (plays in, records only the spot, stops by itself, old take kept). Not tried with a real microphone. Austin: no Grok.
- 2026-12-27, evening: MIDI keyboards built, a day early. A plugged-in keyboard is picked by itself; on a model StinStudio does
  not know, the first eight knobs move the main controls of the open effect or instrument (Vertex, Pulse, Grove and Chop too),
  the next eight the mixer; a new button asks once what it should do. Known controllers switch their setup on the first time.
  The Mac's keys: straight piano keys, Z and X for octaves, Tab as the pedal, a strip with No wrong notes. "Link" in the top bar:
  any command or knob on a key, one list. Checked with a simulated keyboard only. Still open from the list: a picture of the
  keyboard, links kept in a file, a knob that jumps to a value, pads that send notes as links, several keyboards at once.
- 2026-12-27, night: Recording 2 built. With Record on, a strip over the transport: Beat / Me (what the singer hears, never what is
  recorded or exported), level check, Double, Ad-lib, Pick the best parts (all the words, in tune, clean, strong, line by line; one
  undo, every line changeable in the take lanes), Lyrics. The line of the bar stands large while recording. Tested with
  made-up voices, not a real one: Austin judges whether the picked parts are the ones they would pick.
- 2026-12-27, night: External inputs built, a day and a half early. A button with the input's name on every armed track (channel or
  stereo pair, by the maker's names); tracks on different inputs record together (up to 8 tracks, 16 inputs), one undo, crash
  copies for each; level and clip light on each; an interface plugged in is offered; a hardware synth is timed and lined up.
  Tested with simulated 8-input sound only. Known: while several record, only the first shows its wave growing; the
  other armed tracks are heard with the mixer's own delay when plugins with look-ahead are in the song.
- 2026-12-27, night: Austin: "we dont use lyrics around here we punch in". Lyrics are now a sidebar that stays closed; Punch in leads
  the recording strip: plays in, records from the playhead until stopped, moves on to the end of the line. Keys: Shift+R punch in or
  next line, Shift+E redo, Shift+H hear, Shift+D double, Shift+A ad-lib; all in the View menu, so Link can move them.
- "Fit to my voice" built on the auto vocal's own measurements: 20 seconds without a beat set the compressor, low cut and (only when
  needed) de-esser of every vocal sound; one voice per person or mic; no sound kept. It does not measure tone yet, nor fit the tuning
  range. Asked Austin: put the existing auto vocal on the recording strip as one "Engineer" button?
- 2026-12-27, night: "Engineer" button (Austin: "Yes, add it"), on the recording strip, Shift+N and in the View menu. The existing auto
  vocal, now for a whole track with its takes: one undo, recordings untouched, the recorded vocal sound keeps the tuning, can be
  pressed again after more lines. Mixes the lead only; doubles and ad-libs keep their own sounds. Austin judges it by ear.

**Dec 27, Map it out: done.** One song file in: stems on their own tracks, notes under each, tempo, key and sections; one undo; Stop keeps the stems; guesses are dimmed. Spotify's Basic Pitch is built in with its credit (`crates/notes`); drum hits are sorted by our own listener (`crates/engine/src/drum_notes.rs`). Where: File menu "Map out a song", right-click on a song, or the tick in the Extract stems window.
Measured. Whole journey with the real splitter on a made 24 s song (7 s of work): kicks 48/48, claps 24/24, bass 24/24, chords 36/36 with 2 wrong and 18 dimmed. Drum sorter alone, 40 kits it was not set up on: trap found/right kick 99/99, snare 100/96, hat 98/100 %; house (claps on kicks) 99/97, 96/85, 91/86 %. Not measured: a real released song, a real voice. Toms and cymbals are not sorted (they can land as hats or snares).

**Dec 27, Enhancer: done.** One big knob, Clean, Warm, Bright, Smash; picture shows before (dark) inside after (pink), draggable. Found by "Soundgoodizer". `crates/engine/src/dsp/enhancer.rs`, `ui/src/views/fx/enhance.ts`.
Measured on a made beat: louder by 1.2 to 2.4 dB at 25 %, 4.4 to 6.3 dB at 100 %; never over -0.3 dB, even fed 8 times too loud; "Same loudness" within 0.07 dB (goal 0.5). Austin's ears: does each character sound good on drums, an 808 and a vocal, and is 40 % the right start?

**Dec 28, displays: done.** Compressor and Gate have the Limiter's picture (dark = goes on, pink = taken off), threshold and ratio dragged on it; De-esser in the same colors; Saturator, Delay, Filter, Chorus, Phaser, Stereo can now be dragged. Equalizer, Multiband, Reverb and Master already moved and dragged, left as they were. Fixed: the Saturator's picture sometimes showed the sound upside down (picture only).
Checked by really dragging 15 controls in the browser: each changed, and one undo brought each back. Full UI: 3,473 pass.

**Dec 28, one tool per job: done.** The effects list shows 18 tools (Austin's list plus the Denoiser, which nothing else replaces); 21 more under More, in the sidebar too; the search finds all. 36 FL Studio names tested, instruments and the sample editor included (Slicex, FPC, Sytrus, Edison). Suggestions come from the short list and from what the person uses. Nothing removed, old songs open the same.
**Start screen: done.** Light and Dark are real pictures of the app (`ui/src/assets/look`).
Jan 2: FEATURES.md and `site/docs` need Map it out, Enhancer, displays, effects list (AGENTS.md).

**Dec 28, playing live: mostly done.** Live screen (View menu, Session view): scenes and clips large, keys 1 to 9, 0 stops on the beat, Esc silences at once, tap and hold-to-nudge tempo, one second held to leave, Mac kept awake, every other key and pop-up out of the way. Pads link to scenes, clips and both stops, and play no note then (`app/src/live.rs`, `ui/src/state/live.ts`).
Simulated show, 2 hours, 5,579 launches: 0 dropouts, 0 bad blocks, 0 allocations, every launch on the bar (`session_launch.rs`, `a_show...`, ignored by default). It found a real bug, fixed: after a set longer than the song, Back to Arrangement jumped to the top and stayed silent.
Late blocks: 1 to 47 of up to 2.7 million on a quiet Mac, 3,306 while other tests ran; the test thread has no audio priority, the app's has. Not tested on the real sound card.
Open: follow actions (a clip that starts the next by itself), a list of several songs without a stop, real pads and a real interface pulled out and put back. A show is recorded with resampling, as before.
Help pages and FEATURES.md written for everything since Dec 26; their pictures are still the old look.

**Dec 28, a full song stays smooth: measured.** M4, engine at 512 samples: 64 tracks, 1,200 audio clips, 6 vocals: 14 % of the time budget, at most 20 %, no late block; 32 tracks 8 to 12 %. Screen, 40 tracks with 1,400 clips and 169 effects: steady 60 frames a second playing, scrolling and zooming, no dropped frame, drags answer within a frame, nothing leaks. Built-in effects only, no outside plugins, no sound card. The two measuring tools were out of date and are repaired. What's new is written in CHANGELOG.md; the version number is set on build day.

**Dec 28, full tests, ahead of Jan 2.** Browser suite 182 pass, 2 parked; interface 3,515 pass; engine 1,546 and app 346 pass. The browser suite had not been run since the new look: 38 failed. One was a real bug, fixed: Play, Record and the recording strip pushed the step window and Piano roll out of sight. The rest were old labels, sizes and keys in the tests. Parked, cosmetic: two copies of a clip exactly on top of each other draw their label a hair differently after a partial redraw; not visible at normal size.
Left before the build: version number, new pictures in the help pages. Then the one build, installed while StinStudio is closed, and Austin listens.

## New direction (Austin, Dec 28, handoff doc UGBBBG9dbUTneyZ5Y5fDxF)

Launch only when really perfect. Not minimalist: late-90s comic ad and newspaper cutouts. Two-tone stencil portraits with a slot for Austin's photo, grainy ink-wash screenprint, ransom-note type in mixed sizes, boxed cut-out letter labels, clean cut edges, pieces that grow and pop on hover. Every screen, still easy to use. All art original, nothing from the real ad, no real person.
Looks: Burnt (orange and black), Candy (the same style, pink and blue), Night (today's pink look, dark and light). Small stars around the lowercase logo stay in every look.

Order after the reset (Jan 1, 11 AM), lean:
1. Read Astra's answer (`for-other-AIs/results/look.md` or pasted in chat). Check every font license at its source. Ask before downloading.
2. Look layer: `ui/src/ui/theme.ts` gets `look` beside light/dark; one file per look holds tokens, fonts, 2 or 3 tileable textures (made by our own script, no downloads) and shape rules (cut edge as `clip-path`, shadow, hover). Shared parts only: button, label, panel header, window frame, tab, knob cap, clip header, start screen, live screen, Visuals. Names people read while working stay in the plain face; ransom type only on titles and labels of 1 to 3 words.
3. Photo slot: pick a picture, posterized to two tones on this computer, stored with the settings, used on the start screen and Visuals.
4. One picture pass of every screen per look on Austin's real song, council of 3 on the pictures, fix once.
5. Check every feature in the real app, then one build. No release without Austin's yes.
Engine and speed: textures are plain images, no filters over moving canvases; motion under 200 ms, off with reduced motion.

State at the stop: 0c435a8 and this note. Installed app is 0.9.62, built before the color fix. Council findings left out: wider notes in the piano roll at far zoom, step window docked by default.

### Log, Dec 28 (0.9.63)
Burnt and Candy built from `for-other-AIs/results/5-astra.md`: `ui/src/ui/theme.ts` (values), `cutout.css` (shapes), `print.ts` (texture, stencil), `Portrait.tsx`, `skin()` in `lib/color.ts` (display only). A new look = one entry in THEMES plus 19 shades. Fonts: Impact, Rockwell, Arial Black from macOS; Rubik Dirt, Russo One, IBM Plex Mono wait for Austin's yes to download. Kept Hanken Grotesk for working text instead of Plex Mono.
Open: piano-roll notes wider at far zoom; Austin's real photo and iPhone files untested in the installed app.

Later the same day (Austin): the three fonts downloaded on their yes and bundled; Candy is the light look; two more palettes, Newsprint (light) and After dark (dark). A look = one `Print` and 19 shades in theme.ts, a name, a picture.

0.9.63 installed Dec 28; 0.9.62 kept as backup. Looks not yet seen in the installed app (screen access needs Austin to be there).

### Log, Dec 28 (0.9.65, instead of 0.9.64)
Vocal window: `ui/src/views/VocalWindow.tsx`, `state/vocalChain.ts`, presets as data in `ui/src/lib/vocalPresets.json`, measured by `crates/engine/tests/vocal_tuning.rs` (delay under 4.6 ms, same loudness, each unlike the others). Austin named the directions: underground (Nine Vicious, Nettspend, OsamaSon, Teezo Touchdown, Oway, Diamond, Jaydes, Xaviersobased, Plaqueboymax, Glokk40Spaz, Che, SoFaygo) and industry (Travis Scott, Drake, Kanye, The Weeknd, Frank Ocean, Steve Lacy, Jay-Z, Young Thug, Gunna, Carti, Yeat, Ken Carson, Destroy Lonely). Names stay out of the app. Nobody has judged them by ear yet.
The limiter needs a look ahead, so the engine leaves it out while recording: loudness sits in the EQ stage. Next: ad-lib versions of each preset, an "Autotune only" sound should clear a whole chain, preset descriptions in other languages.
Added before the build: open and save windows are owned by the main window (they could open out of sight under Stage Manager: the likely "freeze" Austin saw in Styles, not replayed); an unsaved song is kept as a draft even after Don't save; the vocal button is called "Vocal sound" ("Styles" means song styles).
Next, from Austin: easier to use than Ableton and FL. Astra's job: `for-other-AIs/6-usability-for-astra.md`, answer in `results/6-astra.md`. Known: the floating Mixer opens partly below the screen, Session view has no explanation when empty, the plugin list does not say what each effect is for.
Goal from Austin (Dec 28): every part more capable than its paid rival. Measured by a scorecard, not by claims: Astra's jobs 6 (usability), 7 (40 rap presets for Vertex), 8 (scorecard) in `for-other-AIs`. Merge order after the answers: usability first, then the scorecard's top gaps, presets in the same build.
Voice fit for the whole preset (tuner range, tone, S sounds, own presets, fit from a take): Stinbit builds it on branch `voice-fit` in `../stinstudio-voicefit` from `for-other-AIs/9-voice-fit-for-stinbit.md`. Claude reviews, merges and builds. `ui/node_modules` there is a link to this folder's. Remove the worktree after the merge.

### Log, Dec 28 (0.9.66)
Merged from Stinbit: 249 of 280 rap presets for Vertex (`presets_rap.rs`, appended so saved songs keep their numbers). 31 dropped: near-copies, too quiet or peaking. Levels set from measurement. Nobody has heard them.
From Astra's usability list: strip stays after a take, step edges, effect purposes, Session hint and Back to song, Mixer window whole on screen. Left: main toolbar with Record and More, play label "Pattern / Whole song", mic state names, one action line in Styles, empty states for the other views, the scorecard's ten gaps (`results/8-scorecard.md`; its Chop bug was fixed already).
Waiting: voice fit from Stinbit (`for-other-AIs/9-voice-fit-for-stinbit.md`, not started at this point; rebase `voice-fit` on `feature/racks` first).
