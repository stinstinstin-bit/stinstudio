# Delay from microphone to headphones

December 27, 2026. Goal: hear yourself with the sound on in under 10 ms.
**Measured** = the real code on test sounds. **Computed** = added up. Nobody has measured it with a real microphone and cable yet.

## In short

- Every sound of "Record vocals" now adds 0 to 4.6 ms. The autotune alone used to add 15 ms.
- Sound plus the two buffers (one in, one out, 5.3 ms at 128) is under 10 ms for every sound.
- The app also keeps a small reserve so that takes have no gaps. With it, **128 comes to 11 to 16 ms and 64 to 6 to 12 ms, plus what
  the devices add.** The goal is not met at 128. Use a wired USB interface and a buffer of 64.
- **The microphone built into this MacBook Air adds about 51 ms by itself** (macOS reports it). No app can take that away.
- Bluetooth headphones add far more; the app warns about them.

## What each sound adds (measured, 48 kHz, 128 buffer)

Consonants pass almost at once. A held note comes up to one cycle of the voice late, so low voices wait longer. All in ms.

| Sound | Consonant | Low, 110 Hz | 150 Hz | High, 220 Hz | With two buffers, worst (computed) |
|---|---|---|---|---|---|
| Rage Lead | 0.0 | 3.9 | 2.9 | 1.9 | 9.2 |
| Blown-out Lead | 0.1 | 3.8 | 3.1 | 2.0 | 9.1 |
| Melodic Rap Lead | 0.0 | 3.4 | 3.1 | 1.6 | 8.7 |
| Spacious Lead | 0.0 | 3.8 | 3.2 | 1.8 | 9.1 |
| Dark Flow | 0.0 | 4.6 | 2.8 | 1.9 | 9.9 |
| Cold Autotune | 0.0 | 3.6 | 2.8 | 1.8 | 8.9 |
| Choir Lead | 0.0 | 3.2 | 2.9 | 1.6 | 8.5 |
| Natural Rap | 0.0 | 0.0 | 0.0 | 1.6 | 6.9 |
| Raw Shout | 0.1 | 0.3 | 0.2 | 0.2 | 5.6 |
| Rage Ad-lib | 0.0 | 4.1 | 2.9 | 1.7 | 9.4 |
| Blown-out Ad-lib | 0.1 | 4.6 | 3.2 | 1.8 | 9.9 |
| Melodic Ad-lib | 0.0 | 4.0 | 2.3 | 1.4 | 9.3 |
| Spacious Ad-lib | 0.0 | 4.0 | 2.6 | 1.5 | 9.3 |
| Tight Double | 0.0 | 4.0 | 2.8 | 1.9 | 9.3 |
| No autotune | 0 | 0 | 0 | 0 | 5.3 |

By effect: low cut and compressor 0; saturator 0.1 to 0.3; autotune the rest. Echo and room are meant to come later and are left out.
A voice of 84 Hz waits about 5 ms. Lyric's Voice mode (Choir Stack, Rage Stack, doubles) adds 42 ms and stays out of the headphones: it is
for finished takes. A limiter or other look-ahead effect on the master still delays you; switch it off while recording.

## The whole way (measured in a simulation of the audio driver, both buffers and the reserve included)

| Buffer | Before | Now | With a sound on, computed |
|---|---|---|---|
| 64 | 8.0 to 9.0 ms | 6.1 to 6.9 ms | 6 to 12 ms |
| 128 | 14.6 to 16.4 ms | 11.0 to 11.4 ms | 11 to 16 ms |
| 256 | 22.4 to 26.4 ms | 20.4 to 25.3 ms | 20 to 30 ms |

Devices come on top. As macOS reports them here: built-in microphone 51 ms, built-in speakers 14 ms. A USB interface was not connected.
Settings → Audio measures the true round trip with a cable or with the headphones held to the microphone.

Tests: `crates/engine/tests/vocal_tuning.rs`, `core_audio_keeps_the_microphone_close_behind_without_dropouts` in `crates/audio-io`.

## Autotune: before and now (hard tuning, made test voices)

"Wrong octave" is the share of readings an octave off.

| Voice | Wrong octave, before | Now | Live before | Live now |
|---|---|---|---|---|
| High, 350 Hz | 48 % | 0 % | 48 % | 1 % |
| Breathy, 130 Hz | 29 % | 0 % | 0 % | 9 % |
| Breathy, 290 Hz | 77 % | 2 % | 72 % | 6 % |
| Very low, 82 Hz | 0 % | 0 % | not tuned at all | 0 % |

A note could also stay a whole semitone wrong when its first moment was read slightly off; fixed. Live, clear notes are in tune 20 to 42 ms after
they start and then stay within 6 cents (hundredths of a semitone). Still weak: very breathy low voices, live.

## Compared with FL Studio's Pitcher and NewTone (their official manuals)

There already: key and scale, single notes on or off, speed, formant, tuning from a MIDI keyboard, up to four harmony voices, reference pitch;
by hand after the take: pitch, drift, formant and volume per note, split, merge, erase, copy the notes to a pattern.

Not found in the pitch editor (read in the code, not tried by hand):
- moving a note in time or making it longer (NewTone does both)
- adding vibrato to one note, with its speed and fade-in; volume vibrato
- setting the slide into and out of one note
- MIDI velocity setting the volume of harmony voices (Pitcher's Vel)
