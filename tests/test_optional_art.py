import importlib.util
import sys
from pathlib import Path
import tempfile
import unittest
from zipfile import ZipFile

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'tools'))
from import_maps import import_maps
from import_optional_art import member_path


class OptionalArtTest(unittest.TestCase):
    def test_archive_names_stay_inside_pack(self):
        for name in ('../a','/a','C:/a','progs/../../a',''):
            with self.assertRaises(ValueError):member_path(name)
        self.assertEqual(str(member_path('progs/v_axe.mdl')),'progs/v_axe.mdl')

    def test_maps_from_pk3_and_loose_are_imported_without_models(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);src=root/'src';qw=src/'qw';qw.mkdir(parents=True)
            with ZipFile(qw/'a.pk3','w') as z:
                z.writestr('maps/test.bsp',b'archive');z.writestr('maps/another.bsp',b'other');z.writestr('progs/player.mdl',b'no')
            (qw/'maps').mkdir();(qw/'maps/test.bsp').write_bytes(b'loose')
            dest=root/'dest';self.assertEqual(import_maps(src,dest),3)
            self.assertEqual((dest/'qw/maps/test.bsp').read_bytes(),b'loose')
            self.assertFalse((dest/'qw/progs').exists())

    def test_archive_traversal_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);(root/'src/qw').mkdir(parents=True)
            with ZipFile(root/'src/qw/a.pk3','w') as z:z.writestr('maps/../../oops.bsp',b'bad')
            with self.assertRaises(ValueError):import_maps(root/'src',root/'dest')


if __name__=='__main__':unittest.main()
