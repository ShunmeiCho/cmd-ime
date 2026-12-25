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
# Only what changed is written, so that SwiftPM does not build again for nothing.
put() {
  cmp -s "$1" "$2" || cp "$1" "$2"
}
LIBRARY="$ROOT_DIR/target/$TARGET/release/libcmdime_ffi.a"
IS_NEW_LIBRARY=1
if cmp -s "$LIBRARY" "$SLICE/libcmdime_ffi.a"; then IS_NEW_LIBRARY=0; fi
put "$LIBRARY" "$SLICE/libcmdime_ffi.a"
put "$ROOT_DIR/crates/cmdime-ffi/include/cmdime.h" "$SLICE/Headers/cmdime.h"
put "$ROOT_DIR/crates/cmdime-ffi/include/module.modulemap" "$SLICE/Headers/module.modulemap"
put "$ROOT_DIR/crates/cmdime-ffi/xcframework.plist" "$FRAMEWORK/Info.plist"

# SwiftPM does not look at the library when it decides what to link, and would leave a program with the old
# core in it. One that is not there is linked again.
if [[ $IS_NEW_LIBRARY == 1 ]]; then
  # Until this is through, the next run has to do it again.
  trap 'rm -f "$SLICE/libcmdime_ffi.a"' EXIT
  for configuration in debug release; do
    PRODUCTS="$(swift build --package-path "$ROOT_DIR" --configuration "$configuration" --show-bin-path)"
    # Not ${PRODUCTS:?}: the bash of macOS leaves with what the trap returns then, which is 0.
    [[ -n "$PRODUCTS" ]] || { echo "error: SwiftPM names no folder for its $configuration build." >&2; exit 1; }
    [[ -d "$PRODUCTS" ]] || continue
    # A folder that is a link may be anybody's. Nothing is deleted but what this package has linked itself.
    PRODUCTS="$(cd "$PRODUCTS" && pwd -P)"
    if [[ "$PRODUCTS" != "$(cd "$ROOT_DIR" && pwd -P)/.build/"* ]]; then
      echo "error: SwiftPM builds into $PRODUCTS, which is not in this folder's .build. Delete the CmdIME, keyboardctl and CmdIMEPackageTests.xctest there, and run this again." >&2
      exit 1
    fi
    rm -rf "$PRODUCTS/CmdIME" "$PRODUCTS/keyboardctl" "$PRODUCTS/CmdIMEPackageTests.xctest"
  done
  trap - EXIT
fi
echo "$FRAMEWORK"
