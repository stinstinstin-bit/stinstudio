# Racks and macros

Status: design spec, M0 lane C. **Verified** = read in the code (`file:line`); **Proposed** =
this spec's design.

## Goal

Ableton-style racks for house production: an **Instrument Rack** (layered instruments with
key/velocity zones), an **Effect Rack** (parallel effect chains inside one mixer insert, e.g.
dry + OTT + reverb send-style blends), a **Drum Rack** (a kit you play from pads and control
as one unit), and **8 macro knobs** per rack, each mapped to several parameters with a range.
Delay compensation must hold through every chain.

## Verified: what exists

- Channels are global Channel Rack rows with one instrument each:
  `ChannelSrc` = Sample, Synth, Keys, MusicBox, Resonator, Hybrid, Plugin
  (`crates/engine/src/model.rs:748-790`). Each has `vol`, `pan`, `mute`, `solo`, an optional
  own `insert` (`model.rs:1558-1571`) and a filter `group` (`model.rs:1576-1578`).
- Effects live only on mixer inserts, as a serial `Insert::fx: Vec<Fx>` (`model.rs:251`);
  parallel processing exists only through insert-to-insert sends (`Insert::sends`,
  `Insert::master`, `model.rs:252-258`) and is delay-compensated per path
  (`crates/engine/src/routing.rs:253-269`, `docs/architecture.md:340-347`).
- An effect's latency: `catalog::latency` for built-ins (`crates/engine/src/catalog.rs:2227`),
  the reported value for hosted plugins (`crates/engine/src/engine/graph.rs:613-619`); a
  plugin latency change rebuilds the graph (`docs/architecture.md:606-612`). An effect's
  dry/wet delays its dry path by its latency (`FxSlot::delay_dry`,
  `crates/engine/src/rt.rs:378-388`). Parameters that change latency cannot be automated
  (`catalog::sets_latency`, `catalog.rs:2216`; `docs/architecture.md:429-432`).
- Plugin *instrument* latency was reported but not compensated when this was written; it is now
  (`docs/architecture.md:848-849`).
- Effect parameters reach the audio thread as a fixed-size `ParamBlock`
  (`crates/engine/src/processor.rs:275-280`, `MAX_PARAMS = 48` at `processor.rs:270`) in
  `Cmd::Params` (`rt.rs:1651-1656`); effects are `Processor` trait objects prepared off the
  audio thread (`processor.rs:118-125`). At most 128 inserts (`rt.rs:19`).
- Automation targets: `AutoTarget` (`model.rs:2206-2300`), resolved to `TargetRt` off-thread
  (`graph.rs:1336`) and written per block by `write_target` (`rt.rs:4869`) from
  `apply_automation` (`rt.rs:4859`). MIDI learn maps a CC to one target with `min`/`max`/
  `curve` (`MidiMap`, `model.rs:2404-2422`; `CcCurve`, `model.rs:2352`); a landed CC value is
  written into the project through `set_project_value(p, target, v)`
  (`crates/engine/src/engine/midi_cc.rs:370`).
- "Macro" already names internal knobs: Hybrid's 4 named synth macros
  (`HybridState::macros`, `model.rs:1521-1523`) and Bloom's four macros (`model.rs:469-470`).
- FL-style kit features already exist on samplers: cut groups (`cut` 1..8,
  `docs/architecture.md:189-191`), slice mode (`model.rs:755-760`).
- FX chain presets save an insert's `Vec<Fx>` as `.wavechain` with its own `VERSION = 1`
  (`app/src/fx_chains.rs:21-37`) and refuse newer files (`fx_chains.rs:84`).
- `vet_project` collects plugins from insert effects and plugin channels only
  (`crates/engine/src/engine.rs:1235-1238`).

## Proposed: rules (one obvious way)

1. **Instrument Rack = a channel of kind `rack`** whose chains are other channels. Notes are
   written on the rack channel; its chains are not sequenced directly (their Piano roll
   opens the rack's). A chain's effects are its own mixer insert, edited with the existing
   effect UI; the rack window shows them in place.
2. **Effect Rack = an effect of type `rack`** in an insert chain, holding parallel chains of
   effects. Effects after it in the insert run on its summed output.
3. **Drum Rack = a rack channel in `drums` mode**: a kit of existing Channel Rack rows.
   Rows stay the way to program drums (FL workflow); the rack adds pad mapping for live MIDI,
   kit-wide macros, a kit bus, and kit save/load.
4. **Macros**: every rack has exactly 8; a macro maps to ≤ 16 parameters, each with
   `min`/`max`/`curve`. A parameter mapped to a macro is driven by it: its own knob is
   disabled with "Controlled by Macro 3" and it cannot have its own automation or CC map.
   Automate or MIDI-learn the macro instead.
5. No nested racks in v1 (a rack chain cannot contain a rack).

## Proposed: data model

```rust
// model.rs — ChannelSrc gains one variant (no new Channel field: 16 full literals untouched)
/// A rack: chains of other channels played as one instrument or kit.
Rack { rack: RackState },

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RackState {
    pub mode: RackMode,
    /// ≤ 16 chains; each `chan` is a channel of the project that no other rack holds.
    pub chains: Vec<RackChain>,
    /// Exactly 8 on the wire after `migrate`; defaults are skipped when serializing.
    #[serde(default, skip_serializing_if = "Macros::is_default")]
    pub macros: Macros,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RackMode { Layers, Drums }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RackChain {
    pub chan: Id,
    /// Layers: the zone the chain answers (inclusive) and its transposition.
    #[serde(default)] pub key_lo: u8,
    #[serde(default = "key_hi")] pub key_hi: u8,
    #[serde(default)] pub vel_lo: f32,
    #[serde(default = "one")] pub vel_hi: f32,
    #[serde(default, skip_serializing_if = "is_zero_i8")] pub transpose: i8,
    /// Drums: the key (pad) that plays this chain, at the chain channel's `root`.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pad: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Macros(pub [Macro; 8]);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Macro {
    /// ≤ 24 chars; empty = "Macro n".
    #[serde(default, skip_serializing_if = "String::is_empty")] pub name: String,
    /// 0..1, the knob.
    #[serde(default)] pub value: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub maps: Vec<MacroMap>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroMap {
    pub target: AutoTarget,
    /// The target's normalized value at macro 0 and at macro 1 (min > max inverts).
    pub min: f32,
    pub max: f32,
    #[serde(default)] pub curve: CcCurve,
}

// Fx gains one optional field (5 full `Fx {…}` literals) — the Effect Rack:
/// Rack only: its parallel chains and macros.
#[serde(default, skip_serializing_if = "Option::is_none")]
pub rack: Option<FxRack>,

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxRack {
    /// ≤ 8 chains.
    pub chains: Vec<FxChain>,
    #[serde(default, skip_serializing_if = "Macros::is_default")]
    pub macros: Macros,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxChain {
    pub id: Id,
    pub name: String,
    /// Fader position (unity 0.7937, like `Insert::vol`), pan −1..1.
    pub vol: f32,
    #[serde(default)] pub pan: f32,
    #[serde(default)] pub muted: bool,
    /// Effects, ids unique in the project; no `rack` inside, no sidechain `key` (v1).
    pub fx: Vec<Fx>,
}
// FxKind gains `Rack`.

// AutoTarget gains (also valid as a CC map target):
/// A rack's macro knob: the owner is a rack channel or a rack effect.
Macro { owner: Id, index: u8 },
```

## Proposed: ops

No new op kinds for content: racks travel in `putChannel` / `putFx` (their payloads grow).
Validation in `ops::apply`:
- rack channel: chains name existing non-rack channels, each in at most one rack; zones
  valid; in `drums` mode pads unique; ≤ 16 chains.
- `FxRack`: ≤ 8 chains, no nested `Rack`, no `key` on chain effects, effect ids unique
  project-wide (`find_fx` must find them: extend `Project::find_fx`, `model.rs:3370`, to
  recurse), each chain effect passes `validate_fx` (`ops.rs:1655`).
- macro maps: target resolves, is not latency-setting (`catalog::sets_latency`), is not
  already mapped by another macro, has no automation or CC map of its own; ≤ 16 maps.
- `removeChannel` of a chain channel removes the chain; `removeChannel` of a rack channel
  offers (UI) to keep or delete its chain channels — engine keeps them (safe default).
- New helper ops for the one-step UI actions: `makeRack {channels, mode}` (wraps selected
  channels: creates the rack channel and its bus insert, routes chain channels to it; one undo
  step) and `explodeRack {id}` (inverse). Both are compositions the UI could send as puts;
  they exist so the CLI and UI share one implementation in `app/src/actions.rs`.

### Macro write-through (single source of truth)
`ops::apply` for a `putChannel`/`putFx` that changes a macro `value` writes every mapped
target through `set_project_value(p, target, lerp(min, max, curve(value)))`
(`midi_cc.rs:370`), in the same batch and undo step — so the stored parameter always equals
its macro's mapping and a save holds what plays. A macro move during a gesture is
`transient` like any knob drag.

## Proposed: real-time design

### Instrument / Drum Rack: notes fan out off-thread
- **Pattern notes**: `build_patterns` (`graph.rs:664`) turns a rack channel's notes into
  `NoteRt`s of its chain channels after the rack channel's own MIDI effects (`chanfunc::apply`,
  `graph.rs:845`): Layers → every chain whose zone contains the key/velocity, key +
  transpose; Drums → no pattern notes (rule 3). Prebuilt, so the audio thread plays ordinary
  notes.
- **Live notes** (`Cmd::MidiNote`, `rt.rs:1731`): `ChanRt` gains a fixed
  `rack: [RackChainRt; 16]` + count, built off-thread; the audio thread loops it to start one
  voice per matching chain (Drums: the chain whose `pad` equals the key, played at its
  `root`). No allocation; note-offs follow the same table.
- **Chain effects and PDC**: a chain channel with effects plays into its own insert, which
  sends to the rack's bus insert (`master: false`); without effects it plays into the bus.
  Path delay compensation is the existing per-send logic (`routing.rs:253-269`), so chains
  with different effect latencies stay aligned. Known gap: plugin *instrument* latency is
  not compensated today (`docs/architecture.md:848-849`); a rack of plugin instruments with
  different latencies inherits it. Fixing it means adding the instrument's reported latency
  to `lat[k]` of the insert it plays into — tracked as its own item (see Open questions).

### Effect Rack: one `Processor` with padded chains
- `RackProc: Processor` owns `chains: Vec<ChainRt { slots: Vec<FxSlot>, pad: DelayLine,
  gain_l, gain_r, muted }>` and scratch buffers, all allocated in `prepare`
  (`processor.rs:121-122`).
- Latency: `L = max_i Σ latency(chain_i)`; chain `i` gets a pad delay of `L − L_i`.
  `catalog::latency` and `fx_latency` (`graph.rs:613`) recurse into `rack` so the insert's
  latency — and so every path's compensation and the rack's own dry/wet delay
  (`rt.rs:378`) — include `L`. A hosted plugin latency change inside a chain already
  triggers a graph rebuild, which recomputes the pads.
- Per block: copy input to each chain's scratch, run its slots in order (the same
  `run_chain` as inserts), pad, apply chain gain/pan, sum. Chain vol/pan/mute travel in the
  rack's `ParamBlock` (3 values × 8 chains = 24 ≤ `MAX_PARAMS` 48), so moving them is a
  fixed-size `Cmd::Params`, no rebuild.
- Parameter messages for chain effects (`Cmd::Params { fx }`) and watched-effect meters
  look effects up by id: the lookup recurses into racks.
- Graph rebuild keeps running processors by id (`Cmd::Graph`, `rt.rs:2336-2431`); `RackProc` hands its
  children over by id the same way (pointer moves on the audio thread, no allocation).
- `vet_project` (`engine.rs:1236`) and plugin snapshot/restore must walk nested effects, else
  hosted plugins inside a rack are never vetted or saved.

### Macros on the audio thread
Macro automation and macro CC maps resolve to `TargetRt::Macro(k)`; the timeline holds
`MacroRt { maps: [(TargetRt, min, max, CcCurve); 16], n }` built off-thread. `write_target`
for a macro evaluates each map and calls `write_target` for its target (one level, no
recursion). Cost: ≤ 16 writes per automated macro per block.

## Proposed: UI (summary)

- Channel Rack: a rack row with a disclosure arrow; chain rows indented under it, their
  step grid hidden in Layers mode (notes belong to the rack), shown in Drums mode.
- Rack window (the shared effect-window frame): 8 macro knobs on top, chains below, each
  chain with zone/pad, vol/pan/mute and its effect list (same component as the mixer chain).
- Map mode: "Map to Macro n" in every automatable control's right-click menu (where
  "Automate" and "Link to controller" live today), with min/max set by dragging the two
  range handles on the macro.
- Kit/rack presets save a rack channel with its chain channels, their inserts and effects;
  effect rack presets ride `.wavechain` (bump its `VERSION` to 2 only when a rack is inside,
  so older builds refuse such a file through `fx_chains.rs:84` instead of mis-loading it).

## Acceptance tests

1. **PDC through an effect rack**: chain A = Saturator HQ (latency > 0), chain B = empty;
   an impulse through the rack sums to a single impulse at `L` (no comb), and the insert's
   reported latency equals `L` plus the rest of its chain; mixer path latency equal to a
   plain insert with the same total latency.
2. **PDC through an instrument rack**: two chain channels, one insert with a 10 ms
   look-ahead Gate, one without: a note renders aligned within 1 sample on the bus.
3. **Macro write-through**: a macro mapped to 3 targets (EQ band gain, synth cutoff, insert
   width) with inverted and curved ranges: `putChannel` with value 0.25 stores the expected
   values; undo restores all four values in one step; save/open round trip equal.
4. **Macro automation RT**: automate a macro mapped to 16 targets; counting-allocator test
   (pattern of `crates/engine/tests/rt_workers.rs:13-58`): zero allocations; rendered
   target values equal the model-side mapping at block starts.
5. **Validation**: refused — nested rack, a channel in two racks, mapping a latency-setting
   parameter, a macro target that also has automation.
6. **Drum rack pads**: live MIDI notes 36..43 on a Drums rack trigger the 8 member channels
   at their roots; cut groups still apply.
7. **Mock parity** for `makeRack`/`explodeRack` and grown `putChannel`/`putFx` payloads.

## Open questions

1. **USER DECISION** — Instrument-rack chains with effects become visible mixer inserts
   (grouped under the rack's bus insert, foldable like track groups) rather than effects
   hidden inside the channel. Default: visible inserts, because it reuses tested PDC,
   metering and the mixer's FX UI, at the cost of mixer strips (cap 128 inserts, `rt.rs:19`).
2. **USER DECISION** — Drum Rack: rows remain the only way to program drums (pads are for
   live playing and macros), instead of Ableton's "notes on the rack, one key per pad".
   Default: rows, to keep FL's Channel Rack workflow as the one way.
3. Chain solo: project-wide channel solo or rack-local? **Default: project-wide** (one solo
   concept; Ableton's rack-local solo deferred).
4. Effect rack chains with sidechain keys: **Default: refused in v1** (keys are insert-level
   dependency edges in `routing::order`, `docs/architecture.md:353-363`).
5. Plugin instrument latency compensation (pre-existing gap): **Default: separate item
   before racks ship**, since layered plugin instruments make it audible.
6. Macro count: exactly 8, no "add macro" (Ableton 11+ has up to 16). **Default: 8.**
7. Macro value range display: normalized percent only. **Default: yes**; per-macro units
   deferred.
8. Naming: "Macro" clashes with Hybrid/Bloom internal macros. **Default: keep "Macro"
   (Ableton term); Hybrid/Bloom knobs keep their names in their own panels.**
