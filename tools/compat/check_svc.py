"""Compare actual C++ and Rust svc parsers on synthetic packets and all prefixes."""
import argparse
from pathlib import Path
import struct
import subprocess


def corpus():
    def short(n): return struct.pack('<h', n)
    def integer(n): return struct.pack('<i', n)
    def floating(n): return struct.pack('<f', n)
    def server(mvd=False):
        return b'\x0b' + integer(28) + integer(7) + b'qw\0' + (floating(0) if mvd else b'\x80') + b'level\0' + floating(800) * 10
    classic_baseline = bytes([22]) + short(1) + bytes([7, 0, 0, 0]) + (short(0) + b'\0') * 3
    cases = [
        ('empty', 0, 0, 0, False, b''),
        ('stats-frags-pause', 0, 0, 0, False, bytes([3, 0, 100, 14, 0]) + short(-2) + bytes([24, 1])),
        ('long-stat', 0, 0, 0, False, bytes([38, 0]) + integer(-123456)),
        ('live-serverdata', 0, 0, 0, False, server()),
        ('mvd-serverdata', 0, 0, 0, True, server(True)),
        ('models', 0, 0, 0, False, b'\x2d\x00progs/player.mdl\0other.mdl\0\0\0'),
        ('sounds', 0, 0, 0, False, b'\x2e\x00sound.wav\0\0\0'),
        ('full-entities', 0, 0, 0, False, classic_baseline + b'\x2f' + short(513) + short(8) + short(0)),
        ('playerinfo', 0, 0, 0, False, bytes([42, 0, 0, 0]) + short(8) + short(0) * 2 + b'\x03'),
        ('sound', 0, 0, 0, False, b'\x06' + short(9) + b'\x02' + short(8) * 3),
        ('gunshot', 0, 0, 0, False, b'\x17\x02\x05' + short(8) * 3),
        ('download', 0, 0, 0, False, b'\x29' + short(3) + b'\x32abc'),
        ('userinfo', 0, 0, 0, False, b'\x28\x00' + integer(77) + b'\\name\\test\0'),
        ('centerprint', 0, 0, 0, False, b'\x1ahello\0\x1ahello\0'),
        ('setangle', 0, 0, 0, False, bytes([10, 128, 0, 0])),
        ('damage', 0, 0, 0, False, bytes([19, 3, 4]) + short(8) * 3),
        ('rd-frame', 0, 8, 0, False, bytes([86]) + floating(1) + short(-32768) + short(1) + bytes([1, 7]) + short(0)),
        ('chunk', 0x20000000, 0, 0, False, bytes([41]) + integer(0) + bytes([42]) * 1024),
        ('invalid-opcode', 0, 0, 0, False, bytes([255])),
        ('invalid-player', 0, 0, 0, False, bytes([14, 32])),
        ('invalid-download', 0, 0, 0, False, bytes([41, 0, 0, 101])),
    ]
    cases.extend([
        ('lightstyle', 0, 0, 0, False, bytes([12, 0]) + b'm\0'),
        ('ping-loss-enter', 0, 0, 0, False, bytes([36, 0]) + short(123) + bytes([53, 0, 5, 37, 0]) + floating(1)),
        ('stufftext', 0, 0, 0, False, b'\x09bf\n\0'),
        ('static', 0, 0, 0, False, bytes([20, 7, 2, 3, 4]) + (short(8) + b'\x80') * 3),
        ('static2', 0x400000, 0, 0, False, bytes([21]) + short(1)),
        ('baseline2', 0x400000, 0, 0, False, bytes([66]) + short(1)),
        ('rd-static', 0, 8, 0, False, bytes([21, 1, 7])),
        ('rd-baseline', 0, 8, 0, False, bytes([66]) + short(1) + bytes([1, 7])),
        ('static-sound', 0, 0, 0, False, bytes([29]) + short(8) * 3 + bytes([2, 255, 64])),
        ('static-sound2', 0, 0, 0, False, bytes([94, 1]) + short(8) * 3 + short(300) + bytes([255, 64])),
        ('extended-sound', 128, 0, 0, False, bytes([55, 0]) + short(9) + bytes([2]) + short(8) * 3),
        ('stopsound', 0, 0, 0, False, bytes([16]) + short(9)),
        ('intermission', 0, 0, 0, False, bytes([30]) + short(8) * 3 + bytes([128, 64, 0])),
        ('finale', 0, 0, 0, False, b'\x1fend\0'),
        ('cdtrack', 0, 0, 0, False, bytes([32, 1])),
        ('nop-ignored-kicks', 0, 0, 0, False, bytes([1, 27, 28, 33, 34, 35])),
        ('muzzleflash', 0, 0, 0, False, bytes([39]) + short(1)),
        ('setinfo', 0, 0, 0, False, bytes([51, 0]) + b'name\0new\0'),
        ('serverinfo', 0, 0, 0, False, bytes([52]) + b'hostname\0synthetic\0'),
        ('nails-choke', 0, 0, 0, False, bytes([43, 1]) + bytes(6) + bytes([44, 5])),
        ('speed-gravity', 0, 0, 0, False, bytes([49]) + floating(320) + bytes([50]) + floating(1)),
        ('wide-models', 0x1000, 0, 0, False, bytes([60]) + short(255) + b'wide.mdl\0\0\0'),
        ('wide-sounds', 128, 0, 0, False, bytes([56]) + short(255) + b'wide.wav\0\0\0'),
        ('stat-text', 0, 0, 0, False, bytes([78, 0]) + b'value\0'),
        ('stat-float', 0, 0, 0, False, bytes([79, 0]) + floating(1.5)),
        ('precache', 0, 0, 0, False, bytes([77]) + short(1) + b'asset\0'),
        ('effect', 0, 0, 0, False, bytes([74]) + short(8) * 3 + bytes(4)),
        ('effect2', 0, 0, 0, False, bytes([75]) + short(8) * 3 + bytes(6)),
        ('trail', 0, 0, 0, False, bytes([80]) + short(1) + short(2) + short(8) * 6),
        ('point', 0, 0, 0, False, bytes([81]) + short(2) + short(8) * 6 + short(1)),
        ('point1', 0, 0, 0, False, bytes([82]) + short(2) + short(8) * 3),
        ('voice', 0, 0, 0, False, bytes([84, 0, 0, 0]) + short(3) + b'abc'),
        ('csqc-remove', 0x40000000, 0, 0, False, bytes([76]) + short(-32767) + short(0)),
        ('csqc-sized', 0x40000000, 0, 0, False, bytes([92]) + short(1) + short(3) + b'abc' + short(0)),
        ('game-unsized', 0x40000000, 0, 0, False, bytes([83, 255])),
        ('game-sized', 0, 0, 0, False, bytes([90]) + short(3) + b'abc'),
        ('temp-sized', 0, 0, 0, False, bytes([91]) + short(7) + bytes([3]) + short(8) * 3),
        ('disconnect', 0, 0, 0, False, bytes([2, 0, 255])),
        ('float-coords', 0x8000, 0, 0, False, bytes([42, 0, 0, 0]) + floating(1.5) * 3 + bytes([7])),
        ('mvd-playerinfo', 0, 0, 0, True, bytes([42, 0]) + short(1) + bytes([7]) + short(8)),
    ])
    rows = []
    for name, fte, fte2, mvd1, mvd, data in cases:
        rows.append((name, fte, fte2, mvd1, mvd, data))
        for end in range(1, len(data)):
            rows.append((f'{name}/prefix-{end}', fte, fte2, mvd1, mvd, data[:end]))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    args = parser.parse_args()
    rows = corpus()
    payload = ''.join(f'{fte} {fte2} {mvd1} {int(mvd)} {data.hex() or "-"}\n' for _, fte, fte2, mvd1, mvd, data in rows)
    def run(path):
        return subprocess.run([str(path.resolve())], input=payload, text=True,
                              capture_output=True, check=True).stdout.splitlines()
    reference, candidate = run(args.reference), run(args.candidate)
    if len(reference) != len(rows) or len(candidate) != len(rows):
        raise SystemExit('adapter output count does not match input count')
    mismatches = [(row[0], cpp, rust) for row, cpp, rust in zip(rows, reference, candidate) if cpp != rust]
    if mismatches:
        for name, cpp, rust in mismatches[:20]:
            print(f'{name}\n C++: {cpp}\nRust: {rust}')
        raise SystemExit(f'{len(mismatches)} mismatches out of {len(rows)} packets')
    print(f'C++ versus Rust: {len(rows)} synthetic packets/prefixes match')


if __name__ == '__main__':
    main()
