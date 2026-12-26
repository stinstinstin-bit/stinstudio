// Chop Multi's Layer-select axis, group conditions, loops and drawn envelopes as SFZ text (lib/chop.ts): what the engine
// reads (sfz.rs parse_chop) is what the editor writes, and every other opcode stays as it was.
import { describe, expect, it } from 'vitest';
import {
  defaultEnv, envOf, groupOf, groupWhen, layerAxisOf, loopsOf, parseSfz, withEnv, withGroupWhen, withLayerAxis, withLoops, withNewGroup,
  withZoneLayer, writeSfz, zoneLayer, zonesOf,
} from './chop';

const MAP = `<control> set_cc1=0
<group> ampeg_release=0.3
<region> sample=src1 lokey=36 hikey=47 pitch_keycenter=36
<region> sample=src2 lokey=48 hikey=59 pitch_keycenter=48 loop_mode=loop_sustain loop_start=100 loop_end=900
<group> lochan=2 hichan=3
<region> sample=src3 lokey=60 hikey=71
`;

describe('Chop Multi map extensions', () => {
  it('the layer axis: on a CC, by the knob, moved to another CC with every zone range, and off again', () => {
    let d = parseSfz(MAP);
    expect(layerAxisOf(d)).toBeNull();
    d = withLayerAxis(d, { cc: 1, knob: true });
    expect(layerAxisOf(d)).toEqual({ cc: 1, knob: true });
    expect(writeSfz(d)).toContain('<control> set_cc1=0 chop_layer_cc=1 chop_layer_src=knob');
    d = withZoneLayer(d, 0, 1, 64, 127);
    expect(zoneLayer(zonesOf(d)[0], 1)).toEqual({ lo: 64, hi: 127 });
    expect(writeSfz(d)).toMatch(/<region> lokey=36 hikey=47 pitch_keycenter=36 locc1=64 sample=src1/);
    d = withLayerAxis(d, { cc: 11, knob: false });
    expect(zoneLayer(zonesOf(d)[0], 11)).toEqual({ lo: 64, hi: 127 });
    expect(writeSfz(d)).not.toContain('locc1=');
    d = withLayerAxis(d, null);
    expect(layerAxisOf(d)).toBeNull();
    expect(writeSfz(d)).toContain('<control> set_cc1=0\n');
  });

  it('loops: read from loop_* and loopN_*, written back in start order, the first as standard SFZ', () => {
    let d = parseSfz(MAP);
    expect(loopsOf(zonesOf(d)[1])).toEqual([{ play: 'held', kind: 'forward', start: 100, end: 900, count: 0, xfadeMs: 0 }]);
    d = withLoops(d, 1, [
      { play: 'release', kind: 'forward', start: 2000, end: 2999, count: 0, xfadeMs: 5 },
      { play: 'held', kind: 'alternate', start: 100, end: 900, count: 3, xfadeMs: 0 },
    ]);
    const t = writeSfz(d);
    expect(t).toContain('loop_mode=loop_sustain loop_start=100 loop_end=900 loop_type=alternate loop_count=3');
    expect(t).toContain('loop2_mode=loop_release loop2_start=2000 loop2_end=2999 loop2_crossfade=0.005');
    expect(loopsOf(zonesOf(parseSfz(t))[1]).map(l => l.play)).toEqual(['held', 'release']);
    d = withLoops(d, 1, []);
    expect(writeSfz(d)).not.toMatch(/loop/);
  });

  it('drawn envelopes: absolute times in the editor, gaps in the map; each target its own egN', () => {
    let d = parseSfz(MAP);
    d = withEnv(d, 0, 'volume', { points: [{ t: 0, level: 0, shape: 0 }, { t: 0.05, level: 1, shape: 0.5 }, { t: 0.15, level: 0.25, shape: 0 }], sustain: 2, depth: 0 });
    d = withEnv(d, 0, 'pitch', defaultEnv('pitch'));
    const t = writeSfz(d);
    expect(t).toContain('eg01_time0=0 eg01_level0=0 eg01_time1=0.05 eg01_level1=1 eg01_shape1=0.5 eg01_time2=0.1 eg01_level2=0.25 eg01_sustain=2 eg01_ampeg=1');
    expect(t).toContain('eg03_pitch=1200');
    const z = zonesOf(parseSfz(t))[0];
    expect(envOf(z, 'volume')!.points.map(p => p.t)).toEqual([0, 0.05, 0.15]);
    expect(envOf(z, 'pitch')!.depth).toBe(1200);
    expect(envOf(z, 'pan')).toBeNull();
    expect(writeSfz(withEnv(parseSfz(t), 0, 'volume', null))).not.toContain('eg01_');
  });

  it('a group plays when: a keyswitch, a CC range, its turn, a random share or channels; the switch range follows', () => {
    let d = parseSfz(MAP);
    const g = groupOf(d, 0)!;
    expect(groupWhen(d, g, null).kind).toBe('always');
    expect(groupWhen(d, groupOf(d, 2)!, null)).toMatchObject({ kind: 'channel', lo: 2, hi: 3 });
    d = withGroupWhen(d, g, { kind: 'keyswitch', key: 24, cc: 0, lo: 0, hi: 0, pos: 1, len: 2 }, null);
    expect(writeSfz(d)).toContain('<group> ampeg_release=0.3 sw_last=24 sw_lokey=24 sw_hikey=24');
    d = withGroupWhen(d, groupOf(d, 2)!, { kind: 'held', key: 26, cc: 0, lo: 0, hi: 0, pos: 1, len: 2 }, null);
    expect(writeSfz(d)).toContain('sw_lokey=24 sw_hikey=26');
    expect(writeSfz(d)).not.toContain('lochan');
    d = withGroupWhen(d, g, { kind: 'cc', key: 0, cc: 64, lo: 64, hi: 127, pos: 1, len: 2 }, null);
    expect(groupWhen(d, g, null)).toMatchObject({ kind: 'cc', cc: 64, lo: 64, hi: 127 });
    // the layer axis's CC is the layer's, not the group's condition
    expect(groupWhen(d, g, 64).kind).toBe('always');
    d = withGroupWhen(d, g, { kind: 'random', key: 0, cc: 0, lo: 0, hi: 50, pos: 1, len: 2 }, null);
    expect(writeSfz(d)).toContain('lorand=0 hirand=0.5');
  });

  it('a new group keeps what the old one gave its zones', () => {
    const d = withNewGroup(parseSfz(MAP), [1]);
    const zs = zonesOf(d);
    expect(zs).toHaveLength(3);
    expect(zs[2].own).toMatchObject({ sample: 'src2', ampeg_release: '0.3' });
    expect(groupOf(d, 2)).not.toBe(groupOf(d, 0));
  });
});
