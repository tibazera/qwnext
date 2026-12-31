"""Build two independent art ZIPs for GitHub Releases from a qwnext/ directory."""
import argparse
import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile


LIMIT = 2 * 1024**3
WORLD = "qwnext-texturas.zip"
EXTRAS = "qwnext-arte.zip"


def collect(root):
    groups = {WORLD: [], EXTRAS: []}
    for folder in ("textures", "env", "maps", "progs", "new", "remaster", "nquake", "arsenal"):
        for path in sorted((root / folder).rglob("*")):
            if not path.is_file():
                continue
            rel = path.relative_to(root)
            if path.suffix.lower() in (".jpg", ".png", ".tga"):
                group = WORLD if rel.parent == Path("textures") else EXTRAS
            elif folder in ("maps", "progs", "new", "remaster", "nquake", "arsenal") and path.suffix.lower() in (
                ".bsp", ".lit", ".mdl", ".md3", ".txt"
            ):
                group = EXTRAS
            else:
                continue
            groups[group].append((path, "qwnext/" + rel.as_posix()))
    if not groups[WORLD] or not groups[EXTRAS]:
        raise SystemExit("Expected a qwnext/ directory with shared textures and additional art")
    if (root / "progs/players/ranger.mdl").is_file():
        credits = Path(__file__).resolve().parents[2] / "docs/CREDITS-ranger.txt"
        groups[EXTRAS].append((credits, "qwnext/CREDITS-ranger.txt"))
    if (root / "CREDITS-mapshots.txt").is_file():
        groups[EXTRAS].append((root / "CREDITS-mapshots.txt", "qwnext/CREDITS-mapshots.txt"))
    return groups


def package(root, output):
    groups = collect(root)
    output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output) as tmp:
        stage = Path(tmp)
        checksums = []
        for name, files in groups.items():
            target = stage / name
            with ZipFile(target, "w", compression=ZIP_DEFLATED, compresslevel=6) as archive:
                for path, member in files:
                    # JPEG and PNG already compress their pixels.
                    method = ZIP_STORED if path.suffix.lower() in (".png", ".jpg") else ZIP_DEFLATED
                    archive.write(path, member, compress_type=method)
            size = target.stat().st_size
            if size >= LIMIT:
                raise SystemExit(f"{name} is {size} bytes, above the GitHub Releases limit")
            digest = hashlib.sha256()
            with target.open("rb") as stream:
                for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                    digest.update(chunk)
            checksums.append(f"{digest.hexdigest()}  {name}\n")
            print(f"{name}: {len(files)} files, {size} bytes")
        (stage / "qwnext-arte.sha256").write_text("".join(checksums), encoding="ascii", newline="\n")
        for file in stage.iterdir():
            file.replace(output / file.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="qwnext/ folder with the finished art")
    parser.add_argument("output", type=Path, nargs="?", default=Path("dist/art"))
    args = parser.parse_args()
    package(args.root, args.output)
