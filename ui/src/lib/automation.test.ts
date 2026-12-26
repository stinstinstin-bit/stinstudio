import { describe, expect, it } from 'vitest';
import { sketchProject, mockCatalog } from '../api/mockData';
import { CLIP_GAIN_DB, KEYS_RELEASE, MB_RELEASE, MB_RING, RES_DECAY_S, VOL_UNITY, type AutoTarget, type CurveShape, type Channel, type Clip, type Project } from '../api/types';
import { resonatorDefault } from './resonator';
import { applyAll } from './applyOps';
import { createAutomationOps, homeTrack, placeAutomation, curveAt, spansValue, denormalize, normalize, autoValueText, parseAutoValue, readTarget, sortPoints, targetKey, targetLabel, trackForAutomation, valueAt, writeTargetOps } from './automation';
import { newSynthChannel, synthParam } from './synth';
import { createStore } from './reactive';
import curvesJson from '../../../crates/engine/tests/fixtures/curves.json?raw';

const cat = mockCatalog();

/** The demo song plus a synth channel, a StinStudio Instruments channel and an audio clip to automate. */
function project(): Project {
  const p = sketchProject(cat);
  const synth = { ...newSynthChannel(cat.synth, 7001, null), name: 'Lead' };
  const keys: Channel = { ...p.channels![0], id: 7002, name: 'Piano', kind: 'keys', keys: { release: 350, dynamics: 80 } } as Channel;
  const mbox: Channel = {
    id: 7004, name: 'Music Box', color: '#cf8e52', kind: 'musicbox',
    musicBox: { ring: 140, brightness: 45, body: 30, mechanical: 25, spread: 35, release: 400 },
    vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root: 60,
  } as Channel;
  const res: Channel = {
    id: 7005, name: 'Resonator', color: '#4ea8c9', kind: 'resonator',
    resonator: { ...resonatorDefault(), material: 50, decay: 2.0 },
    vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root: 60,
  } as Channel;
  p.channels = [...(p.channels ?? []), synth, keys, mbox, res];
  const src = p.sources[0] ?? { id: 7100, name: 'Loop', path: 'loop.wav', color: '#4f8ef7', dur: 2, sr: 48000, ch: 2, peakDb: -1 };
  if (!p.sources.length) p.sources.push(src as Project['sources'][number]);
  const clip: Clip = { id: 7003, track: 0, start: 0, len: 4, offset: 0, kind: 'audio', ref: src.id, muted: false, gain: -6, fadeIn: 0, fadeOut: 0, pan: 0.5, norm: false, rev: false };
  p.clips.push(clip);
  return p;
}

const targets: AutoTarget[] = [
  { kind: 'chanVol', id: 7001 },
  { kind: 'chanPan', id: 7001 },
  { kind: 'synth', chanId: 7001, param: 'flt_cutoff' },
  { kind: 'keys', chanId: 7002, param: 'release' },
  { kind: 'keys', chanId: 7002, param: 'dynamics' },
  { kind: 'clipGain', id: 7003 },
  { kind: 'clipPan', id: 7003 },
];

describe('automation of channels, synth and Keys parameters, and audio clips', () => {
  it('gives every target its own key', () => {
    const keys = targets.map(targetKey);
    expect(new Set(keys).size).toBe(keys.length);
    // a channel's volume and a mixer insert's volume with the same id are different controls
    expect(targetKey({ kind: 'chanVol', id: 1 })).not.toBe(targetKey({ kind: 'insertVol', id: 1 }));
  });

  it('normalises like the engine (rt.rs apply_automation)', () => {
    const p = project();
    // channel volume is the fader position; pans map −1..1 to 0..1
    expect(normalize(p, cat, { kind: 'chanVol', id: 7001 }, VOL_UNITY)).toBeCloseTo(VOL_UNITY, 9);
    expect(normalize(p, cat, { kind: 'chanPan', id: 7001 }, -1)).toBe(0);
    expect(denormalize(p, cat, { kind: 'clipPan', id: 7003 }, 1)).toBe(1);
    // clip gain is linear in dB over CLIP_GAIN_DB
    expect(denormalize(p, cat, { kind: 'clipGain', id: 7003 }, 0)).toBe(CLIP_GAIN_DB.min);
    expect(denormalize(p, cat, { kind: 'clipGain', id: 7003 }, 1)).toBe(CLIP_GAIN_DB.max);
    expect(normalize(p, cat, { kind: 'clipGain', id: 7003 }, 0)).toBeCloseTo(24 / 36, 9);
    // release is logarithmic: engine `lo * (hi / lo)^v`
    const rel = { kind: 'keys' as const, chanId: 7002, param: 'release' as const };
    expect(denormalize(p, cat, rel, 0.5)).toBeCloseTo(KEYS_RELEASE.min * Math.sqrt(KEYS_RELEASE.max / KEYS_RELEASE.min), 6);
    // a synth parameter uses its catalog range (cutoff is logarithmic)
    const d = synthParam(cat.synth, 'flt_cutoff')!;
    expect(d.log).toBe(true);
    expect(denormalize(p, cat, targets[2], 0)).toBeCloseTo(d.min, 6);
    expect(denormalize(p, cat, targets[2], 1)).toBeCloseTo(d.max, 6);
  });

  it('normalises the Keys knobs like the engine (rt.rs KeysKnobs::set)', () => {
    const p = project();
    const k = (param: 'attack' | 'tone' | 'width' | 'tune' | 'noise') => ({ kind: 'keys' as const, chanId: 7002, param });
    // attack: the bottom of the travel is none, then logarithmic 1 ms .. 2 s (engine `2000^v`)
    expect(denormalize(p, cat, k('attack'), 0)).toBe(0);
    expect(denormalize(p, cat, k('attack'), 0.5)).toBeCloseTo(Math.sqrt(2000), 6);
    expect(normalize(p, cat, k('attack'), 2000)).toBeCloseTo(1, 9);
    // tone and tune are bipolar and linear; width and noise linear percentages
    expect(denormalize(p, cat, k('tone'), 0.5)).toBe(0);
    expect(denormalize(p, cat, k('tune'), 1)).toBe(100);
    expect(normalize(p, cat, k('width'), 100)).toBeCloseTo(100 / 150, 9);
    expect(normalize(p, cat, k('noise'), 50)).toBe(0.5);
    // older projects without the knobs read as their defaults
    expect(readTarget(p, k('width'))).toBe(100);
    expect(readTarget(p, k('tone'))).toBe(0);
  });

  it('normalises Music Box knobs like the engine (ring is range-relative, release logarithmic)', () => {
    const p = project();
    // ring spans 25..250 %: the normalized 0..1 the engine consumes is (x − 25) / 225, so a
    // plain x/100 would make the envelope and the knob disagree (140 % = 0.511, not 1.0)
    const ring = { kind: 'musicBox' as const, chanId: 7004, param: 'ring' as const };
    expect(normalize(p, cat, ring, MB_RING.min)).toBe(0);
    expect(normalize(p, cat, ring, MB_RING.max)).toBe(1);
    expect(normalize(p, cat, ring, 140)).toBeCloseTo((140 - MB_RING.min) / (MB_RING.max - MB_RING.min), 9);
    expect(denormalize(p, cat, ring, normalize(p, cat, ring, 140))).toBeCloseTo(140, 6);
    // release is logarithmic like Keys release
    const rel = { kind: 'musicBox' as const, chanId: 7004, param: 'release' as const };
    expect(denormalize(p, cat, rel, 0.5)).toBeCloseTo(MB_RELEASE.min * Math.sqrt(MB_RELEASE.max / MB_RELEASE.min), 6);
    // the percent-text parse path maps ring through its range too
    const parsed = parseAutoValue(p, cat, ring, '180%');
    expect(parsed).toBeCloseTo((180 - MB_RING.min) / (MB_RING.max - MB_RING.min), 6);
    // read/write hit the musicBox state, and the label names the knob
    expect(readTarget(p, { kind: 'musicBox', chanId: 7004, param: 'ring' })).toBe(140);
    const ops = writeTargetOps(p, ring, 180)!;
    expect(readTarget(applyAll(p, ops), ring)).toBe(180);
    expect(targetLabel(p, cat, ring)).toMatch(/^Music Box · /);
  });

  it('normalises Resonator controls (decay logarithmic, exciter discrete, rest percent)', () => {
    const p = project();
    const mat = { kind: 'resonator' as const, chanId: 7005, param: 'material' as const };
    const dec = { kind: 'resonator' as const, chanId: 7005, param: 'decay' as const };
    const exc = { kind: 'resonator' as const, chanId: 7005, param: 'exciter' as const };
    expect(normalize(p, cat, mat, 50)).toBeCloseTo(0.5, 6);
    expect(denormalize(p, cat, dec, 0.5)).toBeCloseTo(RES_DECAY_S.min * Math.sqrt(RES_DECAY_S.max / RES_DECAY_S.min), 6);
    expect(denormalize(p, cat, exc, 1)).toBe(3);
    expect(readTarget(p, mat)).toBe(50);
    const ops = writeTargetOps(p, mat, 75)!;
    expect(readTarget(applyAll(p, ops), mat)).toBe(75);
    expect(targetLabel(p, cat, mat)).toMatch(/^Resonator · /);
  });

  it('reads a Resonator choice back from the label it shows', () => {
    const p = project();
    const exc = { kind: 'resonator' as const, chanId: 7005, param: 'exciter' as const };
    const mt = { kind: 'resonator' as const, chanId: 7005, param: 'motionTarget' as const };
    for (const [t, n] of [[exc, 3], [mt, 2]] as const) {
      for (let i = 0; i <= n; i++) {
        const v = normalize(p, cat, t, i);
        const shown = autoValueText(p, cat, t, v);
        expect(parseAutoValue(p, cat, t, shown), shown).toBeCloseTo(v, 9);
        expect(parseAutoValue(p, cat, t, ' ' + shown.toUpperCase() + ' ')).toBeCloseTo(v, 9);
      }
    }
    // the index still works
    expect(parseAutoValue(p, cat, exc, '1')).toBeCloseTo(normalize(p, cat, exc, 1), 9);
    expect(parseAutoValue(p, cat, exc, 'Banjo')).toBeNull();
  });

  it('round-trips every target through its normalisation', () => {
    const p = project();
    for (const t of targets) {
      const x = readTarget(p, t) ?? (t.kind === 'synth' ? synthParam(cat.synth, t.param)!.def : 0);
      expect(denormalize(p, cat, t, normalize(p, cat, t, x)), targetKey(t)).toBeCloseTo(x, 4);
    }
  });

  it('snaps a synth choice to an option', () => {
    const p = project();
    const choice = cat.synth.sections.flatMap(s => s.params).find(d => d.options)!;
    const t: AutoTarget = { kind: 'synth', chanId: 7001, param: choice.id };
    expect(Number.isInteger(denormalize(p, cat, t, 0.37))).toBe(true);
  });

  it('reads the current values, and nothing for a control that is gone', () => {
    const p = project();
    expect(readTarget(p, { kind: 'clipGain', id: 7003 })).toBe(-6);
    expect(readTarget(p, { kind: 'clipPan', id: 7003 })).toBe(0.5);
    expect(readTarget(p, { kind: 'keys', chanId: 7002, param: 'dynamics' })).toBe(80);
    expect(readTarget(p, { kind: 'clipGain', id: 424242 })).toBeNull();
    // a pattern clip has no gain to automate
    const pat = p.clips.find(c => c.kind === 'pat')!;
    expect(readTarget(p, { kind: 'clipGain', id: pat.id })).toBeNull();
    // keys parameters of a channel that is not StinStudio Instruments
    expect(readTarget(p, { kind: 'keys', chanId: 7001, param: 'release' })).toBeNull();
  });

  it('starts a new automation at the control\'s current value (a synth default when the patch leaves it out)', () => {
    const p = project();
    let next = 9000;
    const ch = p.channels!.find(c => c.id === 7001)!;
    if (ch.kind === 'synth') delete ch.synth.params.flt_cutoff;
    const r = createAutomationOps(p, cat, targets[2], 'Lead · Cutoff', '#9b7cf8', 0, 16, () => next++);
    const a = applyAll(p, r.ops).automations!.find(x => x.id === r.autoId)!;
    const def = synthParam(cat.synth, 'flt_cutoff')!.def;
    expect(a.points[0].v).toBeCloseTo(normalize(p, cat, targets[2], def), 9);
    const g = createAutomationOps(p, cat, { kind: 'clipGain', id: 7003 }, 'Loop · Clip volume', '#fff', 0, 16, () => next++);
    expect(applyAll(p, g.ops).automations!.find(x => x.id === g.autoId)!.points[0].v).toBeCloseTo(18 / 36, 9);
  });

  it('puts the clip on the first track free over its span, a new bottom track when none is', () => {
    const p = project();
    let next = 9500;
    const clip = (track: number, start: number, len: number) => ({ id: next++, track, start, len, offset: 0, kind: 'pat' as const, ref: 1, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false });
    p.clips = p.clips.filter(c => c.track >= p.tracks.length); // start from an empty playlist
    // every track is busy from bar 7 on (FL-style arrangement); bars 1-6 are free below track 0
    p.clips.push(clip(0, 0, 64));
    for (let t = 1; t < p.tracks.length; t++) p.clips.push(clip(t, 24, 24));
    expect(p.tracks.length).toBeGreaterThan(2); // the demo song
    expect(trackForAutomation(p, 0, 24)).toBe(1);
    expect(trackForAutomation(p, 20, 8)).toBe(p.tracks.length); // overlaps everything: a new track
    // an armed track is never picked
    p.tracks[1].arm = true;
    expect(trackForAutomation(p, 0, 24)).toBe(2);
    const r = createAutomationOps(p, cat, targets[2], 'x', '#fff', 20, 8, () => next++);
    expect(r.track).toBe(p.tracks.length);
    expect(applyAll(p, r.ops).tracks.length).toBe(p.tracks.length + 1);
  });

  it('puts the automation of a track’s effect right below that track, in lanes of its own', () => {
    const p = project();
    let next = 9700;
    const clip = (track: number, start: number, len: number, kind: 'pat' | 'audio' = 'pat') => ({ id: next++, track, start, len, offset: 0, kind, ref: kind === 'audio' ? p.sources[0].id : 1, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false });
    p.clips = [clip(0, 0, 64), clip(1, 0, 64), clip(2, 0, 64, 'audio')];
    while (p.tracks.length < 6) p.tracks.push({ ...p.tracks[0], id: 8800 + p.tracks.length, name: 'T' + p.tracks.length, insert: 0 });
    // the vocal (track 2) plays through an insert with a filter on it
    const ins = p.inserts.find(m => m.id !== 0)!;
    p.tracks[2] = { ...p.tracks[2], insert: ins.id };
    for (const [i, t] of p.tracks.entries()) if (i !== 2 && t.insert === ins.id) p.tracks[i] = { ...t, insert: 0 };
    ins.fx = [{ ...(ins.fx[0] ?? { id: 0, type: 'filter', params: {}, on: true }), id: 8900 } as typeof ins.fx[number]];
    const cutoff: AutoTarget = { kind: 'fx', fxId: 8900, param: 'cutoff' };
    expect(homeTrack(p, cutoff)).toBe(2);
    // tracks 3.. are empty: still a lane is made right under the vocal, not the first empty track
    expect(placeAutomation(p, 2, 0, 16)).toEqual({ track: 3, insert: true });
    const r = createAutomationOps(p, cat, cutoff, 'Vocal · Filter · Cutoff', '#e0a44a', 0, 16, () => next++);
    expect(r.track).toBe(3);
    const q = applyAll(p, r.ops);
    expect(q.tracks.length).toBe(p.tracks.length + 1);
    expect(q.tracks[3]).toMatchObject({ name: 'Vocal · Filter · Cutoff', h: 48 });
    expect(q.clips.find(c => c.id === r.clipId)!.track).toBe(3);
    // what was below the vocal moved down one, clips and all
    expect(q.tracks[4].name).toBe(p.tracks[3].name);
    // a second automation of the vocal over the same bars gets the next lane; a later span reuses the first
    expect(placeAutomation(q, 2, 0, 16)).toEqual({ track: 4, insert: true });
    expect(placeAutomation(q, 2, 32, 16)).toEqual({ track: 3, insert: false });
    // while a take records, the engine holds its track by index: no lane is inserted above any track
    const rec = createAutomationOps(p, cat, cutoff, 'Vocal · Filter · Cutoff', '#e0a44a', 0, 16, () => next++, undefined, true);
    expect(rec.ops.some(o => o.op === 'putTrack')).toBe(false);
    expect(rec.track).toBe(trackForAutomation(p, 0, 16));
    const qr = applyAll(p, rec.ops);
    expect(qr.tracks.map(t => t.id)).toEqual(p.tracks.map(t => t.id));
    expect(qr.clips.filter(c => c.kind !== 'auto')).toEqual(p.clips.filter(c => c.kind !== 'auto'));
    // an existing free lane under the home track is still reused; a lane at the very bottom shifts nothing
    expect(placeAutomation(q, 2, 32, 16, true)).toEqual({ track: 3, insert: false });
    const last = q.tracks.length - 1;
    expect(placeAutomation(q, last, 0, 16, true)).toEqual({ track: last + 1, insert: true });
  });

  it('finds the track that really plays into an insert: past an empty routed track, not through a clip sent elsewhere', () => {
    const p = project();
    let next = 9800;
    const ins = p.inserts.find(m => m.id !== 0)!, other = p.inserts.find(m => m.id !== 0 && m.id !== ins.id)!;
    while (p.tracks.length < 4) p.tracks.push({ ...p.tracks[0], id: 8900 + p.tracks.length, name: 'T' + p.tracks.length, insert: 0 });
    p.tracks = p.tracks.map((t, i) => ({ ...t, insert: i === 0 || i === 2 ? ins.id : 0 }));
    const audio = (track: number, insert?: number) => ({ id: next++, track, start: 0, len: 4, offset: 0, kind: 'audio' as const, ref: p.sources[0].id, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false, ...(insert != null ? { insert } : {}) });
    // track 0 is routed there but empty; track 2 plays into it
    p.clips = [audio(2)];
    expect(homeTrack(p, { kind: 'insertVol', id: ins.id })).toBe(2);
    // track 2's clip sends to another insert: it no longer counts; track 1 sends a clip to ours
    p.clips = [audio(2, other.id), audio(1, ins.id)];
    expect(homeTrack(p, { kind: 'insertVol', id: ins.id })).toBe(1);
    // nothing plays into it: the first track routed there
    p.clips = [];
    expect(homeTrack(p, { kind: 'insertVol', id: ins.id })).toBe(0);
  });

  it('finds the home of each kind of target, and none for the master or an unplayed channel', () => {
    const p = project();
    expect(homeTrack(p, { kind: 'clipGain', id: 7003 })).toBe(0);
    expect(homeTrack(p, { kind: 'trackVol', id: p.tracks[1].id })).toBe(1);
    // the Lead synth plays in no pattern on the Playlist
    expect(homeTrack(p, { kind: 'synth', chanId: 7001, param: 'flt_cutoff' })).toBeNull();
    expect(homeTrack(p, { kind: 'insertVol', id: 0 })).toBeNull();
    // a channel that a placed pattern plays lives on that pattern's track
    const pat = p.clips.find(c => c.kind === 'pat')!;
    const pt = p.patterns.find(x => x.id === pat.ref)!;
    if (pt.notes.length) expect(homeTrack(p, { kind: 'chanVol', id: pt.notes[0].ch })).toBe(p.clips.find(c => c.kind === 'pat' && p.patterns.find(x => x.id === c.ref)!.notes.some(n => n.ch === pt.notes[0].ch))!.track);
    // without a home: the old rule, the first free track
    expect(placeAutomation(p, null, 0, 4)).toEqual({ track: trackForAutomation(p, 0, 4), insert: trackForAutomation(p, 0, 4) >= p.tracks.length });
  });

  it('labels each target by what it controls', () => {
    const p = project();
    expect(targetLabel(p, cat, { kind: 'chanVol', id: 7001 })).toMatch(/^Lead · /);
    expect(targetLabel(p, cat, targets[2])).toMatch(/^Lead · /);
    expect(targetLabel(p, cat, { kind: 'keys', chanId: 7002, param: 'release' })).toMatch(/^Piano · /);
    expect(targetLabel(p, cat, { kind: 'clipGain', id: 7003 })).toContain(' · ');
  });
});

describe('segment shapes', () => {
  it('match the engine on the shared reference values', () => {
    const doc = JSON.parse(curvesJson) as { cases: { shape: CurveShape; tension: number; f: number; g: number }[] };
    expect(doc.cases.length).toBeGreaterThan(100);
    for (const c of doc.cases) expect(Math.abs(curveAt(c.shape, c.tension, c.f) - c.g), `${c.shape} ${c.tension} ${c.f}`).toBeLessThan(1e-9);
  });
  it('shape the segment that ends at a point, and old points stay straight', () => {
    expect(valueAt([{ t: 0, v: 0 }, { t: 4, v: 1 }], 1)).toBeCloseTo(0.25, 9);
    expect(valueAt([{ t: 0, v: 0 }, { t: 4, v: 1, shape: 'hold' }], 3.99)).toBe(0);
    expect(valueAt([{ t: 0, v: 0 }, { t: 4, v: 1, shape: 'hold' }], 4)).toBe(1);
    expect(valueAt([{ t: 0, v: 0 }, { t: 4, v: 1, tension: 1 }], 2)!).toBeLessThan(0.05);
  });
  it('keeps the shapes when points are sorted', () => {
    expect(sortPoints([{ t: 4, v: 1, shape: 'stairs', tension: 0.5 }, { t: 0, v: 0 }])).toEqual([{ t: 0, v: 0 }, { t: 4, v: 1, shape: 'stairs', tension: 0.5 }]);
  });
});

describe('point values in the control\'s unit', () => {
  const p = sketchProject(cat);
  it('shows and reads volume in dB and pan as L / R', () => {
    const vol: AutoTarget = { kind: 'insertVol', id: p.inserts[1].id };
    const v = parseAutoValue(p, cat, vol, '-6 dB')!;
    expect(autoValueText(p, cat, vol, v)).toBe('-6.0 dB');
    expect(parseAutoValue(p, cat, vol, '-inf')).toBe(0);
    const pan: AutoTarget = { kind: 'insertPan', id: p.inserts[1].id };
    expect(autoValueText(p, cat, pan, parseAutoValue(p, cat, pan, '25 L')!)).toBe('25L');
    expect(autoValueText(p, cat, pan, 0.5)).toBe('C');
  });
  it('reads kHz and rejects text that is no number', () => {
    const fx = p.inserts.flatMap(m => m.fx).find(f => f.type === 'eq')!;
    const f: AutoTarget = { kind: 'fx', fxId: fx.id, param: 'band:0:f' };
    expect(autoValueText(p, cat, f, parseAutoValue(p, cat, f, '1.2k')!)).toBe('1.20 kHz');
    expect(parseAutoValue(p, cat, f, 'loud')).toBeNull();
  });
  it('reads back what a centred pan and an EQ band Q show, so they can be typed in', () => {
    const pan: AutoTarget = { kind: 'insertPan', id: p.inserts[1].id };
    expect(parseAutoValue(p, cat, pan, 'C')).toBeCloseTo(0.5);
    expect(parseAutoValue(p, cat, pan, 'centre')).toBeCloseTo(0.5);
    const fx = p.inserts.flatMap(m => m.fx).find(f => f.type === 'eq')!;
    const q: AutoTarget = { kind: 'fx', fxId: fx.id, param: 'band:0:q' };
    const shown = autoValueText(p, cat, q, 0.4);
    expect(shown.startsWith('Q ')).toBe(true);
    expect(autoValueText(p, cat, q, parseAutoValue(p, cat, q, shown)!)).toBe(shown);
  });
});

describe('a target outside its automation clips (engine drive_value)', () => {
  const span = (start: number, len: number, v0: number, v1: number) => ({ start, end: start + len, offset: 0, points: [{ t: 0, v: v0 }, { t: len, v: v1 }] });
  it('holds the first clip\'s first value before it, not the static value', () => {
    const one = [span(16, 8, 0, 1)];
    expect(spansValue(one, 0)).toBe(0);
    expect(spansValue(one, 15.9)).toBe(0);
    expect(spansValue(one, 20)).toBeCloseTo(0.5, 9);
  });
  it('holds where the last clip ended between clips and after the last one', () => {
    const two = [span(2, 2, 0, 0.25), span(8, 2, 1, 0.75)];
    expect(spansValue(two, 0)).toBe(0);
    expect(spansValue(two, 6)).toBe(0.25);
    expect(spansValue(two, 9)).toBeCloseTo(0.875, 9);
    expect(spansValue(two, 12)).toBe(0.75);
  });
  it('is null only without clips', () => {
    expect(spansValue([], 4)).toBeNull();
  });
});

describe('typing a value into a control (writeTargetOps)', () => {
  it('writes the value readTarget reads back, for every target the project holds', () => {
    const p0 = project();
    const ins = p0.inserts[1], fx = p0.inserts.flatMap(m => m.fx)[0];
    const all: AutoTarget[] = [...targets, { kind: 'insertVol', id: ins.id }, { kind: 'insertPan', id: ins.id }, { kind: 'trackVol', id: p0.tracks[0].id }, { kind: 'mix', fxId: fx.id }];
    for (const t of all) {
      const cur = readTarget(p0, t) ?? denormalize(p0, cat, t, 0.5);
      const want = denormalize(p0, cat, t, normalize(p0, cat, t, cur) > 0.5 ? 0.25 : 0.75);
      const ops = writeTargetOps(p0, t, want);
      expect(ops, targetKey(t)).not.toBeNull();
      expect(readTarget(applyAll(p0, ops!), t), targetKey(t)).toBeCloseTo(want, 9);
    }
  });
  it('leaves everything else in the edited object alone', () => {
    const p0 = project(), ins = p0.inserts[1];
    const p1 = applyAll(p0, writeTargetOps(p0, { kind: 'insertVol', id: ins.id }, 0.3)!);
    expect({ ...p1.inserts.find(m => m.id === ins.id)!, vol: ins.vol }).toEqual(ins);
  });
  it('has nothing to write for a hosted plugin parameter, a missing target or a non-number', () => {
    const p0 = project();
    expect(writeTargetOps(p0, { kind: 'plugin', fxId: 1, paramId: 0 } as AutoTarget, 0.5)).toBeNull();
    expect(writeTargetOps(p0, { kind: 'chanVol', id: 999999 }, 0.5)).toBeNull();
    expect(writeTargetOps(p0, { kind: 'chanVol', id: 7001 }, NaN)).toBeNull();
  });
  it('round-trips the text a control shows: typing it back keeps the value', () => {
    const p0 = project();
    for (const t of targets) {
      const v = 0.3, text = autoValueText(p0, cat, t, v).replace(/−/g, '-');
      const back = parseAutoValue(p0, cat, t, text);
      expect(back, targetKey(t) + ' ' + text).not.toBeNull();
      expect(Math.abs(back! - v), targetKey(t) + ' ' + text).toBeLessThan(0.02);
    }
  });
});

describe('automation of a mixer insert\'s stereo width', () => {
  const p = project();
  const ins = p.inserts[1];
  const w: AutoTarget = { kind: 'insertWidth', id: ins.id };

  it('maps width 0..2 onto 0..1 like the engine (midi_cc.rs, rt.rs InsWidth): 100 % is the middle', () => {
    expect(normalize(p, cat, w, 1)).toBe(0.5);
    expect(normalize(p, cat, w, 0)).toBe(0);
    expect(normalize(p, cat, w, 2)).toBe(1);
    expect(denormalize(p, cat, w, 0.75)).toBe(1.5);
    expect(targetKey(w)).not.toBe(targetKey({ kind: 'insertPan', id: ins.id }));
  });

  it('reads, writes, names and types the value as the knob shows it', () => {
    expect(readTarget(p, w)).toBe(ins.width ?? 1);
    // an old project without a width reads as unchanged (100 %)
    const old = { ...p, inserts: p.inserts.map(m => (m.id === ins.id ? { ...m, width: undefined } : m)) };
    expect(readTarget(old, w)).toBe(1);
    const next = applyAll(p, writeTargetOps(p, w, 0.4)!);
    expect(next.inserts.find(m => m.id === ins.id)!.width).toBe(0.4);
    expect(targetLabel(p, cat, w)).toContain(' · Stereo width');
    expect(autoValueText(p, cat, w, 0)).toBe('mono');
    expect(autoValueText(p, cat, w, 0.75)).toBe('150%');
    expect(parseAutoValue(p, cat, w, '150 %')).toBeCloseTo(0.75, 9);
    expect(parseAutoValue(p, cat, w, 'mono')).toBe(0);
    expect(parseAutoValue(p, cat, w, '300')).toBe(1);
  });

  it('puts its clip with the insert\'s other automation', () => {
    expect(homeTrack(p, w)).toBe(homeTrack(p, { kind: 'insertPan', id: ins.id }));
  });
});

// ---- ops are plain data (a store proxy does not survive structuredClone) ----

/** The sketch with the nested payloads guaranteed: effects, a send, an EQ and a clip warp array.
 * Wrapped in a real store proxy, every nested object the ops carry stays a proxy — exactly what
 * the engine boundary refuses ("could not be cloned"). */
function nestedProject(): Project {
  const p = project();
  const m = p.inserts[6];
  m.fx = [...m.fx, { id: 8001, type: 'delay', params: { fb: 0.3 }, mix: 0.35, bypass: false } as Project['inserts'][number]['fx'][number]];
  m.sends = [{ to: p.inserts[7].id, gain: 0.4 }];
  m.eq = { on: true } as Project['inserts'][number]['eq'];
  (p.clips.find(c => c.id === 7003) as Clip).warp = [];
  return p;
}

describe('ops the automate paths send stay plain (structuredClone refuses a store proxy)', () => {
  it('writeTargetOps payloads clone for every target, with the project a store proxy', () => {
    const [P] = createStore(nestedProject()) as unknown as [Project];
    const ins = P.inserts[6];
    const fxId = ins.fx[0]!.id;
    const fxParam = cat.types[ins.fx[0]!.type]!.params[0]!.id;
    const targets: AutoTarget[] = [
      { kind: 'insertVol', id: ins.id },
      { kind: 'insertPan', id: ins.id },
      { kind: 'insertWidth', id: ins.id },
      { kind: 'insertEq', id: ins.id, param: 'mid' },
      { kind: 'mix', fxId },
      { kind: 'fx', fxId, param: fxParam },
      { kind: 'trackVol', id: P.tracks[0].id },
      { kind: 'chanVol', id: 7001 },
      { kind: 'chanPan', id: 7001 },
      { kind: 'synth', chanId: 7001, param: 'flt_cutoff' },
      { kind: 'keys', chanId: 7002, param: 'release' },
      { kind: 'clipGain', id: 7003 },
      { kind: 'clipPan', id: 7003 },
    ];
    for (const t of targets) {
      const ops = writeTargetOps(P, t, 0.5);
      expect(ops).not.toBeNull();
      expect(() => structuredClone(ops)).not.toThrow();
    }
  });

  it('createAutomationOps payloads clone from a proxy project and still apply', () => {
    const [P] = createStore(nestedProject()) as unknown as [Project];
    let next = 9000;
    const r = createAutomationOps(P, cat, { kind: 'chanVol', id: 7001 }, 'Lead · Volume', '#e0a44a', 0, 16, () => next++);
    expect(() => structuredClone(r.ops)).not.toThrow();
    const q = applyAll(project(), structuredClone(r.ops));
    expect(q.automations?.length).toBe(1);
    expect(q.automations?.[0].target).toEqual({ kind: 'chanVol', id: 7001 });
  });
});
