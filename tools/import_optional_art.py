"""Import user-provided nQuake art and the portable tools.quake.world gfx.wad catalog.
python tools/import_optional_art.py C:/unezquake build/gfx-wad-index.html OUT/qwnext
Outputs local assets only. Review source licenses before publishing third-party artwork.
"""
import argparse
import base64
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shutil
from zipfile import ZipFile

from PIL import Image


def member_path(name):
    path = PurePosixPath(name.replace('\\', '/'))
    if not path.parts or path.is_absolute() or '..' in path.parts or ':' in str(path):
        raise ValueError('unsafe archive member')
    return path


def import_nquake(source, out):
    target = out / 'nquake'
    count = 0
    for name in ('models.pk3', 'qrp_b-models.pk3', 'nquake.pk3', 'textures.pk3',
                 'qrp_maps_textures_1.pk3', 'qrp_maps_textures_2.pk3', 'qrp_maps_textures_3.pk3', 'qrp_maps_textures_4.pk3'):
        archive = source / 'qw' / name
        with ZipFile(archive) as z:
            for entry in z.infolist():
                path = member_path(entry.filename.lower())
                if entry.is_dir() or path.parts[0] not in ('progs', 'textures') or path.suffix not in ('.mdl','.md3','.png','.tga','.jpg'):
                    continue
                if entry.file_size > 64 * 1024 * 1024: raise ValueError('oversized art member')
                dest = target / path
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(z.read(entry))
                count += 1
    for path in (source / 'qw/textures').rglob('simple_*'):
        if path.is_file() and path.suffix.lower() in ('.png','.tga','.jpg'):
            dest = target / 'textures' / path.relative_to(source / 'qw/textures')
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, dest)
            count += 1
    (target/'SOURCE.txt').write_text('Imported from local nQuake installation: '+str(source)+'\nOriginal filenames retained. Third-party credits/licenses remain with the source packages.\n')
    return count


def import_wads(html, out):
    text = html.read_text(encoding='utf8')
    marker = 'const GFX_DATA = '
    data, _ = json.JSONDecoder().raw_decode(text[text.index(marker)+len(marker):])
    palette = base64.b64decode(data['palettes'][0]['data'], validate=True)
    if len(palette) != 768: raise ValueError('bad palette')
    index = []
    for item in data['sets']:
        slug = re.sub('[^a-z0-9_-]+', '_', item['name'].lower()).strip('_')[:32] or 'unnamed'
        name = 'hud_wad_' + slug + '_' + item['id'][:6]
        dest = out / 'textures' / name
        dest.mkdir(parents=True, exist_ok=True)
        for lump, sprite in item['graphics'].items():
            if not re.fullmatch('[a-zA-Z0-9_+.-]+', lump): raise ValueError('unsafe lump name')
            w,h,key,encoded = data['sprites'][sprite]
            if not 0 < w <= 4096 or not 0 < h <= 4096: raise ValueError('bad sprite dimensions')
            raw = base64.b64decode(encoded, validate=True)
            if len(raw) != w*h: raise ValueError('bad sprite data')
            image = Image.frombytes('P', (w,h), raw)
            image.putpalette(palette)
            image = image.convert('RGBA')
            image.putalpha(Image.frombytes('L',(w,h),bytes(0 if x==key else 255 for x in raw)))
            image.save(dest/(lump.lower()+'.png'))
            if lump.lower()=='conchars':
                chars=out/'textures/charsets';chars.mkdir(parents=True,exist_ok=True)
                image.save(chars/(name+'.png'))
        # Keep the byte-exact source WAD alongside the converted selectable pictures.
        wad=b''.join(base64.b64decode(x,validate=True) if isinstance(x,str) else base64.b64decode(data['sprites'][x][3],validate=True) for x in item['parts'])
        if hashlib.sha256(wad).hexdigest()!=item['sha']: raise ValueError('WAD checksum mismatch')
        (dest/'gfx.wad').write_bytes(wad)
        index.append(dict(folder=name,name=item['name'],sha256=item['sha'],sources=item['sources']))
    (out/'gfx-wad-sources.json').write_text(json.dumps(index,ensure_ascii=True,indent=2))
    return len(index)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('nquake',type=Path);p.add_argument('catalog',type=Path);p.add_argument('out',type=Path)
    a=p.parse_args();a.out.mkdir(parents=True,exist_ok=True)
    print('nQuake assets:',import_nquake(a.nquake,a.out),flush=True)
    print('WAD sets:',import_wads(a.catalog,a.out),flush=True)


if __name__=='__main__': main()
