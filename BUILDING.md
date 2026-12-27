# Building StinStudio from source


Prerequisites: Rust stable, Node 22 + pnpm, and on Linux the WebKitGTK, ALSA, JACK and D-Bus dev packages (`libwebkit2gtk-4.1-dev libasound2-dev libjack-jackd2-dev libdbus-1-dev`). JACK is loaded at run time, so the app still starts on a machine without it.

```sh
pnpm --dir ui install
cargo install tauri-cli --version "^2"
cd app && cargo tauri dev
```

**ASIO (Windows):** build with the `asio` feature. It needs LLVM/Clang (`winget install LLVM.LLVM`, then `LIBCLANG_PATH=C:\Program Files\LLVM\bin`); cpal downloads the Steinberg SDK automatically.

```powershell
./scripts/stage-windows-crt.ps1 # Windows x64 installer; run from the repo root
cd app; cargo tauri build --features asio
```

**StinStudio Instruments in your own build:** `node scripts/fetch-keys.mjs` downloads the Grand Piano (138 MB, checksummed, cached in `target/keys-src`) and prepares it in `app/resources/keys` (trimmed to played range, 16-bit FLAC, ~23 MB) so `tauri build` bundles it. Requires `cargo`. Without it, the app offers to download the piano on first use.

**ONNX Runtime on Linux and Windows:** loaded on demand for model-based features. Run `node scripts/fetch-onnxruntime.mjs` before bundling to stage the checksummed CPU runtime in `app/resources/ort`. For local testing, `ORT_DYLIB_PATH` can point at an absolute path to the compatible runtime library. Without it, the DAW still starts and pitch detection falls back to YIN. The Windows installer includes [Microsoft's app-local x64 CRT](https://learn.microsoft.com/en-us/cpp/windows/choosing-a-deployment-method) beside the executable for ASIO and other native dependencies.

## Repository layout

| path | what |
| --- | --- |
| `crates/engine` | project model, ops + undo, sequencer, synth and sampled-instrument voices, 26 built-in DSP effects, mixer graph, recording, offline render, analysis |
| `crates/audio-io` | cpal devices: WASAPI / ASIO / CoreAudio / ALSA / JACK, duplex in/out |
| `crates/chords` | local chord detection (ChordMini + CQT) and voice-led piano roll export |
| `crates/vst3-host`, `crates/plugin-windows`, `crates/plugin-scan` | VST3 effects and instruments, out-of-process plugin scanning, native editor windows |
| `crates/lv2-host` | LV2 effects as engine processors on Linux (liblilv opened at run time): metadata scan, worker thread, state, latency |
| `crates/audio-file` | WAV/AIFF/FLAC/OGG/MP3 decoding |
| `crates/session`, `crates/cli` | the local socket the CLI uses, and the `stinstudio` CLI itself |
| `app` | Tauri shell: commands, library & model downloads, settings, CLI launcher |
| `ui` | SolidJS + TypeScript frontend (also runs in a browser with a mock backend) |
| `perf` | audio-thread benchmarks and real-world desktop timings vs FL Studio |
| `site` | the landing page published to GitHub Pages |

## Tests

```sh
cargo test --workspace
pnpm --dir ui test
cargo run -p wave-engine --example bench --release   # callback load, heavy mixer
```

