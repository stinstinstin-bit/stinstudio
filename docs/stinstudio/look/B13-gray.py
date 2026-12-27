import re,shutil,subprocess
base=open('B12.js').read()
def tok(s,**k):
    i=s.index('light:{'); j=s.index('}',i); blk=s[i:j]
    for a,b in k.items():
        blk,n=re.subn(r"(?<![a-z0-9A-Z])"+a+r":'[^']*'",f"{a}:'{b}'",blk); assert n,a
    return s[:i]+blk+s[j:]
V={'G1':dict(well='#dfdde0',wline='#c6c3c8',sink='#0c0a0b',sdim='#4f494e',sgrid='#cbc8cd',sacc='#e0107a',mesh='#ffffff',deep='#b80f66',mid='#f03a95',crest='#ffc6e0',haze='#f49cc6',nowh='#7a0040'),
'G2':dict(well='#46454b',wline='#35343a',sink='#ffffff',sdim='#d6d3d9',sgrid='#59585f',sacc='#ff5aa9',mesh='#ffe0ef',deep='#7d1450',mid='#f5338f',crest='#ffe0ef',haze='#9c3a6d',nowh='#4a0d30')}
for n,k in V.items():
    open(n+'.js','w').write(tok(base,**k)); shutil.copy('B12-common.js',n+'-common.js')
    open(n+'-main.html','w').write(open('B12-main.html').read().replace('B12',n)); open(n+'-shot.cjs','w').write(open('B12-shot.cjs').read().replace('B12',n))
    subprocess.run(['node',n+'-shot.cjs','main'],stdout=subprocess.DEVNULL,check=True)
    subprocess.run(['sips','-Z','2000',f'look-{n}-main.png','--out',f'v-{n}.png'],stdout=subprocess.DEVNULL)
    subprocess.run(['sips','-c','720','2760','--cropOffset','1285','440',f'look-{n}-main.png','--out',f'c-{n}.png'],stdout=subprocess.DEVNULL)
