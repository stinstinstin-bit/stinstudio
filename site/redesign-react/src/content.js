// Page copy and screenshot annotations. Regions are percentages of each image
// (x, y, w, h), measured on the committed captures in public/media.

export const repo = 'https://github.com/stinstinstin-bit/stinstudio'
export const docs = 'https://stinstinstin-bit.github.io/stinstudio/docs/'
export const download = repo + '/releases/latest'

// The hero: one window, labelled by area.
export const overview = [
  {title: 'Browser', text: 'Patterns, audio and the sample library.', x: 0, y: 9, w: 16.6, h: 49.5, pin: [1.6, 13.5]},
  {title: 'Playlist', text: 'The song timeline.', x: 17.4, y: 9, w: 82.4, h: 49.5, pin: [52, 50]},
  {title: 'Mixer', text: 'Faders, meters and routing.', x: 0, y: 59, w: 74.8, h: 41, pin: [30, 62.5]},
  {title: 'Effects', text: 'The selected insert’s effects.', x: 74.8, y: 61.5, w: 25.2, h: 38.5, pin: [78, 89]},
  {title: 'Transport & tempo', text: 'Play, record and BPM.', x: 17, y: 0, w: 33.5, h: 4.8, pin: [25, 6.2]},
]

export const workflow = [
  {
    id: 'compose',
    step: 'Compose',
    title: 'Write chords and melodies in the Piano Roll',
    lead: 'Draw notes on a grid, keep them in key with a scale guide, and shape each note’s velocity underneath.',
    how: 'Press F7, or right-click a channel → Piano roll',
    guide: 'patterns.html#piano-roll',
    src: 'media/piano-roll.png',
    gif: 'media/piano-roll.gif',
    alt: 'Piano Roll with a four-bar chord progression and melody in D sharp minor',
    spots: [
      {title: 'Note grid', text: 'Each block is a note, labelled with its pitch. Drag to move, pull the end to lengthen.', x: 3.8, y: 24, w: 94.4, h: 61},
      {title: 'Editing tools', text: 'Draw, paint, erase, select and slice notes.', x: 0.6, y: 12.6, w: 12.8, h: 5.2},
      {title: 'Snap and scale', text: 'Pick a key; the rows of its notes stay highlighted, so it is hard to play a wrong note.', x: 17.9, y: 12.6, w: 17.5, h: 5.2},
      {title: 'Velocity, pan and fine pitch', text: 'One stem per note. Drag it to play softer or louder.', x: 0, y: 87.5, w: 98.4, h: 12},
      {title: 'Vocal reference', text: 'Use this melody to tune a recorded vocal.', x: 76, y: 12.6, w: 9, h: 5.2, ai: 'reference-tuning'},
    ],
  },
  {
    id: 'beatmaking',
    step: 'Beat',
    title: 'Program drums in the Channel Rack',
    lead: 'One row per sound, one button per step. If you have used FL Studio, you already know how it works.',
    how: 'Press F6',
    guide: 'patterns.html',
    src: 'media/channel-rack.png',
    gif: 'media/channel-rack.gif',
    alt: 'Channel Rack with kick, claps, snare and hats programmed over four bars',
    maxWidth: 1180,
    spots: [
      {title: 'Step sequencer', text: 'Click a step to place a hit. Bright steps play.', x: 23.6, y: 7.4, w: 73.8, h: 57.5},
      {title: 'Channels', text: 'Each row is a sound: mute light, volume and pan knobs, mixer insert.', x: 0.8, y: 7.4, w: 22.4, h: 88},
      {title: 'Melodic rows', text: 'Instruments show their Piano Roll notes in miniature.', x: 23.6, y: 66, w: 73.8, h: 20.5},
      {title: 'Length and swing', text: 'Set the pattern length and push every other step for groove.', x: 34.5, y: 1.2, w: 18.5, h: 5.6},
    ],
  },
  {
    id: 'record',
    step: 'Record',
    title: 'Record several takes, keep the best parts',
    lead: 'Loop a section and sing or play it a few times. Every pass is kept; you build one comp by dragging across the takes.',
    how: 'Right-click a track → Record into this track, then press R',
    guide: 'record.html#comp',
    src: 'media/comping-native.png',
    gif: 'media/comping-native.gif',
    alt: 'A vocal comp built from three takes, with the chosen range of each take highlighted',
    spots: [
      {title: 'The comp', text: 'What you hear. T1, T2 and T3 show which take each part comes from.', x: 19.4, y: 15.5, w: 76.6, h: 34},
      {title: 'Take lanes', text: 'Every recorded pass. Drag across a take to use that part.', x: 19.4, y: 50, w: 76.6, h: 30},
      {title: 'Take list', text: 'How much of each take made it in. Play one on its own.', x: 1.8, y: 50, w: 17.4, h: 30},
    ],
  },
  {
    id: 'arrange',
    step: 'Arrange',
    title: 'Build the song in the Playlist',
    lead: 'Place patterns, audio and automation on one timeline. Cut, trim, copy and loop until the song has a shape.',
    how: 'Always open · F5 brings it to the front',
    guide: 'arrangement.html',
    src: 'media/arrangement-playlist.png',
    alt: 'Playlist of Midnight Groove with vocal, pad, bell and cymbal clips',
    spots: [
      {title: 'Clips on the timeline', text: 'Audio and patterns side by side. Drag to move, pull an edge to trim.', x: 33.2, y: 25.6, w: 66.6, h: 73.5},
      {title: 'Browser', text: 'Drag a pattern, recording or sample onto a track.', x: 0, y: 15.4, w: 16.6, h: 84.2},
      {title: 'Tracks', text: 'Name, mute and the mixer insert each track plays through.', x: 17.4, y: 25.6, w: 15.8, h: 73.5},
      {title: 'Tools and snap', text: 'Draw, paint, erase, mute, slip, cut and select; snap to the grid.', x: 17.4, y: 15.4, w: 30.8, h: 6, pin: [40, 23]},
      {title: 'Transport', text: 'Pattern or Song mode, play, stop, record and tempo. TAP sets it by ear.', x: 17, y: 0, w: 33.5, h: 8, pin: [33, 9.5]},
    ],
  },
  {
    id: 'mix',
    step: 'Mix',
    title: 'Balance and route in the Mixer',
    lead: 'Give every sound its own fader and effects, send groups to a bus, and watch the meters while the song plays.',
    how: 'Press F9',
    guide: 'mix.html',
    src: 'media/mixer-native.png',
    gif: 'media/mixer-native.gif',
    alt: 'Mixer during playback with meters, send cables and the vocal insert’s effects',
    spots: [
      {title: 'Channel strips', text: 'Fader, level meter, pan and stereo width for each insert.', x: 0.4, y: 4.5, w: 67.6, h: 70},
      {title: 'Send cables', text: 'Which insert feeds which. Drag a cable up or down to change how much is sent.', x: 0.4, y: 77, w: 67.6, h: 18},
      {title: 'Effects chain', text: 'The selected insert’s effects, top to bottom, each with its own mix knob.', x: 68.3, y: 4.5, w: 31.3, h: 40},
    ],
  },
]

export const plugins = [
  ['Synthesizer', 'synth', 'Wavetable synth'],
  ['Hybrid', 'hybrid', 'Samples and synthesis, layered'],
  ['Sampler', 'sampler', 'Play, edit and slice samples'],
  ['Bloom', 'bloom', 'Granular textures'],
  ['Parametric EQ', 'eq', 'Static and dynamic EQ'],
  ['Pump', 'pump', 'Rhythmic ducking'],
  ['Patina', 'patina', 'Tape and vinyl character'],
  ['Reverb', 'reverb', 'Rooms, plates and halls'],
  ['Master', 'master', 'Song-aware mastering'],
]

export const inventory = [
  ['304', 'Samples', 'Drums, 808s, percussion and one-shots'],
  ['35', 'Loops', 'Melodic and percussion, tempo-labelled'],
  ['284', 'Presets', '70 synth patches, 214 effect presets'],
  ['5', 'Instruments', 'Synth, Sampler, Instruments, Music Box, Hybrid'],
  ['25', 'Effects', 'Mixing, creative and mastering'],
]
