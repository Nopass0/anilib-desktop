#!/usr/bin/env python3
"""Check settings snapshots copied after each step of a native test.

This checks only the files. The native driver must separately verify its
foreground window, send actual input, wait for the preference write, and
capture the resulting client area. Use a disposable profile with no login.
"""
import argparse
from hashlib import sha256
import json
import os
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


def stamp_fields(stat):
    return {"device": stat.st_dev, "inode": stat.st_ino,
            "mtime_ns": stat.st_mtime_ns, "size": stat.st_size}


def capture(source, destination):
    """Capture actual file identity and bytes together, not the copy's own metadata."""
    if not source.is_file() or source.is_symlink():
        raise ValueError("source must be a regular file")
    stamp_path = destination.with_suffix(".stamp.json")
    if destination.exists() or stamp_path.exists():
        raise ValueError("snapshot and stamp must be new")
    with source.open("rb") as stream:
        before = stamp_fields(os.fstat(stream.fileno()))
        raw = stream.read(MAX_BYTES + 1)
        after = stamp_fields(os.fstat(stream.fileno()))
    if len(raw) > MAX_BYTES or before != after or before != stamp_fields(source.stat()):
        raise ValueError("unstable or oversized source")
    stamp = {**before, "sha256": sha256(raw).hexdigest()}
    with destination.open("xb") as file:
        file.write(raw)
    with stamp_path.open("x", encoding="utf-8") as file:
        json.dump(stamp, file)


def read_stamp(path, raw):
    stamp_path = path.with_suffix(".stamp.json")
    if not stamp_path.is_file() or stamp_path.is_symlink():
        raise ValueError("missing regular snapshot stamp")
    with stamp_path.open("rb") as stream:
        encoded = stream.read(1025)
    if len(encoded) > 1024:
        raise ValueError("oversized snapshot stamp")
    data = json.loads(encoded.decode("utf-8"), object_pairs_hook=unique)
    keys = ("device", "inode", "mtime_ns", "size")
    if (not isinstance(data, dict) or set(data) != {*keys, "sha256"}
            or any(type(data[k]) is not int or data[k] < 0 for k in keys)
            or data["inode"] == 0 or data["size"] != len(raw)
            or data["sha256"] != sha256(raw).hexdigest()):
        raise ValueError("snapshot stamp does not match captured bytes")
    return tuple(data[k] for k in keys)


def verify(directory, also_seek=False, require_stamps=False):
    steps = [(step, connections, cache, 15, unchanged)
             for step, connections, cache, unchanged in STEPS]
    if also_seek:
        steps.extend((step, 12, 98, seek, unchanged)
                     for step, seek, unchanged in SEEK_STEPS)
    previous = None
    previous_stamp = None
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
            if require_stamps:
                stamp = read_stamp(path, raw)
                if unchanged and stamp != previous_stamp:
                    raise ValueError("same bytes but original file metadata changed")
                previous_stamp = stamp
        except (OSError, ValueError) as error:
            raise ValueError(f"{step}: {error}") from error
        previous = raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshots", nargs="?", type=Path)
    parser.add_argument("--seed", action="store_true", help="print the disposable profile to stdout")
    parser.add_argument("--capture", nargs=2, type=Path, metavar=("SOURCE", "SNAPSHOT"),
                        help="copy a disposable preference file and record its file identity")
    parser.add_argument("--require-stamps", action="store_true",
                        help="require captured file identity at every stage")
    parser.add_argument("--also-seek", action="store_true", help="verify the additional seek-boundary restart trace")
    args = parser.parse_args()
    if args.capture:
        if args.seed or args.snapshots or args.also_seek or args.require_stamps:
            parser.error("--capture cannot be combined with verification flags")
        try:
            capture(*args.capture)
        except (OSError, ValueError) as error:
            print(error, file=sys.stderr)
            return 1
        return 0
    if args.seed and args.snapshots is None and not args.also_seek and not args.require_stamps:
        print(json.dumps(profile(16, 1), indent=2))
        return 0
    if args.seed or args.snapshots is None:
        parser.error("provide a snapshot directory or use --seed")
    try:
        verify(args.snapshots, args.also_seek, args.require_stamps)
    except ValueError as error:
        print(error, file=sys.stderr)
        return 1
    print("Verified preference snapshots (not native input or rendering)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
