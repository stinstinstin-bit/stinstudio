# StinStudio M0 design specs

These specs plan StinStudio's Ableton-style additions on top of StinStudio's FL-style engine,
each split into what was verified in the code (with `file:line`) and what is proposed:
[session-view.md](session-view.md) — a clip launcher grid with scenes, bar-quantized launching
that reaches the audio thread through prebuilt timeline slots and fixed-size `rtrb` commands,
and Ableton's Back to Arrangement rule, plus a real-time spike plan;
[racks-and-macros.md](racks-and-macros.md) — instrument, effect and drum racks with chains
and 8 macro knobs, with delay compensation through every chain;
[groove.md](groove.md) — a project groove pool applied at timeline build, never written into
notes, and extractable from an audio clip's transients;
[project-migration.md](project-migration.md) — serde defaults, `stin`-prefixed wire names, a
fork format number and a version guard so old StinStudio projects open unchanged and upstream
never drops fork data silently, with round-trip tests and literal-count data; and
[midi-effects-and-audio-workflow.md](midi-effects-and-audio-workflow.md) — Scale and Chord as
extensions of the existing channel functions (arpeggiator already exists), freeze and bounce
in place reused from the existing Consolidate/Export in place, a new resample source, and
non-destructive quantize. Each spec ends with open questions and recommended defaults; the
ones marked **USER DECISION** change the product and need an answer before implementation.

## Where each design stands (checked against the code 2026-12-26)

| Design | State | Still open |
| --- | --- | --- |
| session-view | built | |
| racks-and-macros | built | acceptance test 2 |
| project-migration | built, except the version guard | the guard was left out on purpose: files need not open in StinStudio |
| groove | built | grooves as files outside a project, a groove on an audio clip |
| midi-effects-and-audio-workflow | built | |

Open elsewhere: controller setups were written from published protocols and not tried on the
hardware, automation clips do not copy between two running copies of the app, and Windows runs
one copy at a time.
