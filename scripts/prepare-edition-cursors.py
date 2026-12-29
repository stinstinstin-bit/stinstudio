#!/usr/bin/env python3
"""Regenerate native 32px cursor PNGs from the registered edition palette on macOS."""
from pathlib import Path
import re, subprocess, tempfile
root=Path(__file__).resolve().parent.parent
theme=(root/'ui/src/ui/theme.ts').read_text()
colors={'light':'#395d82','dark':'#ff3d9a'}
for mode, name in {'burnt':'BURNT','candy':'CANDY','press':'PRESS','afterdark':'AFTERDARK','lime':'LIME','cobalt':'COBALT','cherry':'CHERRY','gold':'GOLD'}.items():
    colors[mode]=re.search(r"const "+name+r": Print = .*?fill: '(#[0-9a-fA-F]{6})'", theme).group(1)
out=root/'ui/src/assets/edition-cursors'
out.mkdir(exist_ok=True)
dark='#0b0b0d'; light='#ffffff'
for mode,color in colors.items():
    # Precise tip at (4,4), generous transparent margins; a separate vinyl badge means clickable.
    arrow=f'<g stroke-linejoin="round"><path d="M4 4 20 14 12.8 16 10 24Z" fill="{color}" stroke="{dark}" stroke-width="3.4"/><path d="M4 4 20 14 12.8 16 10 24Z" fill="{color}" stroke="{light}" stroke-width="1.4"/></g>'
    disc=f'<g transform="translate(23 23)"><circle r="6.6" fill="{dark}" stroke="{light}" stroke-width="1.15"/><circle r="5.6" fill="none" stroke="#817985" stroke-width=".55"/><circle r="4.6" fill="none" stroke="#55515b" stroke-width=".5"/><circle r="3.6" fill="none" stroke="#a29ca7" stroke-width=".42"/><path d="M-4.9-1.9A5.4 5.4 0 0 1 1.2-5.2 M3.2 3.6A5 5 0 0 0 5 .1" fill="none" stroke="#d5cfd6" stroke-width=".64" opacity=".9"/><circle r="2.7" fill="{color}" stroke="{dark}" stroke-width=".4"/><circle r=".62" fill="{light}" stroke="{dark}" stroke-width=".3"/></g>'
    for role,extra in [('normal',''),('pointer',disc)]:
        svg='<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">'+arrow+extra+'</svg>'
        with tempfile.TemporaryDirectory() as td:
            source=Path(td)/'cursor.svg';source.write_text(svg)
            dest=out/(mode+'-'+role+'.png')
            subprocess.run(['sips','-s','format','png',str(source),'--out',str(dest)],check=True,stdout=subprocess.DEVNULL)
print('Generated',len(colors)*2,'native cursor PNGs.')
