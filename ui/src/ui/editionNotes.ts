import type { ThemeDef } from './theme';

export interface EditionQuote { text: string; author: string; source: string; work: string; original?: boolean }
export interface EditionNoteSelection { id: ThemeDef['id']; index: number; printed: EditionQuote; hover: EditionQuote }
const studio = (text:string):EditionQuote => ({text,author:'StinStudio',source:'original studio writing',work:'Original liner note',original:true});

// Short, directly sourced excerpts from dated public-domain US prose/speeches.
// These are editorial quotations, not artist endorsements or music/lyrics.
// Modern celebrity/DJ/producer quotations remain out of the runtime pool until
// rights and competing-DAW affiliation are cleared. Never infer a contract.
const rhythm: EditionQuote = {text:'the music is far more ancient than the words',author:'W. E. B. Du Bois',work:'The Souls of Black Folk, “Of the Sorrow Songs” (1903)',source:'https://etc.usf.edu/lit2go/203/the-souls-of-black-folk/4458/chapter-14-of-the-sorrow-songs/'};
const dance: EditionQuote = {text:'I dance wildly inside myself',author:'Zora Neale Hurston',work:'How It Feels to Be Colored Me (1928), jazz cabaret passage',source:'https://www.gutenberg.org/cache/epub/73549/pg73549-images.html'};
const build: EditionQuote = {text:'We build our temples for tomorrow',author:'Langston Hughes',work:'The Negro Artist and the Racial Mountain (1926)',source:'https://writing.upenn.edu/~afilreis/88v/hughes.html'};
const struggle: EditionQuote = {text:'If there is no struggle, there is no progress.',author:'Frederick Douglass',work:'West India Emancipation speech (1857)',source:'https://www.nps.gov/frdo/learn/historyculture/thoughts-for-all-time.htm'};

// Relevance before celebrity. Each shelf has its own curated sequence; the
// original lines are exclusively signed with our own logo, never another name.
export const EDITION_NOTES: Record<ThemeDef['id'],readonly EditionQuote[]> = {
  dark:[rhythm,studio('Find the break. Let the room do the rest.'),studio('The groove is the reason they stay.')],
  light:[build,studio('No cover art. Just the record.'),studio('Make something worth pressing.')],
  burnt:[struggle,studio('Keep the heat. Lose the noise.'),studio('Turn the rough take into the right take.')],
  candy:[studio('Sweet on the ears. Mean on the speakers.'),dance,studio('Unwrap the sample. Keep the good part.')],
  press:[build,studio('Print the story in sound.'),studio('Every record has a story. Tell yours.')],
  afterdark:[studio('Last train home. One more take.'),dance,studio('When the city goes quiet, the studio gets loud.')],
  lime:[dance,studio('Turn the cutoff till the room bends.'),studio('Make the dance floor answer back.')],
  cobalt:[studio('Patch it wrong. Find a new sound.'),build,studio('The wiring is only the beginning.')],
  cherry:[studio('The hook gets you in. The groove keeps you there.'),rhythm,studio('Let the groove carry the record.')],
  gold:[struggle,studio('Make the record, not the trophy.'),build,studio('The master is earned one take at a time.')],
};
export const chooseEditionNote=(id:ThemeDef['id'],index:number):EditionNoteSelection=>{
  const pool=EDITION_NOTES[id], at=Number.isSafeInteger(index)&&index>=0?index%pool.length:0;
  return {id,index:at,printed:pool[at],hover:pool[(at+1)%pool.length]};
};
export function enterEditionNote(id:ThemeDef['id']):EditionNoteSelection {
  const key='wave.edition.liner-note.'+id;
  let next=0;
  try { next=Number(localStorage.getItem(key)??0); } catch { /* private storage */ }
  const selected=chooseEditionNote(id,next);
  try { localStorage.setItem(key,String((selected.index+1)%EDITION_NOTES[id].length)); } catch { /* private storage */ }
  return selected;
}
export const quoteText=(q:EditionQuote)=>q.original?q.text:'“'+q.text+'”';
export const citation=(q:EditionQuote)=>q.original?q.text+' — StinStudio liner note':q.text+' — '+q.author+'. '+q.work+'. '+q.source;
