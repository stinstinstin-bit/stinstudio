# Every plugin: what works

Checked on 2026-12-27 by script, on the Mac, without opening any window. Stage 5 of the plan.

**In short:** all 38 built-in effects, the effect rack, the 11 built-in instruments and all 27 bundled plugins load, and
their settings come back after saving. Two things need fixing or a decision: **Cardinal** starts silent, and **Chop** is
silent on the note a new track starts with. No window has been looked at yet.

## How to read it

- **Yes**: a script checked it.
- **App**: needs the real app; nobody has looked yet.
- **Preview**: can be looked at in the browser preview; not done in this job.
- **Onto the grid**: a note placed on the grid sounded at the right moment in the finished song. Dragging with the mouse
  was not tried.
- **Saves**: for a built-in, a song with its settings changed was saved and opened, and it sounded exactly the same. For a
  bundled plugin, up to 8 changed settings were saved and put into a fresh copy. Saving a whole song with one was not tried.

Built-ins were tried at three quality settings (44.1, 48 and 96 kHz): no broken sound at any of them.

## Built-in instruments

Start time is how long after the note the sound begins, in thousandths of a second. Level is the loudest point of one held
note, where 1.00 is the most that fits without distortion.

| Instrument | Loads | Sounds | Onto the grid | Window | Controls | Saves |
|---|---|---|---|---|---|---|
| Vertex | Yes | Yes: starts in 1 ms, level 0.36 | Yes | Preview | Preview | Yes |
| Pulse | Yes | Yes: at once, level 0.77 (kick). Plays only the notes you place | Yes | Preview | Preview | Yes |
| Grove | Yes | Yes: 2 ms, level 0.10 | Yes | Preview | Preview | Yes |
| Chop | Yes | **Partly**: yes from low C (key 36) up; silent on middle C, see below | Yes, from key 36 | Preview | Preview | Yes |
| Sampler | Yes | Yes: at once | Yes | Preview | Preview | Yes |
| Synth | Yes | Yes: at once, level 0.17 | Yes | Preview | Preview | Yes |
| Hybrid | Yes | Yes: 1 ms, level 0.11 | Yes | Preview | Preview | Yes |
| Keys (Grand Piano) | Yes | Yes: 1 ms, level 0.17 | Yes | Preview | Preview | Yes |
| Music Box | Yes | Yes: at once, level 0.28 | Yes | Preview | Preview | Yes |
| Resonator | Yes | Yes: at once, level 0.10 | Yes | Preview | Preview | Yes |
| Instrument rack | Yes | Yes, once it holds an instrument | Yes | Preview | Preview | Yes |
| Keystone (plays in front of an instrument) | Yes | Yes: plays its part with no notes placed | It plays its own part | Preview | Preview | Yes |

The pitched ones (all but Pulse, Chop and the Sampler) also played the right pitch on two keys. Keys has 16 more instruments
besides the Grand Piano; they have to be downloaded first and were not tried.

## Built-in effects

"Neutral" means it leaves the sound alone until you move a control, on purpose. Each neutral one was checked to change the
sound once its controls are moved.

| Effect | Loads | Sounds | Onto the grid | Window | Controls | Saves |
|---|---|---|---|---|---|---|
| Denoiser | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Pitch Correct | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Pitch & Formant | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Vocoder | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Lyric | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Gate | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Parametric EQ | Yes | Yes, neutral: flat until you draw | Not for effects | Preview | Preview | Yes |
| Carve | Yes | Yes, neutral: flat until you draw | Not for effects | Preview | Preview | Yes |
| Filter | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Vocal Leveler | Yes | Yes | Not for effects | Preview | Preview | Yes |
| De-esser | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Compressor | Yes | Yes | Not for effects | Preview | Preview | Yes |
| FET Compressor (not in the Plugins tab) | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Grip | Yes | Yes, gentle | Not for effects | Preview | Preview | Yes |
| Multiband | Yes | **Loud**: sharp hits came out over 4 times higher, past the limit | Not for effects | Preview | Preview | Yes |
| Saturator | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Forge | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Delay | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Half-Speed | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Warp | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Pump | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Contour | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Chorus | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Phaser | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Gyre | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Patina | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Bloom | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Grove (as an effect) | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Build | Yes | Yes, neutral: until Build is raised | Not for effects | Preview | Preview | Yes |
| Stereo | Yes | Yes, neutral: normal width | Not for effects | Preview | Preview | Yes |
| Reverb | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Expanse | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Limiter | Yes | Yes, neutral: only acts on loud peaks | Not for effects | Preview | Preview | Yes |
| Master | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Crest | Yes | Yes | Not for effects | Preview | Preview | Yes |
| Analyzer | Yes | Meter: never changes the sound | Not for effects | Preview | Preview | Yes |
| Lens | Yes | Meter: never changes the sound | Not for effects | Preview | Preview | Yes |
| Keystone (as an effect) | Yes | Shows chords: never changes the sound | Not for effects | Preview | Preview | Yes |
| Rack | Yes | Yes, neutral: empty until you add effects | Not for effects | Preview | Preview | Yes |

## Bundled plugins

These come with StinStudio but are made by other people. Every one says it has its own window; whether each window opens,
fits and responds has to be seen in the real app.

| Plugin | Loads | Sounds | Onto the grid | Window | Controls | Saves |
|---|---|---|---|---|---|---|
| Cardinal | Yes | **Silent**: opens as an empty rack, see below | App | App | App | Yes |
| Cardinal Synth | Yes | Yes: 1 ms, level 0.16 | App | App | App | Yes |
| Dexed | Yes | Yes: 2 ms, level 0.13 | App | App | App | Yes |
| JC303 | Yes | Yes: at once, level 0.23 | App | App | App | Yes |
| OB-Xf | Yes | Yes: 2 ms, level 0.11 | App | App | App | Yes |
| sfizz | Yes | Yes: a plain test tone until you load a sound file. Four notes at once go past the limit (1.48) | App | App | App | Yes |
| sfizz-multi (inside sfizz, several outputs) | Yes | Yes: the same as sfizz | App | App | App | Yes |
| Surge XT | Yes | Yes: at once, level 0.31 | App | App | App | Yes |
| Vaporizer2 | Yes | Yes: at once, level 0.16 | App | App | App | Yes |
| WAVE Demo Synth | Yes | Yes: 1 ms, level 0.08 | App | App | App | Yes |
| Cardinal FX | Yes | Yes | Not for effects | App | App | Yes |
| CHOW Tape Model | Yes | Yes | Not for effects | App | App | Yes |
| Dragonfly Early Reflections | Yes | Yes | Not for effects | App | App | Yes |
| Dragonfly Hall Reverb | Yes | Yes | Not for effects | App | App | Yes |
| Dragonfly Plate Reverb | Yes | Yes | Not for effects | App | App | Yes |
| Dragonfly Room Reverb | Yes | Yes | Not for effects | App | App | Yes |
| FILT-R | Yes | Yes | Not for effects | App | App | Yes |
| Fire | Yes | Yes | Not for effects | App | App | Yes |
| GATE-12 | Yes | Yes | Not for effects | App | App | Yes |
| master_me | Yes | Yes | Not for effects | App | App | Yes |
| Multi-Comp | Yes | Yes | Not for effects | App | App | Yes |
| Spectrum Analyzer | Yes | Meter: passes the sound unchanged | Not for effects | App | App | Yes |
| Surge XT Effects | Yes | Yes | Not for effects | App | App | Yes |
| TIME-12 | Yes | Yes, neutral: until you draw a pattern or change Trigger | Not for effects | App | App | Yes |
| ZL Compressor | Yes | Yes | Not for effects | App | App | Yes |
| ZL Equalizer 2 | Yes | Yes, neutral: flat until you draw | Not for effects | App | App | Yes |
| ZL Limiter | Yes | Yes, neutral: only acts on loud peaks | Not for effects | App | App | Yes |
| ZL Splitter | Yes | Yes, neutral: splits the sound in two and adds it back | Not for effects | App | App | Yes |

## To fix or decide

1. **Cardinal starts silent.** It opens with nothing wired up, so a note makes no sound. Cardinal Synth is the same rack
   with a simple synth already in it, and it plays. Either give Cardinal that starting sound, or offer only Cardinal Synth.
2. **Chop is silent on middle C with a short recording.** Its first slice is on low C (key 36), but its track starts on
   middle C (key 60). With fewer than 25 slices, a hit placed on that key plays nothing. The track should start on key 36.
3. **Cardinal takes up a lot of room.** Its three versions are 396 MB each, about 1.2 GB together. Dropping any is Austin's
   choice.
4. **Multiband is very loud on sharp hits** with its starting settings. That is the known style of this effect, so it was
   left alone. Starting it at a lower depth would tame it; judge by ear.

## Still to do

- Look at every built-in window and move its controls in the preview.
- In the real app: open all 27 bundled windows, drag each instrument to a track, place notes, play, export, save the song
  and open it again.

## Run it again

- Built-ins: `cargo test -p wave-engine --test every_builtin -- --nocapture`
- One bundled plugin: `synkopa-plugin-check <plugin.vst3> --no-editor` (built by `cargo build -p wave-plugin-check`)
