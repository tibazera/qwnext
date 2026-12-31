"""Package the optional art directory for the client's verified download mechanism."""
import hashlib
import json
from pathlib import Path
import sys
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile


def package(root, target):
    root,target=Path(root),Path(target)
    target.parent.mkdir(parents=True,exist_ok=True)
    tmp=target.with_suffix('.zip.part')
    with ZipFile(tmp,'w',compression=ZIP_DEFLATED,compresslevel=6) as z:
        for path in sorted(root.rglob('*')):
            if path.is_file():
                rel=path.relative_to(root)
                if path.suffix.lower() not in ('.mdl','.md3','.png','.tga','.jpg','.json','.txt','.bsp','.lit','.wad'):continue
                z.write(path,'qwnext/'+rel.as_posix(),compress_type=ZIP_STORED if path.suffix.lower() in ('.png','.jpg') else ZIP_DEFLATED)
    if tmp.stat().st_size>=2*1024**3:raise ValueError('package exceeds release asset limit')
    with tmp.open('rb') as f:digest=hashlib.file_digest(f,'sha256').hexdigest()
    tmp.replace(target)
    meta=dict(name=target.name,size=target.stat().st_size,sha256=digest)
    target.with_suffix('.json').write_text(json.dumps(meta,indent=2))
    print(json.dumps(meta),flush=True)


if __name__=='__main__':package(*sys.argv[1:])
