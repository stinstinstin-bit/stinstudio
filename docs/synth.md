# Built-in synth

Channel Rack channels of kind `synth` play the engine's own polyphonic synth
(`crates/engine/src/poly`). Project format: `{"kind": "synth", "synth": {"preset": "808 Deep" | null,
"params": {"flt_cutoff": 900, ...}}}`; a missing id plays its default, unknown ids are rejected
by `putChannel`. Projects without synth channels load unchanged (serde defaults).

## UI contract (`ui/src/api`, `ui/src/lib/synth.ts`)

- `Catalog.synth: SynthCatalog = { sections, categories, presets }`. Sections in panel order:
  `osc1, osc2, subnoise, unison, analog, filter, ampenv, modenv, lfo1, lfo2, matrix, voice, fx, macros`,
  each `{ id, name, params: ParamDef[] }` (choices carry `options`). Presets carry the complete
  parameter set. `waves[wave][frame][point]` is one cycle (96 points, peak 1) of every frame of
  every oscillator wave, read from the engine's own tables: the panel draws them, with the warp
  applied, instead of an approximation. The browser mock serves the generated copy `ui/src/api/synthCatalog.ts`
  (regenerate: `WAVE_UPDATE_UI=1 cargo test -p wave-engine --test synth`; a test fails when stale).
- New channel: `newSynthChannel(catalog.synth, id, presetName | null)` then the `putChannel` op.
  Knob edit: `withSynthParam(...)` + `putChannel` (fast path, no timeline rebuild, held notes
  follow). Preset: `withSynthPreset(...)` + `putChannel`.
- CLI: `stinstudio channels --synth "808 Deep"`, `--ch ID --preset NAME`, `--ch ID --param ID --value V`.

A `hybrid` channel runs the same engine with one more source in the voice, the recordings of a
StinStudio Instruments instrument, and five parameters of its own (`smp_*`, which a synth channel
does not have): see [hybrid.md](hybrid.md).

## Signal flow

Per voice: 2 wavetable oscillators. Eight classic waves have 2 frames (Shape morphs; Square Shape
= PWM, built as the difference of two phase-offset band-limited saws, so PWM is as alias-free as
the tables — no PolyBLEP needed). Six wavetables have 8 frames and Shape is the position, scanned
with neighbouring frames crossfaded: **Basic** (sine → triangle → saw → square → narrow pulse),
**Formant** (vowels A E I O U), **Harmonics** (a sine gaining harmonics up to a saw), **Sync** (a
hard-synced saw, ratio 1 → 8), **Growl** (phase modulation, index rising) and **Comb** (a saw
under a moving comb). They are defined by their spectra, so sync and PM sweeps played from them
are alias-free. Each oscillator has a **warp** (a phase warp before the table read, amount
modulatable): **Sync** (ratio 1–8 to its own cycle; the reset is softened by a raised-cosine dip at
least eight samples wide), **Bend** (cubic, content pushed to the cycle's ends), **Asym** (two
smooth sine phase-distortion stages; a kinked two-segment PD aliased at 25 dB) and **FM** (linear
phase modulation by the other oscillator's unison copy, ±1 cycle at 100 %; osc 2 runs as the
modulator even at level 0). The mip level is chosen for the warp's fastest read rate, so the
table itself never plays above Nyquist.
unison 1/3/5/7 per oscillator with symmetric detune and stereo width, sub (−1/−2 oct), noise
(colour tilt) → per-voice drive (rational tanh, 2× oversampled) → filter (LP12, LP24, BP, HP,
notch; key tracking, env and LFO amounts in octaves) in one of four models → amp ADSR × velocity
→ pan. **Clean** is the Simper/Cytomic TPT SVF (LP24 = two cascaded). **Ladder**, **Cascade** and
**Bite** (`poly/analog.rs`) are zero-delay-feedback filters with their saturation inside the loop,
run with the drive inside the same 2× oversampler, cutoff up to 0.9·fs. Each tanh is linearised
around the previous sub-sample (tanh(x) ≈ x·T(x̂), T = tanh(x)/x from a [5/4] Padé, 0.1 %), which
leaves one linear equation per sample, solved exactly: fixed cost, no iteration, tuned resonance
at any cutoff. **Ladder**: four transistor-ladder stages (tanh per node), loop gain 4.8·res, bass
lost as resonance rises (DC 1/(1+k)); each stage's rate is scaled by 1/T(y), so saturation shapes
the stages' gain but never their corner and a driven self-oscillation stays in tune. **Cascade**:
four clean stages (an OTA's own saturation only slows a stage, i.e. detunes the whistle), the
feedback through a soft limiter, loop gain 4.6·res and 0.7·k bass make-up in the low-pass modes.
**Bite**: two one-pole stages with positive feedback of their band (y1 − y2) through an asymmetric
diode-like clipper (MS-20 style): the clipped feedback screams, and the band has no DC so the low
end passes at full level; loop gain 2.6·res, the clipper linearised twice per sub-sample, and the
corner raised 2.5 % past the threshold to cancel the clipped oscillation's flatness. The modes are
tap mixes of the stages (Oberheim Xpander style: BP = 4(y2 − 2y3 + y4), HP = u − 2y1 + y2, notch
= u − 2y1 + 2y2; Bite: 2·band, the same HP/notch taps). Self-oscillation at full resonance,
110 Hz–7 kHz at 96 kHz: Ladder −40 to +33 cents, Cascade 0 to +19, Bite −18 to 0.

**Matched to Diva.** u-he publishes resonance sweeps of Diva's filters (a saw at 46 Hz, 100 %
resonance, cutoff swept down and back up). `synth_lab sweep DIR` renders the same test, and the
level of the resonant peak over the fundamental where the peak sits at 400 Hz was matched:
Ladder +9.0 dB (Diva ladder +9.6), Cascade +6.2 (Diva cascade +6.8), Bite +6.9 (Diva Bite rev 1
+5.9). An audio model's A/B listening of these sweeps judged the earlier, weaker versions as
"never self-oscillating" (Cascade) and "a glassy whistle, not a scream" (Bite); some of its later
notes (ours "too loud", "thin at the bottom of the sweep") contradicted the measurements (ours is
louder at the bottom, its peaks less prominent) and were not followed.

The four-pole models are 12 dB down at the cutoff (the cutoff is where the resonance sings),
so they read darker than Clean at the same knob. **Analog**: each of the 16 voice slots is a
*voice card* with fixed offsets seeded by the channel id (osc 1/2 tune ±9 cents, cutoff ±0.3 oct,
envelope and glide times ×2^±0.35, shape ±6 %, all × **Variance**); poly notes take free slots
in rotation, so repeated notes move through the cards, and a render repeats exactly. **Drift**
moves each voice's osc 1, osc 2 and cutoff towards a new random target every 0.35 s (τ 0.5 s;
±8 cents, ±0.12 oct at 100 %), from its own random stream so patches without drift keep their
noise. **Phase Free** starts every oscillator, unison copy and the sub at a random phase. The
summed voices pass a 12 dB Butterworth **HPF** (20 Hz = bypassed) before the effects.
**Chorus types**: Classic (two voices per side, quadrature), Juno (one voice per side, a 0.6 Hz
triangle moving the sides in opposite directions around 3.5 ms) and Ensemble (three voices per
side 120° apart, slow 0.6 Hz + fast 6.1 Hz modulation, string-machine style); a type change
crossfades the wet signal over 30 ms.

## Preset browser (`ui/src/views/SynthBrowser.tsx`)

Clicking the preset name opens the browser in place of the tabs: search (every word must match
the name, category, filter model, "analog", "mono"/"poly"; name matches rank first), a category
rail with counts, Favourites (localStorage `wave.synth.fav`), one row per preset with category,
filter model and Mono tags. A click loads and plays a preview note (when note audition is on);
↑↓ load the previous/next row; Enter, a double click or Done closes. Envelopes: exponential (Redmon-style overshoot targets) amp and mod
ADSRs. Two LFOs (sine/tri/saw/square/S&H, Hz or tempo sync) with **Rise**: each voice fades the
LFO's depth in over the rise time from its note's start (delayed vibrato; a legato slide keeps
counting). 8-slot mod matrix (sources: mod env, LFO 1/2, velocity, wheel, random, key,
LFO 1 × wheel, Macro 1–4; 16 destinations incl. both warp amounts). **Macros**: four knobs on
every tab, sources in the matrix; the panel names each after what it drives. Nearly every factory
preset puts its main gestures (brightness, growl, width, drive) on Macro 1 and 2.
16 voices plus 4 fade slots: a stolen voice fades over 4 ms (smoothstep curve, like the mono
take-over fade-in: a linear fade's corners tick on loud low notes). Poly / mono / legato with glide
(808 slides). In poly mode, notes struck within 30 ms of each other are one chord: with glide on
they all slide from the note played before the chord, never from each other. Global: drive (the
engine saturator core, triode voicing with auto gain, always running so its latency never moves),
stereo chorus, tempo ping-pong delay, `reverb_v2`, output trim, chord headroom.

**Chords.** Polyphonic patches play 12 dB below their mono level (`POLY_HEADROOM`), so a six-note
chord of a pluck or keys patch (8–13 dB above one note) still lands near full scale. Nothing
limits or compresses the instrument output: every note sounds in a chord exactly as it does
alone (`a_chord_is_the_sum_of_its_notes`). The global drive works on the sum of all notes, so
on a chord it adds intermodulation (−8 to −17 dB residual on a four-note chord at 12–40 %); poly
factory presets therefore get their grit from the per-voice drive instead. StinStudio Instruments plays its
recordings 12 dB lower for the same reason (one loud note −11 dBFS, six −5.7, ten −1.8 dBFS on
the Salamander bank).

Wavetables: harmonics capped at 256 per 2048-sample frame, third-octave mip levels crossfaded
by pitch, so nothing above Nyquist is ever played. Real time: tables are built once off the
audio thread, instances are made by the engine and sent through the command ring, old
instances / patches go back through the garbage ring; no allocation, locks or I/O in render;
denormals flushed in every feedback path. Note events are sample-accurate (sorted per block,
note-offs before note-ons at the same sample).

## Measurements (`cargo run --release -p wave-engine --example synth_lab -- alias|filters|clicks|cpu|levels|demos DIR|analog DIR`)

- Alias SNR (1 s tone, harmonics vs everything else), MIDI 24–108, worst: saw 63.3 dB,
  square 65.4 dB, 25 % pulse 63.7 dB (≥ 80 dB from C4 up). Target > 60 dB to C7: met.
- Wavetables and warps (`synth_lab warps`, ≤ 20 kHz, worst over MIDI 36–96): wavetables 56–91 dB
  across their positions (Sync table 56 dB at full position, Comb 62 dB). Warps on a saw: Sync
  ≥ 57 dB to C6 (48 dB at C7), Bend 52 dB to C6, Asym ≥ 60 dB to C6, FM ≥ 81 dB to C6 (55 dB at
  C7). Live warps trade some top-octave purity for movement, like any non-oversampled warp.
- Clicks (spike/step detector on the 2nd difference): 0 on all 32 presets for note on/off,
  retrigger, 20-note steal, legato+glide, mono+glide and preset change on held notes. The
  detector misses a saw cut exactly on its ramp (by design: it must not flag saw edges), and two
  distorted 808 square-ish waves whose edges coincide in poly overlaps read as a spike, so the
  test leaves that one case out.
- CPU, 16 voices × 2 osc × 7 unison, LP24 + drive, every global effect, 48 kHz / 64-sample
  blocks: mean 16.8 % of one core, p99 block 343 µs, worst 705 µs (budget 1333 µs).
  Filter models on the same patch (another machine, drift and variance 50 % on the analog ones):
  Clean 4.4 %, Ladder 4.8 %, Cascade 4.6 %, Bite 4.4 % of one core.
- Filter aliasing (`synth_lab filters`, one saw, alias SNR ≤ 20 kHz, C4 / C5 / C6 / C7): open, all
  models ≥ 89 dB; resonance 70 % + drive 35 %: Clean 66 / 67 / 59 / 49, Ladder 68 / 61 / 54 / 48,
  Cascade 73 / 67 / 61 / 54, Bite 70 / 64 / 58 / 51 dB (the shared 2× drive dominates).
- Analog presets (`synth_lab analog DIR`: each preset, then the same phrase flat): an audio
  model's listening review rated them 7–8.5/10, every one clearly warmer and more alive than its
  flat version (Analog Pad 8.5, Brass, Ladder Lead, both Ladder basses 8).
- Loudness (one 2 s note at velocity 100, C3 for 808/basses, C4 otherwise; trims set by
  measurement): −19 LUFS (808, bass, pads) / −18 LUFS (others) within ±0.1, true peak ≤ −3 dBTP;
  polyphonic presets 12 dB lower (the chord headroom).
  Factory bank: 70 presets (the 50 before the analog models), reviewed by ear over three rounds (an audio model's listening notes
  on rendered demos per category; final round 8.5/10, nothing below 7.5).
  Short, peaky presets (plucks, arps, mallets, FX hits) hit the true-peak ceiling first and
  read lower in LUFS (`synth_lab levels` lists them); integrated loudness of a decaying single
  note understates how loud they sound in a line.
