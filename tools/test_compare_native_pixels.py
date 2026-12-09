"""The acceptance metric compares pixels, not channels or resized images."""
import importlib.util
from pathlib import Path
import unittest
from PIL import Image

spec = importlib.util.spec_from_file_location("compare",
    Path(__file__).with_name("compare-native-pixels.py"))
compare = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compare)


class CompareTest(unittest.TestCase):
    def test_one_pixel_with_three_different_channels_is_counted_once(self):
        a = Image.new("RGB", (4, 3))
        b = a.copy()
        b.putpixel((1, 2), (25, 75, 180))
        self.assertEqual(compare.diff(a, b)[:2], (1, (1, 2, 2, 3)))
        self.assertEqual(compare.diff(a, a)[:2], (0, None))

    def test_mismatched_size_is_an_error(self):
        with self.assertRaisesRegex(ValueError, "different dimensions"):
            compare.diff(Image.new("RGB", (2, 2)), Image.new("RGB", (3, 3)))
