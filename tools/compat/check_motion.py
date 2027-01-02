"""Compare what the screen shows between packets in C++ and Rust: the same made-up games, number by number, with a tolerance
(exp, sin and cos are not the same to the last bit in every library)."""
import argparse
import subprocess
import tempfile
from pathlib import Path

from check_move import box_map

TOLERANCE = .02  # of a unit, a degree or a unit a second


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        world = Path(folder, 'box.bsp')
        world.write_bytes(box_map(b'\x1d\0\0\0'))
        ref, cand = (subprocess.run([str(x.resolve()), str(world)], check=True, capture_output=True, text=True).stdout.splitlines()
                     for x in (args.reference, args.candidate))
    if len(ref) != len(cand):
        raise SystemExit(f'{len(ref)} lines in C++, {len(cand)} in Rust')
    worst = exact = 0
    for n, (a, b) in enumerate(zip(ref, cand)):
        exact += a == b
        if a == b:
            continue
        x, y = a.split(), b.split()
        near = len(x) == len(y) and x[0] == y[0] != 'cmd' and x[1:3] == y[1:3]
        by = max((abs(float(p) - float(q)) for p, q in zip(x[1:], y[1:])), default=0) if near else 0
        worst = max(worst, by)
        if not near or by > TOLERANCE:
            raise SystemExit(f'line {n}:\n  C++  {a}\n  Rust {b}\nbefore: {ref[n - 1]}')
    print(f'motion: {len(ref)} lines match, {exact} of them to the last digit; the worst is {worst:.4f} away')


if __name__ == '__main__':
    main()
