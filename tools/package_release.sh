#!/bin/sh
# usage: tools/package_release.sh  -- builds release binary and writes dist tarball (Linux x86_64).
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
NAME="cheesemageddon-v$VER-linux-x86_64"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/datanapps/cargo-target/cheesemageddon-release}"
OUTDIR="${OUTDIR:-/datanapps/claude-tmp/cheesemageddon-dist}"
cargo build --release
rm -rf "$OUTDIR/$NAME"; mkdir -p "$OUTDIR/$NAME"
cp "$CARGO_TARGET_DIR/release/cheesemageddon" "$OUTDIR/$NAME/"
cp -r assets "$OUTDIR/$NAME/assets"
cp README.md "$OUTDIR/$NAME/"
sed "s/@VER@/$VER/" tools/RUN.txt > "$OUTDIR/$NAME/RUN.txt"
tar -C "$OUTDIR" -czf "$OUTDIR/$NAME.tar.gz" "$NAME"
ls -l "$OUTDIR/$NAME.tar.gz"
