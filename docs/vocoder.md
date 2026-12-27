# Vocoder

A hybrid vocal and sound-design vocoder combining a zero-latency ZDF-SVF channel bank (Mode I)
with an optional LPC all-pole vocal-tract engine (Mode II), sharing carrier conditioning,
dual-path consonant preservation, dynamics restoration and a safety limiter.

Code: `crates/engine/src/dsp/vocoder.rs` (tests in `vocoder_tests.rs`); window:
`ui/src/views/fx/vocoder.ts` (live 24-band spectrum & Formant × Tilt pad) and `LAYOUT.vocoder` in
`ui/src/views/FxWindow.tsx`.

```text
  Modulator ─ Leveler ─┬─ Analysis (ZDF-SVF / LPC) ─ Env + Gate + Traces/Freeze ─┐
                       ├─ V/UV Detector (ZCR + HF/LF) ─► Synthesized Noise ──────┼─► Expander ─ Mix ─ Limiter ─ out
                       └─ 24 dB HPF + 1st-order Transient ─► HF Through ─────────┤
  Carrier   ─ Pre-Sat ─► Enhance / Whitening ─► Synthesis (Formant, BW, O/E) ────┘
```

## Carrier routing (`source` + `Fx::key`)

Vocoder accepts a mixer sidechain (`FxKind::takes_key`), supporting four workflows:

| Mode | Insert input `(L, R)` | Sidechain (`Fx::key`) | Typical use |
|---|---|---|---|
| **Internal** | Modulator | unused | Drop on a vocal or drum track for instant vocoding with the built-in PolyBLEP Saw, Pulse, Glottal, Chord (follows Song key/scale) or Noise carrier. |
| **Sidechain** | Modulator | Carrier | Put on a vocal track and sidechain a Synth / Keys insert as external carrier. |
| **On Carrier** | Stereo Carrier | Modulator | Put on a stereo Synth / Pad insert and sidechain a vocal into it, preserving full stereo carrier imaging. |
| **Self** | Modulator & Carrier | unused | Self-vocoding for formant shifting, metallic percussion resynthesis and Traces pads. |

## Core engines (`engine`)

- **Filterbank (0 samples latency)**: 8 / 16 / 24 / 32 bands spanning 60 Hz–14 kHz on a
  Glasberg–Moore **ERB** scale (fast bass impulse response, clean F1–F3 formant separation),
  **Log** spacing, or **Retro** (narrower, boosted upper bands). Every band is a bilinear-prewarped
  cascade of 2 / 3 / 4 trapezoidal ZDF SVFs (12 / 18 / 24 dB/oct per skirt), stable under rapid
  real-time Formant Shift (`−12..+12 st`) and Bandwidth (`25..200 %`) modulation. Summing bands with
  alternating polarity `(+ − + −)` reduces passband ripple from > 33 dB comb notches down to ≤ 2.1 dB
  across 100 Hz–12 kHz at all three slopes. **Odd/Even** stereo width (`width`) preserves band
  polarity across L/R so summing to mono stays flat.
- **Analytic + 2-pole envelope detection**: Bands below 500 Hz read the SVF's natural quadrature
  pair `(bp, (hp − lp)/(2Q))` for ripple-free low-F0 tracking, followed by asymmetric Attack /
  Release, Peak / RMS mode (5 ms running mean-square), **Min hold** (`hold`, preventing choppy fast-transition clicks), 2-pole
  Butterworth smoothing, **Depth** (`0..200 %`, power-law formant contrast above 100 %), **Spectral
  Tilt**, **Freeze**, and **Traces** (progressive envelope reverb with natural HF damping).
- **LPC (all-pole vocal-tract mode)**: Pre-emphasis (`1 − 0.94 z⁻¹`) → Hann-windowed
  autocorrelation → Levinson–Durbin (order 12 / 18 / 24 / 32) → radial bandwidth expansion
  (`a_k γ^k`) → `f64` Line Spectral Pairs (LSP) with monotonic bilinear all-pass formant warping →
  16-sample sub-frame interpolated all-pole synthesis → matched de-emphasis. Delays the complete output by one hop for PDC
  (`128` samples at ≤ 50 kHz, `256` above), including the exact dry signal at Mix = 0; `engine` is kept out of automation
  (`catalog::sets_latency`).

## Conditioning, consonants & dynamics

- **Leveler**: gentle RMS input leveling on the modulator so whispered and belted phrases drive the
  filterbank evenly, paired with a per-band soft **Band gate** (`−80..−10 dB`).
- **Drive & Enhance**: soft harmonic pre-saturation on the carrier plus per-band slow-RMS spectral
  whitening (with a −66 dBFS soft floor guard) so dark pads still articulate crisp vowels.
- **V/UV & HF Through**: a lightweight unvoiced detector (zero-crossing rate + >2.5 kHz / <900 Hz
  energy ratio, Fast/Slow) blends band-shaped noise during `/s/, /f/, /sh/, /t/, /k/`, alongside an
  independent 24 dB/oct high-passed modulator path accented by a 1st-order transient detector.
- **Punch & safety**: a modulator-keyed output expander restores natural syllable dynamics ahead of
  the wet/dry mix, output trim and transparent soft safety limiter.

## Verification

`cargo test -p wave-engine --lib dsp::vocoder` verifies: alternating-polarity flatness and
mono-compatible Odd/Even summing, < 1 dB envelope ripple at 110 Hz, V/UV separation of voiced
vowels vs `/s/` sibilants, carrier Enhance recovery on a dark low-passed carrier, LPC stability on
silence / DC / impulse / sine across 44.1–96 kHz, exact `a_to_lsp` ↔ `lsp_to_a` round-trip and
LPC/Filterbank gain staging, block-size invariance (64 vs 512 samples) in both engines, rapid
Formant & Bandwidth modulation stability up to 192 kHz, Traces/Freeze sustain, and stereo
preservation in On Carrier mode.

Listening demos and CPU: `cargo run -p wave-engine --release --example vocoder_demos -- <out dir>`
renders dry/wet MP3 comparisons across real vocal takes, an external StinStudio Synth sidechain
carrier, LPC talkbox, Choir Pad Traces, and drum self-vocoding, and prints RMS levels and real-time
CPU load at 128-sample blocks.
