#!/usr/bin/env python3
"""Check real screenshot pixels for the expected synthetic avatar and no stale one."""

import argparse
from collections import Counter
from pathlib import Path
import subprocess
import sys

SIZE = (1360, 860)
# Client rectangle of the dedicated native account fixture; right and bottom
# are exclusive. Not a layout contract for arbitrary user windows.
AVATAR_BOUNDS = (20, 64, 78, 122)
COLORS = {"A": (225, 29, 72), "B": (14, 165, 233)}
MISSING_BACKGROUND = (65, 65, 71)
STATES = ("A", "B", "MISSING", "GUEST")


def check_pixels(raw: bytes, state: str, size: tuple[int, int] = SIZE,
                 avatar_bounds: tuple[int, int, int, int] | None = None) -> None:
    """Raise ValueError for a blank image, invalid size, or wrong avatar state."""
    if state not in STATES:
        raise ValueError(f"unknown fixture state: {state}")
    if len(raw) != size[0] * size[1] * 3:
        raise ValueError("native surface has unexpected dimensions")
    if avatar_bounds is not None:
        x0, y0, x1, y1 = avatar_bounds
        if not (0 <= x0 < x1 <= size[0] and 0 <= y0 < y1 <= size[1]):
            raise ValueError("fixture avatar region is outside the client area")
    if state == "MISSING":
        if avatar_bounds is None:
            raise ValueError("missing-avatar fixture requires a client-relative region")
        center = ((x0 + x1) // 2, (y0 + y1) // 2)
        cx, cy = center
        # The production initials tile has a neutral disc and a centered light
        # glyph. Neither a blank circle nor the guest sign-in text is enough.
        if sum(marker_mask(raw, MISSING_BACKGROUND, size[0], avatar_bounds)) < 800:
            raise ValueError("MISSING: no initials tile background in the avatar region")
        glyph = 0
        for y in range(max(y0, cy - 10), min(y1, cy + 10)):
            for x in range(max(x0, cx - 10), min(x1, cx + 10)):
                offset = (y * size[0] + x) * 3
                rgb = raw[offset:offset + 3]
                glyph += min(rgb) >= 180 and max(rgb) - min(rgb) <= 12
        if glyph < 12:
            raise ValueError("MISSING: no light initials in the center of the avatar region")
    if len(set(raw)) < 16:
        raise ValueError("uniform or blank native surface")
    counts = Counter(zip(raw[0::3], raw[1::3], raw[2::3], strict=True))
    for name, pixel in COLORS.items():
        actual = counts[pixel]
        if name == state and actual < 300:
            raise ValueError(f"{state}: expected at least 300 avatar pixels, got {actual}")
        if name != state and actual:
            raise ValueError(f"{state}: {actual} pixels from stale avatar {name}")
        if name == state and avatar_bounds is not None:
            width = size[0]
            inside = 0
            for y in range(y0, y1):
                line = raw[(y * width + x0) * 3:(y * width + x1) * 3]
                inside += sum(rgb == pixel for rgb in zip(line[0::3], line[1::3], line[2::3], strict=True))
            if actual != inside:
                raise ValueError(f"{state}: {actual - inside} avatar pixels outside the avatar region")


def marker_mask(raw: bytes, color: tuple[int, int, int], width: int,
                bounds: tuple[int, int, int, int]) -> bytes:
    """Map exact fixture marker pixels to fixed client-relative coordinates."""
    x0, y0, x1, y1 = bounds
    rgb = bytes(color)
    return bytes(
        raw[offset:offset + 3] == rgb
        for y in range(y0, y1)
        for offset in range((y * width + x0) * 3, (y * width + x1) * 3, 3)
    )


def verify_switch(a: bytes, b: bytes, size: tuple[int, int] = SIZE,
                  bounds: tuple[int, int, int, int] = AVATAR_BOUNDS) -> int:
    """Check that same-size fixture avatars occupy exactly the same pixels."""
    check_pixels(a, "A", size, bounds)
    check_pixels(b, "B", size, bounds)
    left = marker_mask(a, COLORS["A"], size[0], bounds)
    right = marker_mask(b, COLORS["B"], size[0], bounds)
    different = sum(x != y for x, y in zip(left, right, strict=True))
    if different:
        raise ValueError(f"A→B: avatar marker position or shape changed at {different} pixels")
    return sum(left)


def read_surface(image: Path) -> bytes:
    dimensions = subprocess.check_output(
        ["identify", "-format", "%w %h", str(image)], text=True
    ).strip()
    if dimensions != "1360 860":
        raise ValueError(f"expected a 1360×860 screenshot, got {dimensions}")
    return subprocess.check_output(["convert", str(image), "-depth", "8", "rgb:-"])


def main() -> None:
    if sys.argv[1:2] == ["--compare-a-b"]:
        parser = argparse.ArgumentParser(description=verify_switch.__doc__)
        parser.add_argument("--compare-a-b", nargs=2, required=True, type=Path,
                            metavar=("A.png", "B.png"))
        a, b = parser.parse_args().compare_a_b
        count = verify_switch(read_surface(a), read_surface(b))
        print(f"A→B: {count} exact marker pixels at identical client coordinates")
    else:
        parser = argparse.ArgumentParser(description=check_pixels.__doc__)
        parser.add_argument("image", type=Path)
        parser.add_argument("state", choices=STATES)
        args = parser.parse_args()
        check_pixels(read_surface(args.image), args.state, avatar_bounds=AVATAR_BOUNDS)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
