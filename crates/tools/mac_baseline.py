#!/usr/bin/env python3
"""Mac baseline of one cmd-ime commit: the tap stall test, release build times and the app's size.

  mac_baseline.py stall --tree T --test FILE --lock LOCK --out PREFIX [--runs N]
      Copies FILE (crates/tap-stall/TapStallTests.swift) into T/Tests/KeyboardSwitcherCoreTests,
      builds the tests (not timed), then in one timing round runs `swift test --filter TapStall` N times in T, one log per run
      (PREFIX-run1.log ...), and takes the copy out again.
  mac_baseline.py build --tree T --scratch DIR --lock LOCK --out LOG
      Five clean release builds (a new --scratch-path under DIR each time), five incremental ones
      (a numbered comment at the end of EventTapMonitor.swift changes before each; the file is put
      back afterwards), then packages the app once (not timed) and records its sizes.
  mac_baseline.py summary LOG...
      Checks stall logs and prints their p50, p95 and maximum.

T is a checkout of the commit to measure. Builds use the two `swift build` lines of T's
script/package_app.sh with its LINK_FLAGS. Every log starts with five lines (commit, cmd, sw_vers,
swift --version, machine) and ends with `exit <n>`. A round takes LOCK first (two lines, its start and
expected end) and checks for other builds before and after every run and every two seconds during
it; one seen mid-round voids the round, which is kept in the log and measured again.
"""

from __future__ import annotations

import argparse
import datetime
import json
import math
import os
import re
import shlex
import subprocess
import sys
import threading
import time
from typing import Any

sys.dont_write_bytecode = True  # no __pycache__ beside the scripts
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import timing_guard as guard  # noqa: E402

STALL_CMD = ["swift", "test", "--filter", "TapStall"]
TEST_DIR = os.path.join("Tests", "KeyboardSwitcherCoreTests")
TOUCHED_SOURCE = os.path.join("Sources", "KeyboardSwitcherCore", "EventTapMonitor.swift")
PRODUCTS = ["CmdIME", "keyboardctl"]
PACKAGE_ENV = {"CODESIGN_IDENTITY": "-", "CMDIME_ALLOW_UNNOTARIZED": "1", "CMDIME_SKIP_NOTARIZE": "1"}
APP_BUNDLE = os.path.join("dist", "release", "CmdIME.app")
SAMPLE_SECONDS = 2
STALL_ROUND_SECONDS = 1200
CLEAN_ROUND_SECONDS = 5400
INCREMENTAL_ROUND_SECONDS = 2700
BUILD_RUNS = 5


def run_text(cmd: list[str], cwd: str | None = None) -> str:
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


def header(tree: str, cmd: str) -> list[str]:
    swift = run_text(["swift", "--version"]).splitlines()[0]
    return [
        "commit " + run_text(["git", "rev-parse", "HEAD"], cwd=tree),
        "cmd " + cmd,
        "sw_vers %s %s" % (run_text(["sw_vers", "-productVersion"]), run_text(["sw_vers", "-buildVersion"])),
        "swift --version " + swift,
        "machine " + run_text(["sysctl", "-n", "hw.model"]),
    ]


class Log:
    def __init__(self, path: str, echo: bool = True):
        self.handle = open(path, "w", encoding="utf-8")
        self.echo = echo
        self.records = 0

    def line(self, text: str, echo: bool | None = None) -> None:
        self.handle.write(text + "\n")
        self.handle.flush()
        self.records += text.startswith("record ")
        if self.echo if echo is None else echo:
            print(text, flush=True)

    def close(self) -> None:
        self.handle.close()


class Sampler:
    """Lists other builds every two seconds while a run is going."""

    def __init__(self):
        self.seen: set[str] = set()
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._loop, daemon=True)

    def _loop(self) -> None:
        while not self._stop.wait(SAMPLE_SECONDS):
            self.seen.update(guard.foreign_builds())

    def __enter__(self) -> "Sampler":
        self._thread.start()
        return self

    def __exit__(self, *_: object) -> None:
        self._stop.set()
        self._thread.join()


def stream(cmd: list[str], cwd: str, log: Log, env: dict | None = None) -> int:
    """Runs cmd, copying its merged output into the log line by line."""
    process = subprocess.Popen(
        cmd, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace"
    )
    assert process.stdout is not None
    for text in process.stdout:
        log.line(text.rstrip("\n"), echo=False)
    return process.wait()


def checked_run(label: str, log: Log, work) -> tuple[Any, list[str]]:
    """Runs work() between a before and an after check, sampling other builds meanwhile."""
    before, line = guard.describe("before-" + label)
    log.line(line)
    with Sampler() as sampler:
        result = work()
    after, line = guard.describe("after-" + label)
    log.line(line)
    seen = sorted(set(before) | set(after) | sampler.seen)
    log.line("sampled-other-builds %s %s" % (label, ",".join(seen) if seen else "none"))
    return result, seen


def start_deadline(text: str) -> datetime.datetime:
    hour, minute = (int(part) for part in text.split(":"))
    return guard.now_jst().replace(hour=hour, minute=minute, second=0, microsecond=0)


def enter_round(lock: guard.Lock, log, name: str, seconds: int, deadline: datetime.datetime) -> bool | None:
    """Waits until the machine is free, then takes the lock. None: too late to start the round."""
    if guard.now_jst() >= deadline:
        log("round %s not started: past %s" % (name, guard.stamp(deadline)))
        return None
    disturbed = guard.wait_until_clear(lock, log, deadline)
    if disturbed is None or guard.now_jst() >= deadline:
        log("round %s not started: would start after %s" % (name, guard.stamp(deadline)))
        return None
    lock.take(seconds)
    log("round %s lock taken at %s" % (name, guard.stamp()))
    return disturbed


# ---- stall -------------------------------------------------------------------------------------


def stall(args: argparse.Namespace) -> int:
    tree = os.path.abspath(args.tree)
    target = os.path.join(tree, TEST_DIR, os.path.basename(args.test))
    with open(args.test, "rb") as handle:
        test_bytes = handle.read()
    if os.path.exists(target):
        sys.exit("%s is there already" % target)
    with open(target, "wb") as handle:
        handle.write(test_bytes)
    lock = guard.Lock(args.lock)
    deadline = start_deadline(args.no_start_after)
    round_log = Log(args.out + "-round.log")
    say = round_log.line
    try:
        if guard.wait_until_clear(lock, say, deadline) is None:
            say("stall build not started: too late")
            return 2
        build_log = Log(args.out + "-build.log", echo=False)
        build_log.line("build-tests start %s" % guard.stamp())
        code = stream(["swift", "build", "--build-tests"], tree, build_log)
        build_log.line("build-tests end %s exit %d" % (guard.stamp(), code))
        build_log.close()
        if code != 0:
            say("swift build --build-tests failed; see %s-build.log" % args.out)
            return code
        attempt = 0
        while True:
            attempt += 1
            disturbed = enter_round(lock, say, "stall", STALL_ROUND_SECONDS, deadline)
            if disturbed is None:
                return 2
            voided = False
            failed = 0
            try:
                for run in range(1, args.runs + 1):
                    path = "%s-run%d.log" % (args.out, run)
                    code, seen = stall_run(tree, path, run, disturbed, say)
                    failed = failed or code
                    if seen and not disturbed:
                        voided = True
                        break
            finally:
                lock.release()
                say("round stall lock released at %s" % guard.stamp())
                say(guard.describe("after-round-stall")[1])
            if not voided:
                return failed
            for run in range(1, args.runs + 1):
                path = "%s-run%d.log" % (args.out, run)
                if os.path.exists(path):
                    os.rename(path, "%s-void%d-run%d.log" % (args.out, attempt, run))
            say("round stall voided (attempt %d); measuring again" % attempt)
    finally:
        os.remove(target)
        say("removed %s" % target)
        round_log.close()


def stall_run(tree: str, path: str, run: int, disturbed: bool, say) -> tuple[int, list[str]]:
    log = Log(path, echo=False)
    for text in header(tree, " ".join(STALL_CMD)):
        log.line(text)
    log.line("run %d start %s%s" % (run, guard.stamp(), " disturbed" if disturbed else ""))
    code, seen = checked_run("run%d" % run, log, lambda: stream(STALL_CMD, tree, log))
    log.line("run %d end %s" % (run, guard.stamp()))
    # A filter that finds no test passes too, and measures nothing.
    if code == 0 and log.records != 1:
        say("%s holds %d measurements instead of one" % (os.path.basename(path), log.records))
        code = 1
    log.line("exit %d" % code)
    log.close()
    say("%s exit %d other-builds %s" % (os.path.basename(path), code, ",".join(seen) or "none"))
    return code, seen


# ---- build -------------------------------------------------------------------------------------


def package_flags(tree: str) -> tuple[list[str], list[str]]:
    """The LINK_FLAGS and the two swift build lines of the tree's package script."""
    with open(os.path.join(tree, "script", "package_app.sh"), encoding="utf-8") as handle:
        script = handle.read()
    minimum = re.search(r'^MIN_MACOS="([0-9.]+)"$', script, re.M)
    flags_line = re.search(r"^LINK_FLAGS=\((.*)\)$", script, re.M)
    builds = re.findall(r'^swift build -c release --product (\S+) "\$\{LINK_FLAGS\[@\]\}"$', script, re.M)
    if not minimum or not flags_line or builds != ['"$APP_NAME"', "keyboardctl"]:
        sys.exit("script/package_app.sh no longer has the build lines this tool copies")
    sdk = run_text(["xcrun", "--sdk", "macosx", "--show-sdk-version"])
    flags = shlex.split(flags_line.group(1).replace('"$MIN_MACOS"', minimum.group(1)).replace('"$SDK_VERSION"', sdk))
    lines = [m.group(0) for m in re.finditer(r"^(MIN_MACOS=|LINK_FLAGS=|swift build -c release --product).*$", script, re.M)]
    return flags, lines


def timed_build(tree: str, scratch: str, flags: list[str], log: Log, label: str) -> float | None:
    total = 0.0
    for product in PRODUCTS:
        cmd = ["swift", "build", "-c", "release", "--product", product] + flags + ["--scratch-path", scratch]
        log.line("%s cmd %s" % (label, shlex.join(cmd)))
        log.line("%s %s start %s load %s" % (label, product, guard.stamp(), guard.load_average()))
        began = time.monotonic()
        code = stream(cmd, tree, log)
        seconds = time.monotonic() - began
        log.line("%s %s end %s load %s seconds %.2f exit %d" % (label, product, guard.stamp(), guard.load_average(), seconds, code))
        if code != 0:
            return None
        total += seconds
    log.line("%s total-seconds %.2f" % (label, total))
    return total


def build_round(name: str, log: Log, lock: guard.Lock, deadline: datetime.datetime, seconds: int, one) -> list[float] | None:
    """Five timed builds in one round, measured again while another build shows up during it."""
    attempt = 0
    while True:
        attempt += 1
        disturbed = enter_round(lock, log.line, name, seconds, deadline)
        if disturbed is None:
            return None
        readings: list[float] = []
        voided = False
        try:
            for run in range(1, BUILD_RUNS + 1):
                label = "%s-%d%s" % (name, run, "" if attempt == 1 else "-attempt%d" % attempt)
                total, seen = checked_run(label, log, lambda: one(run, label))
                if total is None:
                    log.line("round %s failed at %s" % (name, label))
                    return None
                readings.append(total)
                if seen and not disturbed:
                    voided = True
                    break
        finally:
            lock.release()
            log.line("round %s lock released at %s" % (name, guard.stamp()))
            log.line(guard.describe("after-round-" + name)[1])
        if voided:
            log.line("round %s attempt %d void; readings kept above: %s" % (name, attempt, " ".join("%.2f" % r for r in readings)))
            continue
        log.line("round %s%s seconds %s median %.2f" % (
            name, " disturbed" if disturbed else "", " ".join("%.2f" % r for r in readings), sorted(readings)[len(readings) // 2]
        ))
        return readings


def build(args: argparse.Namespace) -> int:
    tree = os.path.abspath(args.tree)
    scratch_root = os.path.abspath(args.scratch)
    os.makedirs(scratch_root, exist_ok=True)
    lock = guard.Lock(args.lock)
    deadline = start_deadline(args.no_start_after)
    log = Log(args.out)
    for text in header(tree, args.cmd or shlex.join([sys.executable] + sys.argv)):
        log.line(text)
    code = 1
    try:
        code = build_steps(tree, scratch_root, lock, deadline, log)
    finally:
        log.line("exit %d" % code)
        log.close()
    return code


def build_steps(tree: str, scratch_root: str, lock: guard.Lock, deadline: datetime.datetime, log: Log) -> int:
    if run_text(["git", "status", "--porcelain"], cwd=tree):
        log.line("the tree has changes; refusing to measure it")
        return 1
    flags, lines = package_flags(tree)
    for text in lines:
        log.line("package_app.sh: " + text)
    tag = guard.now_jst().strftime("%Y%m%d-%H%M%S")
    scratches: list[str] = []

    def clean(run: int, label: str) -> float | None:
        scratch = os.path.join(scratch_root, "%s-%s" % (tag, label))
        if os.path.exists(scratch):
            sys.exit("%s exists" % scratch)
        scratches.append(scratch)
        return timed_build(tree, scratch, flags, log, label)

    clean_times = build_round("clean", log, lock, deadline, CLEAN_ROUND_SECONDS, clean)
    if clean_times is None:
        return 1

    source = os.path.join(tree, TOUCHED_SOURCE)
    with open(source, "rb") as handle:
        original = handle.read()
    warm = scratches[-1]

    def edit(number: int) -> None:
        with open(source, "wb") as handle:
            handle.write(original + b"// incremental build marker %d\n" % number)

    numbers = iter(range(1, 1000))

    def incremental(run: int, label: str) -> float | None:
        # Every timed build follows an edit to a number no earlier build used, voided attempts included.
        number = next(numbers)
        edit(number)
        log.line("%s edit: last line of %s is now '// incremental build marker %d'" % (label, TOUCHED_SOURCE, number))
        return timed_build(tree, warm, flags, log, label)

    try:
        edit(0)
        log.line("incremental warm-up (not timed): marker 0 in %s, scratch %s" % (TOUCHED_SOURCE, os.path.basename(warm)))
        if timed_build(tree, warm, flags, log, "incremental-warmup") is None:
            return 1
        incremental_times = build_round("incremental", log, lock, deadline, INCREMENTAL_ROUND_SECONDS, incremental)
    finally:
        with open(source, "wb") as handle:
            handle.write(original)
    status = run_text(["git", "status", "--porcelain"], cwd=tree)
    log.line("after restoring %s, git status --porcelain: %s" % (TOUCHED_SOURCE, status or "(clean)"))
    if incremental_times is None or status:
        return 1
    return package_sizes(tree, log)


def package_sizes(tree: str, log: Log) -> int:
    cmd = " ".join("%s=%s" % item for item in PACKAGE_ENV.items()) + " ./script/package_app.sh"
    log.line("package cmd %s (not timed)" % cmd)
    log.line("package start %s" % guard.stamp())
    code = stream(["./script/package_app.sh"], tree, log, env={**os.environ, **PACKAGE_ENV})
    log.line("package end %s exit %d" % (guard.stamp(), code))
    if code != 0:
        return code
    total_cmd = "find %s -type f -exec stat -f %%z {} + | awk '{s+=$1} END {print s}'" % APP_BUNDLE
    total = subprocess.run(total_cmd, shell=True, cwd=tree, check=True, capture_output=True, text=True).stdout.strip()
    log.line("size-cmd %s" % total_cmd)
    log.line("size app-bundle-bytes %s (regular files only; Contents/Resources/keyboardctl is a symlink and not counted)" % total)
    for product in PRODUCTS:
        path = os.path.join(APP_BUNDLE, "Contents", "MacOS", product)
        log.line("size %s-bytes %d (stat -f %%z %s)" % (product, os.stat(os.path.join(tree, path)).st_size, path))
    return 0


# ---- summary -----------------------------------------------------------------------------------


def summary(args: argparse.Namespace) -> int:
    bad = 0
    for path in args.logs:
        with open(path, encoding="utf-8") as handle:
            lines = handle.read().splitlines()
        problems = []
        heads = ["commit ", "cmd ", "sw_vers ", "swift --version ", "machine "]
        if [line[: len(h)] for line, h in zip(lines, heads)] != heads:
            problems.append("header")
        if not lines or lines[-1] != "exit 0":
            problems.append("the run did not end with exit 0")
        records = [line for line in lines if line.startswith("record")]
        if len(records) != 1:
            problems.append("%d record lines" % len(records))
            print(path, "PROBLEMS", problems)
            bad += 1
            continue
        record = json.loads(records[0][len("record "):])
        events = [e["ms"] for s in record["stalls"] for e in s["events"]]
        if len(record["stalls"]) != 20 or any(len(s["events"]) != 10 for s in record["stalls"]) or len(record["order"]) != 200:
            problems.append("counts")
        if not any(line.startswith("stall-check labels=ok ") for line in lines):
            problems.append("switch labels unchecked or wrong")
        late = [e["sent_ms"] - (10 + 20 * k) for s in record["stalls"] for k, e in enumerate(s["events"]) if "sent_ms" in e]
        ordered = sorted(events)
        p95 = ordered[math.ceil(0.95 * len(ordered)) - 1]
        p50 = ordered[math.ceil(0.50 * len(ordered)) - 1]
        printed = [line for line in lines if line.startswith("tap-stall p95_ms=")]
        first = sum(1 for o in record["order"] if o["select_call_ms"] < o["letter_return_ms"])
        print("%s p50_ms=%.3f p95_ms=%.3f max_ms=%.3f printed=%s switch_before_letter=%d/%d send_late_ms_max=%s %s %s" % (
            os.path.basename(path), p50, p95, ordered[-1], printed[0].split("=")[1] if printed else "-", first,
            len(record["order"]), "%.3f" % max(late) if late else "-", lines[-1], "PROBLEMS " + ",".join(problems) if problems else "ok"
        ))
        bad += bool(problems)
    return 1 if bad else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("stall", "build"):
        command = sub.add_parser(name)
        command.add_argument("--tree", required=True)
        command.add_argument("--lock", required=True)
        command.add_argument("--out", required=True)
        command.add_argument("--no-start-after", default="22:15", help="JST HH:MM after which no round starts")
    stall_parser = sub.choices["stall"]
    stall_parser.add_argument("--test", required=True)
    stall_parser.add_argument("--runs", type=int, default=3)
    build_parser = sub.choices["build"]
    build_parser.add_argument("--scratch", required=True)
    build_parser.add_argument("--cmd", help="the command line to write into the log's cmd line")
    summary_parser = sub.add_parser("summary")
    summary_parser.add_argument("logs", nargs="+")
    args = parser.parse_args()
    if args.command == "stall" and args.runs < 1:
        parser.error("--runs has to be 1 or more")
    return {"stall": stall, "build": build, "summary": summary}[args.command](args)


if __name__ == "__main__":
    sys.exit(main())
