import React, {useState} from 'react'
import {ArrowUpRight, Copy, Check, MousePointerClick, Undo2, HardDrive} from 'lucide-react'
import {Annotated} from './Annotated'
import {RealStemDemo, RealAnalysis, RealMidi} from './RealAIDemos'
import {AITimeline} from './AITimeline'
import {docs} from './content'

const groups = [
  {
    id: 'ai-understand', name: 'Understand', color: '#7fd6b8',
    title: 'Find the tempo, key and chords of any recording',
    tools: [
      {id: 'tempo-key', name: 'Tempo & key', where: 'Right-click a clip → Detect tempo, key and chords…',
        text: 'Drop in a loop or a song and get its BPM and key. Set tempo matches your project to it.'},
      {id: 'chords', name: 'Chord detection', where: 'Same dialog → Send to piano roll',
        text: 'See the chord progression as a strip. Drag across chords to write them into a pattern for your own instrument.'},
    ],
    guide: 'audio-analysis.html',
  },
  {
    id: 'ai-extract', name: 'Take apart', color: '#8fb8f0',
    title: 'Pull a song apart into stems and notes',
    tools: [
      {id: 'stems', name: 'Stem separation', where: 'Right-click a clip → Extract stems…',
        text: 'Split a mixed track into drums, bass, vocals and the rest, each on its own track at the same beat. Remix it, sample the drums or practise over the instrumental.'},
      {id: 'audio-midi', name: 'Audio to MIDI', where: 'Right-click a clip → Convert to MIDI…',
        text: 'Sing or whistle a melody and get it as notes in the Piano Roll, ready for any instrument.'},
      {id: 'similar-samples', name: 'Similar samples', where: 'Browser → right-click a sample → Find similar',
        text: 'Find kicks, snares or loops that sound like the one you have, not just ones with a similar file name.'},
    ],
    guide: 'audio-analysis.html#stems',
  },
  {
    id: 'ai-correct', name: 'Fix a vocal', color: '#f2a0b4',
    title: 'Fix an off-key note without losing the performance',
    tools: [
      {id: 'pitch-edit', name: 'Pitch editing', where: 'Right-click a vocal clip → Edit pitch…',
        text: 'Every sung note becomes a block you can drag to the right pitch. Timing, breath and vibrato stay as sung.'},
      {id: 'reference-tuning', name: 'Tune to a reference', where: 'Piano Roll → select a melody → Vocal reference',
        text: 'Write the melody you meant to sing; the vocal follows it while keeping its own timing.'},
    ],
    guide: 'vocal-production.html',
  },
  {
    id: 'ai-polish', name: 'Mix & master', color: '#b8e3a5',
    title: 'Get an editable starting point for the mix and master',
    tools: [
      {id: 'masking', name: 'Mix assistant', where: 'Mixer → click the amber badge on a strip',
        text: 'Spots two sounds fighting over the same frequencies, such as an 808 covering the kick, and adds an EQ dip that only moves when the kick plays.'},
      {id: 'auto-vocal', name: 'Auto vocal', where: 'Right-click a vocal clip → Auto vocal',
        text: 'Listens to the take and sets up leveling, compression, de-essing, tuning in the song’s key, a little reverb and a limiter on its own insert.'},
      {id: 'smart-master', name: 'Smart Master', where: 'Master insert → add Master',
        text: 'Pick a loudness target such as Streaming −14. Master measures the whole song and sets tone, glue and limiting to reach it.'},
    ],
    guide: 'mastering.html',
  },
  {
    id: 'ai-generate', name: 'Generate', color: '#ffb46b', generative: true,
    title: 'Generate new audio, if you want to',
    tools: [
      {id: 'loop-sketchpad', name: 'Loop Sketchpad', where: 'Browser → Generate audio…',
        text: 'Describe a loop; it is rendered in the project’s tempo, key and chords. Keep it, chop it or throw it away.'},
      {id: 'audio-variations', name: 'Audio variations', where: 'Right-click a clip or pattern → Generate variation…',
        text: 'Get three alternative takes of a part that keep its timing and sound, then swap one in. Undo brings the original back.'},
    ],
    note: 'Optional. Installs a local renderer and model weights on first use. Results vary.',
  },
]

function Tool({tool, color}) {
  return (
    <article id={tool.id} className="tool" style={{'--tool': color}}>
      <h4>{tool.name}</h4>
      <p>{tool.text}</p>
      <p className="where"><MousePointerClick size={14} aria-hidden="true" /><span>{tool.where}</span></p>
    </article>
  )
}

const pitchSpots = [
  {title: 'Sung notes', text: 'Each block is one note; the line traces the exact pitch. E4 −15 means 15 cents flat.', x: 21, y: 45, w: 75.5, h: 23.5},
  {title: 'Key and scale', text: 'Dragged notes snap to the notes of this key.', x: 17.2, y: 5.8, w: 14.4, h: 5.4},
  {title: 'Automatic correction', text: 'Style, strength and speed, then Correct selected.', x: 33, y: 5.8, w: 51.4, h: 5.4},
  {title: 'Manual or reference', text: 'Edit by hand, or tune the take to a written melody.', x: 65, y: 0.4, w: 11, h: 4.6},
  {title: 'Breaths stay put', text: 'Unpitched sounds such as breaths and “s” are left untouched.', x: 3.8, y: 88, w: 96, h: 8.6},
]
const maskSpots = [
  {title: 'Live spectrum', text: 'The 808 as it plays, with the EQ curve on top.', x: 0, y: 9, w: 87, h: 73},
  {title: 'The fix', text: 'A dynamic dip at 45 Hz, where the 808 covers the kick.', x: 5.5, y: 39, w: 11.5, h: 18},
  {title: 'Sidechain', text: 'The dip listens to the kick and only moves when it plays.', x: 0.5, y: 84, w: 25, h: 15.5},
]
const masterSpots = [
  {title: 'Loudness target', text: 'Pick Streaming −14, Club −8 or another; Master sets the rest from it.', x: 1, y: 64, w: 62, h: 19.5},
  {title: 'What it measured', text: 'Loudness, peak and range of the whole song, before → after.', x: 1, y: 58, w: 67, h: 5.4},
  {title: 'Tonal balance', text: 'The song against a reference curve, and the EQ Master applies.', x: 3, y: 5, w: 66, h: 39.5},
  {title: 'Glue and limiter', text: 'Gain reduction per band and the level in and out.', x: 72, y: 5, w: 27.5, h: 40},
  {title: 'Your call', text: 'Loudness, ceiling, tone and glue stay on knobs you can turn.', x: 63, y: 64, w: 26, h: 19.5},
]

function Group({g, demo, wideDemo = false}) {
  return (
    <section id={g.id} className={'ai-group' + (wideDemo ? ' wide-demo' : '')} style={{'--c': g.color}}>
      <header>
        <p className="kicker"><i aria-hidden="true" />{g.name}</p>
        <h3>{g.title}</h3>
      </header>
      <div className="ai-group-body">
        <div className="tools">
          {g.tools.map(t => <Tool key={t.id} tool={t} color={g.color} />)}
          {g.note && <p className="tool-note">{g.note}</p>}
          {g.guide && <a className="guide" href={docs + g.guide}>Step-by-step guide<ArrowUpRight size={14} /></a>}
        </div>
        {demo && <div className="ai-demo">{demo}</div>}
      </div>
    </section>
  )
}

function CopyCommand({command}) {
  const [copied, setCopied] = useState(false)
  return (
    <div className="copy-command">
      <code>{command}</code>
      <button type="button" aria-label={copied ? 'Copied' : 'Copy command'} onClick={async () => {
        try { await navigator.clipboard.writeText(command); setCopied(true); setTimeout(() => setCopied(false), 1600) } catch { /* clipboard unavailable */ }
      }}>{copied ? <Check size={15} /> : <Copy size={15} />}</button>
    </div>
  )
}

function Agents() {
  return (
    <section id="agents" className="ai-group agents">
      <header>
        <p className="kicker"><i aria-hidden="true" />Agents & CLI</p>
        <h3>Let a coding agent edit the open song</h3>
      </header>
      <div className="ai-group-body">
        <div className="tools">
          <p className="agents-lead">Connect Claude Code, Codex or any MCP client. Ask for one specific change, hear it in the app, and undo it if you don’t like it. Nothing is saved until you save.</p>
          <ol className="agent-steps">
            <li><strong>Read</strong><code>stinstudio context --pretty</code></li>
            <li><strong>Edit</strong><code>stinstudio apply --file edits.json</code></li>
            <li><strong>Listen</strong><code>stinstudio render --out preview.wav</code></li>
          </ol>
          <a className="guide" href={docs + 'cli.html'}>MCP & CLI guide<ArrowUpRight size={14} /></a>
        </div>
        <div className="ai-demo agent-box">
          <p className="agent-ask">“Make the hi-hats in pattern 2 less repetitive.”</p>
          <p className="kicker small">Connect your agent</p>
          <CopyCommand command="claude mcp add --scope user stinstudio -- stinstudio mcp" />
          <CopyCommand command="codex mcp add stinstudio -- stinstudio mcp" />
          <p className="tool-note">Cursor or VS Code: run the command <code>stinstudio</code> with the argument <code>mcp</code>.</p>
        </div>
      </div>
    </section>
  )
}

export function AISection({AB}) {
  const [u, x, c, p, gen] = groups
  return (
    <section id="ai" className="band band-dark">
      <div className="page">
        <header className="ai-head">
          <p className="kicker"><i aria-hidden="true" />StinStudio · AI & smart tools</p>
          <h1>AI in music production<span>.</span></h1>
          <p className="lead">Understand, edit and improve music. Or generate something new. You choose how far to go.</p>
        </header>

        <AITimeline />

        <div className="author">
          <p className="kicker">Note from the creator</p>
          <blockquote>“AI should remove obstacles in making music, not replace the creator.”</blockquote>
        </div>

        <ul className="ai-facts">
          <li><MousePointerClick size={18} aria-hidden="true" /><span><strong>Where you already work</strong>A right-click on a clip, a strip or a pattern. No separate app.</span></li>
          <li><Undo2 size={18} aria-hidden="true" /><span><strong>Editable, undoable</strong>Results are normal notes, clips and effects. One Ctrl+Z removes them.</span></li>
          <li><HardDrive size={18} aria-hidden="true" /><span><strong>Runs on your computer</strong>Models download once, then work offline.</span></li>
        </ul>

        <Group g={u} demo={<RealAnalysis />} />
        <Group g={x} wideDemo demo={<><RealStemDemo /><RealMidi /></>} />
        <Group g={c} wideDemo demo={<>
          <Annotated src="media/vocal-pitch-poster.png" gif="media/vocal-pitch.gif" alt="Pitch editor with three sung notes, one selected for correction" spots={pitchSpots} />
          <div className="ab-box"><p className="kicker small">Listen: a take tuned to a reference melody</p><AB a="pitch-example-take.mp3" b="pitch-example-tuned.mp3" labels={['As sung', 'Tuned']} /></div>
        </>} />
        <Group g={p} wideDemo demo={<div className="demo-pair">
          <Annotated src="docs/images/mixer-masking-result.webp" alt="Parametric EQ added by the mix assistant: a dynamic dip at 45 Hz on the 808, sidechained to the kick" spots={maskSpots} />
          <Annotated src="docs/images/plugin-master.webp" alt="Master plugin showing a Streaming −14 LUFS target, tonal balance and limiter" spots={masterSpots} />
        </div>} />
        <Group g={gen} />
        <Agents />
      </div>
    </section>
  )
}
