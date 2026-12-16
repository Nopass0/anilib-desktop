#!/usr/bin/env python3
"""Strict RGB comparison for native Tauri and GPUI screenshot pairs (requires Pillow)."""

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

from PIL import Image, ImageChops


CAPTURE_FIELDS = ("platform", "theme", "fixture", "screen", "phase")
RAW_WINDOWS_FIELDS = {"capture_kind", "width", "height", "dpi", "sha256"}


def capture_metadata(image: Path, sidecar: Path, engine: str, size: tuple[int, int]):
    """Check that the recorded capture is bound to this exact image."""
    def unique_pairs(pairs):
        record = {}
        for key, value in pairs:
            if key in record:
                raise ValueError(f"{sidecar.name}: duplicate capture key {key}")
            record[key] = value
        return record

    with sidecar.open("rb") as file:
        raw = file.read(8193)
    if len(raw) > 8192:
        raise ValueError(f"{sidecar.name}: capture metadata is too large")
    record = json.loads(raw, object_pairs_hook=unique_pairs)
    if isinstance(record, dict) and record.keys() == RAW_WINDOWS_FIELDS:
        raise ValueError(
            f"{sidecar.name}: raw Windows client receipt is not a comparable capture; "
            "engine, revision, platform, theme, fixture and phase are not attested"
        )
    expected = {"engine", "revision", "sha256", "size", "dpi", *CAPTURE_FIELDS}
    if not isinstance(record, dict) or record.keys() != expected or record["engine"] != engine:
        raise ValueError(f"{sidecar.name}: invalid capture fields or engine")
    for key, count in (("revision", 40), ("sha256", 64)):
        if not isinstance(record[key], str) or not re.fullmatch(rf"[0-9a-f]{{{count}}}", record[key]):
            raise ValueError(f"{sidecar.name}: invalid {key}")
    if any(not isinstance(record[k], str) or not record[k].strip() for k in CAPTURE_FIELDS):
        raise ValueError(f"{sidecar.name}: capture labels must be nonempty strings")
    if type(record["dpi"]) is not int or record["dpi"] <= 0:
        raise ValueError(f"{sidecar.name}: invalid DPI")
    if (not isinstance(record["size"], list)
            or any(type(n) is not int for n in record["size"])
            or record["size"] != list(size)):
        raise ValueError(f"{sidecar.name}: size does not match the image")
    with image.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    if record["sha256"] != digest:
        raise ValueError(f"{sidecar.name}: SHA-256 does not match the image")
    return record


def verify_capture_pair(reference: dict, candidate: dict):
    """Reject incomparable capture conditions; engines and revisions may differ."""
    different = [key for key in (*CAPTURE_FIELDS, "dpi", "size")
                 if reference[key] != candidate[key]]
    if different:
        raise ValueError("capture conditions differ: " + ", ".join(different))


def require_native_frame(image: Image.Image, engine: str):
    """Reject formats or alpha that do not attest one opaque client frame."""
    if image.format != "PNG" or getattr(image, "n_frames", 1) != 1:
        raise ValueError(f"{engine}: strict comparison requires a single-frame PNG")
    if (image.mode not in ("RGB", "RGBA") or "transparency" in image.info
            or (image.mode == "RGBA" and image.getchannel("A").getextrema() != (255, 255))):
        raise ValueError(f"{engine}: strict comparison requires opaque RGB or RGBA")


def diff(reference: Image.Image, candidate: Image.Image):
    """Return exact changed-pixel count and its bounds without resampling."""
    if reference.size != candidate.size:
        raise ValueError(f"different dimensions: Tauri {reference.size}, GPUI {candidate.size}")
    delta = ImageChops.difference(reference.convert("RGB"), candidate.convert("RGB"))
    r, g, b = delta.split()
    mask = ImageChops.lighter(ImageChops.lighter(r, g), b).point(lambda value: 255 if value else 0)
    return mask.histogram()[255], mask.getbbox(), mask


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tauri", type=Path)
    parser.add_argument("gpui", type=Path)
    parser.add_argument("--highlight", type=Path, help="mark changed pixels red in a new PNG")
    parser.add_argument("--tauri-capture", type=Path, help="Tauri capture JSON")
    parser.add_argument("--gpui-capture", type=Path, help="GPUI capture JSON")
    parser.add_argument("--require-verified-pair", action="store_true",
                        help="refuse comparison unless both full capture receipts match")
    args = parser.parse_args()
    if args.require_verified_pair and not (args.tauri_capture and args.gpui_capture):
        parser.error("--require-verified-pair needs both capture JSON files")
    if bool(args.tauri_capture) != bool(args.gpui_capture):
        parser.error("pass both capture JSON files or neither")
    try:
        with Image.open(args.tauri) as reference, Image.open(args.gpui) as candidate:
            if args.tauri_capture:
                verify_capture_pair(
                    capture_metadata(args.tauri, args.tauri_capture, "tauri", reference.size),
                    capture_metadata(args.gpui, args.gpui_capture, "gpui", candidate.size),
                )
            if args.require_verified_pair:
                require_native_frame(reference, "Tauri")
                require_native_frame(candidate, "GPUI")
            changed, bounds, mask = diff(reference, candidate)
            total = reference.width * reference.height
            print(f"{changed:,}/{total:,} RGB pixels differ ({changed / total:.2%}); bounds={bounds}")
            if args.highlight:
                out = Image.composite(Image.new("RGB", reference.size, (240, 35, 83)),
                                      reference.convert("RGB").point(lambda value: value // 3), mask)
                with args.highlight.open("xb") as file:
                    out.save(file, format="PNG")
    except (OSError, ValueError) as error:
        parser.exit(2, f"Pixel comparison failed: {error}\n")
    return int(changed != 0)


if __name__ == "__main__":
    sys.exit(main())
