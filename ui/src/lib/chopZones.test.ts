import { describe, expect, it } from 'vitest';
import {
  addZone, deleteZones, duplicateZones, editZone, moveZones, parseSfz, partsOf, resizeZones, sfzKey, withPartAdded, withPartMap,
  withPartRemoved, withParts, withPartSet, writeSfz, zoneCount, zonesOf, zoneView, hasMap, PART_DEFAULT, partUnity,
} from './chop';

// what the auto-sampler writes (chop/autosample.rs map_text): a global, a group per key, regions under it
const AUTO = `// Chop Multi, auto-sampled: 2 keys, 2 layers, 1 round robins
<global> amp_veltrack=0 volume=-3.250
<group> lokey=0 hikey=61 pitch_keycenter=60 xf_velcurve=gain
<region> sample=src11 lovel=1 hivel=96 xfout_lovel=64 xfout_hivel=96 amp_velcurve_8=0.12500 loop_mode=no_loop ampeg_release=0.3000
<region> sample=src12 lovel=64 hivel=127 xfin_lovel=64 xfin_hivel=96 loop_mode=loop_continuous loop_start=100 loop_end=47999 ampeg_release=0.3000
<group> lokey=62 hikey=127 pitch_keycenter=64
<region> sample=src13 lovel=1 hivel=127 seq_length=2 seq_position=1 trigger=release rt_decay=6
`;

// what an import writes (chop/import.rs write_map): CC defaults in <control>, a <curve>, the keyswitch range in <global>,
// every opcode on its region, the filter, envelopes and live CC modulations included
const IMPORTED = `// Chop Multi loaded from Keys.sfz (SFZ): 2 zones, 2 recordings
<control> set_hdcc1=0.5
<curve> curve_index=9 v000=0 v001=0.1 v127=1
<global> sw_lokey=24 sw_hikey=25 sw_default=24
<region> lokey=36 hikey=59 pitch_keycenter=48 sw_last=24 fil_type=hpf_2p cutoff=800 resonance=6 fileg_depth=1200 pitcheg_depth=50 cutoff_oncc74=1200 volume_oncc1=-6 volume_curvecc1=9 sample=src21
<region> lokey=60 hikey=84 pitch_keycenter=72 sw_last=25 sample=src22
`;

describe('Chop Multi: the SFZ zone map', () => {
  it('shows an imported map and keeps its other opcodes and headers through an edit', () => {
    const doc = parseSfz(IMPORTED);
    const v = zonesOf(doc).map(zoneView);
    expect(v.map(z => [z.lokey, z.hikey, z.root, z.source])).toEqual([[36, 59, 48, 21], [60, 84, 72, 22]]);
    const moved = writeSfz(moveZones(doc, [1], 2, 0));
    expect(zonesOf(parseSfz(moved)).map(zoneView).map(z => [z.lokey, z.hikey])).toEqual([[36, 59], [62, 86]]);
    for (const kept of ['<control> set_hdcc1=0.5', '<curve> curve_index=9', '<global> sw_lokey=24', 'cutoff_oncc74=1200', 'fileg_depth=1200', 'volume_curvecc1=9', 'sw_last=25'])
      expect(moved).toContain(kept);
  });

  it('reads what the engine reads: headers, inheritance, note names, key=, offsets', () => {
    const zs = zonesOf(parseSfz(AUTO));
    expect(zs).toHaveLength(3);
    const v = zs.map(zoneView);
    expect(v[0]).toMatchObject({ lokey: 0, hikey: 61, root: 60, lovel: 1, hivel: 96, volume: -3.25, loop: false, source: 11, xfoutLovel: 64, xfoutHivel: 96 });
    expect(v[1]).toMatchObject({ loop: true, xfinLovel: 64, xfinHivel: 96, source: 12 });
    expect(v[2]).toMatchObject({ lokey: 62, hikey: 127, root: 64, seqLength: 2, seqPosition: 1, release: true, source: 13 });
    expect(sfzKey('c4')).toBe(60);
    expect(sfzKey('C#4')).toBe(61);
    expect(sfzKey('eb3')).toBe(51);
    expect(sfzKey('c-1')).toBe(0);
    expect(sfzKey('200')).toBeNull();
    const k = zoneView(zonesOf(parseSfz('<control> note_offset=12\n<region> sample=src1 key=c3'))[0]);
    expect(k).toMatchObject({ lokey: 60, hikey: 60, root: 60 });
    // a new <group> clears the old group's opcodes; a <global> clears master and group
    const g = zonesOf(parseSfz('<group> lokey=40\n<region> sample=src1\n<group>\n<region> sample=src2\n<master> tune=5 <region> sample=src3 <global> pan=10 <region> sample=src4'));
    expect(g.map(z => zoneView(z).lokey)).toEqual([40, 0, 0, 0]);
    expect(zoneView(g[2]).tune).toBe(5);
    expect(zoneView(g[3])).toMatchObject({ tune: 0, pan: 10 });
    // a sample path keeps its spaces; other values stop at the first space
    expect(zonesOf(parseSfz('<region> sample=my drums/kick 1.wav lokey=36 tune=3 junk'))[0].own).toMatchObject({ sample: 'my drums/kick 1.wav', lokey: '36', tune: '3' });
  });

  it('round-trips: the written map reads back the same, comments and # lines kept', () => {
    const d = parseSfz(AUTO);
    const once = writeSfz(d);
    expect(parseSfz(once)).toEqual(parseSfz(writeSfz(parseSfz(once))));
    expect(zonesOf(parseSfz(once)).map(zoneView)).toEqual(zonesOf(d).map(zoneView));
    expect(once).toContain('// Chop Multi, auto-sampled');
    const def = '#define $K 60\n<region> sample=src1 lokey=$K';
    expect(writeSfz(parseSfz(def))).toBe('#define $K 60\n<region> sample=src1 lokey=$K\n');
    expect(writeSfz(parseSfz('<global> volume=-3'))).toBe(''); // a map without zones is no map
  });

  it('an edit changes only the zone and opcodes it touches', () => {
    const d = parseSfz(AUTO);
    const e = editZone(d, 1, { lokey: 40, hikey: 50, root: 45, tune: -12, volume: 2.5, pan: -30, loop: false, seqLength: 3, seqPosition: 2, release: true, xfinLovel: 50 });
    const zs = zonesOf(e), v = zoneView(zs[1]);
    expect(v).toMatchObject({ lokey: 40, hikey: 50, root: 45, tune: -12, volume: 2.5, pan: -30, loop: false, seqLength: 3, seqPosition: 2, release: true, xfinLovel: 50 });
    // its other opcodes, in order, and every other zone untouched
    const own = (e.items[zs[1].item] as { ops: [string, string][] }).ops.map(o => o[0]);
    expect(own.slice(0, 5)).toEqual(['sample', 'lovel', 'hivel', 'xfin_lovel', 'xfin_hivel']);
    expect(own).toContain('loop_start');
    expect(own).toContain('ampeg_release');
    expect(zoneView(zs[0])).toEqual(zoneView(zonesOf(d)[0]));
    expect(zoneView(zs[2])).toEqual(zoneView(zonesOf(d)[2]));
    expect(writeSfz(e).split('\n').filter(l => l.startsWith('<group>') || l.startsWith('<global>'))).toEqual(writeSfz(d).split('\n').filter(l => l.startsWith('<group>') || l.startsWith('<global>')));
    // `key=` is spelled out before one edge moves; an alias gives way to the name the editor writes
    const k = editZone(parseSfz('<region> sample=src1 key=60 pitch=7 gain=-2'), 0, { hikey: 64, tune: 3, volume: null });
    expect(writeSfz(k)).toBe('<region> sample=src1 tune=3 lokey=60 hikey=64 pitch_keycenter=60\n');
    // under a key offset the written number keeps the key the engine plays
    const o = editZone(parseSfz('<control> octave_offset=1\n<region> sample=src1 lokey=0 hikey=10'), 0, { lokey: 20 });
    expect(zoneView(zonesOf(o)[0]).lokey).toBe(20);
    expect(writeSfz(o)).toContain('lokey=8');
  });

  it('adds, duplicates, deletes, moves and resizes zones', () => {
    let d = parseSfz(AUTO);
    d = addZone(d, 99, 72, 72, 72);
    let zs = zonesOf(d);
    expect(zs).toHaveLength(4);
    // a group of its own: the last group's keys do not reach it, the global's level does
    expect(zoneView(zs[3])).toMatchObject({ lokey: 72, hikey: 72, root: 72, lovel: 1, hivel: 127, source: 99, volume: -3.25 });
    d = duplicateZones(d, [0, 3]);
    zs = zonesOf(d);
    expect(zs).toHaveLength(6);
    expect(zoneView(zs[1])).toEqual(zoneView(zs[0]));
    expect(zoneView(zs[5])).toEqual(zoneView(zs[4]));
    d = deleteZones(d, [1, 5]);
    expect(zonesOf(d).map(z => zoneView(z).source)).toEqual([11, 12, 13, 99]);
    // a move keeps the blocks whole and on the keyboard
    const m = moveZones(d, [0, 3], 100, 0);
    const mv = zonesOf(m).map(zoneView);
    expect(mv[3].hikey).toBe(127);
    expect(mv[0].lokey).toBe(55);
    expect(mv[0].hikey - mv[0].lokey).toBe(61);
    expect(mv[0].root).toBe(115);
    const vel = zoneView(zonesOf(moveZones(d, [0], 0, -20))[0]);
    expect([vel.lovel, vel.hivel]).toEqual([1, 96]);
    // an edge never crosses the other edge
    const r = zonesOf(resizeZones(d, [3], 'lokey', 40)).map(zoneView)[3];
    expect([r.lokey, r.hikey]).toEqual([72, 72]);
    const r2 = zonesOf(resizeZones(d, [0, 1], 'hivel', -10)).map(zoneView);
    expect([r2[0].hivel, r2[1].hivel]).toEqual([86, 117]);
    // the last zone gone: no map
    expect(writeSfz(deleteZones(d, [0, 1, 2, 3]))).toBe('');
  });
});

describe('Chop Multi: parts', () => {
  const st = { params: { mode: 1 }, multi: { sfz: '<region> sample=src1\n', from: 'Lead' } };

  it('part 1 is the map Multi always had; settings save only what differs', () => {
    expect(partsOf(st)).toEqual([{ set: PART_DEFAULT, sfz: '<region> sample=src1\n' }]);
    const a = withPartAdded(st);
    expect(a.multi).toEqual({ sfz: '<region> sample=src1\n', from: 'Lead', parts: [{ sfz: '' }] });
    const b = withPartSet(a, 1, { chan: 2, lokey: 60, level: -3, transpose: 12, mute: true });
    expect(b.multi?.parts?.[0]).toEqual({ chan: 2, lokey: 60, level: -3, transpose: 12, mute: true, sfz: '' });
    const c = withPartSet(b, 0, { solo: true, pan: -0.5 });
    expect(c.multi?.part).toEqual({ pan: -0.5, solo: true });
    // out of range is kept in range (the engine refuses the rest)
    const d = withPartSet(c, 1, { chan: 40, lokey: 100, hikey: 20, level: 30, pan: 3, transpose: -99 });
    expect(partsOf(d)[1].set).toMatchObject({ chan: 16, lokey: 100, hikey: 100, level: 12, pan: 1, transpose: -48 });
    // back to neutral: nothing written for part 1
    expect(withPartSet(c, 0, { solo: false, pan: 0 }).multi?.part).toBeUndefined();
  });

  it('each part keeps its own map; at most eight; removing moves the next part up', () => {
    let v = withPartAdded(st);
    v = withPartMap(v, 1, addZone(parseSfz(''), 7, 36, 48, 36));
    expect(partsOf(v)[1].sfz).toBe('<region> sample=src7 lokey=36 hikey=48 pitch_keycenter=36 lovel=1 hivel=127\n');
    expect(zoneCount(v)).toBe(2);
    expect(hasMap(v)).toBe(true);
    for (let i = 0; i < 10; i++) v = withPartAdded(v);
    expect(partsOf(v)).toHaveLength(8);
    const r = withPartRemoved(v, 0);
    expect(partsOf(r)).toHaveLength(7);
    expect(r.multi?.sfz).toContain('src7');
    expect(r.multi?.from).toBe('Lead');
    // a Multi with nothing left goes; the only part stays
    expect(withParts(st, [{ set: PART_DEFAULT, sfz: '' }]).multi).toBeUndefined();
    expect(partsOf(withPartRemoved(st, 0))).toHaveLength(1);
    // a part map only, part 1 empty: still a map to play
    expect(hasMap({ params: {}, multi: { sfz: '', parts: [{ sfz: '<region> sample=src1' }] } })).toBe(true);
  });

  it('a map new to an empty part of an older Multi plays at its recordings\' level; the older parts keep theirs', () => {
    // `st` is an older map (no unity): part 1 plays 12 dB under its recordings
    expect(partUnity(st, 0)).toBe(false);
    let v = withPartMap(withPartAdded(st), 1, addZone(parseSfz(''), 7, 36, 48, 36));
    expect([!!v.multi?.unity, v.multi?.part, v.multi?.parts?.[0].unity]).toEqual([false, undefined, true]);
    expect([partUnity(v, 0), partUnity(v, 1)]).toEqual([false, true]);
    // editing either part's zones, or a part's settings, changes no part's level
    v = withPartMap(v, 0, addZone(parseSfz(st.multi.sfz), 8, 60, 72, 60));
    v = withPartMap(v, 1, addZone(parseSfz(partsOf(v)[1].sfz), 9, 50, 55, 50));
    v = withPartSet(v, 1, { level: -3 });
    expect([partUnity(v, 0), partUnity(v, 1), v.multi?.parts?.[0].level]).toEqual([false, true, -3]);
    // removing part 1 moves part 2 up with its own level
    expect(withPartRemoved(v, 0).multi?.part).toEqual({ level: -3, unity: true });
    // a Multi made here: every part at its recordings' level, no part flag needed
    const made = withPartMap(withPartAdded({ params: { mode: 1 } }), 1, addZone(parseSfz(''), 7, 36, 48, 36));
    expect([made.multi?.unity, made.multi?.parts?.[0].unity]).toEqual([true, undefined]);
  });
});
