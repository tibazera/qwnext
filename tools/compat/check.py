"""Build a deterministic C++ reference and compare it with the versioned corpus.

Optionally compare a Rust adapter implementing the same TSV stdout contract.
Run from any directory: python tools/compat/check.py [--candidate PATH] [--cxx g++]
"""
import argparse
import difflib
from pathlib import Path
import subprocess
import tempfile


def compare(label, expected, actual):
    if actual != expected:
        diff = ''.join(difflib.unified_diff(
            expected.splitlines(True), actual.splitlines(True),
            fromfile='corpus', tofile=label))
        raise SystemExit(f'{label}: divergence\n{diff}')
    print(f'{label}: corpus matches')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', type=Path)
    parser.add_argument('--cxx', default='g++')
    parser.add_argument('--scenario', choices=['fchecks', 'wire', 'checksum'], default='fchecks')
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    expected = (root / f'tools/compat/{args.scenario}.tsv').read_text(encoding='utf-8')
    with tempfile.TemporaryDirectory(prefix='qwnext-compat-') as directory:
        executable = Path(directory) / 'reference.exe'
        sources = [str(root / f'tools/compat/{args.scenario}.cpp')]
        if args.scenario == 'fchecks':
            sources.append(str(root / 'src/client/fchecks.cpp'))
        elif args.scenario == 'checksum':
            sources.append(str(root / 'src/proto/checksum.cpp'))
        subprocess.run([args.cxx, '-std=c++20', '-I', str(root / 'src'),
                        *sources, '-o', str(executable)], check=True)
        reference = subprocess.run([str(executable)], check=True,
                                   capture_output=True, text=True).stdout
        compare('C++ reference', expected, reference)
    if args.candidate:
        candidate = subprocess.run([str(args.candidate.resolve())], check=True,
                                   capture_output=True, text=True).stdout
        compare('candidate', reference, candidate)


if __name__ == '__main__':
    main()
