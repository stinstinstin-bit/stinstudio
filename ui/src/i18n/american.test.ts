import { describe, expect, it } from 'vitest';
import { en } from './en';

// The app speaks American English. British spellings of words this app is likely to use, by stem.
const BRITISH = new RegExp('\\b(?:' + [
  'colour\\w*', '(?:re)?cent(?:re|red|ring|res)', 'gr[e]y(?!hound)\\w*', 'favourit\\w*', 'behaviour\\w*', 'neighbour\\w*', 'flavour\\w*', 'honour\\w*', 'labour\\w*', 'rumour\\w*', 'humour\\w*', 'armour\\w*', 'vapour\\w*', 'harbour\\w*',
  // -ise / -yse verbs, listed so that "noise", "precise", "exercise" and "promise" pass
  '(?:equal|normal|organ|quant|harmon|synchron|recogn|minim|maxim|custom|initial|optim|summar|random|visual|emphas|special|human|local|final|categor|memor|priorit|stabil|util|real|apolog|character|general|personal|modern|neutral|standard|central|serial|digit|polar|ideal|energ|critic|patron|capital|crystall|vocal|tonal|tokenis|author|global|fantas|penal|parametr|discret|satir)is(?:e|es|ed|er|ers|ing|ation|ations)',
  '(?:anal|paral|catal)ys(?:e|ed|er|ers|es|ing)(?<!analyses)', 'catalogu(?:e|es|ed|ing)', 'dialogue box\\w*', '(?:kilo|centi|milli)?(?:met|lit)res?', 'artefact\\w*', 'programme[sd]?\\b', 'whilst', 'amongst', 'learnt', 'spelt', 'burnt', 'dreamt',
  '(?:un)?(?:label|cancel|travel|model|signal|level|channel|tunnel|fuel|dial|total|marvel)l(?:ed|ing|er|ers)\\b(?<!cancellation)', 'judgement\\w*', 'licence\\w*', 'practis\\w+', 'defence\\w*', 'offence\\w*', 'cheque\\w*', 'mould\\w*', 'plough\\w*', 'ageing', 'sceptic\\w*', 'aluminium', 'fibre\\w*', 'theatre\\w*', 'sombre', 'jewellery', 'enrol', 'fulfil', 'skilful\\w*', 'towards', 'afterwards', 'tyre\\w*', 'draught\\w*', 'per cent',
].join('|') + ')\\b', 'i');

export const british = (s: string): string | null => s.match(BRITISH)?.[0] ?? null;

describe('American spelling', () => {
  it('knows a British word from one that only looks like it', () => {
    for (const w of ['Equaliser', 'Colour theme', 'the centre line', 'normalised', 'grey', 'Cancelled', 'analysing', 'licence', 'favourites', 'levelled']) expect(british(w), w).not.toBeNull();
    for (const w of ['Equalizer', 'color', 'center', 'noise', 'precise', 'exercise', 'canceled', 'analyses', 'license', 'raised', 'promise', 'enterprise']) expect(british(w), w).toBeNull();
  });
  it('every English text in the app is American', () => {
    const bad = Object.entries(en).filter(([k]) => k !== 'd.theme.burnt' /* a look's name, as an adjective */).flatMap(([k, v]) => { const w = british(v.replace(/\{\w+\}/g, '')); return w ? [`${k}: "${w}" in "${v}"`] : []; });
    expect(bad.join('\n')).toBe('');
  });
});
