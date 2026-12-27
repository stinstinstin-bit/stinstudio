# StinStudio final build: plan

Written 2026-12-26. Start from branch `feature/racks`. Everything here ships in **one** build, installed once at the end.
Austin has never coded: speak plainly, run everything for them, ask before publishing.

## Rules that keep it cheap

- Work in a fresh chat that reads this file, not in the long old one.
- Check usage at the start and after every stage. At 80% of the 5-hour limit finish the step in hand, commit, tick it
  here and stop. Never start a stage above 70%.
- One commit per ticked step, so a stop loses nothing.
- Before building anything, spend one search on what already exists; fill gaps only.
- While working run only the tests of the files touched. The full run (`full.sh` steps: clippy, fmt, all Rust tests, doc
  tests, tsc, both UI halves) happens once, in stage 6. Repeat it only for what a fix touches.
- No release build before stage 6. Look at screens in the preview until then.
- Stages 2 and 3 all touch `Playlist.tsx`, `playlistDraw.ts` and `applyOps.ts`: one worker, in order. Only stage 4 and
  stage 5's list-making are independent; use a helper for them only if it saves time without repeating reading.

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
glide, freeze, count-in, mastering and loudness targets, missing-file relinking, markers, a lyrics notebook.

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
- [ ] **808s that slide.** Check it is easy from the grid: overlap or mark a note and the 808 slides, cut by the next one.
- [ ] **Compare with a released song.** Load a reference track, switch to it at equal loudness; it is never exported.
      The search found nothing like it.
- [ ] **First five minutes.** A new user gets to a beat or a vocal without reading anything; one skippable hint per step.
- [ ] **Recording never loses a take.** Mic unplugged, disk full or app closed mid-take: what was recorded is kept.
- [ ] **A full song stays smooth.** About 40 tracks with vocals and plugins on this Mac: no crackles, timeline stays fluid.
- [ ] **A broken plugin does not take the song down.** Check what happens when one crashes; the song must be safe.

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
- [ ] **The "ask ChatGPT" button.** It opens ChatGPT's website with a prompt that says Synkopa and describes an old version.
      Rewrite: StinStudio's name, this version's real features, menus and keys, plain-language answers. Build the text from
      the app's own feature list and version so it cannot go stale, with a test that fails on "Synkopa" or an old version.
      Show the person what will be sent; put nothing personal in it.

## Stage 1: the freeze (first, it can stop the app)

- [ ] `crates/engine/src/chanfunc.rs` `Live::run`: the arpeggio step no longer repeats forever. The test
      `a_live_arpeggio_keeps_stepping_while_the_song_plays` (`tests/chan_functions.rs`) ends but fails at rate 0, "the steps
      go on". Find out whether the test or the fix is wrong; it must pass at every rate.
- [ ] Search the audio thread for other loops that could fail to advance.
- [ ] Safety net for any future freeze: every loop on the audio thread has a hard step limit, so it gives up on that note
      instead of hanging. If the sound still stops answering for about 2 seconds, the app saves a recovery copy, switches off
      the part that hung, restarts the sound and says in one plain line what it turned off. No force quit. (On 2026-12-26 the
      audio restart itself got stuck behind the hung thread, so the rescue must not wait for that thread.)
- [ ] Prove it: a test build with a deliberately stuck instrument recovers, and autosave keeps saving while the sound is hung.

## Stage 2: parts that can differ

- [ ] See the Soft-look Playlist on screen: notes on the grid in their own colour, no block behind (`clipOpen`).
- [ ] Copying, pasting, duplicating and splitting a pattern clip gives each piece its own notes (`ownCopies`, `clipPatterns`
      in `ui/src/lib/instrumentTracks.ts`), kept out of the pattern list. "Linked copy" stays as a choice.
- [ ] Opening such a clip shows the notes of every channel in it. Old songs open unchanged.

## Stage 3: make the song on the timeline

- [ ] Each track can be one sound. Click its lane to place a hit or note on the grid; drag, stretch, delete. No pattern
      to make first. Builds on instrument tracks and `newNoteClip`.
- [ ] Pencil: hold and drag to paint hits and notes.
- [ ] Lines on a track for volume, filter, pan or any knob: freehand, straight, curved.
- [ ] Fades by dragging the corners of audio.
- [ ] Select a stretch of time across tracks: copy, cut, repeat, delete.
- [ ] Drag a part's edge to loop it.
- [ ] One-click tools on a track or selection: high-pass sweep, reversed sub into the drop, bassline (Keystone's Bass
      written as notes on the track), build (snare roll, riser, filter sweep). All leave ordinary, editable parts.

## Stage 4: StinStudio stands alone

- [ ] Remove Synkopa's Discord, website and GitHub links and its name from the app, site and docs.
- [ ] Check update checks and server calls: none may go to Synkopa.
- [ ] Keep `LICENSE`, `THIRD_PARTY_NOTICES.md`, the copyright notices, and one line on the Licenses page: a modified version of
      Synkopa, © its original authors, AGPL-3.0, with where to get the source. The licence requires these.
- [ ] `.synkopa` songs still open.

## Stage 5: every plugin usable

- [ ] List every built-in instrument and effect and every bundled plugin.
- [ ] By script: each loads, makes or passes sound, is not silent or broken, and its settings survive save and reopen.
- [ ] In the preview: each built-in window opens, fits, and its controls respond, in the Soft look.
- [ ] For each instrument: drag to an empty track, place notes on the grid, play, and export. The export must contain that
      sound at the right notes and times. A plugin that starts silent gets a good starting sound.
- [ ] Keep a table here, one row per plugin: loads, sounds, onto the grid, window, controls, saves. No blanks at the end.
      One that cannot be made to work is reported to Austin, never hidden or dropped quietly.
- [ ] Bundled plugins' own windows can only be seen in the real app: do these in stage 6.

## Stage 5b: the vocal booth

- [ ] Measure the delay from mic to headphones with each vocal preset; list what each effect adds. Get every live preset
      under the target, or give it a live version that is.
- [ ] Check autotune, takes and comping against the must-haves; fill gaps only.
- [ ] For each artist direction: read up on how those vocals are made (published engineer interviews and breakdowns), list which
      existing presets already cover it, then fill gaps. Name presets by sound, not by artist, as the app already does; the
      search finds them by style words. They shape the user's own voice and never imitate a person's. Austin judges by ear.
- [ ] Voice setup ("Fit to my voice"), for any user: rap for about 20 seconds, no beat. The app measures level, pitch range,
      tone, S sounds, room noise and dynamics, then fits every vocal preset to that voice and mic. Runs on the computer; the
      recording is not sent anywhere. Saved as a voice profile; several people or mics can each have one; redo any time.
      Plain measured rules, so the same take always gives the same result, and every setting stays visible and editable.
- [ ] Preset maker: pick a direction (hard tune, smooth, dark and wide, blown out, clean), move a few big knobs (Tune, Grit,
      Space, Bright, Width) while hearing yourself, save with a name. Save it as a file to share; opening one fits it to the
      person who opens it. Check the existing preset, Style and chain-saving code first and build on it.
- [ ] Preset quality: professional, clearly better than BandLab's. A few excellent ones beat many average ones; drop any that
      is not. Build and check them on dry rap takes: many different voices (quiet, loud, low, high, noisy room;
      free to use), with Austin's as one of them, never tuned to one person. Test each with and without the voice setup. Each must: match loudness when switched on and off (so louder is not mistaken for better),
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
