import { VOL_UNITY, type AnyBuiltinKind, type Catalog, type Fx, type Id, type Insert, type Op, type Project } from '../api/types';
import { defaultParams } from './presets';
import { sendsOf, toMaster } from './routing';
import recipe from './octaveReturn.json';

export const OCTAVE_RETURN = recipe.name;

/** Original send preset: create a separate return, leaving the lead's effects, fader and direct
 * routing alone. All effect settings are real catalog parameters. Mute the return or set send
 * gain to zero to audition dry-only; its own FX remain fully editable. */
export function octaveReturnPlan(project: Pick<Project, 'inserts'>, catalog: Catalog, sourceId: Id, newId: () => Id): { ops: Op[]; returnId: Id } {
  const src = project.inserts.find(m => m.id === sourceId);
  if (!src || src.id === 0) throw Error('Select a non-master mixer insert to receive an octave reverb send.');
  if (!toMaster(src) && !sendsOf(src).some(s => s.gain > 0)) throw Error('Route the source to an audible dry destination first.');
  if (sendsOf(src).some(s => project.inserts.some(m => m.id === s.to && m.name.startsWith(OCTAVE_RETURN + ' · '))))
    throw Error('This insert already has an octave-up reverb return. Adjust its existing send.');
  const make = (type: AnyBuiltinKind, overrides: Record<string, number>): Fx => {
    const defs = catalog.types[type]?.params;
    if (!defs?.length) throw Error('The required built-in effects are not available.');
    for (const [id, value] of Object.entries(overrides)) {
      const d = defs.find(p => p.id === id);
      if (!d || value < d.min || value > d.max) throw Error('The installed effect does not support ' + id + '.');
    }
    return { id: newId(), type, bypass:false, mix:1, preset:null, params:{...defaultParams(catalog, type), ...overrides} };
  };
  const returnId = newId();
  const bus: Insert = { id:returnId, name: OCTAVE_RETURN + ' · ' + src.name, color:src.color,
    vol:VOL_UNITY, pan:0, width:1, muted:false, solo:false, master:true, sends:[], fx:[] };
  const effects = [make('lyric', recipe.lyric), make('reverb', recipe.reverb)];
  return { returnId, ops: [
    { op:'putInsert', insert:bus },
    ...effects.map((fx,index):Op=>({op:'putFx', insertId:returnId, fx, index})),
    { op:'putInsert', insert:{...src, sends:[...sendsOf(src), {to:returnId, gain:recipe.sendGain}]} },
  ] };
}
