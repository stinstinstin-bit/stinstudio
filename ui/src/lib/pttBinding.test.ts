import { describe, it, expect } from 'vitest';
import { pttChord, validPttBinding, pttChordReleased, pttBindingLabel } from './pttBinding';
const key = (code:string,mods:Partial<{altKey:boolean;shiftKey:boolean;ctrlKey:boolean;metaKey:boolean}>={}) => ({code,altKey:false,shiftKey:false,ctrlKey:false,metaKey:false,...mods});
describe('push-to-talk shortcut',()=>{
 it('accepts explicit local unused chords and extended keys, not ordinary playing or reserved keys',()=>{
   expect(pttChord(key('KeyP',{ctrlKey:true,altKey:true}))).toBe('Ctrl+Alt+KeyP');
   expect(pttChord(key('KeyA',{altKey:true,shiftKey:true}))).toBe('Alt+Shift+KeyA');
   expect(pttChord(key('F13'))).toBe('F13');
   for(const k of [key('KeyA'),key('Space'),key('F6'),key('KeyZ',{ctrlKey:true}),key('KeyM',{ctrlKey:true,altKey:true})])expect(pttChord(k)).toBe(null);
   expect(validPttBinding('Ctrl+Alt+KeyP')).toBe('Ctrl+Alt+KeyP');
   expect(validPttBinding('KeyZ')).toBe('');
   expect(pttBindingLabel('Ctrl+Alt+KeyP')).toBe('Ctrl+Alt+P');
 });
 it('ends hold on release of the chord key or any required modifier',()=>{
   const chord='Ctrl+Alt+KeyP';
   expect(pttChordReleased(chord,key('KeyP',{ctrlKey:true,altKey:true}))).toBe(true);
   expect(pttChordReleased(chord,key('AltLeft',{ctrlKey:true}))).toBe(true);
   expect(pttChordReleased(chord,key('KeyQ',{ctrlKey:true,altKey:true}))).toBe(false);
 });
});
