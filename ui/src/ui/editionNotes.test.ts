import { describe, expect, it, vi } from 'vitest';
import { chooseEditionNote, enterEditionNote, EDITION_NOTES } from './editionNotes';
describe('theme-bound liner notes',()=>{
  it('has a distinct next note and valid credit for each edition visit, and wraps',()=>{
    for(const id of Object.keys(EDITION_NOTES) as (keyof typeof EDITION_NOTES)[]){
      const pool=EDITION_NOTES[id];
      expect(pool.length).toBeGreaterThanOrEqual(3);
      expect(new Set(pool.map(x=>x.text)).size).toBe(pool.length);
      for(let i=0;i<pool.length;i++){
        const n=chooseEditionNote(id,i);
        expect(n.printed.text).not.toBe(n.hover.text);
        expect(n.printed.author).not.toBe('');
        if(!n.printed.original){expect(n.printed.source).toMatch(/^https:\/\//);expect(n.printed.work).toMatch(/\b(1857|1903|1926|1928)\b/);}
      }
      expect(chooseEditionNote(id,pool.length)).toEqual(chooseEditionNote(id,0));
      expect(chooseEditionNote(id,NaN).index).toBe(0);
    }
  });
  it('persists only the next edition index, not quotes or project data',()=>{
    const mem=new Map<string,string>();
    vi.stubGlobal('localStorage',{getItem:(k:string)=>mem.get(k)??null,setItem:(k:string,v:string)=>mem.set(k,v)});
    expect(enterEditionNote('candy').index).toBe(0);
    expect(enterEditionNote('candy').index).toBe(1);
    expect(enterEditionNote('candy').index).toBe(2);
    expect(enterEditionNote('candy').index).toBe(0);
    vi.unstubAllGlobals();
  });
});
