<p align="center"><img src="site/img/icon.png" width="96" alt="StinStudio logo"></p>
<h1 align="center">stinstudio</h1>
<p align="center">
  <b>Make music. Skip the busywork.</b><br>
  A free, open-source music studio with the FL Studio workflow, curated sounds<br>
  and tools that take the tedious parts off your hands, so you finish tracks.
</p>

<p align="center">
  <a href="https://github.com/stinstinstin-bit/stinstudio/releases/latest"><img src="https://img.shields.io/badge/Download-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-E09600?style=for-the-badge" alt="Download for Windows, macOS and Linux"></a>
</p>

<p align="center">
  <a href="site/docs/"><img src="https://img.shields.io/badge/docs-user%20guide" alt="User guide"></a>
    <a href="https://github.com/stinstinstin-bit/stinstudio/releases/latest"><img src="https://img.shields.io/github/v/release/stinstinstin-bit/stinstudio?label=release" alt="Latest release"></a>
</p>

<p align="center">
    <img src="site/img/readme-hero.webp" width="100%" alt="StinStudio with the demo song open: patterns, the playlist with audio and automation clips, the mixer, and the Parametric EQ drawing the vocal's spectrum">
</p>

## Install

Get the package for your system from the [latest release](https://github.com/stinstinstin-bit/stinstudio/releases/latest):

| Platform | Package | Audio | Third-party plugins |
| --- | --- | --- | --- |
| **Windows** | `-setup.exe` installer | WASAPI, ASIO | VST3 & CLAP instruments & effects |
| **Linux** | `.deb`, `.rpm`, `.AppImage` | ALSA, JACK (incl. PipeWire JACK) | VST3 & CLAP instruments & effects, LV2 effects |
| **macOS** | `.dmg` (Apple Silicon, macOS 13.4+) | Core Audio | VST3 & CLAP instruments & effects |

> [!NOTE]
> **First launch.** The macOS build is not notarized yet: open it once, then allow it in System Settings → Privacy & Security → **Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/StinStudio.app`. The AppImage needs `chmod +x`. If Windows SmartScreen appears, choose **More info → Run anyway**.

A finished song ships with the app (**File → Open demo project**), so you can press Space before you write a note. The [user guide](site/docs/) (**Help → User guide** in the app) covers setup, recording and sharing projects.

<details>
<summary>Focusrite ASIO on Windows</summary>

If a Focusrite USB interface is disconnected, use **Switch to WASAPI** in the audio notification or Settings → Audio to resume playback through the default output, then switch back to ASIO when it is reconnected. With Focusrite USB ASIO installed, StinStudio waits for Windows to detect the interface before probing ASIO drivers.
</details>

## Why StinStudio

Not another general-purpose DAW: one built to shorten the way from an idea to a finished track.

**Familiar workflow.** Patterns on a free playlist, a Channel Rack with a step sequencer and a piano roll per channel. If you know FL Studio, your hands already know it: right-click deletes, middle-button drag pans, `Ctrl+Q` quantizes, `F9` opens the mixer. Unlike LMMS it also records audio, with loop takes and comping, and unlike FL Studio it runs on Linux.

**Ready out of the box.** A finished demo song, a wavetable synth with presets, 17 sampled instruments from open recordings, a drum and sample library, and 26 effects that share one set of controls. Everything is in the one free build, so the first beat does not start with a plugin hunt.

**Less manual work.** Detect tempo, key and chords from any audio and send them to the piano roll. Split a clip into stems. Auto Vocal measures a take and builds its chain. Master listens to the whole song and brings it to a loudness target. Recordings land where you played them, with the round trip measured for you.

**You're in control.** Core audio editing and analysis run locally, with no required account or subscription. Optional AI integrations may open external services, and some models and instruments require downloads. Automated project edits are undoable, and the source is open.

## What you will not find elsewhere

<table>
  <tr>
    <td width="50%" valign="top"><img src="site/img/readme/pitch.webp" alt="Pitch editor with the notes of a vocal take"><br><b>Pitch editor and Tune to Reference</b><br>Edit a vocal note by note, or pull a take onto a guide vocal in one step. It is in the free build, next to live pitch correction and one-command Auto Vocal.</td>
    <td width="50%" valign="top"><img src="site/img/readme/detect.webp" alt="Tempo, key and chords dialog with detected chords"><br><b>Tempo, key and chords from any audio</b><br>Right-click a clip to read its tempo, key and chord progression, then send the voiced chords to the piano roll. It runs offline on your machine.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="site/img/readme/chordsfx.webp" alt="Chords effect showing the current and next chord on piano and guitar"><br><b>Chords: play along with your own song</b><br>Shows the chord that sounds now and the one coming next, as piano keys and a guitar shape with capo, read from the audio or from your patterns.</td>
    <td width="50%" valign="top"><img src="site/img/readme/master.webp" alt="Master effect with tone curve, loudness target and meters"><br><b>A Master that listens first</b><br>It hears the whole song, then sets tone, glue and width and brings the track to a loudness target you pick, such as Streaming −14.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="site/img/readme/resonator.webp" alt="Resonator physical-modeling instrument"><br><b>Resonator</b><br>A physical-modeling instrument: strike, pluck, bow or dust a string, wood, glass, metal or membrane body, and Mutate when you want a new sound.</td>
    <td width="50%" valign="top"><img src="site/img/readme/compressor.webp" alt="FET Compressor with a gain reduction needle"><br><b>Effects that show their work</b><br>Every built-in effect draws from the live signal, so you see the gain reduction, the added harmonics and the reverb tail instead of guessing.</td>
  </tr>
</table>

And one thing no screenshot shows: a [`stinstudio` command](#scripting-and-ai-agents-optional) that lets a script or a coding agent edit the project you have open, with every change one `Ctrl+Z` away.

**Nine of the 26 built-in effects:**

<p align="center"><img src="site/img/readme-plugins.webp" width="100%" alt="Nine built-in effects: FET Compressor, Saturator, Master, Pitch Correct, Reverb, Half-Speed, Stereo, Pump and Delay"></p>

In the box: a wavetable synth, 17 sampled instruments from open recordings, a slice-mode sampler and 26 effects. The full list is in [FEATURES.md](FEATURES.md).

**Need more? Free plugins in one click.** **File ▸ Get free plugins…** installs free VST3 instruments and effects from awesome-free-vst, an open catalog where every plugin is installed and played in StinStudio on Windows and Linux before it is listed. You see whether it works on your system, its editor and its GitHub stars before you click **Install**, and the download is checked against the catalog's SHA-256. Plugins are tested to work, not audited: they run with your permissions, so install only ones you trust.

<p align="center"><img src="site/img/readme/plugin-store.webp" width="100%" alt="The Free plugins window: free VST3 plugins with their editor screenshots and GitHub stars, OB-Xf selected with a Works in StinStudio result and an Install button"></p>

## How it is made

**Most of the code is written with AI coding agents, and that is said up front.** What is not delegated is deciding what gets built, how it should sound, and whether it is good enough to ship. The written quality bar is in [AGENTS.md](AGENTS.md) and applies to people and agents alike. Every change runs engine tests for clicks, aliasing and loudness and a benchmark that fails if the audio thread allocates. Other contributors review the architecture and add their own work; see [Credits](#credits).

**You do not need AI to use StinStudio.** It is a normal DAW driven by mouse, keyboard and MIDI, with no chat sidebar and no song generator. The design rules and non-goals are in [docs/philosophy.md](docs/philosophy.md).

## Performance

The audio callback never allocates, locks or touches a file, and moving a knob never rebuilds the audio graph. Sixteen synth voices with seven-voice unison on both oscillators and every effect on take about 17% of one core at 48 kHz with 64-sample blocks. The oscillators stay more than 60 dB above their aliasing up to C7. Measurements: [synth](docs/synth.md), [architecture](docs/architecture.md).

On a matched 89-channel project, StinStudio 0.9 opens in 0.44 s and shows a piano roll in 39 ms. FL Studio 20.7.2 on the same PC takes 10.57 s and 639 ms, and is slightly ahead on clip-drag latency. That FL Studio version is from 2020, so read it as a reference point rather than a verdict on the current release. The full table, the method and the scripts to rerun it are in [`perf/realworld/README.md`](perf/realworld/README.md).

## Scripting and AI agents (optional)

StinStudio installs a `stinstudio` command that edits the project you have open, or a `.stinstudio` file headless with `-p`. A script or a coding agent can read the project as JSON, write notes, route sidechains, bounce offline and read back peak, LUFS and clipping to check its own work. Every command is one step in your undo history.

```sh
stinstudio context --pretty                                # tracks, inserts, patterns, channels
stinstudio pattern --id 2 --ch hat --steps "x.x. x.x. x.x5 x.x9"
stinstudio sidechain --from 1 --to 3                       # duck the bass from the kick
stinstudio render --out check.wav --to 16                  # offline bounce + peak/LUFS/clipping
```

The same commands are MCP tools for Claude Code, Codex, Cursor and VS Code:

```sh
claude mcp add --scope user stinstudio -- stinstudio mcp
codex mcp add stinstudio -- stinstudio mcp
```

Full reference, the Claude Code plugin and other hosts: [`docs/cli.md`](docs/cli.md).

## Where it stands

Version 0.9, with frequent releases. It covers a complete beat and vocal session. Not there yet:

- no import of FL Studio projects (`.flp`); bring stems, MIDI or samples over instead;
- no AU or LV2 instruments yet;
- no Session view or clip launching, so it does not replace Ableton Live or Bitwig for that;
- macOS is Apple Silicon only and not notarized yet.

How it compares with FL Studio, LMMS, Nota and Ardour: [FEATURES.md](FEATURES.md#how-stinstudio-fits-next-to-other-daws) and the [sourced table](site/compare.html). The [changelog](CHANGELOG.md) is written for musicians.

## FAQ

**Can I release and sell music made in StinStudio?**
Yes. AGPL-3.0 covers StinStudio's source code, not the audio, stems or MIDI you export. A few sampled instruments use CC-BY-3.0 recordings; the exact credit is shown in that instrument's window and in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).

<details>
<summary><b>Can it replace FL Studio?</b></summary>

For beatmaking, recording, vocal tuning and mixing with the built-in tools and VST3/CLAP/LV2 plugins, it covers the core FL Studio workflow, including on Linux where FL Studio has no native build. It cannot open `.flp` files or run FL Studio's own stock plugins.
</details>

<details>
<summary><b>Do stems, chord detection and vocal tuning work offline?</b></summary>

Yes, for these local analysis tools. No mandatory account, subscription or cloud API is required. Stem separation (HTDemucs, ~90 MB), chord detection (ChordMini, ~17 MB) and pitch analysis run locally after a one-time model download. Both models are MIT-licensed.
</details>

<details>
<summary><b>Which audio interfaces, MIDI controllers and plugins are supported?</b></summary>

WASAPI and ASIO on Windows, ALSA and JACK (including PipeWire's JACK) on Linux, Core Audio on macOS, with duplex recording and measured latency compensation. Standard MIDI keyboards and controllers work for live input and recording. Plugins: VST3 and CLAP instruments and effects on all three systems and LV2 effects on Linux (needs `liblilv`, which the `.deb` and `.rpm` install), scanned out of process, with plugin delay compensation.
</details>

## Build and contribute

```sh
pnpm --dir ui install
cargo install tauri-cli --version "^2"
cd app && cargo tauri dev
```

Prerequisites, ASIO, the repository layout and tests are in [BUILDING.md](BUILDING.md). Pull requests are welcome: start with [CONTRIBUTING.md](CONTRIBUTING.md) and [`docs/architecture.md`](docs/architecture.md). Found a bug or miss something from FL? [Open an issue](https://github.com/stinstinstin-bit/stinstudio/issues).

## Credits

Special thanks to [@rebizu](https://github.com/rebizu) for architectural reviews, engine/mock parity tests, the Piano Roll tool refactor and ongoing plugin UX work. Thanks to everyone contributing code, reviews and bug reports: see the [contributors](https://github.com/stinstinstin-bit/stinstudio/graphs/contributors).

Third-party components and sample credits are in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md). FL Studio is a trademark of Image-Line; StinStudio is not affiliated with it.
