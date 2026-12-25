#!/bin/bash
# Records what the Swift implementation does into crates/cmdime-core/tests/vectors.
#
#   crates/recorder/record.sh <old worktree> [class filter]
#
# The old worktree is a checkout of the Swift commit to record. This script applies
# visibility.patch there (unless it is already applied), copies the recorder files into its
# Tests/KeyboardSwitcherCoreTests, runs them with swift test, and takes both back out again.
# The filter is a regular expression over the recorder classes (RecordShortcut, ...), all by default.
set -euo pipefail

if [[ $# -lt 1 ]]; then
    echo "usage: $0 <old worktree> [class filter]" >&2
    exit 64
fi

new_tree="$(cd "$(dirname "$0")/../.." && pwd)"
old_tree="$(cd "$1" && pwd)"
filter="${2:-[A-Za-z]+}"
recorder="$new_tree/crates/recorder"
patch="$recorder/visibility.patch"
vectors="$new_tree/crates/cmdime-core/tests/vectors"
parts="$new_tree/target/recorder-parts"
evidence="${CMD_IME_EVIDENCE_DIR:-$new_tree/target/evidence}"
tests="$old_tree/Tests/KeyboardSwitcherCoreTests"
commit="$(git -C "$old_tree" rev-parse HEAD)"

copied=()
applied_here=0
put_back() {
    for file in ${copied[@]+"${copied[@]}"}; do
        rm -f "$file"
    done
    if [[ $applied_here -eq 1 ]]; then
        git -C "$old_tree" apply -R "$patch"
    fi
}
trap put_back EXIT

if git -C "$old_tree" apply --check "$patch" 2>/dev/null; then
    git -C "$old_tree" apply "$patch"
    applied_here=1
elif git -C "$old_tree" apply -R --check "$patch" 2>/dev/null; then
    echo "visibility.patch is already applied in $old_tree; leaving it as it is" >&2
else
    echo "visibility.patch neither applies to nor matches $old_tree" >&2
    exit 1
fi

for file in "$recorder"/*.swift; do
    target="$tests/$(basename "$file")"
    if [[ -e "$target" ]]; then
        echo "$target is there already" >&2
        exit 1
    fi
    cp "$file" "$target"
    copied+=("$target")
done

mkdir -p "$parts" "$evidence"
CMD_IME_VECTOR_DIR="$vectors" \
CMD_IME_RECORD_PARTS="$parts" \
CMD_IME_NEW_TREE="$new_tree" \
CMD_IME_OLD_TREE="$old_tree" \
CMD_IME_OLD_COMMIT="$commit" \
CMD_IME_EVIDENCE_DIR="$evidence" \
    swift test --jobs 6 --package-path "$old_tree" --filter "^KeyboardSwitcherCoreTests\\.Record($filter)/"

# Every recorded table entry, class by class. The Lab's and the layout's have a file of their own.
constants_of() {
    printf '类\t基线文件:行号\t值\t向量\n'
    for prefix in "$@"; do
        if [[ -f "$parts/$prefix.constants.tsv" ]]; then
            cat "$parts/$prefix.constants.tsv"
        fi
    done
}
constants_of shortcut slots triggers rules memory recipe gesture > "$vectors/constants.tsv"
constants_of lab layout > "$vectors/constants-lab-layout.tsv"
cat "$parts"/*.summary.tsv
