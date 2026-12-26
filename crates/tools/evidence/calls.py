#!/usr/bin/python3
"""Measures what the rules cost for one call and for one thing the user does, in three versions of the app in turn.

  calls.py --repo R --old SHA --commit SHA --base SHA --work DIR --out DIR [--clean 5] [--most 15] [--lock FILE] [--no-start-after HH:MM]

A round plays CallCostTests and ActionCostTests into each version, built for release. Rounds go on until so many of them
had no other build beside them, before or after; the disturbed ones stay in the log, marked, and are left out of the
medians. Builds in worktrees of its own under --work: starts no app, sends no key, selects no source, and writes
settings only to a folder of its own for as long as a test runs. The log is OUT/perf/calls.log.

Runs on the Python that comes with macOS (3.9), standard library only.
"""

import argparse
import json
import os
import re
import shlex
import statistics
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.dirname(HERE)]
import perf  # noqa: E402
import timing_guard as guard  # noqa: E402
from evidence import header, must, run  # noqa: E402

FILES = ["CallCostTests.swift", "ActionCostTests.swift"]
BUILD = ["swift", "build", "-c", "release", "-Xswiftc", "-enable-testing", "--build-tests"]
PLAY = ["swift", "test", "-c", "release", "-Xswiftc", "-enable-testing", "--skip-build", "--filter", "CallCostTests|ActionCostTests"]
LINE = re.compile(r"^(?:call|action)-cost rules=(\d+) (\S+) p50_ms=([\d.]+) p95_ms=([\d.]+) max_ms=([\d.]+)$", re.M)
# Five calls and six actions, with few rules and with many.
EXPECTED = 22


def prepare(version, args):
    tree = version.path + "-calls"
    if not os.path.isdir(tree):
        must(["git", "worktree", "add", "--detach", tree, version.commit], cwd=args.repo)
    if must(["git", "rev-parse", "HEAD"], cwd=tree) != version.commit:
        sys.exit("%s is not at %s" % (tree, version.commit))
    tests = os.path.join(tree, "Tests/KeyboardSwitcherCoreTests")
    for name in os.listdir(tests):
        if name.endswith(".swift"):
            os.unlink(os.path.join(tests, name))
    for name in FILES:
        with open(os.path.join(HERE, name), encoding="utf-8") as source, open(os.path.join(tests, name), "w", encoding="utf-8") as copy:
            copy.write(source.read())
    changed = must(["git", "status", "--porcelain", "--", "Sources", "crates", "Package.swift", "script"], cwd=tree)
    if changed:
        sys.exit("%s: what is measured was changed:\n%s" % (tree, changed))
    if version.has_core:
        must(["bash", "script/build_rust_core.sh"], tree)
    # The app hands its settings to another type since the rules moved; the test asks for the one there is.
    version.calls_flags = version.flags + (["-Xswiftc", "-DCORE_IN_RUST"] if version.has_core else [])
    must(BUILD + version.calls_flags, tree)
    version.calls = tree


def play(version):
    code, out = run(PLAY + version.calls_flags, version.calls, {}, 900)
    found = {"%s rules=%s" % (name, rules): [float(p50), float(p95), float(top)] for rules, name, p50, p95, top in LINE.findall(out)}
    if code or len(found) != EXPECTED:
        sys.exit("%s: %d of %d numbers came out (%d):\n%s" % (version.name, len(found), EXPECTED, code, out[-4000:]))
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("repo", "old", "commit", "base", "work", "out"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--clean", type=int, default=5)
    parser.add_argument("--most", type=int, default=15)
    parser.add_argument("--lock")
    parser.add_argument("--no-start-after", default="21:30")
    args = parser.parse_args()
    args.work, args.out = os.path.abspath(args.work), os.path.abspath(args.out)
    os.makedirs(os.path.join(args.out, "perf"), exist_ok=True)
    os.makedirs(args.work, exist_ok=True)
    sdk = must(["xcrun", "--sdk", "macosx", "--show-sdk-version"])
    flags = ["-Xlinker", "-platform_version", "-Xlinker", "macos", "-Xlinker", "13.0", "-Xlinker", sdk]
    versions = [perf.Version(name, commit, args, flags) for name, commit in (("old", args.old), ("C", args.commit), ("BASE", args.base))]
    log = open(os.path.join(args.out, "perf/calls.log"), "w", encoding="utf-8")

    def line(text):
        print(text, file=log, flush=True)
        print(text[:400], flush=True)

    for text in header(versions[1].commit, "calls.py " + " ".join(shlex.quote(word) for word in sys.argv[1:])):
        line(text)
    lock, hour, minute = guard.Lock(args.lock) if args.lock else None, *map(int, args.no_start_after.split(":"))
    deadline = guard.now_jst().replace(hour=hour, minute=minute, second=0)

    def quiet(what, seconds, work):
        """The work's answer, and whether nothing else was building beside it."""
        if lock and guard.now_jst() > deadline:
            line("stopped before %s: it is past %s" % (what, args.no_start_after))
            sys.exit(3)
        disturbed = guard.wait_until_clear(lock, line, deadline) if lock else bool(guard.foreign_builds())
        if disturbed is None:
            line("stopped before %s: the machine was not quiet by %s" % (what, args.no_start_after))
            sys.exit(3)
        if lock:
            lock.take(seconds)
        try:
            answer = work()
        finally:
            after, text = guard.describe("after " + what)
            line(text + (" DISTURBED" if disturbed or after else ""))
            if lock:
                lock.release()
        return answer, not (disturbed or after)

    def warm():
        for version in versions:
            prepare(version, args)
            line("warm-up %s %s: %d numbers" % (version.name, version.commit, len(play(version))))

    quiet("the warm-up", 900, warm)
    rounds = []
    while sum(one["clean"] for one in rounds) < args.clean and len(rounds) < args.most:
        number = len(rounds) + 1
        order = [versions[(number + shift) % 3] for shift in range(3)]
        found, clean = quiet("round %d" % number, 240, lambda: {version.name: play(version) for version in order})
        rounds.append({"round": number, "clean": clean, "order": [version.name for version in order], "ms_p50_p95_max": found})
        line("round " + json.dumps(rounds[-1]))
    counted = [one for one in rounds if one["clean"]][:args.clean]
    line("record " + json.dumps({"commits": {v.name: v.commit for v in versions}, "command": " ".join(PLAY), "profile": "release",
                                 "rounds": len(rounds), "clean": len(counted), "wanted": args.clean}))
    for name in sorted(rounds[0]["ms_p50_p95_max"]["C"]):
        cells = []
        for version in versions:
            middles = [one["ms_p50_p95_max"][version.name][name][0] for one in counted]
            cells.append("%s %.3f (%.3f-%.3f)" % (version.name, statistics.median(middles), min(middles), max(middles)) if middles else version.name + " none")
        line("median ms %s: %s" % (name, ", ".join(cells)))
    short = len(counted) < args.clean
    line("exit %d" % short)
    return int(short)


if __name__ == "__main__":
    sys.exit(main())
