import React, {useEffect, useRef, useState} from 'react'
import {Play, Pause, AudioLines} from 'lucide-react'
import {Annotated} from './Annotated'
import analysis from './real-ai/analysis.json'
import chords from './real-ai/chords.json'
import midi from './real-ai/midi.json'
import peaks from './real-ai/peaks.json'

const root = import.meta.env.BASE_URL
const names = ['C', 'C♯', 'D', 'E♭', 'E', 'F', 'F♯', 'G', 'A♭', 'A', 'B♭', 'B']
const parts = [
  ['original', 'Original mix', '#fdb400'],
  ['drums', 'Drums', '#e9b879'],
  ['bass', 'Bass', '#9fb4f0'],
  ['other', 'Other', '#8ad3c5'],
  ['vocals', 'Vocals', '#e58fae'],
]
const stemSpots = [
  {title: 'Original, muted', x: 0, y: 12, w: 100, h: 17, pin: [30, 14.5]},
  {title: 'Four stems, same beat', x: 0, y: 29, w: 100, h: 71, pin: [30, 46]},
]

/** The output of HTDemucs on a 12-second excerpt of the demo beat; click a lane to hear it. */
export function RealStemDemo() {
  const ref = useRef(null), frame = useRef(0), resume = useRef(null)
  const [selected, setSelected] = useState('original'), [playing, setPlaying] = useState(false)
  const [time, setTime] = useState(0), [duration, setDuration] = useState(12)
  useEffect(() => () => cancelAnimationFrame(frame.current), [])
  const tick = () => { const a = ref.current; if (!a) return; setTime(a.currentTime); if (!a.paused) frame.current = requestAnimationFrame(tick) }
  function choose(id) {
    const a = ref.current
    if (id === selected) { if (a.paused) a.play().catch(() => {}); return }
    resume.current = {time: a.currentTime, playing: !a.paused || resume.current?.playing}
    a.pause(); setSelected(id)
  }
  const toggle = () => { const a = ref.current; if (a.paused) a.play().catch(() => {}); else a.pause() }
  const current = parts.find(p => p[0] === selected)
  return (
    <div className="stems">
      <Annotated variant="tags" src="media/real-ai/stems-native.png" alt="StinStudio Playlist with the original mix muted on top and four extracted stems below" spots={stemSpots} />
      <div className="stem-player">
        <p className="kicker small">Hear the actual output · 12 s of the demo beat</p>
        <audio ref={ref} preload="metadata" src={root + 'media/real-ai/' + selected + '.mp3'}
          onLoadedMetadata={() => {
            const a = ref.current; if (Number.isFinite(a.duration)) setDuration(a.duration)
            const r = resume.current; resume.current = null
            if (r) { a.currentTime = Math.min(r.time, Math.max(0, a.duration - 0.05)); if (r.playing) a.play().catch(() => {}) }
          }}
          onPlay={() => { setPlaying(true); cancelAnimationFrame(frame.current); tick() }}
          onPause={() => { setPlaying(false); cancelAnimationFrame(frame.current) }}
          onEnded={() => { setPlaying(false); cancelAnimationFrame(frame.current) }} />
        <div className="stem-rows" role="radiogroup" aria-label="Stem to play">
          {parts.map(([id, name, color]) => (
            <button type="button" role="radio" aria-checked={selected === id} key={id}
              className={'stem-row' + (selected === id ? ' selected' : '')} style={{'--stem': color}} onClick={() => choose(id)}>
              <span>{name}</span>
              <svg viewBox="0 0 384 44" preserveAspectRatio="none" aria-hidden="true">
                {peaks[id].map((p, i) => <rect key={i} x={i * 4} y={22 - Math.max(0.45, p * 20)} width="2.4" height={Math.max(0.9, p * 40)} rx=".5"
                  fill={color} opacity={selected === id && i / 96 <= time / duration ? 1 : 0.42} />)}
              </svg>
              {selected === id && playing ? <AudioLines size={16} aria-hidden="true" /> : <Play size={14} aria-hidden="true" />}
            </button>
          ))}
        </div>
        <div className="stem-transport">
          <button type="button" className="round-play" aria-label={playing ? 'Pause' : 'Play ' + current[1]} onClick={toggle}>
            {playing ? <Pause size={16} fill="currentColor" /> : <Play size={16} fill="currentColor" />}
          </button>
          <input aria-label="Seek" type="range" min="0" max={duration} step=".05" value={Math.min(time, duration)}
            onChange={e => { ref.current.currentTime = Number(e.target.value); setTime(Number(e.target.value)) }} />
          <span>{time.toFixed(1)} / {duration.toFixed(1)} s</span>
        </div>
        <p className="tool-note">The excerpt is instrumental, so the vocal stem is nearly silent, which is the correct result.</p>
      </div>
    </div>
  )
}

/** Tempo, key and chords as returned by StinStudio for the demo beat. */
export function RealAnalysis() {
  const key = names[analysis.key.root] + ' ' + (analysis.key.minor ? 'minor' : 'major')
  return (
    <div className="panel analysis">
      <p className="kicker small">StinStudio’s reading of the demo beat</p>
      <div className="analysis-numbers">
        <div><strong>{Math.round(analysis.tempo.bpm)}</strong><span>BPM</span></div>
        <div><strong>{key}</strong><span>Key</span></div>
      </div>
      <p className="kicker small">Chords</p>
      <div className="chord-track">
        {chords.segments.map((c, i) => <div key={i} style={{flex: c.end - c.start}} title={'Confidence ' + Math.round(c.confidence * 100) + '%'}><strong>{c.name}</strong></div>)}
      </div>
      <audio controls preload="none" src={root + 'media/real-ai/original.mp3'} aria-label="Demo beat excerpt" />
    </div>
  )
}

/** Notes returned by Convert to MIDI for the sung example, drawn as a piano roll. */
export function RealMidi() {
  const lo = Math.min(...midi.notes.map(n => n.p)), hi = Math.max(...midi.notes.map(n => n.p))
  const end = Math.max(...midi.notes.map(n => n.step + n.len))
  const label = p => names[p % 12] + (Math.floor(p / 12) - 1)
  return (
    <div className="panel midi">
      <p className="kicker small">Audio to MIDI · a sung phrase becomes {midi.count} notes</p>
      <svg viewBox="0 0 420 130" role="img" aria-label={'Detected notes: ' + midi.notes.map(n => label(n.p)).join(', ')}>
        {Array.from({length: hi - lo + 1}, (_, i) => (
          <g key={i}>
            <line x1="38" x2="412" y1={14 + i * 20} y2={14 + i * 20} stroke="#ffffff14" />
            <text x="0" y={28 + i * 20} fill="#b6b8bf" fontSize="11">{label(hi - i)}</text>
          </g>
        ))}
        {midi.notes.map((n, i) => <rect key={i} x={38 + n.step / end * 374} y={16 + (hi - n.p) * 20} width={n.len / end * 374 - 2} height="16" rx="2" fill="#8fb8f0" />)}
      </svg>
      <audio controls preload="none" src={root + 'docs/audio/pitch-example-take.mp3'} aria-label="The sung phrase" />
    </div>
  )
}
