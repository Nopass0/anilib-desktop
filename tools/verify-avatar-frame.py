#!/usr/bin/env python3
"""Check real screenshot pixels for the expected synthetic avatar and no stale one."""

from collections import Counter
from pathlib import Path
import subprocess
import sys

SIZE = (1360, 860)
COLORS = {"A": (225, 29, 72), "B": (14, 165, 233)}


def check_pixels(raw: bytes, state: str, size: tuple[int, int] = SIZE) -> None:
    """Raise ValueError for a blank image, invalid size, or wrong avatar state."""
    if state not in ("A", "B", "GUEST"):
        raise ValueError(f"unknown fixture state: {state}")
    if len(raw) != size[0] * size[1] * 3:
        raise ValueError("native surface has unexpected dimensions")
    if len(set(raw)) < 16:
        raise ValueError("uniform or blank native surface")
    counts = Counter(zip(raw[0::3], raw[1::3], raw[2::3], strict=True))
    for name, pixel in COLORS.items():
        actual = counts[pixel]
        if name == state and actual < 300:
            raise ValueError(f"{state}: expected at least 300 avatar pixels, got {actual}")
        if name != state and actual:
            raise ValueError(f"{state}: {actual} pixels from stale avatar {name}")


def main() -> None:
    image, state = Path(sys.argv[1]), sys.argv[2]
    dimensions = subprocess.check_output(
        ["identify", "-format", "%w %h", str(image)], text=True
    ).strip()
    if dimensions != "1360 860":
        raise ValueError(f"expected a 1360×860 screenshot, got {dimensions}")
    raw = subprocess.check_output(["convert", str(image), "-depth", "8", "rgb:-"])
    check_pixels(raw, state)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
