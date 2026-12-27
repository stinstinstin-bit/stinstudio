# StinStudio user guide

The guide uses static HTML and CSS with optional JavaScript, published as part of the existing GitHub Pages site.
Run `python3 -m http.server 8000 --directory site` from the repository root and open
`http://localhost:8000/docs/` to preview the landing-page link and guide together.

To serve the guide separately, use `site/docs` as the static root. It needs no build step,
dependencies, or absolute asset paths. On Vercel, use the Other framework preset and
select `site/docs` as the project root.

## Screenshots

- `overview.webp` shows the starting sketch in browser development mode at 1600x900, with
  the Mixer docked below and the Tempo lane hidden (its default).
- `mixer.webp` shows the Mix view in browser development mode with the demo project, Normal
  track width, **EQ on tracks** switched on and three strip EQs set on the graph.
- `rack.webp` shows the first-song drum pattern entered through StinStudio’s Channel Rack
  in browser development mode at `aa7215f`.
- `roll.webp` and `export.webp` show the actual StinStudio frontend with the built-in
  OBSIDIAN 2093 demo, captured using the repository's browser development mode at
  `aa7215f`. Development mode uses the browser mock backend.
- `playlist-tempo-meter.webp` shows the Playlist in browser development mode at `cb4fb9f`.
  The time signatures and tempo points were added through the ruler and Tempo lane menus.

- `nebula.webp` shows Nebula at 1366x768 in browser development mode with the Night Tram demo,
  the Velvet bass channel selected and the query “warm soft keys without bells”. The map and
  the measurements come from `ui/src/data/nebula.json` (`node scripts/nebula-data.mjs`).

Effects, instruments, library sounds, and recording steps use captures of the StinStudio
frontend at `a672f09` in browser development mode. The demo inputs, plugin values,
and meters shown in these captures illustrate the controls.

Keep screenshots in `images/`. Update the dimensions, alt text, pin coordinates,
and numbered instructions when replacing a screenshot. Coordinates are percentages
of the image width and height. Use `data-pin-side="below"` near the top edge so the
marker points up toward the control.

The first-song pattern uses MP3 copies of the included Kick, Clap and Hat sounds from
`crates/engine/library`. See the repository’s `THIRD_PARTY_NOTICES.md` for sample credits.

The two Delay listening clips illustrate a dry hit and timed repeats. They come from
the bundled `rimshot-808.flac` with an offline echo applied to the second clip.

## Icons

After installing the UI dependencies, run `node scripts/build-doc-icons.mjs` to
refresh the sprite from the app’s effect art and Channel Rack icons. The sampled
instrument thumbnails come from `ui/src/art/keys`. Two Channel Rack glyphs come from
[Font Awesome Free](https://fontawesome.com/license/free) under CC BY 4.0.

## Workflow media

Setup, project preferences, and the production walkthrough captures use the
StinStudio frontend in browser development mode. This mode simulates device and
analysis results. Its controls match the app, but audio input, plugin
processing, model output, and device measurements in captures are illustrative.
Motion examples require a play action and have a static poster or nearby
annotated frames. Keep a text walkthrough available beside the recording.

The vocal pitch video shows a manual D4 to D♯4 note edit in the browser frontend.
Its separate listening example uses the StinStudio 0.9.35 Linux CLI with
`tune-file --yin` on a synthetic three-note take and reference (A3, C4, D4).
The input take was roughly 47 cents sharp and the rendered pitches landed
within 1 cent of the intended notes.

## Navigation

When adding or renaming a guide, update `scripts/update-doc-navigation.py` and run
`python3 scripts/update-doc-navigation.py` to refresh the static sidebars and sitemap.
GitHub Pages adds the production canonical URLs to the
assembled guide before generating its sitemap. Source HTML and local previews are unchanged.
