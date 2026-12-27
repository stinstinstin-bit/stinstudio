# StinStudio M0 design specs

These specs plan StinStudio's Ableton-style additions on top of Synkopa's FL-style engine,
each split into what was verified in the code (with `file:line`) and what is proposed:
[session-view.md](session-view.md) — a clip launcher grid with scenes, bar-quantized launching
that reaches the audio thread through prebuilt timeline slots and fixed-size `rtrb` commands,
and Ableton's Back to Arrangement rule, plus a real-time spike plan;
[racks-and-macros.md](racks-and-macros.md) — instrument, effect and drum racks with chains
and 8 macro knobs, with delay compensation through every chain;
[groove.md](groove.md) — a project groove pool applied at timeline build, never written into
notes, and extractable from an audio clip's transients;
[project-migration.md](project-migration.md) — serde defaults, `stin`-prefixed wire names, a
fork format number and a version guard so old Synkopa projects open unchanged and upstream
never drops fork data silently, with round-trip tests and literal-count data; and
[midi-effects-and-audio-workflow.md](midi-effects-and-audio-workflow.md) — Scale and Chord as
extensions of the existing channel functions (arpeggiator already exists), freeze and bounce
in place reused from the existing Consolidate/Export in place, a new resample source, and
non-destructive quantize. Each spec ends with open questions and recommended defaults; the
ones marked **USER DECISION** change the product and need an answer before implementation.

## Where each design stands (checked against the code 2026-12-26)

| Design | State | Still open |
| --- | --- | --- |
| session-view | built | bounce a slot to audio, a guide page |
| racks-and-macros | built | `makeRack`/`explodeRack` as shared app actions, acceptance tests 2, 4 and 6 |
| project-migration | built | |
| groove | not built | all of it (Pulse has a groove template of its own) |
| midi-effects-and-audio-workflow | not built | Scale and Chord functions, non-destructive quantize, resample |

Open elsewhere: plugin instrument latency is not compensated (`docs/architecture.md`), Warp slots
cannot be played from MIDI or renamed (`docs/warp.md`), songs end at 512 bars (`TOTAL_BEATS`),
markers have no colour, and notes and clips do not copy between two running copies of the app.
