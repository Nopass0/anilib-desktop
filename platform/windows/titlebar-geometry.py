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


def validate_toolbar_layout(bounds, width):
    """Check responsive flex against measured children, not fixed wing estimates."""
    def end(key):
        return bounds[key]["x"] + bounds[key]["width"]

    def near(left, right, message):
        require(abs(left - right) <= EPSILON, message)

    # Root padding and gaps are product constants; child widths are measured,
    # including the real brand, account label, and native caption cluster.
    near(bounds["left"]["x"], 12, "left padding changed")
    near(bounds["searchBox"]["x"] - end("left"), 12, "left search gap changed")
    near(bounds["right"]["x"] - end("searchBox"), 12, "right search gap changed")
    near(end("right"), width, "right wing does not reach client edge")
    for group, children in (("left", ("brand", "back", "forward")),
                            ("right", ("random", "keys", "theme", "guest", "windowControls"))):
        for key in children:
            require(bounds[group]["x"] - EPSILON <= bounds[key]["x"] and
                    end(key) <= end(group) + EPSILON, "control outside wing: " + key)
        for previous, following in zip(children, children[1:]):
            require(end(previous) <= bounds[following]["x"] + EPSILON,
                    "titlebar controls overlap: " + previous + "/" + following)
    require(end("forward") <= bounds["searchBox"]["x"] + EPSILON and
            end("searchBox") <= bounds["random"]["x"] + EPSILON, "search overlaps controls")
    # Each wing includes a four-pixel gap to its elastic empty drag strip.
    # Measure the actual non-shrinking cluster rather than assuming label widths.
    left_min = end("forward") - bounds["left"]["x"] + 4
    right_min = end("right") - bounds["random"]["x"] + 4
    expected = min(600, width - 12 - 24 - left_min - right_min)
    require(expected > 0, "client cannot fit mandatory toolbar controls")
    near(bounds["searchBox"]["width"], expected, "search does not fill available width up to 600")
    near(end("windowControls"), width, "native caption cluster moved")
    near(bounds["windowControls"]["width"], 132, "caption cluster width changed")
    for offset, key in enumerate(("minimize", "maximize", "close")):
        near(bounds[key]["x"], width - 132 + offset * 44, "caption control moved: " + key)
        near(bounds[key]["width"], 44, "caption control width changed: " + key)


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
    validate_toolbar_layout(sample["bounds"], sample["viewport"][0])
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


def synthetic_toolbar(width, brand_width=73, guest_width=95):
    """Pure reference layout for deterministic narrow/wide guard tests only."""
    left_min = brand_width + 10 + 26 + 26 + 3 * 4
    right_min = 26 + 26 + 30 + guest_width + 132 + 8 + 5 * 4
    search_width = min(600, width - 12 - 24 - left_min - right_min)
    left_width = max(left_min, min((width - 12 - 24 - search_width) / 2,
                                  width - 12 - 24 - search_width - right_min))
    right_x = 12 + left_width + 12 + search_width + 12
    box = lambda x, w, y=7, h=26: dict(x=x, y=y, width=w, height=h)
    random_x = width - right_min + 4
    return dict(titlebar=box(0,width,0,40), left=box(12,left_width,0,39),
                brand=box(12,brand_width,0,39), back=box(12+brand_width+14,26),
                forward=box(12+brand_width+44,26), search=None,
                searchBox=box(12+left_width+12,search_width,6,28),
                right=box(right_x,width-right_x,0,39), random=box(random_x,26),
                keys=box(random_x+30,26), theme=box(random_x+60,30,5,30),
                guest=box(random_x+94,guest_width,6,27), windowControls=box(width-132,132,0,39),
                minimize=box(width-132,44,0,39), maximize=box(width-88,44,0,39),
                close=box(width-44,44,0,39))


class GuardTests(unittest.TestCase):
    def setUp(self):
        self.sample = dict(generation=1, viewport=[976, 704],
                           bounds=synthetic_toolbar(976))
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
        next_sample["bounds"]["brand"]["y"] += EPSILON
        result = self.verify(after=next_sample)
        self.assertEqual(result["afterGeneration"], 2)

    def test_responsive_layout_uses_actual_child_minimums(self):
        for width, expected in ((752,232),(960,440),(976,456),(1360,600)):
            with self.subTest(width=width):
                bounds=synthetic_toolbar(width)
                self.assertEqual(bounds["searchBox"]["width"],expected)
                validate_toolbar_layout(bounds,width)
        longer=synthetic_toolbar(976,brand_width=83,guest_width=110)
        self.assertEqual(longer["searchBox"]["width"],431)
        validate_toolbar_layout(longer,976)

    def test_rejects_old_overlap_and_unused_available_width(self):
        old=synthetic_toolbar(976)
        old["left"].update(width=307)
        old["searchBox"].update(x=331,width=326)
        old["right"].update(x=669,width=307)
        old["random"].update(x=643)
        with self.assertRaises(ValueError):
            validate_toolbar_layout(old,976)
        unused=synthetic_toolbar(976)
        unused["searchBox"]["width"]-=10
        unused["right"]["x"]-=10
        unused["right"]["width"]+=10
        with self.assertRaisesRegex(ValueError,"search does not fill"):
            validate_toolbar_layout(unused,976)
        moved=synthetic_toolbar(976)
        moved["close"]["x"]-=1
        with self.assertRaisesRegex(ValueError,"caption control moved"):
            validate_toolbar_layout(moved,976)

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
