"""Compare the player movement of C++ and Rust, bit by bit, over random walks.
Uses a map of boxes in every format, dry, in water and damaged, and the maps given with --map (your own files: none is in the repository)."""
import argparse
import random
import struct
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def box_map(magic, air=-1):
    """Floor at z 0, a 16-unit step at x 128, a wall at x 512; model 1 is a lift 160 wide. As boxMap() of tests/test_main.cpp."""
    bsp2, wide = magic == b'BSP2', magic != b'\x1d\0\0\0'
    planes, nodes, clips, count = b'', b'', b'', 0

    def plane(axis, dist):
        nonlocal planes, count
        planes += struct.pack('<4fi', *(float(k == axis) for k in range(3)), dist, axis)
        count += 1
        return count - 1

    def add(axis, dist, front, back, rest):
        return struct.pack('<iii' if wide else '<ihh', plane(axis, dist), front, back) + bytes(rest)

    spare, leaf = (32 if bsp2 else 20 if wide else 16), (40 if bsp2 else 28 if wide else 24)
    leaves = struct.pack('<i', -2) + bytes(leaf) + struct.pack('<i', air) + bytes(leaf - 4) + bytes((10, 20, 30, 40))
    for args in ((0, 512, -1, 1), (0, 128, 2, 3), (2, 16, -2, -1), (2, 0, -2, -1)):
        nodes += add(*args, spare)
    for args in ((0, 496, -2, 1), (0, 112, 2, 3), (2, 40, -1, -2), (2, 24, -1, -2)):
        clips += add(*args, 0)
    lo, hi, down, grow = (-80, -80, -8), (80, 80, 0), (16, 16, 32), (16, 16, 24)
    for k in range(3):
        nodes += add(k, hi[k], -2, 5 + k * 2, spare) + add(k, lo[k], 6 + k * 2 if k < 2 else -1, -2, spare)
        clips += add(k, hi[k] + grow[k], -1, 5 + k * 2, 0) + add(k, lo[k] - down[k], 6 + k * 2 if k < 2 else -2, -1, 0)
    models = struct.pack('<6f', -600, -300, -40, 600, 300, 300) + bytes(12) + struct.pack('<7i', 0, 0, -1, -1, 0, 0, 0)
    models += struct.pack('<6f', *lo, *hi) + bytes(12) + struct.pack('<7i', 4, 4, -1, -1, 0, 0, 0)
    head, body = magic, b''
    for lump in {**dict.fromkeys(range(15), b''), 1: planes, 5: nodes, 9: clips, 10: leaves, 14: models}.values():
        head += struct.pack('<ii', 124 + len(body), len(lump))
        body += lump
    return head + body


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--map', type=Path, action='append', default=[])
    args = parser.parse_args()
    rng = random.Random(8)
    with tempfile.TemporaryDirectory() as folder:
        corpus = [box_map(m, air) for m in (b'\x1d\0\0\0', b'BSP2', b'2PSB') for air in (-1, -3, -4, -5)]
        whole = len(corpus)
        for i in range(150):
            b = bytearray(corpus[i % whole])
            if i % 5 == 0:
                del b[rng.randrange(len(b)):]
            else:
                for _ in range(1 + i % 3):
                    b[rng.randrange(len(b))] = rng.choice((0, 1, 127, 128, 255, rng.randrange(256)))
            corpus.append(bytes(b))
        files = []
        for i, b in enumerate(corpus):
            files.append(Path(folder, f'{i}.bsp'))
            files[-1].write_bytes(b)
        files += args.map

        def compare(f):
            ref, cand = (subprocess.run([str(x.resolve()), str(f)], check=True, capture_output=True, text=True).stdout.splitlines()
                         for x in (args.reference, args.candidate))
            for n, (a, b) in enumerate(zip(ref, cand)):
                if a != b:
                    raise SystemExit(f'{f.name}, line {n}:\n  C++  {a}\n  Rust {b}\nbefore: {ref[n - 1]}')
            if len(ref) != len(cand):
                raise SystemExit(f'{f.name}: {len(ref)} lines in C++, {len(cand)} in Rust')
            return len(ref)

        with ThreadPoolExecutor(4) as pool:
            lines = list(pool.map(compare, files))
    print(f'move: {len(files)} maps, {sum(n > 1 for n in lines)} of them loaded, {sum(lines)} lines match')


if __name__ == '__main__':
    main()
