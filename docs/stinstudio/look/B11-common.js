const vg=(g,y0,y1,col,a,b)=>{const q=g.createLinearGradient(0,y0,0,y1),h=[1,3,5].map(i=>parseInt(col.slice(i,i+2),16)).join();q.addColorStop(0,`rgba(${h},${a})`);q.addColorStop(1,`rgba(${h},${b})`);return q};
// shared song data + drawing. Bars are 0-based.
function R(s){let a=s*7919+13;return()=>{a|=0;a=a+0x6D2B79F5|0;let t=Math.imul(a^a>>>15,1|a);t=t+Math.imul(t^t>>>7,61|t)^t;return((t^t>>>14)>>>0)/4294967296}}
const SEC=[['Intro',0,8],['Hook',8,24],['Verse 1',24,40],['Hook',40,56],['Verse 2',56,72],['Bridge',72,80],['Hook',80,96],['Outro',96,104]];
const T={};const KEY=[0,1,3,5,7,8,10],snap=p=>{while(!KEY.includes(((p%12)+12)%12))p--;return p};
function mk(id,secs,fn,lo,hi){const notes=[],clips=[];secs.forEach(([a,b,n])=>{clips.push({a,b,n});for(let i=a;i<b;i++)fn(i,i-a,b-a,n,(t,l,p)=>notes.push([i+t/16,l/16,p]))});T[id]={k:'midi',notes,clips,lo,hi}}
mk('kick',[[8,24,'Kick hook'],[24,40,'Kick verse'],[40,56,'Kick hook'],[56,72,'Kick verse'],[80,96,'Kick hook']],(i,j,n,nm,N)=>{const h=nm.includes('hook');(j%2?(h?[0,5,11]:[3,10]):(h?[0,7,10]:[0,10])).forEach(t=>N(t,1.4,0));if(j%8==7)[13,14,15].forEach(t=>N(t,.8,0))},0,0);
mk('clap',[[8,24,'Clap hook'],[24,40,'Clap verse'],[40,56,'Clap hook'],[56,72,'Clap verse'],[76,80,'Roll'],[80,96,'Clap hook']],(i,j,n,nm,N)=>{if(nm=='Roll'){const d=[8,4,2,1][j];for(let t=0;t<16;t+=d)N(t,d*.6,1);return}N(8,1.6,1);if(j%4==3){N(14,1,0);N(15,.8,0)}if(nm.includes('hook')&&j%2)N(3,1,0)},0,1);
mk('hats',[[4,8,'In'],[8,24,'Hats hook'],[24,40,'Hats verse'],[40,56,'Hats hook'],[56,72,'Hats verse'],[80,96,'Hats hook'],[96,100,'Out']],(i,j,n,nm,N)=>{for(let t=0;t<16;t+=2){if(j%4==1&&t==12){[12,12.67,13.33,14,14.67,15.33].forEach((x,q)=>N(x,.5,1+q%3))}else if(j%4==1&&t==14){}else if(j%4==3&&t>=8&&t<12){N(t,.6,2);N(t+1,.6,3)}else N(t,.9,1)}if(nm.includes('hook')&&j%2==0)N(6,2,0)},0,3);
const root=[5,1,8,3];
mk('sub',[[8,24,'808 hook'],[24,40,'808 verse'],[40,56,'808 hook'],[56,72,'808 verse'],[80,96,'808 hook']],(i,j,n,nm,N)=>{const p=root[(j>>1)%4];if(j%2==0){N(0,nm.includes('hook')?6:9,p);N(nm.includes('hook')?7:10,nm.includes('hook')?8:5.5,p)}else{N(0,4,p);N(5,5,p);N(11,3,p+(j%4==3?7:3));N(14,1.8,p+(j%8==7?12:5))}},1,16);
const mel=[[0,2,12],[2,2,15],[4,3,19],[7,1,17],[8,3,15],[11,2,12],[13,3,10]],mel2=[[0,3,13],[3,3,17],[6,2,20],[8,2,19],[10,2,17],[12,4,15]];
mk('lead',[[0,8,'Lead intro'],[8,24,'Lead hook'],[32,40,'Lead verse'],[40,56,'Lead hook'],[64,72,'Lead verse'],[80,96,'Lead hook'],[96,104,'Lead outro']],(i,j,n,nm,N)=>{const v=!nm.includes('hook');(j%2?mel2:mel).forEach(([t,l,p],q)=>{if(v&&q%2)return;N(t,v?l+1:l*.92,snap(p+(j%4>1?-2:0)+(j%8==7&&q>3?7:0)))})},8,27);
const ch=[[5,12,15,20],[1,8,13,17],[8,12,15,20],[3,10,15,19]];
mk('pad',[[0,8,'Pad intro'],[8,24,'Pad hook'],[24,40,'Pad verse'],[40,56,'Pad hook'],[56,72,'Pad verse'],[72,80,'Pad bridge'],[80,96,'Pad hook'],[96,104,'Pad outro']],(i,j,n,nm,N)=>{if(j%2==0)ch[(j>>1)%4].forEach(p=>N(0,31.4,p))},1,20);
const au=(id,c,t)=>T[id]={k:'audio',t,clips:c.map(([a,b,n],i)=>({a,b,n,s:i+id.length*31}))};
au('perc',[[8,24,'Perc loop 140'],[24,32,'Perc loop 140'],[40,56,'Perc loop 140'],[56,64,'Perc loop 140'],[80,96,'Perc loop 140']],'perc');
au('vox',[[8,24,'Hook take 4'],[24,32,'Verse 1 take 2'],[32,40,'Verse 1 take 6'],[40,56,'Hook take 4'],[56,66,'Verse 2 take 3'],[66,72,'Punch in'],[73,80,'Bridge 1'],[80,96,'Hook take 4']],'vox');
au('dbl',[[8,24,'Hook double L+R'],[28,32,'Double'],[36,40,'Double'],[40,56,'Hook double L+R'],[60,64,'Double'],[68,72,'Double'],[80,96,'Hook double L+R']],'vox');
au('stack',[[16,24,'Hook harmony'],[48,56,'Hook harmony'],[76,80,'Oohs'],[80,96,'Hook harmony']],'sus');
au('adl',[[6,8,'Yeah'],[11,12,'Uh'],[15,16.5,'Woah'],[19,20,'Ay'],[22.5,24,'Woah'],[27,28,'Ay'],[31,32.5,'Let it go'],[35,36,'Uh'],[38.5,40,'Yeah'],[43,44,'Uh'],[47,48.5,'Woah'],[51,52,'Ay'],[54.5,56,'Woah'],[59,60,'Uh'],[62.5,64,'Yeah'],[67,68,'Ay'],[70.5,72,'Let it go'],[83,84,'Uh'],[87,88.5,'Woah'],[91,92,'Ay'],[94.5,98,'Yeah (long)']],'adl');
au('fx',[[0,5,'Vinyl air'],[6,8,'Riser'],[8,11,'Impact'],[38,40,'Riser'],[40,43,'Impact'],[70,72,'Tape stop'],[76,80,'Riser long'],[80,84,'Impact'],[96,104,'Vinyl air']],'fx');
const AUTO=[[0,.18],[7,.32],[8,.72],[23,.78],[24,.38],[36,.42],[40,.74],[55,.8],[56,.36],[70,.45],[72,.12],[79.5,.95],[80,.78],[96,.7],[104,.08]];
function amp(t,c,b,r){const x=b-c.a,L=c.b-c.a,e=Math.min(1,x*12,(L-x)*12);let v;
 if(t=='vox'){const ph=(x%4)/4,on=ph<.40||(ph>.46&&ph<.90);const sy=Math.floor(x*7),h=R(sy+c.s*97)();v=on?(.32+.68*h)*Math.pow(Math.abs(Math.sin(Math.PI*x*7)),.45)*(h<.1?.2:1):.015}
 else if(t=='perc'){const s=x*8%1,q=R((Math.floor(x*8)%16)+5)();v=Math.exp(-s*4)*(.2+.8*q*q)}
 else if(t=='sus'){v=(.45+.3*Math.sin(x*1.57)**2)*Math.min(1,(x%4)*2.5,(4-x%4)*1.6)}
 else if(t=='adl'){v=Math.sin(Math.PI*Math.min(1,x/L))**.5*Math.exp(-1.6*Math.max(0,x/L-.3))*(.5+.5*Math.abs(Math.sin(x*11+c.s)))}
 else{v=c.n.startsWith('Riser')?Math.pow(x/L,1.7):c.n.startsWith('Vinyl')?.13:Math.exp(-x*(c.n=='Impact'?1.5:.9))}
 return Math.max(.012,v*e*(.72+.28*r()))}
// peaks as a real file gives them: a noisy signal under a performed envelope, at 1 ms, then min/max per pixel column
const BAR=240/140,SR=1000,PCM={};
function pcm(c,t){const key=t+c.s+c.n;if(PCM[key])return PCM[key];const r=R(c.s*17+t.length*5+3),n=Math.ceil((c.b-c.a)*BAR*SR),e=new Float32Array(n);
 const hit=(at,len,amp,att,curve)=>{const i0=Math.round(at*SR),L=Math.round(len*SR),A=Math.max(1,att*SR);for(let i=0;i<L*1.5&&i0+i<n;i++){if(i0+i<0)continue;const v=amp*Math.min(1,i/A)*(i<L*.55?1-.25*i/L:Math.exp(-(i-L*.55)/(L*curve)));if(v>e[i0+i])e[i0+i]=v}};
 const syll=(at,end,loud)=>{let x=at;while(x<end-.05){const big=r(),len=big<.18?.30+.25*r():.09+.13*r(),acc=r()<.27?1:.42+.42*r();if(r()<.5)hit(x-.012,.022,loud*acc*(.5+.5*r()),.002,.3);hit(x,len,loud*acc,.012+.02*r(),.22);x+=len*(.82+.3*r());if(r()<.16)x+=.05+.10*r()}};
 if(t=='vox'){let x=.02+.1*r();const T=n/SR;while(x<T-.3){const L=Math.min(T-x-.06,(r()<.3?2.1:3)*(.8+.3*r())),loud=.62+.38*r();syll(x,x+L,loud);hit(x+L-.12,.42,loud*.72,.02,.35);x+=L+.16+.34*r();if(r()<.8)hit(x-.16,.12,.07+.05*r(),.05,.4)}}
 else if(t=='perc'){const v=[1,.16,.34,.2,.62,.14,.46,.28,.85,.2,.3,.52,.6,.18,.44,.3];for(let k=0;k*BAR/16<n/SR;k++)hit(k*BAR/16+.004*r(),.028+.05*v[k%16],v[k%16]*(.75+.25*r()),.001,.55)}
 else if(t=='sus'){const T=n/SR;for(let x=0;x<T;x+=BAR)hit(x+.03*r(),BAR*.98,.5+.3*r(),.16,.16)}
 else if(t=='adl'){const T=n/SR;let x=.03;while(x<T*.72){const L=Math.min(T*.4,.16+.34*r());hit(x,L,.55+.45*r(),.012,.28);x+=L*(.95+.3*r())}hit(x-.1,T*.22,.34,.02,.45)}
 else{for(let i=0;i<n;i++){const p=i/n;e[i]=c.n.startsWith('Riser')?.04+.9*p**2.1:c.n.startsWith('Vinyl')?.05+(r()<.003?.3*r():0):c.n=='Impact'?Math.exp(-i/SR/.55)*Math.min(1,i/3):Math.exp(-i/SR/.8)}}
 const up=new Float32Array(n),dn=new Float32Array(n);let drift=1;for(let i=0;i<n;i++){if(i%9==0)drift=.42+.58*Math.pow(r(),.75);const f=Math.min(1,i/6,(n-i)/6);up[i]=e[i]*f*drift*(.55+.45*r());dn[i]=e[i]*f*drift*(.5+.45*r())}
 if(!c.n.startsWith('Vinyl')){let q=0;for(let i=0;i<n;i++)q=Math.max(q,up[i],dn[i]);q=(t=='sus'?.86:.98)/q;for(let i=0;i<n;i++){up[i]*=q;dn[i]*=q}}
 return PCM[key]=[up,dn,n]}
function wave(g,t,c,X,ppb,y,h){const px=1/(window.WZ||2),x0=Math.round(X(c.a)/px)*px+px*2,x1=X(c.b)-1.5,[up,dn,n]=pcm(c,t),m=Math.round((y+h/2)/px)*px,H=h/2;g.fillStyle='#000';
 for(let x=x0;x<x1;x+=px){const i0=Math.floor((x-x0)/ppb*BAR*SR),i1=Math.min(n,Math.max(i0+1,Math.ceil((x+px-x0)/ppb*BAR*SR)));let a=0,b=0;for(let i=i0;i<i1;i++){if(up[i]>a)a=up[i];if(dn[i]>b)b=dn[i]}a=Math.max(px/2,Math.round(Math.min(1,a)*H/px)*px);b=Math.max(px/2,Math.round(Math.min(1,b)*H/px)*px);g.fillRect(x,m-a,px,a+b)}}
function curve(g,p,w,h,o,fill){g.lineJoin=g.lineCap='round';if(fill){path(g,[[p[0][0],h+4],...p,[p[p.length-1][0],h+4]]);const t=Math.min(...p.map(q=>q[1]));g.fillStyle=vg(g,Math.max(0,t),h,o.sel,.42,.03);g.fill()}path(g,p);g.strokeStyle=o.sel;g.lineWidth=1.6;g.stroke()}
function smooth(f,w,k){const p=[];for(let x=0;x<=w;x++){let v=0;for(let j=-k;j<=k;j++)v+=f(Math.max(0,Math.min(w,x+j)));p.push([x,v/(2*k+1)])}return p}
function notes(g,tr,X,ppb,y,h,col,nh){const n=tr.hi-tr.lo,H=nh||Math.max(2,Math.min(4,h/(n+1)));g.fillStyle=col;const vr=R(tr.hi*7+3);tr.notes.forEach(([b,l,p])=>{g.globalAlpha=.78+.22*vr();const yy=n?y+(h-H)*(1-(p-tr.lo)/n):y+(h-H)/2;const x0=Math.round(X(b)*2)/2;const W0=Math.max(tr.min||2,Math.round((l*ppb-1)*2)/2);g.beginPath();g.roundRect(x0,Math.round(yy*2)/2,W0,H,Math.min(1,W0/3));g.fill()});g.globalAlpha=1}
// canvas registry
const Q=[];function cv(w,h,f,st=''){Q.push([w,h,f]);return`<canvas data-q="${Q.length-1}" style="width:${w}px;height:${h}px;display:block;flex:none;${st}"></canvas>`}
function paint(){document.querySelectorAll('[data-q]').forEach(c=>{const[w,h,f]=Q[c.dataset.q];c.width=w*2;c.height=h*2;const g=c.getContext('2d');g.scale(2,2);f(g,w,h)})}
function path(g,p){g.beginPath();p.forEach(([x,y],i)=>i?g.lineTo(x,y):g.moveTo(x,y))}
// one wavetable frame, x,m in 0..1
function wt(x,m,k){const s=Math.sin,P=2*Math.PI*x;if(k==0){let v=0;for(let n=1;n<=9;n++)v+=s(n*P)/n*Math.min(1,Math.max(0,m*9-n+2))*(1+.35*Math.cos(n*m*5));return v*.62}
 return(s(P+2.6*m*s(2*P)+1.2*m*m*s(5*P)))*(1-.15*m)+.18*m*s(7*P)}
function stackWT(g,w,h,o){const{n,dx,dy,x0,y0,W,A,k,bg,col,hi,cur}=o;for(let i=n-1;i>=0;i--){const m=i/(n-1),X=x0+dx*i,Y=y0-dy*i,p=[];for(let q=0;q<=W;q+=1)p.push([X+q,Y-A*wt(q/W,m,k)*Math.min(1,q/6,(W-q)/6)]);const c=i==cur;if(c)o.keep=p;g.strokeStyle=c?hi:col(m);g.lineWidth=c?2:1;path(g,p);g.stroke()}path(g,o.keep);g.strokeStyle=hi;g.lineWidth=2;g.stroke()}
function eqY(f){const b=(c,q,a)=>a*Math.exp(-(((f-c)/q)**2));return b(.24,.07,-4.5)+b(.587,.09,3.2)+b(.8,.13,4)-(f<.14?((.14-f)/.14)**1.6*34:0)}
function eq(g,w,h,o){const F=f=>f*w,Y=d=>h/2-d*h/30;g.fillStyle=o.grid;[.133,.233,.333,.466,.566,.666,.8,.9].forEach(f=>g.fillRect(Math.round(F(f)),0,1,h));[-12,-6,0,6,12].forEach(d=>g.fillRect(0,Math.round(Y(d)),w,1));
 const r=R(9),p=[[0,h]];let s=0;for(let x=0;x<=w;x+=2){const f=x/w;s=s*.72+(r()-.5)*.28;let v=f<.1?f*2:.5-.32*f+.1*Math.sin(f*34)*(1-f)+s*.55;p.push([x,h-Math.max(0,v)*h*(f>.93?(1-f)/.07:1)])}p.push([w,h]);path(g,p);g.fillStyle=vg(g,h*.3,h,o.sel,.34,.05);g.fill();const top=p.slice(1,-1);path(g,top);g.lineJoin='round';g.strokeStyle=o.sel;g.globalAlpha=.45;g.lineWidth=1;g.stroke();g.globalAlpha=1;
 const c=[];for(let x=0;x<=w;x++)c.push([x,Math.min(h+4,Y(eqY(x/w)))]);curve(g,c,w,h,o);
 [[.13,1],[.24,2],[.587,3],[.8,4]].forEach(([f,n])=>{const x=F(f),y=Y(eqY(f)),on=n==3;g.beginPath();g.arc(x,y,7.5,0,7);g.fillStyle=on?o.sel:o.bg;g.fill();g.strokeStyle=o.sel;g.lineWidth=1.25;g.stroke();g.fillStyle=on?o.on:o.line;g.font='500 11px '+o.font;g.textAlign='center';g.textBaseline='middle';g.fillText(n,x,y+.5)});
 g.fillStyle=o.txt;g.font='11px '+o.font;g.textBaseline='alphabetic';g.textAlign='left'}
function gr(g,w,h,o){const r=R(4),a=[],b=[[0,0]];for(let x=0;x<=w;x++){const t=(x/w*8)%1,v=Math.exp(-t*2.6)*(.7+.3*R(Math.floor(x/w*8)+2)());a.push([x,h-(.12+v*.62+r()*.05)*h]);b.push([x,Math.max(0,v-.35)*h*.5])}
 g.fillStyle=o.grid;[.25,.5,.75].forEach(q=>g.fillRect(0,Math.round(q*h),w,1));path(g,[[0,h],...a,[w,h]]);g.fillStyle=vg(g,h*.25,h,o.sel,.34,.04);g.fill();b.push([w,0]);path(g,b);g.fillStyle=vg(g,0,h*.45,o.sel,.12,.4);g.fill();path(g,b.slice(1,-1));g.strokeStyle=o.sel;g.lineWidth=1.6;g.stroke();g.setLineDash([3,3]);g.strokeStyle=o.sel;g.lineWidth=1;path(g,[[0,h*.42],[w,h*.42]]);g.stroke();g.setLineDash([])}
function filt(g,w,h,o){g.fillStyle=o.grid;[.25,.5,.75].forEach(q=>{g.fillRect(Math.round(q*w),0,1,h);g.fillRect(0,Math.round(q*h),w,1)});curve(g,smooth(x=>{const f=x/w;return Math.min(h+12,h*.45-h*.27*Math.exp(-(((f-.6)/.07)**2))+(f>.6?((f-.6)/.3)**1.5*h*.8:0))},w,3),w,h,o,1);dot(g,.6*w,h*.2,o)}
function dot(g,x,y,o){g.beginPath();g.arc(x,y,3.5,0,7);g.fillStyle=o.bg;g.fill();g.strokeStyle=o.sel;g.lineWidth=1.5;g.stroke()}
function env(g,w,h,o){g.fillStyle=o.grid;[.25,.5,.75].forEach(q=>{g.fillRect(Math.round(q*w),0,1,h);g.fillRect(0,Math.round(q*h),w,1)});const T=12,B=h-4,S=B-(B-T)*.55,a=w*.13,rl=w*.68,f=x=>x<a?B-(B-T)*(x/a)**.7:x<rl?S-(S-T)*Math.exp(-(x-a)/(w*.07)):B-(B-S)*Math.exp(-(x-rl)/(w*.075)),p=smooth(f,w,3);curve(g,p,w,h,o,1);[a,w*.38,rl].forEach(x=>dot(g,x,x>a?S:p[Math.round(x)][1],o))}
const arc=(c,r,a,b)=>{const p=t=>{const q=(t*270-225)*Math.PI/180;return[(c+r*Math.cos(q)).toFixed(2),(c+r*Math.sin(q)).toFixed(2)]},[x,y]=p(a),[X,Y]=p(b);return`M${x} ${y}A${r} ${r} 0 ${(b-a)*270>180?1:0} 1 ${X} ${Y}`};
const ic={play:'<path d="M4 2.5v11l9.5-5.5z"/>',stop:'<rect x="3" y="3" width="10" height="10"/>',rec:'<circle cx="8" cy="8" r="5"/>',loop:'<path d="M4 5h7a3 3 0 0 1 0 6H5M7 8.500 4.500 11 7 13.500" fill="none" stroke="currentColor" stroke-width="1.6"/>',metro:'<path d="M5.500 2.500h5l2.500 11H3zM8 11l4-7" fill="none" stroke="currentColor" stroke-width="1.5"/>',find:'<path d="M10.500 10.500 14 14" stroke="currentColor" stroke-width="1.6"/><circle cx="7" cy="7" r="4.300" fill="none" stroke="currentColor" stroke-width="1.6"/>',plus:'<path d="M8 3v10M3 8h10" stroke="currentColor" stroke-width="1.6"/>',back:'<path d="M3 3h2v10H3zM13 3v10L5.500 8z"/>',chev:'<path d="m5 6.500 3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.5"/>'};
const I=(n,s=16)=>`<svg width="${s}" height="${s}" viewBox="0 0 16 16" fill="currentColor" style="flex:none;display:block">${ic[n]}</svg>`;
const lights='<span style="display:flex;gap:8px">'+['#ec6a5e','#f4bf4f','#61c554'].map(c=>`<i style="width:12px;height:12px;border-radius:6px;background:${c}"></i>`).join('')+'</span>';
function mini(g,w,h,C,o={}){ // whole-song overview
 const ids=['kick','clap','hats','perc','sub','lead','pad','vox','dbl','stack','adl','fx'],rh=h/ids.length,X=b=>b/104*w;ids.forEach((id,i)=>{g.fillStyle=C[id];T[id].clips.forEach(c=>g.fillRect(X(c.a),i*rh,X(c.b)-X(c.a)-1,Math.max(1,rh-(o.gap??1))))})}
