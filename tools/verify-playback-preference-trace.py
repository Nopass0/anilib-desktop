#!/usr/bin/env python3
"""Check settings snapshots copied after each step of a native test.

This checks only the files. The native driver must separately verify its
foreground window, send actual input, wait for the preference write, and
capture the resulting client area. Use a disposable profile with no login.
"""
import argparse
import json
from pathlib import Path
import sys


BASE = {
    "version": 1,
    "theme": "dark",
    "reduce_motion": True,
    "playback": {
        "quality": 720,
        "autoplay_next": False,
        "seek_step": 15,
        "autoplay": False,
        "home_carousel": False,
        "smooth_scroll": False,
        "generate_previews": False,
    },
}
# A final Down press after restarting must use the reloaded 99 GiB, not
# simply leave the file on disk at the right value.
STEPS = (
    ("seed", 16, 1, False),
    ("open", 16, 1, True),
    ("connections-plus-legacy", 16, 1, True),
    ("cache-minus-legacy", 16, 1, True),
    ("connections-minus", 12, 1, False),
    ("connections-home", 1, 1, False),
    ("connections-end", 12, 1, False),
    ("cache-plus", 12, 2, False),
    ("cache-end", 12, 100, False),
    ("cache-down", 12, 99, False),
    ("restart-open", 12, 99, True),
    ("restart-cache-down", 12, 98, False),
)
# Optional second profile follows the required connection/cache path. Two
# boundary key presses must not rewrite the preferences file.
SEEK_STEPS = (
    ("seek-home", 2, False),
    ("seek-lower-at-min", 2, True),
    ("seek-end", 60, False),
    ("seek-raise-at-max", 60, True),
    ("seek-down", 59, False),
    ("seek-restart-open", 59, True),
    ("seek-restart-down", 58, False),
)
MAX_BYTES = 16 * 1024


def unique(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError(f"duplicate JSON key: {name}")
        result[name] = value
    return result


def profile(connections, cache, seek=15):
    return {
        **BASE,
        "playback": {
            **BASE["playback"],
            "stream_connections": connections,
            "video_cache_gb": cache,
            "seek_step": seek,
        },
    }


def same_values(left, right):
    # bool compares equal to ints in Python; compare JSON scalar types too.
    if type(left) is not type(right):
        return False
    if isinstance(right, dict):
        return left.keys() == right.keys() and all(same_values(left[k], v) for k, v in right.items())
    return left == right


def verify(directory, also_seek=False):
    steps = [(step, connections, cache, 15, unchanged)
             for step, connections, cache, unchanged in STEPS]
    if also_seek:
        steps.extend((step, 12, 98, seek, unchanged)
                     for step, seek, unchanged in SEEK_STEPS)
    previous = None
    for step, connections, cache, seek, unchanged in steps:
        path = directory / f"{step}.json"
        try:
            if not path.is_file() or path.is_symlink():
                raise ValueError("missing regular snapshot")
            with path.open("rb") as stream:
                raw = stream.read(MAX_BYTES + 1)
            if len(raw) > MAX_BYTES:
                raise ValueError("snapshot exceeds the preference size limit")
            value = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
            if not same_values(value, profile(connections, cache, seek)):
                raise ValueError("invalid preferences or unexpected value")
            if unchanged and raw != previous:
                raise ValueError("expected original bytes without a rewrite")
        except (OSError, ValueError) as error:
            raise ValueError(f"{step}: {error}") from error
        previous = raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshots", nargs="?", type=Path)
    parser.add_argument("--seed", action="store_true", help="print the disposable profile to stdout")
    parser.add_argument("--also-seek", action="store_true", help="verify the additional seek-boundary restart trace")
    args = parser.parse_args()
    if args.seed and args.snapshots is None and not args.also_seek:
        print(json.dumps(profile(16, 1), indent=2))
        return 0
    if args.seed or args.snapshots is None:
        parser.error("provide a snapshot directory or use --seed")
    try:
        verify(args.snapshots, args.also_seek)
    except ValueError as error:
        print(error, file=sys.stderr)
        return 1
    print("Verified preference snapshots (not native input or rendering)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
