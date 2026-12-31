"""Rebuild a locally supplied maphub_v2 BSP as maphub_next, with fresh procedural art.

Layout remains bps's work, recovered with ericw-tools; this is NOT original geometry.
No original texture pixels are used in the generated art. Needs numpy, Pillow and
ericw-tools 2.x (bsputil with --decompile), plus the user's Quake palette.
python tools/maphub_map.py REFERENCE.bsp OUTDIR --ericw DIR [--pak FILE] [--prepare]
OUTDIR is a standalone QWNext base directory; the original installation is untouched.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile

import numpy as np
from PIL import Image, ImageDraw, ImageFont
import museum_map as mm

NAME = 'maphub_next'
# Material assignments are a visual survey of the reference, never pixel transfers.
GROUPS = {
    'brick': '1 3 9 10 42 52 68 69 85 86 97 98 104 106 109 122 124 133 155 178 187 189 199 220 221 242 249 254 261 298 300 319 321 323 339 340 341 355 376 392 393 416 436 437 438 444 494 503 506',
    'rock': '2 6 25 46 57 59 77 96 108 128 141 147 148 154 175 210 218 224 234 243 260 302 362 367 417 418 431 484',
    'wood': '30 103 123 153 176 180 228 262 275 297 327 345 346 377 404 455 456 514 516 529',
    'metal': '8 28 33 43 45 47 50 51 54 55 56 60 64 66 67 71 88 89 91 94 99 121 125 127 129 131 138 140 150 151 159 160 164 169 174 184 190 191 193 194 197 198 202 207 211 212 219 230 250 253 256 265 266 270 271 273 274 279 281 282 285 288 289 301 305 306 311 315 318 322 330 332 336 337 342 343 347 348 352 353 354 356 358 360 361 364 365 366 368 369 370 373 374 375 380 382 390 394 395 403 407 410 411 412 413 414 415 419 421 423 425 429 433 435 448 459 463 464 466 487 488 489 491 501 507 509 510 511 512 517 518 519 522 523 524 531 577',
    'plaster': '74 75 78 100 112 119 149 165 171 177 183 185 192 200 214 222 225 227 240 241 247 248 251 255 258 259 263 280 283 290 291 299 303 304 309 310 324 328 329 331 333 335 338 349 350 351 357 363 389 400 432 449 457 458 460 462 473 486 496 504 513 515 521 528',
    'tile': '35 105 117 132 134 162 208 217 226 236 257 276 287 293 295 313 316 320 334 378 379 424 426 434 467 480 482 485 492 493 508',
    'ornament': '16 17 26 40 49 58 61 62 65 70 79 84 87 93 95 120 130 135 136 137 145 146 152 161 168 179 188 204 215 229 231 233 252 264 267 269 272 277 284 296 307 317 344 359 371 381 383 384 385 386 387 391 397 398 399 402 405 408 420 427 430 439 440 441 442 443 445 446 450 451 452 453 454 465 468 469 470 471 472 474 475 490 497 498 499 502 505 525 526 527 530',
    'hazard': '4 102 158 172 203 235 476',
    'foliage': '173 182 354 422 478 479 481 483',
    'lamp': '38 101 118 139 142 143 144 156 186 208 209 213 216 245 325 326',
    'label': '34 81 82 83 92 166 196 237 238 239 278 292 294 295 308 312 388 396 401 406 409 447 461',
}
MATERIAL = {int(i): k for k, values in GROUPS.items() for i in values.split()}
MATERIAL[26]='label'
LABELS = {26:'QUAKEWORLD', 34:'QWNEXT', 81:'QW', 82:'OBAY', 83:'SOHMA', 92:'2', 166:'SECURITY\nIS EVERYONE\'S RESPONSIBILITY',
          196:'D-475KL', 239:'LEVEL 1', 278:'>', 292:'<', 295:'GARDEN', 308:'HUB', 312:'QUAKEWORLD',
          388:'EXIT', 396:'3', 401:'+', 447:'QUAKEWORLD', 461:'KENYA'}
COLORS = {27:(244,244,240), 31:(170,18,24), 32:(230,201,30), 72:(230,234,235),
          110:(2,3,5), 113:(40,43,53), 116:(220,228,230), 126:(38,39,65),
          195:(25,55,240), 205:(248,30,10), 206:(211,70,28), 223:(130,158,147),
          244:(192,171,58), 277:(162,246,255), 363:(46,48,50), 405:(252,230,135)}


def lumps(data):
    if len(data) < 124 or data[:4] not in (b'BSP2', struct.pack('<i', 29)):
        raise ValueError('expected Quake BSP29 or BSP2')
    out = []
    for i in range(15):
        at, size = struct.unpack_from('<ii', data, 4 + 8*i)
        if at < 0 or size < 0 or at + size > len(data):
            raise ValueError('BSP lump outside file')
        out.append(data[at:at+size])
    return out


def entities(raw):
    return [dict(re.findall(r'"([^"\n]*)"\s*"([^"\n]*)"', e))
            for e in re.findall(r'\{([^{}]*)\}', raw.decode('latin1'))]


def textures(raw, missing=False):
    count, = struct.unpack_from('<i', raw)
    if not 0 < count < 10000 or 4 + count*4 > len(raw):
        raise ValueError('invalid texture table')
    out = []
    for off, in struct.iter_unpack('<i', raw[4:4+count*4]):
        if off==-1 and missing:
            out.append(('',0,0)); continue
        if off < 0 or off + 40 > len(raw):
            raise ValueError('missing reference texture')
        name, w, h = struct.unpack_from('<16sII', raw, off)
        if not w or not h or w > 4096 or h > 4096 or w % 16 or h % 16:
            raise ValueError('invalid texture dimensions')
        out.append((name.split(b'\0')[0].decode('ascii'), w, h))
    return out


def names_for(tex):
    by_name = {n.lower(): i for i, (n, _, _) in enumerate(tex)}
    names = []
    for i, (n, _, _) in enumerate(tex):
        if n.startswith('+'):
            root = by_name.get(('+0'+n[2:]).lower(), i)
            names.append(n[:2] + 'mh%04d' % root)
        elif n.startswith('sky'):
            names.append('sky_mh%04d' % i)
        else:
            prefix = '*' + next((k for k in ('lava','slime','tele') if n.startswith('*'+k)), 'water') if n.startswith('*') else '{' if n.startswith('{') else ''
            names.append(prefix + 'mh%04d' % i)
    assert len(set(n.lower() for n in names)) == len(names)
    assert all(len(n) <= 15 for n in names)
    return names


def material(i, name):
    if name.startswith('sky'): return 'sky'
    if name.startswith('*lava'): return 'lava'
    if name.startswith('*slime'): return 'slime'
    if name.startswith('{'): return 'plant'
    if name.startswith('*water') or i in (119,325): return 'water'
    if name.startswith('*'): return 'portal'
    if i in COLORS: return 'color'
    return MATERIAL.get(i, 'ornament')


def art(i, name, w, h):
    """Draw from analytic shapes and seeded noise; reference texels never enter here."""
    kind = material(i, name)
    if kind=='sky':
        return Image.fromarray(np.clip(mm.TEX['sky_museum'][0](256)[:128],0,255).astype('uint8')),kind
    n = 512
    y, x = mm.grid(n)
    u, v = x/n, y/n
    seed = 17000 + i
    grain = mm.noise(n, 1.5, seed)
    fine = mm.noise(n, .35, seed+1)
    base = np.array((151,140,125), np.float32)
    c = base * (1 + grain*.045 + fine*.018)[...,None]
    if kind == 'brick':
        base = [(157,146,126),(124,134,138),(152,125,99),(112,123,132)][i%4]
        _, edge = mm.blocks(n, 2, 4, .5)
        c = np.array(base) * (1 + grain*.075 + fine*.025)[...,None]
        c *= (.30 + .70*mm.smooth(.7,3.5,edge))[...,None]
        c *= mm.relief(np.minimum(edge,9)*.32,.8)[...,None]
    elif kind == 'rock':
        base = np.array([(121,123,125),(157,146,126),(111,125,119)][i%3])
        ridge = mm.noise(n, 1.9, seed+2)
        c = base * (1 + .09*grain + .025*fine)[...,None]
        c *= mm.relief(ridge*7,.55)[...,None]
    elif kind == 'wood':
        c = mm.wood(n, seed, (171,127,78),(61,43,29))
        edge = np.minimum((u*4)%1, 1-(u*4)%1)*n/4
        c *= (.35+.65*mm.smooth(1,3,edge))[...,None]
    elif kind == 'metal':
        c = mm.metal(n, seed, (123,134,142), .035, cloud=.07)
        edge = np.minimum.reduce([x,y,n-x,n-y])
        c *= (.5+.5*mm.smooth(2,7,edge))[...,None]
        seam = (abs(u-.5)<.004) | (abs(v-.5)<.004)
        c[seam] *= .42
        for a in (.045,.955):
            for b in (.045,.955):
                d=np.hypot(u-a,v-b)
                c[d<.012]=(48,56,62); c[d<.006]=(181,188,190)
    elif kind == 'plaster':
        c = np.array([(177,173,161),(151,154,156),(176,154,126),(128,139,150)][i%4]) * (1+grain*.045+fine*.025)[...,None]
        if h < w/2: c *= (.7+.3*mm.smooth(0,.04,np.minimum(v,1-v)))[...,None]
    elif kind == 'tile':
        c = mm.marble(n,seed,(153,162,169),(107,119,134),(218,217,208),.6)
        c = mm.slabs(n,c,2,2,seed+8,joint=1.4,dark=.4)
    elif kind == 'hazard':
        stripe = ((u+v)*4)%1 < .5
        c = np.where(stripe[...,None],np.array((223,177,39)),np.array((26,31,35))) * (1+fine*.035)[...,None]
    elif kind == 'foliage':
        c = mm.mix(np.array((30,47,37)),np.array((109,134,65)),np.clip(.45+grain*.22,0,1))
        c *= mm.relief(grain*7)[...,None]
    elif kind in ('water','slime','lava','portal','sky'):
        wave=np.sin(u*25+np.sin(v*19)*2+grain*.6)*np.cos(v*19+grain*.4)
        if kind == 'water': c=mm.mix(np.array((12,49,65)),np.array((69,153,167)),mm.smooth(-.8,1,wave))
        elif kind == 'slime': c=mm.mix(np.array((20,44,13)),np.array((112,145,37)),mm.smooth(-.8,1,wave))
        elif kind == 'lava': c=mm.mix(np.array((76,15,8)),np.array((255,188,46)),mm.smooth(-.5,.8,wave))
        elif kind == 'portal':
            swirl=np.sin(np.hypot(u-.5,v-.5)*55+np.arctan2(v-.5,u-.5)*3+grain*.45)
            c=mm.mix(np.array((17,23,53)),np.array((106,180,226)),mm.smooth(-.2,1,swirl))
        else:
            c=mm.mix(np.array((19,30,55)),np.array((96,119,156)),np.clip(.30+grain*.22,0,1))
    elif kind == 'color': c=np.broadcast_to(np.array(COLORS[i]),(n,n,3)).copy()
    else:
        c = mm.metal(n,seed,(115,102,81),.035,cloud=.045)
        edge=np.minimum.reduce([x,y,n-x,n-y])
        c *= (.3+.7*mm.smooth(7,19,edge))[...,None]
        radius=np.hypot(u-.5,v-.5)
        ring=(abs(radius-.31)<.018)|(abs(radius-.34)<.005)
        c[ring]=(182,156,97)
        star=(abs(np.sin(np.arctan2(v-.5,u-.5)*(4+i%3)))<.14)&(radius<.26)&(radius>.11)
        c[star]=(159,136,87)
    if kind == 'lamp':
        c[:] = (35,43,52)
        light=(u>.12)&(u<.88)&(v>.14)&(v<.86)
        c[light]=(213,225,238) if i%3 else (242,187,96)
        c[(abs(u-.5)<.012)|(abs(v-.5)<.012)] *= .3
    im=Image.fromarray(np.clip(c,0,255).astype('uint8'))
    # Fit the physical aspect ratio; no old picture is stretched or repainted.
    size=(max(32,round(n*w/max(w,h))),max(32,round(n*h/max(w,h))))
    im=im.resize(size,Image.Resampling.LANCZOS)
    if kind == 'plant':
        im=Image.new('RGBA',size,(0,0,0,0)); d=ImageDraw.Draw(im)
        sw,sh=size
        for j in range(9):
            tip=(sw*(.12+.095*j),sh*(.12+.08*abs(j-4)))
            base=(sw*.5,sh*.94)
            d.polygon([base,(tip[0]-sw*.065,tip[1]+sh*.18),tip,(tip[0]+sw*.05,tip[1]+sh*.20)],fill=(51+6*j,94+4*j,50,255))
            d.line([base,tip],fill=(131,159,77,255),width=2)
    if kind == 'label':
        d=ImageDraw.Draw(im); d.rectangle((0,0,size[0]-1,size[1]-1),fill=(35,43,50),outline=(179,149,90),width=3)
        text=LABELS.get(i,'QW')
        fontpath=Path(__file__).resolve().parents[1]/'ui/fonts'
        fonts=list(fontpath.rglob('*.ttf'))
        font=ImageFont.truetype(str(fonts[0]),max(10,int(size[1]*.48))) if fonts else ImageFont.load_default(size=20)
        while font.getbbox(text.replace('\n',' '))[2]>size[0]*.88 and getattr(font,'size',10)>10:
            font=font.font_variant(size=font.size-1)
        d.multiline_text((size[0]/2,size[1]/2),text,font=font,anchor='mm',align='center',fill=(224,211,169),spacing=1)
    return im, kind


def miptex(im, name, w, h, pal, glow):
    palette = Image.new('P',(1,1))
    colors=pal.astype('uint8').copy()
    if not glow: colors[224:]=colors[0]
    palette.putpalette(colors.tobytes())
    mip=[]
    for k in range(4):
        small=im.resize((w>>k,h>>k),Image.Resampling.BOX)
        q=small.convert('RGB').quantize(palette=palette,dither=Image.Dither.FLOYDSTEINBERG)
        raw=np.asarray(q).copy()
        if not glow: raw[raw>=224]=0
        if im.mode=='RGBA': raw[np.asarray(small.getchannel('A'))<128]=255
        mip.append(raw.tobytes())
    off=40; offsets=[]
    for m in mip: offsets.append(off); off+=len(m)
    return name,struct.pack('<16s6I',name.encode(),w,h,*offsets)+b''.join(mip)


def skybox(folder):
    folder.mkdir(parents=True,exist_ok=True)
    # Reuse the Museum's directional sky renderer with a new sun and noise field.
    sun,cube=mm.SUN,mm.CUBE
    try:
        mm.SUN=(145.0,8.0)
        mm.CUBE=np.random.default_rng(8301).random(64**3,np.float32)
        with tempfile.TemporaryDirectory() as tmp:
            for side in ('ft','bk','up','dn','rt','lf'):
                mm.make_sky_face((side,512,tmp))
                shutil.copyfile(Path(tmp)/('museum_'+side+'.png'),folder/(NAME+'_'+side+'.png'))
    finally: mm.SUN,mm.CUBE=sun,cube


def run(exe, args, cwd):
    log=cwd/(exe.stem+'.log')
    with log.open('w',encoding='utf8') as f:
        result=subprocess.run([str(exe),*map(str,args)],cwd=cwd,stdout=f,stderr=subprocess.STDOUT)
    print(log.read_text(encoding='utf8',errors='replace')[-2000:],flush=True)
    if result.returncode: raise RuntimeError(f'{exe.name} failed; see {log}')


def contents(parts, points, hull):
    """Classify test points against the world's BSP or standing-player hull."""
    planes=np.frombuffer(parts[1],dtype='<f4').reshape(-1,5)[:,:4]
    width=11 if hull==0 else 3
    nodes=np.frombuffer(parts[5 if hull==0 else 9],dtype='<i4').reshape(-1,width)
    head=struct.unpack_from('<i',parts[14],36+4*hull)[0]
    at=np.full(len(points),head,dtype=np.int64)
    for _ in range(len(nodes)+1):
        active=np.flatnonzero(at>=0)
        if not len(active): break
        if at[active].max()>=len(nodes): raise ValueError('node outside BSP')
        node=nodes[at[active]]; plane=planes[node[:,0]]
        back=(np.einsum('ij,ij->i',points[active],plane[:,:3])<plane[:,3]).astype(int)
        at[active]=node[np.arange(len(active)),1+back]
    else: raise ValueError('cycle in BSP')
    if hull==0:
        leaves=np.frombuffer(parts[10],dtype='<i4').reshape(-1,11)
        return leaves[-at-1,0]
    return at


def verify(reference, output, names):
    before,after=lumps(reference),lumps(output)
    a,b=entities(before[0]),entities(after[0])
    assert Counter(e.get('classname') for e in a)==Counter(e.get('classname') for e in b), 'entities changed'
    for old,new in zip(a[1:],b[1:]):
        expected={k:v.replace('andeh says: noob.','QWNext: keep practising.') if k=='message' else v for k,v in old.items()}
        assert expected==new,('entity fields changed',old,new)
    assert len(before[14])==len(after[14]), 'brush model count changed'
    output_textures=textures(after[2],missing=True)
    assert set(n for n,_,_ in output_textures) <= set(names)|{''}, 'unexpected texture'
    spawns=np.array([[float(v) for v in e['origin'].split()] for e in a
                     if e.get('classname','').startswith('info_player')])
    assert np.array_equal(contents(before,spawns,1),contents(after,spawns,1)), 'spawn collision changed'
    bounds=np.frombuffer(before[14][:24],dtype='<f4').reshape(2,3)
    points=np.random.default_rng(619).uniform(bounds[0],bounds[1],(20000,3))
    collision={str(h):int(np.count_nonzero(contents(before,points,h)!=contents(after,points,h))) for h in (0,1)}
    return dict(entities=len(b),brush_models=len(after[14])//64,textures=sum(bool(n) for n,_,_ in output_textures),
                geometry='layout by bps',art='new procedural textures',
                world_contents_mismatches_out_of_20000=collision,
                runtime_playtest=False)


def compile_map(source, names, work, maps, ericw):
    exe=lambda n:ericw/(n+('.exe' if (ericw/(n+'.exe')).exists() else ''))
    run(exe('qbsp'),['-threads','6','-bsp2','-nopercent','-leaktest',NAME+'.map'],work)
    run(exe('vis'),['-threads','6','-fast',NAME+'.bsp'],work)
    run(exe('light'),['-threads','6','-lit','-soft','1',NAME+'.bsp'],work)
    run(exe('bsputil'),['--replace-textures',NAME+'.wad',NAME+'.bsp'],work)
    report=verify(source,(work/(NAME+'.bsp')).read_bytes(),names)
    report['geometry']='recovered and recompiled; layout by bps'
    for ext in ('.bsp','.lit'): shutil.copyfile(work/(NAME+ext),maps/(NAME+ext))
    (work.parent/'verification.json').write_text(json.dumps(report,indent=2))
    print(json.dumps(report,indent=2))


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('reference',type=Path);p.add_argument('out',type=Path)
    p.add_argument('--ericw',required=True,type=Path);p.add_argument('--pak',type=Path,default=Path(mm.PAK))
    p.add_argument('--prepare',action='store_true')
    a=p.parse_args(); a.out=a.out.resolve();a.ericw=a.ericw.resolve()
    source=a.reference.read_bytes(); parts=lumps(source); tex=textures(parts[2]); names=names_for(tex)
    # Index assignments describe this specific map, not arbitrary BSP files.
    if len(tex)!=578 or tex[0][0]!='AzEbRagI8OhBSni': raise ValueError('this generator requires maphub_v2')
    work=a.out/'source';work.mkdir(parents=True,exist_ok=True)
    maps=a.out/'qwnext/maps';maps.mkdir(parents=True,exist_ok=True)
    imgs=a.out/'qwnext/textures'/NAME;imgs.mkdir(parents=True,exist_ok=True)
    shutil.copyfile(a.reference,work/'reference.bsp')
    exe=lambda n:a.ericw/(n+('.exe' if (a.ericw/(n+'.exe')).exists() else ''))
    run(exe('bsputil'),['--decompile','reference.bsp'],work)
    text=(work/'reference.decompile.map').read_text(encoding='latin1')
    text=text.replace('andeh says: noob.','QWNext: keep practising.')
    rename={old:new for (old,_,_),new in zip(tex,names)}
    text=re.sub(r'(\)\s+)([^\s]+)(\s+\[)',lambda m:m[1]+rename.get(m[2],m[2])+m[3],text)
    text=re.sub(r'"wad" "[^"]*"','"wad" "maphub_next.wad"',text,count=1)
    text=re.sub(r'"message" "[^"\n]*"','"message" "Maphub Next - layout by bps; procedural art by QWNext"',text,count=1)
    text=text.replace('"classname" "worldspawn"','"classname" "worldspawn"\n"sky" "maphub_next"\n"_minlight" "24"\n"_minlight_color" "150 171 200"',1)
    (work/(NAME+'.map')).write_text(text,encoding='latin1')
    pal=mm.palette(str(a.pak)); wad=[]; manifest=[]
    for i,((old,w,h),name) in enumerate(zip(tex,names)):
        im,kind=art(i,old,w,h)
        stem=name.replace('*','#');im.save(imgs/(stem+'.png'),compress_level=3)
        glow=kind in ('lava','portal','lamp') or (kind=='color' and i in (31,32,113,116,195,205,206,277,405))
        if glow:
            Image.eval(im,lambda v:int(v*.65)).save(imgs/(stem+'_luma.png'))
            Image.eval(im,lambda v:int(v*.35)).save(imgs/(stem+'.png'))
        wad.append(miptex(im,name,w,h,pal,glow))
        manifest.append(dict(id=i,name=name,reference_name=old,material=kind,width=w,height=h))
        if i%64==0: print(f'textures {i}/{len(tex)}',flush=True)
    mm.write_wad(str(work/(NAME+'.wad')),wad)
    (work/'materials.json').write_text(json.dumps(manifest,indent=2))
    (work/'reference.sha256').write_text(hashlib.sha256(source).hexdigest()+'\n')
    skybox(a.out/'qwnext/env')
    id1=a.out/'id1';id1.mkdir(exist_ok=True)
    if not (id1/'pak0.pak').exists(): shutil.copyfile(a.pak,id1/'pak0.pak')
    if a.prepare: return
    compile_map(source,names,work,maps,a.ericw)


if __name__=='__main__': main()
