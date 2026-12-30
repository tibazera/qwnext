"""Compare C++ and Rust synthetic asset parsers (P02/P03) line by line."""
import argparse
import difflib
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--label', default='assets')
    parser.add_argument('--argument', action='append', default=[])
    args = parser.parse_args()

    ref = subprocess.run([str(args.reference.resolve()), *args.argument], check=True,
                         capture_output=True, text=True).stdout
    cand = subprocess.run([str(args.candidate.resolve()), *args.argument], check=True,
                          capture_output=True, text=True).stdout
    if ref != cand:
        diff = ''.join(difflib.unified_diff(
            ref.splitlines(True), cand.splitlines(True),
            fromfile='C++ reference', tofile='Rust candidate'))
        raise SystemExit(f'{args.label} differential check failed:\n{diff}')
    print(f'{args.label}: {len(ref.splitlines())} checks match')


if __name__ == '__main__':
    main()
