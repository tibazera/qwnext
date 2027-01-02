"""Run one game in ezquakesv and in the Rust server, step by step, and compare every entity and global after each step.

The game is a small QuakeC program assembled here: things that fall, bounce, fly, walk, push and think, told what to do by a
random script. --map adds real maps; without them the map of boxes of check_move.py is used, in every format and liquid."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import random
import re
import shutil
import struct
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
from check_move import box_map  # noqa: E402

GLOBALS = '''e self e other e world f time f frametime e newmis f force_retouch s mapname f serverflags f total_secrets f total_monsters
f found_secrets f killed_monsters f parm1 f parm2 f parm3 f parm4 f parm5 f parm6 f parm7 f parm8 f parm9 f parm10 f parm11 f parm12
f parm13 f parm14 f parm15 f parm16 v v_forward v v_up v v_right f trace_allsolid f trace_startsolid f trace_fraction v trace_endpos
v trace_plane_normal f trace_plane_dist e trace_ent f trace_inopen f trace_inwater e msg_entity n main n StartFrame n PlayerPreThink
n PlayerPostThink n ClientKill n ClientConnect n PutClientInServer n ClientDisconnect n SetNewParms n SetChangeParms'''
FIELDS = '''f modelindex v absmin v absmax f ltime f lastruntime f movetype f solid v origin v oldorigin v velocity v angles v avelocity
s classname s model f frame f skin f effects v mins v maxs v size n touch n use n think n blocked f nextthink e groundentity f health
f frags f weapon s weaponmodel f weaponframe f currentammo f ammo_shells f ammo_nails f ammo_rockets f ammo_cells f items f takedamage
e chain f deadflag v view_ofs f button0 f button1 f button2 f impulse f fixangle v v_angle s netname e enemy f flags f colormap f team
f max_health f teleport_time f armortype f armorvalue f waterlevel f watertype f ideal_yaw f yaw_speed e aiment e goalentity
f spawnflags s target s targetname f dmg_take f dmg_save e dmg_inflictor e owner v movedir s message f sounds s noise s noise1
s noise2 s noise3 f gravity f maxspeed v movement f wait f dist f order f met e by v dest'''
OWN = '''f count f p_f1 f p_f2 f p_f3 v p_v1 v p_v2 f r_f f r_f2 v r_v v r_v2 e r_e e tmp f p_spoil f slow'''
BUILTINS = dict(makevectors=1, setorigin=2, setmodel=3, setsize=4, random=7, sound=8, normalize=9, vectoyaw=13, spawn=14, remove=15,
                traceline=16, checkclient=17, precache_sound=19, precache_model=20, findradius=22, walkmove=32, droptofloor=34,
                checkbottom=40, pointcontents=41, changeyaw=49, vectoangles=51, movetogoal=67)
KINDS = dict(s=1, f=2, v=3, e=4, d=5, n=6)
LOAD, STOREP = dict(f=24, v=25, s=26, e=27, d=28, n=29), dict(f=37, v=38, s=39, e=40, d=41, n=42)
STORE = dict(f=31, v=32, s=33, e=34, d=35, n=36)
BOXES = (((-16, -16, -24), (16, 16, 32)), ((-8, -8, 0), (8, 8, 16)), ((0, 0, 0), (0, 0, 0)), ((-32, -32, -24), (32, 32, 40)))


class Program:
    """Just enough of a QuakeC compiler: every temporary has a place of its own."""

    def __init__(self):
        self.text, self.names, self.code = bytearray(1), {}, [(0, 0, 0, 0)]
        self.functions, self.globals, self.fields = [(0, 0)], {}, {}
        self.data, self.at = {}, 28
        for kind, name in zip(*[iter((GLOBALS + ' ' + OWN).split())] * 2):
            self.globals[name] = (kind, self.place(3 if kind == 'v' else 1))
        at = 0
        for kind, name in zip(*[iter(FIELDS.split())] * 2):
            self.fields[name] = (kind, at)
            at += 3 if kind == 'v' else 1
        self.width, self.constants = at, {}
        for name, number in BUILTINS.items():
            self.function(name, -number)

    def place(self, size=1):
        self.at += size
        return self.at - size

    def string(self, s):
        if s not in self.names:
            self.names[s] = len(self.text)
            self.text += s.encode() + b'\0'
        return self.names[s]

    def function(self, name, first):
        self.functions.append((first, self.string(name)))
        place = self.place()
        self.data[place] = len(self.functions) - 1
        self.globals['@' + name] = ('n', place)
        if name in self.globals:
            self.data[self.globals[name][1]] = len(self.functions) - 1

    def constant(self, x):
        if x not in self.constants:
            self.constants[x] = place = self.place(3 if isinstance(x, tuple) else 1)
            if isinstance(x, tuple):
                self.data.update({place + i: float(v) for i, v in enumerate(x)})
            else:
                self.data[place] = self.string(x[1:]) if isinstance(x, str) else float(x)
        return ('v' if isinstance(x, tuple) else 's' if isinstance(x, str) else 'f'), self.constants[x]

    def field(self, name):
        if '.' + name not in self.constants:
            self.constants['.' + name] = place = self.place()
            self.data[place] = self.fields[name][1]
        return self.constants['.' + name]

    def value(self, x):
        """A number, a vector, "text", a global or entity.field."""
        if isinstance(x, tuple) and x and isinstance(x[0], str):  # the result of something: (kind, place)
            return x
        if not isinstance(x, str) or x.startswith('"'):
            return self.constant(x)
        if '.' in x:
            entity, field = x.split('.')
            kind, to = self.fields[field][0], self.place(3)
            self.code.append((LOAD[kind], self.value(entity)[1], self.field(field), to))
            return kind, to
        return self.globals[x]

    def set(self, to, x):
        kind, a = self.value(x)
        if '.' in to:
            entity, field = to.split('.')
            pointer = self.place()
            self.code.append((30, self.value(entity)[1], self.field(field), pointer))
            self.code.append((STOREP[self.fields[field][0]], a, pointer, 0))
        else:
            self.code.append((STORE[kind], a, self.globals[to][1], 0))

    def do(self, op, a, b, kind='f'):
        a, b, to = self.value(a)[1], self.value(b)[1], self.place(3)
        self.code.append((op, a, b, to))
        return kind, to

    def add(self, a, b):
        return self.do(7 if self.value(a)[0] == 'v' else 6, a, b, self.value(a)[0])

    def scale(self, v, f):
        return self.do(4, v, f, 'v')

    def call(self, name, *args, kind='f'):
        for i, x in enumerate(args):
            k, a = self.value(x)
            self.code.append((STORE[k], a, 4 + 3 * i, 0))
        self.code.append((51 + len(args), self.globals['@' + name][1], 0, 0))
        to = self.place(3)
        self.code.append((STORE[kind], 1, to, 0))
        return kind, to

    def unless(self, test, body):
        at = len(self.code)
        self.code.append(None)
        body()
        self.code[at] = (49, self.value(test)[1], len(self.code) - at, 0)

    def when(self, test, body):
        at = len(self.code)
        self.code.append(None)
        body()
        self.code[at] = (50, self.value(test)[1], len(self.code) - at, 0)

    def define(self, name, body):
        first = len(self.code)
        body()
        self.code.append((0, 0, 0, 0))
        self.function(name, first)

    def build(self):
        def defs(what):
            items = [(k, n, o) for n, (k, o) in what.items() if not n.startswith('@')]
            return b''.join(struct.pack('<HHi', KINDS[k], o, self.string(n)) for k, n, o in items)
        gd, fd = defs(self.globals), defs(self.fields)
        words = bytearray(4 * (self.at + 8))
        for at, x in self.data.items():
            struct.pack_into('<f' if isinstance(x, float) else '<i', words, 4 * at, x)
        code = b''.join(struct.pack('<4H', *(x & 65535 for x in op)) for op in self.code)
        functions = b''.join(struct.pack('<7i8x', first, 0, 0, 0, name, 0, 0) for first, name in self.functions)
        out = bytearray(60)
        struct.pack_into('<ii', out, 0, 6, 54730)
        for i, (lump, size) in enumerate(((code, 8), (gd, 8), (fd, 8), (functions, 36), (self.text, 1), (words, 4))):
            struct.pack_into('<ii', out, 8 + 8 * i, len(out), len(lump) // size)
            out += lump
            out += bytes(-len(out) % 4)
        struct.pack_into('<i', out, 56, self.width)
        return bytes(out)


def game():
    p = Program()

    def later(seconds):
        p.set('self.nextthink', p.add('time', seconds))

    def tell(what):  # who met whom, and when among all the others
        p.set('count', p.add('count', 1))
        p.set('self.order', 'count')
        p.set('self.met', p.add('self.met', what))
        p.set('self.by', 'other')

    def worldspawn():
        for name in ('progs/player.mdl', 'progs/missile.mdl'):
            p.call('precache_model', f'"{name}')
        for name in ('misc/h2ohit1.wav', 'demon/dland2.wav'):
            p.call('precache_sound', f'"{name}')
    p.define('worldspawn', worldspawn)
    p.define('thing', lambda: p.set('self.movetype', 6))
    p.define('StartFrame', lambda: p.set('count', p.add('count', 1)))

    def pre():
        tell(100)
        p.when('slow', lambda: p.set('self.velocity', p.scale('self.velocity', 'slow')))
    p.define('PlayerPreThink', pre)
    p.define('PlayerPostThink', lambda: tell(1000))
    for name in ('ClientKill', 'ClientDisconnect', 'SetChangeParms'):
        p.define(name, lambda: None)
    p.define('SetNewParms', lambda: p.set('parm3', 7))
    p.define('ClientConnect', lambda: p.set('self.frags', 'parm3'))

    def put():
        for field, x in dict(health=100, movetype=3, solid=3, flags=8, view_ofs=(0, 0, 22)).items():
            p.set('self.' + field, x)
        p.call('setmodel', 'self', '"progs/player.mdl')
        p.call('setsize', 'self', *BOXES[0])
        p.call('setorigin', 'self', 'p_v1')
    p.define('PutClientInServer', put)

    p.define('t_note', lambda: tell(1))
    p.define('t_remove', lambda: (tell(1), p.call('remove', 'self')))
    p.define('t_bounce', lambda: (tell(1), p.when('other', lambda: p.set('other.velocity', p.add('other.velocity', (0, 0, 90))))))
    p.define('t_teleport', lambda: (tell(1), p.when('other', lambda: p.call('setorigin', 'other', 'self.dest'))))
    p.define('t_block', lambda: tell(10))
    p.define('t_reverse', lambda: (tell(10), p.set('self.velocity', p.scale('self.velocity', -1))))

    def thinker(name, *body):
        p.define(name, lambda: (tell(0), later('self.wait'), *(part() for part in body)))
    thinker('k_wait')
    thinker('k_goal', lambda: p.call('movetogoal', 'self.dist'))
    thinker('k_walk', lambda: p.set('self.frame', p.call('walkmove', 'self.ideal_yaw', 'self.dist')))
    thinker('k_turn', lambda: p.call('changeyaw'))
    thinker('k_drop', lambda: p.set('self.frame', p.call('droptofloor')))
    thinker('k_jump', lambda: p.set('self.velocity', p.add('self.velocity', (30, -20, 200))))
    thinker('k_shift', lambda: p.call('setorigin', 'self', p.add('self.origin', (0, 0, 4))))  # a door that snaps into place
    thinker('k_push', lambda: p.set('self.nextthink', p.add('self.ltime', 'self.wait')))
    thinker('k_see', lambda: p.set('self.enemy', p.call('checkclient', kind='e')))
    thinker('k_random', lambda: p.set('self.skin', p.call('random')))
    p.define('k_remove', lambda: (tell(0), p.call('remove', 'self')))

    def shoot():
        p.call('makevectors', 'self.angles')
        p.set('tmp', p.call('spawn', kind='e'))
        for field, x in dict(owner='self', movetype=9, solid=2, touch='@t_remove', think='@k_remove').items():
            p.set('tmp.' + field, x)
        p.set('tmp.velocity', p.scale('v_forward', 'self.dist'))
        p.set('tmp.nextthink', p.add('time', 2))
        p.call('setmodel', 'tmp', '"progs/missile.mdl')
        p.call('setsize', 'tmp', *BOXES[2])
        p.call('setorigin', 'tmp', p.add('self.origin', (0, 0, 16)))
        p.set('newmis', 'tmp')
    thinker('k_shoot', shoot)

    def make():
        p.set('r_e', p.call('spawn', kind='e'))
        p.set('r_e.movetype', 'p_f1')
        p.set('r_e.solid', 'p_f2')
        p.set('r_e.flags', 'p_f3')
        p.call('setmodel', 'r_e', '"progs/player.mdl')
        for i, box in enumerate(BOXES):
            p.unless(p.do(6, 'p_spoil', float(-i)), lambda box=box: p.call('setsize', 'r_e', *box))
        p.call('setorigin', 'r_e', 'p_v1')
    p.define('make', make)

    def lift():
        p.set('r_e', p.call('spawn', kind='e'))
        p.set('r_e.movetype', 7)
        p.set('r_e.solid', 4)
        p.set('r_e.velocity', 'p_v2')
        p.call('setmodel', 'r_e', '"*1')
        p.call('setorigin', 'r_e', 'p_v1')
    p.define('lift', lift)

    def change():  # a lift stays one
        p.when(p.do(6, 'self.movetype', -7.), lambda: (p.set('self.movetype', 'p_f1'), p.set('self.solid', 'p_f2'),
                                                       p.set('self.flags', 'p_f3'), p.call('setorigin', 'self', 'self.origin')))
    p.define('change', change)
    p.define('place', lambda: p.call('setorigin', 'self', 'p_v1'))
    p.define('kill', lambda: p.call('remove', 'self'))
    p.define('drop', lambda: p.set('r_f', p.call('droptofloor')))
    p.define('bottom', lambda: p.set('r_f', p.call('checkbottom', 'self')))
    p.define('contents', lambda: p.set('r_f', p.call('pointcontents', 'p_v1')))
    p.define('line', lambda: p.call('traceline', 'p_v1', 'p_v2', 'p_f1', 'self'))
    p.define('near', lambda: p.set('r_e', p.call('findradius', 'p_v1', 'p_f1', kind='e')))
    p.define('look', lambda: p.set('r_e', p.call('checkclient', kind='e')))
    p.define('noise', lambda: p.call('sound', 'self', 'p_f1', '"demon/dland2.wav', 'p_f2', 'p_f3'))

    def sums():
        p.call('makevectors', 'p_v1')
        p.set('r_v', p.call('normalize', 'p_v1', kind='v'))
        p.set('r_v2', p.call('vectoangles', 'p_v1', kind='v'))
        p.set('r_f', p.call('vectoyaw', 'p_v1'))
        p.set('r_f2', p.call('random'))
    p.define('sums', sums)
    return p


class Script:
    def __init__(self, program, rng, spots, sounds):
        self.p, self.rng, self.spots = program, rng, spots
        self.lines = [f'F {o + i} {k}' for k, o in program.fields.values() if k in 'fve' for i in range(3 if k == 'v' else 1)]
        self.lines += [f'G {o + i} {k}' for n, (k, o) in program.globals.items() if k in 'fve' and n != 'world' for i in range(3 if k == 'v' else 1)]
        self.lines += [f'R {program.globals["r_e"][1]}', f'S {int(sounds)}']

    @staticmethod
    def word(x):
        return x if isinstance(x, str) else f'x{struct.unpack("<I", struct.pack("<f", x))[0]:08x}'

    def set(self, entity, **fields):
        for name, x in fields.items():
            for i, v in enumerate(x if isinstance(x, tuple) else (x,)):
                self.lines.append(f'w {entity} {self.p.fields[name][1] + i} {self.word(v)}')

    def call(self, entity, name, **parms):
        for g, x in parms.items():
            for i, v in enumerate(x if isinstance(x, tuple) else (x,)):
                self.lines.append(f'g {self.p.globals[g][1] + i} {self.word(v)}')
        self.lines.append(f'c {entity} {name}')

    def spot(self, far=40):
        return tuple(round(c + self.rng.uniform(-far, far), 3) for c in self.rng.choice(self.spots))

    def speed(self, most):
        return tuple(round(self.rng.uniform(-most, most), 2) for _ in range(3))

    def busy(self):
        """What it does by itself: think, touch."""
        rng = self.rng
        think = rng.choice('wait goal goal walk walk turn drop jump see random shoot remove'.split())
        self.set('r', think='@k_' + think, nextthink=rng.uniform(1, 3), wait=rng.choice((0.05, 0.1, 0.013, 0.3, 1.)),
                 dist=rng.choice((4., 8., 16., 300., 1000.) if think == 'shoot' else (2., 8., 16., 23.)), ideal_yaw=rng.choice((0., 45., 90., 200., 315.)),
                 yaw_speed=rng.choice((10., 20., 90.)), goalentity=rng.choice(('e1', 'e2', '%3', '%5')), enemy=rng.choice(('e0', 'e1', '%4')),
                 touch=rng.choice(('x0', '@t_note', '@t_note', '@t_remove', '@t_bounce', '@t_teleport')), dest=self.spot(),
                 avelocity=self.speed(200))

    def thing(self):
        rng = self.rng
        kind, solid = rng.choice((4., 4., 4., 5., 6., 6., 8., 9., 10., 10., 0., 15.)), rng.choice((0., 1., 1., 2., 2., 3., 3.))
        flags = rng.choice((0., 0., 32., 32., 33., 34., 256., 512., 544., 1568.))
        self.call('e0', 'make', p_f1=kind, p_f2=solid, p_f3=flags, p_v1=self.spot(), p_spoil=float(rng.randrange(4)))
        self.set('r', velocity=rng.choice((self.speed(300), self.speed(1500), (0., 0., 0.))), health=rng.choice((0., 100.)))
        self.busy()

    def lift(self, at):
        rng = self.rng
        self.call('e0', 'lift', p_v1=at, p_v2=rng.choice(((0., 0., 60.), (0., 0., -60.), (100., 0., 0.), (0., -80., 30.), (0., 0., 0.))))
        self.set('r', think=rng.choice(('@k_shift', '@k_push')), nextthink=rng.choice((0., rng.uniform(0.1, 2))), wait=0.5,
                 blocked=rng.choice(('x0', '@t_block', '@t_reverse')), touch=rng.choice(('x0', '@t_note')))

    def play(self, steps):
        rng, angle = self.rng, 0.
        self.lines.append(f'g {self.p.globals["r_e"][1]} e0')
        for i, x in enumerate(rng.choice(self.spots)):
            self.lines.append(f'g {self.p.globals["p_v1"][1] + i} {self.word(float(x))}')
        self.lines.append('j 1')
        friends = 1
        for _ in range(8):
            self.thing()
        for step in range(steps):
            if step == steps // 4:  # somebody else comes
                self.lines.append('j 2')
                friends = 2
            who = rng.randint(1, friends)
            what = rng.random()
            if what < 0.5:
                self.lines.append(f't {rng.choice((0.013, 0.014, 0.02, 0.025, 0.05, 0.1, 0.25, 0.005)):.3f}')
            elif what < 0.75:
                cmds, angle = [], angle + rng.uniform(-40, 40)
                for _ in range(rng.choice((1, 1, 1, 2, 3))):
                    cmds += [rng.choice((1, 7, 13, 13, 25, 50, 51, 77, 120, 255)), self.word(rng.uniform(-90, 90)), self.word(angle),
                             rng.choice((0, 320, 400, -400)), rng.choice((0, 0, 320, -400)), rng.choice((0, 0, 0, 200, -200)),
                             rng.choice((0, 0, 1, 2, 2, 7)), rng.choice((0, 0, 0, 5))]
                self.lines.append(f'm {who} {len(cmds) // 8} ' + ' '.join(map(str, cmds)))
            elif what < 0.78:
                self.lines.append(f'v {who} {rng.choice((0, 1, 1, 1))}')
            elif what < 0.82:
                self.thing()
            elif what < 0.84:
                self.set(f'e{who}', **rng.choice((dict(velocity=self.speed(900)), dict(movetype=rng.choice((3., 3., 3., 5., 0., 15.))), dict(health=rng.choice((100., 0.))),
                                             dict(fixangle=rng.choice((0., 1.))), dict(dmg_take=rng.choice((0., 30.)), dmg_save=12., dmg_inflictor='%7'),
                                             dict(effects=8., weaponframe=3., frame=17., skin=1.), dict(ammo_shells=25., items=4097., armorvalue=300.), dict(teleport_time=rng.choice((0., 1.))), dict(solid=rng.choice((3., 3., 0., 1.))),
                                             dict(nextthink=2., think='@k_wait', wait=0.01))))
                self.call(f'e{who}', 'place', p_v1=self.spot())
            elif what < 0.85:
                self.lines.append(f'g {self.p.globals["slow"][1]} {self.word(rng.choice((0., 0., 0.5, 0.98)))}')
            elif what < 0.86:
                self.lines.append(f'g {self.p.globals["force_retouch"][1]} {self.word(2.)}')
            else:
                some = f'%{rng.randrange(60)}'
                name = rng.choice('change change kill drop bottom contents line line line near near look noise sums place'.split())
                parms = dict(change=dict(p_f1=rng.choice((4., 6., 10.)), p_f2=rng.choice((0., 1., 2., 3.)), p_f3=rng.choice((0., 32., 512.))),
                             contents=dict(p_v1=self.spot()), place=dict(p_v1=self.spot()), near=dict(p_v1=self.spot(), p_f1=rng.uniform(10, 400)),
                             line=dict(p_v1=self.spot(), p_v2=self.spot(300), p_f1=rng.choice((0., 0., 1., 2.))),
                             noise=dict(p_f1=float(rng.randrange(8)), p_f2=rng.choice((1., 0.5)), p_f3=rng.choice((1., 0., 2.))),
                             sums=dict(p_v1=rng.choice((self.speed(180), (0., 0., 1.), (0., 0., 0.), (0., 0., -3.))))).get(name, {})
                self.call(rng.choice(('e0', 'e1', some)) if name == 'line' else some, name, **parms)
        return '\n'.join(self.lines) + '\n'


def lump(bsp, n):
    at, size = struct.unpack_from('<ii', bsp, 4 + 8 * n)
    return bsp[at:at + size]


def with_things(bsp, spots):
    """The map again, with something of the game in it: one that stays, one for other games and one nobody knows."""
    return with_text(bsp,  '{ "classname" "worldspawn" }\n' + ''.join(f'{{ "classname" "{name}" "origin" "{x} {y} {z}" "angle" "90" "spawnflags" "{flags}" }}\n'
                                                     for (x, y, z), name, flags in zip(spots * 3, ('thing', 'thing', 'unknown'), (0, 2048, 0))))


def with_text(bsp, text):
    data = text.encode() + b'\0'
    bsp = bytearray(bsp)
    at, = struct.unpack_from('<i', bsp, 4 + 8 * 14)
    if not struct.unpack_from('<i', bsp, at + 52)[0]:  # how many leaves may be seen: the map of boxes does not say
        struct.pack_into('<i', bsp, at + 52, 1)
    return bsp[:4] + struct.pack('<ii', len(bsp), len(data)) + bsp[12:] + data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--map', type=Path, action='append', default=[])
    parser.add_argument('--steps', type=int, default=400)
    parser.add_argument('--games', type=int, default=4, help='games on each map')
    parser.add_argument('--keep', type=Path, help='leave the files of the first difference here')
    args = parser.parse_args()
    program = game()
    progs = program.build()
    boxes = [(0, 0, 40), (-120, 60, 30), (200, -50, 60), (90, 100, 90), (40, -140, 26)]
    jobs = []
    for air in (-1, -3, -4, -5):
        for magic in (b'\x1d\0\0\0', b'BSP2', b'2PSB'):
            jobs += [(f'boxes{air}', with_things(box_map(magic, air), boxes), boxes, True, n) for n in range(args.games)]
    for path in args.map:
        bsp = path.read_bytes()
        found = re.findall(r'\{[^{}]*?"classname"\s+"(?:info_|item_|weapon_)[^{}]*\}', lump(bsp, 0).decode('latin1'))
        found = [re.search(r'"origin"\s+"(\S+) (\S+) (\S+)"', s) for s in found]
        spots = [tuple(float(x) for x in m.groups()) for m in found if m]
        jobs += [(path.stem, with_things(bsp, spots), spots, True, n) for n in range(args.games)]

    names = {o + i: k + ('.' + 'xyz'[i] if kind == 'v' else '') for k, (kind, o) in program.fields.items() for i in range(3 if kind == 'v' else 1)}

    def named(lines):
        out = []
        for line in lines[:24]:
            what, x = line[2:].split(' ', 1)
            e, _, f = what.partition('.')
            x = f'{struct.unpack("<f", bytes.fromhex(x)[::-1])[0]:.9g}' if re.fullmatch('[0-9a-f]{8}', x) else x
            out.append(f'{e}.{names[int(f)]} {x}' if f else f'{e} {x}')
        return ', '.join(out)

    with tempfile.TemporaryDirectory() as folder:
        def compare(job):
            number, (name, bsp, spots, sounds, n) = job
            base = Path(folder, str(number))
            (base / 'qw/maps').mkdir(parents=True)
            (base / 'id1').mkdir()
            (base / 'qw/qwprogs.dat').write_bytes(progs)
            (base / 'qw/maps/test.bsp').write_bytes(bsp)
            (base / 'qw/server.cfg').write_text('sv_progtype 0\nsv_speedcheck 0\nsv_antilag 0\ndeathmatch 1\nmap test\n')
            rng = random.Random(number * 1000 + n)
            script = Script(program, rng, spots, sounds)
            if n % 2 == 0:
                script.lift((0., 0., 0.) if sounds else (0., 0., 8.))
            (base / 'script').write_text(script.play(args.steps))
            files = [base / 'qw/qwprogs.dat', base / 'qw/maps/test.bsp', base / 'script']
            try:
                ref = subprocess.run([args.reference.resolve(), str(base), str(base / 'script'), str(28000 + number)], capture_output=True, text=True, timeout=60, errors='replace')
                out, why = ref.stdout, f'exit {ref.returncode}'
            except subprocess.TimeoutExpired as e:  # a server that gave up waits for ever
                out, why = (e.stdout or b'').decode('latin1'), 'gave up'
            cand = subprocess.run([args.candidate.resolve(), *map(str, files)], capture_output=True, text=True)
            a, b = [line for line in out.splitlines() if line.startswith('= ')], cand.stdout.splitlines()
            shutil.rmtree(base) if a == b else None
            if a == b and ref.returncode == 0:
                return len(a)
            at = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
            step = next((x for x in reversed(b[:at + 1]) if x.startswith('= step')), '= step -1 0')
            ops = [x for x in (base / 'script').read_text().splitlines() if x[0] in 'jtcmv'] if base.exists() else []
            op = ops[int(step.split()[2])] if ops else ''

            def rest(lines):  # of that step
                end = next((i for i in range(at, len(lines)) if lines[i].startswith('= step') and i > at), len(lines))
                return lines[at:end]
            mine, theirs = rest(a), rest(b)
            return (f'{name} game {n}, {step}: {op}\n  C:    {why} {out.splitlines()[-1:] if len(a) <= at else ""} {named([x for x in mine if x not in theirs])}'
                    f'\n  Rust: {cand.stderr.strip()[-200:]} {named([x for x in theirs if x not in mine])}')


        with ThreadPoolExecutor(4) as pool:
            results = list(pool.map(compare, enumerate(jobs)))
        first = next((n for n, r in enumerate(results) if isinstance(r, str)), None)
        if args.keep and first is not None:
            shutil.copytree(Path(folder, str(first)), args.keep, dirs_exist_ok=True)
    bad = [r for r in results if isinstance(r, str)]
    if bad:
        raise SystemExit(f'{len(bad)} of {len(jobs)} games differ\n' + '\n'.join(bad[:3]))
    print(f'server: {len(jobs)} games of {args.steps} steps, {sum(results)} changes match')


if __name__ == '__main__':
    main()
