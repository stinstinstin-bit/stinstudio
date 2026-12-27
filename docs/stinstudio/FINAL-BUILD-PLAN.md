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

## Stage 1: the freeze (first, it can stop the app)

- [ ] `crates/engine/src/chanfunc.rs` `Live::run`: the arpeggio step no longer repeats forever. The test
      `a_live_arpeggio_keeps_stepping_while_the_song_plays` (`tests/chan_functions.rs`) ends but fails at rate 0, "the steps
      go on". Find out whether the test or the fix is wrong; it must pass at every rate.
- [ ] Search the audio thread for other loops that could fail to advance.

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
- [ ] Bundled plugins' own windows can only be seen in the real app: do these in stage 6.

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
