#!/usr/bin/env bash
# Builds the Rust core for the Mac app: crates/CmdimeCore/CmdimeFFI.xcframework, which SwiftPM links.
# Run it before the first swift build and after a change under crates/.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="aarch64-apple-darwin"
FRAMEWORK="$ROOT_DIR/crates/CmdimeCore/CmdimeFFI.xcframework"
SLICE="$FRAMEWORK/macos-arm64"
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"

command -v cargo >/dev/null || { echo "error: cargo is missing. Install Rust from https://rustup.rs." >&2; exit 69; }

# The same system version as the platform in Package.swift.
export MACOSX_DEPLOYMENT_TARGET="13.0"
# Panic messages carry source paths; these keep the builder's own folders out of the app.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$ROOT_DIR=cmd-ime"$'\x1f'"--remap-path-prefix=$CARGO_HOME_DIR=cargo"

cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --package cmdime-ffi --release --locked --target "$TARGET"

mkdir -p "$SLICE/Headers"
# Only what changed is written, so that SwiftPM does not link again for nothing.
put() {
  cmp -s "$1" "$2" || cp "$1" "$2"
}
put "$ROOT_DIR/target/$TARGET/release/libcmdime_ffi.a" "$SLICE/libcmdime_ffi.a"
put "$ROOT_DIR/crates/cmdime-ffi/include/cmdime.h" "$SLICE/Headers/cmdime.h"
put "$ROOT_DIR/crates/cmdime-ffi/include/module.modulemap" "$SLICE/Headers/module.modulemap"
put "$ROOT_DIR/crates/cmdime-ffi/xcframework.plist" "$FRAMEWORK/Info.plist"
echo "$FRAMEWORK"
