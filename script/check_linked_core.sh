#!/usr/bin/env bash
# Checks that each program has the Rust core in it that script/build_rust_core.sh built last, and no other.
# SwiftPM does not look at the library when it decides what to link, so a program can keep an older one.
# Usage: script/check_linked_core.sh <program>...
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
LIBRARY="$ROOT_DIR/crates/CmdimeCore/CmdimeFFI.xcframework/macos-arm64/libcmdime_ffi.a"

[[ $# -gt 0 ]] || { echo "usage: script/check_linked_core.sh <program>..." >&2; exit 64; }

# Every build a file names, one on a line. The sign at the end keeps out whatever text the file has right after it.
builds() {
  { LC_ALL=C grep -a -o -E 'cmdime-core-build:[0-9a-z]+;' "$1" || [[ $? == 1 ]]; } | sort -u
}

[[ -f "$LIBRARY" ]] || { echo "error: there is no library at $LIBRARY. Run script/build_rust_core.sh." >&2; exit 1; }
BUILT="$(builds "$LIBRARY")"
[[ "$BUILT" =~ ^cmdime-core-build:[0-9a-f]{64}\;$ ]] || { echo "error: the library does not say what it was built from: ${BUILT:-nothing}. Run script/build_rust_core.sh." >&2; exit 1; }

for program in "$@"; do
  LINKED="$(builds "$program")"
  if [[ "$LINKED" != "$BUILT" ]]; then
    echo "error: $program does not have this build of the core in it. It has ${LINKED:-none}, and the library is $BUILT. Delete it, and build it again." >&2
    exit 1
  fi
  echo "$program: $LINKED"
done
