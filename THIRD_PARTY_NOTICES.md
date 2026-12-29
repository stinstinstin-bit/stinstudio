# Third-party notices

StinStudio is licensed AGPL-3.0-only (see [`LICENSE`](LICENSE)). It links or bundles the following components whose licences differ.

## Synkopa (the program StinStudio is made from)

StinStudio is a modified version of Synkopa, © its original authors, licensed under the
[GNU AGPL-3.0](LICENSE). StinStudio's own changes are under the same licence. The complete source,
with the full history of who wrote what, is at
<https://github.com/stinstinstin-bit/stinstudio>.

## The interface typefaces

Bundled unchanged under the SIL Open Font License 1.1:

- [Hanken Grotesk](https://github.com/marcologous/hanken-grotesk), `ui/src/assets/fonts/HankenGrotesk.ttf`
  ([copyright and full text](ui/src/assets/fonts/HankenGrotesk-OFL.txt))
- [Unbounded](https://github.com/googlefonts/unbounded), `ui/src/assets/fonts/Unbounded.ttf`
  ([copyright and full text](ui/src/assets/fonts/Unbounded-OFL.txt))
- [Rubik Dirt](https://fonts.google.com/specimen/Rubik+Dirt), `ui/src/assets/fonts/RubikDirt.ttf`
  ([copyright and full text](ui/src/assets/fonts/RubikDirt-OFL.txt))
- [Russo One](https://fonts.google.com/specimen/Russo+One), `ui/src/assets/fonts/RussoOne.ttf`
  ([copyright and full text](ui/src/assets/fonts/RussoOne-OFL.txt))
- [IBM Plex Mono](https://fonts.google.com/specimen/IBM+Plex+Mono), `ui/src/assets/fonts/IBMPlexMono-*.ttf`
  ([copyright and full text](ui/src/assets/fonts/IBMPlexMono-OFL.txt))

- [Averia Serif Libre](https://github.com/google/fonts/tree/main/ofl/averiaseriflibre), ([copyright and full text](ui/src/assets/fonts/AveriaSerifLibre-OFL.txt))
- [Sedgwick Ave Display](https://github.com/google/fonts/tree/main/ofl/sedgwickavedisplay), ([copyright and full text](ui/src/assets/fonts/sedgwickavedisplay-OFL.txt))
- [Kavoon](https://github.com/google/fonts/tree/main/ofl/kavoon), ([copyright and full text](ui/src/assets/fonts/kavoon-OFL.txt))
- [IM Fell English SC](https://github.com/google/fonts/tree/main/ofl/imfellenglishsc), ([copyright and full text](ui/src/assets/fonts/imfellenglishsc-OFL.txt))
- [Bodoni Moda](https://github.com/google/fonts/tree/main/ofl/bodonimoda), ([copyright and full text](ui/src/assets/fonts/bodonimoda-OFL.txt))

Full individual font licenses are included in the desktop bundle under `licenses/fonts/`.

A letter they lack falls back to [Geist](https://github.com/vercel/geist-font), © The Geist Project Authors, also under the SIL
Open Font License 1.1.

## Edition artwork and opening sound

Edition material plates are original stinstudio artwork, with local contrast grading. The scanned paper leaf is from a 1902 published score; [source/provenance](ui/src/assets/record-shop-print/SOURCE.md). Opening sound includes Fredrik Johansson / Work With Sounds, *In the record store* (2018), CC BY 4.0, edited and mixed, plus public-domain/CC0 wrapper, book and record-scratch recordings. See the [complete individual credits, sources, licenses and modifications](ui/src/assets/record-shop-audio/LICENSES.md). These notices are bundled under `licenses/`. No recording or photograph implies endorsement.

## LAME (MP3 encoding)

MP3 export uses the [`mp3lame-encoder`](https://crates.io/crates/mp3lame-encoder) Rust bindings
(LGPL-3.0) over [`mp3lame-sys`](https://crates.io/crates/mp3lame-sys), which vendors the
[LAME](https://lame.sourceforge.io/) MP3 encoder source and is built and linked statically.

LAME is Copyright (c) 1999-2017 The LAME Project and earlier authors, and is distributed under the
GNU Lesser General Public License, version 2.0 (<https://www.gnu.org/licenses/old-licenses/lgpl-2.0.html>).
The complete LAME source is available at <https://lame.sourceforge.io/> and, in the exact version
used, in the `mp3lame-sys` crate on crates.io.

LGPL relinking: StinStudio is open source and ships its full source, so you may rebuild the application
against a modified LAME (`cargo build` with a patched `mp3lame-sys`). Patents on MP3 have expired.
This notice is not legal advice; check the licence terms before redistributing a binary.

## Standard library samples

The standard library that ships inside StinStudio (`crates/engine/library`) is made from
recordings released to the public domain under
[CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/), except one under the
[Unlicense](https://unlicense.org/) (listed below):

* files named `*-808*`: a Roland TR-808 sampled by Michael Fischer (Technopolis), 1994, via
  the [TidalCycles sound library](https://github.com/tidalcycles/sounds-tr808-fischer);
* the orchestra hits and stabs, the string, brass, flute and timpani notes and `zap.flac`:
  [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE) by Versilian Studios LLC
  (the hits and stabs are mixes of several of its recordings);
* the files listed below: the authors and sources named there (Freesound uploads, the
  Stargate DAW sample pack, MckAudio's TR-8 recordings, the Yale Open Music Initiative sample
  pack and Jeff Learman's SteelDrum);
* all other files: the
  [Versilian Community Sample Library](https://github.com/sgossner/VCSL) by Versilian Studios LLC.

The files are edited (silence trimmed, tails faded, peaks normalised, pitched ones tuned,
`bass-808-drive.flac` saturated, re-encoded as FLAC) by
`scripts/make-factory-library.py`; the exact source of each is pinned in `assets-manifest.json`.
CC0 asks for no credit; it is given here anyway.

The loops (`loop-*.ogg`, tempo and key in their names) and the other Freesound files are made
from Freesound's public high-quality MP3 previews and stored as Ogg Vorbis (loops) or FLAC.

<!-- factory-credits:begin -->
* `kick-trap.flac`: "Kick - Proper Bottom.wav" by TechGeekMusic on [Freesound](https://freesound.org/s/353396/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-knock.flac`: "808 Kick (wav format)" by Elektronikz on [Freesound](https://freesound.org/s/190942/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-boom.flac`: "trappy kick" by OllieOllie on [Freesound](https://freesound.org/s/240893/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-rack.flac`: "Kick (19).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542893/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-knock-2.flac`: "Trap Kick 2" by muffin3k on [Freesound](https://freesound.org/s/508909/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-clip.flac`: "Kick (4).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542899/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-hard.flac`: "Gucci Kick.wav" by Nilzner on [Freesound](https://freesound.org/s/421108/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-punch.flac`: "JH Trap Kick (F#).wav" by Johnnie_Holiday on [Freesound](https://freesound.org/s/666823/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-top.flac`: "Trap Kick 1" by muffin3k on [Freesound](https://freesound.org/s/501553/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-phonk.flac`: "Phonk Kick 4" by CAT-FOX_ALEX on [Freesound](https://freesound.org/s/832660/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-tight.flac`: "Kick (11).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542877/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-bounce.flac`: "Short Kick" by nobody0101 on [Freesound](https://freesound.org/s/717631/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-stomp.flac`: "JH Kick 6 (F 100 bpm).wav" by Johnnie_Holiday on [Freesound](https://freesound.org/s/691738/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-clean.flac`: "Rnb Kick 5" by CAT-FOX_ALEX on [Freesound](https://freesound.org/s/866443/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-brick.flac`: "Phonk Kick 1" by CAT-FOX_ALEX on [Freesound](https://freesound.org/s/836743/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-heavy.flac`: "kick_uppercut.wav" by harrisonlace on [Freesound](https://freesound.org/s/704245/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-trap-dark.flac`: "Kick (7).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542889/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-tight.flac`: "Metal-Rock Kick Sample.wav" by madmike1 on [Freesound](https://freesound.org/s/166190/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-deep.flac`: "kick gritty" by Logicogonist on [Freesound](https://freesound.org/s/806079/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-punch.flac`: "AD Kick.wav" by Sound_Bar_KK on [Freesound](https://freesound.org/s/685865/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-tape.flac`: "Kick 1 DCA Tape Design.aif" by darcyadam on [Freesound](https://freesound.org/s/634920/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-warm.flac`: "kick 2.wav" by SOOTHSAYER_ORCHESTRA on [Freesound](https://freesound.org/s/556192/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-beater.flac`: "kick Tama Silverstar Mirage 22x16 inch 2010s acryl bassdrum - kicktrig 1" by Logicogonist on [Freesound](https://freesound.org/s/805455/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-snappy.flac`: "funk rock kick.aif" by exotonestudio on [Freesound](https://freesound.org/s/416204/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-natural.flac`: "My Kick.wav" by taylorevanmcalister on [Freesound](https://freesound.org/s/223537/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-knock.flac`: "bassdrum 1b" by Logicogonist on [Freesound](https://freesound.org/s/808183/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-big.flac`: "Big Rock Bass Drum 24in One Shot" by lennartgreen on [Freesound](https://freesound.org/s/860524/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-thump.flac`: "Rock Snare Kick" by tripjazz on [Freesound](https://freesound.org/s/508934/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-dry.flac`: "Kick4.wav" by synxwtf on [Freesound](https://freesound.org/s/695888/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-modern.flac`: "Peanut Butter Kick 1" by deadrobotmusic on [Freesound](https://freesound.org/s/646154/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-muted.flac`: "KS Kick.wav" by Uberproduktion on [Freesound](https://freesound.org/s/529544/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-room.flac`: "Hard Metal-Rock Kick" by ZarastaCro on [Freesound](https://freesound.org/s/756782/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `kick-rock-drive.flac`: edited from `kick-rock-thump.flac` and `kick-rock-snappy.flac` credited above (CC0-1.0)
* `snare-trap.flac`: "Trap Snare 2" by muffin3k on [Freesound](https://freesound.org/s/517297/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-crisp.flac`: "Custom Mini Lex Trap Snare - Nova Sound" by NovaSoundTechnology on [Freesound](https://freesound.org/s/347136/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-tr8.flac`: `001_808_Snare_Drum_1.wav` by MckAudio, recorded from a Roland TR-8 ([source](https://github.com/MckAudio/MckSamplePacks/blob/5db40e8fe26785c256845a5bb38921b2654a887f/TR8/SD/001_808_Snare_Drum_1.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `rimshot-tight.flac`: "Rimshot (sweet)" by Sajmund on [Freesound](https://freesound.org/s/132418/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-punch.flac`: "Punchy Snare" by WillOlis on [Freesound](https://freesound.org/s/240434/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-tight.flac`: "Trap Snare 1" by nbmusic098 on [Freesound](https://freesound.org/s/399747/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-hard.flac`: "Punchy Snare 4 (Small Tail).wav" by Musictart on [Freesound](https://freesound.org/s/169950/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-sharp.flac`: "Snare (10).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542850/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-classic.flac`: "Fly on the Wall Snare" by adh.dreaming on [Freesound](https://freesound.org/s/632704/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-layered.flac`: "Snare (1).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542851/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-clean.flac`: "Snare (21).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542866/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-smack.flac`: "Snare (22).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542873/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-clap.flac`: "DR Snare 058" by deadrobotmusic on [Freesound](https://freesound.org/s/577235/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-round.flac`: "DR Snare 112" by deadrobotmusic on [Freesound](https://freesound.org/s/577207/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-snap.flac`: "DR Snare 102" by deadrobotmusic on [Freesound](https://freesound.org/s/577226/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-dirty.flac`: "Dirty Snare.wav" by alexthegr81 on [Freesound](https://freesound.org/s/320870/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-rage.flac`: "CRDN_UpgrSn_009.wav" by choomaque-crispydinner on [Freesound](https://freesound.org/s/252743/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-trap-low.flac`: "Low Snare Hit" by eryps on [Freesound](https://freesound.org/s/355068/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-full.flac`: "snare_veiler_2013.wav" by Logicogonist on [Freesound](https://freesound.org/s/207170/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-rimshot.flac`: "acoustic snare rimshot.wav" by KEVOY on [Freesound](https://freesound.org/s/82281/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-crack.flac`: "Snare 1.wav" by RutgerMuller on [Freesound](https://freesound.org/s/50759/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-tape.flac`: "snare (tape)" by sleephabits on [Freesound](https://freesound.org/s/819642/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-pop-damped.flac`: "pop.aif" by Heigh-hoo on [Freesound](https://freesound.org/s/19435/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-pop-bright.flac`: "WHITE NOISE - SNARE - 2.wav" by rossgalloway on [Freesound](https://freesound.org/s/176001/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-pop-80s.flac`: "Linn Snare hard.WAV" by elnaturel on [Freesound](https://freesound.org/s/41355/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-pop-tight.flac`: "Snare_Rimshot.wav" by StevenSampleMaker on [Freesound](https://freesound.org/s/426832/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-balanced.flac`: "Snare (snare3_rimshot_ff_1.wav)" by sgossner on [Freesound](https://freesound.org/s/375451/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-live.flac`: `snare_center_vl36` (mid microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `snare-rock-rim-close.flac`: `snare_rimshot_vl12` (kit microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `snare-rock-rim-room.flac`: `snare_rimshot_vl12` (room microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `crossstick-rock.flac`: `snare_crossstick_vl16` (room microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `snare-rock-room.flac`: "KS Snare.wav" by Uberproduktion on [Freesound](https://freesound.org/s/529542/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-warm.flac`: "ArthurSnare#4.aiff" by Toffa on [Freesound](https://freesound.org/s/84890/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-mid.flac`: "snare hard.wav" by SOOTHSAYER_ORCHESTRA on [Freesound](https://freesound.org/s/556182/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `snare-rock-cut.flac`: edited from `snare-rock-mid.flac` and `snare-rock-balanced.flac` credited above (CC0-1.0)
* `clap-snare.flac`: "Clap Snare" by eryps on [Freesound](https://freesound.org/s/355065/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-crisp.flac`: "clap_caviar.wav" by harrisonlace on [Freesound](https://freesound.org/s/647745/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-tr8.flac`: `017_808_Hand_Clap.wav` by MckAudio, recorded from a Roland TR-8 ([source](https://github.com/MckAudio/MckSamplePacks/blob/5db40e8fe26785c256845a5bb38921b2654a887f/TR8/PERC/017_808_Hand_Clap.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `clap-trap-punch.flac`: "Diamond_Clap_05.wav" by Stumber on [Freesound](https://freesound.org/s/199266/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-warm.flac`: "Clap  (7).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542834/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-thick.flac`: "Anu Clap 01.wav" by pomeroyjoshua on [Freesound](https://freesound.org/s/513415/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-layered.flac`: "Clap  (9).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542837/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-tight.flac`: "Snap Layered 05.wav" by JoshuaPomeroy on [Freesound](https://freesound.org/s/532248/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-bright.flac`: "Clap  (2).wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542831/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-hard.flac`: "Clap 1" by CAT-FOX_ALEX on [Freesound](https://freesound.org/s/828843/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-short.flac`: "Anu Clap 09.wav" by pomeroyjoshua on [Freesound](https://freesound.org/s/513421/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-gritty.flac`: "Anu Clap 03.wav" by pomeroyjoshua on [Freesound](https://freesound.org/s/513413/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-sharp.flac`: "Anu Clap 05.wav" by pomeroyjoshua on [Freesound](https://freesound.org/s/513419/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-click.flac`: "Snap Layered 08.wav" by JoshuaPomeroy on [Freesound](https://freesound.org/s/532245/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `clap-trap-clean.flac`: "Snap Layered 07.wav" by JoshuaPomeroy on [Freesound](https://freesound.org/s/532246/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `finger-snap.flac`: "Single Finger Snap" by vckhaze on [Freesound](https://freesound.org/s/332604/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-tick.flac`: "Hat_04.wav" by CBeeching on [Freesound](https://freesound.org/s/75037/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-x0x.flac`: `x0xproc2-hatclsd.wav` by Kevin B. (Fugue State Audio), Stargate DAW sample pack ([source](https://github.com/stargatedaw/stargate-sample-pack/blob/dbfd6ec52d4ed53b60bdbea5fc6adf295127c027/stargate-sample-pack/fugue-state-audio/drums/hihats/x0xproc2-hatclsd.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `hat-tr8-closed.flac`: `004_808_Closed_HiHat_Short.wav` by MckAudio, recorded from a Roland TR-8 ([source](https://github.com/MckAudio/MckSamplePacks/blob/5db40e8fe26785c256845a5bb38921b2654a887f/TR8/HATS/004_808_Closed_HiHat_Short.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `hat-tr8-open.flac`: `001_808_Open_HiHat.wav` by MckAudio, recorded from a Roland TR-8 ([source](https://github.com/MckAudio/MckSamplePacks/blob/5db40e8fe26785c256845a5bb38921b2654a887f/TR8/HATS/001_808_Open_HiHat.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `hat-open-choked.flac`: "short open.aif" by zinzan_101 on [Freesound](https://freesound.org/s/91791/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-open-zildjian.flac`: "HellCat Hi Hats" by tboneaudio on [Freesound](https://freesound.org/s/816813/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-punch.flac`: "505 CLOSEDHH.wav" by kbeezy88 on [Freesound](https://freesound.org/s/506452/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-crisp.flac`: "Hi-Hat Closed 10.mp3" by blakengouda on [Freesound](https://freesound.org/s/509965/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-sharp.flac`: "Hi-Hat Closed 6.mp3" by blakengouda on [Freesound](https://freesound.org/s/509968/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-bright.flac`: "Hi-Hat Closed 9.mp3" by blakengouda on [Freesound](https://freesound.org/s/509971/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-tight.flac`: "Hihat 8.wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542802/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-snap.flac`: "Hihat 2.wav" by Rippleys_Circus on [Freesound](https://freesound.org/s/542796/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-cut.flac`: "HH Cl 02.wav" by pomeroyjoshua on [Freesound](https://freesound.org/s/513363/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-classic.flac`: "HH Cl 06.wav" by pomeroyjoshua on [Freesound](https://freesound.org/s/513367/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-metal.flac`: "DR Hi Hat 049" by deadrobotmusic on [Freesound](https://freesound.org/s/588131/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-open-smooth.flac`: "Hi-Hat Open 1.mp3" by blakengouda on [Freesound](https://freesound.org/s/509984/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-open-bright.flac`: "Hat Open.wav" by PopoMagoo on [Freesound](https://freesound.org/s/612837/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-trap-open-short.flac`: "HH Op 03.wav" by pomeroyjoshua on [Freesound](https://freesound.org/s/513383/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-edge.flac`: "closedhatROOMPhrase 008.wav" by stomachache on [Freesound](https://freesound.org/s/140534/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-tip.flac`: "14CHH.wav" by vacuumfan7072 on [Freesound](https://freesound.org/s/321454/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-natural.flac`: "Hi-Hat Hit " by Sajmund on [Freesound](https://freesound.org/s/132415/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-warm.flac`: "SkibaCustomHiHats1145Top1215BottomFootPedalCloseChick.wav" by pjcohen on [Freesound](https://freesound.org/s/93910/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-full.flac`: "hats (21).wav" by soneproject on [Freesound](https://freesound.org/s/271422/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-live.flac`: `hh_closed_vl4_rr1` (kit microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `hat-rock-room.flac`: `hh_closed_vl4_rr1` (room microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `hat-rock-open-smooth.flac`: "Acoustic Hi-Hat Open Vintage Hip Hop" by lennartgreen on [Freesound](https://freesound.org/s/566892/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-open-loud.flac`: "HHAT Paiste 302+ 14'' open FF.wav" by minorr on [Freesound](https://freesound.org/s/104225/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-open-punch.flac`: "open hat snake.aif" by exotonestudio on [Freesound](https://freesound.org/s/416249/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-open-bright.flac`: "HHFunk1.wav" by kbeezy88 on [Freesound](https://freesound.org/s/506450/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-open-soft.flac`: "HHAT Paiste 302+ 14'' open PP.wav" by minorr on [Freesound](https://freesound.org/s/104228/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `hat-rock-open-shimmer.flac`: "Hi-Hat Open 2.mp3" by blakengouda on [Freesound](https://freesound.org/s/509985/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-16-soft.flac`: "CRASH Zildian A Custom 16'' centr P.wav" by minorr on [Freesound](https://freesound.org/s/104219/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-16-medium.flac`: "CRASH Zildian A Custom 16'' centr PF.wav" by minorr on [Freesound](https://freesound.org/s/104220/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-16.flac`: "CRASH Zildian A Custom 16'' centr F.wav" by minorr on [Freesound](https://freesound.org/s/104217/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-16-hard.flac`: "CRASH Zildian A Custom 16'' centr FF.wav" by minorr on [Freesound](https://freesound.org/s/104218/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-17.flac`: "CRASH Paiste Pst5 17'' left F.wav" by minorr on [Freesound](https://freesound.org/s/104209/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-17-hard.flac`: "CRASH Paiste Pst5 17'' left FF.wav" by minorr on [Freesound](https://freesound.org/s/104210/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-18-soft.flac`: "CRASH Paiste Pst5 18'' rigtht P.wav" by minorr on [Freesound](https://freesound.org/s/104215/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-18-hard.flac`: "CRASH Paiste Pst5 18'' rigtht FF.wav" by minorr on [Freesound](https://freesound.org/s/104214/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-thin.flac`: "Meinl_Byzance_18__Medium_Thin_Crash_H_8.wav" by ankealtd on [Freesound](https://freesound.org/s/696226/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-punch.flac`: "crashB.wav" by Matias.Reccius on [Freesound](https://freesound.org/s/45102/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-ride.flac`: "ride bell 1 long" by Logicogonist on [Freesound](https://freesound.org/s/799423/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `crash-rock-room.flac`: `crash_crash_vl3_rr1` (room microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `ride-rock-soft.flac`: "RIDE Zildian K Custom Session P.wav" by minorr on [Freesound](https://freesound.org/s/104238/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `ride-rock-medium.flac`: "RIDE Zildian K Custom Session PF.wav" by minorr on [Freesound](https://freesound.org/s/104239/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `ride-rock-bright.flac`: "Savannah Ride.wav" by xIceCoffeex on [Freesound](https://freesound.org/s/171489/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `ride-rock-warm.flac`: `ride_ride_vl3_rr1` (kit microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `ride-rock-room.flac`: `ride_ride_vl3_rr1` (room microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `ride-rock-shoulder.flac`: `ride_ride_vl3_rr1` (mid microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `ride-rock-bell.flac`: "RIDE Zildian K Custom Session Bell F.wav" by minorr on [Freesound](https://freesound.org/s/104233/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `ride-rock-bell-hard.flac`: "RIDE Zildian K Custom Session Bell FF.wav" by minorr on [Freesound](https://freesound.org/s/104234/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `ride-rock-bell-soft.flac`: "Ride bell p.wav" by HenKonen on [Freesound](https://freesound.org/s/700811/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `ride-rock-bell-ring.flac`: "Ride_01.wav" by CBeeching on [Freesound](https://freesound.org/s/117003/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `ride-rock-bell-cut.flac`: `ride_bell_vl3_rr1` (kit microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `ride-rock-bell-room.flac`: `ride_bell_vl3_rr1` (room microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `tom-rock-rack.flac`: "HiTom1Drum.wav" by Trvth on [Freesound](https://freesound.org/s/488461/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-high.flac`: "tom3short.aif" by exotonestudio on [Freesound](https://freesound.org/s/416292/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-attack.flac`: "attack Hi tom.wav" by calaudio on [Freesound](https://freesound.org/s/53399/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-kick.flac`: "kick tomlike 1" by Logicogonist on [Freesound](https://freesound.org/s/807368/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-vintage.flac`: "Acoustic Floor Tom Vintage Hip Hop" by lennartgreen on [Freesound](https://freesound.org/s/566894/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-floor-tight.flac`: "Savannah Floor Tom .wav" by xIceCoffeex on [Freesound](https://freesound.org/s/171485/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-floor-full.flac`: "tom 4.wav" by Logicogonist on [Freesound](https://freesound.org/s/261410/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-floor-round.flac`: "FloorTom1Drum.wav" by Trvth on [Freesound](https://freesound.org/s/488463/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-floor-deep.flac`: "new tom 1.wav" by cdiupe on [Freesound](https://freesound.org/s/112504/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `tom-rock-floor-live.flac`: `ltom_center_vl16` (kit microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `tom-rock-floor-punch.flac`: `ltom_center_vl16` (mid microphones) by Versilian Studios and Karoryfer Samples, Virtuosity Drums ([source](https://github.com/sfzinstruments/virtuosity_drums/tree/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/Samples)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `tambourine-hit.flac`: "Tambourine_Single_Hit_1.wav" by radiopassiveboy on [Freesound](https://freesound.org/s/219266/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `egg-shaker.flac`: "Egg Shaker - 1 Throw" by connermusician on [Freesound](https://freesound.org/s/199823/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-zay.flac`: "Rough And Tumble - C" by James_KuKu on [Freesound](https://freesound.org/s/729513/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-oak.flac`: "Oak - C" by James_KuKu on [Freesound](https://freesound.org/s/729507/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-opium.flac`: "Poster - C" by James_KuKu on [Freesound](https://freesound.org/s/729512/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-mafia.flac`: "Outer Edge - C" by James_KuKu on [Freesound](https://freesound.org/s/729508/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-clip.flac`: "Chill Blaster - C" by James_KuKu on [Freesound](https://freesound.org/s/729468/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-metro.flac`: "Heartless - C" by James_KuKu on [Freesound](https://freesound.org/s/729491/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-pierre.flac`: "Box - C" by James_KuKu on [Freesound](https://freesound.org/s/729464/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-roar.flac`: "Gucci Gang - C" by James_KuKu on [Freesound](https://freesound.org/s/729490/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-rage.flac`: "Fort Night - C" by James_KuKu on [Freesound](https://freesound.org/s/729484/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-drill.flac`: "Drill 808 bass (JH).wav" by Johnnie_Holiday on [Freesound](https://freesound.org/s/679775/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-ctm.flac`: "JH 808 2 C (1 sec).wav" by Johnnie_Holiday on [Freesound](https://freesound.org/s/679780/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-cuff.flac`: "Cuff 808 [1lovewav]" by 1LOVE on [Freesound](https://freesound.org/s/635285/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-pure.flac`: "JH 808 3 C (2 sec).wav" by Johnnie_Holiday on [Freesound](https://freesound.org/s/679781/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-plugg.flac`: "JH 808 1 C (0.5 sec).wav" by Johnnie_Holiday on [Freesound](https://freesound.org/s/679779/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-tube.flac`: "Drop - C" by James_KuKu on [Freesound](https://freesound.org/s/729480/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-sorrow.flac`: "Sorrow State zay 808.wav" by tkky on [Freesound](https://freesound.org/s/514880/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-sub.flac`: "XXX - C" by James_KuKu on [Freesound](https://freesound.org/s/729532/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-mpc.flac`: "MPC_808_F1.aif" by kbeezy88 on [Freesound](https://freesound.org/s/501761/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `bass-808-sine.flac`: `sdbkit-sub-a.wav` by Kevin B. (Fugue State Audio), Stargate DAW sample pack ([source](https://github.com/stargatedaw/stargate-sample-pack/blob/dbfd6ec52d4ed53b60bdbea5fc6adf295127c027/stargate-sample-pack/fugue-state-audio/drums/kicks/sdbkit-sub-a.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `bass-808-tr8.flac`: `008_808_Bass_Drum_Long_2.wav` by MckAudio, recorded from a Roland TR-8 ([source](https://github.com/MckAudio/MckSamplePacks/blob/5db40e8fe26785c256845a5bb38921b2654a887f/TR8/BD/008_808_Bass_Drum_Long_2.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `bass-808-spin.flac`: "808_dalmation_C.wav" by harrisonlace on [Freesound](https://freesound.org/s/646403/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `choir-shot.flac`: "Choir One-Shot" by majoranman on [Freesound](https://freesound.org/s/240745/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `steel-drum.flac`: `SteelDrum_072__C5_3-2.flac` by Jeff Learman, SteelDrum ([source](https://github.com/sfzinstruments/jlearman.SteelDrum/blob/dc15a36ad69a43b0d240fcbd0cc78fbc61b2b47e/flac/SteelDrum_072__C5_3-2.flac)), [Unlicense](https://unlicense.org/)
* `cinematic-impact.flac`: "Cinematic Impact" by a deleted account on [Freesound](https://freesound.org/s/177242/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `sub-drop.flac`: "Sub Drop Smooth.wav" by newagesoup on [Freesound](https://freesound.org/s/428073/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `downlifter-dark.flac`: `OMI_fx_downlifter_melodic.wav` by Yale Open Music Initiative, Sample Pack Vol. 1 ([source](https://github.com/Yale-OMI/sample-pack-vol-1/blob/9ad3da067dff97aa4bd8588a97ee0419b02c0acc/OMI_FX/OMI_fx_downlifter_melodic.wav)), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `riser-drone.flac`: "Riser" by Rizzard on [Freesound](https://freesound.org/s/561207/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-shaker-rainstick-90.ogg`: "Rainstick Shaker 90bpm Loop" by Robo9418 on [Freesound](https://freesound.org/s/879767/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-djembe-small-88.ogg`: "small-djembe-88bpm-loop.wav" by trubalesk on [Freesound](https://freesound.org/s/651231/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-tambourine-90.ogg`: "Tambourine 2-bars loop 90BPM 44.1kHz" by funkologic on [Freesound](https://freesound.org/s/456131/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-indian-121.ogg`: "Indian Percussion Loop 121 bpm" by stevysound on [Freesound](https://freesound.org/s/429539/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-shaker-song-120.ogg`: "Song7_SHAKER_Fa_3:4_120bpms.wav" by bcnlab on [Freesound](https://freesound.org/s/270737/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-hat-top-128.ogg`: "Hi-Hat Loop 128bpm" by BB_909 on [Freesound](https://freesound.org/s/761490/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-bongo-tumbao-120.ogg`: "120bpm_tumbao_on_bongos_1.flac" by KJose on [Freesound](https://freesound.org/s/610356/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-bongo-martillo-120.ogg`: "bongo_martillo_120bpm_var.flac" by KJose on [Freesound](https://freesound.org/s/610360/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-house-hand-135.ogg`: "135bpm house hand percussion loop" by msx2plus on [Freesound](https://freesound.org/s/678284/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-top-126.ogg`: "Rpeople_126_TOPLOOP_07.wav" by rhythmpeople on [Freesound](https://freesound.org/s/165143/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-djembe-kassa-120.ogg`: "djembe grooves_kassa_120bpm.wav" by mikesh on [Freesound](https://freesound.org/s/427469/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-cowbell-funky-120.ogg`: "120 BPM Funky Cowbell Drummer" by tkky on [Freesound](https://freesound.org/s/868105/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-shaker-122.ogg`: "Shaker 122 bpm.wav" by SeryLis on [Freesound](https://freesound.org/s/276574/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-bongos-109.ogg`: "bongos_109bpm.aif" by uiop on [Freesound](https://freesound.org/s/44706/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-perc-djembe-120.ogg`: "Djembe Loop 11 - 120 BPM.wav" by Ancient.Sounds on [Freesound](https://freesound.org/s/485401/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-keys-sinister-148-cmin.ogg`: "SOS Dark Piano Loop [148bpm] [C Minor]" by deadrobotmusic on [Freesound](https://freesound.org/s/574346/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-rhodes-suspense-70-csharpmin.ogg`: "DSV1_SuspensfulRhodes02_C#_70bpm.wav" by Djeuphoria on [Freesound](https://freesound.org/s/428292/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-rhodes-dream-160.ogg`: "Soft Piano Loop 160BPM" by Orboram on [Freesound](https://freesound.org/s/663687/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-piano-emotional-80-amin.ogg`: "Emotional Piano 005 (Am-80)" by Xinematix on [Freesound](https://freesound.org/s/491285/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-piano-arp-165-ebmin.ogg`: "Trap Melody Loop #5 Ebmin 165 BPM" by holizna on [Freesound](https://freesound.org/s/852268/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-pluck-eerie-140-amin.ogg`: "LCCPTL_140_Synth_Am_ThinPluck.wav" by Loop_Cult on [Freesound](https://freesound.org/s/484645/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-guitar-acoustic-129-fsharpmin.ogg`: "guitar_loop_heatwave_129_F#min.wav" by harrisonlace on [Freesound](https://freesound.org/s/697731/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-guitar-nylon-148-fmin.ogg`: "guitar [fmin 148 bpm].wav" by skratan on [Freesound](https://freesound.org/s/474961/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-pad-cinematic-110-ebmin.ogg`: "Blade runner pads (Free)" by urmom123543 on [Freesound](https://freesound.org/s/521664/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-flute-eastern-130-cmin.ogg`: "Arabic Flute 04 130BPM" by DYEKHO on [Freesound](https://freesound.org/s/713120/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-vox-dark-120-dmin.ogg`: "Drk Vox Loop [120bpm] [D Minor]" by deadrobotmusic on [Freesound](https://freesound.org/s/703686/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-piano-trippy-123-fmin.ogg`: "Dirty Deeds Trippy Piano - 123bpm - Fmin" by nnaudio on [Freesound](https://freesound.org/s/539218/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-piano-ambient-104-dsharp.ogg`: "KTHNXBYE Piano [104bpm Dsharp maj]" by deadrobotmusic on [Freesound](https://freesound.org/s/699085/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-synth-wavey-90.ogg`: "90 bpm wavey loop.wav" by tkky on [Freesound](https://freesound.org/s/527327/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-pluck-nowhere-126.ogg`: "ATM Nowhere 1 (126BPM)" by deleted_user_15018884 on [Freesound](https://freesound.org/s/689911/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-pluck-spooky-110.ogg`: "Spooky Loopy5_110BPM_F_Loop_PSS560.aif" by Crabflag on [Freesound](https://freesound.org/s/559453/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-cowbell-dark-85.ogg`: "Dark cowbell melody loop 85BPM.wav" by h3rb4 on [Freesound](https://freesound.org/s/684852/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-guitar-lowkey-91-emin.ogg`: "Em 91-bpm Low Key Guitar Groove A.wav" by tmog.762 on [Freesound](https://freesound.org/s/277042/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-keys-progression-120.ogg`: "120bpmchodrprogrssion.wav" by deep into perspectives on [Freesound](https://freesound.org/s/411660/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-guitar-jazz-140.ogg`: "Jazz01-140bpm.wav" by FullMetalJedi on [Freesound](https://freesound.org/s/339982/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (from its high-quality preview)
* `loop-guitar-lowkey-b-91-emin.ogg`: "Em 91-bpm Low Key Guitar Groove B.wav" by tmog.762 on [Freesound](https://freesound.org/s/277041/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)
* `vox-ooh-em.flac`: trimmed and filtered "Ooh-aha" by ellenmentor on [Freesound](https://freesound.org/s/419161/), [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) (via [sample.cloud](https://sample.cloud/sounds/ast_01M8Z7Y02RF6T8556K52R7A71S))
* `upright-c4-pp.flac`: edited Upright No. 1 from [VSCO 2 CE](https://github.com/sgossner/VSCO-2-CE/tree/440300901d) by Versilian Studios (CC0-1.0)
* `upright-c5-mf.flac`: edited Upright No. 1 from [VSCO 2 CE](https://github.com/sgossner/VSCO-2-CE/tree/440300901d) by Versilian Studios (CC0-1.0)
<!-- factory-credits:end -->

## Salamander Grand Piano (StinStudio Instruments)

The StinStudio Instruments piano plays recordings from the
[Salamander Grand Piano V3](https://github.com/sfzinstruments/SalamanderGrandPiano) by
Alexander Holm, licensed [CC-BY-3.0](https://creativecommons.org/licenses/by/3.0/). Installers
ship 208 of its recordings, modified: each is cut to 9 seconds with a fade-out (the longest a
note rings in StinStudio) and stored as 16-bit FLAC (see `docs/keys.md`). The in-app download installs
the original files unmodified.
Music made with StinStudio Instruments contains these recordings: credit them as the licence asks.

## StinStudio Instruments instruments downloaded on demand

These are not in the installer; StinStudio downloads them when you ask, unmodified, and plays them
through its own SFZ mappings (`crates/engine/instruments`).

* Wurlitzer EP200, Yamaha CP80 and Hohner Pianet T from
  [Greg Sullivan's E-Pianos](https://github.com/sfzinstruments/GregSullivan.E-Pianos) by Greg
  Sullivan, SFZ mapping by kinwie, licensed [CC-BY-3.0](https://creativecommons.org/licenses/by/3.0/).
  StinStudio's mappings are theirs with the sample folder renamed and the level trimmed. Music made
  with them contains these recordings: credit them as the licence asks.
* Upright Piano, String Section, Solo Violin and Concert Harp from the
  [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE) and the Vibraphone from the
  [Versilian Community Sample Library](https://github.com/sgossner/VCSL), both by Versilian Studios
  LLC, released to the public domain under [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/).
* Hollow Body Guitar (a Gretsch Anniversary) and Jazz Club Guitar (a Höfner Club) from
  [Black And Green Guitars](https://github.com/sfzinstruments/karoryfer.black-and-green-guitars) by
  Karoryfer Samples, recorded by Brian Wood, released to the public domain under
  [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/). StinStudio's mappings follow theirs,
  with one velocity curve across the dynamic layers and each note's level evened out.

## ChordMini chord recognition (downloaded on demand)

"Detect tempo, key and chords" uses the ChordMini "2E1D" chord recognizer by Nghia Phan et al.
(<https://github.com/ptnghia-j/ChordMini>), MIT licence, in the ONNX export published by the
musetric project (<https://huggingface.co/musetric/chordmini-onnx>), also MIT. The model is not
shipped: the app downloads it the first time chords are detected. The export's constant-Q
transform plan (`crates/chords/src/cqt-plan.bin`: a basis and filter computed with librosa, ISC
licence) is built into StinStudio; it is © the musetric contributors under the MIT licence
(<https://github.com/popelenkow/musetric>), whose terms require this notice: permission is granted,
free of charge, to deal in it without restriction, provided the copyright and permission notice
are included; it is provided "as is", without warranty of any kind.

## DeepFilterNet3 (noise removal model)

Bundled unchanged in `app/resources/denoise/`, from [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet) v0.5.6. Used under the MIT License:

Copyright (c) 2021 Hendrik Schröter

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Free plugins bundled in the macOS app

The macOS app ships these free, open-source VST3 plugins, unmodified, in
`StinStudio.app/Contents/Resources/plugins`. They are separate programs by their own authors, each under
its own licence; StinStudio only hosts them. The build downloads each one from the project's own
release page and checks it against the SHA-256 pinned in `scripts/bundled-plugins.json`.

Source code: the complete corresponding source of each plugin is the project's repository at the
exact release tag linked below (GPL-3.0 and AGPL-3.0 section 6: the binaries are accompanied by
this offer of the source at that network location). The licence texts are in those repositories.

* **Dexed** 1.1.1 (`Dexed.vst3`), https://github.com/asb2m10/dexed: licence [GPL-3.0](https://github.com/asb2m10/dexed/blob/v1.1.1/LICENSE), source at tag: <https://github.com/asb2m10/dexed/tree/v1.1.1>.
* **JC303** 0.13.0 (`JC303.vst3`), https://github.com/midilab/jc303: licence [GPL-3.0](https://github.com/midilab/jc303/blob/v0.13.0/LICENSE), source at tag: <https://github.com/midilab/jc303/tree/v0.13.0>.
* **OB-Xf** 1.0.3 (`OB-Xf.vst3`), https://surge-synth-team.org/ob-xf/: licence [GPL-3.0](https://github.com/surge-synthesizer/OB-Xf/blob/v1.0.3/LICENSE), source at tag: <https://github.com/surge-synthesizer/OB-Xf/tree/v1.0.3>.
* **sfizz** 1.2.3 (`sfizz.vst3`), https://sfztools.github.io/sfizz/: licence [BSD-2-Clause](https://github.com/sfztools/sfizz-ui/blob/1.2.3/LICENSE), source at tag: <https://github.com/sfztools/sfizz-ui/tree/1.2.3>.
* **Fire** 2.0.0 (`Fire.vst3`), https://github.com/jerryuhoo/Fire: licence [AGPL-3.0](https://github.com/jerryuhoo/Fire/blob/v2.0.0/LICENSE.md), source at tag: <https://github.com/jerryuhoo/Fire/tree/v2.0.0>.
* **Filt-R** 1.3.0 (`FILT-R.vst3`), https://github.com/tiagolr/filtr: licence [AGPL-3.0](https://github.com/tiagolr/filtr/blob/v1.3.0/LICENSE), source at tag: <https://github.com/tiagolr/filtr/tree/v1.3.0>.
* **Gate-12** 1.3.3 (`GATE-12.vst3`), https://github.com/tiagolr/gate12: licence [GPL-3.0](https://github.com/tiagolr/gate12/blob/v1.3.3/LICENSE), source at tag: <https://github.com/tiagolr/gate12/tree/v1.3.3>.
* **Time-12** 1.2.3 (`TIME-12.vst3`), https://github.com/tiagolr/time12: licence [GPL-3.0](https://github.com/tiagolr/time12/blob/v1.2.3/LICENSE), source at tag: <https://github.com/tiagolr/time12/tree/v1.2.3>.
* **ZL Equalizer 2** 1.4.2 (`ZL Equalizer 2.vst3`), https://zl-audio.github.io/plugins/zlequalizer2/: licence [AGPL-3.0 (logos excluded)](https://github.com/ZL-Audio/ZLEqualizer/blob/1.4.2/LICENSE.md), source at tag: <https://github.com/ZL-Audio/ZLEqualizer/tree/1.4.2>.
* **ZL Compressor** 0.6.0 (`ZL Compressor.vst3`), https://github.com/ZL-Audio/ZLCompressor: licence [AGPL-3.0](https://github.com/ZL-Audio/ZLCompressor/blob/0.6.0/LICENSE.md), source at tag: <https://github.com/ZL-Audio/ZLCompressor/tree/0.6.0>.
* **ZL Limiter** 0.1.0 (`ZL Limiter.vst3`), https://zl-audio.github.io/plugins/zllimiter/: licence [AGPL-3.0](https://github.com/ZL-Audio/ZLLimiter/blob/0.1.0/LICENSE.md), source at tag: <https://github.com/ZL-Audio/ZLLimiter/tree/0.1.0>.
* **ZL Splitter** 0.4.0 (`ZL Splitter.vst3`), https://zl-audio.github.io/plugins/zlsplitter/: licence [AGPL-3.0](https://github.com/ZL-Audio/ZLSplitter/blob/0.4.0/LICENSE.md), source at tag: <https://github.com/ZL-Audio/ZLSplitter/tree/0.4.0>.
* **Dragonfly Reverb** 3.2.10 (`DragonflyHallReverb.vst3`, `DragonflyRoomReverb.vst3`, `DragonflyPlateReverb.vst3`, `DragonflyEarlyReflections.vst3`), https://michaelwillis.github.io/dragonfly-reverb/: licence [GPL-3.0](https://github.com/michaelwillis/dragonfly-reverb/blob/3.2.10/LICENSE), source at tag: <https://github.com/michaelwillis/dragonfly-reverb/tree/3.2.10>.
* **CHOW Tape Model** 2.11.4 (`CHOWTapeModel.vst3`), https://chowdsp.com/products.html: licence [GPL-3.0](https://github.com/jatinchowdhury18/AnalogTapeModel/blob/v2.11.4/LICENSE), source at tag: <https://github.com/jatinchowdhury18/AnalogTapeModel/tree/v2.11.4>.
* **master_me** 1.3.1 (`master_me.vst3`), https://github.com/trummerschlunk/master_me: licence [GPL-3.0](https://github.com/trummerschlunk/master_me/blob/1.3.1/LICENSE), source at tag: <https://github.com/trummerschlunk/master_me/tree/1.3.1>.
* **Dusk Multi-Comp** 1.3.11 (`Multi-Comp.vst3`), https://github.com/dusk-audio/dusk-audio-plugins: licence [GPL-3.0](https://github.com/dusk-audio/dusk-audio-plugins/blob/multi-comp-v1.3.11/LICENSE), source at tag: <https://github.com/dusk-audio/dusk-audio-plugins/tree/multi-comp-v1.3.11>.
* **Dusk Spectrum Analyzer** 1.0.2 (`Spectrum Analyzer.vst3`), https://github.com/dusk-audio/dusk-audio-plugins: licence [GPL-3.0](https://github.com/dusk-audio/dusk-audio-plugins/blob/spectrum-analyzer-v1.0.2/LICENSE), source at tag: <https://github.com/dusk-audio/dusk-audio-plugins/tree/spectrum-analyzer-v1.0.2>.
* **Surge XT** 1.4.0 (`Surge XT.vst3`, `Surge XT Effects.vst3`, factory patches and wavetables in `Surge XT Data`), https://surge-synthesizer.github.io: licence [GPL-3.0](https://github.com/surge-synthesizer/surge/blob/v1.4.0/LICENSE), source at tag: <https://github.com/surge-synthesizer/surge/tree/v1.4.0>.
* **Vaporizer2** 3.5.0 (`Vaporizer2/VASTvaporizer2.vst3`, factory presets, wavetables and noises beside it), https://www.vast-dynamics.com: licence [GPL-3.0](https://github.com/VASTDynamics/Vaporizer2/blob/v3.5.0/LICENSE), source at tag: <https://github.com/VASTDynamics/Vaporizer2/tree/v3.5.0>.
* **Cardinal** 26.02 (`Cardinal.vst3`, `CardinalSynth.vst3`, `CardinalFX.vst3`), https://cardinal.kx.studio: licence [GPL-3.0-or-later](https://github.com/DISTRHO/Cardinal/blob/26.02/LICENSE), source at tag: <https://github.com/DISTRHO/Cardinal/tree/26.02>. Some module panels carry their own artwork licences, listed in its [docs/LICENSES.md](https://github.com/DISTRHO/Cardinal/blob/26.02/docs/LICENSES.md).

ZL Audio's logos are excluded from the AGPL-3.0 grant of ZL Equalizer 2 (see its licence).
OB-Xf is bundled without the installer's separate factory patches and themes package.
Cardinal's module resources, which its installer puts in /Library/Application Support/Cardinal, are
copied unmodified into each Cardinal bundle's Contents/Resources (where Cardinal looks first), and the
bundles are then signed again ad hoc; the plugin code itself is unchanged.

## Basic Pitch (note finding model)

Built into the app unchanged as `crates/notes/model/basic-pitch.onnx`, from [Basic Pitch](https://github.com/spotify/basic-pitch) by Spotify (Bittner et al., ICASSP 2022). `crates/notes/src/lib.rs` is a Rust port of its `inference.py` and `note_creation.py`. Used under the Apache License 2.0 (`crates/notes/model/LICENSE`). Its notice:

Basic Pitch
Copyright 2022 Spotify AB

This product includes software developed at
Spotify AB (http://www.spotify.com/).

This product includes software from Librosa (ISC).
* Copyright (C) 2013--2017, librosa development team.

This product includes software from mir_eval (MIT)
* Copyright (C) 2014 Colin Raffel

This product includes software from numpy (BSD)
* Copyright (C) 2005-2022, NumPy Developers.

This product includes software from pretty-midi (MIT)
* Copyright (C) 2014 Colin Raffel

This product includes software from resampy (ISC)
* Copyright (C) 2016, Brian McFee

This product includes software from scipy (BSD)
* Copyright (C) 2001-2002 Enthought, Inc. 2003-2022, SciPy Developers

This product includes software from tensorflow (Apache 2.0)
* Copyright (C) 2019 Google, LLC <packages@tensorflow.org>

The tests for `basic-pitch` include audio files from the
Vocadito dataset liscened under Creative Commons
Attribution 4.0 International. The dataset can be found at:
https://zenodo.org/record/5578807#.YnRm5vPMKDU
