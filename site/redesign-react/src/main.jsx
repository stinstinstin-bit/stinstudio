import React, {useEffect, useLayoutEffect, useRef, useState} from 'react'
import {createRoot} from 'react-dom/client'
import {flushSync} from 'react-dom'
import {ArrowDown, ArrowRight, ArrowUpRight, Keyboard, Pause, Play, Star} from 'lucide-react'
import {ToggleGroup, ToggleGroupItem} from '@/components/ui/toggle-group'
import {Carousel, CarouselContent, CarouselItem, CarouselPrevious, CarouselNext} from '@/components/ui/carousel'
import sizes from './sizes.json'
import './styles.css'
import {BeatPlayer} from './BeatPlayer'
import {Annotated} from './Annotated'
import {AISection} from './AISection'
import {repo, docs, download, overview, workflow, plugins, inventory} from './content'

const url = p => import.meta.env.BASE_URL + p
const reducedMotion = () => matchMedia('(prefers-reduced-motion: reduce)').matches
const smooth = () => (reducedMotion() ? 'auto' : 'smooth')

// Chapters with AI tools announce themselves; the mode switch lights its AI side once per chapter.

const Guide = ({href, children}) => <a className="guide" href={href}>{children}<ArrowUpRight size={14} /></a>
// The visitor's desktop system and the installer that suits it. Phones and unknown
// systems get the releases page, which lists every download.
const platform = (() => {
  const ua = navigator.userAgent, p = navigator.userAgentData?.platform || navigator.platform || ''
  if (/android|iphone|ipad|ipod/i.test(ua) || navigator.userAgentData?.mobile) return null
  if (/^win/i.test(p) || /windows/i.test(ua)) return {name: 'Windows', suffix: '_x64-setup.exe'}
  if (/^mac/i.test(p) || /mac os x/i.test(ua)) return {name: 'macOS', suffix: '_aarch64.dmg'}
  if (/linux/i.test(p) || /linux/i.test(ua)) return {name: 'Linux'}
  return null
})()
let installerReq
/** Direct link to the latest installer for this system; the releases page until it is known. */
function useInstaller() {
  const [href, setHref] = useState(() => { try { return sessionStorage.getItem('synkopa-installer') || download } catch { return download } })
  useEffect(() => {
    if (!platform?.suffix || href !== download) return
    installerReq ??= fetch('https://api.github.com/repos/stinstinstin-bit/stinstudio/releases/latest')
      .then(r => (r.ok ? r.json() : null))
      .then(j => j?.assets?.find(a => a.state === 'uploaded' && !a.name.startsWith('updater-') && a.name.endsWith(platform.suffix))?.browser_download_url ?? null)
      .catch(() => null)
    let live = true
    installerReq.then(url => {
      if (!url || !live) return
      setHref(url)
      try { sessionStorage.setItem('synkopa-installer', url) } catch { /* storage unavailable */ }
    })
    return () => { live = false }
  }, [href])
  return href
}
const Download = ({children}) => {
  const href = useInstaller()
  return <a className="download" href={href}>{children ?? (platform ? 'Download for ' + platform.name : 'Download StinStudio')}<ArrowDown size={17} /></a>
}

/** The id of the last listed section whose top has passed the reading line. */
function useCurrentSection(ids, offset = 0.35) {
  const [current, setCurrent] = useState(null)
  useEffect(() => {
    let frame = 0
    const sync = () => {
      frame = 0
      let id = null
      for (const key of ids) {
        const el = document.getElementById(key)
        if (el && el.getBoundingClientRect().top <= innerHeight * offset) id = key
      }
      setCurrent(id)
    }
    const schedule = () => { if (!frame) frame = requestAnimationFrame(sync) }
    addEventListener('scroll', schedule, {passive: true})
    addEventListener('resize', schedule)
    sync()
    return () => { removeEventListener('scroll', schedule); removeEventListener('resize', schedule); cancelAnimationFrame(frame) }
  }, [ids.join(), offset])
  return current
}

const GitHubMark = () => (
  <svg viewBox="0 0 16 16" width="17" height="17" aria-hidden="true" fill="currentColor">
    <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z" />
  </svg>
)
const compact = n => (n >= 1000 ? (n / 1000).toFixed(n >= 10000 ? 0 : 1).replace(/\.0$/, '') + 'k' : String(n))

/** Link to the repository with its live star count (cached for the session; a plain link if the API is unavailable). */
function NavDownload() {
  return <a className="nav-download" href={useInstaller()}>Download</a>
}

function GitHubStars() {
  const [stars, setStars] = useState(() => { try { const v = sessionStorage.getItem('synkopa-stars'); return v ? Number(v) : null } catch { return null } })
  useEffect(() => {
    if (stars != null) return
    const ctl = new AbortController()
    fetch('https://api.github.com/repos/stinstinstin-bit/stinstudio', {signal: ctl.signal})
      .then(r => (r.ok ? r.json() : null))
      .then(d => {
        if (typeof d?.stargazers_count !== 'number') return
        setStars(d.stargazers_count)
        try { sessionStorage.setItem('synkopa-stars', String(d.stargazers_count)) } catch { /* storage unavailable */ }
      })
      .catch(() => {})
    return () => ctl.abort()
  }, [])
  return (
    <a className="gh" href={repo} aria-label={stars != null ? `Star StinStudio on GitHub, ${stars} stars` : 'StinStudio on GitHub'}>
      <GitHubMark /><span className="gh-label">GitHub</span>
      {stars != null && <span className="gh-count"><Star size={12} fill="currentColor" aria-hidden="true" />{compact(stars)}</span>}
    </a>
  )
}

const navFor = {
  traditional: [['workflow', 'Workflow'], ['plugins', 'Plugins']],
  ai: [['ai-tools', 'Tools'], ['agents', 'Agents']],
}

function ModeToggle({mode, onChange}) {
  return (
    <ToggleGroup type="single" value={mode} onValueChange={v => v && onChange(v)}
      className={'mode-toggle' + (mode === 'ai' ? ' is-ai' : ' invite-ai')} aria-label="Website mode">
      <span className="mode-thumb" aria-hidden="true" />
      <ToggleGroupItem value="traditional">Traditional</ToggleGroupItem>
      <ToggleGroupItem value="ai">
        <span className="ai-dot" aria-hidden="true" />AI
      </ToggleGroupItem>
    </ToggleGroup>
  )
}

function Header({mode, onMode}) {
  const ref = useRef(null)
  const links = navFor[mode]
  const current = useCurrentSection(links.map(l => l[0]).concat(mode === 'traditional' ? ['finish'] : []))
  const active = current === 'finish' ? 'workflow' : current
  // Inside the workflow the step bar is enough: hide the header while scrolling down,
  // bring it back on any scroll up or outside the workflow.
  useEffect(() => {
    let last = scrollY, frame = 0
    const root = document.documentElement
    const sync = () => {
      frame = 0
      const y = scrollY, wf = document.getElementById('workflow')
      const r = wf?.getBoundingClientRect()
      const inside = r && r.top < 80 && r.bottom > innerHeight * 0.5
      if (!inside || y < last - 6) root.dataset.header = 'shown'
      else if (y > last + 6) root.dataset.header = 'hidden'
      if (Math.abs(y - last) > 6) last = y
    }
    const schedule = () => { if (!frame) frame = requestAnimationFrame(sync) }
    addEventListener('scroll', schedule, {passive: true})
    return () => { removeEventListener('scroll', schedule); cancelAnimationFrame(frame); root.dataset.header = 'shown' }
  }, [mode])
  // Sticky bars below the header use its real height, which changes when it wraps on small screens.
  useLayoutEffect(() => {
    const el = ref.current
    const set = () => document.documentElement.style.setProperty('--header-h', el.offsetHeight + 'px')
    set()
    const obs = new ResizeObserver(set)
    obs.observe(el)
    return () => obs.disconnect()
  }, [])
  return (
    <header className="top" ref={ref}>
      <div className="page nav">
        <div className="nav-left">
          <a href="#top" className="logo" aria-label="StinStudio, back to top" onClick={e => { e.preventDefault(); scrollTo({top: 0, behavior: smooth()}) }}>
            <img src={url('img/icon.png')} width="28" height="28" alt="" /><span className="logo-word">stinstudio<span>.</span></span>
          </a>
          <nav aria-label="Sections">
            {links.map(([id, name]) => <a key={id} href={'#' + id} aria-current={active === id ? 'location' : undefined}>{name}</a>)}
            <a href={docs}>Docs</a>
          </nav>
        </div>
        <ModeToggle mode={mode} onChange={onMode} />
        <div className="nav-right">
          <GitHubStars />
          <NavDownload />
        </div>
      </div>
    </header>
  )
}

function Hero({onAI}) {
  return (
    <section className="hero page" id="top">
      <div className="hero-copy">
        <p className="kicker"><i aria-hidden="true" />Free · open source · Windows, macOS, Linux</p>
        <h1>Make a whole song in one free DAW<span>.</span></h1>
        <p className="lead">Program beats, record takes, arrange, mix and master in a workflow that will feel familiar if you know FL Studio. No account, no paid tiers.</p>
        <div className="actions"><Download /><Guide href={repo}>Source on GitHub</Guide></div>
        <button type="button" className="ai-teaser" onClick={onAI}>
          <span className="ai-teaser-label">AI mode</span>
          <span>Stems, audio to MIDI, pitch editing, mix and master assistants</span>
          <ArrowRight size={15} aria-hidden="true" />
        </button>
      </div>
      <div className="hero-art">
        <Annotated variant="tags" priority src="media/arrangement-native.png" alt="StinStudio with the Midnight Groove demo song: browser, playlist, mixer and effects" spots={overview} />
      </div>
    </section>
  )
}

function Inventory() {
  return (
    <section className="inventory page" aria-labelledby="inventory-title">
      <h2 id="inventory-title" className="inventory-title">Everything you need is in the box</h2>
      <ul>
        {inventory.map(([count, title, detail]) => <li key={title}><strong>{count}</strong><span><b>{title}</b>{detail}</span></li>)}
      </ul>
    </section>
  )
}

function WorkflowNav({onAI}) {
  const ids = workflow.map(w => w.id).concat('plugins', 'finish')
  const current = useCurrentSection(ids, 0.45)
  const steps = workflow.map(w => [w.id, w.step]).concat([['plugins', 'Sound'], ['finish', 'Master']])
  const idx = steps.findIndex(s => s[0] === current)
  const list = useRef(null)
  useEffect(() => {
    // On narrow screens the steps scroll sideways; keep the current one in sight.
    const ol = list.current, li = ol?.children[idx]
    if (li && ol.scrollWidth > ol.clientWidth) ol.scrollTo({left: li.offsetLeft - ol.clientWidth / 2 + li.offsetWidth / 2, behavior: smooth()})
  }, [idx])
  return (
    <nav className="workflow-nav" aria-label="Production workflow">
      <ol ref={list} className="page" style={{'--p': Math.max(0, idx) / (steps.length - 1)}}>
        {steps.map(([id, name], i) => (
          <li key={id} className={(i < idx ? 'done ' : '') + (i === idx ? 'now' : '')}>
            <a href={'#' + id} aria-current={i === idx ? 'step' : undefined}><span>{String(i + 1).padStart(2, '0')}</span>{name}</a>
          </li>
        ))}
        <li className="wf-ai-li">
          <button type="button" className="wf-ai" onClick={() => onAI()}><span className="ai-dot" aria-hidden="true" />AI mode</button>
        </li>
      </ol>
    </nav>
  )
}

function Chapter({c, n}) {
  return (
    <section id={c.id} className="chapter page">
      <header className="chapter-head">
        <p className="kicker"><i aria-hidden="true" />{String(n).padStart(2, '0')} · {c.step}</p>
        <h2>{c.title}</h2>
        <div className="chapter-side">
          <p className="lead">{c.lead}</p>
          <p className="chapter-meta"><Keyboard size={15} aria-hidden="true" /><span>{c.how}</span></p>
          <Guide href={docs + c.guide}>Read the guide</Guide>
        </div>
      </header>
      <Annotated src={c.src} gif={c.gif} alt={c.alt} spots={c.spots} maxWidth={c.maxWidth} />
    </section>
  )
}

function Plugins() {
  const [api, setApi] = useState(), [index, setIndex] = useState(1), [count, setCount] = useState(0)
  useEffect(() => {
    if (!api) return
    const sync = () => { setIndex(api.selectedScrollSnap() + 1); setCount(api.scrollSnapList().length) }
    sync(); api.on('select', sync); api.on('reInit', sync)
    return () => { api.off('select', sync); api.off('reInit', sync) }
  }, [api])
  // Moves on by itself while on screen; hovering or focusing holds it, and once the
  // reader drags or uses the arrows it stays where they put it.
  const root = useRef(null)
  const [auto, setAuto] = useState(() => !matchMedia('(prefers-reduced-motion: reduce)').matches)
  const [held, setHeld] = useState(false), [seen, setSeen] = useState(false)
  useEffect(() => {
    const o = new IntersectionObserver(([e]) => setSeen(e.isIntersecting), {threshold: 0.4})
    o.observe(root.current)
    return () => o.disconnect()
  }, [])
  useEffect(() => {
    if (!api) return
    const stop = () => setAuto(false)
    api.on('pointerDown', stop)
    return () => { api.off('pointerDown', stop) }
  }, [api])
  useEffect(() => {
    if (!api || !auto || held || !seen) return
    const id = setInterval(() => (api.canScrollNext() ? api.scrollNext() : api.scrollTo(0)), 3200)
    return () => clearInterval(id)
  }, [api, auto, held, seen])
  return (
    <section ref={root} className="chapter page plugins" id="plugins"
      onPointerEnter={e => e.pointerType === 'mouse' && setHeld(true)} onPointerLeave={() => setHeld(false)}
      onFocus={e => !e.target.closest('.rail-footer') && setHeld(true)} onBlur={() => setHeld(false)}>
      <header className="chapter-head">
        <p className="kicker"><i aria-hidden="true" />06 · Sound</p>
        <h2>Instruments and effects that ship with it</h2>
        <div className="chapter-side">
          <p className="lead">Synths, samplers and the effects for a finished mix. Your own VST3 and CLAP plugins load next to them.</p>
          <Guide href={docs + 'plugins.html'}>All plugins</Guide>
        </div>
      </header>
      <Carousel setApi={setApi} opts={{align: 'start', containScroll: 'trimSnaps'}} className="plugin-carousel">
        <div className="rail-footer" onClickCapture={e => e.target.closest('.rail-arrows') && setAuto(false)}>
          <span>{index} / {count}</span>
          <div className="rail-arrows">
            <button type="button" className="rail-auto" onClick={() => setAuto(a => !a)} aria-pressed={auto}>{auto ? <Pause size={14} /> : <Play size={14} />}{auto ? 'Pause' : 'Play'}</button>
            <CarouselPrevious className="static translate-y-0" /><CarouselNext className="static translate-y-0" />
          </div>
        </div>
        <CarouselContent className="-ml-6">
          {plugins.map(([name, key, desc]) => {
            const p = 'docs/images/plugin-' + key + '.webp', [w, h] = sizes[p]
            return (
              <CarouselItem key={key} className="basis-auto pl-6">
                <figure>
                  <div className="plugin-image" style={{width: 'min(' + Math.round(w * Math.min(1, 230 / h)) + 'px, 82vw)'}}>
                    <img src={url(p)} alt={name + ' plugin window'} width={w} height={h} loading="lazy" />
                  </div>
                  <figcaption><b>{name}</b>{desc}</figcaption>
                </figure>
              </CarouselItem>
            )
          })}
        </CarouselContent>
      </Carousel>
    </section>
  )
}

function Finish({onAI}) {
  return (
    <section id="finish" className="chapter page finish">
      <header className="chapter-head">
        <p className="kicker"><i aria-hidden="true" />07 · Master</p>
        <h2>Master it and export</h2>
        <div className="chapter-side">
          <p className="lead">Pick a loudness target, let Master measure the whole song, then export a WAV or MP3, a seamless loop, or one stem per mixer insert.</p>
          <p className="chapter-meta"><Keyboard size={15} aria-hidden="true" /><span>File → Export audio… · Ctrl+Shift+R</span></p>
          <div className="finish-links">
            <button type="button" className="guide" onClick={() => onAI('smart-master')}>See Master in AI mode<ArrowRight size={14} /></button>
            <Guide href={docs + 'export.html'}>Export guide</Guide>
          </div>
        </div>
      </header>
    </section>
  )
}

/** A/B player that keeps the playhead when switching versions. */
function AB({a, b, labels}) {
  const [active, setActive] = useState('a'), ref = useRef(null)
  function change(value) {
    if (!value || value === active) return
    const el = ref.current, t = el.currentTime, wasPlaying = !el.paused
    el.pause(); setActive(value)
    el.addEventListener('loadedmetadata', () => {
      if (Number.isFinite(el.duration)) el.currentTime = Math.min(t, Math.max(0, el.duration - 0.05))
      if (wasPlaying) el.play().catch(() => {})
    }, {once: true})
    el.src = url('docs/audio/' + (value === 'a' ? a : b)); el.load()
  }
  return (
    <div className="ab">
      <ToggleGroup type="single" value={active} onValueChange={change} variant="outline" aria-label="Version">
        <ToggleGroupItem value="a">{labels[0]}</ToggleGroupItem>
        <ToggleGroupItem value="b">{labels[1]}</ToggleGroupItem>
      </ToggleGroup>
      <audio ref={ref} controls preload="none" src={url('docs/audio/' + a)} aria-label="Audio comparison" />
    </div>
  )
}

function Traditional({onAI}) {
  return (
    <>
      <Hero onAI={() => onAI()} />
      <Inventory />
      <div className="page"><BeatPlayer /></div>
      <div id="workflow" className="workflow">
        <WorkflowNav onAI={onAI} />
        {workflow.map((c, i) => <Chapter key={c.id} c={c} n={i + 1} />)}
        <Plugins />
        <Finish onAI={onAI} />
      </div>
    </>
  )
}

const initialMode = () => (new URL(location.href).searchParams.get('mode') === 'ai' ? 'ai' : 'traditional')

function App() {
  const [mode, setMode] = useState(initialMode)
  useLayoutEffect(() => {
    document.documentElement.dataset.mode = mode
    document.documentElement.classList.toggle('dark', mode === 'ai')
  }, [mode])
  useEffect(() => {
    const id = location.hash.slice(1)
    if (id) requestAnimationFrame(() => document.getElementById(id)?.scrollIntoView())
    // Only one audio element plays at a time.
    const stop = e => { if (e.target instanceof HTMLMediaElement) document.querySelectorAll('audio,video').forEach(x => { if (x !== e.target) x.pause() }) }
    document.addEventListener('play', stop, true)
    return () => document.removeEventListener('play', stop, true)
  }, [])

  /** Switch the whole page. The new theme spreads out from the toggle as a circle. */
  function switchMode(next, target) {
    if (next === mode) { if (target) document.getElementById(target)?.scrollIntoView({behavior: smooth()}); return }
    const u = new URL(location.href)
    if (next === 'ai') u.searchParams.set('mode', 'ai'); else u.searchParams.delete('mode')
    u.hash = target ?? ''
    history.replaceState(null, '', u)
    const commit = () => {
      flushSync(() => setMode(next))
      const el = target && document.getElementById(target)
      if (el) el.scrollIntoView(); else scrollTo(0, 0)
    }
    if (!document.startViewTransition || reducedMotion()) { commit(); return }
    const toggle = document.querySelector('.mode-toggle')?.getBoundingClientRect()
    const x = toggle ? toggle.left + toggle.width / 2 : innerWidth / 2
    const y = toggle ? toggle.top + toggle.height / 2 : 0
    const r = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y))
    const t = document.startViewTransition(commit)
    t.ready.then(() => document.documentElement.animate(
      {clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${r}px at ${x}px ${y}px)`]},
      {duration: 620, easing: 'cubic-bezier(.65, 0, .35, 1)', pseudoElement: '::view-transition-new(root)'},
    )).catch(() => {})
  }

  return (
    <>
      <a className="skip" href={mode === 'ai' ? '#ai-tools' : '#workflow'}>Skip to content</a>
      <Header mode={mode} onMode={switchMode} />
      <main>
        {mode === 'traditional' ? <Traditional onAI={target => switchMode('ai', target)} /> : <AISection AB={AB} />}
        <section className="final page">
          <h2>Start your next track tonight<span>.</span></h2>
          <div id="download"><Download /><p>Windows · macOS · Linux · AGPL-3.0</p></div>
        </section>
      </main>
      <footer className="page">
        <span className="logo small">stinstudio<span>.</span></span>
        <nav aria-label="Footer"><a href={docs}>Docs</a><a href={repo}>GitHub</a><a href={repo + '/releases'}>Releases</a></nav>
      </footer>
    </>
  )
}

createRoot(document.getElementById('root')).render(<App />)
