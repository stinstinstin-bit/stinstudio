// Two stroke colours, transparent background. Static paths only, shared by every FxTile.
import type { FxKind } from '../api/types';

function mark(ink: string, light: string, main: string, accent: string) {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path stroke="${ink}" d="${main}"/><path stroke="${light}" d="${accent}"/></svg>`;
}

export const FX_ART: Record<FxKind, string> = {
  comp: mark('#ff894e', '#ffd69e', 'M12 2v6 M8 5l4 4 4-4 M12 22v-6 M8 19l4-4 4 4', 'M3 9v6 M7 12h10 M21 9v6'),
  gate: mark('#ffa755', '#ffdf98', 'M3 18h5V6h8v12h5', 'M3 11h1 M20 11h1'),
  pump: mark('#ff784f', '#ffcea3', 'M3 5v14C9 19 6 6 12 6v13c6 0 3-13 9-13', 'M3 3h4 M12 3h4'),
  multiband: mark('#ff9753', '#ffe4ac', 'M5 19v-7 M12 19V7 M19 19v-5', 'M3 8h4 M10 3h4 M17 10h4'),
  limit: mark('#ff536e', '#ffc49e', 'M2 19h2L7 9h3l3 10 3-10h3l3 10', 'M3 5h18'),
  master: mark('#f7ab37', '#fff1aa', 'M3 18V9l5 4 4-9 4 9 5-4v9Z', 'M5 21h14'),
  fet: mark('#ff8c59', '#ffdfab', 'M2 17a10 10 0 0 1 20 0 M5 17h14', 'M12 17l5-8 M6 12l1 1 M11 8v1'),
  eq: mark('#ffba37', '#fff0a1', 'M2 17h3c4 0 3-11 7-11s3 11 7 11h3', 'M3 21h18 M10 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0'),
  filter: mark('#ffac50', '#ffe199', 'M2 8h7q5-6 7 2l4 10', 'M3 13v6 M8 13v6 M13 16v3'),
  sat: mark('#ff586e', '#ffb68f', 'M2 12c2 0 1-7 5-7h1c5 0 3 14 8 14h1c4 0 3-7 5-7', 'M3 19h5 M16 5h5'),
  patina: mark('#ea985f', '#ffdb91', 'M3 14a9 9 0 1 1 18 0v5H3z', 'M8 11a1 1 0 1 0 .1 0 M16 11a1 1 0 1 0 .1 0 M9 16h6'),
  reverb: mark('#439cff', '#86e4ff', 'M3 9v6 M7.5 5v14 M12 3v18', 'M16.5 6v12 M21 9v6'),
  delay: mark('#49c3b0', '#99efce', 'M15 12a6 6 0 1 1-12 0 6 6 0 1 1 12 0 M9 9v3l2 1', 'M16 5a8 8 0 0 1 0 14 M20 3q5 9 0 18'),
  half: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" aria-hidden="true"><path fill="#a2da60" d="M12 2a10 10 0 0 0 0 20Z"/><path fill="#e3fcab" d="M12 2a10 10 0 0 1 0 20v-2.5a7.5 7.5 0 0 0 0-15Z"/></svg>',
  warp: mark('#27c7bd', '#91ffea', 'M2 13h4l3-9 5 16 3-8h5', 'M3 7V3h3 M18 21h3v-4'),
  bloom: mark('#f478b8', '#ffc5df', 'M12 12C-1 7 8-2 12 9c4-11 13-2 0 3C25 17 16 26 12 15 8 26-1 17 12 12Z', 'M4 12h2 M18 12h2'),
  forge: mark('#ff6b3d', '#ffc29a', 'M4 18h16 M6 18l3-9h6l3 9 M12 9V4', 'M9 13h6'),
  expanse: mark('#5fa8ff', '#bfe0ff', 'M3 12c3-6 6-6 9 0s6 6 9 0', 'M3 17c3-4 6-4 9 0s6 4 9 0'),
  lens: mark('#9fb4d0', '#e4ecf6', 'M12 4a8 8 0 1 0 0.01 0', 'M12 8a4 4 0 1 0 0.01 0'),
  contour: mark('#46c98a', '#b8f5d4', 'M3 18l4-12 4 12 4-12 4 12', 'M3 21h18'),
  carve: mark('#5aa9ff', '#c7e2ff', 'M3 14c3 0 4-6 6-6s3 8 6 8 3-4 6-4', 'M3 21h18'),
  crest: mark('#ffb347', '#ffe2b8', 'M3 18l5-9 4 5 3-9 6 13', 'M3 6h18'),
  grip: mark('#ff5c86', '#ffc2d2', 'M4 18c4 0 5-12 8-12s4 6 8 6', 'M4 21h16 M4 3v15'),
  build: mark('#ff9f43', '#ffe08a', 'M3 20c7 0 11-5 14-15 M14 5h3v3', 'M21 3v18'),
  chorus: mark('#589aff', '#a2e8ff', 'M2 9q5-7 10 0t10 0', 'M2 15q5-7 10 0t10 0'),
  phaser: mark('#ac82ff', '#e1caff', 'M2 12C6-6 18 30 22 12', 'M2 12C6 30 18-6 22 12'),
  tune: mark('#f2549c', '#ffc2e4', 'M3 18h6v-6h6V6h6', 'M3 13q5 0 5-5t6-5'),
  voice: mark('#c77af5', '#f1cbff', 'M6 5a3 3 0 0 1 6 0v5a3 3 0 0 1-6 0Z M2 11q1 6 7 6t7-6 M9 17v4', 'M19 3v6 M16 6h6'),
  vocoder: mark('#59acff', '#c4a4ff', 'M3 9v6 M7.5 5v14 M12 8v8 M16.5 3v18 M21 7v10', 'M3 12h18'),
  deess: mark('#38c8e8', '#a4f2ff', 'M17 5C9-2 1 8 12 12s3 14-5 7', 'M3 12h18'),
  rider: mark('#f9b74e', '#fff2b0', 'M3 5v14 M21 8v8 M8 9v6 M16 6v12', 'M12 2v20 M9 9h6v5H9Z'),
  denoise: mark('#619ef5', '#a5dcff', 'M2 12h2l2-5 3 10 3-10 2 5h8', 'M16 5h5 M16 19h5'),
  stereo: mark('#d97bbe', '#fdc4e6', 'M15 12a6.5 6.5 0 1 1-13 0 6.5 6.5 0 1 1 13 0', 'M22 12a6.5 6.5 0 1 1-13 0 6.5 6.5 0 1 1 13 0'),
  analyzer: mark('#73acfb', '#c6dcff', 'M2 15l4-6 3 4 5-9 3 10 4-4', 'M3 20h18'),
  grove: mark('#7cc75a', '#d8f5c4', 'M12 21V11 M12 11c-4 0-7-3-7-7 4 0 7 3 7 7z', 'M12 14c3 0 6-2 6-6-3 0-6 2-6 6z M7 21h10'),
  gyre: mark('#4cc4d6', '#c2f2f8', 'M3 12c2-5 4-5 6 0s4 5 6 0 4-5 6 0', 'M12 3a9 9 0 1 0 0.01 0'),
  lyric: mark('#ff6fa8', '#ffd0e3', 'M9 3a3 3 0 0 1 6 0v7a3 3 0 0 1-6 0z', 'M5 10a7 7 0 0 0 14 0 M12 17v4'),
  keystone: mark('#9b7bff', '#dccfff', 'M4 18h16 M6 18V9l6-5 6 5v9', 'M10 18v-5h4v5'),
  chords: mark('#50cd95', '#acffcc', 'M3 5h18v14H3Z M9 5v14 M15 5v14', 'M7 5v7 M13 5v7'),
  plugin: mark('#a686f7', '#ddcaff', 'M5 9h14v3a7 7 0 0 1-14 0Z M12 19v3', 'M8 3v6 M16 3v6'),
};
