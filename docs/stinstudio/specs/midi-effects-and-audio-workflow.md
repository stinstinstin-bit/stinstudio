# MIDI effects and audio workflow

Status: design spec, M0 lane C. **Verified** = read in the code (`file:line`); **Proposed** =
this spec's design. Covers live MIDI effects (scale, chord, arpeggiator), freeze, bounce in
place, resample and non-destructive quantize — building on what StinStudio already has.

## Verified: what StinStudio already has (build on it, do not duplicate)

| feature | where | notes |
| --- | --- | --- |
| Per-channel note functions: key range, mono/glide, **arpeggiator**, note echo, channel swing | `ChanFunc` (`crates/engine/src/model.rs:959-984`), `Arp` (`model.rs:1008-1024`) | every channel kind, plugins too |
| Their processing, pattern notes | `chanfunc::apply` at timeline build (`crates/engine/src/chanfunc.rs:51-57`, called at `crates/engine/src/engine/graph.rs:845`) | fixed order key range → arp → echo → mono (`chanfunc.rs:9-26`) |
| Their processing, live notes | `chanfunc::Live`, fixed slots, no allocation (`chanfunc.rs:1-7`, `LIVE_SLOTS = 16`, `HELD = 16` at `chanfunc.rs:247-250`); used only when a function is on (`follows`, `chanfunc.rs:350-352`) | tests: `crates/engine/tests/chan_functions.rs` |
| Project key and scale | `Project::key`, `Project::scale` (`model.rs:117-125`); snapping helper `snap_midi` (`crates/engine/src/transform.rs:531`) | used by scale-aware quantize and the Piano roll's scale guides |
| Chords | destructive chord stamps and progression generators (`docs/architecture.md:267-277`); `Channel::harmony_of` harmonizer (`model.rs:1593-1598`); `FxKind::Chords` only *displays* chords (`model.rs:475-477`) | no live chord MIDI effect |
| **Freeze** | *Consolidate track*: renders a track's clips through their inserts (not the master's) to a new track, mutes them, freezes the channels (`Channel::frozen`, `model.rs:1587-1592`; plugin instruments unloaded), records what it replaced (`Track::consolidated`, `model.rs:194-210`); *Unfreeze* restores (`crates/engine/src/engine/render.rs:682-719`; `docs/architecture.md:967`) | `thaw_played` unfreezes a channel an unmuted pattern clip plays again (`crates/engine/src/ops.rs:1762-1783`) |
| **Bounce in place** | *Export in place*: selected clips or a time selection rendered through their inserts, tails kept (≤ 30 s), new track below, originals muted, one undo step (`render.rs:658-680`, shared `bounce_in_place` at `render.rs:724`; `docs/architecture.md:966`) | |
| Offline exports | song / loop / pattern / stems (`render.rs:39-260`) | |
| Recording | captures the audio **input** only (`Rt::capture_input`, `crates/engine/src/rt.rs:3193`); destination rules in `docs/architecture.md:1147-1186` | no "record the output" (resample) source found: no input-source selector in `crates/` or `app/src` |
| Quantize | **destructive**: `TransformVerb::Quantize` rewrites note starts (`transform.rs:105-114`, `transform.rs:335-351`) via `transformNotes`; recording input quantize moves recorded starts (`crates/engine/src/midi.rs:250-261`, `TransportDto::rec_quantize`, `crates/engine/src/engine.rs:146-148`) | |
| Swing | non-destructive, at timeline build (`graph.rs:836-843`) | the model for non-destructive quantize |
| Delay compensation | per insert and per routing path (`crates/engine/src/routing.rs:253-269`); exports render through the same graph | plugin *instrument* latency not compensated (`docs/architecture.md:848-849`) |

## Proposed: rules (one obvious way)

1. MIDI effects are **channel functions**, extended — not a second effect system. The
   channel's Functions panel gains **Scale** and **Chord** above the existing Arpeggiator and
   Echo. One fixed order: **Scale → Chord → key range → Arp → Echo → Mono**.
2. MIDI effects are latency-free (note domain, before the instrument), so delay compensation
   is untouched.
3. **Freeze = Consolidate track** (existing; the menu reads "Freeze / consolidate track").
   **Bounce in place = Export in place** (existing). **Resample = record from the output**
   (new). No other render-to-audio commands.
4. **Quantize is never destructive.** It is a per-channel setting of a pattern's Feel (see
   `groove.md`), applied at timeline build; notes keep their written positions.
5. The Piano roll's editing and drawing do not change.

## Scale and Chord MIDI effects (built)

As designed below, in `chanfunc.rs` (`voice`, `resolved`), with these additions: a drum rack, Pulse
and a sliced sample skip both, since their keys pick sounds; a rack's own Scale and Chord also
apply to live keys, and a chain channel's own to the notes its rack gives it; a slide note moves
into the scale but brings no chord.

```rust
// ChanFunc gains two fields (ChanFunc has #[serde(default)] and only `..` literals:
// 0 full literals, 23 spread — no churn). Wire names "stinScale"/"stinChord" (project-migration.md).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScaleFx {
    pub on: bool,
    /// Follow the project's key and scale (`Project::key`/`scale`); off: `key`/`scale` below.
    pub follow: bool,
    pub key: u8,          // 0..11
    pub scale: u32,       // pitch::scale_mask id, as Project::scale
    pub mode: SnapMode,   // Nearest (ties down), Up, Down
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChordFx {
    pub on: bool,
    /// Up to 6 added notes: semitones from the played key (−36..=36, ≠ 0) and velocity
    /// scale 0..1; `n` used. Fixed-size so live processing needs no allocation.
    pub notes: [ChordNote; 6],
    pub n: u8,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChordNote { pub semi: i8, pub vel: f32 }
```

- **Pattern notes**: `chanfunc::apply` runs Scale (snap each key with `snap_midi`'s rule,
  project key read at timeline build) then Chord (each note → itself + `n` notes, same start,
  length, pan and fine; velocity × `vel`; duplicates of one key at one start dropped), then
  the existing stages. With follow on and no project key, Scale passes notes through.
- **Live notes**: `Live` (`chanfunc.rs:337`) maps each held source key to its produced keys
  in a fixed `[u8; 7]` per held slot, so a note-off releases exactly what its note-on
  started, even if the key or scale changed meanwhile. `follows()` also returns true when
  Scale or Chord is on. Chord + Arp arpeggiates the chord (Ableton's classic).
- Validation (`ChanFunc::check`, `model.rs:986`): ranges above; chord notes unique.
- Presets: a short factory list for Chord (min7, maj7, min9, sus4, "house stab" = min7 + 9th,
  octave) shown in the panel; stored by value, not by reference.

## Proposed: non-destructive quantize

```rust
// Feel::quantize (groove.md) — per channel of the pattern
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quantize {
    /// Grid in 16th steps: 0.25 (1/64) ..= 16 (1 bar of 4/4), incl. triplets 2/3, 4/3, 8/3.
    pub grid: f32,
    /// 0..1: how far starts move toward the grid (Ableton's/FL's strength).
    pub amount: f32,
    /// Also move note ends (keeps lengths when false).
    #[serde(default)] pub ends: bool,
}
```

- Applied in `build_patterns` right after the channel-loop expansion and **before** swing or
  groove (`graph.rs:836`), with `transform::quantize`'s arithmetic (`transform.rs:338-351`)
  on `NoteRt` copies — the stored `Note`s are never touched. Quantize-then-swing equals FL's
  "quantize, then swing" feel; with a groove, quantize is Ableton's groove Quantize.
- Triggers and slides are quantized like other notes; muted notes are irrelevant (not
  played).
- **Piano roll**: the existing Quantize command (same place, same shortcut) now sets
  `feel.quantize[channel]` for the edited channel in the current pattern (grid = the snap,
  amount from its dialog) instead of rewriting notes. Notes are still drawn where written.
  It applies to the whole channel in the pattern — see USER DECISION 2.
- **Recording**: with input quantize on, a take lands as played and, when the channel has no
  quantize in that pattern yet, `feel.quantize[channel] = {grid: rec_quantize·4, amount: 1}`
  is set in the same undo step.
- **CLI/agents**: `transformNotes` with `verb.kind = "quantize"` is kept for old scripts but
  maps to setting the feel (documented); the destructive arithmetic remains only as the
  helper used at timeline build.
- No "commit quantize" in v1 (rule 4).

## Proposed: freeze, bounce in place (extend, do not duplicate)

- **Session slots**: `consolidate_track`'s channel freezing (`freezable_channels`,
  `render.rs:961-977`) and `thaw_played` must count unmuted session pattern slots as
  players, or a freeze silences a channel a Session clip still plays. The consolidated audio
  covers the arrangement only.
- **Bounce slot to audio** (Session): renders a pattern slot's loop region once through the
  track's inserts, without the master, with the same engine path as export in place, into the
  first empty slot below in the same column; the original slot stays. This is Export in
  place for a slot, not a new mechanism: `bounce_in_place` gains a "slot" source variant.
- **Delay compensation**: both renders go through the mixer graph; acceptance test 4 pins
  sample alignment through latent effects.

## Proposed: resample (record the output)

- Record filter (right-click on Record, `docs/architecture.md:1160-1166`) gains a source:
  **Input** (today) or **Resample**: the master's post-fader output, or with a mixer insert
  selected, that insert's post-fader output.
- Audio thread: instead of `capture_input`, copy the chosen insert's post-fader block (the
  same buffer the mix assistant taps per insert, `docs/architecture.md:371-374`) into the
  existing record ring (`engine.rs:941`, 20 s stereo). No allocation; a full ring drops
  frames and reports it, as input recording does.
- Alignment: the block rendered at song beat `b` is heard at `b − playback_latency`
  (`graph.rs:600-610`, `Shared::heard_beat`, `rt.rs:195`); a resample take is placed with
  that offset and **without** the measured input latency (`rt.rs:271-288`), which only
  applies to the input.
- Destination: the usual rules (`docs/architecture.md:1149-1158`). The destination track's
  takes do not play while the same recording runs (no feedback into what is recorded).
- With the Session view, resample is how a jam (launches, live tweaks) becomes audio.

## Acceptance tests

1. **Scale/Chord golden** (extend `crates/engine/tests/chan_functions.rs`): C minor, played
   C D E F# → C D D# F (Nearest, ties down); Chord min7 on C3 → C3 D#3 G3 A#3 with velocity
   scales; Scale → Chord order holds; defaults change nothing (`defaults_change_nothing`,
   `chan_functions.rs:41-47`).
2. **Live = pattern**: the same notes played live (Cmd::MidiNote) and from a pattern render
   identical note-ons (keys, velocities, frames) with Scale + Chord + Arp on; key/scale
   changed while a chord is held releases the originally produced keys (no stuck notes).
3. **Zero allocation**: counting-allocator test (`crates/engine/tests/rt_workers.rs:13-58`)
   with 16 channels running Scale + Chord + Arp on live input.
4. **PDC through bounce/freeze**: track with Saturator HQ and a 10 ms look-ahead Gate; the
   consolidated clip played against the original (polarity inverted) nulls below −90 dBFS
   over the clip; same for export in place and bounce slot to audio.
5. **Resample alignment**: a click track resampled from the master lands with its clicks at
   the same song beats within 1 sample, with a latent effect on the master; and with input
   latency compensation set to 30 ms (must not apply).
6. **Quantize non-destructive**: setting, changing, removing `feel.quantize` leaves
   `pattern.notes` bit-identical; render equals the old destructive quantize's render for
   amount 1; undo/save/open round trips; a recorded take with input quantize lands as played
   with the feel set (one undo step).
7. **Mock parity** for `putChannel` with the new functions and `putPattern` with
   `feel.quantize`.

## Open questions

1. **USER DECISION** — MIDI effect order is fixed (Scale → Chord → key range → Arp → Echo →
   Mono) instead of a reorderable chain. Default: fixed. It gives parallel house stabs (root
   snapped to the key, chord shape kept); diatonic chords (Chord → Scale) would need the
   reorderable chain.
2. **USER DECISION** — Quantize applies per channel per pattern, so the Piano roll can no
   longer quantize only *selected* notes. Default: per channel (one setting you can see and
   change later); selection-only quantize would need a per-note flag (`Note` has many
   literals and the Piano roll would have to show which notes are quantized).
3. Show played positions in the Piano roll when quantize/groove is on? **Default: no** in
   v1 (rule 5); revisit with a faint tick at the played start.
4. Resample source granularity: master or one insert. **Default: both** (insert = the
   selected mixer strip), no multi-insert capture in v1.
5. Freeze of Session slots (render each slot to audio). **Default: deferred**; freeze covers
   the arrangement, and slots keep playing their live instruments.
6. Rename "Consolidate track" to "Freeze track". **Default: show both words** ("Freeze /
   consolidate track") so FL and Ableton users each find it.
7. Chord velocity: per-note scale only. **Default: yes**; Ableton's per-note random/strum is
   covered by the existing destructive strum tool and deferred as a live effect.
