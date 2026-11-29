#!/bin/sh
# usage: tools/bench.sh <level|all> [extra args]  -- frame-time benchmark (vsync off) under private Xvfb; prints one BENCH line per level.
# Linux-specific env lives here (same as shot.sh). Software WSI under Xvfb, so numbers are GPU-render-bound but ignore real swapchain cost.
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; LVLS="$1"; shift
[ "$LVLS" = all ] && LVLS="desert bunker datacenter city volcano"
BIN="${CHEESE_BIN:-/datanapps/cargo-target/cheesemageddon/debug/cheesemageddon}"
for LVL in $LVLS; do
  FIFO="$(mktemp -u)"; mkfifo "$FIFO"
  Xvfb -displayfd 3 -screen 0 1600x900x24 -nolisten tcp 3>"$FIFO" >/dev/null 2>&1 & XPID=$!
  read -r D <"$FIFO"; rm -f "$FIFO"
  cd "$ROOT"
  printf '%s: ' "$LVL"
  env -u WAYLAND_DISPLAY BEVY_ASSET_ROOT="$ROOT" XDG_SESSION_TYPE=x11 DISPLAY=":$D" WGPU_BACKEND=vulkan MESA_VK_WSI_DEBUG=sw \
    timeout 180 "$BIN" --level "$LVL" --bench "$@" 2>&1 | grep -E '^BENCH' || echo "no result"
  kill $XPID 2>/dev/null || true
done
