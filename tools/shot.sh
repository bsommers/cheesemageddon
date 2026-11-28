#!/bin/sh
# usage: tools/shot.sh desert|bunker|city out.png [--shot-pos x,y,z --shot-look x,y,z | --shot-target jesse|boss|enemy|fatniss] [--shot-nohud]  -- headless-ish GPU screenshot via private Xvfb.
# Linux/AMD-specific env lives ONLY here. Key: unset WAYLAND_DISPLAY so winit uses X11 (Wayland surface crashes with DeviceLost under Xvfb).
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; LVL="$1"; OUT="$2"; shift 2
FIFO="$(mktemp -u)"; mkfifo "$FIFO"
Xvfb -displayfd 3 -screen 0 1600x900x24 -nolisten tcp 3>"$FIFO" >/dev/null 2>&1 & XPID=$!
trap 'kill $XPID 2>/dev/null||true; rm -f "$FIFO"' EXIT
read -r D <"$FIFO"
cd "$ROOT"
env -u WAYLAND_DISPLAY BEVY_ASSET_ROOT="$ROOT" XDG_SESSION_TYPE=x11 DISPLAY=":$D" WGPU_BACKEND=vulkan MESA_VK_WSI_DEBUG=sw \
  timeout 120 "${CHEESE_BIN:-/datanapps/cargo-target/cheesemageddon/debug/cheesemageddon}" --level "$LVL" --shot "$OUT" "$@"
