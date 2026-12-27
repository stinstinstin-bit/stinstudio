# Hybrid

Channel Rack channels of kind `hybrid`: a sample layer and the built-in synth's oscillators in one
voice. The layer plays the recordings of a StinStudio Instruments instrument, a built-in texture
(rendered by the engine, no download) or a recording of the project (the user's own sample). It
goes through the synth's filter and envelope with the oscillators, or takes its own path (its own
filter, envelope and pan), and plays straight or as a grain cloud. Add it from the Channel Rack's
**+** menu (**Hybrid**, presets by what the sound is for) or with
`stinstudio channels --hybrid "Glass Bell"`.

Project format:

```json
{"kind": "hybrid", "hybrid": {"instrument": "tex:glass-rim", "sample": 12, "macros": ["Tone", "Sparkle", "Drift", "Size"],
 "preset": "Crystal Bells", "params": {"smp_route": 1, "smp_play": 1, "gr_size": 90}}}
```

- `instrument`: a StinStudio Instruments catalog id (default `grand-piano`) or a texture, `tex:<id>`
  (`Catalog.hybrid.textures`).
- `sample` (optional): a source of the project. It overrides `instrument` while set; removing the
  source clears it (`RemoveSource`).
- `macros` (optional): the names of Macro 1..4, at most 4 of at most 24 characters. A preset sets
  them; the window renames them.
- `preset`: the factory preset the values came from, or `null` once edited.
- `params`: the synth's parameter ids (see `docs/synth.md`) plus the Hybrid's own below. A missing
  id plays the Hybrid's starting value (`Catalog.hybrid.base`: the layer at 100 %, oscillator 1 at
  0, so a new Hybrid plays its instrument alone), else the default.

All of the Hybrid's own ids, and the matrix destinations from `Catalog.hybrid.hybridDests` (16) on,
exist only on a Hybrid: `putChannel` rejects them on a `synth` channel.

## Parameters

| section | ids |
| --- | --- |
| Sample layer | `smp_level` 0–200 %, `smp_coarse` ±24 st, `smp_fine` ±100 ct, `smp_start` 0–500 ms, `smp_oscfade` 0–2000 ms, `smp_route` (0 Synth filter, 1 Own path), `smp_pan`, `smp_play` (0 Sample, 1 Granular) |
| Layer filter | `lf_type` (Off, LP 12, LP 24, BP, HP), `lf_cutoff`, `lf_res`, `lf_env` ±8 oct (from the mod env), `lf_key` |
| Layer env | `la_a`, `la_d`, `la_s`, `la_r` |
| Granular | `gr_pos`, `gr_scan` ±200 %, `gr_freeze`, `gr_size` 5–500 ms, `gr_density` 1–60 Hz, `gr_spray`, `gr_jitter` (Timing), `gr_pitch` 0–24 st, `gr_steps` (Free, Octaves, Fifths, Semitones), `gr_reverse`, `gr_spread`, `gr_shape` (Window) |
| Sculpt | `hy_balance` ±100 %, `hy_tone` ±100 %, `hy_space` 0–200 %, `hy_env` ±100 % |

Matrix destinations a Hybrid adds: Layer level, Layer cutoff, Grain position, Grain size, Grain
density (±100 % = ±3 octaves) and Balance.

**Route.** `smp_route` 0, *Synth filter*, is Hybrid 1's routing and the default, so older projects
sound the same: the layer is one more source of the voice, before the synth's filter and amp
envelope. *Own path* sums it after the synth's amp: its own state-variable filter (`lf_*`), its
own ADSR (`la_*`), velocity, voice pan plus `smp_pan`. The voice lives while either path sounds,
so a layer can ring past a short synth release.

**Which recording plays.** At note-on the voice asks the bank for the regions of the key and
velocity, as StinStudio Instruments does, and reads up to two of them (velocity layers that
crossfade). A texture or a user's sample is one region across the keyboard with its root at C4
(`KeysBank::single`); a held texture loops seamlessly, an attack plays once.

**Pitch.** The recording follows the voice's pitch, so glide, slides, bend and matrix pitch
modulation move it with the oscillators.

**Granular.** Each voice owns a fixed pool of 16 grains (12 sound at once), so nothing allocates.
A playhead starts at `gr_pos` and moves at `gr_scan` × the recording's speed (frozen with
`gr_freeze`). A grain starts every 1/density s (± `gr_jitter`) and reads at the playhead ±
`gr_spray` (up to ±0.5 s, kept inside the recording). It plays at the note's pitch ± `gr_pitch`
snapped to `gr_steps`, backwards with probability `gr_reverse` (the same stretch, read from its
end), and is panned by `gr_spread`. Its window runs from a Gaussian through Hann to a flat-top
Tukey (`gr_shape`, 1024-point tables in the bank). Parameters are latched when a grain starts, so
moving them never clicks a sounding grain. The sum is normalised by 1/√max(1, Σw²) smoothed over
20 ms, which keeps the level close across size and density.

**Sculpt.** The same on every preset:
- `hy_balance` scales the oscillators (positive) or the layer (negative).
- `hy_tone` is a ±6 dB tilt around 700 Hz. It is bypassed at 0, so a patch renders bit for bit as
  before.
- `hy_space` scales the delay and reverb sends.
- `hy_env` scales the attack and release times of the amp and layer envelopes by 2^(±2).

## How it works

A Hybrid channel is a `poly::SynthInst` like a synth channel (`VoiceKind::Synth`): automation,
slides, mono and legato, the parallel render and the offline bounce are the synth's.

The layer's `KeysBank` is keyed by `HybridState::layer_source()`: the instrument's id, `tex:<id>`
or `smp:<source id>`. `Engine::keys_instruments` lists it, so the app loads a catalog instrument
as StinStudio Instruments does. `Engine::load_layer_banks` builds the other two off the audio thread:
textures with `poly::textures::render` (procedural, deterministic, a few tens of ms each) and user
samples from the source's audio (at most 60 s).

The instance never owns the bank: it borrows it from the channel table for the block, so a bank is
never dropped on the audio thread. No allocation, lock or I/O in the callback.

## Presets

41 factory presets (`crates/engine/src/poly/hybrid.rs`) in Keys, Pads, Plucks & Bells, Textures,
Bass, Leads & Winds and FX. Each names its layer source and its four macros. Hybrid 2's presets
(`build2`) use textures and the bundled grand piano, so they play without a download. The 13
earlier presets keep their instruments and their sound, and gain Macro 3 (Sample: the layer's
level) and Macro 4 (Grit: drive).

Levels: `fx_out` of every preset is set by measurement. `hybrid_lab levels <kits>` renders one note
(velocity 100, 2 s held) and prints the trim that brings it to the target:
- −18 LUFS by default, −20 for Leads & Winds and FX, −21 for Pads and Textures;
- 12 dB lower for polyphonic patches (`POLY_HEADROOM`);
- never above −3 dBTP before that headroom.

Presets on instruments other than the grand piano need the kits on disk
(`node scripts/keys-kits.mjs`). `hybrid_lab demos <kits> <out>` renders four bars on each preset;
`hybrid_lab textures <out>` writes every texture.

The presets and textures were reviewed by ear over two rounds of those renders with an audio
model. The second round fixed a reverse-grain read and a tape-wow bug. It also dropped what stayed
weak: the textures whisper, rain, tape hiss and reed drone, and six presets.

## CLI

```sh
stinstudio channels --hybrid "Glass Bell"                  # "" = the grand piano's recordings alone
stinstudio channels --hybrid "" --instrument glass-rim     # a texture (id, tex:id or name) or an instrument
stinstudio channels --ch "Glass Bell" --preset "Frozen Oo"
stinstudio channels --ch "Glass Bell" --sample "my loop"   # a source of the project; none = back to the instrument
stinstudio channels --ch "Glass Bell" --param gr_size --value 120
stinstudio catalog                                          # "hybrid": sections, base values, textures, presets
```

## Not there (yet)

- A second sample layer, Mutate, Section Lock and "similar presets".
- A waveform of the recording in the window: the display shows the grain settings, not the audio.
- A choice of articulation for an instrument layer.
