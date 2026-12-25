"""Validate visual bounds from the owned GPUI Settings fixture, no DOM emulation."""
import base64
import copy
import hashlib
import json
import math
from pathlib import Path
import re
import sys
import unittest

KEYS = ("rail", "railSettings", "page", "heading", "sectionNav", "appearanceNav",
        "accountNav", "appearancePanel", "appearanceHeading", "themeFilter",
        "themeGrid", "firstTile", "firstPreview", "secondTile", "secondPreview")
FIELDS = ("x", "y", "width", "height")
EPSILON = 0.125
IDENTITY = dict(engine="gpui", platform="windows-2022", theme="warm",
                fixture="guest-settings-connections-3-v1", screen="settings",
                phase="settled-reduced-motion")
CLIENT = dict(x=0, y=0, width=976, height=704)
# GPUI has an outer Settings layout and a separate scrolling sections Div.
# The heading and section navigation are outside that scroll viewport.
PAGE_KEYS = {"heading", "sectionNav", "appearanceNav", "accountNav"}
TALL = {"appearancePanel", "themeGrid"}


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


def rect_valid(rect):
    return exact(rect, FIELDS) and all(numeric(rect[k]) for k in FIELDS) and rect["width"] > 0 and rect["height"] > 0


def inside(rect, clip, bottom_clip=False):
    return (rect["x"] >= clip["x"] - EPSILON and rect["y"] >= clip["y"] - EPSILON and
            rect["x"] + rect["width"] <= clip["x"] + clip["width"] + EPSILON and
            (rect["y"] < clip["y"] + clip["height"] if bottom_clip else
             rect["y"] + rect["height"] <= clip["y"] + clip["height"] + EPSILON))


def intersection(rect, clip):
    x, y = max(rect["x"], clip["x"]), max(rect["y"], clip["y"])
    return dict(x=x, y=y, width=min(rect["x"]+rect["width"], clip["x"]+clip["width"])-x,
                height=min(rect["y"]+rect["height"], clip["y"]+clip["height"])-y)


def validate(sample):
    require(exact(sample, ("generation", "viewport", "scrollOffset", "pageClip", "bounds")),
            "invalid Settings layout sample schema")
    require(type(sample["generation"]) is int and sample["generation"] > 0, "invalid paint generation")
    require(type(sample["viewport"]) is list and len(sample["viewport"]) == 2 and
            all(numeric(v) for v in sample["viewport"]) and sample["viewport"] == [976,704],
            "unexpected actual GPUI viewport")
    require(type(sample["scrollOffset"]) is list and len(sample["scrollOffset"]) == 2 and
            all(numeric(v) for v in sample["scrollOffset"]) and sample["scrollOffset"] == [0,0],
            "Settings sections did not paint at top")
    bounds, clip = sample["bounds"], sample["pageClip"]
    require(exact(bounds, KEYS) and all(rect_valid(rect) for rect in bounds.values()),
            "missing, extra or nonnumeric Settings rectangle")
    require(rect_valid(clip) and inside(clip, bounds["page"]) and inside(clip, CLIENT),
            "invalid actual Settings sections viewport")
    require(bounds["sectionNav"]["y"] + bounds["sectionNav"]["height"] <= clip["y"] + EPSILON,
            "navigation must be above the separate scroll viewport")
    visible = {}
    for key, rect in bounds.items():
        limit = CLIENT if key in {"rail","railSettings","page"} else bounds["page"] if key in PAGE_KEYS else clip
        require(inside(rect, limit, key in TALL), "Settings element outside its viewport: "+key)
        visible[key] = intersection(rect, limit)
        require(rect_valid(visible[key]), "empty visible Settings element: "+key)
    for child, parent in (("railSettings","rail"),("appearanceNav","sectionNav"),("accountNav","sectionNav"),
                          ("appearanceHeading","appearancePanel"),("themeFilter","appearancePanel"),
                          ("themeGrid","appearancePanel"),("firstTile","themeGrid"),("secondTile","themeGrid"),
                          ("firstPreview","firstTile"),("secondPreview","secondTile")):
        require(inside(bounds[child],bounds[parent]), "Settings child outside measured parent: "+child)
    return dict(bounds=bounds,pageClip=clip,visible=visible)



def check_settings_spacing(bounds):
    """Native 976×704 fixture: target the source-backed Tauri spacing only.

    This is not a pixel-comparison substitute. The independent settings
    section scroll viewport and full PNG receipt checks remain in place.
    """
    def near(value, expected, label, tolerance=1.0):
        require(abs(value-expected)<=tolerance, "Settings spacing differs: "+label)
    heading, nav, panel = (bounds[k] for k in ("heading", "sectionNav", "appearancePanel"))
    page, rail = bounds["page"], bounds["rail"]
    near(page["x"], rail["x"]+rail["width"], "rail/page")
    for key in ("heading", "sectionNav", "appearancePanel"):
        rect=bounds[key]
        near(rect["x"]-page["x"], 8, key+" left inset")
        near(page["x"]+page["width"]-rect["x"]-rect["width"], 34, key+" right inset")
    near(heading["y"]-page["y"], 22, "heading top inset")
    near(heading["height"], 25.2, "heading line height")
    near(nav["y"]-heading["y"]-heading["height"], 22, "heading/nav gap")
    near(panel["y"]-nav["y"]-nav["height"], 36, "nav/section anchor gap")
    filter_box, grid = bounds["themeFilter"], bounds["themeGrid"]
    near(filter_box["width"], 194, "Settings filter intrinsic width")
    near(filter_box["height"], 30, "Settings filter height")
    near(grid["width"], panel["width"]-34, "theme grid content width")
    near(grid["y"]-filter_box["y"]-filter_box["height"], 10, "filter/grid gap")
    for key in ("firstTile", "secondTile"):
        near(bounds[key]["width"], (grid["width"]-4*10)/5, key+" grid track")


def layout_receipt(before, after, png_receipt, png_sha, revision):
    a,b=validate(before),validate(after)
    require(type(png_receipt) is dict, "invalid PNG receipt")
    require(type(revision) is str and re.fullmatch(r"[0-9a-f]{40}",revision) and
            png_receipt.get("revision")==revision, "revision mismatch")
    require(type(png_sha) is str and re.fullmatch(r"[0-9a-f]{64}",png_sha) and
            png_receipt.get("sha256")==png_sha, "PNG digest mismatch")
    require(png_receipt.get("size")==[976,704] and type(png_receipt.get("dpi")) is int and
            png_receipt["dpi"]==96, "PNG size/DPI mismatch")
    require(all(png_receipt.get(k)==v for k,v in IDENTITY.items()), "PNG identity mismatch")
    require(after["generation"]>=before["generation"],"paint generation moved backwards")
    if before["generation"]==after["generation"]:
        require(before==after,"same paint generation changed")
    def stable(left,right,key):
        require(all(abs(left[field]-right[field])<=EPSILON for field in FIELDS),
                "Settings geometry changed: "+key)
    stable(a["pageClip"],b["pageClip"],"pageClip")
    for key in KEYS:
        stable(a["bounds"][key],b["bounds"][key],key)
        stable(a["visible"][key],b["visible"][key],key+".visible")
    return dict(schema="anilib-settings-layout-geometry-v1", **IDENTITY,
                revision=revision,pngSha256=png_sha,viewport=[976,704],dpi=96,devicePixelRatio=1,
                units="gpui-logical-pixel",tolerance=EPSILON,
                pageClipRole="settings-sections scroll viewport; heading and navigation outside",
                beforeGeneration=before["generation"],afterGeneration=after["generation"],before=a,after=b)


def fixture_sample():
    box=lambda x,y,w,h:dict(x=x,y=y,width=w,height=h)
    return dict(generation=1,viewport=[976,704],scrollOffset=[0,0],pageClip=box(66,200,886,504),
                bounds=dict(rail=box(0,40,58,664),railSettings=box(9,652,40,40),
                    page=box(58,40,918,664),heading=box(66,58,886,26),
                    sectionNav=box(66,106,886,74),appearanceNav=box(73,113,102,27),
                    accountNav=box(73,144,72,27),appearancePanel=box(66,200,886,1300),
                    appearanceHeading=box(83,217,852,26),themeFilter=box(83,257,280,30),
                    themeGrid=box(83,301,852,1180),firstTile=box(83,301,160,129),
                    firstPreview=box(83,301,160,86),secondTile=box(253,301,160,129),
                    secondPreview=box(253,301,160,86)))


class GuardTests(unittest.TestCase):
    def setUp(self):
        self.sample=fixture_sample()
        self.sha,self.revision="a"*64,"b"*40
        self.png=dict(**IDENTITY,revision=self.revision,sha256=self.sha,size=[976,704],dpi=96)

    def verify(self,before=None,after=None,receipt=None):
        return layout_receipt(self.sample if before is None else before,
                              self.sample if after is None else after,
                              self.png if receipt is None else receipt,self.sha,self.revision)

    def test_spacing_guard_rejects_former_wider_layout_and_checks_new_targets(self):
        with self.assertRaisesRegex(ValueError, "Settings spacing differs"):
            check_settings_spacing(self.sample["bounds"])
        target=copy.deepcopy(self.sample["bounds"])
        box=lambda x,y,w,h:dict(x=x,y=y,width=w,height=h)
        target.update(heading=box(66,62,876,25.2),sectionNav=box(66,109.2,876,75.5),
            appearancePanel=box(66,220.7,876,1300),themeFilter=box(83,277.7,194,30),
            themeGrid=box(83,317.7,842,1180),firstTile=box(83,317.7,160.390625,129),
            secondTile=box(253.390625,317.7,160.390625,129))
        check_settings_spacing(target)
        for key,field,amount in (("themeFilter","width",86), ("appearancePanel","width",10),
                                 ("heading","y",-4), ("themeGrid","y",4)):
            broken=copy.deepcopy(target); broken[key][field]+=amount
            with self.subTest(key=key),self.assertRaisesRegex(ValueError,"Settings spacing differs"):
                check_settings_spacing(broken)

    def test_partial_panel_and_grid_but_non_scrolling_header(self):
        r=self.verify()
        self.assertEqual(r["before"]["visible"]["appearancePanel"]["height"],504)
        self.assertEqual(r["before"]["visible"]["themeGrid"]["height"],403)
        self.assertEqual(r["before"]["visible"]["sectionNav"],self.sample["bounds"]["sectionNav"])
        self.assertEqual(r["before"]["visible"]["themeFilter"],self.sample["bounds"]["themeFilter"])
        self.assertEqual(r["pngSha256"],self.sha)

    def test_stable_generation_and_subpixel(self):
        next_sample=copy.deepcopy(self.sample)
        next_sample["generation"]=2
        next_sample["bounds"]["themeFilter"]["x"]+=EPSILON
        self.assertEqual(self.verify(after=next_sample)["afterGeneration"],2)
        next_sample["bounds"]["themeFilter"]["x"]+=1
        with self.assertRaisesRegex(ValueError,"geometry changed"):
            self.verify(after=next_sample)
        next_sample=copy.deepcopy(self.sample)
        next_sample["bounds"]["themeFilter"]["x"]+=.01
        with self.assertRaisesRegex(ValueError,"same paint generation"):
            self.verify(after=next_sample)
        next_sample["generation"]=2
        with self.assertRaisesRegex(ValueError,"backwards"):
            self.verify(before=next_sample)

    def test_invalid_layout(self):
        edits=[lambda s:s.update(scrollOffset=[0,-1]),lambda s:s.update(scrollOffset=[False,0]),
               lambda s:s.update(viewport=[1360,704]),lambda s:s.update(generation=True),
               lambda s:s.update(extra="text"),lambda s:s["bounds"].pop("firstPreview"),
               lambda s:s["bounds"].update(extra=None),lambda s:s["bounds"]["firstPreview"].update(width=0),
               lambda s:s["bounds"]["themeFilter"].update(x=float("nan")),
               lambda s:s["bounds"]["themeFilter"].update(x=True),
               lambda s:s["bounds"]["themeFilter"].update(text="secret"),
               lambda s:s["bounds"]["themeFilter"].update(x=60),
               lambda s:s["bounds"]["firstTile"].update(y=650),
               lambda s:s["bounds"]["themeGrid"].update(y=705),
               lambda s:s["bounds"]["firstPreview"].update(x=450),
               lambda s:s["pageClip"].update(width=1000),
               lambda s:s["pageClip"].update(y=150)]
        for i,edit in enumerate(edits):
            with self.subTest(case=i):
                broken=copy.deepcopy(self.sample);edit(broken)
                with self.assertRaises(ValueError):self.verify(after=broken)

    def test_receipt_mismatch(self):
        for key,bad in dict(revision="c"*40,sha256="d"*64,size=[1360,704],dpi=120,
                            engine="tauri",theme="dark",fixture="different").items():
            with self.subTest(key=key),self.assertRaises(ValueError):
                self.verify(receipt=dict(self.png,**{key:bad}))

    def test_duplicate_json_keys(self):
        with self.assertRaises(ValueError):decode('{"a":1,"a":2}')


def main(argv):
    if argv==["--self-test"]:
        unittest.main(argv=[sys.argv[0]]);return
    require(len(argv)==4,"expected BEFORE_B64 AFTER_B64 CAPTURE_DIR REVISION")
    before,after=(decode(base64.b64decode(arg,validate=True)) for arg in argv[:2])
    directory=Path(argv[2])
    png_sha=hashlib.sha256((directory/"settings-client.png").read_bytes()).hexdigest()
    png_receipt=decode((directory/"settings-client.json").read_text(encoding="utf-8"))
    receipt=layout_receipt(before,after,png_receipt,png_sha,argv[3])
    for snap in (receipt["before"],receipt["after"]):
        check_settings_spacing(snap["bounds"])
    with (directory/"settings-layout-geometry.json").open("x",encoding="utf-8") as file:
        json.dump(receipt,file,ensure_ascii=True,separators=(",",":"),allow_nan=False)


if __name__=="__main__":
    main(sys.argv[1:])
