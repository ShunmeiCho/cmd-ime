#!/bin/bash
# A listener that is let go while it runs: ends the test process in the build before, not in this one.
#   let_go.sh REPO BEFORE COMMIT WORK
set -uo pipefail
repo=$1 before=$2 commit=$3 work=$4
test=Tests/KeyboardSwitcherCoreTests/ListenerTapsTests.swift
mkdir -p "$work"
for at in "$before" "$commit"; do
  tree="$work/let-go-${at:0:8}"
  git -C "$repo" worktree add -f --detach "$tree" "$at" || exit 2
  git -C "$repo" show "$commit:$test" > "$tree/$test"
  (cd "$tree" && script/build_rust_core.sh && swift build --build-tests) > "$tree.build.log" 2>&1 || { tail -40 "$tree.build.log"; exit 2; }
  swift test --package-path "$tree" --skip-build --filter ListenerTapsTests/testAListenerThatIsLetGoWhileItRunsTakesItsTapsWithIt > "$tree.log" 2>&1
  code=$?
  echo "== $at exit $code"
  grep -E "Fatal error|unowned|signal|error:|Test Case|Executed" "$tree.log" | sort -u
  if [ "$at" = "$before" ]; then
    { [ $code != 0 ] && grep -q "unowned reference" "$tree.log"; } || { echo "the build before does not end this way"; exit 1; }
  else
    { [ $code = 0 ] && grep -q "Executed 1 test, with 0 failures" "$tree.log"; } || { echo "this build does not pass"; exit 1; }
  fi
done
