# Session view (clip launcher)

Status: design spec, M0 lane C. Built, except where the README's table says otherwise. Sections are marked
**Verified** (read in the code, cited `file:line` at commit of branch `m0/lane-c-specs`) or
**Proposed** (this spec's design; assumptions are called out).

## Goal

An Ableton-style Session view next to StinStudio's Playlist: a grid of clip slots (one column per
playlist track, one row per scene), clips that loop until stopped, launching quantized to the
bar by one global setting, per-track stop buttons, Stop All, and Ableton's "Back to
Arrangement" rule. Follow actions, per-scene tempo/signature, clip launch modes (gate, toggle,
repeat), legato and session recording are deferred.

## Verified: what the engine gives us

- A playlist track is a lane, not an instrument: `Clip::track` is a lane index
  (`crates/engine/src/model.rs:2574-2575`), each track plays into one insert
  (`model.rs:179-180`). A pattern clip plays notes of global channels
  (`docs/architecture.md:156-165`); a channel goes to its own insert or the clip's track's
  insert (`model.rs:1568-1571`). So a Session column = a playlist lane, with the same routing.
- Track reorders keep ids with positions and move contents; clip lanes are re-indexed by the
  UI (`ui/src/state/actions.ts:986-991`), and `RemoveTrack` drops/shifts clips by index
  (`crates/engine/src/ops.rs:518-523`).
- All edits are ops applied atomically (`ops.rs:1721-1732`); undo is a whole-project snapshot
  taken before each batch (`crates/engine/src/engine.rs:1268`). The browser mock's op port
  (`ui/src/lib/applyOps.ts`) is pinned to the engine by a fixture
  (`crates/engine/tests/ui_ops_fixture/main.rs:1-8`).
- The audio thread receives prebuilt structures through an `rtrb` ring (`Cmd`,
  `crates/engine/src/rt.rs:1647-1768`, ring of 4096 at `engine.rs:935`). A new
  `Cmd::Timeline` swaps the whole `Timeline` and sends the old one back as `Garbage`
  (`rt.rs:2432-2440`); runtime state is carried across the swap by id (`carry_automated`,
  `carry_swaps`, `rt.rs:4730`, `rt.rs:4744`). If the garbage ring is full the old value is
  leaked, never freed on the audio thread (`rt.rs:2313-2318`).
- `Timeline` holds `clips: Vec<ClipRt>` sorted by start, `pats: Vec<PatRt>`, and the compiled
  tempo and signature maps (`rt.rs:1530-1548`); `build_timeline` makes it off-thread
  (`crates/engine/src/engine/graph.rs:1119-1257`), resolving audio (stretch renders included)
  through a `&Clip -> Option<(Arc<Audio>, f64)>` closure (`graph.rs:975`).
- `Rt::schedule(b0, b1, at, …)` walks every timeline clip each block segment
  (`rt.rs:3907`, loop at `rt.rs:3939`). A pattern clip longer than its pattern repeats it
  (`r0..=r1` passes, `rt.rs:3957-3961`); a note is cut at its clip's end
  (`nlen = nt.len.min(c.end - src)`); each event's frame offset is integrated through the
  tempo map (`delay_of`, `rt.rs:3912`). Audio clips are mixed by `mix_clip` from the clip's
  `start - offset` origin (`rt.rs:4126-4150`).
- Bar starts are found on the audio thread without allocation:
  `SigMap::next_bar_start` (`model.rs:2141-2149`), already used by the metronome inside
  `schedule`.
- SONG playback wraps at the loop range, else at `song_end` (`rt.rs:3375-3387`); the wrap
  itself is `rt.rs:3505-3511`. `song_end` is at least one bar and derives from arrangement
  clips only (`model.rs:3433-3441`).
- A counting global allocator test already proves "no allocation on the audio thread or the
  workers" for playback (`crates/engine/tests/rt_workers.rs:13-58`, driving
  `Engine::create_rt` + `Rt::process`, `rt_workers.rs:161-196`).
- Name clash: the app crate has private `struct Session` types (`app/src/web.rs:104`,
  `app/src/sketchpad.rs:24`). The engine types below are named `SessionGrid…` to keep greps
  and imports unambiguous.

## Proposed: rules (one obvious way)

1. A Session clip is a playlist clip that lives in a slot instead of on the timeline. Same
   kinds (pattern, audio), same editors (Piano roll, sample editor), same routing.
2. Launching is quantized by one global setting, default **1 bar**. No per-clip quantize in
   v1 (one place to look).
3. A clip starts at the quantize point and loops its region (`offset .. offset+len`) until a
   stop, another clip on its track, or a scene launch replaces it.
4. **Back to Arrangement rule** (Ableton): when a session clip *starts* on a track, that
   track stops following the arrangement — its playlist clips go silent and are drawn dimmed.
   Stopping the session clip leaves the track silent; it follows the arrangement again only
   after **Back to Arrangement** (one global button, lit while any track is overridden).
5. Launching a scene launches its slot on every track; a track whose slot in that scene is
   empty is stopped.
6. Launching while the transport is stopped starts SONG playback at the playhead and starts
   the clip immediately (Ableton). Launching while PAT mode loops switches to SONG
   (as a ruler click does today).
7. Moving a clip between Session and Playlist is a drag (copy with Ctrl) — no menu commands
   that duplicate the gesture.

## Proposed: data model

New project-level data (it lives in `Project::stin` and is written as `"stin": {"session": …}`
per `project-migration.md`, which also fixes the `stin`-prefixed wire names); no new field on
`Clip` (72 full literals).

```rust
/// model.rs, next to `Marker`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionGrid {
    /// Scenes top to bottom. Empty = no Session content (the field is then not written).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<Scene>,
    /// Filled slots, any order; at most one per (track, scene).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<SessionSlot>,
    /// Global launch quantization.
    #[serde(default, skip_serializing_if = "LaunchQuantize::is_bar")]
    pub quantize: LaunchQuantize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub id: Id,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSlot {
    pub scene: Id,
    /// The clip, exactly as on the Playlist: `track` = lane index, `kind` Pat or Audio,
    /// `start` always 0, `offset`/`len` = the loop region (beats), `group` always None.
    /// Ids come from `nextId` and are unique across Playlist and Session clips.
    pub clip: Clip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchQuantize {
    None,
    /// Grid steps in beats: 0.25, 0.5, 1, 2.
    Sixteenth, Eighth, Quarter, Half,
    #[default]
    Bar,
    TwoBars,
    FourBars,
}

// StinProject (Project::stin, see project-migration.md):
/// Session view: scenes, slots and the launch quantization. Older projects have none.
#[serde(default, skip_serializing_if = "SessionGrid::is_empty")]
pub session: SessionGrid,
```

Why embed `Clip`: stretch, warp, pitch, tune, gain, pan, polarity and the audio closure in
`build_timeline` (`graph.rs:1146-1160`) work unchanged, and `putClips` validation
(`ops.rs:335-360`) is factored into a shared `validate_clip(p, &Clip)` and reused.
Bounds (Proposed): ≤ 256 scenes, ≤ 4096 slots, tracks with index < 256
(`SESSION_TRACKS_MAX`, sizes the telemetry array below).

TS mirrors in `ui/src/api/types.ts` (`Project` at `:913`): `stin?: { session?: SessionGrid, … }`.

## Proposed: ops (`apply_ops`, undoable)

| op | payload | effect / validation |
| --- | --- | --- |
| `putSessionSlots` | `{slots}` | insert or replace by `clip.id`; refuses a second clip in an occupied (track, scene), a missing scene, `clip.start != 0`, kinds other than Pat/Audio, a `group`. `Dirty.timeline`. |
| `removeSessionSlots` | `{ids}` | by clip id. |
| `putScene` | `{scene, index?}` | insert (at `index`) or rename/recolor. |
| `removeScene` | `{id}` | also removes its slots. |
| `moveScene` | `{id, to}` | reorder. |
| `setLaunchQuantize` | `{quantize}` | `Dirty.params` only (sent as a fixed-size `Cmd`). |

Existing ops gain session cases (same batch, same undo step):
`RemoveTrack` drops/shifts slots like clips (`ops.rs:518-523`); `RemovePattern` and
`RemoveSource` drop slots that reference them (`ops.rs:949-955`, `ops.rs:894-…`);
`thaw_played` counts unmuted pattern slots as playing (`ops.rs:1766-1783`); the UI's
`reorderTrackOps` (called at `ui/src/state/actions.ts:987`) re-indexes slot lanes with clip
lanes. Every new op is ported to `ui/src/lib/applyOps.ts` with fixture cases.

Launching is **not** an op and not an undo step (like Play). Engine commands
(Tauri + CLI `stinstudio session …`, shared in `app/src/actions.rs`):
`session_launch {clipId}`, `session_launch_scene {sceneId}`, `session_stop {track}`,
`session_stop_all`, `session_back_to_arrangement`.

## Proposed: real-time design

### Prebuilt slots in the timeline
`build_timeline` also builds every session slot (unmuted, track exists, source resolves) into
a `ClipRt` with the same code as playlist clips, plus:

```rust
pub struct SlotRt {
    pub id: Id, pub scene: Id, pub track: usize,
    pub clip: ClipRt,            // start/end = +∞ while idle; the loop region is offset..offset+len
    pub loop_len: f64,
}
pub struct Timeline { /* … */ pub slots: Vec<SlotRt> /* sorted by (track, scene order) */,
                      pub scene_order: Vec<Id> }
```
Everything a launch needs (audio `Arc`, pattern index, channel indices) exists before the
command arrives, so launching only writes numbers.

### Launch state on the audio thread
```rust
#[derive(Clone, Copy)]
pub struct TrackLaunch {
    pub playing: u32,            // index into Timeline::slots, NONE = u32::MAX
    pub queued: u32,             // slot index, NONE, or STOP
    pub follows_arrangement: bool,
}
```
`Rt` owns `launch: Vec<TrackLaunch>` allocated once at `create_rt` with
`SESSION_TRACKS_MAX` entries. New fixed-size commands:

```rust
Cmd::Launch { clip: Id }            // resolved on the audio thread by binary search in slots
Cmd::LaunchScene { scene: Id }
Cmd::StopTrack { track: u32 }
Cmd::StopAll
Cmd::BackToArrangement
Cmd::LaunchQuantize(LaunchQuantize)
```
Ids, not indices, cross the ring: the timeline may be swapped between send and drain.

### Quantized start, sample-accurate
On drain, a launch computes its song beat `at`:
`Bar` → `timeline.sig.next_bar_start(self.beat).1` (strictly after the current block's
start beat), `TwoBars`/`FourBars` → next bar index divisible by 2/4, sub-bar values →
`ceil(beat / q) * q`, `None` → `self.beat`. If `at` is at or past the current wrap point
(`le`), it becomes the wrap target `ls` (shifted when the wrap happens).
When a segment `[b0, b1)` contains `at`, the slot's `clip.start = at`, `clip.end = +∞`
(pattern) or `at + loop_len` (audio, re-armed each pass), and the previous slot on the track
gets `clip.end = at` — so the existing `schedule` code cuts its notes at `at` and starts the
new notes with `delay_of(at)` frames: the same per-event integration as playlist clips, so
timing is sample-accurate at any block size and through tempo ramps. The first launch on a
track sets `follows_arrangement = false` at `at`.

### Playing a slot
`schedule`'s per-clip body (`rt.rs:3939-4156`) is extracted into a function and called for
(a) timeline clips on tracks that follow the arrangement, (b) at most one playing slot per
track. Pattern slots loop through the existing pass loop; audio slots advance
`start += loop_len` when `b0 >= end`. At the transport wrap (`rt.rs:3509`) every active slot's
`start`/`end` (and queued `at`) shift by `-(le - ls)` so a loop range or song end never
restarts a session loop. Cost per block: one extra clip per track.

### Carrying state across timeline swaps
A new `carry_launch(new, old, &mut launch)` next to `carry_swaps`: maps `playing`/`queued`
slot indices from old to new by slot id; a slot that disappeared (deleted, undone) stops at
once with the existing clip-edge declick (`DECLICK_S`, `docs/architecture.md:117-123`); a
region edit keeps phase (`start` carried, `loop_len` from the new slot).

### Telemetry
Per track one `AtomicU64` in `Shared` (`rt.rs:43`), packed `(playing slot id low bits,
queued flag, follows flag)`, published once per block; the UI draws playing/queued
(blinking)/stopped and dims overridden playlist lanes. No JSON polling.

### Delay compensation, routing, freeze
Slots play into the same track buffers / inserts as playlist clips, so plugin delay
compensation (`crates/engine/src/routing.rs:253-269`) is unchanged. Places that must learn
about slots: `unfed_inserts` (`graph.rs:1259`, else an insert fed only by a session clip
could be parked), `freezable_channels` (`crates/engine/src/engine/render.rs:961`, else
*Consolidate track* would freeze a channel a session clip still plays), `thaw_played`
(above). Exports render the arrangement only (unchanged).

### Transport wrap while the Session plays
While any track does not follow the arrangement, SONG playback wraps at `TOTAL_BEATS`
instead of `song_end` (a loop range still wraps), so an empty arrangement does not loop the
playhead every bar. With every track back on the arrangement the old rule applies.

## Proposed: Session and Arrangement together

| situation | result |
| --- | --- |
| transport plays the arrangement, user launches slot on track 3 | track 3 plays the slot from the next bar; its playlist clips go silent and dimmed; others continue |
| stop button on track 3 | slot stops at the next bar; track 3 stays silent (overridden) |
| Back to Arrangement | every overridden track rejoins the arrangement at the next quantize point; all slots stop there |
| Stop (transport) | everything stops; overrides are kept until Back to Arrangement (Ableton) |
| save / reopen | slots and scenes saved; playing/queued/override state is not saved; reopened projects follow the arrangement |

Arrangement recording of launches and "capture to arrangement" are deferred.

## Proposed: save, reopen, undo

`Project::stin.session` serializes through the single document writer
(`crates/engine/src/engine/project_files.rs:304-306`); `migrate` drops slots on missing
tracks/scenes/sources (a file is data). Undo/redo restore `session` with the snapshot; the
timeline swap then carries launch state (above). Launch commands never touch history.

## Acceptance tests

1. **RT safety, 64 clips** (`crates/engine/tests/session_launch.rs`): 8 tracks × 8 scenes
   (4 pattern columns with synth and sampler channels, 4 audio columns with stretched and
   warped audio). Using the counting allocator of `rt_workers.rs:13-58`: play, then over
   ≥ 400 blocks launch every scene in turn, single clips, stops, Stop All and Back to
   Arrangement, with commands sent between `process` calls. Assert 0 allocations during
   `process` (audio thread and workers) and every launch's start beat (from telemetry) is a
   bar start ≥ the command's beat. Repeat with block sizes 64, 256, 1024 and 97.
2. **Sample-accurate golden render**: one track, a 1-sample click pattern; offline
   `create_rt` loop at 48 kHz, 120 BPM; launch at beat 0.3. Expected click at exactly frame
   `96000` (bar 2) and every 96000 frames after, identical output for block sizes 1, 97, 256,
   4096, and with a tempo ramp across the bar (expected frame from `TempoMap` integration).
   Second case: launch a second slot on the same track 1.5 beats before a bar; the old
   slot's last note ends at the bar's frame, the new one starts on it.
3. **Round trip**: ops build 3 scenes / 10 slots → save → open → `Project` equal; JSON has
   `stin.session` only when non-empty; undo of `removeScene` restores slots; undo while a removed
   slot plays restarts nothing (it stays stopped) and allocates nothing on the audio thread.
4. **Mock parity**: fixture cases for every new op and for `removeTrack`/`removePattern`
   with slots (`ui_ops_fixture`).
5. **Wrap**: loop range 4 bars, a 3-bar audio slot playing across two wraps keeps its phase
   (render equals the same slot rendered without a loop range).

## Spike plan: real-time-safe launching (riskiest unknown)

Timebox 3 days on a throwaway branch, engine only, no UI:
1. Add `Timeline::slots` built from a hard-coded test project; extract the per-clip body of
   `schedule` into a function with no behavior change (diff the existing golden tests).
2. Add `Cmd::Launch`/`StopTrack`, `TrackLaunch` state, quantized start, wrap re-anchoring.
3. Add `carry_launch` and hammer it: launch, then send 1000 timeline rebuilds while playing.
4. Run tests 1 and 2 above. Measure `build_timeline` time with 64 slots on the demo project
   (target: < 5 ms added) and the per-block cost (target: < 1 % CPU at 256 frames).
Exit criteria: zero allocations, bit-identical renders across block sizes, no click at
launch on the audio slots (peak of the 2nd difference below the existing declick test's
threshold, `crates/engine/tests/clip_declick.rs`). If the shared-body refactor of `schedule`
regresses performance, fall back to a dedicated session pass that reuses only the note and
audio helpers.

## Open questions

1. Launch while stopped: start transport at the playhead and the clip immediately?
   **Default: yes** (Ableton).
2. Back to Arrangement: immediate or quantized? **Default: quantized to the global setting**
   (musical; Ableton users can press it a bar early).
3. Transport wrap while session plays: wrap at `TOTAL_BEATS` (16384 beats ≈ 2 h 16 min at 120
   BPM)? **Default: yes**; at the limit it wraps to 0 and session loops keep phase.
4. Empty slot in a launched scene stops its track? **Default: yes** (Ableton's default stop
   button). Per-slot "no stop button" deferred.
5. Session column for a track with automation clips: automation on the playlist keeps
   playing even when the track is overridden? **Default: yes** — automation clips are not
   track-bound in StinStudio's model (they target parameters); only pattern/audio/comp clips on
   an overridden lane are muted.
6. Shortcut to switch views. **Default: Tab, if the keymap has it free; otherwise F10.**
   Verify in `ui/src/keys*` before implementing.
7. **USER DECISION** — Session view placement: a full view that replaces the Playlist
   (Ableton's Tab toggle) or a dockable panel beside it like the Mixer? Default: full view
   with Tab, because a dockable grid competes with the Playlist for width at laptop sizes.
