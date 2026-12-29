# Workflow readiness: practical production and vocal recording
December 29, 2026 | isolated lesson-comics worktree, not the installed release

## Tested changes
- The Stash opens with Cmd/Ctrl+Shift+F or sidebar, without stopping playback.
- Search, keyboard select/commit (Enter), explicit add (Cmd/Ctrl+Enter), replace (Shift+Enter), solo preview (Option/Alt+Enter), double-click and direct device swap. Mouse audition remains available. A swap preserves channel identity, notes, level, pan and mixer route; orphaned automation still requires confirmation.
- Sample audition and replacement work while transport plays in the browser engine fixture. Native synthesized-instrument audition requires a stopped transport; browse without interrupting and use explicit solo preview, or commit a replacement to hear it in the song. Active recording disables preview and mutation from the Stash.
- Option/Alt+C clones one selected channel and its pattern notes and per-channel loop; one undo, no repeat while key held, no interception in text/modal/multiple selection.
- Vocal recording checks current audio-device status after arming the mic, not stale status. If input fails or request only partially succeeds, restore previous transport flags, retain the prepared track, and show the settings action. No fabricated take.

## Reproducible results
Chromium mock engine, isolated built-in sketch, local Mac; timing is automated interaction wall time, not human or native audio latency. Count query typing as one gesture. One run per journey, not a statistical benchmark.

| Workflow | Before | After |
| --- | ---: | ---: |
| Find/audition/add mouse | 4 gestures / 406 ms | 4 / 475 ms |
| Open finder during playback | transport stopped / 186 ms | transport continues / 188 ms |
| Find/audition/replace mouse | 4 / 416 ms | 4 / 414 ms |
| Find and add exact sound by keyboard | n/a | 3 / 204 ms |
| Direct device swap | n/a | 3 / 372 ms |
| Preview a sample and explicitly replace live | n/a | playback and notes preserved |

Browser regression: 13/13 passed: `workflowSpeed.spec.ts`, `soundSearch.spec.ts`, `workspaceDevices.spec.ts`; includes compact finder, old-name aliases, deep cut roundtrip and favorites recovery. Focused Stash 17/17; vocal/recording 27/27; clone 6/6. Full UI: 3,655/3,655 in 355 files (119.48 s). The first complete run caught eight missing/insufficient tooltips including the preset exchange; added real contextual help for all and tightened the coverage gate from six allowable gaps to zero. Retest and TypeScript passed. Source logs: target/workflow-speed (ignored build output); reproduce via local Playwright installation + isolated configuration.

## Actual native engine reference (0.9.68, separate previously packaged QA clone)
Factory demo scratch project; isolated HOME/session directories. New project 150 ms, read from saved file 31 ms. Offline 32-beat master 21.099s at 44.1 kHz stereo/16-bit, 2.631s wall-clock (~8x realtime), peak -1.2 dBFS, zero clipped samples. Ten individual insert stems (plus Master.wav) exported in 27.197s; all are stereo 44.1 kHz, same length, non-silent and zero clipped samples. Saved scratch file hash unchanged. This verifies the existing engine, not a native build of today's UI edits; microphone recording and native live swap latency not measured.

## Honest comparative target
Reference primary docs: [FL workflow](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/basics_workflow.htm), [FL shortcuts](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/basics_shortcuts.htm), [Ableton Live Browser](https://help.ableton.com/hc/en-us/articles/12927340213660-The-Live-12-Browser), [Live shortcuts](https://www.ableton.com/en/live-manual/12/live-keyboard-shortcuts/).
Do not claim overall superiority without same-hardware same-project timed trials. FL and Live have mature shortcuts, instrument preview, editing and workflow conventions. Our new keyboard interaction count and continuity resolve specific measured friction, not all feature gaps. The next gates for actual competitive workflow: non-mutating synth audition in context (independent audio path), full native vocal tracking/monitoring and punch-in with device failure and latency checks, arrangement/audio consolidate and routing workflow benchmarks, and matched human task time on FL and Live. Existing Windows results in perf/realworld are older builds on Windows; do not market them as current Mac A/B.

No user songs, installed app or main worktree changed. No release.
