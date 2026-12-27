const s=require('fs').readFileSync(__dirname+'/B4.js','utf8').split('const C=')[0];const [T,S]=new Function('window',s+';return [THEMES,S]')({});
const L=h=>{const c=[1,3,5].map(i=>parseInt(h.slice(i,i+2),16)/255).map(x=>x<=.04045?x/12.92:((x+.055)/1.055)**2.4);return .2126*c[0]+.7152*c[1]+.0722*c[2]},K=(a,b)=>{const[x,y]=[L(a),L(b)].sort((p,q)=>q-p);return +((x+.05)/(y+.05)).toFixed(2)};
for(const n in T){const t=T[n];console.log(n,'dim',['page','desk','sel'].map(b=>K(t.dim,t[b])),'ink/pick',K(t.ink,t.pick),'btn',K(t.onacc,t.acc),'dim on lane, accent on pick',K(t.dim,t.lane),K(t.pickink,t.pick),'notes',['drumsN','bassN','melN','mel2N'].map(b=>K(t[b],t.lane)),'acc',K(t.acc,t.page))}
console.log('clip',['drums','bass','melodic','melodic2','vocal','vocal2','fx'].map(k=>K(S.clipink,S[k])))
