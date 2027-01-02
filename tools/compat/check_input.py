"""Compare the mouse, the sound mixer and the frame pacing of C++ and Rust: the same made-up input, number by number, with a
tolerance (exp and pow are not the same to the last bit in every library)."""
import argparse
import math
import subprocess
from pathlib import Path

TOLERANCE = 1e-5  # of the number itself


def number(text):
    try:
        return float(text)
    except ValueError:
        return None


def same(a, b):
    x, y = number(a), number(b)
    return a == b or (x is not None and y is not None and math.isclose(x, y, rel_tol=TOLERANCE, abs_tol=TOLERANCE))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    args = parser.parse_args()
    ref, cand = (subprocess.run([str(x.resolve())], check=True, capture_output=True, text=True).stdout.splitlines()
                 for x in (args.reference, args.candidate))
    if len(ref) != len(cand):
        raise SystemExit(f'{len(ref)} lines in C++, {len(cand)} in Rust')
    exact = absurd = 0
    for a, b in zip(ref, cand):
        exact += a == b or [*map(number, a.split())] == [*map(number, b.split())]
        if a.startswith('step') and not all(abs(number(x)) < 1e30 for x in a.split()[1:]):
            absurd += 1  # Rust refuses it
            if not all(abs(number(x)) < 1e30 for x in b.split()[1:]):
                raise SystemExit(f'not refused: {b}')
            continue
        if a != b and (len(a.split()) != len(b.split()) or not all(map(same, a.split(), b.split()))):
            raise SystemExit(f'C++  {a}\nRust {b}')
    print(f'input: {len(ref)} lines match, {exact} of them to the last digit, {absurd} absurd ones refused')


if __name__ == '__main__':
    main()
