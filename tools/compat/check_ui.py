#!/usr/bin/env python3
"""Every page of ui/ as the C++ client and the Rust one draw it: qwnext-view against the example `view` of qwrender.

Needs the PAKs of the game and a graphics card, so it does not run in CI. Animations start with the clock of the computer, which
makes two pictures of the same program differ: the pages are compared from a copy without them."""
import argparse, concurrent.futures, pathlib, re, shutil, subprocess, sys, tempfile


def main():
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("--reference", required=True)
    a.add_argument("--candidate", required=True)
    a.add_argument("--basedir", required=True)
    a.add_argument("--ui", default=pathlib.Path(__file__).resolve().parents[2] / "ui", type=pathlib.Path)
    a.add_argument("--keep", type=pathlib.Path, help="a folder for the pictures")
    a = a.parse_args()
    tools = [("cpp", pathlib.Path(a.reference).resolve()), ("rust", pathlib.Path(a.candidate).resolve())]
    with tempfile.TemporaryDirectory() as temp:
        temp = pathlib.Path(temp)
        shutil.copytree(a.ui, temp / "ui", ignore=shutil.ignore_patterns("charsets", "concept", "sounds"))
        pages = sorted((temp / "ui").rglob("*.rml"))
        for page in pages + list((temp / "ui").rglob("*.rcss")):
            text = page.read_text(encoding="utf8")
            page.write_text(re.sub(r"\b(animation|transition):[^;}]*;?", "", text), encoding="utf8")
        keep = a.keep.resolve() if a.keep else temp
        keep.mkdir(parents=True, exist_ok=True)

        def draw(page):
            name = page.relative_to(temp).as_posix()
            pictures = []
            for who, tool in tools:
                out = keep / f"{name[:-4].replace('/', '_')}_{who}.ppm"
                size = ["1920x1080"] if who == "cpp" else ["1920", "1080"]
                run = subprocess.run([tool, "--basedir", a.basedir, "--map", "maps/dm3.bsp", "--pos", "0", "0", "0", "--size", *size,
                                      "--rml", name, "--out", out], cwd=temp, capture_output=True)
                if run.returncode:
                    return name, f"{who} failed: {run.stderr[-500:].decode(errors='replace')}"
                pictures.append(out.read_bytes())
            c, r = pictures
            if len(c) != len(r):
                return name, "pictures of different sizes"
            off = 0 if c == r else sum(x != y for x, y in zip(c, r)) / len(c)
            return name, "" if off <= 1e-5 else f"{off:.3%} of the bytes differ"

        with concurrent.futures.ThreadPoolExecutor(3) as pool:
            found = list(pool.map(draw, pages))
    bad = [f"{name}: {what}" for name, what in found if what]
    print("\n".join(bad + [f"ui: {len(found) - len(bad)} of {len(found)} pages match"]))
    return bool(bad) or not found


sys.exit(main())
