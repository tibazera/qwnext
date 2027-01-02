"""Build an isolated game directory and compare CPU art loading."""
import argparse
import difflib
from pathlib import Path
from struct import pack
import subprocess
import tempfile


def mdl(frames=2, skins=1, scale=1):
    data = pack("<4si10f8if", b"IDPO", 6, scale, scale, scale, *([0] * 7),
                skins, 4, 4, 3, 1, frames, 0, 8, 0)
    for i in range(skins):
        data += bytes(4) + bytes([16, 98, 230 + i, 255] * 4)
    data += pack("<9i4i", 0, 0, 0, 0, 3, 0, 0, 0, 3, 1, 0, 1, 2)
    for i in range(frames):
        data += bytes(28) + bytes([i, 0, 0, 0, i + 7, 0, 0, 0, i, 9, 0, 0])
    return data


def md3(frames=1):
    end = 212 + frames * 24
    data = pack("<4si64x9i", b"IDP3", 15, 0, frames, 0, 1, 0, 0, 0, 108, 108 + end)
    data += pack("<4s68x9i", b"IDP3", frames, 1, 3, 1, 108, 120, 188, 212, end)
    data += pack("<3i68s6f", 0, 1, 2, b"textures/custom.tga", 0, 0, 1, 0, 0, 1)
    for i in range(frames):
        data += pack("<12h", 0, 0, i, 0, 128, 0, i, 0, 0, 96, i, 0)
    return data


def bsp(names):
    lumps = [b""] * 15
    lumps[1] = pack("<4fi", 0, 0, 1, 0, 2)
    n = len(names)
    lumps[2] = pack("<i", n)
    for i in range(n):
        lumps[2] += pack("<i", 4 + 4 * n + 40 * i)
    for name in names:
        lumps[2] += pack("<16s2i16x", name, 64, 64)
    lumps[3] = pack("<12f", 0, 0, 0, 16, 0, 0, 16, 16, 0, 0, 16, 0)
    lumps[5] = pack("<3i32x", 0, -1, -2)
    for i, name in enumerate(names):
        sky = int(name.startswith(b"sky"))
        lumps[6] += pack("<8fii", 1, 0, 0, 0, 0, 1, 0, 0, i, sky)
        lumps[7] += pack("<5i4Bi", 0, 0, 0, 4, i, 0, 255, 255, 255, -sky)
    lumps[8] = bytes([10, 50, 130, 254])
    lumps[9] = pack("<3i", 0, -3, -2)
    lumps[10] = pack("<i40xi40x", -3, -2)
    lumps[12] = pack("<8I", 0, 1, 1, 2, 2, 3, 3, 0)
    lumps[13] = pack("<4i", 0, 1, 2, 3)
    lumps[14] = pack("<6f36xi", 1, 2, 3, 23, 32, 17, n)
    header = b"BSP2"
    offset = 124
    for lump in lumps:
        header += pack("<ii", offset, len(lump))
        offset += len(lump)
    return header + b"".join(lumps)


def tga(seed, w=7, h=5):
    data = pack("<2xB9xHHBB", 2, w, h, 32, 40)
    for i in range(w * h):
        data += bytes([seed, i % 24, 60 + i * 17 % 190, i * 37 % 256])
    return data


def populate(base):
    game = base / "id1"
    game.mkdir()

    def write(name, data):
        path = game / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    files = {"gfx/palette.lmp": bytes(range(256)) * 3,
             "progs/armor.mdl": mdl(skins=3), "progs/player.mdl": mdl(),
             "progs/v_rock2.mdl": mdl(), "progs/eyes.mdl": mdl(),
             "progs/backpack.mdl": mdl(), "maps/b_box.bsp": bsp([b"box"])}
    data, directory = b"", b""
    for name, content in files.items():
        directory += pack("<56sii", name.encode(), 12 + len(data), len(content))
        data += content
    write("pak0.pak", pack("<4sii", b"PACK", 12 + len(data), len(directory)) + data + directory)
    write("maps/test.bsp", bsp([b"wall", b"sky1", b"*water", b""]))
    write("maps/test.lit", b"QLIT" + pack("<i", 1) + bytes(range(12)))
    write("maps/b_new.bsp", bsp([b"box"]))
    write("remaster/maps/b_new.md3", md3())
    write("progs/bad.mdl", mdl()[:-7])
    write("remaster/progs/armor.md3", md3())
    write("nquake/progs/armor.mdl", mdl(1))
    write("arsenal/rl/gold/skin.txt", b"name Gold\nauthor A\nlevel 4\n")
    write("arsenal/rl/gold/v_rock2.mdl", mdl(1, scale=4))
    write("arsenal/rl/moderno-ouro/skin.txt", b"frags 1")
    write("progs/players/nova.md3", md3(143))
    write("progs/players/nova.txt", b"frags 123x\n")
    write("progs/players/short.mdl", mdl())
    write("skins/shirt.pcx", pack("<4B4H53xBH60x", 10, 5, 1, 8, 0, 0, 3, 3, 1, 4)
          + bytes([16, 31, 96, 111] * 4))
    write("skins/flat.tga", tga(235, 1, 1))
    for seed, name in enumerate([
        "skins/red", "skins/red_luma", "textures/qwnext/sign_b_box_0",
        "textures/qwnext/simple_b_box_0", "textures/bmodels/simple_b_box_0",
        "nquake/textures/models/simple_b_box_0", "remaster/textures/custom",
        "remaster/textures/custom_luma", "remaster/textures/models/armor_1",
        "remaster/textures/models/backpack_0", "remaster/textures/models/backpack_0_luma",
        "new/textures/armor_0", "nquake/textures/armor_0", "camquake/textures/armor_0",
        "faithful/textures/armor_0", "progs/players/nova_0", "progs/players/nova_0_shirt",
        "progs/players/nova_0_pants", "remaster/textures/test/wall", "textures/#water",
        "textures/unnamed_3", "textures/packs/all/test/wall", "competitive/textures/wall",
        "remaster/textures/bmodels/box", "arsenal/rl/gold/v_rock2_0"
    ]):
        write(name + ".tga", tga(seed))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as tmp:
        populate(Path(tmp))
        def run(exe):
            return subprocess.check_output([exe.resolve(), tmp], text=True, timeout=20).splitlines()
        ref, rust = run(args.reference), run(args.candidate)
        if not ref or ref != rust:
            print("\n".join(difflib.unified_diff(ref, rust, "C++", "Rust", lineterm="")))
            raise SystemExit(1)
        print(f"art: {len(ref)} matching lines")


if __name__ == "__main__":
    main()
