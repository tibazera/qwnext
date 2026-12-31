"""Run with python -m unittest discover -s tests -p test_maphub_map.py."""
import sys
from pathlib import Path
import struct
import unittest

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import maphub_map as hub


class MaphubTest(unittest.TestCase):
    def test_animation_and_liquid_names_keep_engine_semantics(self):
        names = hub.names_for([(n,64,64) for n in ('+2switch','+0switch','+1switch','*lava1','*water1','*tele1','sky1')])
        self.assertEqual([n[2:] for n in names[:3]], ['mh0001']*3)
        self.assertTrue(names[3].startswith('*lava'))
        self.assertTrue(names[4].startswith('*water'))
        self.assertTrue(names[5].startswith('*tele'))
        self.assertTrue(names[6].startswith('sky'))

    def test_bad_lump_is_rejected(self):
        data = bytearray(b'BSP2' + bytes(120))
        struct.pack_into('<ii', data, 4, 120, 8)
        with self.assertRaises(ValueError): hub.lumps(data)

    def test_compiler_can_leave_unused_texture_slots(self):
        raw=struct.pack('<ii',1,-1)
        self.assertEqual(hub.textures(raw,missing=True),[('',0,0)])
        with self.assertRaises(ValueError): hub.textures(raw)

    def test_slime_and_cutout_keep_contents_and_transparency(self):
        names=hub.names_for([('*slime1',64,64),('{plant',64,64)])
        self.assertTrue(names[0].startswith('*slime'))
        self.assertTrue(names[1].startswith('{'))
        im,_=hub.art(114,'{plant',256,512)
        self.assertEqual(im.mode,'RGBA')
        _,raw=hub.miptex(im,names[1],64,64,np.zeros((256,3)),False)
        self.assertIn(255,raw[40:])

    def test_nonluminous_art_never_uses_fullbright_palette(self):
        pal = np.arange(768,dtype=np.uint8).reshape(256,3)
        _, data = hub.miptex(Image.new('RGB',(64,64),(240,240,240)), 'test',64,64,pal,False)
        self.assertLess(max(data[40:]),224)
        self.assertEqual(len(data),40+64*64+32*32+16*16+8*8)

    def test_same_seed_draws_identical_art_at_reference_aspect(self):
        a, kind = hub.art(1,'brick',128,64)
        b, _ = hub.art(1,'brick',128,64)
        self.assertEqual(kind,'brick')
        self.assertEqual(a.size,(512,256))
        self.assertEqual(a.tobytes(),b.tobytes())

    def test_contents_walks_front_back_and_collision_hulls(self):
        parts=[b'']*15
        parts[1]=struct.pack('<4fi',1,0,0,0,0)
        parts[5]=struct.pack('<iii6fII',0,-1,-2,*([0]*8))
        parts[9]=struct.pack('<iii',0,-1,-2)
        parts[10]=b''.join(struct.pack('<ii6fII4B',c,0,*([0]*12)) for c in (-1,-2))
        parts[14]=bytes(64)
        points=np.array([[10,0,0],[-10,0,0]])
        for hull in (0,1): self.assertEqual(hub.contents(parts,points,hull).tolist(),[-1,-2])


if __name__ == '__main__': unittest.main()
