"""Add optional, map-scoped procedural materials for missing installed-map textures.
python tools/art/fill_maps.py C:/qwnext OUT/qwnext
Existing art remains untouched. Select qwnext_complete in the texture-pack menu.
These are new material interpretations, not faithful redraws of every source picture.
"""
import hashlib
import json
from pathlib import Path
import re
import struct
import sys
from zipfile import ZipFile
import numpy as np
from PIL import Image, ImageDraw

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import museum_map as mm
from inventory import pak_files


def material(name):
    name=name.lower().lstrip('+0123456789')
    if any(x in name for x in ('butn','button','switch','sw_','shoot')): return 'button'
    if any(x in name for x in ('light','lite','lamp','ceil1_')): return 'lamp'
    if any(x in name for x in ('wood','door','crate','plank')): return 'wood'
    if any(x in name for x in ('metal','tech','bolt','rivet','grate','vent','comp','base')): return 'metal'
    if any(x in name for x in ('brick','wall','city','stone','block')): return 'brick'
    if any(x in name for x in ('tile','floor','plat','ground')): return 'tile'
    return 'rock'


def draw(name,w,h):
    key=re.sub(r'^\+[0-9a-j]', '+',name.lower())
    seed=int.from_bytes(hashlib.sha256(key.encode()).digest()[:4],'little')
    n=256; y,x=mm.grid(n);u=x/n;v=y/n
    noise=mm.noise(n,1.7,seed);fine=mm.noise(n,.4,seed+1)
    kind=material(name)
    color=np.array((128,124,113),np.float32)
    if kind=='wood': c=mm.wood(n,seed,(159,113,69),(63,46,32))
    elif kind in ('metal','button','lamp'):
        c=mm.metal(n,seed,(113,122,129),.035,cloud=.035)
        edge=np.minimum.reduce([x,y,n-x,n-y]);c*=(.45+.55*mm.smooth(1,4,edge))[...,None]
        if kind in ('button','lamp'):
            center=(u>.16)&(u<.84)&(v>.16)&(v<.84)
            c[center]=(40,45,50)
            inner=(u>.25)&(u<.75)&(v>.25)&(v<.75)
            off=name.lower().startswith(('+0','+a'))
            c[inner]=(132,46,31) if off else (93,152,98) if kind=='button' else (207,211,192)
            c[(abs(v-.5)<.012)&(u>.32)&(u<.68)]=(232,222,180)
    elif kind in ('brick','tile'):
        _,edge=mm.blocks(n,4 if kind=='tile' else 2,4,0 if kind=='tile' else .5)
        c=color*(1+.055*noise+.025*fine)[...,None]
        c*=(.35+.65*mm.smooth(.6,2,edge))[...,None]
        c*=mm.relief(np.minimum(edge,6)*.22,.6)[...,None]
    else:
        c=color*(1+.11*noise+.025*fine)[...,None]
        c*=mm.relief(noise*5,.45)[...,None]
    im=Image.fromarray(np.clip(c,0,255).astype('uint8'))
    im=im.resize((max(16,round(512*w/max(w,h))),max(16,round(512*h/max(w,h)))),Image.Resampling.LANCZOS)
    return im,kind


def main():
    base,out=map(Path,sys.argv[1:3]);out.mkdir(parents=True,exist_ok=True)
    have=set()
    for p in (base/'qwnext/textures').rglob('*'):
        if p.suffix.lower() in ('.png','.jpg','.tga'): have.add(p.relative_to(base/'qwnext/textures').with_suffix('').as_posix().lower())
    for folder in (base/'qwnext/arte-v2',):
        for p in folder.glob('*.zip'):
            with ZipFile(p) as z:
                for name in z.namelist():
                    if name.startswith('qwnext/textures/') and Path(name).suffix.lower() in ('.png','.jpg','.tga'):
                        have.add(str(Path(name[len('qwnext/textures/'):]).with_suffix('')).replace('\\','/').lower())
    report=[];cache={};made=0
    files={}
    for game in ('id1','qw'):
        for pak in sorted((base/game).glob('*.pak')):
            with pak.open('rb') as stream:
                header=stream.read(12)
                if header[:4]!=b'PACK':continue
                at,size=struct.unpack_from('<ii',header,4);stream.seek(at)
                directory=stream.read(size)
                for raw,offset,length in struct.iter_unpack('<56sii',directory):
                    name=raw.split(b'\0')[0].decode('latin1').lower()
                    if name.startswith('maps/') and name.endswith('.bsp'):files[name]=(pak,offset,length)
        for path in (base/game/'maps').rglob('*.bsp'):files['maps/'+path.relative_to(base/game/'maps').as_posix().lower()]=(path,0,path.stat().st_size)
    print('maps queued',len(files),flush=True)
    for path,(file,offset,length) in sorted(files.items()):
        with file.open('rb') as stream:
            stream.seek(offset);bsp=stream.read(length)
        if not path.startswith('maps/') or not path.endswith('.bsp') or path.startswith('maps/b_'): continue
        mapname=path[5:-4]
        if not re.fullmatch(r'[a-z0-9_-]+(?:/[a-z0-9_-]+)*',mapname):continue
        if bsp[:4] not in (b'BSP2',struct.pack('<i',29)):continue
        at,size=struct.unpack_from('<ii',bsp,20);tex=bsp[at:at+size]
        if len(tex)<4:continue
        count,=struct.unpack_from('<i',tex);missing=[];eligible=0
        for i in range(count):
            off,=struct.unpack_from('<i',tex,4+i*4)
            if off<0:continue
            raw,w,h=struct.unpack_from('<16sII',tex,off);name=raw.split(b'\0')[0].decode('latin1').lower()
            if not re.fullmatch('[a-z0-9_+.-]+',name) or name.startswith(('sky','clip','trigger','skip','hint')) or not w or not h:continue
            eligible+=1
            if name in have or mapname+'/'+name in have:continue
            missing.append(name)
            dest=out/'textures/packs'/mapname/'qwnext_complete'/(name+'.jpg')
            dest.parent.mkdir(parents=True,exist_ok=True)
            key=(name,w,h)
            if key not in cache:
                cache[key]=draw(name,w,h);made+=1
            im,kind=cache[key];im.save(dest,quality=92,subsampling=0)
        report.append(dict(map=mapname,eligible=eligible,added=len(missing),textures=missing))
        print(mapname,eligible,len(missing),flush=True)
    (out/'texture-coverage.json').write_text(json.dumps(dict(procedural_materials=made,maps=report),indent=2))
    print('new unique materials',made,flush=True)


if __name__=='__main__':main()
