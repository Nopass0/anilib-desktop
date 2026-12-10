#!/usr/bin/env bash
# Invoke inside a private X11 display. Never contacts AniLib or uses real accounts.
set -euo pipefail
if [[ $# != 1 ]]; then echo 'usage: capture-avatar-smoke.sh NEW_OUTPUT' >&2; exit 2; fi
cd "$(dirname "$0")/.."
mkdir "$1"
out="$(realpath "$1")"
cargo test --locked --bin anilib-native --no-run --message-format=json |
  python3 -c 'import json,sys
for line in sys.stdin:
    m=json.loads(line)
    if m.get("reason")=="compiler-artifact" and m["target"]["name"]=="anilib-native" and m["profile"]["test"] and m.get("executable"):
        print(m["executable"])
' >"$out/test-binary.txt"
test "$(wc -l <"$out/test-binary.txt")" -eq 1
test_binary="$(cat "$out/test-binary.txt")"
mkdir -m 700 "$out/home" "$out/runtime"
# Keep configuration, caches, and other desktop apps out of the fixture.
env -u ZED_HEADLESS -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
  HOME="$out/home" XDG_RUNTIME_DIR="$out/runtime" XDG_CONFIG_HOME="$out/home" \
  timeout 28s "$test_binary" --ignored --nocapture native_account_avatar_smoke \
  >"$out/fixture.log" 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT
for state in A B GUEST; do
  for _ in {1..100}; do
    grep -q "PROFILE_FIXTURE_$state" "$out/fixture.log" && break
    kill -0 "$app" 2>/dev/null || { cat "$out/fixture.log"; exit 1; }
    sleep .1
  done
  grep -q "PROFILE_FIXTURE_$state" "$out/fixture.log"
  # Resolve the actual mapped fixture, never read the surrounding X11 root.
  # The Rust marker follows a rendered frame, not merely the state mutation.
  window="$(xwininfo -name 'AniLib Profile Fixture' -stats 2>>"$out/window.log")"
  printf '%s\n' "$window" >>"$out/window.log"
  xid="$(awk '/Window id:/ {print $4}' <<<"$window")"
  [[ "$xid" =~ ^0x[[:xdigit:]]+$ ]]
  grep -Eq 'Map State: IsViewable' <<<"$window"
  grep -Eq 'Width: 1360$' <<<"$window"
  grep -Eq 'Height: 860$' <<<"$window"
  import -window "$xid" +repage -strip "$out/$state.png"
done
wait "$app"
cat "$out/fixture.log"
python3 - "$out" <<'PY'
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1])
red, blue = (225, 29, 72), (14, 165, 233)
for name in ("A", "B", "GUEST"):
    raw = subprocess.check_output(["convert", str(root / f"{name}.png"), "-depth", "8", "rgb:-"])
    assert len(raw) == 1360 * 860 * 3, name
    assert len(set(raw)) >= 16, f"{name}: uniform or blank native surface"
    # Check the unique solid colors rather than trusting fixture log messages alone.
    colors = {color: 0 for color in (red, blue)}
    for offset in range(0, len(raw), 3):
        pixel = tuple(raw[offset:offset + 3])
        if pixel in colors:
            colors[pixel] += 1
    for state, color in (("A", red), ("B", blue)):
        if name == state:
            assert colors[color] >= 300, (name, color, colors)
        else:
            assert colors[color] == 0, (name, color, colors)
print("ANILIB_NATIVE_AVATAR_PIXELS_PASS")
PY
