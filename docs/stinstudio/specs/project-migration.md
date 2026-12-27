# Project migration: new fields without breaking StinStudio projects

Status: design spec, M0 lane C. **Verified** = read in the code (`file:line`); **Proposed** =
this spec's design.

## Goal

StinStudio projects gain Session, rack, groove, feel and MIDI-effect data. Requirements:
1. Every StinStudio project opens in StinStudio and plays identically.
2. A StinStudio project saved by StinStudio **without** using fork features is byte-for-byte
   what StinStudio would write (so the fork never perturbs upstream files or tests).
3. A StinStudio project opened in upstream StinStudio never loses fork data silently.
4. Rebasing on upstream (which will keep bumping its own format) never collides with fork
   numbers or JSON keys.

## Verified: how versions and loading work today

- `PROJECT_VERSION = 9`, with its history in the doc comment (`crates/engine/src/model.rs:70-78`).
  `Project::version` is the first field (`model.rs:83`).
- `Project::migrate` brings any loaded project up to date and is idempotent
  (`model.rs:3139-3142`); version-gated steps look like `if self.version < 3 { … }`
  (`model.rs:3215`); at the end `self.version = self.version.max(PROJECT_VERSION)`
  (`model.rs:3261`), so a newer file keeps its higher number in memory
  (`crates/engine/tests/engine.rs:177-178`).
- `Project::from_json` rewrites legacy JSON before deserializing (`model.rs:3280-3360`,
  helper `migrate_sampler_envelopes` at `model.rs:1148`).
- Load paths, all of which call `migrate`: open/recover/draft
  (`crates/engine/src/engine/project_files.rs:166-173`), `new_project` (`project_files.rs:21`),
  `Engine::new` (`crates/engine/src/engine.rs:731`), `set_project` (`engine.rs:1435`, fed by
  `from_json` in `app/src/actions.rs:3676`), the bundled demos (`crates/engine/src/demo.rs:287-288`).
- Unknown JSON fields are dropped by serde; the open warns when the file's `version` is
  higher than the build's (`project_files.rs:169-173`, `project_files.rs:197-201`), tested by
  `a_file_from_a_newer_app_opens_with_a_warning` (`crates/engine/tests/engine.rs:161-184`).
  Unknown **enum variants** (a new `ChannelSrc` kind, a new `FxKind`) are not dropped: they
  make `from_json` fail, so the file does not open at all ("not a StinStudio project").
- One serializer for files: `project_document` writes
  `{"format":"wave-project","version":2,"project":…}` (`project_files.rs:304-306`), used by
  save/save copy (`project_files.rs:313`) and ZIP export (`crates/engine/src/project_zip.rs:73`);
  recovery and drafts go through `save_copy` (`app/src/recovery.rs:115`, `app/src/drafts.rs:110`).
- Established field style: `#[serde(default, skip_serializing_if = …)]` so absent = default
  and default = absent, e.g. `markers` (`model.rs:113-116`), `cc_maps` (`model.rs:132-133`),
  `meta` ("an all-empty info serializes to nothing", `model.rs:134-137`).
- Other versioned files: FX chain presets have their own `VERSION = 1`
  (`app/src/fx_chains.rs:23`) and refuse newer ones (`fx_chains.rs:84`).
- Parity contracts that new fields must also satisfy: the browser mock's op port
  (`crates/engine/tests/ui_ops_fixture/main.rs:1-8`) and the TS types
  (`ui/src/api/types.ts:913`, `Project`).

### Construction sites a new field would touch

Counted on this branch. Raw occurrences (struct literals and patterns, excluding
declarations):

```
for s in Clip Pattern Channel Fx Project Track; do printf "%s " $s
  grep -rn --include=*.rs -P "(?<![A-Za-z0-9_:])$s \{" crates app/src \
    | grep -v -P "\b(struct|enum|impl|fn)\b" | wc -l; done
# Clip 190, Pattern 81, Channel 56, Fx 18, Project 2, Track 28
```

Full literals (no `..spread`, so a new non-`Option` field is a compile error at each), counted
by matching braces of each occurrence:

| struct | full literals | of which test code | files | `Default` impl |
| --- | --- | --- | --- | --- |
| `Clip` | 72 | 51 | 53 | no |
| `Pattern` | 66 | 46 | 45 | no |
| `Channel` | 16 | 12 | 8 | no (`Channel::new`) |
| `Insert` | 12 | 7 | 7 | no |
| `Fx` | 5 | 3 | 5 | no (`catalog::new_fx`) |
| `Track` | 5 | 1 | 3 | no (`Track::new`) |
| `Project` | 2 | 1 | 2 | no |

(The `Project` literals are `crates/engine/src/demo.rs:15` and
`crates/engine/tests/ui_ops_fixture/common.rs:131`.)

## Proposed: rules for every new field

1. **Default-absent**: `#[serde(default, skip_serializing_if = "<is default>")]` on every
   fork field, with an `is_empty`/`is_default` helper. A project that uses no fork feature
   serializes exactly as upstream (requirement 2).
2. **Prefer cheap homes**: new top-level data goes in **one** `Project` field (2 literals);
   new kinds go into enums (`ChannelSrc::Rack`, `FxKind::Rack`, `AutoTarget::Macro`) or
   `Option` fields on low-literal structs (`Fx::rack`). Never add a field to `Clip`
   (Session embeds `Clip` instead, `session-view.md`). The one unavoidable struct field is
   `Pattern::feel` (66 literals): a single mechanical commit adds `feel: Feel::default()`
   everywhere, before any feature work, so feature PRs stay small.
3. **Namespaced wire names**: every fork key and enum tag on the wire is prefixed `stin`
   (Rust names stay natural via `#[serde(rename = …)]`):

   | Rust | wire |
   | --- | --- |
   | `Project::stin: StinProject` (session, grooves, grooveAmount, format) | `"stin": {…}` |
   | `Pattern::feel` | `"stinFeel"` |
   | `Fx::rack` | `"stinRack"` |
   | `ChannelSrc::Rack` | `"kind": "stinRack"` |
   | `FxKind::Rack` | `"type": "stinRack"` |
   | `AutoTarget::Macro` | `"kind": "stinMacro"` |
   | `ChanFunc::{scale, chord}` (MIDI effects) | `"stinScale"`, `"stinChord"` |

   The other specs show unprefixed names for readability; this table is normative.
   Reason: FEATURES.md says StinStudio has "no Session view or clip launcher yet"
   (`FEATURES.md:44`), so upstream may add its own `session`; a prefix makes a key collision
   impossible and makes the fork's footprint greppable (`grep -n '"stin'`).
4. **Validation on the load path too**: `migrate` brings fork data to what the ops accept
   (drop slots on missing tracks/scenes, clamp groove points, drop macro maps to vanished
   targets), as upstream does for warp markers and CC maps (`model.rs:3238-3260`).

## Proposed: version strategy

```rust
/// StinStudio's own format, independent of upstream's PROJECT_VERSION.
/// 1: Session grid, grooves, feel, racks, macros, MIDI effects.
pub const STIN_FORMAT: u32 = 1;
/// Added to the upstream version on save while fork data is present.
pub const STIN_VERSION_GUARD: u32 = 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StinProject {
    pub format: u32,                     // STIN_FORMAT when written
    #[serde(default, skip_serializing_if = "SessionGrid::is_empty")] pub session: SessionGrid,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub grooves: Vec<Groove>,
    #[serde(default = "one", skip_serializing_if = "is_one")] pub groove_amount: f32,
}
// Project:
#[serde(default, skip_serializing_if = "StinProject::is_empty")]
pub stin: StinProject,
```

- **In memory**, `Project::version` keeps upstream's meaning, so every upstream
  `if self.version < N` step keeps working after a rebase.
- **On save** (`project_document`, the single writer): if the project holds any fork data
  (`Project::uses_stin()`: `stin` non-empty, any `feel`, rack, macro target or MIDI effect),
  write `version = upstream + 1000` (e.g. 1009) and `stin.format = STIN_FORMAT`. Otherwise
  write the plain upstream version and no `stin` key.
- **On load**, first thing in `migrate` (every path calls it): `if version >= 1000 { version -= 1000 }`.
  The newer-file check in `open_inner` (`project_files.rs:197`) decodes the same way, and
  also warns when `stin.format > STIN_FORMAT` ("saved by a newer StinStudio").
- **Effect in upstream StinStudio**: a fork file with fork data shows
  "saved by a newer app (project format 1009 > 9)" before a save could drop anything
  (requirement 3); a file that uses a fork enum variant (rack channel, rack effect) fails to
  open instead — also no silent loss.
- **Rebase**: upstream bumping to 10 makes the guard 1010 automatically; fork migrations key
  off `stin.format` only (`if self.stin.format < 2 { … }` after upstream's steps), never off
  `version`.
- `.wavechain` presets containing an effect rack are written with `VERSION = 2` (only then),
  so upstream refuses them cleanly (`fx_chains.rs:84`).

## Proposed: TS and mock

`ui/src/api/types.ts`: optional fields mirroring the wire names (`stin?`, `stinFeel?`, …).
`ui/src/lib/applyOps.ts` ports every new op; `ui_ops_fixture` gets a base with fork data so
parity covers it. The UI never writes `version`.

## Round-trip tests (`crates/engine/tests/stin_format.rs`)

1. **Upstream identity**: for `tests/fixtures/demo_v1.wave`, the bundled demos
   (`crates/engine/src/night_tram.json`, `obsidian.json`) and `Project::{demo, sketch, empty,
   routed}`: open → save → the document is byte-identical to the same save with every fork
   code path disabled (`uses_stin() == false`, no `"stin` substring, `version == PROJECT_VERSION`).
2. **Fork round trip**: a project using every fork feature → save → open → `Project` equal;
   file has `version == PROJECT_VERSION + 1000` and `stin.format == STIN_FORMAT`; in memory
   after open `version == PROJECT_VERSION`.
3. **Guard decode on every load path**: the same JSON through `open`, `set_project`
   (`from_json` + `migrate`), `new_project` and `Engine::new` yields equal projects.
4. **Newer warnings**: `version` 1010 warns "newer app"; `stin.format = STIN_FORMAT + 1`
   warns "newer StinStudio"; 1009 with the current format opens quiet (extends
   `engine.rs:161-184`).
5. **Fork data is confined**: deleting every `stin`-prefixed key and decoding the version
   gives exactly the project with fork features removed — proves upstream loses only fork
   data.
6. **Idempotence**: `migrate` twice equals once, for fork and plain projects.
7. **Load-path validation**: a hand-edited file with a slot on a missing track, a groove
   point out of range and a macro map to a deleted effect opens, and is cleaned as the ops
   would; nothing panics.
8. **Old formats**: the existing version tests keep passing unchanged (`warp.rs:230-232`,
   `signatures.rs:204`, `engine.rs:189` demo_v1).

## Order of work

1. Mechanical commit: `Pattern::feel` field + `Feel::default()` in the 66 literals, `stin`
   field on `Project` (2 literals), helpers, `STIN_FORMAT`, guard encode/decode, tests 1–6.
2. Feature PRs add their data inside the reserved homes with their own load-path validation
   and a case in test 2.

## Open questions

1. **USER DECISION** — Interop with upstream StinStudio: write the version guard (upstream warns
   "newer app" and a save there drops fork data; rack projects do not open there) — or skip
   the guard and let upstream open fork files silently, losing fork data on save? Default:
   guard on; StinStudio files are meant to be opened in StinStudio.
2. A distinct file extension (`.stin`)? **Default: no** — keep `.stinstudio`, the guard already
   protects the data, and a second extension doubles open/save dialogs (`app/src/lib.rs:1659`).
3. Store fork data inside `Project` or in the document envelope? **Default: inside
   `Project`** — `set_project`, the CLI `context --full` and undo snapshots carry only the
   `Project`, not the envelope.
4. Prefix rule also for TS property names? **Default: TS mirrors the wire names** (`stinFeel`),
   so mock and fixture JSON need no mapping layer.
5. Guard offset 1000 vs a separate flag. **Default: offset** — it is the only lever upstream's
   existing check reads.
