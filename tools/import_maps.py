"""Copy only maps and their sidecars from a Quake installation, loose or in PAK/PK3."""
from pathlib import Path, PurePosixPath
import struct
import sys
from zipfile import ZipFile


def import_maps(source,target):
    source,target=Path(source),Path(target)
    if source.name.lower()=='id1':source=source.parent
    count=0
    def copy(name,data):
        nonlocal count
        name=name.replace('\\','/').lower();p=PurePosixPath(name)
        if not ((name.startswith('maps/') and p.suffix in ('.bsp','.lit','.ent','.vis')) or (name.startswith('locs/') and p.suffix=='.loc')):return
        if p.is_absolute() or '..' in p.parts or ':' in name:raise ValueError('unsafe map path')
        if len(data)>256*1024**2:raise ValueError('map too large')
        dest=target/'qw'/p;dest.parent.mkdir(parents=True,exist_ok=True);dest.write_bytes(data);count+=1
    for game in ('','id1','qw','ezquake','ktx','qwnext','qwnext-ktx'):
        folder=source/game
        if not folder.is_dir():continue
        for archive in sorted(folder.iterdir()):
            if archive.suffix.lower()=='.pak':
                with archive.open('rb') as stream:
                    header=stream.read(12)
                    if len(header)!=12 or header[:4]!=b'PACK':raise ValueError('invalid PAK')
                    at,size=struct.unpack_from('<II',header,4)
                    if size%64 or at+size>archive.stat().st_size:raise ValueError('truncated PAK')
                    stream.seek(at);directory=stream.read(size)
                    for name,offset,length in struct.iter_unpack('<56sII',directory):
                        name=name.split(b'\0')[0].decode('latin1')
                        if not name.lower().startswith(('maps/','locs/')):continue
                        if offset+length>archive.stat().st_size or length>256*1024**2:raise ValueError('invalid map bounds')
                        stream.seek(offset);copy(name,stream.read(length))
            elif archive.suffix.lower()=='.pk3':
                with ZipFile(archive) as z:
                    for entry in z.infolist():
                        if entry.filename.lower().startswith(('maps/','locs/')) and not entry.is_dir():
                            if entry.file_size>256*1024**2:raise ValueError('map too large')
                            copy(entry.filename,z.read(entry))
        for sub in ('maps','locs'):
            for file in sorted((folder/sub).rglob('*')):
                if file.is_file() and not file.is_symlink():copy(sub+'/'+file.relative_to(folder/sub).as_posix(),file.read_bytes())
    return count


if __name__=='__main__':print('Imported map files:',import_maps(*sys.argv[1:3]))
