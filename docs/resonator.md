# Resonator

A built-in physical-modeling instrument: an exciter hits, plucks, bows, or dusts a modal/waveguide
resonator. Channel kind `resonator`, with no samples and nothing to install — the DSP is built into
the engine (`crates/engine/src/resonator.rs`).

## Sound engine

Per voice: **Exciter** → **24-mode impulse-invariant modal bank (+ String Karplus-Strong waveguide)** →
**DC blocker** → per-note stereo pan. Per channel and routing destination: shared **Ensemble** (3-voice 120° BBD chorus) →
**Space** (engine's `ReverbV2` morphing from tight body early reflections to a diffuse hall).

- **24-mode modal bank**: fixed 24 two-pole resonators per voice designed by impulse invariance
  (`r = exp(-6.9077553 / (T60_k * fs))`, `a1 = 2 r cos(w)`, `a2 = -r^2`, `b0 = g_in * sin(w)`).
  Five documented physical ratio tables are interpolated continuously by **Material**:
  1. **String** (0 %): harmonic series `1, 2, 3, ...`, crossfaded with a phase-compensated
     Karplus-Strong waveguide (2-point loop lowpass + exact-phase 1st-order allpass) so plucked
     strings stay crisp and in tune into high octaves.
  2. **Wood** (25 %): arch-tuned marimba bar (`1.00, 3.93, 9.20, ...`) with woody bar/edge modes.
  3. **Glass** (50 %): prime-anchored carillon / glass bell partial series (`1.000, 1.183, 1.506, 2.000, 2.514, ...`).
  4. **Metal** (75 %): dense inharmonic Kirchhoff plate / gong modes.
  5. **Membrane** (100 %): exact circular drumhead Bessel roots (`1.000, 1.593, 2.136, 2.295, 2.653, 2.917, ...`).
- **Damping law**: normalized to `f0` so low notes do not ring endlessly relative to high notes;
  per-mode decay rate scales with `(f_k / f0)^2`, controlled globally by **Decay** and in the highs
  by **Brightness**. Modes approaching `0.45 * fs` fade smoothly to zero (raised cosine) with no
  hard switching.
- **Position** (`sin(pi * k * x)`) and spectral tilt are applied strictly to the excitation input
  entering each mode, never to the output, so sweeping Position while a note rings never jumps.
- **Exciters**: **Strike** (mallet pulse), **Pluck** (filtered plectrum noise burst), **Bow**
  (continuous pitch-coherent stick-slip friction + rosin noise with ASR swell, ringing out naturally
  after release), and **Dust** (stochastic sparse micro-impulses). **Grit** adds band-limited
  breath/rosin/nail noise and 2× oversampled soft saturation in the exciter.
- **Life & Motion**: deterministic per-note micro-detune, strike position jitter, and 3 detuned
  beating mode doubles (**Life**); one built-in slow sine + random-drift modulator (**Motion**)
  routable to **Position**, **Brightness**, or **Shimmer**.

## Controls

Grouped on one screen with no tabs — **Exciter** | **Resonator** | **Life** | **Space**:

- **Exciter** (`0..3`): Strike, Pluck, Bow, Dust.
- **Hardness** (`0..100 %`): soft felt / thumb → hard metal / sharp pick.
- **Grit** (`0..100 %`): breath, rosin, nail noise and exciter saturation.
- **Sustain** (`0..100 %`): mallet contact length, bow swell time, or dust grain density.
- **Material** (`0..100 %`): continuous morph across String (0), Wood (25), Glass (50), Metal (75), Membrane (100).
- **Structure** (`0..100 %`): harmonic alignment → stiff, stretched, inharmonic dispersion.
- **Position** (`0..100 %`): strike point from center (hollow/dark) to edge (bright).
- **Brightness** (`0..100 %`): high-frequency brilliance and upper-mode damping balance.
- **Decay** (`0.08..10.0 s`, log): short wooden tock → long gong ring.
- **Dynamics** (`0..100 %`): velocity sensitivity driving level, Hardness, and Brightness together.
- **Motion** (`0..100 %`) + **Target** (`0..2`: Position, Brightness, Shimmer): internal organic modulator.
- **Life** (`0..100 %`): per-note micro-detune, position variation, and doubled beating modes.
- **Ensemble** (`0..100 %`): stereo 3-voice BBD chorus.
- **Space** (`0..100 %`): early body reflections → diffuse room → ambient tail.

The panel includes a live **mode spectrum** showing all 24 modes' frequencies, excitation levels,
and relative decays, 22 genre-tagged starter presets, and a **Mutate** button (±10 % random nudge
in one undoable step).

Every control is automatable (`AutoTarget::Resonator`, fast-path `putChannel`), MIDI-mappable, and
editable from the CLI:

```sh
stinstudio channels --resonator
stinstudio channels --ch "Resonator" --preset "Midnight Kalimba"
stinstudio channels --ch "Resonator" --param material --value 50
```

## Tests

- `crates/engine/tests/resonator.rs`: keyboard pitch accuracy (modal + high-octave waveguide),
  mode decay ordering, pitch-normalized decay, click-free Position changes while ringing, note-end
  and voice-steal smoothness, 6-note chord headroom across all 22 presets, determinism, zero
  NaN/denormals, velocity Dynamics, ops/serde/fast-path/automation, and 16-voice CPU timing.
- `ui/src/lib/resonatorParity.test.ts`: pins UI knob ranges, `MATERIAL_RATIOS`, `MATERIAL_WEIGHTS`,
  and all 22 starter presets directly against `crates/engine/src/resonator.rs`.
