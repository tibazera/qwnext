"""Compare headless scenes, particles, camera and sky with the C++ client."""
import argparse
import struct
import subprocess
import tempfile
from pathlib import Path

from check_move import box_map


def difference(a, b):
    if a == b:
        return 0
    if len(a) == len(b) == 9 and a.startswith(b'f') and b.startswith(b'f'):
        def value(word):
            return struct.unpack('>f', bytes.fromhex(word[1:].decode()))[0]
        return abs(value(a) - value(b))
    return float('inf')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        maps = [Path(folder, f'{air}.bsp') for air in (-1, -3)]
        for path, air in zip(maps, (-1, -3)):
            path.write_bytes(box_map(b'\x1d\0\0\0', air))
        ref, cand = (subprocess.run([exe.resolve(), *maps], check=True, stdout=subprocess.PIPE).stdout.splitlines()
                     for exe in (args.reference, args.candidate))
    worst = exact = 0
    for n, (a, b) in enumerate(zip(ref, cand), 1):
        if a == b:
            exact += 1
            continue
        x, y = a.split(), b.split()
        tolerance = .0005 if x[0] in (b'camera', b'scene', b'entity', b'light', b'fx') else 0
        if len(x) != len(y) or not all(difference(p, q) <= tolerance for p, q in zip(x, y)):
            raise SystemExit(f'line {n}:\n  C++  {a[:400]}\n  Rust {b[:400]}')
        worst = max(worst, *(difference(p, q) for p, q in zip(x, y)))
    if not ref or len(ref) != len(cand):
        raise SystemExit(f'{len(ref)} lines in C++, {len(cand)} in Rust')
    print(f'scene: {len(ref)} lines match, {exact} exact, worst difference {worst:.8g}')


if __name__ == '__main__':
    main()
