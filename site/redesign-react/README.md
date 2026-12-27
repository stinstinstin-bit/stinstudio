# StinStudio website preview

React + Vite + Tailwind CSS 4. Button, Toggle, Toggle Group and Carousel come from the shadcn/ui registry; the carousel uses Embla.

Run `npm ci`, then `npm run dev` or `npm run build`.

- `src/content.js` holds the page copy and the screenshot annotations. Each annotated region is a percentage box (`x`, `y`, `w`, `h`) on the committed capture in `public/media`; re-measure it when a capture is replaced.
- `src/Annotated.jsx` draws a screenshot with numbered regions and a legend. While it is on screen a spotlight steps through the regions; hovering pauses it, clicking takes over, and reduced-motion users get a static legend.
- `src/AISection.jsx` lists every AI tool with the menu path that opens it in the app.

Original raster dimensions are recorded in `src/sizes.json`. This is a redesign preview, not a change to the live website.
