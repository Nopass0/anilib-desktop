"""Small test of the native screenshot gate, not evidence of GPUI rendering."""

from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import unittest

spec = spec_from_file_location("avatar_gate", Path(__file__).with_name("verify-avatar-frame.py"))
gate = module_from_spec(spec)
spec.loader.exec_module(gate)


class NativeAvatarGateTest(unittest.TestCase):
    size = (32, 32)
    background = b"".join(bytes([i, i + 1, i + 2]) for i in range(64)) * 16

    def test_rejects_black_image_and_wrong_dimensions(self):
        with self.assertRaisesRegex(ValueError, "blank"):
            gate.check_pixels(bytes(32 * 32 * 3), "GUEST", self.size)
        with self.assertRaisesRegex(ValueError, "dimensions"):
            gate.check_pixels(self.background[:-3], "GUEST", self.size)

    def test_verifies_current_avatar_and_omits_stale_avatar(self):
        a = bytes(gate.COLORS["A"]) * 350 + self.background[350 * 3 :]
        b = bytes(gate.COLORS["B"]) * 350 + self.background[350 * 3 :]
        gate.check_pixels(a, "A", self.size)
        gate.check_pixels(b, "B", self.size)
        gate.check_pixels(self.background, "GUEST", self.size)
        with self.assertRaisesRegex(ValueError, "stale"):
            gate.check_pixels(a, "GUEST", self.size)
        with self.assertRaisesRegex(ValueError, "expected.*got 0"):
            gate.check_pixels(b, "A", self.size)
