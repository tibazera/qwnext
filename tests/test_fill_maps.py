import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools/art'))
from fill_maps import draw, material


class FillMapsTest(unittest.TestCase):
    def test_buttons_and_materials_are_repeatable(self):
        self.assertEqual(material('+0button'), 'button')
        self.assertEqual(material('wood_door'), 'wood')
        first, kind = draw('brick_wall', 64, 32)
        second, _ = draw('brick_wall', 64, 32)
        self.assertEqual(kind, 'brick')
        self.assertEqual(first.size, (512, 256))
        self.assertEqual(first.tobytes(), second.tobytes())


if __name__ == '__main__':
    unittest.main()
