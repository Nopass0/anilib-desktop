"""The acceptance metric compares pixels, not channels or resized images."""
import importlib.util
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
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

    def _save(self, root, engine):
        image = root / f"{engine}.png"
        sidecar = root / f"{engine}.json"
        Image.new("RGB", (3, 2)).save(image)
        info = {
            "engine": engine, "revision": ("a" if engine == "tauri" else "b") * 40,
            "sha256": hashlib.sha256(image.read_bytes()).hexdigest(), "size": [3, 2],
            "dpi": 96, "platform": "windows", "theme": "dark",
            "fixture": "catalog-v1", "screen": "settings", "phase": "settled",
        }
        sidecar.write_text(json.dumps(info))
        return image, sidecar, info

    def test_matching_conditions_allow_different_engine_and_revision(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            inputs = [self._save(root, engine) for engine in ("tauri", "gpui")]
            records = [compare.capture_metadata(image, meta, info["engine"], (3, 2))
                       for image, meta, info in inputs]
            compare.verify_capture_pair(*records)
            candidate = records[1]
            changes = {"dpi": 120, "phase": "running", "screen": "profile",
                       "fixture": "catalog-v2", "theme": "light", "platform": "linux"}
            for label, value in changes.items():
                with self.subTest(label=label), self.assertRaisesRegex(ValueError, label):
                    compare.verify_capture_pair(records[0], {**candidate, label: value})

    def test_sidecar_rejects_modified_image_and_wrong_dimensions(self):
        with TemporaryDirectory() as temp:
            image, sidecar, info = self._save(Path(temp), "tauri")
            with self.assertRaisesRegex(ValueError, "size does not match"):
                compare.capture_metadata(image, sidecar, "tauri", (2, 3))
            Image.new("RGB", (3, 2), (1, 2, 3)).save(image)
            with self.assertRaisesRegex(ValueError, "SHA-256 does not match"):
                compare.capture_metadata(image, sidecar, "tauri", (3, 2))
            sidecar.write_text(json.dumps(info)[:-1] + ', "dpi": 96}')
            with self.assertRaisesRegex(ValueError, "duplicate capture key"):
                compare.capture_metadata(image, sidecar, "tauri", (3, 2))

    def test_cli_refuses_incomparable_metadata_before_writing_highlight(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            tauri, tm, _ = self._save(root, "tauri")
            gpui, gm, info = self._save(root, "gpui")
            gm.write_text(json.dumps({**info, "phase": "moving"}))
            out = root / "diff.png"
            result = subprocess.run([sys.executable, compare.__file__, tauri, gpui,
                                     "--tauri-capture", tm, "--gpui-capture", gm,
                                     "--highlight", out], capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn("capture conditions differ: phase", result.stderr)
            self.assertFalse(out.exists())

    def test_required_pair_never_compares_without_both_receipts(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            tauri, tm, _ = self._save(root, "tauri")
            gpui, gm, _ = self._save(root, "gpui")
            out = root / "diff.png"
            command = [sys.executable, compare.__file__, tauri, gpui,
                       "--require-verified-pair", "--highlight", out]
            for flags in ([], ["--tauri-capture", tm], ["--gpui-capture", gm]):
                result = subprocess.run(command + flags, capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, 2)
                self.assertIn("needs both capture JSON files", result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertFalse(out.exists())
            result = subprocess.run(command + ["--tauri-capture", tm, "--gpui-capture", gm],
                                    capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("0/6 RGB pixels differ", result.stdout)
            self.assertTrue(out.is_file())

    def test_raw_windows_receipt_cannot_substitute_for_comparable_conditions(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            tauri, tm, _ = self._save(root, "tauri")
            gpui, gm, info = self._save(root, "gpui")
            gm.write_text(json.dumps({"capture_kind": "settings", "width": 3, "height": 2,
                                      "dpi": 96, "sha256": info["sha256"]}))
            out = root / "diff.png"
            r = subprocess.run([sys.executable, compare.__file__, tauri, gpui,
                                "--require-verified-pair", "--tauri-capture", tm,
                                "--gpui-capture", gm, "--highlight", out],
                               capture_output=True, text=True, timeout=10)
            self.assertEqual(r.returncode, 2)
            self.assertIn("raw Windows client receipt", r.stderr)
            self.assertEqual(r.stdout, "")
            self.assertFalse(out.exists())

    def test_required_pair_rejects_non_native_pixels_before_scoring(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            tauri, tm, _ = self._save(root, "tauri")
            gpui, gm, info = self._save(root, "gpui")
            out = root / "diff.png"

            def run():
                return subprocess.run([sys.executable, compare.__file__, tauri, gpui,
                                       "--require-verified-pair", "--tauri-capture", tm,
                                       "--gpui-capture", gm, "--highlight", out],
                                      capture_output=True, text=True, timeout=10)

            rgb = Image.new("RGB", (3, 2))
            rgba = Image.new("RGBA", (3, 2), (0, 0, 0, 255))
            translucent = rgba.copy()
            translucent.putpixel((0, 1), (0, 0, 0, 254))
            for image, save_args, message in (
                (rgb, {"format": "JPEG"}, "single-frame PNG"),
                (rgb, {"save_all": True, "append_images": [Image.new("RGB", (3, 2), "red")]},
                 "single-frame PNG"),
                (translucent, {}, "opaque RGB or RGBA"),
                (rgb, {"transparency": (0, 0, 0)}, "opaque RGB or RGBA"),
            ):
                with self.subTest(message=message, save_args=list(save_args)):
                    image.save(gpui, **save_args)
                    gm.write_text(json.dumps({**info, "sha256": hashlib.sha256(gpui.read_bytes()).hexdigest()}))
                    result = run()
                    self.assertEqual(result.returncode, 2)
                    self.assertIn(message, result.stderr)
                    self.assertEqual(result.stdout, "")
                    self.assertFalse(out.exists())

            # A true opaque RGBA screenshot is compatible with an RGB PNG.
            rgba.save(gpui)
            gm.write_text(json.dumps({**info, "sha256": hashlib.sha256(gpui.read_bytes()).hexdigest()}))
            result = run()
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("0/6 RGB pixels differ", result.stdout)
            self.assertTrue(out.is_file())
