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

    def test_expected_color_must_stay_inside_the_avatar_region(self):
        box = (4, 4, 24, 22)
        good = bytearray(self.background)
        for y in range(4, 22):
            start = (y * self.size[0] + 4) * 3
            good[start:start + 20 * 3] = bytes(gate.COLORS["A"]) * 20
        gate.check_pixels(bytes(good), "A", self.size, box)
        misplaced = bytes(gate.COLORS["A"]) * 350 + self.background[350 * 3:]
        with self.assertRaisesRegex(ValueError, "outside the avatar region"):
            gate.check_pixels(misplaced, "A", self.size, box)
        good[-3:] = bytes(gate.COLORS["A"])
        with self.assertRaisesRegex(ValueError, "1 avatar pixels outside"):
            gate.check_pixels(bytes(good), "A", self.size, box)

    def test_region_never_uses_coordinates_outside_the_client_area(self):
        with self.assertRaisesRegex(ValueError, "outside the client area"):
            gate.check_pixels(self.background, "GUEST", self.size, (0, 0, 33, 32))

    def test_switch_requires_same_marker_mask_not_just_same_count(self):
        box = (4, 4, 26, 22)

        def fixture(state, x):
            raw = bytearray(self.background)
            for y in range(4, 22):
                offset = (y * self.size[0] + x) * 3
                raw[offset:offset + 60] = bytes(gate.COLORS[state]) * 20
            return bytes(raw)

        left = fixture("A", 4)
        same = fixture("B", 4)
        shifted = fixture("B", 5)
        self.assertEqual(gate.verify_switch(left, same, self.size, box), 360)
        gate.check_pixels(shifted, "B", self.size, box)
        with self.assertRaisesRegex(ValueError, "changed at 36 pixels"):
            gate.verify_switch(left, shifted, self.size, box)

    def test_missing_requires_both_initials_tile_and_centered_glyph(self):
        bounds = (0, 0, 32, 32)
        with self.assertRaisesRegex(ValueError, "no initials tile"):
            gate.check_pixels(self.background, "MISSING", self.size, bounds)
        disc = bytearray(bytes(gate.MISSING_BACKGROUND) * (32 * 32))
        for i in range(32):
            disc[i * 3:i * 3 + 3] = self.background[i * 3:i * 3 + 3]
        with self.assertRaisesRegex(ValueError, "no light initials"):
            gate.check_pixels(bytes(disc), "MISSING", self.size, bounds)
        for y in range(14, 18):
            for x in range(14, 18):
                offset = (y * 32 + x) * 3
                disc[offset:offset + 3] = bytes((244, 244, 245))
        gate.check_pixels(bytes(disc), "MISSING", self.size, bounds)
        disc[-3:] = bytes(gate.COLORS["B"])
        with self.assertRaisesRegex(ValueError, "stale avatar"):
            gate.check_pixels(bytes(disc), "MISSING", self.size, bounds)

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
