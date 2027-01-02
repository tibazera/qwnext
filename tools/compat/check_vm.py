"""Compare v6 execution, raw globals, entity fields, message consumption and faults."""
import argparse
from pathlib import Path
import struct
import subprocess


def module(code, words=None, callbacks=None, text=b''):
    strings = bytearray(b'\0' + text + b'\0')
    functions = bytearray(36)
    for name, first in (callbacks or {'main': 1}).items():
        functions.extend(struct.pack('<7i8x', first, 0, 0, 0, len(strings), 0, 0))
        strings.extend(name.encode() + b'\0')
    statements = bytes(8) + b''.join(struct.pack('<4H', *(x & 65535 for x in op)) for op in code)
    gl = bytearray(48 * 4)
    for offset, x in (words or {}).items():
        struct.pack_into('<f' if isinstance(x, float) else '<i', gl, offset * 4, x)
    data = bytearray(60)
    struct.pack_into('<i', data, 0, 6)
    for i, (lump, size) in enumerate([(statements, 8), (b'', 8), (b'', 8),
                                      (functions, 36), (strings, 1), (gl, 4)]):
        struct.pack_into('<ii', data, 8 + i * 8, len(data), len(lump) // size)
        data.extend(lump)
    struct.pack_into('<i', data, 56, 4)
    return data


def corpus():
    for path in sorted((Path(__file__).resolve().parents[2] / 'tests/csqc').rglob('*.dat')):
        data = path.read_bytes()
        yield path.name, 'm', data
        if path.name == 'host.dat':
            yield 'host callbacks', 'h', data
        for n in [*range(61), len(data)//2, len(data)-1]:
            yield f'{path.name} prefix {n}', 'm', data[:n]
        for at in [0, *range(8, 60, 4)]:
            for value in [-1, 2147483647]:
                copy = bytearray(data)
                struct.pack_into('<i', copy, at, value)
                yield f'{path.name} header {at}={value}', 'm', copy
        funcs = struct.unpack_from('<i', data, 32)[0]
        for table in [16, 24]:
            offset = struct.unpack_from('<i', data, table)[0]
            copy = bytearray(data)
            struct.pack_into('<HHi', copy, offset, 3, 65535, 2)
            yield f'{path.name} invalid vector {table}', 'm', copy
        statements = struct.unpack_from('<i', data, 8)[0]
        strings = struct.unpack_from('<i', data, 40)[0]
        for k in range(struct.unpack_from('<i', data, 36)[0]):
            first, name = struct.unpack_from('<i12xi', data, funcs + 36*k)
            if first > 0 and data.startswith(b'CSQC_Init\0', strings + name):
                for op, a in [(65535, 0), (61, 32768), (43, 65535)]:
                    copy = bytearray(data)
                    struct.pack_into('<4H', copy, statements + 8*first, op, a, 0, 0)
                    yield f'{path.name} damaged init {op}', 'm', copy
        for at, value in [(0, 2147483647), (4, -1), (8, 2147483647), (24, 9), (28, 4)]:
            copy = bytearray(data)
            struct.pack_into('<7i', copy, funcs+36, 1, 4, 1, 0, 1, 0, 1)
            struct.pack_into('<i', copy, funcs+36+at, value)
            yield f'{path.name} function {at}', 'm', copy
    ret = (43, 34, 0, 0)
    for op in [*range(66), 65535]:
        words = {28: 2.5, 29: -1., 30: 4., 31: -3., 32: 2., 33: 5.}
        if op in (12, 17, 46):
            words.update({28: 1, 31: 3})
        if 24 <= op <= 30:
            words.update({28: 0, 31: 1})
        if 51 <= op <= 59:
            words[28] = 2
        yield f'op {op}', 'm', module([(op, 28, 31, 34), ret], words,
                                       {'main': 1, 'abs': -43}, b'a\0b')
    for label, code, words in [
        ('jump', [(61, -2, 0, 0)], {}),
        ('loop', [(61, 0, 0, 0)], {}),
        ('recursive', [(51, 28, 0, 0)], {28: 1}),
        ('bad global', [(43, 65535, 0, 0)], {}),
        ('bad string', [(46, 28, 0, 1)], {28: 99999}),
        ('world', [(37, 4, 5, 0)], {}),
        ('pointer', [(38, 4, 5, 0)], {5: -1}),
        ('store', [(51, 28, 0, 0), (30, 1, 29, 30), (38, 4, 30, 0),
                   (25, 1, 29, 34), ret], {28: 2, 29: 1, 4: 2., 5: 3., 6: 4.}),
        ('negative zero', [(50, 4, 2, 0), (65535, 0, 0, 0), ret], {4: -0.}),
    ]:
        yield label, 'm', module(code, words, {'main': 1, 'spawn': -14})
    for n in [1, 7, 9, 10, 12, 13, 14, 15, 26, 27, 36, 37, 38, 43, 51, 60, 61, 62,
              81, 94, 95, 96, 97, 98, 102, 114, 115, 116, 118, 119, 221, 441, 442,
              471, 472, 473, 474, 475, 627, 360, 999, 0]:
        words = {4: 0.5, 5: 3., 6: -4., 7: 2., 10: -1.}
        if n in (10, 81, 114, 115, 116, 118, 221, 441, 627):
            words[4] = 1
        if n in (10, 115, 118, 221):
            words[7] = 2
            words[10] = 0
        text = b'%+05d %.3g %%' if n == 627 else b'12.5 foo "a b",'
        mode = 's' if n in (26, 27, 115, 116, 118, 442, 627) else 'm'
        yield f'builtin {n}', mode, module([ret], words, {'main': -n}, text)
    for n in range(360, 369):
        yield f'reader {n}', 'r', module([ret], callbacks={
            'CSQC_Ent_Update': -n, 'CSQC_Parse_Event': -360, 'CSQC_Parse_TempEntity': -362})
    for fmt in [b'%#06x %i', b'%.2e %v', b'%#g %.0f', b'%+08.3f %u',
                b'%c %-10.2s', b'%999d %ld', b'%.2g %g %s %q']:
        words = {4: 1, 7: 42.125, 10: 1 if b's' in fmt else -2.5, 11: 3., 12: 1.}
        yield f'format {fmt}', 's', module([ret], words, {'main': -627}, fmt)
    for x in [0., -0., -1.5, 1e-40, 1e-7, 1e20, float('inf'), float('nan')]:
        yield f'ftos {x}', 's', module([ret], {4: x}, {'main': -26})
    for x in [b' -3.75abc', b'1e-5', b'0x1.8p2', b'1.5e+', b'not a number']:
        yield f'stof {x}', 'm', module([ret], {4: 1}, {'main': -81}, x)
    for n in [14, 26]:
        code = [(52, 28, 0, 0), (8, 29, 30, 29), (49, 29, -2, 0), (43, 1, 0, 0)]
        yield f'limit {n}', 'm', module(code, {4: 1., 28: 2, 29: 4097., 30: 1.},
                                        {'main': 1, 'target': -n})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ['reference', 'candidate']:
        parser.add_argument('--' + key, type=Path, required=True)
    args = parser.parse_args()
    cases = list(corpus())
    payload = ''.join(mode + data.hex() + '\n' for _, mode, data in cases).encode()
    def run(path):
        lines = subprocess.run([str(path.resolve())], input=payload, stdout=subprocess.PIPE,
                               check=True, timeout=90).stdout.splitlines()
        if len(lines) != len(cases):
            raise SystemExit(f'{path}: expected {len(cases)} lines, got {len(lines)}')
        return lines
    failed = 0
    for (name, _, _), ref, got in zip(cases, run(args.reference), run(args.candidate)):
        if ref != got:
            failed += 1
            print(f'{name}: C++ {ref[:240]!r}\nRust {got[:240]!r}')
    if failed:
        raise SystemExit(f'{failed} VM differences')
    print(f'VM: {len(cases)} checks match')


if __name__ == '__main__':
    main()
