"""Compare CSQC calls, raw VM words and scene output at both ends of a call."""
import argparse
from pathlib import Path
import struct
import subprocess
from check_move import box_map

SIZES = (8, 8, 8, 36, 1, 4)


def pack(lumps, width):
    data = bytearray(60)
    struct.pack_into('<i', data, 0, 6)
    for i, (lump, size) in enumerate(zip(lumps, SIZES)):
        struct.pack_into('<ii', data, 8 + 8*i, len(data), len(lump)//size)
        data.extend(lump)
    struct.pack_into('<i', data, 56, width)
    return data


def instrument(data):
    lumps = []
    for i, size in enumerate(SIZES):
        offset, count = struct.unpack_from('<ii', data, 8 + 8*i)
        lumps.append(bytearray(data[offset:offset+count*size]))
    code, _, _, functions, strings, words = lumps
    ops = list(struct.iter_unpack('<4H', code))
    # Extra words hold the observer function and the callee. Branches target the observer.
    observer = len(words)//4
    words.extend(struct.pack('<ii', len(functions)//36, 0))
    address = []
    pc = 0
    for op, *_ in ops:
        address.append(pc)
        pc += 4 if 51 <= op <= 59 else 1
    for offset in range(0, len(functions), 36):
        first, = struct.unpack_from('<i', functions, offset)
        if first > 0:
            struct.pack_into('<i', functions, offset, address[first])
    functions.extend(struct.pack('<7i8x', -900, 0, 0, 0, len(strings), 0, 0))
    strings.extend(b'observe\0')
    code.clear()
    for i, (op, a, b, c) in enumerate(ops):
        def jump(delta):
            target = i + (delta if delta < 32768 else delta - 65536)
            return (address[target] - address[i]) & 65535
        if op == 61:
            a = jump(a)
        if op in (49, 50):
            b = jump(b)
        if 51 <= op <= 59:
            code.extend(struct.pack('<4H', 31, a, observer+1, 0))
            code.extend(struct.pack('<4H', 51, observer, 0, 0))
        code.extend(struct.pack('<4H', op, a, b, c))
        if 51 <= op <= 59:
            code.extend(struct.pack('<4H', 51, observer, 0, 0))
    return pack(lumps, struct.unpack_from('<i', data, 56)[0])


def program(calls):
    strings = bytearray(1)
    code = bytearray(8)
    functions = bytearray(36)
    words = bytearray(28*4)

    def string(s):
        at = len(strings)
        strings.extend(s.encode() + b'\0')
        return at

    def word(x):
        at = len(words)//4
        if isinstance(x, str):
            x = string(x)
        words.extend(struct.pack('<f' if isinstance(x, float) else '<i', x))
        return at

    def function(name, first):
        index = len(functions)//36
        functions.extend(struct.pack('<7i8x', first, 0, 0, 0, string(name), 0, 0))
        return index

    def defs(names, fields):
        table = bytearray()
        at = 0 if fields else 28
        for name in names.split():
            vector = name.startswith('*')
            table.extend(struct.pack('<HHi', 3 if vector else 2, at, string(name.lstrip('*'))))
            at += 3 if vector else 1
        return table, at

    globals_, end = defs('self time frametime servertime cltime gamespeed intermission maxclients '
                         'player_localnum player_localentnum clientcommandframe servercommandframe '
                         '*view_angles *pmove_org *pmove_vel pmove_onground input_sequence input_timelength '
                         '*input_angles *input_movevalues input_buttons input_impulse trace_fraction '
                         'trace_allsolid trace_startsolid trace_plane_dist trace_inopen trace_inwater '
                         'trace_networkentity trace_endcontents *trace_endpos *trace_plane_normal trace_ent', False)
    words.extend(bytes(end*4-len(words)))
    fields, width = defs('entnum modelindex model *origin *mins *maxs *size *absmin *absmax modelflags '
                         'frame skin *angles *velocity renderflags flags drawmask solid owner', True)
    for name, n in [('CSQC_Ent_Update',360), ('CSQC_Parse_Event',361), ('CSQC_Parse_TempEntity',362)]:
        function(name, -n)
    function('CSQC_UpdateView', 1)
    for n, *args in calls:
        fn = word(function('getplayerkeyfloat' if not n else f'b{n}', -n))
        for i, value in enumerate(args):
            for k, x in enumerate(value if isinstance(value, tuple) else (value,)):
                code.extend(struct.pack('<4H', 31, word(x), 4+i*3+k, 0))
        code.extend(struct.pack('<4H', 51+len(args), fn, 0, 0))
    code.extend(bytes(8))
    return pack((code, globals_, fields, functions, strings, words), width)


def corpus():
    yield 'host.dat', (Path(__file__).resolve().parents[2]/'tests/csqc/host.dat').read_bytes()
    a, b = (1., 2., 3.), (4., 5., 6.)
    yield 'scene', program([(300,), (14,), (14,), (20,'progs/thing.mdl'), (3,2,'progs/thing.mdl'),
                            (2,2,a), (4,2,a,b), (302,2), (333,2,2.), (200,'progs/thing.mdl'),
                            (334,2.), (301,3.), (305,a,1500.,b), (640,2), (304,)])
    yield 'effects', program([(19,'a.wav'), (8,0,1.,'a.wav',0.75,1.), (177,'a.wav'),
                              (483,a,'b.wav',1.,0.5), (335,'TR_BLOOD'), (336,1.,0,a,b),
                              (421,a), (426,b), *((n,0,a,b) for n in range(428,431))])
    yield 'movement', program([(16,a,b,0.,0), (90,a,a,b,b,0.,0), (41,a), (345,9.), (347,0),
                              (45,'test_setting'), (448,'test_setting'), (349,), (354,'sv_antilag'),
                              (348,0.,'name'), (0,0.,'name'), (0,42.,'bad',5.), (504,0.,-1.)])
    yield 'brush', program([(14,), (3,1,'*1'), (2,1,(0.,0.,30.)), (16,(0.,0.,80.),a,0.,0),
                            (90,(0.,0.,100.),(-16.,-16.,-24.),(16.,16.,32.),a,0.,0)])
    yield 'physics', program([(14,), (2,1,(0.,0.,24.)), (345,9.), (347,1), (640,1),
                              (16,(0.,0.,80.),(0.,0.,-10.),0.,0)])
    for i in [-1., 0., 15., 255., 256.]:
        yield f'stat {i}', program([(330,i), (331,i), (331,i,4.,3.), (331,i,31.,32.), (332,i)])
    for prop in [4.,11.,12.,13.,14.,15.,16.,17.,18.,33.,34.,35.,36.,204.,205.]:
        yield f'property {prop}', program([(309,prop), (303,prop,b), (309,prop)])


def main():
    parser = argparse.ArgumentParser()
    for arg in ('reference', 'candidate'):
        parser.add_argument('--'+arg, required=True, type=Path)
    parser.add_argument('--module', type=Path, action='append', default=[], help='a real csprogs.dat, compared without messages')
    args = parser.parse_args()
    cases = list(corpus())
    cases = [(name, instrument(b)) for name, b in cases]
    for flags in (1, 4, 5, 2, 3):
        rules = bytes([1,1,4,7,8,100,0,50,0,8,6,2,127,48,1,0,128,96 | flags])
        if flags & 1:
            rules += struct.pack('<HH', 1, 0)
        if flags & 2:
            rules += struct.pack('<H3h3b', 2, 0, 800, 0, 0, 0, 0)
        rules += bytes([1,0,10])
        state = bytes([1,255,0,24,0,0,0,100]) + struct.pack('<ffBfBBB',0,0,0,1,0,0,0)
        flight = struct.pack('<BB6hfHHH',2,11,320,0,192,6400,0,0,1.026,2,0,1)
        cases.append((f'EZCSQC flags {flags}', rules+state+flight))
    real = [(path.name, path.read_bytes()) for path in args.module]

    def run(path, cases=cases, *quiet):
        data = (box_map(b'BSP2').hex()+'\n'+''.join(b.hex()+'\n' for _, b in cases)).encode()
        lines = subprocess.run([path.resolve(), *quiet], input=data, stdout=subprocess.PIPE,
                               check=True, timeout=30).stdout.splitlines()
        assert len(lines) == len(cases)
        return lines
    count = 0
    answers = [run(p) + (run(p, real, 'quiet') if real else []) for p in (args.reference, args.candidate)]
    for (name, _), a, b in zip(cases + real, *answers):
        if a != b:
            x, y = a.split(), b.split()
            i = next((k for k, pair in enumerate(zip(x,y)) if pair[0] != pair[1]), min(len(x),len(y)))
            raise SystemExit(f'{name} word {i}: C++ {x[max(0,i-3):i+4]}, Rust {y[max(0,i-3):i+4]}')
        count += a.count(b' |')
    print(f'{len(cases) + len(real)} CSQC client scenarios, {count} identical snapshots')


if __name__ == '__main__':
    main()
