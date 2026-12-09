#!/usr/bin/env python3
"""Strict RGB comparison for native Tauri and GPUI screenshot pairs (requires Pillow)."""

import argparse
import sys
from pathlib import Path

from PIL import Image, ImageChops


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
    args = parser.parse_args()
    try:
        with Image.open(args.tauri) as reference, Image.open(args.gpui) as candidate:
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
