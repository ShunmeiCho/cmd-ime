#!/usr/bin/env bash
# Builds the Rust core for the Mac app: crates/CmdimeCore/CmdimeFFI.xcframework, which SwiftPM links.
# Run it before the first swift build and after a change under crates/.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
TARGET="aarch64-apple-darwin"
FRAMEWORK="$ROOT_DIR/crates/CmdimeCore/CmdimeFFI.xcframework"
SLICE="$FRAMEWORK/macos-arm64"
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"

# What is written goes into this folder. A link where the library goes may lead anywhere.
if [[ -e "$FRAMEWORK" || -L "$FRAMEWORK" ]]; then
  LINK="$(find "$FRAMEWORK" -type l -print -quit)"
  [[ -z "$LINK" ]] || { echo "error: $LINK is a link, and nothing outside this folder is written here. Delete the link, and run this again." >&2; exit 1; }
fi

command -v cargo >/dev/null || { echo "error: cargo is missing. Install Rust from https://rustup.rs." >&2; exit 69; }

# The same system version as the platform in Package.swift.
export MACOSX_DEPLOYMENT_TARGET="13.0"
# Panic messages carry source paths; these keep the builder's own folders out of the app.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$ROOT_DIR=cmd-ime"$'\x1f'"--remap-path-prefix=$CARGO_HOME_DIR=cargo"

# What the library is built from, for script/check_linked_core.sh. The library carries it, and so does what links it.
CMDIME_CORE_BUILD="cmdime-core-build:$(
  cd "$ROOT_DIR"
  {
    cargo --version
    find script/build_rust_core.sh Cargo.toml Cargo.lock crates/cmdime-{core,ffi}/{Cargo.toml,src} -type f | LC_ALL=C sort | tr '\n' '\0' | xargs -0 shasum -a 256
  } | shasum -a 256 | cut -d ' ' -f 1
);"
export CMDIME_CORE_BUILD

cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --package cmdime-ffi --release --locked --target "$TARGET"

mkdir -p "$SLICE/Headers"
# Only what changed is written, so that SwiftPM does not build again for nothing. It is written as a new file: the
# old one may have another name elsewhere.
put() {
  cmp -s "$1" "$2" || { rm -f "$2"; cp "$1" "$2"; }
}
LIBRARY="$ROOT_DIR/target/$TARGET/release/libcmdime_ffi.a"
# Names the library that what SwiftPM has linked was last cleared for. It goes before a new library comes, so that a
# run cut short anywhere leaves the next one with it all to do.
CLEARED_FOR="$ROOT_DIR/.build/cmdime-core.sha256"
# A folder that is a link may be anybody's, and so may what a link in it says.
[[ ! -L "$ROOT_DIR/.build" ]] || { echo "error: $ROOT_DIR/.build is a link, and nothing outside this folder is deleted here. Make it a folder, and run this again." >&2; exit 1; }
DIGEST="$(shasum -a 256 < "$LIBRARY")"
IS_CLEARED=0
# A library put in its place by hand may have been linked since.
if [[ -f "$CLEARED_FOR" && ! -L "$CLEARED_FOR" && "$(cat "$CLEARED_FOR")" == "$DIGEST" ]] \
  && cmp -s "$LIBRARY" "$SLICE/libcmdime_ffi.a"; then IS_CLEARED=1; fi
if [[ $IS_CLEARED == 0 ]]; then rm -f "$CLEARED_FOR"; fi
put "$LIBRARY" "$SLICE/libcmdime_ffi.a"
put "$ROOT_DIR/crates/cmdime-ffi/include/cmdime.h" "$SLICE/Headers/cmdime.h"
put "$ROOT_DIR/crates/cmdime-ffi/include/module.modulemap" "$SLICE/Headers/module.modulemap"
put "$ROOT_DIR/crates/cmdime-ffi/xcframework.plist" "$FRAMEWORK/Info.plist"

# SwiftPM does not look at the library when it decides what to link, and would leave a program with the old
# core in it. One that is not there is linked again.
if [[ $IS_CLEARED == 0 ]]; then
  for configuration in debug release; do
    PRODUCTS="$(swift build --package-path "$ROOT_DIR" --configuration "$configuration" --show-bin-path)"
    [[ -n "$PRODUCTS" ]] || { echo "error: SwiftPM names no folder for its $configuration build." >&2; exit 1; }
    [[ -d "$PRODUCTS" ]] || continue
    # Nothing is deleted but what this package has linked itself.
    PRODUCTS="$(cd "$PRODUCTS" && pwd -P)"
    if [[ "$PRODUCTS" != "$ROOT_DIR/.build/"* ]]; then
      echo "error: SwiftPM builds into $PRODUCTS, which is not in this folder's .build. Delete the CmdIME, keyboardctl and CmdIMEPackageTests.xctest there, and run this again." >&2
      exit 1
    fi
    rm -rf "$PRODUCTS/CmdIME" "$PRODUCTS/keyboardctl" "$PRODUCTS/CmdIMEPackageTests.xctest"
  done
  mkdir -p "$ROOT_DIR/.build"
  echo "$DIGEST" > "$CLEARED_FOR"
fi
echo "$FRAMEWORK"
