# Field notes / learn by ear
Optional English-language production lessons, reached from the guided-start sidebar or Compass → Learn. Existing guided lessons remain available.
- Six original illustrated lessons: gain staging and clipping, frequency masking, low-level monitoring, kick-triggered sidechain ducking, mono compatibility, and effect sample-rate reduction automation.
- Each A/B is a 3.2-second original synthetic test signal, not a commercial recording or a render of the active song. Timbral tests target matched RMS; monitoring and mono intentionally preserve level differences. Peak is capped at 0.22 FS (about -13.15 dBFS); physical listening level remains the listener's responsibility.
- Separate WebAudio player, explicit user click only; one source at a time; playback/recording/monitoring blocks audition; stop on close, switching lessons, hidden document, or transport activity. No project or user media changes. Native physical output not tested.
- Original signal illustrations, existing brand logo and cutout fonts, edition color tokens, focus trap, title/ARIA labels, visible active states, responsive layout. Actual White Label and Black Wax screenshots inspected, along with compact and narrow view.
- Corrected a pre-existing synchronous Compass Learn data load that caused a Solid owned-scope write, by moving it to onMount.
- TypeScript passed; 19 targeted checks passed; all 3 Chromium journeys passed (all six A/B playback states, Stop, Escape and project identity, both entry points, narrow layout). First unrestricted full suite had one MIDI-learn timeout (3633/3634), then all 30 MIDI tests passed alone, and bounded full suite passed 3634/3634 across 354 files. No native app build, install, merge to main or public release. Exact 0.9.68 beta/archive remains unchanged.
- English lesson content is intentionally scoped for the first edition; full translation and native audio listening check remain before shipping as a new release.

## Producer playbook expansion (Dec 29)
- 16 original listening studies, four chapters: mix foundations, drums & bass, sound design, arrangement & space. All optional; search by technique, genre terms, artist or producer name; no onboarding gate or changes to song state. Each includes an illustrated A/B comparison and a practical task. The 10 added topics are groove/swing, original sample slicing, cutoff sweeps, bass harmonics, portamento, dub echo, parallel compression, stereo layering, arrangement rests and amplitude envelope shaping.
- A/B clips are short synthesized demonstrations, not tracks, remakes, artist presets, or recordings. Both sides of each new timbral exercise share a conservative RMS target calculated from both sides’ crest factors under the 0.22 FS peak limit. The older intentional level/cancellation cases remain unchanged. No external music, artist voices, artwork, or lyrics incorporated.
- The references are historical/educational context, **not endorsements, affiliation, preset recipes or claims that any named person uses stinstudio**. All lesson prose is original. The source interviews and creator demonstrations are separately identified below so the techniques can be checked. No third-party audio was fetched. Some references describe broader workflow rather than precisely the synthetic exercise; labeled accordingly.

### Source reading / viewing list
- 2hollis effect sweep: Supplied reference https://www.instagram.com/reel/DhEpbMzRLE5/ (producer.space reel, secondary source; no song audio incorporated).
- Bonobo, on manually controlling drum push and pull: https://www.ableton.com/en/blog/bonobo-path-to-migration/ ; general Dilla-inspired timing tutorial https://www.ableton.com/en/blog/humanize-your-drums/ .
- Flying Lotus, on quicker sample chopping in a BBC interview: https://www.ableton.com/en/blog/flying-lotus-ableton-live/ .
- Disclosure / Guy Lawrence, original Plugin Boutique studio demonstration, automated filter sweeps at 20:00: https://www.youtube.com/watch?v=RmiojK5gvVE ; chapter list https://www.beatportal.com/videos/199128-https-www-youtube-com-watch-v-rmiojk5gvve .
- Flava D, bass wave shaping/saturation and low-end balance: https://www.ableton.com/es/blog/flava-d-evolution-of-a-producer-interview/ ; bass design tutorials https://www.ableton.com/en/blog/808-bass-tutorials-creation-mix/ .
- Kenny Beats, broader 808 context: https://www.ableton.com/fr/blog/kenny-beats-connecting-dots/ . Glide exercise is a generic portamento study, not attributed to his specific technique.
- Seekersinternational, arrangement and delay sends: https://www.ableton.com/en/blog/seekersinternational-dub-soundsystem-abstractionists/ ; El Choop/Pizza Hotline, echo and feedback: https://www.ableton.com/en/blog/designing-dub-chords-in-ableton-live-with-el-chooppizza-hotline/ .
- Rudimental, parallel clean and compressed layers: https://musictech.com/features/rudimental-interview-the-electronic-music-experimentalists/ .
- Austen Jux-Chandler, vocal takes and arrangement: https://musictech.com/features/interviews/austen-jux-chandler-producer-kali-uchis-adele-wolf-alice/ .
- Bored Lord, club arrangement choices: https://www.ableton.com/en/blog/bored-lord-rhythmatic-movement-in-unison-with-others/ .
- Envelope lesson is general synthesis instruction, not attributed to an artist.

### Expansion acceptance
- Verified TypeScript, 25 targeted DSP and hover-help tests, three Chromium journeys (all 16 A/B examples, stop, optional entry paths, search by artist/technique/genre, dark/compact, no project changes). Inspected actual screenshots in light and dark editions and narrow layout. Final complete bounded UI test run: 354/354 files, 3645/3645 tests; first run discovered one additional hover-help gap on search input, corrected without changing the test. Logs: target/playbook-final-ui.log and target/playbook-e2e.log.
- No native build, native physical audio assessment, app installation, merge into main or release. Existing 0.9.68 early access package remains unchanged. The feature is isolated for later integration and native verification.
