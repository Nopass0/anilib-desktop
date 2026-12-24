"""Validate fixed GPUI paint measurements against the original native PNG."""
import base64
import copy
import hashlib
import json
import math
from pathlib import Path
import re
import sys
import unittest

KEYS = ("titlebar", "left", "brand", "back", "forward", "search", "searchBox",
        "right", "random", "keys", "theme", "guest", "windowControls",
        "minimize", "maximize", "close")
FIELDS = ("x", "y", "width", "height")
EPSILON = 0.125
IDENTITY = dict(engine="gpui", platform="windows-2022", theme="warm",
                fixture="guest-settings-connections-3-v1", screen="settings",
                phase="settled-reduced-motion")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def strict_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def decode(raw):
    return json.loads(raw, object_pairs_hook=strict_object)


def exact(obj, keys):
    return type(obj) is dict and obj.keys() == set(keys)


def numeric(value):
    return type(value) in (int, float) and math.isfinite(value)


def validate(sample):
    require(exact(sample, ("generation", "viewport", "bounds")), "invalid sample schema")
    require(type(sample["generation"]) is int and sample["generation"] > 0,
            "invalid paint generation")
    require(type(sample["viewport"]) is list and
            len(sample["viewport"]) == 2 and
            all(numeric(v) for v in sample["viewport"]) and sample["viewport"] == [976, 704],
            "unexpected actual GPUI viewport")
    require(exact(sample["bounds"], KEYS), "missing or extra titlebar geometry")
    for key, rect in sample["bounds"].items():
        if key == "search":
            require(rect is None, "GPUI has no separate search wrapper")
            continue
        require(exact(rect, FIELDS) and all(numeric(rect[field]) for field in FIELDS),
                "invalid numeric rectangle: " + key)
        x, y, w, h = (rect[field] for field in FIELDS)
        require(w > 0 and h > 0 and x >= -EPSILON and y >= -EPSILON and
                x + w <= 976 + EPSILON and y + h <= 704 + EPSILON,
                "titlebar rectangle outside client: " + key)
    return sample


def geometry_receipt(before, after, png_receipt, png_sha, revision):
    validate(before)
    validate(after)
    require(type(png_receipt) is dict, "invalid PNG receipt")
    require(type(revision) is str and re.fullmatch(r"[0-9a-f]{40}", revision)
            and png_receipt.get("revision") == revision, "revision mismatch")
    require(type(png_sha) is str and re.fullmatch(r"[0-9a-f]{64}", png_sha)
            and png_receipt.get("sha256") == png_sha, "PNG digest mismatch")
    require(png_receipt.get("size") == [976, 704] and
            type(png_receipt.get("dpi")) is int and png_receipt["dpi"] == 96,
            "PNG size/DPI mismatch")
    require(all(png_receipt.get(k) == v for k, v in IDENTITY.items()), "PNG identity mismatch")
    require(after["generation"] >= before["generation"], "paint generation moved backwards")
    if before["generation"] == after["generation"]:
        require(before == after, "same paint generation changed")
    for key in KEYS:
        if key != "search":
            for field in FIELDS:
                require(abs(before["bounds"][key][field] - after["bounds"][key][field]) <= EPSILON,
                        "titlebar geometry changed: " + key + "." + field)
    # At independently verified 96 DPI, GPUI logical pixels correspond to
    # CSS pixels numerically, but these bounds come from the GPUI renderer.
    return dict(schema="anilib-titlebar-geometry-v1", **IDENTITY,
                revision=revision, pngSha256=png_sha, viewport=[976, 704],
                dpi=96, devicePixelRatio=1, units="gpui-logical-pixel", tolerance=EPSILON,
                beforeGeneration=before["generation"], afterGeneration=after["generation"],
                before=before["bounds"], after=after["bounds"])


class GuardTests(unittest.TestCase):
    def setUp(self):
        self.sample = dict(generation=1, viewport=[976, 704],
                           bounds={k: dict(x=1.5, y=2, width=3, height=4) for k in KEYS})
        self.sample["bounds"]["search"] = None
        self.sha, self.revision = "a" * 64, "b" * 40
        self.png = dict(**IDENTITY, revision=self.revision, sha256=self.sha, size=[976, 704], dpi=96)

    def verify(self, before=None, after=None, receipt=None):
        return geometry_receipt(self.sample if before is None else before,
                                self.sample if after is None else after,
                                self.png if receipt is None else receipt, self.sha, self.revision)

    def test_same_painted_frame(self):
        result = self.verify()
        self.assertEqual(result["beforeGeneration"], result["afterGeneration"])
        self.assertIsNone(result["before"]["search"])
        self.assertEqual(result["pngSha256"], self.sha)

    def test_new_stable_frame(self):
        next_sample = copy.deepcopy(self.sample)
        next_sample["generation"] = 2
        next_sample["bounds"]["brand"]["x"] += EPSILON
        result = self.verify(after=next_sample)
        self.assertEqual(result["afterGeneration"], 2)

    def test_bad_samples(self):
        edits = [
            lambda s: s.update(generation=True), lambda s: s.update(generation=0),
            lambda s: s.update(viewport=[1360,704]), lambda s: s.update(extra="text"),
            lambda s: s["bounds"].pop("brand"), lambda s: s["bounds"].update(extra=None),
            lambda s: s["bounds"].update(search={}),
            lambda s: s["bounds"]["back"].update(width=0),
            lambda s: s["bounds"]["back"].update(x=float("nan")),
            lambda s: s["bounds"]["back"].update(x=float("inf")),
            lambda s: s["bounds"]["back"].update(y=True),
            lambda s: s["bounds"]["back"].update(x="1"),
            lambda s: s["bounds"]["back"].update(x=975),
            lambda s: s["bounds"]["back"].update(y=-1),
            lambda s: s["bounds"]["back"].update(text="secret"),
        ]
        for i, edit in enumerate(edits):
            with self.subTest(case=i):
                broken = copy.deepcopy(self.sample)
                edit(broken)
                with self.assertRaises(ValueError):
                    self.verify(after=broken)

    def test_receipt_mismatch(self):
        for key, bad in dict(revision="c"*40, sha256="d"*64, size=[1360,704], dpi=120,
                             engine="tauri", theme="dark", fixture="different").items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.verify(receipt=dict(self.png, **{key:bad}))

    def test_frame_mismatch(self):
        changed = copy.deepcopy(self.sample)
        changed["bounds"]["brand"]["x"] += 0.01
        with self.assertRaises(ValueError):
            self.verify(after=changed)
        changed["generation"] = 2
        with self.assertRaises(ValueError):
            self.verify(before=changed)
        changed["bounds"]["brand"]["x"] += 1
        with self.assertRaises(ValueError):
            self.verify(after=changed)

    def test_duplicate_json_keys(self):
        with self.assertRaises(ValueError):
            decode('{"a":1,"a":2}')


def main(argv):
    if argv == ["--self-test"]:
        unittest.main(argv=[sys.argv[0]])
        return
    require(len(argv) == 4, "expected BEFORE_B64 AFTER_B64 CAPTURE_DIR REVISION")
    before, after = (decode(base64.b64decode(arg, validate=True)) for arg in argv[:2])
    directory = Path(argv[2])
    png_sha = hashlib.sha256((directory / "settings-client.png").read_bytes()).hexdigest()
    png_receipt = decode((directory / "settings-client.json").read_text(encoding="utf-8"))
    receipt = geometry_receipt(before, after, png_receipt, png_sha, argv[3])
    with (directory / "titlebar-geometry.json").open("x", encoding="utf-8") as file:
        json.dump(receipt, file, ensure_ascii=True, separators=(",", ":"), allow_nan=False)


if __name__ == "__main__":
    main(sys.argv[1:])
