#!/usr/bin/python3
"""Measures three versions of the app in turn: how long one event takes, how long a build takes, how big it is.

  perf.py --repo R --old SHA --commit SHA --base SHA --work DIR --out DIR [--rounds 5] [--lock FILE] [--no-start-after HH:MM]
  perf.py … --events-only

Every version is built the way it is released, by its own script/package_app.sh, signed ad hoc and sent to nobody.
A round takes the three versions one after another. For each: the build from nothing, the sizes of what came out,
the build after one number changed in the tap rules, and the recorded gestures played into the listener. One round
before the counted ones warms the caches. Builds only, in worktrees of its own under --work: starts no app, sends no
key, selects no source. The log is OUT/perf/raw.log.

Runs on the Python that comes with macOS (3.9), standard library only.
"""

import argparse
import hashlib
import json
import os
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import timing_guard as guard  # noqa: E402
from evidence import header, must, run  # noqa: E402

METRICS = ["裁决p50", "裁决p95", "干净构建", "增量构建", "应用包", "CmdIME", "keyboardctl"]
UNSIGNED = {"CODESIGN_IDENTITY": "-", "CMDIME_ALLOW_UNNOTARIZED": "1", "CMDIME_SKIP_NOTARIZE": "1"}
PACKAGE = " ".join("%s=%s" % pair for pair in UNSIGNED.items()) + " ./script/package_app.sh"
VECTORS = "crates/cmdime-core/tests/vectors/gesture.jsonl"
# The same rule in the two languages: how long a modifier may be held and still be a tap.
RULE = [("crates/cmdime-core/src/gesture.rs", "pub const MAXIMUM_TAP_HOLD: f64 = 0.8;", "0.8;", "0.8%03d;"),
        ("Sources/KeyboardSwitcherCore/OneShotModifierState.swift", "maximumTapHold: TimeInterval = 0.8\n", "0.8\n", "0.8%03d\n")]
# The old handler is private and its doors for tests are in debug builds only; this opens it in the measured copy.
DOOR = """
#if os(macOS)
extension EventTapMonitor {
    func handleForPerf(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        handleEvent(proxy: OpaquePointer(bitPattern: 1)!, type: type, event: event)
    }
}
#endif
"""
MADE = [".build", "target", "dist", "crates/CmdimeCore/CmdimeFFI.xcframework"]


class Version:
    def __init__(self, name, commit, args, flags):
        self.name = name
        self.commit = must(["git", "rev-parse", commit + "^{commit}"], cwd=args.repo)
        self.path = os.path.join(args.work, "perf-%s-%s" % (name, self.commit[:8]))
        if not os.path.isdir(self.path):
            must(["git", "worktree", "add", "--detach", self.path, self.commit], cwd=args.repo)
        if must(["git", "rev-parse", "HEAD"], cwd=self.path) != self.commit:
            sys.exit("%s is not at %s" % (self.path, self.commit))
        must(["git", "checkout", "-q", "--detach", self.commit], cwd=self.path)
        # The listener is measured in a second worktree: its tests are taken out but one.
        self.bench = self.path + "-events"
        if not os.path.isdir(self.bench):
            must(["git", "worktree", "add", "--detach", self.bench, self.commit], cwd=args.repo)
        self.has_core = os.path.exists(os.path.join(self.path, "script/build_rust_core.sh"))
        self.flags = flags

    def build(self):
        started = time.monotonic()
        code, out = run(["./script/package_app.sh"], self.path, UNSIGNED, 1800)
        if code:
            sys.exit("%s does not build:\n%s" % (self.name, out[-4000:]))
        return round(time.monotonic() - started, 3)

    def from_nothing(self):
        for name in MADE:
            shutil.rmtree(os.path.join(self.path, name), ignore_errors=True)
        return self.build()

    def sizes(self):
        app = next(os.path.join(top, "CmdIME.app") for top, names, _ in os.walk(os.path.join(self.path, "dist")) if "CmdIME.app" in names)
        paths = [os.path.join(top, name) for top, _, names in os.walk(app) for name in names]
        whole = sum(os.path.getsize(path) for path in paths if not os.path.islink(path))
        return [whole] + [os.path.getsize(os.path.join(app, "Contents/MacOS", name)) for name in ("CmdIME", "keyboardctl")]

    def after_one_line(self, number):
        path, line, old, new = next(rule for rule in RULE if os.path.exists(os.path.join(self.path, rule[0])))
        full = os.path.join(self.path, path)
        with open(full, encoding="utf-8") as handle:
            text = handle.read()
        if text.count(line) != 1:
            sys.exit("%s: the line to change is not there once" % path)
        with open(full, "w", encoding="utf-8") as handle:
            handle.write(text.replace(line, line.replace(old, new % number)))
        try:
            return self.build(), path
        finally:
            with open(full, "w", encoding="utf-8") as handle:
                handle.write(text)

    def prepare_events(self):
        tests = os.path.join(self.bench, "Tests/KeyboardSwitcherCoreTests")
        for name in os.listdir(tests):
            if name.endswith(".swift") and name != "PerfEventTests.swift":
                os.unlink(os.path.join(tests, name))
        with open(os.path.join(HERE, "PerfEventTests.swift"), encoding="utf-8") as handle:
            text = handle.read()
        if text.count("#if false // the listener before") != 1:
            sys.exit("PerfEventTests.swift has no switch")
        if not self.has_core:
            text = text.replace("#if false // the listener before", "#if true // the listener before")
            listener = os.path.join(self.bench, "Sources/KeyboardSwitcherCore/EventTapMonitor.swift")
            with open(listener, encoding="utf-8") as handle:
                source = handle.read()
            if "handleForPerf" not in source:
                with open(listener, "w", encoding="utf-8") as handle:
                    handle.write(source + DOOR)
        with open(os.path.join(tests, "PerfEventTests.swift"), "w", encoding="utf-8") as handle:
            handle.write(text)
        if self.has_core:
            must(["bash", "script/build_rust_core.sh"], self.bench)
        must(["swift", "build", "-c", "release", "-Xswiftc", "-enable-testing", "--build-tests"] + self.flags, self.bench)

    def events(self, vectors):
        code, out = run(["swift", "test", "-c", "release", "-Xswiftc", "-enable-testing", "--skip-build", "--filter", "PerfEventTests"] + self.flags,
                        self.bench, {"CMDIME_VECTORS": vectors}, 900)
        found = re.findall(r"^perf-event (\{.*\})$", out, re.M)
        if code or len(found) != 1:
            sys.exit("%s: the listener could not be measured (%d):\n%s" % (self.name, code, out[-4000:]))
        return json.loads(found[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("repo", "old", "commit", "base", "work", "out"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--events-only", action="store_true", help="a trial: play the events once into each version, time no build, write no log")
    parser.add_argument("--lock")
    parser.add_argument("--no-start-after", default="21:30")
    args = parser.parse_args()
    args.work, args.out = os.path.abspath(args.work), os.path.abspath(args.out)
    os.makedirs(os.path.join(args.out, "perf"), exist_ok=True)
    sdk = must(["xcrun", "--sdk", "macosx", "--show-sdk-version"])
    flags = ["-Xlinker", "-platform_version", "-Xlinker", "macos", "-Xlinker", "13.0", "-Xlinker", sdk]
    configuration = "swift build -c release " + " ".join(flags)
    versions = [Version(name, commit, args, flags) for name, commit in (("old", args.old), ("C", args.commit), ("BASE", args.base))]
    new = versions[1]
    vectors = os.path.join(args.work, "perf-gesture.jsonl")
    with open(vectors, "wb") as handle:
        handle.write(subprocess.run(["git", "show", "%s:%s" % (new.commit, VECTORS)], cwd=args.repo, check=True, stdout=subprocess.PIPE).stdout)
    with open(vectors, "rb") as handle:
        digest = hashlib.sha256(handle.read()).hexdigest()

    if args.events_only:
        for version in versions:
            version.prepare_events()
            print("%s %s" % (version.name, json.dumps(version.events(vectors))), flush=True)
        return 0
    log = open(os.path.join(args.out, "perf/raw.log"), "w", encoding="utf-8")

    def line(text):
        print(text, file=log, flush=True)
        print(text[:300], flush=True)

    top = header(new.commit, "perf.py " + " ".join(shlex.quote(word) for word in sys.argv[1:]))
    for text in top:
        line(text)
    lock, hour, minute = guard.Lock(args.lock) if args.lock else None, *map(int, args.no_start_after.split(":"))
    deadline = guard.now_jst().replace(hour=hour, minute=minute, second=0)

    def quiet(what, seconds, work):
        if lock and guard.now_jst() > deadline:
            line("stopped before %s: it is past %s" % (what, args.no_start_after))
            sys.exit(3)
        disturbed = guard.wait_until_clear(lock, line, deadline) if lock else False
        if disturbed is None:
            line("stopped before %s: the machine was not quiet by %s" % (what, args.no_start_after))
            sys.exit(3)
        if lock:
            lock.take(seconds)
        try:
            return work()
        finally:
            after, text = guard.describe("after " + what)
            line(text + (" DISTURBED" if disturbed or after else ""))
            if lock:
                lock.release()

    def warm():
        for version in versions:
            line("warm-up %s: from nothing %.1f s" % (version.name, version.from_nothing()))
            line("warm-up %s: one line %.1f s in %s" % ((version.name,) + version.after_one_line(1)))
            version.prepare_events()
            line("warm-up %s: %s" % (version.name, json.dumps(version.events(vectors))))

    quiet("the warm-up", 1200, warm)
    runs = []
    for number in range(1, args.rounds + 1):
        # Each version comes first, second and last in turn.
        order = [versions[(number + shift) % 3] for shift in range(3)]

        def round_of_three():
            for version in order:
                clean = version.from_nothing()
                whole, app, ctl = version.sizes()
                one_line, path = version.after_one_line(10 + number)
                events = version.events(vectors)
                runs.append({"round": number, "version": version.name, "commit": version.commit, "machine": top[4][8:], "system": top[2][8:],
                             "profile": configuration, "values": dict(zip(METRICS, [events["p50_us"], events["p95_us"], clean, one_line, whole, app, ctl])),
                             "changed": path, "events": events, "at": guard.stamp(), "load": guard.load_average()})
                line("run " + json.dumps(runs[-1], ensure_ascii=False))

        quiet("round %d" % number, 600, round_of_three)
    play = "swift test -c release -Xswiftc -enable-testing --skip-build --filter PerfEventTests"
    commands = dict(zip(METRICS, [play, play, PACKAGE, PACKAGE, PACKAGE, PACKAGE, PACKAGE]))
    units = dict(zip(METRICS, ["微秒", "微秒", "秒", "秒", "字节", "字节", "字节"]))
    line("record " + json.dumps({
        "profile": "release", "package_script": "script/package_app.sh", "configuration": configuration,
        "route": "the handler the event tap calls, on the thread the tap is on: EventTapMonitor in all three", "vectors": VECTORS, "vectors_sha256": digest,
        "units": units, "commands": commands, "runs": runs,
        "range": {metric: {v.name: (lambda xs: [min(xs), max(xs)])([r["values"][metric] for r in runs if r["version"] == v.name]) for v in versions}
                  for metric in METRICS}}, ensure_ascii=False))
    for metric in METRICS:
        middle = {v.name: statistics.median(r["values"][metric] for r in runs if r["version"] == v.name) for v in versions}
        line("median %s %s: old %s, C %s, BASE %s%s" % (metric, units[metric], middle["old"], middle["C"], middle["BASE"],
                                                       "  worse by more than 5%%" if middle["C"] > middle["old"] * 1.05 else ""))
    line("exit 0")
    return 0


if __name__ == "__main__":
    sys.exit(main())
