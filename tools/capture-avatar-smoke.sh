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
mkdir -m 700 "$out/home" "$out/runtime" "$out/ack"
# Run a real WM on this isolated virtual screen so GPUI receives activation
# and its X11 swapchain has a viewable surface before a frame is sampled.
HOME="$out/home" XDG_RUNTIME_DIR="$out/runtime" openbox --sm-disable >"$out/wm.log" 2>&1 &
wm=$!
trap 'kill "$wm" 2>/dev/null || true' EXIT
for _ in {1..30}; do
  xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id # 0x' && break
  kill -0 "$wm"
  sleep .1
done
xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id # 0x'
# Keep configuration, caches, and other desktop apps out of the fixture.
env -u ZED_HEADLESS -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
  HOME="$out/home" XDG_RUNTIME_DIR="$out/runtime" XDG_CONFIG_HOME="$out/home" \
  ANILIB_TEST_AVATAR_ACK="$out/ack" timeout 45s "$test_binary" --ignored --nocapture native_account_avatar_smoke \
  >"$out/fixture.log" 2>&1 &
app=$!
trap 'kill "$app" "$wm" 2>/dev/null || true' EXIT
for state in A B MISSING GUEST; do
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
  # A frame callback schedules a repaint; it is not a presentation fence.
  # Poll actual visible pixels until they match; acknowledge the matching
  # phase to the test process so the next account cannot race the capture.
  for _ in {1..20}; do
    window="$(xwininfo -id "$xid" -stats)"
    read -r x y < <(awk '/Absolute upper-left X:/ {x=$4} /Absolute upper-left Y:/ {y=$4} END {print x,y}' <<<"$window")
    [[ "$x" =~ ^[0-9]+$ && "$y" =~ ^[0-9]+$ ]]
    # The root framebuffer is the actually presented screen, not an unused
    # drawable backing buffer. Crop only the exact active client rectangle.
    active="$(xprop -root _NET_ACTIVE_WINDOW | awk '{print $NF}')"
    if [[ "$active" == "$xid" ]]; then
      import -window root -crop "1360x860+${x}+${y}" +repage -strip "$out/$state.pending.png"
      if python3 tools/verify-avatar-frame.py "$out/$state.pending.png" "$state" 2>"$out/$state.diagnostic.log"; then
        mv "$out/$state.pending.png" "$out/$state.png"
        touch "$out/ack/$state"
        break
      fi
    else
      printf 'expected active %s, got %s\n' "$xid" "$active" >"$out/$state.diagnostic.log"
    fi
    sleep .1
  done
  if [[ ! -f "$out/$state.png" ]]; then
    cat "$out/$state.diagnostic.log"
    import -window "$xid" +repage -strip "$out/$state.window.png" || true
    exit 1
  fi
done
wait "$app"
python3 tools/verify-avatar-frame.py --compare-a-b "$out/A.png" "$out/B.png"
cat "$out/fixture.log"
echo ANILIB_NATIVE_AVATAR_PIXELS_PASS
