# Feature gap survey — StinStudio 0.9.34 (2026-11-25)

> **Superseded by `feature-gap-survey-2026-12-04.md`** — most gaps below shipped
> between 2026-11-25 and 2026-12-04 (tempo map, time signatures, channel loops,
> clip warp, MIDI learn + global links, LV2 effects, macOS VST3, punch recording,
> PDC, plugin-instrument automation, MIDI file import/export). Read that file for
> the current list; this one is kept for method and competitor research.

What StinStudio is missing compared with the products it competes with. Written as input
for roadmap planning; every StinStudio verdict is code-sourced on main as of
2026-11-25 (`file:line`). Competitor claims come from official pages and manuals,
linked at the bottom. The priority ranking at the end is judgment, not evidence.

**Method.** Three parallel inventory passes over (1) the Rust engine and crates,
(2) the SolidJS UI and action layer, (3) the upstream issue tracker; diffed against
README/changelog claims for 0.9.34 and the current competitor feature sets
(FL Studio 2025/2026, Ableton Live 12 + announced Live 13, Nota). The running app
was not exercised; this is a code-and-docs survey.

## Status update — 2026-11-26 (what shipped since this survey)

Two of the top-priority gaps are now in PRs from this survey's slate:

- **A3 Per-channel pattern lengths → PR #291** (`feat/channel-loops`, open, awaiting
  maintainer merge). Shipped as FL 20.1 channel looping: a shared step grid with a
  per-channel loop cell, ghost steps, burn-to-steps, recording folds into the cell, and
  the MIDI export mirrors playback (`played_notes`). Survived two CodeRabbit rounds and
  miskibin's CHANGES_REQUESTED round; CI green.
- **A1 Tempo automation (the engine half) → PR #297** (`feat/tempo-map`, open, miskibin
  review addressed). A compiled tempo map (points + linear ramps, exact log/exp
  integrals), a seconds-driven transport, and every beats↔seconds conversion outside the
  audio thread (`Project::tempo_map()`) goes through it: takes, imports, in-place
  renders, comps, flatten, clip offsets (split/trim-stable source origins). Pattern mode
  plays at one constant tempo (the base BPM, as FL does). Survived two CodeRabbit rounds
  and a miskibin round.

Still open from gap A1: **time signatures**, toolbar BPM-at-playhead (the lane's head cell
shows the playhead BPM; the toolbar knob still shows the base), MIDI tempo-event import/export
and fixture rows — tracked as [issue #292](https://github.com/stinstinstin-bit/stinstudio/issues/292)
follow-ups. The **playlist tempo-lane editor is implemented** (2026-11-26, branch
`feat/tempo-lane` stacked on #297: editable strip, automation-clip idioms, live BPM-at-playhead
readout; awaiting the user's push approval), pending #297's merge.
the UI work lands before anything in the UI can create points.

Also merged upstream since the survey: audio-to-MIDI (#294), sung-note transcription
(#300), master-plugin hosting (#303), master tuned to Streaming −14 by blind listening
(#307), release 0.9.35.

**Where the glass already is.** Much of a "0.9" wishlist has shipped: takes/comping
with swipe and flatten, a slicer with onset detection and dump-to-pattern, a
note-level pitch editor with Tune-to-Reference and live correction, stem separation
(HTDemucs), chords-from-audio, sends and sidechain cables in the mixer, 22 built-in
effects with visualizers, VST3 effects and instruments with native editor windows,
automation capture with touch/latch, named markers, LUFS/true-peak analysis,
mix + stem export with dither, MIDI import/export, two sampled-instrument
libraries. The gaps below are what separates it from the FL/Live class.

---

## A. Structural gaps (the arrangement/timeline model)

| # | Gap | Today | The bar | Evidence |
|---|-----|-------|---------|----------|
| 1 | Tempo automation / tempo map — **engine half in PR #297; signatures + UI lane still open (#292)** | Was: one project-wide BPM scalar (`Project.bpm`); a `SetBpm` op existed, no bpm automation target | FL: tempo automation in the playlist. Live: global tempo track. Builds, drops, ritardandi are standard | `crates/engine/src/model.rs:40`, `crates/engine/src/ops.rs:157`, no bpm `AutoTarget` in `model.rs:941-998` |
| 2 | Time signatures | `BAR_BEATS = 4.0` hardcoded; odd-meter MIDI import only warns, export stamps 4/4 | Live 12 has signature changes; FL always has; MIDI fidelity breaks for non-4/4 | `model.rs:908`, `midi_file.rs:126`, `midi_file.rs:197` |
| 3 | Per-channel pattern lengths in the Channel Rack — **shipped: PR #291 (FL 20.1 channel looping)** | Was: one shared length per pattern | FL's step sequencer has per-channel step counts — the signature FL layering move (a 3-step shaker under a 16-step kick). StinStudio's stated identity is FL-style | `stepsOf(pattern)` used throughout `views/ChannelRack.tsx`; no per-channel length |
| 4 | Song length cap | `TOTAL_BEATS = 2048` ≈ 17 min at 120 BPM | Long-form projects hit a hard wall | `model.rs:24` |

These four are the last hard *model* gaps; the rest is breadth or polish.

## B. Hardware and MIDI

| # | Gap | Today | The bar |
|---|-----|-------|---------|
| 5 | MIDI learn, control surfaces, MIDI out, clock sync | midi-in only; no hardware knob maps to any parameter; no MIDI out, so MCU surfaces and hardware synths are impossible | FL: MIDI learn everywhere. Nota: MIDI learn + phone-as-controller. Live: MIDI-map anything |
| 6 | MIDI message coverage | Aftertouch/channel pressure, SysEx and every CC except 1/64/120/123 are dropped; hosted VST3 receives only CC1/CC64/pitch-bend; MPE nothing | Faders/knobs/aftertouch on modern controllers do nothing |

Note: a design for CC-learn already existed in past research (CC maps reusing
`AutoTarget`, FL pickup default, the param right-click menu as choke point); it was
never implemented. Highest *perceived* value gap for anyone who owns a controller.

## C. Audio-clip workflow

| # | Gap | Today | The bar |
|---|-----|-------|---------|
| 7 | Clip warp markers / elastic audio | Stretch is whole-clip ratio only | Live warp markers / FL slice-warp: an acapella from 124 BPM into a 126 track without artifacts. Ingredients exist — Signalsmith Stretch vendored (`crates/stretch/`), SuperFlux onsets in the slicer (`crates/engine/src/slices.rs`) — so this is composition, not new DSP |
| 8 | Generic envelope LFO | LFOs exist only inside specific effects/synth | FL's automation LFO tool is heavily used; Live 13 doubles down on envelope clips |

## D. Plugin hosting correctness and breadth

| # | Gap | Today | Evidence |
|---|-----|-------|----------|
| 9 | Hosted plugin-instrument parameters cannot be automated; instrument-plugin latency is not compensated | VST3 FX params are fully automatable; instrument params are documented unsupported | `docs/architecture.md:583`, `:587` |
| 10 | CLAP hosting absent; LV2 instruments refused; no macOS VST3 | VST3 FX+instruments (Win/Linux), LV2 FX (Linux) | `app/src/plugins.rs:204-205`; README "What it does not do yet" |
| 11 | Latency-affecting FX params cannot be automated; no PDC readout in the UI | Excluded from automation with an explanation; gate look-ahead + rider PDC marked "planned" in docs | `graph.rs:712-714`, `docs/gate-filter.md:18`, `docs/architecture.md:309` |

CLAP matters for a free/open DAW: many free plugins ship CLAP first now, and CLAP
events map cleanly onto the existing note-event pipeline.

## E. Quick wins (small, high daily value)

- **FLAC/OGG export** — decode-only today; export is WAV/MP3. Distributors want FLAC.
- **Browser favorites / recent samples** — none; FL has both; daily friction with a big library.
- **Project templates** — none (only the demo project).
- **RMS metering on mixer strips** — peak + decay hold only (`ui/src/views/Mixer.tsx:39-50`).
- **OS clipboard for notes/clips** — internal clipboards only.
- **Marker colors/types** — marker model is `{id, at, name}` (`ui/src/api/types.ts:522`).
- Punch-region UI: the engine has punch-in/out (`engine.rs:1221-1246`) but no UI exposes
  it. FL doesn't either — deprioritize.

## F. Probably non-goals (name them so we can consciously say no)

Session view / clip launcher (Nota has one; the README is honest about this), video
scoring, surround (stereo-only buses), a notation editor, `.flp` import, ARA. None
fit the "beat + vocal, FL-style" thesis before 1.0.

## Already in flight upstream — do not re-plan

- PR #190 Mix Assistant (masking detector + dynamic-EQ make-room)
- MERGED since the survey: #294 audio-to-MIDI, #300 sung-note transcription, #303
  master-plugin hosting, #307 master-tuning (Streaming −14 default)
- Still open upstream: #239 stem-separation quality
- UX fix PRs #263 / #265 / #283; smaller asks #230, #231, #232, #233, #246, #255, #256
- #184 community-built effects (explicitly deferred), #97 architecture debt (deep-2, deep-1)
- OURS: #291 channel loops (see A3), #297 tempo map (see A1), issue #292 tracks the
  tempo follow-ups

## Recommended slate (judgment, ranked)

1. **Tempo automation + time signatures** — **engine half shipped in PR #297** (map,
   ramps, seconds-driven transport); signatures + playlist lane + MIDI tempo events
   remain under #292.
2. **Per-channel pattern lengths** — **shipped: PR #291** (channel looping, FL 20.1
   model).
3. **MIDI learn + full CC coverage** — researched, high perceived value, stepping
   stone to MCU surfaces and later MIDI out.
4. **Clip warp markers** — composition of existing DSP; fixes the core vocal-remix
   workflow the product is built around.
5. **CLAP + LV2 instruments** — breadth per unit effort, on-brand for a free/open DAW.
6. **Plugin-instrument automation + latency compensation** — correctness debt on the
   hosted-instrument path.

Plus the quick-wins bundle (FLAC export, browser favorites, templates, RMS, OS
clipboard) as filler between the big items.

## Competitor baselines (sources)

- **FL Studio 2025** (released 2025-07-10; current line 2025.2.3; FL 2026 exists):
  dynamic mixer tracks to 500 inserts, Loop Starter, per-clip audio editing, AI tools.
  [What's new](https://www.image-line.com/fl-studio-news/fl-studio-2025-whats-new-2) ·
  [manual What's-New page](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/basics_new.htm)
- **Ableton Live 12** baseline (MIDI Transform/Generate, MPE everywhere, comping,
  Roar/Meld/Granulator III/Shifter); **Live 13 announced for early 2027** (ARA 2,
  Step Sequencer clips, Drum Synth, Capture Automation, 32-macro racks, Looplet,
  Multiband/Mid-Side racks, mixer Device Slots + Send sliders, Melodyne essential,
  tempo/time-sig export). [ableton.com/en/live](https://www.ableton.com/en/live/)
- **Nota** (nota-daw/nota, AGPL-3.0 — read as research only, never copy): ~35
  built-in instruments/effects, 200+ free plugin registry, Arrangement + Session
  grid + Modular CV view, group/return/MIDI tracks, MIDI learn, MIDI routing
  between tracks, audio-to-MIDI (melody/harmony/drums/slice), stem separation,
  version-history branching, AU on macOS, phone-as-controller.
  [README](https://github.com/nota-daw/nota) · [docs](https://nota-daw.github.io/nota-docs/)
