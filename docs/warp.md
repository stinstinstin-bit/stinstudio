# Warp

`warp` (`crates/engine/src/dsp/warp.rs`, editor `ui/src/views/fx/warp.ts`) plays the input back
through a drawn **time map** and **volume map** over a two-bar buffer, locked to the song's
bars: half-time, stutters, rolls, tape stops and starts, reverses and scratches (time); gates,
trance gates and sidechain pumps (volume). It answers the same need as Image-Line's Gross Beat
or Cableguys' TimeShaper; the design, names and visuals are our own.

## Model

`Fx.maps: { time: WarpSlot[], vol: WarpSlot[] }`, each bank up to 16 slots, a slot =
`{ name, points: AutoPoint[] }` over one bar (`t` 0..4 beats, `v` 0..1, the automation segment
shapes and tension). A new Warp holds the factory slots (`crates/engine/src/warp_factory.json`,
also `fx_catalog().warp` and the UI mock's copy, so the three never drift). `putFx` refuses a
Warp without maps, maps on another effect, more than 16 slots or 256 points, points outside
the bar or 0..1, and points out of time order.

* **Time maps.** `v` 1 = the live input; lower reads further back, `Y = (1 − v) · 8` beats.
  The read position is `now − Y`, so the slope is the speed: flat = normal, the dashed
  "safety line" (−1 beat per beat) = stopped, the grey guides (−2) = reverse at normal speed,
  steeper = faster reverse, rising = faster forward (catching up), a vertical step (two points
  at one time) = a jump. A half-sine segment from flat to slope −1 is a tape stop.
* **Volume maps.** `v` = gain. Attack / Release smooth rises and falls, Tension bends every
  curve segment further.

Segment shapes (shared with automation clips, `model::curve_at`, checked against
`tests/fixtures/curves.json`): curve, double (S), hold, stairs, and new for Warp: **pulse**
(square, 1–16 cycles from the tension), **wave** (cosine, an odd number of half cycles so it
ends on its point), **half sine** (tension −1 ease in = tape stop, +1 ease out = tape start).

## Map library

Beyond the 16 + 16 slots, a library of ready-made maps (`crates/engine/src/warp_library.json`,
catalog `warpLibrary`, also read by the UI mock) loads into any slot from its right-click menu
(*Library → category → map*; one undo step, and the editor switches to that slot). Time maps
(51): slow-down (half-time per bar / half bar / beat, quarter speed, a fifth down, sinking,
dive), stutter and repeats (beat 1 ×4, first half, beats 1 and 3, last beat, 1/8, 1/16,
triplet, end only, shrinking echo, 1/8 dub shift), rolls and build-ups (1/16, 1/32, triplet,
1/4 → 1/32), tape (stops over a bar / half / beat / eighth, start, stop-and-start, wow, wobbly
cassette), reverse (per beat / half bar / eighth, previous bar, last beat, forward–back, half
speed, 2×), scratch (baby, chirp, per beat, triplet), glitch and speed (shuffled sixteenths,
skips, catch-up ×2 / ×1.5, half-time + stutter). Volume maps (35): sidechain (1/4 hard /
classic / gentle, 1/8, 1/2, with off-beat), gates (1/4 … 1/32, triplet, dotted 3/16, half
bar), trance gates (four patterns, fading chop, 1/32 transformer), transitions (fades, swells),
mutes (last beat / eighth, on 2 and 4, first beat only, off-beats only, second half), tremolo
(1/4, 1/8, 1/16, triplet). The maps are our own, built from the musical idea (each time map is a
list of "play the source from beat s at speed k" pieces, so it never reads the future).

## Parameters

| id | | |
|---|---|---|
| `tslot`, `vslot` | slot 1–16 | the playing slots. Picked on the slot strip (a click edits and plays a slot, one undo step); over the song, automate them with hold points (slot menu → *Automate slot changes…*) |
| `trig` | Off, 1/16, 1/8, 1/4, 1/2, 1 bar | when a slot change takes effect. A change arriving within 1/32 beat after a boundary counts as on it (automation is evaluated per block) |
| `pos` | Song / Trigger | where in the map a slot plays: the song's bar phase, or from its start |
| `oneshot` | Off / On | a slot other than 1 plays one bar, then slot 1 |
| `hold` | Off / Previous bar / Next bar | loops the bar before the current one, or records the coming bar and loops it. The buffer stops writing while it loops (the bar survives); the volume map keeps playing; after a hold the buffer starts empty again |
| `tmix`, `vmix` | 0–100 % | how much of the time manipulation / of the volume map is heard; the dry path is delayed by the latency so a blend has no comb filtering (use these, not the slot's dry/wet) |
| `att`, `rel`, `tns` | 0–500 ms, 0–1000 ms, ±100 % | volume smoothing and global tension |
| `click`, `attack`, `dc` | On / On / On | de-click jumps; shorter crossfade that keeps attacks; DC blocker (5 Hz) |
| `len` | 1/4, 1/2, 1 bar, 2 bars, 4 bars | one pass of the maps. The whole map stretches: `x` and the depth (`Y = (1 − v) · 8 · Length / 1 bar`) scale together, so a map keeps the speeds it was drawn with and the editor's maths needs no Length; only the labels and the grid convert (`lib/warp.ts mapScale`). The buffer holds 16 s (32 beats at 120 bpm); deeper reads are silent. One-shot lasts one Length, measured with the Length of the moment. Hold still loops a bar |
| `keys` | Off / Switch / While held | what MIDI keys do (below) |
| `keylo` | C-1 … C7 (C2) | First key: the key of time slot 1 |

## Slots from MIDI keys

`Fx.key` names the insert whose notes count: those of the channels playing into it, from patterns
and from a keyboard alike (`Processor::note_events`, see *MIDI to effects*). As for any key it is
another insert than Warp's own. Mute it to trigger silently: a muted *insert* still triggers, a
muted *track* or channel does not. 16 keys from First key are the time slots, the next 16 the volume
slots; others do nothing. A key works at its sample, through `trig`, and restarts its slot in
Position: Trigger.

* **Switch**: a key picks the slot and it stays until another key or a change of the parameter.
  One-shot applies.
* **While held**: the slot plays while its key is down, then the parameter's slot is back. The last
  key pressed wins; letting it go returns to the one still down. A key let go before its `trig`
  boundary plays nothing. A slot parameter changed meanwhile takes effect when the keys are up.

`tslot` / `vslot` are never written by a key, so a start always begins from them (or from a key
already down, in While held). Stopping, or moving the playhead, lets go of every key. A Channel Rack
step of a sampler has no length, so nothing ends it: use Piano roll notes, or Switch. Ends that
arrive while the chain is parked or bypassed are applied late, never lost. A Contour on its Classic
Warp voice takes `c.warp.keys` / `c.warp.keylo` the same way.

## Real-time behaviour

* The phase comes from `ProcessCtx::beat` per sample, never a free-running counter. The pattern
  loop preview counts as playing. Stopped transport: the input passes through (delayed by the
  latency), nothing is recorded.
* The ring holds 12.5 s per channel (two bars down to 40 bpm), indexed by absolute sample. It
  only holds what was heard since playback started or the playhead last jumped: a map that
  reaches further back is **silent** there (the editor shades it as "not heard yet"), never
  stale audio. Validity changes fade over 1 ms.
* Hermite interpolation; the read is at least 2 samples behind the write, so the effect reports
  `LATENCY` = 2 samples for compensation.
* Click reduction: a read position more than 4 samples off its own trajectory is a jump. The
  old trajectory keeps playing and crossfades **linearly** (heads often read the same material,
  where equal power would bump by 3 dB) into the new one over 3 ms, or 0.5 ms with Attack
  protect. The speed carries over a jump (the jump is not a rate).
* Maps reach the audio thread through `Processor::swap_data` (`Cmd::FxData`): built off the
  audio thread, moved in, the old one sent back as garbage. Only changed maps are sent
  (`Core::sent_maps`); fresh processors get theirs in `build_graph`. No allocation in `process`.
* `tail_samples`: the ring length (anything in it can come back); `None` while a hold loops.

## Meters (`Processor::meters`)

`[0]` bar position 0..4 (−1 stopped), `[1]`/`[2]` playing time / volume slot, `[3]`/`[4]`
queued slot (−1 none), `[5]` time offset in beats (≤ 0), `[6]` read speed, `[7]` volume gain,
`[8]` buffered beats at 120 bpm, `[9]` hold (0 off, 1 recording, 2 looping), `[10]` buffered
seconds.

## Editor

Toolbar (`WarpToolbar.tsx`): Time / Volume, the tool (Point / Draw / Erase), Draw's shape and
the grid. Slot strip: the edited bank's 16 slots drawn as their shapes (tinted = playing,
dashed = queued, white frame = edited, a flat line = no change; time thumbnails show 0–4 beats
back), the name on hover and in the header (`*` after it = a factory slot that was changed).
Behind the map: the other bank's playing map (faint) and the input level over the map, filled in
from `inPeak` at `meters[0]` as it plays. With MIDI keys on, the header and the hover text name each slot's key. Under it, one row (no
cards): Length, Switch at, Hold and MIDI keys (then Source and First key) as dropdowns, Mix (Time and Volume mix together) and Advanced (Position, One-shot, the
separate mixes, smoothing, clean-up). **Draw** (`lib/warpDraw.ts`) stamps a shape into every
grid cell a drag covers (Time: Steps, Repeat, Reverse, Half speed; Volume: Steps, Gate, Fade in,
Fade out; Steps paints the level per cell), **Erase** sets cells back to no change; one undo
step per drag, refused (with a message) past 256 points. The map: click empty space to
add a point and drag it; drag a point (Shift = value only, Ctrl = time only, Alt = no snap; the
grid is a 1/16 note in time and in depth); drag the round handle to bend a segment;
double-click or Alt+click a point deletes it, a handle straightens it. Right-click a point:
segment shape, and for time maps a musical speed for the segment (×1, ×½, −7 st, ±1 st, stop,
reverse ×1; slope = 2^(n/12) − 1). Right-click a slot: rename (also a double-click on the name over
the map; up to 32 characters, empty = the factory name), copy, paste, clear, restore factory,
automate. Hovering a time map shows the speed there ("×0.50 · −12.0 st", "stopped",
"reverse ×1.00"). Edits are `putFx` ops (a drag is one undo step), so the CLI edits maps the same
way (`stinstudio apply` with a `putFx` carrying `maps`).

## Tests

`dsp::warp::tests`: a flat map is the input delayed by the latency; a half-time slope plays an
octave down (220 Hz from 440); a −2 slope plays the past backwards; the factory stutter repeats
beat 1; reading before the recorded past is silent; the volume map gates in time; click
reduction keeps jump steps near the signal's own (and without it they click); trigger sync
waits for the boundary; Hold loops the previous bar and never parks; stopped transport passes
through; factory slots are valid; keys switch or hold slots at their sample, through trigger sync,
and none stays down after a stop. `tests/warp_and_delay.rs`: pattern notes and a live key of the key
insert hold a slot; a map edit is heard at once on the
running audio thread; ops refuse bad maps; latency is reported. UI: `ui/src/lib/warp.test.ts`, `views/fx/warp.test.tsx`, `warpEdit.test.tsx`.

## Pump

`pump` (`crates/engine/src/dsp/pump.rs`, window `ui/src/views/fx/pump.ts` + `PumpCurves.tsx`) is
Warp's volume map behind a Kickstart-style panel. Its 16 curves are Warp map points over one
cycle (`t` 0..1), in `crates/engine/src/pump_curves.json` (read by the engine, `fx_catalog().pump`
and the UI mock) and evaluated with `WarpSlot::value_at`; the gain moves with Warp's one-pole
smoothing (1 ms). It does **not** instantiate Warp: no ring buffer, no latency.

| id | | |
|---|---|---|
| `curve` | 0–15 | the curve (button order: 8 sidechain, 2 sub bass, 2 kick trim, 2 reverse, 2 rhythm) |
| `len` | 1/8, 1/4, 1/2, 1/1 | one cycle (Sync: `beat mod len`) or one one-shot (Audio, MIDI) |
| `mix` | 0–100 % | depth: `g = 1 + (curve − 1) · mix` |
| `slope` | ±100 % | moves the curve's `knee` to `knee · 2^(slope · 1.5)` (0.02..0.95) with a piecewise-linear phase remap; dragged in the display |
| `trig` | Sync / Audio / MIDI | Sync: the song's beat (passes through while stopped). Audio: a peak follower (10 ms release) on the sidechain (`Fx.key`, or the own input without one); a crossing of `thr` while armed disarms it and fires only if `hold` has passed since the last trigger (a crossing inside the hold-off is spent, never fired late); it re-arms 6 dB under `thr`. Following a kick, `tail_samples` is `None`: the chain never parks on its own silence. MIDI: the note-ons of the channels routed to the key insert, at their frames. A trigger restarts a one-shot of one Length; after it the gain returns to 1. Audio and MIDI run with the transport stopped |
| `thr`, `hold` | −60–0 dB, 10–500 ms | the Audio detector |
| `split` | Full / Split | Split: an LR4 at `xover`, the low band ducked by `lo`, the high band by `hi` (both times Mix); the bands sum to an all-pass. Off, the crossover rests at 5 Hz, where the band path is the input to a few degrees: switching crossfades between the two paths there (10 ms, no notch) and glides the crossover to its frequency over up to 50 ms (and back before fading out); Full and settled is the plain input |
| `xover`, `lo`, `hi` | 40–1000 Hz, 0–100 %, 0–100 % | |

**Window.** One bar: the curves, Length, Mix, then **Follow** (Tempo, or a kick insert: it sets
`key` and picks MIDI when notes reach that insert — a channel routed there or a pattern clip on a
track that plays into it, `lib/pump.ts notesReach` — Audio otherwise; *Its own hits* = Audio
without a key) and **Lows only** (`split`) with its Crossover. Trigger by hand, Threshold,
Hold-off and the band amounts are under Advanced. The display draws the input (grey), the output
(orange) and the source (`meters[3]`, yellow) over the cycle.

**MIDI to effects.** `rt::play` and the live-note paths (`Cmd::MidiNote`, `chanfunc::key_on`) push
each note-on with its destination and frame into `VoicePool::taps` (`synth::NoteTaps`, 256 per
block, fixed). Before the insert chains run, `Rt::block` sorts them per insert (a track
destination through its insert) into `Graph::note_ons` (preallocated for sidechain sources) and
hands every keyed effect its key insert's list through `Processor::note_ons` (every block, empty
included, so an effect that did not run never fires a stale note); a note scheduled past the block
waits for its own. A muted track's notes count for nothing; equal offsets are one onset; stopping
or silencing clears the pending ones (`VoicePool::clear`), and ends the notes already reported.
`Processor::note_events` hands over the same notes with key, velocity and end. Pump uses the
onsets; Warp, Forge, Contour, Gyre and Lyric the events.

Meters: `[0]` phase in the cycle or one-shot (−1 stopped or idle), `[1]` the gain (the low band's
with Split), `[2]` the high band's, `[3]` the source's peak dBFS this block (the key; without one, Audio's own-input detector), `[4]` triggers so far,
`[5]` 1 while keyed. Listening demo: `cargo run -p wave-engine --release --example pump_demo -- out.wav [curve] [mix]`.
